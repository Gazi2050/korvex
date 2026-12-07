//! Runtime values, formatting and equality.

use crate::bytecode::TypeTag;
use crate::gc::GcObj;
use std::rc::Rc;

/// Maximum nesting depth for formatting and structural equality, so cyclic
/// or absurdly nested data can never overflow the stack.
pub const MAX_VALUE_DEPTH: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Native {
    Log,
    Len,
}

#[derive(Debug, Clone, Default)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Str(Rc<str>),
    Obj(Rc<GcObj>),
    Native(Native),
}

impl Value {
    pub fn type_tag(&self) -> TypeTag {
        match self {
            Value::Null => TypeTag::Null,
            Value::Bool(_) => TypeTag::Bool,
            Value::Int(_) => TypeTag::Int,
            Value::Str(_) => TypeTag::Str,
            Value::Obj(obj) => match &**obj {
                GcObj::Array(_) => TypeTag::Array,
                GcObj::Object(_) => TypeTag::Object,
                GcObj::Closure(_) => TypeTag::Fn,
                GcObj::Upvalue(_) => TypeTag::Any,
            },
            Value::Native(_) => TypeTag::Fn,
        }
    }
}

fn format_inner(value: &Value, depth: usize) -> String {
    if depth > MAX_VALUE_DEPTH {
        return "...".to_string();
    }
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Str(s) => s.to_string(),
        Value::Native(n) => match n {
            Native::Log => "<builtin log>".to_string(),
            Native::Len => "<builtin len>".to_string(),
        },
        Value::Obj(obj) => match &**obj {
            GcObj::Array(items) => {
                let items = items.borrow();
                let parts: Vec<String> = items.iter().map(|v| format_inner(v, depth + 1)).collect();
                format!("[{}]", parts.join(", "))
            }
            GcObj::Object(pairs) => {
                let pairs = pairs.borrow();
                let parts: Vec<String> = pairs
                    .iter()
                    .map(|(k, v)| {
                        let rendered = match v {
                            Value::Str(s) => format!("\"{s}\""),
                            other => format_inner(other, depth + 1),
                        };
                        format!("{k}: {rendered}")
                    })
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
            GcObj::Closure(data) => format!("<fn {}>", data.borrow().proto.name),
            GcObj::Upvalue(_) => "<upvalue>".to_string(),
        },
    }
}

/// Human-readable rendering used by `log` and the REPL.
pub fn format_value(value: &Value) -> String {
    format_inner(value, 0)
}

fn equal_inner(a: &Value, b: &Value, depth: usize) -> bool {
    if depth > MAX_VALUE_DEPTH {
        return false;
    }
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Native(x), Value::Native(y)) => x == y,
        (Value::Obj(x), Value::Obj(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            match (&**x, &**y) {
                (GcObj::Array(xs), GcObj::Array(ys)) => {
                    let xs = xs.borrow();
                    let ys = ys.borrow();
                    xs.len() == ys.len()
                        && xs
                            .iter()
                            .zip(ys.iter())
                            .all(|(x, y)| equal_inner(x, y, depth + 1))
                }
                (GcObj::Object(xs), GcObj::Object(ys)) => {
                    let xs = xs.borrow();
                    let ys = ys.borrow();
                    xs.len() == ys.len()
                        && xs.iter().all(|(k, v)| {
                            ys.iter()
                                .find(|(k2, _)| k == k2)
                                .is_some_and(|(_, v2)| equal_inner(v, v2, depth + 1))
                        })
                }
                (GcObj::Closure(_), GcObj::Closure(_)) => false, // identity handled above
                (GcObj::Upvalue(_), GcObj::Upvalue(_)) => false,
                _ => false,
            }
        }
        _ => false,
    }
}

/// Structural equality: primitives by value, arrays and objects by contents,
/// functions by identity. Never panics, even on cyclic data.
pub fn values_equal(a: &Value, b: &Value) -> bool {
    equal_inner(a, b, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gc::Heap;

    #[test]
    fn formats_scalars() {
        assert_eq!(format_value(&Value::Null), "null");
        assert_eq!(format_value(&Value::Bool(true)), "true");
        assert_eq!(format_value(&Value::Int(-3)), "-3");
        assert_eq!(format_value(&Value::Str(Rc::from("hé"))), "hé");
    }

    #[test]
    fn formats_containers() {
        let heap = Heap::new();
        let arr = heap.alloc_array(vec![Value::Int(1), Value::Str(Rc::from("a"))]);
        assert_eq!(format_value(&arr), "[1, a]");
        let obj = heap.alloc_object(vec![
            (Rc::from("b"), Value::Str(Rc::from("x"))),
            (Rc::from("a"), Value::Int(2)),
        ]);
        assert_eq!(format_value(&obj), "{b: \"x\", a: 2}");
    }

    #[test]
    fn equality_is_structural() {
        let heap = Heap::new();
        let a = heap.alloc_array(vec![Value::Int(1), Value::Int(2)]);
        let b = heap.alloc_array(vec![Value::Int(1), Value::Int(2)]);
        let c = heap.alloc_array(vec![Value::Int(1)]);
        assert!(values_equal(&a, &b));
        assert!(!values_equal(&a, &c));
        assert!(!values_equal(&Value::Int(1), &Value::Str(Rc::from("1"))));
    }

    #[test]
    fn deep_nesting_is_truncated_not_overflowed() {
        let heap = Heap::new();
        let mut value = Value::Int(1);
        for _ in 0..1100 {
            value = heap.alloc_array(vec![value]);
        }
        let text = format_value(&value);
        assert!(text.contains("..."));
        assert!(text.len() < 200_000);
    }

    #[test]
    fn equality_handles_cycles() {
        let heap = Heap::new();
        let a = heap.alloc_array(vec![]);
        if let Value::Obj(obj) = &a
            && let GcObj::Array(items) = &**obj
        {
            items.borrow_mut().push(a.clone());
        }
        // Comparing a cyclic value with itself terminates (identity check).
        assert!(values_equal(&a, &a));
        let b = heap.alloc_array(vec![]);
        if let Value::Obj(obj) = &b
            && let GcObj::Array(items) = &**obj
        {
            items.borrow_mut().push(b.clone());
        }
        // Two distinct cycles terminate via the depth limit.
        assert!(!values_equal(&a, &b));
    }
}
