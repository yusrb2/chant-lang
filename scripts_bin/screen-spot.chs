# Fullscreen screenshot freeze/annotation using satty, imv, or mpv
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

dir: "[home]/Pictures/Screenshots"
if [dir] does not exist:
    run exec ["mkdir", "-p", [dir]] or stop "Failed to create screenshot directory"

dt_parts: split now by " "
mut stamp: "capture"
mut d_part: ""
mut t_part: ""
mut idx: 0
each p in [dt_parts]:
    if [idx] == 0:
        d_part = replace "-" with "" in [p]
    if [idx] == 1:
        t_part = replace ":" with "" in [p]
    idx++
stamp = "[d_part]_[t_part]"
out_file: "[dir]/spot_[stamp].png"

mut has_satty: true
run exec ["sh", "-c", "command -v satty >/dev/null 2>&1"] or:
    has_satty = false

if [has_satty] is true:
    run exec ["sh", "-c", "grim - | satty --fullscreen --filename - --output-filename \"$1\" --copy-command wl-copy --early-exit", "sh", [out_file]] or:
        exit 1
    exit 0

mut has_imv: true
run exec ["sh", "-c", "command -v imv >/dev/null 2>&1"] or:
    has_imv = false

if [has_imv] is true:
    run "grim - | imv -f -" or:
        exit 1
    exit 0

tmp_png: "/tmp/screen-spot.png"
run exec ["grim", [tmp_png]] or stop "grim failed"
run "wl-copy < /tmp/screen-spot.png" or skip
run exec ["mpv", "--fs", "--image-display-duration=inf", "--force-window=yes", "--no-osc", [tmp_png]] or:
    exit 1
