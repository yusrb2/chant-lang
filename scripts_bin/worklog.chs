# Monthly IT worklog logger, daily recap clipboard exporter, and editor launcher
import "./lib/ansi.chs"
import "./lib/sys.chs"

env "HOME" or "/home/yusrTix" -> [home]

task wl_log_file(notes_root: TEXT, ym_tag: TEXT) -> TEXT:
    if [notes_root] does not exist:
        run exec ["mkdir", "-p", [notes_root]] or stop "Failed to create Notes directory"
    return "[notes_root]/worklog-[ym_tag].md"

now_val: now
today: call parse_yyyy_mm_dd([now_val])
ym_str: call parse_yyyy_mm([now_val])
stamp: call parse_hh_mm([now_val])
log_file: call wl_log_file("[home]/Notes", [ym_str])

arg 1 or "" -> [arg1]

mut entry: ""
if [arg1] is "open":
    entry = "> Buka Worklog (Micro)"
if [arg1] is "recap":
    entry = "> Salin Rekap Hari Ini"

if [entry] is empty:
    menu_tmp: "/tmp/chant_worklog.menu"
    write "> Salin Rekap Hari Ini\n> Buka Worklog (Micro)\n" to [menu_tmp] or stop "Failed to stage worklog menu"
    mut raw_entry: ""
    capture text from "fuzzel --dmenu --prompt='Worklog ❯ ' --width=58 --lines=2 < /tmp/chant_worklog.menu" -> [raw_entry] or:
        run exec ["rm", "-f", [menu_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [menu_tmp]] or skip
    entry = trim [raw_entry]

if [entry] is empty:
    exit 0

if [entry] is "> Salin Rekap Hari Ini":
    if [log_file] does not exist:
        call sys_notify("Worklog", "973", "2500", "Worklog", "Belum ada entri untuk [today]")
        exit 0
    mut recap_lines: []
    mut in_day: false
    today_hdr: "## [today]"
    each wl in file [log_file] or stop "Failed to read worklog":
        if [wl] is [today_hdr]:
            in_day = true
            add [wl] to [recap_lines]
            skip
        break if [in_day] is true and [wl] starts with "## "
        if [in_day] is true:
            add [wl] to [recap_lines]
    if [recap_lines] is empty:
        call sys_notify("Worklog", "973", "2500", "Worklog", "Belum ada entri untuk [today]")
        exit 0
    recap_txt: join [recap_lines] with "\n"
    recap_tmp: "/tmp/chant_worklog_recap.txt"
    write "[recap_txt]\n" to [recap_tmp] or stop "Failed to stage recap"
    run "wl-copy < /tmp/chant_worklog_recap.txt" or skip
    run exec ["rm", "-f", [recap_tmp]] or skip
    call sys_notify("Worklog", "973", "3000", "Worklog", "Rekap [today] disalin ke clipboard")
    exit 0

if [entry] is "> Buka Worklog (Micro)":
    run exec ["footclient", "--app-id=tui-micro", "--title=Worklog", "-e", "micro", [log_file]] or:
        exit 1
    exit 0

mut has_today: false
if [log_file] exists:
    today_hdr2: "## [today]"
    each el in file [log_file] or skip:
        if [el] is [today_hdr2]:
            has_today = true
            break

if [has_today] is false:
    append "\n## [today]\n\n" to [log_file] or stop "Failed to append date header"

route_out: call sys_ip_route_default()
mut ip4: "offline"
if [route_out] contains "src ":
    after_src: split [route_out] by "src "
    get [after_src][1] or "" -> [tail_s]
    ip_tokens: split [tail_s] by " "
    each itok in [ip_tokens]:
        skip if [itok] is empty
        ip4 = [itok]
        break

append "- ([stamp]) ([ip4]) [entry]\n" to [log_file] or stop "Failed to append worklog entry"
call sys_notify("Worklog", "973", "2500", "Worklog Tercatat", "([stamp]) [entry]")
