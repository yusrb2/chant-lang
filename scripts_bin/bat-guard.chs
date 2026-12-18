# Background battery auto-dimmer/alert and CPU thermal watchdog
import "./lib/sys.chs"

task dim_screen_if_bright:
    bri_line: call sys_brightness_raw()
    if [bri_line] is empty:
        return
    bcols: split [bri_line] by ","
    get [bcols][3] -> [pct_tok] or:
        return
    cur_bri_s: replace "%" with "" in [pct_tok]
    to number [cur_bri_s] -> [cur_bri] or:
        return
    if [cur_bri] > 15:
        run exec ["brightnessctl", "-q", "set", "10%"] or skip
        call sys_notify("Battery Guard", "998", "4000", "Mode Hemat Baterai", "Layar diredupkan otomatis ke 10%")

mut dimmed: false
mut full_notified: false
mut hot_notified: false

repeat forever:
    bat_dir: call sys_find_bat()
    bat: call sys_bat_capacity([bat_dir])
    if [bat] >= 0:
        st: call sys_read_trimmed("[bat_dir]/status", "")
        if [bat] > 0 and not ([st] is "Discharging"):
            dimmed = false
        if [bat] >= 100 and not ([st] is "Discharging") and [full_notified] is false:
            full_notified = true
            call sys_notify("Battery Guard", "969", "5000", "Baterai Penuh (100%)", "Cabut charger untuk menjaga umur baterai")
        if [st] is "Discharging":
            full_notified = false
        if [st] is "Discharging" and [bat] > 0 and [bat] <= 20 and [dimmed] is false:
            do dim_screen_if_bright
            dimmed = true
        if [st] is "Discharging" and [bat] > 0 and [bat] <= 15:
            call sys_notify_urgent("Battery Guard", "998", "6000", "Baterai Lemah ([bat]%)", "Segera colokkan charger untuk menjaga umur baterai.")
            run exec ["setsid", "-f", "pw-play", "/usr/share/sounds/freedesktop/stereo/suspend-error.oga"] or skip

    tc: call sys_cpu_temp_c()
    if [tc] > 85 and [hot_notified] is false:
        hot_notified = true
        call sys_notify_urgent("Thermal Guard", "974", "6000", "Suhu CPU Tinggi ([tc]°C)", "Periksa beban proses (Ctrl+Shift+Esc)")
    if [tc] >= 0 and [tc] <= 78:
        hot_notified = false

    sleep 60 s
