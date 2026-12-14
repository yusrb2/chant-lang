use std::collections::HashSet;
use std::fmt::Write;

use chant_core::ast::{
    AssignOp, BinOp, ExprId, ExprKind, Guard, StmtId, StmtKind, Type, UnaryOp,
};
use chant_core::checker::CheckedProgram;
use chant_core::lexer::InterpPart;

struct CEmitter<'a, 'src> {
    checked: &'a CheckedProgram<'src>,
    out: String,
    declared_vars: Vec<HashSet<&'src str>>,
    tmp_counter: usize,
}

/// Emits minimal dependency-free C99 source from a validated Chant program.
pub fn emit_c(checked: &CheckedProgram<'_>) -> String {
    let mut emitter = CEmitter {
        checked,
        out: String::with_capacity(2048),
        declared_vars: vec![HashSet::new()],
        tmp_counter: 0,
    };

    emitter.emit_prelude();
    emitter.out.push_str("int main(void) {\n");
    let root = checked.program.root.clone();
    emitter.emit_block(&root, 1);
    emitter.out.push_str("    return 0;\n}\n");
    emitter.out
}

impl<'a, 'src> CEmitter<'a, 'src> {
    fn push_scope(&mut self) {
        self.declared_vars.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        self.declared_vars.pop();
    }

    fn is_declared(&self, name: &str) -> bool {
        self.declared_vars
            .iter()
            .rev()
            .any(|scope| scope.contains(name))
    }

    fn mark_declared(&mut self, name: &'src str) {
        if let Some(scope) = self.declared_vars.last_mut() {
            scope.insert(name);
        }
    }

    fn next_tmp(&mut self, prefix: &str) -> String {
        let id = self.tmp_counter;
        self.tmp_counter += 1;
        format!("_chant_{prefix}_{id}")
    }

    fn indent(&mut self, level: usize) {
        for _ in 0..level {
            self.out.push_str("    ");
        }
    }

    fn expr_type(&self, id: ExprId) -> Type {
        self.checked.expr_types[id.0 as usize]
    }

    fn emit_prelude(&mut self) {
        self.out.push_str(
            r#"#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#if defined(__GNUC__) || defined(__clang__)
#define CHANT_UNUSED __attribute__((unused))
#else
#define CHANT_UNUSED
#endif

typedef struct {
    const char **items;
    size_t len;
} ChantList;

CHANT_UNUSED static void chant_stop(const char *msg) {
    fprintf(stderr, "Error: %s\n", msg);
    exit(1);
}

CHANT_UNUSED static int chant_ask(const char *prompt, char *buf, size_t cap) {
    if (prompt && prompt[0] != '\0') {
        printf("%s ", prompt);
        fflush(stdout);
    }
    if (!fgets(buf, (int)cap, stdin)) {
        buf[0] = '\0';
        return 0;
    }
    size_t n = strlen(buf);
    while (n > 0 && (buf[n - 1] == '\n' || buf[n - 1] == '\r')) {
        buf[--n] = '\0';
    }
    return n > 0;
}

CHANT_UNUSED static int chant_to_number(const char *s, double *out) {
    if (!s || s[0] == '\0') return 0;
    errno = 0;
    char *end = NULL;
    double val = strtod(s, &end);
    if (errno == ERANGE || end == s) return 0;
    while (*end == ' ' || *end == '\t') end++;
    if (*end != '\0') return 0;
    *out = val;
    return 1;
}

CHANT_UNUSED static int chant_run(const char *cmd, char *out, size_t cap) {
    if (!out) {
        return system(cmd) == 0;
    }
    FILE *fp = popen(cmd, "r");
    if (!fp) return 0;
    size_t total = 0;
    while (total + 1 < cap && fgets(out + total, (int)(cap - total), fp)) {
        total += strlen(out + total);
    }
    while (total > 0 && (out[total - 1] == '\n' || out[total - 1] == '\r')) {
        out[--total] = '\0';
    }
    return pclose(fp) == 0;
}

CHANT_UNUSED static const char *chant_fmt_num(double v) {
    static char bufs[8][32];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 7;
    snprintf(b, 32, "%.15g", v);
    return b;
}

CHANT_UNUSED static const char *chant_fmt_list(ChantList list) {
    static char bufs[4][1024];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 3;
    size_t pos = 0;
    pos += (size_t)snprintf(b + pos, 1024 - pos, "[");
    for (size_t i = 0; i < list.len && pos + 8 < 1024; i++) {
        if (i > 0) {
            pos += (size_t)snprintf(b + pos, 1024 - pos, ", ");
        }
        pos += (size_t)snprintf(b + pos, 1024 - pos, "%s", list.items[i]);
    }
    snprintf(b + pos, 1024 - pos, "]");
    return b;
}

"#,
        );
    }

