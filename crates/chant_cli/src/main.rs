mod lsp;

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
    AssignOp, BinOp, ExprId, ExprKind, Guard, MapValType, ReadMode, SleepUnit, StmtId, StmtKind,
    UnaryOp,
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
        "peek" => cmd_peek(&args[1..]),
        "fmt" => cmd_fmt(&args[1..]),
        "lsp" => lsp::run_stdio(),
        "watch" => cmd_watch(&args[1..]),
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
         \tcheck <file.chs>                       Validate syntax, types, and Mentor Guardrails\n\
         \tbuild <file.chs> [--static] [-o <out>] Compile to stripped native C99 binary (~14 KB)\n\
         \trun <file.chs> [--dry-run|--no-cache]  Run cached binary (or simulate safely)\n\
         \t-e, --eval '<code; ...>'               Execute inline Chant snippet via cache\n\
         \tpeek <file.chs> --to rust|ir [--raw]   Show side-by-side Rust or lowered/optimized IR\n\
         \tfmt [--check] <file.chs>...            Format .chs files to canonical 4-space style\n\
         \twatch <file.chs> [--run]               Re-check (or run) automatically on save\n\
         \tlsp                                    Start zero-dependency JSON-RPC LSP on stdio\n\n\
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

calc format_badge([app], [total]) -> [badge]
get [meta]["started_at"] -> [ts] or "unknown"

show "Welcome [user] to [badge] v[version] (started: [ts])"
each [item] in [tasks]:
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
        Ok(checked) => Ok((leaked, checked)),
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
    if args.len() != 1 {
        eprintln!("Usage: chant check <file.chs>");
        return 1;
    }
    let path = &args[0];
    let Ok((_, checked)) = read_and_check(path) else {
        return 1;
    };

    println!("Check passed: {path}");
    if checked.symbols.is_empty() {
        println!("  (no variables declared)");
    } else {
        println!("  Declared variables:");
        for sym in &checked.symbols {
            let mut_tag = if sym.mutable { "mut" } else { "immut" };
            let taint_tag = if sym.tainted { " [TAINTED]" } else { "" };
            println!(
                "    {:<8} {:<16} ({}, {mut_tag}, line {}){taint_tag}",
                sym.ty.badge(),
                sym.name,
                sym.ty,
                sym.span.line
            );
        }
    }
    0
}

fn cmd_build(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut static_build = false;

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
        eprintln!("Usage: chant build <file.chs> [--static] [-o <out>]");
        return 1;
    };

    let out = out_path.unwrap_or_else(|| {
        let stem = Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("chant_out");
        PathBuf::from(stem)
    });

    let Ok((_, checked)) = read_and_check(path) else {
        return 1;
    };

    let toolchain_label = if static_build {
        match compile_to_native_static(&checked, &out) {
            Ok(tc) => Some(tc),
            Err(msg) => {
                eprintln!("{msg}");
                return 1;
            }
        }
    } else {
        if let Err(msg) = compile_to_native(&checked, &out) {
            eprintln!("{msg}");
            return 1;
        }
        None
    };

    match fs::metadata(&out) {
        Ok(meta) => {
            let bytes = meta.len();
            let kb = bytes as f64 / 1024.0;
            if let Some(tc) = toolchain_label {
                println!(
                    "Built static `{}` via {tc} ({kb:.2} KB / {bytes} bytes)",
                    out.display()
                );
            } else {
                println!("Built `{}` ({kb:.2} KB / {bytes} bytes)", out.display());
            }
            0
        }
        Err(e) => {
            eprintln!("Built binary but failed to inspect `{}`: {e}", out.display());
            1
        }
    }
}

fn write_temp_c(checked: &CheckedProgram<'_>) -> Result<PathBuf, String> {
    let c_code = c_backend::emit_c(checked);
    let pid = process::id();
    let tmp_c = PathBuf::from(format!("/tmp/chant_{pid}.c"));
    fs::write(&tmp_c, c_code)
        .map_err(|e| format!("Failed to write temporary C file `{}`: {e}", tmp_c.display()))?;
    Ok(tmp_c)
}

