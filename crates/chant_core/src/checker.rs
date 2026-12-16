use crate::ast::{
    AssignOp, BinOp, ElemType, ExprId, ExprKind, Guard, MapValType, Program, ReadMode, RepeatKind,
    StmtId, StmtKind, Type, UnaryOp,
};
use crate::diagnostics::Diagnostic;
use crate::lexer::InterpPart;
use crate::span::Span;

/// Metadata for a declared variable in a checked Chant program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol<'src> {
    pub name: &'src str,
    pub ty: Type,
    pub mutable: bool,
    pub tainted: bool,
    pub span: Span,
}

/// Validated Chant program with resolved expression types and symbol table.
#[derive(Debug, Clone)]
pub struct CheckedProgram<'src> {
    pub program: Program<'src>,
    pub symbols: Vec<Symbol<'src>>,
    pub expr_types: Vec<Type>,
}

struct ExprEval {
    ty: Option<Type>,
    tainted: bool,
}

struct TaskSig<'src> {
    name: &'src str,
    span: Span,
    params: Vec<(&'src str, Type, Span)>,
    return_ty: Option<Type>,
    returns_tainted_from_body: bool,
    shell_sink_param_mask: u64,
}

struct Checker<'src> {
    program: Program<'src>,
    symbols: Vec<Symbol<'src>>,
    scopes: Vec<Vec<usize>>,
    tasks: Vec<TaskSig<'src>>,
    expr_types: Vec<Type>,
    diags: Vec<Diagnostic>,
    loop_depth: usize,
    current_task_return: Option<(Option<Type>, Span)>,
    current_task_tainted_return: bool,
}

const MAX_NESTING_DEPTH: usize = 3;

/// Type-checks and enforces Chant architectural guardrails in a single pass.
pub fn check<'src>(program: Program<'src>) -> Result<CheckedProgram<'src>, Vec<Diagnostic>> {
    let expr_len = program.exprs.len();
    let sym_cap = (program.stmts.len() / 3).max(8);
    let mut checker = Checker {
        program,
        symbols: Vec::with_capacity(sym_cap),
        scopes: vec![Vec::with_capacity(sym_cap)],
        tasks: Vec::new(),
        expr_types: vec![Type::Text; expr_len],
        diags: Vec::new(),
        loop_depth: 0,
        current_task_return: None,
        current_task_tainted_return: false,
    };

    let root_ids = checker.program.root.clone();
    checker.register_tasks(&root_ids);

    // Collect names declared as `mut` at top level so `calc` reassignments stay ordered.
    let mut root_mut_names: Vec<&'src str> = Vec::new();
    for &id in &root_ids {
        if let StmtKind::Decl {
            mutable: true,
            name,
            ..
        } = checker.program.stmt(id).kind
        {
            root_mut_names.push(name);
        }
    }

    // Pre-check pure top-level immutable constants (whose dependencies are already resolved)
    // so `task` bodies (including imported tasks) can reference module/file constants safely.
    let mut prechecked_consts: Vec<StmtId> = Vec::new();
    let mut seen_imperative_targets: Vec<&'src str> = root_mut_names;
    for &id in &root_ids {
        match checker.program.stmt(id).kind {
            StmtKind::Decl {
                mutable: false,
                name,
                value,
                ..
            } if !seen_imperative_targets.contains(&name)
                && expr_is_precheckable(&checker, value) =>
            {
                checker.check_stmt(id, 0);
                prechecked_consts.push(id);
            }
            StmtKind::Calc {
                expr,
                target,
                ..
            } if !seen_imperative_targets.contains(&target)
                && checker.lookup(target).is_none()
                && expr_is_precheckable(&checker, expr) =>
            {
                checker.check_stmt(id, 0);
                prechecked_consts.push(id);
            }
            StmtKind::Decl { name: t, .. }
            | StmtKind::Ask { target: t, .. }
            | StmtKind::ToNumber { target: t, .. }
            | StmtKind::Calc { target: t, .. }
            | StmtKind::Read { target: t, .. }
            | StmtKind::Capture { target: t, .. }
            | StmtKind::Arg { target: t, .. }
            | StmtKind::Env { target: t, .. }
            | StmtKind::MapGet { target: t, .. }
            | StmtKind::Extract { target: t, .. } => {
                seen_imperative_targets.push(t);
            }
            StmtKind::Run {
                target: Some((t, _)),
                ..
            } => {
                seen_imperative_targets.push(t);
            }
            _ => {}
        }
    }

    for &id in &root_ids {
        if matches!(checker.program.stmt(id).kind, StmtKind::Task { .. }) {
            checker.check_stmt(id, 0);
        }
    }
    for &id in &root_ids {
        if !matches!(checker.program.stmt(id).kind, StmtKind::Task { .. })
            && !prechecked_consts.contains(&id)
        {
            checker.check_stmt(id, 0);
        }
    }

    if checker.diags.is_empty() {
        Ok(CheckedProgram {
            program: checker.program,
            symbols: checker.symbols,
            expr_types: checker.expr_types,
        })
    } else {
        Err(checker.diags)
    }
}

impl<'src> Checker<'src> {
    fn register_tasks(&mut self, root_ids: &[StmtId]) {
        for &id in root_ids {
            if let StmtKind::Task {
                name,
                name_span,
                params,
                return_ty,
                ..
            } = &self.program.stmt(id).kind
            {
                if let Some(prev) = self.tasks.iter().find(|t| t.name == *name) {
                    let prev_line = prev.span.line;
                    self.diags.push(Diagnostic::error(
                        "E008",
                        "Duplicate Task Definition",
                        format!("Task `{name}` was already defined on line {prev_line}."),
                        "Give each `task` a unique name.",
                        *name_span,
                    ));
                } else {
                    let sig_params: Vec<(&'src str, Type, Span)> =
                        params.iter().map(|p| (p.name, p.ty, p.name_span)).collect();
                    self.tasks.push(TaskSig {
                        name,
                        span: *name_span,
                        params: sig_params,
                        return_ty: *return_ty,
                        returns_tainted_from_body: false,
                        shell_sink_param_mask: 0,
                    });
                }
            }
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn lookup(&self, name: &str) -> Option<usize> {
        for scope in self.scopes.iter().rev() {
            for &sym_idx in scope.iter().rev() {
                if self.symbols[sym_idx].name == name {
                    return Some(sym_idx);
                }
            }
        }
        None
    }

    fn lookup_in_current_scope(&self, name: &str) -> Option<usize> {
        self.scopes.last().and_then(|scope| {
            scope
                .iter()
                .copied()
                .find(|&idx| self.symbols[idx].name == name)
        })
    }

    fn declare(&mut self, sym: Symbol<'src>) -> usize {
        let idx = self.symbols.len();
        self.symbols.push(sym);
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(idx);
        }
        idx
    }

    fn check_block(&mut self, stmts: &[StmtId], depth: usize) {
        for &stmt_id in stmts {
            self.check_stmt(stmt_id, depth);
        }
    }

    fn check_arrow_target(
        &mut self,
        name: &'src str,
        span: Span,
        ty: Type,
        tainted: bool,
        op_name: &str,
    ) {
        if let Some(idx) = self.lookup(name) {
            let existing = &self.symbols[idx];
            if !existing.mutable {
                self.diags.push(Diagnostic::error(
                    "E002",
                    "Immutability Violation",
                    format!(
                        "Cannot write `{op_name}` result into immutable variable `{name}`."
                    ),
                    format!(
                        "Either declare `mut {name}: ...` earlier or route the result to a new variable name."
                    ),
                    span,
                ));
                return;
            }
            if existing.ty != ty {
                let lock_empty_list = existing.ty == Type::List(None)
                    && matches!(ty, Type::List(Some(_)));
                if lock_empty_list {
                    self.symbols[idx].ty = ty;
                    self.symbols[idx].tainted = tainted;
                    return;
                }
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Strict Type Lock Violation",
                    format!(
                        "Cannot assign {ty} result from `{op_name}` to `{name}`, which is locked as {}.",
                        existing.ty
                    ),
                    format!(
                        "Route the result into a new variable name instead of reusing `{name}`."
                    ),
                    span,
                ));
                return;
            }
            self.symbols[idx].tainted = tainted;
        } else {
            self.declare(Symbol {
                name,
                ty,
                mutable: false,
                tainted,
                span,
            });
        }
    }

