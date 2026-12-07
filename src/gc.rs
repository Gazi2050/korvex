//! A safe, cycle-collecting heap for Korvex values.
//!
//! Objects are reference counted; a registry of weak handles plus a mark–sweep
//! pass breaks cycles (closures capturing the environment that holds them,
//! arrays referring to themselves). All of it is plain safe Rust.

use crate::bytecode::FunctionProto;
use crate::value::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::{Rc, Weak};

const INITIAL_GC_THRESHOLD: usize = 1024;

thread_local! {
    /// Child objects whose owning `Rc` was released during a teardown. The
    /// outermost `Drop` drains this queue in a loop, so tearing down a deeply
    /// nested value never recurses.
    static PENDING_DROPS: RefCell<Vec<Rc<GcObj>>> = const { RefCell::new(Vec::new()) };
    /// Whether a `Drop` on this thread is already draining the queue. Nested
    /// drops only enqueue their children and return.
    static DRAINING: Cell<bool> = const { Cell::new(false) };
}

#[derive(Debug)]
pub struct ClosureData {
    pub proto: Rc<FunctionProto>,
    pub upvalues: Vec<Rc<GcObj>>,
}

#[derive(Debug)]
pub struct UpvalueData {
    /// Index into the VM stack while open; `None` once closed.
    pub open: Option<usize>,
    pub closed: Value,
}

#[derive(Debug)]
pub enum GcObj {
    Array(RefCell<Vec<Value>>),
    Object(RefCell<Vec<(Rc<str>, Value)>>),
    Closure(RefCell<ClosureData>),
    Upvalue(RefCell<UpvalueData>),
}

impl GcObj {
    /// Move this object's children into `pending`, leaving the fields empty so
    /// the compiler-generated drop glue for them is trivial.
    fn detach_children(&self, pending: &mut Vec<Rc<GcObj>>) {
        match self {
            GcObj::Array(items) => {
                for value in items.borrow_mut().drain(..) {
                    queue_value(value, pending);
                }
            }
            GcObj::Object(pairs) => {
                for (_, value) in pairs.borrow_mut().drain(..) {
                    queue_value(value, pending);
                }
            }
            GcObj::Closure(data) => pending.append(&mut data.borrow_mut().upvalues),
            GcObj::Upvalue(data) => {
                let closed = std::mem::take(&mut data.borrow_mut().closed);
                queue_value(closed, pending);
            }
        }
    }
}

impl Drop for GcObj {
    fn drop(&mut self) {
        // Detach the children: the pending queue owns them from here, so the
        // compiler-generated drop glue for the fields is trivial.
        let queued = PENDING_DROPS.try_with(|pending| {
            self.detach_children(&mut pending.borrow_mut());
        });
        if queued.is_err() {
            // The thread-local queue is already being destroyed (thread
            // exit): fall back to the ordinary recursive drop glue.
            return;
        }
        match DRAINING.try_with(|draining| draining.replace(true)) {
            Ok(true) => {
                // An outer Drop on this thread is already draining: the
                // children were queued and it will pick them up.
                return;
            }
            Ok(false) => {}
            Err(_) => {
                // Thread exit destroyed DRAINING but not PENDING_DROPS (the
                // order is unspecified). Leaving the children in the queue
                // would let PENDING_DROPS' destructor drop them recursively,
                // so drain it here. No DRAINING marker is left to stop a
                // nested fallback, hence only childless objects are dropped
                // inside the loop: detaching first keeps the teardown
                // iterative.
                let mut detached = Vec::new();
                while let Ok(Some(child)) =
                    PENDING_DROPS.try_with(|pending| pending.borrow_mut().pop())
                {
                    if Rc::strong_count(&child) > 1 {
                        // Another owner keeps it alive: dropping our handle
                        // does not run its Drop (and must not clear fields).
                        drop(child);
                        continue;
                    }
                    if PENDING_DROPS
                        .try_with(|pending| child.detach_children(&mut pending.borrow_mut()))
                        .is_err()
                    {
                        // The queue died mid-drain; the rest falls back to
                        // recursive glue like the early return above.
                        drop(child);
                        break;
                    }
                    detached.push(child);
                }
                drop(detached);
                return;
            }
        }
        struct DrainGuard;
        impl Drop for DrainGuard {
            fn drop(&mut self) {
                let _ = DRAINING.try_with(|draining| draining.set(false));
            }
        }
        let _guard = DrainGuard;
        // Each popped child may itself queue grandchildren (its Drop sees
        // DRAINING set and returns), so the queue is drained to exhaustion
        // without growing the stack.
        while let Ok(Some(child)) = PENDING_DROPS.try_with(|pending| pending.borrow_mut().pop()) {
            drop(child);
        }
    }
}

