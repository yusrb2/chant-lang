mod doc_cmd;
mod lsp;
mod pkg_cmd;

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::process::{self, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chant_codegen::{c_backend, rust_peek};
use chant_core::ast::{
    AssignOp, BinOp, ExprId, ExprKind, Guard, MapValType, MatchPattern, Program, ReadMode,
    SleepUnit, StmtId, StmtKind, Type, UnaryOp,
};
use chant_core::checker::CheckedProgram;
use chant_core::lexer::{self, InterpPart};
use chant_core::{compile_loaded, load_sources, parser, LoadedSources};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_usage();
        return;
    }
    if matches!(args[0].as_str(), "-V" | "--version" | "version") {
        println!("chant {VERSION}");
        return;
    }

    let exit_code = match args[0].as_str() {
        "new" => cmd_new(&args[1..]),
        "check" => cmd_check(&args[1..]),
        "build" => cmd_build(&args[1..]),
        "run" => cmd_run(&args[1..]),
        "test" => cmd_test(&args[1..]),
        "bench" => cmd_bench(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "fix" => cmd_fix(&args[1..]),
        "learn" => cmd_learn(&args[1..]),
        "doc" => doc_cmd::cmd_doc(&args[1..]),
        "explain" => cmd_explain(&args[1..]),
        "peek" => cmd_peek(&args[1..]),
        "fmt" => cmd_fmt(&args[1..]),
        "lsp" => lsp::run_stdio(),
        "watch" => cmd_watch(&args[1..]),
        "init" => pkg_cmd::cmd_init(&args[1..]),
        "add" => pkg_cmd::cmd_add(&args[1..]),
        "sync" => pkg_cmd::cmd_sync(&args[1..]),
        "vendor" => pkg_cmd::cmd_vendor(&args[1..]),
        "pkg" => pkg_cmd::cmd_pkg(&args[1..]),
        "-e" | "--eval" => cmd_eval(&args[1..]),
        other if other.ends_with(".chs") || Path::new(other).is_file() => {
            cmd_run_direct(other, &args[1..])
        }
        other => {
            eprintln!("Unknown subcommand `{other}`.\n");
            print_usage();
            1
        }
    };

    if exit_code != 0 {
        process::exit(exit_code);
    }
}

fn print_usage() {
    println!(
        "chant {VERSION} — Minimalist zero-runtime compiler for safe native Linux binaries\n\n\
         USAGE:\n\
         \tchant <COMMAND> [OPTIONS]\n\
         \tchant <file.chs> [ARGS...]             Run directly (supports #!/usr/bin/env chant)\n\n\
         COMMANDS:\n\
         \tnew <file.chs>                         Scaffold a starter Chant script\n\
         \tcheck [--strict] [--audit] <file.chs> Validate syntax, types, and Mentor Guardrails (or print taint/effect audit)\n\
         \tdoc <file_or_dir> [--format html|markdown] [-o <out>]\n\
         \t                                       Generate static HTML or Markdown API docs\n\
         \tinspect [--map] [--c] <file.chs> [<Type|fn>] Inspect types, memory layout, or C per function\n\
         \tfix [--dry-run] <file.chs>             Auto-fix mechanical mutability/lint issues via diff\n\
         \tbench <file.chs> [--filter <substr>]   Run embedded bench \"...\" blocks\n\
         \tlearn [status|verify <id>|hint <id>]   Interactive Chant guardrail exercises\n\
         \tbuild <file.chs> [--release|--size|--debug] [--strip] [--split-debuginfo] [--native] [--musl|--libc=musl|glibc] [--static] [--no-cache] [--stats] [-o <out>]\n\
         \t                                       Compile to native ELF binary (optimized by default, cached)\n\
         \trun <file.chs> [--dry-run|--no-cache|--sanitize] [-- args...]\n\
         \t                                       Compile/run script (fast temp binary in /tmp)\n\
         \ttest [--sanitize] [--no-cache] <file.chs> Run embedded test \"...\" / assert blocks\n\
         \texplain <CODE>                         Explain a Mentor Guardrail error or warning (E002, W001, ...)\n\
         \t-e, --eval '<code; ...>'               Execute inline Chant snippet via cache\n\
         \tpeek <file.chs> --to rust|ir [--raw]   Show side-by-side Rust or lowered/optimized IR\n\
         \tfmt [--check] <file.chs>...            Format .chs files to canonical 4-space style\n\
         \twatch <file.chs> [--check-only]        Poll file and re-check + run automatically on save\n\
         \tlsp                                    Start zero-dependency JSON-RPC LSP on stdio\n\
         \tinit [--name <name>] [--force]         Initialize chant.toml in current directory\n\
         \tadd <git-url>@<tag>                    Add Git dependency to chant.toml & chant.lock\n\
         \tsync [--frozen]                        Fetch missing dependencies into global cache\n\
         \tvendor                                 Copy active dependencies into ./vendor/\n\
         \tpkg <list|clean>                       List dependency status or clean stale pkg cache\n\n\
         OPTIONS:\n\
         \t-h, --help                       Print help information\n\
         \t-V, --version                    Print version information\n"
    );
}
fn cmd_new(args: &[String]) -> i32 {
    let mut raw_path: Option<&String> = None;
    let mut full = false;

    for arg in args {
        match arg.as_str() {
            "--full" | "--example" => full = true,
            _ if arg.starts_with('-') => {
                eprintln!("Unknown flag `{arg}`.\nUsage: chant new <file.chs> [--full]");
                return 1;
            }
            _ if raw_path.is_none() => raw_path = Some(arg),
            _ => {
                eprintln!("Usage: chant new <file.chs> [--full]");
                return 1;
            }
        }
    }

    let Some(raw_path) = raw_path else {
        eprintln!("Usage: chant new <file.chs> [--full]");
        return 1;
    };

    let path = Path::new(raw_path);
    if path.exists() {
        eprintln!("Refusing to overwrite existing file `{raw_path}`.");
        return 1;
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("Failed to create parent directories for `{raw_path}`: {e}");
                return 1;
            }
        }
    }

    let template = if full {
        r#"# Chant Full Starter Script
# Run: chant run <file> | Build: chant build <file>

task format_badge(label is TEXT, count is NUMBER) -> TEXT:
    return "[label] ([count] items)"

app: "Chant"
version: "1.2.0"

ask "Your name:" -> [user] or stop "Name is required"
if [user] is empty -> stop "Name cannot be empty"

mut tasks: ["check", "compile"]
add "run" to [tasks]
calc count of [tasks] -> [total]

mut meta: map of TEXT
set [meta]["author"] = [user]
set [meta]["started_at"] = now

badge: format_badge([app], [total])
get [meta]["started_at"] -> [ts] or:
    ts: "unknown"

show "Welcome [user] to [badge] v[version] (started: [ts])"
each item in [tasks]:
    show " - [item]"

exit 0
"#
    } else {
        r#"# Chant Starter Script — run: `chant run <file>` | full example: `chant new <file> --full`
# Syntax cheat-sheet: `name: "val"` (const) | `mut count: 0` | `calc [a] + 1 -> [b]` | `[var]` in text

app: "Chant"
mut count: 1

calc [count] + 1 -> [next]
show "Hello from [app]! Step [count] -> [next]"
"#
    };

    if let Err(e) = fs::write(path, template) {
        eprintln!("Failed to write `{raw_path}`: {e}");
        return 1;
    }
    println!("Created starter script `{raw_path}`.");
    0
}

fn load_and_check(
    source: String,
    display_name: &str,
    entry_path: Option<&Path>,
) -> Result<(&'static LoadedSources, CheckedProgram<'static>), i32> {
    let loaded = match load_sources(source, entry_path) {
        Ok(l) => l,
        Err(file_diags) => {
            for fd in &file_diags {
                eprintln!("{}", fd.render());
            }
            eprintln!("Found {} error(s) in `{display_name}`.", file_diags.len());
            return Err(1);
        }
    };
    let leaked: &'static LoadedSources = Box::leak(Box::new(loaded));
    match compile_loaded(leaked) {
        Ok(checked) => {
            let pure_errs = check_pure_annotations(leaked, &checked);
            if !pure_errs.is_empty() {
                for fd in &pure_errs {
                    eprintln!("{}", fd.render());
                }
                eprintln!("Found {} error(s) in `{display_name}`.", pure_errs.len());
                return Err(1);
            }
            Ok((leaked, checked))
        }
        Err(file_diags) => {
            for fd in &file_diags {
                eprintln!("{}", fd.render());
            }
            eprintln!("Found {} error(s) in `{display_name}`.", file_diags.len());
            Err(1)
        }
    }
}

fn read_and_check(path: &str) -> Result<(String, CheckedProgram<'static>), i32> {
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to read `{path}`: {e}");
            return Err(1);
        }
    };
    let (_, checked) = load_and_check(source.clone(), path, Some(Path::new(path)))?;
    Ok((source, checked))
}

fn cmd_check(args: &[String]) -> i32 {
    let mut strict = false;
    let mut audit = false;
    let mut file_path: Option<&str> = None;
    for arg in args {
        match arg.as_str() {
            "--strict" => strict = true,
            "--audit" => audit = true,
            a if a.starts_with('-') => {
                eprintln!(
                    "Unknown flag `{a}`.\nUsage: chant check [--strict] [--audit] <file.chs>"
                );
                return 1;
            }
            a => {
                if file_path.is_some() {
                    eprintln!("Usage: chant check [--strict] [--audit] <file.chs>");
                    return 1;
                }
                file_path = Some(a);
            }
        }
    }
    let Some(path) = file_path else {
        eprintln!("Usage: chant check [--strict] [--audit] <file.chs>");
        return 1;
    };
    let Ok((source, checked)) = read_and_check(path) else {
        return 1;
    };

    if !checked.warnings.is_empty() {
        for w in &checked.warnings {
            eprintln!("{}", w.render(&source, path));
        }
        if strict {
            eprintln!(
                "Check failed (--strict): {} warning(s) treated as error(s) in `{path}`.",
                checked.warnings.len()
            );
            return 1;
        }
        eprintln!(
            "Found {} warning(s) in `{path}` (pass `--strict` to enforce as errors).",
            checked.warnings.len()
        );
    }

    println!("Check passed: {path}");
    if audit {
        print_security_audit(&source, path, &checked);
        return 0;
    }
    if checked.symbols.is_empty() {
        println!("  (no variables declared)");
    } else {
        println!("  Declared variables:");
        for sym in &checked.symbols {
            let mut_tag = if sym.mutable { "mut" } else { "immut" };
            let taint_tag = if sym.tainted { " [TAINTED]" } else { "" };
            let ty_label = sym.ty.display_name(&checked.enums);
            println!(
                "    {:<8} {:<16} ({}, {mut_tag}, line {}){taint_tag}",
                sym.ty.badge(),
                sym.name,
                ty_label,
                sym.span.line
            );
        }
    }
    0
}

struct AuditReport {
    tainted_sources: Vec<(u32, String)>,
    sanitizations: Vec<(u32, String)>,
    side_effects: Vec<(u32, String)>,
}

fn collect_audit_stmt(
    prog: &Program<'_>,
    stmts: &[StmtId],
    report: &mut AuditReport,
) {
    for &sid in stmts {
        let stmt = prog.stmt(sid);
        let line = stmt.span.line;
        match &stmt.kind {
            StmtKind::Import { path, .. } => {
                report
                    .side_effects
                    .push((line, format!("import \"{path}\" (local module dependency)")));
            }
            StmtKind::Arg {
                target, default_val, ..
            } => {
                let kind = if default_val.is_some() {
                    "arg ... or <default>"
                } else {
                    "arg ..."
                };
                report
                    .tainted_sources
                    .push((line, format!("{kind} -> [{target}] (external CLI arg -> TAINTED)")));
            }
            StmtKind::Env {
                target, default_val, ..
            } => {
                let kind = if default_val.is_some() {
                    "env ... or <default>"
                } else {
                    "env ..."
                };
                report
                    .tainted_sources
                    .push((line, format!("{kind} -> [{target}] (environment var -> TAINTED)")));
            }
            StmtKind::Ask { target, .. } => {
                report
                    .tainted_sources
                    .push((line, format!("ask -> [{target}] (interactive stdin -> TAINTED)")));
                report
                    .side_effects
                    .push((line, format!("console input/prompt (ask -> [{target}])")));
            }
            StmtKind::Read { target, .. } => {
                report
                    .tainted_sources
                    .push((line, format!("read -> [{target}] (file contents -> TAINTED)")));
                report
                    .side_effects
                    .push((line, format!("file read (read -> [{target}])")));
            }
            StmtKind::EachFileLine { item, body, .. } => {
                report
                    .tainted_sources
                    .push((line, format!("each {item} in file (streamed file lines -> TAINTED)")));
                report
                    .side_effects
                    .push((line, format!("file stream read (each {item} in file)")));
                collect_audit_stmt(prog, body, report);
            }
            StmtKind::Capture { target, .. } => {
                report
                    .tainted_sources
                    .push((line, format!("capture -> [{target}] (process stdout -> TAINTED)")));
                report
                    .side_effects
                    .push((line, format!("shell process exec (capture -> [{target}])")));
            }
            StmtKind::CaptureExec { target, .. } => {
                report
                    .tainted_sources
                    .push((line, format!("capture exec [...] -> [{target}] (process stdout -> TAINTED)")));
                report
                    .sanitizations
                    .push((line, format!("capture exec [...] (shell-free argv exec, immune to [E006])")));
                report
                    .side_effects
                    .push((line, format!("process exec (capture exec -> [{target}])")));
            }
            StmtKind::ToNumber { source, target, .. } => {
                report
                    .sanitizations
                    .push((line, format!("to number [{source}] -> [{target}] (strict numeric parse -> CLEAN)")));
            }
            StmtKind::RunExec { .. } => {
                report
                    .sanitizations
                    .push((line, "run exec [...] (shell-free argv exec, immune to [E006])".to_string()));
                report
                    .side_effects
                    .push((line, "process exec (run exec [...])".to_string()));
            }
            StmtKind::Run { target, .. } => {
                if let Some((t, _)) = target {
                    report
                        .tainted_sources
                        .push((line, format!("run -> [{t}] (shell exit/output -> TAINTED)")));
                }
                report
                    .side_effects
                    .push((line, "shell process exec (run \"...\")".to_string()));
            }
            StmtKind::Write { append, .. } => {
                let op = if *append { "append" } else { "write" };
                report
                    .side_effects
                    .push((line, format!("file write ({op})")));
            }
            StmtKind::Show { .. } => {
                report
                    .side_effects
                    .push((line, "stdout output (show)".to_string()));
            }
            StmtKind::Stop { .. } => {
                report
                    .side_effects
                    .push((line, "process abort (stop)".to_string()));
            }
            StmtKind::Exit { .. } => {
                report
                    .side_effects
                    .push((line, "process exit (exit)".to_string()));
            }
            StmtKind::Sleep { .. } => {
                report
                    .side_effects
                    .push((line, "process sleep".to_string()));
            }
            StmtKind::If {
                then_body,
                else_body,
                ..
            } => {
                collect_audit_stmt(prog, then_body, report);
                if let Some(eb) = else_body {
                    collect_audit_stmt(prog, eb, report);
                }
            }
            StmtKind::Match { arms, .. } => {
                for arm in arms {
                    collect_audit_stmt(prog, &arm.body, report);
                }
            }
            StmtKind::LetElse { else_body, .. } => {
                collect_audit_stmt(prog, else_body, report);
            }
            StmtKind::Each { body, .. }
            | StmtKind::Repeat { body, .. }
            | StmtKind::Task { body, .. } => {
                collect_audit_stmt(prog, body, report);
            }
            _ => {}
        }
    }
}

fn print_security_audit(source: &str, path: &str, checked: &CheckedProgram<'_>) {
    let mut report = AuditReport {
        tainted_sources: Vec::new(),
        sanitizations: Vec::new(),
        side_effects: Vec::new(),
    };
    let mut entry_imports: Vec<(u32, String)> = Vec::new();
    if let Ok(tokens) = lexer::tokenize(source) {
        if let Ok(entry_prog) = parser::parse(&tokens) {
            for &sid in &entry_prog.root {
                let st = entry_prog.stmt(sid);
                if let StmtKind::Import { path: imp_path, .. } = &st.kind {
                    entry_imports.push((
                        st.span.line,
                        format!("import \"{imp_path}\" (local module dependency)"),
                    ));
                }
            }
        }
    }
    collect_audit_stmt(&checked.program, &checked.program.root, &mut report);
    report.side_effects.extend(entry_imports);
    for expr in &checked.program.exprs {
        match &expr.kind {
            ExprKind::Args => {
                report
                    .tainted_sources
                    .push((expr.span.line, "`args` built-in CLI list (TAINTED)".to_string()));
            }
            ExprKind::Exists(_) | ExprKind::NotExists(_) | ExprKind::FilesIn(_) => {
                report
                    .side_effects
                    .push((expr.span.line, "filesystem inspection (`exists` / `files in`)".to_string()));
            }
            _ => {}
        }
    }

    report.tainted_sources.sort_by_key(|(l, _)| *l);
    report.sanitizations.sort_by_key(|(l, _)| *l);
    report.side_effects.sort_by_key(|(l, _)| *l);

    println!("Security & Dataflow Audit: {path}");
    println!("  Input Sources ([TAINTED]):");
    if report.tainted_sources.is_empty() {
        println!("    (none)");
    } else {
        for (line, desc) in &report.tainted_sources {
            println!("    Line {:<4}: {desc}", line);
        }
    }
    println!("  Sanitization & Safe Exec Points (CLEAN):");
    if report.sanitizations.is_empty() {
        println!("    (none)");
    } else {
        for (line, desc) in &report.sanitizations {
            println!("    Line {:<4}: {desc}", line);
        }
    }
    println!("  Side Effects ([effect]):");
    if report.side_effects.is_empty() {
        println!("    (none — pure script)");
    } else {
        for (line, desc) in &report.side_effects {
            println!("    Line {:<4}: {desc}", line);
        }
    }
}

