# Explicit Error Propagation Design (`try` / `?`)

## Status
Design proposal only (not yet implemented in `chant-lang` 1.1.x).

## Why Not Yet Implemented
Chant's current type system (`crates/chant_core/src/ast.rs`) has a fixed set of concrete types (`TEXT`, `NUMBER`, `FLAG`, `SLICE`, `LIST<T>`, `MAP<TEXT, T>`, `enum`) without generic sum types (`Result<T, E>`). Adding `?` or `try` syntax before `Result<T, E>` exists would either require implicit magic conventions on `MAP<TEXT, TEXT>` keys (violating *low magic*) or partial grammar changes.

## Proposed Future Design
1. **Option A — Built-in `RESULT<T, E>` or Convention-Free `or return` Guard:**
   - Chant already supports explicit `or:` fallback blocks on fallible statements (`read`, `to number`, `get`, `arg`, `env`, `run exec`).
   - Extending `or return [err]` as a single-line guard for `task`s returning `MAP<TEXT, TEXT>` or a future `RESULT` type fits Chant's existing `or stop` / `or skip` grammar without introducing a new operator.
2. **Option B — Postfix `?` on `RESULT<T>`:**
   - Requires introducing `RESULT<T>` with explicit `Ok(v)` / `Err(msg)` variants in `Type` and `c_backend.rs` tagged-struct emission (`{ bool ok; T val; const char *err; }`).
   - `expr?` lowers in `ir.rs` to an explicit `if (!res.ok) return err_res;` early return, preserving zero hidden exceptions and deterministic C99 control flow.
