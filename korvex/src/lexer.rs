//! Lexer: turns source text into a token stream.

use crate::error::Error;
use crate::source::{Source, Span};
use crate::token::{Token, TokenKind};

pub struct Lexer<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a Source) -> Self {
        Self {
            text: source.text(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos + 1).copied()
    }

    fn bump(&mut self) {
        self.pos += 1;
    }

    fn skip_trivia(&mut self) -> Result<(), Error> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.bump(),
                Some(b'/') if self.peek_next() == Some(b'/') => {
                    while let Some(c) = self.peek() {
                        if c == b'\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                Some(b'/') if self.peek_next() == Some(b'*') => self.skip_block_comment()?,
                _ => return Ok(()),
            }
        }
    }

    fn skip_block_comment(&mut self) -> Result<(), Error> {
        let start = self.pos;
        self.bump();
        self.bump();
        let mut depth = 1usize;
        loop {
            match (self.peek(), self.peek_next()) {
                (None, _) => {
                    return Err(Error::lex(
                        "unterminated block comment",
                        Span::new(start, self.text.len()),
                    ));
                }
                (Some(b'/'), Some(b'*')) => {
                    depth += 1;
                    self.bump();
                    self.bump();
                }
                (Some(b'*'), Some(b'/')) => {
                    depth -= 1;
                    self.bump();
                    self.bump();
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => self.bump(),
            }
        }
    }

    fn read_ident(&mut self) -> Token<'a> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
            self.bump();
        }
        let lexeme = &self.text[start..self.pos];
        let kind = TokenKind::keyword(lexeme).unwrap_or(TokenKind::Ident);
        Token {
            kind,
            lexeme,
            span: Span::new(start, self.pos),
        }
    }

    fn read_int(&mut self) -> Result<Token<'a>, Error> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.bump();
        }
        let lexeme = &self.text[start..self.pos];
        if lexeme.parse::<i64>().is_err() {
            return Err(Error::lex(
                format!("integer literal '{lexeme}' is out of range"),
                Span::new(start, self.pos),
            ));
        }
        Ok(Token {
            kind: TokenKind::Int,
            lexeme,
            span: Span::new(start, self.pos),
        })
    }

    fn read_string(&mut self) -> Result<Token<'a>, Error> {
        let start = self.pos;
        self.bump(); // opening quote
        loop {
            match self.peek() {
                None => {
                    return Err(Error::lex(
                        "unterminated string",
                        Span::new(start, self.text.len()),
                    ));
                }
                Some(b'"') => {
                    self.bump();
                    return Ok(Token {
                        kind: TokenKind::Str,
                        lexeme: &self.text[start..self.pos],
                        span: Span::new(start, self.pos),
                    });
                }
                Some(b'\\') => {
                    let escape_start = self.pos;
                    self.bump();
                    match self.peek() {
                        Some(b'n' | b't' | b'r' | b'\\' | b'"' | b'0') => self.bump(),
                        Some(c) => {
                            return Err(Error::lex(
                                format!("unknown escape '\\{}'", c as char),
                                Span::new(escape_start, self.pos + 1),
                            ));
                        }
                        None => {
                            return Err(Error::lex(
                                "unterminated string",
                                Span::new(start, self.text.len()),
                            ));
                        }
                    }
                }
                Some(_) => self.bump(),
            }
        }
    }

    fn single(&mut self, kind: TokenKind) -> Token<'a> {
        let start = self.pos;
        self.bump();
        Token {
            kind,
            lexeme: &self.text[start..self.pos],
            span: Span::new(start, self.pos),
        }
    }

    fn double(&mut self, kind: TokenKind) -> Token<'a> {
        let start = self.pos;
        self.bump();
        self.bump();
        Token {
            kind,
            lexeme: &self.text[start..self.pos],
            span: Span::new(start, self.pos),
        }
    }

    pub fn next_token(&mut self) -> Result<Token<'a>, Error> {
        self.skip_trivia()?;
        let start = self.pos;
        let tok = match self.peek() {
            None => Token {
                kind: TokenKind::Eof,
                lexeme: "",
                span: Span::new(start, start),
            },
            Some(c) => match c {
                b'+' if self.peek_next() == Some(b'=') => self.double(TokenKind::PlusAssign),
                b'-' if self.peek_next() == Some(b'=') => self.double(TokenKind::MinusAssign),
                b'*' if self.peek_next() == Some(b'=') => self.double(TokenKind::StarAssign),
                b'/' if self.peek_next() == Some(b'=') => self.double(TokenKind::SlashAssign),
                b'=' if self.peek_next() == Some(b'=') => self.double(TokenKind::Eq),
                b'!' if self.peek_next() == Some(b'=') => self.double(TokenKind::Neq),
                b'<' if self.peek_next() == Some(b'=') => self.double(TokenKind::Lte),
                b'>' if self.peek_next() == Some(b'=') => self.double(TokenKind::Gte),
                b'&' if self.peek_next() == Some(b'&') => self.double(TokenKind::AndAnd),
                b'|' if self.peek_next() == Some(b'|') => self.double(TokenKind::OrOr),
                b'-' if self.peek_next() == Some(b'>') => self.double(TokenKind::Arrow),
                b'+' => self.single(TokenKind::Plus),
                b'-' => self.single(TokenKind::Minus),
                b'*' => self.single(TokenKind::Star),
                b'/' => self.single(TokenKind::Slash),
                b'=' => self.single(TokenKind::Assign),
                b'<' => self.single(TokenKind::Lt),
                b'>' => self.single(TokenKind::Gt),
                b'!' => self.single(TokenKind::Bang),
                b';' => self.single(TokenKind::Semicolon),
                b',' => self.single(TokenKind::Comma),
                b':' => self.single(TokenKind::Colon),
                b'.' => self.single(TokenKind::Dot),
                b'(' => self.single(TokenKind::LParen),
                b')' => self.single(TokenKind::RParen),
                b'{' => self.single(TokenKind::LBrace),
                b'}' => self.single(TokenKind::RBrace),
                b'[' => self.single(TokenKind::LBracket),
                b']' => self.single(TokenKind::RBracket),
                b'"' => self.read_string()?,
                c if c.is_ascii_digit() => self.read_int()?,
                c if c.is_ascii_alphabetic() || c == b'_' => self.read_ident(),
                _ => {
                    let ch = self.text[start..].chars().next().unwrap_or('\u{fffd}');
                    let span = Span::new(start, start + ch.len_utf8());
                    return Err(Error::lex(format!("unexpected character '{ch}'"), span));
                }
            },
        };
        Ok(tok)
    }

    pub fn tokenize(mut self) -> Result<Vec<Token<'a>>, Error> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            let done = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if done {
                return Ok(tokens);
            }
        }
    }
}

