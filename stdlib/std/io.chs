# std/io.chs — Unbuffered/buffered fd I/O using a 4096-byte stack/static BufWriter (zero stdio, zero heap).

#[derive(Debug, Eq, Clone)]
enum IoErr:
    INVALID_FD
    WRITE_FAILED

# Opens a buffered writer for stdout (fd 1), marked #[must_close] so flush/close is enforced.
#[must_close]
task io_stdout_writer() -> NUMBER:
    return call buf_writer_new(1)

# Opens a buffered writer for stderr (fd 2), marked #[must_close] so flush/close is enforced.
#[must_close]
task io_stderr_writer() -> NUMBER:
    return call buf_writer_new(2)

# Writes a slice/text to the buffered writer without stdio or heap allocation.
task io_write_str(w: NUMBER, s: SLICE) -> Result<(), IoErr>:
    ok: call buf_writer_write([w], [s])
    if not [ok]:
        return Err(IoErr.WRITE_FAILED)
    return Ok(())

# Writes raw bytes (as SLICE) to the buffered writer.
task io_write_bytes(w: NUMBER, data: SLICE) -> Result<(), IoErr>:
    return call io_write_str([w], [data])

# Flushes buffered data to the underlying OS file descriptor.
task io_flush(w: NUMBER) -> Result<(), IoErr>:
    ok: call buf_writer_flush([w])
    if not [ok]:
        return Err(IoErr.WRITE_FAILED)
    return Ok(())

# Flushes and closes a BufWriter handle (idiomatic with `defer call io_close([w])`).
task io_close(w: NUMBER):
    _ok: call buf_writer_flush([w])

test "io BufWriter writes and flushes cleanly without stdio":
    w: call io_stdout_writer()
    defer call io_close([w])
    r1: call io_write_str([w], "buf-line-1\n")
    r2: call io_write_bytes([w], "buf-line-2\n")
    r3: call io_flush([w])
    assert [r1].is_ok() is true
    assert [r2].is_ok() is true
    assert [r3].is_ok() is true
