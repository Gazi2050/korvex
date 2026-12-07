//! Binary serialization of compiled modules (`.kxb` files).
//!
//! Format: `KXB1` magic, a version, then functions. Every length is
//! validated against the remaining input, so corrupt or truncated input
//! yields an error instead of a panic or a huge allocation.

use crate::bytecode::{Const, FunctionProto, Instr, Module, Op, TypeTag, UpvalueSpec};
use crate::error::Error;
use crate::source::Span;
use std::rc::Rc;

pub const MAGIC: &[u8; 4] = b"KXB1";
/// Bytecode format version. Opcode tags are additive: a new instruction gets a
/// fresh number and old bytecode keeps decoding, so this only needs a bump for
/// a breaking change to the wire format. An older reader rejects an unknown
/// opcode with a clean load error, never a panic.
pub const VERSION: u16 = 1;

// ----------------------------------------------------------------------
// Writer
// ----------------------------------------------------------------------

#[derive(Default)]
struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn string(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
    }
}

// ----------------------------------------------------------------------
// Reader
// ----------------------------------------------------------------------

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

fn truncated() -> Error {
    Error::load("truncated bytecode")
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(n).ok_or_else(truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or_else(truncated)?;
        self.pos = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn i32(&mut self) -> Result<i32, Error> {
        Ok(self.u32()? as i32)
    }
    fn i64(&mut self) -> Result<i64, Error> {
        Ok(self.u64()? as i64)
    }
    fn string(&mut self) -> Result<String, Error> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| Error::load("invalid UTF-8 in bytecode"))
    }
    /// A count that must not exceed what the remaining input could hold.
    fn count(&mut self, min_entry_bytes: usize) -> Result<usize, Error> {
        let count = self.u32()? as usize;
        let remaining = self.bytes.len().saturating_sub(self.pos);
        let possible = remaining.checked_div(min_entry_bytes.max(1)).unwrap_or(0);
        if count > possible {
            return Err(Error::load("bytecode count exceeds input size"));
        }
        Ok(count)
    }
    fn done(&self) -> bool {
        self.pos == self.bytes.len()
    }
}

// ----------------------------------------------------------------------
// Type tags
// ----------------------------------------------------------------------

fn tag_u8(tag: TypeTag) -> u8 {
    match tag {
        TypeTag::Any => 0,
        TypeTag::Int => 1,
        TypeTag::Str => 2,
        TypeTag::Bool => 3,
        TypeTag::Array => 4,
        TypeTag::Object => 5,
        TypeTag::Fn => 6,
        TypeTag::Null => 7,
    }
}

fn tag_from(v: u8) -> Result<TypeTag, Error> {
    Ok(match v {
        0 => TypeTag::Any,
        1 => TypeTag::Int,
        2 => TypeTag::Str,
        3 => TypeTag::Bool,
        4 => TypeTag::Array,
        5 => TypeTag::Object,
        6 => TypeTag::Fn,
        7 => TypeTag::Null,
        _ => return Err(Error::load("invalid type tag")),
    })
}

// ----------------------------------------------------------------------
// Instructions
// ----------------------------------------------------------------------

