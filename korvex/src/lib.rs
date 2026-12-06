#![forbid(unsafe_code)]
//! Korvex: a fast, lightweight, safe interpreted programming language.

pub mod ast;
pub mod bytecode;
pub mod cli;
pub mod compiler;
pub mod error;
pub mod gc;
pub mod interner;
pub mod lexer;
pub mod package;
pub mod parser;
pub mod repl;
pub mod serial;
pub mod source;
pub mod token;
pub mod value;
pub mod vm;

use error::Error;
use source::Source;
use value::Value;

/// Compile and run a Korvex program, returning the final value.
pub fn run_source(name: &str, text: &str) -> Result<Value, Error> {
    run_source_with_output(name, text, Box::new(std::io::stdout()))
}

/// Like [`run_source`], but writes `log` output to the given writer
/// (used by tests and embedders).
pub fn run_source_with_output(
    name: &str,
    text: &str,
    output: Box<dyn std::io::Write>,
) -> Result<Value, Error> {
    let module = compile_source(name, text)?;
    let source = Source::new(name, text);
    let mut vm = vm::Vm::with_output(output);
    vm.run_module(&module, &source)
}

/// Compile source text to a module without running it.
pub fn compile_source(name: &str, text: &str) -> Result<bytecode::Module, Error> {
    let source = Source::new(name, text);
    let tokens = lexer::Lexer::new(&source).tokenize()?;
    let program = parser::Parser::new(tokens).parse_program()?;
    compiler::Compiler::compile(&program, &source)
}

/// Read and run a Korvex source file.
pub fn run_file(path: &str) -> Result<Value, Error> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| Error::runtime(format!("cannot read '{path}': {e}"), None))?;
    run_source(path, &text)
}
