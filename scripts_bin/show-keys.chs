task pretty_key(raw_k: TEXT) -> TEXT:
    k1: replace "C-" with "Ctrl+" in [raw_k]
    k2: replace "W-" with "Super+" in [k1]
    k3: replace "A-" with "Alt+" in [k2]
    k4: replace "S-" with "Shift+" in [k3]
    k5: replace "Super_L" with "Super (Tap)" in [k4]
    return [k5]

task pad_right(s: TEXT, width: NUMBER) -> TEXT:
    chars: split [s] by ""
    len: count of [chars]
    if [len] >= [width]:
        return [s]
    mut out: [s]
    mut rem: 0
    calc [width] - [len] -> [rem]
    repeat [rem] times:
        out = "[out] "
    return [out]

task clean_disp(disp: TEXT, home: TEXT) -> TEXT:
    mut out: replace "[home]/.local/bin/" with "" in [disp]
    out = replace "toggle-run fuzzel " with "" in [out]
    out = replace "toggle-run menu " with "" in [out]
    if [out] starts with "toggle-run app ":
        extract "toggle-run app {target} {rest}" from [out] into [m] or skip
        if [m] has "rest":
            get m["rest"] or [out] into [out]
    if [out] starts with "toggle-run win ":
        extract "toggle-run win {target} {rest}" from [out] into [m] or skip
        if [m] has "rest":
            get m["rest"] or [out] into [out]
    if [out] starts with "toggle-run hud '":
        extract "toggle-run hud '{title}' {rest}" from [out] into [m] or skip
        if [m] has "rest":
            get m["rest"] or [out] into [out]
    if [out] starts with "toggle-run hud \"":
        extract "toggle-run hud \"{title}\" {rest}" from [out] into [m] or skip
        if [m] has "rest":
            get m["rest"] or [out] into [out]
    return [out]

task load_chords(chords_file: TEXT) -> LIST<TEXT>:
    mut entries: [""]
    remove "" from [entries]
    if [chords_file] does not exist:
        return [entries]
    read lines from [chords_file] into [lines] or:
        return [entries]
    each line in [lines]:
        trimmed: trim [line]
        if [trimmed] is empty:
            skip
        if [trimmed] starts with "#":
            skip
        cols: split [trimmed] by "\t"
        col_count: count of [cols]
        if [col_count] >= 4:
            seq: at 0 in [cols]
            cat: at 1 in [cols]
            lbl: at 2 in [cols]
            cmd: at 3 in [cols]
            seq_chars: split [seq] by ""
            seq_joined: join [seq_chars] with " -> "
            left: pad_right("Super+Space -> [seq_joined]", 24)
            disp: "\[chord\]   [left] | \[[cat]\] [lbl]"
            add "[disp]\t[cmd]" to [entries]
    return [entries]

task format_rc_action(cur_k: TEXT, trimmed: TEXT, home: TEXT) -> TEXT:
    extract "name=\"{act}\"" from [trimmed] into [act_map] or:
        return ""
    get act_map["act"] or "" into [act]
    if [act] is empty:
        return ""
    left: pad_right([cur_k], 22)
    if [act] is "Execute":
        extract "command=\"{cmd}\"" from [trimmed] into [cmd_map] or:
            return ""
        get cmd_map["cmd"] or "" into [cmd]
        clean: clean_disp([cmd], [home])
        return "\[labwc\]   [left] | [clean]\t[cmd]"
    if [act] is "Reconfigure":
        return "\[labwc\]   [left] | Reload Config labwc\tlabwc --reconfigure"
    mut extra: ""
    if [trimmed] contains "to=\"":
        extract "to=\"{to}\"" from [trimmed] into [to_map] or skip
        if [to_map] has "to":
            get to_map["to"] or "" into [to_val]
            extra = " -> [to_val]"
    if [extra] is empty and [trimmed] contains "direction=\"":
        extract "direction=\"{dir}\"" from [trimmed] into [dir_map] or skip
        if [dir_map] has "dir":
            get dir_map["dir"] or "" into [dir_val]
            extra = " -> [dir_val]"
    return "\[labwc\]   [left] | [act][extra]\t"

