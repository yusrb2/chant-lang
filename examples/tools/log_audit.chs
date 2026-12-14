# Audits a log file for ERROR and WARN entries and writes a clean summary report.
# Usage: log_audit <logfile> [report_path]

arg 1 into [log_path] or stop "Usage: log_audit <logfile> (report_path)"

mut report_path: ""
arg 2 into [report_path] or:
    report_path = "/tmp/chant_log_audit_report.txt"

if [log_path] does not exist -> stop "Log file not found"

read lines from [log_path] into [rows] or stop "Cannot read log file"

mut total_lines: 0
mut error_count: 0
mut warn_count: 0
mut findings: []

each row in [rows]:
    clean: trim [row]
    if [clean] is empty -> skip
    total_lines += 1
    if [clean] contains "ERROR":
        error_count += 1
        add "ERR: [clean]" to [findings]
    if [clean] contains "WARN":
        warn_count += 1
        add "WRN: [clean]" to [findings]

header: "Chant Log Audit Report\nLines: [total_lines] | Errors: [error_count] | Warnings: [warn_count]\n"
write [header] to [report_path] or stop "Cannot write report file"

each entry in [findings]:
    append "[entry]\n" to [report_path] or stop "Cannot append finding to report"

show "Audit complete: [total_lines] lines, [error_count] errors, [warn_count] warnings -> [report_path]"
