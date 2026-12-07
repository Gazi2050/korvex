# Korvex – A Fast, Lightweight, Safe Programming Language

**Korvex** is a minimal interpreted programming language built from scratch in **Rust**. It pairs a clean, simple syntax with a register-based bytecode VM, optional type annotations and a single powerful loop. It is 100% safe Rust (`#![forbid(unsafe_code)]`) with zero runtime dependencies, and it can package your programs into standalone executables for Linux, macOS and Windows.

The implementation is a lexer, Pratt parser, bytecode compiler, register-based VM, cycle-collecting GC, REPL and CLI.

## 🚀 Installation

Ensure you have [Rust](https://rustup.rs/) (stable toolchain) installed, or download a prebuilt binary from the Releases page.

### 1. Clone the Repository

```bash
git clone https://github.com/Gazi2050/Korvex.git
cd Korvex
```

### 2. Global Installation

| Platform       | One-Line Install Command                                                             | 🗑️ Uninstall                      |
| :------------- | :----------------------------------------------------------------------------------- | :-------------------------------- |
| **🐧 Linux**   | `cargo build --release && sudo mv target/release/korvex /usr/local/bin/korvex`        | `sudo rm /usr/local/bin/korvex`    |
| **🍎 macOS**   | `cargo build --release && sudo mv target/release/korvex /usr/local/bin/korvex`        | `sudo rm /usr/local/bin/korvex`    |
| **🪟 Windows** | `cargo build --release && move target\release\korvex.exe C:\Windows\System32\` (Admin) | `del C:\Windows\System32\korvex.exe` |

The `korvex` command is now ready!

## 🕹️ Usage

Korvex provides two primary environments for development.

### 1. Interactive REPL

Execute code line by line for quick testing. The REPL supports multi-line input, keeps state between lines, and survives errors.

```bash
korvex
```

**Example:**

```text
>> let name = "Korvex";
>> log("Hello " + name);
Hello Korvex
>> 1 + 2;
3
```

_(Use `Ctrl+D` or `:quit` to exit)_

### 2. Script Execution

Run entire `.kx` files containing your Korvex code.

```bash
korvex run index.kx
```

### 3. Bytecode and Standalone Binaries

```bash
korvex emit app.kx -o app.kxb   # portable bytecode
korvex build app.kx -o app     # one executable, no Korvex needed to run it
./app
```

## ✨ Features

### Variables

`let` declarations create mutable variables; `const` declarations are read-only.

```kx
let score = 100;    // Can be updated
const PI = 3;       // Fixed value
score += 10;
```

### Types

Korvex has seven value types: `null`, `bool`, `int` (64-bit), `string`, `array`, `object` and `fn`. Annotations are optional and checked at runtime.

```kx
let age: int = 20;
let name: string = "Korvex";
fn add(a: int, b: int) -> int { return a + b; }
```

### Arrays

Ordered lists that can hold any mix of values. Access starts at index `0`.

```kx
let list = [1, "Korvex", true];
log(list[0]); // Output: 1
```

### Objects

Store data in key-value pairs and read it with dot notation.

```kx
let user = { name: "Gazi", id: 1 };
log(user.name); // Output: Gazi
```

### Condition

```kx
if (score > 50) {
    log("Winner!");
} else if (score > 10) {
    log("Close");
} else {
    log("Try Again");
}
```

Combine conditions with `&&`, `||` and `!`.

### Loop

One keyword handles every loop: `for (init; condition; post)`. Every section is optional.

```kx
for (let i = 0; i < 5; i += 1) {
    log("Iteration:", i);
}

for (; condition; ) { }   // while
for (;;) { break; }      // infinite, exit with break
```

`break` and `continue` work as expected.

### Function

Functions are first-class: assign them, pass them, return them.

```kx
fn greet(name) {
    return "Hello, " + name;
}
log(greet("User"));

let double = fn(n) { return n * 2; };
```

### Math

Standard precedence (`*` and `/` before `+` and `-`), overridable with parentheses. Integers are 64-bit; overflow and division by zero are clean runtime errors, never crashes.

```kx
let result = (10 + 2) * 5 / 2;
log(result); // Output: 30
```

### Built-in Functions

- `log(...)`: Prints one or more values.
- `len(val)`: Number of characters in a string or items in an array.

```kx
log("Items:", [1, 2, 3]);
let size = len("Korvex"); // Returns 6
```

## 📦 Project Structure

```text
Korvex/
├── .github/workflows/   # CI and the six-target release pipeline
├── benches/             # VM micro-benchmarks
├── docs/                # SPEC, ARCHITECTURE, SECURITY, AUDIT, BENCHMARKS
├── examples/            # tour.kx, fizzbuzz.kx
├── src/                 # lexer, parser, compiler, VM, GC, REPL, CLI
└── tests/               # conformance, CLI, security and property tests
```

### Source Layout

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

## 🛠️ Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench
```

## 🔒 Safety and Speed

- **Safe:** `#![forbid(unsafe_code)]`, no panics on any input, no leaks (cycle-collecting GC), no file or network access from the language.
- **Fast:** register-based bytecode, superinstructions, constant folding and local-slot resolution. Measured faster than CPython on the benchmark loop; see [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
- **Light:** a single ~0.5 MB binary, instant startup, a few MB of memory.

## 📖 Deep Dive

- [**Language Specification**](docs/SPEC.md)
- [**Architecture**](docs/ARCHITECTURE.md)
- [**Security Model**](docs/SECURITY.md)
- [**Benchmarks**](docs/BENCHMARKS.md)
- [**Spec Audit**](docs/AUDIT.md)
