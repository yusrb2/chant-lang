# Tier 1: Daily Core Syntax

This tier covers the core primitives needed for 80% of daily Chant scripts and CLI utilities.

## 1. Bindings (`immutable` by default vs `mut`)

```chant
name: "chant"
mut count: NUMBER = 0
count += 1
```

- Bindings are immutable by default (`[E002]`). Use `mut` only when reassignment is required.
- Definite assignment (`[E019]`): you may declare `out: NUMBER` without an initial value as long as every control-flow branch assigns `out` before it is read.

## 2. Explicit Types and No Coercion

- `TEXT`, `NUMBER` (IEEE-754 `double`), `FLAG` (`true`/`false`), `SLICE` (`ptr + len`), `LIST<T>`, `MAP<TEXT, T>`, `enum`, and `()` (`UNIT`).
- Chant never performs implicit type coercion (`"5" + 1` fails with `[E001]`). Use `to number [raw] -> [n] or stop "bad number"`.

## 3. Functions (`task`), `enum`, and `match`

```chant
enum Status:
    Ok
    Err

task label(s: Status) -> TEXT:
    match [s]:
        Status.Ok -> return "ok"
        Status.Err -> return "err"
```

- Every `enum` `match` without `_` must handle all variants (`[E013]`).
- Dense `enum` / integer `match` lowers to a C `switch` jump table.

## 4. Loops, Slices, and String Interpolation

- `each item in [list]: ...` and `each line in file "data.txt": ...` (streaming $O(1)$ RAM).
- Zero-copy slices: `sub: SLICE = [text][0..5]`.
- F-string / `[var]` interpolation: `show f"value = {res}"` or `show "value = [res]"`.

### Standard Library Imports (`std/*`)

Import built-in standard modules directly:

```chant
import "std/time"
import "std/os"
import "std/net"
```

Next: [Tier 2: Memory & Resource Discipline](./02_tier2_memory_discipline.md)