    fn emit_block(&mut self, stmts: &[StmtId], level: usize) {
        for &stmt_id in stmts {
            self.emit_stmt(stmt_id, level);
        }
    }

    fn emit_stmt(&mut self, stmt_id: StmtId, level: usize) {
        let stmt = self.checked.program.stmt(stmt_id).clone();
        match stmt.kind {
            StmtKind::Decl { name, value, .. } => {
                let ty = self.expr_type(value);
                self.mark_declared(name);
                match ty {
                    Type::Text => {
                        let tmp = self.emit_text_to_c_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "CHANT_UNUSED char v_{name}[1024] = \"\";");
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "snprintf(v_{name}, sizeof(v_{name}), \"%s\", {tmp});"
                        );
                    }
                    Type::Number => {
                        let c_expr = self.emit_scalar_expr(value);
                        self.indent(level);
                        let _ = writeln!(self.out, "CHANT_UNUSED double v_{name} = {c_expr};");
                    }
                    Type::Flag => {
                        let c_expr = self.emit_scalar_expr(value);
                        self.indent(level);
                        let _ = writeln!(self.out, "CHANT_UNUSED bool v_{name} = {c_expr};");
                    }
                    Type::List => {
                        let c_expr = self.emit_list_init(value, name, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "CHANT_UNUSED ChantList v_{name} = {c_expr};");
                    }
                }
            }

