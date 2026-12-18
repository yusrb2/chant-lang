# Wayland screenshot capture (full, delay, area) with satty annotation or direct save + wl-copy
import "./lib/ansi.chs"
import "./lib/sys.chs"

arg 1 or "" -> [mode]

task ss_target_path() -> TEXT:
    env "HOME" or "/home/yusrTix" -> [ss_home]
    ss_dir: "[ss_home]/Pictures/Screenshots"
    if [ss_dir] does not exist:
        run exec ["mkdir", "-p", [ss_dir]] or:
            return ""
    ss_stamp: call parse_compact_stamp(now)
    return "[ss_dir]/ss_[ss_stamp].png"

task snap_full:
    sfile: call ss_target_path()
    if [sfile] is empty:
        return
    if call sys_cmd_exists("satty"):
        run exec ["sh", "-c", "grim - | satty --filename - --output-filename \"$1\" --copy-command wl-copy --early-exit", "_", [sfile]] or:
            return
        return
    run exec ["grim", [sfile]] or:
        return
    run exec ["sh", "-c", "wl-copy < \"$1\"", "_", [sfile]] or skip
    call sys_notify("Screenshot", "991", "2500", "Screenshot", "Layar penuh disimpan & disalin ke clipboard")

if [mode] is "full":
    do snap_full
    exit 0

out_file: call ss_target_path()
if [out_file] is empty:
    stop "Failed to create Screenshots directory"

has_satty: call sys_cmd_exists("satty")

if [mode] is "delay":
    call sys_notify("Screenshot", "991", "2600", "Screenshot Delay", "Mengambil layar penuh dalam 3 detik...")
    sleep 3 s
    if [has_satty] is true:
        run exec ["sh", "-c", "grim - | satty --filename - --output-filename \"$1\" --copy-command wl-copy --early-exit", "_", [out_file]] or:
            exit 1
        exit 0
    run exec ["grim", [out_file]] or:
        exit 1
    run exec ["sh", "-c", "wl-copy < \"$1\"", "_", [out_file]] or skip
    call sys_notify("Screenshot", "991", "2500", "Screenshot Delay", "Layar penuh disimpan & disalin ke clipboard")
    exit 0

if [mode] is "area":
    geom: call sys_slurp_geom()
    if [geom] is empty:
        exit 0
    if [has_satty] is true:
        run exec ["sh", "-c", "grim -g \"$1\" - | satty --filename - --output-filename \"$2\" --copy-command wl-copy --early-exit", "_", [geom], [out_file]] or:
            exit 1
        exit 0
    run exec ["grim", "-g", [geom], [out_file]] or:
        exit 1
    run exec ["sh", "-c", "wl-copy < \"$1\"", "_", [out_file]] or skip
    call sys_notify("Screenshot", "991", "2500", "Screenshot Area", "Disimpan ([out_file]) & disalin ke clipboard")
    exit 0
