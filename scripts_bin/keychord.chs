task get_esc() -> TEXT:
    mut e: ""
    capture text from "printf '\\033'" into [e] or skip
    return [e]

task read_line_quiet(path: TEXT) -> TEXT:
    if [path] does not exist:
        return ""
    read lines from [path] into [lines] or:
        return ""
    first: at 0 in [lines] or ""
    return trim [first]

task read_zone_temp(z: TEXT) -> TEXT:
    if not ([z] contains "thermal_zone"):
        return ""
    zt: read_line_quiet("[z]/type")
    if [zt] is not "x86_pkg_temp" and [zt] is not "TCPU":
        return ""
    zv: read_line_quiet("[z]/temp")
    if [zv] is empty:
        return ""
    mut znum: 0
    to number [zv] -> [znum] or:
        return ""
    mut deg: 0
    calc [znum] / 1000 -> [deg]
    deg_parts: split "[deg]" by "."
    deg_int: at 0 in [deg_parts] or ""
    if [deg_int] is empty:
        return ""
    return "[deg_int]°C"

task mini_status() -> TEXT:
    mut temp: ""
    zones: files in "/sys/class/thermal"
    each z in [zones]:
        t: read_zone_temp([z])
        if [t] is not empty:
            temp = [t]
            stop
    bat_raw: read_line_quiet("/sys/class/power_supply/BAT0/capacity")
    mut bat: ""
    if [bat_raw] is not empty:
        bat = "BAT [bat_raw]%"
    mut flags: ""
    if "/tmp/caffeine.active" exists:
        flags = "[flags] \[CAF\]"
    if "/tmp/focus-mode.active" exists:
        flags = "[flags] \[DND\]"
    mut out: ""
    if [temp] is not empty:
        out = "CPU [temp]"
    if [bat] is not empty:
        if [out] is not empty:
            out = "[out] | [bat]"
        else:
            out = [bat]
    return "[out][flags]"

task fit_col(s: TEXT, width: NUMBER) -> TEXT:
    chars: split [s] by ""
    len: count of [chars]
    mut out: ""
    mut idx: 0
    repeat [width] times:
        if [idx] < [len]:
            ch: at [idx] in [chars]
            out = "[out][ch]"
        else:
            out = "[out] "
        calc [idx] + 1 -> [idx]
    return [out]

task drop_last_char(s: TEXT) -> TEXT:
    chars: split [s] by ""
    len: count of [chars]
    if [len] <= 1:
        return ""
    mut out: ""
    mut idx: 0
    mut target: 0
    calc [len] - 1 -> [target]
    repeat [target] times:
        ch: at [idx] in [chars]
        out = "[out][ch]"
        calc [idx] + 1 -> [idx]
    return [out]

task to_lower_char(ch: TEXT) -> TEXT:
    up: "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
    lo: "abcdefghijklmnopqrstuvwxyz"
    up_chars: split [up] by ""
    lo_chars: split [lo] by ""
    mut idx: 0
    each u in [up_chars]:
        if [u] is [ch]:
            res: at [idx] in [lo_chars] or [ch]
            return [res]
        calc [idx] + 1 -> [idx]
    return [ch]

task is_alpha_num(ch: TEXT) -> FLAG:
    if [ch] is empty:
        return false
    allowed: "abcdefghijklmnopqrstuvwxyz0123456789"
    return [allowed] contains [ch]

task has_children(p: TEXT, seqs: LIST<TEXT>) -> FLAG:
    each seq in [seqs]:
        if [seq] is not [p] and [seq] starts with [p]:
            return true
    return false

task format_breadcrumb(p: TEXT, groups: MAP<TEXT, TEXT>) -> TEXT:
    esc: get_esc()
    c_reset: "[esc]\[0m"
    c_dim: "[esc]\[2m"
    c_accent: "[esc]\[36m"
    mut out: "Super+Space"
    if [p] is empty:
        return [out]
    mut cur: ""
    chars: split [p] by ""
    each ch in [chars]:
        cur = "[cur][ch]"
        get groups[cur] or "" into [gname]
        if [gname] is not empty:
            out = "[out] [c_dim]❯[c_reset] [c_accent][ch][c_reset] [c_dim]([gname])[c_reset]"
        else:
            out = "[out] [c_dim]❯[c_reset] [c_accent][ch][c_reset]"
    return [out]

task format_footer_hint(p: TEXT, notice: TEXT, labels: MAP<TEXT, TEXT>, last_file: TEXT) -> TEXT:
    esc: get_esc()
    c_reset: "[esc]\[0m"
    c_accent: "[esc]\[36m"
    c_dim: "[esc]\[2m"
    c_warn: "[esc]\[1;31m"
    c_ok: "[esc]\[1;32m"
    if [notice] is not empty:
        return " [c_warn][notice][c_reset]"
    if [p] is not empty:
        return ""
    last_seq: read_line_quiet([last_file])
    if [last_seq] is empty:
        return ""
    if not ([labels] has [last_seq]):
        return ""
    get labels[last_seq] or "" into [last_lbl]
    return " [c_ok]\[.\][c_reset] Ulangi terakhir: [c_accent][last_seq][c_reset] [c_dim]([last_lbl])[c_reset]"

