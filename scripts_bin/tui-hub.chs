# Central TUI & Wayland utility launcher hub via Fuzzel
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

tr: "[home]/.local/bin/toggle-run"

task run_latency_tool:
    mut thome: "/home/yusrTix"
    env "HOME" into [thome] or:
        thome = "/home/yusrTix"
    ttr: "[thome]/.local/bin/toggle-run"
    mut raw_clip: ""
    capture text from "wl-paste -n 2>/dev/null" into [raw_clip] or:
        raw_clip = ""
    c1: replace "\r" with "" in [raw_clip]
    c2: replace "\n" with "" in [c1]
    clip: trim [c2]
    mut def_host: "1.1.1.1"
    if [clip] is not empty and not ([clip] contains " ") and not ([clip] contains "/"):
        hparts: split [clip] by ":"
        each hp in [hparts]:
            def_host = [hp]
            stop
    t_in: "/tmp/chant_tui_ping.in"
    write [def_host] to [t_in] or:
        return
    mut raw_tgt: ""
    capture text from "fuzzel --dmenu --prompt='Target Ping/Route ❯ ' --width=42 --lines=1 < /tmp/chant_tui_ping.in" into [raw_tgt] or:
        run exec ["rm", "-f", [t_in]] or skip
        exit 0
    run exec ["rm", "-f", [t_in]] or skip
    tgt: trim [raw_tgt]
    if [tgt] is empty:
        exit 0
    run exec [[ttr], "win", "tui-ping", "footclient", "--app-id=tui-ping", "--title=Latency: [tgt]", "-e", "sh", "-c", "if command -v trip >/dev/null 2>&1; then exec trip \"$1\"; elif command -v gping >/dev/null 2>&1; then exec gping \"$1\"; elif command -v mtr >/dev/null 2>&1; then exec mtr \"$1\"; else ping -c 10 \"$1\"; echo \"\"; tracepath -n \"$1\"; echo \"\"; printf \"Tekan Enter untuk menutup...\"; read -r _; fi", "_", [tgt]] or:
        exit 1
    exit 0

task run_disk_tool:
    mut thome: "/home/yusrTix"
    env "HOME" into [thome] or:
        thome = "/home/yusrTix"
    ttr: "[thome]/.local/bin/toggle-run"
    d_in: "/tmp/chant_tui_disk.in"
    write [thome] to [d_in] or:
        return
    mut raw_dir: ""
    capture text from "fuzzel --dmenu --prompt='Analisis Disk Direktori ❯ ' --width=48 --lines=1 < /tmp/chant_tui_disk.in" into [raw_dir] or:
        run exec ["rm", "-f", [d_in]] or skip
        exit 0
    run exec ["rm", "-f", [d_in]] or skip
    dir: trim [raw_dir]
    if [dir] is empty:
        exit 0
    run exec [[ttr], "win", "tui-disk", "footclient", "--app-id=tui-disk", "--title=Disk Usage: [dir]", "-e", "sh", "-c", "if command -v dust >/dev/null 2>&1; then dust \"$1\"; printf \"\\nTekan Enter untuk menutup...\"; read -r _; elif command -v ncdu >/dev/null 2>&1; then exec ncdu \"$1\"; else du -h -d 1 \"$1\" 2>/dev/null | sort -hr; printf \"\\nTekan Enter untuk menutup...\"; read -r _; fi", "_", [dir]] or:
        exit 1
    exit 0

