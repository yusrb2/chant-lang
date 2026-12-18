# Wait for PipeWire audiophile_eq virtual sink at session startup and activate it
import "./lib/sys.chs"

task try_activate_eq:
    wp: call sys_wpctl_status()
    if [wp] is empty:
        return
    lines: split [wp] by "\n"
    each line in [lines]:
        skip if not ([line] contains "effect_input.audiophile_eq" and [line] contains "Audio/Sink")
        c1: replace "│" with "" in [line]
        c2: replace "*" with "" in [c1]
        trimmed: trim [c2]
        parts: split [trimmed] by "."
        get [parts][0] -> [sid_raw] or skip
        sink_id: trim [sid_raw]
        if [sink_id] is not empty:
            run exec ["wpctl", "set-default", [sink_id]] or skip
            exit 0

repeat 20 times:
    do try_activate_eq
    sleep 200 ms
