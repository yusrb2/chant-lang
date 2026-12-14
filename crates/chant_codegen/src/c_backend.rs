use std::collections::HashSet;
use std::fmt::Write;

use chant_core::ast::{
    AssignOp, BinOp, ElemType, ExprId, ExprKind, Guard, ReadMode, StmtId, StmtKind, Type, UnaryOp,
};
use chant_core::checker::CheckedProgram;
use chant_core::lexer::InterpPart;

#[derive(Default)]
struct UsageFlags {
    uses_cli_args: bool,
    uses_text_list: bool,
    uses_text_list_remove: bool,
    uses_text_list_clear: bool,
    uses_num_list: bool,
    uses_num_list_remove: bool,
    uses_flag_list: bool,
    uses_flag_list_remove: bool,
    uses_stop: bool,
    uses_ask: bool,
    uses_to_number: bool,
    uses_run: bool,
    uses_exec: bool,
    uses_exec_list: bool,
    uses_read_text: bool,
    uses_read_lines: bool,
    uses_write: bool,
    uses_capture_text: bool,
    uses_capture_lines: bool,
    uses_env: bool,
    uses_exists: bool,
    uses_contains: bool,
    uses_starts_with: bool,
    uses_ends_with: bool,
    uses_trim: bool,
    uses_fmt_num: bool,
    uses_fmt_text_list: bool,
    uses_fmt_num_list: bool,
    uses_fmt_flag_list: bool,
}

impl UsageFlags {
    fn needs_posix(&self) -> bool {
        self.uses_run
            || self.uses_capture_text
            || self.uses_capture_lines
            || self.uses_exec
            || self.uses_exists
    }

    fn needs_list_alloc(&self) -> bool {
        self.uses_text_list || self.uses_num_list || self.uses_flag_list
    }

    fn needs_stream_lines(&self) -> bool {
        self.uses_read_lines || self.uses_capture_lines
    }

    fn needs_xmalloc(&self) -> bool {
        self.needs_list_alloc() || self.needs_stream_lines() || self.uses_exec_list
    }
}