task parse_kb_attr(trimmed: TEXT) -> TEXT:
    if not ([trimmed] contains "<keybind "):
        return ""
    if not ([trimmed] contains "key=\""):
        return ""
    extract "key=\"{k}\"" from [trimmed] into [kb_map] or:
        return ""
    get kb_map["k"] or "" into [raw_k]
    if [raw_k] is empty:
        return ""
    return pretty_key([raw_k])

task load_rc(rc_file: TEXT, home: TEXT) -> LIST<TEXT>:
    mut entries: [""]
    remove "" from [entries]
    if [rc_file] does not exist:
        return [entries]
    read lines from [rc_file] into [lines] or:
        return [entries]
    mut in_kb: false
    mut cur_k: ""
    each line in [lines]:
        trimmed: trim [line]
        if [trimmed] is "<keyboard>":
            in_kb = true
            skip
        if [trimmed] is "</keyboard>":
            in_kb = false
            skip
        if not [in_kb]:
            skip
        maybe_k: parse_kb_attr([trimmed])
        if [maybe_k] is not empty:
            cur_k = [maybe_k]
        if not ([trimmed] contains "<action "):
            skip
        if [cur_k] is empty:
            skip
        row: format_rc_action([cur_k], [trimmed], [home])
        if [row] is not empty:
            add [row] to [entries]
        cur_k = ""
    return [entries]

task load_gestures(gest_file: TEXT, home: TEXT) -> LIST<TEXT>:
    mut entries: [""]
    remove "" from [entries]
    if [gest_file] does not exist:
        return [entries]
    read lines from [gest_file] into [lines] or:
        return [entries]
    each line in [lines]:
        trimmed: trim [line]
        if not ([trimmed] starts with "gesture "):
            skip
        extract "gesture {gdir} {gtype} {gfingers} {gcmd}" from [trimmed] into [gmap] or skip
        if [gmap] has "gcmd":
            get gmap["gdir"] or "" into [gdir]
            get gmap["gtype"] or "" into [gtype]
            get gmap["gfingers"] or "" into [gfingers]
            get gmap["gcmd"] or "" into [gcmd]
            left: pad_right("[gdir] [gtype] ([gfingers]-jari)", 22)
            clean: clean_disp([gcmd], [home])
            add "\[gesture\] [left] | [clean]\t[gcmd]" to [entries]
    return [entries]

task builtin_entries(home: TEXT) -> LIST<TEXT>:
    mut entries: [""]
    remove "" from [entries]
    add "\[tui-hub\] Super+u -> 1..18        | NetMon/Ping/Disk/Share/KB/MPV/AI/Doctor\t[home]/.local/bin/tui-hub" to [entries]
    add "\[doctor\]  ai-doctor              | Diagnosis Service Dinit, Kernel & Disk + AI\t[home]/.local/bin/ai-doctor" to [entries]
    add "\[auto\]    auto-tidy / apply-sys  | Auto-Sort Downloads / Pasang Rule Udev+NM\t[home]/.local/bin/auto-tidy" to [entries]
    add "\[ai\]      ai / aicmd / pipe|ai   | CLI AI Chat, Generate Command (+copy), Analisis Pipe\t[home]/.local/bin/ai-ask --chat" to [entries]
    add "\[rdp\]     Super+F6               | Lepas/Ambil Grab Keyboard RDP (labwc)\t[home]/.local/bin/rdp-winpro --pick" to [entries]
    add "\[rdp\]     Ctrl+Alt+Enter         | Toggle Fullscreen RDP (wlfreerdp3)\t[home]/.local/bin/rdp-winpro --pick" to [entries]
    add "\[foot\]    Ctrl+Shift+C / V       | Copy / Paste Terminal\tfootclient" to [entries]
    add "\[foot\]    Ctrl+Shift+R / F       | Reset / Search Scrollback\tfootclient" to [entries]
    add "\[yazi\]    h j k l / / / q        | Navigasi / Cari / Keluar\tfootclient --app-id=tui-yazi -e yazi" to [entries]
    add "\[yazi\]    Space / y / x / p      | Select / Copy / Cut / Paste\tfootclient --app-id=tui-yazi -e yazi" to [entries]
    add "\[micro\]   Ctrl+S / Q / F / G     | Save / Quit / Find / Keybindings\tfootclient --app-id=tui-micro -e micro" to [entries]
    add "\[tmux\]    Ctrl+B c / n / % / \"   | Tab Baru / Next / Split V / H\t[home]/.local/bin/scratchpad" to [entries]
    add "\[tmux\]    Ctrl+B d / \[           | Detach / Copy-Scroll Mode\t[home]/.local/bin/scratchpad" to [entries]
    add "\[sync\]    dot-sync               | Sync Dotfiles ke ~/artix-dotfiles & Git\t[home]/.local/bin/dot-sync" to [entries]
    add "\[clean\]   clean-system           | Audit & Hapus Paket Mubazir / Orphan\tfootclient --app-id=tui-small -e [home]/.local/bin/clean-system" to [entries]
    return [entries]

