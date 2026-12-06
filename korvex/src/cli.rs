//! Command-line interface.

use crate::repl;
use crate::source::Source;
use std::io::Write;

const HELP: &str = "\
korvex - a fast, lightweight, safe interpreted language

usage:
  korvex                 start the interactive REPL
  korvex run <file.kx>   run a Korvex program
  korvex --version       print the version
  korvex --help          print this help
";

/// Exit codes: 0 success, 1 program error, 64 usage error.
pub fn main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => repl::run(),
        Some("run") => match args.get(1) {
            Some(path) => run_file(path),
            None => {
                eprintln!("error: 'run' needs a file path");
                eprintln!("{HELP}");
                64
            }
        },
        Some("--version" | "-V") => {
            println!("korvex {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("--help" | "-h") => {
            print!("{HELP}");
            0
        }
        Some(other) => {
            eprintln!("error: unknown command '{other}'");
            eprintln!("{HELP}");
            64
        }
    }
}

fn run_file(path: &str) -> i32 {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: cannot read '{path}': {err}");
            return 1;
        }
    };
    let source = Source::new(path, &text);
    match crate::run_source(path, &text) {
        Ok(_) => 0,
        Err(error) => {
            let mut stderr = std::io::stderr();
            let _ = writeln!(stderr, "{}", error.render(&source));
            1
        }
    }
}