fn analyze_usage(checked: &CheckedProgram<'_>) -> UsageFlags {
    let mut u = UsageFlags::default();

    let lookup_sym_ty = |name: &str| -> Type {
        checked
            .symbols
            .iter()
            .rfind(|s| s.name == name)
            .map(|s| s.ty)
            .unwrap_or(Type::Text)
    };

    for sym in &checked.symbols {
        match sym.ty {
            Type::List(Some(ElemType::Number)) => u.uses_num_list = true,
            Type::List(Some(ElemType::Flag)) => u.uses_flag_list = true,
            Type::List(_) => u.uses_text_list = true,
            _ => {}
        }
    }

    for expr in &checked.program.exprs {
        match &expr.kind {
            ExprKind::Args => {
                u.uses_cli_args = true;
                u.uses_text_list = true;
            }
            ExprKind::Str { parts, .. } => {
                for part in parts {
                    if let InterpPart::Var(v, _) = part {
                        match lookup_sym_ty(v) {
                            Type::Number => u.uses_fmt_num = true,
                            Type::List(Some(ElemType::Number)) => {
                                u.uses_fmt_num = true;
                                u.uses_fmt_num_list = true;
                            }
                            Type::List(Some(ElemType::Flag)) => u.uses_fmt_flag_list = true,
                            Type::List(_) => u.uses_fmt_text_list = true,
                            _ => {}
                        }
                    }
                }
            }
            ExprKind::Unary {
                op: UnaryOp::Trim, ..
            } => u.uses_trim = true,
            ExprKind::Binary { op, .. } => match op {
                BinOp::Contains => u.uses_contains = true,
                BinOp::StartsWith => u.uses_starts_with = true,
                BinOp::EndsWith => u.uses_ends_with = true,
                _ => {}
            },
            ExprKind::Exists(_) | ExprKind::NotExists(_) => u.uses_exists = true,
            _ => {}
        }
    }

    let check_guard = |g: &Option<Guard>, u: &mut UsageFlags| {
        if matches!(g, Some(Guard::Stop { .. })) {
            u.uses_stop = true;
        }
    };

    for stmt in &checked.program.stmts {
        match &stmt.kind {
            StmtKind::Ask { guard, .. } => {
                u.uses_ask = true;
                check_guard(guard, &mut u);
            }
            StmtKind::ToNumber { guard, .. } => {
                u.uses_to_number = true;
                check_guard(guard, &mut u);
            }
            StmtKind::Show { value } => {
                match checked.expr_types[value.0 as usize] {
                    Type::Number => u.uses_fmt_num = true,
                    Type::List(Some(ElemType::Number)) => {
                        u.uses_fmt_num = true;
                        u.uses_fmt_num_list = true;
                    }
                    Type::List(Some(ElemType::Flag)) => u.uses_fmt_flag_list = true,
                    Type::List(_) => u.uses_fmt_text_list = true,
                    _ => {}
                }
            }
            StmtKind::Stop { .. } => u.uses_stop = true,
            StmtKind::Remove { list, value, .. } => {
                let elem = match lookup_sym_ty(list) {
                    Type::List(Some(et)) => et,
                    _ => ElemType::from_type(checked.expr_types[value.0 as usize])
                        .unwrap_or(ElemType::Text),
                };
                match elem {
                    ElemType::Text => u.uses_text_list_remove = true,
                    ElemType::Number => u.uses_num_list_remove = true,
                    ElemType::Flag => u.uses_flag_list_remove = true,
                }
            }
            StmtKind::Each { list, .. } => {
                if *list == "args" && !checked.symbols.iter().any(|s| s.name == "args") {
                    u.uses_cli_args = true;
                    u.uses_text_list = true;
                }
            }
            StmtKind::Run { guard, .. } => {
                u.uses_run = true;
                check_guard(guard, &mut u);
            }
            StmtKind::RunExec { args, guard } => {
                u.uses_exec = true;
                if !matches!(checked.program.expr(*args).kind, ExprKind::List(_)) {
                    u.uses_exec_list = true;
                    u.uses_text_list = true;
                }
                check_guard(guard, &mut u);
            }
            StmtKind::Read { mode, guard, .. } => {
                match mode {
                    ReadMode::Text => u.uses_read_text = true,
                    ReadMode::Lines => {
                        u.uses_read_lines = true;
                        u.uses_text_list = true;
                        u.uses_text_list_clear = true;
                    }
                }
                check_guard(guard, &mut u);
            }
            StmtKind::Write { guard, .. } => {
                u.uses_write = true;
                check_guard(guard, &mut u);
            }
            StmtKind::Capture { mode, guard, .. } => {
                match mode {
                    ReadMode::Text => {
                        u.uses_capture_text = true;
                        u.uses_run = true;
                    }
                    ReadMode::Lines => {
                        u.uses_capture_lines = true;
                        u.uses_text_list = true;
                        u.uses_text_list_clear = true;
                    }
                }
                check_guard(guard, &mut u);
            }
            StmtKind::Arg { guard, .. } => {
                u.uses_cli_args = true;
                u.uses_text_list = true;
                check_guard(guard, &mut u);
            }
            StmtKind::Env { guard, .. } => {
                u.uses_env = true;
                check_guard(guard, &mut u);
            }
            _ => {}
        }
    }

    if u.needs_xmalloc() {
        u.uses_stop = true;
    }

    u
}

