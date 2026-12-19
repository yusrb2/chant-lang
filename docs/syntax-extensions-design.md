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

5. **F-String Interpolation (`f"..."`)**
   - Lexer/Parser: `TokenKind::FStr` + `parse_f_interpolation` parses `{expr}` and escapes `{{` / `}}` into `ExprKind::FStr`.
   - Checker & Purity: Validates formattable types (`TEXT`, `NUMBER`, `FLAG`, `SLICE`, `ENUM`) and enforces `[E014]` purity on `{expr}` inside `[pure]` tasks.
   - Codegen: Lowers directly to `IrOp::Interpolate` with zero runtime format-string parser.

6. **Compile-Time Asset Embedding (`@embed_str` & `@embed_bytes`)**
   - Parser/Loader/Checker: Resolves relative paths from the `.chs` source file, blocks path traversal outside the project root (`[E017]`), and validates UTF-8 at compile time for `@embed_str`.
   - Codegen: Emits `static const unsigned char _chant_asset_N[]` + `ChantSlice { ptr, len }` with zero runtime disk I/O.

7. **Pure Compile-Time Constants (`const`)**
   - Parser/Checker: `const name: [TYPE =] expr` validates that all referenced values are `const` and any called `task` is pure (`[E016]` otherwise), leveraging `ir_opt` constant folding.

8. **Compiler & C Backend Performance Optimizations**
   - **Branch Hints:** Portable `CHANT_LIKELY(x)` / `CHANT_UNLIKELY(x)` (`__builtin_expect`) emitted in C prelude and applied to bounds clamping (`chant_slice_range`) and assertion/error branches.
   - **Function Attributes:** `#[inline]`, `#[inline(always)]`, `#[inline(never)]`, and `#[cold]` on `task` declarations emit `inline`, `CHANT_ALWAYS_INLINE`, `CHANT_NOINLINE`, and `CHANT_COLD`, with `CHANT_COLD` applied to `chant_stop`.
   - **Pure Qualifiers:** `[pure]` tasks emit `const ChantSlice` on read-only slice parameters and `const char * CHANT_RESTRICT` on non-aliasing single-pointer `TEXT` parameters.
   - **Runtime Header (`runtime/chant_runtime.h`):** Provides `ChantBumpArena` ($O(1)$ bump allocation and $O(1)$ reset for CGI requests and scratch JSON parsing) and `ChantShortStr` (23-byte inline SSO stack buffer preserving `ChantSlice` ABI).
   - **Layout Validation & Padding Analyzer:** `#[align(N)]` validates positive power-of-two integer alignments (`[P059]` otherwise); `#[packed]` is parsed and reserved for `struct` declarations; `ast::analyze_struct_padding` computes field alignment/padding and emits `[W007]` when reordering saves >= 8 bytes or > 25%.
   - **Bounds-Check Elimination (BCE):** `each ch in [slice]:` caches `slice.len` before the loop and indexes `slice.ptr[i]` directly without per-iteration bounds checks, while `s[a..b]` retains `CHANT_UNLIKELY` bounds clamping.
   - **Checked & Wrapping Integer Math:** Built-in `[pure]` intrinsics `wrapping_add/sub/mul` (64-bit wrap-around) and `checked_add/sub/mul` (overflow trap via `__builtin_*_overflow` in debug/`chant test`/`--checked-math`, fast path in `--release`).
   - **Active Guardrails:** `[E002]` (immutable-by-default), `[E001]` (no implicit type coercion), `[E008]`/`[W005]` (same-scope redeclaration error & cross-scope shadowing warning), `[E005]` (max nesting depth 3), and `[E004]` (mandatory error guards).

---

## Remaining Design Specifications (Requires Type-System Expansion)

### A. `Option<T>` / `Result<T, E>`, `?`, and Optional Chaining (`?.`)
- **Prerequisite:** Introduce parameterized `Option<T>` (`Some(v)` / `None`) and `Result<T, E>` (`Ok(v)` / `Err(e)`) in `ast::Type` plus C tagged-union codegen (`typedef struct { bool is_some; T val; }`).
- **Optional Chaining (`?.`):** Restricted to `Option<T>`; short-circuits to `None` without evaluating the RHS (`Option<U>`), never swallowing `Result` errors.
- **Error Propagation (`?`):** Postfix `expr?` on `Result<T, E>` inside a compatible `Result` task, running active `defer` cleanups before `return Err(e)`.

### B. Fixed-Size Stack Array (`[T; N]`) & Slice View (`[]T`)
- **Prerequisite:** Introduce `Type::FixedArray(Box<Type>, usize)` with compile-time constant length `N` and `Type::SliceView(Box<Type>)` (`ptr + len`) in `ast.rs`, `checker.rs`, and `c_backend.rs` (`T arr[N]`) with bounds checks and `[W006]` dangling-slice compatibility.

### C. Struct Shorthand & Struct Update (`Type { a, b }`, `Type { ..base, field: val }`)
- **Prerequisite:** Introduce `struct` declarations (`Type::Struct(u16)`), field definitions, and C struct emission in `c_backend.rs`.
