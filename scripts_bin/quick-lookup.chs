# Quick calculator (qalc) and translator (trans) popup via fuzzel
mut raw_clip: ""
capture text from "wl-paste -n 2>/dev/null" into [raw_clip] or:
    raw_clip = ""
flat_clip: replace "\n" with " " in [raw_clip]
clip: trim [flat_clip]

in_tmp: "/tmp/chant_lookup_in.txt"
write [clip] to [in_tmp] or stop "Failed to write lookup input"

mut raw_q: ""
capture text from "fuzzel --dmenu --prompt='Translate / Calc ❯ ' --width=54 --lines=1 < /tmp/chant_lookup_in.txt" into [raw_q] or:
    run exec ["rm", "-f", [in_tmp]] or skip
    exit 0
run exec ["rm", "-f", [in_tmp]] or skip

q: trim [raw_q]
if [q] is empty:
    exit 0

q_tmp: "/tmp/chant_lookup_q.txt"
write [q] to [q_tmp] or stop "Failed to stage query"

mut out_list: []

mut has_qalc: true
run exec ["sh", "-c", "command -v qalc >/dev/null 2>&1"] or:
    has_qalc = false

if [has_qalc] is true:
    mut raw_qres: ""
    capture text from "qalc -t \"$(cat /tmp/chant_lookup_q.txt)\" 2>/dev/null" into [raw_qres] or:
        raw_qres = ""
    qres: trim [raw_qres]
    if [qres] is not empty and not ([qres] is [q]):
        add "(qalc) [qres]" to [out_list]

mut has_trans: true
run exec ["sh", "-c", "command -v trans >/dev/null 2>&1"] or:
    has_trans = false

if [has_trans] is true:
    mut raw_id: ""
    capture text from "trans -brief :id \"$(cat /tmp/chant_lookup_q.txt)\" 2>/dev/null" into [raw_id] or:
        raw_id = ""
    tres_id: trim [raw_id]
    if [tres_id] is not empty:
        add "(ID) [tres_id]" to [out_list]

    mut raw_en: ""
    capture text from "trans -brief :en \"$(cat /tmp/chant_lookup_q.txt)\" 2>/dev/null" into [raw_en] or:
        raw_en = ""
    tres_en: trim [raw_en]
    if [tres_en] is not empty and not ([tres_en] is [tres_id]):
        add "(EN) [tres_en]" to [out_list]
else:
    if [out_list] is empty:
        add "Pasang translate-shell: sudo pacman -S translate-shell" to [out_list]

run exec ["rm", "-f", [q_tmp]] or skip

if [out_list] is empty:
    exit 0

out_payload: join [out_list] with "\n"
out_tmp: "/tmp/chant_lookup_out.txt"
write "[out_payload]\n" to [out_tmp] or stop "Failed to stage lookup results"

mut raw_sel: ""
capture text from "fuzzel --dmenu --prompt='Hasil (Enter = Copy) ❯ ' --width=64 --lines=4 < /tmp/chant_lookup_out.txt" into [raw_sel] or:
    run exec ["rm", "-f", [out_tmp]] or skip
    exit 0
run exec ["rm", "-f", [out_tmp]] or skip

sel: trim [raw_sel]
if [sel] is empty:
    exit 0

v1: replace "(qalc) " with "" in [sel]
v2: replace "(ID) " with "" in [v1]
val: replace "(EN) " with "" in [v2]

clip_tmp: "/tmp/chant_lookup_clip.txt"
write [val] to [clip_tmp] or stop "Failed to stage clipboard value"
run "wl-copy < /tmp/chant_lookup_clip.txt" or skip
run exec ["rm", "-f", [clip_tmp]] or skip
run exec ["notify-send", "-r", "985", "-t", "3000", "Disalin", [val]] or skip