fn cmd_explain(args: &[String]) -> i32 {
    if args.len() != 1 {
        eprintln!("Usage: chant explain <CODE>   (e.g. E002, E005, E006, W001..W005, RETURN, TEST, ASSERT)");
        return 1;
    }
    let code = args[0].trim().to_ascii_uppercase();
    let doc = match code.as_str() {
        "E001" => "\
[E001] Strict Type Lock Violation
Why: Variable types are locked at declaration without implicit magic coercion (e.g. \"5\" + 3 is disallowed).
Wrong:
    port: \"8080\"
    calc [port] + 1 -> [next]
Right:
    arg 1 -> [raw] or stop \"missing\"
    to number [raw] -> [port] or stop \"bad port\"
    calc [port] + 1 -> [next]
Equivalent: Rust strong static typing / Python explicit `int(...)` / TypeScript strict checks.",
        "E002" => "\
[E002] Immutability Violation
Why: Variables in Chant are immutable by default to prevent accidental state changes later in a script.
Wrong:
    count: 0
    count += 1
Right:
    mut count: 0
    count += 1
Equivalent: Rust `let` (immutable) vs `let mut` (mutable), JavaScript `const` vs `let`, Swift `let` vs `var`.",
        "E003" => "\
[E003] Boolean Condition Required
Why: `if` and loop guards only accept explicit FLAG (boolean) comparisons, preventing truthiness bugs (`0` vs `\"0\"` vs `[]`).
Wrong:
    if [count]:
        show \"ok\"
Right:
    if [count] > 0:
        show \"ok\"
Equivalent: Rust `if cond` (strict `bool`), Go `if cond` (strict `bool`).",
        "E004" => "\
[E004] Missing Mandatory `or` Guard
Why: Fallible I/O, input, and OS calls must handle failure explicitly right at the call site instead of failing silently.
Wrong:
    arg 1 -> [input]
Right:
    arg 1 -> [input] or stop \"Missing input argument\"
Equivalent: Rust `Result` / `?` handling, Go explicit `if err != nil` checking.",
        "E005" => "\
[E005] Complexity Depth Limit Exceeded (Max Depth 3)
Why: Deeply nested blocks make control flow hard to follow and hide edge cases. Chant enforces max depth 3.
Wrong:
    if [ok] is true:
        each line in file \"a.txt\":
            if [line] is not empty:
                if [line] starts with \"ERR\":
                    show [line]
Right:
    each line in file \"a.txt\":
        skip if [line] is empty
        skip if [line] does not start with \"ERR\"
        show [line]
Equivalent: Early returns / guard clauses and helper function decomposition in Rust, Go, and C.",
        "E006" => "\
[E006] Command Injection Shield (Tainted Shell Input)
Why: External input (`arg`, `env`, `ask`, `read`, `capture`) is marked [TAINTED]. Interpolating it into `/bin/sh` (`run \"...\"` / `capture text from \"...\"`) risks CWE-78 command injection.
Sanitizing (CLEAN vs [TAINTED]):
    - Raw TEXT from `arg`/`env`/`read`/`capture` remains [TAINTED] and must go via shell-free `capture exec [...]` or `run exec [...]`.
    - `to number [raw] -> [num] or stop \"bad number\"` validates and converts input into a CLEAN `NUMBER`, which cannot carry shell metacharacters.
Wrong:
    arg 1 -> [pat] or stop \"missing\"
    capture text from \"grep [pat] log.txt\" -> [out] or skip
Right:
    arg 1 -> [pat] or stop \"missing\"
    capture exec [\"grep\", [pat], \"log.txt\"] -> [out] or skip
Equivalent: Rust `std::process::Command::args`, Go `exec.Command(bin, arg...)`, Python `subprocess.run([...])`.",
        "E007" => "\
[E007] Undefined Variable
Why: Referencing a variable before declaring it catches typos at compile time instead of producing silent empty strings at runtime.
Wrong:
    show [usre]
Right:
    user: \"budi\"
    show [user]
Equivalent: Compile-time scope resolution in Rust, Go, C, and TypeScript.",
        "E012" => "\
[E012] Invalid POSIX Regular Expression
Why: Literal patterns passed to `matches` / `does not match` are validated with POSIX Extended Regular Expression syntax at compile time.
Wrong:
    if [line] matches \"[unclosed\":
Right:
    if [line] matches \"^[0-9]{4}-[0-9]{2}-[0-9]{2}\":
Equivalent: Compile-time regex lints (Clippy `invalid_regex`) or `regex::Regex::new` validation.",
        "E013" => "\
[E013] Non-Exhaustive `match`
Why: `match` on an `enum` must cover every variant (or provide `_ -> ...`) so adding a new enum variant never causes silent unhandled cases.
Wrong:
    match [status]:
        Status.IDLE -> show \"idle\"
Right:
    match [status]:
        Status.IDLE -> show \"idle\"
        Status.RUNNING -> show \"running\"
        Status.DONE -> show \"done\"
Equivalent: Rust exhaustive `match`, Swift exhaustive `switch`, Kotlin sealed `when`.",
        "E014" => "\
[E014] Purity Violation in `# @pure` Task
Why: Tasks annotated with `# @pure` guarantee zero side effects (no file/stdout/env/process I/O and no external mutations), making them safe for deterministic testing and optimization.
Wrong:
    # @pure
    task check_ok(x: NUMBER) -> FLAG:
        show \"checking\"
        return [x] > 0
Right:
    # @pure
    task check_ok(x: NUMBER) -> FLAG:
        return [x] > 0
Equivalent: Haskell pure functions, Rust `const fn`, D `pure` functions.",
        "W001" => "\
[W001] Unused Variable or Dead `mut`
Why: Unused variables clutter code and dead `mut` bindings suggest state changes where none occur.
Wrong:
    mut label: \"report\"
    show [label]
Right:
    label: \"report\"   # or prefix ignored variable with `_`: _unused: \"x\"
    show [label]
Equivalent: Rust `unused_variables` / `unused_mut`, Go unused variable errors.",
        "W002" => "\
[W002] Prefer Streaming File Iteration Over `read lines`
Why: `read lines` loads the entire file into memory as a LIST, whereas `each line in file` streams line-by-line with flat ~2 MB RAM.
Wrong:
    read lines from \"app.log\" -> [rows] or skip
    each row in [rows]:
        show [row]
Right:
    each row in file \"app.log\":
        show [row]
Equivalent: Rust `BufReader::lines()`, Go `bufio.Scanner`, Python file iterator `for line in f:`.",
        "W003" => "\
[W003] Prefer Shell-Free `exec` Over Shell String
Why: Simple commands without pipes (`|`) or redirects (`>`, `<`) do not need `/bin/sh -c`; `exec` avoids shell startup overhead and injection surface.
Wrong:
    capture text from \"uname -r\" -> [ver] or stop \"failed\"
Right:
    capture exec [\"uname\", \"-r\"] -> [ver] or stop \"failed\"
Equivalent: Direct `execvp` (`Command::new(\"uname\").arg(\"-r\")`) vs `system(\"sh -c ...\")`.",
        "W004" => "\
[W004] Unreachable Code After Control Flow Exit
Why: Statements placed immediately after `stop`, `exit`, `skip`, `break`, or `return` in the same block can never execute.
Wrong:
    stop \"abort\"
    show \"never reached\"
Right:
    show \"cleanup\"
    stop \"abort\"
Equivalent: Rust `unreachable_code`, Go `unreachable`, GCC `-Wunreachable-code`.",
        "W005" => "\
[W005] Local Variable Shadows Outer Binding Inside `task`
Why: Declaring a parameter or local inside a `task` with the same name as a top-level variable can confuse readers about which value is used.
Wrong:
    total: 100
    task add(total: NUMBER) -> NUMBER:
        return [total] + 1
Right:
    total: 100
    task add(base: NUMBER) -> NUMBER:
        return [base] + 1
Equivalent: Clippy `shadow_unrelated` in Rust, ESLint `no-shadow` in JS, GCC `-Wshadow`.",
        "W006" => "\
[W006] Potential Dangling Slice View
Why: A `SLICE` (`ptr + len`) borrows memory without copying. Returning a `SLICE` backed by a local buffer or interpolated string inside a `task` risks pointing into temporary or loop-scratch memory.
Wrong:
    task make_view(s: TEXT) -> SLICE:
        local_buf: TEXT = \"prefix:[s]\"
        return [local_buf]
Right:
    task make_text(s: TEXT) -> TEXT:
        local_buf: TEXT = \"prefix:[s]\"
        return [local_buf]
Equivalent: Rust lifetime borrow error (`cannot return value referencing local variable`), C returning pointer to stack/scratch buffer.",
        "E015" => "\
[E015] Non-Diverging `let ... else` Branch
Why: The `else:` branch of `let <Pattern> = <expr> else:` must exit the current control flow (`return`, `stop`, `exit`, `break`, or `skip`) so bindings are guaranteed valid afterward.
Wrong:
    let Color.Red = [c] else:
        show \"not red\"
Right:
    let Color.Red = [c] else:
        return 0
Equivalent: Rust `let ... else { return; }`, Swift `guard let ... else { return }`, Zig `orelse return`.",
        "E016" => "\
[E016] Non-Constant `const` Initializer
Why: `const` values are evaluated at compile time and cannot depend on runtime I/O, mutable state, or non-pure tasks.
Wrong:
    const LIMIT: NUMBER = call read_env_num()
Right:
    task double(x: NUMBER) -> NUMBER:
        return [x] * 2
    const LIMIT: NUMBER = call double(32)
Equivalent: Rust `const` / `const fn`, C++ `constexpr`.",
        "E017" => "\
[E017] Invalid Embedded Asset Path
Why: `@embed_str` and `@embed_bytes` resolve relative to the source file and block absolute paths or `..` traversal outside the project root.
Wrong:
    data: SLICE = @embed_str(\"/etc/passwd\")
Right:
    data: SLICE = @embed_str(\"assets/template.html\")
Equivalent: Rust `include_str!`, Zig `@embedFile`.",
        "E018" => "\
[E018] Use After Move
Why: Values from `#[move_only]` or `#[must_close]` tasks transfer ownership on assignment or by-value call to prevent double-free / double-close.
Wrong:
    h: NUMBER = call open_handle()
    h2: NUMBER = [h]
    show \"[h]\"
Right:
    h: NUMBER = call open_handle()
    h2: NUMBER = [h].clone()
    show \"[h] [h2]\"
Equivalent: Rust move semantics (`let h2 = h;`) & explicit `.clone()`.",
        "E019" => "\
[E019] Use of Uninitialized or Possibly Uninitialized Variable
Why: Definite assignment analysis ensures every local variable is initialized on all control-flow paths before it is read.
Wrong:
    out: NUMBER
    if [flag]:
        out = 10
    show \"[out]\"
Right:
    out: NUMBER
    if [flag]:
        out = 10
    else:
        out = 20
    show \"[out]\"
Equivalent: Rust definite assignment, Java/C# definite assignment.",
        "W007" => "\
[W007] Suboptimal Struct Field Padding
Why: Ordering small fields before large-alignment fields inserts wasted padding bytes in C struct layouts.
Wrong:
    struct Packet: a: u8, b: u64, c: u8   # 24 bytes
Right:
    struct Packet: b: u64, a: u8, c: u8   # 16 bytes
Equivalent: C struct field packing, Rust `#[repr(C)]` layout optimization.",
        "W008" => "\
[W008] Loop-Invariant Allocation
Why: Allocating a new arena (`arena_create`) inside a loop wastes heap/memory per iteration instead of reusing one arena.
Wrong:
    repeat 100 times:
        a: NUMBER = call arena_create(4096)
Right:
    a: NUMBER = call arena_create(4096)
    repeat 100 times:
        show \"reuse [a]\"
Equivalent: Hoisting heap/arena allocations outside hot loops in C, Rust, and Zig.",
        "W009" => "\
[W009] Dead Store
Why: Assigning to a `mut` variable and overwriting it before it is ever read is wasted work and often indicates a logic bug.
Wrong:
    mut x: NUMBER = 10
    x = 20
Right:
    mut x: NUMBER = 20
Equivalent: Rust `unused_assignments` lint, Clang `-Wunused-but-set-variable`.",
        "W010" => "\
[W010] Dead Pure Call
Why: Calling a `[pure]` task as a statement without using its return value performs no observable work.
Wrong:
    call pure_noop(5)
Right:
    res: NUMBER = call pure_calc(5)
Equivalent: Rust `#[must_use]` / `unused_must_use`, C `__attribute__((warn_unused_result))`.",
        "W011" => "\
[W011] Unbounded Self-Recursion
Why: Calling a `task` recursively before any `if`/`match`/`return` base case can overflow the call stack.
Wrong:
    task loop_rec(n: NUMBER) -> NUMBER:
        r: NUMBER = call loop_rec([n] - 1)
        return [r]
Right:
    task loop_rec(n: NUMBER) -> NUMBER:
        if [n] <= 0:
            return 0
        return call loop_rec([n] - 1)
Equivalent: Base-case guards in recursive functions across C, Rust, and Go.",
        "W012" => "\
[W012] Large Stack Frame (> 64 KiB)
Why: Large local stack frames risk stack overflow on systems with small default thread stacks.
Wrong:
    # Local buffer exceeding 65,536 bytes on stack
Right:
    # Allocate large buffers in an arena (`arena_create`) or heap
Equivalent: Clippy `large_stack_arrays`, Zig stack-usage discipline.",
        "W013" => "\
[W013] Unclosed `#[must_close]` Handle
Why: Resources returned by `#[must_close]` tasks must be closed (`close(...)` or `defer call close(...)`) or moved out via `return` before leaving scope.
Wrong:
    h: NUMBER = call open_handle()
    show \"[h]\"
Right:
    h: NUMBER = call open_handle()
    defer call close([h])
    show \"[h]\"
Equivalent: Linear/RAII resource discipline (Rust `Drop`, Zig `defer`, Go `defer f.Close()`).",
        "W014" => "\
[W014] Direct Float Equality Comparison
Why: `NUMBER` is an IEEE-754 `double`, where `0.1 + 0.2 == 0.3` can be `false` due to binary rounding precision.
Wrong:
    if [a] == [b]:
        show \"equal\"
Right:
    if ([a] - [b]) < 0.000001 and ([b] - [a]) < 0.000001:
        show \"approx equal\"
Equivalent: Clippy `float_cmp`, Python `math.isclose(a, b)`.",
        "RETURN" => "\
[RETURN] Pure Functions via `task ... -> <TYPE>` and `return`
Why: Adding `-> <TYPE>` separates pure value-computing functions (`input -> process -> output`) from side-effecting procedures, and allows early returns that keep nesting flat (`[E005]`).
Wrong (deep nesting + mutation of global state):
    mut ans: 0
    task calc_score(w: NUMBER):
        if [w] >= 0:
            ans = [w] * 3
Right (pure function with early return):
    task calc_score(w: NUMBER) -> NUMBER:
        if [w] < 0:
            return 0
        return [w] * 3
    score: call calc_score(5)
Equivalent: Rust `fn calc_score(w: f64) -> f64 { return 0.0; }`, Go `func calcScore(w float64) float64`, Python `def calc_score(w: float) -> float:`.",
        "TEST" => "\
[TEST] Built-in Unit Testing (`test \"...\"` & `chant test`)
Why: Embedding `test \"...\":` blocks next to `task` definitions lets you verify pure logic quickly with `chant test <file.chs>` while excluding test code from production `chant build` binaries.
Wrong (testing manually by editing top-level `show` lines):
    show call calc_score(5)
Right:
    test \"calc_score handles positive and negative inputs\":
        assert call calc_score(5) is 15
        assert call calc_score(-2) is 0
Equivalent: Rust `#[test] fn ...`, Go `func Test...(t *testing.T)`, Python `pytest` test functions.",
        "ASSERT" => "\
[ASSERT] Explicit Test Assertion (`assert <condition>`)
Why: `assert` accepts any FLAG condition (`is`, `starts with`, `does not contain`, `and`, `or`) inside a `test` block and reports the failing line number cleanly during `chant test`.
Wrong:
    test \"prefix check\":
        assert \"chant\"
Right:
    test \"prefix check\":
        assert \"chant\" starts with \"ch\"
        assert 2 + 2 is 4
Equivalent: Rust `assert!(...)` / `assert_eq!(...)`, Python `assert cond`, C `<assert.h>`.",
        _ => {
            eprintln!("Unknown diagnostic code `{code}`.");
            eprintln!("Supported codes: E001..E007, E012..E019, W001..W014, RETURN, TEST, ASSERT");
            return 1;
        }
    };
    println!("{doc}");
    0
}

fn cmd_inspect(args: &[String]) -> i32 {
    let mut show_map = false;
    let mut inspect_c = false;
    let mut file_path: Option<&str> = None;
    let mut type_name: Option<&str> = None;

    for arg in args {
        match arg.as_str() {
            "--map" => show_map = true,
            "--c" => inspect_c = true,
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}`.\nUsage: chant inspect [--map] [--c] <file.chs> [<TypeName|fn>]");
                return 1;
            }
            a => {
                if file_path.is_none() {
                    file_path = Some(a);
                } else if type_name.is_none() {
                    type_name = Some(a);
                } else {
                    eprintln!("Usage: chant inspect [--map] [--c] <file.chs> [<TypeName|fn>]");
                    return 1;
                }
            }
        }
    }

    let Some(path) = file_path else {
        eprintln!("Usage: chant inspect [--map] [--c] <file.chs> [<TypeName|fn>]");
        return 1;
    };

    let Ok((_, checked)) = read_and_check(path) else {
        return 1;
    };

    if inspect_c {
        let Some(fn_name) = type_name else {
            eprintln!("Usage: chant inspect --c <file.chs> <fn_name>");
            return 1;
        };
        return print_c_for_function(path, fn_name, &checked);
    }

    if let Some(target_ty) = type_name {
        return print_type_memory_layout(path, target_ty, &checked.enums);
    }

    println!("Inspect: {path}");
    if !checked.enums.is_empty() {
        println!("  Enums:");
        for def in &checked.enums {
            let (tag_ty, bytes) = enum_tag_info(def.variants.len());
            println!(
                "    enum {:<12} ({} | size={}B, align={}B, tag={tag_ty})",
                def.name,
                def.variants.join(", "),
                bytes,
                bytes
            );
        }
    }
    let tasks = inspect_tasks(&checked.program);
    if !tasks.is_empty() {
        println!("  Tasks:");
        for (sig, pure) in tasks {
            let tag = if pure { "[pure]" } else { "[effect]" };
            println!("    {tag:<9} {sig}");
        }
    }
    let test_count = checked
        .program
        .root
        .iter()
        .filter(|&&sid| matches!(checked.program.stmts[sid.0 as usize].kind, StmtKind::Test { .. }))
        .count();
    println!("  Tests: {test_count} test block(s)");
    if checked.symbols.is_empty() {
        println!("  (no variables declared)");
    } else {
        let scope_w = checked
            .symbols
            .iter()
            .map(|s| s.scope.len())
            .max()
            .unwrap_or(5)
            .max(10);
        println!(
            "  {:<scope_w$}  {:<16} {:<18} {:<11} {:<8} {}",
            "Scope", "Variable", "Type", "Mutability", "Safety", "Line",
            scope_w = scope_w
        );
        println!("  {}", "-".repeat(scope_w + 64));
        for sym in &checked.symbols {
            let mut_label = if sym.mutable { "mut" } else { "immutable" };
            let safety_label = if sym.tainted { "TAINTED" } else { "CLEAN" };
            let ty_label = sym.ty.display_name(&checked.enums);
            println!(
                "  {:<scope_w$}  {:<16} {:<18} {:<11} {:<8} {}",
                sym.scope,
                sym.name,
                ty_label,
                mut_label,
                safety_label,
                sym.span.line,
                scope_w = scope_w
            );
        }
    }

    if show_map {
        let mut features = collect_concept_mappings(&checked);
        if let Some(sym) = checked.symbols.iter().find(|s| !s.mutable && s.ty == Type::Number) {
            features.push((
                format!("{}: NUMBER = ...", sym.name),
                format!(
                    "Rust: let {}: f64 = ...; | Python: {}: float = ... | Go: {} := ...",
                    sym.name, sym.name, sym.name
                ),
            ));
        } else if let Some(sym) = checked.symbols.iter().find(|s| !s.mutable) {
            let ty_label = sym.ty.display_name(&checked.enums);
            features.push((
                format!("{}: {} = ...", sym.name, ty_label),
                format!(
                    "Rust: let {} = ...; | Python: {} = ... | Go: {} := ...",
                    sym.name, sym.name, sym.name
                ),
            ));
        }
        if let Some(sym) = checked.symbols.iter().find(|s| s.mutable && s.ty == Type::Number) {
            features.push((
                format!("mut {}: NUMBER = ...", sym.name),
                format!(
                    "Rust: let mut {}: f64 = ...; | Go: var {} float64 = ... | Python: {} = ...",
                    sym.name, sym.name, sym.name
                ),
            ));
        } else if let Some(sym) = checked.symbols.iter().find(|s| s.mutable) {
            let ty_label = sym.ty.display_name(&checked.enums);
            features.push((
                format!("mut {}: {}", sym.name, ty_label),
                format!(
                    "Rust: let mut {} = ...; | Go: var {} = ... | Python: {} = ...",
                    sym.name, sym.name, sym.name
                ),
            ));
        }
        if checked.symbols.iter().any(|s| s.tainted) {
            features.push((
                "[TAINTED] tracking".to_string(),
                "External input boundary — sanitize with `to number` (CLEAN) or pass safely via `exec [...]`".to_string(),
            ));
        }
        println!("\nConcept Mapping (Chant -> 1:1 Code Equivalents):");
        if features.is_empty() {
            println!("  (minimal top-level script -> fn main() / def main():)");
        } else {
            let mut seen = HashSet::new();
            let col_w = features.iter().map(|(c, _)| c.len()).max().unwrap_or(24).max(24);
            for (construct, concept) in features {
                if seen.insert(construct.clone()) {
                    println!("  {:<col_w$} -> {}", construct, concept);
                }
            }
        }
    }

    0
}

pub(crate) fn extract_leading_doc_comments(lines: &[&str], one_based_line: u32) -> Vec<String> {
    let mut idx = (one_based_line as usize).saturating_sub(1);
    let mut collected = Vec::new();
    while idx > 0 {
        idx -= 1;
        let trimmed = lines[idx].trim_start();
        if let Some(rest) = trimmed.strip_prefix('#') {
            if rest.starts_with('!') {
                break;
            }
            let cleaned = rest.strip_prefix(' ').unwrap_or(rest);
            collected.push(cleaned.to_string());
        } else {
            break;
        }
    }
    collected.reverse();
    collected
}

fn print_c_for_function(path: &str, fn_name: &str, checked: &CheckedProgram<'_>) -> i32 {
    let opts = c_backend::EmitCOptions {
        emit_line_directives: false,
        source_filename: Some(path.to_string()),
        readable_comments: true,
        task_lines: std::collections::HashMap::new(),
    };
    let c_code = c_backend::emit_c_with_options(checked, &opts);
    let needle = if fn_name == "main" {
        "int main(".to_string()
    } else {
        format!("chant_task_{fn_name}(")
    };
    let lines: Vec<&str> = c_code.lines().collect();
    let Some(sig_idx) = lines.iter().position(|l| l.contains(&needle) && l.contains('{')) else {
        eprintln!("Function `{fn_name}` not found in C output of `{path}` (may be dead-code eliminated or folded).");
        let avail: Vec<String> = checked
            .program
            .root
            .iter()
            .filter_map(|&sid| match &checked.program.stmt(sid).kind {
                StmtKind::Task { name, .. } => Some((*name).to_string()),
                _ => None,
            })
            .collect();
        if !avail.is_empty() {
            eprintln!("Available tasks: {}", avail.join(", "));
        }
        return 1;
    };
    let mut start = sig_idx;
    while start > 0 && lines[start - 1].trim_start().starts_with("/*") {
        start -= 1;
    }
    let mut depth = 0i32;
    for line in &lines[start..] {
        println!("{line}");
        for ch in line.chars() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        if depth == 0 && line.contains('}') {
            break;
        }
    }
    0
}

fn enum_tag_info(variant_count: usize) -> (&'static str, usize) {
    if variant_count <= 256 {
        ("uint8_t", 1)
    } else if variant_count <= 65536 {
        ("uint16_t", 2)
    } else {
        ("uint32_t", 4)
    }
}

fn print_type_memory_layout(
    path: &str,
    type_name: &str,
    enums: &[chant_core::ast::EnumDef],
) -> i32 {
    if let Some(def) = enums.iter().find(|e| e.name == type_name) {
        let (tag_ty, bytes) = enum_tag_info(def.variants.len());
        println!("Memory Layout: {path} :: enum {}", def.name);
        println!("  size: {bytes} byte(s), align: {bytes} byte(s), padding: 0 byte(s)");
        println!("  optimization: auto-shrink enum tag -> `typedef {tag_ty} chant_enum_{};`", def.name);
        println!("  offset | size | field / [PADDING]");
        println!("  -------+------+------------------");
        println!(
            "  0      | {:<4} | tag ({tag_ty}: {})",
            bytes,
            def.variants
                .iter()
                .enumerate()
                .map(|(i, v)| format!("{v}={i}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        return 0;
    }

    match type_name.to_ascii_uppercase().as_str() {
        "()" | "UNIT" => {
            println!("Memory Layout: {path} :: () (UNIT)");
            println!("  size: 0 byte(s), align: 1 byte(s), padding: 0 byte(s)");
            println!("  optimization: Zero-Sized Type (ZST) eliminated from C stack and signatures");
            println!("  offset | size | field / [PADDING]");
            println!("  -------+------+------------------");
            println!("  -      | 0    | (eliminated ZST)");
            0
        }
        "FLAG" | "BOOL" => {
            println!("Memory Layout: {path} :: FLAG");
            println!("  size: 1 byte(s), align: 1 byte(s), padding: 0 byte(s)");
            println!("  offset | size | field / [PADDING]");
            println!("  -------+------+------------------");
            println!("  0      | 1    | value (bool: 0=false, 1=true)");
            0
        }
        "OPTION<BOOL>" | "OPTION<FLAG>" => {
            println!("Memory Layout: {path} :: Option<bool>");
            println!("  size: 1 byte(s), align: 1 byte(s), padding: 0 byte(s)");
            println!("  optimization: niche optimization (0=false, 1=true, 2=None; zero tag overhead)");
            println!("  offset | size | field / [PADDING]");
            println!("  -------+------+------------------");
            println!("  0      | 1    | niche uint8_t (0=false, 1=true, 2=None)");
            0
        }
        "SLICE" => {
            println!("Memory Layout: {path} :: SLICE (ChantSlice)");
            println!("  size: 16 byte(s), align: 8 byte(s), padding: 0 byte(s)");
            println!("  optimization: zero-copy view (ptr + len, no heap allocation)");
            println!("  offset | size | field / [PADDING]");
            println!("  -------+------+------------------");
            println!("  0      | 8    | ptr (const char *)");
            println!("  8      | 8    | len (size_t)");
            0
        }
        "OPTION<SLICE>" => {
            println!("Memory Layout: {path} :: Option<SLICE>");
            println!("  size: 16 byte(s), align: 8 byte(s), padding: 0 byte(s)");
            println!("  optimization: niche optimization (ptr == NULL encodes None; zero tag overhead)");
            println!("  offset | size | field / [PADDING]");
            println!("  -------+------+------------------");
            println!("  0      | 8    | ptr (const char *, NULL = None)");
            println!("  8      | 8    | len (size_t)");
            0
        }
        "NUMBER" => {
            println!("Memory Layout: {path} :: NUMBER");
            println!("  size: 8 byte(s), align: 8 byte(s), padding: 0 byte(s)");
            println!("  offset | size | field / [PADDING]");
            println!("  -------+------+------------------");
            println!("  0      | 8    | value (IEEE-754 double)");
            0
        }
        "TEXT" => {
            println!("Memory Layout: {path} :: TEXT");
            println!("  size: 8 byte(s), align: 8 byte(s), padding: 0 byte(s)");
            println!("  offset | size | field / [PADDING]");
            println!("  -------+------+------------------");
            println!("  0      | 8    | ptr (const char *)");
            0
        }
        _ => {
            eprintln!("Unknown type `{type_name}` in `{path}`.");
            if !enums.is_empty() {
                let names: Vec<&str> = enums.iter().map(|e| e.name.as_str()).collect();
                eprintln!("Available enums in file: {}", names.join(", "));
            }
            eprintln!("Built-in types: NUMBER, TEXT, FLAG, SLICE, UNIT, Option<bool>, Option<SLICE>");
            1
        }
    }
}

fn cmd_fix(args: &[String]) -> i32 {
    let mut dry_run = false;
    let mut file_path: Option<&str> = None;
    for arg in args {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}`.\nUsage: chant fix [--dry-run] <file.chs>");
                return 1;
            }
            a => {
                if file_path.is_some() {
                    eprintln!("Usage: chant fix [--dry-run] <file.chs>");
                    return 1;
                }
                file_path = Some(a);
            }
        }
    }
    let Some(path) = file_path else {
        eprintln!("Usage: chant fix [--dry-run] <file.chs>");
        return 1;
    };
    let Ok(source) = fs::read_to_string(path) else {
        eprintln!("Failed to read `{path}`.");
        return 1;
    };

    let mut lines: Vec<String> = source.lines().map(str::to_string).collect();
    let had_trailing_nl = source.ends_with('\n');
    let mut changed = false;

    match chant_core::compile_frontend(&source) {
        Ok(checked) => {
            for w in &checked.warnings {
                if w.code == "W001" && w.title == "Dead `mut` Binding" {
                    let idx = w.span.line.saturating_sub(1) as usize;
                    if let Some(line) = lines.get_mut(idx) {
                        let indent_len = line.len() - line.trim_start().len();
                        let trimmed = &line[indent_len..];
                        if let Some(rest) = trimmed.strip_prefix("mut ") {
                            *line = format!("{}{rest}", &line[..indent_len]);
                            changed = true;
                        }
                    }
                }
            }
        }
        Err(errs) => {
            for e in &errs {
                if e.code == "E002" {
                    if let Some(rest) = e.reason.strip_prefix("Cannot mutate `") {
                        if let Some(var_name) = rest.split('`').next() {
                            let err_line = e.span.line.saturating_sub(1) as usize;
                            for idx in (0..err_line.min(lines.len())).rev() {
                                let indent_len = lines[idx].len() - lines[idx].trim_start().len();
                                let trimmed = &lines[idx][indent_len..];
                                if trimmed.starts_with(&format!("{var_name}:")) {
                                    lines[idx] = format!("{}mut {trimmed}", &lines[idx][..indent_len]);
                                    changed = true;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !changed {
        println!("No mechanical fixes needed in `{path}`.");
        return 0;
    }

    let orig_lines: Vec<&str> = source.lines().collect();
    println!("--- a/{path}");
    println!("+++ b/{path}");
    for (idx, (old, new)) in orig_lines.iter().zip(lines.iter()).enumerate() {
        if *old != new.as_str() {
            println!("@@ -{},1 +{},1 @@", idx + 1, idx + 1);
            println!("-{old}");
            println!("+{new}");
        }
    }

    if dry_run {
        return 0;
    }

    let mut new_source = lines.join("\n");
    if had_trailing_nl {
        new_source.push('\n');
    }
    if let Err(e) = fs::write(path, &new_source) {
        eprintln!("Failed to write `{path}`: {e}");
        return 1;
    }
    if let Err(errs) = chant_core::compile_frontend(&new_source) {
        for d in errs {
            eprintln!("{}", d.render(&new_source, path));
        }
        return 1;
    }
    println!("Applied fix(es) to `{path}`.");
    0
}

fn find_exercises_dir(override_dir: Option<&str>) -> Option<PathBuf> {
    if let Some(d) = override_dir {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
        return None;
    }
    let local = PathBuf::from("exercises");
    if local.is_dir() {
        return Some(local);
    }
    let fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("exercises");
    if fallback.is_dir() {
        return Some(fallback);
    }
    None
}

fn list_exercises(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("chs"))
        .collect();
    files.sort();
    files
}

fn resolve_exercise<'a>(files: &'a [PathBuf], query: &str) -> Option<&'a PathBuf> {
    let q = query.trim();
    files.iter().find(|p| {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        stem == q || name == q || stem.starts_with(&format!("{q}_")) || stem.starts_with(q)
    })
}

fn strict_check_exercise(path: &Path) -> Result<(), (String, String)> {
    let source = fs::read_to_string(path)
        .map_err(|e| ("IO".to_string(), format!("Failed to read `{}`: {e}", path.display())))?;
    let path_str = path.to_string_lossy().to_string();
    match chant_core::compile_frontend(&source) {
        Ok(checked) => {
            if let Some(w) = checked.warnings.first() {
                Err((w.code.to_string(), w.render(&source, &path_str)))
            } else {
                Ok(())
            }
        }
        Err(errs) => {
            let first = &errs[0];
            Err((first.code.to_string(), first.render(&source, &path_str)))
        }
    }
}

fn cmd_learn(args: &[String]) -> i32 {
    let mut dir_override: Option<String> = None;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--dir" {
            if i + 1 >= args.len() {
                eprintln!("Expected directory path after `--dir`.");
                return 1;
            }
            dir_override = Some(args[i + 1].clone());
            i += 2;
        } else {
            rest.push(args[i].clone());
            i += 1;
        }
    }

    let Some(dir) = find_exercises_dir(dir_override.as_deref()) else {
        eprintln!("Could not locate `exercises/` directory.");
        return 1;
    };
    let files = list_exercises(&dir);
    if files.is_empty() {
        eprintln!("No `.chs` exercises found in `{}`.", dir.display());
        return 1;
    }

    let sub = rest.first().map(String::as_str).unwrap_or("status");
    match sub {
        "status" => {
            let mut passed = 0usize;
            let mut next_pending: Option<String> = None;
            println!("Chant Learn Status ({}):", dir.display());
            for f in &files {
                let name = f.file_name().and_then(|s| s.to_str()).unwrap_or("");
                match strict_check_exercise(f) {
                    Ok(()) => {
                        passed += 1;
                        println!("  [PASS] {name}");
                    }
                    Err((code, _)) => {
                        if next_pending.is_none() {
                            next_pending = Some(name.to_string());
                        }
                        println!("  [FAIL] {name:<28} ({code})");
                    }
                }
            }
            println!("Progress: {passed}/{} exercise(s) passing.", files.len());
            if let Some(next) = next_pending {
                println!("Next: edit `{}/{next}` and run `chant learn verify {next}`", dir.display());
            }
            0
        }
        "verify" => {
            let Some(target) = rest.get(1) else {
                eprintln!("Usage: chant learn verify <number_or_name>");
                return 1;
            };
            let Some(file) = resolve_exercise(&files, target) else {
                eprintln!("Exercise `{target}` not found in `{}`.", dir.display());
                return 1;
            };
            let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("");
            match strict_check_exercise(file) {
                Ok(()) => {
                    println!("[PASS] {name} passed `chant check --strict`!");
                    0
                }
                Err((code, rendered)) => {
                    eprintln!("[FAIL] {name} failed with [{code}]:\n{rendered}");
                    eprintln!("Tip: run `chant explain {code}` or `chant learn hint {target}`.");
                    1
                }
            }
        }
        "hint" => {
            let Some(target) = rest.get(1) else {
                eprintln!("Usage: chant learn hint <number_or_name>");
                return 1;
            };
            let Some(file) = resolve_exercise(&files, target) else {
                eprintln!("Exercise `{target}` not found in `{}`.", dir.display());
                return 1;
            };
            let Ok(src) = fs::read_to_string(file) else {
                eprintln!("Failed to read `{}`.", file.display());
                return 1;
            };
            let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("");
            println!("Hint for {name}:");
            for line in src.lines().take(3) {
                if let Some(comment) = line.strip_prefix('#') {
                    println!("  {}", comment.trim());
                }
            }
            0
        }
        other => {
            eprintln!("Unknown `learn` subcommand `{other}`.");
            eprintln!("Usage: chant learn [status | verify <id> | hint <id>] [--dir <path>]");
            1
        }
    }
}

fn collect_concept_mappings(checked: &CheckedProgram<'_>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for stmt in &checked.program.stmts {
        match &stmt.kind {
            StmtKind::Task {
                name,
                params,
                return_ty,
                ..
            } => {
                let ps_rust = params
                    .iter()
                    .map(|p| format!("{}: {}", p.name, p.ty))
                    .collect::<Vec<_>>()
                    .join(", ");
                let rt_rust = return_ty
                    .map(|t| format!(" -> {t}"))
                    .unwrap_or_default();
                let ps_py = params
                    .iter()
                    .map(|p| p.name.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                out.push((
                    format!("task ... ({name}({ps_rust}){rt_rust})"),
                    format!(
                        "Rust: fn {name}({ps_rust}){rt_rust} {{ ... }} | Python: def {name}({ps_py}): | Go: func {name}(...)"
                    ),
                ));
            }
            StmtKind::EachFileLine { item, .. } => {
                out.push((
                    format!("each {item} in file [path]:"),
                    format!(
                        "Rust: for {item} in BufReader::new(file).lines() | Go: for scanner.Scan() | Python: for {item} in f:"
                    ),
                ));
            }
            StmtKind::Each { item, list, .. } => {
                out.push((
                    format!("each {item} in [{list}]:"),
                    format!(
                        "Rust: for {item} in &{list} | Python: for {item} in {list}: | Go: for _, {item} := range {list}"
                    ),
                ));
            }
            StmtKind::Repeat { .. } => {
                out.push((
                    "repeat ... times:".to_string(),
                    "Rust: for _ in 0..n { ... } | Python: for _ in range(n): | Go: for i := 0; i < n; i++".to_string(),
                ));
            }
            StmtKind::Arg { .. } | StmtKind::Env { .. } | StmtKind::Ask { .. } => {
                out.push((
                    "arg / env -> [v] or ...".to_string(),
                    "Rust: env::args().nth(i).unwrap_or(...) | Python: sys.argv[i] | Go: os.Getenv(...)".to_string(),
                ));
            }
            StmtKind::ToNumber { source, target, .. } => {
                out.push((
                    format!("to number [{source}] -> [{target}]"),
                    format!(
                        "Rust: let {target}: f64 = {source}.trim().parse()?; | Python: {target} = float({source}) | Go: strconv.ParseFloat({source}, 64)"
                    ),
                ));
            }
            StmtKind::Read { .. } | StmtKind::Write { .. } => {
                out.push((
                    "read / write ... or ...".to_string(),
                    "Rust: fs::read_to_string(p)? | Go: os.ReadFile(p) | Python: with open(p) as f:".to_string(),
                ));
            }
            StmtKind::CaptureExec { .. } | StmtKind::RunExec { .. } => {
                out.push((
                    "exec [...] -> [out]".to_string(),
                    "Rust: Command::new(bin).args(rest).output()? | Go: exec.Command(bin, rest...).Output() | Python: subprocess.run([...])".to_string(),
                ));
            }
            StmtKind::Run { .. } | StmtKind::Capture { .. } => {
                out.push((
                    "run / capture".to_string(),
                    "Rust: Command::new(\"sh\").arg(\"-c\") | Python: subprocess.run(..., shell=True)".to_string(),
                ));
            }
            StmtKind::SplitDestruct { .. } => {
                out.push((
                    "split [s] by sep into [...]".to_string(),
                    "Rust: let [c0, c1, ..] = s.split(sep).collect::<Vec<_>>()[..] | Python: c0, c1 = s.split(sep)".to_string(),
                ));
            }
            StmtKind::If { inline: true, .. } => {
                out.push((
                    "skip/break/stop if ...".to_string(),
                    "Rust: if cond { continue; } | Python: if cond: continue | Go: if cond { continue }".to_string(),
                ));
            }
            StmtKind::If { .. } => {
                out.push((
                    "if ...:".to_string(),
                    "Rust: if cond { ... } | Python: if cond: | Go: if cond { ... } (strict bool)".to_string(),
                ));
            }
            StmtKind::Return { .. } => {
                out.push((
                    "return <expr>".to_string(),
                    "Rust: return expr; | Python: return expr | Go: return expr".to_string(),
                ));
            }
            StmtKind::Enum { name, variants, .. } => {
                let vars: Vec<&str> = variants.iter().map(|(v, _)| *v).collect();
                out.push((
                    format!("enum {name}: {}", vars.join(", ")),
                    format!(
                        "Rust: enum {name} {{ {} }} | Python: class {name}(Enum): ... | C: typedef enum",
                        vars.join(", ")
                    ),
                ));
            }
            StmtKind::Match { .. } => {
                out.push((
                    "match [x]: ... -> ...".to_string(),
                    "Rust: match x { ... } | Python: match x: | C: switch (x) { ... }".to_string(),
                ));
            }
            StmtKind::Test { .. } | StmtKind::Assert { .. } => {
                out.push((
                    "test \"...\" / assert ...".to_string(),
                    "Rust: #[test] fn name() { assert!(cond); } | Python: def test_(): assert cond | Go: func Test(t *testing.T)".to_string(),
                ));
            }
            _ => {}
        }
    }
    for expr in &checked.program.exprs {
        if let ExprKind::Unary {
            op: UnaryOp::Lower | UnaryOp::Upper | UnaryOp::Trim,
            ..
        } = expr.kind
        {
            out.push((
                "trim [s] |> lower".to_string(),
                "Rust: s.trim().to_ascii_lowercase() | Python: s.strip().lower() | Go: strings.ToLower(strings.TrimSpace(s))".to_string(),
            ));
            break;
        }
    }
    out
}

fn inspect_tasks(program: &Program<'_>) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for &sid in &program.root {
        if let StmtKind::Task {
            name,
            params,
            return_ty,
            ..
        } = &program.stmts[sid.0 as usize].kind
        {
            let params_str = params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect::<Vec<_>>()
                .join(", ");
            let sig = match return_ty {
                Some(rt) => format!("{name}({params_str}) -> {rt}"),
                None => format!("{name}({params_str})"),
            };
            let mut visiting = HashSet::new();
            let pure = task_is_pure(program, name, &mut visiting);
            out.push((sig, pure));
        }
    }
    out
}

pub(crate) fn task_is_pure<'a>(program: &Program<'a>, name: &'a str, visiting: &mut HashSet<&'a str>) -> bool {
    if matches!(
        name,
        "wrapping_add"
        | "byte_at"
            | "wrapping_sub"
            | "wrapping_mul"
            | "checked_add"
            | "checked_sub"
            | "checked_mul"
    ) {
        return true;
    }
    if !visiting.insert(name) {
        return true;
    }
    let found = program.root.iter().find_map(|&sid| {
        if let StmtKind::Task {
            name: tname,
            params,
            return_ty,
            body,
            ..
        } = &program.stmts[sid.0 as usize].kind
        {
            if *tname == name {
                return Some((params, return_ty, body));
            }
        }
        None
    });
    let Some((params, return_ty, body)) = found else {
        visiting.remove(name);
        return false;
    };
    if return_ty.is_none() {
        visiting.remove(name);
        return false;
    }
    let mut locals: HashSet<&'a str> = params.iter().map(|p| p.name).collect();
    collect_block_locals(program, body, &mut locals);
    let res = block_is_pure(program, body, &locals, visiting);
    visiting.remove(name);
    res
}

fn collect_block_locals<'a>(program: &Program<'a>, stmts: &[StmtId], locals: &mut HashSet<&'a str>) {
    for &sid in stmts {
        match &program.stmts[sid.0 as usize].kind {
            StmtKind::Decl { name, .. }
            | StmtKind::Ask { target: name, .. }
            | StmtKind::ToNumber { target: name, .. }
            | StmtKind::Read { target: name, .. }
            | StmtKind::Capture { target: name, .. }
            | StmtKind::Arg { target: name, .. }
            | StmtKind::CaptureExec { target: name, .. }
            | StmtKind::Env { target: name, .. }
            | StmtKind::MapGet { target: name, .. }
            | StmtKind::Extract { target: name, .. }
            | StmtKind::Calc { target: name, .. } => {
                locals.insert(*name);
            }
            StmtKind::SplitDestruct { targets, .. } => {
                for (t, _) in targets {
                    locals.insert(*t);
                }
            }
            StmtKind::If {
                then_body,
                else_body,
                ..
            } => {
                collect_block_locals(program, then_body, locals);
                if let Some(eb) = else_body {
                    collect_block_locals(program, eb, locals);
                }
            }
            StmtKind::Each { item, body, .. } | StmtKind::EachFileLine { item, body, .. } => {
                locals.insert(*item);
                collect_block_locals(program, body, locals);
            }
            StmtKind::Repeat { body, .. } => {
                collect_block_locals(program, body, locals);
            }
            StmtKind::Match { arms, .. } => {
                for arm in arms {
                    collect_block_locals(program, &arm.body, locals);
                }
            }
            StmtKind::LetElse { else_body, .. } => {
                collect_block_locals(program, else_body, locals);
            }
            _ => {}
        }
    }
}

fn block_is_pure<'a>(
    program: &Program<'a>,
    stmts: &[StmtId],
    locals: &HashSet<&'a str>,
    visiting: &mut HashSet<&'a str>,
) -> bool {
    for &sid in stmts {
        match &program.stmts[sid.0 as usize].kind {
            StmtKind::Show { .. }
            | StmtKind::Stop { .. }
            | StmtKind::Exit { .. }
            | StmtKind::Sleep { .. }
            | StmtKind::Ask { .. }
            | StmtKind::Read { .. }
            | StmtKind::Write { .. }
            | StmtKind::Run { .. }
            | StmtKind::RunExec { .. }
            | StmtKind::Capture { .. }
            | StmtKind::CaptureExec { .. }
            | StmtKind::Arg { .. }
            | StmtKind::Env { .. }
            | StmtKind::EachFileLine { .. } => return false,
            StmtKind::Decl { value: Some(value), .. } => {
                if !expr_is_pure(program, *value, visiting) {
                    return false;
                }
            }
            StmtKind::Decl { value: None, .. } => {}
            StmtKind::Assign { name, value, .. } => {
                if !locals.contains(*name) {
                    return false;
                }
                if let Some(v) = value {
                    if !expr_is_pure(program, *v, visiting) {
                        return false;
                    }
                }
            }
            StmtKind::Calc { expr, target, .. } => {
                if !locals.contains(*target) || !expr_is_pure(program, *expr, visiting) {
                    return false;
                }
            }
            StmtKind::Return { value } => {
                if let Some(v) = value {
                    if !expr_is_pure(program, *v, visiting) {
                        return false;
                    }
                }
            }
            StmtKind::Defer { body } | StmtKind::ErrDefer { body } => {
                if !block_is_pure(program, body, locals, visiting) {
                    return false;
                }
            }
            StmtKind::StaticAssert { .. } => {}
            StmtKind::ToNumber { target, .. } => {
                if !locals.contains(*target) {
                    return false;
                }
            }
            StmtKind::SplitDestruct {
                text, sep, targets, ..
            } => {
                if targets.iter().any(|(t, _)| !locals.contains(*t))
                    || !expr_is_pure(program, *text, visiting)
                    || !expr_is_pure(program, *sep, visiting)
                {
                    return false;
                }
            }
            StmtKind::MapGet {
                key,
                target,
                default_val,
                ..
            } => {
                if !locals.contains(*target) || !expr_is_pure(program, *key, visiting) {
                    return false;
                }
                if let Some(d) = default_val {
                    if !expr_is_pure(program, *d, visiting) {
                        return false;
                    }
                }
            }
            StmtKind::Extract { source, target, .. } => {
                if !locals.contains(*target) || !expr_is_pure(program, *source, visiting) {
                    return false;
                }
            }
            StmtKind::Add { list, value, .. } | StmtKind::Remove { list, value, .. } => {
                if !locals.contains(*list) || !expr_is_pure(program, *value, visiting) {
                    return false;
                }
            }
            StmtKind::MapSet {
                map, key, value, ..
            } => {
                if !locals.contains(*map)
                    || !expr_is_pure(program, *key, visiting)
                    || !expr_is_pure(program, *value, visiting)
                {
                    return false;
                }
            }
            StmtKind::MapRemove { map, key, .. } => {
                if !locals.contains(*map) || !expr_is_pure(program, *key, visiting) {
                    return false;
                }
            }
            StmtKind::If {
                cond,
                then_body,
                else_body,
                ..
            } => {
                if !expr_is_pure(program, *cond, visiting)
                    || !block_is_pure(program, then_body, locals, visiting)
                    || else_body
                        .as_ref()
                        .is_some_and(|eb| !block_is_pure(program, eb, locals, visiting))
                {
                    return false;
                }
            }
            StmtKind::Each { body, .. } | StmtKind::EachRange { body, .. } => {
                if !block_is_pure(program, body, locals, visiting) {
                    return false;
                }
            }
            StmtKind::Repeat { body, .. } => {
                if !block_is_pure(program, body, locals, visiting) {
                    return false;
                }
            }
            StmtKind::Match { arms, .. } => {
                if arms
                    .iter()
                    .any(|arm| !block_is_pure(program, &arm.body, locals, visiting))
                {
                    return false;
                }
            }
            StmtKind::LetElse {
                expr, else_body, ..
            } => {
                if !expr_is_pure(program, *expr, visiting)
                    || !block_is_pure(program, else_body, locals, visiting)
                {
                    return false;
                }
            }
            StmtKind::Do { name, .. } => {
                if !task_is_pure(program, name, visiting) {
                    return false;
                }
            }
            StmtKind::Call { name, args, .. } => {
                if !task_is_pure(program, name, visiting)
                    || args.iter().any(|&a| !expr_is_pure(program, a, visiting))
                {
                    return false;
                }
            }
            StmtKind::Break { .. } | StmtKind::Skip { .. } => {}
            StmtKind::Task { .. }
            | StmtKind::Enum { .. }
            | StmtKind::Contract { .. }
            | StmtKind::Import { .. }
            | StmtKind::Test { .. }
            | StmtKind::Bench { .. }
            | StmtKind::Assert { .. }
            | StmtKind::AssertEq { .. } => {}
        }
    }
    true
}

fn expr_is_pure<'a>(
    program: &Program<'a>,
    id: ExprId,
    visiting: &mut HashSet<&'a str>,
) -> bool {
    match &program.exprs[id.0 as usize].kind {
        ExprKind::Exists(_) | ExprKind::NotExists(_) | ExprKind::FilesIn(_) => false,
        ExprKind::Call { name, args, .. } => {
            task_is_pure(program, name, visiting)
                && args.iter().all(|&a| expr_is_pure(program, a, visiting))
        }
        ExprKind::Unary { expr, .. }
        | ExprKind::IsEmpty(expr)
        | ExprKind::IsNotEmpty(expr)
        | ExprKind::CountOf(expr) => expr_is_pure(program, *expr, visiting),
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Split { text: lhs, sep: rhs }
        | ExprKind::Join { list: lhs, sep: rhs } => {
            expr_is_pure(program, *lhs, visiting) && expr_is_pure(program, *rhs, visiting)
        }
        ExprKind::Replace { old, new, text } => {
            expr_is_pure(program, *old, visiting)
                && expr_is_pure(program, *new, visiting)
                && expr_is_pure(program, *text, visiting)
        }
        ExprKind::ListAt {
            list,
            index,
            default,
        } => {
            expr_is_pure(program, *list, visiting)
                && expr_is_pure(program, *index, visiting)
                && default
                    .map(|d| expr_is_pure(program, d, visiting))
                    .unwrap_or(true)
        }
        ExprKind::SliceRange { target, start, end } => {
            expr_is_pure(program, *target, visiting)
                && start.is_none_or(|s| expr_is_pure(program, s, visiting))
                && end.is_none_or(|e| expr_is_pure(program, e, visiting))
        }
        ExprKind::List(items) => items.iter().all(|&i| expr_is_pure(program, i, visiting)),
        ExprKind::FStr { parts, .. } => parts.iter().all(|p| match p {
            chant_core::ast::FStrPart::Lit(_) => true,
            chant_core::ast::FStrPart::Expr(eid) => expr_is_pure(program, *eid, visiting),
        }),
        ExprKind::Str { .. }
        | ExprKind::Num { .. }
        | ExprKind::Bool(_)
        | ExprKind::MapInit(_)
        | ExprKind::Var(_)
        | ExprKind::Args
        | ExprKind::Now
        | ExprKind::Timestamp
        | ExprKind::Os
        | ExprKind::Arch
        | ExprKind::EmbedAsset { .. }
        | ExprKind::EnumVariant { .. }
        | ExprKind::Unit => true,
        ExprKind::ResultOk(inner)
        | ExprKind::ResultErr(inner)
        | ExprKind::ResultIsOk(inner)
        | ExprKind::Try(inner)
        | ExprKind::MapErr { expr: inner, .. } => expr_is_pure(program, *inner, visiting),
    }
}

fn has_pure_doc_annotation(source: &str, task_line: u32, task_name: &str) -> bool {
    let lines: Vec<&str> = source.lines().collect();
    let idx = task_line.saturating_sub(1) as usize;
    let Some(line) = lines.get(idx) else {
        return false;
    };
    if !line.trim_start().starts_with(&format!("task {task_name}")) {
        return false;
    }
    let mut cur = idx;
    while cur > 0 {
        cur -= 1;
        let trimmed = lines[cur].trim();
        if !trimmed.starts_with('#') {
            break;
        }
        if trimmed.contains("@pure") {
            return true;
        }
    }
    false
}

pub(crate) fn check_pure_annotations(
    loaded: &LoadedSources,
    checked: &CheckedProgram<'_>,
) -> Vec<chant_core::FileDiagnostic> {
    let mut diags = Vec::new();
    for &sid in &checked.program.root {
        let stmt = &checked.program.stmts[sid.0 as usize];
        if let StmtKind::Task {
            name,
            return_ty,
            body,
            ..
        } = &stmt.kind
        {
            let owner_file = loaded
                .files
                .iter()
                .find(|f| has_pure_doc_annotation(&f.source, stmt.span.line, name));
            let Some(file) = owner_file else {
                continue;
            };
            if return_ty.is_none() {
                diags.push(chant_core::FileDiagnostic {
                    path: file.path.clone(),
                    source: file.source.clone(),
                    diag: chant_core::diagnostics::Diagnostic::error(
                        "E014",
                        "Purity Violation in `@pure` Task",
                        format!("Task `{name}` is annotated `# @pure`, but has no return type `-> <TYPE>`."),
                        format!("Add `-> <TYPE>` to `{name}` or remove the `# @pure` annotation."),
                        stmt.span,
                    ),
                });
                continue;
            }
            let mut visiting = HashSet::new();
            visiting.insert(*name);
            let mut locals = HashSet::new();
            if let StmtKind::Task { params, .. } = &stmt.kind {
                for p in params {
                    locals.insert(p.name);
                }
            }
            collect_block_locals(&checked.program, body, &mut locals);
            if let Some((v_span, op_name)) =
                block_purity_violation(&checked.program, body, &locals, &mut visiting)
            {
                diags.push(chant_core::FileDiagnostic {
                    path: file.path.clone(),
                    source: file.source.clone(),
                    diag: chant_core::diagnostics::Diagnostic::error(
                        "E014",
                        "Purity Violation in `@pure` Task",
                        format!(
                            "Task `{name}` is annotated `# @pure`, but performs impure operation `{op_name}`."
                        ),
                        format!(
                            "Move `{op_name}` outside `{name}` or remove the `# @pure` annotation."
                        ),
                        v_span,
                    ),
                });
            }
        }
    }
    diags
}

fn block_purity_violation<'a>(
    program: &Program<'a>,
    stmts: &[StmtId],
    locals: &HashSet<&'a str>,
    visiting: &mut HashSet<&'a str>,
) -> Option<(chant_core::span::Span, String)> {
    for &sid in stmts {
        let stmt = &program.stmts[sid.0 as usize];
        match &stmt.kind {
            StmtKind::Show { .. } => return Some((stmt.span, "show".to_string())),
            StmtKind::Stop { .. } => return Some((stmt.span, "stop".to_string())),
            StmtKind::Exit { .. } => return Some((stmt.span, "exit".to_string())),
            StmtKind::Sleep { .. } => return Some((stmt.span, "sleep".to_string())),
            StmtKind::Ask { .. } => return Some((stmt.span, "ask".to_string())),
            StmtKind::Read { .. } => return Some((stmt.span, "read".to_string())),
            StmtKind::Write { .. } => return Some((stmt.span, "write".to_string())),
            StmtKind::Run { .. } => return Some((stmt.span, "run".to_string())),
            StmtKind::RunExec { .. } => return Some((stmt.span, "run exec".to_string())),
            StmtKind::Capture { .. } => return Some((stmt.span, "capture".to_string())),
            StmtKind::CaptureExec { .. } => return Some((stmt.span, "capture exec".to_string())),
            StmtKind::Arg { .. } => return Some((stmt.span, "arg".to_string())),
            StmtKind::Env { .. } => return Some((stmt.span, "env".to_string())),
            StmtKind::EachFileLine { .. } => return Some((stmt.span, "each line in file".to_string())),
            StmtKind::Decl { value: Some(value), .. } => {
                if let Some(v) = expr_purity_violation(program, *value, visiting) {
                    return Some(v);
                }
            }
            StmtKind::Decl { value: None, .. } => {}
            StmtKind::Assign { name, value, .. } => {
                if !locals.contains(*name) {
                    return Some((stmt.span, format!("external mutation on `{name}`")));
                }
                if let Some(v) = value {
                    if let Some(err) = expr_purity_violation(program, *v, visiting) {
                        return Some(err);
                    }
                }
            }
            StmtKind::Calc { expr, target, .. } => {
                if !locals.contains(*target) {
                    return Some((stmt.span, format!("external mutation on `{target}`")));
                }
                if let Some(err) = expr_purity_violation(program, *expr, visiting) {
                    return Some(err);
                }
            }
            StmtKind::Return { value } => {
                if let Some(v) = value {
                    if let Some(err) = expr_purity_violation(program, *v, visiting) {
                        return Some(err);
                    }
                }
            }
            StmtKind::Defer { body } => {
                if let Some(err) = block_purity_violation(program, body, locals, visiting) {
                    return Some(err);
                }
            }
            StmtKind::If {
                cond,
                then_body,
                else_body,
                ..
            } => {
                if let Some(err) = expr_purity_violation(program, *cond, visiting) {
                    return Some(err);
                }
                if let Some(err) = block_purity_violation(program, then_body, locals, visiting) {
                    return Some(err);
                }
                if let Some(eb) = else_body {
                    if let Some(err) = block_purity_violation(program, eb, locals, visiting) {
                        return Some(err);
                    }
                }
            }
            StmtKind::Each { body, .. } | StmtKind::Repeat { body, .. } => {
                if let Some(err) = block_purity_violation(program, body, locals, visiting) {
                    return Some(err);
                }
            }
            StmtKind::Match { arms, .. } => {
                for arm in arms {
                    if let Some(err) = block_purity_violation(program, &arm.body, locals, visiting) {
                        return Some(err);
                    }
                }
            }
            StmtKind::LetElse {
                expr, else_body, ..
            } => {
                if let Some(err) = expr_purity_violation(program, *expr, visiting) {
                    return Some(err);
                }
                if let Some(err) = block_purity_violation(program, else_body, locals, visiting) {
                    return Some(err);
                }
            }
            StmtKind::Do { name, .. } => {
                if !task_is_pure(program, name, visiting) {
                    return Some((stmt.span, format!("impure task `{name}`")));
                }
            }
            StmtKind::Call { name, args, .. } => {
                if !task_is_pure(program, name, visiting) {
                    return Some((stmt.span, format!("impure task `{name}`")));
                }
                for &a in args {
                    if let Some(err) = expr_purity_violation(program, a, visiting) {
                        return Some(err);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn expr_purity_violation<'a>(
    program: &Program<'a>,
    id: ExprId,
    visiting: &mut HashSet<&'a str>,
) -> Option<(chant_core::span::Span, String)> {
    let expr = &program.exprs[id.0 as usize];
    match &expr.kind {
        ExprKind::FStr { parts, .. } => {
            for p in parts {
                if let chant_core::ast::FStrPart::Expr(eid) = p {
                    if let Some(err) = expr_purity_violation(program, *eid, visiting) {
                        return Some(err);
                    }
                }
            }
            None
        }
        ExprKind::Exists(_) | ExprKind::NotExists(_) => {
            Some((expr.span, "exists".to_string()))
        }
        ExprKind::FilesIn(_) => Some((expr.span, "files in".to_string())),
        ExprKind::Call { name, args, .. } => {
            if !task_is_pure(program, name, visiting) {
                return Some((expr.span, format!("impure task `{name}`")));
            }
            for &a in args {
                if let Some(err) = expr_purity_violation(program, a, visiting) {
                    return Some(err);
                }
            }
            None
        }
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::IsEmpty(inner)
        | ExprKind::IsNotEmpty(inner)
        | ExprKind::CountOf(inner) => expr_purity_violation(program, *inner, visiting),
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Split { text: lhs, sep: rhs }
        | ExprKind::Join { list: lhs, sep: rhs } => {
            expr_purity_violation(program, *lhs, visiting)
                .or_else(|| expr_purity_violation(program, *rhs, visiting))
        }
        ExprKind::Replace { old, new, text } => expr_purity_violation(program, *old, visiting)
            .or_else(|| expr_purity_violation(program, *new, visiting))
            .or_else(|| expr_purity_violation(program, *text, visiting)),
        ExprKind::ListAt {
            list,
            index,
            default,
        } => expr_purity_violation(program, *list, visiting)
            .or_else(|| expr_purity_violation(program, *index, visiting))
            .or_else(|| {
                default
                    .and_then(|d| expr_purity_violation(program, d, visiting))
            }),
        ExprKind::SliceRange { target, start, end } => expr_purity_violation(program, *target, visiting)
            .or_else(|| start.and_then(|s| expr_purity_violation(program, s, visiting)))
            .or_else(|| end.and_then(|e| expr_purity_violation(program, e, visiting))),
        ExprKind::List(items) => {
            for &it in items {
                if let Some(err) = expr_purity_violation(program, it, visiting) {
                    return Some(err);
                }
            }
            None
        }
        _ => None,
    }
}

fn fnv1a_64_build_key(
    loaded: &LoadedSources,
    mode_tag: &str,
    opts: BuildOptions,
    static_build: bool,
    musl_build: bool,
) -> u64 {
    const PRIME: u64 = 0x00000100000001b3;
    let mut h = fnv1a_64_loaded(loaded);
    for &b in mode_tag.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(PRIME);
    }
    let flags: u64 = (opts.release as u64)
        | ((opts.size as u64) << 1)
        | ((opts.native as u64) << 2)
        | ((opts.debug as u64) << 3)
        | ((opts.sanitize as u64) << 4)
        | ((static_build as u64) << 5)
        | ((musl_build as u64) << 6)
        | ((opts.strip as u64) << 7)
        | ((opts.split_debuginfo as u64) << 8);
    h ^= flags;
    h.wrapping_mul(PRIME)
}

fn set_executable_perms(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

fn cmd_test(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut sanitize = false;
    let mut no_cache = false;
    let mut filter: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sanitize" => {
                sanitize = true;
                i += 1;
            }
            "--no-cache" | "--clean" => {
                no_cache = true;
                i += 1;
            }
            "--filter" => {
                if i + 1 >= args.len() {
                    eprintln!("Expected substring after `--filter`.");
                    return 1;
                }
                filter = Some(args[i + 1].clone());
                no_cache = true;
                i += 2;
            }
            a if a.starts_with("--filter=") => {
                filter = Some(a["--filter=".len()..].to_string());
                no_cache = true;
                i += 1;
            }
            a if a.starts_with('-') => {
                eprintln!(
                    "Unknown flag `{a}` for `test`.\nUsage: chant test [--sanitize] [--no-cache] [--filter <substr>] <file.chs>"
                );
                return 1;
            }
            a => {
                if file_path.is_some() {
                    eprintln!("Usage: chant test [--sanitize] [--no-cache] [--filter <substr>] <file.chs>");
                    return 1;
                }
                file_path = Some(a);
                i += 1;
            }
        }
    }
    let Some(path) = file_path else {
        eprintln!("Usage: chant test [--sanitize] [--no-cache] [--filter <substr>] <file.chs>");
        return 1;
    };

    let Ok(source) = fs::read_to_string(path) else {
        eprintln!("Failed to read `{path}`.");
        return 1;
    };
    let Ok((loaded, checked)) = load_and_check(source, path, Some(Path::new(path))) else {
        return 1;
    };

    let test_count = checked
        .program
        .root
        .iter()
        .filter(|&&sid| matches!(checked.program.stmts[sid.0 as usize].kind, StmtKind::Test { .. }))
        .count();
    if test_count == 0 {
        println!("No tests found in `{path}` (0 passed, 0 failed).");
        return 0;
    }

    let opts = BuildOptions {
        sanitize,
        ..BuildOptions::default()
    };
    let key = fnv1a_64_build_key(loaded, "test", opts, false, false);
    let cache_dir = resolve_cache_dir();
    let cached_bin = cache_dir.join(format!("test-{key:016x}"));

    if !no_cache && cached_bin.is_file() {
        let status = run_binary_with_env(&cached_bin, &[], sanitize);
        return match status {
            Ok(st) => st.code().unwrap_or(1),
            Err(e) => {
                eprintln!("Failed to run cached tests for `{path}`: {e}");
                1
            }
        };
    }

    let c_code = c_backend::emit_c_tests_filtered(&checked, filter.as_deref());
    let pid = process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_bin = if !no_cache && fs::create_dir_all(&cache_dir).is_ok() {
        cache_dir.join(format!("test-{key:016x}.tmp.{pid}.{nanos}"))
    } else {
        PathBuf::from(format!("/tmp/chant_test_{pid}_{nanos}"))
    };
    if let Err(msg) = compile_c_with_opts(c_code, &tmp_bin, opts) {
        let _ = fs::remove_file(&tmp_bin);
        eprintln!("{msg}");
        return 1;
    }

    let run_target = if !no_cache && fs::rename(&tmp_bin, &cached_bin).is_ok() {
        &cached_bin
    } else {
        &tmp_bin
    };

    let status = run_binary_with_env(run_target, &[], sanitize);
    if no_cache || run_target == &tmp_bin {
        let _ = fs::remove_file(&tmp_bin);
    }
    match status {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("Failed to run compiled tests for `{path}`: {e}");
            1
        }
    }
}

fn cmd_build(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut static_build = false;
    let mut musl_build = false;
    let mut release_build = true;
    let mut debug_build = false;
    let mut size_opt = false;
    let mut native_arch = false;
    let mut checked_math = false;
    let mut strip_build = false;
    let mut split_debuginfo = false;
    let mut show_stats = false;
    let mut show_timings = false;
    let mut emit_c_flag = false;
    let mut emit_c_path: Option<PathBuf> = None;
    let mut no_cache = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                if i + 1 >= args.len() {
                    eprintln!("Expected output path after `-o`.");
                    return 1;
                }
                out_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--static" => {
                static_build = true;
                i += 1;
            }
            "--musl" | "--libc=musl" => {
                musl_build = true;
                i += 1;
            }
            "--libc=glibc" => {
                musl_build = false;
                i += 1;
            }
            a if a.starts_with("--libc=") => {
                let val = &a["--libc=".len()..];
                eprintln!(
                    "[E012] Unknown `--libc` Value `{val}`\n    Reason: Supported libc targets are `glibc` and `musl`.\n    How to fix: Pass `--libc=glibc` or `--libc=musl`."
                );
                return 1;
            }
            "--release" => {
                release_build = true;
                debug_build = false;
                i += 1;
            }
            "--debug" | "--fast-build" => {
                release_build = false;
                size_opt = false;
                debug_build = true;
                i += 1;
            }
            "--size" => {
                release_build = true;
                size_opt = true;
                debug_build = false;
                i += 1;
            }
            "--native" => {
                native_arch = true;
                i += 1;
            }
            "--checked-math" => {
                checked_math = true;
                i += 1;
            }
            "--strip" => {
                strip_build = true;
                i += 1;
            }
            "--split-debuginfo" => {
                split_debuginfo = true;
                i += 1;
            }
            "--stats" => {
                show_stats = true;
                i += 1;
            }
            "--timings" => {
                show_timings = true;
                i += 1;
            }
            "--emit-c" => {
                emit_c_flag = true;
                i += 1;
            }
            arg if arg.starts_with("--emit-c=") => {
                emit_c_flag = true;
                emit_c_path = Some(PathBuf::from(&arg["--emit-c=".len()..]));
                i += 1;
            }
            "--no-cache" | "--clean" => {
                no_cache = true;
                i += 1;
            }
            arg if arg.starts_with('-') => {
                eprintln!("Unknown flag `{arg}` for `build`.");
                return 1;
            }
            arg => {
                if file_path.is_some() {
                    eprintln!("Unexpected extra argument `{arg}`.");
                    return 1;
                }
                file_path = Some(arg);
                i += 1;
            }
        }
    }

    let Some(path) = file_path else {
        eprintln!(
            "Usage: chant build <file.chs> [--release|--size|--debug] [--native] [--musl] [--static] [--no-cache] [--stats] [-o <out>]"
        );
        return 1;
    };

    let out = out_path.unwrap_or_else(|| {
        let stem = Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("chant_out");
        PathBuf::from(stem)
    });

    let build_start = Instant::now();
    let Ok(source) = fs::read_to_string(path) else {
        eprintln!("Failed to read `{path}`.");
        return 1;
    };
    let mut t_lex_ms = 0.0f64;
    let mut t_parse_ms = 0.0f64;
    let t_check_ms;
    let (loaded, checked) = if show_timings && !source.contains("import ") {
        let Ok(loaded_val) = chant_core::load_sources(source, Some(Path::new(path))) else {
            return 1;
        };
        let loaded: &'static chant_core::LoadedSources = Box::leak(Box::new(loaded_val));
        let t0 = Instant::now();
        let tokens = match chant_core::lexer::tokenize(&loaded.files[0].source) {
            Ok(tk) => tk,
            Err(diags) => {
                for d in diags {
                    eprintln!("{}", d.render(&loaded.files[0].source, path));
                }
                return 1;
            }
        };
        t_lex_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let program = match chant_core::parser::parse(&tokens) {
            Ok(p) => p,
            Err(diags) => {
                for d in diags {
                    eprintln!("{}", d.render(&loaded.files[0].source, path));
                }
                return 1;
            }
        };
        t_parse_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let t2 = Instant::now();
        let checked = match chant_core::checker::check(program) {
            Ok(c) => c,
            Err(diags) => {
                for d in diags {
                    eprintln!("{}", d.render(&loaded.files[0].source, path));
                }
                return 1;
            }
        };
        t_check_ms = t2.elapsed().as_secs_f64() * 1000.0;
        (loaded, checked)
    } else {
        let t_fe = Instant::now();
        let Ok((loaded, checked)) = load_and_check(source, path, Some(Path::new(path))) else {
            return 1;
        };
        t_check_ms = t_fe.elapsed().as_secs_f64() * 1000.0;
        (loaded, checked)
    };

    if split_debuginfo && !tool_exists("objcopy", "--version") {
        eprintln!(
            "[E012] Missing `objcopy` Toolchain\n    Reason: `--split-debuginfo` requires `objcopy` (GNU binutils) to extract `.debug` symbols.\n    How to fix: Install `binutils` on the host or build without `--split-debuginfo`."
        );
        return 1;
    }

    let opts = BuildOptions {
        release: release_build,
        size: size_opt,
        native: native_arch,
        debug: debug_build,
        sanitize: false,
        checked_math,
        trace_mem: false,
        strip: strip_build || size_opt,
        split_debuginfo,
    };
    let key = fnv1a_64_build_key(loaded, "build", opts, static_build, musl_build);
    let cache_dir = resolve_cache_dir();
    let cached_bin = cache_dir.join(format!("build-{key:016x}"));

    let mut task_lines = std::collections::HashMap::new();
    for &sid in &checked.program.root {
        if let chant_core::ast::StmtKind::Task { name, name_span, .. } =
            &checked.program.stmt(sid).kind
        {
            task_lines.insert((*name).to_string(), name_span.line);
        }
    }
    let emit_opts = c_backend::EmitCOptions {
        emit_line_directives: true,
        source_filename: Some(path.to_string()),
        readable_comments: emit_c_flag,
        task_lines,
    };

    let t_ir_start = Instant::now();
    let ir = chant_core::compile_to_ir(&checked);
    let t_ir_ms = t_ir_start.elapsed().as_secs_f64() * 1000.0;

    let t_cg_start = Instant::now();
    let use_incremental_modules =
        loaded.files.len() > 1 && !emit_c_flag && !static_build && !musl_build && !no_cache;
    let generated_c = if use_incremental_modules {
        String::new()
    } else {
        c_backend::emit_c_from_ir_with_options(&ir, &emit_opts)
    };
    let t_cg_ms = t_cg_start.elapsed().as_secs_f64() * 1000.0;

    if emit_c_flag {
        let c_out = emit_c_path.unwrap_or_else(|| out.with_extension("c"));
        if let Err(e) = fs::write(&c_out, &generated_c) {
            eprintln!("Failed to write C output `{}`: {e}", c_out.display());
            return 1;
        }
        println!("Emitted C source to `{}`", c_out.display());
    }

    let mut cache_hit = false;
    let mut mod_counts: Option<(usize, usize)> = None;
    let t_cc_start = Instant::now();
    let toolchain_label = if !no_cache && !show_timings && cached_bin.is_file() && fs::copy(&cached_bin, &out).is_ok() {
        set_executable_perms(&out);
        cache_hit = true;
        None
    } else if musl_build {
        match compile_musl_static(&checked, &out, size_opt, native_arch) {
            Ok(tc) => {
                if opts.strip {
                    run_strip_on_elf(&out, size_opt);
                }
                Some(tc)
            }
            Err(msg) => {
                eprintln!("{msg}");
                return 1;
            }
        }
    } else if static_build {
        match compile_to_native_static(&checked, &out, release_build) {
            Ok(tc) => Some(tc),
            Err(msg) => {
                eprintln!("{msg}");
                return 1;
            }
        }
    } else if use_incremental_modules {
        match compile_modules_incremental(
            &ir,
            &emit_opts,
            loaded,
            &checked,
            &out,
            opts,
            &cache_dir,
        ) {
            Ok((compiled, cached)) => {
                mod_counts = Some((compiled, cached));
                if compiled == 0 && cached > 0 {
                    cache_hit = true;
                }
                None
            }
            Err(msg) => {
                eprintln!("{msg}");
                return 1;
            }
        }
    } else {
        if let Err(msg) = compile_c_with_opts(generated_c, &out, opts) {
            eprintln!("{msg}");
            return 1;
        }
        None
    };
    let t_cc_ms = t_cc_start.elapsed().as_secs_f64() * 1000.0;

    if !cache_hit && !no_cache && fs::create_dir_all(&cache_dir).is_ok() {
        let tmp_cache = cache_dir.join(format!("build-{key:016x}.tmp.{}", process::id()));
        if fs::copy(&out, &tmp_cache).is_ok() {
            set_executable_perms(&tmp_cache);
            let _ = fs::rename(&tmp_cache, &cached_bin);
        }
    }

    match fs::metadata(&out) {
        Ok(meta) => {
            let bytes = meta.len();
            let kb = bytes as f64 / 1024.0;
            if let Some(tc) = toolchain_label {
                println!(
                    "Built static `{}` via {tc} ({kb:.2} KB / {bytes} bytes)",
                    out.display()
                );
            } else if cache_hit {
                println!(
                    "Built `{}` ({kb:.2} KB / {bytes} bytes) [cached]",
                    out.display()
                );
            } else {
                println!("Built `{}` ({kb:.2} KB / {bytes} bytes)", out.display());
            }
            if show_stats {
                let elapsed_ms = build_start.elapsed().as_secs_f64() * 1000.0;
                let mode = if size_opt {
                    "size"
                } else if debug_build {
                    "debug"
                } else {
                    "release"
                };
                let arch_suffix = if native_arch { ", arch=native" } else { "" };
                let cache_tag = if cache_hit { ", cached=true" } else { "" };
                println!(
                    "Build stats: mode={mode}{arch_suffix}{cache_tag}, size={kb:.2} KB ({bytes} bytes), time={elapsed_ms:.2} ms"
                );
            }
            if show_timings {
                let total_ms = build_start.elapsed().as_secs_f64() * 1000.0;
                println!("Compile timings:");
                println!("  Lexer:                  {t_lex_ms:.2} ms");
                println!("  Parser:                 {t_parse_ms:.2} ms");
                println!("  Type & Safety Analysis: {t_check_ms:.2} ms");
                println!("  Staged Lowering / IR:   {t_ir_ms:.2} ms");
                println!("  C Codegen:              {t_cg_ms:.2} ms");
                println!("  C Compiler (gcc):       {t_cc_ms:.2} ms");
                if let Some((compiled, cached)) = mod_counts {
                    println!("  modules: {compiled} compiled, {cached} cached");
                }
                println!("  Total:                  {total_ms:.2} ms");
            }
            0
        }
        Err(e) => {
            eprintln!("Built binary but failed to inspect `{}`: {e}", out.display());
            1
        }
    }
}

