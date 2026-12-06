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
}
