# std/net.chs — Lightweight TCP endpoint helpers and #[must_close] handle pattern.
# Note: Raw C `extern` POSIX socket FFI is not yet part of `ast::Type`;
# `net_open` / `net_close` establish the #[must_close] + `defer` lifecycle contract
# for socket/connection wrappers until native `extern` FFI lands.

# Opens a logical TCP endpoint descriptor (`host:port`) marked #[must_close].
#[must_close]
task net_open(host: TEXT, port: NUMBER) -> TEXT:
    if [host] is "" or [port] <= 0 or [port] > 65535:
        return ""
    return "[host]:[port]"

# Closes a logical TCP endpoint handle opened via `net_open`.
task net_close(conn: TEXT):
    if [conn] is "":
        return

# Validates a TCP port number (1..=65535).
# @pure
task net_valid_port(port: NUMBER) -> FLAG:
    return [port] >= 1 and [port] <= 65535

# Formats a `host:port` endpoint string.
# @pure
task net_format_addr(host: TEXT, port: NUMBER) -> TEXT:
    return "[host]:[port]"

test "net endpoint helpers and must_close lifecycle":
    assert call net_valid_port(8080) is true
    assert call net_valid_port(0) is false
    assert_eq(call net_format_addr("127.0.0.1", 8080), "127.0.0.1:8080")
    conn: call net_open("127.0.0.1", 8080)
    defer call net_close([conn])
    assert_eq([conn], "127.0.0.1:8080")
