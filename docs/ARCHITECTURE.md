# Korvex Architecture

```mermaid
flowchart LR
    Source["Source text"] --> Lexer["Lexer: bytes to tokens"]
    Lexer --> Parser["Parser: Pratt parser to AST"]
    Parser --> Compiler["Compiler: AST to bytecode"]
    Compiler --> VM["VM: register machine"]
    VM --> Values["Values"]
```

## Pipeline stages

| Stage | Input → Output | File |
|---|---|---|
| Lexing | `&str` → `Token` stream with spans | `lexer.rs` (`Lexer::tokenize`) |
| Parsing | tokens → `Program` AST | `parser.rs` (`Parser::parse_program`) |
| Compiling | AST → `Module` of function prototypes | `compiler.rs` (`Compiler::compile`) |
| Running | module + roots → `Value` | `vm.rs` (`Vm::run_module`) |
| Serializing | `Module` ↔ `.kxb` bytes | `serial.rs` (`serialize` / `deserialize`) |
| Packaging | VM binary + bytecode → standalone executable | `package.rs` (`with_payload` / `read_payload`) |

## Modules (`src/`)

| Module | Responsibility | Key items |
|---|---|---|
| `source.rs` | `Span`, source text, line/column mapping | `Source::line_col` |
| `error.rs` | Error kinds, spans, call traces, rendering | `ErrorKind::{Lex, Parse, Compile, Runtime, Load}` |
| `token.rs` | Token kinds and tokens | `TokenKind`, `Token` |
| `lexer.rs` | Tokenizer, string escape cooking | `Lexer::tokenize`, `cook_string` |
| `ast.rs` | Syntax tree nodes | `Program`, `Stmt`, `Expr`, `TypeName` |
| `parser.rs` | Pratt parser with a depth limit | `Parser::parse_program`, `MAX_DEPTH = 128` |
| `bytecode.rs` | Instruction set, constants, function prototypes, disassembler | `Op`, `FunctionProto`, `Module`, `disassemble` |
| `interner.rs` | Deduplicated constant strings | `Interner::intern` |
| `value.rs` | Runtime values, formatting, structural equality | `Value`, `format_value`, `values_equal` |
| `gc.rs` | Heap objects and the cycle-collecting mark–sweep collector | `Heap`, `GcObj`, `Heap::collect` |
| `compiler.rs` | AST → bytecode | `Compiler::compile`, `Compiler::compile_repl` |
| `vm.rs` | The register machine | `Vm::run`, `Vm::run_module` |
| `serial.rs` | `.kxb` serialization/deserialization | `MAGIC = KXB1`, `VERSION = 1` |
| `package.rs` | Self-contained executables (payload footer) | `Payload::{None, Invalid, Valid}`, `FOOTER_LEN = 22` |
| `repl.rs` | Multiline REPL with persistent state | `feed`, `Outcome::{Continue, Value, Error}` |
| `cli.rs` | Argument handling, `run`/`emit`/`build` | exit codes 0 success, 1 program error, 64 usage error |

Dependencies point one way: `cli/repl → vm → compiler → parser → lexer → token/source`.

```mermaid
flowchart LR
    CLI["cli / repl"] --> VMmod["vm"]
    VMmod --> Compiler["compiler"]
    Compiler --> Parser["parser"]
    Parser --> Lexer["lexer"]
    Lexer --> Base["token / source"]
    VMmod --> GC["gc / value"]
    Compiler --> Bytecode["bytecode"]
```

## The VM

- **Register machine.** Each function gets a register window on a shared
  value stack. Register 0 is the callee slot; parameters are registers
  1..=arity. Instructions address registers directly (`Add(dst, a, b)`),
  which needs fewer dispatches than stack push/pop.
- **Call frames** (`Frame`) hold the closure, its prototype, the module's
  function table, the instruction pointer, and the window base. Calls are
  handled iteratively in one dispatch loop, so deep recursion does not grow
  the Rust stack; depth is capped at 10,000.
- **Upvalues.** Captured variables are `Upvalue` heap objects that point at
  a stack slot while open and hold a copy once closed (`CloseUpvalue` on
  scope exit and on return).
- **Bounds-safe by construction.** Register reads/writes use `get`/`get_mut`
  with a `null` fallback, jumps use saturating arithmetic, and every table
  lookup is checked, so malformed input can never panic.

### Register window

| Registers | Contents |
|---|---|
| `0` | Callee closure |
| `1..=arity` | Call arguments / parameters |
| `arity+1..max_registers` | Locals and temporaries (max 255 registers per function) |

