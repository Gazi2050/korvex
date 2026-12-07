//! Interactive REPL with multiline input and persistent state.

use crate::compiler::Compiler;
use crate::error::Error;
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::source::Source;
use crate::value::{Value, format_value};
use crate::vm::Vm;
use std::io::{BufRead, Write};

/// Result of feeding one line to the REPL.
#[derive(Debug)]
pub enum Outcome {
    /// The input is incomplete; wait for more lines.
    Continue,
    /// The input ran; the value is the program's result.
    Value(Value),
    /// The input failed to lex, parse, compile or run.
    Error(Error),
}

/// True when the error just means "more input may fix this".
fn is_incomplete(error: &Error) -> bool {
    error.message.starts_with("unterminated") || error.message.contains("end of input")
}

/// Append a line to `buffer` and try to run it.
pub fn feed(vm: &mut Vm, buffer: &mut String, line: &str) -> Outcome {
    if !buffer.is_empty() {
        buffer.push('\n');
    }
    buffer.push_str(line);

    let source = Source::new("<repl>", buffer.as_str());
    let tokens = match Lexer::new(&source).tokenize() {
        Ok(tokens) => tokens,
        Err(error) if is_incomplete(&error) => return Outcome::Continue,
        Err(error) => return Outcome::Error(error),
    };
    let program = match Parser::new(tokens).parse_program() {
        Ok(program) => program,
        Err(error) if is_incomplete(&error) => return Outcome::Continue,
        Err(error) => return Outcome::Error(error),
    };
    if program.stmts.is_empty() {
        buffer.clear();
        return Outcome::Value(Value::Null);
    }
    let result = Compiler::compile_repl(&program, &source)
        .and_then(|module| vm.run_module(&module, &source));
    match result {
        Ok(value) => {
            buffer.clear();
            Outcome::Value(value)
        }
        Err(error) => Outcome::Error(error),
    }
}

fn render_error(error: &Error, text: &str) -> String {
    let source = Source::new("<repl>", text);
    error.render(&source)
}

pub fn run() -> i32 {
    let stdin = std::io::stdin();
    let mut vm = Vm::new();
    let mut buffer = String::new();
    let mut lines = stdin.lock().lines();

    loop {
        let prompt = if buffer.is_empty() { ">> " } else { ".. " };
        print!("{prompt}");
        if std::io::stdout().flush().is_err() {
            return 0;
        }
        let line = match lines.next() {
            Some(Ok(line)) => line,
            Some(Err(_)) | None => {
                println!();
                return 0;
            }
        };
        if buffer.is_empty() && matches!(line.trim(), ":quit" | ":q" | "exit") {
            return 0;
        }
        match feed(&mut vm, &mut buffer, &line) {
            Outcome::Continue => {}
            Outcome::Value(value) => {
                if !matches!(value, Value::Null) {
                    println!("{}", format_value(&value));
                }
            }
            Outcome::Error(error) => {
                eprintln!("{}", render_error(&error, &buffer));
                buffer.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io;
    use std::rc::Rc;

    #[derive(Clone, Default)]
    struct SharedOutput(Rc<RefCell<Vec<u8>>>);

    impl Write for SharedOutput {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn vm() -> (Vm, SharedOutput) {
        let out = SharedOutput::default();
        (Vm::with_output(Box::new(out.clone())), out)
    }

    #[test]
    fn multiline_function_then_call() {
        let (mut vm, out) = vm();
        let mut buffer = String::new();
        assert!(matches!(
            feed(&mut vm, &mut buffer, "fn f(n) {"),
            Outcome::Continue
        ));
        assert!(matches!(
            feed(&mut vm, &mut buffer, "  return n * 2;"),
            Outcome::Continue
        ));
        assert!(matches!(
            feed(&mut vm, &mut buffer, "}"),
            Outcome::Value(Value::Null)
        ));
        match feed(&mut vm, &mut buffer, "f(21);") {
            Outcome::Value(Value::Int(42)) => {}
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(String::from_utf8(out.0.borrow().clone()).unwrap(), "");
    }

    #[test]
    fn state_persists_and_errors_do_not_kill_the_session() {
        let (mut vm, _out) = vm();
        let mut buffer = String::new();
        assert!(matches!(
            feed(&mut vm, &mut buffer, "let x = 40;"),
            Outcome::Value(Value::Null)
        ));
        match feed(&mut vm, &mut buffer, "x + 2;") {
            Outcome::Value(Value::Int(42)) => {}
            other => panic!("unexpected {other:?}"),
        }
        match feed(&mut vm, &mut buffer, "1 / 0;") {
            Outcome::Error(error) => {
                assert!(error.message.contains("division by zero"));
                buffer.clear(); // the REPL loop clears after rendering
            }
            other => panic!("unexpected {other:?}"),
        }
        match feed(&mut vm, &mut buffer, "x;") {
            Outcome::Value(Value::Int(40)) => {}
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn unterminated_string_waits_for_more() {
        let (mut vm, _out) = vm();
        let mut buffer = String::new();
        assert!(matches!(
            feed(&mut vm, &mut buffer, "let s = \"abc"),
            Outcome::Continue
        ));
        assert!(matches!(
            feed(&mut vm, &mut buffer, "def\";"),
            Outcome::Value(Value::Null)
        ));
    }

    #[test]
    fn logs_go_to_the_vm_output() {
        let (mut vm, out) = vm();
        let mut buffer = String::new();
        assert!(matches!(
            feed(&mut vm, &mut buffer, "log(\"hi\");"),
            Outcome::Value(Value::Null)
        ));
        assert_eq!(String::from_utf8(out.0.borrow().clone()).unwrap(), "hi\n");
    }
}
