# Pick screen color hex to clipboard using hyprpicker or wl-color-picker
import "./lib/sys.chs"

if call sys_cmd_exists("hyprpicker"):
    capture exec ["hyprpicker", "-a"] -> [raw_hex] or:
        exit 0
    hex: trim [raw_hex]
    if [hex] is not empty:
        call sys_notify("Color Picker", "986", "3000", "Color Picker", "Warna [hex] disalin ke clipboard")
    exit 0

if call sys_cmd_exists("wl-color-picker"):
    capture exec ["wl-color-picker", "clipboard"] -> [raw_hex2] or:
        exit 0
    hex2: trim [raw_hex2]
    if [hex2] is not empty:
        call sys_notify("Color Picker", "986", "3000", "Color Picker", "Warna [hex2] disalin ke clipboard")
    exit 0

call sys_notify("Color Picker", "986", "4000", "Color Picker", "Pasang paket: sudo pacman -S hyprpicker")
exit 1
