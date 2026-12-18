# sys.chs — Modul efek samping ([effect]) untuk membaca sysfs dan wrapper CLI aman (capture exec)

# Membaca berkas teks (misalnya `/sys/*`) dan memangkas spasi/newline; kembali ke fallback jika gagal.
task sys_read_trimmed(sys_path: TEXT, fallback_txt: TEXT) -> TEXT:
    if [sys_path] does not exist:
        return [fallback_txt]
    read text from [sys_path] -> [raw_txt] or:
        return [fallback_txt]
    return trim [raw_txt]

# Membaca nilai numerik dari berkas sysfs secara aman dengan sanitasi `to number`.
task sys_read_num(sys_path: TEXT, fallback_num: NUMBER) -> NUMBER:
    trimmed_txt: call sys_read_trimmed([sys_path], "")
    if [trimmed_txt] is empty:
        return [fallback_num]
    to number [trimmed_txt] -> [parsed_num] or:
        return [fallback_num]
    return [parsed_num]

# Mencari direktori baterai pertama di `/sys/class/power_supply/BAT*` yang memiliki `capacity`.
task sys_find_bat() -> TEXT:
    if "/sys/class/power_supply/BAT0/capacity" exists:
        return "/sys/class/power_supply/BAT0"
    if "/sys/class/power_supply/BAT1/capacity" exists:
        return "/sys/class/power_supply/BAT1"
    if "/sys/class/power_supply" does not exist:
        return ""
    ps_supplies: files in "/sys/class/power_supply"
    each ps_dev in [ps_supplies]:
        skip if not ([ps_dev] starts with "BAT")
        ps_cap_path: "/sys/class/power_supply/[ps_dev]/capacity"
        if [ps_cap_path] exists:
            return "/sys/class/power_supply/[ps_dev]"
    return ""

# Membaca persentase kapasitas baterai (0..100) atau `-1` jika perangkat tidak ada.
task sys_bat_capacity(bat_dir_path: TEXT) -> NUMBER:
    if [bat_dir_path] is empty:
        return -1
    return call sys_read_num("[bat_dir_path]/capacity", -1)

# Membaca suhu paket CPU (`x86_pkg_temp` / `TCPU`) dalam derajat Celsius bulat, atau `-1` bila tidak tersedia.
task sys_cpu_temp_c() -> NUMBER:
    if "/sys/class/thermal" does not exist:
        return -1
    th_zones: files in "/sys/class/thermal"
    each th_z in [th_zones]:
        skip if not ([th_z] starts with "thermal_zone")
        th_tp: "/sys/class/thermal/[th_z]/type"
        th_vp: "/sys/class/thermal/[th_z]/temp"
        skip if [th_tp] does not exist or [th_vp] does not exist
        th_kind: call sys_read_trimmed([th_tp], "")
        skip if not ([th_kind] is "x86_pkg_temp" or [th_kind] is "TCPU")
        th_millideg: call sys_read_num([th_vp], -1)
        skip if [th_millideg] < 0
        th_rem: [th_millideg] % 1000
        return ([th_millideg] - [th_rem]) / 1000
    return -1

# Memeriksa ketersediaan biner eksternal secara bebas-shell lewat `which`.
task sys_cmd_exists(bin_cmd: TEXT) -> FLAG:
    capture exec ["which", [bin_cmd]] -> [_which_out] or:
        return false
    return true

# Mengirim notifikasi desktop standar lewat `notify-send` bebas-shell.
task sys_notify(n_app: TEXT, n_id: TEXT, n_ms: TEXT, n_title: TEXT, n_body: TEXT):
    run exec ["notify-send", "-a", [n_app], "-r", [n_id], "-t", [n_ms], [n_title], [n_body]] or skip

# Mengirim notifikasi desktop prioritas kritis lewat `notify-send` bebas-shell.
task sys_notify_urgent(n_app: TEXT, n_id: TEXT, n_ms: TEXT, n_title: TEXT, n_body: TEXT):
    run exec ["notify-send", "-u", "critical", "-a", [n_app], "-r", [n_id], "-t", [n_ms], [n_title], [n_body]] or skip

# Mengambil output mentah `wpctl get-volume` untuk target sink/source secara bebas-shell.
task sys_wpctl_volume(wp_target: TEXT) -> TEXT:
    capture exec ["wpctl", "get-volume", [wp_target]] -> [wp_vol_raw] or:
        return ""
    return [wp_vol_raw]

# Mengambil output status PipeWire via `capture exec ["wpctl", "status"]`.
task sys_wpctl_status() -> TEXT:
    capture exec ["wpctl", "status"] -> [wp_st_out] or:
        return ""
    return [wp_st_out]

# Mengambil baris status kecerahan layar lewat `capture exec ["brightnessctl", "-m"]`.
task sys_brightness_raw() -> TEXT:
    capture exec ["brightnessctl", "-m"] -> [bri_out] or:
        return ""
    return trim [bri_out]

# Mengambil rute IPv4 default via `capture exec ["ip", "-4", "route", "get", "1.1.1.1"]`.
task sys_ip_route_default() -> TEXT:
    capture exec ["ip", "-4", "route", "get", "1.1.1.1"] -> [rt_out] or:
        return ""
    return [rt_out]

# Mengambil daftar interface jaringan ringkas via `capture exec ["ip", "-br", "link", "show"]`.
task sys_ip_links() -> TEXT:
    capture exec ["ip", "-br", "link", "show"] -> [lnk_out] or:
        return ""
    return [lnk_out]

# Mengambil geometri area pilihan pengguna lewat `capture exec ["slurp"]`.
task sys_slurp_geom() -> TEXT:
    capture exec ["slurp"] -> [slp_raw] or:
        return ""
    return trim [slp_raw]
