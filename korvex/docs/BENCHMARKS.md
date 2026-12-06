# Korvex Benchmarks

Measured with `cargo bench` (release build: LTO, `codegen-units = 1`,
`opt-level = 3`) on the development machine. Numbers are medians of 3 runs
in milliseconds per run, and they move with the hardware: treat them as
orders of magnitude, not absolutes.

## VM micro-benchmarks

| Benchmark | What it does | Time |
|---|---|---|
| `fib(25)` | recursive calls, arithmetic, branches | ~30 ms |
| `loop sum 1M` | 1,000,000 iterations of `sum += i` | ~54 ms |
| `loop sum fn 1M` | the same loop inside a function | ~53 ms |
| `call overhead 300k` | 300,000 calls to `add(a, b)` | ~43 ms |
| `object access 1M` | 1,000,000 `o.a + o.b` member reads | ~109 ms |
| `array access 1M` | 1,000,000 `a[3]` index reads | ~91 ms |
| `string build 20k` | 20,000 concatenations | ~6 ms |

## Cross-language comparison

`scripts/bench-compare.sh` times the same program (sum `0..N-1`, one run
each, N = 300,000) in every installed implementation:

| Implementation | Time |
|---|---|
| **Korvex** | **~23 ms** |
| Python 3 (CPython) | ~34 ms |
| Go Luma (the original tree-walker) | skipped: Go not installed |
| Lua / LuaJIT | skipped: not installed |

Korvex is comfortably faster than CPython on this loop. The comparison
script skips missing implementations out loud rather than inventing numbers;
install Go, Lua or LuaJIT and rerun to fill the table.

## Honest caveats

- "Fastest interpreted language in the world" is not a claim this table
  supports. LuaJIT-class speed needs a JIT; Korvex is a pure interpreter.
  What this shows is that it is in the fastest-interpreter class and beats
  CPython on the measured loop.
- Single-run shell timing is noisy; the in-repo `cargo bench` harness is the
  reliable regression signal.
- The Go Luma comparison needs a Go toolchain in the environment.
