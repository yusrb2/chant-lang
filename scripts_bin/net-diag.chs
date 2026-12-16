task fuzzel_pick(payload: TEXT, prompt: TEXT, width: NUMBER, lines: NUMBER) -> TEXT:
    ts: timestamp
    tmp_in: "/tmp/net-diag-[ts].tmp"
    write "[payload]\n" to [tmp_in] or stop "Gagal menulis buffer fuzzel"
    mut sel: ""
    capture text from "fuzzel --dmenu --prompt='[prompt]' --width=[width] --lines=[lines] < [tmp_in]" into [sel] or skip
    run exec ["rm", "-f", [tmp_in]] or skip
    return trim [sel]

task wl_copy_text(txt: TEXT):
    if [txt] is empty:
        return
    ts: timestamp
    tmp_clip: "/tmp/net-diag-clip-[ts].tmp"
    write [txt] to [tmp_clip] or:
        return
    mut dummy: ""
    capture text from "wl-copy < [tmp_clip]" into [dummy] or skip
    run exec ["rm", "-f", [tmp_clip]] or skip

task is_host_chars(s: TEXT) -> FLAG:
    if [s] is empty:
        return false
    allowed: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._:-"
    chars: split [s] by ""
    each ch in [chars]:
        if not ([allowed] contains [ch]):
            return false
    return true

task clip_host() -> TEXT:
    mut raw: ""
    capture text from "wl-paste -n" into [raw] or skip
    no_cr: replace "\r" with "" in [raw]
    no_nl: replace "\n" with "" in [no_cr]
    cleaned: trim [no_nl]
    if not (is_host_chars([cleaned])):
        return "1.1.1.1"
    parts: split [cleaned] by ":"
    host: at 0 in [parts] or ""
    if [host] is empty:
        return "1.1.1.1"
    return [host]

task is_valid_mac_hex(hex: TEXT) -> FLAG:
    chars: split [hex] by ""
    len: count of [chars]
    if [len] is not 12:
        return false
    hex_chars: "0123456789abcdefABCDEF"
    each ch in [chars]:
        if not ([hex_chars] contains [ch]):
            return false
    return true

task run_ping_trace():
    def_h: clip_host()
    target: fuzzel_pick([def_h], "Ping/Trace Host ❯ ", 40, 1)
    if [target] is empty:
        return
    sh_cmd: "echo \"=== PING $1 ===\"; ping -c 5 \"$1\" || true; echo \"\"; echo \"=== TRACEPATH $1 ===\"; tracepath -n \"$1\" || true; echo \"\"; printf \"Tekan Enter untuk menutup...\"; read -r _"
    run exec ["footclient", "--app-id=tui-app", "--title=Net Diag: [target]", "-e", "sh", "-c", [sh_cmd], "_", [target]] or stop "Gagal membuka footclient"

task run_port_check():
    def_h: clip_host()
    hp: fuzzel_pick("[def_h]:3389", "Host:Port (atau kosong = ss) ❯ ", 44, 1)
    py_probe: "import socket,sys,time; arg=sys.argv\[1\];\nif not arg:\n import subprocess; subprocess.run(\['ss','-tulpn'\])\nelse:\n h,p_s=(arg.rsplit(':',1) if ':' in arg else (arg,'22,80,443,445,3389'))\n ports=\[int(x) for x in p_s.split(',') if x.isdigit()\]\n for p in ports:\n  t0=time.time(); s=socket.socket(); s.settimeout(2.0)\n  ok=(s.connect_ex((h,p))==0); s.close(); ms=(time.time()-t0)*1000\n  print(f'{h}:{p:<6d} -> {\"OPEN\" if ok else \"CLOSED\"} ({ms:.1f} ms)')\ninput('\\nTekan Enter untuk menutup...')"
    run exec ["footclient", "--app-id=tui-app", "--title=Port & Socket Check", "-e", "python3", "-c", [py_probe], [hp]] or stop "Gagal membuka footclient"

