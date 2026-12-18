# Central fuzzel system launcher for IT diagnostics, doctor, clipboard, calculator, file finder, and power
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

mut mode: ""
arg 1 into [mode] or:
    mode = ""

if [mode] is empty:
    m_tmp: "/tmp/chant_sysmenu_main.txt"
    write "it\ndoctor\nclip\ncalc\nfind\npower\n" to [m_tmp] or stop "Failed to stage system menu"
    mut raw_m: ""
    capture text from "fuzzel --dmenu --prompt='System Menu ❯ ' --width=25 --lines=6 < /tmp/chant_sysmenu_main.txt" into [raw_m] or:
        run exec ["rm", "-f", [m_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [m_tmp]] or skip
    mode = trim [raw_m]

if [mode] is empty:
    exit 0

if [mode] is "it" or [mode] is "net":
    run exec ["[home]/.local/bin/net-diag"] or:
        exit 1
    exit 0

if [mode] is "doctor":
    run exec ["[home]/.local/bin/ai-doctor"] or:
        exit 1
    exit 0

if [mode] is "clip":
    run exec ["[home]/.local/bin/clip-pick"] or:
        exit 1
    exit 0

if [mode] is "power":
    p_tmp: "/tmp/chant_sysmenu_power.txt"
    write "Lock Screen\nSuspend (Sleep)\nLogout\nReboot\nShutdown\n" to [p_tmp] or stop "Failed to stage power menu"
    mut raw_p: ""
    capture text from "fuzzel --dmenu --prompt='Power ❯ ' --width=25 --lines=5 < /tmp/chant_sysmenu_power.txt" into [raw_p] or:
        run exec ["rm", "-f", [p_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [p_tmp]] or skip
    pchoice: trim [raw_p]
    if [pchoice] is "Lock Screen":
        run exec ["gtklock", "-d"] or skip
    if [pchoice] is "Suspend (Sleep)":
        run exec ["sh", "-c", "gtklock -d && loginctl suspend"] or skip
    if [pchoice] is "Logout":
        run exec ["labwc", "--exit"] or skip
    if [pchoice] is "Reboot":
        run exec ["loginctl", "reboot"] or skip
    if [pchoice] is "Shutdown":
        run exec ["loginctl", "poweroff"] or skip
    exit 0

if [mode] is "calc":
    mut raw_exp: ""
    capture text from "fuzzel --dmenu --prompt='Hitung ❯ ' --width=35 --lines=0 < /dev/null" into [raw_exp] or:
        exit 0
    exp: trim [raw_exp]
    if [exp] is empty:
        exit 0
    exp_tmp: "/tmp/chant_sysmenu_exp.txt"
    write [exp] to [exp_tmp] or stop "Failed to stage expression"

    mut has_qalc: true
    run exec ["sh", "-c", "command -v qalc >/dev/null 2>&1"] or:
        has_qalc = false

    mut raw_res: ""
    if [has_qalc] is true:
        capture text from "qalc -t \"$(cat /tmp/chant_sysmenu_exp.txt)\" 2>/dev/null" into [raw_res] or:
            raw_res = ""
    else:
        capture text from "printf 'scale=2; %s\\n' \"$(cat /tmp/chant_sysmenu_exp.txt)\" | bc -l 2>/dev/null" into [raw_res] or:
            raw_res = ""
    run exec ["rm", "-f", [exp_tmp]] or skip

    res: trim [raw_res]
    if [res] is not empty:
        res_tmp: "/tmp/chant_sysmenu_res.txt"
        write [res] to [res_tmp] or stop "Failed to stage calc result"
        run "wl-copy < /tmp/chant_sysmenu_res.txt" or skip
        run exec ["rm", "-f", [res_tmp]] or skip
        run exec ["notify-send", "-r", "995", "-t", "4000", "Hasil: [res]", "Rumus: [exp] (Disalin)"] or skip
    exit 0

if [mode] is "find":
    find_tmp: "/tmp/chant_sysmenu_find.txt"
    run "fd . \"${HOME:-/home/yusrTix}\" --hidden --exclude .git --exclude .cache --exclude .local --exclude .config --exclude .npm --exclude .cargo --exclude .dotnet --exclude .gemini --exclude .antigravity-ide --exclude .steam --exclude .vscode --exclude .var --exclude node_modules 2>/dev/null | sed \"s|^${HOME:-/home/yusrTix}/||\" > /tmp/chant_sysmenu_find.txt" or:
        run exec ["rm", "-f", [find_tmp]] or skip
        exit 0
    mut raw_f: ""
    capture text from "fuzzel --dmenu --prompt='Cari File ❯ ' --width=55 --lines=12 < /tmp/chant_sysmenu_find.txt" into [raw_f] or:
        run exec ["rm", "-f", [find_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [find_tmp]] or skip
    picked: trim [raw_f]
    if [picked] is not empty:
        run exec ["xdg-open", "[home]/[picked]"] or skip
    exit 0