struct CEmitter<'a, 'src> {
    checked: &'a CheckedProgram<'src>,
    usage: UsageFlags,
    out: String,
    declared_vars: Vec<HashSet<&'src str>>,
    var_types: Vec<(&'src str, Type)>,
    tmp_counter: usize,
}

/// Emits minimal dependency-free C99 source from a validated Chant program (with dead-helper elimination).
pub fn emit_c(checked: &CheckedProgram<'_>) -> String {
    let usage = analyze_usage(checked);
    let mut emitter = CEmitter {
        checked,
        usage,
        out: String::with_capacity(2048),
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

    if emitter.usage.uses_cli_args {
        emitter.out.push_str("int main(int argc, char **argv) {\n");
        emitter.out.push_str("    chant_cli_args = chant_text_list_new();\n");
        emitter
            .out
            .push_str("    for (int _chant_a = 1; _chant_a < argc; _chant_a++) {\n");
        emitter
            .out
            .push_str("        chant_text_list_add(chant_cli_args, argv[_chant_a]);\n");
        emitter.out.push_str("    }\n");
    } else {
        emitter.out.push_str("int main(void) {\n");
    }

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
        if self.usage.needs_posix() {
            self.out.push_str("#define _POSIX_C_SOURCE 200809L\n");
        }
        if self.usage.uses_to_number || self.usage.uses_exec {
            self.out.push_str("#include <errno.h>\n");
        }
        self.out
            .push_str("#include <stdbool.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n");
        if self.usage.uses_exec {
            self.out.push_str("#include <sys/wait.h>\n");
        }
        if self.usage.uses_exec || self.usage.uses_exists {
            self.out.push_str("#include <unistd.h>\n");
        }
        self.out.push_str(
            "\n#if defined(__GNUC__) || defined(__clang__)\n#define CHANT_UNUSED __attribute__((unused))\n#else\n#define CHANT_UNUSED\n#endif\n\n",
        );

        if self.usage.uses_text_list {
            self.out.push_str(
                "typedef struct {\n    char **items;\n    size_t len;\n    size_t cap;\n} ChantTextListData;\ntypedef ChantTextListData *ChantTextList;\n\n",
            );
        }
        if self.usage.uses_num_list {
            self.out.push_str(
                "typedef struct {\n    double *items;\n    size_t len;\n    size_t cap;\n} ChantNumListData;\ntypedef ChantNumListData *ChantNumList;\n\n",
            );
        }
        if self.usage.uses_flag_list {
            self.out.push_str(
                "typedef struct {\n    bool *items;\n    size_t len;\n    size_t cap;\n} ChantFlagListData;\ntypedef ChantFlagListData *ChantFlagList;\n\n",
            );
        }

        if self.usage.uses_stop {
            self.out.push_str(
                "static void chant_stop(const char *msg) {\n    fprintf(stderr, \"Error: %s\\n\", msg);\n    exit(1);\n}\n\n",
            );
        }

        if self.usage.needs_xmalloc() {
            self.out.push_str(
                r#"static void *chant_xmalloc(size_t sz) {
    void *p = malloc(sz > 0 ? sz : 1);
    if (!p) chant_stop("Out of memory");
    return p;
}

static void *chant_xrealloc(void *ptr, size_t sz) {
    void *p = realloc(ptr, sz > 0 ? sz : 1);
    if (!p) chant_stop("Out of memory");
    return p;
}

"#,
            );
        }

        if self.usage.needs_list_alloc() {
            self.out.push_str(
                r#"typedef struct {
    void *ptr;
    int kind;
} ChantTrackedAlloc;

static ChantTrackedAlloc *chant_allocs = NULL;
static size_t chant_allocs_len = 0;
static size_t chant_allocs_cap = 0;
static int chant_atexit_registered = 0;

static void chant_cleanup_all(void) {
    for (size_t i = 0; i < chant_allocs_len; i++) {
        void *p = chant_allocs[i].ptr;
        int kind = chant_allocs[i].kind;
        if (!p) continue;
"#,
            );
            if self.usage.uses_text_list {
                self.out.push_str(
                    "        if (kind == 0) {\n            ChantTextList l = (ChantTextList)p;\n            for (size_t j = 0; j < l->len; j++) free(l->items[j]);\n            free(l->items);\n            free(l);\n        }\n",
                );
            }
            if self.usage.uses_num_list {
                self.out.push_str(
                    "        if (kind == 1) {\n            ChantNumList l = (ChantNumList)p;\n            free(l->items);\n            free(l);\n        }\n",
                );
            }
            if self.usage.uses_flag_list {
                self.out.push_str(
                    "        if (kind == 2) {\n            ChantFlagList l = (ChantFlagList)p;\n            free(l->items);\n            free(l);\n        }\n",
                );
            }
            self.out.push_str(
                r#"    }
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

"#,
            );
        }

        if self.usage.uses_cli_args {
            self.out
                .push_str("static ChantTextList chant_cli_args = NULL;\n\n");
        }

        if self.usage.uses_text_list {
            self.out.push_str(
                r#"static char *chant_strdup(const char * restrict s) {
    size_t n = strlen(s) + 1;
    char *copy = (char *)chant_xmalloc(n);
    memcpy(copy, s, n);
    return copy;
}

static ChantTextList chant_text_list_new(void) {
    ChantTextList l = (ChantTextList)chant_xmalloc(sizeof(ChantTextListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    chant_track_alloc(l, 0);
    return l;
}

static void chant_text_list_add(ChantTextList l, const char *s) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        l->items = (char **)chant_xrealloc(l->items, next * sizeof(char *));
        l->cap = next;
    }
    l->items[l->len++] = chant_strdup(s);
}

"#,
            );
            if self.usage.uses_text_list_remove {
                self.out.push_str(
                    r#"static void chant_text_list_remove(ChantTextList l, const char *s) {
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

"#,
                );
            }
            if self.usage.uses_text_list_clear {
                self.out.push_str(
                    r#"static void chant_text_list_clear(ChantTextList l) {
    for (size_t i = 0; i < l->len; i++) {
        free(l->items[i]);
    }
    l->len = 0;
}

"#,
                );
            }
        }

