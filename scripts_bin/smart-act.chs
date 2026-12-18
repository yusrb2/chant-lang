# Context-aware clipboard action dispatcher (URL, directory, file, IP/host, or text)
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

mut user: "yusrTix"
env "USER" into [user] or:
    user = "yusrTix"

mut raw_clip: ""
capture text from "wl-paste -n 2>/dev/null" into [raw_clip] or:
    raw_clip = ""
clip: trim [raw_clip]

if [clip] is empty:
    run exec ["notify-send", "-r", "988", "-t", "2000", "Smart Act", "Clipboard kosong."] or skip
    exit 0

task save_clip_to_note:
    mut shome: "/home/yusrTix"
    env "HOME" into [shome] or:
        shome = "/home/yusrTix"
    mut sclip: ""
    capture text from "wl-paste -n 2>/dev/null" into [sclip] or:
        sclip = ""
    sclip_t: trim [sclip]
    notes_dir: "[shome]/Notes"
    if [notes_dir] does not exist:
        run exec ["mkdir", "-p", [notes_dir]] or:
            return
    dt_parts: split now by " "
    mut today: "1970-01-01"
    mut full_hms: "00:00:00"
    mut idx: 0
    each dp in [dt_parts]:
        if [idx] == 0:
            today = [dp]
        if [idx] == 1:
            full_hms = [dp]
        idx++
    hms: split [full_hms] by ":"
    mut hh: "00"
    mut mm: "00"
    mut tidx: 0
    each tp in [hms]:
        if [tidx] == 0:
            hh = [tp]
        if [tidx] == 1:
            mm = [tp]
        tidx++
    nfile: "[notes_dir]/[today].md"
    append "\n- ([hh]:[mm]) [sclip_t]\n" to [nfile] or:
        return
    run exec ["notify-send", "-r", "988", "-t", "2500", "Quick-Note", "Disimpan ke catatan hari ini"] or skip

