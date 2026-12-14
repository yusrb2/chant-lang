# 10,000-line log processing benchmark workload for Chant vs Bash vs Python 3

arg 1 into [log_path] or stop "Usage: log_bench <logfile>"
read lines from [log_path] into [rows] or stop "Cannot read log file"

mut total: 0
mut errors: 0
mut warns: 0

each row in [rows]:
    clean: trim [row]
    if [clean] is empty -> skip
    total += 1
    if [clean] contains "ERROR":
        errors += 1
    if [clean] contains "WARN":
        warns += 1

show "Lines: [total] | Errors: [errors] | Warnings: [warns]"
