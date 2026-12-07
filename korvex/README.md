# korvex

The Korvex language implementation: lexer, Pratt parser, bytecode compiler, register-based VM, cycle-collecting GC, REPL and CLI.

```bash
cargo run --release -- run examples/tour.kx   # run a program
cargo run --release                          # REPL
cargo run --release -- build examples/tour.kx -o tour  # standalone binary
```

## Layout

```text
src/
├── main.rs      entry point
├── lib.rs       public API (run_source, compile_source)
├── source.rs    spans and line/column mapping
├── error.rs     error kinds, traces, rendering
├── token.rs     token kinds
├── lexer.rs     tokenizer
├── ast.rs       syntax tree
├── parser.rs    Pratt parser (depth-limited)
├── bytecode.rs  instruction set and prototypes
├── interner.rs  constant strings
├── value.rs     runtime values, formatting, equality
├── gc.rs        heap and mark-sweep cycle collector
├── compiler.rs  AST -> bytecode
├── vm.rs        the register machine
├── serial.rs    .kxb bytecode format
├── package.rs   self-contained executables
├── repl.rs      interactive shell
└── cli.rs       argument handling
```

## Quality gates

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench
```

Docs: [SPEC](docs/SPEC.md) · [ARCHITECTURE](docs/ARCHITECTURE.md) · [SECURITY](docs/SECURITY.md) · [BENCHMARKS](docs/BENCHMARKS.md) · [AUDIT](docs/AUDIT.md).
