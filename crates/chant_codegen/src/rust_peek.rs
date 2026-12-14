use std::collections::HashSet;
use std::fmt::Write;

use chant_core::ast::{
    AssignOp, BinOp, ElemType, ExprId, ExprKind, Guard, ReadMode, StmtId, StmtKind, Type, UnaryOp,
};
use chant_core::checker::CheckedProgram;
use chant_core::lexer::InterpPart;

struct RustEmitter<'a, 'src> {
    checked: &'a CheckedProgram<'src>,
    out: String,
    declared: Vec<HashSet<&'src str>>,
    needs_ask_helper: bool,
}

/// Generates an idiomatic Rust equivalent of a validated Chant program.
pub fn emit_rust(checked: &CheckedProgram<'_>) -> String {
    let needs_ask_helper = checked.program.stmts.iter().any(|s| {
        matches!(
            s.kind,
            StmtKind::Ask { .. } | StmtKind::Run { .. }
        )
    });

    let needs_args = checked.program.exprs.iter().any(|e| matches!(e.kind, ExprKind::Args))
        || checked
            .program
            .stmts
            .iter()
            .any(|s| matches!(s.kind, StmtKind::Arg { .. }) || matches!(s.kind, StmtKind::Each { list: "args", .. }));

    let mut emitter = RustEmitter {
        checked,
        out: String::with_capacity(1024),
        declared: vec![HashSet::new()],
        needs_ask_helper,
    };

    if emitter.needs_ask_helper {
        emitter.out.push_str("use std::io::{self, Write};\n\n");
    }

    let root = checked.program.root.clone();
    let mut task_defs = Vec::new();
    for &id in &root {
        if let StmtKind::Task { name, body, .. } = &checked.program.stmt(id).kind {
            task_defs.push((*name, body.clone()));
        }
    }

    emitter.out.push_str("fn main() {\n");
    if needs_args {
        emitter
            .out
            .push_str("    let args: Vec<String> = std::env::args().skip(1).collect();\n");
    }
    emitter.emit_block(&root, 1);
    emitter.out.push_str("}\n");

    for (name, body) in &task_defs {
        let _ = writeln!(emitter.out, "\nfn {name}() {{");
        emitter.push_scope();
        emitter.emit_block(body, 1);
        emitter.pop_scope();
        emitter.out.push_str("}\n");
    }

    if emitter.needs_ask_helper {
        emitter.out.push_str(
            r#"
fn ask(prompt: &str) -> Option<String> {
    print!("{prompt} ");
    io::stdout().flush().ok()?;
    let mut buf = String::new();
    io::stdin().read_line(&mut buf).ok()?;
    let trimmed = buf.trim_end_matches(&['\r', '\n'][..]).to_string();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}
"#,
        );
    }

    emitter.out
}

/// Renders Chant source and its Rust equivalent side-by-side.
pub fn render_side_by_side(chs_source: &str, rust_source: &str) -> String {
    let left_lines: Vec<&str> = chs_source.lines().collect();
    let right_lines: Vec<&str> = rust_source.lines().collect();
    let left_width = left_lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(20)
        .clamp(28, 52);

    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<width$} | {}",
        "Chant (.chs)",
        "Rust (.rs)",
        width = left_width
    );
    let _ = writeln!(out, "{:-<width$}-+-{:-<44}", "", "", width = left_width);

    let total = left_lines.len().max(right_lines.len());
    for i in 0..total {
        let l = left_lines.get(i).copied().unwrap_or("");
        let r = right_lines.get(i).copied().unwrap_or("");
        let _ = writeln!(out, "{l:<width$} | {r}", width = left_width);
    }
    out
}

impl<'a, 'src> RustEmitter<'a, 'src> {
    fn push_scope(&mut self) {
        self.declared.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        self.declared.pop();
    }

    fn is_declared(&self, name: &str) -> bool {
        self.declared.iter().rev().any(|s| s.contains(name))
    }

    fn mark_declared(&mut self, name: &'src str) {
        if let Some(s) = self.declared.last_mut() {
            s.insert(name);
        }
    }

    fn indent(&mut self, level: usize) {
        for _ in 0..level {
            self.out.push_str("    ");
        }
    }

