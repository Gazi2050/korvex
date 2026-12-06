#!/usr/bin/env bash
# Compare Korvex against other implementations on equivalent programs.
# Missing implementations are skipped, never silently.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$ROOT/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# Equivalent program in each language: sum 0..N-1.
N=300000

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

cat > "$TMP/bench.lua" <<EOF
local total = 0
for i = 0, $N - 1 do
    total = total + i
end
print(total)
EOF

time_it() {
    local label="$1"
    shift
    if ! command -v "$1" >/dev/null 2>&1; then
        printf '%-14s skipped (%s not installed)\n' "$label" "$1"
        return
    fi
    local start end
    start=$(date +%s%N)
    "$@" >/dev/null 2>&1
    end=$(date +%s%N)
    printf '%-14s %8.2f ms\n' "$label" "$(echo "scale=2; ($end - $start) / 1000000" | bc)"
}

echo "sum 0..$N-1, one run each:"
(cd "$ROOT" && cargo build --release -q)
time_it "korvex" "$ROOT/target/release/korvex" run "$TMP/bench.kx"

if command -v go >/dev/null 2>&1; then
    (cd "$REPO" && go build -o "$TMP/luma-go" . >/dev/null 2>&1) \
        && time_it "luma (go)" "$TMP/luma-go" run "$TMP/bench.lu" \
        || echo "luma (go)     skipped (build failed)"
else
    echo "luma (go)     skipped (go not installed)"
fi

time_it "python3" python3 "$TMP/bench.py"
time_it "lua" lua "$TMP/bench.lua"
time_it "luajit" luajit "$TMP/bench.lua"
