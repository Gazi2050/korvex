# Korvex Architecture

```
source text
   │  lexer        byte slices over &str, spans
   ▼
tokens
   │  parser       Pratt parser -> AST
   ▼
AST
   │  compiler     register allocation, scopes, upvalues
   ▼
bytecode
   │  vm           register machine, call frames, GC
   ▼
values
```

## Modules (`src/`)

| Module | Responsibility |
|---|---|
| `source.rs` | `Span`, source text, line/column mapping |
| `error.rs` | Error kinds, spans, call traces, rendering |
| `token.rs` | Token kinds and tokens |
| `lexer.rs` | Tokenizer, string escape cooking |
| `ast.rs` | Syntax tree nodes |
| `parser.rs` | Pratt parser with a depth limit |
| `bytecode.rs` | Instruction set, constants, function prototypes, disassembler |
| `interner.rs` | Deduplicated constant strings |
| `value.rs` | Runtime values, formatting, structural equality |
| `gc.rs` | Heap objects and the cycle-collecting mark–sweep collector |
| `compiler.rs` | AST → bytecode |
| `vm.rs` | The register machine |
| `serial.rs` | `.kxb` serialization/deserialization |
| `package.rs` | Self-contained executables (payload footer) |
| `repl.rs` | Multiline REPL with persistent state |
| `cli.rs` | Argument handling, `run`/`emit`/`build` |

Dependencies point one way: `cli/repl → vm → compiler → parser → lexer → token/source`.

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

## Values and memory

`Value` is a small enum: `Null`, `Bool`, `Int(i64)`, `Str(Rc<str>)`,
`Obj(Rc<GcObj>)`, `Native`. Heap objects are reference counted:

- `Array`, `Object` (insertion-ordered pairs), `Closure` (prototype +
  captured upvalues), `Upvalue`.

Reference counting alone leaks cycles (a closure capturing the scope that
holds it). `Heap` keeps a registry of `Weak` handles and runs a mark–sweep
pass: mark from roots (stack, globals, open upvalues, frames), then clear
the interior of every unmarked object, which breaks the cycle and lets the
counts drop to zero. All of this is safe Rust. `KORVEX_GC_STRESS=1` forces
a collection at every safe point, used by the test suite.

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

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench
```