task read_tmp_and_rm(tmp_path: TEXT) -> TEXT:
    mut out: ""
    if [tmp_path] exists:
        read lines from [tmp_path] into [lines] or skip
        out = join [lines] with "\n"
        run exec ["rm", "-f", [tmp_path]] or skip
    return [out]

task run_fuzzel(prompt: TEXT, width: NUMBER, lines: NUMBER, labels: LIST<TEXT>) -> TEXT:
    ts: timestamp
    tmp_in: "/tmp/show-keys-in-[ts].tmp"
    tmp_out: "/tmp/show-keys-out-[ts].tmp"
    write "" to [tmp_in] or stop "Gagal menulis buffer fuzzel"
    each lbl in [labels]:
        append "[lbl]\n" to [tmp_in] or stop "Gagal menulis baris fuzzel"
    run exec ["sh", "-c", "fuzzel --dmenu --prompt=\"$3\" --width=\"$4\" --lines=\"$5\" < \"$1\" > \"$2\" 2>/dev/null || true", "_", [tmp_in], [tmp_out], [prompt], "[width]", "[lines]"] or skip
    run exec ["rm", "-f", [tmp_in]] or skip
    sel: read_tmp_and_rm([tmp_out])
    return trim [sel]

task launch_detached(cmd: TEXT, home: TEXT):
    if [cmd] is empty:
        return
    mut cur_path: "/usr/local/bin:/usr/bin:/bin"
    env "PATH" into [cur_path] or skip
    wrapped: "PATH=\"[home]/.local/bin:[cur_path]\" exec sh -c \"$1\" </dev/null >/dev/null 2>&1"
    run exec ["setsid", "-f", "sh", "-c", [wrapped], "_", [cmd]] or skip

mut home: "/home/yusrTix"
env "HOME" into [home] or skip

rc_file: "[home]/.config/labwc/rc.xml"
gest_file: "[home]/.config/libinput-gestures.conf"
chords_file: "[home]/.config/labwc/keychords.tsv"

mut mode: ""
arg 1 into [mode] or skip

mut raw_rows: [""]
remove "" from [raw_rows]

chord_rows: load_chords([chords_file])
each r in [chord_rows]:
    add [r] to [raw_rows]

if [mode] is not "--chords":
    rc_rows: load_rc([rc_file], [home])
    each r in [rc_rows]:
        add [r] to [raw_rows]
    gest_rows: load_gestures([gest_file], [home])
    each r in [gest_rows]:
        add [r] to [raw_rows]
    static_rows: builtin_entries([home])
    each r in [static_rows]:
        add [r] to [raw_rows]

mut labels: [""]
remove "" from [labels]
mut cmd_map: map of TEXT

each row in [raw_rows]:
    parts: split [row] by "\t"
    disp: at 0 in [parts]
    cmd: at 1 in [parts] or ""
    if [disp] is not empty:
        add [disp] to [labels]
        set cmd_map[disp] = [cmd]

if [mode] is "--dump":
    each lbl in [labels]:
        show [lbl]
    exit 0

mut prompt: "Master Shortcuts ❯ "
mut width: 82
if [mode] is "--chords":
    prompt = "Keychords (Super+Space) ❯ "
    width = 84

sel: run_fuzzel([prompt], [width], 18, [labels])
if [sel] is empty:
    exit 0

get cmd_map[sel] or "" into [chosen]
if [chosen] is not empty:
    do launch_detached([chosen], [home])
