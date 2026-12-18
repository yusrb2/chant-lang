# Open timestamped daily Markdown note or search across ~/Notes via fuzzel
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

notes_dir: "[home]/Notes"
runbooks_dir: "[notes_dir]/runbooks"
if [runbooks_dir] does not exist:
    run exec ["mkdir", "-p", [runbooks_dir]] or stop "Failed to create Notes directory"

mut mode: ""
arg 1 into [mode] or:
    mode = ""

if [mode] is "search":
    hits_tmp: "/tmp/chant_qnote_hits.txt"
    run "rg --line-number --no-heading --color=never . \"${HOME:-/home/yusrTix}/Notes\" > /tmp/chant_qnote_hits.txt 2>/dev/null" or:
        run exec ["rm", "-f", [hits_tmp]] or skip
        exit 0
    read lines from [hits_tmp] into [raw_hits] or:
        run exec ["rm", "-f", [hits_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [hits_tmp]] or skip

    prefix: "[notes_dir]/"
    mut rel_lines: []
    each h in [raw_hits]:
        clean_h: trim [h]
        if [clean_h] is not empty:
            rel_h: replace [prefix] with "" in [clean_h]
            add [rel_h] to [rel_lines]

    if [rel_lines] is empty:
        exit 0

    rel_payload: join [rel_lines] with "\n"
    menu_tmp: "/tmp/chant_qnote_menu.txt"
    write "[rel_payload]\n" to [menu_tmp] or stop "Failed to write note search menu"

    mut raw_pick: ""
    capture text from "fuzzel --dmenu --prompt='Cari Catatan ❯ ' --width=70 --lines=14 < /tmp/chant_qnote_menu.txt" into [raw_pick] or:
        run exec ["rm", "-f", [menu_tmp]] or skip
        exit 0
    run exec ["rm", "-f", [menu_tmp]] or skip

    pick: trim [raw_pick]
    if [pick] is empty:
        exit 0

    pcols: split [pick] by ":"
    mut rel_file: ""
    mut line_no: "1"
    mut pidx: 0
    each pc in [pcols]:
        if [pidx] == 0:
            rel_file = [pc]
        if [pidx] == 1:
            line_no = [pc]
        pidx++

    if [rel_file] is empty:
        exit 0

    mut target_file: [rel_file]
    if not ([target_file] starts with "/"):
        target_file = "[notes_dir]/[rel_file]"

    run exec ["footclient", "--app-id=quicknote", "-e", "micro", "+[line_no]", [target_file]] or:

        exit 1
    exit 0

dt_parts: split now by " "
mut today: "1970-01-01"
mut full_hms: "00:00:00"
mut didx: 0
each dp in [dt_parts]:
    if [didx] == 0:
        today = [dp]
    if [didx] == 1:
        full_hms = [dp]
    didx++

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
stamp: "[hh]:[mm]"

note_file: "[notes_dir]/[today].md"
if [note_file] does not exist:
    write "# Catatan Harian [today]\n\n## [stamp]\n\n" to [note_file] or stop "Failed to create daily note"
else:
    read lines from [note_file] into [nlines] or stop "Failed to read daily note"
    mut last_nonempty: ""
    each nl in [nlines]:
        tr: trim [nl]
        if [tr] is not empty:
            last_nonempty = [tr]
    if not ([last_nonempty] starts with "## "):
        append "\n## [stamp]\n\n" to [note_file] or stop "Failed to append timestamp header"

run exec ["footclient", "--app-id=quicknote", "-e", "micro", [note_file]] or:

    exit 1