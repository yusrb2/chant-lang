task read_tmp_and_rm(tmp_path: TEXT) -> TEXT:
    mut out: ""
    if [tmp_path] exists:
        read lines from [tmp_path] into [lines] or skip
        out = join [lines] with "\n"
        run exec ["rm", "-f", [tmp_path]] or skip
    return [out]

task lower_char(ch: TEXT) -> TEXT:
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

task to_lower_ascii(s: TEXT) -> TEXT:
    chars: split [s] by ""
    mut out: ""
    each ch in [chars]:
        mapped: lower_char([ch])
        out = "[out][mapped]"
    return [out]

task is_digits(s: TEXT) -> FLAG:
    if [s] is empty:
        return false
    digits: "0123456789"
    chars: split [s] by ""
    each ch in [chars]:
        if not ([digits] contains [ch]):
            return false
    return true

task is_positive_num(s: TEXT) -> FLAG:
    if [s] is empty:
        return false
    allowed: "0123456789."
    chars: split [s] by ""
    mut dots: 0
    each ch in [chars]:
        if not ([allowed] contains [ch]):
            return false
        if [ch] is ".":
            calc [dots] + 1 -> [dots]
    if [dots] > 1:
        return false
    mut num: 0
    to number [s] -> [num] or:
        return false
    return [num] > 0

task is_valid_ident(s: TEXT) -> FLAG:
    if [s] is empty:
        return false
    first_ok: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_"
    rest_ok: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"
    chars: split [s] by ""
    c0: at 0 in [chars] or ""
    if not ([first_ok] contains [c0]):
        return false
    each ch in [chars]:
        if not ([rest_ok] contains [ch]):
            return false
    return true

task pad4_octal(raw: TEXT) -> TEXT:
    t: trim [raw]
    chars: split [t] by ""
    len: count of [chars]
    if [len] is 0:
        return "0000"
    if [len] is 1:
        return "000[t]"
    if [len] is 2:
        return "00[t]"
    if [len] is 3:
        return "0[t]"
    return [t]

task unwrap_cfg_val(raw_v: TEXT) -> TEXT:
    mut v: trim [raw_v]
    if [v] is empty:
        return ""
    chars: split [v] by ""
    len: count of [chars]
    c0: at 0 in [chars] or ""
    mut last_idx: 0
    calc [len] - 1 -> [last_idx]
    clast: at [last_idx] in [chars] or ""
    if [len] >= 2 and [c0] is "'" and [clast] is "'":
        extract "'{inner}'" from [v] into [m] or:
            return ""
        get m["inner"] or "" into [inner]
        return [inner]
    if [len] >= 2 and [c0] is "\"" and [clast] is "\"":
        extract "\"{inner}\"" from [v] into [m] or:
            return ""
        get m["inner"] or "" into [inner]
        return [inner]
    if [v] contains " #":
        parts: split [v] by " #"
        head: at 0 in [parts] or ""
        v = trim [head]
    if [v] contains "\t#":
        parts2: split [v] by "\t#"
        head2: at 0 in [parts2] or ""
        v = trim [head2]
    return [v]

task parse_cfg_line(trimmed: TEXT, lineno: NUMBER, cfg_file: TEXT) -> TEXT:
    if not ([trimmed] contains "="):
        return "WARN\tBaris config tidak valid di [cfg_file]:[lineno]."
    extract "{raw_k}={raw_v}" from [trimmed] into [kv] or:
        return "WARN\tBaris config tidak valid di [cfg_file]:[lineno]."
    get kv["raw_k"] or "" into [rk]
    get kv["raw_v"] or "" into [rv]
    k: trim [rk]
    if not (is_valid_ident([k])):
        return "WARN\tBaris config tidak valid di [cfg_file]:[lineno]."
    v: unwrap_cfg_val([rv])
    if [k] is "RDP_PASSWORD":
        return "WARN\tRDP_PASSWORD di [cfg_file] diabaikan demi keamanan; gunakan secret-tool / rbw / --prompt."
    return "OK\t[k]\t[v]"

task get_default_val(key: TEXT, cfg_values: MAP<TEXT, TEXT>, fallback: TEXT) -> TEXT:
    mut ev: ""
    env [key] into [ev] or skip
    if [ev] is not empty:
        return [ev]
    if [cfg_values] has [key]:
        get cfg_values[key] or "" into [cv]
        if [cv] is not empty:
            return [cv]
    return [fallback]

task find_bin(name: TEXT) -> TEXT:
    if [name] is empty:
        return ""
    ts: timestamp
    tmp_out: "/tmp/rdp-bin-[ts].tmp"
    run exec ["sh", "-c", "command -v -- \"$2\" > \"$1\" 2>/dev/null || true", "_", [tmp_out], [name]] or skip
    out: read_tmp_and_rm([tmp_out])
    t: trim [out]
    if [t] starts with "/":
        return [t]
    return ""

task has_bin(name: TEXT) -> FLAG:
    p: find_bin([name])
    return [p] is not empty

task wait_fuzzel_clear():
    run exec ["sh", "-c", "while pgrep -x fuzzel >/dev/null 2>&1; do sleep 0.02; done"] or skip

task fuzzel_pick(payload: TEXT, prompt: TEXT, width: NUMBER, lines: NUMBER, is_pass: FLAG) -> TEXT:
    ts: timestamp
    tmp_in: "/tmp/rdp-in-[ts].tmp"
    tmp_out: "/tmp/rdp-out-[ts].tmp"
    write "[payload]" to [tmp_in] or stop "Gagal menulis buffer fuzzel"
    if [is_pass]:
        run exec ["sh", "-c", "fuzzel --dmenu --password --prompt=\"$3\" --width=\"$4\" --lines=\"$5\" < \"$1\" > \"$2\" 2>/dev/null || true", "_", [tmp_in], [tmp_out], [prompt], "[width]", "[lines]"] or skip
    else:
        run exec ["sh", "-c", "fuzzel --dmenu --prompt=\"$3\" --width=\"$4\" --lines=\"$5\" < \"$1\" > \"$2\" 2>/dev/null || true", "_", [tmp_in], [tmp_out], [prompt], "[width]", "[lines]"] or skip
    run exec ["rm", "-f", [tmp_in]] or skip
    sel: read_tmp_and_rm([tmp_out])
    no_cr: replace "\r" with "" in [sel]
    no_nl: replace "\n" with "" in [no_cr]
    return [no_nl]

task host_only(raw: TEXT) -> TEXT:
    parts: split [raw] by ":"
    h: at 0 in [parts] or [raw]
    return [h]