    fn check_depth(&mut self, next_depth: usize, span: Span, context: &str) {
        if next_depth > MAX_NESTING_DEPTH {
            self.diags.push(Diagnostic::error(
                "E005",
                "Complexity Depth Limit Exceeded",
                format!(
                    "{context} nesting depth {next_depth} exceeds the maximum allowed depth of {MAX_NESTING_DEPTH}."
                ),
                "Reduce nesting with early `if ... -> stop` guards or extract a helper function.",
                span,
            ));
        }
    }

    fn check_list_mutation_target(
        &mut self,
        list: &'src str,
        list_span: Span,
        val_eval: &ExprEval,
        val_span: Span,
        op_name: &str,
        allow_lock_empty: bool,
    ) {
        let Some(sym_idx) = self.lookup(list) else {
            self.diags.push(Diagnostic::error(
                "E007",
                "Undefined Variable",
                format!("List variable `{list}` has not been declared yet."),
                format!("Declare it first, e.g., `mut {list}: []`."),
                list_span,
            ));
            return;
        };

        let sym = &self.symbols[sym_idx];
        if !sym.mutable {
            self.diags.push(Diagnostic::error(
                "E002",
                "Immutability Violation",
                format!("Cannot `{op_name}` on `{list}` because lists are immutable by default."),
                format!("Change the declaration to `mut {list}: ...` to allow mutation."),
                list_span,
            ));
            return;
        }

        let Type::List(elem_opt) = sym.ty else {
            self.diags.push(Diagnostic::error(
                "E001",
                "Strict Type Lock Violation",
                format!("`{op_name}` requires a LIST target, but `{list}` is {}.", sym.ty),
                "Pass a mutable LIST variable to `add` / `remove`.",
                list_span,
            ));
            return;
        };

        let Some(val_ty) = val_eval.ty else {
            return;
        };
        let Some(val_elem) = ElemType::from_type(val_ty) else {
            self.diags.push(Diagnostic::error(
                "E001",
                "Strict Type Lock Violation",
                "Nested LIST elements are not supported in Chant.",
                "Use scalar values (TEXT, NUMBER, or FLAG) inside a LIST.",
                val_span,
            ));
            return;
        };

        match elem_opt {
            None if allow_lock_empty => {
                self.symbols[sym_idx].ty = Type::List(Some(val_elem));
            }
            None => {}
            Some(expected) if expected != val_elem => {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Strict Type Lock Violation",
                    format!(
                        "Cannot `{op_name}` {} into `{list}`, which is locked as {}.",
                        val_ty,
                        Type::List(Some(expected))
                    ),
                    format!(
                        "Only {} values can be used with `{list}`.",
                        expected.to_type()
                    ),
                    val_span,
                ));
                return;
            }
            Some(_) => {}
        }

        if allow_lock_empty {
            self.symbols[sym_idx].tainted |= val_eval.tainted;
        }
    }

    fn check_shell_command(&mut self, command: ExprId, op_name: &str) {
        let cmd_eval = self.check_expr(command);
        if let Some(ty) = cmd_eval.ty {
            if ty != Type::Text {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Strict Type Lock Violation",
                    format!("`{op_name}` command must be TEXT, found {ty}."),
                    format!("Pass a TEXT command string to `{op_name}`."),
                    self.program.expr(command).span,
                ));
            }
        }
        if cmd_eval.tainted {
            self.diags.push(Diagnostic::error(
                "E006",
                "Command Injection Shield Triggered",
                format!(
                    "Untrusted external input flows directly into `{op_name}` without sanitization."
                ),
                format!(
                    "Do not interpolate tainted `ask`, `read`, or `capture` variables into `{op_name}` commands; validate with explicit allow-lists or convert to NUMBER first."
                ),
                self.program.expr(command).span,
            ));
        }
    }

    fn check_guard(
        &mut self,
        guard: &Option<Guard>,
        op_name: &str,
        stmt_span: Span,
        depth: usize,
    ) {
        let Some(g) = guard else {
            self.diags.push(Diagnostic::error(
                "E004",
                "Missing Mandatory `or` Guard",
                format!("Risky operation `{op_name}` must handle failure explicitly."),
                format!(
                    "Add `or stop \"Error message\"`, `or skip`, or an `or:` fallback block to `{op_name}`."
                ),
                stmt_span,
            ));
            return;
        };

        match g {
            Guard::Stop { message, .. } => {
                let eval = self.check_expr(*message);
                if let Some(ty) = eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`or stop` message must be TEXT, found {ty}."),
                            "Provide a text message like `or stop \"Operation failed\"`.",
                            self.program.expr(*message).span,
                        ));
                    }
                }
            }
            Guard::Skip { .. } => {}
            Guard::Block { body, span } => {
                let next_depth = depth + 1;
                self.check_depth(next_depth, *span, "Block");
                self.push_scope();
                self.check_block(body, next_depth);
                self.pop_scope();
            }
        }
    }

    fn check_stmt(&mut self, stmt_id: StmtId, depth: usize) {
        let stmt = self.program.stmt(stmt_id).clone();
        match stmt.kind {
            StmtKind::Decl {
                mutable,
                name,
                name_span,
                value,
            } => {
                let eval = self.check_expr(value);
                if let Some(existing_idx) = self.lookup_in_current_scope(name) {
                    let prev_line = self.symbols[existing_idx].span.line;
                    self.diags.push(Diagnostic::error(
                        "E008",
                        "Duplicate Variable Declaration",
                        format!(
                            "Variable `{name}` was already declared in this scope on line {prev_line}."
                        ),
                        format!(
                            "If you intended to update `{name}`, declare it with `mut` and assign using `{name} = ...`."
                        ),
                        name_span,
                    ));
                    return;
                }
                if let Some(ty) = eval.ty {
                    self.declare(Symbol {
                        name,
                        ty,
                        mutable,
                        tainted: eval.tainted,
                        span: name_span,
                    });
                }
            }

            StmtKind::Assign {
                name,
                name_span,
                op,
                value,
            } => {
                let eval = value.map(|v| self.check_expr(v));
                let Some(sym_idx) = self.lookup(name) else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("Variable `{name}` has not been declared yet."),
                        format!("Declare it first, e.g., `mut {name}: ...`."),
                        name_span,
                    ));
                    return;
                };

                let (sym_ty, sym_mut) = (self.symbols[sym_idx].ty, self.symbols[sym_idx].mutable);
                if !sym_mut {
                    let op_str = match op {
                        AssignOp::Set => "=",
                        AssignOp::AddAssign => "+=",
                        AssignOp::Inc => "++",
                    };
                    self.diags.push(Diagnostic::error(
                        "E002",
                        "Immutability Violation",
                        format!(
                            "Cannot mutate `{name}` with `{op_str}` because variables are immutable by default."
                        ),
                        format!("Change the declaration to `mut {name}: ...` to allow mutation."),
                        stmt.span,
                    ));
                    return;
                }

                match op {
                    AssignOp::Inc => {
                        if sym_ty != Type::Number {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("Cannot apply `++` to `{name}` of type {sym_ty}; expected NUMBER."),
                                "Only NUMBER variables can be incremented with `++`.",
                                stmt.span,
                            ));
                        }
                    }
                    AssignOp::AddAssign => {
                        if sym_ty != Type::Number {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("Cannot apply `+=` to `{name}` of type {sym_ty}; expected NUMBER."),
                                "Only NUMBER variables support `+=`. For text, create a new interpolated string.",
                                stmt.span,
                            ));
                        } else if let Some(ExprEval { ty: Some(rhs_ty), tainted }) = eval {
                            if rhs_ty != Type::Number {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!("Cannot add {rhs_ty} to NUMBER variable `{name}`."),
                                    "Right-hand side of `+=` must evaluate to NUMBER.",
                                    value.map(|v| self.program.expr(v).span).unwrap_or(stmt.span),
                                ));
                            } else {
                                self.symbols[sym_idx].tainted |= tainted;
                            }
                        }
                    }
                    AssignOp::Set => {
                        if let Some(ExprEval { ty: Some(rhs_ty), tainted }) = eval {
                            if rhs_ty != sym_ty {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!(
                                        "Cannot assign {rhs_ty} value to `{name}`, which is locked as {sym_ty}."
                                    ),
                                    format!(
                                        "Assign a {sym_ty} value to `{name}` or declare a new variable."
                                    ),
                                    value.map(|v| self.program.expr(v).span).unwrap_or(stmt.span),
                                ));
                            } else {
                                self.symbols[sym_idx].tainted = tainted;
                            }
                        }
                    }
                }
            }

            StmtKind::Ask {
                prompt,
                target,
                target_span,
                guard,
            } => {
                let eval = self.check_expr(prompt);
                if let Some(ty) = eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`ask` prompt must be TEXT, found {ty}."),
                            "Pass a quoted string prompt, e.g., `ask \"Enter name:\" -> [name] or stop \"Required\"`.",
                            self.program.expr(prompt).span,
                        ));
                    }
                }
                self.check_guard(&guard, "ask", stmt.span, depth);
                // Input from `ask` is TEXT and tainted until sanitized/converted.
                self.check_arrow_target(target, target_span, Type::Text, true, "ask");
            }

            StmtKind::ToNumber {
                source,
                source_span,
                target,
                target_span,
                guard,
            } => {
                if let Some(src_idx) = self.lookup(source) {
                    let src_ty = self.symbols[src_idx].ty;
                    if src_ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`to number` expects a TEXT variable, but `{source}` is {src_ty}."),
                            "Pass a TEXT variable into `to number [...]`.",
                            source_span,
                        ));
                    }
                } else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("Source variable `[{source}]` is not declared."),
                        format!("Declare `{source}` or read it with `ask` before converting."),
                        source_span,
                    ));
                }
                self.check_guard(&guard, "to number", stmt.span, depth);
                // Numeric parsing sanitizes taint.
                self.check_arrow_target(target, target_span, Type::Number, false, "to number");
            }

            StmtKind::Show { value } => {
                self.check_expr(value);
            }

            StmtKind::Calc {
                expr,
                target,
                target_span,
                allow_any_type,
            } => {
                let eval = self.check_expr(expr);
                let bound_ty = if allow_any_type {
                    eval.ty.unwrap_or(Type::Number)
                } else {
                    if let Some(ty) = eval.ty {
                        if ty != Type::Number {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("`calc` expression must evaluate to NUMBER, found {ty}."),
                                "Use arithmetic on NUMBER values in `calc`.",
                                self.program.expr(expr).span,
                            ));
                        }
                    }
                    Type::Number
                };
                self.check_arrow_target(target, target_span, bound_ty, eval.tainted, "calc");
            }

            StmtKind::If {
                cond,
                then_body,
                else_body,
                inline,
            } => {
                let cond_eval = self.check_expr(cond);
                if let Some(ty) = cond_eval.ty {
                    if ty != Type::Flag {
                        self.diags.push(Diagnostic::error(
                            "E003",
                            "Boolean Condition Required",
                            format!("`if` condition must evaluate to FLAG, found {ty}."),
                            "Write an explicit comparison such as `[count] > 0`, `[name] is empty`, or `[flag] is true`.",
                            self.program.expr(cond).span,
                        ));
                    }
                }

                if inline {
                    self.check_block(&then_body, depth);
                } else {
                    let next_depth = depth + 1;
                    self.check_depth(next_depth, stmt.span, "Indentation");
                    self.push_scope();
                    self.check_block(&then_body, next_depth);
                    self.pop_scope();

                    if let Some(else_stmts) = else_body {
                        self.push_scope();
                        self.check_block(&else_stmts, next_depth);
                        self.pop_scope();
                    }
                }
            }

            StmtKind::Stop { message } => {
                let eval = self.check_expr(message);
                if let Some(ty) = eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`stop` message must be TEXT, found {ty}."),
                            "Provide a text string after `stop`, e.g., `stop \"Invalid input\"`.",
                            self.program.expr(message).span,
                        ));
                    }
                }
            }

            StmtKind::Exit { code } => {
                let eval = self.check_expr(code);
                if let Some(ty) = eval.ty {
                    if ty != Type::Number {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`exit` status code must be NUMBER, found {ty}."),
                            "Provide a numeric exit code, e.g. `exit 0` or `exit 1`.",
                            self.program.expr(code).span,
                        ));
                    }
                }
            }

            StmtKind::Sleep { duration, .. } => {
                let eval = self.check_expr(duration);
                if let Some(ty) = eval.ty {
                    if ty != Type::Number {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`sleep` duration must be NUMBER, found {ty}."),
                            "Provide a numeric duration, e.g. `sleep 500 ms` or `sleep 2 s`.",
                            self.program.expr(duration).span,
                        ));
                    }
                }
            }

            StmtKind::Break => {
                if self.loop_depth == 0 {
                    self.diags.push(Diagnostic::error(
                        "E009",
                        "Loop Control Outside `each` Loop",
                        "Bare `stop` can only break out of an `each` loop.",
                        "To exit the program, provide a message like `stop \"Reason\"`, or move `stop` inside an `each ... in ...:` loop.",
                        stmt.span,
                    ));
                }
            }

            StmtKind::Skip => {
                if self.loop_depth == 0 {
                    self.diags.push(Diagnostic::error(
                        "E009",
                        "Loop Control Outside `each` Loop",
                        "`skip` can only skip iterations inside an `each` loop.",
                        "Move `skip` inside an `each ... in ...:` loop, or use `or skip` on a risky operation.",
                        stmt.span,
                    ));
                }
            }

            StmtKind::Add {
                value,
                list,
                list_span,
            } => {
                let eval = self.check_expr(value);
                let val_span = self.program.expr(value).span;
                self.check_list_mutation_target(list, list_span, &eval, val_span, "add", true);
            }

            StmtKind::Remove {
                value,
                list,
                list_span,
            } => {
                let eval = self.check_expr(value);
                let val_span = self.program.expr(value).span;
                self.check_list_mutation_target(list, list_span, &eval, val_span, "remove", false);
            }

            StmtKind::Each {
                item,
                item_span,
                list,
                list_span,
                body,
            } => {
                let (elem_ty, list_tainted) = if let Some(list_idx) = self.lookup(list) {
                    let (list_ty, tainted) =
                        (self.symbols[list_idx].ty, self.symbols[list_idx].tainted);
                    match list_ty {
                        Type::List(Some(et)) => (et, tainted),
                        Type::MapText | Type::MapNumber => (ElemType::Text, tainted),
                        Type::List(None) => {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!(
                                    "Cannot iterate over `{list}` because its element type is still unknown (`[]`)."
                                ),
                                format!("Initialize `{list}` with typed items or `add` an element before `each`."),
                                list_span,
                            ));
                            return;
                        }
                        other => {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("`each` requires a LIST or MAP to iterate over, but `{list}` is {other}."),
                                "Pass a LIST or MAP variable after `in`.",
                                list_span,
                            ));
                            return;
                        }
                    }
                } else if list == "args" {
                    (ElemType::Text, true)
                } else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("List variable `{list}` has not been declared yet."),
                        format!("Declare `{list}` before iterating over it."),
                        list_span,
                    ));
                    return;
                };

                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "Loop");

                self.push_scope();
                self.declare(Symbol {
                    name: item,
                    ty: elem_ty.to_type(),
                    mutable: false,
                    tainted: list_tainted,
                    span: item_span,
                });
                self.loop_depth += 1;
                self.check_block(&body, next_depth);
                self.loop_depth -= 1;
                self.pop_scope();
            }

            StmtKind::Repeat { kind, body } => {
                match kind {
                    RepeatKind::Forever => {
                        if !block_has_daemon_pacing_or_exit(&self.program, &body) {
                            self.diags.push(Diagnostic::error(
                                "E026",
                                "Unthrottled `repeat forever` Loop",
                                "`repeat forever:` must include `sleep`, `stop`, `exit`, or `return` to prevent an unthrottled 100% CPU busy-spin.",
                                "Add a pacing delay like `sleep 1 s` or a conditional exit (`stop` / `exit 0`) inside the loop.",
                                stmt.span,
                            ));
                        }
                    }
                    RepeatKind::Times(count) => {
                        let eval = self.check_expr(count);
                        if let Some(ty) = eval.ty {
                            if ty != Type::Number {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!("`repeat ... times` count must be NUMBER, found {ty}."),
                                    "Provide a numeric iteration count, e.g. `repeat 5 times:`.",
                                    self.program.expr(count).span,
                                ));
                            }
                        }
                    }
                }

                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "Loop");

                self.push_scope();
                self.loop_depth += 1;
                self.check_block(&body, next_depth);
                self.loop_depth -= 1;
                self.pop_scope();
            }

            StmtKind::Run {
                command,
                target,
                guard,
            } => {
                self.check_shell_command(command, "run");
                self.check_guard(&guard, "run", stmt.span, depth);
                if let Some((name, span)) = target {
                    self.check_arrow_target(name, span, Type::Text, false, "run");
                }
            }

            StmtKind::Read {
                mode,
                path,
                target,
                target_span,
                guard,
            } => {
                let path_eval = self.check_expr(path);
                if let Some(ty) = path_eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`read` path must be TEXT, found {ty}."),
                            "Pass a TEXT file path to `read`.",
                            self.program.expr(path).span,
                        ));
                    }
                }
                self.check_guard(&guard, "read", stmt.span, depth);
                let target_ty = match mode {
                    ReadMode::Text => Type::Text,
                    ReadMode::Lines => Type::List(Some(ElemType::Text)),
                };
                // External file contents are tainted until validated.
                self.check_arrow_target(target, target_span, target_ty, true, "read");
            }

            StmtKind::Write {
                content,
                path,
                append,
                guard,
            } => {
                let op_name = if append { "append" } else { "write" };
                let content_eval = self.check_expr(content);
                if let Some(ty) = content_eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`{op_name}` content must be TEXT, found {ty}."),
                            format!("Provide a TEXT value to `{op_name}`."),
                            self.program.expr(content).span,
                        ));
                    }
                }
                let path_eval = self.check_expr(path);
                if let Some(ty) = path_eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`{op_name}` path must be TEXT, found {ty}."),
                            format!("Provide a TEXT file path to `{op_name}`."),
                            self.program.expr(path).span,
                        ));
                    }
                }
                self.check_guard(&guard, op_name, stmt.span, depth);
            }

            StmtKind::Capture {
                mode,
                command,
                target,
                target_span,
                guard,
            } => {
                self.check_shell_command(command, "capture");
                self.check_guard(&guard, "capture", stmt.span, depth);
                let target_ty = match mode {
                    ReadMode::Text => Type::Text,
                    ReadMode::Lines => Type::List(Some(ElemType::Text)),
                };
                // Captured command output is external untrusted data.
                self.check_arrow_target(target, target_span, target_ty, true, "capture");
            }

            StmtKind::Arg {
                index,
                target,
                target_span,
                guard,
            } => {
                let idx_eval = self.check_expr(index);
                if let Some(ty) = idx_eval.ty {
                    if ty != Type::Number {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`arg` index must be NUMBER, found {ty}."),
                            "Pass a 1-based numeric index, e.g. `arg 1 into [input] or stop \"Missing\"`.",
                            self.program.expr(index).span,
                        ));
                    }
                }
                self.check_guard(&guard, "arg", stmt.span, depth);
                // CLI arguments are external untrusted input.
                self.check_arrow_target(target, target_span, Type::Text, true, "arg");
            }

            StmtKind::Task {
                name,
                name_span,
                params,
                return_ty,
                return_span,
                body,
            } => {
                if depth > 0 {
                    self.diags.push(Diagnostic::error(
                        "E010",
                        "Task Must Be Top-Level",
                        "`task` definitions cannot be nested inside `if`, `each`, or `or:` blocks.",
                        "Move this `task` definition to the top level of the file.",
                        name_span,
                    ));
                    return;
                }
                let global_consts: Vec<usize> = self
                    .scopes
                    .first()
                    .map(|s| {
                        s.iter()
                            .copied()
                            .filter(|&idx| !self.symbols[idx].mutable)
                            .collect()
                    })
                    .unwrap_or_default();
                let saved_scopes =
                    std::mem::replace(&mut self.scopes, vec![global_consts.clone(), Vec::new()]);
                let saved_loop_depth = self.loop_depth;
                let saved_task_ret = self.current_task_return.take();
                let saved_task_taint = self.current_task_tainted_return;
                let diags_before_task = self.diags.len();
                self.loop_depth = 0;
                self.current_task_return = Some((return_ty, return_span.unwrap_or(name_span)));
                self.current_task_tainted_return = false;

                for p in &params {
                    if self.lookup_in_current_scope(p.name).is_some() {
                        self.diags.push(Diagnostic::error(
                            "E008",
                            "Duplicate Task Parameter",
                            format!("Parameter `{}` is declared multiple times in task `{name}`.", p.name),
                            "Give each task parameter a unique name.",
                            p.name_span,
                        ));
                    } else {
                        self.declare(Symbol {
                            name: p.name,
                            ty: p.ty,
                            mutable: false,
                            tainted: false,
                            span: p.name_span,
                        });
                    }
                }

                self.check_block(&body, 1);

                if return_ty.is_some() && !block_definitely_returns(&self.program, &body) {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Missing Return Statement",
                        format!("Task `{name}` declares a return type but does not return a value on all code paths."),
                        format!("Ensure every path in task `{name}` ends with `return <expr>`."),
                        return_span.unwrap_or(name_span),
                    ));
                }

                let task_had_errors = self.diags.len() > diags_before_task;
                let mut sink_mask = 0u64;
                if !task_had_errors && !params.is_empty() {
                    let sym_snap = self.symbols.len();
                    let diag_snap = self.diags.len();
                    for (idx, _) in params.iter().enumerate().take(64) {
                        self.scopes = vec![global_consts.clone(), Vec::new()];
                        self.loop_depth = 0;
                        for (j, p) in params.iter().enumerate() {
                            self.declare(Symbol {
                                name: p.name,
                                ty: p.ty,
                                mutable: false,
                                tainted: j == idx,
                                span: p.name_span,
                            });
                        }
                        self.check_block(&body, 1);
                        if self.diags[diag_snap..].iter().any(|d| d.code == "E006") {
                            sink_mask |= 1u64 << idx;
                        }
                        self.diags.truncate(diag_snap);
                        self.symbols.truncate(sym_snap);
                    }
                }

                if let Some(sig) = self.tasks.iter_mut().find(|t| t.name == name) {
                    sig.returns_tainted_from_body = self.current_task_tainted_return;
                    sig.shell_sink_param_mask = sink_mask;
                }

                self.current_task_tainted_return = saved_task_taint;
                self.current_task_return = saved_task_ret;
                self.loop_depth = saved_loop_depth;
                self.scopes = saved_scopes;
            }

            StmtKind::Do { name, name_span } => {
                let sig = self.tasks.iter().find(|t| t.name == name);
                match sig {
                    None => {
                        self.diags.push(Diagnostic::error(
                            "E007",
                            "Undefined Task",
                            format!("Task `{name}` has not been defined."),
                            format!("Define `task {name}:` at the top level before calling `do {name}`."),
                            name_span,
                        ));
                    }
                    Some(t) if !t.params.is_empty() => {
                        let expected = t.params.len();
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Task Expects Arguments",
                            format!("Task `{name}` requires {expected} argument(s), so it cannot be invoked with `do {name}`."),
                            format!("Use `call {name}(...)` with {expected} argument(s)."),
                            name_span,
                        ));
                    }
                    Some(t) if t.return_ty.is_some() => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Returning Task Must Capture Result",
                            format!("Task `{name}` returns a value and cannot be invoked with `do {name}`."),
                            format!("Assign the return value, e.g. `calc res = {name}()`."),
                            name_span,
                        ));
                    }
                    Some(_) => {}
                }
            }

            StmtKind::Call {
                name,
                name_span,
                args,
            } => {
                let _ = self.check_task_call(name, name_span, &args, false);
            }

            StmtKind::Return { value } => {
                let Some((expected_opt, task_span)) = self.current_task_return else {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "`return` Outside Task",
                        "`return` can only appear inside a `task` body.",
                        "Move this `return` inside a `task` or use `stop` to terminate the script.",
                        stmt.span,
                    ));
                    if let Some(v) = value {
                        self.check_expr(v);
                    }
                    return;
                };
                let _ = task_span;
                match (expected_opt, value) {
                    (None, None) => {}
                    (None, Some(v)) => {
                        let _ = self.check_expr(v);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Void Task Cannot Return a Value",
                            "This `task` has no `-> TYPE` return declaration, so `return` must not take a value.",
                            "Either remove the value after `return`, or add `-> TYPE` to the `task` signature.",
                            stmt.span,
                        ));
                    }
                    (Some(exp_ty), None) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Expected Return Value",
                            format!("This `task` declares return type {exp_ty}, so `return` must provide a value."),
                            format!("Write `return <{exp_ty} expr>`."),
                            stmt.span,
                        ));
                    }
                    (Some(exp_ty), Some(v)) => {
                        let eval = self.check_expr(v);
                        self.current_task_tainted_return |= eval.tainted;
                        if let Some(got_ty) = eval.ty {
                            if got_ty != exp_ty {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Return Type Mismatch",
                                    format!("Task expects return type {exp_ty}, but `return` evaluated to {got_ty}."),
                                    format!("Return a {exp_ty} expression or update the task's `-> {got_ty}` annotation."),
                                    self.program.expr(v).span,
                                ));
                            }
                        }
                    }
                }
            }

            StmtKind::Import { path_span, .. } => {
                self.diags.push(Diagnostic::error(
                    "E011",
                    "Unresolved `import` Statement",
                    "`import` statements require file-based compilation (`chant check`/`build`/`run`).",
                    "Compile from a `.chs` file on disk instead of an isolated snippet.",
                    path_span,
                ));
            }

            StmtKind::RunExec { args, guard } => {
                let args_eval = self.check_expr(args);
                let args_span = self.program.expr(args).span;
                if let ExprKind::List(items) = &self.program.expr(args).kind {
                    if items.is_empty() {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Empty `run exec` Argument List",
                            "`run exec` requires at least one command element in its LIST<TEXT>.",
                            "Provide a program and optional arguments, e.g. `run exec [\"ls\", \"-la\"] or stop \"Failed\"`.",
                            args_span,
                        ));
                    }
                }
                if let Some(ty) = args_eval.ty {
                    if ty != Type::List(Some(ElemType::Text)) {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`run exec` requires LIST<TEXT>, found {ty}."),
                            "Pass a LIST<TEXT> such as `[\"echo\", [user_input]]` to `run exec`.",
                            args_span,
                        ));
                    }
                }
                // Tainted LIST<TEXT> values are explicitly permitted here because execvp bypasses the shell.
                self.check_guard(&guard, "run exec", stmt.span, depth);
            }

            StmtKind::Env {
                name,
                target,
                target_span,
                guard,
            } => {
                let name_eval = self.check_expr(name);
                if let Some(ty) = name_eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`env` variable name must be TEXT, found {ty}."),
                            "Pass a TEXT variable name, e.g. `env \"HOME\" into [home] or stop \"Unset\"`.",
                            self.program.expr(name).span,
                        ));
                    }
                }
                self.check_guard(&guard, "env", stmt.span, depth);
                // Environment variables are external untrusted input.
                self.check_arrow_target(target, target_span, Type::Text, true, "env");
            }

            StmtKind::MapSet {
                map,
                map_span,
                key,
                value,
            } => {
                let key_eval = self.check_expr(key);
                if let Some(kt) = key_eval.ty {
                    if kt != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Map keys must be TEXT, found {kt}."),
                            "Pass a TEXT key inside `set map[key] = value`.",
                            self.program.expr(key).span,
                        ));
                    }
                }
                let val_eval = self.check_expr(value);
                let Some(sym_idx) = self.lookup(map) else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("Map variable `{map}` has not been declared yet."),
                        format!("Declare it first, e.g. `mut {map}: map of NUMBER`."),
                        map_span,
                    ));
                    return;
                };
                if !self.symbols[sym_idx].mutable {
                    self.diags.push(Diagnostic::error(
                        "E002",
                        "Immutability Violation",
                        format!("Cannot modify `{map}` via `set` because maps are immutable by default."),
                        format!("Change the declaration to `mut {map}: map of ...`."),
                        map_span,
                    ));
                    return;
                }
                let expected_val_ty = match self.symbols[sym_idx].ty {
                    Type::MapText => Type::Text,
                    Type::MapNumber => Type::Number,
                    other => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`set` requires a MAP variable, but `{map}` is {other}."),
                            "Pass a MAP<TEXT, TEXT> or MAP<TEXT, NUMBER> variable to `set`.",
                            map_span,
                        ));
                        return;
                    }
                };
                if let Some(vt) = val_eval.ty {
                    if vt != expected_val_ty {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!(
                                "Cannot insert {vt} into `{map}`, which expects {expected_val_ty} values."
                            ),
                            format!("Insert a {expected_val_ty} value into `{map}`."),
                            self.program.expr(value).span,
                        ));
                    }
                }
                self.symbols[sym_idx].tainted |= key_eval.tainted || val_eval.tainted;
            }

            StmtKind::MapRemove {
                map,
                map_span,
                key,
            } => {
                let key_eval = self.check_expr(key);
                if let Some(kt) = key_eval.ty {
                    if kt != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Map keys must be TEXT, found {kt}."),
                            "Pass a TEXT key inside `remove map[key]`.",
                            self.program.expr(key).span,
                        ));
                    }
                }
                let Some(sym_idx) = self.lookup(map) else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("Map variable `{map}` has not been declared yet."),
                        format!("Declare it first, e.g. `mut {map}: map of NUMBER`."),
                        map_span,
                    ));
                    return;
                };
                if !self.symbols[sym_idx].mutable {
                    self.diags.push(Diagnostic::error(
                        "E002",
                        "Immutability Violation",
                        format!("Cannot remove from `{map}` because maps are immutable by default."),
                        format!("Change the declaration to `mut {map}: map of ...`."),
                        map_span,
                    ));
                    return;
                }
                if !matches!(self.symbols[sym_idx].ty, Type::MapText | Type::MapNumber) {
                    let other = self.symbols[sym_idx].ty;
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Strict Type Lock Violation",
                        format!("`remove map[key]` requires a MAP variable, but `{map}` is {other}."),
                        "Use `remove <item> from [list]` for LISTs, or pass a MAP to `remove map[key]`.",
                        map_span,
                    ));
                }
            }

            StmtKind::MapGet {
                map,
                map_span,
                key,
                target,
                target_span,
                default_val,
                guard,
            } => {
                let key_eval = self.check_expr(key);
                if let Some(kt) = key_eval.ty {
                    if kt != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Map lookup keys must be TEXT, found {kt}."),
                            "Pass a TEXT key inside `get map[key]`.",
                            self.program.expr(key).span,
                        ));
                    }
                }
                let Some(sym_idx) = self.lookup(map) else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("Map variable `{map}` has not been declared yet."),
                        format!("Declare `{map}` before reading from it."),
                        map_span,
                    ));
                    return;
                };
                let (val_ty, map_tainted) = match self.symbols[sym_idx].ty {
                    Type::MapText => (Type::Text, self.symbols[sym_idx].tainted),
                    Type::MapNumber => (Type::Number, self.symbols[sym_idx].tainted),
                    other => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`get` requires a MAP variable, but `{map}` is {other}."),
                            "Pass a MAP<TEXT, TEXT> or MAP<TEXT, NUMBER> variable to `get`.",
                            map_span,
                        ));
                        return;
                    }
                };
                if let Some(def_id) = default_val {
                    let def_eval = self.check_expr(def_id);
                    if let Some(dt) = def_eval.ty {
                        if dt != val_ty {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!(
                                    "Fallback value for `get {map}[...]` must be {val_ty}, found {dt}."
                                ),
                                format!("Provide a {val_ty} fallback after `or`."),
                                self.program.expr(def_id).span,
                            ));
                        }
                    }
                    self.check_arrow_target(
                        target,
                        target_span,
                        val_ty,
                        map_tainted || def_eval.tainted,
                        "get",
                    );
                } else {
                    self.check_guard(&guard, "get", stmt.span, depth);
                    self.check_arrow_target(target, target_span, val_ty, map_tainted, "get");
                }
            }

            StmtKind::Extract {
                template_span,
                source,
                target,
                target_span,
                guard,
                ..
            } => {
                let src_eval = self.check_expr(source);
                if let Some(ty) = src_eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`extract` source must be TEXT, found {ty}."),
                            "Pass a TEXT expression after `from`, e.g. `extract \"IP={ip}\" from [line] into [fields] or skip`.",
                            self.program.expr(source).span,
                        ));
                    }
                }
                self.check_guard(&guard, "extract", template_span, depth);
                self.check_arrow_target(target, target_span, Type::MapText, src_eval.tainted, "extract");
            }
        }
    }

    fn check_expr(&mut self, expr_id: ExprId) -> ExprEval {
        let expr = self.program.expr(expr_id).clone();
        let eval = match expr.kind {
            ExprKind::Str { parts, .. } => {
                let mut tainted = false;
                for part in parts {
                    if let InterpPart::Var(name, var_span) = part {
                        if let Some(sym_idx) = self.lookup(name) {
                            tainted |= self.symbols[sym_idx].tainted;
                        } else {
                            self.diags.push(Diagnostic::error(
                                "E007",
                                "Undefined Variable in String Interpolation",
                                format!("Variable `[{name}]` is not declared."),
                                format!("Declare `{name}` before interpolating `[{name}]`."),
                                var_span,
                            ));
                        }
                    }
                }
                ExprEval {
                    ty: Some(Type::Text),
                    tainted,
                }
            }
            ExprKind::Num { .. } => ExprEval {
                ty: Some(Type::Number),
                tainted: false,
            },
            ExprKind::Bool(_) => ExprEval {
                ty: Some(Type::Flag),
                tainted: false,
            },
            ExprKind::MapInit(mvt) => ExprEval {
                ty: Some(match mvt {
                    MapValType::Text => Type::MapText,
                    MapValType::Number => Type::MapNumber,
                }),
                tainted: false,
            },
            ExprKind::Args => ExprEval {
                ty: Some(Type::List(Some(ElemType::Text))),
                tainted: true,
            },
            ExprKind::Now => ExprEval {
                ty: Some(Type::Text),
                tainted: false,
            },
            ExprKind::Timestamp => ExprEval {
                ty: Some(Type::Number),
                tainted: false,
            },
            ExprKind::Os | ExprKind::Arch => ExprEval {
                ty: Some(Type::Text),
                tainted: false,
            },
            ExprKind::Split { text, sep } => {
                let t_eval = self.check_expr(text);
                let s_eval = self.check_expr(sep);
                let ok_t = match t_eval.ty {
                    Some(Type::Text) => true,
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`split` requires a TEXT input, found {other}."),
                            "Pass a TEXT value to `split ... by ...`.",
                            self.program.expr(text).span,
                        ));
                        false
                    }
                    None => false,
                };
                let ok_s = match s_eval.ty {
                    Some(Type::Text) => true,
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`split` delimiter must be TEXT, found {other}."),
                            "Pass a TEXT delimiter after `by`.",
                            self.program.expr(sep).span,
                        ));
                        false
                    }
                    None => false,
                };
                if ok_t && ok_s {
                    ExprEval {
                        ty: Some(Type::List(Some(ElemType::Text))),
                        tainted: t_eval.tainted || s_eval.tainted,
                    }
                } else {
                    ExprEval {
                        ty: None,
                        tainted: false,
                    }
                }
            }
            ExprKind::Join { list, sep } => {
                let l_eval = self.check_expr(list);
                let s_eval = self.check_expr(sep);
                let ok_l = match l_eval.ty {
                    Some(Type::List(Some(ElemType::Text)) | Type::List(None)) => true,
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`join` requires a LIST of TEXT, found {other}."),
                            "Pass a LIST of TEXT to `join ... with ...`.",
                            self.program.expr(list).span,
                        ));
                        false
                    }
                    None => false,
                };
                let ok_s = match s_eval.ty {
                    Some(Type::Text) => true,
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`join` separator must be TEXT, found {other}."),
                            "Pass a TEXT separator after `with`.",
                            self.program.expr(sep).span,
                        ));
                        false
                    }
                    None => false,
                };
                if ok_l && ok_s {
                    ExprEval {
                        ty: Some(Type::Text),
                        tainted: l_eval.tainted || s_eval.tainted,
                    }
                } else {
                    ExprEval {
                        ty: None,
                        tainted: false,
                    }
                }
            }
            ExprKind::Replace { old, new, text } => {
                let o_eval = self.check_expr(old);
                let n_eval = self.check_expr(new);
                let t_eval = self.check_expr(text);
                let mut ok = true;
                for (val_eval, id, role) in [
                    (&o_eval, old, "search pattern"),
                    (&n_eval, new, "replacement"),
                    (&t_eval, text, "target"),
                ] {
                    match val_eval.ty {
                        Some(Type::Text) => {}
                        Some(other) => {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("`replace` {role} must be TEXT, found {other}."),
                                "Pass TEXT operands to `replace ... with ... in ...`.",
                                self.program.expr(id).span,
                            ));
                            ok = false;
                        }
                        None => ok = false,
                    }
                }
                if ok {
                    ExprEval {
                        ty: Some(Type::Text),
                        tainted: o_eval.tainted || n_eval.tainted || t_eval.tainted,
                    }
                } else {
                    ExprEval {
                        ty: None,
                        tainted: false,
                    }
                }
            }
            ExprKind::FilesIn(dir_id) => {
                let d_eval = self.check_expr(dir_id);
                match d_eval.ty {
                    Some(Type::Text) => ExprEval {
                        ty: Some(Type::List(Some(ElemType::Text))),
                        tainted: true,
                    },
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`files in` requires a TEXT directory path, found {other}."),
                            "Pass a TEXT directory path to `files in`.",
                            self.program.expr(dir_id).span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                    None => ExprEval {
                        ty: None,
                        tainted: false,
                    },
                }
            }
            ExprKind::ListAt {
                list,
                index,
                default,
            } => {
                let l_eval = self.check_expr(list);
                let i_eval = self.check_expr(index);
                let ok_i = match i_eval.ty {
                    Some(Type::Number) => true,
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`at` index must be NUMBER, found {other}."),
                            "Pass a numeric index, e.g. `at 0 in [items]`.",
                            self.program.expr(index).span,
                        ));
                        false
                    }
                    None => false,
                };
                let elem_ty = match l_eval.ty {
                    Some(Type::List(Some(et))) => Some(et),
                    Some(Type::List(None)) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            "Cannot index into an empty untyped list `[]`.",
                            "Populate the list with typed items before indexing with `at`.",
                            self.program.expr(list).span,
                        ));
                        None
                    }
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`at ... in ...` requires a LIST, found {other}."),
                            "Pass a LIST variable after `in`.",
                            self.program.expr(list).span,
                        ));
                        None
                    }
                    None => None,
                };
                let mut def_tainted = false;
                let mut ok_d = true;
                if let Some(def_id) = default {
                    let d_eval = self.check_expr(def_id);
                    def_tainted = d_eval.tainted;
                    if let (Some(et), Some(dt)) = (elem_ty, d_eval.ty) {
                        let expected = et.to_type();
                        if dt != expected {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!(
                                    "`at ... or <default>` fallback must be {expected}, found {dt}."
                                ),
                                format!("Provide a {expected} fallback value after `or`."),
                                self.program.expr(def_id).span,
                            ));
                            ok_d = false;
                        }
                    }
                }
                if ok_i && ok_d {
                    if let Some(et) = elem_ty {
                        ExprEval {
                            ty: Some(et.to_type()),
                            tainted: l_eval.tainted || i_eval.tainted || def_tainted,
                        }
                    } else {
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                } else {
                    ExprEval {
                        ty: None,
                        tainted: false,
                    }
                }
            }
            ExprKind::List(items) => {
                let mut elem_ty: Option<ElemType> = None;
                let mut tainted = false;
                for item_id in items {
                    let item_eval = self.check_expr(item_id);
                    tainted |= item_eval.tainted;
                    if let Some(ty) = item_eval.ty {
                        let Some(et) = ElemType::from_type(ty) else {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                "Nested LIST literals are not supported in Chant.",
                                "Keep list elements as TEXT, NUMBER, or FLAG values.",
                                self.program.expr(item_id).span,
                            ));
                            continue;
                        };
                        match elem_ty {
                            None => elem_ty = Some(et),
                            Some(expected) if expected != et => {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!(
                                        "List elements must share the same type; expected {}, found {ty}.",
                                        expected.to_type()
                                    ),
                                    "Keep all elements in a LIST the same type.",
                                    self.program.expr(item_id).span,
                                ));
                            }
                            _ => {}
                        }
                    }
                }
                ExprEval {
                    ty: Some(Type::List(elem_ty)),
                    tainted,
                }
            }
            ExprKind::Var(name) => {
                if let Some(sym_idx) = self.lookup(name) {
                    let sym = &self.symbols[sym_idx];
                    ExprEval {
                        ty: Some(sym.ty),
                        tainted: sym.tainted,
                    }
                } else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("Variable `[{name}]` has not been declared yet."),
                        format!("Declare `{name}` before referencing `[{name}]`."),
                        expr.span,
                    ));
                    ExprEval {
                        ty: None,
                        tainted: false,
                    }
                }
            }
            ExprKind::Unary { op, expr: inner_id } => {
                let inner = self.check_expr(inner_id);
                match (op, inner.ty) {
                    (UnaryOp::Neg, Some(Type::Number)) => ExprEval {
                        ty: Some(Type::Number),
                        tainted: inner.tainted,
                    },
                    (UnaryOp::Neg, Some(other)) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Unary `-` requires NUMBER, found {other}."),
                            "Only negate NUMBER values.",
                            expr.span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                    (UnaryOp::Not, Some(Type::Flag)) => ExprEval {
                        ty: Some(Type::Flag),
                        tainted: inner.tainted,
                    },
                    (UnaryOp::Not, Some(other)) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`not` requires FLAG, found {other}."),
                            "Apply `not` only to FLAG expressions.",
                            expr.span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                    (UnaryOp::Trim, Some(Type::Text)) => ExprEval {
                        ty: Some(Type::Text),
                        tainted: inner.tainted,
                    },
                    (UnaryOp::Trim, Some(other)) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`trim` requires TEXT, found {other}."),
                            "Apply `trim` only to TEXT values.",
                            expr.span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                    (_, None) => ExprEval {
                        ty: None,
                        tainted: false,
                    },
                }
            }
            ExprKind::IsEmpty(inner_id) | ExprKind::IsNotEmpty(inner_id) => {
                let inner = self.check_expr(inner_id);
                let label = if matches!(expr.kind, ExprKind::IsEmpty(_)) {
                    "is empty"
                } else {
                    "is not empty"
                };
                match inner.ty {
                    Some(Type::Text | Type::List(_) | Type::MapText | Type::MapNumber) => {
                        ExprEval {
                            ty: Some(Type::Flag),
                            tainted: false,
                        }
                    }
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`{label}` can only check TEXT, LIST, or MAP, found {other}."),
                            format!("Use `{label}` on a TEXT, LIST, or MAP variable."),
                            expr.span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                    None => ExprEval {
                        ty: None,
                        tainted: false,
                    },
                }
            }
            ExprKind::CountOf(inner_id) => {
                let inner = self.check_expr(inner_id);
                match inner.ty {
                    Some(Type::List(_) | Type::MapText | Type::MapNumber) => ExprEval {
                        ty: Some(Type::Number),
                        tainted: inner.tainted,
                    },
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`count of` requires a LIST or MAP, found {other}."),
                            "Pass a LIST or MAP variable to `count of`.",
                            expr.span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                    None => ExprEval {
                        ty: None,
                        tainted: false,
                    },
                }
            }
            ExprKind::Exists(inner_id) | ExprKind::NotExists(inner_id) => {
                let inner = self.check_expr(inner_id);
                let label = if matches!(expr.kind, ExprKind::Exists(_)) {
                    "exists"
                } else {
                    "does not exist"
                };
                match inner.ty {
                    Some(Type::Text) => ExprEval {
                        ty: Some(Type::Flag),
                        tainted: false,
                    },
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`{label}` requires a TEXT path, found {other}."),
                            format!("Pass a TEXT file path to `{label}`."),
                            expr.span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                    None => ExprEval {
                        ty: None,
                        tainted: false,
                    },
                }
            }
            ExprKind::Call {
                name,
                name_span,
                args,
            } => self.check_task_call(name, name_span, &args, true),
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.check_expr(lhs);
                let r = self.check_expr(rhs);
                let tainted = l.tainted || r.tainted;
                match (l.ty, r.ty) {
                    (Some(lt), Some(rt)) => {
                        let out_ty = match op {
                            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                                if lt == Type::Number && rt == Type::Number {
                                    Some(Type::Number)
                                } else {
                                    let fix = if op == BinOp::Add
                                        && (lt == Type::Text || rt == Type::Text)
                                    {
                                        "Chant locks `+` to NUMBER. Use string interpolation instead, e.g., `\"[a][b]\"`."
                                    } else {
                                        "Arithmetic operators require NUMBER on both sides."
                                    };
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("Cannot apply arithmetic operator to {lt} and {rt}."),
                                        fix,
                                        expr.span,
                                    ));
                                    None
                                }
                            }
                            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                                if lt == Type::Number && rt == Type::Number {
                                    Some(Type::Flag)
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("Ordering comparison requires NUMBER on both sides, found {lt} and {rt}."),
                                        "Compare two NUMBER values.",
                                        expr.span,
                                    ));
                                    None
                                }
                            }
                            BinOp::Eq | BinOp::Ne | BinOp::Is => {
                                let same_or_empty_list = lt == rt
                                    || matches!(
                                        (lt, rt),
                                        (Type::List(None), Type::List(_))
                                            | (Type::List(_), Type::List(None))
                                    );
                                if same_or_empty_list {
                                    Some(Type::Flag)
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("Cannot compare {lt} with {rt}; Chant forbids implicit coercion."),
                                        "Compare values of the exact same type.",
                                        expr.span,
                                    ));
                                    None
                                }
                            }
                            BinOp::And | BinOp::Or => {
                                if lt == Type::Flag && rt == Type::Flag {
                                    Some(Type::Flag)
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E003",
                                        "Boolean Condition Required",
                                        format!("Logical operator requires FLAG on both sides, found {lt} and {rt}."),
                                        "Combine two FLAG conditions with `and` / `or`.",
                                        expr.span,
                                    ));
                                    None
                                }
                            }
                            BinOp::Contains | BinOp::StartsWith | BinOp::EndsWith => {
                                if lt == Type::Text && rt == Type::Text {
                                    Some(Type::Flag)
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("Text predicate requires TEXT on both sides, found {lt} and {rt}."),
                                        "Compare two TEXT values with `contains`, `starts with`, or `ends with`.",
                                        expr.span,
                                    ));
                                    None
                                }
                            }
                            BinOp::Has => {
                                if matches!(lt, Type::MapText | Type::MapNumber) && rt == Type::Text {
                                    Some(Type::Flag)
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("`has` requires MAP on the left and TEXT key on the right, found {lt} and {rt}."),
                                        "Check key membership like `if [counts] has \"ERROR\":`.",
                                        expr.span,
                                    ));
                                    None
                                }
                            }
                        };
                        ExprEval {
                            ty: out_ty,
                            tainted,
                        }
                    }
                    _ => ExprEval {
                        ty: None,
                        tainted: false,
                    },
                }
            }
        };

        if let Some(ty) = eval.ty {
            self.expr_types[expr_id.0 as usize] = ty;
        }
        eval
    }

    fn check_task_call(
        &mut self,
        name: &'src str,
        name_span: Span,
        args: &[ExprId],
        expect_value: bool,
    ) -> ExprEval {
        let mut arg_evals = Vec::with_capacity(args.len());
        let mut any_tainted = false;
        for &arg_id in args {
            let ev = self.check_expr(arg_id);
            any_tainted |= ev.tainted;
            arg_evals.push((arg_id, ev));
        }

        let Some(sig_idx) = self.tasks.iter().position(|t| t.name == name) else {
            self.diags.push(Diagnostic::error(
                "E007",
                "Undefined Task",
                format!("Task `{name}` has not been defined."),
                format!("Define `task {name}(...)` at the top level or `import` it before calling it."),
                name_span,
            ));
            return ExprEval {
                ty: None,
                tainted: false,
            };
        };

        let expected_params = self.tasks[sig_idx].params.clone();
        let return_ty = self.tasks[sig_idx].return_ty;
        let body_tainted = self.tasks[sig_idx].returns_tainted_from_body;
        let sink_mask = self.tasks[sig_idx].shell_sink_param_mask;

        if arg_evals.len() != expected_params.len() {
            self.diags.push(Diagnostic::error(
                "E001",
                "Task Argument Count Mismatch",
                format!(
                    "Task `{name}` expects {} argument(s), but got {}.",
                    expected_params.len(),
                    arg_evals.len()
                ),
                format!("Pass {} argument(s) to `{name}(...)`.", expected_params.len()),
                name_span,
            ));
        } else {
            for (idx, ((arg_id, ev), (p_name, p_ty, _))) in
                arg_evals.iter().zip(expected_params.iter()).enumerate()
            {
                if let Some(got_ty) = ev.ty {
                    if got_ty != *p_ty {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Task Argument Type Mismatch",
                            format!(
                                "Parameter `{p_name}` of task `{name}` expects {p_ty}, got {got_ty}."
                            ),
                            format!("Pass a {p_ty} expression for `{p_name}`."),
                            self.program.expr(*arg_id).span,
                        ));
                    }
                }
                if idx < 64 && ev.tainted && (sink_mask & (1u64 << idx)) != 0 {
                    self.diags.push(Diagnostic::error(
                        "E006",
                        "Command Injection Shield Triggered",
                        format!(
                            "Tainted argument passed to parameter `{p_name}` of task `{name}`, which executes it inside a shell command."
                        ),
                        "Use shell-free `run exec [...]` inside the task, or pass a validated untainted value.",
                        self.program.expr(*arg_id).span,
                    ));
                }
            }
        }

        if expect_value {
            let Some(ret_ty) = return_ty else {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Void Task Cannot Be Used as Expression",
                    format!("Task `{name}` does not return a value (`-> TYPE`)."),
                    format!("Invoke it with `call {name}(...)` instead of assigning its result."),
                    name_span,
                ));
                return ExprEval {
                    ty: None,
                    tainted: false,
                };
            };
            ExprEval {
                ty: Some(ret_ty),
                tainted: any_tainted || body_tainted,
            }
        } else {
            if return_ty.is_some() {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Returning Task Result Must Be Used",
                    format!("Task `{name}` returns a value and cannot be discarded with `call`."),
                    format!("Store its return value, e.g. `calc result = {name}(...)`."),
                    name_span,
                ));
            }
            ExprEval {
                ty: None,
                tainted: any_tainted,
            }
        }
    }
}