task run_share_send:
    mut thome: "/home/yusrTix"
    env "HOME" into [thome] or:
        thome = "/home/yusrTix"
    ttr: "[thome]/.local/bin/toggle-run"
    f_list: "/tmp/chant_tui_share_files.txt"
    run "fd . \"${HOME:-/home/yusrTix}\" --type f --exclude .git --exclude .cache --exclude .config --exclude .local --exclude node_modules 2>/dev/null | sed \"s|^${HOME:-/home/yusrTix}/||\" > /tmp/chant_tui_share_files.txt" or:
        run exec ["rm", "-f", [f_list]] or skip
        exit 0
    mut raw_rel: ""
    capture text from "fuzzel --dmenu --prompt='Pilih File Kirim ❯ ' --width=60 --lines=12 < /tmp/chant_tui_share_files.txt" into [raw_rel] or:
        run exec ["rm", "-f", [f_list]] or skip
        exit 0
    run exec ["rm", "-f", [f_list]] or skip
    rel: trim [raw_rel]
    if [rel] is empty:
        exit 0
    fpath: "[thome]/[rel]"
    run exec [[ttr], "win", "tui-share", "footclient", "--app-id=tui-share", "--title=File Send", "-e", "sh", "-c", "f=\"$1\"; if command -v croc >/dev/null 2>&1; then code=\"share-$(date +%M%S)-$$\"; printf \"%s\" \"$code\" | wl-copy; notify-send -r 996 -t 4000 \"Croc Share\" \"Kode disalin ke clipboard: $code\"; croc send --code \"$code\" \"$f\"; elif command -v wormhole >/dev/null 2>&1; then wormhole send \"$f\"; else ip4=$(ip -4 route get 1.1.1.1 2>/dev/null | awk \"{for(i=1;i<=NF;i++) if(\$i==\\\"src\\\"){print \$(i+1); exit}}\" ); bdir=$(dirname \"$f\"); bname=$(basename \"$f\"); url=\"http://${ip4:-127.0.0.1}:8765/${bname}\"; printf \"%s\" \"$url\" | wl-copy; notify-send -r 996 -t 5000 \"HTTP Share Aktif\" \"URL disalin: $url\"; echo \"Sharing: $url\"; cd \"$bdir\" && python3 -m http.server 8765; fi; printf \"\\nTekan Enter untuk menutup...\"; read -r _", "_", [fpath]] or:
        exit 1
    exit 0

task run_share_recv:
    mut thome: "/home/yusrTix"
    env "HOME" into [thome] or:
        thome = "/home/yusrTix"
    ttr: "[thome]/.local/bin/toggle-run"
    mut raw_code: ""
    capture text from "fuzzel --dmenu --prompt='Kode Terima (Croc/Wormhole) ❯ ' --width=44 --lines=0 < /dev/null" into [raw_code] or:
        exit 0
    code: trim [raw_code]
    if [code] is empty:
        exit 0
    run exec [[ttr], "win", "tui-share", "footclient", "--app-id=tui-share", "--title=File Receive", "-e", "sh", "-c", "mkdir -p \"$HOME/Downloads\" && cd \"$HOME/Downloads\"; if command -v croc >/dev/null 2>&1; then CROC_SECRET=\"$1\" croc --yes; elif command -v wormhole >/dev/null 2>&1; then wormhole receive \"$1\"; else echo \"Error: croc / magic-wormhole belum terpasang.\"; fi; printf \"\\nTekan Enter untuk menutup...\"; read -r _", "_", [code]] or:
        exit 1
    exit 0

task run_share_tool:
    s_menu: "/tmp/chant_tui_share.menu"
    write "Kirim File\nTerima File\n" to [s_menu] or:
        return
    mut raw_act: ""
    capture text from "fuzzel --dmenu --prompt='File Share ❯ ' --width=32 --lines=2 < /tmp/chant_tui_share.menu" into [raw_act] or:
        run exec ["rm", "-f", [s_menu]] or skip
        exit 0
    run exec ["rm", "-f", [s_menu]] or skip
    act: trim [raw_act]
    if [act] is "Kirim File":
        do run_share_send
    if [act] is "Terima File":
        do run_share_recv

