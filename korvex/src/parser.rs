//! Pratt parser.

use crate::ast::Program;
use crate::error::Error;
use crate::source::Source;
use crate::token::Token;

pub struct Parser<'a> {
    #[allow(dead_code)]
    tokens: Vec<Token<'a>>,
    #[allow(dead_code)]
    source: &'a Source,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: Vec<Token<'a>>, source: &'a Source) -> Self {
        Self { tokens, source }
    }

    pub fn parse_program(self) -> Result<Program, Error> {
        Ok(Program::default())
    }
}
