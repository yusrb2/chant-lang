use std::collections::HashSet;
use std::fmt::Write;

use chant_core::ast::{
    AssignOp, BinOp, ElemType, ExprId, ExprKind, Guard, ReadMode, StmtId, StmtKind, Type, UnaryOp,
};
use chant_core::checker::CheckedProgram;
use chant_core::lexer::InterpPart;

struct CEmitter<'a, 'src> {
    checked: &'a CheckedProgram<'src>,
    out: String,
    declared_vars: Vec<HashSet<&'src str>>,
    var_types: Vec<(&'src str, Type)>,
    tmp_counter: usize,
}

/// Emits minimal dependency-free C99 source from a validated Chant program.
pub fn emit_c(checked: &CheckedProgram<'_>) -> String {
    let mut emitter = CEmitter {
        checked,
        out: String::with_capacity(4096),
        declared_vars: vec![HashSet::new()],
        var_types: Vec::new(),
        tmp_counter: 0,
    };

    emitter.emit_prelude();
    let root = checked.program.root.clone();
    let mut task_defs = Vec::new();
    for &id in &root {
        if let StmtKind::Task { name, body, .. } = &checked.program.stmt(id).kind {
            task_defs.push((*name, body.clone()));
        }
    }
    for (name, _) in &task_defs {
        let _ = writeln!(emitter.out, "static void chant_task_{name}(void);");
    }
    if !task_defs.is_empty() {
        emitter.out.push('\n');
    }
    for (name, body) in &task_defs {
        let _ = writeln!(emitter.out, "static void chant_task_{name}(void) {{");
        emitter.push_scope();
        emitter.emit_block(body, 1);
        emitter.pop_scope();
        emitter.out.push_str("}\n\n");
    }

    emitter.out.push_str("int main(int argc, char **argv) {\n");
    emitter.out.push_str("    chant_cli_args = chant_text_list_new();\n");
    emitter.out.push_str("    for (int _chant_a = 1; _chant_a < argc; _chant_a++) {\n");
    emitter.out.push_str("        chant_text_list_add(chant_cli_args, argv[_chant_a]);\n");
    emitter.out.push_str("    }\n");
    emitter.emit_block(&root, 1);
    emitter.out.push_str("    return 0;\n}\n");
    emitter.out
}

impl<'a, 'src> CEmitter<'a, 'src> {
    fn push_scope(&mut self) {
        self.declared_vars.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        if let Some(scope) = self.declared_vars.pop() {
            for name in scope {
                if let Some(pos) = self.var_types.iter().rposition(|(n, _)| *n == name) {
                    self.var_types.remove(pos);
                }
            }
        }
    }

    fn is_declared(&self, name: &str) -> bool {
        self.declared_vars
            .iter()
            .rev()
            .any(|scope| scope.contains(name))
    }

