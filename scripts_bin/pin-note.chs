# Prompt quick note via fuzzel and pin as persistent critical notification
mut raw_txt: ""
capture text from "fuzzel --dmenu --prompt='Pin Note ❯ ' --width=48 --lines=0 < /dev/null" into [raw_txt] or:
    exit 0

txt: trim [raw_txt]
if [txt] is empty:
    exit 0

run exec ["notify-send", "-u", "critical", "-t", "0", "-a", "Pinned Note", "Catatan Tersemat", [txt]] or:
    exit 1
