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

## ✨ Features

### Variables

Korvex provides two ways to store data depending on whether you need to change it later.

- **How it works:**
  - `let` declarations create mutable variables. Reassign them with `=` or `+=` (e.g., `x = 20;`).
  - `const` declarations are read-only. Once assigned, their value is locked.
- **Usage Tips:**
  - ✅ Use `const` for values that never change (like configuration or math constants).
  - ✅ Use `let` for counters or values that must be updated.
  - ❌ Don't try to reassign a `const`. The interpreter will throw an error.

| Operator | Meaning |
|---|---|
| `=` | assign (the right-hand side is evaluated once) |
| `+=` | add and reassign |
| `-=` | subtract and reassign |
| `*=` | multiply and reassign |
| `/=` | divide and reassign |

```kx
let score = 100;    // Can be updated
const PI = 3;       // Fixed value
score += 10;
```

### Arrays

Represent ordered lists of values.

- **How it works:** Arrays in Korvex can store a mix of any type (numbers, strings, booleans, even other arrays or objects). Accessing elements starts at index `0`.
- **Usage Tips:**
  - ✅ Use `len()` to get the size of an array before looping.
  - ✅ Use arrays for lists of similar items.
  - ❌ Don't access an index beyond the array size; it returns `null` instead of an error.

```kx
let list = [1, "Korvex", true];
log(list[0]); // Output: 1
```

### Objects

Store data in key-value pairs, similar to a dictionary or map.

- **How it works:** You can access property values using the **Dot Notation** (e.g., `user.name`). A missing key returns `null`.
- **Usage Tips:**
  - ✅ Use objects to group related data (like a user's profile).
  - ✅ Keys are strings by default; quoted keys work too (`{ "a b": 1 }`).
  - ❌ Don't assign to members or indexes (`o.x = 1` is a syntax error in v1).

```kx
let user = { name: "Gazi", id: 1 };
log(user.name); // Output: Gazi
```

### Condition

Control the flow of your program based on logic.

- **How it works:** The `if` statement evaluates a condition. If it is `true`, the first block runs. If `false`, the optional `else if` / `else` branch runs. Conditions must be `bool`.
- **Usage Tips:**
  - ✅ Always wrap your condition in parentheses `()`.
  - ✅ Use comparison operators like `==`, `!=`, `>`, `<`, `>=`, `<=`, and combine with `&&`, `||`, `!`.
  - ❌ Don't forget the `{}` curly braces even for single-line logic.

```kx
if (score > 50) {
    log("Winner!");
} else if (score > 10) {
    log("Close");
} else {
    log("Try Again");
}
```

### Loop

Korvex features a powerful, single-keyword loop that handles all iteration needs.

- **How it works:** The `for` takes three parts separated by semicolons: `initialization; condition; increment`. Every part is optional — empty condition means "loop forever", so `while` and infinite loops are idioms over the same keyword.
- **Usage Tips:**
  - ✅ Use `let` for the iterator variable inside the loop initialization.
  - ✅ Use `break` to exit and `continue` to skip to the next iteration.
  - ❌ Don't omit the semicolons inside the `for` parentheses.

| Form | Shape | Use |
|---|---|---|
| Classic | `for (let i = 0; i < n; i += 1) { }` | counted iteration |
| While idiom | `for (; cond; ) { }` | loop while a condition holds |
| Infinite | `for (;;) { break; }` | exit with `break` |

```kx
for (let i = 0; i < 5; i += 1) {
    if (i == 2) { continue; }
    log("Iteration:", i);
}

for (; ready; ) { }   // while
for (;;) { break; }   // infinite, exit with break
```

### Function

Functions are "First-Class" in Korvex, meaning they can be assigned to variables and passed around.

- **How it works:** Use the `fn` keyword followed by the name, parameters, and a block of code. Use `return` to send a value back.
- **Usage Tips:**
  - ✅ Give your functions descriptive names like `calculateTotal`.
  - ✅ Use functions to avoid repeating code.
  - ❌ Functions without a `return` statement will return the value of the last expression executed.

```kx
fn greet(name) {
    return "Hello, " + name;
}
log(greet("User"));

let double = fn(n) { return n * 2; };
```

### Math

Korvex handles mathematical expressions with ease.

- **How it works:** It follows standard math precedence (Multiplication/Division before Addition/Subtraction). Parentheses `()` can be used to override this. Integers are 64-bit; overflow and division by zero are clean runtime errors, never crashes.
- **Usage Tips:**
  - ✅ Use `()` to make your math logic easier to read.
  - ✅ Keep arithmetic on integers — `+` also concatenates strings, nothing else mixes.
  - ❌ Don't divide by zero; it raises a runtime error instead of a crash.

```kx
let result = (10 + 2) * 5 / 2;
log(result); // Output: 30
```

### Built-in Functions

Standard tools that come pre-installed in Korvex.

- **How it works:**
  - `log(...)`: Prints one or more values to the console. It works for arrays and nested objects too!
  - `len(val)`: Returns the number of characters in a string or items in an array.
- **Usage Tips:**
  - ✅ Use `log()` with multiple arguments to debug values easily.
  - ✅ Use `len()` to check if a string is empty (`len(str) == 0`).

```kx
log("Items:", [1, 2, 3]);
let size = len("Korvex"); // Returns 6
```

### Data Types

Korvex has seven value types, and type annotations are optional but checked at runtime.

| Type | Example | Notes |
|---|---|---|
| `null` | `null` | absence of a value; missing keys and out-of-bounds indexes yield it |
| `bool` | `true` | only `true` / `false`; required for conditions and logic operands |
| `int` | `42` | 64-bit signed; overflow and division by zero are runtime errors |
| `string` | `"hi"` | UTF-8 text; `+` concatenates strings |
| `array` | `[1, "a"]` | ordered, heterogeneous, starts at index `0` |
| `object` | `{ k: 1 }` | string keys, insertion-ordered, dot access |
| `fn` | `fn(n) { return n; }` | first-class, including the `log` / `len` builtins |

Where annotations are checked:

| Where | Syntax | Checked |
|---|---|---|
| Binding | `let x: int = 1;` | on binding and every later assignment |
| Parameter | `fn f(a: int)` | on every call |
| Return | `fn f() -> int` | on explicit `return` and implicit last-expression value |

Without an annotation a binding accepts anything (`any`, no check). `array` and `object` checks are shallow — element types are not verified.

- **Usage Tips:**
  - ✅ Annotate boundaries (function parameters and returns) to catch wrong types early.
  - ✅ Leave annotations off while prototyping; add them when the shape settles.
  - ❌ Don't annotate with a type the value can't hold — obvious mismatches are compile errors.

```kx
let age: int = 20;
let name: string = "Korvex";
fn add(a: int, b: int) -> int { return a + b; }
```

## ⚡ Performance Snapshot

| Implementation | Sum loop (same program, one run) |
|---|---:|
| **Korvex** | **~21 ms** |
| Node.js | ~37 ms |
| Python 3 (CPython) | ~42 ms |

Full numbers and caveats: [Benchmarks](docs/BENCHMARKS.md).

## 📖 Deep Dive

- [**Language Specification**](docs/SPEC.md)
- [**Architecture**](docs/ARCHITECTURE.md)
- [**Security Model**](docs/SECURITY.md)
- [**Benchmarks**](docs/BENCHMARKS.md)
