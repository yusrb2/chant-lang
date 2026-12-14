# Chant V0.5 Language Reference

One-page syntax and guardrail cheat sheet for `.chs` scripts.

---

## 1. Locked Core Types & Mutability

Chant has 4 locked core types. Type is inferred on declaration and never implicitly coerced.

```chant
name: "Chant"                 # TEXT   (immutable)
tax: 0.11                     # NUMBER (immutable, IEEE-754 f64)
active: true                  # FLAG   (immutable, true | false)
tags: ["fast", "tiny"]        # LIST<TEXT> (immutable homogeneous list)

mut counter: 0                # mutable NUMBER
counter += 2
counter++
```

Read variables with square brackets `[var]`, including inside strings:

```chant
show "App: [name], count: [counter]"
```

---

## 2. Input, Conversion & Math

```chant
ask "Age:" -> [raw_age] or stop "Age is required"
to number [raw_age] -> [age] or stop "Must be a valid number"
calc [age] * 2 + [counter] -> [score]
```

Failure guards (`or`) accept `or stop "msg"`, `or skip`, or an indented `or:` fallback block.

---

## 3. Control Flow & Inline Guards

```chant
if [user] is empty -> stop "Name cannot be empty"

if [age] >= 18 and [active] is true:
    show "Adult"
else:
    show "Minor"
```

Boolean operators: `and`, `or`, `not`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `is`, `is not`, `is empty`, `is not empty`.

---

## 4. `LIST` Operations & Bounded `each` Loops

```chant
mut items: []                 # locks to TEXT or NUMBER on first `add`
add "alpha" to [items]
add "beta" to [items]
remove "alpha" from [items]

calc count of [items] -> [n]
if [items] is not empty:
    each item in [items]:
        if [item] is "skip_me" -> skip
        if [item] is "halt" -> stop
        show "Item: [item]"
```

Inside `each`, bare `skip` continues to the next element and bare `stop` breaks out of the loop.

---

## 5. Safe File I/O (`read`, `write`, `append`)

Every file operation requires an `or` guard. Data read from disk is marked **tainted**.

```chant
write "alpha\nbeta\n" to "/tmp/data.txt" or stop "Write failed"
append "gamma\n" to "/tmp/data.txt" or stop "Append failed"

read text from "/tmp/data.txt" into [body] or stop "Read failed"
read lines from "/tmp/data.txt" into [lines] or stop "Read lines failed"
```

---

## 6. Command Execution (`run`, `run exec`, `capture`)

```chant
capture text from "uname -s" into [kernel] or stop "Failed"
capture lines from "printf 'a\nb\n'" into [rows] or stop "Failed"
run "true" or stop "Command failed"

# Shell-free argv execution (safe with tainted inputs; bypasses /bin/sh)
run exec ["touch", [user_file]] or stop "Touch failed"
```

`capture` output is marked **tainted**. Passing tainted variables into shell `run` or `capture` is rejected at compile time (`E006`); use `run exec [...]` (`LIST<TEXT>`) to pass untrusted inputs safely as literal `execvp` arguments.

---

## 7. Native Environment & File Existence (`env`, `exists`)

```chant
env "HOME" into [home_dir] or stop "HOME is unset"

if [home_dir] exists:
    show "Home ready: [home_dir]"
if "/tmp/lockfile" does not exist:
    show "No lockfile"
```

`env` values are marked **tainted**; `<path> exists` and `<path> does not exist` return `FLAG`.

---

## 8. CLI Arguments (`arg`, `args`)

```chant
arg 1 into [log_path] or stop "Usage: tool <logfile>"
calc count of args -> [argc]

each a in args:
    show "Arg: [a]"
```

CLI arguments (`arg` and `args`) are external untrusted input and are marked **tainted**.

---

## 9. Text Predicates & `trim`

```chant
clean: trim [raw_line]
if [clean] starts with "#":
    show "Comment"
if [clean] contains "ERROR" and not ([clean] ends with "IGNORE"):
    show "Alert: [clean]"
```

---

## 10. Modular Tasks (`task` / `do`)

`task` blocks live at the top level, keep their own local scope, and reset the 3-level nesting counter:

```chant
task banner:
    title: "Log Filter"
    show "=== [title] ==="

do banner
```

---

## 11. Mentor Guardrails Catalog (`E001`–`E010`)

### `E001` — Strict Type Lock
```chant
# Blocked:
calc "Score: " + 10 -> [x]      # TEXT + NUMBER is forbidden
# Fix: use interpolation
msg: "Score: 10"
```

### `E002` — Immutability by Default
```chant
# Blocked:
count: 0
count++                         # immutable
# Fix:
mut count: 0
count++
```

### `E003` — Boolean Conditions Required
```chant
# Blocked:
if [count]:
    show "non-zero"
# Fix:
if [count] > 0:
    show "non-zero"
```

### `E004` — Mandatory `or` Guard
```chant
# Blocked:
read text from "/tmp/f.txt" into [doc]
# Fix:
read text from "/tmp/f.txt" into [doc] or stop "Cannot read file"
```

### `E005` — Complexity Depth Limit (Max 3 Levels)
```chant
# Blocked: 4 nested `if`/`each` blocks
# Fix: flatten with early `if ... -> stop` guards or extract a `task`.
```

