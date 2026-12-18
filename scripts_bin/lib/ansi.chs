# ansi.chs — Modul helper murni ([pure]) untuk warna ANSI, pembulatan, dan parsing format

# Level warna semantik untuk output terminal.
enum AnsiTone:
    INFO
    OK
    WARN
    CRIT

# Mengembalikan kode escape ANSI SGR sesuai level warna.
task ansi_code(tone_val: AnsiTone) -> TEXT:
    match [tone_val]:
        AnsiTone.INFO -> return "\e[1;34m"
        AnsiTone.OK -> return "\e[1;32m"
        AnsiTone.WARN -> return "\e[1;33m"
        AnsiTone.CRIT -> return "\e[1;31m"

# Mewarnai teks dengan warna ANSI dan me-reset di akhir.
task ansi_paint(tone_val: AnsiTone, body_txt: TEXT) -> TEXT:
    ansi_prefix: call ansi_code([tone_val])
    return "[ansi_prefix][body_txt]\e[0m"

# Membentuk label status `[LABEL]` berwarna.
task ansi_badge(tone_val: AnsiTone, badge_label: TEXT) -> TEXT:
    return call ansi_paint([tone_val], "\[[badge_label]\]")

# Membulatkan bilangan ke bilangan bulat terdekat.
task round_int(num_val: NUMBER) -> NUMBER:
    mut shifted_val: [num_val] + 0.5
    if [num_val] < 0:
        shifted_val = [num_val] - 0.5
    num_txt: "[shifted_val]"
    if [num_txt] contains "e" or [num_txt] contains "E":
        return [num_val]
    num_parts: split [num_txt] by "."
    get [num_parts][0] -> [whole_txt] or:
        return 0
    if [whole_txt] is "-" or [whole_txt] is "-0":
        return 0
    to number [whole_txt] -> [whole_num] or:
        return 0
    return [whole_num]

# Mengekstrak bagian `HH:MM` dari string stempel `YYYY-MM-DD HH:MM:SS`.
task parse_hh_mm(dt_str: TEXT) -> TEXT:
    dt_fields: split [dt_str] by " "
    get [dt_fields][1] -> [hms_str] or:
        return "00:00"
    hms_fields: split [hms_str] by ":"
    get [hms_fields][0] -> [hh_part] or:
        return "00:00"
    get [hms_fields][1] -> [mm_part] or:
        return "00:00"
    return "[hh_part]:[mm_part]"

# Mengekstrak bagian tanggal `YYYY-MM-DD` dari string stempel `now`.
task parse_yyyy_mm_dd(dt_str: TEXT) -> TEXT:
    dt_fields: split [dt_str] by " "
    get [dt_fields][0] -> [day_part] or:
        return "1970-01-01"
    return [day_part]

# Mengekstrak `YYYY-MM` untuk pengelompokan log bulanan.
task parse_yyyy_mm(dt_str: TEXT) -> TEXT:
    day_str: call parse_yyyy_mm_dd([dt_str])
    ymd_fields: split [day_str] by "-"
    get [ymd_fields][0] -> [yr_part] or:
        return "1970-01"
    get [ymd_fields][1] -> [mo_part] or:
        return "1970-01"
    return "[yr_part]-[mo_part]"

# Mengubah stempel `now` menjadi format ringkas `YYYYMMDD_HHMMSS` untuk nama berkas.
task parse_compact_stamp(dt_str: TEXT) -> TEXT:
    dt_fields: split [dt_str] by " "
    get [dt_fields][0] -> [d_raw] or:
        return "19700101_000000"
    get [dt_fields][1] -> [t_raw] or:
        return "19700101_000000"
    d_clean: replace "-" with "" in [d_raw]
    t_clean: replace ":" with "" in [t_raw]
    return "[d_clean]_[t_clean]"

# Mengurai persentase volume bulat (0..100+) dari output `wpctl get-volume`.
task parse_wpctl_pct(raw_vol_line: TEXT) -> NUMBER:
    v1: replace "Volume:" with "" in [raw_vol_line]
    v2: replace "MUTED" with "" in [v1]
    v3: replace "[" with "" in [v2]
    v4: replace "]" with "" in [v3]
    v5: replace "(" with "" in [v4]
    v6: replace ")" with "" in [v5]
    vclean: trim [v6]
    if [vclean] is empty:
        return 0
    to number [vclean] -> [vf_num] or:
        return 0
    return call round_int([vf_num] * 100)
