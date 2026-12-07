//! Bytecode compiler: AST -> register-based bytecode.
//!
//! Registers are allocated stack-style: locals live in the lowest registers,
//! temporaries above them. Each function reserves register 0 for its own
//! closure, parameters occupy registers 1..=arity.

use crate::ast::{AssignOp, BinaryOp, Block, Expr, Ident, Stmt, TypeName, UnaryOp};
use crate::bytecode::{Const, FunctionProto, Instr, Module, Op, TypeTag, UpvalueSpec};
use crate::error::Error;
use crate::interner::Interner;
use crate::source::{Source, Span};
use std::rc::Rc;

const MAX_REGISTERS: u8 = 255;

fn type_tag(ty: TypeName) -> TypeTag {
    match ty {
        TypeName::Any => TypeTag::Any,
        TypeName::Int => TypeTag::Int,
        TypeName::Str => TypeTag::Str,
        TypeName::Bool => TypeTag::Bool,
        TypeName::Array => TypeTag::Array,
        TypeName::Object => TypeTag::Object,
        TypeName::Fn => TypeTag::Fn,
        TypeName::Null => TypeTag::Null,
    }
}

/// The statically known type of an expression, when it is obvious.
fn static_type(expr: &Expr) -> Option<TypeTag> {
    match expr {
        Expr::Int { .. } => Some(TypeTag::Int),
        Expr::Str { .. } => Some(TypeTag::Str),
        Expr::Bool { .. } => Some(TypeTag::Bool),
        Expr::Null { .. } => Some(TypeTag::Null),
        Expr::Array { .. } => Some(TypeTag::Array),
        Expr::Object { .. } => Some(TypeTag::Object),
        Expr::Function { .. } => Some(TypeTag::Fn),
        Expr::Unary {
            op: UnaryOp::Neg, ..
        } => Some(TypeTag::Int),
        Expr::Unary {
            op: UnaryOp::Not, ..
        } => Some(TypeTag::Bool),
        Expr::Binary {
            op, left, right, ..
        } => match op {
            BinaryOp::Add => match (static_type(left), static_type(right)) {
                (Some(TypeTag::Int), Some(TypeTag::Int)) => Some(TypeTag::Int),
                (Some(TypeTag::Str), Some(TypeTag::Str)) => Some(TypeTag::Str),
                _ => None,
            },
            BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div => Some(TypeTag::Int),
            BinaryOp::Eq
            | BinaryOp::Neq
            | BinaryOp::Lt
            | BinaryOp::Gt
            | BinaryOp::Lte
            | BinaryOp::Gte
            | BinaryOp::And
            | BinaryOp::Or => Some(TypeTag::Bool),
        },
        _ => None,
    }
}

fn int_literal(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::Int { value, .. } => Some(*value),
        _ => None,
    }
}

fn fold_int(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::Int { value, .. } => Some(*value),
        Expr::Unary {
            op: UnaryOp::Neg,
            operand,
            ..
        } => fold_int(operand)?.checked_neg(),
        Expr::Binary {
            op, left, right, ..
        } => {
            let a = fold_int(left)?;
            let b = fold_int(right)?;
            match op {
                BinaryOp::Add => a.checked_add(b),
                BinaryOp::Sub => a.checked_sub(b),
                BinaryOp::Mul => a.checked_mul(b),
                BinaryOp::Div => a.checked_div(b),
                _ => None,
            }
        }
        _ => None,
    }
}

fn folded_value(op: BinaryOp, left: &Expr, right: &Expr) -> Option<i64> {
    let a = fold_int(left)?;
    let b = fold_int(right)?;
    match op {
        BinaryOp::Add => a.checked_add(b),
        BinaryOp::Sub => a.checked_sub(b),
        BinaryOp::Mul => a.checked_mul(b),
        BinaryOp::Div => a.checked_div(b),
        _ => None,
    }
}

/// Signed jump offset from the instruction at `origin` to `target`, clamped
/// to `i32` in the direction of the jump.
fn jump_offset(target: usize, origin: usize) -> i32 {
    (target as i64 - (origin as i64 + 1)).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// Arithmetic opcode for assignment operators; logical ops never reach here.
fn arith_op(op: BinaryOp, dst: u8, left: u8, right: u8) -> Op {
    match op {
        BinaryOp::Add => Op::Add(dst, left, right),
        BinaryOp::Sub => Op::Sub(dst, left, right),
        BinaryOp::Mul => Op::Mul(dst, left, right),
        BinaryOp::Div => Op::Div(dst, left, right),
        _ => Op::Move(dst, left),
    }
}

struct Local {
    name: String,
    reg: u8,
    depth: usize,
    is_const: bool,
    captured: bool,
    type_tag: TypeTag,
}

struct LoopCtx {
    break_jumps: Vec<usize>,
    continue_jumps: Vec<usize>,
}

struct FnState {
    name: Rc<str>,
    code: Vec<Instr>,
    constants: Vec<Const>,
    locals: Vec<Local>,
    upvalues: Vec<UpvalueSpec>,
    scope_depth: usize,
    next_reg: u8,
    max_reg: u8,
    parent: Option<usize>,
    loops: Vec<LoopCtx>,
    arity: u8,
    param_types: Vec<TypeTag>,
    return_type: TypeTag,
}

impl FnState {
    fn new(name: &str, parent: Option<usize>, return_type: TypeTag) -> Self {
        Self {
            name: Rc::from(name),
            code: Vec::new(),
            constants: Vec::new(),
            locals: Vec::new(),
            upvalues: Vec::new(),
            scope_depth: 0,
            // Register 0 holds the callee closure in every frame.
            next_reg: 1,
            max_reg: 1,
            parent,
            loops: Vec::new(),
            arity: 0,
            param_types: Vec::new(),
            return_type,
        }
    }
}

pub struct Compiler<'a> {
    _source: &'a Source,
    protos: Vec<Option<Rc<FunctionProto>>>,
    stack: Vec<FnState>,
    interner: Interner,
    const_globals: Vec<String>,
    /// REPL mode keeps top-level bindings as globals so they survive across
    /// inputs; script mode makes them ordinary locals for speed.
    persistent_globals: bool,
}

