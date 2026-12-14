# Chant V0.4 Log Filter CLI Demo
# Usage: log_filter <logfile> <keyword>

task print_banner:
    tool: "Chant Log Filter"
    show "=== [tool] ==="

do print_banner

arg 1 into [log_path] or stop "Usage: log_filter <logfile> <keyword>"
arg 2 into [needle] or stop "Usage: log_filter <logfile> <keyword>"

read lines from [log_path] into [rows] or stop "Cannot read log file"

mut matches: []
each row in [rows]:
    clean: trim [row]
    if [clean] is empty -> skip
    if [clean] starts with "#" -> skip
    if [clean] contains [needle]:
        add [clean] to [matches]

calc count of [matches] -> [hit_count]
show "Matched [hit_count] line(s) containing '[needle]':"
each hit in [matches]:
    show "  [hit]"