    fn mark_declared(&mut self, name: &'src str, ty: Type) {
        if let Some(scope) = self.declared_vars.last_mut() {
            scope.insert(name);
        }
        self.var_types.push((name, ty));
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

    fn lookup_var_type(&self, name: &str) -> Type {
        if let Some((_, ty)) = self.var_types.iter().rfind(|(n, _)| *n == name) {
            return *ty;
        }
        self.checked
            .symbols
            .iter()
            .rfind(|s| s.name == name)
            .map(|s| s.ty)
            .unwrap_or(Type::Text)
    }

    fn resolved_decl_list_elem(&self, name: &str, expr_ty: Type) -> ElemType {
        if let Type::List(Some(et)) = expr_ty {
            return et;
        }
        if let Some(sym) = self.checked.symbols.iter().find(|s| s.name == name) {
            if let Type::List(Some(et)) = sym.ty {
                return et;
            }
        }
        ElemType::Text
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
    char **items;
    size_t len;
    size_t cap;
} ChantTextListData;
typedef ChantTextListData *ChantTextList;

typedef struct {
    double *items;
    size_t len;
    size_t cap;
} ChantNumListData;
typedef ChantNumListData *ChantNumList;

typedef struct {
    bool *items;
    size_t len;
    size_t cap;
} ChantFlagListData;
typedef ChantFlagListData *ChantFlagList;

typedef struct {
    void *ptr;
    int kind; /* 0 = text, 1 = num, 2 = flag */
} ChantTrackedAlloc;

static ChantTrackedAlloc *chant_allocs = NULL;
static size_t chant_allocs_len = 0;
static size_t chant_allocs_cap = 0;
static int chant_atexit_registered = 0;
CHANT_UNUSED static ChantTextList chant_cli_args = NULL;

CHANT_UNUSED static void chant_stop(const char *msg) {
    fprintf(stderr, "Error: %s\n", msg);
    exit(1);
}

static void *chant_xmalloc(size_t sz) {
    void *p = malloc(sz > 0 ? sz : 1);
    if (!p) chant_stop("Out of memory");
    return p;
}

static void *chant_xrealloc(void *ptr, size_t sz) {
    void *p = realloc(ptr, sz > 0 ? sz : 1);
    if (!p) chant_stop("Out of memory");
    return p;
}

static char *chant_strdup(const char *s) {
    size_t n = strlen(s) + 1;
    char *copy = (char *)chant_xmalloc(n);
    memcpy(copy, s, n);
    return copy;
}

static void chant_cleanup_all(void) {
    for (size_t i = 0; i < chant_allocs_len; i++) {
        void *p = chant_allocs[i].ptr;
        int kind = chant_allocs[i].kind;
        if (!p) continue;
        if (kind == 0) {
            ChantTextList l = (ChantTextList)p;
            for (size_t j = 0; j < l->len; j++) free(l->items[j]);
            free(l->items);
            free(l);
        } else if (kind == 1) {
            ChantNumList l = (ChantNumList)p;
            free(l->items);
            free(l);
        } else if (kind == 2) {
            ChantFlagList l = (ChantFlagList)p;
            free(l->items);
            free(l);
        }
    }
    free(chant_allocs);
    chant_allocs = NULL;
    chant_allocs_len = 0;
    chant_allocs_cap = 0;
}

static void chant_track_alloc(void *ptr, int kind) {
    if (!chant_atexit_registered) {
        atexit(chant_cleanup_all);
        chant_atexit_registered = 1;
    }
    if (chant_allocs_len == chant_allocs_cap) {
        size_t next = chant_allocs_cap == 0 ? 8 : chant_allocs_cap * 2;
        chant_allocs = (ChantTrackedAlloc *)chant_xrealloc(
            chant_allocs, next * sizeof(ChantTrackedAlloc));
        chant_allocs_cap = next;
    }
    chant_allocs[chant_allocs_len].ptr = ptr;
    chant_allocs[chant_allocs_len].kind = kind;
    chant_allocs_len++;
}

CHANT_UNUSED static ChantTextList chant_text_list_new(void) {
    ChantTextList l = (ChantTextList)chant_xmalloc(sizeof(ChantTextListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    chant_track_alloc(l, 0);
    return l;
}

CHANT_UNUSED static void chant_text_list_add(ChantTextList l, const char *s) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        l->items = (char **)chant_xrealloc(l->items, next * sizeof(char *));
        l->cap = next;
    }
    l->items[l->len++] = chant_strdup(s);
}

CHANT_UNUSED static void chant_text_list_remove(ChantTextList l, const char *s) {
    size_t write = 0;
    for (size_t i = 0; i < l->len; i++) {
        if (strcmp(l->items[i], s) == 0) {
            free(l->items[i]);
        } else {
            l->items[write++] = l->items[i];
        }
    }
    l->len = write;
}

CHANT_UNUSED static void chant_text_list_clear(ChantTextList l) {
    for (size_t i = 0; i < l->len; i++) {
        free(l->items[i]);
    }
    l->len = 0;
}

CHANT_UNUSED static ChantNumList chant_num_list_new(void) {
    ChantNumList l = (ChantNumList)chant_xmalloc(sizeof(ChantNumListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    chant_track_alloc(l, 1);
    return l;
}

CHANT_UNUSED static void chant_num_list_add(ChantNumList l, double v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        l->items = (double *)chant_xrealloc(l->items, next * sizeof(double));
        l->cap = next;
    }
    l->items[l->len++] = v;
}

CHANT_UNUSED static void chant_num_list_remove(ChantNumList l, double v) {
    size_t write = 0;
    for (size_t i = 0; i < l->len; i++) {
        if (l->items[i] != v) {
            l->items[write++] = l->items[i];
        }
    }
    l->len = write;
}

CHANT_UNUSED static ChantFlagList chant_flag_list_new(void) {
    ChantFlagList l = (ChantFlagList)chant_xmalloc(sizeof(ChantFlagListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    chant_track_alloc(l, 2);
    return l;
}

CHANT_UNUSED static void chant_flag_list_add(ChantFlagList l, bool v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        l->items = (bool *)chant_xrealloc(l->items, next * sizeof(bool));
        l->cap = next;
    }
    l->items[l->len++] = v;
}

CHANT_UNUSED static void chant_flag_list_remove(ChantFlagList l, bool v) {
    size_t write = 0;
    for (size_t i = 0; i < l->len; i++) {
        if (l->items[i] != v) {
            l->items[write++] = l->items[i];
        }
    }
    l->len = write;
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
    int ch;
    if (total + 1 >= cap) {
        while ((ch = fgetc(fp)) != EOF) {}
    }
    while (total > 0 && (out[total - 1] == '\n' || out[total - 1] == '\r')) {
        out[--total] = '\0';
    }
    return pclose(fp) == 0;
}

CHANT_UNUSED static void chant_read_stream_lines(FILE *fp, ChantTextList out) {
    size_t cap = 256;
    size_t len = 0;
    char *line = (char *)chant_xmalloc(cap);
    int ch;
    while ((ch = fgetc(fp)) != EOF) {
        if (ch == '\n') {
            if (len > 0 && line[len - 1] == '\r') len--;
            line[len] = '\0';
            chant_text_list_add(out, line);
            len = 0;
        } else {
            if (len + 1 >= cap) {
                cap *= 2;
                line = (char *)chant_xrealloc(line, cap);
            }
            line[len++] = (char)ch;
        }
    }
    if (len > 0) {
        if (line[len - 1] == '\r') len--;
        line[len] = '\0';
        chant_text_list_add(out, line);
    }
    free(line);
}

CHANT_UNUSED static int chant_read_text(const char *path, char *buf, size_t cap) {
    if (!path || !buf || cap == 0) return 0;
    FILE *fp = fopen(path, "rb");
    if (!fp) {
        buf[0] = '\0';
        return 0;
    }
    size_t n = fread(buf, 1, cap - 1, fp);
    buf[n] = '\0';
    int ok = !ferror(fp);
    if (fclose(fp) != 0) ok = 0;
    return ok;
}

CHANT_UNUSED static int chant_read_lines(const char *path, ChantTextList out) {
    if (!path || !out) return 0;
    FILE *fp = fopen(path, "rb");
    if (!fp) return 0;
    chant_text_list_clear(out);
    chant_read_stream_lines(fp, out);
    int ok = !ferror(fp);
    if (fclose(fp) != 0) ok = 0;
    return ok;
}

CHANT_UNUSED static int chant_write_file(const char *path, const char *content, int append) {
    if (!path || !content) return 0;
    FILE *fp = fopen(path, append ? "ab" : "wb");
    if (!fp) return 0;
    size_t len = strlen(content);
    size_t wrote = len > 0 ? fwrite(content, 1, len, fp) : 0;
    int ok = (wrote == len) && !ferror(fp);
    if (fclose(fp) != 0) ok = 0;
    return ok;
}

CHANT_UNUSED static int chant_capture_text(const char *cmd, char *out, size_t cap) {
    return chant_run(cmd, out, cap);
}

CHANT_UNUSED static int chant_capture_lines(const char *cmd, ChantTextList out) {
    if (!cmd || !out) return 0;
    FILE *fp = popen(cmd, "r");
    if (!fp) return 0;
    chant_text_list_clear(out);
    chant_read_stream_lines(fp, out);
    return pclose(fp) == 0;
}

CHANT_UNUSED static int chant_arg(double idx, char *buf, size_t cap) {
    if (!chant_cli_args || !buf || cap == 0) return 0;
    long long i = (long long)idx;
    if (i < 1 || (double)i != idx || (size_t)i > chant_cli_args->len) {
        buf[0] = '\0';
        return 0;
    }
    snprintf(buf, cap, "%s", chant_cli_args->items[i - 1]);
    return 1;
}

CHANT_UNUSED static bool chant_contains(const char *hay, const char *needle) {
    if (!hay || !needle) return false;
    return strstr(hay, needle) != NULL;
}

CHANT_UNUSED static bool chant_starts_with(const char *s, const char *prefix) {
    if (!s || !prefix) return false;
    size_t plen = strlen(prefix);
    return strncmp(s, prefix, plen) == 0;
}

CHANT_UNUSED static bool chant_ends_with(const char *s, const char *suffix) {
    if (!s || !suffix) return false;
    size_t slen = strlen(s);
    size_t xlen = strlen(suffix);
    if (xlen > slen) return false;
    return strcmp(s + (slen - xlen), suffix) == 0;
}

CHANT_UNUSED static const char *chant_trim(const char *s) {
    static char bufs[4][4096];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 3;
    if (!s) {
        b[0] = '\0';
        return b;
    }
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    size_t len = strlen(s);
    while (len > 0 && (s[len - 1] == ' ' || s[len - 1] == '\t' || s[len - 1] == '\n' || s[len - 1] == '\r')) {
        len--;
    }
    if (len >= 4096) len = 4095;
    memcpy(b, s, len);
    b[len] = '\0';
    return b;
}

CHANT_UNUSED static const char *chant_fmt_num(double v) {
    static char bufs[8][32];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 7;
    snprintf(b, 32, "%.15g", v);
    return b;
}

CHANT_UNUSED static const char *chant_fmt_text_list(ChantTextList list) {
    static char bufs[4][2048];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 3;
    size_t pos = 0;
    pos += (size_t)snprintf(b + pos, 2048 - pos, "[");
    for (size_t i = 0; i < list->len && pos + 8 < 2048; i++) {
        if (i > 0) pos += (size_t)snprintf(b + pos, 2048 - pos, ", ");
        pos += (size_t)snprintf(b + pos, 2048 - pos, "%s", list->items[i]);
    }
    snprintf(b + pos, 2048 - pos, "]");
    return b;
}

CHANT_UNUSED static const char *chant_fmt_num_list(ChantNumList list) {
    static char bufs[4][2048];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 3;
    size_t pos = 0;
    pos += (size_t)snprintf(b + pos, 2048 - pos, "[");
    for (size_t i = 0; i < list->len && pos + 8 < 2048; i++) {
        if (i > 0) pos += (size_t)snprintf(b + pos, 2048 - pos, ", ");
        pos += (size_t)snprintf(b + pos, 2048 - pos, "%s", chant_fmt_num(list->items[i]));
    }
    snprintf(b + pos, 2048 - pos, "]");
    return b;
}

CHANT_UNUSED static const char *chant_fmt_flag_list(ChantFlagList list) {
    static char bufs[4][2048];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 3;
    size_t pos = 0;
    pos += (size_t)snprintf(b + pos, 2048 - pos, "[");
    for (size_t i = 0; i < list->len && pos + 8 < 2048; i++) {
        if (i > 0) pos += (size_t)snprintf(b + pos, 2048 - pos, ", ");
        pos += (size_t)snprintf(b + pos, 2048 - pos, "%s", list->items[i] ? "true" : "false");
    }
    snprintf(b + pos, 2048 - pos, "]");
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
                match ty {
                    Type::Text => {
                        self.mark_declared(name, Type::Text);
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
                        self.mark_declared(name, Type::Number);
                        let c_expr = self.emit_scalar_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "CHANT_UNUSED double v_{name} = {c_expr};");
                    }
                    Type::Flag => {
                        self.mark_declared(name, Type::Flag);
                        let c_expr = self.emit_scalar_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "CHANT_UNUSED bool v_{name} = {c_expr};");
                    }
                    Type::List(_) => {
                        let elem = self.resolved_decl_list_elem(name, ty);
                        self.mark_declared(name, Type::List(Some(elem)));
                        let list_var = format!("v_{name}");
                        self.emit_list_decl(value, &list_var, elem, level);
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
                    let c_expr = self.emit_scalar_expr(val, level);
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
                            let c_expr = self.emit_scalar_expr(val, level);
                            self.indent(level);
                            let _ = writeln!(self.out, "v_{name} = {c_expr};");
                        }
                        Type::List(_) => {
                            let elem = self.resolved_decl_list_elem(name, self.lookup_var_type(name));
                            let tmp_list = self.next_tmp(name);
                            self.emit_list_decl(val, &tmp_list, elem, level);
                            self.indent(level);
                            let _ = writeln!(self.out, "v_{name} = {tmp_list};");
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
                    self.mark_declared(target, Type::Text);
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
                    self.mark_declared(target, Type::Number);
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
                    let c_expr = self.emit_scalar_expr(value, level);
                    self.indent(level);
                    let _ = writeln!(self.out, "printf(\"%s\\n\", chant_fmt_num({c_expr}));");
                }
                Type::Flag => {
                    let c_expr = self.emit_scalar_expr(value, level);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "printf(\"%s\\n\", ({c_expr}) ? \"true\" : \"false\");"
                    );
                }
                Type::List(elem_opt) => {
                    let elem = self.resolve_expr_list_elem(value, elem_opt);
                    let list_c = self.emit_list_expr_or_tmp(value, elem, level);
                    let fmt_fn = match elem {
                        ElemType::Text => "chant_fmt_text_list",
                        ElemType::Number => "chant_fmt_num_list",
                        ElemType::Flag => "chant_fmt_flag_list",
                    };
                    self.indent(level);
                    let _ = writeln!(self.out, "printf(\"%s\\n\", {fmt_fn}({list_c}));");
                }
            },

            StmtKind::Calc { expr, target, .. } => {
                let c_expr = self.emit_scalar_expr(expr, level);
                if !self.is_declared(target) {
                    self.mark_declared(target, Type::Number);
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
                let cond_c = self.emit_scalar_expr(cond, level);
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

            StmtKind::Break => {
                self.indent(level);
                self.out.push_str("break;\n");
            }

            StmtKind::Skip => {
                self.indent(level);
                self.out.push_str("continue;\n");
            }

            StmtKind::Add { value, list, .. } => {
                let elem = match self.lookup_var_type(list) {
                    Type::List(Some(et)) => et,
                    _ => ElemType::from_type(self.expr_type(value)).unwrap_or(ElemType::Text),
                };
                match elem {
                    ElemType::Text => {
                        let val_c = self.emit_text_to_c_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_text_list_add(v_{list}, {val_c});");
                    }
                    ElemType::Number => {
                        let val_c = self.emit_scalar_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_num_list_add(v_{list}, {val_c});");
                    }
                    ElemType::Flag => {
                        let val_c = self.emit_scalar_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_flag_list_add(v_{list}, {val_c});");
                    }
                }
            }

            StmtKind::Remove { value, list, .. } => {
                let elem = match self.lookup_var_type(list) {
                    Type::List(Some(et)) => et,
                    _ => ElemType::from_type(self.expr_type(value)).unwrap_or(ElemType::Text),
                };
                match elem {
                    ElemType::Text => {
                        let val_c = self.emit_text_to_c_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_text_list_remove(v_{list}, {val_c});");
                    }
                    ElemType::Number => {
                        let val_c = self.emit_scalar_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_num_list_remove(v_{list}, {val_c});");
                    }
                    ElemType::Flag => {
                        let val_c = self.emit_scalar_expr(value, level);
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_flag_list_remove(v_{list}, {val_c});");
                    }
                }
            }

            StmtKind::Each {
                item, list, body, ..
            } => {
                let (list_c, elem) = if list == "args" && !self.is_declared("args") {
                    ("chant_cli_args".to_string(), ElemType::Text)
                } else {
                    let elem = match self.lookup_var_type(list) {
                        Type::List(Some(et)) => et,
                        _ => ElemType::Text,
                    };
                    (format!("v_{list}"), elem)
                };
                let idx_var = self.next_tmp("i");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "for (size_t {idx_var} = 0; {idx_var} < {list_c}->len; {idx_var}++) {{"
                );
                self.push_scope();
                self.mark_declared(item, elem.to_type());
                match elem {
                    ElemType::Text => {
                        self.indent(level + 1);
                        let _ = writeln!(self.out, "CHANT_UNUSED char v_{item}[1024] = \"\";");
                        self.indent(level + 1);
                        let _ = writeln!(
                            self.out,
                            "snprintf(v_{item}, sizeof(v_{item}), \"%s\", {list_c}->items[{idx_var}]);"
                        );
                    }
                    ElemType::Number => {
                        self.indent(level + 1);
                        let _ = writeln!(
                            self.out,
                            "CHANT_UNUSED double v_{item} = {list_c}->items[{idx_var}];"
                        );
                    }
                    ElemType::Flag => {
                        self.indent(level + 1);
                        let _ = writeln!(
                            self.out,
                            "CHANT_UNUSED bool v_{item} = {list_c}->items[{idx_var}];"
                        );
                    }
                }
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
                let cmd_c = self.emit_text_to_c_expr(command, level);
                let ok_var = self.next_tmp("ok");
                if let Some((t_name, _)) = target {
                    if !self.is_declared(t_name) {
                        self.mark_declared(t_name, Type::Text);
                        self.indent(level);
                        let _ = writeln!(self.out, "CHANT_UNUSED char v_{t_name}[1024] = \"\";");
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

            StmtKind::Read {
                mode,
                path,
                target,
                guard,
                ..
            } => {
                let path_c = self.emit_text_to_c_expr(path, level);
                self.emit_io_or_capture(mode, true, &path_c, target, guard.as_ref(), level);
            }

            StmtKind::Write {
                content,
                path,
                append,
                guard,
            } => {
                let content_c = self.emit_text_to_c_expr(content, level);
                let path_c = self.emit_text_to_c_expr(path, level);
                let ok_var = self.next_tmp("ok");
                let append_flag = if append { 1 } else { 0 };
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_write_file({path_c}, {content_c}, {append_flag});"
                );
                if let Some(g) = guard {
                    self.emit_guard(&ok_var, &g, level);
                }
            }

            StmtKind::Capture {
                mode,
                command,
                target,
                guard,
                ..
            } => {
                let cmd_c = self.emit_text_to_c_expr(command, level);
                self.emit_io_or_capture(mode, false, &cmd_c, target, guard.as_ref(), level);
            }

            StmtKind::Arg {
                index,
                target,
                guard,
                ..
            } => {
                let idx_c = self.emit_scalar_expr(index, level);
                if !self.is_declared(target) {
                    self.mark_declared(target, Type::Text);
                    self.indent(level);
                    let _ = writeln!(self.out, "CHANT_UNUSED char v_{target}[1024] = \"\";");
                }
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_arg({idx_c}, v_{target}, sizeof(v_{target}));"
                );
                if let Some(g) = guard {
                    self.emit_guard(&ok_var, &g, level);
                }
            }

            StmtKind::Task { .. } => {
                // Emitted at file scope before `main`.
            }

            StmtKind::Do { name, .. } => {
                self.indent(level);
                let _ = writeln!(self.out, "chant_task_{name}();");
            }
        }
    }

    fn emit_io_or_capture(
        &mut self,
        mode: ReadMode,
        is_file: bool,
        src_c: &str,
        target: &'src str,
        guard: Option<&Guard>,
        level: usize,
    ) {
        let ok_var = self.next_tmp("ok");
        match mode {
            ReadMode::Text => {
                if !self.is_declared(target) {
                    self.mark_declared(target, Type::Text);
                    self.indent(level);
                    let _ = writeln!(self.out, "CHANT_UNUSED char v_{target}[4096] = \"\";");
                }
                let fn_name = if is_file {
                    "chant_read_text"
                } else {
                    "chant_capture_text"
                };
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = {fn_name}({src_c}, v_{target}, sizeof(v_{target}));"
                );
            }
            ReadMode::Lines => {
                if !self.is_declared(target) {
                    self.mark_declared(target, Type::List(Some(ElemType::Text)));
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "CHANT_UNUSED ChantTextList v_{target} = chant_text_list_new();"
                    );
                }
                let fn_name = if is_file {
                    "chant_read_lines"
                } else {
                    "chant_capture_lines"
                };
                self.indent(level);
                let _ = writeln!(self.out, "int {ok_var} = {fn_name}({src_c}, v_{target});");
            }
        }
        if let Some(g) = guard {
            self.emit_guard(&ok_var, g, level);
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

    fn resolve_expr_list_elem(&self, expr_id: ExprId, elem_opt: Option<ElemType>) -> ElemType {
        if let Some(et) = elem_opt {
            return et;
        }
        if let ExprKind::Var(name) = self.checked.program.expr(expr_id).kind {
            if let Type::List(Some(et)) = self.lookup_var_type(name) {
                return et;
            }
        }
        ElemType::Text
    }

    fn emit_list_decl(
        &mut self,
        expr_id: ExprId,
        c_var: &str,
        elem: ElemType,
        level: usize,
    ) {
        let (c_ty, new_fn, add_fn) = match elem {
            ElemType::Text => ("ChantTextList", "chant_text_list_new", "chant_text_list_add"),
            ElemType::Number => ("ChantNumList", "chant_num_list_new", "chant_num_list_add"),
            ElemType::Flag => ("ChantFlagList", "chant_flag_list_new", "chant_flag_list_add"),
        };

        let expr = self.checked.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::Var(other) => {
                self.indent(level);
                let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} {c_var} = v_{other};");
            }
            ExprKind::List(items) => {
                self.indent(level);
                let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} {c_var} = {new_fn}();");
                for item_id in items {
                    let val_c = match elem {
                        ElemType::Text => self.emit_text_to_c_expr(item_id, level),
                        ElemType::Number | ElemType::Flag => self.emit_scalar_expr(item_id, level),
                    };
                    self.indent(level);
                    let _ = writeln!(self.out, "{add_fn}({c_var}, {val_c});");
                }
            }
            _ => {
                self.indent(level);
                let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} {c_var} = {new_fn}();");
            }
        }
    }

    fn emit_list_expr_or_tmp(
        &mut self,
        expr_id: ExprId,
        elem: ElemType,
        level: usize,
    ) -> String {
        if let ExprKind::Var(name) = self.checked.program.expr(expr_id).kind {
            return format!("v_{name}");
        }
        let tmp = self.next_tmp("list");
        self.emit_list_decl(expr_id, &tmp, elem, level);
        tmp
    }

    fn emit_list_expr(&self, expr_id: ExprId) -> String {
        match &self.checked.program.expr(expr_id).kind {
            ExprKind::Var(name) => format!("v_{name}"),
            ExprKind::Args => "chant_cli_args".to_string(),
            _ => "NULL".to_string(),
        }
    }

    fn emit_text_to_c_expr(&mut self, expr_id: ExprId, level: usize) -> String {
        let expr = self.checked.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::Var(name) => format!("v_{name}"),
            ExprKind::Unary {
                op: UnaryOp::Trim,
                expr: inner,
            } => {
                let inner_c = self.emit_text_to_c_expr(inner, level);
                format!("chant_trim({inner_c})")
            }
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
                    let var_ty = self.lookup_var_type(var_name);
                    match var_ty {
                        Type::Text => args.push(format!("v_{var_name}")),
                        Type::Number => args.push(format!("chant_fmt_num(v_{var_name})")),
                        Type::Flag => {
                            args.push(format!("(v_{var_name} ? \"true\" : \"false\")"))
                        }
                        Type::List(elem_opt) => {
                            let fmt_fn = match elem_opt {
                                Some(ElemType::Number) => "chant_fmt_num_list",
                                Some(ElemType::Flag) => "chant_fmt_flag_list",
                                _ => "chant_fmt_text_list",
                            };
                            args.push(format!("{fmt_fn}(v_{var_name})"));
                        }
                    }
                }
            }
        }
        (fmt_str, args)
    }

    fn emit_scalar_expr(&mut self, expr_id: ExprId, level: usize) -> String {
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
            ExprKind::Args => "chant_cli_args".to_string(),
            ExprKind::Str { .. } => self.emit_text_to_c_expr(expr_id, level),
            ExprKind::Unary { op, expr: inner } => match op {
                UnaryOp::Trim => self.emit_text_to_c_expr(expr_id, level),
                UnaryOp::Neg => format!("(-({}))", self.emit_scalar_expr(inner, level)),
                UnaryOp::Not => format!("(!({}))", self.emit_scalar_expr(inner, level)),
            },
            ExprKind::IsEmpty(inner) => match self.expr_type(inner) {
                Type::Text => format!("({}[0] == '\\0')", self.emit_text_to_c_expr(inner, level)),
                Type::List(_) => format!("({}->len == 0)", self.emit_list_expr(inner)),
                _ => "false".to_string(),
            },
            ExprKind::IsNotEmpty(inner) => match self.expr_type(inner) {
                Type::Text => format!("({}[0] != '\\0')", self.emit_text_to_c_expr(inner, level)),
                Type::List(_) => format!("({}->len > 0)", self.emit_list_expr(inner)),
                _ => "false".to_string(),
            },
            ExprKind::CountOf(inner) => {
                format!("((double)({}->len))", self.emit_list_expr(inner))
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let lty = self.expr_type(lhs);
                if matches!(op, BinOp::Contains | BinOp::StartsWith | BinOp::EndsWith) {
                    let l_c = self.emit_text_to_c_expr(lhs, level);
                    let r_c = self.emit_text_to_c_expr(rhs, level);
                    let fn_name = match op {
                        BinOp::Contains => "chant_contains",
                        BinOp::StartsWith => "chant_starts_with",
                        BinOp::EndsWith => "chant_ends_with",
                        _ => unreachable!(),
                    };
                    return format!("{fn_name}({l_c}, {r_c})");
                }
                if matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Is) && lty == Type::Text {
                    let l_c = self.emit_text_to_c_expr(lhs, level);
                    let r_c = self.emit_text_to_c_expr(rhs, level);
                    let cmp = if op == BinOp::Ne { "!= 0" } else { "== 0" };
                    return format!("(strcmp({l_c}, {r_c}) {cmp})");
                }
                let l_c = self.emit_scalar_expr(lhs, level);
                let r_c = self.emit_scalar_expr(rhs, level);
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
                    BinOp::Contains | BinOp::StartsWith | BinOp::EndsWith => unreachable!(),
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