task port_only(raw: TEXT, fallback_port: TEXT) -> TEXT:
    if not ([raw] contains ":"):
        return [fallback_port]
    parts: split [raw] by ":"
    p: at 1 in [parts] or [fallback_port]
    if is_digits([p]):
        return [p]
    return [fallback_port]

task prompt_password(t_user: TEXT, t_host: TEXT) -> TEXT:
    ts: timestamp
    tmp_tty: "/tmp/rdp-tty-[ts].tmp"
    run exec ["sh", "-c", "if \[ -t 0 \] && \[ -t 1 \]; then printf 'yes' > \"$1\"; fi", "_", [tmp_tty]] or skip
    is_tty: read_tmp_and_rm([tmp_tty])
    if [is_tty] is "yes":
        tmp_pw: "/tmp/rdp-tpw-[ts].tmp"
        sh_tty: "stty -echo 2>/dev/null || true; printf 'Password RDP (%s@%s): ' \"$2\" \"$3\" >&2; IFS= read -r pw || true; stty echo 2>/dev/null || true; printf '\\n' >&2; printf '%s' \"$pw\" > \"$1\""
        run exec ["sh", "-c", [sh_tty], "_", [tmp_pw], [t_user], [t_host]] or skip
        return read_tmp_and_rm([tmp_pw])
    if has_bin("fuzzel"):
        do wait_fuzzel_clear()
        return fuzzel_pick("", "Password ([t_user]@[t_host]) ❯ ", 54, 0, true)
    if has_bin("zenity"):
        tmp_z: "/tmp/rdp-zpw-[ts].tmp"
        run exec ["sh", "-c", "zenity --password --title=\"RDP Login - $2\" > \"$1\" 2>/dev/null || true", "_", [tmp_z], [t_host]] or skip
        z_pw: read_tmp_and_rm([tmp_z])
        return trim [z_pw]
    if has_bin("pinentry"):
        tmp_p: "/tmp/rdp-ppw-[ts].tmp"
        sh_pin: "printf 'SETTITLE RDP Login\\nSETPROMPT Password (%s):\\nGETPIN\\n' \"$2\" | pinentry 2>/dev/null | sed -n 's/^D //p' | head -n 1 > \"$1\""
        run exec ["sh", "-c", [sh_pin], "_", [tmp_p], [t_user]] or skip
        p_pw: read_tmp_and_rm([tmp_p])
        return trim [p_pw]
    return ""

task store_secret(host_raw: TEXT, user: TEXT, dom: TEXT, pw: TEXT, app_id: TEXT):
    if [pw] is empty:
        return
    if not (has_bin("secret-tool")):
        return
    h_only: host_only([host_raw])
    mut k_user: [user]
    if [dom] is not empty and [dom] is not ".":
        k_user = "[dom]\\[user]"
    ts: timestamp
    tmp_pw: "/tmp/rdp-pw-[ts].tmp"
    write [pw] to [tmp_pw] or:
        return
    run exec ["chmod", "0600", [tmp_pw]] or skip
    run exec ["sh", "-c", "secret-tool store --label=\"RDP ($2)\" service \"$3\" host \"$2\" user \"$4\" < \"$1\" >/dev/null 2>&1 || true", "_", [tmp_pw], [h_only], [app_id], [k_user]] or skip
    run exec ["rm", "-f", [tmp_pw]] or skip

task lookup_secret(h_only: TEXT, k_user: TEXT, app_id: TEXT) -> TEXT:
    ts: timestamp
    mut pw: ""
    if has_bin("secret-tool"):
        tmp_s: "/tmp/rdp-sec-[ts].tmp"
        run exec ["sh", "-c", "secret-tool lookup service \"$2\" host \"$3\" user \"$4\" > \"$1\" 2>/dev/null || true", "_", [tmp_s], [app_id], [h_only], [k_user]] or skip
        s_raw: read_tmp_and_rm([tmp_s])
        pw = trim [s_raw]
    if [pw] is empty and has_bin("rbw"):
        tmp_r1: "/tmp/rdp-rbw1-[ts].tmp"
        run exec ["sh", "-c", "rbw get \"rdp:$2\" > \"$1\" 2>/dev/null || true", "_", [tmp_r1], [h_only]] or skip
        r1_raw: read_tmp_and_rm([tmp_r1])
        pw = trim [r1_raw]
    if [pw] is empty and has_bin("rbw"):
        tmp_r2: "/tmp/rdp-rbw2-[ts].tmp"
        run exec ["sh", "-c", "rbw get \"$2\" > \"$1\" 2>/dev/null || true", "_", [tmp_r2], [h_only]] or skip
        r2_raw: read_tmp_and_rm([tmp_r2])
        pw = trim [r2_raw]
    return [pw]

task read_db_lines(rdp_db: TEXT) -> LIST<TEXT>:
    mut valid: [""]
    remove "" from [valid]
    if [rdp_db] does not exist:
        return [valid]
    read lines from [rdp_db] into [lines] or:
        return [valid]
    each line in [lines]:
        if [line] is empty:
            skip
        cols: split [line] by "\t"
        cnt: count of [cols]
        if [cnt] >= 3:
            add [line] to [valid]
    return [valid]

task write_db_lines(rdp_db: TEXT, rows: LIST<TEXT>):
    tmp_db: "[rdp_db].tmp"
    payload: join [rows] with "\n"
    if [payload] is empty:
        write "" to [tmp_db] or stop "Gagal menulis database RDP"
    else:
        write "[payload]\n" to [tmp_db] or stop "Gagal menulis database RDP"
    run exec ["mv", "-f", [tmp_db], [rdp_db]] or stop "Gagal memperbarui database RDP"

task handle_add_host(rdp_db: TEXT, app_id: TEXT):
    n_name: fuzzel_pick("", "Nama Profil ❯ ", 40, 0, false)
    if [n_name] is empty:
        return
    n_host: fuzzel_pick("", "Host\[:Port\] ❯ ", 40, 0, false)
    if [n_host] is empty:
        return
    n_user: fuzzel_pick("", "Username ❯ ", 40, 0, false)
    if [n_user] is empty:
        return
    mut n_dom: fuzzel_pick(".\n", "Domain (. = kosong) ❯ ", 40, 1, false)
    if [n_dom] is empty:
        n_dom = "."
    mut n_prof: fuzzel_pick("gfx\nlegacy\n", "Profil ❯ ", 30, 2, false)
    if [n_prof] is empty:
        n_prof = "gfx"
    append "[n_name]\t[n_user]\t[n_host]\t[n_dom]\t[n_prof]\n" to [rdp_db] or stop "Gagal menyimpan profil RDP"
    mut k_u: [n_user]
    if [n_dom] is not ".":
        k_u = "[n_dom]\\[n_user]"
    h_only: host_only([n_host])
    n_pw: prompt_password([k_u], [h_only])
    do store_secret([n_host], [n_user], [n_dom], [n_pw], [app_id])

