//! Pratt parser: turns tokens into an AST.

use crate::ast::{AssignOp, BinaryOp, Block, Expr, Ident, Param, Program, Stmt, TypeName, UnaryOp};
use crate::error::Error;
use crate::lexer::cook_string;
use crate::source::Span;
use crate::token::{Token, TokenKind};

const MAX_DEPTH: usize = 128;

type Prec = u8;

const LOWEST: Prec = 0;
const ASSIGNMENT: Prec = 1;
const OR: Prec = 2;
const AND: Prec = 3;
const EQUALITY: Prec = 4;
const COMPARISON: Prec = 5;
const SUM: Prec = 6;
const PRODUCT: Prec = 7;
const PREFIX: Prec = 8;
const CALL: Prec = 9;
const INDEX: Prec = 10;

fn precedence_of(kind: TokenKind) -> Prec {
    match kind {
        TokenKind::Assign
        | TokenKind::PlusAssign
        | TokenKind::MinusAssign
        | TokenKind::StarAssign
        | TokenKind::SlashAssign => ASSIGNMENT,
        TokenKind::OrOr => OR,
        TokenKind::AndAnd => AND,
        TokenKind::Eq | TokenKind::Neq => EQUALITY,
        TokenKind::Lt | TokenKind::Gt | TokenKind::Lte | TokenKind::Gte => COMPARISON,
        TokenKind::Plus | TokenKind::Minus => SUM,
        TokenKind::Star | TokenKind::Slash => PRODUCT,
        TokenKind::LParen => CALL,
        TokenKind::LBracket | TokenKind::Dot => INDEX,
        _ => LOWEST,
    }
}

