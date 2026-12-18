# Toggle PipeWire audio output between Audiophile EQ sink and Direct hardware sink
import "./lib/sys.chs"

arg 1 or "toggle" -> [req_mode]

wp: call sys_wpctl_status()
if [wp] is empty:
    stop "Failed to query wpctl status"
lines: split [wp] by "\n"

mut in_sinks: false
mut eq_id: ""
mut eq_active: false
mut ext_id: ""
mut ext_name: ""
mut any_id: ""
mut any_name: ""

each line in [lines]:
    if [line] contains "Sinks:":
        in_sinks = true
        skip
    if [in_sinks] is true and [line] contains "Sources:":
        in_sinks = false
        skip
    skip if [in_sinks] is false
    skip if not ([line] contains ".")

    c1: replace "│" with "" in [line]
    is_star: [c1] contains "*"
    c2: replace "*" with "" in [c1]
    trimmed: trim [c2]
    parts: split [trimmed] by "."
    get [parts][0] -> [sid_raw] or skip
    sid: trim [sid_raw]
    skip if [sid] is empty

    if [trimmed] contains "effect_input.audiophile_eq":
        eq_id = [sid]
        if [is_star] is true:
            eq_active = true
        skip

    id_prefix: "[sid]."
    no_id: replace [id_prefix] with "" in [trimmed]
    sname: trim [no_id]
    if [any_id] is empty:
        any_id = [sid]
        any_name = [sname]
    if not ([trimmed] contains "Built-in Audio") and [ext_id] is empty:
        ext_id = [sid]
        ext_name = [sname]

mut target_mode: [req_mode]
if [target_mode] is "toggle":
    if [eq_active] is true:
        target_mode = "direct"
    else:
        target_mode = "eq"

if [target_mode] is "eq":
    if [eq_id] is not empty:
        run exec ["wpctl", "set-default", [eq_id]] or stop "Failed to activate EQ sink"
        call sys_notify("Audio Mode", "993", "3000", "Mode Audio: Audiophile EQ", "Harman Target EQ Aktif")
    exit 0

mut chosen_id: [ext_id]
mut chosen_name: [ext_name]
if [chosen_id] is empty:
    chosen_id = [any_id]
    chosen_name = [any_name]

if [chosen_id] is not empty:
    run exec ["wpctl", "set-default", [chosen_id]] or stop "Failed to switch to direct sink"
    call sys_notify("Audio Mode", "993", "3000", "Mode Audio: Direct", "Sink: [chosen_name]")
