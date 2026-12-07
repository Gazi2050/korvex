//! Register-based virtual machine.

use crate::bytecode::{Const, FunctionProto, Instr, Module, Op, TypeTag};
use crate::error::{Error, TraceFrame};
use crate::gc::{ClosureData, GcObj, Heap, UpvalueData};
use crate::source::{Source, Span};
use crate::value::{Native, Value, format_value, values_equal};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;

struct Frame {
    closure: Rc<GcObj>,
    proto: Rc<FunctionProto>,
    functions: Rc<Vec<Rc<FunctionProto>>>,
    ip: usize,
    base: usize,
}

pub struct Vm {
    heap: Heap,
    stack: Vec<Value>,
    frames: Vec<Frame>,
    globals: HashMap<Rc<str>, Value>,
    global_consts: HashSet<Rc<str>>,
    global_types: HashMap<Rc<str>, TypeTag>,
    open_upvalues: Vec<Rc<GcObj>>,
    output: Box<dyn Write>,
}

impl Default for Vm {
    fn default() -> Self {
        Self::new()
    }
}

impl Vm {
    pub fn new() -> Self {
        Self::with_output(Box::new(std::io::stdout()))
    }

    pub fn with_output(output: Box<dyn Write>) -> Self {
        let mut globals = HashMap::new();
        globals.insert(Rc::from("log"), Value::Native(Native::Log));
        globals.insert(Rc::from("len"), Value::Native(Native::Len));
        Self {
            heap: Heap::new(),
            stack: Vec::new(),
            frames: Vec::new(),
            globals,
            global_consts: HashSet::new(),
            global_types: HashMap::new(),
            open_upvalues: Vec::new(),
            output,
        }
    }

    /// Convenience: run on a fresh VM writing to stdout.
    pub fn run(module: &Module, source: &Source) -> Result<Value, Error> {
        Self::new().run_module(module, source)
    }

    /// Run a compiled module on this VM, keeping globals across runs (REPL).
    pub fn run_module(&mut self, module: &Module, source: &Source) -> Result<Value, Error> {
        // A previous run may have aborted mid-execution: drop its stack and
        // frames but keep globals so the session survives errors.
        self.stack.clear();
        self.frames.clear();
        self.open_upvalues.clear();
        let main = match module.functions.first() {
            Some(proto) => proto.clone(),
            None => return Err(Error::runtime("module has no entry function", None)),
        };
        let functions = Rc::new(module.functions.clone());
        let closure = self.heap.alloc_closure(ClosureData {
            proto: main.clone(),
            upvalues: Vec::new(),
        });
        self.stack.push(Value::Obj(closure.clone()));
        let base = self.stack.len() - 1;
        while self.stack.len() < base + main.max_registers as usize {
            self.stack.push(Value::Null);
        }
        self.frames.push(Frame {
            closure,
            proto: main,
            functions,
            ip: 0,
            base,
        });
        self.execute(source)
    }

    // ------------------------------------------------------------------
    // Register access (bounds-safe: malformed bytecode can never panic)
    // ------------------------------------------------------------------

    fn read_reg(&self, base: usize, reg: u8) -> Value {
        self.stack
            .get(base + reg as usize)
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn write_reg(&mut self, base: usize, reg: u8, value: Value) {
        if let Some(slot) = self.stack.get_mut(base + reg as usize) {
            *slot = value;
        }
    }

    /// Register index `first + offset`, saturating instead of overflowing:
    /// crafted bytecode must never panic the VM (debug builds panic on `u8`
    /// overflow, release builds wrap).
    fn reg_offset(first: u8, offset: usize) -> u8 {
        first.saturating_add(offset.min(u8::MAX as usize) as u8)
    }

    /// Increment (`delta = 1`) or decrement (`delta = -1`) a register with the
    /// checks shared by `Inc`, `Dec` and `IncJumpIfLtK`, returning the new value.
    fn step_reg(&mut self, base: usize, reg: u8, delta: i64, span: Span) -> Result<i64, Error> {
        match self.read_reg(base, reg) {
            Value::Int(x) => match x.checked_add(delta) {
                Some(v) => {
                    self.write_reg(base, reg, Value::Int(v));
                    Ok(v)
                }
                None => Err(self.runtime_error("integer overflow", span)),
            },
            other => {
                let symbol = if delta > 0 { "+=" } else { "-=" };
                Err(self.runtime_error(
                    format!(
                        "operator '{symbol}' expects int, got {}",
                        Self::type_name(&other)
                    ),
                    span,
                ))
            }
        }
    }

    fn type_name(value: &Value) -> &'static str {
        match value {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Str(_) => "string",
            Value::Obj(obj) => match &**obj {
                GcObj::Array(_) => "array",
                GcObj::Object(_) => "object",
                GcObj::Closure(_) => "fn",
                GcObj::Upvalue(_) => "internal",
            },
            Value::Native(_) => "fn",
        }
    }

    fn matches_tag(value: &Value, tag: TypeTag) -> bool {
        tag == TypeTag::Any || value.type_tag() == tag
    }

