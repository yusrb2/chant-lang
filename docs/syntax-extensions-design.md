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

9. **Memory Representation, Dead-Work Elimination & Resource Discipline**
   - **String Literal Interning (`.rodata` Deduplication):** `c_backend.rs` collects `IrValue::ConstText` literals appearing 2 or more times and emits shared `static const char __chant_str_N[]` constants, eliminating duplicate `.rodata` entries.
   - **Compile-Time `[pure]` Call Folding:** `ir_opt.rs` runs a bounded (256-step) evaluator for `IrOp::Call` targeting pure tasks with scalar constant arguments, folding results directly into `IrValue` constants before dead-task elimination.
   - **`#[must_close]` Handle Tracking (`[W013]`):** `#[must_close]` on `task` declarations tracks returned handle variables across local scope; emits `[W013]` if dropped without passing to `close`/`destroy`/`free` (including via `defer`) or moving out via `return`.
   - **Static Guardrails (`[W008]`–`[W012]`):**
     - `[W008]` Loop-Invariant Allocation: warns when `arena_create` / `chant_bump_create` / `arena_new` is called inside a loop body.
     - `[W009]` Dead Store: warns when a `mut` variable is overwritten in straight-line code before being read.
     - `[W010]` Dead Pure Call: warns when a pure `task` is invoked as a statement (`call`/`do`) with its result discarded.
     - `[W011]` Unbounded Self-Recursion: warns when a `task` calls itself unconditionally before any `if`/`match`/`let ... else`/`return` base case.
     - `[W012]` Stack Frame Budget Guard: `checker::analyze_stack_frame_budget` warns when static local frame allocation exceeds 65,536 bytes (64 KiB).

10. **Zero-Overhead Codegen, Move Semantics, Definite Assignment & Numeric Guards**
    - **Zero-Sized Types (ZST) Elimination:** `Type::Unit` (`()`) occupies 0 bytes in generated C (`void` returns, no stack locals, ZST parameters stripped from C task signatures/call sites), and `ast::eliminate_zst_fields` filters 0-byte fields from non-`#[repr(C)]` struct layouts.
    - **Auto-Shrink Enum Tags:** Non-`#[repr(C)]` enums emit `typedef uint8_t chant_enum_<Name>;` for `<= 256` variants, `uint16_t` for `<= 65536`, and `uint32_t` otherwise.
    - **Move-by-Default Ownership (`#[move_only]` / `#[must_close]`, `[E018]`):** Values returned from `#[move_only]` or `#[must_close]` tasks transfer ownership on assignment or by-value call (clearing `#[must_close]` on the moved source to prevent double-close). Reading a moved variable emits `[E018]`; `.clone()` creates an explicit copy.
    - **Jump-Table `match` & Self-Tail-Call Lowering:** Dense `match` on integers/enums lowers to C `switch`; tail-recursive `return self_task(...)` without active `defer`s lowers to temporary arg evaluation + parameter updates + `goto __chant_tail_start;` ($O(1)$ stack).
    - **Definite Assignment Analysis (`[E019]`):** Local declarations `x: TYPE` / `mut x: TYPE` without an initial value are tracked across `if`/`else` branches (`Uninit` / `MaybeInit` / `Init`). Reading an uninitialized/possibly-uninitialized variable emits `[E019]`; assigning once to an immutable `Uninit` variable is allowed, while a second assignment emits `[E002]`.
    - **Numeric Guards (`[W014]`, Div-by-Zero Trap, `checked_div`):** Direct `==`/`!=` comparisons on `NUMBER` (`double`) emit `[W014]` (error under `--strict`). Division `/` and modulo `%` emit `chant_div_guard` / `chant_mod_guard` with `file:line` panic on `0` in debug/`chant test`/`--checked-math` mode (inlined away under `-DCHANT_FAST_MATH`). `checked_div(a, b)` provides explicit checked division (trapping on `0`; `Option<NUMBER>` return awaits generic `Option<T>`).
    - **Buffer-Reuse Idiom (`read_into`):** For low-RAM I/O APIs, prefer caller-owned buffer reuse (`read_into(mut buf: []u8) -> Result<usize, Err>` once slice views/Result land, or `ChantBumpArena` + `arena_reset` per request) over allocating a fresh `TEXT` buffer per read.

