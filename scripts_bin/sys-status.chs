# Wayland notification HUD for system summary, power/thermal, network, and memory/PSI
import "./lib/ansi.chs"
import "./lib/sys.chs"

# Memformat KiB ke string GiB dengan 1 angka desimal (misal `4.2`).
task fmt_gib_1(kib_val: NUMBER) -> TEXT:
    tenths: call round_int(([kib_val] / 1048576) * 10)
    dec_part: [tenths] % 10
    int_part: ([tenths] - [dec_part]) / 10
    return "[int_part].[dec_part]"

# Memeriksa status flowd daemon lokal via CLI bebas-shell.
task query_flow_suffix(rt_dir: TEXT, user_home: TEXT) -> TEXT:
    if [rt_dir] is empty:
        return ""
    fsock: "[rt_dir]/flowd.sock"
    fctl: "[user_home]/.local/bin/flowdctl"
    if [fsock] does not exist or [fctl] does not exist:
        return ""
    capture exec [[fctl], "status"] -> [fst] or:
        return ""
    fclean: trim [fst]
    if [fclean] is empty or [fclean] starts with "IDLE" or [fclean] starts with "ERR ":
        return ""
    return "\nFlow: [fclean]"

env "HOME" or "/home/yusrTix" -> [home]
arg 1 or "all" -> [mode]

now_val: now
hh_mm: call parse_hh_mm([now_val])
d_str: call parse_yyyy_mm_dd([now_val])

# --- Network info ---
route_out: call sys_ip_route_default()
mut net_str: "Offline"
if [route_out] is not empty:
    rtoks: split [route_out] by " "
    mut gw: "direct"
    mut dev: "?"
    mut ip4: "?"
    mut prev_tok: ""
    each tk in [rtoks]:
        skip if [tk] is empty
        if [prev_tok] is "via":
            gw = [tk]
        if [prev_tok] is "dev":
            dev = [tk]
        if [prev_tok] is "src":
            ip4 = [tk]
        prev_tok = [tk]
    net_str = "[dev]: [ip4] (GW: [gw])"

mut dns_items: []
each rl in file "/etc/resolv.conf" or skip:
    tr: trim [rl]
    if [tr] starts with "nameserver ":
        ns_raw: replace "nameserver " with "" in [tr]
        ns_clean: trim [ns_raw]
        if [ns_clean] is not empty:
            add [ns_clean] to [dns_items]

mut dns_list: "N/A"
if [dns_items] is not empty:
    dns_list = join [dns_items] with ", "

links_out: call sys_ip_links()
link_lines: split [links_out] by "\n"
mut vpns: []
each ll in [link_lines]:
    ltr: trim [ll]
    if [ltr] starts with "wg" or [ltr] starts with "tun" or [ltr] starts with "tap" or [ltr] starts with "tailscale":
        lparts: split [ltr] by " "
        get [lparts][0] -> [iface] or skip
        if [iface] is not empty:
            add [iface] to [vpns]

mut vpn_str: "VPN: Off"
if [vpns] is not empty:
    vjoined: join [vpns] with " "
    vpn_str = "VPN: [vjoined]"

# --- Power & Thermal info ---
tc: call sys_cpu_temp_c()
mut temp_c: "N/A"
if [tc] >= 0:
    temp_c = "[tc]°C"

mut fan_rpm: "N/A"
mut raw_fan: ""
capture text from "cat /sys/devices/platform/asus-nb-wmi/hwmon/hwmon*/fan1_input /sys/class/hwmon/hwmon*/fan1_input 2>/dev/null | head -n 1" -> [raw_fan] or:
    raw_fan = ""
fan_clean: trim [raw_fan]
if [fan_clean] is not empty:
    fan_rpm = "[fan_clean] RPM"

bat_dir: call sys_find_bat()
bat_num: call sys_bat_capacity([bat_dir])
mut bat: "N/A"
mut bstat: "AC"
mut bthresh: "?"
if [bat_num] >= 0:
    bat = "[bat_num]"
    bstat = call sys_read_trimmed("[bat_dir]/status", "AC")
    bthresh = call sys_read_trimmed("[bat_dir]/charge_control_end_threshold", "?")