            StmtKind::Assign {
                name, op, value, ..
            } => match op {
                AssignOp::Inc => {
                    self.indent(level);
                    let _ = writeln!(self.out, "v_{name} += 1.0;");
                }
                AssignOp::AddAssign => {
                    let val = value.expect("AddAssign has value");
                    let c_expr = self.emit_scalar_expr(val);
                    self.indent(level);
                    let _ = writeln!(self.out, "v_{name} += {c_expr};");
                }
                AssignOp::Set => {
                    let val = value.expect("Set has value");
                    match self.expr_type(val) {
                        Type::Text => {
                            let tmp = self.emit_text_to_c_expr(val, level);
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "snprintf(v_{name}, sizeof(v_{name}), \"%s\", {tmp});"
                            );
                        }
                        Type::Number | Type::Flag => {
                            let c_expr = self.emit_scalar_expr(val);
                            self.indent(level);
                            let _ = writeln!(self.out, "v_{name} = {c_expr};");
                        }
                        Type::List => {
                            let c_expr = self.emit_list_init(val, name, level);
                            self.indent(level);
                            let _ = writeln!(self.out, "v_{name} = {c_expr};");
                        }
                    }
                }
            },

            StmtKind::Ask {
                prompt,
                target,
                guard,
                ..
            } => {
                let prompt_c = self.emit_text_to_c_expr(prompt, level);
                if !self.is_declared(target) {
                    self.mark_declared(target);
                    self.indent(level);
                    let _ = writeln!(self.out, "char v_{target}[1024] = \"\";");
                }
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_ask({prompt_c}, v_{target}, sizeof(v_{target}));"
                );
                if let Some(g) = guard {
                    self.emit_guard(&ok_var, &g, level);
                }
            }

            StmtKind::ToNumber {
                source,
                target,
                guard,
                ..
            } => {
                if !self.is_declared(target) {
                    self.mark_declared(target);
                    self.indent(level);
                    let _ = writeln!(self.out, "double v_{target} = 0.0;");
                }
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_to_number(v_{source}, &v_{target});"
                );
                if let Some(g) = guard {
                    self.emit_guard(&ok_var, &g, level);
                }
            }

            StmtKind::Show { value } => match self.expr_type(value) {
                Type::Text => {
                    let expr = self.checked.program.expr(value).clone();
                    if let ExprKind::Str { raw, parts } = expr.kind {
                        if parts.iter().any(|p| matches!(p, InterpPart::Var(_, _))) {
                            let (fmt_str, args) = self.build_interp_fmt(&parts);
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "printf(\"{fmt_str}\\n\", {});",
                                args.join(", ")
                            );
                        } else {
                            self.indent(level);
                            let _ = writeln!(self.out, "printf(\"%s\\n\", \"{}\");", escape_c_str(raw));
                        }
                    } else {
                        let c_expr = self.emit_text_to_c_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "printf(\"%s\\n\", {c_expr});");
                    }
                }
                Type::Number => {
                    let c_expr = self.emit_scalar_expr(value);
                    self.indent(level);
                    let _ = writeln!(self.out, "printf(\"%s\\n\", chant_fmt_num({c_expr}));");
                }
                Type::Flag => {
                    let c_expr = self.emit_scalar_expr(value);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "printf(\"%s\\n\", ({c_expr}) ? \"true\" : \"false\");"
                    );
                }
                Type::List => {
                    let c_expr = self.emit_list_expr(value);
                    self.indent(level);
                    let _ = writeln!(self.out, "printf(\"%s\\n\", chant_fmt_list({c_expr}));");
                }
            },

            StmtKind::Calc { expr, target, .. } => {
                let c_expr = self.emit_scalar_expr(expr);
                if !self.is_declared(target) {
                    self.mark_declared(target);
                    self.indent(level);
                    let _ = writeln!(self.out, "double v_{target} = {c_expr};");
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "v_{target} = {c_expr};");
                }
            }

            StmtKind::If {
                cond,
                then_body,
                else_body,
                ..
            } => {
                let cond_c = self.emit_scalar_expr(cond);
                self.indent(level);
                let _ = writeln!(self.out, "if ({cond_c}) {{");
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
                let msg_c = self.emit_text_to_c_expr(message, level);
                self.indent(level);
                let _ = writeln!(self.out, "chant_stop({msg_c});");
            }

            StmtKind::Skip => {
                self.indent(level);
                self.out.push_str("(void)0; /* skip */\n");
            }

            StmtKind::Run {
                command,
                target,
                guard,
            } => {
                let cmd_c = self.emit_text_to_c_expr(command, level);
                let ok_var = self.next_tmp("ok");
                if let Some((t_name, _)) = target {
                    if !self.is_declared(t_name) {
                        self.mark_declared(t_name);
                        self.indent(level);
                        let _ = writeln!(self.out, "char v_{t_name}[1024] = \"\";");
                    }
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_run({cmd_c}, v_{t_name}, sizeof(v_{t_name}));"
                    );
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = chant_run({cmd_c}, NULL, 0);");
                }
                if let Some(g) = guard {
                    self.emit_guard(&ok_var, &g, level);
                }
            }
        }
    }

    fn emit_guard(&mut self, ok_var: &str, guard: &Guard, level: usize) {
        match guard {
            Guard::Stop { message, .. } => {
                self.indent(level);
                let _ = writeln!(self.out, "if (!{ok_var}) {{");
                let msg_c = self.emit_text_to_c_expr(*message, level + 1);
                self.indent(level + 1);
                let _ = writeln!(self.out, "chant_stop({msg_c});");
                self.indent(level);
                self.out.push_str("}\n");
            }
            Guard::Skip { .. } => {
                self.indent(level);
                let _ = writeln!(self.out, "(void){ok_var}; /* or skip */");
            }
            Guard::Block { body, .. } => {
                self.indent(level);
                let _ = writeln!(self.out, "if (!{ok_var}) {{");
                self.push_scope();
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }
        }
    }

    fn emit_list_init(&mut self, expr_id: ExprId, var_hint: &str, level: usize) -> String {
        let expr = self.checked.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::List(items) => {
                if items.is_empty() {
                    return "(ChantList){ NULL, 0 }".to_string();
                }
                let arr_name = self.next_tmp(var_hint);
                let mut elems = Vec::with_capacity(items.len());
                for item_id in items {
                    let elem = match self.expr_type(item_id) {
                        Type::Text => self.emit_text_to_c_expr(item_id, level),
                        Type::Number => format!("chant_fmt_num({})", self.emit_scalar_expr(item_id)),
                        Type::Flag => {
                            format!("(({}) ? \"true\" : \"false\")", self.emit_scalar_expr(item_id))
                        }
                        Type::List => format!("chant_fmt_list({})", self.emit_list_expr(item_id)),
                    };
                    elems.push(elem);
                }
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "const char *{arr_name}[] = {{ {} }};",
                    elems.join(", ")
                );
                format!("(ChantList){{ {arr_name}, {} }}", elems.len())
            }
            ExprKind::Var(name) => format!("v_{name}"),
            _ => "(ChantList){ NULL, 0 }".to_string(),
        }
    }

    fn emit_list_expr(&self, expr_id: ExprId) -> String {
        match &self.checked.program.expr(expr_id).kind {
            ExprKind::Var(name) => format!("v_{name}"),
            _ => "(ChantList){ NULL, 0 }".to_string(),
        }
    }

    fn emit_text_to_c_expr(&mut self, expr_id: ExprId, level: usize) -> String {
        let expr = self.checked.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::Var(name) => format!("v_{name}"),
            ExprKind::Str { raw, parts } => {
                let has_vars = parts.iter().any(|p| matches!(p, InterpPart::Var(_, _)));
                if !has_vars {
                    return format!("\"{}\"", escape_c_str(raw));
                }
                let buf = self.next_tmp("str");
                let (fmt_str, args) = self.build_interp_fmt(&parts);
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "char {buf}[4096]; snprintf({buf}, sizeof({buf}), \"{fmt_str}\", {});",
                    args.join(", ")
                );
                buf
            }
            _ => "\"\"".to_string(),
        }
    }

    fn build_interp_fmt(&self, parts: &[InterpPart<'src>]) -> (String, Vec<String>) {
        let mut fmt_str = String::new();
        let mut args = Vec::new();
        for part in parts {
            match part {
                InterpPart::Lit(lit) => {
                    fmt_str.push_str(&escape_c_fmt(lit));
                }
                InterpPart::Var(var_name, _) => {
                    fmt_str.push_str("%s");
                    let var_ty = self.lookup_symbol_type(var_name);
                    match var_ty {
                        Type::Text => args.push(format!("v_{var_name}")),
                        Type::Number => args.push(format!("chant_fmt_num(v_{var_name})")),
                        Type::Flag => {
                            args.push(format!("(v_{var_name} ? \"true\" : \"false\")"))
                        }
                        Type::List => args.push(format!("chant_fmt_list(v_{var_name})")),
                    }
                }
            }
        }
        (fmt_str, args)
    }

    fn lookup_symbol_type(&self, name: &str) -> Type {
        self.checked
            .symbols
            .iter()
            .rfind(|s| s.name == name)
            .map(|s| s.ty)
            .unwrap_or(Type::Text)
    }

    fn emit_scalar_expr(&mut self, expr_id: ExprId) -> String {
        let expr = self.checked.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::Num { raw, .. } => {
                if raw.contains('.') {
                    raw.to_string()
                } else {
                    format!("{raw}.0")
                }
            }
            ExprKind::Bool(b) => (if b { "true" } else { "false" }).to_string(),
            ExprKind::Var(name) => format!("v_{name}"),
            ExprKind::Str { raw, .. } => format!("\"{}\"", escape_c_str(raw)),
            ExprKind::Unary { op, expr: inner } => {
                let inner_c = self.emit_scalar_expr(inner);
                match op {
                    UnaryOp::Neg => format!("(-({inner_c}))"),
                    UnaryOp::Not => format!("(!({inner_c}))"),
                }
            }
            ExprKind::IsEmpty(inner) => match self.expr_type(inner) {
                Type::Text => format!("({}[0] == '\\0')", self.emit_scalar_expr(inner)),
                Type::List => format!("({}.len == 0)", self.emit_list_expr(inner)),
                _ => "false".to_string(),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                let lty = self.expr_type(lhs);
                if matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Is) && lty == Type::Text {
                    let l_c = self.emit_scalar_expr(lhs);
                    let r_c = self.emit_scalar_expr(rhs);
                    let cmp = if op == BinOp::Ne { "!= 0" } else { "== 0" };
                    return format!("(strcmp({l_c}, {r_c}) {cmp})");
                }
                let l_c = self.emit_scalar_expr(lhs);
                let r_c = self.emit_scalar_expr(rhs);
                match op {
                    BinOp::Add => format!("({l_c} + {r_c})"),
                    BinOp::Sub => format!("({l_c} - {r_c})"),
                    BinOp::Mul => format!("({l_c} * {r_c})"),
                    BinOp::Div => format!("({l_c} / {r_c})"),
                    BinOp::Mod => format!("((double)((long long){l_c} % (long long){r_c}))"),
                    BinOp::Eq | BinOp::Is => format!("({l_c} == {r_c})"),
                    BinOp::Ne => format!("({l_c} != {r_c})"),
                    BinOp::Lt => format!("({l_c} < {r_c})"),
                    BinOp::Le => format!("({l_c} <= {r_c})"),
                    BinOp::Gt => format!("({l_c} > {r_c})"),
                    BinOp::Ge => format!("({l_c} >= {r_c})"),
                    BinOp::And => format!("({l_c} && {r_c})"),
                    BinOp::Or => format!("({l_c} || {r_c})"),
                }
            }
            ExprKind::List(_) => "0".to_string(),
        }
    }
}

fn escape_c_str(s: &str) -> String {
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

fn escape_c_fmt(s: &str) -> String {
    escape_c_str(s).replace('%', "%%")
}
