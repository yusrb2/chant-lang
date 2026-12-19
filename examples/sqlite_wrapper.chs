# sqlite_wrapper.chs — Resource-safe wrapper pattern using #[must_close] + `defer`.
# Note: Raw C `extern` FFI (e.g. `sqlite3_open` from `libsqlite3`) is not yet in `ast::Type`;
# this example demonstrates the idiomatic Chant wrapper contract using `#[must_close]`,
# `defer`, and shell-free `capture exec ["sqlite3", ...]`.

#[must_close]
task sqlite_open(db_path: TEXT) -> TEXT:
    if [db_path] is "":
        return ""
    return [db_path]

task sqlite_close(handle: TEXT):
    if [handle] is "":
        return

task sqlite_exec(handle: TEXT, sql: TEXT) -> FLAG:
    if [handle] is "" or [sql] is "":
        return false
    capture exec ["sqlite3", [handle], [sql]] -> _out or:
        return false
    return true

task run_demo():
    db: call sqlite_open(":memory:")
    defer call sqlite_close([db])
    if [db] is "":
        stop "failed to open sqlite handle"
    show "Opened SQLite handle: [db]"

test "sqlite_open must_close with defer":
    db: call sqlite_open(":memory:")
    defer call sqlite_close([db])
    assert_eq([db], ":memory:")

call run_demo()