fn write_temp_c_code(c_code: String) -> Result<PathBuf, String> {
    let pid = process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_c = PathBuf::from(format!("/tmp/chant_{pid}_{nanos}.c"));
    fs::write(&tmp_c, c_code)
        .map_err(|e| format!("Failed to write temporary C file `{}`: {e}", tmp_c.display()))?;
    Ok(tmp_c)
}

fn write_temp_c(checked: &CheckedProgram<'_>) -> Result<PathBuf, String> {
    write_temp_c_code(c_backend::emit_c(checked))
}

fn run_split_debuginfo(out: &Path) -> Result<(), String> {
    if !tool_exists("objcopy", "--version") {
        return Err(
            "[E012] Missing `objcopy` Toolchain\n    Reason: `--split-debuginfo` requires `objcopy` (GNU binutils) to extract `.debug` symbols.\n    How to fix: Install `binutils` on the host or build without `--split-debuginfo`."
                .to_string(),
        );
    }
    let dbg_path = PathBuf::from(format!("{}.debug", out.display()));
    let s1 = Command::new("objcopy")
        .args(["--only-keep-debug"])
        .arg(out)
        .arg(&dbg_path)
        .status()
        .map_err(|e| format!("Failed to invoke `objcopy --only-keep-debug`: {e}"))?;
    if !s1.success() {
        return Err("`objcopy --only-keep-debug` failed".to_string());
    }
    let s2 = Command::new("objcopy")
        .args(["--strip-debug"])
        .arg(out)
        .status()
        .map_err(|e| format!("Failed to invoke `objcopy --strip-debug`: {e}"))?;
    if !s2.success() {
        return Err("`objcopy --strip-debug` failed".to_string());
    }
    let dbg_arg = format!("--add-gnu-debuglink={}", dbg_path.display());
    let s3 = Command::new("objcopy")
        .arg(&dbg_arg)
        .arg(out)
        .status()
        .map_err(|e| format!("Failed to invoke `objcopy --add-gnu-debuglink`: {e}"))?;
    if !s3.success() {
        return Err("`objcopy --add-gnu-debuglink` failed".to_string());
    }
    Ok(())
}

