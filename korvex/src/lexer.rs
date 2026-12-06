//! Lexer.

use crate::error::Error;
use crate::source::Source;
use crate::token::Token;

pub struct Lexer<'a> {
    #[allow(dead_code)]
    source: &'a Source,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a Source) -> Self {
        Self { source }
    }

    pub fn tokenize(&self) -> Result<Vec<Token>, Error> {
        Ok(Vec::new())
    }
}