fn encode_op(w: &mut Writer, op: Op) {
    match op {
        Op::LoadK(a, b) => {
            w.u8(0);
            w.u8(a);
            w.u16(b);
        }
        Op::LoadNull(a) => {
            w.u8(1);
            w.u8(a);
        }
        Op::LoadBool(a, b) => {
            w.u8(2);
            w.u8(a);
            w.u8(b as u8);
        }
        Op::Move(a, b) => {
            w.u8(3);
            w.u8(a);
            w.u8(b);
        }
        Op::Add(a, b, c) => encode3(w, 4, a, b, c),
        Op::Sub(a, b, c) => encode3(w, 5, a, b, c),
        Op::Mul(a, b, c) => encode3(w, 6, a, b, c),
        Op::Div(a, b, c) => encode3(w, 7, a, b, c),
        Op::AddK(a, b, c) => encode2k(w, 8, a, b, c),
        Op::SubK(a, b, c) => encode2k(w, 9, a, b, c),
        Op::MulK(a, b, c) => encode2k(w, 10, a, b, c),
        Op::DivK(a, b, c) => encode2k(w, 11, a, b, c),
        Op::Inc(a) => {
            w.u8(12);
            w.u8(a);
        }
        Op::Dec(a) => {
            w.u8(13);
            w.u8(a);
        }
        Op::Neg(a, b) => encode2(w, 14, a, b),
        Op::Not(a, b) => encode2(w, 15, a, b),
        Op::Eq(a, b, c) => encode3(w, 16, a, b, c),
        Op::Neq(a, b, c) => encode3(w, 17, a, b, c),
        Op::Lt(a, b, c) => encode3(w, 18, a, b, c),
        Op::Gt(a, b, c) => encode3(w, 19, a, b, c),
        Op::Lte(a, b, c) => encode3(w, 20, a, b, c),
        Op::Gte(a, b, c) => encode3(w, 21, a, b, c),
        Op::Jump(a) => {
            w.u8(22);
            w.i32(a);
        }
        Op::JumpIfFalse(a, b) => encode1j(w, 23, a, b),
        Op::JumpIfTrue(a, b) => encode1j(w, 24, a, b),
        Op::JumpIfLtK(a, b, c) => encode2kj(w, 25, a, b, c),
        Op::JumpIfLeK(a, b, c) => encode2kj(w, 26, a, b, c),
        Op::JumpIfGtK(a, b, c) => encode2kj(w, 27, a, b, c),
        Op::JumpIfGeK(a, b, c) => encode2kj(w, 28, a, b, c),
        Op::Call(a, b) => encode2(w, 29, a, b),
        Op::Return(a) => {
            w.u8(30);
            w.u8(a);
        }
        Op::Closure(a, b) => encode2k(w, 31, a, 0, b),
        Op::GetUpvalue(a, b) => encode2(w, 32, a, b),
        Op::SetUpvalue(a, b) => encode2(w, 33, a, b),
        Op::CloseUpvalue(a) => {
            w.u8(34);
            w.u8(a);
        }
        Op::DefineGlobal(a, b, tag, is_const) => {
            w.u8(35);
            w.u8(a);
            w.u16(b);
            w.u8(tag_u8(tag));
            w.u8(is_const as u8);
        }
        Op::GetGlobal(a, b) => encode2k(w, 36, a, 0, b),
        Op::SetGlobal(a, b) => encode2k(w, 37, a, 0, b),
        Op::GetMember(a, b, c) => encode2k(w, 38, a, b, c),
        Op::GetIndex(a, b, c) => encode3(w, 39, a, b, c),
        Op::NewArray(a, b) => encode2k(w, 40, a, 0, b),
        Op::NewObject(a, b) => encode2k(w, 41, a, 0, b),
        Op::Len(a, b) => encode2(w, 42, a, b),
        Op::Log(a, b) => encode2(w, 43, a, b),
        Op::CheckType(a, tag) => {
            w.u8(44);
            w.u8(a);
            w.u8(tag_u8(tag));
        }
        Op::Pop(a) => {
            w.u8(45);
            w.u8(a);
        }
        Op::Halt => w.u8(46),
        Op::IncJumpIfLtK(a, b, c) => encode2kj(w, 47, a, b, c),
        Op::CheckBool(a) => {
            w.u8(48);
            w.u8(a);
        }
    }
}

fn encode2(w: &mut Writer, tag: u8, a: u8, b: u8) {
    w.u8(tag);
    w.u8(a);
    w.u8(b);
}

fn encode3(w: &mut Writer, tag: u8, a: u8, b: u8, c: u8) {
    w.u8(tag);
    w.u8(a);
    w.u8(b);
    w.u8(c);
}

fn encode2k(w: &mut Writer, tag: u8, a: u8, b: u8, k: u16) {
    w.u8(tag);
    w.u8(a);
    w.u8(b);
    w.u16(k);
}

fn encode1j(w: &mut Writer, tag: u8, a: u8, offset: i32) {
    w.u8(tag);
    w.u8(a);
    w.i32(offset);
}

