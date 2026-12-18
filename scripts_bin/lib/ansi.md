# `ansi.chs`

## Enums

### `enum AnsiTone`

Level warna semantik untuk output terminal.

- `INFO`
- `OK`
- `WARN`
- `CRIT`

## Tasks

### `task ansi_code(tone_val: AnsiTone) -> TEXT` `[pure]`

Mengembalikan kode escape ANSI SGR sesuai level warna.

- Parameters:
  - `tone_val`: `AnsiTone`
- Returns: `TEXT`

### `task ansi_paint(tone_val: AnsiTone, body_txt: TEXT) -> TEXT` `[pure]`

Mewarnai teks dengan warna ANSI dan me-reset di akhir.

- Parameters:
  - `tone_val`: `AnsiTone`
  - `body_txt`: `TEXT`
- Returns: `TEXT`

### `task ansi_badge(tone_val: AnsiTone, badge_label: TEXT) -> TEXT` `[pure]`

Membentuk label status `[LABEL]` berwarna.

- Parameters:
  - `tone_val`: `AnsiTone`
  - `badge_label`: `TEXT`
- Returns: `TEXT`

### `task round_int(num_val: NUMBER) -> NUMBER` `[pure]`

Membulatkan bilangan ke bilangan bulat terdekat.

- Parameters:
  - `num_val`: `NUMBER`
- Returns: `NUMBER`

### `task parse_hh_mm(dt_str: TEXT) -> TEXT` `[pure]`

Mengekstrak bagian `HH:MM` dari string stempel `YYYY-MM-DD HH:MM:SS`.

- Parameters:
  - `dt_str`: `TEXT`
- Returns: `TEXT`

### `task parse_yyyy_mm_dd(dt_str: TEXT) -> TEXT` `[pure]`

Mengekstrak bagian tanggal `YYYY-MM-DD` dari string stempel `now`.

- Parameters:
  - `dt_str`: `TEXT`
- Returns: `TEXT`

### `task parse_yyyy_mm(dt_str: TEXT) -> TEXT` `[pure]`

Mengekstrak `YYYY-MM` untuk pengelompokan log bulanan.

- Parameters:
  - `dt_str`: `TEXT`
- Returns: `TEXT`

### `task parse_compact_stamp(dt_str: TEXT) -> TEXT` `[pure]`

Mengubah stempel `now` menjadi format ringkas `YYYYMMDD_HHMMSS` untuk nama berkas.

- Parameters:
  - `dt_str`: `TEXT`
- Returns: `TEXT`

### `task parse_wpctl_pct(raw_vol_line: TEXT) -> NUMBER` `[pure]`

Mengurai persentase volume bulat (0..100+) dari output `wpctl get-volume`.

- Parameters:
  - `raw_vol_line`: `TEXT`
- Returns: `NUMBER`
