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

Download the prebuilt binary for your platform from the [**latest release**](https://github.com/Gazi2050/korvex/releases/latest) — Linux, macOS and Windows, on both `amd64` and `arm64` — or build from source with `cargo build --release`.

To uninstall, delete the `korvex` binary (`sudo rm /usr/local/bin/korvex` if you installed it there).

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

Take the guided tour through variables, arrays, objects, conditions, loops, functions, operators, math, builtins, and types:

- [**Korvex Language Tour**](docs/TOUR.md)

## ⚡ Performance Snapshot

| Implementation | Sum loop (same program, one run) |
|---|---:|
| **Korvex** | **~21 ms** |
| Node.js | ~37 ms |
| Python 3 (CPython) | ~42 ms |

Full numbers and caveats: [Benchmarks](docs/BENCHMARKS.md).

## 📖 Deep Dive

- [**Language Tour**](docs/TOUR.md)
- [**Language Specification**](docs/SPEC.md)
- [**Architecture**](docs/ARCHITECTURE.md)
- [**Security Model**](docs/SECURITY.md)
- [**Benchmarks**](docs/BENCHMARKS.md)