fn encode2kj(w: &mut Writer, tag: u8, a: u8, k: u16, offset: i32) {
    w.u8(tag);
    w.u8(a);
    w.u16(k);
    w.i32(offset);
}

fn decode_op(r: &mut Reader<'_>) -> Result<Op, Error> {
    Ok(match r.u8()? {
        0 => Op::LoadK(r.u8()?, r.u16()?),
        1 => Op::LoadNull(r.u8()?),
        2 => Op::LoadBool(r.u8()?, r.u8()? != 0),
        3 => Op::Move(r.u8()?, r.u8()?),
        4 => Op::Add(r.u8()?, r.u8()?, r.u8()?),
        5 => Op::Sub(r.u8()?, r.u8()?, r.u8()?),
        6 => Op::Mul(r.u8()?, r.u8()?, r.u8()?),
        7 => Op::Div(r.u8()?, r.u8()?, r.u8()?),
        8 => Op::AddK(r.u8()?, r.u8()?, r.u16()?),
        9 => Op::SubK(r.u8()?, r.u8()?, r.u16()?),
        10 => Op::MulK(r.u8()?, r.u8()?, r.u16()?),
        11 => Op::DivK(r.u8()?, r.u8()?, r.u16()?),
        12 => Op::Inc(r.u8()?),
        13 => Op::Dec(r.u8()?),
        14 => Op::Neg(r.u8()?, r.u8()?),
        15 => Op::Not(r.u8()?, r.u8()?),
        16 => Op::Eq(r.u8()?, r.u8()?, r.u8()?),
        17 => Op::Neq(r.u8()?, r.u8()?, r.u8()?),
        18 => Op::Lt(r.u8()?, r.u8()?, r.u8()?),
        19 => Op::Gt(r.u8()?, r.u8()?, r.u8()?),
        20 => Op::Lte(r.u8()?, r.u8()?, r.u8()?),
        21 => Op::Gte(r.u8()?, r.u8()?, r.u8()?),
        22 => Op::Jump(r.i32()?),
        23 => Op::JumpIfFalse(r.u8()?, r.i32()?),
        24 => Op::JumpIfTrue(r.u8()?, r.i32()?),
        25 => Op::JumpIfLtK(r.u8()?, r.u16()?, r.i32()?),
        26 => Op::JumpIfLeK(r.u8()?, r.u16()?, r.i32()?),
        27 => Op::JumpIfGtK(r.u8()?, r.u16()?, r.i32()?),
        28 => Op::JumpIfGeK(r.u8()?, r.u16()?, r.i32()?),
        29 => Op::Call(r.u8()?, r.u8()?),
        30 => Op::Return(r.u8()?),
        31 => {
            let a = r.u8()?;
            let _unused = r.u8()?;
            Op::Closure(a, r.u16()?)
        }
        32 => Op::GetUpvalue(r.u8()?, r.u8()?),
        33 => Op::SetUpvalue(r.u8()?, r.u8()?),
        34 => Op::CloseUpvalue(r.u8()?),
        35 => {
            let a = r.u8()?;
            let b = r.u16()?;
            let tag = tag_from(r.u8()?)?;
            Op::DefineGlobal(a, b, tag, r.u8()? != 0)
        }
        36 => {
            let a = r.u8()?;
            let _unused = r.u8()?;
            Op::GetGlobal(a, r.u16()?)
        }
        37 => {
            let a = r.u8()?;
            let _unused = r.u8()?;
            Op::SetGlobal(a, r.u16()?)
        }
        38 => Op::GetMember(r.u8()?, r.u8()?, r.u16()?),
        39 => Op::GetIndex(r.u8()?, r.u8()?, r.u8()?),
        40 => {
            let a = r.u8()?;
            let _unused = r.u8()?;
            Op::NewArray(a, r.u16()?)
        }
        41 => {
            let a = r.u8()?;
            let _unused = r.u8()?;
            Op::NewObject(a, r.u16()?)
        }
        42 => Op::Len(r.u8()?, r.u8()?),
        43 => Op::Log(r.u8()?, r.u8()?),
        44 => Op::CheckType(r.u8()?, tag_from(r.u8()?)?),
        45 => Op::Pop(r.u8()?),
        46 => Op::Halt,
        47 => Op::IncJumpIfLtK(r.u8()?, r.u16()?, r.i32()?),
        48 => Op::CheckBool(r.u8()?),
        other => return Err(Error::load(format!("unknown opcode {other}"))),
    })
}