fn run_strip_on_elf(out: &Path, extreme_size: bool) {
    if !tool_exists("strip", "--version") {
        return;
    }
    if extreme_size {
        let ok_extreme = Command::new("strip")
            .args([
                "--strip-all",
                "--remove-section=.comment",
                "--remove-section=.note.GNU-stack",
                "--remove-section=.note.ABI-tag",
            ])
            .arg(out)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok_extreme {
            return;
        }
    }
    let ok = Command::new("strip")
        .args([
            "--strip-all",
            "--remove-section=.comment",
            "--remove-section=.note.GNU-stack",
        ])
        .arg(out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = Command::new("strip")
            .args(["--strip-all"])
            .arg(out)
            .status();
    }
}

fn compile_musl_static(
    checked: &CheckedProgram<'_>,
    out: &Path,
    size_opt: bool,
    native_arch: bool,
) -> Result<&'static str, String> {
    let has_musl_gcc = tool_exists("musl-gcc", "--version");
    let has_clang = !has_musl_gcc && tool_exists("clang", "--version");
    if !has_musl_gcc && !has_clang {
        return Err(
            "[E012] Missing `musl` Toolchain\n    Reason: Neither `musl-gcc` nor `clang` was found in PATH for `--libc=musl` static linking.\n    How to fix: Install `musl-tools` (Debian/Ubuntu) or `musl` (Arch/Alpine), or build with `--libc=glibc`."
                .to_string(),
        );
    }
    let tmp_c = write_temp_c(checked)?;
    let mut args = if size_opt {
        vec!["-static", "-Os", "-fno-stack-protector", "-fomit-frame-pointer"]
    } else {
        vec!["-static", "-O2", "-fomit-frame-pointer"]
    };
    if native_arch {
        args.push("-march=native");
    }
    args.extend_from_slice(&[
        "-std=c99",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-fno-unwind-tables",
        "-fno-asynchronous-unwind-tables",
        "-fno-ident",
        "-ffunction-sections",
        "-fdata-sections",
        "-Wl,--gc-sections",
        "-Wl,-O1",
        "-Wl,--as-needed",
        "-Wl,--build-id=none",
    ]);
    let (compiler, res) = if has_musl_gcc {
        (
            "musl-gcc",
            Command::new("musl-gcc")
                .args(&args)
                .arg(&tmp_c)
                .arg("-o")
                .arg(out)
                .arg("-lm")
                .output(),
        )
    } else {
        let target_triple = if cfg!(target_arch = "aarch64") {
            "--target=aarch64-linux-musl"
        } else {
            "--target=x86_64-linux-musl"
        };
        (
            "clang (musl)",
            Command::new("clang")
                .arg(target_triple)
                .args(&args)
                .arg(&tmp_c)
                .arg("-o")
                .arg(out)
                .arg("-lm")
                .output(),
        )
    };
    let _ = fs::remove_file(&tmp_c);
    match res {
        Ok(o) if o.status.success() => Ok(compiler),
        Ok(o) => Err(format!(
            "[E012] `{compiler}` Static Link Failed\n    Reason: {}\n    How to fix: Ensure `musl-tools` / musl C runtime headers are installed, or build with `--libc=glibc`.",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Err(format!("Failed to invoke `{compiler}`: {e}")),
    }
}

#[derive(Clone, Copy, Default)]
struct BuildOptions {
    release: bool,
    size: bool,
    native: bool,
    debug: bool,
    sanitize: bool,
    checked_math: bool,
    trace_mem: bool,
    strip: bool,
    split_debuginfo: bool,
}

fn run_binary_with_env(
    bin: &Path,
    args: &[&str],
    sanitize: bool,
) -> std::io::Result<process::ExitStatus> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if sanitize {
        cmd.env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1");
        cmd.env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1");
    }
    cmd.status()
}

