# Toggle Deep Work focus mode via flowd daemon or fallback DND + swayidle inhibit
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

mut user: "yusrTix"
env "USER" into [user] or:
    user = "yusrTix"

mut runtime: ""
env "XDG_RUNTIME_DIR" into [runtime] or:
    runtime = ""

flowd_sock: "[runtime]/flowd.sock"
flowdctl: "[home]/.local/bin/flowdctl"

if [runtime] is not empty and [flowd_sock] exists and [flowdctl] exists:
    mut st: ""
    capture text from "\"${HOME:-/home/yusrTix}/.local/bin/flowdctl\" status" into [st] or:
        st = ""
    if [st] starts with "IDLE":
        run exec [[flowdctl], "focus", "0", "Deep Work"] or skip
        exit 0
    if [st] is not empty:
        run exec [[flowdctl], "stop"] or skip
        exit 0

state: "/tmp/focus-mode.active"
if [state] exists:
    run exec ["rm", "-f", [state]] or stop "Failed to remove focus-mode marker"
    run exec ["makoctl", "mode", "-r", "do-not-disturb"] or skip
    mut idle_running: true
    run exec ["pgrep", "-u", [user], "-x", "swayidle"] or:
        idle_running = false
    if "/tmp/caffeine.active" does not exist and [idle_running] is false:
        run exec ["setsid", "-f", "swayidle", "-w", "timeout", "300", "gtklock -d", "timeout", "600", "wlopm --off *", "resume", "wlopm --on *", "timeout", "900", "loginctl suspend", "before-sleep", "gtklock -d", "after-resume", "wlopm --on *"] or skip
    run exec ["notify-send", "-r", "984", "-t", "3000", "Focus Mode: NONAKTIF", "Notifikasi & auto-lock kembali normal"] or skip
    exit 0

run exec ["notify-send", "-r", "984", "-t", "2000", "Focus Mode: AKTIF", "DND aktif & swayidle dijeda"] or skip
sleep 200 ms
write "active\n" to [state] or stop "Failed to write focus-mode marker"
run exec ["makoctl", "mode", "-a", "do-not-disturb"] or skip
run exec ["pkill", "-u", [user], "-x", "swayidle"] or skip
