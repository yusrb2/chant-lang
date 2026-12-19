# Syntax Extensions & Type-System Roadmap

## Implemented in Compiler

1. **Zero-Copy Slice Ranges (`s[a..b]`, `s[a..]`, `s[..b]`, `s[..]`)**
   - Lexer: `..` (`TokenKind::DotDot`).
   - Parser/AST: `ExprKind::SliceRange { target, start, end }`.
   - Checker: Requires `TEXT` or `SLICE` target and `NUMBER` bounds; returns `SLICE`, propagates taint, and preserves `[W006]` dangling-slice diagnostics.
   - Codegen: Lowers to `chant_slice_range` (`ChantSlice { ptr, len }`) with clamped bounds and zero heap allocation.

2. **Labeled Loops (`label: each ...`, `label: repeat ...`, `break label`, `skip label`)**
   - Parser/AST: Optional `label:` prefix on `Each`, `EachFileLine`, and `Repeat`, and optional `label` target on `Break` and `Skip` (with `continue` accepted as an alias for `skip`).
   - Checker: Validates that the referenced label encloses the `break`/`skip` (`[E009]` otherwise).
   - Codegen: Lowers to unique C `goto` labels while unwinding any intermediate `EachFileLine` stream cleanups and loop arena marks.

3. **Explicit Cleanup (`defer <stmt>` / `defer:`)**
   - Parser/AST: `StmtKind::Defer { body }`.
   - Checker & Purity: Enforces `[E014]` purity rules inside `[pure]` tasks.
   - Codegen: Executes deferred statements in LIFO order before every `return` (after computing the return value) and at function/main exit.

4. **Guard Pattern Matching (`if let` and `let ... else:`)**
   - Uses Chant's indentation blocks (`:`) and existing `MatchPattern` (`Enum.Variant`, number, string).
   - `if let <Pattern> = <expr>:` (with optional `else:`) lowers directly to `StmtKind::Match`.
   - `let <Pattern> = <expr> else:` enforces a diverging `else` block (`[E015]` if it can fall through) and lowers to `IrInstr::Match`.

---

## Remaining Design Specifications (Requires Type-System Expansion)

### A. Explicit Error Propagation (`?` on `Result<T, E>`)
- **Prerequisite:** Introduce parameterized `Result<T, E>` (or payload-carrying 2-variant `enum`) in `ast::Type` and C tagged-union codegen (`typedef struct { bool is_ok; union { T ok; E err; }; }`).
- **Type Checker:** Postfix `expr?` requires `Result<T, E>` operand and compatible enclosing `task` return type `Result<_, E>`; compatible with `[pure]`.
- **Codegen:** Desugars to an explicit `Ok`/`Err` check that runs active `defer` cleanups and returns `Err(e)` on failure.

### B. Struct Shorthand & Struct Update (`Type { a, b }`, `Type { ..base, field: val }`)
- **Prerequisite:** Introduce `struct` declarations (`Type::Struct(u16)`), field definitions, and C struct emission in `c_backend.rs`.
- **Type Checker:** Validate that `base` matches the target `struct` type, all fields are initialized, and no field name is duplicated.
