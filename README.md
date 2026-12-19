# Chant

Chant (`.chs`) is a compiled scripting language written in Rust (`1.1.0`) that transpiles source files to C and builds standalone native 64-bit ELF binaries. It targets systems automation, command-line utilities, and lightweight backend services where explicit control flow, static taint checking, and minimal runtime overhead are required.

---

## Design Principles

- **Explicit Control Flow:** Variables are immutable by default, type conversions (`to number`) are explicit, failure paths require `or` handlers, and nesting depth is bounded to 3 levels (`[E005]`).
- **Native C Compilation:** Checked ASTs lower to Typed Chant IR (`ir` / `ir_opt`) and compile to native binaries via the system C compiler, eliminating VM or interpreter startup overhead.
- **Deterministic Tooling:** Formatting, strict static checking, `# @pure` enforcement (`[E014]`), security auditing, embedded unit testing (`--sanitize`), and incremental build caching (`$XDG_CACHE_HOME/chant`) are integrated into the `chant` CLI.
- **Zero-Copy C Interop:** Read-only `SLICE` views map directly to `ChantSlice { const char *ptr; size_t len; }` in generated C without `malloc()` or `strdup()` allocations.

---

## Project Layout

| Directory / File | Description |
| :--- | :--- |
| `crates/chant_cli/` | CLI entrypoint (`build`, `check`, `doc`, `fmt`, `inspect`, `run`, `test`, `watch`, `lsp`). |
| `crates/chant_core/` | Lexer, parser, AST, type checker, taint analyzer, IR, and diagnostics. |
| `crates/chant_codegen/` | C backend code generator (`c_backend.rs`) and Rust inspection emitter (`rust_peek.rs`). |
| `examples/` | Reference `.chs` programs and CLI utility examples. |
| `stdlib/` | Built-in standard modules (`std/time`, `std/os`, `std/net`). |
| `docs/` | Language specification ([LANGUAGE.md](docs/LANGUAGE.md)). |
| `scripts/` | Benchmark and maintenance scripts (`bench.sh`). |
| `Makefile` | Common build, script check, and benchmark targets. |
| `install.sh` | Local release installer (`~/.local/bin/chant`). |

---

## Prerequisites

- **Rust toolchain** (stable, edition 2021) to build the compiler from source.
- **C compiler** (`gcc` or `clang`) and `libc`/`glibc` headers (plus `musl-gcc` optionally for `--musl`).
- **POSIX environment** (Linux x86_64/arm64).

---

## Installation

Build and install the stripped release binary to `~/.local/bin/chant`:

```bash
git clone https://github.com/yusrb2/chant-chs.git
cd chant-chs
./install.sh
```

Alternatively, build directly with Cargo:

```bash
cargo build --release --bin chant
```

---

## CLI Reference

| Command | Description |
| :--- | :--- |
| `chant new <file.chs> [--full]` | Scaffold a starter Chant script. |
| `chant check [--strict] [--audit] <file.chs>` | Validate syntax, types, `# @pure` rules (`[E014]`), or print taint/effect audit. |
| `chant doc <file.chs> [--out <file.md>]` | Generate Markdown documentation from `#` comments and signatures. |
| `chant inspect [--map] <file.chs>` | Inspect inferred types, mutability, `[pure]`/`[effect]` status, and language mappings. |
| `chant build <file.chs> [OPTIONS] [-o <out>]` | Compile to native ELF (`--release`, `--size`, `--debug`, `--native`, `--musl`, `--static`, `--no-cache`, `--stats`). |
| `chant run <file.chs> [--dry-run\|--no-cache\|--sanitize]` | Compile and execute a script via temporary binary cache. |
| `chant test [--sanitize] [--no-cache] <file.chs>` | Run embedded `test "..."` / `assert` blocks (with optional ASan/UBSan). |
| `chant explain <CODE>` | Show explanation and examples for a diagnostic code (e.g. `E002`, `E014`, `W001`). |
| `chant -e, --eval '<code; ...>'` | Execute an inline Chant snippet. |
| `chant peek <file.chs> --to rust\|ir [--raw]` | Inspect lowered/optimized IR or side-by-side Rust output. |
| `chant fmt [--check] <file.chs>...` | Format `.chs` files to canonical 4-space style. |
| `chant watch <file.chs> [--check-only]` | Poll file changes and re-run check/execution on save. |
| `chant lsp` | Start the JSON-RPC Language Server Protocol process on stdio. |
| `chant fix [--dry-run] <file.chs>` | Preview or apply mechanical diff-based fixes (`mut`, dead `mut`). |
| `chant bench <file.chs> [--filter <substr>]` | Run embedded `bench "..."` blocks with `ns/op`, `allocs/op`, `bytes/op`. |
| `chant run --trace-mem <file.chs>` | Print `[chant:trace-mem]` allocation & arena reset summary to `stderr`. |
| `chant inspect --c <file.chs> <fn>` | Print generated C code for a single function. |
| `chant learn [status\|verify\|hint]` | Run the 10 built-in interactive guardrail exercises. |

---

## Learning Path (3-Tier Mental Model)

1. [Tier 1: Daily Core Syntax](./docs/learn/01_tier1_core.md) — `mut`, types, `enum`, `match`, `task`, slices.
2. [Tier 2: Memory & Resource Discipline](./docs/learn/02_tier2_memory_discipline.md) — `defer`, move semantics, `#[must_close]`, `[pure]`.
3. [Tier 3: Systems, Layout & Optimization](./docs/learn/03_tier3_systems_optimization.md) — `chant inspect`, `--emit-c`, `--timings`, sanitizers.

---

## Verification

Run the compiler test suite and benchmark script:

```bash
cargo test
./scripts/bench.sh
```

---

## Related Projects

- [chs-fwww](https://github.com/yusrb2/chs-fwww) — Low-magic SSR and HTTP API foundation for Chant with `epoll`, per-request arena allocation, and `writev()`.

---

## License

Licensed under the GNU General Public License v3.0. See [LICENSE](./LICENSE).
