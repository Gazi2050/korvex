//! Register-based virtual machine.

use crate::bytecode::Module;
use crate::error::Error;
use crate::source::Source;
use crate::value::Value;

pub struct Vm;

impl Vm {
    pub fn run(_module: &Module, _source: &Source) -> Result<Value, Error> {
        Ok(Value::Null)
    }
}