task run_copy_local_ip():
    mut route: ""
    capture text from "ip -4 route get 1.1.1.1" into [route] or skip
    trimmed: trim [route]
    if [trimmed] is empty:
        run exec ["notify-send", "-u", "critical", "-r", "994", "Jaringan", "Tidak ada rute IPv4 aktif."] or skip
        return
    mut gw: "direct"
    mut dev: "?"
    mut ip4: ""
    mut prev: ""
    tokens: split [trimmed] by " "
    each tok in [tokens]:
        if [prev] is "via" and [tok] is not empty:
            gw = [tok]
        if [prev] is "dev" and [tok] is not empty:
            dev = [tok]
        if [prev] is "src" and [tok] is not empty:
            ip4 = [tok]
        if [tok] is not empty:
            prev = [tok]
    if [ip4] is empty:
        run exec ["notify-send", "-u", "critical", "-r", "994", "Jaringan", "Tidak ada rute IPv4 aktif."] or skip
        return
    do wl_copy_text([ip4])
    run exec ["notify-send", "-r", "994", "-t", "3500", "IP Lokal Disalin", "[ip4] (dev:[dev] gw:[gw])"] or skip

task run_copy_public_ip():
    mut raw_pub: ""
    capture text from "curl -fsS --max-time 4 https://api.ipify.org" into [raw_pub] or skip
    pub: trim [raw_pub]
    if [pub] is empty:
        run exec ["notify-send", "-u", "critical", "-r", "994", "IP Publik", "Gagal mengambil IP publik."] or skip
        return
    do wl_copy_text([pub])
    run exec ["notify-send", "-r", "994", "-t", "3500", "IP Publik Disalin", [pub]] or skip

task run_flush_dns():
    dns_sh: "if \[ -e /etc/dinit.d/dnscrypt-proxy \]; then echo \"Merestart dnscrypt-proxy via dinitctl...\"; sudo dinitctl restart dnscrypt-proxy || true; fi; echo \"Merestart NetworkManager via dinitctl...\"; if sudo dinitctl restart NetworkManager; then echo \"NetworkManager berhasil direstart.\"; else nmcli networking off && sleep 1 && nmcli networking on; fi; echo \"\"; echo \"Uji resolusi DNS (archlinux.org):\"; getent hosts archlinux.org || echo \"Gagal resolusi DNS\"; sleep 2"
    run exec ["footclient", "--app-id=tui-small", "--title=Flush DNS & Restart Network", "-e", "sh", "-c", [dns_sh]] or stop "Gagal membuka footclient"

task send_wol_packet(mac: TEXT, bcast: TEXT):
    no_colon: replace ":" with "" in [mac]
    hex: replace "-" with "" in [no_colon]
    if not (is_valid_mac_hex([hex])):
        run exec ["notify-send", "-u", "critical", "-r", "994", "Wake-on-LAN", "Format MAC tidak valid: [mac]"] or skip
        exit 1
    wol_py: "import socket,sys; s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET,socket.SO_BROADCAST,1); s.sendto(b'\\xff'*6+bytes.fromhex(sys.argv\[1\])*16,(sys.argv\[2\],9)); s.close()"
    run exec ["python3", "-c", [wol_py], [hex], [bcast]] or stop "Gagal mengirim magic packet WoL"
    run exec ["notify-send", "-r", "994", "-t", "3000", "Wake-on-LAN", "Magic packet dikirim ke [mac] ([bcast])"] or skip

task run_wol(wol_db: TEXT):
    mut wmenu: [""]
    remove "" from [wmenu]
    mut mac_map: map of TEXT
    mut bcast_map: map of TEXT
    read lines from [wol_db] into [lines] or skip
    each line in [lines]:
        cols: split [line] by "\t"
        n: at 0 in [cols] or ""
        m: at 1 in [cols] or ""
        b: at 2 in [cols] or "255.255.255.255"
        if [n] is not empty and [m] is not empty:
            label: "\[WoL\] [n] ([m])"
            add [label] to [wmenu]
            set mac_map[label] = [m]
            set bcast_map[label] = [b]
    add "+ Tambah Host WoL" to [wmenu]
    add "> Kirim MAC Langsung" to [wmenu]
    total: count of [wmenu]
    mut vis_lines: [total]
    if [vis_lines] > 10:
        vis_lines = 10
    payload: join [wmenu] with "\n"
    wpick: fuzzel_pick([payload], "Wake-on-LAN ❯ ", 48, [vis_lines])
    if [wpick] is empty:
        return
    if [wpick] is "+ Tambah Host WoL":
        wn: fuzzel_pick("", "Nama Host ❯ ", 36, 0)
        if [wn] is empty:
            return
        wm: fuzzel_pick("", "MAC (AA:BB:CC:DD:EE:FF) ❯ ", 36, 0)
        if [wm] is empty:
            return
        mut wb: fuzzel_pick("255.255.255.255", "Broadcast IP ❯ ", 36, 1)
        if [wb] is empty:
            wb = "255.255.255.255"
        append "[wn]\t[wm]\t[wb]\n" to [wol_db] or stop "Gagal menyimpan host WoL"
        do send_wol_packet([wm], [wb])
        return
    if [wpick] is "> Kirim MAC Langsung":
        direct_mac: fuzzel_pick("", "MAC Address ❯ ", 36, 0)
        if [direct_mac] is empty:
            return
        do send_wol_packet([direct_mac], "255.255.255.255")
        return
    get mac_map[wpick] or "" into [picked_mac]
    get bcast_map[wpick] or "255.255.255.255" into [picked_bcast]
    if [picked_mac] is not empty:
        do send_wol_packet([picked_mac], [picked_bcast])