/// Cook a raw string lexeme (including quotes) into its value.
pub fn cook_string(raw: &str) -> String {
    let inner = &raw[1..raw.len().saturating_sub(1)];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('0') => out.push('\0'),
            // The lexer rejects these, so this only guards library misuse.
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(input: &str) -> Vec<TokenKind> {
        let source = Source::new("t.kx", input);
        let tokens = Lexer::new(&source).tokenize().expect("lexing failed");
        tokens.into_iter().map(|t| t.kind).collect()
    }

    fn lex_err(input: &str) -> String {
        let source = Source::new("t.kx", input);
        Lexer::new(&source)
            .tokenize()
            .expect_err("expected a lex error")
            .message
    }

    #[test]
    fn literals_and_keywords() {
        assert_eq!(
            kinds(
                "let x = 42; const s = \"hi\"; fn f(return if else for true false null break continue)"
            ),
            vec![
                TokenKind::Let,
                TokenKind::Ident,
                TokenKind::Assign,
                TokenKind::Int,
                TokenKind::Semicolon,
                TokenKind::Const,
                TokenKind::Ident,
                TokenKind::Assign,
                TokenKind::Str,
                TokenKind::Semicolon,
                TokenKind::Fn,
                TokenKind::Ident,
                TokenKind::LParen,
                TokenKind::Return,
                TokenKind::If,
                TokenKind::Else,
                TokenKind::For,
                TokenKind::True,
                TokenKind::False,
                TokenKind::Null,
                TokenKind::Break,
                TokenKind::Continue,
                TokenKind::RParen,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn operators() {
        assert_eq!(
            kinds("= == != < > <= >= + - * / += -= *= /= && || ! ->"),
            vec![
                TokenKind::Assign,
                TokenKind::Eq,
                TokenKind::Neq,
                TokenKind::Lt,
                TokenKind::Gt,
                TokenKind::Lte,
                TokenKind::Gte,
                TokenKind::Plus,
                TokenKind::Minus,
                TokenKind::Star,
                TokenKind::Slash,
                TokenKind::PlusAssign,
                TokenKind::MinusAssign,
                TokenKind::StarAssign,
                TokenKind::SlashAssign,
                TokenKind::AndAnd,
                TokenKind::OrOr,
                TokenKind::Bang,
                TokenKind::Arrow,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn comments_and_trivia() {
        assert_eq!(
            kinds("// line\n/* block /* nested */ still */ 1"),
            vec![TokenKind::Int, TokenKind::Eof]
        );
    }

    #[test]
    fn string_escapes_cook() {
        assert_eq!(cook_string(r#""a\nb\t\\\"""#), "a\nb\t\\\"");
        assert_eq!(cook_string(r#""\0""#), "\0");
        assert_eq!(cook_string("\"héllo\""), "héllo");
    }

    #[test]
    fn errors() {
        assert!(lex_err("\"abc").contains("unterminated string"));
        assert!(lex_err("\"a\\q\"").contains("unknown escape"));
        assert!(lex_err("/* abc").contains("unterminated block comment"));
        assert!(lex_err("9223372036854775808").contains("out of range"));
        assert!(lex_err("$").contains("unexpected character"));
        assert!(lex_err("&").contains("unexpected character"));
    }

    #[test]
    fn spans_are_exact() {
        let source = Source::new("t.kx", "let abc = 7;");
        let tokens = Lexer::new(&source).tokenize().unwrap();
        assert_eq!(tokens[1].lexeme, "abc");
        assert_eq!(tokens[1].span, Span::new(4, 7));
        assert_eq!(tokens[3].lexeme, "7");
    }
}
