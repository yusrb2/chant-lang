# Tier 3: Systems, Layout & Optimization

This tier covers low-level layout control, C interoperability, and diagnostic tooling.

## 1. Memory Layout Inspection (`chant inspect`)

Inspect enum tag sizes, ZST elimination, and niche layouts directly from the terminal:

```bash
chant inspect script.chs Status
chant inspect script.chs SLICE
chant inspect script.chs "Option<bool>"
```

- Non-`#[repr(C)]` enums auto-shrink to `uint8_t` (`<= 256` variants) or `uint16_t` (`<= 65536`).
- `()` (`Type::Unit`) is a Zero-Sized Type (0 bytes) stripped from C signatures and stack locals.

## 2. Performance Attributes & Numeric Guards

- `#[inline]`, `#[inline(always)]`, `#[inline(never)]`, `#[cold]`, `#[align(N)]`, `#[packed]`.
- `wrapping_add/sub/mul` for modular arithmetic; `checked_add/sub/mul/div` and `--checked-math` for overflow and division-by-zero traps.
- Direct float equality (`[a] == [b]`) emits `[W014]`; use `#[allow(W014)]` only with a documented reason, never `#[allow(all)]` (`[P060]`).

## 3. Debugging & Profiling Generated C

- `chant build --emit-c=out.c --timings script.chs`: outputs readable C99 with `#line` directives and per-stage millisecond timings.
- `chant inspect --c script.chs <fn_name>`: extracts and prints the generated C definition for a single `task` or `main`.
- `chant fix --dry-run script.chs`: previews deterministic mechanical diffs (`mut` / dead `mut`).
- `chant run --sanitize script.chs`: compiles and executes with `-Wall -Wextra -Werror -fsanitize=address,undefined`.
- `chant run --trace-mem script.chs`: prints `[chant:trace-mem]` arena allocation, peak bytes, and `arena_reset` counts to `stderr` (0 byte overhead without `--trace-mem`).
- `chant bench script.chs [--filter <substr>]`: runs embedded `bench "name":` blocks using `black_box(x)` and reports `ns/op`, `allocs/op`, and `bytes/op`.
- `chant test script.chs [--filter <substr>]`: runs inline `test "desc":` blocks with `assert` and `assert_eq(actual, expected)` (excluded from `chant build --release`).
- Generic `task<T>` and static `contract`: compile-time monomorphization to concrete C functions (`<task>__<Type>`) with zero vtables, zero boxing, and zero runtime dispatch overhead.
- Packages (`chant.toml`, `chant.lock`, `chant vendor`): deterministic Git/path dependency management with SHA-256 tree checksums.
- Incremental per-module object cache (`.chant-cache/obj/`): multi-module `chant build` compiles each module to a content/signature-hashed `.o` and reports `modules: X compiled, Y cached` under `--timings`.
- Error composition (`Result<T, E>`, `Ok`, `Err`, `.map_err(...)`, `?`): explicit, zero-heap tagged-union propagation integrated with `defer` and `#[must_close]`.
- Closed built-in derives (`#[derive(Debug, Eq, Clone)]`): static `.debug()`, `.eq()`, and `.clone()` on `enum` without general macros.
- Explicit heterogeneous collections (`examples/heterogeneous_dispatch.chs`):
  1. Closed `enum` tagged dispatch (`match` over variants) for full exhaustiveness checking and static C `switch` inlining.
  2. Explicit function-pointer structs (`typedef struct { void (*call)(void *); }`) at the C FFI boundary when dynamic registration is required.
- Demand-paged `Arena` & `stdio` bypass (`runtime/chant_compat.h`, `runtime/chant_runtime.h`):
  - Basic `show` and `stop` emit directly via `write()`/`WriteFile` with a 1024-byte stack buffer, avoiding `stdio` locking on simple binaries.
  - `ChantArena` / `ChantBumpArena` allocate 4 KB-aligned pages via `mmap` / `VirtualAlloc` with zero initial `memset` (demand paging), and `call arena_trim()` / `chant_bump_trim()` return idle pages to the OS (`madvise(MADV_DONTNEED)` / `VirtualAlloc(..., MEM_RESET)`).
  - In `--sanitize` builds, `Arena` inserts 16-byte ASan redzones and poisons unused/reset regions (`CHANT_ASAN_POISON` / `CHANT_ASAN_UNPOISON`), compiling out to 0 bytes in `--release`.
- Stack `BufWriter` (`stdlib/std/io.chs`): 4096-byte buffered fd writer (`io_stdout_writer`, `io_write_str`, `io_flush`, `defer call io_close([w])`) for high-throughput output without `stdio`.
- Static musl & symbol control:
  - Pass `--libc=musl` (or `--musl`) to `chant build` / `chant run` for static musl binaries.
  - `--release` preserves basic symbols by default for profiling/stack traces; pass `--strip` for minimal size or `--split-debuginfo` to emit `<binary>.debug` via `objcopy`.