// ----------------------------------------------------------------------
// Module encoding
// ----------------------------------------------------------------------

fn encode_constant(w: &mut Writer, c: &Const) {
    match c {
        Const::Int(i) => {
            w.u8(0);
            w.i64(*i);
        }
        Const::Str(s) => {
            w.u8(1);
            w.string(s);
        }
    }
}

fn decode_constant(r: &mut Reader<'_>) -> Result<Const, Error> {
    Ok(match r.u8()? {
        0 => Const::Int(r.i64()?),
        1 => Const::Str(Rc::from(r.string()?.as_str())),
        _ => return Err(Error::load("invalid constant tag")),
    })
}

fn encode_proto(w: &mut Writer, proto: &FunctionProto) {
    w.string(&proto.name);
    w.u8(proto.arity);
    w.u8(proto.max_registers);
    w.u8(tag_u8(proto.return_type));

    w.u32(proto.param_types.len() as u32);
    for tag in &proto.param_types {
        w.u8(tag_u8(*tag));
    }

    w.u32(proto.constants.len() as u32);
    for c in &proto.constants {
        encode_constant(w, c);
    }

    w.u32(proto.upvalues.len() as u32);
    for uv in &proto.upvalues {
        w.u8(uv.index);
        w.u8(uv.from_parent_local as u8);
        w.u8(tag_u8(uv.type_tag));
        w.u8(uv.is_const as u8);
    }

    w.u32(proto.code.len() as u32);
    for instr in &proto.code {
        encode_op(w, instr.op);
        w.u32(instr.span.start as u32);
        w.u32(instr.span.end as u32);
    }
}

fn decode_proto(r: &mut Reader<'_>) -> Result<FunctionProto, Error> {
    let name = r.string()?;
    let arity = r.u8()?;
    let max_registers = r.u8()?;
    let return_type = tag_from(r.u8()?)?;

    let param_count = r.count(1)?;
    let mut param_types = Vec::with_capacity(param_count);
    for _ in 0..param_count {
        param_types.push(tag_from(r.u8()?)?);
    }

    let const_count = r.count(1)?;
    let mut constants = Vec::with_capacity(const_count);
    for _ in 0..const_count {
        constants.push(decode_constant(r)?);
    }

    let upvalue_count = r.count(4)?;
    let mut upvalues = Vec::with_capacity(upvalue_count);
    for _ in 0..upvalue_count {
        upvalues.push(UpvalueSpec {
            index: r.u8()?,
            from_parent_local: r.u8()? != 0,
            type_tag: tag_from(r.u8()?)?,
            is_const: r.u8()? != 0,
        });
    }

    let code_count = r.count(8)?;
    let mut code = Vec::with_capacity(code_count);
    for _ in 0..code_count {
        let op = decode_op(r)?;
        let start = r.u32()? as usize;
        let end = r.u32()? as usize;
        code.push(Instr {
            op,
            span: Span::new(start, end),
        });
    }

    Ok(FunctionProto {
        name: Rc::from(name.as_str()),
        arity,
        max_registers,
        code,
        constants,
        upvalues,
        param_types,
        return_type,
    })
}

pub fn serialize(module: &Module) -> Vec<u8> {
    let mut w = Writer::default();
    w.buf.extend_from_slice(MAGIC);
    w.u16(VERSION);

    let main = module.functions.first();
    // Function 0 is always the entry point; encode the list in order.
    w.u32(module.functions.len() as u32);
    for proto in &module.functions {
        encode_proto(&mut w, proto);
    }
    debug_assert!(main.is_some());
    w.buf
}