task handle_edit_host(rdp_db: TEXT, app_id: TEXT):
    rows: read_db_lines([rdp_db])
    rcnt: count of [rows]
    if [rcnt] is 0:
        return
    mut elist: [""]
    remove "" from [elist]
    mut row_map: map of TEXT
    each r in [rows]:
        cols: split [r] by "\t"
        on: at 0 in [cols] or ""
        ou: at 1 in [cols] or ""
        oh: at 2 in [cols] or ""
        disp: "[on] ([ou]@[oh])"
        add [disp] to [elist]
        set row_map[disp] = [r]
    epayload: join [elist] with "\n"
    ec: fuzzel_pick("[epayload]\n", "Edit Profil ❯ ", 50, 8, false)
    if [ec] is empty:
        return
    get row_map[ec] or "" into [target_row]
    if [target_row] is empty:
        return
    tcols: split [target_row] by "\t"
    old_n: at 0 in [tcols] or ""
    old_u: at 1 in [tcols] or ""
    old_h: at 2 in [tcols] or ""
    mut old_d: at 3 in [tcols] or "."
    if [old_d] is empty:
        old_d = "."
    mut old_p: at 4 in [tcols] or "gfx"
    if [old_p] is empty:
        old_p = "gfx"
    u_n: fuzzel_pick("[old_n]\n", "Nama ❯ ", 40, 1, false)
    if [u_n] is empty:
        return
    u_h: fuzzel_pick("[old_h]\n", "Host\[:Port\] ❯ ", 40, 1, false)
    if [u_h] is empty:
        return
    u_u: fuzzel_pick("[old_u]\n", "User ❯ ", 40, 1, false)
    if [u_u] is empty:
        return
    mut u_d: fuzzel_pick("[old_d]\n", "Domain ❯ ", 40, 1, false)
    if [u_d] is empty:
        u_d = "."
    mut alt_p: "legacy"
    if [old_p] is "legacy":
        alt_p = "gfx"
    mut u_p: fuzzel_pick("[old_p]\n[alt_p]\n", "Profil ❯ ", 30, 2, false)
    if [u_p] is empty:
        u_p = "gfx"
    mut updated: [""]
    remove "" from [updated]
    each r in [rows]:
        cols: split [r] by "\t"
        rn: at 0 in [cols] or ""
        if [rn] is [old_n]:
            add "[u_n]\t[u_u]\t[u_h]\t[u_d]\t[u_p]" to [updated]
        else:
            add [r] to [updated]
    do write_db_lines([rdp_db], [updated])
    mut k_u: [u_u]
    if [u_d] is not ".":
        k_u = "[u_d]\\[u_u]"
    h_only: host_only([u_h])
    u_pw: prompt_password([k_u], [h_only])
    do store_secret([u_h], [u_u], [u_d], [u_pw], [app_id])

task handle_delete_host(rdp_db: TEXT):
    rows: read_db_lines([rdp_db])
    rcnt: count of [rows]
    if [rcnt] is 0:
        return
    mut dlist: [""]
    remove "" from [dlist]
    mut name_map: map of TEXT
    each r in [rows]:
        cols: split [r] by "\t"
        dn: at 0 in [cols] or ""
        du: at 1 in [cols] or ""
        dh: at 2 in [cols] or ""
        disp: "[dn] ([du]@[dh])"
        add [disp] to [dlist]
        set name_map[disp] = [dn]
    dpayload: join [dlist] with "\n"
    dc: fuzzel_pick("[dpayload]\n", "Hapus Profil ❯ ", 50, 8, false)
    if [dc] is empty:
        return
    get name_map[dc] or "" into [del_name]
    if [del_name] is empty:
        return
    mut kept: [""]
    remove "" from [kept]
    each r in [rows]:
        cols: split [r] by "\t"
        rn: at 0 in [cols] or ""
        if [rn] is not [del_name]:
            add [r] to [kept]
    do write_db_lines([rdp_db], [kept])

task handle_quick_connect() -> TEXT:
    qh: fuzzel_pick("", "Host\[:Port\] ❯ ", 38, 0, false)
    if [qh] is empty:
        return ""
    qu: fuzzel_pick("", "Username ❯ ", 38, 0, false)
    if [qu] is empty:
        return ""
    qd: fuzzel_pick(".\n", "Domain (. = kosong) ❯ ", 38, 1, false)
    return "Quick\t[qu]\t[qh]\t[qd]\tgfx"

task format_rdp_menu_label(r: TEXT) -> TEXT:
    cols: split [r] by "\t"
    n: at 0 in [cols] or ""
    u: at 1 in [cols] or ""
    h: at 2 in [cols] or ""
    d: at 3 in [cols] or ""
    p: at 4 in [cols] or "gfx"
    mut dom_p: ""
    if [d] is not empty and [d] is not ".":
        dom_p = "[d]\\"
    mut prof_p: [p]
    if [prof_p] is empty:
        prof_p = "gfx"
    return "\[Connect\] [n] ([dom_p][u]@[h]) \[[prof_p]\]"

task pick_host_step(rdp_db: TEXT, app_id: TEXT) -> TEXT:
    rows: read_db_lines([rdp_db])
    mut menu: [""]
    remove "" from [menu]
    mut rec_map: map of TEXT
    each r in [rows]:
        label: format_rdp_menu_label([r])
        add [label] to [menu]
        set rec_map[label] = [r]
    add "+ Tambah Koneksi Baru" to [menu]
    add "~ Edit Koneksi" to [menu]
    add "- Hapus Koneksi" to [menu]
    add "> Quick Connect" to [menu]
    total: count of [menu]
    mut vis_lines: [total]
    if [vis_lines] > 12:
        vis_lines = 12
    payload: join [menu] with "\n"
    choice: fuzzel_pick("[payload]\n", "RDP Wayland ❯ ", 58, [vis_lines], false)
    if [choice] is empty:
        return "EXIT"
    if [choice] is "+ Tambah Koneksi Baru":
        do handle_add_host([rdp_db], [app_id])
        return "RETRY"
    if [choice] is "~ Edit Koneksi":
        do handle_edit_host([rdp_db], [app_id])
        return "RETRY"
    if [choice] is "- Hapus Koneksi":
        do handle_delete_host([rdp_db])
        return "RETRY"
    if [choice] is "> Quick Connect":
        qrec: handle_quick_connect()
        if [qrec] is empty:
            return "RETRY"
        return [qrec]
    if [rec_map] has [choice]:
        get rec_map[choice] or "" into [hit]
        return [hit]
    return "RETRY"

