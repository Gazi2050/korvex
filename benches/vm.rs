//! Micro-benchmarks for the Korvex VM. Run with `cargo bench`.
//!
//! Deliberately dependency-free: a few timed programs are enough to track
//! regressions and to compare against other implementations.

use korvex::compiler::Compiler;
use korvex::lexer::Lexer;
use korvex::parser::Parser;
use korvex::source::Source;
use korvex::vm::Vm;
use std::hint::black_box;
use std::time::Instant;

fn bench(name: &str, src: &str, iterations: u32) {
    let source = Source::new(name, src);
    let tokens = Lexer::new(&source).tokenize().expect("lex");
    let program = Parser::new(tokens).parse_program().expect("parse");
    let module = Compiler::compile(&program, &source).expect("compile");

    // Warm up once, then measure.
    let mut vm = Vm::with_output(Box::new(std::io::sink()));
    vm.run_module(&module, &source).expect("warmup");

    let start = Instant::now();
    for _ in 0..iterations {
        let mut vm = Vm::with_output(Box::new(std::io::sink()));
        black_box(vm.run_module(&module, &source).expect("run"));
    }
    let per_iter = start.elapsed().as_secs_f64() * 1000.0 / iterations as f64;
    println!("{name:<24} {per_iter:>10.3} ms/iter");
}

fn main() {
    println!("korvex VM benchmarks (release build)");
    bench(
        "fib(25)",
        "fn fib(n) { if (n < 2) { return n; } return fib(n - 1) + fib(n - 2); } fib(25);",
        3,
    );
    bench(
        "loop sum 1M",
        "let sum = 0; for (let i = 0; i < 1000000; i += 1) { sum += i; } sum;",
        3,
    );
    bench(
        "loop sum fn 1M",
        "fn work() { let sum = 0; for (let i = 0; i < 1000000; i += 1) { sum += i; } return sum; } work();",
        3,
    );
    bench(
        "call overhead 300k",
        "fn add(a, b) { return a + b; } let s = 0; for (let i = 0; i < 300000; i += 1) { s = add(s, 1); } s;",
        3,
    );
    bench(
        "object access 1M",
        "let o = { a: 1, b: 2 }; let s = 0; for (let i = 0; i < 1000000; i += 1) { s += o.a + o.b; } s;",
        3,
    );
    bench(
        "array access 1M",
        "let a = [1, 2, 3, 4, 5, 6, 7, 8]; let s = 0; for (let i = 0; i < 1000000; i += 1) { s += a[3]; } s;",
        3,
    );
    bench(
        "string build 20k",
        "let s = \"\"; for (let i = 0; i < 20000; i += 1) { s += \"x\"; } len(s);",
        3,
    );
    bench(
        "var-bound loop fn 1M",
        "fn work(n) { let sum = 0; for (let i = 0; i < n; i += 1) { sum += i; } return sum; } work(1000000);",
        3,
    );
}