fn compile_to_native(
    checked: &CheckedProgram<'_>,
    out: &Path,
    release_build: bool,
) -> Result<(), String> {
    compile_c_with_opts(
        c_backend::emit_c(checked),
        out,
        BuildOptions {
            release: release_build,
            ..BuildOptions::default()
        },
    )
}

fn compile_modules_incremental(
    ir: &chant_core::ir::IrProgram,
    emit_opts: &c_backend::EmitCOptions,
    loaded: &chant_core::LoadedSources,
    checked: &chant_core::checker::CheckedProgram<'_>,
    out: &Path,
    opts: BuildOptions,
    cache_dir: &Path,
) -> Result<(usize, usize), String> {
    let mut task_modules = std::collections::HashMap::new();
    let mut base_modules = std::collections::HashMap::new();
    for &sid in &checked.program.root {
        if let chant_core::ast::StmtKind::Task { name, .. } = &checked.program.stmt(sid).kind {
            let sig_pat1 = format!("task {name}(");
            let sig_pat2 = format!("task {name}<");
            let m_idx = loaded
                .files
                .iter()
                .position(|f| f.source.contains(&sig_pat1) || f.source.contains(&sig_pat2))
                .unwrap_or(loaded.files.len().saturating_sub(1));
            task_modules.insert((*name).to_string(), m_idx);
            base_modules.insert(*name, m_idx);
        }
    }
    for (base_name, tys) in &checked.mono_instantiations {
        if let Some(&m_idx) = base_modules.get(base_name.as_str()) {
            let mangled =
                chant_core::checker::mangle_generic_name(base_name, tys, &checked.enums);
            task_modules.insert(mangled, m_idx);
        }
    }

    let units = c_backend::emit_c_modules_from_ir(ir, emit_opts, loaded.files.len(), &task_modules);
    let obj_dir = cache_dir.join("obj");
    fs::create_dir_all(&obj_dir)
        .map_err(|e| format!("Failed to create object cache `{}`: {e}", obj_dir.display()))?;
    let pid = process::id();
    let tmp_dir = obj_dir.join(format!("tmp_{pid}"));
    fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Failed to create temp dir `{}`: {e}", tmp_dir.display()))?;

    let header_path = tmp_dir.join("chant_shared.h");
    fs::write(&header_path, &units.header)
        .map_err(|e| format!("Failed to write `{}`: {e}", header_path.display()))?;

    let mut flags_sig = format!(
        "v{}|r={}|s={}|n={}|d={}|cm={}",
        env!("CARGO_PKG_VERSION"),
        opts.release,
        opts.size,
        opts.native,
        opts.debug,
        opts.checked_math
    );
    flags_sig.push('|');
    let shared_hash = fnv1a_64_chant(&format!("{flags_sig}{}", units.header));

    let mut compile_flags: Vec<&str> = if opts.debug {
        vec!["-O0", "-std=c99", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function"]
    } else {
        let mut v = if opts.size {
            vec!["-Os", "-fomit-frame-pointer"]
        } else if opts.release {
            vec!["-O3", "-fomit-frame-pointer"]
        } else {
            vec!["-Os"]
        };
        if opts.native {
            v.push("-march=native");
        }
        if opts.split_debuginfo {
            v.push("-g");
        }
        if opts.checked_math || !opts.release {
            v.push("-DCHANT_CHECKED_MATH");
        } else {
            v.push("-DCHANT_FAST_MATH");
        }
        v.extend_from_slice(&[
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-ffunction-sections",
            "-fdata-sections",
        ]);
        v
    };
    let _ = &mut compile_flags;

    let mut obj_paths = Vec::with_capacity(units.units.len());
    let mut compiled = 0usize;
    let mut cached = 0usize;

    for (m_idx, c_src) in &units.units {
        let mod_hash = shared_hash ^ fnv1a_64_chant(c_src).rotate_left(17);
        let obj_path = obj_dir.join(format!("mod_{m_idx}_{mod_hash:016x}.o"));
        if obj_path.is_file() {
            cached += 1;
            obj_paths.push(obj_path);
            continue;
        }
        let c_path = tmp_dir.join(format!("mod_{m_idx}.c"));
        fs::write(&c_path, c_src)
            .map_err(|e| format!("Failed to write `{}`: {e}", c_path.display()))?;
        let tmp_obj = tmp_dir.join(format!("mod_{m_idx}.o"));
        let status = Command::new("gcc")
            .args(&compile_flags)
            .arg("-I")
            .arg(&tmp_dir)
            .arg("-c")
            .arg(&c_path)
            .arg("-o")
            .arg(&tmp_obj)
            .status()
            .map_err(|e| format!("Failed to invoke `gcc` for module {m_idx}: {e}"))?;
        if !status.success() {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(format!("`gcc` failed compiling module {m_idx}"));
        }
        if fs::rename(&tmp_obj, &obj_path).is_err() {
            let _ = fs::copy(&tmp_obj, &obj_path);
        }
        compiled += 1;
        obj_paths.push(obj_path);
    }

    let mut link_cmd = Command::new("gcc");
    for obj in &obj_paths {
        link_cmd.arg(obj);
    }
    if !opts.debug {
        link_cmd.args(["-Wl,--gc-sections", "-Wl,-O1", "-Wl,--as-needed"]);
        if opts.release {
            link_cmd.arg("-Wl,--build-id=none");
        }
    }
    let link_status = link_cmd
        .arg("-o")
        .arg(out)
        .arg("-lm")
        .status()
        .map_err(|e| format!("Failed to link modules with `gcc`: {e}"))?;
    let _ = fs::remove_dir_all(&tmp_dir);
    if !link_status.success() {
        return Err("`gcc` failed linking cached module objects".to_string());
    }
    if opts.split_debuginfo {
        run_split_debuginfo(out)?;
    } else if opts.strip && !opts.sanitize {
        run_strip_on_elf(out, opts.size);
    }
    Ok((compiled, cached))
}

fn compile_c_with_opts(c_code: String, out: &Path, opts: BuildOptions) -> Result<(), String> {
    let tmp_c = write_temp_c_code(c_code)?;

    let mut compiler_used = "gcc";
    let mut gcc_args: Vec<&str> = if opts.sanitize {
        vec![
            "-fsanitize=address,undefined",
            "-fno-omit-frame-pointer",
            "-g",
            "-O1",
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Werror",
        ]
    } else if opts.debug {
        let mut v = vec!["-O0", "-std=c99", "-Wall", "-Wextra", "-Werror"];
        if opts.trace_mem {
            v.push("-DCHANT_TRACE_MEM=1");
        }
        v
    } else {
        let mut v = if opts.size {
            vec![
                "-Os",
                "-flto",
                "-fomit-frame-pointer",
                "-fno-stack-protector",
            ]
        } else if opts.release {
            vec!["-O3", "-flto", "-fomit-frame-pointer"]
        } else {
            vec!["-Os"]
        };
        if opts.native {
            v.push("-march=native");
        }
        if opts.split_debuginfo {
            v.push("-g");
        }
        if opts.trace_mem {
            v.push("-DCHANT_TRACE_MEM=1");
        }
        if opts.checked_math || !opts.release {
            v.push("-DCHANT_CHECKED_MATH");
        } else {
            v.push("-DCHANT_FAST_MATH");
        }
        v.extend_from_slice(&[
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-fno-unwind-tables",
            "-fno-asynchronous-unwind-tables",
            "-fno-ident",
            "-ffunction-sections",
            "-fdata-sections",
            "-Wl,--gc-sections",
            "-Wl,-O1",
            "-Wl,--as-needed",
        ]);
        if opts.release {
            v.push("-Wl,--build-id=none");
        }
        v
    };
    let _ = &mut gcc_args;

    let status = Command::new("gcc")
        .args(&gcc_args)
        .arg(&tmp_c)
        .arg("-o")
        .arg(out)
        .status()
        .or_else(|_| {
            compiler_used = "cc";
            let cc_args = if opts.sanitize {
                vec![
                    "-fsanitize=address,undefined",
                    "-fno-omit-frame-pointer",
                    "-g",
                    "-O1",
                ]
            } else if opts.release {
                vec!["-O2"]
            } else {
                vec!["-Os"]
            };
            Command::new("cc")
                .args(&cc_args)
                .arg(&tmp_c)
                .arg("-o")
                .arg(out)
                .status()
        });

    let _ = fs::remove_file(&tmp_c);

    match status {
        Ok(st) if st.success() => {
            if opts.split_debuginfo {
                run_split_debuginfo(out)?;
            } else if opts.strip && !opts.sanitize {
                run_strip_on_elf(out, opts.size);
            }
            Ok(())
        }
        Ok(st) => Err(format!(
            "`{compiler_used}` failed with exit status {}",
            st.code().unwrap_or(-1)
        )),
        Err(e) => Err(format!("Failed to invoke `{compiler_used}`: {e}")),
    }
}

fn tool_exists(bin: &str, probe_arg: &str) -> bool {
    Command::new(bin)
        .arg(probe_arg)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn compile_to_native_static(
    checked: &CheckedProgram<'_>,
    out: &Path,
    release_build: bool,
) -> Result<&'static str, String> {
    let tmp_c = write_temp_c(checked)?;
    let mut static_flags = vec![
        "-static",
        "-O2",
    ];
    if release_build {
        static_flags.push("-flto");
        static_flags.push("-fomit-frame-pointer");
        static_flags.push("-Wl,--build-id=none");
    }
    static_flags.extend_from_slice(&[
        "-std=c99",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-fno-unwind-tables",
        "-fno-asynchronous-unwind-tables",
        "-fno-ident",
        "-ffunction-sections",
        "-fdata-sections",
        "-Wl,--gc-sections",
        "-Wl,-O1",
        "-Wl,--as-needed",
        "-s",
    ]);

    let mut failures: Vec<String> = Vec::new();

    if tool_exists("musl-gcc", "--version") {
        let res = Command::new("musl-gcc")
            .args(&static_flags)
            .arg(&tmp_c)
            .arg("-o")
            .arg(out)
            .output();
        match res {
            Ok(o) if o.status.success() => {
                let _ = fs::remove_file(&tmp_c);
                if release_build {
                    run_strip_on_elf(out, false);
                }
                return Ok("musl-gcc");
            }
            Ok(o) => failures.push(format!(
                "musl-gcc: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => failures.push(format!("musl-gcc: {e}")),
        }
    }

    if tool_exists("zig", "version") {
        let target = format!("{}-linux-musl", env::consts::ARCH);
        let res = Command::new("zig")
            .args(["cc", "-target", &target])
            .args(&static_flags)
            .arg(&tmp_c)
            .arg("-o")
            .arg(out)
            .output();
        match res {
            Ok(o) if o.status.success() => {
                let _ = fs::remove_file(&tmp_c);
                if release_build {
                    run_strip_on_elf(out, false);
                }
                return Ok("zig cc");
            }
            Ok(o) => failures.push(format!(
                "zig cc: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => failures.push(format!("zig cc: {e}")),
        }
    }

    if tool_exists("gcc", "--version") {
        let res = Command::new("gcc")
            .args(&static_flags)
            .arg(&tmp_c)
            .arg("-o")
            .arg(out)
            .output();
        match res {
            Ok(o) if o.status.success() => {
                let _ = fs::remove_file(&tmp_c);
                if release_build {
                    run_strip_on_elf(out, false);
                }
                return Ok("gcc -static");
            }
            Ok(o) => failures.push(format!(
                "gcc -static: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => failures.push(format!("gcc -static: {e}")),
        }
    }

    let _ = fs::remove_file(&tmp_c);
    let detail = if failures.is_empty() {
        "no `musl-gcc`, `zig`, or `gcc` found in PATH".to_string()
    } else {
        failures.join("; ")
    };
    Err(format!(
        "Static build failed ({detail}). Install `musl` (`musl-gcc`), `zig`, or static `libc.a` for `gcc -static`."
    ))
}

fn fnv1a_64_chant(source: &str) -> u64 {
    let loaded = LoadedSources {
        files: vec![chant_core::LoadedFile {
            path: PathBuf::from("<input>"),
            source: source.to_string(),
        }],
    };
    fnv1a_64_loaded(&loaded)
}

fn fnv1a_64_loaded(loaded: &LoadedSources) -> u64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x00000100000001b3;
    let mut hash = OFFSET;
    for &b in VERSION.as_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(PRIME);
    }
    for file in &loaded.files {
        hash ^= 0xffu64;
        hash = hash.wrapping_mul(PRIME);
        for &b in file.path.to_string_lossy().as_bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(PRIME);
        }
        hash ^= 0u64;
        hash = hash.wrapping_mul(PRIME);
        for &b in file.source.as_bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(PRIME);
        }
    }
    if let Some(root) = chant_core::pkg::find_project_root(&loaded.entry().path)
        .or_else(|| env::current_dir().ok().and_then(|d| chant_core::pkg::find_project_root(&d)))
    {
        let lock_path = root.join("chant.lock");
        if let Ok(lock_bytes) = fs::read(&lock_path) {
            hash ^= 0xfeu64;
            hash = hash.wrapping_mul(PRIME);
            for &b in &lock_bytes {
                hash ^= b as u64;
                hash = hash.wrapping_mul(PRIME);
            }
        }
    }
    hash
}

fn resolve_cache_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CACHE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("chant");
        }
    }
    if let Ok(home) = env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home).join(".cache").join("chant");
        }
    }
    PathBuf::from("/tmp/chant-cache")
}

