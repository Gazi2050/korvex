# Korvex

**A fast, lightweight, safe interpreted language written in Rust.**

Korvex is small on purpose: seven value types, one loop keyword, optional
type annotations, and a register-based bytecode VM that is quick to start
and quick to run. It is 100% safe Rust (`#![forbid(unsafe_code)]`) with zero
runtime dependencies.

## Quick start

```bash
cd korvex
cargo build --release

./target/release/korvex run examples/tour.kx
./target/release/korvex                    # REPL
```

## Usage

```
korvex                     start the interactive REPL
korvex run <file>          run a .kx source file or .kxb bytecode file
korvex emit <file.kx>      compile to bytecode (-o <out.kxb>)
korvex build <file.kx>     package a standalone executable (-o <out>)
                           [--vm-bin <path-to-vm-binary>]
korvex --version
korvex --help
```

Exit codes: `0` success, `1` program error, `64` usage error.

### Standalone executables

`korvex build` appends the compiled bytecode to a copy of the VM binary.
The result is one file that runs on its own, with no Korvex installed:

```bash
korvex build app.kx -o app
./app
```

The bytecode is platform independent; the *binary* is not. Build one per
target OS/CPU (Linux, macOS, Windows; x86_64 or aarch64) on that platform
or in CI.

## The language in 30 lines

```kx
const MAX: int = 100;
let name: string = "Korvex";
let nums: array = [10, 20, 30,];
let user: object = { name: name, age: 1, };

fn greet(person: string) -> string {
    if (len(person) > 0) { return "Hi, " + person; }
    return "Hi, guest";
}
log(greet(user.name));

fn counter() -> fn {
    let n: int = 0;
    return fn() -> int { n += 1; return n; };
}
let next = counter();
log(next(), next());

for (let i = 0; i < 3; i += 1) {
    if (i == 1) { continue; }
    log(i);
}
```

- **Values:** `null`, `bool`, `int`, `string`, `array`, `object`, `fn`.
- **One loop:** `for (init?; cond?; post?)`. Empty condition means forever;
  the `while` and `do-while` shapes are idioms over it.
- **Types are optional** and checked at runtime: `let x: int`, `fn f(a: int) -> int`.
- **Errors are loud:** no silent `null`s, no panics, overflow and division
  by zero are errors.
- Comments: `//` and nested `/* */`. Extension: `.kx`.

The full definition is in [docs/SPEC.md](docs/SPEC.md); internals are in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Why it is fast and light

- Register-based bytecode VM (fewer instructions than a stack machine).
- Superinstructions (`AddK`, `Inc`, fused loop-compare jumps), constant
  folding, and top-level script bindings compiled to locals.
- One small static binary, instant startup, no runtime to install.

See [docs/BENCHMARKS.md](docs/BENCHMARKS.md) for measured numbers.

## Safety

- `#![forbid(unsafe_code)]` across the whole crate.
- No panics on any input: register access is bounds-safe, jumps are
  saturating, depths are limited, and bytecode deserialization validates
  every length and index.
- No memory leaks: a mark–sweep collector breaks reference cycles.
- The language itself has no file or network access.

## Development

```bash
cargo test          # unit, conformance, CLI and property tests
cargo clippy -- -D warnings
cargo fmt --check
cargo bench         # VM micro-benchmarks
scripts/bench-compare.sh   # compare with other implementations (if installed)
```