task pick_host_record(rdp_db: TEXT, app_id: TEXT) -> TEXT:
    do wait_fuzzel_clear()
    repeat 100 times:
        step_res: pick_host_step([rdp_db], [app_id])
        if [step_res] is "EXIT":
            exit 0
        if [step_res] is not "RETRY":
            return [step_res]
    exit 0

task resolve_client(pref: TEXT) -> TEXT:
    mut cands: [""]
    remove "" from [cands]
    if [pref] is "sdl":
        add "sdl-freerdp3" to [cands]
        add "sdl-freerdp" to [cands]
    if [pref] is "x11":
        add "xfreerdp3" to [cands]
        add "xfreerdp" to [cands]
    if [pref] is "wl":
        add "wlfreerdp3" to [cands]
    cnt: count of [cands]
    if [cnt] is 0:
        add "sdl-freerdp3" to [cands]
        add "sdl-freerdp" to [cands]
        add "xfreerdp3" to [cands]
        add "xfreerdp" to [cands]
        add "wlfreerdp3" to [cands]
    each cand in [cands]:
        path: find_bin([cand])
        if [path] is not empty:
            return "[cand]\t[path]"
    return "\t"

task get_client_version(bin_path: TEXT) -> TEXT:
    if [bin_path] is empty:
        return "unknown"
    ts: timestamp
    tmp_ver: "/tmp/rdp-ver-[ts].tmp"
    run exec ["sh", "-c", "\"$2\" --version > \"$1\" 2>/dev/null || true", "_", [tmp_ver], [bin_path]] or skip
    out: read_tmp_and_rm([tmp_ver])
    lines: split [out] by "\n"
    each line in [lines]:
        t: trim [line]
        low: to_lower_ascii([t])
        if [low] contains "freerdp version":
            return [t]
    return "unknown"

task check_tcp_reachable(host: TEXT, port: TEXT, timeout_sec: TEXT) -> TEXT:
    py_tcp: "import socket,sys,time; t0=time.monotonic(); ok=0; err=''\ntry:\n s=socket.create_connection((sys.argv\[1\],int(sys.argv\[2\])),timeout=float(sys.argv\[3\])); s.close(); ok=1\nexcept Exception as e:\n err=str(e).strip() or 'connection timed out or refused'\nms=int((time.monotonic()-t0)*1000+0.5)\nprint(f'{ok}\\t{ms}\\t{err}')"
    ts: timestamp
    tmp_tcp: "/tmp/rdp-tcp-[ts].tmp"
    run exec ["sh", "-c", "python3 -c \"$2\" \"$3\" \"$4\" \"$5\" > \"$1\" 2>/dev/null || true", "_", [tmp_tcp], [py_tcp], [host], [port], [timeout_sec]] or skip
    res: read_tmp_and_rm([tmp_tcp])
    t: trim [res]
    if [t] is empty:
        return "0\t0\tconnection timed out or refused"
    return [t]

task build_freerdp_args(client_name: TEXT, pass_val: TEXT, rdp_host: TEXT, rdp_port: TEXT, rdp_user: TEXT, rdp_domain: TEXT, rdp_profile: TEXT, app_id: TEXT, home: TEXT, enable_audio: FLAG, use_kerberos: FLAG, fullscreen: FLAG, force_smart_size: FLAG, win_w: TEXT, win_h: TEXT, enable_usb: FLAG, enable_smartcard: FLAG) -> LIST<TEXT>:
    mut out: [""]
    remove "" from [out]
    add "/v:[rdp_host]:[rdp_port]" to [out]
    add "/u:[rdp_user]" to [out]
    add "/p:[pass_val]" to [out]
    add "/t:RDP ([rdp_host]:[rdp_port])" to [out]
    add "/wm-class:[app_id]" to [out]
    add "/cert:tofu" to [out]
    add "/timeout:8000" to [out]
    add "+grab-keyboard" to [out]
    add "/kbd:layout:0x00000409" to [out]
    add "/gdi:hw" to [out]
    add "+async-channels" to [out]
    add "+async-update" to [out]
    add "/cache:bitmap:on,offscreen:on" to [out]
    add "/compression-level:2" to [out]
    add "/bpp:32" to [out]
    add "+fonts" to [out]
    add "+dynamic-resolution" to [out]
    add "+clipboard" to [out]
    add "/drive:LinuxDownloads,[home]/Downloads" to [out]
    add "/drive:LinuxDocs,[home]/Documents" to [out]
    add "+printer" to [out]
    add "+auto-reconnect" to [out]
    add "/auto-reconnect-max-retries:5" to [out]
    add "-menu-anims" to [out]
    add "-window-drag" to [out]
    if [enable_audio]:
        add "/sound:sys:pulse" to [out]
        add "/microphone:sys:pulse" to [out]
    if not [use_kerberos]:
        add "/auth-pkg-list:!kerberos" to [out]
    if [client_name] starts with "sdl-freerdp":
        add "-sdl-connection-dialog" to [out]
    if [rdp_domain] is not empty:
        add "/d:[rdp_domain]" to [out]
    if [rdp_profile] is "legacy":
        add "/gfx:progressive:on,RFX:on" to [out]
        add "/network:auto" to [out]
        add "-wallpaper" to [out]
        add "-themes" to [out]
    else:
        add "/gfx:AVC444:on,RFX:on" to [out]
        add "/network:lan" to [out]
        add "+wallpaper" to [out]
    if [fullscreen]:
        add "/f" to [out]
        if [force_smart_size]:
            add "+smart-sizing" to [out]
    else:
        add "/w:[win_w]" to [out]
        add "/h:[win_h]" to [out]
        add "+smart-sizing" to [out]
    if [enable_usb]:
        add "/usb:auto" to [out]
    if [enable_smartcard]:
        add "/smartcard" to [out]
    return [out]