fn cmd_run_direct(path: &str, raw_args: &[String]) -> i32 {
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to read `{path}`: {e}");
            return 1;
        }
    };
    let script_args: Vec<&str> = raw_args.iter().map(String::as_str).collect();
    execute_chant_source(
        &source,
        path,
        Some(Path::new(path)),
        false,
        false,
        false,
        false,
        false,
        &script_args,
        true,
    )
}

fn cmd_run(args: &[String]) -> i32 {
    cmd_run_with_exec_mode(args, true)
}

fn cmd_bench(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut filter: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--filter" => {
                if i + 1 >= args.len() {
                    eprintln!("Expected substring after `--filter`.");
                    return 1;
                }
                filter = Some(args[i + 1].clone());
                i += 2;
            }
            a if a.starts_with("--filter=") => {
                filter = Some(a["--filter=".len()..].to_string());
                i += 1;
            }
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}` for `bench`.\nUsage: chant bench [--filter <substr>] <file.chs>");
                return 1;
            }
            a => {
                if file_path.is_some() {
                    eprintln!("Usage: chant bench [--filter <substr>] <file.chs>");
                    return 1;
                }
                file_path = Some(a);
                i += 1;
            }
        }
    }
    let Some(path) = file_path else {
        eprintln!("Usage: chant bench [--filter <substr>] <file.chs>");
        return 1;
    };
    let Ok(source) = fs::read_to_string(path) else {
        eprintln!("Failed to read `{path}`.");
        return 1;
    };
    let Ok((_, checked)) = load_and_check(source, path, Some(Path::new(path))) else {
        return 1;
    };
    let bench_count = checked
        .program
        .root
        .iter()
        .filter(|&&sid| matches!(checked.program.stmts[sid.0 as usize].kind, StmtKind::Bench { .. }))
        .count();
    if bench_count == 0 {
        println!("No benchmarks found in `{path}`.");
        return 0;
    }
    let c_code = c_backend::emit_c_benches(&checked, filter.as_deref());
    let pid = process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_bin = PathBuf::from(format!("/tmp/chant_bench_{pid}_{nanos}"));
    let opts = BuildOptions {
        release: true,
        trace_mem: true,
        ..BuildOptions::default()
    };
    if let Err(msg) = compile_c_with_opts(c_code, &tmp_bin, opts) {
        let _ = fs::remove_file(&tmp_bin);
        eprintln!("{msg}");
        return 1;
    }
    let status = run_binary_with_env(&tmp_bin, &[], false);
    let _ = fs::remove_file(&tmp_bin);
    match status {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("Failed to run benchmarks for `{path}`: {e}");
            1
        }
    }
}

fn cmd_run_with_exec_mode(args: &[String], replace_process: bool) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut dry_run = false;
    let mut no_cache = false;
    let mut sanitize = false;
    let mut trace_mem = false;
    let mut verbose = false;
    let mut use_musl = false;
    let mut script_args: Vec<&str> = Vec::new();
    let mut passthrough = false;

    for arg in args {
        if passthrough {
            script_args.push(arg);
            continue;
        }
        match arg.as_str() {
            "--" => passthrough = true,
            "--dry-run" => dry_run = true,
            "--no-cache" => no_cache = true,
            "--sanitize" => {
                sanitize = true;
                no_cache = true;
            }
            "--trace-mem" => {
                trace_mem = true;
                no_cache = true;
            }
            "--verbose" | "-v" => verbose = true,
            "--musl" | "--libc=musl" => {
                use_musl = true;
                no_cache = true;
            }
            "--libc=glibc" => use_musl = false,
            a if a.starts_with("--libc=") => {
                let val = &a["--libc=".len()..];
                eprintln!(
                    "[E012] Unknown `--libc` Value `{val}`\n    Reason: Supported libc targets are `glibc` and `musl`.\n    How to fix: Pass `--libc=glibc` or `--libc=musl`."
                );
                return 1;
            }
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}` for `run`.");
                return 1;
            }
            a => {
                if file_path.is_some() {
                    eprintln!("Unexpected extra argument `{a}`.");
                    return 1;
                }
                file_path = Some(a);
            }
        }
    }

    let Some(path) = file_path else {
        eprintln!(
            "Usage: chant run <file.chs> [--dry-run] [--no-cache] [--sanitize] [--verbose] [-- args...]"
        );
        return 1;
    };

    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to read `{path}`: {e}");
            return 1;
        }
    };

    if use_musl {
        let Ok((_, checked)) = load_and_check(source, path, Some(Path::new(path))) else {
            return 1;
        };
        let pid = process::id();
        let tmp_bin = std::env::temp_dir().join(format!("chant_musl_run_{pid}"));
        if let Err(msg) = compile_musl_static(&checked, &tmp_bin, false, false) {
            eprintln!("{msg}");
            return 1;
        }
        let st = Command::new(&tmp_bin).args(&script_args).status();
        let _ = fs::remove_file(&tmp_bin);
        return match st {
            Ok(s) => s.code().unwrap_or(1),
            Err(e) => {
                eprintln!("Failed to run musl binary: {e}");
                1
            }
        };
    }

    execute_chant_source(
        &source,
        path,
        Some(Path::new(path)),
        dry_run,
        no_cache,
        sanitize,
        trace_mem,
        verbose,
        &script_args,
        replace_process,
    )
}

fn cmd_eval(args: &[String]) -> i32 {
    let mut snippet: Option<&str> = None;
    let mut dry_run = false;
    let mut no_cache = false;
    let mut verbose = false;
    let mut script_args: Vec<&str> = Vec::new();
    let mut passthrough = false;

    for arg in args {
        if passthrough {
            script_args.push(arg);
            continue;
        }
        match arg.as_str() {
            "--" => passthrough = true,
            "--dry-run" => dry_run = true,
            "--no-cache" => no_cache = true,
            "--verbose" | "-v" => verbose = true,
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}` for `-e/--eval`.");
                return 1;
            }
            a => {
                if snippet.is_some() {
                    eprintln!("Unexpected extra argument `{a}`.");
                    return 1;
                }
                snippet = Some(a);
            }
        }
    }

    let Some(raw) = snippet else {
        eprintln!("Usage: chant -e '<snippet>' [--dry-run] [--no-cache] [--verbose] [-- args...]");
        return 1;
    };

    let normalized = normalize_eval_snippet(raw);
    execute_chant_source(
        &normalized,
        "<eval>",
        None,
        dry_run,
        no_cache,
        false,
        false,
        verbose,
        &script_args,
        true,
    )
}

fn normalize_eval_snippet(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    let mut in_str = false;
    let mut escaped = false;
    let mut chars = raw.chars().peekable();

    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == ';' {
            out.push('\n');
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn execute_chant_source(
    source: &str,
    display_name: &str,
    entry_path: Option<&Path>,
    dry_run: bool,
    no_cache: bool,
    sanitize: bool,
    trace_mem: bool,
    verbose: bool,
    script_args: &[&str],
    replace_process: bool,
) -> i32 {
    if dry_run {
        let Ok((_, checked)) = load_and_check(source.to_string(), display_name, entry_path) else {
            return 1;
        };
        return simulate_dry_run(&checked, script_args);
    }

    if no_cache || sanitize || trace_mem {
        let Ok((_, checked)) = load_and_check(source.to_string(), display_name, entry_path) else {
            return 1;
        };
        let t0 = Instant::now();
        let pid = process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_bin = PathBuf::from(format!("/tmp/chant_run_{pid}_{nanos}"));
        let opts = BuildOptions {
            sanitize,
            trace_mem,
            debug: trace_mem,
            ..BuildOptions::default()
        };
        if let Err(msg) = compile_c_with_opts(c_backend::emit_c(&checked), &tmp_bin, opts) {
            let _ = fs::remove_file(&tmp_bin);
            eprintln!("{msg}");
            return 1;
        }
        if verbose {
            let tag = if sanitize { "--sanitize" } else { "--no-cache" };
            eprintln!(
                "[chant run] {tag}: built in {:.1} ms",
                t0.elapsed().as_secs_f64() * 1000.0
            );
        }
        let run_res = run_binary_with_env(&tmp_bin, script_args, sanitize);
        let _ = fs::remove_file(&tmp_bin);
        return match run_res {
            Ok(st) => st.code().unwrap_or(1),
            Err(e) => {
                eprintln!("Failed to execute temporary binary: {e}");
                1
            }
        };
    }

    let loaded = match load_sources(source.to_string(), entry_path) {
        Ok(l) => l,
        Err(file_diags) => {
            for fd in &file_diags {
                eprintln!("{}", fd.render());
            }
            eprintln!("Found {} error(s) in `{display_name}`.", file_diags.len());
            return 1;
        }
    };

    let hash = fnv1a_64_loaded(&loaded);
    let cache_dir = resolve_cache_dir();
    let cached_bin = cache_dir.join(format!("bin-{hash:016x}"));

    if cached_bin.is_file() {
        if verbose {
            eprintln!("[chant run] cache hit ({})", cached_bin.display());
        }
    } else {
        let t0 = Instant::now();
        let leaked: &'static LoadedSources = Box::leak(Box::new(loaded));
        let checked = match compile_loaded(leaked) {
            Ok(c) => c,
            Err(file_diags) => {
                for fd in &file_diags {
                    eprintln!("{}", fd.render());
                }
                eprintln!("Found {} error(s) in `{display_name}`.", file_diags.len());
                return 1;
            }
        };

        if let Err(e) = fs::create_dir_all(&cache_dir) {
            eprintln!("Failed to create cache dir `{}`: {e}", cache_dir.display());
            return 1;
        }
        let tmp_bin = cache_dir.join(format!("bin-{hash:016x}.tmp.{}", process::id()));
        if let Err(msg) = compile_to_native(&checked, &tmp_bin, false) {
            let _ = fs::remove_file(&tmp_bin);
            eprintln!("{msg}");
            return 1;
        }
        if let Err(e) = fs::rename(&tmp_bin, &cached_bin) {
            let _ = fs::remove_file(&tmp_bin);
            if !cached_bin.is_file() {
                eprintln!("Failed to store cached binary `{}`: {e}", cached_bin.display());
                return 1;
            }
        }
        if verbose {
            eprintln!(
                "[chant run] cache miss: built in {:.1} ms ({})",
                t0.elapsed().as_secs_f64() * 1000.0,
                cached_bin.display()
            );
        }
    }

    #[cfg(unix)]
    if replace_process {
        let err = Command::new(&cached_bin).args(script_args).exec();
        eprintln!("Failed to exec cached binary `{}`: {err}", cached_bin.display());
        return 1;
    }

    #[cfg(not(unix))]
    let _ = replace_process;

    let run_res = Command::new(&cached_bin)
        .args(script_args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();

    match run_res {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("Failed to execute cached binary `{}`: {e}", cached_bin.display());
            1
        }
    }
}

#[cfg(unix)]
mod watch_sig {
    use std::sync::atomic::{AtomicBool, Ordering};

    pub static STOP_WATCH: AtomicBool = AtomicBool::new(false);

    extern "C" fn handle_sigint(_sig: i32) {
        STOP_WATCH.store(true, Ordering::SeqCst);
    }

    extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }

    pub fn install_sigint_handler() {
        STOP_WATCH.store(false, Ordering::SeqCst);
        unsafe {
            signal(2, handle_sigint);
        }
    }

    pub fn interrupted() -> bool {
        STOP_WATCH.load(Ordering::SeqCst)
    }
}

#[cfg(not(unix))]
mod watch_sig {
    pub fn install_sigint_handler() {}
    pub fn interrupted() -> bool {
        false
    }
}

fn format_utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let h = rem / 3600;
    let m = (rem % 3600) / 60;
    let s = rem % 60;
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = y + if mo <= 2 { 1 } else { 0 };
    format!("{yr:04}-{mo:02}-{d:02} {h:02}:{m:02}:{s:02} UTC")
}

fn cmd_watch(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut check_only = false;
    let mut verbose = false;
    let mut script_args: Vec<String> = Vec::new();
    let mut passthrough = false;

    for arg in args {
        if passthrough {
            script_args.push(arg.clone());
            continue;
        }
        match arg.as_str() {
            "--" => passthrough = true,
            "--run" => check_only = false,
            "--check-only" => check_only = true,
            "--verbose" | "-v" => verbose = true,
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}` for `watch`.");
                return 1;
            }
            a => {
                if file_path.is_some() {
                    eprintln!("Unexpected extra argument `{a}`.");
                    return 1;
                }
                file_path = Some(a);
            }
        }
    }

    let Some(path) = file_path else {
        eprintln!("Usage: chant watch <file.chs> [--check-only] [--verbose] [-- args...]");
        return 1;
    };

    if fs::metadata(path).is_err() {
        eprintln!("Cannot watch `{path}`: file does not exist or is unreadable.");
        return 1;
    }

    watch_sig::install_sigint_handler();
    let mut watched_paths = collect_watched_paths(path);
    let mut last_stamps = snapshot_watched_files(&watched_paths);
    run_watch_action(path, !check_only, verbose, &script_args);

    while !watch_sig::interrupted() {
        thread::sleep(Duration::from_millis(300));
        if watch_sig::interrupted() {
            break;
        }
        let stamps = snapshot_watched_files(&watched_paths);
        if stamps.is_empty() {
            // Editors often perform atomic rename saves; wait for next poll.
            continue;
        }
        if stamps != last_stamps {
            watched_paths = collect_watched_paths(path);
            last_stamps = snapshot_watched_files(&watched_paths);
            print!("\x1b[2J\x1b[H");
            let _ = std::io::stdout().flush();
            println!(
                "=== [{}] Change detected: {path} ===",
                format_utc_now()
            );
            run_watch_action(path, !check_only, verbose, &script_args);
        }
    }

    println!("\n[chant watch] Stopped.");
    0
}

fn collect_watched_paths(entry_path: &str) -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(entry_path)];
    if let Ok(src) = fs::read_to_string(entry_path) {
        if let Ok(loaded) = load_sources(src, Some(Path::new(entry_path))) {
            paths = loaded.files.into_iter().map(|f| f.path).collect();
        }
    }
    paths
}

fn snapshot_watched_files(paths: &[PathBuf]) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let Ok(meta) = fs::metadata(p) else {
            return Vec::new();
        };
        out.push((p.clone(), meta.modified().ok(), meta.len()));
    }
    out
}

fn run_watch_action(path: &str, auto_run: bool, verbose: bool, script_args: &[String]) {
    let chk = cmd_check(&[path.to_string()]);
    if chk != 0 {
        println!("\n[chant watch] Fix errors above (watching `{path}`, Ctrl+C to stop)...");
        return;
    }
    if auto_run {
        println!("--- Running `{path}` ---");
        let mut run_args = vec!["--no-cache".to_string(), path.to_string()];
        if verbose {
            run_args.push("--verbose".to_string());
        }
        if !script_args.is_empty() {
            run_args.push("--".to_string());
            run_args.extend(script_args.iter().cloned());
        }
        let code = cmd_run_with_exec_mode(&run_args, false);
        println!("\n[chant watch] Exit code: {code} (watching `{path}`, Ctrl+C to stop)...");
    } else {
        println!("[chant watch] Watching `{path}` (Ctrl+C to stop)...");
    }
}

