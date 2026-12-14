use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};

use chant_codegen::{c_backend, rust_peek};
use chant_core::ast::{
    AssignOp, BinOp, ExprId, ExprKind, Guard, StmtId, StmtKind, UnaryOp,
};
use chant_core::checker::CheckedProgram;
use chant_core::compile_frontend;
use chant_core::lexer::InterpPart;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_usage();
        return;
    }

    let exit_code = match args[0].as_str() {
        "check" => cmd_check(&args[1..]),
        "build" => cmd_build(&args[1..]),
        "run" => cmd_run(&args[1..]),
        "peek" => cmd_peek(&args[1..]),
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
        "Chant Compiler & CLI (V0.1)\n\n\
         USAGE:\n\
         \tchant check <file.chs>             Validate syntax, types, and guardrails\n\
         \tchant build <file.chs> [-o <out>]  Compile to stripped native Linux binary\n\
         \tchant run <file.chs> [--dry-run]   Build & execute, or simulate safely\n\
         \tchant peek <file.chs> --to rust    Show side-by-side Rust equivalent\n"
    );
}

fn read_and_check(path: &str) -> Result<(String, CheckedProgram<'static>), i32> {
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to read `{path}`: {e}");
            return Err(1);
        }
    };
    // Leak the single CLI source buffer for 'static zero-copy AST lifetime in the short-lived CLI process.
    let leaked: &'static str = Box::leak(source.clone().into_boxed_str());
    match compile_frontend(leaked) {
        Ok(checked) => Ok((source, checked)),
        Err(diags) => {
            for d in &diags {
                eprintln!("{}", d.render(&source, path));
            }
            eprintln!("Found {} error(s) in `{path}`.", diags.len());
            Err(1)
        }
    }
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
                "    {:<8} {:<16} ({mut_tag}, line {}){taint_tag}",
                sym.ty.badge(),
                sym.name,
                sym.span.line
            );
        }
    }
    0
}

fn cmd_build(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut out_path: Option<PathBuf> = None;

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
        eprintln!("Usage: chant build <file.chs> [-o <out>]");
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

    if let Err(msg) = compile_to_native(&checked, &out) {
        eprintln!("{msg}");
        return 1;
    }

    match fs::metadata(&out) {
        Ok(meta) => {
            let bytes = meta.len();
            let kb = bytes as f64 / 1024.0;
            println!("Built `{}` ({kb:.2} KB / {bytes} bytes)", out.display());
            0
        }
        Err(e) => {
            eprintln!("Built binary but failed to inspect `{}`: {e}", out.display());
            1
        }
    }
}

fn compile_to_native(checked: &CheckedProgram<'_>, out: &Path) -> Result<(), String> {
    let c_code = c_backend::emit_c(checked);
    let pid = process::id();
    let tmp_c = PathBuf::from(format!("/tmp/chant_{pid}.c"));

    fs::write(&tmp_c, c_code)
        .map_err(|e| format!("Failed to write temporary C file `{}`: {e}", tmp_c.display()))?;

    let mut compiler_used = "gcc";
    let status = Command::new("gcc")
        .args(["-Os", "-s", "-std=c99", "-Wall", "-Wextra"])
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

fn cmd_run(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut dry_run = false;

    for arg in args {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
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
        eprintln!("Usage: chant run <file.chs> [--dry-run]");
        return 1;
    };

    let Ok((_, checked)) = read_and_check(path) else {
        return 1;
    };

    if dry_run {
        return simulate_dry_run(&checked);
    }

    let pid = process::id();
    let tmp_bin = PathBuf::from(format!("/tmp/chant_run_{pid}"));
    if let Err(msg) = compile_to_native(&checked, &tmp_bin) {
        eprintln!("{msg}");
        return 1;
    }

    let run_res = Command::new(&tmp_bin)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();

    let _ = fs::remove_file(&tmp_bin);

    match run_res {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("Failed to execute temporary binary: {e}");
            1
        }
    }
}

