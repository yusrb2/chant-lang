# Audit and interactively remove redundant packages, orphans, and old pacman cache
candidates: ["waybar", "swaync", "wlogout", "nwg-drawer", "xsettingsd", "easyeffects", "xdotool", "nano", "numbat", "impala", "blueman"]

mut installed: []
each pkg in [candidates]:
    mut is_inst: true
    run exec ["pacman", "-Qq", [pkg]] or:
        is_inst = false
    if [is_inst] is true:
        add [pkg] to [installed]

mut raw_orphans: []
capture lines from "pacman -Qtdq 2>/dev/null" into [raw_orphans] or:
    raw_orphans = []

mut orphans: []
each orph in [raw_orphans]:
    clean_o: trim [orph]
    if [clean_o] is not empty:
        add [clean_o] to [orphans]

show "=== AUDIT PEMBERSIHAN SISTEM ARTIX ==="
calc count of [installed] -> [inst_cnt]
if [inst_cnt] > 0:
    inst_str: join [installed] with " "
    show "Paket mubazir terpasang ([inst_cnt]): [inst_str]"
else:
    show "Tidak ada paket mubazir dari daftar audit."

calc count of [orphans] -> [orph_cnt]
if [orph_cnt] > 0:
    orph_str: join [orphans] with " "
    show "Paket orphan terdeteksi ([orph_cnt]): [orph_str]"
else:
    show "Tidak ada paket orphan."

mut has_paccache: true
run exec ["sh", "-c", "command -v paccache >/dev/null 2>&1"] or:
    has_paccache = false

if [inst_cnt] == 0 and [orph_cnt] == 0 and [has_paccache] is false:
    show "Sistem sudah bersih."
    exit 0

mut ans: ""
ask "Lanjutkan penghapusan & bersihkan cache (paccache -rk2)? (y/N):" -> [ans] or:
    ans = ""

clean_ans: trim [ans]
if not ([clean_ans] is "y" or [clean_ans] is "Y"):
    show "Dibatalkan."
    exit 0

if [inst_cnt] > 0:
    mut rm_cmd: ["sudo", "pacman", "-Rns"]
    each p in [installed]:
        add [p] to [rm_cmd]
    run exec [rm_cmd] or skip

mut raw_orphans2: []
capture lines from "pacman -Qtdq 2>/dev/null" into [raw_orphans2] or:
    raw_orphans2 = []

mut orph_cmd: ["sudo", "pacman", "-Rns"]
mut has_orph2: false
each o2 in [raw_orphans2]:
    co2: trim [o2]
    if [co2] is not empty:
        add [co2] to [orph_cmd]
        has_orph2 = true

if [has_orph2] is true:
    run exec [orph_cmd] or skip

if [has_paccache] is true:
    run exec ["sudo", "paccache", "-rk2"] or skip

show "Pembersihan selesai."