fn compile_to_native(checked: &CheckedProgram<'_>, out: &Path) -> Result<(), String> {
    let tmp_c = write_temp_c(checked)?;

    let mut compiler_used = "gcc";
    let status = Command::new("gcc")
        .args([
            "-O2",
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
        ])
        .arg(&tmp_c)
        .arg("-o")
        .arg(out)
        .status()
        .or_else(|_| {
            compiler_used = "cc";
            Command::new("cc")
                .args(["-Os", "-s"])
                .arg(&tmp_c)
                .arg("-o")
                .arg(out)
                .status()
        });

    let _ = fs::remove_file(&tmp_c);

    match status {
        Ok(st) if st.success() => Ok(()),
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
) -> Result<&'static str, String> {
    let tmp_c = write_temp_c(checked)?;
    let static_flags = [
        "-static",
        "-O2",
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
    ];

    let mut failures: Vec<String> = Vec::new();

    if tool_exists("musl-gcc", "--version") {
        let res = Command::new("musl-gcc")
            .args(static_flags)
            .arg(&tmp_c)
            .arg("-o")
            .arg(out)
            .output();
        match res {
            Ok(o) if o.status.success() => {
                let _ = fs::remove_file(&tmp_c);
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
            .args(static_flags)
            .arg(&tmp_c)
            .arg("-o")
            .arg(out)
            .output();
        match res {
            Ok(o) if o.status.success() => {
                let _ = fs::remove_file(&tmp_c);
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
            .args(static_flags)
            .arg(&tmp_c)
            .arg("-o")
            .arg(out)
            .output();
        match res {
            Ok(o) if o.status.success() => {
                let _ = fs::remove_file(&tmp_c);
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

#[cfg(test)]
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
        &script_args,
        true,
    )
}

fn cmd_run(args: &[String]) -> i32 {
    cmd_run_with_exec_mode(args, true)
}

fn cmd_run_with_exec_mode(args: &[String], replace_process: bool) -> i32 {
    let mut file_path: Option<&str> = None;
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
        eprintln!("Usage: chant run <file.chs> [--dry-run] [--no-cache] [--verbose] [-- args...]");
        return 1;
    };

    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to read `{path}`: {e}");
            return 1;
        }
    };

    execute_chant_source(
        &source,
        path,
        Some(Path::new(path)),
        dry_run,
        no_cache,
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

    if no_cache {
        let Ok((_, checked)) = load_and_check(source.to_string(), display_name, entry_path) else {
            return 1;
        };
        let t0 = Instant::now();
        let pid = process::id();
        let tmp_bin = PathBuf::from(format!("/tmp/chant_run_{pid}"));
        if let Err(msg) = compile_to_native(&checked, &tmp_bin) {
            eprintln!("{msg}");
            return 1;
        }
        if verbose {
            eprintln!(
                "[chant run] --no-cache: built in {:.1} ms",
                t0.elapsed().as_secs_f64() * 1000.0
            );
        }
        let run_res = Command::new(&tmp_bin)
            .args(script_args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status();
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
        if let Err(msg) = compile_to_native(&checked, &tmp_bin) {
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

fn cmd_watch(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut auto_run = false;
    let mut verbose = false;

    for arg in args {
        match arg.as_str() {
            "--run" => auto_run = true,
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
        eprintln!("Usage: chant watch <file.chs> [--run] [--verbose]");
        return 1;
    };

    if fs::metadata(path).is_err() {
        eprintln!("Cannot watch `{path}`: file does not exist or is unreadable.");
        return 1;
    }

    let mut watched_paths = collect_watched_paths(path);
    let mut last_stamps = snapshot_watched_files(&watched_paths);
    run_watch_action(path, auto_run, verbose);

    loop {
        thread::sleep(Duration::from_millis(150));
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
            println!("[chant watch] Change detected: {path}");
            run_watch_action(path, auto_run, verbose);
        }
    }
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

fn run_watch_action(path: &str, auto_run: bool, verbose: bool) {
    if auto_run {
        let mut run_args = vec![path.to_string()];
        if verbose {
            run_args.push("--verbose".to_string());
        }
        let code = cmd_run_with_exec_mode(&run_args, false);
        println!("\n[chant watch] Exit code: {code} (watching `{path}`...)");
    } else {
        let _ = cmd_check(&[path.to_string()]);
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

        if let Err(diags) = validate_syntax(&source) {
            for d in &diags {
                eprintln!("{}", d.render(&source, path));
            }
            eprintln!("Refusing to format `{path}` due to syntax error(s).");
            had_error = true;
            continue;
        }

        let formatted = format_chant_source(&source);
        if let Err(diags) = validate_syntax(&formatted) {
            for d in &diags {
                eprintln!("{}", d.render(&formatted, path));
            }
            eprintln!("Internal formatter error on `{path}`; original file untouched.");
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

fn format_chant_source(src: &str) -> String {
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
        let leading_spaces = trimmed_end.chars().take_while(|&c| c == ' ').count();
        let body = trimmed_end[leading_spaces..].trim_start_matches('\t');

        let level = if body.starts_with('#') {
            if let Some(pos) = indent_stack.iter().rposition(|&w| w <= leading_spaces) {
                let top = indent_stack[pos];
                if leading_spaces > top {
                    pos + 1
                } else {
                    pos
                }
            } else {
                0
            }
        } else {
            let current_top = *indent_stack.last().unwrap_or(&0);
            if leading_spaces > current_top {
                indent_stack.push(leading_spaces);
            } else if leading_spaces < current_top {
                while indent_stack.len() > 1 && *indent_stack.last().unwrap() > leading_spaces {
                    indent_stack.pop();
                }
            }
            indent_stack.len() - 1
        };

        let mut line = String::with_capacity(level * 4 + body.len());
        for _ in 0..level {
            line.push_str("    ");
        }
        line.push_str(body);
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

// --- Safe AST Dry-Run Simulator ---

#[derive(Debug, Clone, PartialEq)]
enum SimVal {
    Text(String),
    Number(f64),
    Flag(bool),
    List(Vec<SimVal>),
    TextMap(HashMap<String, String>),
    NumMap(HashMap<String, f64>),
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
                let v = self.eval_expr(value);
                self.env.insert(name, v);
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
            StmtKind::Break => return SimFlow::Break,
            StmtKind::Skip => return SimFlow::Continue,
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
                for elem in snapshot {
                    self.env.insert(item, elem);
                    match self.exec_block(&body) {
                        SimFlow::Next | SimFlow::Continue => {}
                        SimFlow::Break => break,
                        early @ (SimFlow::Stop(_) | SimFlow::Exit(_) | SimFlow::Return(_)) => {
                            if let Some(old) = prev {
                                self.env.insert(item, old);
                            } else {
                                self.env.remove(item);
                            }
                            return early;
                        }
                    }
                }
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
            StmtKind::RunExec { args, .. } => {
                let argv = match self.eval_expr(args) {
                    SimVal::List(items) => {
                        items.iter().map(SimVal::display).collect::<Vec<_>>().join(" ")
                    }
                    other => other.display(),
                };
                println!("[DRY-RUN] skipped OS exec: [{argv}]");
            }
            StmtKind::Env { name, target, .. } => {
                let var_name = self.eval_expr(name).display();
                let sample = format!("(dry-run:{var_name})");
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
                let k = self.eval_expr(key).display();
                let found = match self.env.get(map) {
                    Some(SimVal::TextMap(m)) => m.get(&k).cloned().map(SimVal::Text),
                    Some(SimVal::NumMap(m)) => m.get(&k).copied().map(SimVal::Number),
                    _ => None,
                };
                if let Some(val) = found {
                    self.env.insert(target, val);
                } else if let Some(def_id) = default_val {
                    let dv = self.eval_expr(def_id);
                    self.env.insert(target, dv);
                } else {
                    return self.exec_guard(guard.as_ref());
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
            StmtKind::Repeat { kind, body } => match kind {
                chant_core::ast::RepeatKind::Forever => {
                    for _ in 0..1000 {
                        match self.exec_block(&body) {
                            SimFlow::Next | SimFlow::Continue => {}
                            SimFlow::Break => break,
                            other => return other,
                        }
                    }
                }
                chant_core::ast::RepeatKind::Times(count_expr) => {
                    let n = match self.eval_expr(count_expr) {
                        SimVal::Number(v) => v.max(0.0) as usize,
                        _ => 0,
                    };
                    for _ in 0..n {
                        match self.exec_block(&body) {
                            SimFlow::Next | SimFlow::Continue => {}
                            SimFlow::Break => break,
                            other => return other,
                        }
                    }
                }
            },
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
            Some(Guard::Stop { message, .. }) => SimFlow::Stop(self.eval_expr(*message).display()),
            Some(Guard::Skip { .. }) | None => SimFlow::Next,
            Some(Guard::Block { body, .. }) => self.exec_block(body),
        }
    }

    fn eval_expr(&mut self, id: ExprId) -> SimVal {
        let expr = self.checked.program.expr(id);
        match &expr.kind {
            ExprKind::Str { parts, .. } => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        InterpPart::Lit(l) => push_unescaped_lit(&mut out, l),
                        InterpPart::Var(v, _) => {
                            if let Some(val) = self.env.get(v) {
                                out.push_str(&val.display());
                            }
                        }
                    }
                }
                SimVal::Text(out)
            }
            ExprKind::Num { value, .. } => SimVal::Number(*value),
            ExprKind::Bool(b) => SimVal::Flag(*b),
            ExprKind::MapInit(mvt) => match mvt {
                MapValType::Text => SimVal::TextMap(HashMap::new()),
                MapValType::Number => SimVal::NumMap(HashMap::new()),
            },
            ExprKind::List(items) => {
                SimVal::List(items.iter().map(|i| self.eval_expr(*i)).collect())
            }
            ExprKind::Var(name) => self
                .env
                .get(name)
                .cloned()
                .unwrap_or_else(|| SimVal::Text(String::new())),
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
                    (BinOp::Has, SimVal::TextMap(m), SimVal::Text(k)) => {
                        SimVal::Flag(m.contains_key(&k))
                    }
                    (BinOp::Has, SimVal::NumMap(m), SimVal::Text(k)) => {
                        SimVal::Flag(m.contains_key(&k))
                    }
                    _ => SimVal::Flag(false),
                }
            }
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