task render_menu(p: TEXT, notice: TEXT, seqs: LIST<TEXT>, labels: MAP<TEXT, TEXT>, groups: MAP<TEXT, TEXT>, last_file: TEXT):
    esc: get_esc()
    c_reset: "[esc]\[0m"
    c_bold: "[esc]\[1m"
    c_dim: "[esc]\[2m"
    c_key: "[esc]\[1;33m"
    c_branch: "[esc]\[1;34m"

    p_chars: split [p] by ""
    plen: count of [p_chars]

    mut next_branches: map of TEXT
    mut next_leaves: map of TEXT

    each seq in [seqs]:
        if [p] is not empty and not ([seq] starts with [p]):
            skip
        s_chars: split [seq] by ""
        slen: count of [s_chars]
        if [slen] <= [plen]:
            skip
        ch: at [plen] in [s_chars] or ""
        if [ch] is empty:
            skip
        mut rem_len: 0
        calc [slen] - [plen] -> [rem_len]
        if [rem_len] is 1:
            get labels[seq] or "" into [lbl]
            set next_leaves[ch] = [lbl]
            skip
        branch_seq: "[p][ch]"
        get groups[branch_seq] or "" into [gname]
        if [gname] is not empty:
            set next_branches[ch] = "+[gname]"
        else:
            set next_branches[ch] = "+Submenu"

    alpha: "0123456789abcdefghijklmnopqrstuvwxyz"
    alpha_chars: split [alpha] by ""
    mut keys: [""]
    remove "" from [keys]
    each k in [alpha_chars]:
        if [next_branches] has [k] or [next_leaves] has [k]:
            add [k] to [keys]

    bc: format_breadcrumb([p], [groups])
    status_str: mini_status()

    mut lines: [""]
    remove "" from [lines]
    add "[esc]\[H[esc]\[2J [c_bold][bc][c_reset]   [c_dim][status_str][c_reset]" to [lines]
    add " [c_dim]────────────────────────────────────────────────────────────────────────[c_reset]" to [lines]

    mut idx: 0
    mut row_buf: ""
    each k in [keys]:
        mut cell: ""
        if [next_branches] has [k]:
            get next_branches[k] or "" into [btxt]
            fitted: fit_col([btxt], 31)
            cell = " [c_key]\[[k]\][c_reset] [c_branch][fitted][c_reset]"
        else:
            get next_leaves[k] or "" into [ltxt]
            fitted: fit_col([ltxt], 31)
            cell = " [c_key]\[[k]\][c_reset] [fitted]"
        calc [idx] + 1 -> [idx]
        mut rem2: 0
        calc [idx] % 2 -> [rem2]
        if [rem2] is 1:
            row_buf = [cell]
        else:
            add "[row_buf] [cell]" to [lines]
            row_buf = ""

    if [row_buf] is not empty:
        add [row_buf] to [lines]

    add " [c_dim]────────────────────────────────────────────────────────────────────────[c_reset]" to [lines]

    hint: format_footer_hint([p], [notice], [labels], [last_file])
    if [hint] is not empty:
        add [hint] to [lines]

    add " [c_dim]Ketuk tombol langsung  |  Backspace: Kembali  |  /: Cari  |  ?: Bantuan  |  Esc: Batal[c_reset]" to [lines]
    each fline in [lines]:
        show [fline]

task read_key() -> TEXT:
    ts: timestamp
    tmp_key: "/tmp/keychord-key-[ts].tmp"
    sh_read: "out=\"$1\"; b=$(dd bs=1 count=1 2>/dev/null | od -An -tu1); set -- $b; b=\"$1\"; if \[ -z \"$b\" \]; then printf EOF > \"$out\"; elif \[ \"$b\" = \"27\" \]; then stty min 0 time 1 2>/dev/null || true; dd bs=16 count=1 >/dev/null 2>&1 || true; stty min 1 time 0 2>/dev/null || true; printf ESC > \"$out\"; elif \[ \"$b\" = \"127\" \] || \[ \"$b\" = \"8\" \]; then printf BS > \"$out\"; else awk \"BEGIN{printf \\\"CH:%c\\\", $b}\" > \"$out\"; fi"
    run exec ["sh", "-c", [sh_read], "_", [tmp_key]] or skip
    if [tmp_key] does not exist:
        return "EOF"
    read lines from [tmp_key] into [klines] or:
        run exec ["rm", "-f", [tmp_key]] or skip
        return "EOF"
    run exec ["rm", "-f", [tmp_key]] or skip
    k0: at 0 in [klines] or ""
    if [k0] starts with "CH:":
        ch_val: replace "CH:" with "" in [k0]
        return [ch_val]
    if [k0] is not empty:
        return [k0]
    return "EOF"

