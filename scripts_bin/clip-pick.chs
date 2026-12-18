# Clipboard history picker, item deleter, and wiper using cliphist + fuzzel
mut mode: ""
arg 1 into [mode] or:
    mode = ""

if [mode] is "--wipe":
    run exec ["cliphist", "wipe"] or stop "cliphist wipe failed"
    run exec ["notify-send", "-r", "986", "-t", "2500", "Clipboard Dibersihkan", "Riwayat cliphist telah dikosongkan"] or skip
    exit 0

menu_tmp: "/tmp/chant_clip_pick.menu"
run "cliphist list > /tmp/chant_clip_pick.menu" or:
    run exec ["rm", "-f", [menu_tmp]] or skip
    exit 0

mut raw_sel: ""
if [mode] is "--delete":
    capture text from "fuzzel --dmenu --prompt='Hapus Clipboard ❯ ' --width=60 --lines=12 < /tmp/chant_clip_pick.menu" into [raw_sel] or:
        run exec ["rm", "-f", [menu_tmp]] or skip
        exit 0
else:
    capture text from "fuzzel --dmenu --prompt='Clipboard ❯ ' --width=60 --lines=12 < /tmp/chant_clip_pick.menu" into [raw_sel] or:
        run exec ["rm", "-f", [menu_tmp]] or skip
        exit 0
run exec ["rm", "-f", [menu_tmp]] or skip

sel: trim [raw_sel]
if [sel] is empty:
    exit 0

sel_tmp: "/tmp/chant_clip_pick.sel"
write "[sel]\n" to [sel_tmp] or stop "Failed to write selection"

if [mode] is "--delete":
    run "cliphist delete < /tmp/chant_clip_pick.sel" or skip
    run exec ["rm", "-f", [sel_tmp]] or skip
    run exec ["notify-send", "-r", "986", "-t", "2500", "Clipboard", "1 item dihapus dari riwayat"] or skip
    exit 0

run "cliphist decode < /tmp/chant_clip_pick.sel | wl-copy" or skip
run exec ["rm", "-f", [sel_tmp]] or skip
