# Dynamic launcher prompt showing current HH:MM and battery percentage
import "./lib/ansi.chs"
import "./lib/sys.chs"

time_str: call parse_hh_mm(now)

mut bat_tag: ""
bat_dir: call sys_find_bat()
bat: call sys_bat_capacity([bat_dir])
if [bat] >= 0:
    st: call sys_read_trimmed("[bat_dir]/status", "")
    mut sign: ""
    if [st] is "Charging":
        sign = "+"
    bat_tag = " | [sign][bat]%"

run exec ["fuzzel", "--prompt=[time_str][bat_tag] ❯ "] or:
    exit 1