fn cmd_peek(args: &[String]) -> i32 {
    let mut file_path: Option<&str> = None;
    let mut target_lang: Option<&str> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--to" => {
                if i + 1 >= args.len() {
                    eprintln!("Expected language after `--to`.");
                    return 1;
                }
                target_lang = Some(&args[i + 1]);
                i += 2;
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
        eprintln!("Usage: chant peek <file.chs> --to rust");
        return 1;
    };

    if target_lang != Some("rust") {
        eprintln!("Usage: chant peek <file.chs> --to rust (only `rust` target is supported in V0.1)");
        return 1;
    }

    let Ok((source, checked)) = read_and_check(path) else {
        return 1;
    };

    let rust_src = rust_peek::emit_rust(&checked);
    print!("{}", rust_peek::render_side_by_side(&source, &rust_src));
    0
}

// --- Safe AST Dry-Run Simulator ---

#[derive(Debug, Clone, PartialEq)]
enum SimVal {
    Text(String),
    Number(f64),
    Flag(bool),
    List(Vec<SimVal>),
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
        }
    }
}

struct DryRunner<'a, 'src> {
    checked: &'a CheckedProgram<'src>,
    env: HashMap<&'src str, SimVal>,
    numeric_ask_vars: HashSet<&'src str>,
}

fn simulate_dry_run(checked: &CheckedProgram<'_>) -> i32 {
    let mut numeric_ask_vars = HashSet::new();
    for stmt in &checked.program.stmts {
        if let StmtKind::ToNumber { source, .. } = stmt.kind {
            numeric_ask_vars.insert(source);
        }
    }

    let mut runner = DryRunner {
        checked,
        env: HashMap::new(),
        numeric_ask_vars,
    };

    println!("[DRY-RUN] Simulating execution safely (no OS mutations)");
    let root = checked.program.root.clone();
    match runner.exec_block(&root) {
        Ok(()) => {
            println!("[DRY-RUN] Simulation completed cleanly.");
            0
        }
        Err(msg) => {
            println!("[DRY-RUN] Stopped: {msg}");
            1
        }
    }
}

impl<'a, 'src> DryRunner<'a, 'src> {
    fn exec_block(&mut self, stmts: &[StmtId]) -> Result<(), String> {
        for &id in stmts {
            self.exec_stmt(id)?;
        }
        Ok(())
    }

    fn exec_stmt(&mut self, id: StmtId) -> Result<(), String> {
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
                    Err(_) => {
                        self.exec_guard(guard.as_ref())?;
                    }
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
                    self.exec_block(&then_body)?;
                } else if let Some(else_stmts) = else_body {
                    self.exec_block(&else_stmts)?;
                }
            }
            StmtKind::Stop { message } => {
                return Err(self.eval_expr(message).display());
            }
            StmtKind::Skip => {}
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
        }
        Ok(())
    }

    fn exec_guard(&mut self, guard: Option<&Guard>) -> Result<(), String> {
        match guard {
            Some(Guard::Stop { message, .. }) => Err(self.eval_expr(*message).display()),
            Some(Guard::Skip { .. }) | None => Ok(()),
            Some(Guard::Block { body, .. }) => self.exec_block(body),
        }
    }

    fn eval_expr(&self, id: ExprId) -> SimVal {
        let expr = self.checked.program.expr(id);
        match &expr.kind {
            ExprKind::Str { parts, .. } => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        InterpPart::Lit(l) => out.push_str(l),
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
            ExprKind::List(items) => {
                SimVal::List(items.iter().map(|i| self.eval_expr(*i)).collect())
            }
            ExprKind::Var(name) => self
                .env
                .get(name)
                .cloned()
                .unwrap_or_else(|| SimVal::Text(String::new())),
            ExprKind::Unary { op, expr } => match (op, self.eval_expr(*expr)) {
                (UnaryOp::Neg, SimVal::Number(n)) => SimVal::Number(-n),
                (UnaryOp::Not, SimVal::Flag(b)) => SimVal::Flag(!b),
                _ => SimVal::Flag(false),
            },
            ExprKind::IsEmpty(inner) => match self.eval_expr(*inner) {
                SimVal::Text(s) => SimVal::Flag(s.is_empty()),
                SimVal::List(l) => SimVal::Flag(l.is_empty()),
                _ => SimVal::Flag(false),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.eval_expr(*lhs);
                let r = self.eval_expr(*rhs);
                match (op, l, r) {
                    (BinOp::Add, SimVal::Number(a), SimVal::Number(b)) => SimVal::Number(a + b),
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
                    _ => SimVal::Flag(false),
                }
            }
        }
    }
}
