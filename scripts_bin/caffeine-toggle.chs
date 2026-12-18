# Toggle manual caffeine state (inhibits swayidle screen lock & suspend)
state: "/tmp/caffeine.active"
mut user: "yusrTix"
env "USER" into [user] or:
    user = "yusrTix"

if [state] exists:
    mut kind: ""
    read text from [state] into [raw_kind] or:
        kind = ""
    kind = trim [raw_kind]

    if [kind] is "auto":
        write "manual\n" to [state] or stop "Failed to update caffeine marker"
        run exec ["pkill", "-u", [user], "-x", "swayidle"] or skip
        run exec ["notify-send", "-r", "985", "-t", "3000", "Caffeine: MANUAL (AKTIF)", "Diubah dari auto-caffeine ke mode manual"] or skip
        exit 0

    run exec ["rm", "-f", [state]] or stop "Failed to remove caffeine marker"
    mut idle_running: true
    run exec ["pgrep", "-u", [user], "-x", "swayidle"] or:
        idle_running = false

    if "/tmp/focus-mode.active" does not exist and [idle_running] is false:
        run exec ["setsid", "-f", "swayidle", "-w", "timeout", "300", "gtklock -d", "timeout", "600", "wlopm --off *", "resume", "wlopm --on *", "timeout", "900", "loginctl suspend", "before-sleep", "gtklock -d", "after-resume", "wlopm --on *"] or skip

    run exec ["notify-send", "-r", "985", "-t", "3000", "Caffeine: NONAKTIF", "Auto-lock & suspend kembali aktif"] or skip
    exit 0

write "manual\n" to [state] or stop "Failed to write caffeine marker"
run exec ["pkill", "-u", [user], "-x", "swayidle"] or skip
run exec ["notify-send", "-r", "985", "-t", "3000", "Caffeine: AKTIF", "Auto-lock & suspend dijeda (swayidle berhenti)"] or skip
