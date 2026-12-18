#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CHANT="$ROOT/target/release/chant"

if [[ ! -x "$CHANT" ]]; then
    echo "Building release binary..."
    cargo build --manifest-path "$ROOT/Cargo.toml" -p chant_cli --release
fi

TMP_DIR="$(mktemp -d /tmp/chant_bench.XXXXXX)"
trap 'rm -rf "$TMP_DIR"' EXIT

cat > "$TMP_DIR/runner.c" <<'EOF'
#define _DEFAULT_SOURCE
#include <fcntl.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

extern char **environ;

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    int runs = atoi(argv[1]);
    double min_ms = 1e18, sum_ms = 0.0;
    long max_rss = 0;
    int devnull = open("/dev/null", O_WRONLY);
    posix_spawn_file_actions_t fa;
    posix_spawn_file_actions_init(&fa);
    posix_spawn_file_actions_adddup2(&fa, devnull, STDOUT_FILENO);
    posix_spawn_file_actions_adddup2(&fa, devnull, STDERR_FILENO);

    for (int i = 0; i < runs; i++) {
        struct timespec t0, t1;
        clock_gettime(CLOCK_MONOTONIC, &t0);
        pid_t pid;
        if (posix_spawn(&pid, argv[2], &fa, NULL, &argv[2], environ) != 0) return 1;
        int st = 0;
        struct rusage ru;
        wait4(pid, &st, 0, &ru);
        clock_gettime(CLOCK_MONOTONIC, &t1);
        if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) return 3;
        double ms = (t1.tv_sec - t0.tv_sec) * 1000.0 + (t1.tv_nsec - t0.tv_nsec) / 1e6;
        if (ms < min_ms) min_ms = ms;
        sum_ms += ms;
        if (ru.ru_maxrss > max_rss) max_rss = ru.ru_maxrss;
    }
    printf("runs=%d min=%.3f ms avg=%.3f ms VmHWM=%ld KB (%.2f MB)\n",
           runs, min_ms, sum_ms / runs, max_rss, max_rss / 1024.0);
    return 0;
}
EOF
gcc -O2 "$TMP_DIR/runner.c" -o "$TMP_DIR/runner"

echo 'show "ok"' > "$TMP_DIR/min.chs"
"$CHANT" build "$TMP_DIR/min.chs" --release -o "$TMP_DIR/min_rel" >/dev/null
"$CHANT" build "$ROOT/scripts_bin/bat-guard.chs" --release -o "$TMP_DIR/bat_guard_rel" >/dev/null
"$CHANT" build "$ROOT/scripts_bin/show-keys.chs" --release -o "$TMP_DIR/show_keys_rel" >/dev/null
"$CHANT" build "$ROOT/scripts_bin/show-keys.chs" --size -o "$TMP_DIR/show_keys_size" >/dev/null

python3 - "$TMP_DIR/bench_25k.tsv" "$TMP_DIR/bench_100k.tsv" <<'PY'
import sys
with open(sys.argv[1], "w") as f:
    for i in range(25000):
        cat = ["sys", "net", "app", "sec"][i % 4]
        f.write(f"2026-12-17T12:00:00Z\t{cat}\t{i % 97}\tworker_item_{i:05d}\tOK\n")
with open(sys.argv[2], "w") as f:
    for i in range(100000):
        cat = ["sys", "net", "app", "sec"][i % 4]
        f.write(f"2026-12-17T12:00:00Z\t{cat}\t{i % 97}\tworker_item_{i:06d}\tOK\n")
PY

cat > "$TMP_DIR/bench_25k.chs" <<EOF
arg 1 or "$TMP_DIR/bench_25k.tsv" -> [tsv_path]
mut total: 0
mut sys_cnt: 0
each line in file [tsv_path] or stop "open err":
    t: trim [line]
    skip if [t] is empty
    split [t] by "\t" into [dt, cat, w_str, item, st] or skip
    to number [w_str] -> [w] or skip
    total += [w]
    if [cat] is "sys":
        sys_cnt += 1
show "total=[total] sys=[sys_cnt]"
EOF
"$CHANT" build "$TMP_DIR/bench_25k.chs" --release -o "$TMP_DIR/bench_25k_rel" >/dev/null

echo "=== 1. ELF Sizes (x86_64 release) ==="
for b in min_rel bat_guard_rel show_keys_rel show_keys_size bench_25k_rel; do
    bytes=$(stat -c %s "$TMP_DIR/$b")
    kb=$(python3 -c "print(f'{$bytes/1024:.2f}')")
    printf "  %-18s %6s KB (%s bytes)\n" "$b" "$kb" "$bytes"
done

echo "=== 2. Runtime & VmHWM ==="
printf "  %-24s " "min (show ok):"
"$TMP_DIR/runner" 10 "$TMP_DIR/min_rel"
if [[ -f "$HOME/.config/labwc/keychords.tsv" ]]; then
    printf "  %-24s " "show-keys (--dump):"
    "$TMP_DIR/runner" 10 "$TMP_DIR/show_keys_rel" --dump
else
    printf "  %-24s skipped (~/.config/labwc/keychords.tsv missing)\n" "show-keys (--dump):"
fi
printf "  %-24s " "25k TSV (mmap):"
"$TMP_DIR/runner" 5 "$TMP_DIR/bench_25k_rel" "$TMP_DIR/bench_25k.tsv"
printf "  %-24s " "100k TSV (mmap):"
"$TMP_DIR/runner" 5 "$TMP_DIR/bench_25k_rel" "$TMP_DIR/bench_100k.tsv"

echo "=== 3. Sanitizer Checks (examples/0*.chs) ==="
for f in "$ROOT"/examples/0*.chs; do
    "$CHANT" test --sanitize "$f"
done
"$CHANT" run --sanitize "$ROOT/examples/01_hello_vars.chs" >/dev/null
"$CHANT" run --sanitize "$ROOT/examples/02_input_guards.chs" -- 42 >/dev/null
"$CHANT" run --sanitize "$ROOT/examples/03_lists_and_loops.chs" >/dev/null
"$CHANT" run --sanitize "$ROOT/examples/04_stream_file.chs" >/dev/null
"$CHANT" run --sanitize "$ROOT/examples/05_safe_exec.chs" >/dev/null
"$CHANT" run --sanitize "$ROOT/examples/06_functions_and_tests.chs" >/dev/null
echo "All example sanitizer runs passed cleanly."
