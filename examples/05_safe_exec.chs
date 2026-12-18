# 05: Eksekusi Proses Bebas-Shell (`capture exec`) vs Shell Shield ([E006])
# Nilai `arg` bertanda [TAINTED]. Memasukkannya ke `capture text from "..."` (/bin/sh) memicu [E006]
# karena rawan command injection. Sebaliknya, `capture exec [...]` mengirim argv langsung ke `execvp`.

arg 1 or "-s" -> [uname_flag]

task describe_kernel(flag_arg: TEXT) -> TEXT:
    # Aman: setiap elemen array dikirim terpisah tanpa shell parsing (`/bin/sh -c`).
    capture exec ["uname", [flag_arg]] -> [kernel] or stop "Gagal menjalankan uname"
    return [kernel]

info: describe_kernel([uname_flag])
show "Kernel terdeteksi: [info]"