task cleanup_tty(saved_stty: TEXT):
    esc: get_esc()
    if [saved_stty] is not empty:
        run exec ["stty", [saved_stty]] or skip
    show "[esc]\[?25h[esc]\[0m"

task spawn_detached_shell(cmd_str: TEXT, home: TEXT, with_toast: FLAG):
    if [cmd_str] is empty:
        return
    mut cur_path: "/usr/local/bin:/usr/bin:/bin"
    env "PATH" into [cur_path] or skip
    if [with_toast]:
        wrapped: "PATH=\"[home]/.local/bin:[cur_path]\"; export PATH; sleep 0.15; sh -c \"$1\"; rc=$?; if \[ \"$rc\" = \"126\" \] || \[ \"$rc\" = \"127\" \]; then notify-send -u critical -t 4000 \"Keychord Error ($rc)\" \"Gagal menjalankan: $1\"; fi"
        run exec ["setsid", "-f", "sh", "-c", [wrapped], "_", [cmd_str]] or skip
    else:
        wrapped: "PATH=\"[home]/.local/bin:[cur_path]\" exec sh -c \"$1\" </dev/null >/dev/null 2>&1"
        run exec ["setsid", "-f", "sh", "-c", [wrapped], "_", [cmd_str]] or skip

task run_chord_cmd(seq: TEXT, cmds: MAP<TEXT, TEXT>, last_file: TEXT, home: TEXT):
    get cmds[seq] or "" into [cmd]
    write "[seq]\n" to [last_file] or skip
    do spawn_detached_shell([cmd], [home], true)

mut home: ""
env "HOME" into [home] or skip
if [home] is empty:
    home = "/home/yusrTix"
mut xdg_cfg: ""
env "XDG_CONFIG_HOME" into [xdg_cfg] or skip
if [xdg_cfg] is empty:
    xdg_cfg = "[home]/.config"
chord_file: "[xdg_cfg]/labwc/keychords.tsv"
last_file: "/tmp/keychord.last"

if [chord_file] does not exist:
    run exec ["notify-send", "-u", "critical", "-t", "4000", "Keychord", "File [chord_file] tidak ditemukan."] or skip
    exit 1

mut chord_groups: map of TEXT
mut labels: map of TEXT
mut cmds: map of TEXT
mut seqs: [""]
remove "" from [seqs]

read lines from [chord_file] into [raw_lines] or stop "Gagal membaca keychords.tsv"
each line in [raw_lines]:
    if [line] is empty:
        skip
    cols: split [line] by "\t"
    col_count: count of [cols]
    if [col_count] is 0:
        skip
    c0: at 0 in [cols] or ""
    if [c0] is "#group" and [col_count] >= 3:
        gkey: at 1 in [cols] or ""
        gval: at 2 in [cols] or ""
        set chord_groups[gkey] = [gval]
        skip
    if [c0] starts with "#":
        skip
    if [col_count] >= 4:
        c2: at 2 in [cols] or ""
        c3: at 3 in [cols] or ""
        add [c0] to [seqs]
        set labels[c0] = [c2]
        set cmds[c0] = [c3]

mut saved_stty: ""
capture text from "stty -g 2>/dev/null" into [saved_stty] or skip
saved_stty = trim [saved_stty]
if [saved_stty] is not empty:
    run exec ["stty", "-echo", "-icanon", "-ixon", "-icrnl", "min", "1", "time", "0"] or skip
    esc_m: get_esc()
    show "[esc_m]\[?25l"

mut prefix: ""
mut notice: ""

repeat 500 times:
    do render_menu([prefix], [notice], [seqs], [labels], [chord_groups], [last_file])
    notice = ""

    key: read_key()
    if [key] is "EOF" or [key] is "ESC":
        do cleanup_tty([saved_stty])
        exit 0

    if [key] is "BS":
        if [prefix] is not empty:
            prefix = drop_last_char([prefix])
            skip
        do cleanup_tty([saved_stty])
        exit 0

    if [key] is "?" or [key] is "/":
        do cleanup_tty([saved_stty])
        do spawn_detached_shell("[home]/.local/bin/show-keys --chords", [home], false)
        exit 0

    if [key] is "." and [prefix] is empty:
        last_seq: read_line_quiet([last_file])
        if [last_seq] is not empty and [cmds] has [last_seq]:
            do cleanup_tty([saved_stty])
            do run_chord_cmd([last_seq], [cmds], [last_file], [home])
            exit 0

    low_key: to_lower_char([key])
    if not (is_alpha_num([low_key])):
        notice = "Tombol tidak valid. Gunakan huruf/angka sesuai daftar."
        skip

    candidate: "[prefix][low_key]"
    if [cmds] has [candidate]:
        do cleanup_tty([saved_stty])
        do run_chord_cmd([candidate], [cmds], [last_file], [home])
        exit 0

    if has_children([candidate], [seqs]):
        prefix = [candidate]
        skip

    notice = "Tidak ada aksi untuk \[[low_key]\] pada cabang ini."

do cleanup_tty([saved_stty])