task run_snippets():
    mut items: [""]
    remove "" from [items]
    add "Cek Port Listening       | ss -tulpn" to [items]
    add "Cek Route & IPv4         | ip -4 route show && ip -4 -br addr" to [items]
    add "Ping Jitter Cepat        | ping -c 10 -i 0.2 1.1.1.1" to [items]
    add "Tracepath Tanpa DNS      | tracepath -n 1.1.1.1" to [items]
    add "Cek Header HTTP/TLS      | curl -Ivk --max-time 5 https://" to [items]
    add "Cek Expire SSL Cert      | openssl s_client -connect HOST:443 -servername HOST </dev/null 2>/dev/null | openssl x509 -noout -dates -subject" to [items]
    add "Scan Wi-Fi SSID          | nmcli device wifi list --rescan yes" to [items]
    add "Status Service Dinit     | dinitctl list" to [items]
    add "Log Kernel Terakhir      | sudo dmesg -T | tail -n 40" to [items]
    add "Cek Kesehatan NVMe       | sudo smartctl -a /dev/nvme0n1" to [items]
    payload: join [items] with "\n"
    snip: fuzzel_pick([payload], "Snippet ❯ ", 76, 10)
    if [snip] is empty:
        return
    parts: split [snip] by " | "
    cmd: at 1 in [parts] or ""
    if [cmd] is empty:
        return
    do wl_copy_text([cmd])
    run exec ["notify-send", "-r", "994", "-t", "3000", "Snippet Disalin", [cmd]] or skip

mut home: ""
env "HOME" into [home] or skip
if [home] is empty:
    home = "/home/yusrTix"
mut xdg_cfg: ""
env "XDG_CONFIG_HOME" into [xdg_cfg] or skip
if [xdg_cfg] is empty:
    xdg_cfg = "[home]/.config"
wol_db: "[xdg_cfg]/wol-hosts.tsv"

run exec ["mkdir", "-p", [xdg_cfg]] or skip
if [wol_db] does not exist:
    write "" to [wol_db] or skip

mut arg1: ""
arg 1 into [arg1] or skip

mut arg_map: map of TEXT
set arg_map["ping"] = "1."
set arg_map["port"] = "2."
set arg_map["ip"] = "3."
set arg_map["pubip"] = "4."
set arg_map["dns"] = "5."
set arg_map["wol"] = "6."

mut choice: ""
if [arg1] is not empty and [arg_map] has [arg1]:
    get arg_map[arg1] or "" into [choice]

if [choice] is empty:
    mut menu: [""]
    remove "" from [menu]
    add "1. Ping & Tracepath Target" to [menu]
    add "2. Port & TCP Check + Listening (ss)" to [menu]
    add "3. Copy IP Lokal & Gateway" to [menu]
    add "4. Copy IP Publik" to [menu]
    add "5. Flush DNS (dnscrypt-proxy) / Restart NM" to [menu]
    add "6. Wake-on-LAN (WoL)" to [menu]
    add "7. Command Snippets (Copy ke Clipboard)" to [menu]
    menu_payload: join [menu] with "\n"
    choice = fuzzel_pick([menu_payload], "IT Quick-Tools ❯ ", 48, 7)

if [choice] is empty:
    exit 0

if [choice] starts with "1.":
    do run_ping_trace()
    exit 0
if [choice] starts with "2.":
    do run_port_check()
    exit 0
if [choice] starts with "3.":
    do run_copy_local_ip()
    exit 0
if [choice] starts with "4.":
    do run_copy_public_ip()
    exit 0
if [choice] starts with "5.":
    do run_flush_dns()
    exit 0
if [choice] starts with "6.":
    do run_wol([wol_db])
    exit 0
if [choice] starts with "7.":
    do run_snippets()
    exit 0
