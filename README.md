<pre>
██╗  ██╗   ██████╗   ██████╗   ██╗   ██╗  ███████╗  ██╗  ██╗
██║ ██╔╝  ██╔═══██╗  ██╔══██╗  ██║   ██║  ██╔════╝  ╚██╗██╔╝
█████╔╝   ██║   ██║  ██████╔╝  ██║   ██║  █████╗     ╚███╔╝
██╔═██╗   ██║   ██║  ██╔══██╗  ╚██╗ ██╔╝  ██╔══╝     ██╔██╗
██║  ██║  ╚██████╔╝  ██║  ██║   ╚████╔╝   ███████╗  ██╔╝ ██╗
╚═╝  ╚═╝   ╚═════╝   ╚═╝  ╚═╝    ╚═══╝    ╚══════╝  ╚═╝  ╚═╝
</pre>

**Korvex** is a minimal interpreted programming language built from scratch in **Rust**. It pairs a clean, simple syntax with a register-based bytecode VM, optional type annotations and a single powerful loop. It is 100% safe Rust (`#![forbid(unsafe_code)]`) with zero runtime dependencies, and it can package your programs into standalone executables for Linux, macOS and Windows.

## 🚀 Installation

Download a prebuilt binary for your platform (Linux, macOS or Windows, `amd64` or `arm64`) from the [**latest release**](https://github.com/Gazi2050/korvex/releases/latest) — or build from source with `cargo build --release`.

## 🕹️ Usage

### 1. Interactive REPL

```bash
korvex
```

```text
>> let name = "Korvex";
>> log("Hello " + name);
Hello Korvex
>> 1 + 2;
3
```

Multi-line input, persistent state, survives errors. `Ctrl+D` or `:quit` to exit.

### 2. Script Execution

```bash
korvex run index.kx
```

### 3. Bytecode and Standalone Binaries

```bash
korvex emit app.kx -o app.kxb   # portable bytecode
korvex build app.kx -o app      # one executable, no Korvex needed to run it
./app
```

## ✨ Language Tour

Variables are `let` (mutable) or `const` (read-only); seven value types (`null`, `bool`, `int`, `string`, `array`, `object`, `fn`) with optional runtime-checked annotations:

```kx
let score = 100;
const PI = 3;
let age: int = 20;
fn add(a: int, b: int) -> int { return a + b; }
```

Arrays and objects use familiar syntax:

```kx
let list = [1, "Korvex", true];
log(list[0]); // Output: 1
let user = { name: "Gazi", id: 1 };
log(user.name); // Output: Gazi
```

One loop keyword covers every loop; conditions chain with `&&`, `||`, `!`:

```kx
if (score > 50) {
    log("Winner!");
} else if (score > 10) {
    log("Close");
} else {
    log("Try Again");
}

for (let i = 0; i < 5; i += 1) {
    if (i == 2) { continue; }
    if (i == 5) { break; }
    log("Iteration:", i);
}
```

Functions are first-class; math follows standard precedence with clean runtime errors (never crashes) on overflow or division by zero:

```kx
fn greet(name) {
    return "Hello, " + name;
}
log(greet("User"));
let double = fn(n) { return n * 2; };
```

Two builtins: `log(...)` prints values, `len(val)` counts string characters or array items.

## ⚡ Performance Snapshot

| Implementation | Sum loop (same program, one run) |
|---|---:|
| **Korvex** | **~21 ms** |
| Node.js | ~37 ms |
| Python 3 (CPython) | ~42 ms |

Full numbers and caveats: [Benchmarks](docs/BENCHMARKS.md).

## 🔒 Safety Snapshot

- `#![forbid(unsafe_code)]` — no `unsafe` anywhere, no panics on any input.
- No leaks (cycle-collecting GC); no file or network access from the language.
- Full model: [Security](docs/SECURITY.md) · Internals: [Architecture](docs/ARCHITECTURE.md).

## 📖 Deep Dive

- [**Language Specification**](docs/SPEC.md)
- [**Architecture**](docs/ARCHITECTURE.md)
- [**Security Model**](docs/SECURITY.md)
- [**Benchmarks**](docs/BENCHMARKS.md)

## 🛠️ Contributing

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

See [Architecture](docs/ARCHITECTURE.md) for the module map and design notes.