pub fn deserialize(bytes: &[u8]) -> Result<Module, Error> {
    let mut r = Reader { bytes, pos: 0 };
    let magic = r.take(4)?;
    if magic != MAGIC {
        return Err(Error::load("not a Korvex bytecode file"));
    }
    let version = r.u16()?;
    if version != VERSION {
        return Err(Error::load(format!(
            "unsupported bytecode version {version} (expected {VERSION})"
        )));
    }
    let count = r.count(1)?;
    if count == 0 {
        return Err(Error::load("bytecode contains no functions"));
    }
    let mut functions = Vec::with_capacity(count);
    for _ in 0..count {
        functions.push(Rc::new(decode_proto(&mut r)?));
    }
    if !r.done() {
        return Err(Error::load("trailing bytes after bytecode"));
    }
    Ok(Module { functions })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::Compiler;
    use crate::lexer::Lexer;
    use crate::parser::Parser;
    use crate::source::Source;

    fn compile(src: &str) -> Module {
        let source = Source::new("t.kx", src);
        let tokens = Lexer::new(&source).tokenize().unwrap();
        let program = Parser::new(tokens).parse_program().unwrap();
        Compiler::compile(&program, &source).unwrap()
    }

    fn assert_round_trip(src: &str) {
        let module = compile(src);
        let bytes = serialize(&module);
        let decoded = deserialize(&bytes).expect("deserialize");
        assert_eq!(module.functions.len(), decoded.functions.len());
        for (a, b) in module.functions.iter().zip(decoded.functions.iter()) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.arity, b.arity);
            assert_eq!(a.max_registers, b.max_registers);
            assert_eq!(a.return_type, b.return_type);
            assert_eq!(a.param_types, b.param_types);
            assert_eq!(a.upvalues, b.upvalues);
            assert_eq!(a.constants, b.constants);
            assert_eq!(a.code, b.code);
        }
        // And the decoded module actually runs.
        let source = Source::new("t.kx", src);
        crate::vm::Vm::run(&decoded, &source).expect("decoded module runs");
    }

    #[test]
    fn round_trips() {
        assert_round_trip("log(1 + 2);");
        assert_round_trip(
            "fn fib(n) { if (n < 2) { return n; } return fib(n - 1) + fib(n - 2); } fib(10);",
        );
        assert_round_trip(
            "const o = { a: [1, \"x\"], b: fn(q: int) -> int { return q * 2; } }; log(o.b(21));",
        );
    }

    #[test]
    fn round_trips_fused_counting_loop() {
        let src = "let sum = 0; for (let i = 0; i < 10; i += 1) { sum += i; } log(sum);";
        let module = compile(src);
        assert!(
            module.functions[0]
                .code
                .iter()
                .any(|instr| matches!(instr.op, Op::IncJumpIfLtK(..))),
            "expected the counting loop to fuse"
        );
        assert_round_trip(src);
    }

    #[test]
    fn round_trips_logical_operand_checks() {
        let src = "log(true && 1 == 1, false || 1 == 2);";
        let module = compile(src);
        assert!(
            module.functions[0]
                .code
                .iter()
                .any(|instr| matches!(instr.op, Op::CheckBool(..))),
            "expected a CheckBool instruction"
        );
        assert_round_trip(src);
    }

    #[test]
    fn rejects_garbage() {
        assert!(deserialize(b"").is_err());
        assert!(deserialize(b"nope").is_err());
        assert!(deserialize(b"KXB1\x01\x00").is_err());
    }

    #[test]
    fn rejects_truncation_and_corruption() {
        let module = compile("fn f(a, b) { let x = [a, b]; return x[0] + x[1]; } log(f(1, 2));");
        let bytes = serialize(&module);
        for cut in 0..bytes.len() {
            assert!(
                deserialize(&bytes[..cut]).is_err(),
                "truncation at {cut} accepted"
            );
        }
        // Flipping single bytes must never panic (it may decode to garbage,
        // which is fine: the VM is bounds-safe).
        for i in 0..bytes.len() {
            let mut corrupted = bytes.clone();
            corrupted[i] ^= 0xFF;
            let _ = deserialize(&corrupted);
        }
    }
}
