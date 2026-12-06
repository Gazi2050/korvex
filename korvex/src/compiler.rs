//! Bytecode compiler.

use crate::ast::Program;
use crate::bytecode::Module;
use crate::error::Error;
use crate::source::Source;

pub struct Compiler;

impl Compiler {
    pub fn compile(_program: &Program, _source: &Source) -> Result<Module, Error> {
        Ok(Module {
            functions: Vec::new(),
        })
    }
}
