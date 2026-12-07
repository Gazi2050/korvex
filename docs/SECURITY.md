# Korvex Security

Audit of the untrusted-input paths of the Korvex interpreter (safe Rust VM,
`.kxb` bytecode loader, packaged executables).

Scope: `src/cli.rs`, `src/package.rs`, `src/serial.rs`, `src/error.rs`,
`src/main.rs`, `src/lib.rs`, `src/source.rs`, with `src/vm.rs` treated as
read-only context, plus the lexer/parser/compiler and REPL where untrusted
text enters. Line numbers were captured on 2026-12-07 while the tree was
being edited concurrently; prefer the named function or match arm over the
line number if they disagree.

Result: **0 Critical, 0 High, 0 Medium, 3 Low, 9 Info.** No memory-safety
defect or sandbox escape was found in the release build. The Low findings
are a debug-build panic, a fail-open packaged executable, and an
output-path clobber.

## 1. Threat model

| Actor | Controls | Trust |
|---|---|---|
| Source author | `.kx` text, REPL stdin | **Untrusted** |
| Bytecode supplier | `.kxb` bytes passed to `korvex run` | **Untrusted** |
| Packaged-binary recipient | Runs a VM binary with bytecode appended; payload provenance unknown | **Untrusted code, trusted host** |
| CLI invoker | `-o`, `--vm-bin`, file paths, `korvex build` | Trusted (a developer action) |
| Host / VM binary | The korvex executable, OS limits, environment | Trusted |

Assets: the host process's memory and files, the integrity of the VM, and
availability. The language has no file or network primitives (the only
natives are `log` and `len`, `vm.rs` `Vm::with_output`), so the security
boundary is memory safety plus the absence of host access. Anything a
`.kxb` can compute, it can already do by design; running one is running code.

## 2. Security guarantees

| Guarantee | Enforced at | Notes |
|---|---|---|
| No unsafe code | `src/lib.rs:1`, `src/main.rs:1` | `#![forbid(unsafe_code)]` on the crate and the binary |
| Bounds-safe register access | `vm.rs` `read_reg` / `write_reg` (lines 98/105) | `get`/`get_mut` with `Value::Null` fallback; a bad register is a no-op/Null, never an OOB access |
| Saturating control flow | `vm.rs` `Op::Jump`, `JumpIf*`, `IncJumpIfLtK` | `ip.saturating_add_signed(offset as isize)`; extreme offsets clamp to 0 or `usize::MAX` |
| Bounded call depth | `vm.rs` `Op::Call` (line 601) | 10,000 frames, then a runtime error |
| Bounded parser nesting | `parser.rs:9` | `MAX_DEPTH = 128` |
| Checked integer arithmetic | `vm.rs` `Add`/`Sub`/`Mul`/`Div`/`*K`/`Inc`/`Dec`/`Neg` | `checked_*`, explicit division-by-zero errors |
| Bounded value recursion | `value.rs:9` | `MAX_VALUE_DEPTH = 1000` for formatting and equality |
| Validated deserialization | `serial.rs` `Reader::take` (60), `Reader::count` (95), `decode_op`, `decode_proto`, `deserialize` (477) | Magic + version; every length via `checked_add` + slice `get`; counts checked against remaining input; UTF-8 validated; type tags/opcodes validated; trailing bytes rejected (498) |
| Bounded allocation from bytecode lengths | `serial.rs` `Reader::count` | A `u32` count is rejected unless the remaining input could physically hold that many minimum-size entries, so allocation is O(input), never O(attacker `u32`) |
| No host I/O from the language | `bytecode.rs` `Op` set, `vm.rs` `Native` | No file/network/process instruction exists; output goes to the VM's `Write` |
| Payload footer bounds | `package.rs` `read_payload` (34) | `len < FOOTER_LEN` guarded before subtraction (53, 57); `payload_len <= len - FOOTER_LEN` |
| Payload corruption detection | `package.rs` `fnv1a` (13) | Checksum + length + version + magic. **Corruption detection only, not authentication** (see F5) |
| Safe heap / no leaks | `gc.rs` | `Rc` + `Weak` registry, mark–sweep for cycles; no `unsafe` |