```mermaid
flowchart TD
    Fetch["Fetch instruction at ip"] --> Decode["Match on Op"]
    Decode --> Operands["Read registers and constants"]
    Operands --> Execute["Execute op: arithmetic, jump, call, heap alloc"]
    Execute --> Collect["Maybe collect at allocation ops"]
    Collect --> Next["Advance ip, or apply jump offset"]
    Next --> Fetch
    Execute --> Done["Return or Halt: pop frame, or exit with value"]
```

## Values and memory

| Type | Representation |
|---|---|
| `null`, `bool`, `int` | Inline in `Value` (`Int` is `i64`) |
| `string` | `Rc<str>` (constants interned) |
| `array` | Heap `Vec<Value>` |
| `object` | Heap insertion-ordered pairs |
| `fn` | Heap closure: prototype + captured upvalues, or a native |
| `upvalue` | Heap cell: open stack index, or closed value |

Heap objects are reference counted. Reference counting alone leaks cycles
(a closure capturing the scope that holds it). `Heap` keeps a registry of
`Weak` handles and runs a mark–sweep pass, and `GcObj::Drop` tears down
deep values iteratively through a thread-local queue instead of recursing.

### GC roots

| Root set | Covered by |
|---|---|
| Value stack | every live register |
| Globals | script and REPL bindings, `log`/`len` |
| Open upvalues | captured-but-unclosed variables |
| Call frames | each frame's closure |

```mermaid
flowchart TD
    Roots["Gather roots: stack, globals, open upvalues, frame closures"] --> Mark["Mark reachable objects via worklist"]
    Mark --> Sweep["Sweep: clear interiors of unmarked objects"]
    Sweep --> Cycles["Cycles broken, counts drop to zero"]
    Sweep --> Live["Marked objects stay alive"]
```

All of this is safe Rust. `KORVEX_GC_STRESS=1` forces a collection at
every safe point, used by the test suite.

## File formats

### `.kxb` bytecode

| Field | Encoding |
|---|---|
| Magic | `KXB1` |
| Version | `u16`, currently `1` |
| Function count | `u32`, bounded by remaining input |
| Per function | name, arity, `max_registers`, return type, parameter types, constants, upvalue specs, code |
| Constants | `Int(i64)` or length-prefixed UTF-8 `Str` |
| Instructions | additive opcode tag + operands; unknown tags are load errors |

Every length is validated against the remaining input, so corrupt or
truncated input yields an error instead of a panic or a huge allocation.

### Packaged executable footer

| Field | Size | Notes |
|---|---|---|
| Checksum | 4 bytes | FNV-1a over the payload (corruption detection, not authentication) |
| Payload length | 8 bytes | must not exceed file size |
| Version | 2 bytes | currently `1` |
| Magic | 8 bytes | `KORVEXBC` |

Total `FOOTER_LEN = 22`. A present-but-invalid footer is an error, never a
silent fall back to the REPL.

## Safety strategy

- `#![forbid(unsafe_code)]` at the crate root.
- No `unwrap`/`expect` on user-controlled data in the runtime path; errors
  propagate as `Result`.
- Depth limits: parser 128, calls 10,000, equality/formatting 1,000.
- `.kxb` loading validates magic, version, every count against the
  remaining input, string UTF-8, and opcodes; trailing bytes are rejected.
- Property tests feed random programs, random bytes and random Unicode to
  every stage.

## Performance notes

Speed comes from doing less per operation, not from unsafe tricks:
register-based instructions, superinstructions (`AddK`, `Inc`, fused
`JumpIfLtK`), constant folding, direct local-register operands (no moves),
and compiling top-level script bindings as locals. The REPL keeps top-level
bindings as globals so state survives across inputs. A JIT is possible later
because the bytecode is plain, portable data.

## Limits and errors (mirror of SPEC §5–6; SPEC wins on conflicts)

| Limit | Value | Failure |
|---|---|---|
| Expression nesting | 128 | syntax error |
| Statement / block nesting | 128 depth units | syntax error |
| Call depth | 10,000 | runtime error (stack overflow) |
| Equality / formatting depth | 1,000 | truncated / unequal |

| Error kind | Meaning |
|---|---|
| syntax error | lexing or parsing failed |
| compile error | invalid AST: constants, placement, static type mismatch |
| runtime error | execution failed, with span and call trace |
| bytecode error | `.kxb` file is corrupt or unsupported |

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench
```