task show_usage():
    mut u: [""]
    remove "" from [u]
    add "Usage: rdp-winpro \[OPTIONS\]" to [u]
    add "  --pick              Pilih host RDP dari Fuzzel (CRUD + Keyring)" to [u]
    add "  --host NAME|HOST    Pilih profil di tui-rdp-hosts.tsv atau host\[:port\] langsung" to [u]
    add "  --port PORT         Override port TCP RDP (default: 3389)" to [u]
    add "  --user USER         Override username RDP" to [u]
    add "  --domain DOM        Override domain (. atau \"\" untuk kosong)" to [u]
    add "  --gfx               Paksa profil LAN tajam (AVC444 + RFX + /network:lan)" to [u]
    add "  --legacy            Paksa profil WAN gesit (Progressive RFX, tanpa wallpaper/animasi)" to [u]
    add "  --sdl               Gunakan sdl-freerdp3 / sdl-freerdp (SDL3/SDL2 Wayland)" to [u]
    add "  --wl                Gunakan wlfreerdp3 (deprecated di FreeRDP 3.33+)" to [u]
    add "  --x11               Gunakan xfreerdp3 / xfreerdp (XWayland)" to [u]
    add "  -f, --fullscreen    Mode layar penuh (default)" to [u]
    add "  --windowed          Mode jendela (default 1600x900 + smart-sizing)" to [u]
    add "  --res, --geometry WxH  Resolusi jendela kustom (otomatis windowed kecuali -f)" to [u]
    add "  --smart-sizing      Aktifkan +smart-sizing" to [u]
    add "  --no-audio          Nonaktifkan redirect audio & mikrofon" to [u]
    add "  --usb               Aktifkan /usb:auto" to [u]
    add "  --smartcard         Aktifkan /smartcard" to [u]
    add "  --kerberos          Aktifkan autentikasi Kerberos" to [u]
    add "  --prompt            Paksa prompt password baru" to [u]
    add "  --set-password      Simpan/perbarui password ke secret-tool" to [u]
    add "  --no-check          Lewati pre-flight TCP reachability check" to [u]
    add "  --timeout SEC       Timeout pre-flight TCP dalam detik (default: 2)" to [u]
    add "  --dry-run           Tampilkan diagnosa & command tersanitasi tanpa koneksi (exit 0)" to [u]
    add "  --check             Sama seperti --dry-run, namun exit 1 jika host tidak terjangkau" to [u]
    add "  -h, --help          Tampilkan bantuan" to [u]
    add "" to [u]
    add "Config opsional: ~/.config/rdp-winpro/config (chmod 600, KEY=VALUE tanpa RDP_PASSWORD)" to [u]
    out: join [u] with "\n"
    show [out]

task collect_cli_args() -> LIST<TEXT>:
    mut out: [""]
    remove "" from [out]
    mut a1: ""
    arg 1 into [a1] or skip
    if [a1] is not empty:
        add [a1] to [out]
    mut a2: ""
    arg 2 into [a2] or skip
    if [a2] is not empty:
        add [a2] to [out]
    mut a3: ""
    arg 3 into [a3] or skip
    if [a3] is not empty:
        add [a3] to [out]
    mut a4: ""
    arg 4 into [a4] or skip
    if [a4] is not empty:
        add [a4] to [out]
    mut a5: ""
    arg 5 into [a5] or skip
    if [a5] is not empty:
        add [a5] to [out]
    mut a6: ""
    arg 6 into [a6] or skip
    if [a6] is not empty:
        add [a6] to [out]
    mut a7: ""
    arg 7 into [a7] or skip
    if [a7] is not empty:
        add [a7] to [out]
    mut a8: ""
    arg 8 into [a8] or skip
    if [a8] is not empty:
        add [a8] to [out]
    mut a9: ""
    arg 9 into [a9] or skip
    if [a9] is not empty:
        add [a9] to [out]
    mut a10: ""
    arg 10 into [a10] or skip
    if [a10] is not empty:
        add [a10] to [out]
    mut a11: ""
    arg 11 into [a11] or skip
    if [a11] is not empty:
        add [a11] to [out]
    mut a12: ""
    arg 12 into [a12] or skip
    if [a12] is not empty:
        add [a12] to [out]
    mut a13: ""
    arg 13 into [a13] or skip
    if [a13] is not empty:
        add [a13] to [out]
    mut a14: ""
    arg 14 into [a14] or skip
    if [a14] is not empty:
        add [a14] to [out]
    mut a15: ""
    arg 15 into [a15] or skip
    if [a15] is not empty:
        add [a15] to [out]
    mut a16: ""
    arg 16 into [a16] or skip
    if [a16] is not empty:
        add [a16] to [out]
    return [out]

task err_exit(msg: TEXT, code: NUMBER):
    run exec ["sh", "-c", "printf '%s\\n' \"$1\" >&2", "_", [msg]] or skip
    exit [code]

mut home: ""
env "HOME" into [home] or skip
if [home] is empty:
    home = "/home/yusrTix"
mut xdg_cfg: ""
env "XDG_CONFIG_HOME" into [xdg_cfg] or skip
if [xdg_cfg] is empty:
    xdg_cfg = "[home]/.config"
rdp_db: "[xdg_cfg]/tui-rdp-hosts.tsv"
cfg_dir: "[xdg_cfg]/rdp-winpro"
cfg_file: "[cfg_dir]/config"
app_id: "rdp-winpro"

mut cfg_values: map of TEXT
mut cfg_warnings: [""]
remove "" from [cfg_warnings]
mut cfg_status: "not configured (optional)"

if [cfg_file] exists:
    ts_cfg: timestamp
    tmp_stat: "/tmp/rdp-stat-[ts_cfg].tmp"
    run exec ["sh", "-c", "stat -c '%a' \"$2\" > \"$1\" 2>/dev/null || true", "_", [tmp_stat], [cfg_file]] or skip
    raw_perm: read_tmp_and_rm([tmp_stat])
    perm_str: pad4_octal([raw_perm])
    pchars: split [perm_str] by ""
    g_perm: at 2 in [pchars] or "0"
    o_perm: at 3 in [pchars] or "0"
    if [g_perm] is not "0" or [o_perm] is not "0":
        add "Permission [cfg_file] terlalu terbuka ([perm_str]); disarankan: chmod 600 [cfg_file]" to [cfg_warnings]
    cfg_status = "[cfg_file] (mode [perm_str])"
    read lines from [cfg_file] into [cfg_lines] or:
        cfg_status = "unreadable ([cfg_file])"
        add "Config [cfg_file] tidak dapat dibaca." to [cfg_warnings]
    mut lineno: 0
    each cline in [cfg_lines]:
        calc [lineno] + 1 -> [lineno]
        tline: trim [cline]
        if [tline] is empty or [tline] starts with "#":
            skip
        parsed: parse_cfg_line([tline], [lineno], [cfg_file])
        pcols: split [parsed] by "\t"
        tag: at 0 in [pcols] or ""
        if [tag] is "WARN":
            wmsg: at 1 in [pcols] or ""
            add [wmsg] to [cfg_warnings]
        if [tag] is "OK":
            ck: at 1 in [pcols] or ""
            cv: at 2 in [pcols] or ""
            set cfg_values[ck] = [cv]