fn queue_value(value: Value, pending: &mut Vec<Rc<GcObj>>) {
    if let Value::Obj(child) = value {
        pending.push(child);
    }
}

/// Heap owning all tracked objects. It is deliberately not `Clone`: one heap
/// per VM.
pub struct Heap {
    objects: RefCell<Vec<Weak<GcObj>>>,
    live: Cell<usize>,
    next_gc: Cell<usize>,
    stress: bool,
}

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap {
    pub fn new() -> Self {
        let stress = std::env::var("KORVEX_GC_STRESS").is_ok_and(|v| v == "1");
        Self {
            objects: RefCell::new(Vec::new()),
            live: Cell::new(0),
            next_gc: Cell::new(INITIAL_GC_THRESHOLD),
            stress,
        }
    }

    fn track(&self, rc: &Rc<GcObj>) -> Rc<GcObj> {
        self.objects.borrow_mut().push(Rc::downgrade(rc));
        self.live.set(self.live.get() + 1);
        rc.clone()
    }

    pub fn alloc_array(&self, items: Vec<Value>) -> Value {
        let rc = Rc::new(GcObj::Array(RefCell::new(items)));
        Value::Obj(self.track(&rc))
    }

    pub fn alloc_object(&self, pairs: Vec<(Rc<str>, Value)>) -> Value {
        let rc = Rc::new(GcObj::Object(RefCell::new(pairs)));
        Value::Obj(self.track(&rc))
    }

    pub fn alloc_closure(&self, data: ClosureData) -> Rc<GcObj> {
        let rc = Rc::new(GcObj::Closure(RefCell::new(data)));
        self.track(&rc)
    }

    pub fn alloc_upvalue(&self, data: UpvalueData) -> Rc<GcObj> {
        let rc = Rc::new(GcObj::Upvalue(RefCell::new(data)));
        self.track(&rc)
    }

    /// Whether a collection should run at the next safe point.
    pub fn should_collect(&self) -> bool {
        self.stress || self.live.get() >= self.next_gc.get()
    }

    /// Number of tracked objects that are still alive (used by tests).
    pub fn live_count(&self) -> usize {
        self.objects
            .borrow()
            .iter()
            .filter(|w| w.upgrade().is_some())
            .count()
    }

    /// Mark from `roots`, then break the cycles of everything unmarked.
    pub fn collect(&self, roots: &[Value]) {
        let mut marked: HashSet<usize> = HashSet::new();
        let mut worklist: Vec<Rc<GcObj>> = Vec::new();

        for root in roots {
            push_value(root, &mut marked, &mut worklist);
        }

        while let Some(obj) = worklist.pop() {
            match &*obj {
                GcObj::Array(items) => {
                    for value in items.borrow().iter() {
                        push_value(value, &mut marked, &mut worklist);
                    }
                }
                GcObj::Object(pairs) => {
                    for (_, value) in pairs.borrow().iter() {
                        push_value(value, &mut marked, &mut worklist);
                    }
                }
                GcObj::Closure(data) => {
                    for upvalue in data.borrow().upvalues.iter() {
                        if marked.insert(obj_id(upvalue)) {
                            worklist.push(upvalue.clone());
                        }
                    }
                }
                GcObj::Upvalue(data) => {
                    let data = data.borrow();
                    if data.open.is_none() {
                        push_value(&data.closed, &mut marked, &mut worklist);
                    }
                }
            }
        }

        let mut objects = self.objects.borrow_mut();
        let mut live = 0usize;
        objects.retain(|weak| {
            let Some(rc) = weak.upgrade() else {
                return false;
            };
            if marked.contains(&obj_id(&rc)) {
                live += 1;
                return true;
            }
            match &*rc {
                GcObj::Array(items) => items.borrow_mut().clear(),
                GcObj::Object(pairs) => pairs.borrow_mut().clear(),
                GcObj::Closure(data) => data.borrow_mut().upvalues.clear(),
                GcObj::Upvalue(data) => {
                    let mut data = data.borrow_mut();
                    data.open = None;
                    data.closed = Value::Null;
                }
            }
            false
        });
        drop(objects);

        self.live.set(live);
        self.next_gc
            .set((live.saturating_mul(2)).max(INITIAL_GC_THRESHOLD));
    }
}

fn obj_id(rc: &Rc<GcObj>) -> usize {
    Rc::as_ptr(rc) as usize
}

