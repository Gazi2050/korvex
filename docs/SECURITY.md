# Korvex Security

How Korvex stays safe running untrusted code, and what it does not promise.

## Threat model

| Actor | Controls | Trust |
|---|---|---|
| Source author | `.kx` text, REPL stdin | **Untrusted** |
| Bytecode supplier | `.kxb` bytes passed to `korvex run` | **Untrusted** |
| Packaged-binary recipient | A VM binary with appended bytecode of unknown provenance | **Untrusted code, trusted host** |
| CLI invoker | `-o`, `--vm-bin`, file paths, `korvex build` | Trusted (a developer action) |
| Host / VM binary | The korvex executable, OS limits, environment | Trusted |

The language has no file or network primitives (the only natives are `log`
and `len`), so the security boundary is memory safety plus the absence of
host access. Running a `.kxb` is running code supplied by the same party.

## Guarantees

| Guarantee | Enforced by |
|---|---|
| No `unsafe` code | `#![forbid(unsafe_code)]` on crate and binary |
| Bounds-safe execution | Checked register access (`null` fallback), saturating jumps, validated table lookups — malformed input errors, never panics |
| Checked arithmetic | `checked_*` ops; overflow and division by zero are runtime errors |
| Bounded recursion | Parser depth 128, call depth 10,000, value depth 1,000 |
| Validated bytecode | Magic + version, every count bounded by remaining input, UTF-8 and opcodes validated, trailing bytes rejected |
| Validated packages | Footer bounds-checked; corrupt payloads fail closed with an error, never fall back to the REPL |
| Safe outputs | `emit`/`build` refuse to overwrite the input file or follow symlinks |
| Cycle-safe memory | `Rc` + `Weak` registry with mark–sweep; iterative teardown, no recursive drops |

A 2026 audit of the untrusted-input paths found three Lows (debug-build
register-index overflow, fail-open packaged payload, output-path clobber);
all three are fixed as described above. History preserved in git.

## Non-goals

- **Resource exhaustion.** No instruction budget, memory cap, or output cap:
  infinite loops and unbounded allocation are possible by design. Run
  untrusted code under OS limits.
- **Authenticity.** The 32-bit payload checksum detects accidents, not
  attackers. Sign packages if provenance matters.
- **Sandboxing.** No seccomp, namespaces, or capability drops; the VM runs
  with the invoker's privileges.
- **Side channels.** Timing and cache behavior are not addressed.

## Reporting a vulnerability

Open a GitHub issue with steps to reproduce and the Korvex version
(`korvex --version`), OS/arch, and whether the input is source or bytecode.
For sensitive reports, ask for a private channel in a minimal issue without
exploit details.
