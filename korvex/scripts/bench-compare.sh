#!/usr/bin/env bash
# Compare Korvex against other implementations on the same program:
# sum 0..N-1, printed. Missing implementations are skipped, never installed
# and never silently faked.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$ROOT/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

N="${1:-300000}"
EXPECTED=$(( N * (N - 1) / 2 ))

cat > "$TMP/bench.kx" <<EOF
let sum = 0;
for (let i = 0; i < $N; i += 1) { sum += i; }
log(sum);
EOF

cat > "$TMP/bench.lu" <<EOF
let sum = 0;
loop (let i = 0; i < $N; i = i + 1) { sum = sum + i; }
log(sum);
EOF

cat > "$TMP/bench.py" <<EOF
total = 0
for i in range($N):
    total += i
print(total)
EOF

cat > "$TMP/bench.js" <<EOF
let total = 0;
for (let i = 0; i < $N; i += 1) { total += i; }
console.log(total);
EOF

cat > "$TMP/bench.rb" <<EOF
total = 0
$N.times { |i| total += i }
puts total
EOF

cat > "$TMP/bench.php" <<'PHP'
<?php
$n = (int) $argv[1];
$total = 0;
for ($i = 0; $i < $n; $i++) { $total += $i; }
echo $total, "\n";
PHP

cat > "$TMP/bench.lua" <<EOF
local total = 0
for i = 0, $N - 1 do
    total = total + i
end
print(total)
EOF

# Runs a command, checks its output, and prints the timing.
time_it() {
    local label="$1"
    shift
    if ! command -v "$1" >/dev/null 2>&1; then
        printf '%-12s skipped (%s not installed)\n' "$label" "$1"
        return
    fi
    local start end output status
    start=$(date +%s%N)
    output=$("$@" 2>/dev/null)
    status=$?
    end=$(date +%s%N)
    if [ "$status" -ne 0 ]; then
        printf '%-12s failed (exit %d)\n' "$label" "$status"
        return
    fi
    if [ "$output" != "$EXPECTED" ]; then
        printf '%-12s wrong output (%s)\n' "$label" "$output"
        return
    fi
    local ns=$(( end - start ))
    printf '%-12s %6d.%03d ms\n' "$label" $(( ns / 1000000 )) $(( (ns / 1000) % 1000 ))
}

echo "sum 0..$N-1 (expected $EXPECTED), one run each:"
(cd "$ROOT" && cargo build --release -q)
time_it korvex "$ROOT/target/release/korvex" run "$TMP/bench.kx"

if command -v go >/dev/null 2>&1; then
    if (cd "$REPO" && go build -o "$TMP/luma-go" . >/dev/null 2>&1); then
        time_it "luma(go)" "$TMP/luma-go" run "$TMP/bench.lu"
    else
        echo "luma(go)     skipped (go build failed)"
    fi
else
    echo "luma(go)     skipped (go not installed)"
fi

time_it python3 python3 "$TMP/bench.py"
time_it pypy3 pypy3 "$TMP/bench.py"
time_it node node "$TMP/bench.js"
time_it ruby ruby "$TMP/bench.rb"
time_it php php "$TMP/bench.php" "$N"
time_it lua lua "$TMP/bench.lua"
time_it luajit luajit "$TMP/bench.lua"