impl<'a> Compiler<'a> {
    pub fn compile(program: &crate::ast::Program, source: &'a Source) -> Result<Module, Error> {
        Self::compile_with(program, source, false)
    }

    /// Compile one REPL input: top-level bindings persist as globals.
    pub fn compile_repl(
        program: &crate::ast::Program,
        source: &'a Source,
    ) -> Result<Module, Error> {
        Self::compile_with(program, source, true)
    }

    fn compile_with(
        program: &crate::ast::Program,
        source: &'a Source,
        persistent_globals: bool,
    ) -> Result<Module, Error> {
        let mut compiler = Self {
            _source: source,
            // Index 0 is reserved for the entry function.
            protos: vec![None],
            stack: Vec::new(),
            interner: Interner::new(),
            const_globals: Vec::new(),
            persistent_globals,
        };
        compiler
            .stack
            .push(FnState::new("main", None, TypeTag::Any));
        compiler.compile_main(program)?;
        let main = compiler.finish_function()?;
        compiler.protos[0] = Some(main);

        let mut functions = Vec::with_capacity(compiler.protos.len());
        for (i, proto) in compiler.protos.into_iter().enumerate() {
            match proto {
                Some(proto) => functions.push(proto),
                None => {
                    return Err(Error::compile(
                        format!("internal error: unfinished function {i}"),
                        Span::default(),
                    ));
                }
            }
        }
        Ok(Module { functions })
    }

    // ------------------------------------------------------------------
    // State helpers
    // ------------------------------------------------------------------

    fn cur(&self) -> &FnState {
        &self.stack[self.stack.len() - 1]
    }

    fn cur_mut(&mut self) -> &mut FnState {
        let last = self.stack.len() - 1;
        &mut self.stack[last]
    }

    fn emit(&mut self, op: Op, span: Span) {
        self.cur_mut().code.push(Instr { op, span });
    }

    fn emit_jump(&mut self, op: Op, span: Span) -> usize {
        let index = self.cur().code.len();
        self.emit(op, span);
        index
    }

    fn patch_jump(&mut self, index: usize) {
        let target = self.cur().code.len();
        let offset = target as i64 - (index as i64 + 1);
        let offset = i32::try_from(offset).unwrap_or(i32::MAX);
        let code = &mut self.cur_mut().code;
        match &mut code[index].op {
            Op::Jump(o)
            | Op::JumpIfFalse(_, o)
            | Op::JumpIfTrue(_, o)
            | Op::JumpIfLtK(_, _, o)
            | Op::JumpIfLeK(_, _, o)
            | Op::JumpIfGtK(_, _, o)
            | Op::JumpIfGeK(_, _, o) => *o = offset,
            _ => {} // not a jump: leave untouched
        }
    }

    fn here(&self) -> usize {
        self.cur().code.len()
    }

    fn alloc_reg(&mut self, span: Span) -> Result<u8, Error> {
        let cur = self.cur_mut();
        if cur.next_reg == MAX_REGISTERS {
            return Err(Error::compile("too many registers in one expression", span));
        }
        let reg = cur.next_reg;
        cur.next_reg += 1;
        cur.max_reg = cur.max_reg.max(cur.next_reg);
        Ok(reg)
    }

    fn reset_reg(&mut self, reg: u8) {
        self.cur_mut().next_reg = reg;
    }

    fn add_const(&mut self, value: Const, span: Span) -> Result<u16, Error> {
        let cur = self.cur_mut();
        if let Some(index) = cur.constants.iter().position(|c| *c == value) {
            return Ok(index as u16);
        }
        if cur.constants.len() >= u16::MAX as usize {
            return Err(Error::compile("too many constants in one function", span));
        }
        cur.constants.push(value);
        Ok((cur.constants.len() - 1) as u16)
    }

    fn const_str(&mut self, text: &str, span: Span) -> Result<u16, Error> {
        let interned = self.interner.intern(text);
        self.add_const(Const::Str(interned), span)
    }

    fn begin_scope(&mut self) {
        self.cur_mut().scope_depth += 1;
    }

    fn end_scope(&mut self, span: Span) {
        let depth = self.cur().scope_depth;
        let mut lowest = None;
        while matches!(self.cur().locals.last(), Some(local) if local.depth == depth) {
            let local = self.cur_mut().locals.pop();
            if let Some(local) = local {
                if local.captured {
                    self.emit(Op::CloseUpvalue(local.reg), span);
                }
                lowest = Some(local.reg);
            }
        }
        if let Some(reg) = lowest {
            self.reset_reg(reg);
        }
        self.cur_mut().scope_depth -= 1;
    }

    // ------------------------------------------------------------------
    // Locals and upvalues
    // ------------------------------------------------------------------

    fn define_local_at(
        &mut self,
        name: &str,
        reg: u8,
        type_tag: TypeTag,
        is_const: bool,
        captured: bool,
    ) {
        let depth = self.cur().scope_depth;
        self.cur_mut().locals.push(Local {
            name: name.to_string(),
            reg,
            depth,
            is_const,
            captured,
            type_tag,
        });
    }

    fn resolve_local(&self, fn_index: usize, name: &str) -> Option<usize> {
        self.stack[fn_index]
            .locals
            .iter()
            .rposition(|local| local.name == name)
    }

