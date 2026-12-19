# Changelog

## Unreleased

### Build System & Tooling
- Preserved basic symbols by default on `--release` for production stack traces/profiling; added explicit `--strip` and `--split-debuginfo` (`<binary>.debug` via `objcopy`).
- Added per-module separate C compilation (`chant_shared.h` + module `.c` -> `.o` in `.chant-cache/obj/`) with deterministic content/signature hashing and `--timings` reporting (`modules: X compiled, Y cached`).
- Added `--libc=glibc | --libc=musl` flag on `chant build` and `chant run` with `musl-gcc` / `clang` target detection and 3-part `[E012]` diagnostics.

### Runtime & Memory Efficiency
- Added ASan manual poisoning & 16-byte redzones (`CHANT_ASAN_POISON` / `CHANT_ASAN_UNPOISON`) to `ChantArena` and `ChantBumpArena` under `--sanitize` (0-byte overhead in normal/`--release` builds).
- Added 4096-byte stack `ChantBufWriter` (`stdlib/std/io.chs`) for high-throughput unbuffered-fd batch output without `stdio`.
- Bypassed `stdio` (`printf`/`fwrite`/`puts`) for standard `show` and `chant_stop` using `chant_write_fd` (`write()`/`WriteFile`) with a 1024-byte stack buffer.
- Switched `ChantArena` and `ChantBumpArena` from `malloc`/`free` to demand-paged `mmap`/`VirtualAlloc` without initial `memset`, and added `call arena_trim()` / `chant_bump_trim()` (`madvise(MADV_DONTNEED)` / `VirtualAlloc(..., MEM_RESET)`).
- Hardened `CHANT_COLD` to `__attribute__((cold, noinline))` on panic/stop handlers alongside `-ffunction-sections -fdata-sections -Wl,--gc-sections` on `--release`.

### Language & Compiler
- Added `Result<T, E>`, `Ok(...)`, `Err(...)`, `.is_ok()`, `.map_err(Enum.Variant | task)`, and `?` propagation with zero-heap C tagged-union lowering and `defer`/`#[must_close]` cleanup integration.
- Added closed built-in `#[derive(Debug, Eq, Clone)]` for `enum` declarations (`.debug()`, `.eq()`, `.clone()`), rejecting unknown derive traits and non-cloneable handles.
- Added zero-copy `byte_at(slice, index)` intrinsic for pure byte-level inspection.

### Standard Library & Portability
- Added `stdlib/std/utf8.chs` (`utf8_is_valid`, `utf8_is_char_boundary`, `utf8_slice_checked`, `utf8_next_codepoint`) with strict overlong/surrogate rejection and zero heap allocation.
- Hardened `runtime/chant_compat.h` with `_MSC_VER` compiler guards and `#ifdef _WIN32` Winsock socket portability (`chant_socket_t`, `chant_net_init`, `chant_net_cleanup`, `chant_socket_close`).
- Updated `stdlib/std/os.chs` (`os_path_sep`, `os_join_path` for `/` and `\`) and `stdlib/std/net.chs`.
- Added `examples/heterogeneous_dispatch.chs` documenting closed `enum` dispatch without vtables.