## 3. Findings

| ID | Severity | Location | Evidence | Recommendation |
|---|---|---|---|---|
| F1 | **Low** | `vm.rs` `Op::NewArray` (874), `Op::Log` (939), `Op::NewObject` (883) | Debug build panics on crafted bytecode: `NewArray(dst=255, count=1)` and `Log(first=255, count=2)` panic with `attempt to add with overflow` (vm.rs:878 / vm.rs:942) because `dst + 1 + i as u8` is `u8` arithmetic. Release wraps and stays bounds-safe (verified). Contradicts README "No panics on any input". | Compute register indices in `usize` (or `checked_add` + runtime error). Add a property test that *runs* decoded random modules, not just deserializes them. |
| F2 | **Low** | `package.rs` `read_payload` + `cli.rs:27-31` | A packaged executable with one corrupted payload byte silently falls back to the REPL: `./app </dev/null` prints `>> ` and exits 0, and `printf 'log("stdin code ran");' \| ./app` executes stdin. A corrupt/missing payload is indistinguishable from "not packaged". | Return `Result`/an enum (`NoPayload` vs `InvalidPayload`) and exit with an error on an invalid footer/checksum instead of starting the REPL. |
| F3 | **Low** | `cli.rs` `default_output` (148), `emit` (185-187), `build` (238-249) | `korvex build prog` where `prog` is an extension-less source file overwrites the source with the executable (confirmed: file becomes ELF). `korvex emit sub/n.kx` writes `n.kxb` into the CWD, clobbering any same-named file, not next to the input. `-o` equal to the input also destroys it. | Derive the default output next to the input, and refuse when the output path equals the input or already exists (or require `--force`). |
| F4 | Info | `cli.rs:239-249` | `std::fs::write` and `set_permissions(0o755)` follow symlinks. If a build is run in an attacker-writable directory with a chosen output path, a planted symlink turns `korvex build` into an arbitrary-file overwrite/chmod. | Document that `-o` must be trusted; optionally refuse symlinked outputs. |
| F5 | Info | `package.rs` `fnv1a` / footer | The 32-bit FNV-1a checksum is not a MAC. Anyone who can modify the executable can recompute it, so a packaged payload must not be treated as authenticated or trusted code. | State explicitly in docs; sign packages if provenance matters. |
| F6 | Info | `package.rs:59` | `vec![0u8; payload_len as usize]` allocates eagerly. A huge crafted file can OOM the process; on 32-bit targets `payload_len as usize` truncates, the tail is silently ignored (the checksum still gates acceptance). Reasoned from code, not reproduced. | Cap the payload size (it is bytecode, so a sane limit exists) or read in chunks; use `try_reserve`. |
| F7 | Info | `bytecode.rs` `Module::main` (170) | `&self.functions[0]` panics on an empty `Module` (confirmed). Not reachable from the CLI: `deserialize` rejects zero functions and `Vm::run_module` uses `functions.first()`. | Return `Option` or document the precondition; it is a public API footgun for embedders. |
| F8 | Info | `cli.rs:221` | The "running binary is already packaged" guard is dead in the default path: a packaged binary returns at startup (`cli.rs:27`) before parsing args. `--vm-bin <already-packaged>` is accepted and produces a binary with two payloads (the last one wins). | Remove the dead check or validate `--vm-bin` explicitly. |
| F9 | Info | `cli.rs` `parse_options` (120) | Option-parsing quirks: `emit` accepts and silently ignores `--vm-bin`; `run` ignores extra arguments; `korvex run --help` tries to open a file named `--help`. No security impact. | Tighten per-command option sets. |
| F10 | Info | `cli.rs:93` | Source vs bytecode is decided by the 4-byte `KXB1` prefix: a source file beginning with `KXB1` (a valid identifier) is treated as bytecode and vice versa for a `.kxb` with leading junk. Both paths remain fully validated, so this is a usability bug only. | Use the file extension or try source first. |
| F11 | Info | `vm.rs`, `serial.rs` | No instruction budget: crafted bytecode can loop forever (`Jump(i32::MIN)` hangs, confirmed) and programs can allocate/output without bound. See non-goals. | If untrusted code must be time-boxed, add an instruction counter or run under an OS limit. |
| F12 | Info | `serial.rs` `Writer` | `serialize` truncates spans and string lengths to `u32`; `deserialize` accepts arbitrary spans. Spans only feed error rendering, and `Source::line_col` clamps and walks to a char boundary, so a hostile span cannot panic or read OOB. | Optionally validate spans at load time. |

