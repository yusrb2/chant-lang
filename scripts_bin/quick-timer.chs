# Focus/Break countdown timer integrated with flowd daemon and standalone fallback
task standalone_cancel:
    state_file: "/tmp/quick-timer.state"
    if [state_file] does not exist:
        run exec ["notify-send", "-r", "975", "-t", "2500", "Quick Timer", "Tidak ada timer aktif."] or skip
        exit 0
    mut st_raw: ""
    read text from [state_file] into [st_raw] or:
        st_raw = ""
    scols: split [st_raw] by "\t"
    mut lbl: ""
    mut pid_s: ""
    mut sidx: 0
    each sc in [scols]:
        if [sidx] == 1:
            lbl = trim [sc]
        if [sidx] == 2:
            pid_s = trim [sc]
        sidx++
    if [pid_s] is not empty:
        run exec ["pkill", "-P", [pid_s]] or skip
        run exec ["kill", "-TERM", [pid_s]] or skip
    run exec ["rm", "-f", [state_file]] or skip
    run exec ["notify-send", "-r", "975", "-t", "2500", "Quick Timer", "Timer ([lbl]) dibatalkan."] or skip
    exit 0

task standalone_status:
    state_file: "/tmp/quick-timer.state"
    if [state_file] does not exist:
        run exec ["notify-send", "-r", "975", "-t", "2500", "Quick Timer", "Tidak ada timer aktif."] or skip
        exit 0
    mut st_raw2: ""
    read text from [state_file] into [st_raw2] or:
        st_raw2 = ""
    scols2: split [st_raw2] by "\t"
    mut end_s: "0"
    mut lbl2: ""
    mut sidx2: 0
    each sc in [scols2]:
        if [sidx2] == 0:
            end_s = trim [sc]
        if [sidx2] == 1:
            lbl2 = trim [sc]
        sidx2++
    mut end_ep: 0
    to number [end_s] -> [end_ep] or:
        end_ep = 0
    calc [end_ep] - timestamp -> [rem_f]
    mut rem_s: 0
    if [rem_f] > 0:
        calc [rem_f] % 1 -> [rrem]
        calc [rem_f] - [rrem] -> [rem_s]
    calc [rem_s] % 60 -> [ss]
    calc ([rem_s] - [ss]) / 60 -> [mm]
    run exec ["notify-send", "-r", "975", "-t", "3500", "Quick Timer", "Sisa waktu: [mm]m [ss]s ([lbl2])"] or skip
    exit 0

mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

mut runtime: ""
env "XDG_RUNTIME_DIR" into [runtime] or:
    runtime = ""

flowd_sock: "[runtime]/flowd.sock"
flowdctl: "[home]/.local/bin/flowdctl"
state_file: "/tmp/quick-timer.state"

mut arg1: ""
arg 1 into [arg1] or:
    arg1 = ""

