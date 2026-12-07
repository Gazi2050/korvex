//! Bytecode: instructions, constants, function prototypes and the disassembler.

use crate::source::Span;
use std::rc::Rc;

/// Runtime type tags used by type annotations and `CheckType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeTag {
    Any,
    Int,
    Str,
    Bool,
    Array,
    Object,
    Fn,
    Null,
}

impl TypeTag {
    pub fn name(self) -> &'static str {
        match self {
            TypeTag::Any => "any",
            TypeTag::Int => "int",
            TypeTag::Str => "string",
            TypeTag::Bool => "bool",
            TypeTag::Array => "array",
            TypeTag::Object => "object",
            TypeTag::Fn => "fn",
            TypeTag::Null => "null",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Const {
    Int(i64),
    Str(Rc<str>),
}

impl Const {
    pub fn describe(&self) -> String {
        match self {
            Const::Int(i) => i.to_string(),
            Const::Str(s) => format!("\"{s}\""),
        }
    }
}

/// One captured variable: either a local of the enclosing function or an
/// upvalue of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpvalueSpec {
    pub index: u8,
    pub from_parent_local: bool,
    pub type_tag: TypeTag,
    pub is_const: bool,
}

/// A single instruction with the source location that produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instr {
    pub op: Op,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    // Loads
    LoadK(u8, u16),
    LoadNull(u8),
    LoadBool(u8, bool),
    Move(u8, u8),

    // Arithmetic (checked at runtime)
    Add(u8, u8, u8),
    Sub(u8, u8, u8),
    Mul(u8, u8, u8),
    Div(u8, u8, u8),
    AddK(u8, u8, u16),
    SubK(u8, u8, u16),
    MulK(u8, u8, u16),
    DivK(u8, u8, u16),
    Inc(u8),
    Dec(u8),
    Neg(u8, u8),
    Not(u8, u8),

    // Comparison
    Eq(u8, u8, u8),
    Neq(u8, u8, u8),
    Lt(u8, u8, u8),
    Gt(u8, u8, u8),
    Lte(u8, u8, u8),
    Gte(u8, u8, u8),

    // Control flow
    Jump(i32),
    JumpIfFalse(u8, i32),
    JumpIfTrue(u8, i32),
    JumpIfLtK(u8, u16, i32),
    JumpIfLeK(u8, u16, i32),
    JumpIfGtK(u8, u16, i32),
    JumpIfGeK(u8, u16, i32),
    /// Fused counting-loop step: `reg += 1`, then jump if `reg < k`.
    IncJumpIfLtK(u8, u16, i32),

    // Functions
    Call(u8, u8),
    Return(u8),
    Closure(u8, u16),
    GetUpvalue(u8, u8),
    SetUpvalue(u8, u8),
    CloseUpvalue(u8),

    // Globals
    DefineGlobal(u8, u16, TypeTag, bool),
    GetGlobal(u8, u16),
    SetGlobal(u8, u16),

    // Containers
    GetMember(u8, u8, u16),
    GetIndex(u8, u8, u8),
    NewArray(u8, u16),
    NewObject(u8, u16),
    Len(u8, u8),

    // Builtins / checks
    Log(u8, u8),
    CheckType(u8, TypeTag),
    /// The register must hold a `bool` (right operand of `&&`/`||`).
    CheckBool(u8),

    Pop(u8),
    Halt,
}

#[derive(Debug)]
pub struct FunctionProto {
    pub name: Rc<str>,
    pub arity: u8,
    pub max_registers: u8,
    pub code: Vec<Instr>,
    pub constants: Vec<Const>,
    pub upvalues: Vec<UpvalueSpec>,
    pub param_types: Vec<TypeTag>,
    pub return_type: TypeTag,
}

impl FunctionProto {
    pub fn empty(name: &str) -> Self {
        Self {
            name: Rc::from(name),
            arity: 0,
            max_registers: 1,
            code: Vec::new(),
            constants: Vec::new(),
            upvalues: Vec::new(),
            param_types: Vec::new(),
            return_type: TypeTag::Any,
        }
    }
}

/// A compiled program: `functions[0]` is the entry point.
#[derive(Debug)]
pub struct Module {
    pub functions: Vec<Rc<FunctionProto>>,
}

impl Module {
    pub fn main(&self) -> &Rc<FunctionProto> {
        &self.functions[0]
    }
}

/// Human-readable disassembly, used by tests and `korvex emit --disasm`.
pub fn disassemble(module: &Module) -> String {
    let mut out = String::new();
    for (i, function) in module.functions.iter().enumerate() {
        out.push_str(&format!(
            "== fn {i} '{}' arity={} regs={} ==\n",
            function.name, function.arity, function.max_registers
        ));
        for (k, c) in function.constants.iter().enumerate() {
            out.push_str(&format!("  const {k}: {}\n", c.describe()));
        }
        for (ip, instr) in function.code.iter().enumerate() {
            out.push_str(&format!("  {ip:04} {:?}\n", instr.op));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disassemble_shape() {
        let mut proto = FunctionProto::empty("main");
        proto.code.push(Instr {
            op: Op::LoadK(0, 0),
            span: Span::new(0, 1),
        });
        proto.code.push(Instr {
            op: Op::Halt,
            span: Span::new(1, 2),
        });
        proto.constants.push(Const::Int(42));
        let module = Module {
            functions: vec![Rc::new(proto)],
        };
        let text = disassemble(&module);
        assert!(text.contains("== fn 0 'main'"));
        assert!(text.contains("const 0: 42"));
        assert!(text.contains("LoadK(0, 0)"));
        assert!(text.contains("Halt"));
    }

    #[test]
    fn type_tag_names() {
        assert_eq!(TypeTag::Str.name(), "string");
        assert_eq!(TypeTag::Fn.name(), "fn");
    }
}