    fn add_upvalue(
        &mut self,
        fn_index: usize,
        index: u8,
        from_parent_local: bool,
        type_tag: TypeTag,
        is_const: bool,
    ) -> u8 {
        let state = &mut self.stack[fn_index];
        if let Some(pos) = state
            .upvalues
            .iter()
            .position(|u| u.index == index && u.from_parent_local == from_parent_local)
        {
            return pos as u8;
        }
        state.upvalues.push(UpvalueSpec {
            index,
            from_parent_local,
            type_tag,
            is_const,
        });
        (state.upvalues.len() - 1) as u8
    }

    fn resolve_upvalue(&mut self, fn_index: usize, name: &str) -> Option<u8> {
        let parent = self.stack[fn_index].parent?;
        if let Some(local_index) = self.resolve_local(parent, name) {
            let (reg, type_tag, is_const) = {
                let local = &self.stack[parent].locals[local_index];
                (local.reg, local.type_tag, local.is_const)
            };
            self.stack[parent].locals[local_index].captured = true;
            return Some(self.add_upvalue(fn_index, reg, true, type_tag, is_const));
        }
        if let Some(upvalue) = self.resolve_upvalue(parent, name) {
            let spec = self.stack[parent].upvalues[upvalue as usize];
            return Some(self.add_upvalue(fn_index, upvalue, false, spec.type_tag, spec.is_const));
        }
        None
    }

    // ------------------------------------------------------------------
    // Program and functions
    // ------------------------------------------------------------------

    fn compile_main(&mut self, program: &crate::ast::Program) -> Result<(), Error> {
        let stmts = &program.stmts;
        if stmts.is_empty() {
            let reg = self.alloc_reg(Span::default())?;
            self.emit(Op::LoadNull(reg), Span::default());
            self.emit(Op::Return(reg), Span::default());
            return Ok(());
        }
        for stmt in &stmts[..stmts.len() - 1] {
            self.compile_stmt(stmt)?;
        }
        let last = &stmts[stmts.len() - 1];
        match last {
            Stmt::Expr(expr) => {
                let reg = self.compile_expr(expr)?;
                self.emit(Op::Return(reg), expr.span());
            }
            other => {
                self.compile_stmt(other)?;
                let span = other.span();
                let reg = self.alloc_reg(span)?;
                self.emit(Op::LoadNull(reg), span);
                self.emit(Op::Return(reg), span);
            }
        }
        Ok(())
    }

    fn finish_function(&mut self) -> Result<Rc<FunctionProto>, Error> {
        let state = self.stack.pop().ok_or_else(|| {
            Error::compile("internal error: no function to finish", Span::default())
        })?;
        Ok(Rc::new(FunctionProto {
            name: state.name,
            arity: state.arity,
            max_registers: state.max_reg,
            code: state.code,
            constants: state.constants,
            upvalues: state.upvalues,
            param_types: state.param_types,
            return_type: state.return_type,
        }))
    }

    fn compile_function(
        &mut self,
        params: &[crate::ast::Param],
        ret: Option<TypeName>,
        body: &Block,
        span: Span,
    ) -> Result<u8, Error> {
        if params.len() > u8::MAX as usize {
            return Err(Error::compile("too many parameters", span));
        }
        let return_type = ret.map(type_tag).unwrap_or(TypeTag::Any);
        let parent = self.stack.len() - 1;
        let name = format!("anonymous@{}", span.start);
        self.stack
            .push(FnState::new(&name, Some(parent), return_type));
        self.begin_scope(); // parameter scope

        for param in params {
            let tag = param.ty.map(type_tag).unwrap_or(TypeTag::Any);
            let reg = self.alloc_reg(param.name.span)?;
            self.define_local_at(&param.name.name, reg, tag, false, false);
            self.cur_mut().param_types.push(tag);
        }
        self.cur_mut().arity = params.len() as u8;

        self.compile_body(body)?;
        self.end_scope(span);
        let proto = self.finish_function()?;

        if self.protos.len() > u16::MAX as usize {
            return Err(Error::compile("too many functions", span));
        }
        let proto_index = self.protos.len() as u16;
        self.protos.push(Some(proto));

        let dst = self.alloc_reg(span)?;
        self.emit(Op::Closure(dst, proto_index), span);
        Ok(dst)
    }