### `E006` — Command Injection Shield
```chant
# Blocked:
ask "Folder:" -> [dir] or stop "Required"
run "ls [dir]" or stop "Failed"
# Fix: use shell-free `run exec` (`execvp`), or convert numeric inputs with `to number`.
run exec ["ls", [dir]] or stop "Failed"
```

### `E009` — Loop Control Scope
```chant
# Blocked: bare `stop` or `skip` outside an `each` loop
# Fix: use `stop "message"` to exit the program, or place `stop`/`skip` inside `each`.
```

---

## 12. Tooling & Ergonomics (`V0.7`)

- **Cached Run:** `chant run <file.chs>` caches compiled native binaries under `${XDG_CACHE_HOME:-~/.cache}/chant/bin-<fnv1a>` (`--no-cache` bypasses, `--verbose` prints hit/miss timing, `-- <args...>` forwards CLI arguments).
- **Portable Static Binaries:** `chant build <file.chs> --static [-o <out>]` probes `musl-gcc`, `zig cc -target <arch>-linux-musl`, or `gcc -static` with `-Os -ffunction-sections -fdata-sections -Wl,--gc-sections -s`.
- **Live Watch:** `chant watch <file.chs> [--run]` polls file `mtime` every `150ms` to auto-check or auto-run on save.
- **Zero-Dependency LSP:** `chant lsp` serves `initialize`, `didOpen`, `didChange`, and `publishDiagnostics` (`E001`–`E010`) over JSON-RPC stdio (see [Neovim](editors/neovim/chant.lua) and [Helix](editors/helix/languages.toml)).

---

## 13. Compiler Pipeline & Typed IR (`V0.9`)

Chant compiles scripts through a clean, zero-dependency multi-stage pipeline:

```text
Source (.chs) -> Zero-Copy Lexer -> Flat AST -> Strict Checker (E001-E010)
              -> Typed IR (chant_ir) -> Optimizer (Fold / Prop / DCE) -> C99 -> Native Binary
```

### Optimization Passes (`crates/chant_core/src/ir_opt.rs`)
1. **Constant Folding & Algebraic Simplification:** Evaluates constant arithmetic (`+`, `-`, `*`, `/`, `%` guarding division by zero), comparisons, boolean logic, constant string interpolations/predicates, literal list `count of`/`is empty`, and algebraic identities (`x + 0`, `x * 1`, `x * 0`, `flag and true`, `flag or false`).
2. **Immutable Constant Propagation:** Substitutes non-`mut` constant bindings safely across scopes without crossing mutation boundaries.
3. **Dead Code Elimination (DCE):** Prunes unreachable constant `if` branches and eliminates unused pure immutable bindings/temporaries via backward liveness analysis while preserving all I/O and mutable side effects.

### IR Inspector CLI
```bash
chant peek examples/ir_opt_demo.chs --to ir --raw   # Before optimization
chant peek examples/ir_opt_demo.chs --to ir         # After optimization
```

---

## 14. Typed `MAP`, Linear `extract` & One-Liner `-e` (`V1.1`)

### Arena-Backed `MAP<TEXT, TEXT>` & `MAP<TEXT, NUMBER>`
```chant
mut counts = map of NUMBER
mut cfg = map of TEXT

set counts["ERROR"] = 1
set cfg["HOST"] = "127.0.0.1"

get counts["ERROR"] or 0 into [err_count]
get cfg["HOST"] into [host] or stop "Missing HOST"

calc count of [counts] -> [total_keys]
if [counts] has "ERROR":
    show "Errors: [err_count], Total keys: [total_keys]"

each key in [counts]:
    get counts[[key]] or 0 into [v]
    show "[key] => [v]"
```

### Linear-Time Structured `extract` ($O(n)$, zero ReDoS)
```chant
extract "IP={ip} status={code}" from [line] into [fields] or skip
get fields["ip"] or "0.0.0.0" into [client_ip]
```
- `{placeholder}` patterns are validated at compile time (`P041`) and extracted via linear `strstr` scans inside `ChantArena`.
- `<target>` is locked as `MAP<TEXT, TEXT>` and inherits taint from `<text>` (`E006`).

### Cached CLI One-Liner Mode (`-e` / `--eval`)
```bash
chant -e 'mut m = map of NUMBER; set m["ok"] = 7; get m["ok"] or 0 into [n]; show "val=[n]"'
chant -e 'each a in args: show "[a]"' --dry-run -- hello world
```

---

## 15. Chant V1.0 Stability Guarantee

As of `v1.0.0`, the following surface is frozen across the `v1.x` release series:

1. **Syntax & Type System:** `[var]` containers, `->` flow arrows, mandatory `or` guards, and the 4 locked types (`TEXT`, `NUMBER`, `LIST`, `FLAG`).
2. **Compiler & Runtime Guarantees:** `chant_core` remains zero-dependency (`std`-only), compiling via `Typed IR -> Optimizer -> ChantArena C99` with `O(1)` bump allocation and leak-free exit cleanup.
3. **Mentor Guardrails (`E001`–`E010`):** Existing static safety rules, taint tracking, and shell-free `run exec` enforcement remain backward-compatible.
4. **CLI Interface:** Subcommands `new`, `check`, `build [--static]`, `run [--dry-run|--no-cache]`, `peek --to rust|ir [--raw]`, `fmt [--check]`, `watch [--run]`, and `lsp`.