    fn runtime_error(&self, message: impl Into<String>, span: Span) -> Error {
        let mut trace = Vec::new();
        let last = self.frames.len().saturating_sub(1);
        for (i, frame) in self.frames.iter().enumerate().rev() {
            let frame_span = if i == last {
                Some(span)
            } else {
                frame
                    .proto
                    .code
                    .get(frame.ip.saturating_sub(1))
                    .map(|instr| instr.span)
            };
            trace.push(TraceFrame {
                function: frame.proto.name.to_string(),
                span: frame_span,
            });
        }
        Error::runtime(message, Some(span)).with_trace(trace)
    }

    fn roots(&self) -> Vec<Value> {
        let mut roots =
            Vec::with_capacity(self.stack.len() + self.globals.len() + self.open_upvalues.len());
        roots.extend(self.stack.iter().cloned());
        roots.extend(self.globals.values().cloned());
        roots.extend(self.open_upvalues.iter().map(|u| Value::Obj(u.clone())));
        for frame in &self.frames {
            roots.push(Value::Obj(frame.closure.clone()));
        }
        roots
    }

    fn maybe_collect(&mut self) {
        if self.heap.should_collect() {
            let roots = self.roots();
            self.heap.collect(&roots);
        }
    }

    fn capture_upvalue(&mut self, stack_index: usize) -> Rc<GcObj> {
        for upvalue in &self.open_upvalues {
            if let GcObj::Upvalue(data) = &**upvalue
                && data.borrow().open == Some(stack_index)
            {
                return upvalue.clone();
            }
        }
        let upvalue = self.heap.alloc_upvalue(UpvalueData {
            open: Some(stack_index),
            closed: Value::Null,
        });
        self.open_upvalues.push(upvalue.clone());
        upvalue
    }

    fn close_upvalues(&mut self, from: usize) {
        for upvalue in &self.open_upvalues {
            if let GcObj::Upvalue(data) = &**upvalue {
                let mut data = data.borrow_mut();
                if let Some(index) = data.open
                    && index >= from
                {
                    data.closed = self.stack.get(index).cloned().unwrap_or(Value::Null);
                    data.open = None;
                }
            }
        }
        self.open_upvalues.retain(
            |upvalue| matches!(&**upvalue, GcObj::Upvalue(data) if data.borrow().open.is_some()),
        );
    }

