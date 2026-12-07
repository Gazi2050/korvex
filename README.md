<pre>
██╗  ██╗   ██████╗   ██████╗   ██╗   ██╗  ███████╗  ██╗  ██╗
██║ ██╔╝  ██╔═══██╗  ██╔══██╗  ██║   ██║  ██╔════╝  ╚██╗██╔╝
█████╔╝   ██║   ██║  ██████╔╝  ██║   ██║  █████╗     ╚███╔╝
██╔═██╗   ██║   ██║  ██╔══██╗  ╚██╗ ██╔╝  ██╔══╝     ██╔██╗
██║  ██║  ╚██████╔╝  ██║  ██║   ╚████╔╝   ███████╗  ██╔╝ ██╗
╚═╝  ╚═╝   ╚═════╝   ╚═╝  ╚═╝    ╚═══╝    ╚══════╝  ╚═╝  ╚═╝
</pre>

# Korvex – A Fast, Lightweight, Safe Programming Language

**Korvex** is a minimal interpreted programming language built from scratch in **Rust**. It pairs a clean, simple syntax with a register-based bytecode VM, optional type annotations and a single powerful loop. It is 100% safe Rust (`#![forbid(unsafe_code)]`) with zero runtime dependencies, and it can package your programs into standalone executables for Linux, macOS and Windows.

## 🚀 Installation

Grab a prebuilt binary from the [Releases page](https://github.com/Gazi2050/Korvex/releases/latest) — or build from source with `cargo build --release`.

### Linux

```bash
VER=$(basename $(curl -fsSL -o /dev/null -w '%{url_effective}' https://github.com/Gazi2050/Korvex/releases/latest))
curl -fsSL -o korvex "https://github.com/Gazi2050/Korvex/releases/download/${VER}/korvex_${VER}_linux_$(uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')"
chmod +x korvex && sudo mv korvex /usr/local/bin/korvex
```

### macOS

```bash
VER=$(basename $(curl -fsSL -o /dev/null -w '%{url_effective}' https://github.com/Gazi2050/Korvex/releases/latest))
curl -fsSL -o korvex "https://github.com/Gazi2050/Korvex/releases/download/${VER}/korvex_${VER}_darwin_$(uname -m | sed 's/x86_64/amd64/')"
chmod +x korvex && sudo mv korvex /usr/local/bin/korvex
```

### Windows (PowerShell)

```powershell
$ver = (Invoke-WebRequest -UseBasicParsing https://github.com/Gazi2050/Korvex/releases/latest).BaseResponse.ResponseUri.Segments[-1].Trim('/')
$arch = @{AMD64='amd64'; ARM64='arm64'}[$env:PROCESSOR_ARCHITECTURE]
Invoke-WebRequest "https://github.com/Gazi2050/Korvex/releases/download/$ver/korvex_${ver}_windows_${arch}.exe" -OutFile korvex.exe
```

Uninstall: `sudo rm /usr/local/bin/korvex` (Linux/macOS), delete `korvex.exe` (Windows).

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
