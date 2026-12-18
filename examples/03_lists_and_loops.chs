# 03: List, Loop `each`, Akses Indeks Aman & Guard Datar ([E005])
# Chant membatasi kedalaman indentasi maksimal 3 level; pakai `skip if` & `break if` agar kode tetap datar.

entries: LIST<TEXT> = ["  # komentar", "", "sys:ok", "net:warn", "stop:done", "extra:skip"]

mut processed: 0
each raw in [entries]:
    clean: trim [raw] |> lower
    skip if [clean] is empty or [clean] starts with "#"
    break if [clean] starts with "stop"

    parts: split [clean] by ":"
    get [parts][0] -> [service] or skip
    get [parts][1] or "unknown" -> [status]

    processed += 1
    show "[[processed]] layanan=[service] status=[status]"