fn cmd_peek(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut target_lang: Option<&str> = None;
    let mut raw_ir = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--to" => {
                if i + 1 >= args.len() {
                    eprintln!("Expected target (`rust` or `ir`) after `--to`.");
                    return 1;
                }
                target_lang = Some(&args[i + 1]);
                i += 2;
            }
            "--raw" => {
                raw_ir = true;
                i += 1;
            }
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}` for `peek`.");
                return 1;
            }
            a => {
                if file_path.is_some() {
                    eprintln!("Unexpected extra argument `{a}`.");
                    return 1;
                }
                file_path = Some(a);
                i += 1;
            }
        }
    }

    let Some(path) = file_path else {
        eprintln!("Usage: chant peek <file.chs> --to rust|ir [--raw]");
        return 1;
    };

    match target_lang {
        Some("rust") => {
            if raw_ir {
                eprintln!("`--raw` is only supported with `--to ir`.");
                return 1;
            }
            let Ok((source, checked)) = read_and_check(path) else {
                return 1;
            };
            let rust_src = rust_peek::emit_rust(&checked);
            print!("{}", rust_peek::render_side_by_side(&source, &rust_src));
            0
        }
        Some("ir") => {
            let Ok((_, checked)) = read_and_check(path) else {
                return 1;
            };
            let ir = if raw_ir {
                chant_core::ir::lower_to_ir(&checked)
            } else {
                chant_core::compile_to_ir(&checked)
            };
            print!("{}", chant_core::ir::format_ir(&ir, raw_ir));
            0
        }
        _ => {
            eprintln!("Usage: chant peek <file.chs> --to rust|ir [--raw]");
            1
        }
    }
}

fn cmd_fmt(args: &[String]) -> i32 {
    let mut check_only = false;
    let mut files: Vec<&str> = Vec::new();

    for arg in args {
        match arg.as_str() {
            "--check" => check_only = true,
            a if a.starts_with('-') => {
                eprintln!("Unknown flag `{a}` for `fmt`.");
                return 1;
            }
            a => files.push(a),
        }
    }

    if files.is_empty() {
        eprintln!("Usage: chant fmt [--check] <file.chs>...");
        return 1;
    }

    let mut needs_format = false;
    let mut had_error = false;

    for path in files {
        let source = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to read `{path}`: {e}");
                had_error = true;
                continue;
            }
        };

        let formatted = format_chant_source(&source);
        if let Err(diags) = validate_syntax(&formatted) {
            for d in &diags {
                eprintln!("{}", d.render(&formatted, path));
            }
            eprintln!("Refusing to format `{path}` due to syntax error(s).");
            had_error = true;
            continue;
        }

        if source != formatted {
            if check_only {
                println!("Needs formatting: {path}");
                needs_format = true;
            } else if let Err(e) = fs::write(path, &formatted) {
                eprintln!("Failed to write `{path}`: {e}");
                had_error = true;
            } else {
                println!("Formatted {path}");
            }
        }
    }

    if had_error || (check_only && needs_format) {
        1
    } else {
        0
    }
}

fn validate_syntax(source: &str) -> Result<(), Vec<chant_core::diagnostics::Diagnostic>> {
    let tokens = lexer::tokenize(source)?;
    let _program = parser::parse(&tokens)?;
    Ok(())
}

pub(crate) fn format_chant_source(src: &str) -> String {
    let normalized = src.replace("\r\n", "\n").replace('\r', "\n");
    let mut out_lines: Vec<String> = Vec::new();
    let mut indent_stack: Vec<usize> = vec![0];
    let mut prev_blank = true;

    for raw_line in normalized.split('\n') {
        let trimmed_end = raw_line.trim_end_matches([' ', '\t']);
        if trimmed_end.trim().is_empty() {
            if !prev_blank {
                out_lines.push(String::new());
                prev_blank = true;
            }
            continue;
        }

        prev_blank = false;
        let mut leading_cols = 0usize;
        let mut byte_idx = 0usize;
        for ch in trimmed_end.chars() {
            match ch {
                ' ' => {
                    leading_cols += 1;
                    byte_idx += 1;
                }
                '\t' => {
                    leading_cols += 4;
                    byte_idx += 1;
                }
                _ => break,
            }
        }
        let body = &trimmed_end[byte_idx..];

        let level = if body.starts_with('#') {
            if let Some(pos) = indent_stack.iter().rposition(|&w| w <= leading_cols) {
                let top = indent_stack[pos];
                if leading_cols > top {
                    pos + 1
                } else {
                    pos
                }
            } else {
                0
            }
        } else {
            let current_top = *indent_stack.last().unwrap_or(&0);
            if leading_cols > current_top {
                indent_stack.push(leading_cols);
            } else if leading_cols < current_top {
                while indent_stack.len() > 1 && *indent_stack.last().unwrap() > leading_cols {
                    indent_stack.pop();
                }
            }
            indent_stack.len() - 1
        };

        let mut line = String::with_capacity(level * 4 + body.len());
        for _ in 0..level {
            line.push_str("    ");
        }
        line.push_str(&canonicalize_line_arrow(body));
        out_lines.push(line);
    }

    while out_lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        out_lines.pop();
    }

    if out_lines.is_empty() {
        String::new()
    } else {
        let mut res = out_lines.join("\n");
        res.push('\n');
        res
    }
}

fn canonicalize_line_arrow(body: &str) -> String {
    if body.starts_with('#') {
        return body.to_string();
    }
    let first_kw = body.split_whitespace().next().unwrap_or("");
    if !matches!(
        first_kw,
        "arg" | "env" | "read" | "capture" | "ask" | "to" | "get" | "extract" | "run"
    ) {
        return body.to_string();
    }

    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len());
    let mut i = 0usize;
    let mut in_str = false;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            let ch = body[i..].chars().next().unwrap();
            out.push(ch);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'#' {
            out.push_str(&body[i..]);
            break;
        }

        if body[i..].starts_with("into") {
            let prev_ok = i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b']' | b'"' | b')');
            let after_into = i + 4;
            if prev_ok && after_into < bytes.len() && matches!(bytes[after_into], b' ' | b'\t') {
                let mut ws = after_into;
                while ws < bytes.len() && matches!(bytes[ws], b' ' | b'\t') {
                    ws += 1;
                }
                if ws < bytes.len() && bytes[ws] == b'[' {
                    if let Some(rel_close) = body[ws + 1..].find(']') {
                        let inner = &body[ws + 1..ws + 1 + rel_close];
                        let is_single_ident = !inner.is_empty()
                            && inner
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_');
                        if is_single_ident {
                            out.push_str("-> [");
                            out.push_str(inner);
                            out.push(']');
                            i = ws + 1 + rel_close + 1;
                            continue;
                        }
                    }
                }
            }
        }

        let ch = body[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// --- Safe AST Dry-Run Simulator ---

#[derive(Debug, Clone, PartialEq)]
enum SimVal {
    Text(String),
    Number(f64),
    Flag(bool),
    List(Vec<SimVal>),
    TextMap(HashMap<String, String>),
    NumMap(HashMap<String, f64>),
    Enum(String, String),
}

impl SimVal {
    fn display(&self) -> String {
        match self {
            SimVal::Text(s) => s.clone(),
            SimVal::Number(n) => {
                if (n.fract()).abs() < f64::EPSILON {
                    format!("{n:.0}")
                } else {
                    format!("{n}")
                }
            }
            SimVal::Flag(b) => b.to_string(),
            SimVal::List(items) => {
                let inner: Vec<String> = items.iter().map(SimVal::display).collect();
                format!("[{}]", inner.join(", "))
            }
            SimVal::TextMap(m) => {
                let inner: Vec<String> = m.iter().map(|(k, v)| format!("{k}: {v}")).collect();
                format!("{{{}}}", inner.join(", "))
            }
            SimVal::NumMap(m) => {
                let inner: Vec<String> = m
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", SimVal::Number(*v).display()))
                    .collect();
                format!("{{{}}}", inner.join(", "))
            }
            SimVal::Enum(_, variant_name) => variant_name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum SimFlow {
    Next,
    Break,
    Continue,
    Return(Option<SimVal>),
    Exit(i32),
    Stop(String),
}

#[derive(Clone)]
struct SimTask<'src> {
    params: Vec<&'src str>,
    body: Vec<StmtId>,
}

struct DryRunner<'a, 'src> {
    checked: &'a CheckedProgram<'src>,
    env: HashMap<&'src str, SimVal>,
    global_consts: HashSet<&'src str>,
    vfs: HashMap<String, String>,
    tasks: HashMap<&'src str, SimTask<'src>>,
    sim_args: Vec<String>,
    numeric_ask_vars: HashSet<&'src str>,
    stopped: Option<String>,
    loop_depth: usize,
}

fn simulate_dry_run(checked: &CheckedProgram<'_>, script_args: &[&str]) -> i32 {
    let mut numeric_ask_vars = HashSet::new();
    for stmt in &checked.program.stmts {
        if let StmtKind::ToNumber { source, .. } = stmt.kind {
            numeric_ask_vars.insert(source);
        }
    }

    let mut tasks = HashMap::new();
    let mut global_consts = HashSet::new();
    for &id in &checked.program.root {
        match &checked.program.stmt(id).kind {
            StmtKind::Task {
                name, params, body, ..
            } => {
                tasks.insert(
                    *name,
                    SimTask {
                        params: params.iter().map(|p| p.name).collect(),
                        body: body.clone(),
                    },
                );
            }
            StmtKind::Decl {
                mutable: false,
                name,
                ..
            } => {
                global_consts.insert(*name);
            }
            _ => {}
        }
    }

    let sim_args = if script_args.is_empty() {
        vec!["sample.log".to_string(), "ERROR".to_string()]
    } else {
        script_args.iter().map(|s| (*s).to_string()).collect()
    };

    let mut runner = DryRunner {
        checked,
        env: HashMap::new(),
        global_consts,
        vfs: HashMap::new(),
        tasks,
        sim_args,
        numeric_ask_vars,
        stopped: None,
        loop_depth: 0,
    };

    println!("[DRY-RUN] Simulating execution safely (no OS mutations)");
    let root = checked.program.root.clone();
    match runner.exec_block(&root) {
        SimFlow::Stop(msg) => {
            println!("[DRY-RUN] Stopped: {msg}");
            1
        }
        SimFlow::Exit(code) => {
            println!("[DRY-RUN] Exited with code {code}.");
            code
        }
        _ => {
            println!("[DRY-RUN] Simulation completed cleanly.");
            0
        }
    }
}

impl<'a, 'src> DryRunner<'a, 'src> {
    fn exec_block(&mut self, stmts: &[StmtId]) -> SimFlow {
        for &id in stmts {
            let flow = self.exec_stmt(id);
            if !matches!(flow, SimFlow::Next) {
                return flow;
            }
        }
        SimFlow::Next
    }

    fn exec_stmt(&mut self, id: StmtId) -> SimFlow {
        let stmt = self.checked.program.stmt(id).clone();
        match stmt.kind {
            StmtKind::Decl { name, value, .. } => {
                if let Some(v_id) = value {
                    let v = self.eval_expr(v_id);
                    self.env.insert(name, v);
                }
            }
            StmtKind::Assign {
                name, op, value, ..
            } => match op {
                AssignOp::Inc => {
                    if let Some(SimVal::Number(n)) = self.env.get_mut(name) {
                        *n += 1.0;
                    }
                }
                AssignOp::AddAssign => {
                    let rhs = self.eval_expr(value.expect("AddAssign value"));
                    if let (Some(SimVal::Number(n)), SimVal::Number(d)) =
                        (self.env.get_mut(name), rhs)
                    {
                        *n += d;
                    }
                }
                AssignOp::Set => {
                    let rhs = self.eval_expr(value.expect("Set value"));
                    self.env.insert(name, rhs);
                }
            },
            StmtKind::Ask { prompt, target, .. } => {
                let p = self.eval_expr(prompt).display();
                let sample = if self.numeric_ask_vars.contains(target) {
                    "25"
                } else {
                    "Budi"
                };
                println!("[DRY-RUN] ask \"{p}\" -> [{target}] = \"{sample}\"");
                self.env.insert(target, SimVal::Text(sample.to_string()));
            }
            StmtKind::ToNumber {
                source,
                target,
                guard,
                ..
            } => {
                let raw = self
                    .env
                    .get(source)
                    .map(SimVal::display)
                    .unwrap_or_default();
                match raw.trim().parse::<f64>() {
                    Ok(num) => {
                        println!("[DRY-RUN] to number [{source}] -> [{target}] = {num}");
                        self.env.insert(target, SimVal::Number(num));
                    }
                    Err(_) => return self.exec_guard(guard.as_ref()),
                }
            }
            StmtKind::Show { value } => {
                let val = self.eval_expr(value).display();
                println!("[DRY-RUN] show: {val}");
            }
            StmtKind::Calc { expr, target, .. } => {
                let val = self.eval_expr(expr);
                println!("[DRY-RUN] calc -> [{target}] = {}", val.display());
                self.env.insert(target, val);
            }
            StmtKind::If {
                cond,
                then_body,
                else_body,
                ..
            } => {
                if matches!(self.eval_expr(cond), SimVal::Flag(true)) {
                    return self.exec_block(&then_body);
                } else if let Some(else_stmts) = else_body {
                    return self.exec_block(&else_stmts);
                }
            }
            StmtKind::Stop { message } => {
                return SimFlow::Stop(self.eval_expr(message).display());
            }
            StmtKind::Exit { code } => {
                let c = match self.eval_expr(code) {
                    SimVal::Number(n) => n as i32,
                    _ => 0,
                };
                return SimFlow::Exit(c);
            }
            StmtKind::Sleep { duration, unit } => {
                let d = self.eval_expr(duration).display();
                let label = match unit {
                    SleepUnit::Ms => "ms",
                    SleepUnit::Sec => "s",
                };
                println!("[DRY-RUN] skipped sleep {d} {label}");
            }
            StmtKind::Break { .. } => return SimFlow::Break,
            StmtKind::Skip { .. } => return SimFlow::Continue,
            StmtKind::Add { value, list, .. } => {
                let v = self.eval_expr(value);
                println!("[DRY-RUN] add {} to [{list}]", v.display());
                if let Some(SimVal::List(items)) = self.env.get_mut(list) {
                    items.push(v);
                }
            }
            StmtKind::Remove { value, list, .. } => {
                let v = self.eval_expr(value);
                println!("[DRY-RUN] remove {} from [{list}]", v.display());
                if let Some(SimVal::List(items)) = self.env.get_mut(list) {
                    items.retain(|x| x != &v);
                }
            }
            StmtKind::EachRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                let s = match self.eval_expr(start) {
                    SimVal::Number(v) => v as i64,
                    _ => 0,
                };
                let e = match self.eval_expr(end) {
                    SimVal::Number(v) => v as i64,
                    _ => 0,
                };
                self.loop_depth += 1;
                for i in s..e {
                    self.env.insert(var, SimVal::Number(i as f64));
                    match self.exec_block(&body) {
                        SimFlow::Next | SimFlow::Continue => {}
                        SimFlow::Break => break,
                        other => {
                            self.loop_depth -= 1;
                            return other;
                        }
                    }
                }
                self.loop_depth -= 1;
            }
            StmtKind::Each {
                item, list, body, ..
            } => {
                let snapshot = match self.env.get(list) {
                    Some(SimVal::List(items)) => items.clone(),
                    Some(SimVal::TextMap(m)) => {
                        m.keys().cloned().map(SimVal::Text).collect()
                    }
                    Some(SimVal::NumMap(m)) => m.keys().cloned().map(SimVal::Text).collect(),
                    None if list == "args" => self
                        .sim_args
                        .iter()
                        .map(|s| SimVal::Text(s.clone()))
                        .collect(),
                    _ => Vec::new(),
                };
                let prev = self.env.get(item).cloned();
                self.loop_depth += 1;
                for elem in snapshot {
                    self.env.insert(item, elem);
                    match self.exec_block(&body) {
                        SimFlow::Next | SimFlow::Continue => {}
                        SimFlow::Break => break,
                        early @ (SimFlow::Stop(_) | SimFlow::Exit(_) | SimFlow::Return(_)) => {
                            self.loop_depth -= 1;
                            if let Some(old) = prev {
                                self.env.insert(item, old);
                            } else {
                                self.env.remove(item);
                            }
                            return early;
                        }
                    }
                }
                self.loop_depth -= 1;
                if let Some(old) = prev {
                    self.env.insert(item, old);
                } else {
                    self.env.remove(item);
                }
            }
            StmtKind::EachFileLine {
                item, path, body, ..
            } => {
                let p = self.eval_expr(path).display();
                let content = self
                    .vfs
                    .get(&p)
                    .cloned()
                    .unwrap_or_else(|| "INFO startup ok\nERROR disk full\n".to_string());
                let prev = self.env.get(item).cloned();
                self.loop_depth += 1;
                for line in content.lines() {
                    self.env.insert(item, SimVal::Text(line.to_string()));
                    match self.exec_block(&body) {
                        SimFlow::Next | SimFlow::Continue => {}
                        SimFlow::Break => break,
                        early @ (SimFlow::Stop(_) | SimFlow::Exit(_) | SimFlow::Return(_)) => {
                            self.loop_depth -= 1;
                            if let Some(old) = prev {
                                self.env.insert(item, old);
                            } else {
                                self.env.remove(item);
                            }
                            return early;
                        }
                    }
                }
                self.loop_depth -= 1;
                if let Some(old) = prev {
                    self.env.insert(item, old);
                } else {
                    self.env.remove(item);
                }
            }
            StmtKind::Run {
                command, target, ..
            } => {
                let cmd = self.eval_expr(command).display();
                println!("[DRY-RUN] skipped OS command: `{cmd}`");
                if let Some((t_name, _)) = target {
                    self.env
                        .insert(t_name, SimVal::Text("(dry-run)".to_string()));
                }
            }
            StmtKind::Write {
                content,
                path,
                append,
                ..
            } => {
                let data = self.eval_expr(content).display();
                let p = self.eval_expr(path).display();
                let bytes = data.len();
                if append {
                    self.vfs.entry(p.clone()).or_default().push_str(&data);
                    println!("[DRY-RUN] append {bytes} bytes to \"{p}\" (virtual FS)");
                } else {
                    self.vfs.insert(p.clone(), data);
                    println!("[DRY-RUN] write {bytes} bytes to \"{p}\" (virtual FS)");
                }
            }
            StmtKind::Read {
                mode, path, target, ..
            } => {
                let p = self.eval_expr(path).display();
                let content = self
                    .vfs
                    .get(&p)
                    .cloned()
                    .unwrap_or_else(|| "INFO startup ok\nERROR disk full\n  WARN retry\nERROR timeout\n".to_string());
                match mode {
                    ReadMode::Text => {
                        println!("[DRY-RUN] read text from \"{p}\" -> [{target}] ({} bytes)", content.len());
                        self.env.insert(target, SimVal::Text(content));
                    }
                    ReadMode::Lines => {
                        let lines: Vec<SimVal> =
                            content.lines().map(|l| SimVal::Text(l.to_string())).collect();
                        println!("[DRY-RUN] read lines from \"{p}\" -> [{target}] ({} lines)", lines.len());
                        self.env.insert(target, SimVal::List(lines));
                    }
                }
            }
            StmtKind::Capture {
                mode,
                command,
                target,
                ..
            } => {
                let cmd = self.eval_expr(command).display();
                match mode {
                    ReadMode::Text => {
                        println!("[DRY-RUN] skipped OS capture text: `{cmd}` -> [{target}]");
                        self.env
                            .insert(target, SimVal::Text("(dry-run output)".to_string()));
                    }
                    ReadMode::Lines => {
                        let sample = vec![
                            SimVal::Text("sample-1".to_string()),
                            SimVal::Text("sample-2".to_string()),
                        ];
                        println!("[DRY-RUN] skipped OS capture lines: `{cmd}` -> [{target}]");
                        self.env.insert(target, SimVal::List(sample));
                    }
                }
            }
            StmtKind::Arg {
                index,
                target,
                default_val,
                guard,
                ..
            } => {
                let idx_val = match self.eval_expr(index) {
                    SimVal::Number(n) => n,
                    _ => 0.0,
                };
                let i = idx_val as usize;
                if idx_val >= 1.0 && (i as f64) == idx_val && i <= self.sim_args.len() {
                    let val = self.sim_args[i - 1].clone();
                    println!("[DRY-RUN] arg {i} -> [{target}] = \"{val}\"");
                    self.env.insert(target, SimVal::Text(val));
                } else if let Some(def) = default_val {
                    let dv = self.eval_expr(def);
                    println!("[DRY-RUN] arg {i} fallback -> [{target}] = \"{}\"", dv.display());
                    self.env.insert(target, dv);
                } else {
                    return self.exec_guard(guard.as_ref());
                }
            }
            StmtKind::Task { .. } | StmtKind::Import { .. } => {}
            StmtKind::Do { name, .. } => {
                let (_, flow) = self.invoke_sim_task(name, &[]);
                if matches!(flow, SimFlow::Stop(_) | SimFlow::Exit(_)) {
                    return flow;
                }
            }
            StmtKind::Call { name, args, .. } => {
                let (_, flow) = self.invoke_sim_task(name, &args);
                if matches!(flow, SimFlow::Stop(_) | SimFlow::Exit(_)) {
                    return flow;
                }
            }
            StmtKind::Return { value } => {
                let ret = value.map(|v| self.eval_expr(v));
                if let Some(msg) = self.stopped.take() {
                    return SimFlow::Stop(msg);
                }
                return SimFlow::Return(ret);
            }
            StmtKind::Defer { .. } | StmtKind::ErrDefer { .. } => {
                println!("[DRY-RUN] registered defer cleanup");
            }
            StmtKind::StaticAssert { .. } => {}
            StmtKind::RunExec { args, .. } => {
                let argv = match self.eval_expr(args) {
                    SimVal::List(items) => {
                        items.iter().map(SimVal::display).collect::<Vec<_>>().join(" ")
                    }
                    other => other.display(),
                };
                println!("[DRY-RUN] skipped OS exec: [{argv}]");
            }
            StmtKind::CaptureExec { args, target, .. } => {
                let argv = match self.eval_expr(args) {
                    SimVal::List(items) => {
                        items.iter().map(SimVal::display).collect::<Vec<_>>().join(" ")
                    }
                    other => other.display(),
                };
                println!("[DRY-RUN] skipped OS capture exec: [{argv}] -> [{target}]");
                self.env
                    .insert(target, SimVal::Text("(dry-run output)".to_string()));
            }
            StmtKind::Env {
                name,
                target,
                default_val,
                ..
            } => {
                let var_name = self.eval_expr(name).display();
                let sample = if let Some(def) = default_val {
                    self.eval_expr(def).display()
                } else {
                    format!("(dry-run:{var_name})")
                };
                println!("[DRY-RUN] env \"{var_name}\" -> [{target}] = \"{sample}\"");
                self.env.insert(target, SimVal::Text(sample));
            }
            StmtKind::MapSet {
                map, key, value, ..
            } => {
                let k = self.eval_expr(key).display();
                let v = self.eval_expr(value);
                println!("[DRY-RUN] set {map}[\"{k}\"] = {}", v.display());
                match (self.env.get_mut(map), v) {
                    (Some(SimVal::TextMap(m)), SimVal::Text(s)) => {
                        m.insert(k, s);
                    }
                    (Some(SimVal::NumMap(m)), SimVal::Number(n)) => {
                        m.insert(k, n);
                    }
                    _ => {}
                }
            }
            StmtKind::MapRemove { map, key, .. } => {
                let k = self.eval_expr(key).display();
                println!("[DRY-RUN] remove {map}[\"{k}\"]");
                match self.env.get_mut(map) {
                    Some(SimVal::TextMap(m)) => {
                        m.remove(&k);
                    }
                    Some(SimVal::NumMap(m)) => {
                        m.remove(&k);
                    }
                    _ => {}
                }
            }
            StmtKind::MapGet {
                map,
                key,
                target,
                default_val,
                guard,
                ..
            } => {
                let k_val = self.eval_expr(key);
                let mut is_list_get = false;
                let found = match self.env.get(map) {
                    Some(SimVal::TextMap(m)) => {
                        let k = k_val.display();
                        m.get(&k).cloned().map(SimVal::Text)
                    }
                    Some(SimVal::NumMap(m)) => {
                        let k = k_val.display();
                        m.get(&k).copied().map(SimVal::Number)
                    }
                    Some(SimVal::List(items)) => {
                        is_list_get = true;
                        let SimVal::Number(idx) = k_val else {
                            return SimFlow::Next;
                        };
                        if idx >= 0.0 && (idx as usize as f64) == idx {
                            items.get(idx as usize).cloned()
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(val) = found {
                    self.env.insert(target, val);
                } else if let Some(def_id) = default_val {
                    let dv = self.eval_expr(def_id);
                    self.env.insert(target, dv);
                } else if is_list_get
                    && self.loop_depth > 0
                    && matches!(guard, Some(Guard::Skip { .. }))
                {
                    return SimFlow::Continue;
                } else {
                    return self.exec_guard(guard.as_ref());
                }
            }
            StmtKind::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            } => {
                let t = self.eval_expr(text).display();
                let s = self.eval_expr(sep).display();
                let parts: Vec<String> = if s.is_empty() {
                    t.chars().map(|c| c.to_string()).collect()
                } else {
                    t.split(&s).map(ToString::to_string).collect()
                };
                if parts.len() < targets.len() {
                    if self.loop_depth > 0 && matches!(guard, Some(Guard::Skip { .. })) {
                        return SimFlow::Continue;
                    }
                    return self.exec_guard(guard.as_ref());
                }
                for (i, (t_name, _)) in targets.iter().enumerate() {
                    self.env.insert(t_name, SimVal::Text(parts[i].clone()));
                }
            }
            StmtKind::Extract {
                literals,
                keys,
                source,
                target,
                guard,
                ..
            } => {
                let src = self.eval_expr(source).display();
                let lits_unescaped: Vec<String> = literals
                    .iter()
                    .map(|raw| {
                        let mut s = String::new();
                        push_unescaped_lit(&mut s, raw);
                        s
                    })
                    .collect();
                let mut captured: Option<HashMap<String, String>> = None;
                let mut rest_idx = 0usize;
                let mut matched = true;
                if let Some(first_lit) = lits_unescaped.first() {
                    if !first_lit.is_empty() {
                        if let Some(pos) = src.find(first_lit.as_str()) {
                            rest_idx = pos + first_lit.len();
                        } else {
                            matched = false;
                        }
                    }
                }
                if matched {
                    let mut map = HashMap::new();
                    for (i, k) in keys.iter().enumerate() {
                        let sep = &lits_unescaped[i + 1];
                        if sep.is_empty() {
                            map.insert((*k).to_string(), src[rest_idx..].to_string());
                            rest_idx = src.len();
                        } else if let Some(hit) = src[rest_idx..].find(sep.as_str()) {
                            map.insert((*k).to_string(), src[rest_idx..rest_idx + hit].to_string());
                            rest_idx += hit + sep.len();
                        } else {
                            matched = false;
                            break;
                        }
                    }
                    if matched {
                        captured = Some(map);
                    }
                }
                if let Some(map) = captured {
                    self.env.insert(target, SimVal::TextMap(map));
                } else {
                    self.env.insert(target, SimVal::TextMap(HashMap::new()));
                    return self.exec_guard(guard.as_ref());
                }
            }
            StmtKind::Repeat { kind, body, .. } => match kind {
                chant_core::ast::RepeatKind::Forever => {
                    self.loop_depth += 1;
                    for _ in 0..1000 {
                        match self.exec_block(&body) {
                            SimFlow::Next | SimFlow::Continue => {}
                            SimFlow::Break => break,
                            other => {
                                self.loop_depth -= 1;
                                return other;
                            }
                        }
                    }
                    self.loop_depth -= 1;
                }
                chant_core::ast::RepeatKind::Times(count_expr) => {
                    let n = match self.eval_expr(count_expr) {
                        SimVal::Number(v) => v.max(0.0) as usize,
                        _ => 0,
                    };
                    self.loop_depth += 1;
                    for _ in 0..n {
                        match self.exec_block(&body) {
                            SimFlow::Next | SimFlow::Continue => {}
                            SimFlow::Break => break,
                            other => {
                                self.loop_depth -= 1;
                                return other;
                            }
                        }
                    }
                    self.loop_depth -= 1;
                }
                chant_core::ast::RepeatKind::While(cond_expr) => {
                    self.loop_depth += 1;
                    for _ in 0..10_000 {
                        if !matches!(self.eval_expr(cond_expr), SimVal::Flag(true)) {
                            break;
                        }
                        match self.exec_block(&body) {
                            SimFlow::Next | SimFlow::Continue => {}
                            SimFlow::Break => break,
                            other => {
                                self.loop_depth -= 1;
                                return other;
                            }
                        }
                    }
                    self.loop_depth -= 1;
                }
            },
            StmtKind::Test { .. } | StmtKind::Bench { .. } | StmtKind::Enum { .. } => {}
            StmtKind::Match { target, arms } => {
                let val = self.eval_expr(target);
                for arm in arms {
                    let matched = match (&arm.pattern, &val) {
                        (MatchPattern::Wildcard(_), _) => true,
                        (
                            MatchPattern::EnumVariant {
                                enum_name,
                                variant_name,
                                ..
                            },
                            SimVal::Enum(en, vn),
                        ) => en == enum_name && vn == variant_name,
                        (MatchPattern::Num { value, .. }, SimVal::Number(n)) => {
                            (*value - *n).abs() < 1e-12
                        }
                        (MatchPattern::Text { value, .. }, SimVal::Text(s)) => value == s,
                        _ => false,
                    };
                    if matched {
                        let flow = self.exec_block(&arm.body);
                        if flow != SimFlow::Next {
                            return flow;
                        }
                        break;
                    }
                }
            }
            StmtKind::LetElse { .. } => {
                println!("[DRY-RUN] evaluated let-else guard");
            }
            StmtKind::Assert { cond, line } => {
                if !matches!(self.eval_expr(cond), SimVal::Flag(true)) {
                    return SimFlow::Stop(format!("line {line}: assertion failed"));
                }
            }
            StmtKind::AssertEq { .. } | StmtKind::Contract { .. } => {}
        }
        if let Some(msg) = self.stopped.take() {
            return SimFlow::Stop(msg);
        }
        SimFlow::Next
    }

    fn invoke_sim_task(
        &mut self,
        name: &'src str,
        args: &[ExprId],
    ) -> (Option<SimVal>, SimFlow) {
        let arg_vals: Vec<SimVal> = args.iter().map(|&a| self.eval_expr(a)).collect();
        if let Some(msg) = self.stopped.take() {
            return (None, SimFlow::Stop(msg));
        }
        let Some(task) = self.tasks.get(name).cloned() else {
            return (None, SimFlow::Next);
        };
        let mut call_env = HashMap::new();
        for &g in &self.global_consts {
            if let Some(v) = self.env.get(g) {
                call_env.insert(g, v.clone());
            }
        }
        for (p_name, val) in task.params.into_iter().zip(arg_vals.into_iter()) {
            call_env.insert(p_name, val);
        }
        let saved_env = std::mem::replace(&mut self.env, call_env);
        let flow = self.exec_block(&task.body);
        self.env = saved_env;
        match flow {
            SimFlow::Return(val) => (val, SimFlow::Next),
            SimFlow::Stop(msg) => (None, SimFlow::Stop(msg)),
            SimFlow::Exit(code) => (None, SimFlow::Exit(code)),
            _ => (None, SimFlow::Next),
        }
    }

    fn exec_guard(&mut self, guard: Option<&Guard>) -> SimFlow {
        match guard {
            Some(Guard::Stop {
                message,
                explicit_message,
                ..
            }) => {
                if !explicit_message && self.loop_depth > 0 {
                    SimFlow::Break
                } else {
                    SimFlow::Stop(self.eval_expr(*message).display())
                }
            }
            Some(Guard::Skip { .. }) | Some(Guard::Expr { .. }) | None => SimFlow::Next,
            Some(Guard::Block { body, .. }) => self.exec_block(body),
        }
    }

    fn eval_expr(&mut self, id: ExprId) -> SimVal {
        let expr = self.checked.program.expr(id);
        match &expr.kind {
            ExprKind::Unit => SimVal::Flag(false),
            ExprKind::FStr { parts, .. } => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        chant_core::ast::FStrPart::Lit(l) => push_unescaped_lit(&mut out, l),
                        chant_core::ast::FStrPart::Expr(eid) => {
                            let v = self.eval_expr(*eid);
                            out.push_str(&v.display());
                        }
                    }
                }
                SimVal::Text(out)
            }
            ExprKind::Str { parts, .. } => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        InterpPart::Lit(l) => push_unescaped_lit(&mut out, l),
                        InterpPart::Var(v, _) => {
                            if let Some(val) = self.env.get(v) {
                                out.push_str(&val.display());
                            } else if *v == "args" {
                                let list = SimVal::List(
                                    self.sim_args
                                        .iter()
                                        .map(|s| SimVal::Text(s.clone()))
                                        .collect(),
                                );
                                out.push_str(&list.display());
                            } else {
                                out.push('[');
                                out.push_str(v);
                                out.push(']');
                            }
                        }
                    }
                }
                SimVal::Text(out)
            }
            ExprKind::EmbedAsset { path, .. } => {
                SimVal::Text(format!("<embedded:{path}>"))
            }
            ExprKind::Num { value, .. } => SimVal::Number(*value),
            ExprKind::Bool(b) => SimVal::Flag(*b),
            ExprKind::EnumVariant {
                enum_name,
                variant_name,
                ..
            } => SimVal::Enum((*enum_name).to_string(), (*variant_name).to_string()),
            ExprKind::MapInit(mvt) => match mvt {
                MapValType::Text => SimVal::TextMap(HashMap::new()),
                MapValType::Number => SimVal::NumMap(HashMap::new()),
            },
            ExprKind::List(items) => {
                SimVal::List(items.iter().map(|i| self.eval_expr(*i)).collect())
            }
            ExprKind::Var(name) => {
                if let Some(v) = self.env.get(name) {
                    v.clone()
                } else if *name == "args" {
                    SimVal::List(
                        self.sim_args
                            .iter()
                            .map(|s| SimVal::Text(s.clone()))
                            .collect(),
                    )
                } else {
                    SimVal::Text(String::new())
                }
            }
            ExprKind::Args => SimVal::List(
                self.sim_args
                    .iter()
                    .map(|s| SimVal::Text(s.clone()))
                    .collect(),
            ),
            ExprKind::Now => SimVal::Text("2026-01-01 00:00:00".to_string()),
            ExprKind::Timestamp => {
                let secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                SimVal::Number(secs)
            }
            ExprKind::Os => SimVal::Text(env::consts::OS.to_string()),
            ExprKind::Arch => {
                let a = match env::consts::ARCH {
                    "x86_64" => "x64",
                    "aarch64" => "arm64",
                    "arm" => "armv7",
                    other => other,
                };
                SimVal::Text(a.to_string())
            }
            ExprKind::Split { text, sep } => {
                let t = self.eval_expr(*text).display();
                let s = self.eval_expr(*sep).display();
                let items = if s.is_empty() {
                    t.chars().map(|c| SimVal::Text(c.to_string())).collect()
                } else {
                    t.split(&s).map(|p| SimVal::Text(p.to_string())).collect()
                };
                SimVal::List(items)
            }
            ExprKind::SliceRange { target, start, end } => {
                let s = self.eval_expr(*target).display();
                let len = s.len();
                let lo = start
                    .map(|id| match self.eval_expr(id) {
                        SimVal::Number(n) => n.max(0.0) as usize,
                        _ => 0,
                    })
                    .unwrap_or(0)
                    .min(len);
                let hi = end
                    .map(|id| match self.eval_expr(id) {
                        SimVal::Number(n) => n.max(0.0) as usize,
                        _ => len,
                    })
                    .unwrap_or(len)
                    .min(len)
                    .max(lo);
                SimVal::Text(s[lo..hi].to_string())
            }
            ExprKind::ListAt {
                list,
                index,
                default,
            } => {
                let l_val = self.eval_expr(*list);
                let idx_val = self.eval_expr(*index);
                let def_val = default.map(|d| self.eval_expr(d));
                let valid_item = match (&l_val, &idx_val) {
                    (SimVal::List(items), SimVal::Number(n))
                        if n.is_finite() && *n >= 0.0 && n.fract() == 0.0 =>
                    {
                        items.get(*n as usize).cloned()
                    }
                    _ => None,
                };
                valid_item.or(def_val).unwrap_or_else(|| match &l_val {
                    SimVal::List(items) => match items.first() {
                        Some(SimVal::Number(_)) => SimVal::Number(0.0),
                        Some(SimVal::Flag(_)) => SimVal::Flag(false),
                        _ => SimVal::Text(String::new()),
                    },
                    _ => SimVal::Text(String::new()),
                })
            }
            ExprKind::Join { list, sep } => {
                let s = self.eval_expr(*sep).display();
                let joined = match self.eval_expr(*list) {
                    SimVal::List(items) => items
                        .iter()
                        .map(SimVal::display)
                        .collect::<Vec<_>>()
                        .join(&s),
                    other => other.display(),
                };
                SimVal::Text(joined)
            }
            ExprKind::Replace { old, new, text } => {
                let o = self.eval_expr(*old).display();
                let n = self.eval_expr(*new).display();
                let t = self.eval_expr(*text).display();
                SimVal::Text(t.replace(&o, &n))
            }
            ExprKind::FilesIn(dir) => {
                let d = self.eval_expr(*dir).display();
                println!("[DRY-RUN] skipped OS directory scan: `{d}`");
                SimVal::List(vec![
                    SimVal::Text("file1.log".to_string()),
                    SimVal::Text("file2.log".to_string()),
                ])
            }
            ExprKind::Unary { op, expr } => match (op, self.eval_expr(*expr)) {
                (UnaryOp::Neg, SimVal::Number(n)) => SimVal::Number(-n),
                (UnaryOp::Not, SimVal::Flag(b)) => SimVal::Flag(!b),
                (UnaryOp::Trim, SimVal::Text(s)) => SimVal::Text(s.trim().to_string()),
                (UnaryOp::Lower, SimVal::Text(s)) => SimVal::Text(s.to_ascii_lowercase()),
                (UnaryOp::Upper, SimVal::Text(s)) => SimVal::Text(s.to_ascii_uppercase()),
                _ => SimVal::Flag(false),
            },
            ExprKind::IsEmpty(inner) => match self.eval_expr(*inner) {
                SimVal::Text(s) => SimVal::Flag(s.is_empty()),
                SimVal::List(l) => SimVal::Flag(l.is_empty()),
                SimVal::TextMap(m) => SimVal::Flag(m.is_empty()),
                SimVal::NumMap(m) => SimVal::Flag(m.is_empty()),
                _ => SimVal::Flag(false),
            },
            ExprKind::IsNotEmpty(inner) => match self.eval_expr(*inner) {
                SimVal::Text(s) => SimVal::Flag(!s.is_empty()),
                SimVal::List(l) => SimVal::Flag(!l.is_empty()),
                SimVal::TextMap(m) => SimVal::Flag(!m.is_empty()),
                SimVal::NumMap(m) => SimVal::Flag(!m.is_empty()),
                _ => SimVal::Flag(false),
            },
            ExprKind::CountOf(inner) => match self.eval_expr(*inner) {
                SimVal::List(l) => SimVal::Number(l.len() as f64),
                SimVal::TextMap(m) => SimVal::Number(m.len() as f64),
                SimVal::NumMap(m) => SimVal::Number(m.len() as f64),
                _ => SimVal::Number(0.0),
            },
            ExprKind::Exists(inner) => {
                let p = self.eval_expr(*inner).display();
                SimVal::Flag(self.vfs.contains_key(&p))
            }
            ExprKind::NotExists(inner) => {
                let p = self.eval_expr(*inner).display();
                SimVal::Flag(!self.vfs.contains_key(&p))
            }
            ExprKind::Call { name, args, .. } => {
                let (ret, flow) = self.invoke_sim_task(name, args);
                match flow {
                    SimFlow::Stop(msg) => self.stopped = Some(msg),
                    SimFlow::Exit(code) => self.stopped = Some(format!("exited with code {code}")),
                    _ => {}
                }
                ret.unwrap_or_else(|| SimVal::Text(String::new()))
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.eval_expr(*lhs);
                let r = self.eval_expr(*rhs);
                match (op, l, r) {
                    (BinOp::Add, SimVal::Number(a), SimVal::Number(b)) => SimVal::Number(a + b),
                    (BinOp::Add, SimVal::Text(a), SimVal::Text(b)) => {
                        SimVal::Text(format!("{a}{b}"))
                    }
                    (BinOp::Sub, SimVal::Number(a), SimVal::Number(b)) => SimVal::Number(a - b),
                    (BinOp::Mul, SimVal::Number(a), SimVal::Number(b)) => SimVal::Number(a * b),
                    (BinOp::Div, SimVal::Number(a), SimVal::Number(b)) => SimVal::Number(a / b),
                    (BinOp::Mod, SimVal::Number(a), SimVal::Number(b)) => SimVal::Number(a % b),
                    (BinOp::Lt, SimVal::Number(a), SimVal::Number(b)) => SimVal::Flag(a < b),
                    (BinOp::Le, SimVal::Number(a), SimVal::Number(b)) => SimVal::Flag(a <= b),
                    (BinOp::Gt, SimVal::Number(a), SimVal::Number(b)) => SimVal::Flag(a > b),
                    (BinOp::Ge, SimVal::Number(a), SimVal::Number(b)) => SimVal::Flag(a >= b),
                    (BinOp::Eq | BinOp::Is, a, b) => SimVal::Flag(a == b),
                    (BinOp::Ne, a, b) => SimVal::Flag(a != b),
                    (BinOp::And, SimVal::Flag(a), SimVal::Flag(b)) => SimVal::Flag(a && b),
                    (BinOp::Or, SimVal::Flag(a), SimVal::Flag(b)) => SimVal::Flag(a || b),
                    (BinOp::Contains, SimVal::Text(a), SimVal::Text(b)) => {
                        SimVal::Flag(a.contains(&b))
                    }
                    (BinOp::StartsWith, SimVal::Text(a), SimVal::Text(b)) => {
                        SimVal::Flag(a.starts_with(&b))
                    }
                    (BinOp::EndsWith, SimVal::Text(a), SimVal::Text(b)) => {
                        SimVal::Flag(a.ends_with(&b))
                    }
                    (BinOp::Matches, SimVal::Text(a), SimVal::Text(b)) => {
                        SimVal::Flag(dry_run_ere_search(&a, &b))
                    }
                    (BinOp::Has, SimVal::TextMap(m), SimVal::Text(k)) => {
                        SimVal::Flag(m.contains_key(&k))
                    }
                    (BinOp::Has, SimVal::NumMap(m), SimVal::Text(k)) => {
                        SimVal::Flag(m.contains_key(&k))
                    }
                    _ => SimVal::Flag(false),
                }
            }
            ExprKind::ResultOk(_)
            | ExprKind::ResultErr(_)
            | ExprKind::ResultIsOk(_)
            | ExprKind::Try(_)
            | ExprKind::MapErr { .. } => SimVal::Flag(false),
        }
    }
}

fn push_unescaped_lit(out: &mut String, raw: &str) {
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('[') => out.push('['),
                Some(']') => out.push(']'),
                Some('e') => out.push('\x1b'),
                Some('x') => {
                    let mut look = chars.clone();
                    if let (Some(h1), Some(h2)) = (look.next(), look.next()) {
                        if h1.is_ascii_hexdigit() && h2.is_ascii_hexdigit() {
                            let hex: String = [h1, h2].into_iter().collect();
                            if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                                if byte != 0 && byte <= 0x7f {
                                    out.push(byte as char);
                                    chars.next();
                                    chars.next();
                                    continue;
                                }
                            }
                        }
                    }
                    out.push('\\');
                    out.push('x');
                }
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
}

fn dry_run_ere_search(text: &str, pat: &str) -> bool {
    // Simple fallback ERE matcher for `--dry-run`: checks literal substring or anchored/class regex.
    if pat.is_empty() {
        return true;
    }
    let bytes = text.as_bytes();
    let pbytes = pat.as_bytes();
    let anchored_start = pbytes.first() == Some(&b'^');
    let start_max = if anchored_start { 0 } else { bytes.len() };
    for pos in 0..=start_max {
        if ere_match_here(bytes, pos, pbytes, usize::from(anchored_start)) {
            return true;
        }
    }
    false
}

fn ere_match_here(text: &[u8], ti: usize, pat: &[u8], pi: usize) -> bool {
    // Split top-level `|` branches if at start of pattern or group.
    if pi >= pat.len() {
        return true;
    }
    if pat[pi] == b'$' && pi + 1 == pat.len() {
        return ti == text.len();
    }
    let (atom_end, next_pi) = ere_parse_atom(pat, pi);
    let (min_rep, max_rep, after_rep) = ere_parse_rep(pat, next_pi);
    if min_rep == 1 && max_rep == Some(1) {
        return ere_match_atom(text, ti, pat, pi, atom_end)
            && ere_match_here(text, ti + 1, pat, after_rep);
    }
    let mut count = 0usize;
    let mut cur_ti = ti;
    while max_rep.is_none_or(|m| count < m)
        && cur_ti < text.len()
        && ere_match_atom(text, cur_ti, pat, pi, atom_end)
    {
        count += 1;
        cur_ti += 1;
    }
    while count >= min_rep {
        if ere_match_here(text, ti + count, pat, after_rep) {
            return true;
        }
        if count == 0 {
            break;
        }
        count -= 1;
    }
    false
}

fn ere_parse_atom(pat: &[u8], pi: usize) -> (usize, usize) {
    if pat[pi] == b'\\' && pi + 1 < pat.len() {
        return (pi + 2, pi + 2);
    }
    if pat[pi] == b'[' {
        let mut j = pi + 1;
        if j < pat.len() && pat[j] == b'^' {
            j += 1;
        }
        if j < pat.len() && pat[j] == b']' {
            j += 1;
        }
        while j < pat.len() && pat[j] != b']' {
            j += 1;
        }
        let end = (j + 1).min(pat.len());
        return (end, end);
    }
    (pi + 1, pi + 1)
}

fn ere_parse_rep(pat: &[u8], pi: usize) -> (usize, Option<usize>, usize) {
    if pi >= pat.len() {
        return (1, Some(1), pi);
    }
    match pat[pi] {
        b'*' => (0, None, pi + 1),
        b'+' => (1, None, pi + 1),
        b'?' => (0, Some(1), pi + 1),
        b'{' => {
            if let Some(rel_end) = pat[pi + 1..].iter().position(|&b| b == b'}') {
                let inner = std::str::from_utf8(&pat[pi + 1..pi + 1 + rel_end]).unwrap_or("");
                if let Some((a, b)) = inner.split_once(',') {
                    if let Ok(min) = a.parse::<usize>() {
                        let max = if b.is_empty() { None } else { b.parse::<usize>().ok() };
                        return (min, max, pi + 2 + rel_end);
                    }
                } else if let Ok(exact) = inner.parse::<usize>() {
                    return (exact, Some(exact), pi + 2 + rel_end);
                }
            }
            (1, Some(1), pi)
        }
        _ => (1, Some(1), pi),
    }
}

fn ere_match_atom(text: &[u8], ti: usize, pat: &[u8], pi: usize, _atom_end: usize) -> bool {
    if ti >= text.len() {
        return false;
    }
    let ch = text[ti];
    match pat[pi] {
        b'.' => true,
        b'\\' if pi + 1 < pat.len() => ch == pat[pi + 1],
        b'[' => {
            let mut j = pi + 1;
            let neg = if j < pat.len() && pat[j] == b'^' {
                j += 1;
                true
            } else {
                false
            };
            let mut matched = false;
            let mut first = true;
            while j < pat.len() && (first || pat[j] != b']') {
                first = false;
                if j + 2 < pat.len() && pat[j + 1] == b'-' && pat[j + 2] != b']' {
                    if ch >= pat[j] && ch <= pat[j + 2] {
                        matched = true;
                    }
                    j += 3;
                } else {
                    if ch == pat[j] {
                        matched = true;
                    }
                    j += 1;
                }
            }
            if neg { !matched } else { matched }
        }
        lit => ch == lit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_indentation_whitespace_and_blank_lines_canonically() {
        let messy = "\n\nok: true   \r\n\r\n\r\nif [ok] is true:\r\n  show \"hi\"   \r\n  if [ok] is true:\r\n    show \"nested\"\r\n\r\n\r\n";
        let expected = "\
ok: true

if [ok] is true:
    show \"hi\"
    if [ok] is true:
        show \"nested\"
";
        let formatted = format_chant_source(messy);
        assert_eq!(formatted, expected);
        assert_eq!(format_chant_source(&formatted), expected, "formatter must be idempotent");
        assert!(validate_syntax(&formatted).is_ok());
    }

    #[test]
    fn fnv1a_hash_is_deterministic_and_content_sensitive() {
        let h1 = fnv1a_64_chant("show \"hello\"\n");
        let h2 = fnv1a_64_chant("show \"hello\"\n");
        let h3 = fnv1a_64_chant("show \"world\"\n");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }

    #[test]
    fn normalizes_eval_snippet_preserving_quoted_semicolons() {
        let snippet = "msg: \"a; b\"; mut c = 1; show \"[msg]:[c]\"";
        let norm = normalize_eval_snippet(snippet);
        assert_eq!(norm, "msg: \"a; b\"\nmut c = 1\nshow \"[msg]:[c]\"\n");
    }
}