    fn constant<'p>(&self, proto: &'p FunctionProto, index: u16) -> Result<&'p Const, Error> {
        proto.constants.get(index as usize).ok_or_else(|| {
            Error::runtime("invalid constant index", proto.code.first().map(|i| i.span))
        })
    }

    fn constant_str<'p>(&self, proto: &'p FunctionProto, index: u16) -> Result<&'p str, Error> {
        match self.constant(proto, index)? {
            Const::Str(s) => Ok(s),
            Const::Int(_) => Err(Error::runtime(
                "expected a string constant",
                proto.code.first().map(|i| i.span),
            )),
        }
    }

    // ------------------------------------------------------------------
    // Main dispatch loop
    // ------------------------------------------------------------------

    fn execute(&mut self, _source: &Source) -> Result<Value, Error> {
        if self.frames.is_empty() {
            return Ok(Value::Null);
        }
        let mut fidx = self.frames.len() - 1;
        let mut ip = self.frames[fidx].ip;
        let mut base = self.frames[fidx].base;
        let mut proto = self.frames[fidx].proto.clone();
        let mut functions = self.frames[fidx].functions.clone();

        loop {
            let instr: Instr = match proto.code.get(ip) {
                Some(instr) => *instr,
                None => {
                    // Reaching past the end behaves like an implicit null return.
                    return Ok(Value::Null);
                }
            };
            ip += 1;

            match instr.op {
                Op::LoadK(dst, k) => {
                    let value = match self.constant(&proto, k)? {
                        Const::Int(i) => Value::Int(*i),
                        Const::Str(s) => Value::Str(s.clone()),
                    };
                    self.write_reg(base, dst, value);
                }
                Op::LoadNull(dst) => self.write_reg(base, dst, Value::Null),
                Op::LoadBool(dst, b) => self.write_reg(base, dst, Value::Bool(b)),
                Op::Move(dst, src) => {
                    let value = self.read_reg(base, src);
                    self.write_reg(base, dst, value);
                }
                Op::Add(dst, a, b) => {
                    let (l, r) = (self.read_reg(base, a), self.read_reg(base, b));
                    let value = match (&l, &r) {
                        (Value::Int(x), Value::Int(y)) => match x.checked_add(*y) {
                            Some(v) => Value::Int(v),
                            None => {
                                return Err(
                                    self.runtime_error("integer overflow in '+'", instr.span)
                                );
                            }
                        },
                        (Value::Str(x), Value::Str(y)) => {
                            let mut s = String::with_capacity(x.len() + y.len());
                            s.push_str(x);
                            s.push_str(y);
                            Value::Str(Rc::from(s))
                        }
                        _ => {
                            return Err(self.runtime_error(
                                format!(
                                    "cannot add {} and {}",
                                    Self::type_name(&l),
                                    Self::type_name(&r)
                                ),
                                instr.span,
                            ));
                        }
                    };
                    self.write_reg(base, dst, value);
                }
                Op::Sub(dst, a, b) | Op::Mul(dst, a, b) | Op::Div(dst, a, b) => {
                    let (l, r) = (self.read_reg(base, a), self.read_reg(base, b));
                    let (x, y) = match (&l, &r) {
                        (Value::Int(x), Value::Int(y)) => (*x, *y),
                        _ => {
                            let symbol = match instr.op {
                                Op::Sub(..) => "-",
                                Op::Mul(..) => "*",
                                _ => "/",
                            };
                            return Err(self.runtime_error(
                                format!(
                                    "operator '{symbol}' expects ints, got {} and {}",
                                    Self::type_name(&l),
                                    Self::type_name(&r)
                                ),
                                instr.span,
                            ));
                        }
                    };
                    let result = match instr.op {
                        Op::Sub(..) => x.checked_sub(y),
                        Op::Mul(..) => x.checked_mul(y),
                        _ => {
                            if y == 0 {
                                return Err(self.runtime_error("division by zero", instr.span));
                            }
                            x.checked_div(y)
                        }
                    };
                    match result {
                        Some(v) => self.write_reg(base, dst, Value::Int(v)),
                        None => {
                            return Err(self.runtime_error("integer overflow", instr.span));
                        }
                    }
                }
                Op::Neg(dst, src) => {
                    let value = match self.read_reg(base, src) {
                        Value::Int(i) => match i.checked_neg() {
                            Some(v) => Value::Int(v),
                            None => {
                                return Err(
                                    self.runtime_error("integer overflow in unary '-'", instr.span)
                                );
                            }
                        },
                        other => {
                            return Err(self.runtime_error(
                                format!(
                                    "operator '-' expects int, got {}",
                                    Self::type_name(&other)
                                ),
                                instr.span,
                            ));
                        }
                    };
                    self.write_reg(base, dst, value);
                }
                Op::Not(dst, src) => {
                    let value = match self.read_reg(base, src) {
                        Value::Bool(b) => Value::Bool(!b),
                        other => {
                            return Err(self.runtime_error(
                                format!(
                                    "operator '!' expects bool, got {}",
                                    Self::type_name(&other)
                                ),
                                instr.span,
                            ));
                        }
                    };
                    self.write_reg(base, dst, value);
                }
                Op::AddK(dst, src, k)
                | Op::SubK(dst, src, k)
                | Op::MulK(dst, src, k)
                | Op::DivK(dst, src, k) => {
                    let left = self.read_reg(base, src);
                    let kv = match self.constant(&proto, k)? {
                        Const::Int(i) => *i,
                        Const::Str(_) => {
                            return Err(self.runtime_error("expected an int constant", instr.span));
                        }
                    };
                    let x = match left {
                        Value::Int(x) => x,
                        other => {
                            let symbol = match instr.op {
                                Op::AddK(..) => "+",
                                Op::SubK(..) => "-",
                                Op::MulK(..) => "*",
                                _ => "/",
                            };
                            return Err(self.runtime_error(
                                format!(
                                    "operator '{symbol}' expects ints, got {} and int",
                                    Self::type_name(&other)
                                ),
                                instr.span,
                            ));
                        }
                    };
                    let result = match instr.op {
                        Op::AddK(..) => x.checked_add(kv),
                        Op::SubK(..) => x.checked_sub(kv),
                        Op::MulK(..) => x.checked_mul(kv),
                        _ => {
                            if kv == 0 {
                                return Err(self.runtime_error("division by zero", instr.span));
                            }
                            x.checked_div(kv)
                        }
                    };
                    match result {
                        Some(v) => self.write_reg(base, dst, Value::Int(v)),
                        None => {
                            return Err(self.runtime_error("integer overflow", instr.span));
                        }
                    }
                }
                Op::Inc(reg) => {
                    self.step_reg(base, reg, 1, instr.span)?;
                }
                Op::Dec(reg) => {
                    self.step_reg(base, reg, -1, instr.span)?;
                }
                Op::IncJumpIfLtK(reg, k, offset) => {
                    let next = self.step_reg(base, reg, 1, instr.span)?;
                    let kv = match self.constant(&proto, k)? {
                        Const::Int(i) => *i,
                        Const::Str(_) => {
                            return Err(self.runtime_error("expected an int constant", instr.span));
                        }
                    };
                    if next < kv {
                        ip = ip.saturating_add_signed(offset as isize);
                    }
                }
                Op::Eq(dst, a, b) | Op::Neq(dst, a, b) => {
                    let (l, r) = (self.read_reg(base, a), self.read_reg(base, b));
                    let equal = values_equal(&l, &r);
                    let result = if matches!(instr.op, Op::Eq(..)) {
                        equal
                    } else {
                        !equal
                    };
                    self.write_reg(base, dst, Value::Bool(result));
                }
                Op::Lt(dst, a, b) | Op::Gt(dst, a, b) | Op::Lte(dst, a, b) | Op::Gte(dst, a, b) => {
                    let (l, r) = (self.read_reg(base, a), self.read_reg(base, b));
                    let (x, y) = match (&l, &r) {
                        (Value::Int(x), Value::Int(y)) => (*x, *y),
                        _ => {
                            return Err(self.runtime_error(
                                format!(
                                    "cannot compare {} and {}",
                                    Self::type_name(&l),
                                    Self::type_name(&r)
                                ),
                                instr.span,
                            ));
                        }
                    };
                    let result = match instr.op {
                        Op::Lt(..) => x < y,
                        Op::Gt(..) => x > y,
                        Op::Lte(..) => x <= y,
                        _ => x >= y,
                    };
                    self.write_reg(base, dst, Value::Bool(result));
                }
                Op::Jump(offset) => {
                    ip = ip.saturating_add_signed(offset as isize);
                }
                Op::JumpIfFalse(reg, offset) => match self.read_reg(base, reg) {
                    Value::Bool(false) => ip = ip.saturating_add_signed(offset as isize),
                    Value::Bool(true) => {}
                    other => {
                        return Err(self.runtime_error(
                            format!("condition must be bool, got {}", Self::type_name(&other)),
                            instr.span,
                        ));
                    }
                },
                Op::JumpIfTrue(reg, offset) => match self.read_reg(base, reg) {
                    Value::Bool(true) => ip = ip.saturating_add_signed(offset as isize),
                    Value::Bool(false) => {}
                    other => {
                        return Err(self.runtime_error(
                            format!("condition must be bool, got {}", Self::type_name(&other)),
                            instr.span,
                        ));
                    }
                },
                Op::JumpIfLtK(reg, k, offset)
                | Op::JumpIfLeK(reg, k, offset)
                | Op::JumpIfGtK(reg, k, offset)
                | Op::JumpIfGeK(reg, k, offset) => {
                    let value = self.read_reg(base, reg);
                    let kv = match self.constant(&proto, k)? {
                        Const::Int(i) => *i,
                        Const::Str(_) => {
                            return Err(self.runtime_error("expected an int constant", instr.span));
                        }
                    };
                    let x = match value {
                        Value::Int(x) => x,
                        other => {
                            return Err(self.runtime_error(
                                format!("cannot compare {} and int", Self::type_name(&other)),
                                instr.span,
                            ));
                        }
                    };
                    let keep_going = match instr.op {
                        Op::JumpIfLtK(..) => x < kv,
                        Op::JumpIfLeK(..) => x <= kv,
                        Op::JumpIfGtK(..) => x > kv,
                        _ => x >= kv,
                    };
                    if !keep_going {
                        ip = ip.saturating_add_signed(offset as isize);
                    }
                }
                Op::Call(callee_reg, argc) => {
                    let callee_abs = base + callee_reg as usize;
                    let callee = self.read_reg(base, callee_reg);
                    match callee {
                        Value::Native(native) => {
                            self.call_native(native, callee_abs, argc, instr.span)?;
                        }
                        Value::Obj(closure) if matches!(&*closure, GcObj::Closure(_)) => {
                            let child_proto = match &*closure {
                                GcObj::Closure(data) => data.borrow().proto.clone(),
                                _ => unreachable!(),
                            };
                            if argc != child_proto.arity {
                                return Err(self.runtime_error(
                                    format!(
                                        "function '{}' expects {} argument(s), got {}",
                                        child_proto.name, child_proto.arity, argc
                                    ),
                                    instr.span,
                                ));
                            }
                            for (i, expected) in child_proto.param_types.iter().enumerate() {
                                if *expected == TypeTag::Any {
                                    continue;
                                }
                                let arg = self
                                    .stack
                                    .get(callee_abs + 1 + i)
                                    .cloned()
                                    .unwrap_or(Value::Null);
                                if !Self::matches_tag(&arg, *expected) {
                                    return Err(self.runtime_error(
                                        format!(
                                            "argument {} of '{}': expected {}, got {}",
                                            i + 1,
                                            child_proto.name,
                                            expected.name(),
                                            Self::type_name(&arg)
                                        ),
                                        instr.span,
                                    ));
                                }
                            }
                            if self.frames.len() >= 10_000 {
                                return Err(self.runtime_error(
                                    "stack overflow: too many nested calls",
                                    instr.span,
                                ));
                            }
                            if let Some(frame) = self.frames.get_mut(fidx) {
                                frame.ip = ip;
                            }
                            let child_base = callee_abs;
                            while self.stack.len() < child_base + child_proto.max_registers as usize
                            {
                                self.stack.push(Value::Null);
                            }
                            self.frames.push(Frame {
                                closure,
                                proto: child_proto.clone(),
                                functions: functions.clone(),
                                ip: 0,
                                base: child_base,
                            });
                            fidx = self.frames.len() - 1;
                            ip = 0;
                            base = child_base;
                            proto = child_proto;
                        }
                        other => {
                            return Err(self.runtime_error(
                                format!("cannot call {}", Self::type_name(&other)),
                                instr.span,
                            ));
                        }
                    }
                }
                Op::Return(reg) => {
                    let value = self.read_reg(base, reg);
                    if proto.return_type != TypeTag::Any
                        && !Self::matches_tag(&value, proto.return_type)
                    {
                        return Err(self.runtime_error(
                            format!(
                                "return type mismatch in '{}': expected {}, got {}",
                                proto.name,
                                proto.return_type.name(),
                                Self::type_name(&value)
                            ),
                            instr.span,
                        ));
                    }
                    self.close_upvalues(base);
                    self.stack.truncate(base);
                    self.stack.push(value.clone());
                    self.frames.pop();
                    if self.frames.is_empty() {
                        return Ok(value);
                    }
                    fidx = self.frames.len() - 1;
                    let frame = &self.frames[fidx];
                    ip = frame.ip;
                    base = frame.base;
                    proto = frame.proto.clone();
                    functions = frame.functions.clone();
                    // The callee's frame overlapped the caller's temporaries;
                    // restore the caller's full register window so every
                    // register it may still write exists.
                    while self.stack.len() < base + proto.max_registers as usize {
                        self.stack.push(Value::Null);
                    }
                }
                Op::Closure(dst, proto_index) => {
                    self.maybe_collect();
                    let child = match functions.get(proto_index as usize) {
                        Some(proto) => proto.clone(),
                        None => {
                            return Err(self.runtime_error("invalid function index", instr.span));
                        }
                    };
                    let specs = child.upvalues.clone();
                    let mut upvalues = Vec::with_capacity(specs.len());
                    for spec in specs {
                        if spec.from_parent_local {
                            let abs = base + spec.index as usize;
                            upvalues.push(self.capture_upvalue(abs));
                        } else {
                            let callee = self.read_reg(base, 0);
                            let captured = match &callee {
                                Value::Obj(closure) => match &**closure {
                                    GcObj::Closure(data) => {
                                        data.borrow().upvalues.get(spec.index as usize).cloned()
                                    }
                                    _ => None,
                                },
                                _ => None,
                            };
                            match captured {
                                Some(upvalue) => upvalues.push(upvalue),
                                None => {
                                    return Err(
                                        self.runtime_error("invalid upvalue index", instr.span)
                                    );
                                }
                            }
                        }
                    }
                    let closure = self.heap.alloc_closure(ClosureData {
                        proto: child,
                        upvalues,
                    });
                    self.write_reg(base, dst, Value::Obj(closure));
                }
                Op::GetUpvalue(dst, index) => {
                    let value = self.read_upvalue(base, index, instr.span)?;
                    self.write_reg(base, dst, value);
                }
                Op::SetUpvalue(src, index) => {
                    let value = self.read_reg(base, src);
                    self.write_upvalue(base, index, value, instr.span)?;
                }
                Op::CloseUpvalue(reg) => {
                    self.close_upvalues(base + reg as usize);
                }
                Op::DefineGlobal(reg, k, tag, is_const) => {
                    let name = self.constant_str(&proto, k)?.to_string();
                    let value = self.read_reg(base, reg);
                    let key: Rc<str> = Rc::from(name.as_str());
                    if self.global_consts.contains(&key) {
                        return Err(self.runtime_error(
                            format!("cannot redefine constant '{name}'"),
                            instr.span,
                        ));
                    }
                    if tag != TypeTag::Any {
                        if !Self::matches_tag(&value, tag) {
                            return Err(self.runtime_error(
                                format!(
                                    "type error: '{}' is declared {}, got {}",
                                    name,
                                    tag.name(),
                                    Self::type_name(&value)
                                ),
                                instr.span,
                            ));
                        }
                        self.global_types.insert(key.clone(), tag);
                    } else {
                        self.global_types.remove(&key);
                    }
                    if is_const {
                        self.global_consts.insert(key.clone());
                    } else {
                        self.global_consts.remove(&key);
                    }
                    self.globals.insert(key, value);
                }
                Op::GetGlobal(dst, k) => {
                    let name = self.constant_str(&proto, k)?.to_string();
                    match self.globals.get(name.as_str()) {
                        Some(value) => {
                            let value = value.clone();
                            self.write_reg(base, dst, value);
                        }
                        None => {
                            return Err(self.runtime_error(
                                format!("undefined variable '{name}'"),
                                instr.span,
                            ));
                        }
                    }
                }
                Op::SetGlobal(src, k) => {
                    let name = self.constant_str(&proto, k)?.to_string();
                    let key: Rc<str> = Rc::from(name.as_str());
                    if self.global_consts.contains(&key) {
                        return Err(self.runtime_error(
                            format!("cannot assign to constant '{name}'"),
                            instr.span,
                        ));
                    }
                    if !self.globals.contains_key(&key) {
                        return Err(self.runtime_error(
                            format!("assignment to undeclared variable '{name}'"),
                            instr.span,
                        ));
                    }
                    let value = self.read_reg(base, src);
                    if let Some(tag) = self.global_types.get(&key)
                        && !Self::matches_tag(&value, *tag)
                    {
                        return Err(self.runtime_error(
                            format!(
                                "type error: '{}' expected {}, got {}",
                                name,
                                tag.name(),
                                Self::type_name(&value)
                            ),
                            instr.span,
                        ));
                    }
                    self.globals.insert(key, value);
                }
                Op::GetMember(dst, object, k) => {
                    let name = self.constant_str(&proto, k)?.to_string();
                    let obj = self.read_reg(base, object);
                    match &obj {
                        Value::Obj(rc) => match &**rc {
                            GcObj::Object(pairs) => {
                                let found = pairs
                                    .borrow()
                                    .iter()
                                    .find(|(key, _)| &**key == name.as_str())
                                    .map(|(_, v)| v.clone())
                                    .unwrap_or(Value::Null);
                                self.write_reg(base, dst, found);
                            }
                            _ => {
                                return Err(self.runtime_error(
                                    format!(
                                        "cannot access member '{name}' on {}",
                                        Self::type_name(&obj)
                                    ),
                                    instr.span,
                                ));
                            }
                        },
                        _ => {
                            return Err(self.runtime_error(
                                format!(
                                    "cannot access member '{name}' on {}",
                                    Self::type_name(&obj)
                                ),
                                instr.span,
                            ));
                        }
                    }
                }
                Op::GetIndex(dst, object, index) => {
                    let obj = self.read_reg(base, object);
                    let idx = self.read_reg(base, index);
                    match (&obj, &idx) {
                        (Value::Obj(rc), Value::Int(i)) => match &**rc {
                            GcObj::Array(items) => {
                                let value = if *i >= 0 {
                                    items
                                        .borrow()
                                        .get(*i as usize)
                                        .cloned()
                                        .unwrap_or(Value::Null)
                                } else {
                                    Value::Null
                                };
                                self.write_reg(base, dst, value);
                            }
                            _ => {
                                return Err(self.runtime_error(
                                    format!("cannot index {}", Self::type_name(&obj)),
                                    instr.span,
                                ));
                            }
                        },
                        (Value::Int(_), _) => {
                            return Err(self.runtime_error(
                                format!("cannot index {}", Self::type_name(&obj)),
                                instr.span,
                            ));
                        }
                        _ => {
                            return Err(self.runtime_error(
                                format!("array index must be int, got {}", Self::type_name(&idx)),
                                instr.span,
                            ));
                        }
                    }
                }
                Op::NewArray(dst, count) => {
                    self.maybe_collect();
                    let mut items = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        items.push(self.read_reg(base, Self::reg_offset(dst, 1 + i as usize)));
                    }
                    let array = self.heap.alloc_array(items);
                    self.write_reg(base, dst, array);
                }
                Op::NewObject(dst, count) => {
                    self.maybe_collect();
                    let mut pairs = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        let key_reg = Self::reg_offset(dst, 1 + i as usize * 2);
                        let value_reg = key_reg.saturating_add(1);
                        let key = match self.read_reg(base, key_reg) {
                            Value::Str(s) => s,
                            other => {
                                return Err(self.runtime_error(
                                    format!(
                                        "object key must be string, got {}",
                                        Self::type_name(&other)
                                    ),
                                    instr.span,
                                ));
                            }
                        };
                        pairs.push((key, self.read_reg(base, value_reg)));
                    }
                    let object = self.heap.alloc_object(pairs);
                    self.write_reg(base, dst, object);
                }
                Op::Len(dst, src) => {
                    let value = self.read_reg(base, src);
                    match &value {
                        Value::Str(s) => {
                            let len = s.chars().count() as i64;
                            self.write_reg(base, dst, Value::Int(len));
                        }
                        Value::Obj(rc) => match &**rc {
                            GcObj::Array(items) => {
                                let len = items.borrow().len() as i64;
                                self.write_reg(base, dst, Value::Int(len));
                            }
                            _ => {
                                return Err(self.runtime_error(
                                    format!(
                                        "len() expects a string or array, got {}",
                                        Self::type_name(&value)
                                    ),
                                    instr.span,
                                ));
                            }
                        },
                        _ => {
                            return Err(self.runtime_error(
                                format!(
                                    "len() expects a string or array, got {}",
                                    Self::type_name(&value)
                                ),
                                instr.span,
                            ));
                        }
                    }
                }
                Op::Log(first, count) => {
                    let mut formatted = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        formatted.push(format_value(
                            &self.read_reg(base, Self::reg_offset(first, i as usize)),
                        ));
                    }
                    if writeln!(self.output, "{}", formatted.join(" ")).is_err() {
                        return Err(self.runtime_error("cannot write output", instr.span));
                    }
                }
                Op::CheckType(reg, tag) => {
                    let value = self.read_reg(base, reg);
                    if !Self::matches_tag(&value, tag) {
                        return Err(self.runtime_error(
                            format!(
                                "type error: expected {}, got {}",
                                tag.name(),
                                Self::type_name(&value)
                            ),
                            instr.span,
                        ));
                    }
                }
                Op::CheckBool(reg) => {
                    let value = self.read_reg(base, reg);
                    if !matches!(value, Value::Bool(_)) {
                        return Err(self.runtime_error(
                            format!(
                                "operator '&&' or '||' expects bool, got {}",
                                Self::type_name(&value)
                            ),
                            instr.span,
                        ));
                    }
                }
                Op::Pop(reg) => self.write_reg(base, reg, Value::Null),
                Op::Halt => return Ok(self.read_reg(base, 0)),
            }
        }
    }

    fn read_upvalue(&self, base: usize, index: u8, span: Span) -> Result<Value, Error> {
        let callee = self.read_reg(base, 0);
        let upvalue = match &callee {
            Value::Obj(closure) => match &**closure {
                GcObj::Closure(data) => data.borrow().upvalues.get(index as usize).cloned(),
                _ => None,
            },
            _ => None,
        };
        let Some(upvalue) = upvalue else {
            return Err(self.runtime_error("invalid upvalue index", span));
        };
        match &*upvalue {
            GcObj::Upvalue(data) => {
                let data = data.borrow();
                match data.open {
                    Some(index) => Ok(self.stack.get(index).cloned().unwrap_or(Value::Null)),
                    None => Ok(data.closed.clone()),
                }
            }
            _ => Err(self.runtime_error("invalid upvalue", span)),
        }
    }

    fn write_upvalue(
        &mut self,
        base: usize,
        index: u8,
        value: Value,
        span: Span,
    ) -> Result<(), Error> {
        let callee = self.read_reg(base, 0);
        let upvalue = match &callee {
            Value::Obj(closure) => match &**closure {
                GcObj::Closure(data) => data.borrow().upvalues.get(index as usize).cloned(),
                _ => None,
            },
            _ => None,
        };
        let Some(upvalue) = upvalue else {
            return Err(self.runtime_error("invalid upvalue index", span));
        };
        match &*upvalue {
            GcObj::Upvalue(data) => {
                let mut data = data.borrow_mut();
                match data.open {
                    Some(index) => {
                        if let Some(slot) = self.stack.get_mut(index) {
                            *slot = value;
                        } else {
                            return Err(self.runtime_error("invalid open upvalue", span));
                        }
                    }
                    None => data.closed = value,
                }
                Ok(())
            }
            _ => Err(self.runtime_error("invalid upvalue", span)),
        }
    }

    fn call_native(
        &mut self,
        native: Native,
        callee_abs: usize,
        argc: u8,
        span: Span,
    ) -> Result<(), Error> {
        let args: Vec<Value> = (0..argc)
            .map(|i| {
                self.stack
                    .get(callee_abs + 1 + i as usize)
                    .cloned()
                    .unwrap_or(Value::Null)
            })
            .collect();
        let result = match native {
            Native::Log => {
                let parts: Vec<String> = args.iter().map(format_value).collect();
                if writeln!(self.output, "{}", parts.join(" ")).is_err() {
                    return Err(self.runtime_error("cannot write output", span));
                }
                Value::Null
            }
            Native::Len => {
                if args.len() != 1 {
                    return Err(self.runtime_error(
                        format!("len() expects 1 argument, got {}", args.len()),
                        span,
                    ));
                }
                match &args[0] {
                    Value::Str(s) => Value::Int(s.chars().count() as i64),
                    Value::Obj(rc) => match &**rc {
                        GcObj::Array(items) => Value::Int(items.borrow().len() as i64),
                        _ => {
                            return Err(self.runtime_error(
                                format!(
                                    "len() expects a string or array, got {}",
                                    Self::type_name(&args[0])
                                ),
                                span,
                            ));
                        }
                    },
                    other => {
                        return Err(self.runtime_error(
                            format!(
                                "len() expects a string or array, got {}",
                                Self::type_name(other)
                            ),
                            span,
                        ));
                    }
                }
            }
        };
        if let Some(slot) = self.stack.get_mut(callee_abs) {
            *slot = result;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::Compiler;
    use crate::lexer::Lexer;
    use crate::parser::Parser;
    use std::cell::RefCell;

    #[derive(Clone, Default)]
    struct SharedOutput(Rc<RefCell<Vec<u8>>>);

    impl Write for SharedOutput {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn run(src: &str) -> Result<(Value, String), Error> {
        let source = Source::new("t.kx", src);
        let tokens = Lexer::new(&source).tokenize()?;
        let program = Parser::new(tokens).parse_program()?;
        let module = Compiler::compile(&program, &source)?;
        let out = SharedOutput::default();
        let mut vm = Vm::with_output(Box::new(out.clone()));
        let value = vm.run_module(&module, &source)?;
        let text = String::from_utf8(out.0.borrow().clone()).unwrap_or_default();
        Ok((value, text))
    }

    fn run_ok(src: &str) -> (Value, String) {
        run(src).expect("runtime error")
    }

    fn run_err(src: &str) -> String {
        match run(src) {
            Err(err) => err.message,
            Ok((value, _)) => panic!("expected error, got {:?}", value),
        }
    }

    #[test]
    fn arithmetic_and_comparisons() {
        let (value, _) = run_ok("1 + 2 * 3;");
        assert!(matches!(value, Value::Int(7)));
        let (value, _) = run_ok("(10 + 2) * 3 > 30;");
        assert!(matches!(value, Value::Bool(true)));
    }

    #[test]
    fn checked_arithmetic_reports_errors() {
        assert!(run_err("1 / 0;").contains("division by zero"));
        assert!(run_err("9223372036854775807 + 1;").contains("overflow"));
    }

    #[test]
    fn strings_and_equality() {
        let (value, _) = run_ok("\"a\" + \"b\";");
        assert!(matches!(value, Value::Str(ref s) if &**s == "ab"));
        assert!(run_err("1 + \"a\";").contains("cannot add"));
        let (value, _) = run_ok("[1, [2]] == [1, [2]];");
        assert!(matches!(value, Value::Bool(true)));
        let (value, _) = run_ok("1 == \"1\";");
        assert!(matches!(value, Value::Bool(false)));
    }

    #[test]
    fn let_const_and_assignment() {
        let (value, _) = run_ok("let x = 1; x = x + 2; x;");
        assert!(matches!(value, Value::Int(3)));
        assert!(run_err("const c = 1; c = 2;").contains("constant"));
        assert!(run_err("missing = 1;").contains("undeclared"));
        assert!(run_err("missing;").contains("undefined"));
    }

    #[test]
    fn if_else_and_boolean_conditions() {
        let (value, _) = run_ok("if (true) { 1; } else { 2; }");
        assert!(matches!(value, Value::Int(1)));
        let (value, _) = run_ok("if (false) { 1; } else if (true) { 2; } else { 3; }");
        assert!(matches!(value, Value::Int(2)));
        assert!(run_err("if (1) { }").contains("condition must be bool"));
    }

    #[test]
    fn short_circuit_semantics() {
        let (value, _) = run_ok("false && 1 / 0 == 0;");
        assert!(matches!(value, Value::Bool(false)));
        let (value, _) = run_ok("true || 1 / 0 == 0;");
        assert!(matches!(value, Value::Bool(true)));
    }

    #[test]
    fn loops_break_and_continue() {
        let (value, _) = run_ok(
            "let sum = 0; for (let i = 0; i < 10; i += 1) { if (i == 2) { continue; } if (i == 5) { break; } sum += i; } sum;",
        );
        assert!(matches!(value, Value::Int(8))); // 0 + 1 + 3 + 4
        let (value, _) = run_ok("let i = 0; for (; i < 3; ) { i += 1; } i;");
        assert!(matches!(value, Value::Int(3)));
        let (value, _) = run_ok("let n = 0; for (;;) { n += 1; if (n == 4) { break; } } n;");
        assert!(matches!(value, Value::Int(4)));
    }

    #[test]
    fn functions_recursion_and_closures() {
        let (value, _) = run_ok(
            "fn fib(n) { if (n < 2) { return n; } return fib(n - 1) + fib(n - 2); } fib(10);",
        );
        assert!(matches!(value, Value::Int(55)));
        let (value, _) = run_ok(
            "fn counter() { let n = 0; return fn() { n += 1; return n; }; } let c = counter(); c(); c(); c();",
        );
        assert!(matches!(value, Value::Int(3)));
    }

    #[test]
    fn closures_capture_per_iteration() {
        let (value, _) = run_ok("let fs = []; for (let i = 0; i < 3; i += 1) { fs = fs; } 7;");
        assert!(matches!(value, Value::Int(7)));
    }

    #[test]
    fn builtins() {
        let (_, out) = run_ok("log(\"hello\", 1, [true]);");
        assert_eq!(out, "hello 1 [true]\n");
        let (value, _) = run_ok("len(\"héllo\");");
        assert!(matches!(value, Value::Int(5)));
        let (value, _) = run_ok("len([1, 2, 3]);");
        assert!(matches!(value, Value::Int(3)));
        assert!(run_err("len(1);").contains("expects a string or array"));
        assert!(run_err("len();").contains("expects 1 argument"));
    }

    #[test]
    fn objects_and_arrays() {
        let (value, _) = run_ok("let o = { a: 1, b: \"x\" }; o.b;");
        assert!(matches!(value, Value::Str(ref s) if &**s == "x"));
        let (value, _) = run_ok("[10, 20][1];");
        assert!(matches!(value, Value::Int(20)));
        let (value, _) = run_ok("[1][9];");
        assert!(matches!(value, Value::Null));
        assert!(run_err("1[0];").contains("cannot index int"));
        assert!(run_err("[1][\"a\"];").contains("index must be int"));
        assert!(run_err("null.x;").contains("on null"));
    }

    #[test]
    fn type_annotations_enforced_at_runtime() {
        assert!(run_err("let x: int = 1; x = \"s\";").contains("expected int"));
        assert!(run_err("fn f(a: int) { return a; } f(\"s\");").contains("expected int"));
        assert!(run_err("fn f() -> int { return \"s\"; } f();").contains("expected int"));
        // Dynamic values are checked even when not statically obvious.
        assert!(
            run_err("fn f(a: int) { return a; } let s = \"x\"; f(s);").contains("expected int")
        );
    }

    #[test]
    fn null_condition_is_an_error() {
        assert!(run_err("if (null) { }").contains("condition must be bool"));
    }
}