gov: call sys_read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", "N/A")
epp: call sys_read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference", "N/A")
prof: call sys_read_trimmed("/sys/firmware/acpi/platform_profile", "N/A")

# --- Memory & PSI info ---
mut total_kb: 0
mut avail_kb: 0
each ml in file "/proc/meminfo" or skip:
    if [ml] starts with "MemTotal:":
        m1: replace "MemTotal:" with "" in [ml]
        m2: replace "kB" with "" in [m1]
        m3: trim [m2]
        to number [m3] -> [total_kb] or skip
    if [ml] starts with "MemAvailable:":
        a1: replace "MemAvailable:" with "" in [ml]
        a2: replace "kB" with "" in [a1]
        a3: trim [a2]
        to number [a3] -> [avail_kb] or skip

used_kb: [total_kb] - [avail_kb]
used_g: call fmt_gib_1([used_kb])
tot_g: call fmt_gib_1([total_kb])
avail_g: call fmt_gib_1([avail_kb])

mut zram_line: "nonaktif"
mut swap_line: "nonaktif"
each sl in file "/proc/swaps" or skip:
    skip if not ([sl] starts with "/dev/zram0" or [sl] starts with "/swapfile")
    sparts: split [sl] by " "
    mut scols: []
    each sp in [sparts]:
        if [sp] is not empty:
            add [sp] to [scols]
    get [scols][0] -> [sdev] or skip
    get [scols][2] -> [sz_s] or skip
    get [scols][3] -> [su_s] or skip
    to number [sz_s] -> [sz_n] or skip
    to number [su_s] -> [su_n] or skip
    um: call round_int([su_n] / 1024)
    sm: call round_int([sz_n] / 1024)
    if [sdev] is "/dev/zram0":
        zram_line = "[um]M / [sm]M"
    if [sdev] is "/swapfile":
        swap_line = "[um]M / [sm]M"

mut psi_some: "N/A"
each pl in file "/proc/pressure/memory" or skip:
    skip if not ([pl] starts with "some ")
    pparts: split [pl] by " "
    each pp in [pparts]:
        if [pp] starts with "avg10=":
            pval: replace "avg10=" with "" in [pp]
            psi_some = "[pval]%"
            break
    break

if [mode] is "power":
    call sys_notify("Status Power", "999", "5500", "Power & Thermal ([hh_mm] • [d_str])", "CPU: [temp_c] | Fan: [fan_rpm]\nBat: [bat]% ([bstat], limit [bthresh]%)\nGov: [gov] | EPP: [epp]\nProfile: [prof]")
    exit 0

if [mode] is "net":
    call sys_notify("Status Jaringan", "999", "5500", "Network ([hh_mm] • [d_str])", "Interface: [net_str]\nDNS: [dns_list]\n[vpn_str]")
    exit 0

if [mode] is "mem":
    call sys_notify("Status Memori", "999", "5500", "Memory & PSI ([hh_mm] • [d_str])", "RAM: [used_g]/[tot_g] GiB (avail [avail_g] GiB)\nZRAM: [zram_line] | Swapfile: [swap_line]\nPSI Mem (some avg10): [psi_some]")
    exit 0

raw_vol: call sys_wpctl_volume("@DEFAULT_AUDIO_SINK@")
is_muted: [raw_vol] contains "MUTED"
vpct: call parse_wpctl_pct([raw_vol])
mut vol_disp: "[vpct]%"
if [is_muted] is true:
    vol_disp = "[vpct]% (M)"

env "XDG_RUNTIME_DIR" or "" -> [runtime]
flow_suffix: call query_flow_suffix([runtime], [home])

call sys_notify("Status Sistem", "999", "5500", "[hh_mm] • [d_str]", "Net: [net_str]\nDNS: [dns_list] | [vpn_str]\nCPU: [temp_c] | RAM: [used_g]/[tot_g]G (PSI [psi_some]) | Vol: [vol_disp]\nBat: [bat]% ([bstat])[flow_suffix]")
