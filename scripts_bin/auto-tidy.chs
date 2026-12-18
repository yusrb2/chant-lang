# Automatically categorize and sort ~/Downloads files into typed subfolders
task sweep_downloads:
    mut home: "/home/yusrTix"
    env "HOME" into [home] or:
        home = "/home/yusrTix"

    dl: "[home]/Downloads"
    run exec ["mkdir", "-p", "[dl]/Dokumen", "[dl]/Gambar", "[dl]/Arsip", "[dl]/Installer", "[dl]/Media"] or stop "Failed to create Downloads subfolders"

    doc_str: "|pdf|doc|docx|xls|xlsx|ppt|pptx|csv|tsv|txt|md|odt|ods|rtf|"
    img_str: "|png|jpg|jpeg|webp|gif|svg|bmp|ico|avif|"
    arc_str: "|zip|tar|gz|bz2|xz|zst|7z|rar|iso|"
    ins_str: "|exe|msi|deb|rpm|appimage|pkg|sh|run|"
    med_str: "|mp3|flac|wav|ogg|opus|m4a|mp4|mkv|webm|avi|mov|"

    existing: files in [dl]
    each candidate in [existing]:
        if [candidate] is empty or [candidate] starts with ".":
            skip
        full_src: "[dl]/[candidate]"
        if [full_src] does not exist:
            skip
        parts: split [candidate] by "."
        calc count of [parts] -> [nparts]
        if [nparts] < 2:
            skip
        mut raw_ext: ""
        each p in [parts]:
            raw_ext = [p]
        e01: replace "A" with "a" in [raw_ext]
        e02: replace "B" with "b" in [e01]
        e03: replace "C" with "c" in [e02]
        e04: replace "D" with "d" in [e03]
        e05: replace "E" with "e" in [e04]
        e06: replace "F" with "f" in [e05]
        e07: replace "G" with "g" in [e06]
        e08: replace "H" with "h" in [e07]
        e09: replace "I" with "i" in [e08]
        e10: replace "J" with "j" in [e09]
        e11: replace "K" with "k" in [e10]
        e12: replace "L" with "l" in [e11]
        e13: replace "M" with "m" in [e12]
        e14: replace "N" with "n" in [e13]
        e15: replace "O" with "o" in [e14]
        e16: replace "P" with "p" in [e15]
        e17: replace "Q" with "q" in [e16]
        e18: replace "R" with "r" in [e17]
        e19: replace "S" with "s" in [e18]
        e20: replace "T" with "t" in [e19]
        e21: replace "U" with "u" in [e20]
        e22: replace "V" with "v" in [e21]
        e23: replace "W" with "w" in [e22]
        e24: replace "X" with "x" in [e23]
        e25: replace "Y" with "y" in [e24]
        ext: replace "Z" with "z" in [e25]

        if [ext] is "part" or [ext] is "crdownload" or [ext] is "tmp" or [ext] is "download":
            skip

        needle: "|[ext]|"
        mut folder: ""
        if [doc_str] contains [needle]:
            folder = "Dokumen"
        if [img_str] contains [needle]:
            folder = "Gambar"
        if [arc_str] contains [needle]:
            folder = "Arsip"
        if [ins_str] contains [needle]:
            folder = "Installer"
        if [med_str] contains [needle]:
            folder = "Media"

        if [folder] is empty:
            skip

        target: "[dl]/[folder]/[candidate]"
        if [target] exists:
            skip

        run exec ["mv", "-n", [full_src], [target]] or skip

do sweep_downloads

mut has_inotify: true
run exec ["sh", "-c", "command -v inotifywait >/dev/null 2>&1"] or:
    has_inotify = false

if [has_inotify] is true:
    repeat forever:
        mut ev_file: ""
        capture text from "inotifywait -q -e close_write -e moved_to --format '%f' \"${HOME:-/home/yusrTix}/Downloads\"" into [ev_file] or:
            exit 0
        do sweep_downloads
