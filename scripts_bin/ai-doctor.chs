# Artix Linux system health collector (dinit, dmesg, thermal, battery, disk, RAM) + AI diagnosis
import "./lib/sys.chs"

env "HOME" or "/home/yusrTix" -> [home]
arg 1 or "" -> [arg1]

if not ([arg1] is "--inline"):
    run exec ["footclient", "--app-id=tui-ai", "--title=AI System Doctor", "-e", "[home]/.local/bin/ai-doctor", "--inline"] or:
        exit 1
    exit 0

env "AI_PROVIDER" or "kilocode" -> [provider]

show "Mengumpulkan log sistem & menganalisis dengan AI ([provider])..."

rep_tmp: "/tmp/chant_ai_doctor_rep.txt"
write "=== DINIT SERVICES ===\n" to [rep_tmp] or stop "Failed to init report file"

mut d_ok: true
mut d_lines: []
capture lines from "dinitctl -s list 2>/dev/null || sudo -n dinitctl -s list 2>/dev/null" -> [d_lines] or:
    d_ok = false

if [d_ok] is true:
    mut bad_cnt: 0
    each dl in [d_lines]:
        if [dl] contains "FAILED" or [dl] contains "BROKEN" or [dl] contains "STOPPED":
            append "[dl]\n" to [rep_tmp] or skip
            bad_cnt++
    if [bad_cnt] == 0:
        append "Semua service dinit normal\n" to [rep_tmp] or skip
else:
    append "Perlu akses root / apply-sys-tuning untuk membaca /run/dinitctl\n" to [rep_tmp] or skip

append "\n=== KERNEL ERRORS (dmesg) ===\n" to [rep_tmp] or skip
mut k_ok: true
mut k_lines: []
capture lines from "dmesg -l err,crit -T 2>/dev/null || sudo -n dmesg -l err,crit -T 2>/dev/null" -> [k_lines] or:
    k_ok = false

if [k_ok] is false:
    append "Perlu sysctl kernel.dmesg_restrict=0 (jalankan: sudo ~/.local/bin/apply-sys-tuning)\n" to [rep_tmp] or skip
else:
    calc count of [k_lines] -> [k_total]
    if [k_total] == 0:
        append "Tidak ada error kernel\n" to [rep_tmp] or skip
    calc [k_total] - 20 -> [start_k]
    mut k_idx: 0
    each kl in [k_lines]:
        if [k_idx] >= [start_k]:
            append "[kl]\n" to [rep_tmp] or skip
        k_idx++

append "\n=== KEY DINIT SERVICES (BOOT) ===\n" to [rep_tmp] or skip
key_svcs: ["dnscrypt-proxy", "earlyoom", "thermald", "tlp", "zramen", "NetworkManager"]
each svc in [key_svcs]:
    boot_p: "/etc/dinit.d/boot.d/[svc]"
    svc_p: "/etc/dinit.d/[svc]"
    if [boot_p] exists:
        append "  (enabled) [svc]\n" to [rep_tmp] or skip
        skip
    if [svc_p] exists:
        append "  (disabled) [svc]\n" to [rep_tmp] or skip

append "\n=== POWER, THERMAL & BATTERY ===\n" to [rep_tmp] or skip
tc: call sys_cpu_temp_c()
if [tc] >= 0:
    append "CPU Temp: [tc]°C\n" to [rep_tmp] or skip

mut raw_fan: ""
capture text from "cat /sys/devices/platform/asus-nb-wmi/hwmon/hwmon*/fan1_input /sys/class/hwmon/hwmon*/fan1_input 2>/dev/null | head -n 1" -> [raw_fan] or:
    raw_fan = ""
fan_s: trim [raw_fan]
if [fan_s] is not empty:
    append "Fan RPM: [fan_s] RPM\n" to [rep_tmp] or skip

bat_dir: call sys_find_bat()
bcap: call sys_bat_capacity([bat_dir])
if [bcap] >= 0:
    bst: call sys_read_trimmed("[bat_dir]/status", "?")
    blm: call sys_read_trimmed("[bat_dir]/charge_control_end_threshold", "?")
    append "BAT: [bcap]% ([bst], limit [blm]%)\n" to [rep_tmp] or skip

gov: call sys_read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", "?")
epp: call sys_read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference", "?")
append "Governor/EPP: [gov] / [epp]\n" to [rep_tmp] or skip

append "\n=== DISK & MEMORY ===\n" to [rep_tmp] or skip
mut df_out: ""
capture exec ["df", "-h", "-x", "tmpfs", "-x", "devtmpfs"] -> [df_out] or:
    df_out = ""
append "[df_out]\n" to [rep_tmp] or skip

mut fr_out: ""
capture exec ["free", "-h"] -> [fr_out] or:
    fr_out = ""
append "[fr_out]\n" to [rep_tmp] or skip

mut raw_ans: ""
capture text from "timeout 30 tgpt --provider \"${AI_PROVIDER:-kilocode}\" --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -q -w --preprompt 'Anda AI System Doctor untuk Artix Linux (dinit, labwc Wayland, Intel i3, zram). Berikan diagnosis singkat dan perintah perbaikan tepat sasaran dalam Bahasa Indonesia.' \"Periksa laporan kesehatan sistem berikut, soroti masalah kritis jika ada, dan beri solusi singkat:\n\n$(cat /tmp/chant_ai_doctor_rep.txt)\" 2>&1" -> [raw_ans] or:
    raw_ans = ""

clean_ans: replace "\r" with "" in [raw_ans]
mut final_ans: trim [clean_ans]
if [final_ans] is empty:
    final_ans = "(AI tidak tersedia / timeout — periksa laporan sistem lokal di atas)"

append "\n=== DIAGNOSIS & SOLUSI AI ===\n[final_ans]\n" to [rep_tmp] or skip
run exec ["less", "-R", [rep_tmp]] or skip
run exec ["rm", "-f", [rep_tmp]] or skip
