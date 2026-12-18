# Snippet expander via fuzzel dmenu with dynamic {date} and {time} substitution
dt_parts: split now by " "
mut d_str: ""
mut full_hms: "00:00:00"
mut idx: 0
each p in [dt_parts]:
    if [idx] == 0:
        d_str = [p]
    if [idx] == 1:
        full_hms = [p]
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
t_str: "[hh]:[mm]"

snippets: ["Salam Tiket     | Halo, terima kasih laporannya. Saat ini sedang kami cek ({date} {time}).", "Tindak Lanjut   | Sedang kami eskalasi dan pantau progresnya ({date} {time}).", "Selesai / Close | Kendala sudah ditangani dan normal kembali per {date} {time}. Silakan konfirmasi.", "Minta AnyDesk/IP| Mohon info IP lokal atau kode remote agar dapat kami bantu periksa ({time}).", "Restart Layanan | Silakan coba restart komputer/aplikasi lalu kabari hasilnya ({date}).", "RDP Office Note | Server RDP MJS (192.168.40.251) diperiksa pada {date} pukul {time}."]
menu_payload: join [snippets] with "\n"
menu_tmp: "/tmp/chant_text_expand.menu"
write "[menu_payload]\n" to [menu_tmp] or stop "Failed to write snippet menu"

mut raw_sel: ""
capture text from "fuzzel --dmenu --prompt='Text Expander ❯ ' --width=78 --lines=6 < /tmp/chant_text_expand.menu" into [raw_sel] or:
    run exec ["rm", "-f", [menu_tmp]] or skip
    exit 0
run exec ["rm", "-f", [menu_tmp]] or skip

sel: trim [raw_sel]
if [sel] is empty:
    exit 0

cols: split [sel] by " | "
mut raw_body: ""
mut cidx: 0
each c in [cols]:
    if [cidx] == 1:
        raw_body = [c]
    cidx++

if [raw_body] is empty:
    exit 0

b1: replace "{date}" with [d_str] in [raw_body]
body: replace "{time}" with [t_str] in [b1]

clip_tmp: "/tmp/chant_text_expand.clip"
write [body] to [clip_tmp] or stop "Failed to stage clipboard text"
run "wl-copy < /tmp/chant_text_expand.clip" or skip
run exec ["rm", "-f", [clip_tmp]] or skip

mut typed: true
run exec ["wtype", [body]] or:
    typed = false

if [typed] is false:
    run exec ["notify-send", "-r", "972", "-t", "2500", "Text Expander", "Teks disalin ke clipboard"] or skip