task run_bg_audio:
    sock: "/tmp/mpv-bg.sock"
    m_menu: "/tmp/chant_tui_mpv.menu"
    write "Play / Load URL (Clipboard / Input)\nToggle Play / Pause\nStatus Track Aktif\nStop Audio\n" to [m_menu] or:
        return
    mut raw_mact: ""
    capture text from "fuzzel --dmenu --prompt='BG Audio (MPV) ❯ ' --width=44 --lines=4 < /tmp/chant_tui_mpv.menu" into [raw_mact] or:
        run exec ["rm", "-f", [m_menu]] or skip
        exit 0
    run exec ["rm", "-f", [m_menu]] or skip
    mact: trim [raw_mact]
    if [mact] starts with "Play / Load URL":
        mut raw_clip: ""
        capture text from "wl-paste -n 2>/dev/null" into [raw_clip] or:
            raw_clip = ""
        c1: replace "\r" with "" in [raw_clip]
        c2: replace "\n" with "" in [c1]
        clip: trim [c2]
        mut def_url: ""
        if [clip] starts with "http":
            def_url = [clip]
        u_in: "/tmp/chant_tui_mpv.url"
        write [def_url] to [u_in] or:
            return
        mut raw_url: ""
        capture text from "fuzzel --dmenu --prompt='URL Audio / YouTube ❯ ' --width=64 --lines=1 < /tmp/chant_tui_mpv.url" into [raw_url] or:
            run exec ["rm", "-f", [u_in]] or skip
            exit 0
        run exec ["rm", "-f", [u_in]] or skip
        url: trim [raw_url]
        if [url] is empty:
            exit 0
        run exec ["pkill", "-f", "mpv-bg.sock"] or skip
        run exec ["rm", "-f", [sock]] or skip
        run exec ["setsid", "-f", "mpv", "--no-video", "--ytdl=yes", "--input-ipc-server=/tmp/mpv-bg.sock", [url]] or skip
        run exec ["notify-send", "-r", "997", "-t", "3000", "BG Audio", "Memutar di latar belakang..."] or skip
        exit 0
    if [mact] is "Toggle Play / Pause":
        if [sock] does not exist:
            run exec ["notify-send", "-r", "997", "-t", "2000", "BG Audio", "Tidak ada audio aktif"] or skip
            exit 0
        run exec ["python3", "-c", "import socket,json; s=socket.socket(socket.AF_UNIX); s.connect('/tmp/mpv-bg.sock'); s.sendall((json.dumps({'command':('cycle','pause')})+'\\n').encode())"] or skip
        run exec ["notify-send", "-r", "997", "-t", "2000", "BG Audio", "Play / Pause ditoggle"] or skip
        exit 0
    if [mact] is "Status Track Aktif":
        if [sock] does not exist:
            run exec ["notify-send", "-r", "997", "-t", "2000", "BG Audio", "Tidak ada audio aktif"] or skip
            exit 0
        mut title: "Playing"
        capture text from "python3 -c 'import socket,json; s=socket.socket(socket.AF_UNIX); s.settimeout(1); s.connect(\"/tmp/mpv-bg.sock\"); s.sendall((json.dumps({\"command\":(\"get_property\",\"media-title\")})+\"\\n\").encode()); first=next(iter(s.recv(4096).splitlines()),b\"{}\"); print(json.loads(first).get(\"data\",\"Playing\"))' 2>/dev/null" into [title] or:
            title = "Playing"
        tclean: trim [title]
        run exec ["notify-send", "-r", "997", "-t", "3500", "BG Audio Aktif", [tclean]] or skip
        exit 0
    if [mact] is "Stop Audio":
        run exec ["pkill", "-f", "mpv-bg.sock"] or skip
        run exec ["rm", "-f", [sock]] or skip
        run exec ["notify-send", "-r", "997", "-t", "2000", "BG Audio", "Dihentikan"] or skip
        exit 0

menu_items: ["1. Network Live Monitor (Bandwhich/Nethogs/SS)", "2. Latency & Route Graph (Trippy/Gping/Ping)", "3. Disk Usage Analyzer (Dust/NCDU/DU)", "4. Quick File Send/Receive (Croc/Wormhole/HTTP)", "5. IT Runbook & Knowledge Base (ZK/NB/Notes)", "6. Background Audio / YT Music (MPV)", "7. Remote Desktop RDP (Wayland + Keyring)", "8. IT Quick-Tools (Net Diag, WoL, Snippets)", "9. Text Editor (Micro)", "10. File Manager (Yazi)", "11. System & Task Monitor (Bottom)", "12. Git Manager (Lazygit)", "13. Wi-Fi & Jaringan (NMTUI)", "14. Bluetooth Manager (BlueTUI)", "15. Audio Mixer (NCPAMIXER)", "16. Clean System (Hapus Paket Mubazir)", "17. AI Chat (tgpt -i)", "18. AI Doctor (System & Log)"]
menu_txt: join [menu_items] with "\n"
menu_tmp: "/tmp/chant_tui_hub.menu"
write "[menu_txt]\n" to [menu_tmp] or stop "Failed to stage tui-hub menu"