pub struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    pos: usize,
    depth: usize,
    /// Recursion depth of statements/blocks and `else if` chains. Kept
    /// separate from `depth` so a deep expression inside a statement does not
    /// consume the statement budget (and vice versa); both are bounded by
    /// `MAX_DEPTH`, which is safe in debug builds.
    stmt_depth: usize,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: Vec<Token<'a>>) -> Self {
        Self {
            tokens,
            pos: 0,
            depth: 0,
            stmt_depth: 0,
        }
    }

    fn cur(&self) -> Token<'a> {
        self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek(&self) -> Token<'a> {
        self.tokens[(self.pos + 1).min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Token<'a> {
        let tok = self.cur();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn check(&self, kind: TokenKind) -> bool {
        self.cur().kind == kind
    }

    fn eat(&mut self, kind: TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: TokenKind) -> Result<Token<'a>, Error> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(self.unexpected(&format!("expected {}", kind.describe())))
        }
    }

    fn unexpected(&self, what: &str) -> Error {
        let tok = self.cur();
        let found = if tok.kind == TokenKind::Eof {
            "end of input".to_string()
        } else {
            format!("'{}'", tok.lexeme)
        };
        Error::parse(format!("{what}, found {found}"), tok.span)
    }

    fn skip_semicolons(&mut self) {
        while self.eat(TokenKind::Semicolon) {}
    }

    pub fn parse_program(mut self) -> Result<Program, Error> {
        let mut program = Program::default();
        self.skip_semicolons();
        while !self.check(TokenKind::Eof) {
            program.stmts.push(self.parse_statement()?);
            self.skip_semicolons();
        }
        Ok(program)
    }

    fn parse_statement(&mut self) -> Result<Stmt, Error> {
        self.enter_stmt()?;
        let result = self.parse_statement_inner();
        self.leave_stmt();
        result
    }

    /// Bound statement/block nesting: 1,000 nested `for` loops or function
    /// declarations must be a syntax error, not a stack overflow.
    fn enter_stmt(&mut self) -> Result<(), Error> {
        self.stmt_depth += 1;
        if self.stmt_depth > MAX_DEPTH {
            self.stmt_depth -= 1;
            return Err(Error::parse(
                "statements nested too deeply",
                self.cur().span,
            ));
        }
        Ok(())
    }

    fn leave_stmt(&mut self) {
        self.stmt_depth -= 1;
    }

    fn parse_statement_inner(&mut self) -> Result<Stmt, Error> {
        match self.cur().kind {
            TokenKind::Let | TokenKind::Const => {
                let is_const = self.check(TokenKind::Const);
                self.parse_let(is_const)
            }
            TokenKind::Return => self.parse_return(),
            TokenKind::For => self.parse_for(),
            TokenKind::Break => {
                let span = self.advance().span;
                self.eat(TokenKind::Semicolon);
                Ok(Stmt::Break(span))
            }
            TokenKind::Continue => {
                let span = self.advance().span;
                self.eat(TokenKind::Semicolon);
                Ok(Stmt::Continue(span))
            }
            TokenKind::Fn if self.peek().kind == TokenKind::Ident => self.parse_function_decl(),
            _ => {
                let expr = self.parse_expression(LOWEST)?;
                self.eat(TokenKind::Semicolon);
                Ok(Stmt::Expr(expr))
            }
        }
    }

    fn parse_let(&mut self, is_const: bool) -> Result<Stmt, Error> {
        let start = self.advance().span.start; // let / const
        let name_tok = self.expect(TokenKind::Ident)?;
        let name = Ident {
            name: name_tok.lexeme.to_string(),
            span: name_tok.span,
        };
        let ty = if self.eat(TokenKind::Colon) {
            Some(self.parse_type_name()?)
        } else {
            None
        };
        self.expect(TokenKind::Assign)?;
        let value = self.parse_expression(LOWEST)?;
        let end = value.span().end;
        self.eat(TokenKind::Semicolon);
        Ok(Stmt::Let {
            name,
            ty,
            value,
            is_const,
            span: Span::new(start, end),
        })
    }

    fn parse_type_name(&mut self) -> Result<TypeName, Error> {
        let tok = self.cur();
        let ty = match tok.kind {
            TokenKind::Ident => TypeName::parse(tok.lexeme),
            TokenKind::Fn => Some(TypeName::Fn),
            TokenKind::Null => Some(TypeName::Null),
            _ => None,
        };
        match ty {
            Some(ty) => {
                self.advance();
                Ok(ty)
            }
            None => Err(Error::parse(
                format!("unknown type '{}'", tok.lexeme),
                tok.span,
            )),
        }
    }

    fn parse_return(&mut self) -> Result<Stmt, Error> {
        let start = self.advance().span.start;
        if self.eat(TokenKind::Semicolon) {
            return Ok(Stmt::Return {
                value: None,
                span: Span::new(start, start + 6),
            });
        }
        let value = self.parse_expression(LOWEST)?;
        let end = value.span().end;
        self.eat(TokenKind::Semicolon);
        Ok(Stmt::Return {
            value: Some(value),
            span: Span::new(start, end),
        })
    }

    fn parse_for(&mut self) -> Result<Stmt, Error> {
        let start = self.advance().span.start; // for
        self.expect(TokenKind::LParen)?;

        let init = if self.check(TokenKind::Semicolon) {
            self.advance();
            None
        } else if self.check(TokenKind::Let) || self.check(TokenKind::Const) {
            let is_const = self.check(TokenKind::Const);
            Some(Box::new(self.parse_let(is_const)?))
        } else {
            let expr = self.parse_expression(LOWEST)?;
            self.eat(TokenKind::Semicolon);
            Some(Box::new(Stmt::Expr(expr)))
        };

        let cond = if self.check(TokenKind::Semicolon) {
            None
        } else {
            Some(self.parse_expression(LOWEST)?)
        };
        self.expect(TokenKind::Semicolon)?;

        let post = if self.check(TokenKind::RParen) {
            None
        } else {
            Some(self.parse_expression(LOWEST)?)
        };
        self.expect(TokenKind::RParen)?;

        let body = self.parse_block()?;
        let span = Span::new(start, body.span.end);
        Ok(Stmt::For {
            init,
            cond,
            post,
            body,
            span,
        })
    }

    fn parse_block(&mut self) -> Result<Block, Error> {
        let open = self.expect(TokenKind::LBrace)?;
        let mut stmts = Vec::new();
        self.skip_semicolons();
        while !self.check(TokenKind::RBrace) {
            if self.check(TokenKind::Eof) {
                return Err(self.unexpected("expected '}'"));
            }
            stmts.push(self.parse_statement()?);
            self.skip_semicolons();
        }
        let close = self.advance(); // }
        Ok(Block {
            stmts,
            span: Span::new(open.span.start, close.span.end),
        })
    }

    fn parse_function_decl(&mut self) -> Result<Stmt, Error> {
        let fn_tok = self.advance(); // fn
        let name_tok = self.expect(TokenKind::Ident)?;
        let name = Ident {
            name: name_tok.lexeme.to_string(),
            span: name_tok.span,
        };
        let (params, ret, body, span) = self.parse_function_parts(fn_tok.span.start)?;
        let value = Expr::Function {
            params,
            ret,
            body,
            span,
        };
        self.eat(TokenKind::Semicolon);
        Ok(Stmt::Let {
            name,
            ty: None,
            value,
            is_const: false,
            span,
        })
    }

    fn parse_function_parts(
        &mut self,
        start: usize,
    ) -> Result<(Vec<Param>, Option<TypeName>, Block, Span), Error> {
        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        if !self.check(TokenKind::RParen) {
            loop {
                let name_tok = self.expect(TokenKind::Ident)?;
                let name = Ident {
                    name: name_tok.lexeme.to_string(),
                    span: name_tok.span,
                };
                let ty = if self.eat(TokenKind::Colon) {
                    Some(self.parse_type_name()?)
                } else {
                    None
                };
                params.push(Param { name, ty });
                if !self.eat(TokenKind::Comma) {
                    break;
                }
                if self.check(TokenKind::RParen) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen)?;
        let ret = if self.eat(TokenKind::Arrow) {
            Some(self.parse_type_name()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        let span = Span::new(start, body.span.end);
        Ok((params, ret, body, span))
    }

    fn parse_expression(&mut self, precedence: Prec) -> Result<Expr, Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.depth -= 1;
            return Err(Error::parse(
                "expression nested too deeply",
                self.cur().span,
            ));
        }
        let result = self.parse_expression_inner(precedence);
        self.depth -= 1;
        result
    }

    fn parse_expression_inner(&mut self, precedence: Prec) -> Result<Expr, Error> {
        let mut left = self.parse_prefix()?;
        while precedence < precedence_of(self.cur().kind)
            && !matches!(
                self.cur().kind,
                TokenKind::Eof
                    | TokenKind::Semicolon
                    | TokenKind::Comma
                    | TokenKind::RParen
                    | TokenKind::RBracket
                    | TokenKind::RBrace
                    | TokenKind::Colon
            )
        {
            left = self.parse_infix(left)?;
        }
        Ok(left)
    }

    fn parse_prefix(&mut self) -> Result<Expr, Error> {
        let tok = self.cur();
        match tok.kind {
            TokenKind::Ident => {
                self.advance();
                Ok(Expr::Ident(Ident {
                    name: tok.lexeme.to_string(),
                    span: tok.span,
                }))
            }
            TokenKind::Int => {
                self.advance();
                let value = tok
                    .lexeme
                    .parse::<i64>()
                    .map_err(|_| Error::parse("integer literal is out of range", tok.span))?;
                Ok(Expr::Int {
                    value,
                    span: tok.span,
                })
            }
            TokenKind::Str => {
                self.advance();
                Ok(Expr::Str {
                    value: cook_string(tok.lexeme),
                    span: tok.span,
                })
            }
            TokenKind::True | TokenKind::False => {
                self.advance();
                Ok(Expr::Bool {
                    value: tok.kind == TokenKind::True,
                    span: tok.span,
                })
            }
            TokenKind::Null => {
                self.advance();
                Ok(Expr::Null { span: tok.span })
            }
            TokenKind::Minus => {
                self.advance();
                let operand = self.parse_expression(PREFIX)?;
                let span = Span::new(tok.span.start, operand.span().end);
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    operand: Box::new(operand),
                    span,
                })
            }
            TokenKind::Bang => {
                self.advance();
                let operand = self.parse_expression(PREFIX)?;
                let span = Span::new(tok.span.start, operand.span().end);
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    operand: Box::new(operand),
                    span,
                })
            }
            TokenKind::LParen => {
                self.advance();
                let expr = self.parse_expression(LOWEST)?;
                self.expect(TokenKind::RParen)?;
                Ok(expr)
            }
            TokenKind::LBracket => self.parse_array_literal(),
            TokenKind::LBrace => self.parse_object_literal(),
            TokenKind::Fn => {
                let start = tok.span.start;
                self.advance();
                let (params, ret, body, span) = self.parse_function_parts(start)?;
                Ok(Expr::Function {
                    params,
                    ret,
                    body,
                    span,
                })
            }
            TokenKind::If => self.parse_if(),
            _ => Err(self.unexpected("expected an expression")),
        }
    }

    fn parse_array_literal(&mut self) -> Result<Expr, Error> {
        let start = self.expect(TokenKind::LBracket)?.span.start;
        let mut elements = Vec::new();
        while !self.check(TokenKind::RBracket) {
            elements.push(self.parse_expression(LOWEST)?);
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(TokenKind::RBracket)?.span.end;
        Ok(Expr::Array {
            elements,
            span: Span::new(start, end),
        })
    }

    fn parse_object_literal(&mut self) -> Result<Expr, Error> {
        let start = self.expect(TokenKind::LBrace)?.span.start;
        let mut pairs: Vec<(Ident, Expr)> = Vec::new();
        while !self.check(TokenKind::RBrace) {
            let key_tok = self.cur();
            let key = match key_tok.kind {
                TokenKind::Ident => Ident {
                    name: key_tok.lexeme.to_string(),
                    span: key_tok.span,
                },
                TokenKind::Str => Ident {
                    name: cook_string(key_tok.lexeme),
                    span: key_tok.span,
                },
                _ => return Err(self.unexpected("expected an object key")),
            };
            if pairs.iter().any(|(k, _)| k.name == key.name) {
                return Err(Error::parse(
                    format!("duplicate object key '{}'", key.name),
                    key.span,
                ));
            }
            self.advance();
            self.expect(TokenKind::Colon)?;
            let value = self.parse_expression(LOWEST)?;
            pairs.push((key, value));
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(TokenKind::RBrace)?.span.end;
        Ok(Expr::Object {
            pairs,
            span: Span::new(start, end),
        })
    }

    fn parse_if(&mut self) -> Result<Expr, Error> {
        // `else if` recurses directly (not through parse_expression), so it
        // needs the same bound as statements.
        self.enter_stmt()?;
        let result = self.parse_if_inner();
        self.leave_stmt();
        result
    }

    fn parse_if_inner(&mut self) -> Result<Expr, Error> {
        let start = self.advance().span.start; // if
        self.expect(TokenKind::LParen)?;
        let cond = self.parse_expression(LOWEST)?;
        self.expect(TokenKind::RParen)?;
        let then_branch = self.parse_block()?;
        let mut end = then_branch.span.end;
        let else_branch = if self.eat(TokenKind::Else) {
            if self.check(TokenKind::If) {
                let nested = self.parse_if()?;
                let span = nested.span();
                end = span.end;
                Some(Block {
                    stmts: vec![Stmt::Expr(nested)],
                    span,
                })
            } else {
                let block = self.parse_block()?;
                end = block.span.end;
                Some(block)
            }
        } else {
            None
        };
        Ok(Expr::If {
            cond: Box::new(cond),
            then_branch,
            else_branch,
            span: Span::new(start, end),
        })
    }

    fn parse_infix(&mut self, left: Expr) -> Result<Expr, Error> {
        let tok = self.cur();
        match tok.kind {
            TokenKind::LParen => self.parse_call(left),
            TokenKind::LBracket => {
                self.advance();
                let index = self.parse_expression(LOWEST)?;
                let end = self.expect(TokenKind::RBracket)?.span.end;
                let span = Span::new(left.span().start, end);
                Ok(Expr::Index {
                    object: Box::new(left),
                    index: Box::new(index),
                    span,
                })
            }
            TokenKind::Dot => {
                self.advance();
                let member_tok = self.expect(TokenKind::Ident)?;
                let member = Ident {
                    name: member_tok.lexeme.to_string(),
                    span: member_tok.span,
                };
                let span = Span::new(left.span().start, member_tok.span.end);
                Ok(Expr::Member {
                    object: Box::new(left),
                    member,
                    span,
                })
            }
            TokenKind::Assign
            | TokenKind::PlusAssign
            | TokenKind::MinusAssign
            | TokenKind::StarAssign
            | TokenKind::SlashAssign => {
                let op = match tok.kind {
                    TokenKind::Assign => AssignOp::Assign,
                    TokenKind::PlusAssign => AssignOp::Add,
                    TokenKind::MinusAssign => AssignOp::Sub,
                    TokenKind::StarAssign => AssignOp::Mul,
                    TokenKind::SlashAssign => AssignOp::Div,
                    _ => unreachable!(),
                };
                let target = match left {
                    Expr::Ident(ident) => ident,
                    other => {
                        return Err(Error::parse("invalid assignment target", other.span()));
                    }
                };
                self.advance();
                let value = self.parse_expression(ASSIGNMENT - 1)?;
                let span = Span::new(target.span.start, value.span().end);
                Ok(Expr::Assign {
                    target,
                    op,
                    value: Box::new(value),
                    span,
                })
            }
            _ => {
                let op = match tok.kind {
                    TokenKind::Plus => BinaryOp::Add,
                    TokenKind::Minus => BinaryOp::Sub,
                    TokenKind::Star => BinaryOp::Mul,
                    TokenKind::Slash => BinaryOp::Div,
                    TokenKind::Eq => BinaryOp::Eq,
                    TokenKind::Neq => BinaryOp::Neq,
                    TokenKind::Lt => BinaryOp::Lt,
                    TokenKind::Gt => BinaryOp::Gt,
                    TokenKind::Lte => BinaryOp::Lte,
                    TokenKind::Gte => BinaryOp::Gte,
                    TokenKind::AndAnd => BinaryOp::And,
                    TokenKind::OrOr => BinaryOp::Or,
                    _ => return Err(self.unexpected("expected an operator")),
                };
                let prec = precedence_of(tok.kind);
                self.advance();
                let right = self.parse_expression(prec)?;
                let span = Span::new(left.span().start, right.span().end);
                Ok(Expr::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                    span,
                })
            }
        }
    }

    fn parse_call(&mut self, callee: Expr) -> Result<Expr, Error> {
        self.expect(TokenKind::LParen)?;
        let mut args = Vec::new();
        while !self.check(TokenKind::RParen) {
            args.push(self.parse_expression(LOWEST)?);
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(TokenKind::RParen)?.span.end;
        let span = Span::new(callee.span().start, end);
        Ok(Expr::Call {
            callee: Box::new(callee),
            args,
            span,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::source::Source;

    fn parse(input: &str) -> Result<Program, Error> {
        let source = Source::new("t.kx", input);
        let tokens = Lexer::new(&source).tokenize()?;
        Parser::new(tokens).parse_program()
    }

    fn parse_err(input: &str) -> String {
        parse(input).expect_err("expected parse error").message
    }

    #[test]
    fn let_and_const() {
        let program = parse("let x: int = 1; const y = x;").unwrap();
        assert_eq!(program.stmts.len(), 2);
        match &program.stmts[0] {
            Stmt::Let {
                name, ty, is_const, ..
            } => {
                assert_eq!(name.name, "x");
                assert_eq!(*ty, Some(TypeName::Int));
                assert!(!is_const);
            }
            other => panic!("unexpected {other:?}"),
        }
        match &program.stmts[1] {
            Stmt::Let { is_const, .. } => assert!(is_const),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn precedence_and_associativity() {
        let program = parse("1 + 2 * 3 - 4;").unwrap();
        let Stmt::Expr(Expr::Binary {
            op: BinaryOp::Sub,
            left,
            ..
        }) = &program.stmts[0]
        else {
            panic!("unexpected shape");
        };
        let Expr::Binary {
            op: BinaryOp::Add,
            right,
            ..
        } = left.as_ref()
        else {
            panic!("unexpected shape");
        };
        assert!(matches!(
            right.as_ref(),
            Expr::Binary {
                op: BinaryOp::Mul,
                ..
            }
        ));

        let program = parse("x = y = 1;").unwrap();
        let Stmt::Expr(Expr::Assign { value, .. }) = &program.stmts[0] else {
            panic!("unexpected shape");
        };
        assert!(matches!(value.as_ref(), Expr::Assign { .. }));
    }

    #[test]
    fn functions_and_calls() {
        let program = parse("fn add(a: int, b: int) -> int { return a + b; } add(1, 2);").unwrap();
        assert_eq!(program.stmts.len(), 2);
        let Stmt::Let {
            value: Expr::Function { params, ret, .. },
            ..
        } = &program.stmts[0]
        else {
            panic!("unexpected shape");
        };
        assert_eq!(params.len(), 2);
        assert_eq!(*ret, Some(TypeName::Int));
    }

    #[test]
    fn containers() {
        let program = parse("[1, 2,]; { a: 1, \"b\": 2, };").unwrap();
        assert_eq!(program.stmts.len(), 2);
    }

    #[test]
    fn if_else_chain() {
        let program = parse("if (a) { 1; } else if (b) { 2; } else { 3; }").unwrap();
        let Stmt::Expr(Expr::If {
            else_branch: Some(block),
            ..
        }) = &program.stmts[0]
        else {
            panic!("unexpected shape");
        };
        assert_eq!(block.stmts.len(), 1);
        assert!(matches!(block.stmts[0], Stmt::Expr(Expr::If { .. })));
    }

    #[test]
    fn for_forms() {
        assert_eq!(
            parse("for (let i = 0; i < 3; i += 1) { }")
                .unwrap()
                .stmts
                .len(),
            1
        );
        assert_eq!(parse("for (;;) { }").unwrap().stmts.len(), 1);
        assert_eq!(parse("for (; a; ) { }").unwrap().stmts.len(), 1);
    }

    #[test]
    fn assignment_targets() {
        assert!(parse("x = 1;").is_ok());
        assert!(parse_err("o.x = 1;").contains("invalid assignment target"));
        assert!(parse_err("a[0] = 1;").contains("invalid assignment target"));
    }

    #[test]
    fn errors() {
        assert!(parse_err("let x = ;").contains("expected an expression"));
        assert!(parse_err("let x: float = 1;").contains("unknown type"));
        assert!(parse_err("[1, 2;").contains("expected"));
        assert!(parse_err("{ a 1 };").contains("expected ':'"));
        assert!(parse_err("{ a: 1, a: 2 };").contains("duplicate object key"));
        let deep = "[".repeat(600);
        assert!(parse_err(&deep).contains("too deeply"));
    }

    #[test]
    fn deep_statement_nesting_is_an_error_not_a_crash() {
        let nested_for = format!(
            "{}for (;;) {{}}{}",
            "for (;;) {".repeat(1000),
            "}".repeat(1000)
        );
        assert!(parse_err(&nested_for).contains("too deeply"));

        let nested_fn = format!("{}fn f() {{}}{}", "fn f() {".repeat(1000), "}".repeat(1000));
        assert!(parse_err(&nested_fn).contains("too deeply"));

        let else_if = format!(
            "if (true) {{}} {} else {{}}",
            "else if (true) {} ".repeat(3000)
        );
        assert!(parse_err(&else_if).contains("too deeply"));
    }
}
