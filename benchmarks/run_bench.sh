#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CHANT_BIN="$ROOT/target/release/chant"
TMP_BIN="/tmp/chant_bench_bin_$$"
TMP_LOG="/tmp/chant_bench_10k_$$.log"
TMP_SH="/tmp/chant_bench_$$.sh"
TMP_PY="/tmp/chant_bench_$$.py"
TMP_RSS_C="/tmp/chant_bench_rss_$$.c"
TMP_RSS_BIN="/tmp/chant_bench_rss_$$"

cleanup() {
    rm -f "$TMP_BIN" "$TMP_LOG" "$TMP_SH" "$TMP_PY" "$TMP_RSS_C" "$TMP_RSS_BIN"
}
trap cleanup EXIT

if [ ! -x "$CHANT_BIN" ]; then
    echo "Building release chant compiler..."
    cargo build --release --bin chant --manifest-path "$ROOT/Cargo.toml" >/dev/null
fi

"$CHANT_BIN" build "$ROOT/benchmarks/log_bench.chs" -o "$TMP_BIN" >/dev/null

python3 - "$TMP_LOG" <<'EOF'
import sys
path = sys.argv[1]
with open(path, "w", encoding="utf-8") as f:
    for i in range(1, 10001):
        if i % 20 == 0:
            f.write(f"2026-12-14T20:00:00Z ERROR worker-{i % 8} connection timeout on shard {i}\n")
        elif i % 5 == 0:
            f.write(f"2026-12-14T20:00:00Z WARN cache-node-{i % 4} slow lookup #{i}\n")
        else:
            f.write(f"2026-12-14T20:00:00Z INFO health check ok #{i}\n")
EOF

cat >"$TMP_SH" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
total=0
errors=0
warns=0
while IFS= read -r line; do
    line="${line#"${line%%[![:space:]]*}"}"
    line="${line%"${line##*[![:space:]]}"}"
    [ -z "$line" ] && continue
    total=$((total + 1))
    case "$line" in
        *ERROR*) errors=$((errors + 1)) ;;
    esac
    case "$line" in
        *WARN*) warns=$((warns + 1)) ;;
    esac
done < "$1"
printf "Lines: %d | Errors: %d | Warnings: %d\n" "$total" "$errors" "$warns"
EOF
chmod +x "$TMP_SH"

cat >"$TMP_PY" <<'EOF'
import sys
total = 0
errors = 0
warns = 0
with open(sys.argv[1], "r", encoding="utf-8") as f:
    for line in f:
        clean = line.strip()
        if not clean:
            continue
        total += 1
        if "ERROR" in clean:
            errors += 1
        if "WARN" in clean:
            warns += 1
print(f"Lines: {total} | Errors: {errors} | Warnings: {warns}")
EOF

chant_out="$("$TMP_BIN" "$TMP_LOG")"
bash_out="$(bash "$TMP_SH" "$TMP_LOG")"
py_out="$(python3 "$TMP_PY" "$TMP_LOG")"

if [ "$chant_out" != "$bash_out" ] || [ "$chant_out" != "$py_out" ]; then
    echo "Output mismatch!"
    echo "  Chant : $chant_out"
    echo "  Bash  : $bash_out"
    echo "  Python: $py_out"
    exit 1
fi

measure_cmd() {
    local label="$1"
    local size_note="$2"
    shift 2
    # Warmup
    "$@" >/dev/null
    local median_ms
    median_ms="$(python3 - "$@" <<'PYEOF'
import subprocess, sys, time
cmd = sys.argv[1:]
times = []
for _ in range(7):
    t0 = time.perf_counter()
    subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    times.append((time.perf_counter() - t0) * 1000.0)
times.sort()
print(f"{times[len(times)//2]:.2f}")
PYEOF
)"
    local rss_kb
    if [ -x /usr/bin/time ]; then
        rss_kb="$(/usr/bin/time -v "$@" 2>&1 >/dev/null | awk -F: '/Maximum resident set size/ {gsub(/ /,"",$2); print $2}')"
    else
        if [ ! -x "$TMP_RSS_BIN" ]; then
            cat >"$TMP_RSS_C" <<'CEOF'
#define _DEFAULT_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>
int main(int argc, char **argv) {
    if (argc < 2) return 1;
    pid_t pid = vfork();
    if (pid == 0) {
        int devnull = open("/dev/null", O_WRONLY);
        if (devnull >= 0) { dup2(devnull, 1); dup2(devnull, 2); close(devnull); }
        execvp(argv[1], &argv[1]);
        _exit(127);
    }
    int st = 0;
    struct rusage ru;
    if (wait4(pid, &st, 0, &ru) < 0) return 1;
    printf("%ld\n", ru.ru_maxrss);
    return WIFEXITED(st) ? WEXITSTATUS(st) : 1;
}
CEOF
            gcc -O2 "$TMP_RSS_C" -o "$TMP_RSS_BIN"
        fi
        rss_kb="$("$TMP_RSS_BIN" "$@")"
    fi
    printf "| %-22s | %-21s | %9s ms | %8s KB |\n" "$label" "$size_note" "$median_ms" "$rss_kb"
}

chant_bytes=$(wc -c < "$TMP_BIN")
chant_kb=$(awk "BEGIN {printf \"%.2f KB\", $chant_bytes/1024}")
sh_bytes=$(wc -c < "$TMP_SH")
py_bytes=$(wc -c < "$TMP_PY")

echo "Verified output: $chant_out"
echo "Host: $(uname -srmo) | GCC: $(gcc -dumpversion) | Python: $(python3 --version 2>&1)"
echo
echo "| Runtime                | Artifact Size         | Median Time  | Peak RSS    |"
echo "| :--------------------- | :-------------------- | -----------: | ----------: |"
measure_cmd "Chant (C99 native)" "$chant_kb (standalone)" "$TMP_BIN" "$TMP_LOG"
measure_cmd "Python 3" "${py_bytes} B + runtime" python3 "$TMP_PY" "$TMP_LOG"
measure_cmd "Bash (builtin loop)" "${sh_bytes} B + bash" bash "$TMP_SH" "$TMP_LOG"
