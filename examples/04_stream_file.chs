# 04: Streaming File (`each line in file`), Pipe Teks & Warna ANSI
# `each line in file` membaca baris per baris dengan RAM datar (alih-alih memuat seluruh file ke LIST).

arg 1 or "/etc/passwd" -> [input_path]
mut shown: 0

each line in file [input_path] or stop "Gagal membuka berkas target":
    clean: trim [line] |> lower
    skip if [clean] is empty or [clean] starts with "#"

    split [clean] by ":" -> [user, _pw, uid] or skip
    shown += 1
    show "\e[32m[OK]\e[0m user=[user] uid=[uid]"
    break if [shown] >= 3

show "Total entri ditampilkan: [shown]"