    /// Compile a function body: the last expression is the implicit return.
    fn compile_body(&mut self, body: &Block) -> Result<(), Error> {
        if body.stmts.is_empty() {
            let reg = self.alloc_reg(body.span)?;
            self.emit(Op::LoadNull(reg), body.span);
            self.emit(Op::Return(reg), body.span);
            return Ok(());
        }
        for stmt in &body.stmts[..body.stmts.len() - 1] {
            self.compile_stmt(stmt)?;
        }
        let last = &body.stmts[body.stmts.len() - 1];
        match last {
            Stmt::Expr(expr) => {
                let reg = self.compile_expr(expr)?;
                self.emit(Op::Return(reg), expr.span());
            }
            other => {
                self.compile_stmt(other)?;
                let span = other.span();
                let reg = self.alloc_reg(span)?;
                self.emit(Op::LoadNull(reg), span);
                self.emit(Op::Return(reg), span);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<(), Error> {
        match stmt {
            Stmt::Let {
                name,
                ty,
                value,
                is_const,
                span,
            } => self.compile_let(name, *ty, value, *is_const, *span),
            Stmt::Return { value, span } => self.compile_return(value.as_ref(), *span),
            Stmt::Expr(expr) => {
                let reg = self.compile_expr(expr)?;
                self.emit(Op::Pop(reg), expr.span());
                self.reset_reg(reg);
                Ok(())
            }
            Stmt::For {
                init,
                cond,
                post,
                body,
                span,
            } => self.compile_for(init.as_deref(), cond.as_ref(), post.as_ref(), body, *span),
            Stmt::Break(span) => {
                if self.cur().loops.is_empty() {
                    return Err(Error::compile("'break' outside of a loop", *span));
                }
                let index = self.emit_jump(Op::Jump(0), *span);
                if let Some(ctx) = self.cur_mut().loops.last_mut() {
                    ctx.break_jumps.push(index);
                }
                Ok(())
            }
            Stmt::Continue(span) => {
                if self.cur().loops.is_empty() {
                    return Err(Error::compile("'continue' outside of a loop", *span));
                }
                let index = self.emit_jump(Op::Jump(0), *span);
                if let Some(ctx) = self.cur_mut().loops.last_mut() {
                    ctx.continue_jumps.push(index);
                }
                Ok(())
            }
        }
    }

    fn compile_let(
        &mut self,
        name: &Ident,
        ty: Option<TypeName>,
        value: &Expr,
        is_const: bool,
        span: Span,
    ) -> Result<(), Error> {
        let reg = self.compile_expr(value)?;
        let tag = ty.map(type_tag).unwrap_or(TypeTag::Any);
        if let Some(annotation) = ty {
            if let Some(found) = static_type(value)
                && annotation != TypeName::Any
                && found != TypeTag::Any
                && found != tag
            {
                return Err(Error::compile(
                    format!(
                        "type mismatch: '{}' is declared {}, but the value is {}",
                        name.name,
                        annotation.as_str(),
                        found.name()
                    ),
                    value.span(),
                ));
            }
            self.emit(Op::CheckType(reg, tag), span);
        }
        // Functions stay globals at the top level so recursion and mutual
        // recursion work; everything else is a local for speed.
        let is_function = matches!(value, Expr::Function { .. });
        if self.cur().scope_depth == 0 && (self.persistent_globals || is_function) {
            let key = self.const_str(&name.name, name.span)?;
            self.emit(Op::DefineGlobal(reg, key, tag, is_const), span);
            self.reset_reg(reg);
            if is_const {
                if !self.const_globals.contains(&name.name) {
                    self.const_globals.push(name.name.clone());
                }
            } else {
                self.const_globals.retain(|n| *n != name.name);
            }
        } else {
            self.define_local_at(&name.name, reg, tag, is_const, false);
        }
        Ok(())
    }

    fn compile_return(&mut self, value: Option<&Expr>, span: Span) -> Result<(), Error> {
        if self.cur().parent.is_none() {
            return Err(Error::compile("'return' outside of a function", span));
        }
        let reg = match value {
            Some(expr) => {
                let reg = self.compile_expr(expr)?;
                let expected = self.cur().return_type;
                if expected != TypeTag::Any
                    && let Some(found) = static_type(expr)
                    && found != TypeTag::Any
                    && found != expected
                {
                    return Err(Error::compile(
                        format!(
                            "return type mismatch: expected {}, got {}",
                            expected.name(),
                            found.name()
                        ),
                        expr.span(),
                    ));
                }
                reg
            }
            None => {
                let reg = self.alloc_reg(span)?;
                self.emit(Op::LoadNull(reg), span);
                reg
            }
        };
        self.emit(Op::Return(reg), span);
        Ok(())
    }

    fn compile_for(
        &mut self,
        init: Option<&Stmt>,
        cond: Option<&Expr>,
        post: Option<&Expr>,
        body: &Block,
        span: Span,
    ) -> Result<(), Error> {
        self.begin_scope();
        if let Some(init) = init {
            self.compile_stmt(init)?;
        }
        let loop_start = self.here();
        let mut exit_jumps = Vec::new();
        if let Some(cond) = cond {
            exit_jumps.push(self.compile_loop_condition(cond)?);
        }
        let body_start = self.here();
        self.cur_mut().loops.push(LoopCtx {
            break_jumps: Vec::new(),
            continue_jumps: Vec::new(),
        });
        self.compile_block_statements(body)?;
        let ctx = self.cur_mut().loops.pop();
        let ctx = ctx.unwrap_or(LoopCtx {
            break_jumps: Vec::new(),
            continue_jumps: Vec::new(),
        });
        // `for (...; i < K; i += 1)` over a local `i` fuses the increment,
        // the bound test and the back jump into a single instruction.
        let fused = match (cond, post) {
            (Some(cond), Some(post)) => self.fused_loop_op(cond, post),
            _ => None,
        };
        if let Some(post) = post {
            for jump in ctx.continue_jumps {
                self.patch_jump(jump);
            }
            match fused {
                Some((reg, k)) => {
                    let offset = jump_offset(body_start, self.here());
                    self.emit(Op::IncJumpIfLtK(reg, k, offset), post.span());
                }
                None => self.compile_post(post)?,
            }
        } else {
            for jump in ctx.continue_jumps {
                let offset = jump_offset(loop_start, jump);
                if let Op::Jump(o) = &mut self.cur_mut().code[jump].op {
                    *o = offset;
                }
            }
        }
        if fused.is_none() {
            let back = jump_offset(loop_start, self.here());
            self.emit(Op::Jump(back), span);
        }
        for jump in exit_jumps.into_iter().chain(ctx.break_jumps) {
            self.patch_jump(jump);
        }
        self.end_scope(span);
        Ok(())
    }

    /// Recognize `for (...; i < K; i += 1)` where `i` is a local: the shape
    /// `IncJumpIfLtK` can replace `Inc` + back `Jump`. `K` is any `i64`
    /// literal; it is stored in the constant table and referenced by a
    /// `u16` index.
    fn fused_loop_op(&mut self, cond: &Expr, post: &Expr) -> Option<(u8, u16)> {
        let Expr::Binary {
            op: BinaryOp::Lt,
            left,
            right,
            span,
        } = cond
        else {
            return None;
        };
        let Expr::Ident(ident) = &**left else {
            return None;
        };
        let bound = int_literal(right)?;
        let Expr::Assign {
            target,
            op: AssignOp::Add,
            value,
            ..
        } = post
        else {
            return None;
        };
        if target.name != ident.name || int_literal(value) != Some(1) {
            return None;
        }
        let fn_index = self.stack.len() - 1;
        let local_index = self.resolve_local(fn_index, &ident.name)?;
        // A const loop variable is rejected by compile_post; never fuse it
        // into `IncJumpIfLtK` (which would mutate it without a chance to check).
        if self.stack[fn_index].locals[local_index].is_const {
            return None;
        }
        let reg = self.stack[fn_index].locals[local_index].reg;
        // The condition already interned K as a constant, so this reuses it.
        let k = self.add_const(Const::Int(bound), *span).ok()?;
        Some((reg, k))
    }

    /// Compile a loop condition, fusing `i < N` style comparisons into one
    /// instruction that jumps when the condition is false.
    fn compile_loop_condition(&mut self, cond: &Expr) -> Result<usize, Error> {
        if let Expr::Binary {
            op,
            left,
            right,
            span,
        } = cond
            && let Some(value) = int_literal(right)
        {
            let fused = match op {
                BinaryOp::Lt => Some(0),
                BinaryOp::Lte => Some(1),
                BinaryOp::Gt => Some(2),
                BinaryOp::Gte => Some(3),
                _ => None,
            };
            if let Some(which) = fused {
                let k = self.add_const(Const::Int(value), *span)?;
                let (reg, temp) = self.compile_operand(left)?;
                let opcode = match which {
                    0 => Op::JumpIfLtK(reg, k, 0),
                    1 => Op::JumpIfLeK(reg, k, 0),
                    2 => Op::JumpIfGtK(reg, k, 0),
                    _ => Op::JumpIfGeK(reg, k, 0),
                };
                let jump = self.emit_jump(opcode, *span);
                if temp {
                    self.reset_reg(reg);
                }
                return Ok(jump);
            }
        }
        let reg = self.compile_expr(cond)?;
        let jump = self.emit_jump(Op::JumpIfFalse(reg, 0), cond.span());
        self.reset_reg(reg);
        Ok(jump)
    }

    /// Compile the `for` post expression. `x += 1` / `x -= 1` become a single
    /// `Inc`/`Dec` and skip the trailing pop.
    fn compile_post(&mut self, post: &Expr) -> Result<(), Error> {
        if let Expr::Assign {
            target,
            op,
            value,
            span,
        } = post
            && matches!(op, AssignOp::Add | AssignOp::Sub)
            && int_literal(value) == Some(1)
        {
            let delta = if *op == AssignOp::Add { 1 } else { -1 };
            let fn_index = self.stack.len() - 1;
            if let Some(local_index) = self.resolve_local(fn_index, &target.name) {
                let (reg, is_const) = {
                    let local = &self.stack[fn_index].locals[local_index];
                    (local.reg, local.is_const)
                };
                if is_const {
                    return Err(Error::compile(
                        format!("cannot assign to constant '{}'", target.name),
                        *span,
                    ));
                }
                let opcode = if delta == 1 {
                    Op::Inc(reg)
                } else {
                    Op::Dec(reg)
                };
                self.emit(opcode, *span);
                return Ok(());
            }
            if let Some(upvalue) = self.resolve_upvalue(fn_index, &target.name) {
                if self.stack[fn_index].upvalues[upvalue as usize].is_const {
                    return Err(Error::compile(
                        format!("cannot assign to constant '{}'", target.name),
                        *span,
                    ));
                }
                let base = self.alloc_reg(*span)?;
                self.emit(Op::GetUpvalue(base, upvalue), *span);
                let opcode = if delta == 1 {
                    Op::Inc(base)
                } else {
                    Op::Dec(base)
                };
                self.emit(opcode, *span);
                self.emit(Op::SetUpvalue(base, upvalue), *span);
                self.reset_reg(base);
                return Ok(());
            }
            let key = self.const_str(&target.name, target.span)?;
            let base = self.alloc_reg(*span)?;
            self.emit(Op::GetGlobal(base, key), *span);
            let opcode = if delta == 1 {
                Op::Inc(base)
            } else {
                Op::Dec(base)
            };
            self.emit(opcode, *span);
            self.emit(Op::SetGlobal(base, key), *span);
            self.reset_reg(base);
            return Ok(());
        }
        let reg = self.compile_expr(post)?;
        self.emit(Op::Pop(reg), post.span());
        self.reset_reg(reg);
        Ok(())
    }

    fn compile_block_statements(&mut self, block: &Block) -> Result<(), Error> {
        self.begin_scope();
        for stmt in &block.stmts {
            self.compile_stmt(stmt)?;
        }
        self.end_scope(block.span);
        Ok(())
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn compile_expr(&mut self, expr: &Expr) -> Result<u8, Error> {
        match expr {
            Expr::Ident(ident) => self.compile_ident(ident),
            Expr::Int { value, span } => {
                let reg = self.alloc_reg(*span)?;
                // Small integers are cheap as constants; keep it uniform.
                let k = self.add_const(Const::Int(*value), *span)?;
                self.emit(Op::LoadK(reg, k), *span);
                Ok(reg)
            }
            Expr::Str { value, span } => {
                let reg = self.alloc_reg(*span)?;
                let k = self.const_str(value, *span)?;
                self.emit(Op::LoadK(reg, k), *span);
                Ok(reg)
            }
            Expr::Bool { value, span } => {
                let reg = self.alloc_reg(*span)?;
                self.emit(Op::LoadBool(reg, *value), *span);
                Ok(reg)
            }
            Expr::Null { span } => {
                let reg = self.alloc_reg(*span)?;
                self.emit(Op::LoadNull(reg), *span);
                Ok(reg)
            }
            Expr::Array { elements, span } => {
                let dst = self.alloc_reg(*span)?;
                for element in elements {
                    self.compile_expr(element)?;
                }
                if elements.len() > u16::MAX as usize {
                    return Err(Error::compile("array literal too large", *span));
                }
                self.emit(Op::NewArray(dst, elements.len() as u16), *span);
                self.reset_reg(dst + 1);
                Ok(dst)
            }
            Expr::Object { pairs, span } => {
                let dst = self.alloc_reg(*span)?;
                for (key, value) in pairs {
                    let reg = self.alloc_reg(key.span)?;
                    let k = self.const_str(&key.name, key.span)?;
                    self.emit(Op::LoadK(reg, k), key.span);
                    self.compile_expr(value)?;
                }
                if pairs.len() > u16::MAX as usize {
                    return Err(Error::compile("object literal too large", *span));
                }
                self.emit(Op::NewObject(dst, pairs.len() as u16), *span);
                self.reset_reg(dst + 1);
                Ok(dst)
            }
            Expr::Unary { op, operand, span } => {
                let reg = self.compile_expr(operand)?;
                match op {
                    UnaryOp::Neg => self.emit(Op::Neg(reg, reg), *span),
                    UnaryOp::Not => self.emit(Op::Not(reg, reg), *span),
                }
                Ok(reg)
            }
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => self.compile_binary(*op, left, right, *span),
            Expr::Assign {
                target,
                op,
                value,
                span,
            } => self.compile_assign(target, *op, value, *span),
            Expr::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => self.compile_if(cond, then_branch, else_branch.as_ref(), *span),
            Expr::Function {
                params,
                ret,
                body,
                span,
            } => self.compile_function(params, *ret, body, *span),
            Expr::Call { callee, args, span } => {
                let callee_reg = self.compile_expr(callee)?;
                if args.len() > u8::MAX as usize {
                    return Err(Error::compile("too many arguments", *span));
                }
                for arg in args {
                    self.compile_expr(arg)?;
                }
                self.emit(Op::Call(callee_reg, args.len() as u8), *span);
                self.reset_reg(callee_reg + 1);
                Ok(callee_reg)
            }
            Expr::Member {
                object,
                member,
                span,
            } => {
                let reg = self.compile_expr(object)?;
                let k = self.const_str(&member.name, member.span)?;
                self.emit(Op::GetMember(reg, reg, k), *span);
                Ok(reg)
            }
            Expr::Index {
                object,
                index,
                span,
            } => {
                let obj_reg = self.compile_expr(object)?;
                let idx_reg = self.compile_expr(index)?;
                self.emit(Op::GetIndex(obj_reg, obj_reg, idx_reg), *span);
                self.reset_reg(idx_reg);
                Ok(obj_reg)
            }
        }
    }

    /// Compile an operand, returning a local's register directly when that
    /// avoids a `Move` (operand registers are only read, never written).
    fn compile_operand(&mut self, expr: &Expr) -> Result<(u8, bool), Error> {
        if let Expr::Ident(ident) = expr {
            let fn_index = self.stack.len() - 1;
            if let Some(local_index) = self.resolve_local(fn_index, &ident.name) {
                return Ok((self.stack[fn_index].locals[local_index].reg, false));
            }
        }
        Ok((self.compile_expr(expr)?, true))
    }

    fn compile_ident(&mut self, ident: &Ident) -> Result<u8, Error> {
        let reg = self.alloc_reg(ident.span)?;
        let fn_index = self.stack.len() - 1;
        if let Some(local_index) = self.resolve_local(fn_index, &ident.name) {
            let local_reg = self.stack[fn_index].locals[local_index].reg;
            self.emit(Op::Move(reg, local_reg), ident.span);
        } else if let Some(upvalue) = self.resolve_upvalue(fn_index, &ident.name) {
            self.emit(Op::GetUpvalue(reg, upvalue), ident.span);
        } else {
            let k = self.const_str(&ident.name, ident.span)?;
            self.emit(Op::GetGlobal(reg, k), ident.span);
        }
        Ok(reg)
    }

    fn compile_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<u8, Error> {
        // Constant folding for integer arithmetic.
        if let Some(value) = folded_value(op, left, right) {
            let reg = self.alloc_reg(span)?;
            let k = self.add_const(Const::Int(value), span)?;
            self.emit(Op::LoadK(reg, k), span);
            return Ok(reg);
        }

        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let dst = self.compile_expr(left)?;
            let jump = if op == BinaryOp::And {
                self.emit_jump(Op::JumpIfFalse(dst, 0), span)
            } else {
                self.emit_jump(Op::JumpIfTrue(dst, 0), span)
            };
            let right_reg = self.compile_expr(right)?;
            // `&&`/`||` must yield a bool: check the right operand, which is
            // only evaluated when the left one does not short-circuit.
            self.emit(Op::CheckBool(right_reg), right.span());
            self.emit(Op::Move(dst, right_reg), span);
            self.reset_reg(right_reg);
            self.patch_jump(jump);
            Ok(dst)
        } else {
            let (left_reg, left_temp) = self.compile_operand(left)?;
            if let Some(value) = int_literal(right)
                && u16::try_from(value).is_ok()
                && matches!(
                    op,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div
                )
            {
                let k = self.add_const(Const::Int(value), span)?;
                let dst = if left_temp {
                    left_reg
                } else {
                    self.alloc_reg(span)?
                };
                let opcode = match op {
                    BinaryOp::Add => Op::AddK(dst, left_reg, k),
                    BinaryOp::Sub => Op::SubK(dst, left_reg, k),
                    BinaryOp::Mul => Op::MulK(dst, left_reg, k),
                    _ => Op::DivK(dst, left_reg, k),
                };
                self.emit(opcode, span);
                return Ok(dst);
            }
            let dst = if left_temp {
                left_reg
            } else {
                self.alloc_reg(span)?
            };
            let right_reg = self.compile_expr(right)?;
            let opcode = match op {
                BinaryOp::Add => Op::Add(dst, left_reg, right_reg),
                BinaryOp::Sub => Op::Sub(dst, left_reg, right_reg),
                BinaryOp::Mul => Op::Mul(dst, left_reg, right_reg),
                BinaryOp::Div => Op::Div(dst, left_reg, right_reg),
                BinaryOp::Eq => Op::Eq(dst, left_reg, right_reg),
                BinaryOp::Neq => Op::Neq(dst, left_reg, right_reg),
                BinaryOp::Lt => Op::Lt(dst, left_reg, right_reg),
                BinaryOp::Gt => Op::Gt(dst, left_reg, right_reg),
                BinaryOp::Lte => Op::Lte(dst, left_reg, right_reg),
                BinaryOp::Gte => Op::Gte(dst, left_reg, right_reg),
                BinaryOp::And | BinaryOp::Or => unreachable!(),
            };
            self.emit(opcode, span);
            self.reset_reg(right_reg);
            Ok(dst)
        }
    }

    fn compile_assign(
        &mut self,
        target: &Ident,
        op: AssignOp,
        value: &Expr,
        span: Span,
    ) -> Result<u8, Error> {
        let fn_index = self.stack.len() - 1;

        if let Some(local_index) = self.resolve_local(fn_index, &target.name) {
            let (reg, is_const, tag) = {
                let local = &self.stack[fn_index].locals[local_index];
                (local.reg, local.is_const, local.type_tag)
            };
            if is_const {
                return Err(Error::compile(
                    format!("cannot assign to constant '{}'", target.name),
                    span,
                ));
            }
            // The result lives in a temporary so a statement `Pop` can never
            // clobber the variable itself.
            let value_reg = match op {
                AssignOp::Assign => self.compile_expr(value)?,
                compound => {
                    let tmp = self.alloc_reg(span)?;
                    let rhs = self.compile_expr(value)?;
                    let bin = compound.binary().unwrap_or(BinaryOp::Add);
                    self.emit(arith_op(bin, tmp, reg, rhs), span);
                    self.reset_reg(rhs);
                    tmp
                }
            };
            if tag != TypeTag::Any {
                self.emit(Op::CheckType(value_reg, tag), span);
            }
            self.emit(Op::Move(reg, value_reg), span);
            return Ok(value_reg);
        }

        if let Some(upvalue) = self.resolve_upvalue(fn_index, &target.name) {
            let spec = self.stack[fn_index].upvalues[upvalue as usize];
            if spec.is_const {
                return Err(Error::compile(
                    format!("cannot assign to constant '{}'", target.name),
                    span,
                ));
            }
            let value_reg = match op {
                AssignOp::Assign => self.compile_expr(value)?,
                compound => {
                    let base = self.alloc_reg(span)?;
                    self.emit(Op::GetUpvalue(base, upvalue), span);
                    let rhs = self.compile_expr(value)?;
                    let bin = compound.binary().unwrap_or(BinaryOp::Add);
                    self.emit(arith_op(bin, base, base, rhs), span);
                    self.reset_reg(rhs);
                    base
                }
            };
            if spec.type_tag != TypeTag::Any {
                self.emit(Op::CheckType(value_reg, spec.type_tag), span);
            }
            self.emit(Op::SetUpvalue(value_reg, upvalue), span);
            return Ok(value_reg);
        }

        // Global: also enforced by the VM at runtime (the REPL spans lines).
        if self.const_globals.contains(&target.name) {
            return Err(Error::compile(
                format!("cannot assign to constant '{}'", target.name),
                span,
            ));
        }
        let key = self.const_str(&target.name, target.span)?;
        let value_reg = match op {
            AssignOp::Assign => self.compile_expr(value)?,
            compound => {
                let current = self.alloc_reg(span)?;
                self.emit(Op::GetGlobal(current, key), span);
                let rhs = self.compile_expr(value)?;
                let bin = match compound.binary() {
                    Some(bin) => bin,
                    None => unreachable!(),
                };
                let op = match bin {
                    BinaryOp::Add => Op::Add(current, current, rhs),
                    BinaryOp::Sub => Op::Sub(current, current, rhs),
                    BinaryOp::Mul => Op::Mul(current, current, rhs),
                    BinaryOp::Div => Op::Div(current, current, rhs),
                    _ => unreachable!(),
                };
                self.emit(op, span);
                self.reset_reg(rhs);
                current
            }
        };
        self.emit(Op::SetGlobal(value_reg, key), span);
        Ok(value_reg)
    }

    fn compile_if(
        &mut self,
        cond: &Expr,
        then_branch: &Block,
        else_branch: Option<&Block>,
        span: Span,
    ) -> Result<u8, Error> {
        let dst = self.alloc_reg(span)?;
        let cond_reg = self.compile_expr(cond)?;
        let else_jump = self.emit_jump(Op::JumpIfFalse(cond_reg, 0), span);
        self.reset_reg(cond_reg);

        self.compile_branch_value(then_branch, dst)?;
        let end_jump = self.emit_jump(Op::Jump(0), span);

        self.patch_jump(else_jump);
        match else_branch {
            Some(block) => self.compile_branch_value(block, dst)?,
            None => self.emit(Op::LoadNull(dst), span),
        }
        self.patch_jump(end_jump);
        self.reset_reg(dst + 1);
        Ok(dst)
    }

    /// Compile a block so that its final expression lands in `dst`.
    fn compile_branch_value(&mut self, block: &Block, dst: u8) -> Result<(), Error> {
        self.begin_scope();
        if block.stmts.is_empty() {
            self.emit(Op::LoadNull(dst), block.span);
        } else {
            for stmt in &block.stmts[..block.stmts.len() - 1] {
                self.compile_stmt(stmt)?;
            }
            match &block.stmts[block.stmts.len() - 1] {
                Stmt::Expr(expr) => {
                    let reg = self.compile_expr(expr)?;
                    if reg != dst {
                        self.emit(Op::Move(dst, reg), expr.span());
                    }
                }
                other => {
                    self.compile_stmt(other)?;
                    self.emit(Op::LoadNull(dst), other.span());
                }
            }
        }
        self.end_scope(block.span);
        self.reset_reg(dst + 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::disassemble;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn compile(src: &str) -> Result<Module, Error> {
        let source = Source::new("t.kx", src);
        // Keep the source alive for the compiler's lifetime.
        let tokens = Lexer::new(&source).tokenize()?;
        let program = Parser::new(tokens).parse_program()?;
        Compiler::compile(&program, &source)
    }

    fn disasm(src: &str) -> String {
        disassemble(&compile(src).expect("compile failed"))
    }

    fn compile_err(src: &str) -> String {
        compile(src).expect_err("expected compile error").message
    }

    fn disasm_repl(src: &str) -> String {
        let source = Source::new("t.kx", src);
        let tokens = Lexer::new(&source).tokenize().unwrap();
        let program = Parser::new(tokens).parse_program().unwrap();
        disassemble(&Compiler::compile_repl(&program, &source).expect("compile failed"))
    }

    #[test]
    fn globals_and_arithmetic() {
        let text = disasm_repl("let x = 1 + 2; x;");
        assert!(text.contains("LoadK"));
        assert!(text.contains("DefineGlobal"));
        assert!(text.contains("GetGlobal"));
    }

    #[test]
    fn script_top_level_bindings_are_locals() {
        let text = disasm("let x = 1 + 2; x;");
        assert!(!text.contains("DefineGlobal"));
        assert!(!text.contains("GetGlobal"));
    }

    #[test]
    fn constant_folding() {
        let text = disasm("2 * 3 + 1;");
        assert!(text.contains("const 0: 7"));
        assert!(!text.contains("Mul"));
    }

    #[test]
    fn division_by_zero_is_not_folded() {
        let text = disasm("1 / 0;");
        assert!(text.contains("Div"));
    }

    #[test]
    fn loops_with_break_and_continue() {
        let text = disasm("for (let i = 0; i < 3; i += 1) { if (i == 1) { continue; } break; }");
        assert!(text.contains("JumpIfFalse"));
        assert!(text.contains("Jump"));
        assert!(!text.contains("CloseUpvalue"));
    }

    #[test]
    fn counting_loop_fuses_increment_and_test() {
        let text = disasm("for (let i = 0; i < 3; i += 1) { log(i); }");
        assert!(text.contains("IncJumpIfLtK"));
        let text = disasm("for (let i = 0; i < 1000000; i += 1) { log(i); }");
        assert!(text.contains("IncJumpIfLtK"));
        let text = disasm("let n = 3; for (let i = 0; i < n; i += 1) { log(i); }");
        assert!(!text.contains("IncJumpIfLtK"));
        let text = disasm("for (let i = 0; i <= 3; i += 1) { log(i); }");
        assert!(!text.contains("IncJumpIfLtK"));
    }

    /// Disassembled opcodes of a program, in instruction order.
    fn ops(src: &str) -> Vec<String> {
        disasm(src)
            .lines()
            .filter_map(|line| {
                let (ip, op) = line.trim_start().split_once(' ')?;
                ip.parse::<usize>().ok()?;
                Some(op.to_string())
            })
            .collect()
    }

    /// Targets of plain `Jump` instructions.
    fn jump_targets(ops: &[String]) -> Vec<usize> {
        ops.iter()
            .enumerate()
            .filter_map(|(ip, op)| {
                let offset: i32 = op.strip_prefix("Jump(")?.strip_suffix(')')?.parse().ok()?;
                Some((ip as i64 + 1 + offset as i64) as usize)
            })
            .collect()
    }

    #[test]
    fn fused_loop_has_a_single_back_edge() {
        let ops = ops("for (let i = 0; i < 3; i += 1) { log(i); }");
        assert_eq!(
            ops.iter()
                .filter(|op| op.starts_with("IncJumpIfLtK"))
                .count(),
            1
        );
        assert!(
            jump_targets(&ops).is_empty(),
            "fused loop must not emit a separate back Jump"
        );
    }

    #[test]
    fn continue_targets_the_fused_instruction() {
        let ops = ops("for (let i = 0; i < 3; i += 1) { continue; }");
        let fused_ip = ops
            .iter()
            .position(|op| op.starts_with("IncJumpIfLtK"))
            .expect("loop should fuse");
        assert_eq!(
            jump_targets(&ops),
            vec![fused_ip],
            "continue must jump to the fused instruction"
        );
    }

    #[test]
    fn closures_capture_upvalues() {
        let text = disasm("fn outer() { let n = 1; return fn() { return n; }; }");
        assert!(text.contains("Closure"));
        assert!(text.contains("GetUpvalue"));
        assert!(text.contains("CloseUpvalue"));
    }

    #[test]
    fn const_assignment_is_rejected() {
        assert!(compile_err("const c = 1; c = 2;").contains("constant"));
    }

    #[test]
    fn break_outside_loop() {
        assert!(compile_err("break;").contains("outside of a loop"));
        assert!(compile_err("continue;").contains("outside of a loop"));
    }

    #[test]
    fn return_outside_function() {
        assert!(compile_err("return 1;").contains("outside of a function"));
    }

    #[test]
    fn static_type_mismatches() {
        assert!(compile_err("let x: int = \"s\";").contains("type mismatch"));
        assert!(compile_err("let f: int = fn() { };").contains("type mismatch"));
        assert!(compile_err("fn f() -> int { return \"s\"; }").contains("return type mismatch"));
        assert!(compile("let x: int = 1;").is_ok());
    }

    #[test]
    fn short_circuit_emits_jumps() {
        let text = disasm("a && b; a || b;");
        assert!(text.contains("JumpIfFalse"));
        assert!(text.contains("JumpIfTrue"));
    }

    #[test]
    fn member_and_index() {
        let text = disasm("o.x; a[0];");
        assert!(text.contains("GetMember"));
        assert!(text.contains("GetIndex"));
    }
}
