# Instant native Linux system monitor (< 16 KB compiled binary)
# Reads /proc/loadavg and /proc/meminfo without spawning subprocesses.

show "=== Chant System Info ==="

read text from "/proc/loadavg" into [raw_load] or stop "Cannot read /proc/loadavg"
load: trim [raw_load]
show "Loadavg: [load]"

read lines from "/proc/meminfo" into [mem_lines] or stop "Cannot read /proc/meminfo"
each line in [mem_lines]:
    clean: trim [line]
    if [clean] starts with "MemTotal:":
        show "[clean]"
    if [clean] starts with "MemAvailable:":
        show "[clean]"
    if [clean] starts with "SwapTotal:":
        show "[clean]"
    if [clean] starts with "SwapFree:":
        show "[clean]"
