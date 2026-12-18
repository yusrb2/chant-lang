# Scan QR codes from screen region (--scan) or display clipboard as terminal QR code
mut mode: ""
arg 1 into [mode] or:
    mode = ""

if [mode] is "--scan":
    mut has_zbar: true
    run exec ["sh", "-c", "command -v zbarimg >/dev/null 2>&1"] or:
        has_zbar = false
    if [has_zbar] is false:
        run exec ["notify-send", "-u", "normal", "-r", "979", "-t", "4000", "QR Scan", "Pasang zbar: sudo pacman -S zbar"] or skip
        exit 1

    mut raw_geom: ""
    capture text from "slurp" into [raw_geom] or:
        exit 0
    geom: trim [raw_geom]
    if [geom] is empty:
        exit 0

    qr_png: "/tmp/chant_qr_scan.png"
    run exec ["grim", "-g", [geom], [qr_png]] or:
        exit 0

    mut raw_res: ""
    capture text from "zbarimg --raw -q /tmp/chant_qr_scan.png 2>/dev/null" into [raw_res] or:
        raw_res = ""
    run exec ["rm", "-f", [qr_png]] or skip

    res: trim [raw_res]
    if [res] is not empty:
        clip_tmp: "/tmp/chant_qr_clip.txt"
        write [res] to [clip_tmp] or stop "Failed to stage QR text"
        run "wl-copy < /tmp/chant_qr_clip.txt" or skip
        run exec ["rm", "-f", [clip_tmp]] or skip
        run exec ["notify-send", "-r", "979", "-t", "4500", "QR Terbaca (Disalin)", [res]] or skip
    else:
        run exec ["notify-send", "-r", "979", "-t", "2500", "QR Scan", "Tidak ada QR terdeteksi"] or skip
    exit 0

mut raw_clip: ""
capture text from "wl-paste -n 2>/dev/null" into [raw_clip] or:
    raw_clip = ""

if [raw_clip] is empty:
    run exec ["notify-send", "-r", "979", "-t", "2500", "QR Bridge", "Clipboard kosong."] or skip
    exit 0

mut has_qr: true
run exec ["sh", "-c", "command -v qrencode >/dev/null 2>&1"] or:
    has_qr = false

if [has_qr] is false:
    run exec ["notify-send", "-u", "normal", "-r", "979", "-t", "4000", "QR Bridge", "Pasang qrencode: sudo pacman -S qrencode"] or skip
    exit 1

run exec ["footclient", "--app-id=tui-qr", "--title=QR Bridge", "-e", "sh", "-c", "qrencode -t ANSIUTF8 \"$1\"; printf '\\n%s\\n\\nTekan Enter atau Super+q untuk menutup...' \"$1\"; read -r _", "_", [raw_clip]] or:
    exit 1