mut raw_choice: ""
capture text from "fuzzel --dmenu --prompt='TUI Ecosystem ❯ ' --width=54 --lines=12 < /tmp/chant_tui_hub.menu" into [raw_choice] or:
    run exec ["rm", "-f", [menu_tmp]] or skip
    exit 0
run exec ["rm", "-f", [menu_tmp]] or skip

choice: trim [raw_choice]
if [choice] is empty:
    exit 0

if [choice] starts with "1.":
    run exec [[tr], "win", "tui-netmon", "footclient", "--app-id=tui-netmon", "--title=Network Live Monitor", "-e", "sh", "-c", "if command -v bandwhich >/dev/null 2>&1; then exec sudo bandwhich; elif command -v nethogs >/dev/null 2>&1; then exec sudo nethogs; else exec watch -n 1 ss -tunap; fi"] or:
        exit 1
    exit 0
if [choice] starts with "2.":
    do run_latency_tool
    exit 0
if [choice] starts with "3.":
    do run_disk_tool
    exit 0
if [choice] starts with "4.":
    do run_share_tool
    exit 0
if [choice] starts with "5.":
    run exec [[tr], "win", "tui-kb", "footclient", "--app-id=tui-kb", "--title=IT Runbook & Notes", "-e", "sh", "-c", "mkdir -p \"$HOME/Notes/runbooks\"; cd \"$HOME/Notes\"; if command -v zk >/dev/null 2>&1; then exec zk edit -i; elif command -v nb >/dev/null 2>&1; then exec nb; elif command -v fzf >/dev/null 2>&1; then sel=$(fd -e md . \"$HOME/Notes\" | fzf); test -n \"$sel\" && exec micro \"$sel\"; else exec yazi \"$HOME/Notes\"; fi"] or:
        exit 1
    exit 0
if [choice] starts with "6.":
    do run_bg_audio
    exit 0
if [choice] starts with "7.":
    run exec ["[home]/.local/bin/rdp-winpro", "--pick"] or:
        exit 1
    exit 0
if [choice] starts with "8.":
    run exec ["[home]/.local/bin/net-diag"] or:
        exit 1
    exit 0
if [choice] starts with "9.":
    run exec [[tr], "win", "tui-micro", "footclient", "--app-id=tui-micro", "--title=Micro Editor", "-e", "micro"] or:
        exit 1
    exit 0
if [choice] starts with "10.":
    run exec [[tr], "win", "tui-yazi", "footclient", "--app-id=tui-yazi", "--title=File Manager", "-e", "yazi"] or:
        exit 1
    exit 0
if [choice] starts with "11.":
    run exec [[tr], "win", "taskmgr", "footclient", "--app-id=taskmgr", "--title=Task Manager", "-e", "btm"] or:
        exit 1
    exit 0
if [choice] starts with "12.":
    run exec [[tr], "win", "tui-git", "footclient", "--app-id=tui-git", "--title=Lazygit", "-e", "lazygit"] or:
        exit 1
    exit 0
if [choice] starts with "13.":
    run exec [[tr], "win", "tui-small", "footclient", "--app-id=tui-small", "--title=Network Manager", "-e", "nmtui"] or:
        exit 1
    exit 0
if [choice] starts with "14.":
    run exec [[tr], "win", "tui-small", "footclient", "--app-id=tui-small", "--title=Bluetooth", "-e", "bluetui"] or:
        exit 1
    exit 0
if [choice] starts with "15.":
    run exec [[tr], "win", "tui-small", "footclient", "--app-id=tui-small", "--title=Audio Settings", "-e", "ncpamixer"] or:
        exit 1
    exit 0
if [choice] starts with "16.":
    run exec [[tr], "win", "tui-small", "footclient", "--app-id=tui-small", "--title=Clean System", "-e", "[home]/.local/bin/clean-system"] or:
        exit 1
    exit 0
if [choice] starts with "17.":
    run exec [[tr], "win", "tui-ai", "[home]/.local/bin/ai-ask", "--chat"] or:
        exit 1
    exit 0
if [choice] starts with "18.":
    run exec [[tr], "win", "tui-ai", "[home]/.local/bin/ai-doctor"] or:
        exit 1
    exit 0
