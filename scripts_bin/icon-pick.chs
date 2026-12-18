# Glyph & symbol picker via fuzzel dmenu -> wl-copy + wtype
icons: ["✓  Check / Selesai", "✗  Cross / Gagal", "⚠  Warning / Peringatan", "⚡ Flash / Cepat", "🔒 Lock / Terkunci", "🔑 Key / Kredensial", "🖥  Server / Desktop", "🌐 Network / Web", "📡 Ping / Signal", "🔌 Plug / Port", "📁 Folder / Direktori", "📄 File / Dokumen", "📝 Catatan / Edit", "🔍 Search / Cari", "⚙  Config / Settings", "🚀 Deploy / Launch", "🐛 Bug / Debug", "🔥 Hot / Critical", "📌 Pin / Penting", "⏱  Timer / Durasi", "🎧 Audio / Musik", "📋 Clipboard", "→  Panah Kanan", "←  Panah Kiri", "❯  Prompt Chevron", "•  Bullet"]
payload: join [icons] with "\n"
menu_tmp: "/tmp/chant_icon_pick.menu"
write "[payload]\n" to [menu_tmp] or stop "Failed to write icon list"

mut raw_sel: ""
capture text from "fuzzel --dmenu --prompt='Icon & Emoji ❯ ' --width=40 --lines=12 < /tmp/chant_icon_pick.menu" into [raw_sel] or:
    run exec ["rm", "-f", [menu_tmp]] or skip
    exit 0
run exec ["rm", "-f", [menu_tmp]] or skip

sel: trim [raw_sel]
if [sel] is empty:
    exit 0

parts: split [sel] by " "
mut glyph: ""
mut idx: 0
each p in [parts]:
    if [idx] == 0:
        glyph = [p]
    idx++

if [glyph] is empty:
    exit 0

clip_tmp: "/tmp/chant_icon_pick.clip"
write [glyph] to [clip_tmp] or stop "Failed to write glyph"
run "wl-copy < /tmp/chant_icon_pick.clip" or skip
run exec ["rm", "-f", [clip_tmp]] or skip
run exec ["wtype", [glyph]] or skip