11. **Staged Lowering Pipeline, Diagnostics & Regression Infrastructure**
    - **4-Stage Lowering Pipeline:**
      1. *Static AST Analysis* (`compile_frontend` -> `checker::check`): types, `[pure]`, definite assignment (`[E019]`), move semantics (`[E018]`), `#[must_close]` (`[W013]`), and strict lints (`[W001]`–`[W014]`).
      2. *Control-Flow Desugaring & Cleanup Materialization* (`ir::lower_to_ir`): lowers `if let`, `let ... else`, UFCS, and `defer` into explicit IR.
      3. *IR Optimization* (`ir_opt::optimize_ir`): constant/`[pure]` folding, CSE, DCE, and dead-task elimination.
      4. *Layout & C Codegen* (`c_backend::emit_c`): ZST elimination, auto-shrunk enum tags, string interning, jump-table `switch`, and tail-call `goto` (skipped when `defer`s are active).
    - **Hard Errors vs. Strict Lints & `chant explain`:** Hard errors (`E001`–`E019`) always fail compilation; strict lints (`W001`–`W014`) warn by default and fail under `chant check --strict`. Every diagnostic renders 3-part output (*What* + `file:line:col`, *Why* via `Reason:`, *Fix* via `How to fix:`) and supports `chant explain <CODE>`.
    - **Verification Matrix:** `crates/chant_cli/tests/interaction.rs` and `make test-san` run feature-interaction scenarios with `-Wall -Wextra -Werror` and `-fsanitize=address,undefined`, alongside golden snapshot tests for diagnostics and C output.

12. **Debuggability, Anti-Alert Fatigue, Compile-Time Budget & Portability**
    - **Debuggability (`#line` & `--emit-c`):** `chant build --emit-c[=<path>]` writes human-readable C99 with `#line <line> "<file.chs>"` directives (escaped paths) and transformation markers (`/* tail-call loop */`, `/* ZST () parameters eliminated */`, `/* auto-shrunk enum tag */`).
    - **Scoped Lint Suppression (`#[allow(W00X)]`):** `#[allow(W001, W014)]` on `task` declarations suppresses specific `W001`–`W030` strict lints within that task scope; `#[allow(all)]` and `#[allow(E...)]` are rejected (`[P060]`).
    - **Compile-Time Budget (`--timings` & Fuel Limit):** `chant build --timings` reports per-stage millisecond timings (Lexer, Parser, Type & Safety Analysis, Staged Lowering / IR, C Codegen, C Compiler, Total). `ir_opt` bounds `[pure]` constant folding with `MAX_CONST_EVAL_STEPS = 10_000` and `MAX_CONST_EVAL_DEPTH = 64`.
    - **Portability (`runtime/chant_compat.h`), Differential & Fuzz Testing:** Compiler extensions (`CHANT_LIKELY`, `CHANT_UNLIKELY`, `CHANT_RESTRICT`, `CHANT_ADD_OVERFLOW`, etc.) are isolated in `runtime/chant_compat.h` with C11 fallbacks; `make test-diff` checks `--debug` vs `--release` equivalence; `fuzz_lexer_and_parser_never_panic_or_hang` runs 2,000+ mutated `.chs` inputs.

---

## Remaining Design Specifications (Requires Type-System Expansion)

### A. `Option<T>` / `Result<T, E>`, Niche Optimization, `?`, and Optional Chaining (`?.`)
- **Prerequisite:** Introduce parameterized `Option<T>` (`Some(v)` / `None`) and `Result<T, E>` (`Ok(v)` / `Err(e)`) in `ast::Type` plus C tagged-union codegen (`typedef struct { bool is_some; T val; }`).
- **Niche Optimization (Zero-Tag Overhead):**
  - `Option<FLAG>` (`Option<bool>`): represented as a single `uint8_t` (`0` = `false`, `1` = `true`, `2` = `None`) with zero extra tag byte or struct padding.
  - `Option<SLICE>` / `Option<Ptr>`: represented directly as `ChantSlice { ptr, len }` where `ptr == NULL` encodes `None` (zero extra tag field; `sizeof(Option<Slice>) == sizeof(ChantSlice)`).
- **Optional Chaining (`?.`):** Restricted to `Option<T>`; short-circuits to `None` without evaluating the RHS (`Option<U>`), never swallowing `Result` errors.
- **Error Propagation (`?`):** Postfix `expr?` on `Result<T, E>` inside a compatible `Result` task, running active `defer` cleanups before `return Err(e)`.

### B. Fixed-Size Stack Array (`[T; N]`) & Slice View (`[]T`)
- **Prerequisite:** Introduce `Type::FixedArray(Box<Type>, usize)` with compile-time constant length `N` and `Type::SliceView(Box<Type>)` (`ptr + len`) in `ast.rs`, `checker.rs`, and `c_backend.rs` (`T arr[N]`) with bounds checks and `[W006]` dangling-slice compatibility.

### C. Struct Shorthand & Struct Update (`Type { a, b }`, `Type { ..base, field: val }`)
- **Prerequisite:** Introduce `struct` declarations (`Type::Struct(u16)`), field definitions, and C struct emission in `c_backend.rs`.