### F1 reproduction

Build a one-function module with `max_registers = 255` whose code is
`[NewArray(255, 1), Halt]`, `serial::serialize` it, `serial::deserialize`
it, and run it with `Vm::run` on a debug build:

```text
thread 'main' panicked at src/vm.rs:878:56:
attempt to add with overflow
```

`Log(255, 2)` panics at the same arithmetic in `Op::Log`. In a release
build both wrap and execute safely (`NewArray` reads the wrapped register,
`Log` prints the wrapped register); the VM stays bounds-safe because
`read_reg`/`write_reg` still check the stack. `Op::NewObject`'s
`dst + 1 + i as u8 * 2` has the same unchecked pattern, though the
"object key must be string" check currently makes the overflow hard to
reach.

## 4. Non-goals

- **Resource exhaustion.** There is no instruction budget, gas, memory cap
  or output cap. Infinite loops (`for (;;) {}`, a crafted `Jump(-1)`),
  unbounded allocation and unbounded `log` output are possible by design
  (F11). Availability against malicious programs is delegated to the OS.
- **Authenticity of code.** `.kxb` files and packaged payloads are unsigned.
  A checksum in the footer detects accidental corruption only (F5). Running
  a `.kxb` is equivalent to running code supplied by the same party.
- **Process sandboxing.** The VM runs in-process with the invoker's
  privileges; there is no seccomp, namespace or capability drop. The design
  relies on safe Rust and the absence of host-access primitives, not on OS
  isolation. A memory-safety bug would be a full-process compromise.
- **Side channels.** Timing, cache and output-content side channels are not
  addressed. `KORVEX_GC_STRESS` is read from the host environment by
  `Heap::new`, but is not observable from the language.
- **Huge input files.** `run_path` and `--vm-bin` read whole files into
  memory; the invoker chooses the path, so this is treated as self-inflicted
  (F6 covers the packaged-payload variant).
- **Debug-build panics are *not* a non-goal**: F1 is a real (if Low) finding
  against the documented "no panics on any input" claim.

## 5. Checked and found clean

- Lexer slicing on arbitrary Unicode: byte-wise scanning only slices at
  ASCII token boundaries; the property test feeds random Unicode.
- Parser: depth-limited Pratt parser; every `expect` returns a `Result`;
  `unreachable!()` arms are guarded by the enclosing match.
- Compiler: register limit 255, constant limit `u16::MAX`, jump offsets
  clamped with `i32::try_from(...).unwrap_or(i32::MAX)`.
- Deserializer: truncation at every byte offset is rejected (existing test);
  every count is bounded by remaining input; strings are UTF-8 validated;
  unknown opcodes/tags are errors; trailing bytes are rejected.
- VM against crafted bytecode: register operands out of range, constant
  indices, function indices, upvalue indices, jump extremes, `max_registers`
  of 0, arity/`param_types` mismatches, and `Halt`/`Return` in odd frames all
  resolve to a VM error or a bounded no-op, never an OOB access.
- Stack growth: at most ~510 slots per frame (register operand ≤ 255 plus
  `max_registers` ≤ 255) times the 10,000-frame limit, so crafted recursion
  is bounded.
- Packaged footer arithmetic: `len >= FOOTER_LEN` is checked before both
  subtractions; no underflow path found.
- GC: `RefCell` borrows are never nested across a collection; cycles are
  broken by clearing unmarked objects; all safe Rust.
- `Source::line_col`: clamps to `text.len()`, walks down to a char boundary,
  and `binary_search`'s `Err(i) => i - 1` cannot underflow because
  `line_starts[0] == 0`.