task run_port_scan:
    mut rclip: ""
    capture text from "wl-paste -n 2>/dev/null" into [rclip] or:
        rclip = ""
    cval: trim [rclip]
    hp: split [cval] by ":"
    mut host: [cval]
    mut port: "3389"
    mut hidx: 0
    each part in [hp]:
        if [hidx] == 0:
            host = [part]
        if [hidx] == 1 and [part] is not empty:
            port = [part]
        hidx++
    p_in_tmp: "/tmp/chant_smart_port.in"
    write [port] to [p_in_tmp] or:
        return
    mut raw_ports: ""
    capture text from "fuzzel --dmenu --prompt='Port (atau daftar koma) ❯ ' --width=36 --lines=1 < /tmp/chant_smart_port.in" into [raw_ports] or:
        run exec ["rm", "-f", [p_in_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [p_in_tmp]] or skip
    ports: trim [raw_ports]
    if [ports] is not empty:
        run exec ["footclient", "--app-id=tui-app", "--title=Port Check: [host]", "-e", "python3", "-c", "import sys,socket\n_,h,ps=sys.argv\nfor p in ps.split(','):\n p=p.strip()\n if p.isdigit():\n  try:\n   with socket.create_connection((h,int(p)),timeout=2): print(f'{h}:{p} -> OPEN')\n  except Exception: print(f'{h}:{p} -> CLOSED')\ninput('Tekan Enter...')", [host], [ports]] or:
            exit 1

task run_ssh_prompt:
    mut huser: "yusrTix"
    env "USER" into [huser] or:
        huser = "yusrTix"
    mut rclip: ""
    capture text from "wl-paste -n 2>/dev/null" into [rclip] or:
        rclip = ""
    cval: trim [rclip]
    hp: split [cval] by ":"
    mut host: [cval]
    each part in [hp]:
        host = [part]
        stop
    u_in_tmp: "/tmp/chant_smart_ssh.in"
    write [huser] to [u_in_tmp] or:
        return
    mut raw_sshu: ""
    capture text from "fuzzel --dmenu --prompt='SSH User ❯ ' --width=32 --lines=1 < /tmp/chant_smart_ssh.in" into [raw_sshu] or:
        run exec ["rm", "-f", [u_in_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [u_in_tmp]] or skip
    sshu: trim [raw_sshu]
    if [sshu] is not empty:
        run exec ["footclient", "--app-id=tui-app", "--title=SSH: [sshu]@[host]", "-e", "ssh", "[sshu]@[host]"] or:
            exit 1

task handle_host_action:
    mut hhome: "/home/yusrTix"
    env "HOME" into [hhome] or:
        hhome = "/home/yusrTix"
    mut rclip: ""
    capture text from "wl-paste -n 2>/dev/null" into [rclip] or:
        rclip = ""
    cval: trim [rclip]
    hp: split [cval] by ":"
    mut host: [cval]
    mut port: "3389"
    mut hidx: 0
    each part in [hp]:
        if [hidx] == 0:
            host = [part]
        if [hidx] == 1 and [part] is not empty:
            port = [part]
        hidx++

    h_tmp: "/tmp/chant_smart_host.menu"
    write "RDP Connect (rdp-winpro)\nPing Host\nPort Check\nSSH Connect\n" to [h_tmp] or:
        return
    mut raw_hact: ""
    capture text from "fuzzel --dmenu --prompt='Host Action ❯ ' --width=40 --lines=4 < /tmp/chant_smart_host.menu" into [raw_hact] or:
        run exec ["rm", "-f", [h_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [h_tmp]] or skip
    hact: trim [raw_hact]

    if [hact] is "RDP Connect (rdp-winpro)":
        run exec ["env", "RDP_HOST=[host]", "RDP_PORT=[port]", "[hhome]/.local/bin/rdp-winpro", "--prompt"] or:
            exit 1
    if [hact] is "Ping Host":
        run exec ["footclient", "--app-id=tui-ping", "--title=Ping: [host]", "-e", "sh", "-c", "if command -v gping >/dev/null 2>&1; then exec gping \"$1\"; elif command -v trip >/dev/null 2>&1; then exec trip \"$1\"; else ping -c 10 \"$1\"; printf '\\nTekan Enter...'; read -r _; fi", "_", [host]] or:
            exit 1
    if [hact] is "Port Check":
        do run_port_scan
    if [hact] is "SSH Connect":
        do run_ssh_prompt

if [clip] starts with "http://" or [clip] starts with "https://":
    u_tmp: "/tmp/chant_smart_url.menu"
    write "Putar Audio Latar (MPV)\nBuka di Browser\nSimpan ke Quick-Note\n" to [u_tmp] or stop "Failed to write URL menu"
    mut raw_uact: ""
    capture text from "fuzzel --dmenu --prompt='URL Action ❯ ' --width=40 --lines=3 < /tmp/chant_smart_url.menu" into [raw_uact] or:
        run exec ["rm", "-f", [u_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [u_tmp]] or skip
    uact: trim [raw_uact]
    if [uact] is "Putar Audio Latar (MPV)":
        run exec ["pkill", "-f", "mpv-bg.sock"] or skip
        run exec ["rm", "-f", "/tmp/mpv-bg.sock"] or skip
        run exec ["setsid", "-f", "mpv", "--no-video", "--ytdl=yes", "--input-ipc-server=/tmp/mpv-bg.sock", [clip]] or skip
        run exec ["notify-send", "-r", "997", "-t", "3000", "BG Audio", "Memutar URL di latar belakang..."] or skip
    if [uact] is "Buka di Browser":
        run exec ["setsid", "-f", "xdg-open", [clip]] or skip
    if [uact] is "Simpan ke Quick-Note":
        do save_clip_to_note
    exit 0

mut is_dir: true
run exec ["test", "-d", [clip]] or:
    is_dir = false

if [is_dir] is true:
    run exec ["footclient", "--app-id=tui-yazi", "-e", "yazi", [clip]] or:
        exit 1
    exit 0

mut is_file: true
run exec ["test", "-f", [clip]] or:
    is_file = false

if [is_file] is true:
    run exec ["footclient", "--app-id=tui-micro", "-e", "micro", [clip]] or:
        exit 1
    exit 0

if [clip] contains "." and not ([clip] contains " "):
    do handle_host_action
    exit 0

t_opts: ["Analisis Teks/Error dengan AI (ai-ask --clip)", "Scan QR Code di Layar (qr-bridge --scan)", "Kirim ke HP via QR Code (qr-bridge)", "Simpan ke Quick-Note", "Buat Pinned Toast Note", "Terjemahkan / Lookup"]
t_payload: join [t_opts] with "\n"
t_tmp: "/tmp/chant_smart_txt.menu"
write "[t_payload]\n" to [t_tmp] or stop "Failed to write text menu"

mut raw_tact: ""
capture text from "fuzzel --dmenu --prompt='Teks Action ❯ ' --width=48 --lines=6 < /tmp/chant_smart_txt.menu" into [raw_tact] or:
    run exec ["rm", "-f", [t_tmp]] or skip
    exit 0
run exec ["rm", "-f", [t_tmp]] or skip
tact: trim [raw_tact]

if [tact] starts with "Analisis Teks/Error dengan AI":
    run exec ["[home]/.local/bin/ai-ask", "--clip"] or:
        exit 1
if [tact] starts with "Scan QR Code di Layar":
    run exec ["[home]/.local/bin/qr-bridge", "--scan"] or:
        exit 1
if [tact] starts with "Kirim ke HP via QR Code":
    run exec ["[home]/.local/bin/qr-bridge"] or:
        exit 1
if [tact] is "Simpan ke Quick-Note":
    do save_clip_to_note
if [tact] is "Buat Pinned Toast Note":
    run exec ["notify-send", "-u", "critical", "-t", "0", "-a", "Pinned Note", "Catatan Tersemat", [clip]] or skip
if [tact] is "Terjemahkan / Lookup":
    run exec ["[home]/.local/bin/quick-lookup"] or:
        exit 1