        if self.usage.uses_num_list {
            self.out.push_str(
                r#"static ChantNumList chant_num_list_new(void) {
    ChantNumList l = (ChantNumList)chant_xmalloc(sizeof(ChantNumListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    chant_track_alloc(l, 1);
    return l;
}

static void chant_num_list_add(ChantNumList l, double v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        l->items = (double *)chant_xrealloc(l->items, next * sizeof(double));
        l->cap = next;
    }
    l->items[l->len++] = v;
}

"#,
            );
            if self.usage.uses_num_list_remove {
                self.out.push_str(
                    r#"static void chant_num_list_remove(ChantNumList l, double v) {
    size_t write = 0;
    for (size_t i = 0; i < l->len; i++) {
        if (l->items[i] != v) {
            l->items[write++] = l->items[i];
        }
    }
    l->len = write;
}

"#,
                );
            }
        }

        if self.usage.uses_flag_list {
            self.out.push_str(
                r#"static ChantFlagList chant_flag_list_new(void) {
    ChantFlagList l = (ChantFlagList)chant_xmalloc(sizeof(ChantFlagListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    chant_track_alloc(l, 2);
    return l;
}

static void chant_flag_list_add(ChantFlagList l, bool v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        l->items = (bool *)chant_xrealloc(l->items, next * sizeof(bool));
        l->cap = next;
    }
    l->items[l->len++] = v;
}

"#,
            );
            if self.usage.uses_flag_list_remove {
                self.out.push_str(
                    r#"static void chant_flag_list_remove(ChantFlagList l, bool v) {
    size_t write = 0;
    for (size_t i = 0; i < l->len; i++) {
        if (l->items[i] != v) {
            l->items[write++] = l->items[i];
        }
    }
    l->len = write;
}

"#,
                );
            }
        }

        if self.usage.uses_ask {
            self.out.push_str(
                r#"static int chant_ask(const char * restrict prompt, char * restrict buf, size_t cap) {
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

"#,
            );
        }

        if self.usage.uses_to_number {
            self.out.push_str(
                r#"static int chant_to_number(const char * restrict s, double * restrict out) {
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

"#,
            );
        }

        if self.usage.uses_run {
            self.out.push_str(
                r#"static int chant_run(const char *cmd, char *out, size_t cap) {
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

"#,
            );
        }

        if self.usage.uses_exec {
            self.out.push_str(
                r#"static int chant_exec(char *const *argv) {
    if (!argv || !argv[0]) return 0;
    pid_t pid = fork();
    if (pid < 0) return 0;
    if (pid == 0) {
        execvp(argv[0], argv);
        _exit(127);
    }
    int status = 0;
    while (waitpid(pid, &status, 0) < 0) {
        if (errno != EINTR) return 0;
    }
    return WIFEXITED(status) && WEXITSTATUS(status) == 0;
}

"#,
            );
        }

        if self.usage.uses_exec_list {
            self.out.push_str(
                r#"static int chant_exec_list(ChantTextList l) {
    if (!l || l->len == 0) return 0;
    if (l->len <= 64) {
        char *stack_argv[65];
        for (size_t i = 0; i < l->len; i++) stack_argv[i] = l->items[i];
        stack_argv[l->len] = NULL;
        return chant_exec(stack_argv);
    }
    char **heap_argv = (char **)chant_xmalloc((l->len + 1) * sizeof(char *));
    for (size_t i = 0; i < l->len; i++) heap_argv[i] = l->items[i];
    heap_argv[l->len] = NULL;
    int ok = chant_exec(heap_argv);
    free(heap_argv);
    return ok;
}

"#,
            );
        }

        if self.usage.needs_stream_lines() {
            self.out.push_str(
                r#"static void chant_read_stream_lines(FILE *fp, ChantTextList out) {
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

"#,
            );
        }

        if self.usage.uses_read_text {
            self.out.push_str(
                r#"static int chant_read_text(const char * restrict path, char * restrict buf, size_t cap) {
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

"#,
            );
        }

        if self.usage.uses_read_lines {
            self.out.push_str(
                r#"static int chant_read_lines(const char *path, ChantTextList out) {
    if (!path || !out) return 0;
    FILE *fp = fopen(path, "rb");
    if (!fp) return 0;
    chant_text_list_clear(out);
    chant_read_stream_lines(fp, out);
    int ok = !ferror(fp);
    if (fclose(fp) != 0) ok = 0;
    return ok;
}

"#,
            );
        }

        if self.usage.uses_write {
            self.out.push_str(
                r#"static int chant_write_file(const char * restrict path, const char * restrict content, int append) {
    if (!path || !content) return 0;
    FILE *fp = fopen(path, append ? "ab" : "wb");
    if (!fp) return 0;
    size_t len = strlen(content);
    size_t wrote = len > 0 ? fwrite(content, 1, len, fp) : 0;
    int ok = (wrote == len) && !ferror(fp);
    if (fclose(fp) != 0) ok = 0;
    return ok;
}

"#,
            );
        }

        if self.usage.uses_capture_text {
            self.out.push_str(
                r#"static inline int chant_capture_text(const char * restrict cmd, char * restrict out, size_t cap) {
    return chant_run(cmd, out, cap);
}

"#,
            );
        }

        if self.usage.uses_capture_lines {
            self.out.push_str(
                r#"static int chant_capture_lines(const char *cmd, ChantTextList out) {
    if (!cmd || !out) return 0;
    FILE *fp = popen(cmd, "r");
    if (!fp) return 0;
    chant_text_list_clear(out);
    chant_read_stream_lines(fp, out);
    return pclose(fp) == 0;
}

"#,
            );
        }

        if self.usage.uses_cli_args {
            self.out.push_str(
                r#"CHANT_UNUSED static inline int chant_arg(double idx, char * restrict buf, size_t cap) {
    if (!chant_cli_args || !buf || cap == 0) return 0;
    long long i = (long long)idx;
    if (i < 1 || (double)i != idx || (size_t)i > chant_cli_args->len) {
        buf[0] = '\0';
        return 0;
    }
    snprintf(buf, cap, "%s", chant_cli_args->items[i - 1]);
    return 1;
}

"#,
            );
        }

        if self.usage.uses_env {
            self.out.push_str(
                r#"static inline int chant_env(const char * restrict name, char * restrict buf, size_t cap) {
    if (!name || !buf || cap == 0) return 0;
    const char *val = getenv(name);
    if (!val || val[0] == '\0') {
        buf[0] = '\0';
        return 0;
    }
    snprintf(buf, cap, "%s", val);
    return 1;
}

"#,
            );
        }

        if self.usage.uses_contains {
            self.out.push_str(
                r#"static inline bool chant_contains(const char * restrict hay, const char * restrict needle) {
    if (!hay || !needle) return false;
    return strstr(hay, needle) != NULL;
}

"#,
            );
        }

        if self.usage.uses_starts_with {
            self.out.push_str(
                r#"static inline bool chant_starts_with(const char * restrict s, const char * restrict prefix) {
    if (!s || !prefix) return false;
    size_t plen = strlen(prefix);
    return strncmp(s, prefix, plen) == 0;
}

"#,
            );
        }

        if self.usage.uses_ends_with {
            self.out.push_str(
                r#"static inline bool chant_ends_with(const char * restrict s, const char * restrict suffix) {
    if (!s || !suffix) return false;
    size_t slen = strlen(s);
    size_t xlen = strlen(suffix);
    if (xlen > slen) return false;
    return strcmp(s + (slen - xlen), suffix) == 0;
}

"#,
            );
        }

        if self.usage.uses_trim {
            self.out.push_str(
                r#"static inline const char *chant_trim(const char * restrict s) {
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

"#,
            );
        }

        if self.usage.uses_fmt_num {
            self.out.push_str(
                r#"static const char *chant_fmt_num(double v) {
    static char bufs[8][32];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 7;
    snprintf(b, 32, "%.15g", v);
    return b;
}

"#,
            );
        }

        if self.usage.uses_fmt_text_list {
            self.out.push_str(
                r#"static const char *chant_fmt_text_list(ChantTextList list) {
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

"#,
            );
        }

        if self.usage.uses_fmt_num_list {
            self.out.push_str(
                r#"static const char *chant_fmt_num_list(ChantNumList list) {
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

"#,
            );
        }

        if self.usage.uses_fmt_flag_list {
            self.out.push_str(
                r#"static const char *chant_fmt_flag_list(ChantFlagList list) {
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
                        let _ = writeln!(
                            self.out,
                            "CHANT_UNUSED const char *v_{item} = {list_c}->items[{idx_var}];"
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

            StmtKind::RunExec { args, guard } => {
                let ok_var = self.next_tmp("ok");
                if let ExprKind::List(items) = &self.checked.program.expr(args).kind.clone() {
                    let mut c_elems = Vec::with_capacity(items.len() + 1);
                    for &item_id in items {
                        let s_c = self.emit_text_to_c_expr(item_id, level);
                        c_elems.push(format!("(char *)({s_c})"));
                    }
                    c_elems.push("NULL".to_string());
                    let argv_var = self.next_tmp("argv");
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "char *{argv_var}[] = {{ {} }};",
                        c_elems.join(", ")
                    );
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = chant_exec({argv_var});");
                } else {
                    let list_c = self.emit_list_expr(args);
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = chant_exec_list({list_c});");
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

            StmtKind::Env {
                name,
                target,
                guard,
                ..
            } => {
                let name_c = self.emit_text_to_c_expr(name, level);
                if !self.is_declared(target) {
                    self.mark_declared(target, Type::Text);
                    self.indent(level);
                    let _ = writeln!(self.out, "CHANT_UNUSED char v_{target}[1024] = \"\";");
                }
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_env({name_c}, v_{target}, sizeof(v_{target}));"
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
        match self.checked.program.expr(expr_id).kind {
            ExprKind::Var(name) => format!("v_{name}"),
            ExprKind::Args => "chant_cli_args".to_string(),
            _ => {
                let tmp = self.next_tmp("list");
                self.emit_list_decl(expr_id, &tmp, elem, level);
                tmp
            }
        }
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
            ExprKind::Exists(inner) => {
                let p_c = self.emit_text_to_c_expr(inner, level);
                format!("(access({p_c}, F_OK) == 0)")
            }
            ExprKind::NotExists(inner) => {
                let p_c = self.emit_text_to_c_expr(inner, level);
                format!("(access({p_c}, F_OK) != 0)")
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