mut backend: get_default_val("RDP_BACKEND", [cfg_values], "auto")
fullscreen_def: to_lower_ascii(get_default_val("RDP_FULLSCREEN", [cfg_values], "1"))
mut fullscreen: true
if [fullscreen_def] is "0" or [fullscreen_def] is "false" or [fullscreen_def] is "no" or [fullscreen_def] is "windowed":
    fullscreen = false

res_def: get_default_val("RDP_RES", [cfg_values], "1600x900")
mut win_w: "1600"
mut win_h: "900"
if [res_def] contains "x":
    rparts: split [res_def] by "x"
    rw: at 0 in [rparts] or ""
    rh: at 1 in [rparts] or ""
    if is_digits([rw]) and is_digits([rh]):
        win_w = [rw]
        win_h = [rh]

mut tcp_timeout: get_default_val("RDP_TIMEOUT", [cfg_values], "2")
if not (is_positive_num([tcp_timeout])):
    tcp_timeout = "2"

audio_def: to_lower_ascii(get_default_val("RDP_AUDIO", [cfg_values], "1"))
mut enable_audio: true
if [audio_def] is "0" or [audio_def] is "false" or [audio_def] is "no" or [audio_def] is "off":
    enable_audio = false

ss_def: to_lower_ascii(get_default_val("RDP_SMART_SIZING", [cfg_values], "0"))
mut force_smart_size: false
if [ss_def] is "1" or [ss_def] is "true" or [ss_def] is "yes" or [ss_def] is "on":
    force_smart_size = true

mut enable_usb: false
mut enable_smartcard: false
mut use_kerberos: false
mut prompt_pass: false
mut set_pass: false
mut pick_mode: false
mut dry_run: false
mut check_only: false
mut skip_net_check: false
mut profile_override: ""
mut target_name: ""
mut cli_host: ""
mut has_cli_host: false
mut cli_port: ""
mut cli_user: ""
mut cli_domain: ""
mut has_cli_domain: false
mut cli_fs_state: ""

mut rdp_host: get_default_val("RDP_HOST", [cfg_values], "192.168.40.251")
mut rdp_port: get_default_val("RDP_PORT", [cfg_values], "3389")
mut rdp_domain: get_default_val("RDP_DOMAIN", [cfg_values], "MJSAD")
mut rdp_user: get_default_val("RDP_USER", [cfg_values], "admit")
mut rdp_profile: get_default_val("RDP_PROFILE", [cfg_values], "gfx")

run exec ["mkdir", "-p", [xdg_cfg], "[home]/Downloads", "[home]/Documents"] or skip
if [rdp_db] does not exist:
    write "" to [rdp_db] or skip

cli_args: collect_cli_args()
argc: count of [cli_args]
mut ai: 0
repeat 64 times:
    if [ai] >= [argc]:
        stop
    opt: at [ai] in [cli_args] or ""
    calc [ai] + 1 -> [ai]
    if [opt] is "-h" or [opt] is "--help":
        do show_usage()
        exit 0
    if [opt] is "--pick":
        pick_mode = true
        skip
    if [opt] is "--gfx":
        profile_override = "gfx"
        skip
    if [opt] is "--legacy":
        profile_override = "legacy"
        skip
    if [opt] is "--wl":
        backend = "wl"
        skip
    if [opt] is "--sdl":
        backend = "sdl"
        skip
    if [opt] is "--x11":
        backend = "x11"
        skip
    if [opt] is "--windowed":
        cli_fs_state = "0"
        skip
    if [opt] is "-f" or [opt] is "--fullscreen":
        cli_fs_state = "1"
        skip
    if [opt] is "--smart-sizing":
        force_smart_size = true
        skip
    if [opt] is "--no-audio":
        enable_audio = false
        skip
    if [opt] is "--usb":
        enable_usb = true
        skip
    if [opt] is "--smartcard":
        enable_smartcard = true
        skip
    if [opt] is "--kerberos":
        use_kerberos = true
        skip
    if [opt] is "--prompt":
        prompt_pass = true
        skip
    if [opt] is "--set-password":
        set_pass = true
        prompt_pass = true
        skip
    if [opt] is "--no-check":
        skip_net_check = true
        skip
    if [opt] is "--dry-run":
        dry_run = true
        skip
    if [opt] is "--check":
        dry_run = true
        check_only = true
        skip
    if [opt] is "--host":
        if [ai] >= [argc]:
            do err_exit("Error: Opsi --host membutuhkan argumen. Jalankan rdp-winpro --help.", 2)
        target_name = at [ai] in [cli_args] or ""
        cli_host = [target_name]
        has_cli_host = true
        calc [ai] + 1 -> [ai]
        skip
    if [opt] is "--port":
        if [ai] >= [argc]:
            do err_exit("Error: Opsi --port membutuhkan argumen. Jalankan rdp-winpro --help.", 2)
        pval: at [ai] in [cli_args] or ""
        calc [ai] + 1 -> [ai]
        if not (is_digits([pval])):
            do err_exit("Error: Port tidak valid '[pval]' (harus 1-65535). Lihat --help.", 2)
        mut pnum: 0
        to number [pval] -> [pnum] or:
            do err_exit("Error: Port tidak valid '[pval]' (harus 1-65535). Lihat --help.", 2)
        if [pnum] < 1 or [pnum] > 65535:
            do err_exit("Error: Port tidak valid '[pval]' (harus 1-65535). Lihat --help.", 2)
        cli_port = [pval]
        skip
    if [opt] is "--user":
        if [ai] >= [argc]:
            do err_exit("Error: Opsi --user membutuhkan argumen. Jalankan rdp-winpro --help.", 2)
        cli_user = at [ai] in [cli_args] or ""
        calc [ai] + 1 -> [ai]
        skip
    if [opt] is "--domain":
        if [ai] >= [argc]:
            do err_exit("Error: Opsi --domain membutuhkan argumen. Jalankan rdp-winpro --help.", 2)
        cli_domain = at [ai] in [cli_args] or ""
        has_cli_domain = true
        calc [ai] + 1 -> [ai]
        skip
    if [opt] is "--res" or [opt] is "--geometry":
        if [ai] >= [argc]:
            do err_exit("Error: Opsi [opt] membutuhkan argumen. Jalankan rdp-winpro --help.", 2)
        rval: at [ai] in [cli_args] or ""
        calc [ai] + 1 -> [ai]
        if not ([rval] contains "x"):
            do err_exit("Error: Format resolusi tidak valid '[rval]' (contoh: 1600x900). Lihat --help.", 2)
        gparts: split [rval] by "x"
        gw_s: at 0 in [gparts] or ""
        gh_s: at 1 in [gparts] or ""
        if not (is_digits([gw_s])) or not (is_digits([gh_s])):
            do err_exit("Error: Format resolusi tidak valid '[rval]' (contoh: 1600x900). Lihat --help.", 2)
        mut gw_n: 0
        mut gh_n: 0
        to number [gw_s] -> [gw_n] or:
            do err_exit("Error: Format resolusi tidak valid '[rval]' (contoh: 1600x900). Lihat --help.", 2)
        to number [gh_s] -> [gh_n] or:
            do err_exit("Error: Format resolusi tidak valid '[rval]' (contoh: 1600x900). Lihat --help.", 2)
        if [gw_n] < 320 or [gh_n] < 240:
            do err_exit("Error: Format resolusi tidak valid '[rval]' (contoh: 1600x900). Lihat --help.", 2)
        win_w = [gw_s]
        win_h = [gh_s]
        if [cli_fs_state] is not "1":
            cli_fs_state = "0"
        skip
    if [opt] is "--timeout":
        if [ai] >= [argc]:
            do err_exit("Error: Opsi --timeout membutuhkan argumen. Jalankan rdp-winpro --help.", 2)
        tval: at [ai] in [cli_args] or ""
        calc [ai] + 1 -> [ai]
        if not (is_positive_num([tval])):
            do err_exit("Error: Timeout tidak valid '[tval]'. Lihat --help.", 2)
        tcp_timeout = [tval]
        skip
    do err_exit("Error: Opsi tidak dikenal '[opt]'. Jalankan rdp-winpro --help.", 2)

