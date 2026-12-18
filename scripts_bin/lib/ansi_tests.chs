# Unit test suite untuk modul murni scripts_bin/lib/ansi.chs

import "./ansi.chs"

test "ansi_code, ansi_paint, dan ansi_badge":
    assert call ansi_code(AnsiTone.INFO) contains "34m"
    assert call ansi_code(AnsiTone.OK) contains "32m"
    assert call ansi_code(AnsiTone.WARN) contains "33m"
    assert call ansi_code(AnsiTone.CRIT) contains "31m"
    painted: call ansi_paint(AnsiTone.OK, "ready")
    assert [painted] contains "ready"
    assert [painted] ends with "\e[0m"
    badge: call ansi_badge(AnsiTone.CRIT, "ERR")
    assert [badge] contains "[ERR]"

test "round_int pembulatan bilangan positif dan negatif":
    assert call round_int(3.6) is 4
    assert call round_int(3.4) is 3
    assert call round_int(0) is 0
    assert call round_int(-2.6) is -3

test "parsing stempel tanggal dan waktu":
    sample: "2026-12-17 09:45:12"
    assert call parse_hh_mm([sample]) is "09:45"
    assert call parse_yyyy_mm_dd([sample]) is "2026-12-17"
    assert call parse_yyyy_mm([sample]) is "2026-12"
    assert call parse_compact_stamp([sample]) is "20261217_094512"
    assert call parse_hh_mm("invalid") is "00:00"

test "parse_wpctl_pct normal dan muted":
    assert call parse_wpctl_pct("Volume: 0.65") is 65
    assert call parse_wpctl_pct("Volume: 0.42 [MUTED]") is 42
    assert call parse_wpctl_pct("") is 0
