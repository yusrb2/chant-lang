# `sys.chs`

## Tasks

### `task sys_read_trimmed(sys_path: TEXT, fallback_txt: TEXT) -> TEXT` `[effect]`

Membaca berkas teks (misalnya `/sys/*`) dan memangkas spasi/newline; kembali ke fallback jika gagal.

- Parameters:
  - `sys_path`: `TEXT`
  - `fallback_txt`: `TEXT`
- Returns: `TEXT`

### `task sys_read_num(sys_path: TEXT, fallback_num: NUMBER) -> NUMBER` `[effect]`

Membaca nilai numerik dari berkas sysfs secara aman dengan sanitasi `to number`.

- Parameters:
  - `sys_path`: `TEXT`
  - `fallback_num`: `NUMBER`
- Returns: `NUMBER`

### `task sys_find_bat() -> TEXT` `[effect]`

Mencari direktori baterai pertama di `/sys/class/power_supply/BAT*` yang memiliki `capacity`.

- Returns: `TEXT`

### `task sys_bat_capacity(bat_dir_path: TEXT) -> NUMBER` `[effect]`

Membaca persentase kapasitas baterai (0..100) atau `-1` jika perangkat tidak ada.

- Parameters:
  - `bat_dir_path`: `TEXT`
- Returns: `NUMBER`

### `task sys_cpu_temp_c() -> NUMBER` `[effect]`

Membaca suhu paket CPU (`x86_pkg_temp` / `TCPU`) dalam derajat Celsius bulat, atau `-1` bila tidak tersedia.

- Returns: `NUMBER`

### `task sys_cmd_exists(bin_cmd: TEXT) -> FLAG` `[effect]`

Memeriksa ketersediaan biner eksternal secara bebas-shell lewat `which`.

- Parameters:
  - `bin_cmd`: `TEXT`
- Returns: `FLAG`

### `task sys_notify(n_app: TEXT, n_id: TEXT, n_ms: TEXT, n_title: TEXT, n_body: TEXT)` `[effect]`

Mengirim notifikasi desktop standar lewat `notify-send` bebas-shell.

- Parameters:
  - `n_app`: `TEXT`
  - `n_id`: `TEXT`
  - `n_ms`: `TEXT`
  - `n_title`: `TEXT`
  - `n_body`: `TEXT`

### `task sys_notify_urgent(n_app: TEXT, n_id: TEXT, n_ms: TEXT, n_title: TEXT, n_body: TEXT)` `[effect]`

Mengirim notifikasi desktop prioritas kritis lewat `notify-send` bebas-shell.

- Parameters:
  - `n_app`: `TEXT`
  - `n_id`: `TEXT`
  - `n_ms`: `TEXT`
  - `n_title`: `TEXT`
  - `n_body`: `TEXT`

### `task sys_wpctl_volume(wp_target: TEXT) -> TEXT` `[effect]`

Mengambil output mentah `wpctl get-volume` untuk target sink/source secara bebas-shell.

- Parameters:
  - `wp_target`: `TEXT`
- Returns: `TEXT`

### `task sys_wpctl_status() -> TEXT` `[effect]`

Mengambil output status PipeWire via `capture exec ["wpctl", "status"]`.

- Returns: `TEXT`

### `task sys_brightness_raw() -> TEXT` `[effect]`

Mengambil baris status kecerahan layar lewat `capture exec ["brightnessctl", "-m"]`.

- Returns: `TEXT`

### `task sys_ip_route_default() -> TEXT` `[effect]`

Mengambil rute IPv4 default via `capture exec ["ip", "-4", "route", "get", "1.1.1.1"]`.

- Returns: `TEXT`

### `task sys_ip_links() -> TEXT` `[effect]`

Mengambil daftar interface jaringan ringkas via `capture exec ["ip", "-br", "link", "show"]`.

- Returns: `TEXT`

### `task sys_slurp_geom() -> TEXT` `[effect]`

Mengambil geometri area pilihan pengguna lewat `capture exec ["slurp"]`.

- Returns: `TEXT`
