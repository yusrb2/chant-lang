# std/os.chs — Standard OS environment, path, and safe subprocess helpers.
# Uses shell-free `capture exec [...]` to prevent command injection ([E006]).

# Reads environment variable `HOME` or returns `fallback` if unset.
task os_home(fallback: TEXT) -> TEXT:
    env "HOME" or [fallback] -> home_dir
    return [home_dir]

# Reads environment variable `PATH` or returns `fallback` if unset.
task os_path_env(fallback: TEXT) -> TEXT:
    env "PATH" or [fallback] -> path_val
    return [path_val]

# Returns true if `file_path` exists on disk.
task os_exists(file_path: TEXT) -> FLAG:
    if [file_path] exists:
        return true
    return false

# Returns the current working directory via shell-free `pwd`.
task os_cwd() -> TEXT:
    capture exec ["pwd"] -> out or:
        return ""
    return trim [out]

# Returns the native path separator (`\` on Windows, `/` on POSIX).
# @pure
task os_path_sep() -> TEXT:
    if os is "windows":
        return "\\"
    return "/"

# Joins `dir` and `file` handling both `/` and `\` separators across POSIX and Windows.
# @pure
task os_join_path(dir: TEXT, file: TEXT) -> TEXT:
    if [dir] is "":
        return [file]
    if [dir] ends with "/" or [dir] ends with "\\":
        return "[dir][file]"
    calc sep = call os_path_sep()
    return "[dir][sep][file]"

test "os_join_path and os_exists":
    assert_eq(call os_join_path("/tmp", "app.log"), "/tmp/app.log")
    assert_eq(call os_join_path("/tmp/", "app.log"), "/tmp/app.log")
    assert_eq(call os_join_path("C:\\logs\\", "app.log"), "C:\\logs\\app.log")
    assert_eq(call os_join_path("", "app.log"), "app.log")
    assert call os_exists("Cargo.toml") is true
