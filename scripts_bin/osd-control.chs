# PipeWire volume & brightness controller with wob OSD pipe and mako fallback
import "./lib/ansi.chs"
import "./lib/sys.chs"

arg 1 or "" -> [action]
mut mode: "audio"

if [action] is "vol-up":
    run exec ["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "0"] or skip
    run exec ["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"] or skip

if [action] is "vol-down":
    run exec ["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"] or skip
    raw_chk: call sys_wpctl_volume("@DEFAULT_AUDIO_SINK@")
    if [raw_chk] contains "Volume: 0.00":
        run exec ["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "0.00"] or skip
        run exec ["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "1"] or skip

if [action] is "vol-mute":
    run exec ["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"] or skip

if [action] is "mic-mute":
    run exec ["wpctl", "set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"] or skip
    raw_mic: call sys_wpctl_volume("@DEFAULT_AUDIO_SOURCE@")
    mic: trim [raw_mic]
    call sys_notify("OSD", "992", "1500", "Microphone", [mic])
    exit 0

if [action] is "bri-up":
    run exec ["brightnessctl", "-q", "set", "+5%"] or skip
    mode = "bri"

if [action] is "bri-down":
    run exec ["brightnessctl", "-q", "set", "5%-"] or skip
    mode = "bri"

mut use_wob: false
if "/tmp/wob.sock" exists:
    mut wob_running: true
    run exec ["pgrep", "-x", "wob"] or:
        wob_running = false
    if [wob_running] is true:
        use_wob = true

if [mode] is "bri":
    bri_m: call sys_brightness_raw()
    bcols: split [bri_m] by ","
    get [bcols][3] or "0%" -> [bri_raw]
    bri: trim [bri_raw]
    pct_s: replace "%" with "" in [bri]
    if [use_wob] is true:
        write "[pct_s]\n" to "/tmp/wob.sock" or skip
        exit 0
    call sys_notify("OSD", "992", "1500", "Layar", "Kecerahan: [bri]")
    exit 0

raw_vol: call sys_wpctl_volume("@DEFAULT_AUDIO_SINK@")
is_muted: [raw_vol] contains "MUTED"
pct: call parse_wpctl_pct([raw_vol])

if [is_muted] is true:
    if [use_wob] is true:
        write "[pct] muted\n" to "/tmp/wob.sock" or skip
        exit 0
    call sys_notify("OSD", "992", "1500", "Audio", "Volume: MUTED")
    exit 0

if [use_wob] is true:
    write "[pct]\n" to "/tmp/wob.sock" or skip
else:
    call sys_notify("OSD", "992", "1500", "Audio", "Volume: [pct]%")

run exec ["setsid", "-f", "pw-play", "/usr/share/sounds/freedesktop/stereo/audio-volume-change.oga"] or skip
