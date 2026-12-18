# Workspace mode switcher for IT Support, Coding/Study, Browser, and Clean Slate
task mode_it_support:
    mut home: "/home/yusrTix"
    env "HOME" into [home] or:
        home = "/home/yusrTix"
    run exec ["wtype", "-M", "logo", "-k", "1", "-m", "logo"] or skip
    run exec ["setsid", "-f", "[home]/.local/bin/scratchpad"] or skip
    run exec ["setsid", "-f", "footclient", "--app-id=tui-ping", "--title=Watch: 192.168.40.251", "-e", "sh", "-c", "if command -v gping >/dev/null 2>&1; then exec gping 192.168.40.251; else exec ping 192.168.40.251; fi"] or skip
    notes_dir: "[home]/Notes"
    if [notes_dir] does not exist:
        run exec ["mkdir", "-p", [notes_dir]] or stop "Failed to create Notes dir"
    dt_parts: split now by " "
    mut d_str: "1970-01-01"
    mut didx: 0
    each dp in [dt_parts]:
        if [didx] == 0:
            d_str = [dp]
        didx++
    ymd: split [d_str] by "-"
    mut yyyy: "1970"
    mut mm: "01"
    mut yidx: 0
    each yp in [ymd]:
        if [yidx] == 0:
            yyyy = [yp]
        if [yidx] == 1:
            mm = [yp]
        yidx++
    wl: "[notes_dir]/worklog-[yyyy]-[mm].md"
    run exec ["setsid", "-f", "footclient", "--app-id=tui-micro", "--title=Worklog", "-e", "micro", [wl]] or skip
    run exec ["setsid", "-f", "[home]/.local/bin/rdp-winpro"] or skip

task mode_coding:
    mut home: "/home/yusrTix"
    env "HOME" into [home] or:
        home = "/home/yusrTix"
    run exec ["wtype", "-M", "logo", "-k", "1", "-m", "logo"] or skip
    run exec ["setsid", "-f", "footclient"] or skip
    run exec ["setsid", "-f", "footclient", "--app-id=tui-yazi", "-e", "yazi", "[home]/Projects"] or skip
    run exec ["setsid", "-f", "zen-browser"] or skip

task mode_browser:
    run exec ["setsid", "-f", "zen-browser"] or skip

task mode_clean_slate:
    win_ids: ["tui-yazi", "tui-micro", "tui-ping", "tui-netmon", "tui-disk", "tui-share", "tui-kb", "tui-qr", "tui-ai", "tui-calc", "tui-small", "tui-app", "taskmgr", "quicknote", "scratchpad", "pcmanfm"]
    each wid in [win_ids]:
        run exec ["wlrctl", "window", "close", "app_id:[wid]"] or skip
    run exec ["notify-send", "-r", "968", "-t", "2500", "Clean Slate", "Jendela kerja dibersihkan"] or skip

mut arg1: ""
arg 1 into [arg1] or:
    arg1 = ""

mut choice: ""
if [arg1] is "1" or [arg1] is "2" or [arg1] is "3" or [arg1] is "4":
    choice = "[arg1]."
else:
    menu_items: ["1. IT Support Shift (Scratchpad + Ping Server + Worklog + RDP)", "2. Coding & Kuliah (Terminal + Yazi + Zen Browser)", "3. Zen Browser Saja", "4. Clean Slate (Tutup Jendela Kerja)"]
    menu_txt: join [menu_items] with "\n"
    menu_tmp: "/tmp/chant_work_mode.menu"
    write "[menu_txt]\n" to [menu_tmp] or stop "Failed to stage work-mode menu"
    mut raw_sel: ""
    capture text from "fuzzel --dmenu --prompt='Workspace Mode ❯ ' --width=58 --lines=4 < /tmp/chant_work_mode.menu" into [raw_sel] or:
        run exec ["rm", "-f", [menu_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [menu_tmp]] or skip
    choice = trim [raw_sel]

if [choice] is empty:
    exit 0

if [choice] starts with "1.":
    do mode_it_support
if [choice] starts with "2.":
    do mode_coding
if [choice] starts with "3.":
    do mode_browser
if [choice] starts with "4.":
    do mode_clean_slate
