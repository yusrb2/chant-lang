# Chant (`chant-chs`)

**Chant** (`.chs`) is a zero-runtime, minimalist programming language and compiler written in Rust that compiles human-readable scripts into stripped, dependency-free **~14 KB** native Linux C99 binaries.

```chant
# hello.chs
app: "Chant"
ask "Your name:" -> [user] or stop "Name is required"
if [user] is empty -> stop "Name cannot be empty"
show "Hello [user] from [app]!"
```

## Why Chant?

- **~14 KB Native Binaries:** Lowers validated ASTs to Typed Chant IR (`chant_ir`), applies constant folding, constant propagation, and dead code elimination, then emits minimal portable C99 backed by a chunked `ChantArena` region allocator (`gcc -Os -s`).
- **Zero External Core Dependencies:** `chant_core` uses Rust `std` only — zero-copy lexing (`&'src str`), an 8-byte `Span`, a flat arena AST, and an explicit typed IR (`ir` + `ir_opt`).
- **Safety & Taint Guardrails by Default:** Immutability by default, strict type locking (`TEXT`, `NUMBER`, `LIST`, `FLAG`), mandatory `or` failure handlers, bounded nesting depth, static taint tracking from `ask`/`read`/`capture`/`arg`/`env` into shell sinks, and shell-free `run exec [...]` via `execvp`.
- **Inspect Every Stage:** Compare idiomatic Rust side-by-side (`chant peek <file.chs> --to rust`) or inspect raw vs. optimized IR (`chant peek <file.chs> --to ir [--raw]`).

## Installation

Requires Rust (`cargo`) and a C99 compiler (`gcc` or `cc`).

```bash
git clone https://github.com/yusrb2/chant-chs.git
cd chant-chs
./install.sh
```

`./install.sh` builds a stripped release binary into `~/.local/bin/chant` and automatically installs `editors/micro/chant.yaml` if `~/.config/micro` is present.

## Quickstart

```bash
# Scaffold a starter script
chant new app.chs

# Validate syntax, types, and Mentor Guardrails
chant check app.chs

# Simulate execution safely (virtual FS, no OS commands run)
chant run app.chs --dry-run

# Run cached script or instant one-liner without creating a file
chant run app.chs --verbose
chant run app.chs --no-cache -- arg1 arg2
chant -e 'mut m = map of NUMBER; set m["ok"] = 1; get m["ok"] or 0 into [n]; show "ok=[n]"'

# Compile to a stripped native Linux binary (~14 KB dynamic, release LTO+strip, or portable static)
chant build app.chs -o app
chant build app.chs --release --stats -o app
chant build app.chs --static -o app-static
./app

# Batch-build all utilities in scripts_bin/*.chs in release mode with stats
make build-scripts

# Live check/run loop on save (150ms polling)
chant watch app.chs
chant watch app.chs --run

# Start zero-dependency JSON-RPC LSP on stdio
chant lsp

# Inspect side-by-side Rust equivalent or typed IR (raw vs optimized)
chant peek app.chs --to rust
chant peek app.chs --to ir --raw
chant peek app.chs --to ir

# Format canonically (or verify in CI)
chant fmt app.chs
chant fmt --check examples/*.chs
```

## Mentor Guardrails (`E001`–`E010`)

Chant rejects unsafe patterns at compile time with actionable diagnostics (`Line | Reason | How to fix`):

| Code | Guardrail | What It Prevents |
| :--- | :--- | :--- |
| `E001` | Strict Type Lock | Implicit coercion (`TEXT + NUMBER`, mismatched list `add`) |
| `E002` | Immutability by Default | Mutating non-`mut` variables or lists (`=`, `+=`, `++`, `add`, `remove`) |
| `E003` | Boolean Conditions | Non-`FLAG` conditions in `if` (`if [count]:`) |
| `E004` | Mandatory `or` Guard | Unhandled failure on `ask`, `to number`, `read`, `write`, `append`, `capture`, `arg`, `env`, `run`, `run exec` |
| `E005` | Complexity Depth Limit | Indentation deeper than 3 levels (extract a `task` or use `if ... -> stop`) |
| `E006` | Command Injection Shield | Tainted input (`ask`, `read`, `capture`, `arg`, `args`, `env`) flowing into shell `run` or `capture` (use `run exec [...]` instead) |
| `E007` | Defined Symbols | Referencing undeclared variables or undefined `task` names |
| `E008` | Unique Declarations | Shadowing/redeclaring variables or tasks in the same scope |
| `E009` | Loop Control Scope | Bare `stop` (break) or `skip` (continue) outside an `each` loop |
| `E010` | Top-Level Tasks | Defining `task` inside nested blocks |

Run `chant check examples/guard_demo.chs` to see all diagnostics in action.

## Benchmarks (`benchmarks/run_bench.sh`)

10,000-line log filtering workload (`trim`, `contains "ERROR"`, `contains "WARN"`, counting totals across 7 runs after warmup; Linux `x86_64`, GCC 16, Python 3.14.10):

| Runtime                | Artifact Size         | Median Time | Peak RSS |
| :--------------------- | :-------------------- | ----------: | -------: |
| **Chant (C99 native)** | `14.23 KB` standalone |   `2.81 ms` | `2576 KB` |
| Python 3               | `372 B` + runtime     |  `11.97 ms` | `11672 KB` |
| Bash (builtin loop)    | `465 B` + bash        | `256.60 ms` | `5748 KB` |

Reproduce locally: `./benchmarks/run_bench.sh`

## V1.1 Highlights: `MAP`, `extract` & `-e` One-Liners

```chant
mut counts = map of NUMBER
read lines from "/var/log/app.log" into [rows] or stop "Missing log"
each row in [rows]:
    extract "IP={ip} status={code}" from [row] into [fields] or:
        skip
    get fields["ip"] or "unknown" into [ip]
    get counts[[ip]] or 0 into [cur]
    calc [cur] + 1 -> [next_n]
    set counts[[ip]] = [next_n]
```

## V1.0 Stability Guarantee

Starting with `v1.0.0`, Chant locks the following core contracts across `v1.x`:

- **Core Language:** The `.chs` syntax, `[var]` interpolation, `->` flow arrows, mandatory `or` failure guards, and 4 strictly locked core types (`TEXT`, `NUMBER`, `LIST`, `FLAG`).
- **Compiler & Runtime Pipeline:** Zero-dependency `chant_core` (`Zero-Copy Lexer -> Flat AST -> Strict Checker -> Typed IR -> Optimizer -> ChantArena C99`) with guaranteed leak-free cleanup via `atexit(chant_arena_destroy)`.
- **Mentor Guardrails (`E001`–`E010`):** Existing diagnostic codes and security guarantees (including taint propagation and shell-free `run exec`) remain stable.
- **CLI & Tooling:** `new`, `check`, `build [--static]`, `run [--dry-run|--no-cache]`, `peek --to rust|ir`, `fmt [--check]`, `watch`, and `lsp`.

## Documentation, Tools & Editors

- [Production CLI Tools (`sysinfo`, `log_audit`, `safe_backup`)](examples/tools/)
- [Language Cheat Sheet & Guardrails Reference](docs/LANGUAGE.md)
- [Micro Editor Syntax](editors/micro/chant.yaml)
- [VS Code / TextMate Grammar](editors/vscode/chant.tmLanguage.json)
- [Neovim LSP Config (`vim.lsp.start`)](editors/neovim/chant.lua)
- [Helix LSP Config (`languages.toml`)](editors/helix/languages.toml)