    fn expr_type(&self, id: ExprId) -> Type {
        self.checked.expr_types[id.0 as usize]
    }

    fn emit_block(&mut self, stmts: &[StmtId], level: usize) {
        for &id in stmts {
            self.emit_stmt(id, level);
        }
    }

    fn emit_stmt(&mut self, stmt_id: StmtId, level: usize) {
        let stmt = self.checked.program.stmt(stmt_id).clone();
        match stmt.kind {
            StmtKind::Decl {
                mutable,
                name,
                value,
                ..
            } => {
                self.mark_declared(name);
                let kw = if mutable { "let mut" } else { "let" };
                let expr_rs = self.emit_expr(value);
                self.indent(level);
                let _ = writeln!(self.out, "{kw} {name} = {expr_rs};");
            }
            StmtKind::Assign {
                name, op, value, ..
            } => {
                self.indent(level);
                match op {
                    AssignOp::Inc => {
                        let _ = writeln!(self.out, "{name} += 1.0;");
                    }
                    AssignOp::AddAssign => {
                        let rhs = self.emit_expr(value.expect("AddAssign value"));
                        let _ = writeln!(self.out, "{name} += {rhs};");
                    }
                    AssignOp::Set => {
                        let rhs = self.emit_expr(value.expect("Set value"));
                        let _ = writeln!(self.out, "{name} = {rhs};");
                    }
                }
            }
            StmtKind::Ask {
                prompt,
                target,
                guard,
                ..
            } => {
                let prompt_rs = self.emit_expr_as_str(prompt);
                self.emit_fallible_bind(
                    target,
                    &format!("ask({prompt_rs})"),
                    guard.as_ref(),
                    level,
                    "\"\"",
                );
            }
            StmtKind::ToNumber {
                source,
                target,
                guard,
                ..
            } => {
                self.emit_fallible_bind(
                    target,
                    &format!("{source}.trim().parse::<f64>().ok()"),
                    guard.as_ref(),
                    level,
                    "0.0",
                );
            }
            StmtKind::Show { value } => {
                let rs = self.emit_show_expr(value);
                self.indent(level);
                let _ = writeln!(self.out, "{rs}");
            }
            StmtKind::Calc { expr, target, .. } => {
                let rs = self.emit_expr(expr);
                self.indent(level);
                if self.is_declared(target) {
                    let _ = writeln!(self.out, "{target} = {rs};");
                } else {
                    self.mark_declared(target);
                    let _ = writeln!(self.out, "let {target}: f64 = {rs};");
                }
            }
            StmtKind::If {
                cond,
                then_body,
                else_body,
                ..
            } => {
                let cond_rs = self.emit_expr(cond);
                self.indent(level);
                let _ = writeln!(self.out, "if {cond_rs} {{");
                self.push_scope();
                self.emit_block(&then_body, level + 1);
                self.pop_scope();
                if let Some(else_stmts) = else_body {
                    self.indent(level);
                    self.out.push_str("} else {\n");
                    self.push_scope();
                    self.emit_block(&else_stmts, level + 1);
                    self.pop_scope();
                }
                self.indent(level);
                self.out.push_str("}\n");
            }
            StmtKind::Stop { message } => {
                let msg_rs = self.emit_show_arg(message);
                self.indent(level);
                let _ = writeln!(self.out, "eprintln!(\"Error: {{}}\", {msg_rs}); std::process::exit(1);");
            }
            StmtKind::Break => {
                self.indent(level);
                self.out.push_str("break;\n");
            }
            StmtKind::Skip => {
                self.indent(level);
                self.out.push_str("continue;\n");
            }
            StmtKind::Add { value, list, .. } => {
                let val_rs = self.emit_expr(value);
                self.indent(level);
                let _ = writeln!(self.out, "{list}.push({val_rs});");
            }
            StmtKind::Remove { value, list, .. } => {
                let val_rs = self.emit_expr(value);
                self.indent(level);
                if self.expr_type(value) == Type::Text {
                    let _ = writeln!(self.out, "{list}.retain(|x| x != &{val_rs});");
                } else {
                    let _ = writeln!(self.out, "{list}.retain(|&x| x != {val_rs});");
                }
            }
            StmtKind::Each {
                item, list, body, ..
            } => {
                self.indent(level);
                let _ = writeln!(self.out, "for {item} in &{list} {{");
                self.push_scope();
                self.mark_declared(item);
                self.emit_block(&body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }
            StmtKind::Run {
                command,
                target,
                guard,
            } => {
                let cmd_rs = self.emit_expr_as_str(command);
                if let Some((t_name, _)) = target {
                    self.emit_fallible_bind(
                        t_name,
                        &format!("std::process::Command::new(\"sh\").arg(\"-c\").arg({cmd_rs}).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())"),
                        guard.as_ref(),
                        level,
                        "String::new()",
                    );
                } else {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "let _ok = std::process::Command::new(\"sh\").arg(\"-c\").arg({cmd_rs}).status().map(|s| s.success()).unwrap_or(false);"
                    );
                    self.emit_ok_guard(guard.as_ref(), level);
                }
            }
            StmtKind::Read {
                mode,
                path,
                target,
                guard,
                ..
            } => {
                let path_rs = self.emit_expr_as_str(path);
                let (opt_expr, fallback) = match mode {
                    ReadMode::Text => (format!("std::fs::read_to_string({path_rs}).ok()"), "String::new()"),
                    ReadMode::Lines => (
                        format!("std::fs::read_to_string({path_rs}).ok().map(|s| s.lines().map(String::from).collect::<Vec<String>>())"),
                        "Vec::<String>::new()",
                    ),
                };
                self.emit_fallible_bind(target, &opt_expr, guard.as_ref(), level, fallback);
            }
            StmtKind::Write {
                content,
                path,
                append,
                guard,
            } => {
                let path_rs = self.emit_expr_as_str(path);
                let content_rs = self.emit_expr_as_str(content);
                self.indent(level);
                if append {
                    let _ = writeln!(
                        self.out,
                        "let _ok = std::fs::OpenOptions::new().create(true).append(true).open({path_rs}).and_then(|mut f| std::io::Write::write_all(&mut f, ({content_rs}).as_bytes())).is_ok();"
                    );
                } else {
                    let _ = writeln!(
                        self.out,
                        "let _ok = std::fs::write({path_rs}, {content_rs}).is_ok();"
                    );
                }
                self.emit_ok_guard(guard.as_ref(), level);
            }
            StmtKind::Capture {
                mode,
                command,
                target,
                guard,
                ..
            } => {
                let cmd_rs = self.emit_expr_as_str(command);
                let (opt_expr, fallback) = match mode {
                    ReadMode::Text => (
                        format!("std::process::Command::new(\"sh\").arg(\"-c\").arg({cmd_rs}).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_string())"),
                        "String::new()",
                    ),
                    ReadMode::Lines => (
                        format!("std::process::Command::new(\"sh\").arg(\"-c\").arg({cmd_rs}).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect::<Vec<String>>())"),
                        "Vec::<String>::new()",
                    ),
                };
                self.emit_fallible_bind(target, &opt_expr, guard.as_ref(), level, fallback);
            }
            StmtKind::Arg {
                index,
                target,
                guard,
                ..
            } => {
                let idx_rs = self.emit_expr(index);
                let opt_expr = format!("args.get((({idx_rs} as usize).saturating_sub(1))).cloned()");
                self.emit_fallible_bind(target, &opt_expr, guard.as_ref(), level, "String::new()");
            }
            StmtKind::Task { .. } => {}
            StmtKind::Do { name, .. } => {
                self.indent(level);
                let _ = writeln!(self.out, "{name}();");
            }
            StmtKind::RunExec { args, guard } => {
                let args_rs = self.emit_expr(args);
                self.indent(level);
                let _ = writeln!(self.out, "let _cmd = {args_rs};");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "let _ok = _cmd.first().and_then(|bin| std::process::Command::new(bin).args(&_cmd[1..]).status().ok()).map(|s| s.success()).unwrap_or(false);"
                );
                self.emit_ok_guard(guard.as_ref(), level);
            }
            StmtKind::Env {
                name,
                target,
                guard,
                ..
            } => {
                let name_rs = self.emit_expr_as_str(name);
                let opt_expr = format!("std::env::var({name_rs}).ok().filter(|v| !v.is_empty())");
                self.emit_fallible_bind(target, &opt_expr, guard.as_ref(), level, "String::new()");
            }
        }
    }

    fn emit_ok_guard(&mut self, guard: Option<&Guard>, level: usize) {
        match guard {
            Some(Guard::Stop { message, .. }) => {
                let msg_rs = self.emit_show_arg(*message);
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "if !_ok {{ eprintln!(\"Error: {{}}\", {msg_rs}); std::process::exit(1); }}"
                );
            }
            Some(Guard::Block { body, .. }) => {
                self.indent(level);
                self.out.push_str("if !_ok {\n");
                self.push_scope();
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }
            Some(Guard::Skip { .. }) | None => {}
        }
    }

    fn emit_fallible_bind(
        &mut self,
        target: &'src str,
        opt_expr: &str,
        guard: Option<&Guard>,
        level: usize,
        fallback_default: &str,
    ) {
        let already = self.is_declared(target);
        if !already {
            self.mark_declared(target);
        }
        let prefix = if already { "" } else { "let " };
        match guard {
            Some(Guard::Stop { message, .. }) => {
                let msg_rs = self.emit_show_arg(*message);
                self.indent(level);
                let _ = writeln!(self.out, "{prefix}{target} = match {opt_expr} {{");
                self.indent(level + 1);
                self.out.push_str("Some(v) => v,\n");
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "None => {{ eprintln!(\"Error: {{}}\", {msg_rs}); std::process::exit(1); }}"
                );
                self.indent(level);
                self.out.push_str("};\n");
            }
            Some(Guard::Skip { .. }) | None => {
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "{prefix}{target} = {opt_expr}.unwrap_or_else(|| {fallback_default}.into());"
                );
            }
            Some(Guard::Block { body, .. }) => {
                self.indent(level);
                let _ = writeln!(self.out, "{prefix}{target} = match {opt_expr} {{");
                self.indent(level + 1);
                self.out.push_str("Some(v) => v,\n");
                self.indent(level + 1);
                self.out.push_str("None => {\n");
                self.push_scope();
                self.emit_block(body, level + 2);
                self.pop_scope();
                self.indent(level + 2);
                let _ = writeln!(self.out, "{fallback_default}.into()");
                self.indent(level + 1);
                self.out.push_str("}\n");
                self.indent(level);
                self.out.push_str("};\n");
            }
        }
    }

    fn emit_show_expr(&self, expr_id: ExprId) -> String {
        let expr = self.checked.program.expr(expr_id);
        match &expr.kind {
            ExprKind::Str { raw, parts } => {
                if parts.iter().any(|p| matches!(p, InterpPart::Var(_, _))) {
                    let mut fmt_str = String::new();
                    let mut args = Vec::new();
                    for part in parts {
                        match part {
                            InterpPart::Lit(l) => fmt_str.push_str(&escape_rust_fmt(l)),
                            InterpPart::Var(v, _) => {
                                if matches!(self.symbol_type(v), Type::List(_)) {
                                    fmt_str.push_str("{:?}");
                                } else {
                                    fmt_str.push_str("{}");
                                }
                                args.push(*v);
                            }
                        }
                    }
                    format!("println!(\"{fmt_str}\", {});", args.join(", "))
                } else {
                    format!("println!(\"{}\");", escape_rust_fmt(raw))
                }
            }
            _ => {
                let rs = self.emit_expr(expr_id);
                if matches!(self.expr_type(expr_id), Type::List(_)) {
                    format!("println!(\"{{:?}}\", {rs});")
                } else {
                    format!("println!(\"{{}}\", {rs});")
                }
            }
        }
    }

    fn emit_show_arg(&self, expr_id: ExprId) -> String {
        self.emit_expr(expr_id)
    }

    fn emit_expr_as_str(&self, expr_id: ExprId) -> String {
        match &self.checked.program.expr(expr_id).kind {
            ExprKind::Var(name) => format!("&{name}"),
            ExprKind::Str { raw, parts }
                if !parts.iter().any(|p| matches!(p, InterpPart::Var(_, _))) =>
            {
                format!("\"{}\"", escape_rust_str(raw))
            }
            _ => format!("&{}", self.emit_expr(expr_id)),
        }
    }

    fn symbol_type(&self, name: &str) -> Type {
        self.checked
            .symbols
            .iter()
            .rfind(|s| s.name == name)
            .map(|s| s.ty)
            .unwrap_or(Type::Text)
    }

    fn emit_expr(&self, expr_id: ExprId) -> String {
        let expr = self.checked.program.expr(expr_id);
        match &expr.kind {
            ExprKind::Str { raw, parts } => {
                if parts.iter().any(|p| matches!(p, InterpPart::Var(_, _))) {
                    let mut fmt_str = String::new();
                    let mut args = Vec::new();
                    for part in parts {
                        match part {
                            InterpPart::Lit(l) => fmt_str.push_str(&escape_rust_fmt(l)),
                            InterpPart::Var(v, _) => {
                                if matches!(self.symbol_type(v), Type::List(_)) {
                                    fmt_str.push_str("{:?}");
                                } else {
                                    fmt_str.push_str("{}");
                                }
                                args.push(*v);
                            }
                        }
                    }
                    format!("format!(\"{fmt_str}\", {})", args.join(", "))
                } else {
                    format!("\"{}\".to_string()", escape_rust_str(raw))
                }
            }
            ExprKind::Num { raw, .. } => {
                if raw.contains('.') {
                    raw.to_string()
                } else {
                    format!("{raw}.0")
                }
            }
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::List(items) => {
                if items.is_empty() {
                    if let Type::List(Some(et)) = self.expr_type(expr_id) {
                        let ty_str = match et {
                            ElemType::Text => "String",
                            ElemType::Number => "f64",
                            ElemType::Flag => "bool",
                        };
                        return format!("Vec::<{ty_str}>::new()");
                    }
                    return "Vec::new()".to_string();
                }
                let elems: Vec<String> = items.iter().map(|id| self.emit_expr(*id)).collect();
                format!("vec![{}]", elems.join(", "))
            }
            ExprKind::Var(name) => (*name).to_string(),
            ExprKind::Args => "args".to_string(),
            ExprKind::Unary { op, expr } => {
                let inner = self.emit_expr(*expr);
                match op {
                    UnaryOp::Neg => format!("-{inner}"),
                    UnaryOp::Not => format!("!{inner}"),
                    UnaryOp::Trim => format!("{inner}.trim().to_string()"),
                }
            }
            ExprKind::IsEmpty(inner) => {
                let inner_rs = self.emit_expr(*inner);
                format!("{inner_rs}.is_empty()")
            }
            ExprKind::IsNotEmpty(inner) => {
                let inner_rs = self.emit_expr(*inner);
                format!("!{inner_rs}.is_empty()")
            }
            ExprKind::CountOf(inner) => {
                let inner_rs = self.emit_expr(*inner);
                format!("({inner_rs}.len() as f64)")
            }
            ExprKind::Exists(inner) => {
                let path_rs = self.emit_expr_as_str(*inner);
                format!("std::path::Path::new({path_rs}).exists()")
            }
            ExprKind::NotExists(inner) => {
                let path_rs = self.emit_expr_as_str(*inner);
                format!("!std::path::Path::new({path_rs}).exists()")
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::Contains | BinOp::StartsWith | BinOp::EndsWith) {
                    let l = self.emit_expr(*lhs);
                    let r = self.emit_expr_as_str(*rhs);
                    let method = match op {
                        BinOp::Contains => "contains",
                        BinOp::StartsWith => "starts_with",
                        BinOp::EndsWith => "ends_with",
                        _ => unreachable!(),
                    };
                    return format!("{l}.{method}({r})");
                }
                let l = self.emit_expr(*lhs);
                let r = self.emit_expr(*rhs);
                let sym = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Eq | BinOp::Is => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::Contains | BinOp::StartsWith | BinOp::EndsWith => unreachable!(),
                };
                format!("{l} {sym} {r}")
            }
        }
    }
}

fn escape_rust_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(&next) = chars.peek() {
                    if matches!(next, '"' | '\\' | 'n' | 't' | 'r') {
                        out.push('\\');
                        out.push(chars.next().unwrap());
                        continue;
                    }
                }
                out.push_str("\\\\");
            }
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_rust_fmt(s: &str) -> String {
    escape_rust_str(s).replace('{', "{{").replace('}', "}}")
}