if [cli_fs_state] is "1":
    fullscreen = true
if [cli_fs_state] is "0":
    fullscreen = false

if [pick_mode]:
    picked_rec: pick_host_record([rdp_db], [app_id])
    pcols: split [picked_rec] by "\t"
    pu: at 1 in [pcols] or ""
    ph: at 2 in [pcols] or ""
    pd: at 3 in [pcols] or ""
    pp: at 4 in [pcols] or "gfx"
    if [pu] is not empty:
        rdp_user = [pu]
    if [ph] is not empty:
        rdp_host = host_only([ph])
        rdp_port = port_only([ph], [rdp_port])
    rdp_domain = [pd]
    if [pp] is not empty:
        rdp_profile = [pp]

if not [pick_mode] and [has_cli_host] and [target_name] is not empty:
    mut matched_rec: ""
    db_rows: read_db_lines([rdp_db])
    each r in [db_rows]:
        cols: split [r] by "\t"
        rn: at 0 in [cols] or ""
        rh: at 2 in [cols] or ""
        if [rn] is [target_name] or [rh] is [target_name]:
            matched_rec = [r]
            stop
    if [matched_rec] is not empty:
        mcols: split [matched_rec] by "\t"
        mu: at 1 in [mcols] or ""
        mh: at 2 in [mcols] or ""
        md: at 3 in [mcols] or ""
        mp: at 4 in [mcols] or "gfx"
        if [mu] is not empty:
            rdp_user = [mu]
        if [mh] is not empty:
            rdp_host = host_only([mh])
            rdp_port = port_only([mh], [rdp_port])
        rdp_domain = [md]
        if [mp] is not empty:
            rdp_profile = [mp]
    else:
        rdp_host = host_only([target_name])
        rdp_port = port_only([target_name], "3389")

if [cli_port] is not empty:
    rdp_port = [cli_port]
if [cli_user] is not empty:
    rdp_user = [cli_user]
if [has_cli_domain]:
    rdp_domain = [cli_domain]
if [profile_override] is not empty:
    rdp_profile = [profile_override]
if [rdp_domain] is ".":
    rdp_domain = ""

mut libva_drv: ""
env "LIBVA_DRIVER_NAME" into [libva_drv] or skip
if [libva_drv] is empty:
    libva_drv = "iHD"

resolved: resolve_client([backend])
rparts_cli: split [resolved] by "\t"
client: at 0 in [rparts_cli] or ""
client_path: at 1 in [rparts_cli] or ""

mut env_sdl_drv: "(unset)"
env "SDL_VIDEODRIVER" into [env_sdl_drv] or skip
mut env_sdl_id: "(unset)"
env "SDL_APP_ID" into [env_sdl_id] or skip
if [client] starts with "sdl-freerdp":
    if [env_sdl_drv] is "(unset)" or [env_sdl_drv] is empty:
        env_sdl_drv = "wayland"
    env_sdl_id = [app_id]

each w in [cfg_warnings]:
    run exec ["sh", "-c", "printf 'Warning: %s\\n' \"$1\" >&2", "_", [w]] or skip

if [backend] is "wl" and [client] is not empty:
    run exec ["sh", "-c", "printf 'Notice: wlfreerdp3 sudah deprecated di FreeRDP 3.33+; gunakan --sdl atau default.\\n' >&2"] or skip

if [dry_run]:
    ver: get_client_version([client_path])
    mut reach_str: "SKIPPED (--no-check)"
    mut reach_ok: true
    if not [skip_net_check]:
        tcp_res: check_tcp_reachable([rdp_host], [rdp_port], [tcp_timeout])
        tparts: split [tcp_res] by "\t"
        tok: at 0 in [tparts] or "0"
        tms: at 1 in [tparts] or "0"
        terr: at 2 in [tparts] or "connection timed out or refused"
        if [tok] is "1":
            reach_ok = true
            reach_str = "REACHABLE ([tms] ms)"
        else:
            reach_ok = false
            reach_str = "UNREACHABLE ([tms] ms: [terr])"
    mut disp_str: "windowed ([win_w]x[win_h] +smart-sizing)"
    if [fullscreen]:
        disp_str = "fullscreen (/f)"
    mut dom_str: "(none)"
    if [rdp_domain] is not empty:
        dom_str = [rdp_domain]
    mut env_wayland: "(unset)"
    env "WAYLAND_DISPLAY" into [env_wayland] or skip
    mut audio_str: "off"
    if [enable_audio]:
        audio_str = "pulse"
    mut kerb_str: "off"
    if [use_kerberos]:
        kerb_str = "on"
    mut cli_disp: "NOT FOUND"
    if [client] is not empty:
        cli_disp = "[client] ([client_path])"
    mut diag: [""]
    remove "" from [diag]
    add "=== rdp-winpro Diagnostics ===" to [diag]
    add "Client      : [cli_disp]" to [diag]
    add "Version     : [ver]" to [diag]
    add "Backend Pref: [backend]" to [diag]
    add "Wayland Env : WAYLAND_DISPLAY=[env_wayland] | SDL_VIDEODRIVER=[env_sdl_drv] | SDL_APP_ID=[env_sdl_id] | LIBVA_DRIVER_NAME=[libva_drv]" to [diag]
    add "XDG Config  : [cfg_status]" to [diag]
    add "Hosts DB    : [rdp_db]" to [diag]
    add "Target      : [rdp_user]@[rdp_host]:[rdp_port] (domain: [dom_str])" to [diag]
    add "Session Opt : profile=[rdp_profile] | display=[disp_str] | audio=[audio_str] | kerberos=[kerb_str]" to [diag]
    add "Pre-Flight  : TCP [rdp_host]:[rdp_port] (timeout [tcp_timeout]s) -> [reach_str]" to [diag]
    if [client] is not empty:
        preview_args: build_freerdp_args([client], "********", [rdp_host], [rdp_port], [rdp_user], [rdp_domain], [rdp_profile], [app_id], [home], [enable_audio], [use_kerberos], [fullscreen], [force_smart_size], [win_w], [win_h], [enable_usb], [enable_smartcard])
        add "" to [diag]
        add "Sanitized Command:" to [diag]
        add "  [client_path] /args-from:stdin" to [diag]
        add "" to [diag]
        add "Sanitized /args-from:stdin payload:" to [diag]
        each pa in [preview_args]:
            add "  [pa]" to [diag]
    each dline in [diag]:
        show [dline]
    if [client] is empty:
        exit 1
    if [check_only] and not [reach_ok]:
        exit 1
    exit 0