fn block_has_daemon_pacing_or_exit<'src>(program: &Program<'src>, stmts: &[StmtId]) -> bool {
    for &id in stmts {
        match &program.stmt(id).kind {
            StmtKind::Sleep { .. }
            | StmtKind::Break
            | StmtKind::Stop { .. }
            | StmtKind::Exit { .. }
            | StmtKind::Return { .. } => return true,
            StmtKind::If {
                then_body,
                else_body,
                ..
            } => {
                if block_has_daemon_pacing_or_exit(program, then_body)
                    || else_body
                        .as_ref()
                        .is_some_and(|eb| block_has_daemon_pacing_or_exit(program, eb))
                {
                    return true;
                }
            }
            StmtKind::Each { body, .. } | StmtKind::Repeat { body, .. } => {
                if block_has_daemon_pacing_or_exit(program, body) {
                    return true;
                }
            }
            StmtKind::Ask { guard, .. }
            | StmtKind::ToNumber { guard, .. }
            | StmtKind::Read { guard, .. }
            | StmtKind::Write { guard, .. }
            | StmtKind::Capture { guard, .. }
            | StmtKind::Run { guard, .. }
            | StmtKind::RunExec { guard, .. }
            | StmtKind::Env { guard, .. }
            | StmtKind::Arg { guard, .. }
            | StmtKind::Extract { guard, .. } => {
                if guard_has_pacing_or_exit(program, guard.as_ref()) {
                    return true;
                }
            }
            StmtKind::MapGet {
                default_val: None,
                guard,
                ..
            } => {
                if guard_has_pacing_or_exit(program, guard.as_ref()) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn guard_has_pacing_or_exit<'src>(program: &Program<'src>, guard: Option<&Guard>) -> bool {
    match guard {
        Some(Guard::Stop { .. }) => true,
        Some(Guard::Block { body, .. }) => block_has_daemon_pacing_or_exit(program, body),
        _ => false,
    }
}

fn block_definitely_returns<'src>(program: &Program<'src>, stmts: &[StmtId]) -> bool {
    for &id in stmts {
        match &program.stmt(id).kind {
            StmtKind::Return { .. } | StmtKind::Stop { .. } | StmtKind::Exit { .. } => return true,
            StmtKind::If {
                then_body,
                else_body: Some(eb),
                ..
            } => {
                if block_definitely_returns(program, then_body)
                    && block_definitely_returns(program, eb)
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn expr_is_precheckable<'src>(checker: &Checker<'src>, id: ExprId) -> bool {
    match &checker.program.expr(id).kind {
        ExprKind::Call { .. }
        | ExprKind::Args
        | ExprKind::Now
        | ExprKind::Timestamp
        | ExprKind::FilesIn(_) => false,
        ExprKind::Os | ExprKind::Arch => true,
        ExprKind::Split { text, sep } | ExprKind::Join { list: text, sep } => {
            expr_is_precheckable(checker, *text) && expr_is_precheckable(checker, *sep)
        }
        ExprKind::ListAt {
            list,
            index,
            default,
        } => {
            expr_is_precheckable(checker, *list)
                && expr_is_precheckable(checker, *index)
                && default.is_none_or(|d| expr_is_precheckable(checker, d))
        }
        ExprKind::Replace { old, new, text } => {
            expr_is_precheckable(checker, *old)
                && expr_is_precheckable(checker, *new)
                && expr_is_precheckable(checker, *text)
        }
        ExprKind::Var(name) => checker.lookup(name).is_some(),
        ExprKind::Str { parts, .. } => parts.iter().all(|p| match p {
            InterpPart::Lit(_) => true,
            InterpPart::Var(v, _) => checker.lookup(v).is_some(),
        }),
        ExprKind::List(items) => items.iter().all(|&e| expr_is_precheckable(checker, e)),
        ExprKind::Unary { expr, .. }
        | ExprKind::IsEmpty(expr)
        | ExprKind::IsNotEmpty(expr)
        | ExprKind::CountOf(expr)
        | ExprKind::Exists(expr)
        | ExprKind::NotExists(expr) => expr_is_precheckable(checker, *expr),
        ExprKind::Binary { lhs, rhs, .. } => {
            expr_is_precheckable(checker, *lhs) && expr_is_precheckable(checker, *rhs)
        }
        ExprKind::Num { .. } | ExprKind::Bool(_) | ExprKind::MapInit(_) => true,
    }
}
