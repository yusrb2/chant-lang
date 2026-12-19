# Tier 2: Memory & Resource Discipline

This tier explains how Chant achieves predictable stack-first memory behavior without a garbage collector.

## 1. Stack-First & Zero-Copy Slices (`SLICE`)

- `SLICE` (`ChantSlice { ptr, len }`) borrows bytes without copying.
- Returning a `SLICE` backed by a local interpolated buffer triggers `[W006]` (error under `--strict`). Return `TEXT` when ownership must escape the `task`.

## 2. Deterministic Cleanup (`defer`)

```chant
task process():
    h: NUMBER = call open_handle()
    defer call close([h])
    show "[h]"
```

- `defer` statements execute in LIFO order on every exit path (`return`, normal end).
- Self-tail-call `goto` optimization is automatically disabled when `defer` is active so cleanup always runs per frame.

## 3. Move Semantics (`#[move_only]`, `#[must_close]`, `.clone()`)

- Values from `#[must_close]` or `#[move_only]` tasks transfer ownership on assignment or by-value call.
- Reading a moved variable triggers `[E018]` (Use After Move). Call `[val].clone()` explicitly when a duplicate is needed.
- Dropping an unclosed `#[must_close]` handle triggers `[W013]`.

## 4. Purity Boundaries (`[pure]` / `# @pure`)

- Pure tasks have zero side effects (no stdout, file I/O, env/arg reads, or external mutations; `[E014]`).
- Pure calls with constant arguments are folded at compile time (bounded by `MAX_CONST_EVAL_STEPS = 10_000`).

Next: [Tier 3: Systems & Optimization](./03_tier3_systems_optimization.md)