fn push_value(value: &Value, marked: &mut HashSet<usize>, worklist: &mut Vec<Rc<GcObj>>) {
    if let Value::Obj(rc) = value
        && marked.insert(obj_id(rc))
    {
        worklist.push(rc.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_closure(heap: &Heap, upvalues: Vec<Rc<GcObj>>) -> Rc<GcObj> {
        heap.alloc_closure(ClosureData {
            proto: Rc::new(FunctionProto::empty("test")),
            upvalues,
        })
    }

    #[test]
    fn collects_acyclic_objects() {
        let heap = Heap::new();
        let arr = heap.alloc_array(vec![Value::Int(1)]);
        let weak = match &arr {
            Value::Obj(rc) => Rc::downgrade(rc),
            _ => unreachable!(),
        };
        drop(arr);
        heap.collect(&[]);
        assert!(weak.upgrade().is_none());
        assert_eq!(heap.live_count(), 0);
    }

    #[test]
    fn keeps_reachable_objects() {
        let heap = Heap::new();
        let arr = heap.alloc_array(vec![Value::Int(1)]);
        heap.collect(std::slice::from_ref(&arr));
        assert_eq!(heap.live_count(), 1);
        assert_eq!(crate::value::format_value(&arr), "[1]");
    }

    #[test]
    fn collects_closure_upvalue_cycles() {
        let heap = Heap::new();
        // array -> closure -> upvalue -> array
        let arr = heap.alloc_array(vec![]);
        let upvalue = heap.alloc_upvalue(UpvalueData {
            open: None,
            closed: arr.clone(),
        });
        let closure = empty_closure(&heap, vec![upvalue.clone()]);
        if let Value::Obj(obj) = &arr
            && let GcObj::Array(items) = &**obj
        {
            items.borrow_mut().push(Value::Obj(closure.clone()));
        }
        let weak_arr = match &arr {
            Value::Obj(rc) => Rc::downgrade(rc),
            _ => unreachable!(),
        };
        let weak_closure = Rc::downgrade(&closure);
        let weak_upvalue = Rc::downgrade(&upvalue);
        drop(arr);
        drop(closure);
        drop(upvalue);

        assert!(weak_arr.upgrade().is_some(), "cycle keeps itself alive");
        heap.collect(&[]);
        assert!(weak_arr.upgrade().is_none());
        assert!(weak_closure.upgrade().is_none());
        assert!(weak_upvalue.upgrade().is_none());
        assert_eq!(heap.live_count(), 0);
    }

    #[test]
    fn collects_self_referencing_array() {
        let heap = Heap::new();
        let arr = heap.alloc_array(vec![]);
        if let Value::Obj(obj) = &arr
            && let GcObj::Array(items) = &**obj
        {
            items.borrow_mut().push(arr.clone());
        }
        let weak = match &arr {
            Value::Obj(rc) => Rc::downgrade(rc),
            _ => unreachable!(),
        };
        drop(arr);
        heap.collect(&[]);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn deep_value_teardown_is_iterative() {
        // Dropping a 100,000-deep nested array must not recurse through the
        // stack. This runs in the ordinary (debug) test profile, where the
        // recursive drop used to abort around 30,000 levels.
        let heap = Heap::new();
        let mut value = Value::Int(0);
        for _ in 0..100_000 {
            value = heap.alloc_array(vec![value]);
        }
        drop(value);
        assert_eq!(heap.live_count(), 0);
    }

    #[test]
    fn collects_deep_cycle_through_pending_drops() {
        // A 50,000-deep array chain whose tail points back to the head through
        // a closure upvalue: one cycle only mark-sweep can break. Collection
        // clears fields while the iterative Drop drains the queue, so this
        // exercises the pending-drop path on a deep cycle without recursing.
        let heap = Heap::new();
        let head = heap.alloc_array(vec![]);
        let mut cursor = match &head {
            Value::Obj(rc) => rc.clone(),
            _ => unreachable!(),
        };
        for _ in 0..50_000 {
            let next = heap.alloc_array(vec![]);
            if let GcObj::Array(items) = &*cursor {
                items.borrow_mut().push(next.clone());
            }
            cursor = match next {
                Value::Obj(rc) => rc,
                _ => unreachable!(),
            };
        }
        let upvalue = heap.alloc_upvalue(UpvalueData {
            open: None,
            closed: head.clone(),
        });
        let closure = empty_closure(&heap, vec![upvalue]);
        if let GcObj::Array(items) = &*cursor {
            items.borrow_mut().push(Value::Obj(closure));
        }
        let weak_head = match &head {
            Value::Obj(rc) => Rc::downgrade(rc),
            _ => unreachable!(),
        };
        drop(cursor);
        drop(head);

        assert!(
            weak_head.upgrade().is_some(),
            "the cycle keeps itself alive"
        );
        heap.collect(&[]);
        assert!(weak_head.upgrade().is_none());
        assert_eq!(heap.live_count(), 0);
    }
}