# --- Mode A: flowd daemon active ---
if [runtime] is not empty and [flowd_sock] exists and [flowdctl] exists:
    mut fst: ""
    capture text from "\"${HOME:-/home/yusrTix}/.local/bin/flowdctl\" status 2>/dev/null" into [fst] or:
        fst = ""
    fclean: trim [fst]
    is_active: [fclean] is not empty and not ([fclean] starts with "IDLE") and not ([fclean] starts with "ERR ")

    if [arg1] is "cancel" or [arg1] is "stop":
        if [is_active] is true:
            run exec [[flowdctl], "stop"] or skip
            run exec ["notify-send", "-r", "975", "-t", "2500", "Quick Timer", "Timer ([fclean]) dibatalkan."] or skip
        else:
            run exec ["notify-send", "-r", "975", "-t", "2500", "Quick Timer", "Tidak ada timer aktif."] or skip
        exit 0

    if [arg1] is "status":
        if [is_active] is true:
            run exec ["notify-send", "-r", "975", "-t", "3500", "Quick Timer", "Status: [fclean]"] or skip
        else:
            run exec ["notify-send", "-r", "975", "-t", "2500", "Quick Timer", "Tidak ada timer aktif."] or skip
        exit 0

    if [arg1] is empty and [is_active] is true:
        am_tmp: "/tmp/chant_qtimer_act.menu"
        write "Status: [fclean]\nBatalkan Timer\nTutup\n" to [am_tmp] or stop "Failed to stage active timer menu"
        mut r_act: ""
        capture text from "fuzzel --dmenu --prompt='Timer Aktif ❯ ' --width=44 --lines=3 < /tmp/chant_qtimer_act.menu" into [r_act] or:
            run exec ["rm", "-f", [am_tmp]] or skip
            exit 0
        run exec ["rm", "-f", [am_tmp]] or skip
        act: trim [r_act]
        if [act] is "Batalkan Timer":
            run exec [[flowdctl], "stop"] or skip
            run exec ["notify-send", "-r", "975", "-t", "2500", "Quick Timer", "Timer dibatalkan."] or skip
        exit 0

    mut mins: 0
    if [arg1] is not empty:
        to number [arg1] -> [mins] or:
            mins = 0
    else:
        pm_tmp: "/tmp/chant_qtimer_pre.menu"
        write "5m  (Break Singkat)\n15m (Review Tiket)\n25m (Pomodoro)\n45m (Deep Work)\n" to [pm_tmp] or stop "Failed to stage preset menu"
        mut r_ch: ""
        capture text from "fuzzel --dmenu --prompt='Timer (menit / preset) ❯ ' --width=36 --lines=4 < /tmp/chant_qtimer_pre.menu" into [r_ch] or:
            run exec ["rm", "-f", [pm_tmp]] or skip
            exit 0
        run exec ["rm", "-f", [pm_tmp]] or skip
        ch: trim [r_ch]
        if [ch] is empty:
            exit 0
        mparts: split [ch] by "m"
        each mp in [mparts]:
            ms: trim [mp]
            to number [ms] -> [mins] or skip
            stop

    if [mins] <= 0:
        exit 0

    calc [mins] % 1 -> [mrem]
    calc [mins] - [mrem] -> [imins]
    if [imins] == 5:
        run exec [[flowdctl], "break", "5", "Break Singkat"] or:
            exit 1
    else:
        run exec [[flowdctl], "focus", "[imins]", "[imins] menit"] or:
            exit 1
    exit 0

# --- Mode B: Standalone fallback timer ---
if [arg1] is "cancel" or [arg1] is "stop":
    do standalone_cancel

if [arg1] is "status":
    do standalone_status

mut fmins: 0
if [arg1] is not empty:
    to number [arg1] -> [fmins] or:
        fmins = 0
else:
    pm_tmp2: "/tmp/chant_qtimer_pre2.menu"
    write "5m  (Break Singkat)\n15m (Review Tiket)\n25m (Pomodoro)\n45m (Deep Work)\n" to [pm_tmp2] or stop "Failed to stage preset menu"
    mut r_ch2: ""
    capture text from "fuzzel --dmenu --prompt='Timer (menit / preset) ❯ ' --width=36 --lines=4 < /tmp/chant_qtimer_pre2.menu" into [r_ch2] or:
        run exec ["rm", "-f", [pm_tmp2]] or skip
        exit 0
    run exec ["rm", "-f", [pm_tmp2]] or skip
    ch2: trim [r_ch2]
    if [ch2] is empty:
        exit 0
    mparts2: split [ch2] by "m"
    each mp in [mparts2]:
        ms2: trim [mp]
        to number [ms2] -> [fmins] or skip
        stop

if [fmins] <= 0:
    exit 0

calc [fmins] % 1 -> [fmrem]
calc [fmins] - [fmrem] -> [ifmins]
calc [ifmins] * 60 -> [secs]
calc timestamp + [secs] -> [end_now]
calc [end_now] % 1 -> [erem]
calc [end_now] - [erem] -> [end_int]
label: "[ifmins] menit"

pid_tmp: "/tmp/chant_qtimer_bg.pid"
run exec ["sh", "-c", "nohup sh -c 'sleep \"$1\"; rm -f /tmp/quick-timer.state; notify-send -u critical -t 0 -a \"Quick Timer\" \"Waktu Habis ($2)\" \"Klik untuk menutup pengingat ini\"; pw-play /usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga >/dev/null 2>&1' _ \"$1\" \"$2\" >/dev/null 2>&1 & echo $! > /tmp/chant_qtimer_bg.pid", "_", "[secs]", [label]] or skip
mut bg_pid: "0"
read text from [pid_tmp] into [bg_pid] or:
    bg_pid = "0"
run exec ["rm", "-f", [pid_tmp]] or skip

pid_clean: trim [bg_pid]
write "[end_int]\t[label]\t[pid_clean]\n" to [state_file] or skip
run exec ["notify-send", "-r", "975", "-t", "3000", "Quick Timer", "Hitung mundur [label] dimulai"] or skip
