# std/utf8.chs — Zero-allocation UTF-8 validation, boundary checks, and codepoint decoding.

#[derive(Debug, Eq, Clone)]
enum Utf8Err:
    INVALID_BYTE
    OVERLONG
    SURROGATE
    TRUNCATED
    NOT_CHAR_BOUNDARY
    OUT_OF_BOUNDS

# Returns true if `b` is a UTF-8 continuation byte (0x80..0xBF).
# @pure
task utf8_is_cont(b: NUMBER) -> FLAG:
    return [b] >= 128 and [b] <= 191

# Returns the expected byte width (1..4) of a UTF-8 sequence from its leading byte,
# or 0 if `b0` is invalid as a leading byte.
# @pure
task utf8_char_width(b0: NUMBER) -> NUMBER:
    if [b0] >= 0 and [b0] <= 127:
        return 1
    if [b0] >= 194 and [b0] <= 223:
        return 2
    if [b0] >= 224 and [b0] <= 239:
        return 3
    if [b0] >= 240 and [b0] <= 244:
        return 4
    return 0

# Validates that `s` is well-formed UTF-8 (rejecting overlong encodings and surrogates).
# @pure
task utf8_is_valid(s: SLICE) -> FLAG:
    calc n = count of [s]
    mut i: 0
    repeat [n] times:
        if [i] >= [n]:
            break
        calc res = call utf8_next_codepoint([s], [i])
        if not [res].is_ok():
            return false
        calc b0 = call byte_at([s], [i])
        calc w = call utf8_char_width([b0])
        i += [w]
    return true

# Returns true if `idx` lies on a UTF-8 character boundary in `s`.
# @pure
task utf8_is_char_boundary(s: SLICE, idx: NUMBER) -> FLAG:
    calc n = count of [s]
    if [idx] < 0 or [idx] > [n]:
        return false
    if [idx] is 0 or ([idx] >= [n] and [idx] <= [n]):
        return true
    calc b = call byte_at([s], [idx])
    return not call utf8_is_cont([b])

# Zero-copy slice `s[start..end]` checked against UTF-8 character boundaries.
# @pure
task utf8_slice_checked(s: SLICE, start: NUMBER, end: NUMBER) -> Result<SLICE, Utf8Err>:
    calc n = count of [s]
    if [start] < 0 or [end] < [start] or [end] > [n]:
        return Err(Utf8Err.OUT_OF_BOUNDS)
    if not call utf8_is_char_boundary([s], [start]):
        return Err(Utf8Err.NOT_CHAR_BOUNDARY)
    if not call utf8_is_char_boundary([s], [end]):
        return Err(Utf8Err.NOT_CHAR_BOUNDARY)
    return Ok([s][[start]..[end]])

# Decodes the Unicode scalar value at byte `offset` in `s`.
# @pure
task utf8_next_codepoint(s: SLICE, offset: NUMBER) -> Result<NUMBER, Utf8Err>:
    calc n = count of [s]
    if [offset] < 0 or [offset] >= [n]:
        return Err(Utf8Err.OUT_OF_BOUNDS)
    calc b0 = call byte_at([s], [offset])
    calc w = call utf8_char_width([b0])
    if [w] is 0:
        return Err(Utf8Err.INVALID_BYTE)
    if [offset] + [w] > [n]:
        return Err(Utf8Err.TRUNCATED)
    if [w] is 1:
        return Ok([b0])
    calc b1 = call byte_at([s], [offset] + 1)
    if not call utf8_is_cont([b1]):
        return Err(Utf8Err.INVALID_BYTE)
    if [w] is 2:
        return Ok(([b0] - 192) * 64 + ([b1] - 128))
    calc b2 = call byte_at([s], [offset] + 2)
    if not call utf8_is_cont([b2]):
        return Err(Utf8Err.INVALID_BYTE)
    if [w] is 3:
        if [b0] is 224 and [b1] < 160:
            return Err(Utf8Err.OVERLONG)
        if [b0] is 237 and [b1] >= 160:
            return Err(Utf8Err.SURROGATE)
        return Ok(([b0] - 224) * 4096 + ([b1] - 128) * 64 + ([b2] - 128))
    calc b3 = call byte_at([s], [offset] + 3)
    if not call utf8_is_cont([b3]):
        return Err(Utf8Err.INVALID_BYTE)
    if [b0] is 240 and [b1] < 144:
        return Err(Utf8Err.OVERLONG)
    if [b0] is 244 and [b1] > 143:
        return Err(Utf8Err.INVALID_BYTE)
    return Ok(([b0] - 240) * 262144 + ([b1] - 128) * 4096 + ([b2] - 128) * 64 + ([b3] - 128))

test "utf8 validation, boundaries, slicing, and multi-byte codepoints":
    assert call utf8_is_valid("hello") is true
    assert call utf8_is_valid("café") is true
    assert call utf8_is_valid("日本語") is true
    assert call utf8_is_valid("a𝄞b") is true
    assert call utf8_is_char_boundary("café", 3) is true
    assert call utf8_is_char_boundary("café", 4) is false
    assert call utf8_is_char_boundary("café", 5) is true
    ok_res: call utf8_slice_checked("café", 0, 3)
    assert [ok_res].is_ok() is true
    bad_res: call utf8_slice_checked("café", 0, 4)
    assert [bad_res].is_ok() is false
    cp1: call utf8_next_codepoint("café", 3)
    assert [cp1].is_ok() is true
    cp4: call utf8_next_codepoint("𝄞", 0)
    assert [cp4].is_ok() is true
