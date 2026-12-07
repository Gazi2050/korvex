# Korvex Benchmarks

Measured with `cargo bench` (release build: LTO, `codegen-units = 1`,
`opt-level = 3`) on the development machine. Numbers are medians of 3 runs
in milliseconds per run, and they move with the hardware and the machine's
load: treat them as orders of magnitude, not absolutes. The A/B rows below
are the reliable signal.

## VM micro-benchmarks

| Benchmark | What it does | Time |
|---|---|---|
| `fib(25)` | recursive calls, arithmetic, branches | ~42 ms |
| `loop sum 1M` | 1,000,000 iterations of `sum += i` | ~46 ms |
| `loop sum fn 1M` | the same loop inside a function (fused `IncJumpIfLtK`) | ~45 ms |
| `var-bound loop fn 1M` | the same loop with the bound in a variable (not fused) | ~68 ms |
| `call overhead 300k` | 300,000 calls to `add(a, b)` | ~49 ms |
| `object access 1M` | 1,000,000 `o.a + o.b` member reads | ~115 ms |
| `array access 1M` | 1,000,000 `a[3]` index reads | ~65 ms |
| `string build 20k` | 20,000 concatenations | ~6.3 ms |

The two `loop ... fn 1M` rows run the same program with the same iteration
count; only the bound source differs. A literal bound compiles to the fused
`IncJumpIfLtK` (increment, bound test and back jump in one instruction) and is
about a third faster than the variable-bound version, which keeps the unfused
`Inc` + test + jump sequence. The bound is stored in the constant table and
referenced by a `u16` index, so the magnitude of the bound does not limit
fusion.

## Cross-language comparison

`scripts/bench-compare.sh` times the same program (sum `0..N-1`, one run
each, N = 300,000) in every installed implementation:

| Implementation | Time |
|---|---|
| **Korvex** | **~21 ms** |
| Python 3 (CPython) | ~42 ms |
| Node.js | ~37 ms |
| Go Luma (the original tree-walker) | skipped: Go not installed |
| Lua / LuaJIT | skipped: not installed |

Korvex is about twice as fast as CPython and clearly ahead of Node on this
loop. The comparison script skips missing implementations out loud rather
than inventing numbers; install Go, Lua or LuaJIT and rerun to fill the table.

## Honest caveats

- "Fastest interpreted language in the world" is not a claim this table
  supports. LuaJIT-class speed needs a JIT; Korvex is a pure interpreter.
  What this shows is that it is in the fastest-interpreter class and beats
  CPython on the measured loop.
- Single-run shell timing is noisy; the in-repo `cargo bench` harness is the
  reliable regression signal.
- This machine is shared and noisy: absolute times drift by 10-20% between
  sessions (and sometimes between runs), so compare rows measured together,
  not numbers from different checkouts. The fused vs variable-bound A/B runs
  back to back in the same invocation, which is why it is the trustworthy
  number here.
- The Go Luma comparison needs a Go toolchain in the environment.
