# Wayland window switcher using lswt + fuzzel + wlrctl
mut has_lswt: true
run exec ["sh", "-c", "command -v lswt >/dev/null 2>&1"] or:
    has_lswt = false

if [has_lswt] is false:
    run exec ["wtype", "-M", "alt", "-k", "Tab", "-m", "alt"] or:
        exit 1
    exit 0

capture lines from "lswt -t" into [raw_lines] or:
    exit 0

mut windows: []
mut row: 0
each line in [raw_lines]:
    row++
    if [row] == 1:
        skip
    clean: trim [line]
    if [clean] is not empty:
        add [clean] to [windows]

calc count of [windows] -> [total]
if [total] == 0:
    exit 0

mut max_lines: [total]
if [max_lines] > 14:
    max_lines = 14

payload: join [windows] with "\n"
menu_tmp: "/tmp/chant_win_switch.menu"
write "[payload]\n" to [menu_tmp] or stop "Failed to write window list"

mut raw_sel: ""
capture text from "fuzzel --dmenu --prompt='Window Switcher ❯ ' --width=68 --lines=14 < /tmp/chant_win_switch.menu" into [raw_sel] or:
    run exec ["rm", "-f", [menu_tmp]] or skip
    exit 0
run exec ["rm", "-f", [menu_tmp]] or skip

sel: trim [raw_sel]
if [sel] is empty:
    exit 0

parts: split [sel] by " "
mut app_id: ""
mut pidx: 0
each p in [parts]:
    if [pidx] == 0:
        app_id = [p]
    pidx++

mut focused: true
run exec ["wlrctl", "window", "focus", "app_id:[app_id]"] or:
    focused = false

if [focused] is false:
    run exec ["wlrctl", "window", "focus", "title:[sel]"] or:
        exit 1
