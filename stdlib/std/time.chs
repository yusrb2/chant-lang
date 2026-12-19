# std/time.chs — Standard time utilities for Chant.
# Zero-bloat wrappers around native time primitives and pure duration helpers.

# Returns the current local timestamp string (ISO-like YYYY-MM-DD HH:MM:SS).
task time_now_iso() -> TEXT:
    return now

# Returns the current Unix epoch time in seconds.
task time_unix_sec() -> NUMBER:
    return timestamp

# Sleeps for `seconds` whole seconds (no-op if <= 0).
task time_sleep_sec(seconds: NUMBER):
    if [seconds] > 0:
        sleep [seconds] s

# Computes non-negative elapsed seconds between `start_sec` and `end_sec`.
# @pure
task time_elapsed_sec(start_sec: NUMBER, end_sec: NUMBER) -> NUMBER:
    if [end_sec] <= [start_sec]:
        return 0
    return [end_sec] - [start_sec]

# Formats a duration in seconds into a compact human-readable label.
# @pure
task time_format_duration(seconds: NUMBER) -> TEXT:
    if [seconds] <= 0:
        return "0s"
    if [seconds] < 60:
        return "[seconds]s"
    calc rem_s = [seconds] % 60
    calc mins = ([seconds] - [rem_s]) / 60
    if [mins] < 60:
        return "[mins]m [rem_s]s"
    calc rem_m = [mins] % 60
    calc hrs = ([mins] - [rem_m]) / 60
    return "[hrs]h [rem_m]m"

test "time_elapsed_sec and time_format_duration":
    assert_eq(call time_elapsed_sec(100, 145), 45)
    assert_eq(call time_elapsed_sec(200, 100), 0)
    assert_eq(call time_format_duration(0), "0s")
    assert_eq(call time_format_duration(42), "42s")
    assert_eq(call time_format_duration(125), "2m 5s")
    assert_eq(call time_format_duration(3665), "1h 1m")