if [client] is empty:
    err_msg: "FreeRDP client tidak ditemukan untuk backend '[backend]'."
    if has_bin("notify-send"):
        run exec ["notify-send", "-u", "critical", "RDP Error", [err_msg]] or skip
    do err_exit("Error: [err_msg]", 1)

if not [skip_net_check]:
    tcp_res: check_tcp_reachable([rdp_host], [rdp_port], [tcp_timeout])
    tparts: split [tcp_res] by "\t"
    tok: at 0 in [tparts] or "0"
    tms: at 1 in [tparts] or "0"
    terr: at 2 in [tparts] or "connection timed out or refused"
    if [tok] is not "1":
        net_msg: "Host [rdp_host]:[rdp_port] tidak terjangkau ([tms] ms: [terr])."
        if has_bin("notify-send"):
            run exec ["notify-send", "-u", "critical", "-t", "5000", "RDP ([rdp_host]:[rdp_port])", [net_msg]] or skip
        do err_exit("Error: [net_msg]", 1)

mut keyring_user: [rdp_user]
if [rdp_domain] is not empty:
    keyring_user = "[rdp_domain]\\[rdp_user]"

mut rdp_pass: ""
if not [prompt_pass]:
    rdp_pass = lookup_secret([rdp_host], [keyring_user], [app_id])

if [rdp_pass] is empty:
    rdp_pass = prompt_password([keyring_user], [rdp_host])
    if [rdp_pass] is empty:
        exit 1
    if [set_pass] or [pick_mode]:
        mut store_dom: [rdp_domain]
        if [store_dom] is empty:
            store_dom = "."
        do store_secret([rdp_host], [rdp_user], [store_dom], [rdp_pass], [app_id])

final_args: build_freerdp_args([client], [rdp_pass], [rdp_host], [rdp_port], [rdp_user], [rdp_domain], [rdp_profile], [app_id], [home], [enable_audio], [use_kerberos], [fullscreen], [force_smart_size], [win_w], [win_h], [enable_usb], [enable_smartcard])

ts_run: timestamp
args_tmp: "/tmp/rdp-args-[ts_run].tmp"
rc_tmp: "/tmp/rdp-rc-[ts_run].tmp"
write "" to [args_tmp] or stop "Gagal menyiapkan buffer argumen FreeRDP"
each fa in [final_args]:
    append "[fa]\n" to [args_tmp] or stop "Gagal menulis argumen FreeRDP"
run exec ["chmod", "0600", [args_tmp]] or skip

log_file: "/tmp/rdp-last.log"
write "" to [log_file] or skip
run exec ["chmod", "0600", [log_file]] or skip

mut use_proxy: "0"
env "RDP_USE_PROXY" into [use_proxy] or skip

mut krb_flag: "0"
if [use_kerberos]:
    krb_flag = "1"

mut sdl_drv_arg: ""
mut sdl_id_arg: ""
if [client] starts with "sdl-freerdp":
    sdl_drv_arg = [env_sdl_drv]
    sdl_id_arg = [env_sdl_id]

run_sh: "export LIBVA_DRIVER_NAME=\"$4\"; if \[ \"$5\" != \"1\" \]; then export KRB5_CONFIG=/dev/null; fi; if \[ -n \"$6\" \]; then export SDL_VIDEODRIVER=\"$6\" SDL_APP_ID=\"$7\"; fi; if \[ \"$8\" != \"1\" \]; then unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY all_proxy ALL_PROXY; fi; \"$1\" /args-from:stdin < \"$2\" > \"$3\" 2>&1; rc=$?; rm -f \"$2\"; printf '%s' \"$rc\" > \"$9\""
run exec ["sh", "-c", [run_sh], "_", [client_path], [args_tmp], [log_file], [libva_drv], [krb_flag], [sdl_drv_arg], [sdl_id_arg], [use_proxy], [rc_tmp]] or skip
run exec ["rm", "-f", [args_tmp]] or skip

rc_str: read_tmp_and_rm([rc_tmp])
rc_trimmed: trim [rc_str]
mut rc: 1
to number [rc_trimmed] -> [rc] or skip

if [rc] is not 0 and [rc] is not 12:
    mut log_txt: ""
    if [log_file] exists:
        read lines from [log_file] into [log_lines] or skip
        log_txt = join [log_lines] with "\n"
    mut end_msg: "Sesi berakhir (exit: [rc]). Cek /tmp/rdp-last.log."
    if [log_txt] contains "ERRCONNECT_LOGON_FAILURE":
        end_msg = "Login/password salah. Gunakan Edit Koneksi atau rdp-winpro --prompt."
    if [log_txt] contains "ERRCONNECT_CONNECT_FAILED" or [log_txt] contains "ERRCONNECT_DNS_NAME_NOT_FOUND" or [log_txt] contains "ERRCONNECT_SECURITY_NEGO_CONNECT_FAILED":
        end_msg = "Host [rdp_host]:[rdp_port] tidak terjangkau atau port tertutup."
    run exec ["sh", "-c", "if \[ -t 2 \]; then printf 'RDP (%s): %s\\n' \"$1\" \"$2\" >&2; fi", "_", [rdp_host], [end_msg]] or skip
    if has_bin("notify-send"):
        run exec ["notify-send", "-u", "normal", "-t", "5000", "RDP ([rdp_host])", [end_msg]] or skip

exit [rc]
