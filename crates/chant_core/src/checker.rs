use crate::ast::{
    split_shell_free_literal, AssignOp, BinOp, ElemType, EnumDef, ExprId, ExprKind, Guard,
    MapValType, MatchPattern, Program, ReadMode, RepeatKind, StmtId, StmtKind, Type, TypeSpec,
    UnaryOp,
};
use crate::diagnostics::{Diagnostic, Severity};
use crate::lexer::InterpPart;
use crate::span::Span;

/// Metadata for a declared variable in a checked Chant program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol<'src> {
    pub name: &'src str,
    pub ty: Type,
    pub mutable: bool,
    pub tainted: bool,
    pub scope: String,
    pub span: Span,
}

/// Compile-time constant value evaluated during static checking.
#[derive(Debug, Clone, PartialEq)]
pub enum ConstVal {
    Num(f64),
    Flag(bool),
    Text(String),
}

/// Validated Chant program with resolved expression types and symbol table.
#[derive(Debug, Clone)]
pub struct CheckedProgram<'src> {
    pub program: Program<'src>,
    pub enums: Vec<EnumDef>,
    pub symbols: Vec<Symbol<'src>>,
    pub expr_types: Vec<Type>,
    pub warnings: Vec<Diagnostic>,
    pub embedded_assets: Vec<Vec<u8>>,
    pub embedded_asset_ids: std::collections::HashMap<u32, u32>,
    pub mono_instantiations: Vec<(String, Vec<Type>)>,
    pub mono_call_targets: std::collections::HashMap<u32, String>,
    pub mono_stmt_call_targets: std::collections::HashMap<u32, String>,
    pub const_values: std::collections::HashMap<String, ConstVal>,
    pub reordered_expr_calls: std::collections::HashMap<u32, Vec<ExprId>>,
    pub reordered_stmt_calls: std::collections::HashMap<u32, Vec<ExprId>>,
}

struct ExprEval {
    ty: Option<Type>,
    tainted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InitState {
    Uninit,
    MaybeInit,
    Init,
}

impl InitState {
    fn join(self, other: Self) -> Self {
        match (self, other) {
            (InitState::Init, InitState::Init) => InitState::Init,
            (InitState::Uninit, InitState::Uninit) => InitState::Uninit,
            _ => InitState::MaybeInit,
        }
    }
}

struct TaskSig<'src> {
    name: &'src str,
    span: Span,
    generics: Vec<crate::ast::GenericParam<'src>>,
    raw_params: Vec<crate::ast::TaskParam<'src>>,
    raw_return_ty: Option<TypeSpec<'src>>,
    raw_return_span: Option<Span>,
    body: Vec<StmtId>,
    attrs: crate::ast::TaskAttrs,
    params: Vec<(&'src str, Type, Span)>,
    return_ty: Option<Type>,
    returns_tainted_from_body: bool,
    shell_sink_param_mask: u64,
    must_close: bool,
    move_only: bool,
}

struct Checker<'src> {
    program: Program<'src>,
    enums: Vec<EnumDef>,
    enum_spans: Vec<Span>,
    contracts: Vec<(&'src str, Span, Vec<&'src str>)>,
    active_type_params: Vec<(&'src str, Type)>,
    mono_instantiations: Vec<(String, Vec<Type>)>,
    mono_instantiated_names: std::collections::HashSet<String>,
    mono_call_targets: std::collections::HashMap<u32, String>,
    mono_stmt_call_targets: std::collections::HashMap<u32, String>,
    mono_sigs: std::collections::HashMap<String, (Vec<(&'src str, Type, Span)>, Option<Type>, bool, u64)>,
    mono_recursion_depth: usize,
    symbols: Vec<Symbol<'src>>,
    sym_reads: Vec<usize>,
    sym_writes: Vec<usize>,
    sym_each_reads: Vec<usize>,
    last_unread_write: Vec<Option<Span>>,
    sym_must_close: Vec<Option<Span>>,
    sym_move_only: Vec<bool>,
    sym_moved: Vec<Option<Span>>,
    sym_init: Vec<InitState>,
    read_lines_entries: Vec<(usize, Span)>,
    task_allow_masks: std::collections::HashMap<String, u32>,
    scopes: Vec<Vec<usize>>,
    tasks: Vec<TaskSig<'src>>,
    const_vars: std::collections::HashSet<&'src str>,
    const_values: std::collections::HashMap<&'src str, ConstVal>,
    reordered_expr_calls: std::collections::HashMap<u32, Vec<ExprId>>,
    reordered_stmt_calls: std::collections::HashMap<u32, Vec<ExprId>>,
    embedded_assets: Vec<Vec<u8>>,
    embedded_asset_ids: std::collections::HashMap<u32, u32>,
    expr_types: Vec<Type>,
    diags: Vec<Diagnostic>,
    loop_depth: usize,
    loop_labels: Vec<Option<&'src str>>,
    current_scope_label: String,
    current_task_return: Option<(Option<Type>, Span)>,
    current_task_tainted_return: bool,
    current_task_params: Vec<&'src str>,
    in_test_block: bool,
    in_defer: bool,
    suppress_shadow_warnings: bool,
    outer_top_names: Vec<&'src str>,
}

const MAX_NESTING_DEPTH: usize = 3;

/// Type-checks and enforces Chant architectural guardrails in a single pass.
pub fn check<'src>(program: Program<'src>) -> Result<CheckedProgram<'src>, Vec<Diagnostic>> {
    let expr_len = program.exprs.len();
    let sym_cap = (program.stmts.len() / 3).max(8);
    let mut checker = Checker {
        program,
        enums: Vec::new(),
        enum_spans: Vec::new(),
        contracts: Vec::new(),
        active_type_params: Vec::new(),
        mono_instantiations: Vec::new(),
        mono_instantiated_names: std::collections::HashSet::new(),
        mono_call_targets: std::collections::HashMap::new(),
        mono_stmt_call_targets: std::collections::HashMap::new(),
        mono_sigs: std::collections::HashMap::new(),
        mono_recursion_depth: 0,
        symbols: Vec::with_capacity(sym_cap),
        sym_reads: Vec::with_capacity(sym_cap),
        sym_writes: Vec::with_capacity(sym_cap),
        sym_each_reads: Vec::with_capacity(sym_cap),
        last_unread_write: Vec::with_capacity(sym_cap),
        sym_must_close: Vec::with_capacity(sym_cap),
        sym_move_only: Vec::with_capacity(sym_cap),
        sym_moved: Vec::with_capacity(sym_cap),
        sym_init: Vec::with_capacity(sym_cap),
        read_lines_entries: Vec::new(),
        task_allow_masks: std::collections::HashMap::new(),
        scopes: vec![Vec::with_capacity(sym_cap)],
        tasks: Vec::new(),
        const_vars: std::collections::HashSet::new(),
        const_values: std::collections::HashMap::new(),
        reordered_expr_calls: std::collections::HashMap::new(),
        reordered_stmt_calls: std::collections::HashMap::new(),
        embedded_assets: Vec::new(),
        embedded_asset_ids: std::collections::HashMap::new(),
        expr_types: vec![Type::Text; expr_len],
        diags: Vec::new(),
        loop_depth: 0,
        loop_labels: Vec::new(),
        current_scope_label: "main".to_string(),
        current_task_return: None,
        current_task_tainted_return: false,
        current_task_params: Vec::new(),
        in_test_block: false,
        in_defer: false,
        suppress_shadow_warnings: false,
        outer_top_names: Vec::new(),
    };

    let root_ids = checker.program.root.clone();
    checker.register_enums(&root_ids);
    checker.register_contracts(&root_ids);
    checker.register_tasks(&root_ids);
    for &id in &root_ids {
        match &checker.program.stmt(id).kind {
            StmtKind::Decl { name, .. } => checker.outer_top_names.push(*name),
            StmtKind::Ask { target, .. }
            | StmtKind::ToNumber { target, .. }
            | StmtKind::Calc { target, .. }
            | StmtKind::Read { target, .. }
            | StmtKind::Capture { target, .. }
            | StmtKind::CaptureExec { target, .. }
            | StmtKind::Arg { target, .. }
            | StmtKind::Env { target, .. }
            | StmtKind::MapGet { target, .. }
            | StmtKind::Extract { target, .. } => checker.outer_top_names.push(*target),
            StmtKind::Run {
                target: Some((t, _)),
                ..
            } => checker.outer_top_names.push(*t),
            StmtKind::SplitDestruct { targets, .. } => {
                for &(t, _) in targets {
                    checker.outer_top_names.push(t);
                }
            }
            _ => {}
        }
    }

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
                value: Some(value),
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
            | StmtKind::CaptureExec { target: t, .. }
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
            StmtKind::SplitDestruct { ref targets, .. } => {
                for &(t, _) in targets {
                    seen_imperative_targets.push(t);
                }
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

    checker.emit_post_check_warnings();

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for d in checker.diags {
        match d.severity {
            Severity::Error => errors.push(d),
            Severity::Warning => warnings.push(d),
        }
    }

    if errors.is_empty() {
        Ok(CheckedProgram {
            program: checker.program,
            enums: checker.enums,
            symbols: checker.symbols,
            expr_types: checker.expr_types,
            warnings,
            embedded_assets: checker.embedded_assets,
            embedded_asset_ids: checker.embedded_asset_ids,
            mono_instantiations: checker.mono_instantiations,
            mono_call_targets: checker.mono_call_targets,
            mono_stmt_call_targets: checker.mono_stmt_call_targets,
            const_values: checker
                .const_values
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            reordered_expr_calls: checker.reordered_expr_calls,
            reordered_stmt_calls: checker.reordered_stmt_calls,
        })
    } else {
        Err(errors)
    }
}

impl<'src> Checker<'src> {
    fn check_const_expr(&mut self, expr_id: ExprId) {
        let expr = self.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::Num { .. }
            | ExprKind::Bool(_)
            | ExprKind::Unit
            | ExprKind::EnumVariant { .. }
            | ExprKind::EmbedAsset { .. }
            | ExprKind::Os
            | ExprKind::Arch
            | ExprKind::ResultOk(_)
            | ExprKind::ResultErr(_)
            | ExprKind::ResultIsOk(_)
            | ExprKind::Try(_)
            | ExprKind::MapErr { .. } => {}
            ExprKind::Str { parts, .. } => {
                for p in parts {
                    if let InterpPart::Var(v, sp) = p {
                        if !self.const_vars.contains(v) {
                            self.diags.push(Diagnostic::error(
                                "E016",
                                "Non-Constant `const` Initializer",
                                format!("`const` cannot interpolate runtime variable `{v}`."),
                                "Use a literal or another `const` value.",
                                sp,
                            ));
                        }
                    }
                }
            }
            ExprKind::FStr { parts, .. } => {
                for p in parts {
                    if let crate::ast::FStrPart::Expr(eid) = p {
                        self.check_const_expr(eid);
                    }
                }
            }
            ExprKind::Var(v) => {
                if !self.const_vars.contains(v) {
                    self.diags.push(Diagnostic::error(
                        "E016",
                        "Non-Constant `const` Initializer",
                        format!("`const` cannot reference non-const variable `{v}`."),
                        "Declare the referenced value as `const` or use a literal.",
                        expr.span,
                    ));
                }
            }
            ExprKind::Unary { expr: inner, .. }
            | ExprKind::IsEmpty(inner)
            | ExprKind::IsNotEmpty(inner)
            | ExprKind::CountOf(inner) => self.check_const_expr(inner),
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Split { text: lhs, sep: rhs }
            | ExprKind::Join { list: lhs, sep: rhs } => {
                self.check_const_expr(lhs);
                self.check_const_expr(rhs);
            }
            ExprKind::Replace { old, new, text } => {
                self.check_const_expr(old);
                self.check_const_expr(new);
                self.check_const_expr(text);
            }
            ExprKind::SliceRange { target, start, end } => {
                self.check_const_expr(target);
                if let Some(s) = start {
                    self.check_const_expr(s);
                }
                if let Some(e) = end {
                    self.check_const_expr(e);
                }
            }
            ExprKind::List(items) => {
                for it in items {
                    self.check_const_expr(it);
                }
            }
            ExprKind::Call { name, args, .. } => {
                for &a in &args {
                    self.check_const_expr(a);
                }
                let mut visiting = std::collections::HashSet::new();
                if !task_body_is_pure(&self.program, name, &mut visiting) {
                    self.diags.push(Diagnostic::error(
                        "E016",
                        "Non-Pure Task in `const` Context",
                        format!("`const` initializer calls non-pure task `{name}`."),
                        "Compile-time `const` evaluation only allows `[pure]` tasks without I/O or side effects.",
                        expr.span,
                    ));
                }
            }
            ExprKind::Args
            | ExprKind::Now
            | ExprKind::Timestamp
            | ExprKind::FilesIn(_)
            | ExprKind::Exists(_)
            | ExprKind::NotExists(_)
            | ExprKind::MapInit(_)
            | ExprKind::ListAt { .. } => {
                self.diags.push(Diagnostic::error(
                    "E016",
                    "Non-Constant `const` Initializer",
                    "This expression cannot be evaluated in a compile-time `const` context.",
                    "Use literals, `const` values, and `[pure]` task calls.",
                    expr.span,
                ));
            }
        }
    }

    fn eval_const_expr(
        &mut self,
        expr_id: ExprId,
        visiting: &mut std::collections::HashSet<&'src str>,
    ) -> Option<ConstVal> {
        let expr = self.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::Num { value, .. } => Some(ConstVal::Num(value)),
            ExprKind::Bool(b) => Some(ConstVal::Flag(b)),
            ExprKind::Str { parts, .. } => {
                let mut out = String::new();
                for p in parts {
                    match p {
                        InterpPart::Lit(s) => out.push_str(s),
                        InterpPart::Var(v, sp) => {
                            if !visiting.insert(v) {
                                self.diags.push(Diagnostic::error(
                                    "E016",
                                    "Cyclic `const` Dependency",
                                    format!("Cyclic dependency detected while evaluating `const {v}`."),
                                    "Break the cycle between `const` definitions.",
                                    sp,
                                ));
                                return None;
                            }
                            let val = self.const_values.get(v).cloned();
                            visiting.remove(v);
                            match val {
                                Some(ConstVal::Text(s)) => out.push_str(&s),
                                Some(ConstVal::Num(n)) => out.push_str(&n.to_string()),
                                Some(ConstVal::Flag(b)) => out.push_str(&b.to_string()),
                                None => return None,
                            }
                        }
                    }
                }
                Some(ConstVal::Text(out))
            }
            ExprKind::Var(v) => {
                if !visiting.insert(v) {
                    self.diags.push(Diagnostic::error(
                        "E016",
                        "Cyclic `const` Dependency",
                        format!("Cyclic dependency detected while evaluating `const {v}`."),
                        "Break the cycle between `const` definitions.",
                        expr.span,
                    ));
                    return None;
                }
                let res = self.const_values.get(v).cloned();
                visiting.remove(v);
                res
            }
            ExprKind::Unary { op, expr: inner_id } => {
                let val = self.eval_const_expr(inner_id, visiting)?;
                match (op, val) {
                    (UnaryOp::Neg, ConstVal::Num(n)) => Some(ConstVal::Num(-n)),
                    (UnaryOp::Not, ConstVal::Flag(b)) => Some(ConstVal::Flag(!b)),
                    (UnaryOp::BitNot, ConstVal::Num(n)) => Some(ConstVal::Num((!(n as i64)) as f64)),
                    (UnaryOp::Trim, ConstVal::Text(s)) => Some(ConstVal::Text(s.trim().to_string())),
                    (UnaryOp::Lower, ConstVal::Text(s)) => {
                        Some(ConstVal::Text(s.to_ascii_lowercase()))
                    }
                    (UnaryOp::Upper, ConstVal::Text(s)) => {
                        Some(ConstVal::Text(s.to_ascii_uppercase()))
                    }
                    _ => None,
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let lv = self.eval_const_expr(lhs, visiting)?;
                let rv = self.eval_const_expr(rhs, visiting)?;
                match (op, lv, rv) {
                    (BinOp::Add, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Num(a + b)),
                    (BinOp::Sub, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Num(a - b)),
                    (BinOp::Mul, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Num(a * b)),
                    (BinOp::Div, ConstVal::Num(a), ConstVal::Num(b)) => {
                        if b == 0.0 {
                            None
                        } else {
                            Some(ConstVal::Num(a / b))
                        }
                    }
                    (BinOp::Mod, ConstVal::Num(a), ConstVal::Num(b)) => {
                        if b == 0.0 {
                            None
                        } else {
                            Some(ConstVal::Num(((a as i64) % (b as i64)) as f64))
                        }
                    }
                    (BinOp::BitAnd, ConstVal::Num(a), ConstVal::Num(b)) => {
                        Some(ConstVal::Num(((a as i64) & (b as i64)) as f64))
                    }
                    (BinOp::BitOr, ConstVal::Num(a), ConstVal::Num(b)) => {
                        Some(ConstVal::Num(((a as i64) | (b as i64)) as f64))
                    }
                    (BinOp::BitXor, ConstVal::Num(a), ConstVal::Num(b)) => {
                        Some(ConstVal::Num(((a as i64) ^ (b as i64)) as f64))
                    }
                    (BinOp::Shl, ConstVal::Num(a), ConstVal::Num(b)) => {
                        let sh = b as i64;
                        if !(0..64).contains(&sh) {
                            Some(ConstVal::Num(0.0))
                        } else {
                            Some(ConstVal::Num((((a as i64 as u64) << (sh as u32)) as i64) as f64))
                        }
                    }
                    (BinOp::Shr, ConstVal::Num(a), ConstVal::Num(b)) => {
                        let sh = b as i64;
                        if !(0..64).contains(&sh) {
                            Some(ConstVal::Num(0.0))
                        } else {
                            Some(ConstVal::Num(((a as i64) >> (sh as u32)) as f64))
                        }
                    }
                    (BinOp::Eq | BinOp::Is, ConstVal::Num(a), ConstVal::Num(b)) => {
                        Some(ConstVal::Flag((a - b).abs() < 1e-12))
                    }
                    (BinOp::Eq | BinOp::Is, ConstVal::Flag(a), ConstVal::Flag(b)) => {
                        Some(ConstVal::Flag(a == b))
                    }
                    (BinOp::Eq | BinOp::Is, ConstVal::Text(a), ConstVal::Text(b)) => {
                        Some(ConstVal::Flag(a == b))
                    }
                    (BinOp::Ne, ConstVal::Num(a), ConstVal::Num(b)) => {
                        Some(ConstVal::Flag((a - b).abs() >= 1e-12))
                    }
                    (BinOp::Ne, ConstVal::Flag(a), ConstVal::Flag(b)) => {
                        Some(ConstVal::Flag(a != b))
                    }
                    (BinOp::Ne, ConstVal::Text(a), ConstVal::Text(b)) => {
                        Some(ConstVal::Flag(a != b))
                    }
                    (BinOp::Lt, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Flag(a < b)),
                    (BinOp::Le, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Flag(a <= b)),
                    (BinOp::Gt, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Flag(a > b)),
                    (BinOp::Ge, ConstVal::Num(a), ConstVal::Num(b)) => Some(ConstVal::Flag(a >= b)),
                    (BinOp::And, ConstVal::Flag(a), ConstVal::Flag(b)) => {
                        Some(ConstVal::Flag(a && b))
                    }
                    (BinOp::Or, ConstVal::Flag(a), ConstVal::Flag(b)) => {
                        Some(ConstVal::Flag(a || b))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn fmt_ty(&self, ty: Type) -> String {
        ty.display_name(&self.enums)
    }

    fn resolve_type_spec(&mut self, spec: TypeSpec<'src>, span: Span) -> Option<Type> {
        match spec {
            TypeSpec::Known(ty) => Some(ty),
            TypeSpec::Named(name) => {
                if let Some((_, ty)) = self
                    .active_type_params
                    .iter()
                    .rev()
                    .find(|(gp, _)| *gp == name)
                {
                    return Some(*ty);
                }
                if let Some((idx, _)) = self
                    .enums
                    .iter()
                    .enumerate()
                    .find(|(_, e)| e.name == name)
                {
                    Some(Type::Enum(idx as u16))
                } else {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Unknown Type",
                        format!("Unknown type `{name}`."),
                        "Use `TEXT`, `NUMBER`, `FLAG`, `LIST<...>`, `MAP<TEXT, ...>`, or a declared `enum` name.",
                        span,
                    ));
                    None
                }
            }
            TypeSpec::Result(ok_spec, err_spec) => {
                let ok_ty = self.resolve_scalar_type_spec(ok_spec, span)?;
                let err_ty = self.resolve_scalar_type_spec(err_spec, span)?;
                Some(Type::Result {
                    ok: ok_ty,
                    err: err_ty,
                })
            }
        }
    }

    fn resolve_scalar_type_spec(
        &mut self,
        spec: crate::ast::ScalarTypeSpec<'src>,
        span: Span,
    ) -> Option<crate::ast::ScalarType> {
        let ty = match spec {
            crate::ast::ScalarTypeSpec::Known(ty) => ty,
            crate::ast::ScalarTypeSpec::Named(name) => {
                self.resolve_type_spec(TypeSpec::Named(name), span)?
            }
        };
        crate::ast::ScalarType::from_type(ty).or_else(|| {
            let s = self.fmt_ty(ty);
            self.diags.push(Diagnostic::error(
                "E001",
                "Unsupported `Result` Type Argument",
                format!("`Result<T, E>` does not support `{s}`."),
                "Use `TEXT`, `NUMBER`, `FLAG`, `SLICE`, `()`, or an `enum` inside `Result<T, E>`.",
                span,
            ));
            None
        })
    }

    fn resolve_scalar_type_spec_silent(
        &self,
        spec: crate::ast::ScalarTypeSpec<'src>,
    ) -> Option<crate::ast::ScalarType> {
        let ty = match spec {
            crate::ast::ScalarTypeSpec::Known(ty) => ty,
            crate::ast::ScalarTypeSpec::Named(name) => {
                self.resolve_type_spec_silent(TypeSpec::Named(name))?
            }
        };
        crate::ast::ScalarType::from_type(ty)
    }

    fn resolve_type_spec_silent(&self, spec: TypeSpec<'src>) -> Option<Type> {
        match spec {
            TypeSpec::Known(ty) => Some(ty),
            TypeSpec::Result(ok_spec, err_spec) => {
                let ok_ty = self.resolve_scalar_type_spec_silent(ok_spec)?;
                let err_ty = self.resolve_scalar_type_spec_silent(err_spec)?;
                Some(Type::Result {
                    ok: ok_ty,
                    err: err_ty,
                })
            }
            TypeSpec::Named(name) => {
                if let Some((_, ty)) = self
                    .active_type_params
                    .iter()
                    .rev()
                    .find(|(gp, _)| *gp == name)
                {
                    return Some(*ty);
                }
                self.enums
                    .iter()
                    .enumerate()
                    .find(|(_, e)| e.name == name)
                    .map(|(idx, _)| Type::Enum(idx as u16))
            }
        }
    }

    fn register_contracts(&mut self, root_ids: &[StmtId]) {
        for &id in root_ids {
            if let StmtKind::Contract {
                name,
                name_span,
                methods,
            } = self.program.stmt(id).kind.clone()
            {
                if let Some((_, prev_span, _)) = self.contracts.iter().find(|(c, _, _)| *c == name)
                {
                    let prev_line = prev_span.line;
                    self.diags.push(Diagnostic::error(
                        "E008",
                        "Duplicate Contract Definition",
                        format!("Contract `{name}` was already defined on line {prev_line}."),
                        "Give each `contract` a unique name.",
                        name_span,
                    ));
                } else {
                    self.contracts.push((
                        name,
                        name_span,
                        methods.into_iter().map(|(m, _)| m).collect(),
                    ));
                }
            }
        }
    }

    fn register_enums(&mut self, root_ids: &[StmtId]) {
        for &id in root_ids {
            if let StmtKind::Enum {
                name,
                name_span,
                variants,
                derive,
            } = self.program.stmt(id).kind.clone()
            {
                if let Some(prev_idx) = self.enums.iter().position(|e| e.name == name) {
                    let prev_line = self.enum_spans[prev_idx].line;
                    self.diags.push(Diagnostic::error(
                        "E008",
                        "Duplicate Enum Definition",
                        format!("Enum `{name}` was already defined on line {prev_line}."),
                        "Give each `enum` a unique name.",
                        name_span,
                    ));
                    continue;
                }
                let mut seen_vars: Vec<(&'src str, Span)> = Vec::with_capacity(variants.len());
                let mut unique_variants = Vec::with_capacity(variants.len());
                for (v_name, v_span) in variants {
                    if let Some((_, prev_sp)) = seen_vars.iter().find(|&&(n, _)| n == v_name) {
                        self.diags.push(Diagnostic::error(
                            "E008",
                            "Duplicate Enum Variant",
                            format!(
                                "Variant `{v_name}` is declared multiple times in enum `{name}` (first on line {}).",
                                prev_sp.line
                            ),
                            "Give each variant inside an `enum` a unique name.",
                            v_span,
                        ));
                    } else {
                        seen_vars.push((v_name, v_span));
                        unique_variants.push(v_name.to_string());
                    }
                }
                self.enums.push(EnumDef {
                    name: name.to_string(),
                    variants: unique_variants,
                    derive,
                });
                self.enum_spans.push(name_span);
            }
        }
    }

    fn register_tasks(&mut self, root_ids: &[StmtId]) {
        for &id in root_ids {
            if let StmtKind::Task {
                attrs,
                name,
                name_span,
                generics,
                params,
                return_ty,
                return_span,
                body,
            } = self.program.stmt(id).kind.clone()
            {
                if let Some(prev) = self.tasks.iter().find(|t| t.name == name) {
                    let prev_line = prev.span.line;
                    self.diags.push(Diagnostic::error(
                        "E008",
                        "Duplicate Task Definition",
                        format!("Task `{name}` was already defined on line {prev_line}."),
                        "Give each `task` a unique name.",
                        name_span,
                    ));
                } else if generics.is_empty() {
                    let mut sig_params = Vec::with_capacity(params.len());
                    for p in &params {
                        let resolved = self
                            .resolve_type_spec(p.ty, p.ty_span)
                            .unwrap_or(Type::Text);
                        sig_params.push((p.name, resolved, p.name_span));
                    }
                    let resolved_ret = return_ty.and_then(|rt| {
                        self.resolve_type_spec(rt, return_span.unwrap_or(name_span))
                    });
                    self.tasks.push(TaskSig {
                        name,
                        span: name_span,
                        generics,
                        raw_params: params,
                        raw_return_ty: return_ty,
                        raw_return_span: return_span,
                        body,
                        attrs,
                        params: sig_params,
                        return_ty: resolved_ret,
                        returns_tainted_from_body: false,
                        shell_sink_param_mask: 0,
                        must_close: attrs.must_close,
                        move_only: attrs.move_only || attrs.must_close,
                    });
                } else {
                    // Generic template task: validate contract bounds and defer type resolution to call sites.
                    for gp in &generics {
                        if let Some((cname, cspan)) = gp.contract {
                            if !self.contracts.iter().any(|(c, _, _)| *c == cname) {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Unknown Contract",
                                    format!("Contract `{cname}` in generic bound `{}: {cname}` is not defined.", gp.name),
                                    format!("Define `contract {cname}:` at the top level before using it as a bound."),
                                    cspan,
                                ));
                            }
                        }
                    }
                    self.tasks.push(TaskSig {
                        name,
                        span: name_span,
                        generics,
                        raw_params: params,
                        raw_return_ty: return_ty,
                        raw_return_span: return_span,
                        body,
                        attrs,
                        params: Vec::new(),
                        return_ty: None,
                        returns_tainted_from_body: false,
                        shell_sink_param_mask: 0,
                        must_close: attrs.must_close,
                        move_only: attrs.move_only || attrs.must_close,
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
        if !self.suppress_shadow_warnings
            && self.current_task_return.is_some()
            && self.outer_top_names.contains(&sym.name)
            && !sym.name.starts_with('_')
        {
            self.diags.push(Diagnostic::warning(
                "W005",
                "Variable Shadowing Inside `task`",
                format!(
                    "Local variable `{}` inside `{}` shadows an outer top-level variable with the same name.",
                    sym.name, self.current_scope_label
                ),
                format!(
                    "Rename this local variable to avoid confusion with the outer `[{}]`.",
                    sym.name
                ),
                sym.span,
            ));
        }
        let is_mut = sym.mutable;
        let sym_span = sym.span;
        let idx = self.symbols.len();
        self.symbols.push(sym);
        self.sym_reads.push(0);
        self.sym_writes.push(0);
        self.sym_each_reads.push(0);
        self.last_unread_write.push(if is_mut { Some(sym_span) } else { None });
        self.sym_must_close.push(None);
        self.sym_move_only.push(false);
        self.sym_moved.push(None);
        self.sym_init.push(InitState::Init);
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(idx);
        }
        idx
    }

    fn mark_sym_read(&mut self, sym_idx: usize) {
        if let Some(r) = self.sym_reads.get_mut(sym_idx) {
            *r += 1;
        }
        if let Some(slot) = self.last_unread_write.get_mut(sym_idx) {
            *slot = None;
        }
    }

    fn clear_unread_writes(&mut self) {
        for slot in &mut self.last_unread_write {
            *slot = None;
        }
    }

    fn check_definite_init(&mut self, sym_idx: usize, use_span: Span) {
        match self.sym_init.get(sym_idx).copied() {
            Some(InitState::Uninit) => {
                let name = self.symbols[sym_idx].name;
                self.diags.push(Diagnostic::error(
                    "E019",
                    "Use of Uninitialized Variable",
                    format!("Variable `{name}` is read before being initialized."),
                    format!("Assign a value to `{name}` on all paths before reading `[{name}]`."),
                    use_span,
                ));
            }
            Some(InitState::MaybeInit) => {
                let name = self.symbols[sym_idx].name;
                self.diags.push(Diagnostic::error(
                    "E019",
                    "Use of Possibly Uninitialized Variable",
                    format!("Variable `{name}` may be uninitialized along some control-flow path."),
                    format!("Ensure `{name}` is assigned in every branch of `if`/`else` or `match` before reading `[{name}]`."),
                    use_span,
                ));
            }
            _ => {}
        }
    }

    fn check_not_moved(&mut self, sym_idx: usize, use_span: Span) {
        if let Some(moved_span) = self.sym_moved.get(sym_idx).copied().flatten() {
            let name = self.symbols[sym_idx].name;
            self.diags.push(Diagnostic::error(
                "E018",
                "Use After Move",
                format!(
                    "Variable `{name}` was already moved on line {} and cannot be used again.",
                    moved_span.line
                ),
                format!(
                    "Pass a borrowed view instead or call `[{name}].clone()` explicitly before moving."
                ),
                use_span,
            ));
        }
    }

    fn emit_post_check_warnings(&mut self) {
        for &(sym_idx, span) in &self.read_lines_entries {
            if self.sym_reads[sym_idx] == 1
                && self.sym_each_reads[sym_idx] == 1
                && self.sym_writes[sym_idx] == 0
            {
                let name = self.symbols[sym_idx].name;
                self.diags.push(Diagnostic::warning(
                    "W002",
                    "Prefer Streaming Over `read lines`",
                    format!(
                        "`[{name}]` buffers the whole file in memory before iterating once in `each`."
                    ),
                    "Replace `read lines from <path> into [...]` + `each line in [...]:` with `each line in file <path>:` for flat O(1) RAM.",
                    span,
                ));
            }
        }

        for (idx, sym) in self.symbols.iter().enumerate() {
            let allow_mask = self
                .task_allow_masks
                .get(&sym.scope)
                .copied()
                .unwrap_or(0);
            let w013_allowed = (allow_mask & (1u32 << 13)) != 0;
            let w001_allowed = (allow_mask & (1u32 << 1)) != 0;
            if !w013_allowed {
                if let Some(unclosed_span) = self.sym_must_close.get(idx).copied().flatten() {
                    self.diags.push(Diagnostic::warning(
                        "W013",
                        "Unclosed `#[must_close]` Handle",
                        format!(
                            "Handle `{}` acquired from a `#[must_close]` task was not closed before leaving scope.",
                            sym.name
                        ),
                        format!("Close it explicitly or add `defer close({})`.", sym.name),
                        unclosed_span,
                    ));
                }
            }
            if sym.name.starts_with('_') || w001_allowed {
                continue;
            }
            if self.sym_reads[idx] == 0 {
                self.diags.push(Diagnostic::warning(
                    "W001",
                    "Unused Variable",
                    format!(
                        "Variable `{}` is declared but never read.",
                        sym.name
                    ),
                    format!(
                        "Use `[{}]`, remove it, or prefix with `_` (e.g. `_{}`) if intentionally ignored.",
                        sym.name, sym.name
                    ),
                    sym.span,
                ));
            } else if sym.mutable && self.sym_writes[idx] == 0 {
                self.diags.push(Diagnostic::warning(
                    "W001",
                    "Dead `mut` Binding",
                    format!(
                        "Variable `{}` is declared with `mut` but never modified afterwards.",
                        sym.name
                    ),
                    format!(
                        "Remove `mut` so `{}` stays immutable by default (like `let` in Rust or `const` in JS).",
                        sym.name
                    ),
                    sym.span,
                ));
            }
        }
    }

    fn check_block(&mut self, stmts: &[StmtId], depth: usize) {
        let mut terminated = false;
        let mut warned_unreachable = false;
        for &stmt_id in stmts {
            if terminated && !warned_unreachable {
                warned_unreachable = true;
                self.diags.push(Diagnostic::warning(
                    "W004",
                    "Unreachable Code",
                    "This statement comes after `stop`, `exit`, `skip`, `break`, or `return` in the same block and will never run.",
                    "Remove the dead statement or move it before the control-flow exit.",
                    self.program.stmt(stmt_id).span,
                ));
            }
            self.check_stmt(stmt_id, depth);
            if matches!(
                self.program.stmt(stmt_id).kind,
                StmtKind::Stop { .. }
                    | StmtKind::Exit { .. }
                    | StmtKind::Skip { .. }
                    | StmtKind::Break { .. }
                    | StmtKind::Return { .. }
            ) {
                terminated = true;
            }
        }
    }

    fn check_arrow_target(
        &mut self,
        name: &'src str,
        span: Span,
        ty: Type,
        tainted: bool,
        op_name: &str,
    ) -> usize {
        if let Some(idx) = self.lookup(name) {
            let existing = &self.symbols[idx];
            if !existing.mutable {
                self.diags.push(Diagnostic::error(
                    "E002",
                    "Immutability Violation",
                    format!(
                        "Cannot write `{op_name}` result into immutable variable `{name}`. (Universal concept: immutable bindings by default prevent accidental state bugs, like `let` in Rust or `const` in JS.)"
                    ),
                    format!(
                        "Either declare `mut {name}: ...` earlier or route the result to a new variable name."
                    ),
                    span,
                ));
                return idx;
            }
            self.sym_writes[idx] += 1;
            if existing.ty != ty {
                let lock_empty_list = existing.ty == Type::List(None)
                    && matches!(ty, Type::List(Some(_)));
                if lock_empty_list {
                    self.symbols[idx].ty = ty;
                    self.symbols[idx].tainted = tainted;
                    return idx;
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
                return idx;
            }
            self.symbols[idx].tainted = tainted;
            idx
        } else {
            self.declare(Symbol {
                name,
                ty,
                mutable: false,
                tainted,
                scope: self.current_scope_label.clone(),
                span,
            })
        }
    }

    fn check_depth(&mut self, next_depth: usize, span: Span, context: &str) {
        if next_depth > MAX_NESTING_DEPTH {
            self.diags.push(Diagnostic::error(
                "E005",
                "Complexity Depth Limit Exceeded",
                format!(
                    "{context} nesting depth {next_depth} exceeds the maximum allowed depth of {MAX_NESTING_DEPTH}. (Universal concept: shallow control flow with early returns and small functions keeps complexity readable in Rust, Go, and C.)"
                ),
                "Reduce nesting with flat guards (`skip if`, `stop \"...\" if`, `break if`) or extract a helper `task`.",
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
                format!(
                    "Cannot `{op_name}` on `{list}` because lists are immutable by default. (Universal concept: immutable bindings by default prevent accidental state bugs, like `let` in Rust or `const` in JS.)"
                ),
                format!("Change the declaration to `mut {list}: ...` to allow mutation."),
                list_span,
            ));
            return;
        }
        self.sym_writes[sym_idx] += 1;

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

    fn check_shell_command(&mut self, command: ExprId, op_name: &str, warn_exec: bool) {
        let cmd_eval = self.check_expr(command);
        let cmd_expr = self.program.expr(command);
        if let Some(ty) = cmd_eval.ty {
            if ty != Type::Text {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Strict Type Lock Violation",
                    format!("`{op_name}` command must be TEXT, found {ty}."),
                    format!("Pass a TEXT command string to `{op_name}`."),
                    cmd_expr.span,
                ));
            }
        }
        if cmd_eval.tainted {
            self.diags.push(Diagnostic::error(
                "E006",
                "Command Injection Shield Triggered",
                format!(
                    "Untrusted external input flows directly into `{op_name}` without sanitization. (Universal concept: never pass untrusted input to a shell parser; use shell-free argv arrays like Rust `Command::args` or Python `subprocess.run([...])`.)"
                ),
                format!(
                    "Use `{op_name} exec [...]` to pass untrusted values safely without `/bin/sh`, or convert numeric values via `to number` first."
                ),
                cmd_expr.span,
            ));
        } else if warn_exec {
            if let ExprKind::Str { raw, parts } = &cmd_expr.kind {
                let has_interp = parts.iter().any(|p| matches!(p, InterpPart::Var(..)));
                if !has_interp {
                    if let Some(argv) = split_shell_free_literal(raw) {
                        let quoted: Vec<String> =
                            argv.iter().map(|a| format!("\"{a}\"")).collect();
                        let exec_ex = if op_name == "run" {
                            format!("run exec [{}]", quoted.join(", "))
                        } else {
                            format!("capture exec [{}] into [...]", quoted.join(", "))
                        };
                        self.diags.push(Diagnostic::warning(
                            "W003",
                            "Prefer Shell-Free Exec",
                            format!(
                                "`{op_name}` command `{raw}` has no shell pipes or redirects, so spawning `/bin/sh -c` is unnecessary overhead."
                            ),
                            format!("Prefer `{exec_ex}` for faster, shell-free execution."),
                            cmd_expr.span,
                        ));
                    }
                }
            }
        }
    }

    fn check_guard(
        &mut self,
        guard: &Option<Guard>,
        op_name: &str,
        stmt_span: Span,
        depth: usize,
    ) {
        self.check_guard_with_target(guard, op_name, stmt_span, depth, None);
    }

    fn check_guard_with_target(
        &mut self,
        guard: &Option<Guard>,
        op_name: &str,
        stmt_span: Span,
        depth: usize,
        target_ty: Option<Type>,
    ) {
        let Some(g) = guard else {
            self.diags.push(Diagnostic::error(
                "E004",
                "Missing Mandatory `or` Guard",
                format!("Risky operation `{op_name}` must handle failure explicitly."),
                format!(
                    "Add `or stop \"Error message\"`, `or skip`, `or <fallback>`, or an `or:` fallback block to `{op_name}`."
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
            Guard::Expr { value, span } => {
                let eval = self.check_expr(*value);
                if let (Some(expected), Some(got)) = (target_ty, eval.ty) {
                    if expected != got {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!(
                                "Inline `or` fallback for `{op_name}` must be {expected}, found {got}."
                            ),
                            format!("Provide a {expected} fallback expression after `or`."),
                            *span,
                        ));
                    }
                } else if target_ty.is_none() {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Invalid Inline `or` Fallback",
                        format!("`{op_name}` has no target variable for an inline `or <expr>` fallback."),
                        "Use `or stop \"...\"`, `or skip`, `or return`, or `or:` here.",
                        *span,
                    ));
                }
            }
        }
    }

    fn check_stmt(&mut self, stmt_id: StmtId, depth: usize) {
        let stmt = self.program.stmt(stmt_id).clone();
        match stmt.kind {
            StmtKind::Decl {
                mutable,
                is_const,
                name,
                name_span,
                declared_ty,
                value,
            } => {
                if let Some(val_id) = value {
                    if is_const {
                        self.check_const_expr(val_id);
                        self.const_vars.insert(name);
                        if let Some(cv) =
                            self.eval_const_expr(val_id, &mut std::collections::HashSet::new())
                        {
                            self.const_values.insert(name, cv);
                        }
                    }
                    let eval = self.check_expr(val_id);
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
                    let resolved_declared_ty =
                        declared_ty.and_then(|(spec, sp)| self.resolve_type_spec(spec, sp).map(|t| (t, sp)));
                    let final_ty = match (resolved_declared_ty, eval.ty) {
                        (Some((ann_ty, _)), Some(val_ty)) => {
                            if val_ty == Type::List(None) && matches!(ann_ty, Type::List(Some(_))) {
                                self.expr_types[val_id.0 as usize] = ann_ty;
                                Some(ann_ty)
                            } else if ann_ty == Type::Slice && val_ty == Type::Text {
                                Some(Type::Slice)
                            } else if val_ty != ann_ty {
                                let ann_str = self.fmt_ty(ann_ty);
                                let val_str = self.fmt_ty(val_ty);
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Type Annotation Mismatch",
                                    format!(
                                        "Variable `{name}` is annotated as {ann_str}, but its initial value has type {val_str}."
                                    ),
                                    format!(
                                        "Provide a {ann_str} expression or update the type annotation (Chant avoids implicit magic coercion)."
                                    ),
                                    self.program.expr(val_id).span,
                                ));
                                Some(ann_ty)
                            } else {
                                Some(ann_ty)
                            }
                        }
                        (Some((ann_ty, _)), None) => Some(ann_ty),
                        (None, got) => got,
                    };
                    if let Some(ty) = final_ty {
                        let sym_idx = self.declare(Symbol {
                            name,
                            ty,
                            mutable,
                            tainted: eval.tainted,
                            scope: self.current_scope_label.clone(),
                            span: name_span,
                        });
                        if !self.suppress_shadow_warnings {
                            let (must_close_call, move_only_call) = match &self.program.expr(val_id).kind {
                                ExprKind::Call { name: callee, .. } => {
                                    if *callee == "clone" {
                                        (false, true)
                                    } else {
                                        let mc = self.tasks.iter().any(|t| t.name == *callee && t.must_close);
                                        let mo = self.tasks.iter().any(|t| t.name == *callee && t.move_only);
                                        (mc, mo)
                                    }
                                }
                                ExprKind::Var(src_name) => {
                                    if let Some(src_idx) = self.lookup(src_name) {
                                        if self.sym_move_only[src_idx] {
                                            let src_mc = self.sym_must_close[src_idx];
                                            self.sym_moved[src_idx] = Some(stmt.span);
                                            self.sym_must_close[src_idx] = None;
                                            (src_mc.is_some(), true)
                                        } else {
                                            (false, false)
                                        }
                                    } else {
                                        (false, false)
                                    }
                                }
                                _ => (false, false),
                            };
                            if must_close_call {
                                self.sym_must_close[sym_idx] = Some(stmt.span);
                            }
                            if move_only_call {
                                self.sym_move_only[sym_idx] = true;
                            }
                        }
                    }
                } else {
                    if is_const {
                        self.diags.push(Diagnostic::error(
                            "E016",
                            "`const` Requires Initializer",
                            format!("`const {name}` must have an initial value."),
                            format!("Write `const {name}: <value>`."),
                            name_span,
                        ));
                        return;
                    }
                    if let Some(existing_idx) = self.lookup_in_current_scope(name) {
                        let prev_line = self.symbols[existing_idx].span.line;
                        self.diags.push(Diagnostic::error(
                            "E008",
                            "Duplicate Variable Declaration",
                            format!(
                                "Variable `{name}` was already declared in this scope on line {prev_line}."
                            ),
                            "Use a unique variable name.",
                            name_span,
                        ));
                        return;
                    }
                    if let Some((spec, sp)) = declared_ty {
                        if let Some(ty) = self.resolve_type_spec(spec, sp) {
                            let sym_idx = self.declare(Symbol {
                                name,
                                ty,
                                mutable,
                                tainted: false,
                                scope: self.current_scope_label.clone(),
                                span: name_span,
                            });
                            self.sym_init[sym_idx] = InitState::Uninit;
                            self.last_unread_write[sym_idx] = None;
                        }
                    }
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
                let is_definite_first_init =
                    !sym_mut && op == AssignOp::Set && self.sym_init[sym_idx] == InitState::Uninit;
                if !sym_mut && !is_definite_first_init {
                    let op_str = match op {
                        AssignOp::Set => "=",
                        AssignOp::AddAssign => "+=",
                        AssignOp::Inc => "++",
                    };
                    self.diags.push(Diagnostic::error(
                        "E002",
                        "Immutability Violation",
                        format!(
                            "Cannot mutate `{name}` with `{op_str}` because variables are immutable by default. (Universal concept: immutable bindings by default prevent accidental state bugs, like `let` in Rust or `const` in JS.)"
                        ),
                        format!("Change the declaration to `mut {name}: ...` to allow mutation."),
                        stmt.span,
                    ));
                    return;
                }
                if let Some(w) = self.sym_writes.get_mut(sym_idx) {
                    *w += 1;
                }
                if matches!(op, AssignOp::Inc | AssignOp::AddAssign) {
                    self.check_definite_init(sym_idx, name_span);
                    self.mark_sym_read(sym_idx);
                } else {
                    self.sym_init[sym_idx] = InitState::Init;
                    self.sym_moved[sym_idx] = None;
                    if self.loop_depth == 0 && !self.suppress_shadow_warnings {
                        if let Some(prev_span) = self.last_unread_write[sym_idx] {
                            self.diags.push(Diagnostic::warning(
                                "W009",
                                "Dead Store",
                                format!(
                                    "Value assigned to `{name}` on line {} is overwritten before ever being read.",
                                    prev_span.line
                                ),
                                "Remove the unused assignment or read the value before overwriting it.",
                                prev_span,
                            ));
                        }
                    }
                    self.last_unread_write[sym_idx] = Some(stmt.span);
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
                                let rhs_str = self.fmt_ty(rhs_ty);
                                let sym_str = self.fmt_ty(sym_ty);
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!(
                                        "Cannot assign {rhs_str} value to `{name}`, which is locked as {sym_str}."
                                    ),
                                    format!(
                                        "Assign a {sym_str} value to `{name}` or declare a new variable."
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
                self.check_guard_with_target(&guard, "ask", stmt.span, depth, Some(Type::Text));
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
                    self.sym_reads[src_idx] += 1;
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
                self.check_guard_with_target(&guard, "to number", stmt.span, depth, Some(Type::Number));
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
                self.clear_unread_writes();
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
                    let before_init = self.sym_init.clone();
                    self.check_block(&then_body, depth);
                    let then_diverges = block_diverges(&self.program, &then_body, &self.enums);
                    if !then_diverges {
                        for idx in 0..before_init.len() {
                            self.sym_init[idx] = before_init[idx].join(self.sym_init[idx]);
                        }
                    } else {
                        self.sym_init[..before_init.len()].copy_from_slice(&before_init);
                    }
                } else {
                    let next_depth = depth + 1;
                    self.check_depth(next_depth, stmt.span, "Indentation");
                    let before_init = self.sym_init.clone();
                    self.push_scope();
                    self.check_block(&then_body, next_depth);
                    self.pop_scope();
                    let then_diverges = block_diverges(&self.program, &then_body, &self.enums);
                    let then_init = self.sym_init[..before_init.len()].to_vec();

                    self.sym_init[..before_init.len()].copy_from_slice(&before_init);

                    let (else_diverges, else_init) = if let Some(else_stmts) = else_body {
                        self.push_scope();
                        self.check_block(&else_stmts, next_depth);
                        self.pop_scope();
                        let div = block_diverges(&self.program, &else_stmts, &self.enums);
                        let init = self.sym_init[..before_init.len()].to_vec();
                        (div, init)
                    } else {
                        (false, before_init.clone())
                    };

                    for idx in 0..before_init.len() {
                        self.sym_init[idx] = match (then_diverges, else_diverges) {
                            (true, true) => InitState::Init,
                            (true, false) => else_init[idx],
                            (false, true) => then_init[idx],
                            (false, false) => then_init[idx].join(else_init[idx]),
                        };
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

            StmtKind::Break { label } => {
                if self.in_defer {
                    self.diags.push(Diagnostic::error(
                        "E019",
                        "Control Flow Not Allowed in `defer`/`errdefer`",
                        "`break` cannot jump out of a `defer` or `errdefer` block.",
                        "Keep cleanup blocks linear without `return`, `break`, or `skip`.",
                        stmt.span,
                    ));
                    return;
                }
                if self.loop_depth == 0 {
                    self.diags.push(Diagnostic::error(
                        "E009",
                        "Loop Control Outside `each` Loop",
                        "Bare `stop` or `break` can only break out of a loop.",
                        "To exit the program, provide a message like `stop \"Reason\"`, or move `break` inside a loop.",
                        stmt.span,
                    ));
                } else if let Some(lbl) = label {
                    if !self.loop_labels.iter().any(|l| *l == Some(lbl)) {
                        self.diags.push(Diagnostic::error(
                            "E009",
                            "Unknown Loop Label",
                            format!("No enclosing loop with label `{lbl}`."),
                            format!("Label an enclosing loop with `{lbl}: each ...:` or `{lbl}: repeat ...:`."),
                            stmt.span,
                        ));
                    }
                }
            }

            StmtKind::Skip { label } => {
                if self.in_defer {
                    self.diags.push(Diagnostic::error(
                        "E019",
                        "Control Flow Not Allowed in `defer`/`errdefer`",
                        "`skip` cannot jump out of a `defer` or `errdefer` block.",
                        "Keep cleanup blocks linear without `return`, `break`, or `skip`.",
                        stmt.span,
                    ));
                    return;
                }
                if self.loop_depth == 0 {
                    self.diags.push(Diagnostic::error(
                        "E009",
                        "Loop Control Outside `each` Loop",
                        "`skip` / `continue` can only skip iterations inside a loop.",
                        "Move `skip` inside a loop, or use `or skip` on a risky operation.",
                        stmt.span,
                    ));
                } else if let Some(lbl) = label {
                    if !self.loop_labels.iter().any(|l| *l == Some(lbl)) {
                        self.diags.push(Diagnostic::error(
                            "E009",
                            "Unknown Loop Label",
                            format!("No enclosing loop with label `{lbl}`."),
                            format!("Label an enclosing loop with `{lbl}: each ...:` or `{lbl}: repeat ...:`."),
                            stmt.span,
                        ));
                    }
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
                label,
                idx_var,
                item,
                item_span,
                list,
                list_span,
                body,
            } => {
                self.clear_unread_writes();
                let (item_ty, list_tainted) = if let Some(list_idx) = self.lookup(list) {
                    self.mark_sym_read(list_idx);
                    self.sym_each_reads[list_idx] += 1;
                    let (list_ty, tainted) =
                        (self.symbols[list_idx].ty, self.symbols[list_idx].tainted);
                    match list_ty {
                        Type::List(Some(et)) => (et.to_type(), tainted),
                        Type::MapText | Type::MapNumber => (Type::Text, tainted),
                        Type::Slice | Type::Text => (Type::Slice, tainted),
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
                                format!("`each` requires a LIST, MAP, TEXT, or SLICE to iterate over, but `{list}` is {other}."),
                                "Pass a LIST, MAP, TEXT, or SLICE variable after `in`.",
                                list_span,
                            ));
                            return;
                        }
                    }
                } else if list == "args" {
                    (Type::Text, true)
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
                if let Some((idx_name, idx_span)) = idx_var {
                    self.declare(Symbol {
                        name: idx_name,
                        ty: Type::Number,
                        mutable: false,
                        tainted: false,
                        scope: self.current_scope_label.clone(),
                        span: idx_span,
                    });
                }
                self.declare(Symbol {
                    name: item,
                    ty: item_ty,
                    mutable: false,
                    tainted: list_tainted,
                    scope: self.current_scope_label.clone(),
                    span: item_span,
                });
                self.loop_depth += 1;
                self.loop_labels.push(label);
                self.check_block(&body, next_depth);
                self.loop_labels.pop();
                self.loop_depth -= 1;
                self.pop_scope();
            }

            StmtKind::EachRange {
                label,
                var,
                var_span,
                start,
                end,
                body,
            } => {
                self.clear_unread_writes();
                let start_eval = self.check_expr(start);
                if let Some(ty) = start_eval.ty {
                    if ty != Type::Number {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Range start in `each` must be NUMBER, found {ty}."),
                            "Provide a NUMBER start expression, e.g. `each i in 0..10:`.",
                            self.program.expr(start).span,
                        ));
                    }
                }
                let end_eval = self.check_expr(end);
                if let Some(ty) = end_eval.ty {
                    if ty != Type::Number {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Range end in `each` must be NUMBER, found {ty}."),
                            "Provide a NUMBER end expression, e.g. `each i in 0..10:`.",
                            self.program.expr(end).span,
                        ));
                    }
                }
                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "Loop");

                self.push_scope();
                self.declare(Symbol {
                    name: var,
                    ty: Type::Number,
                    mutable: false,
                    tainted: start_eval.tainted || end_eval.tainted,
                    scope: self.current_scope_label.clone(),
                    span: var_span,
                });
                self.loop_depth += 1;
                self.loop_labels.push(label);
                self.check_block(&body, next_depth);
                self.loop_labels.pop();
                self.loop_depth -= 1;
                self.pop_scope();
            }

            StmtKind::EachFileLine {
                label,
                item,
                item_span,
                path,
                guard,
                body,
            } => {
                let path_eval = self.check_expr(path);
                if let Some(ty) = path_eval.ty {
                    if ty != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`each ... in file` path must be TEXT, found {ty}."),
                            "Pass a TEXT file path after `file`.",
                            self.program.expr(path).span,
                        ));
                    }
                }
                self.check_guard(&guard, "each ... in file", stmt.span, depth);

                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "Loop");

                self.push_scope();
                // Streamed file lines come from external data and are tainted until validated.
                self.declare(Symbol {
                    name: item,
                    ty: Type::Text,
                    mutable: false,
                    tainted: true,
                    scope: self.current_scope_label.clone(),
                    span: item_span,
                });
                self.loop_depth += 1;
                self.loop_labels.push(label);
                self.check_block(&body, next_depth);
                self.loop_labels.pop();
                self.loop_depth -= 1;
                self.pop_scope();
            }

            StmtKind::Repeat { label, kind, body } => {
                self.clear_unread_writes();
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
                    RepeatKind::While(cond) => {
                        let eval = self.check_expr(cond);
                        if let Some(ty) = eval.ty {
                            if ty != Type::Flag {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!("`repeat while` condition must be FLAG, found {ty}."),
                                    "Provide a boolean FLAG condition, e.g. `repeat while [i] < 5:`.",
                                    self.program.expr(cond).span,
                                ));
                            }
                        }
                    }
                }

                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "Loop");

                self.push_scope();
                self.loop_depth += 1;
                self.loop_labels.push(label);
                self.check_block(&body, next_depth);
                self.loop_labels.pop();
                self.loop_depth -= 1;
                self.pop_scope();
            }

            StmtKind::EachStdinLine {
                label,
                item,
                item_span,
                body,
            } => {
                self.clear_unread_writes();
                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "Loop");

                self.push_scope();
                self.declare(Symbol {
                    name: item,
                    ty: Type::Text,
                    mutable: false,
                    tainted: true,
                    scope: self.current_scope_label.clone(),
                    span: item_span,
                });
                self.loop_depth += 1;
                self.loop_labels.push(label);
                self.check_block(&body, next_depth);
                self.loop_labels.pop();
                self.loop_depth -= 1;
                self.pop_scope();
            }

            StmtKind::Run {
                command,
                target,
                guard,
            } => {
                self.check_shell_command(command, "run", target.is_none());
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
                let sym_idx = self.check_arrow_target(target, target_span, target_ty, true, "read");
                if mode == ReadMode::Lines {
                    self.read_lines_entries.push((sym_idx, stmt.span));
                }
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
                self.check_shell_command(command, "capture", mode == ReadMode::Text);
                self.check_guard(&guard, "capture", stmt.span, depth);
                let target_ty = match mode {
                    ReadMode::Text => Type::Text,
                    ReadMode::Lines => Type::List(Some(ElemType::Text)),
                };
                // Captured command output is external untrusted data.
                self.check_arrow_target(target, target_span, target_ty, true, "capture");
            }

            StmtKind::CaptureExec {
                args,
                target,
                target_span,
                guard,
            } => {
                let args_eval = self.check_expr(args);
                let args_span = self.program.expr(args).span;
                if let ExprKind::List(items) = &self.program.expr(args).kind {
                    if items.is_empty() {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Empty `capture exec` Argument List",
                            "`capture exec` requires at least one command element in its LIST<TEXT>.",
                            "Provide a program and optional arguments, e.g. `capture exec [\"ls\", \"-la\"] into [out] or stop \"Failed\"`.",
                            args_span,
                        ));
                    }
                }
                if let Some(ty) = args_eval.ty {
                    if ty != Type::List(Some(ElemType::Text)) {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`capture exec` requires LIST<TEXT>, found {ty}."),
                            "Pass a LIST<TEXT> such as `[\"echo\", [user_input]]` to `capture exec`.",
                            args_span,
                        ));
                    }
                }
                // Tainted LIST<TEXT> values are explicitly permitted here because execvp bypasses the shell.
                self.check_guard(&guard, "capture exec", stmt.span, depth);
                // Captured command output is external untrusted data.
                self.check_arrow_target(target, target_span, Type::Text, true, "capture exec");
            }

            StmtKind::Arg {
                index,
                target,
                target_span,
                default_val,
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
                if let Some(def_id) = default_val {
                    let def_eval = self.check_expr(def_id);
                    if let Some(dt) = def_eval.ty {
                        if dt != Type::Text {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("`arg` fallback default must be TEXT, found {dt}."),
                                "Provide a TEXT fallback value, e.g. `arg 1 or \"default\" into [mode]`.",
                                self.program.expr(def_id).span,
                            ));
                        }
                    }
                } else {
                    self.check_guard_with_target(&guard, "arg", stmt.span, depth, Some(Type::Text));
                }
                // CLI arguments are external untrusted input even with fallback defaults.
                self.check_arrow_target(target, target_span, Type::Text, true, "arg");
            }

            StmtKind::Task {
                attrs,
                name,
                name_span,
                generics,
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
                if !generics.is_empty() {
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
                let saved_loop_labels = std::mem::take(&mut self.loop_labels);
                let saved_scope_label = std::mem::replace(
                    &mut self.current_scope_label,
                    format!("task {name}"),
                );
                let resolved_return_ty =
                    return_ty.and_then(|rt| self.resolve_type_spec_silent(rt));
                let resolved_params: Vec<(&'src str, Type, Span)> = params
                    .iter()
                    .map(|p| {
                        (
                            p.name,
                            self.resolve_type_spec_silent(p.ty).unwrap_or(Type::Text),
                            p.name_span,
                        )
                    })
                    .collect();
                let saved_task_ret = self.current_task_return.take();
                let saved_task_taint = self.current_task_tainted_return;
                let saved_task_params = std::mem::replace(
                    &mut self.current_task_params,
                    resolved_params.iter().map(|(n, _, _)| *n).collect(),
                );
                let diags_before_task = self.diags.len();
                self.loop_depth = 0;
                self.current_task_return =
                    Some((resolved_return_ty, return_span.unwrap_or(name_span)));
                self.current_task_tainted_return = false;

                for (p_name, p_ty, p_span) in &resolved_params {
                    if self.lookup_in_current_scope(p_name).is_some() {
                        self.diags.push(Diagnostic::error(
                            "E008",
                            "Duplicate Task Parameter",
                            format!("Parameter `{p_name}` is declared multiple times in task `{name}`."),
                            "Give each task parameter a unique name.",
                            *p_span,
                        ));
                    } else {
                        self.declare(Symbol {
                            name: p_name,
                            ty: *p_ty,
                            mutable: false,
                            tainted: false,
                            scope: self.current_scope_label.clone(),
                            span: *p_span,
                        });
                    }
                }

                if attrs.allow_mask != 0 {
                    self.task_allow_masks
                        .insert(self.current_scope_label.clone(), attrs.allow_mask);
                }
                let diag_snap_allow = self.diags.len();
                self.check_block(&body, 1);
                if attrs.allow_mask != 0 {
                    let mut idx = diag_snap_allow;
                    while idx < self.diags.len() {
                        let d = &self.diags[idx];
                        if d.severity == Severity::Warning {
                            if let Some(bit) = crate::ast::parse_allow_warning_bit(d.code) {
                                if (attrs.allow_mask & (1u32 << bit)) != 0 {
                                    self.diags.remove(idx);
                                    continue;
                                }
                            }
                        }
                        idx += 1;
                    }
                }

                if !self.suppress_shadow_warnings {
                    if let Some(rec_span) = has_unconditional_self_call(&self.program, &body, name) {
                        self.diags.push(Diagnostic::warning(
                            "W011",
                            "Unbounded Self-Recursion",
                            format!(
                                "Task `{name}` calls itself unconditionally without a preceding base case (`if`/`match`/`return`)."
                            ),
                            "Add a base-case guard (`if ... return ...`) before the recursive call to prevent stack overflow.",
                            rec_span,
                        ));
                    }
                }

                if resolved_return_ty.is_some()
                    && !block_definitely_returns(&self.program, &body, &self.enums)
                {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Missing Return Statement",
                        format!("Task `{name}` declares a return type but does not return a value on all code paths."),
                        format!("Ensure every path in task `{name}` ends with `return <expr>`."),
                        return_span.unwrap_or(name_span),
                    ));
                }

                let body_tainted_return = self.current_task_tainted_return;
                let task_had_errors = self.diags.len() > diags_before_task;
                let mut sink_mask = 0u64;
                if !task_had_errors && !resolved_params.is_empty() {
                    let sym_snap = self.symbols.len();
                    let diag_snap = self.diags.len();
                    for (idx, _) in resolved_params.iter().enumerate().take(64) {
                        self.scopes = vec![global_consts.clone(), Vec::new()];
                        self.loop_depth = 0;
                        self.suppress_shadow_warnings = true;
                        for (j, (p_name, p_ty, p_span)) in resolved_params.iter().enumerate() {
                            self.declare(Symbol {
                                name: p_name,
                                ty: *p_ty,
                                mutable: false,
                                tainted: j == idx,
                                scope: self.current_scope_label.clone(),
                                span: *p_span,
                            });
                        }
                        if attrs.allow_mask != 0 {
                    self.task_allow_masks
                        .insert(self.current_scope_label.clone(), attrs.allow_mask);
                }
                let diag_snap_allow = self.diags.len();
                self.check_block(&body, 1);
                if attrs.allow_mask != 0 {
                    let mut idx = diag_snap_allow;
                    while idx < self.diags.len() {
                        let d = &self.diags[idx];
                        if d.severity == Severity::Warning {
                            if let Some(bit) = crate::ast::parse_allow_warning_bit(d.code) {
                                if (attrs.allow_mask & (1u32 << bit)) != 0 {
                                    self.diags.remove(idx);
                                    continue;
                                }
                            }
                        }
                        idx += 1;
                    }
                }

                if !self.suppress_shadow_warnings {
                    if let Some(rec_span) = has_unconditional_self_call(&self.program, &body, name) {
                        self.diags.push(Diagnostic::warning(
                            "W011",
                            "Unbounded Self-Recursion",
                            format!(
                                "Task `{name}` calls itself unconditionally without a preceding base case (`if`/`match`/`return`)."
                            ),
                            "Add a base-case guard (`if ... return ...`) before the recursive call to prevent stack overflow.",
                            rec_span,
                        ));
                    }
                }
                        self.suppress_shadow_warnings = false;
                        if self.diags[diag_snap..].iter().any(|d| d.code == "E006") {
                            sink_mask |= 1u64 << idx;
                        }
                        self.diags.truncate(diag_snap);
                        self.symbols.truncate(sym_snap);
                        self.sym_reads.truncate(sym_snap);
                        self.sym_writes.truncate(sym_snap);
                        self.sym_each_reads.truncate(sym_snap);
                        self.last_unread_write.truncate(sym_snap);
                        self.sym_must_close.truncate(sym_snap);
                        self.sym_move_only.truncate(sym_snap);
                        self.sym_moved.truncate(sym_snap);
                        self.sym_init.truncate(sym_snap);
                    }
                }

                if let Some(sig) = self.tasks.iter_mut().find(|t| t.name == name) {
                    sig.returns_tainted_from_body = body_tainted_return;
                    sig.shell_sink_param_mask = sink_mask;
                }

                self.current_task_tainted_return = saved_task_taint;
                self.current_task_params = saved_task_params;
                self.current_task_return = saved_task_ret;
                self.current_scope_label = saved_scope_label;
                self.loop_depth = saved_loop_depth;
                self.loop_labels = saved_loop_labels;
                self.scopes = saved_scopes;
            }

            StmtKind::Enum { name_span, .. } => {
                if depth > 0 {
                    self.diags.push(Diagnostic::error(
                        "E010",
                        "`enum` Must Be Top-Level",
                        "`enum` definitions cannot be nested inside blocks.",
                        "Move this `enum` definition to the top level of the file.",
                        name_span,
                    ));
                }
            }

            StmtKind::Contract { name_span, .. } => {
                if depth > 0 {
                    self.diags.push(Diagnostic::error(
                        "E010",
                        "`contract` Must Be Top-Level",
                        "`contract` definitions cannot be nested inside blocks.",
                        "Move this `contract` definition to the top level of the file.",
                        name_span,
                    ));
                }
            }

            StmtKind::Match { target, arms } => {
                self.clear_unread_writes();
                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "`match` block");
                let target_eval = self.check_expr(target);

                match target_eval.ty {
                    Some(Type::Enum(enum_id)) => {
                        let expected_name = self.enums[enum_id as usize].name.clone();
                        let variant_count = self.enums[enum_id as usize].variants.len();
                        let mut seen = vec![false; variant_count];
                        let mut seen_wildcard = false;
                        let before_init = self.sym_init.clone();
                        let mut arm_inits: Vec<Vec<InitState>> = Vec::new();

                        for arm in arms {
                            if seen_wildcard {
                                self.diags.push(Diagnostic::warning(
                                    "W004",
                                    "Unreachable Match Arm",
                                    "This `match` arm follows the wildcard `_` arm and can never match.",
                                    "Remove this unreachable arm or move it before `_`.",
                                    arm.span,
                                ));
                            }
                            match arm.pattern {
                                MatchPattern::Wildcard(_) => {
                                    seen_wildcard = true;
                                }
                                MatchPattern::EnumVariant {
                                    enum_name,
                                    enum_span,
                                    variant_name,
                                    variant_span,
                                } => {
                                    if enum_name != expected_name {
                                        self.diags.push(Diagnostic::error(
                                            "E001",
                                            "Strict Type Lock Violation",
                                            format!(
                                                "`match` target has enum type `{expected_name}`, cannot match against `{enum_name}`."
                                            ),
                                            format!("Match against `{expected_name}.<VARIANT>` or `_`."),
                                            enum_span,
                                        ));
                                    } else if let Some(v_idx) = self.enums[enum_id as usize]
                                        .variants
                                        .iter()
                                        .position(|v| v == variant_name)
                                    {
                                        if seen[v_idx] {
                                            self.diags.push(Diagnostic::warning(
                                                "W004",
                                                "Duplicate Match Arm",
                                                format!(
                                                    "Variant `{expected_name}.{variant_name}` is already matched above."
                                                ),
                                                "Remove the duplicate match arm.",
                                                variant_span,
                                            ));
                                        }
                                        seen[v_idx] = true;
                                    } else {
                                        self.diags.push(Diagnostic::error(
                                            "E007",
                                            "Undefined Enum Variant",
                                            format!(
                                                "Enum `{expected_name}` has no variant named `{variant_name}`."
                                            ),
                                            format!(
                                                "Available variants: {}.",
                                                self.enums[enum_id as usize].variants.join(", ")
                                            ),
                                            variant_span,
                                        ));
                                    }
                                }
                                MatchPattern::Num { span, .. } | MatchPattern::Text { span, .. } => {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!(
                                            "`match` target has enum type `{expected_name}`, expected `{expected_name}.<VARIANT>` or `_`."
                                        ),
                                        format!("Use `{expected_name}.VARIANT -> ...`."),
                                        span,
                                    ));
                                }
                            }
                            self.sym_init[..before_init.len()].copy_from_slice(&before_init);
                            self.clear_unread_writes();
                            self.push_scope();
                            self.check_block(&arm.body, next_depth);
                            self.pop_scope();
                            if !block_diverges(&self.program, &arm.body, &self.enums) {
                                arm_inits.push(self.sym_init[..before_init.len()].to_vec());
                            }
                        }

                        let is_exhaustive = seen_wildcard || seen.iter().all(|&s| s);
                        if !is_exhaustive {
                            arm_inits.push(before_init.clone());
                        }
                        if arm_inits.is_empty() {
                            for idx in 0..before_init.len() {
                                self.sym_init[idx] = InitState::Init;
                            }
                        } else {
                            for idx in 0..before_init.len() {
                                let mut acc = arm_inits[0][idx];
                                for a in &arm_inits[1..] {
                                    acc = acc.join(a[idx]);
                                }
                                self.sym_init[idx] = acc;
                            }
                        }

                        if !seen_wildcard {
                            let missing: Vec<String> = self.enums[enum_id as usize]
                                .variants
                                .iter()
                                .enumerate()
                                .filter(|(idx, _)| !seen[*idx])
                                .map(|(_, v)| format!("{expected_name}.{v}"))
                                .collect();
                            if !missing.is_empty() {
                                self.diags.push(Diagnostic::error(
                                    "E013",
                                    "Non-Exhaustive `match`",
                                    format!(
                                        "`match` on enum `{expected_name}` does not cover: {}.",
                                        missing.join(", ")
                                    ),
                                    format!(
                                        "Handle the missing variant(s) (`{}`) or add a fallback `_ -> ...` arm.",
                                        missing.join(", ")
                                    ),
                                    stmt.span,
                                ));
                            }
                        }
                    }
                    Some(Type::Number) => {
                        let mut seen_nums: Vec<f64> = Vec::new();
                        let mut seen_wildcard = false;
                        for arm in arms {
                            if seen_wildcard {
                                self.diags.push(Diagnostic::warning(
                                    "W004",
                                    "Unreachable Match Arm",
                                    "This `match` arm follows the wildcard `_` arm and can never match.",
                                    "Remove this unreachable arm or move it before `_`.",
                                    arm.span,
                                ));
                            }
                            match arm.pattern {
                                MatchPattern::Wildcard(_) => {
                                    seen_wildcard = true;
                                }
                                MatchPattern::Num { value, span } => {
                                    if seen_nums.iter().any(|&n| n == value) {
                                        self.diags.push(Diagnostic::warning(
                                            "W004",
                                            "Duplicate Match Arm",
                                            format!("Number `{value}` is already matched above."),
                                            "Remove the duplicate match arm.",
                                            span,
                                        ));
                                    } else {
                                        seen_nums.push(value);
                                    }
                                }
                                MatchPattern::EnumVariant { enum_span, .. } => {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        "`match` target has type NUMBER, cannot match against an enum variant.",
                                        "Use NUMBER literals (`0 -> ...`) or `_ -> ...`.",
                                        enum_span,
                                    ));
                                }
                                MatchPattern::Text { span, .. } => {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        "`match` target has type NUMBER, cannot match against a TEXT pattern.",
                                        "Use NUMBER literals (`0 -> ...`) or `_ -> ...`.",
                                        span,
                                    ));
                                }
                            }
                            self.push_scope();
                            self.check_block(&arm.body, next_depth);
                            self.pop_scope();
                        }
                    }
                    Some(Type::Text) => {
                        let mut seen_texts: Vec<&'src str> = Vec::new();
                        let mut seen_wildcard = false;
                        for arm in arms {
                            if seen_wildcard {
                                self.diags.push(Diagnostic::warning(
                                    "W004",
                                    "Unreachable Match Arm",
                                    "This `match` arm follows the wildcard `_` arm and can never match.",
                                    "Remove this unreachable arm or move it before `_`.",
                                    arm.span,
                                ));
                            }
                            match arm.pattern {
                                MatchPattern::Wildcard(_) => {
                                    seen_wildcard = true;
                                }
                                MatchPattern::Text { value, span } => {
                                    if seen_texts.contains(&value) {
                                        self.diags.push(Diagnostic::warning(
                                            "W004",
                                            "Duplicate Match Arm",
                                            format!("String `\"{value}\"` is already matched above."),
                                            "Remove the duplicate match arm.",
                                            span,
                                        ));
                                    } else {
                                        seen_texts.push(value);
                                    }
                                }
                                MatchPattern::Num { span, .. } => {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        "`match` target has type TEXT, cannot match against a NUMBER pattern.",
                                        "Use TEXT literals (`\"ok\" -> ...`) or `_ -> ...`.",
                                        span,
                                    ));
                                }
                                MatchPattern::EnumVariant { enum_span, .. } => {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        "`match` target has type TEXT, cannot match against an enum variant.",
                                        "Use TEXT literals (`\"ok\" -> ...`) or `_ -> ...`.",
                                        enum_span,
                                    ));
                                }
                            }
                            self.push_scope();
                            self.check_block(&arm.body, next_depth);
                            self.pop_scope();
                        }
                    }
                    Some(other_ty) => {
                        let ty_name = self.fmt_ty(other_ty);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Unsupported Type in `match`",
                            format!("`match` supports `enum`, `NUMBER`, or `TEXT`, found {ty_name}."),
                            "Use `if` / `else` for FLAG values or match on a scalar `enum`, `NUMBER`, or `TEXT`.",
                            self.program.expr(target).span,
                        ));
                        for arm in arms {
                            self.push_scope();
                            self.check_block(&arm.body, next_depth);
                            self.pop_scope();
                        }
                    }
                    None => {
                        for arm in arms {
                            self.push_scope();
                            self.check_block(&arm.body, next_depth);
                            self.pop_scope();
                        }
                    }
                }
            }

            StmtKind::LetElse {
                pattern,
                expr,
                else_body,
            } => {
                let next_depth = depth + 1;
                self.check_depth(next_depth, stmt.span, "`let ... else` block");
                let target_eval = self.check_expr(expr);
                match (target_eval.ty, pattern) {
                    (Some(Type::Enum(enum_id)), MatchPattern::EnumVariant { enum_name, enum_span, variant_name, variant_span }) => {
                        let expected_name = &self.enums[enum_id as usize].name;
                        if enum_name != expected_name {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("`let ... else` target has enum type `{expected_name}`, cannot match `{enum_name}`."),
                                format!("Match against `{expected_name}.<VARIANT>`."),
                                enum_span,
                            ));
                        } else if !self.enums[enum_id as usize].variants.iter().any(|v| v == variant_name) {
                            self.diags.push(Diagnostic::error(
                                "E007",
                                "Undefined Enum Variant",
                                format!("Enum `{expected_name}` has no variant `{variant_name}`."),
                                format!("Check the variants of `{expected_name}`."),
                                variant_span,
                            ));
                        }
                    }
                    (Some(Type::Number), MatchPattern::Num { .. })
                    | (Some(Type::Text), MatchPattern::Text { .. })
                    | (Some(_), MatchPattern::Wildcard(_)) => {}
                    (Some(ty), _) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`let ... else` pattern does not match expression type {ty}."),
                            "Use a pattern matching the expression type (enum variant, number, or string).",
                            stmt.span,
                        ));
                    }
                    (None, _) => {}
                }
                self.push_scope();
                self.check_block(&else_body, next_depth);
                self.pop_scope();
                if !block_diverges(&self.program, &else_body, &self.enums) {
                    self.diags.push(Diagnostic::error(
                        "E015",
                        "Non-Diverging `let ... else` Fallback",
                        "`let ... else` block must diverge and cannot fall through.",
                        "End the `else` block with `return`, `stop`, `exit`, `break`, or `skip`.",
                        stmt.span,
                    ));
                }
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
                    Some(_) => {
                        if !self.suppress_shadow_warnings
                            && task_body_is_pure(
                                &self.program,
                                name,
                                &mut std::collections::HashSet::new(),
                            )
                        {
                            self.diags.push(Diagnostic::warning(
                                "W010",
                                "Dead Pure Call",
                                format!(
                                    "Call to pure task `{name}` as a statement has no side effects and its result is discarded."
                                ),
                                "Assign the result or remove the unused call.",
                                name_span,
                            ));
                        }
                    }
                }
            }

            StmtKind::Call {
                name,
                name_span,
                args,
            } => {
                let _ = self.check_task_call(name, name_span, &args, false, None, Some(stmt_id));
                if !self.suppress_shadow_warnings
                    && !self.in_defer
                    && !is_handle_closer_name(name)
                    && self.tasks.iter().any(|t| t.name == name)
                    && task_body_is_pure(
                        &self.program,
                        name,
                        &mut std::collections::HashSet::new(),
                    )
                {
                    self.diags.push(Diagnostic::warning(
                        "W010",
                        "Dead Pure Call",
                        format!(
                            "Call to pure task `{name}` as a statement has no side effects and its result is discarded."
                        ),
                        format!("Assign the result (e.g. `res: ... = {name}(...)`) or remove the unused call."),
                        name_span,
                    ));
                }
            }

            StmtKind::Return { value } => {
                if self.in_defer {
                    self.diags.push(Diagnostic::error(
                        "E019",
                        "Control Flow Not Allowed in `defer`/`errdefer`",
                        "`return` cannot exit from inside a `defer` or `errdefer` block.",
                        "Keep cleanup blocks linear without `return`, `break`, or `skip`.",
                        stmt.span,
                    ));
                    if let Some(v) = value {
                        self.check_expr(v);
                    }
                    return;
                }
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
                        if let ExprKind::Var(ret_var) = self.program.expr(v).kind {
                            if let Some(sym_idx) = self.lookup(ret_var) {
                                self.sym_must_close[sym_idx] = None;
                            }
                        }
                        self.current_task_tainted_return |= eval.tainted;
                        if exp_ty == Type::Slice && !self.suppress_shadow_warnings {
                            let v_expr = self.program.expr(v);
                            let local_dangling = is_local_dangling_slice_expr(self, v);
                            if local_dangling {
                                self.diags.push(Diagnostic::warning(
                                    "W006",
                                    "Potential Dangling Slice View",
                                    "Returning a `SLICE` backed by a local buffer or interpolated string may outlive local/loop scratch memory.",
                                    "Change the return type to `-> TEXT` or return a `SLICE` passed in as a parameter.",
                                    v_expr.span,
                                ));
                            }
                        }
                        if let Some(got_ty) = eval.ty {
                            let slice_from_text = exp_ty == Type::Slice && got_ty == Type::Text;
                            if got_ty != exp_ty && !slice_from_text {
                                let exp_str = self.fmt_ty(exp_ty);
                                let got_str = self.fmt_ty(got_ty);
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Return Type Mismatch",
                                    format!("Task expects return type {exp_str}, but `return` evaluated to {got_str}."),
                                    format!("Return a {exp_str} expression or update the task's `-> {got_str}` annotation."),
                                    self.program.expr(v).span,
                                ));
                            }
                        }
                    }
                }
            }

            StmtKind::Defer { body } | StmtKind::ErrDefer { body } => {
                let prev_defer = self.in_defer;
                self.in_defer = true;
                self.check_block(&body, depth);
                self.in_defer = prev_defer;
            }

            StmtKind::StaticAssert {
                cond,
                msg,
                msg_span,
            } => {
                self.check_const_expr(cond);
                let eval = self.check_expr(cond);
                if let Some(ty) = eval.ty {
                    if ty != Type::Flag {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`static_assert` condition must be FLAG, found {ty}."),
                            "Provide a boolean FLAG condition, e.g. `static_assert [MAX_POOL] > 0, \"...\"`.",
                            self.program.expr(cond).span,
                        ));
                        return;
                    }
                }
                if let Some(ConstVal::Flag(false)) =
                    self.eval_const_expr(cond, &mut std::collections::HashSet::new())
                {
                    self.diags.push(Diagnostic::error(
                        "E016",
                        "Static Assertion Failed",
                        format!("`static_assert` failed: {msg}"),
                        "Fix the compile-time constant expression or assertion condition.",
                        msg_span,
                    ));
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
                default_val,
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
                if let Some(def_id) = default_val {
                    let def_eval = self.check_expr(def_id);
                    if let Some(dt) = def_eval.ty {
                        if dt != Type::Text {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("`env` fallback default must be TEXT, found {dt}."),
                                "Provide a TEXT fallback value, e.g. `env \"EDITOR\" or \"nvim\" into [editor]`.",
                                self.program.expr(def_id).span,
                            ));
                        }
                    }
                } else {
                    self.check_guard_with_target(&guard, "env", stmt.span, depth, Some(Type::Text));
                }
                // Environment variables are external untrusted input even with fallback defaults.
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
                        format!("Cannot modify `{map}` via `set` because maps are immutable by default. (Universal concept: immutable bindings by default prevent accidental state bugs, like `let` in Rust or `const` in JS.)"),
                        format!("Change the declaration to `mut {map}: map of ...`."),
                        map_span,
                    ));
                    return;
                }
                if let Some(w) = self.sym_writes.get_mut(sym_idx) {
                    *w += 1;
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
                        format!("Cannot remove from `{map}` because maps are immutable by default. (Universal concept: immutable bindings by default prevent accidental state bugs, like `let` in Rust or `const` in JS.)"),
                        format!("Change the declaration to `mut {map}: map of ...`."),
                        map_span,
                    ));
                    return;
                }
                if let Some(w) = self.sym_writes.get_mut(sym_idx) {
                    *w += 1;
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
                let Some(sym_idx) = self.lookup(map) else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Variable",
                        format!("Variable `{map}` has not been declared yet."),
                        format!("Declare `{map}` before reading from it."),
                        map_span,
                    ));
                    return;
                };
                self.mark_sym_read(sym_idx);
                let sym_ty = self.symbols[sym_idx].ty;
                let sym_tainted = self.symbols[sym_idx].tainted;
                let key_eval = self.check_expr(key);
                let (val_ty, container_tainted) = match sym_ty {
                    Type::MapText => {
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
                        (Type::Text, sym_tainted)
                    }
                    Type::MapNumber => {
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
                        (Type::Number, sym_tainted)
                    }
                    Type::List(elem_opt) => {
                        if let Some(kt) = key_eval.ty {
                            if kt != Type::Number {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!("List index in `get` must be NUMBER, found {kt}."),
                                    "Pass a numeric index inside `get [list][idx]`.",
                                    self.program.expr(key).span,
                                ));
                            }
                        }
                        let Some(elem) = elem_opt else {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                "Cannot index into an empty untyped list `[]`.",
                                "Populate the list with typed items before indexing with `get`.",
                                map_span,
                            ));
                            return;
                        };
                        (elem.to_type(), sym_tainted)
                    }
                    other => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`get` requires a MAP or LIST variable, but `{map}` is {other}."),
                            "Pass a MAP or LIST variable to `get`.",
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
                        container_tainted || def_eval.tainted,
                        "get",
                    );
                } else {
                    self.check_guard_with_target(&guard, "get", stmt.span, depth, Some(val_ty));
                    self.check_arrow_target(target, target_span, val_ty, container_tainted, "get");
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

            StmtKind::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            } => {
                let t_eval = self.check_expr(text);
                let s_eval = self.check_expr(sep);
                if let Some(tt) = t_eval.ty {
                    if tt != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`split` input must be TEXT, found {tt}."),
                            "Pass a TEXT value to `split`.",
                            self.program.expr(text).span,
                        ));
                    }
                }
                if let Some(st) = s_eval.ty {
                    if st != Type::Text {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`split` delimiter must be TEXT, found {st}."),
                            "Pass a TEXT delimiter after `by`, e.g. `by \"\\t\"`.",
                            self.program.expr(sep).span,
                        ));
                    }
                }
                self.check_guard(&guard, "split", stmt.span, depth);
                let tainted = t_eval.tainted || s_eval.tainted;
                for (t_name, t_span) in targets {
                    self.check_arrow_target(t_name, t_span, Type::Text, tainted, "split");
                }
            }

            StmtKind::Test {
                name,
                name_span,
                body,
            } => {
                if depth > 0 {
                    self.diags.push(Diagnostic::error(
                        "E010",
                        "`test` Block Must Be Top-Level",
                        "`test` blocks cannot be nested inside `if`, `each`, `task`, or another `test`.",
                        "Move this `test \"...\":` block to the top level of the file.",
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
                    std::mem::replace(&mut self.scopes, vec![global_consts, Vec::new()]);
                let saved_loop_depth = self.loop_depth;
                let saved_loop_labels = std::mem::take(&mut self.loop_labels);
                let saved_scope_label = std::mem::replace(
                    &mut self.current_scope_label,
                    format!("test \"{name}\""),
                );
                let saved_in_test = self.in_test_block;
                self.loop_depth = 0;
                self.in_test_block = true;
                self.check_block(&body, 1);

                if !self.suppress_shadow_warnings {
                    if let Some(rec_span) = has_unconditional_self_call(&self.program, &body, name) {
                        self.diags.push(Diagnostic::warning(
                            "W011",
                            "Unbounded Self-Recursion",
                            format!(
                                "Task `{name}` calls itself unconditionally without a preceding base case (`if`/`match`/`return`)."
                            ),
                            "Add a base-case guard (`if ... return ...`) before the recursive call to prevent stack overflow.",
                            rec_span,
                        ));
                    }
                }
                self.in_test_block = saved_in_test;
                self.current_scope_label = saved_scope_label;
                self.loop_depth = saved_loop_depth;
                self.loop_labels = saved_loop_labels;
                self.scopes = saved_scopes;
            }

            StmtKind::Bench {
                name,
                name_span,
                body,
            } => {
                if depth > 0 {
                    self.diags.push(Diagnostic::error(
                        "E010",
                        "`bench` Must Be Top-Level",
                        "`bench` blocks cannot be nested inside functions, `if`, or loops.",
                        "Move this `bench` block to the top level of the file.",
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
                    std::mem::replace(&mut self.scopes, vec![global_consts, Vec::new()]);
                let saved_loop_depth = self.loop_depth;
                let saved_loop_labels = std::mem::take(&mut self.loop_labels);
                let saved_scope_label = std::mem::replace(
                    &mut self.current_scope_label,
                    format!("bench \"{name}\""),
                );
                self.loop_depth = 0;
                self.check_block(&body, 1);
                self.current_scope_label = saved_scope_label;
                self.loop_depth = saved_loop_depth;
                self.loop_labels = saved_loop_labels;
                self.scopes = saved_scopes;
            }

            StmtKind::Assert { cond, .. } => {
                if !self.in_test_block {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "`assert` Outside `test` Block",
                        "`assert` statements may only be used inside `test \"...\":` blocks.",
                        "Wrap this assertion in a `test \"description\":` block or use `stop \"...\" if not (<cond>)`.",
                        stmt.span,
                    ));
                }
                let eval = self.check_expr(cond);
                if let Some(ty) = eval.ty {
                    if ty != Type::Flag {
                        self.diags.push(Diagnostic::error(
                            "E003",
                            "Boolean Condition Required",
                            format!("`assert` condition must evaluate to FLAG, found {ty}."),
                            "Write a boolean comparison such as `assert call foo(1) is 2` or `assert [x] > 0`.",
                            self.program.expr(cond).span,
                        ));
                    }
                }
            }

            StmtKind::AssertEq {
                actual,
                expected,
                ..
            } => {
                if !self.in_test_block {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "`assert_eq` Outside `test` Block",
                        "`assert_eq` statements may only be used inside `test \"...\":` blocks.",
                        "Wrap this assertion in a `test \"description\":` block.",
                        stmt.span,
                    ));
                }
                let a_eval = self.check_expr(actual);
                let e_eval = self.check_expr(expected);
                if let (Some(at), Some(et)) = (a_eval.ty, e_eval.ty) {
                    let compat = at == et
                        || matches!(
                            (at, et),
                            (Type::Slice, Type::Text) | (Type::Text, Type::Slice)
                        );
                    if !compat {
                        let a_str = self.fmt_ty(at);
                        let e_str = self.fmt_ty(et);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "`assert_eq` Type Mismatch",
                            format!("`assert_eq` expected {e_str}, but got {a_str}."),
                            "Compare values of the same type.",
                            stmt.span,
                        ));
                    }
                }
            }
        }
    }

    fn check_expr(&mut self, expr_id: ExprId) -> ExprEval {
        let expr = self.program.expr(expr_id).clone();
        let eval = match expr.kind {
            ExprKind::Unit => ExprEval {
                ty: Some(Type::Unit),
                tainted: false,
            },
            ExprKind::EmbedAsset {
                path,
                is_str,
                dir_idx,
            } => {
                if path.is_empty() || path.contains('\0') || std::path::Path::new(path).is_absolute() {
                    self.diags.push(Diagnostic::error(
                        "E017",
                        "Invalid Embedded Asset Path",
                        format!("Embedded asset path `{path}` must be a non-empty relative path inside the project."),
                        "Use a relative path like `@embed_str(\"assets/index.html\")`.",
                        expr.span,
                    ));
                    ExprEval {
                        ty: Some(Type::Slice),
                        tainted: false,
                    }
                } else {
                    let root = self
                        .program
                        .project_root
                        .clone()
                        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")));
                    let base_dir = dir_idx
                        .and_then(|i| self.program.embed_dirs.get(i as usize).cloned())
                        .unwrap_or_else(|| root.clone());
                    let canon_root = std::fs::canonicalize(&root).unwrap_or(root);
                    let candidate = base_dir.join(path);
                    match std::fs::canonicalize(&candidate) {
                        Err(e) => {
                            self.diags.push(Diagnostic::error(
                                "E017",
                                "Embedded Asset Not Found",
                                format!("Could not read embedded asset `{path}`: {e}"),
                                "Verify the file exists relative to the `.chs` source file.",
                                expr.span,
                            ));
                        }
                        Ok(canon_cand) if !canon_cand.starts_with(&canon_root) => {
                            self.diags.push(Diagnostic::error(
                                "E017",
                                "Path Traversal Blocked in `@embed`",
                                format!("Embedded asset `{path}` escapes the project root."),
                                "Keep embedded assets inside the project directory.",
                                expr.span,
                            ));
                        }
                        Ok(canon_cand) => match std::fs::read(&canon_cand) {
                            Err(e) => {
                                self.diags.push(Diagnostic::error(
                                    "E017",
                                    "Failed to Read Embedded Asset",
                                    format!("Could not read `{path}`: {e}"),
                                    "Check file permissions.",
                                    expr.span,
                                ));
                            }
                            Ok(bytes) => {
                                if is_str && std::str::from_utf8(&bytes).is_err() {
                                    self.diags.push(Diagnostic::error(
                                        "E017",
                                        "Invalid UTF-8 in `@embed_str`",
                                        format!("Embedded asset `{path}` contains invalid UTF-8 bytes."),
                                        "Use `@embed_bytes(...)` for binary files.",
                                        expr.span,
                                    ));
                                } else {
                                    let asset_id = self.embedded_assets.len() as u32;
                                    self.embedded_assets.push(bytes);
                                    self.embedded_asset_ids.insert(expr_id.0, asset_id);
                                }
                            }
                        },
                    }
                    ExprEval {
                        ty: Some(Type::Slice),
                        tainted: false,
                    }
                }
            }
            ExprKind::Str { parts, .. } => {
                let mut tainted = false;
                for part in parts {
                    if let InterpPart::Var(name, _) = part {
                        if let Some(sym_idx) = self.lookup(name) {
                            self.check_definite_init(sym_idx, expr.span);
                            self.check_not_moved(sym_idx, expr.span);
                            self.mark_sym_read(sym_idx);
                            tainted |= self.symbols[sym_idx].tainted;
                        } else if name == "args" {
                            tainted = true;
                        }
                    }
                }
                ExprEval {
                    ty: Some(Type::Text),
                    tainted,
                }
            }
            ExprKind::FStr { parts, .. } => {
                let mut tainted = false;
                for part in parts {
                    if let crate::ast::FStrPart::Expr(eid) = part {
                        let sub = self.check_expr(eid);
                        tainted |= sub.tainted;
                        if let Some(ty) = sub.ty {
                            if !matches!(
                                ty,
                                Type::Text | Type::Number | Type::Flag | Type::Slice | Type::Enum(_)
                            ) {
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Strict Type Lock Violation",
                                    format!("Cannot format {ty} inside `f\"...\"` interpolation."),
                                    "Interpolate TEXT, NUMBER, FLAG, SLICE, or ENUM values.",
                                    self.program.expr(eid).span,
                                ));
                            }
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
            ExprKind::EnumVariant {
                enum_name,
                enum_span,
                variant_name,
                variant_span,
            } => {
                if let Some((enum_id, def)) = self
                    .enums
                    .iter()
                    .enumerate()
                    .find(|(_, e)| e.name == enum_name)
                {
                    if def.variants.iter().any(|v| v == variant_name) {
                        ExprEval {
                            ty: Some(Type::Enum(enum_id as u16)),
                            tainted: false,
                        }
                    } else {
                        self.diags.push(Diagnostic::error(
                            "E007",
                            "Undefined Enum Variant",
                            format!("Enum `{enum_name}` has no variant named `{variant_name}`."),
                            format!("Available variants: {}.", def.variants.join(", ")),
                            variant_span,
                        ));
                        ExprEval {
                            ty: None,
                            tainted: false,
                        }
                    }
                } else {
                    self.diags.push(Diagnostic::error(
                        "E007",
                        "Undefined Enum",
                        format!("Enum `{enum_name}` has not been defined."),
                        format!("Define `enum {enum_name}:` at the top level."),
                        enum_span,
                    ));
                    ExprEval {
                        ty: None,
                        tainted: false,
                    }
                }
            }
            ExprKind::ResultOk(inner_id) => {
                let inner = self.check_expr(inner_id);
                let ok_scalar = inner.ty.and_then(crate::ast::ScalarType::from_type);
                let err_scalar = match self.current_task_return {
                    Some((Some(Type::Result { err, .. }), _)) => err,
                    _ => crate::ast::ScalarType::Text,
                };
                if let (Some(ty), None) = (inner.ty, ok_scalar) {
                    let s = self.fmt_ty(ty);
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Unsupported `Ok(...)` Inner Type",
                        format!("`Result<T, E>` does not support `{s}` as `Ok` value."),
                        "Use `TEXT`, `NUMBER`, `FLAG`, `SLICE`, `()`, or an `enum` inside `Ok(...)`.",
                        expr.span,
                    ));
                    ExprEval {
                        ty: None,
                        tainted: inner.tainted,
                    }
                } else {
                    ExprEval {
                        ty: ok_scalar.map(|ok| Type::Result { ok, err: err_scalar }),
                        tainted: inner.tainted,
                    }
                }
            }
            ExprKind::ResultErr(inner_id) => {
                let inner = self.check_expr(inner_id);
                let err_scalar = inner.ty.and_then(crate::ast::ScalarType::from_type);
                let ok_scalar = match self.current_task_return {
                    Some((Some(Type::Result { ok, .. }), _)) => ok,
                    _ => crate::ast::ScalarType::Unit,
                };
                if let (Some(ty), None) = (inner.ty, err_scalar) {
                    let s = self.fmt_ty(ty);
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Unsupported `Err(...)` Inner Type",
                        format!("`Result<T, E>` does not support `{s}` as `Err` value."),
                        "Use `TEXT`, `NUMBER`, `FLAG`, `SLICE`, `()`, or an `enum` inside `Err(...)`.",
                        expr.span,
                    ));
                    ExprEval {
                        ty: None,
                        tainted: inner.tainted,
                    }
                } else {
                    ExprEval {
                        ty: err_scalar.map(|err| Type::Result { ok: ok_scalar, err }),
                        tainted: inner.tainted,
                    }
                }
            }
            ExprKind::ResultIsOk(inner_id) => {
                let inner = self.check_expr(inner_id);
                if let Some(ty) = inner.ty {
                    if !matches!(ty, Type::Result { .. }) {
                        let s = self.fmt_ty(ty);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "`.is_ok()` Requires `Result<T, E>`",
                            format!("Cannot call `.is_ok()` on `{s}`."),
                            "Call `.is_ok()` only on a `Result<T, E>` value.",
                            expr.span,
                        ));
                    }
                }
                ExprEval {
                    ty: Some(Type::Flag),
                    tainted: inner.tainted,
                }
            }
            ExprKind::MapErr {
                expr: inner_id,
                mapper,
                mapper_span,
            } => {
                let inner = self.check_expr(inner_id);
                let Some(Type::Result { ok, err }) = inner.ty else {
                    if let Some(ty) = inner.ty {
                        let s = self.fmt_ty(ty);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "`.map_err(...)` Requires `Result<T, E>`",
                            format!("Cannot call `.map_err(...)` on `{s}`."),
                            "Call `.map_err(...)` on a `Result<T, E>` expression.",
                            expr.span,
                        ));
                    }
                    return ExprEval {
                        ty: None,
                        tainted: inner.tainted,
                    };
                };
                match mapper {
                    crate::ast::MapErrTarget::EnumVariant {
                        enum_name,
                        variant_name,
                    } => {
                        if let Some((eid, def)) = self
                            .enums
                            .iter()
                            .enumerate()
                            .find(|(_, e)| e.name == enum_name)
                        {
                            if def.variants.iter().any(|v| v == variant_name) {
                                ExprEval {
                                    ty: Some(Type::Result {
                                        ok,
                                        err: crate::ast::ScalarType::Enum(eid as u16),
                                    }),
                                    tainted: inner.tainted,
                                }
                            } else {
                                self.diags.push(Diagnostic::error(
                                    "E007",
                                    "Undefined Enum Variant",
                                    format!(
                                        "Enum `{enum_name}` has no variant `{variant_name}`."
                                    ),
                                    format!("Available variants: {}.", def.variants.join(", ")),
                                    mapper_span,
                                ));
                                ExprEval {
                                    ty: None,
                                    tainted: inner.tainted,
                                }
                            }
                        } else {
                            self.diags.push(Diagnostic::error(
                                "E007",
                                "Undefined Enum",
                                format!("Enum `{enum_name}` is not defined."),
                                format!("Define `enum {enum_name}:` at top level."),
                                mapper_span,
                            ));
                            ExprEval {
                                ty: None,
                                tainted: inner.tainted,
                            }
                        }
                    }
                    crate::ast::MapErrTarget::TaskName(tname) => {
                        if let Some(sig) = self.tasks.iter().find(|t| t.name == tname) {
                            let expected_in = err.to_type();
                            let ok_sig = sig.params.len() == 1
                                && sig.params[0].1 == expected_in
                                && sig
                                    .return_ty
                                    .and_then(crate::ast::ScalarType::from_type)
                                    .is_some();
                            if !ok_sig {
                                let in_s = self.fmt_ty(expected_in);
                                self.diags.push(Diagnostic::error(
                                    "E001",
                                    "Incompatible `map_err` Task Signature",
                                    format!(
                                        "Task `{tname}` must accept `({in_s})` and return a scalar/enum error type."
                                    ),
                                    format!("Define `task {tname}(err: {in_s}) -> NewErr:`."),
                                    mapper_span,
                                ));
                                ExprEval {
                                    ty: None,
                                    tainted: inner.tainted,
                                }
                            } else {
                                let new_err = sig
                                    .return_ty
                                    .and_then(crate::ast::ScalarType::from_type)
                                    .unwrap();
                                ExprEval {
                                    ty: Some(Type::Result { ok, err: new_err }),
                                    tainted: inner.tainted || sig.returns_tainted_from_body,
                                }
                            }
                        } else {
                            self.diags.push(Diagnostic::error(
                                "E007",
                                "Undefined `map_err` Task",
                                format!("Task `{tname}` is not defined."),
                                format!("Define `task {tname}(...)` or pass `Enum.Variant`."),
                                mapper_span,
                            ));
                            ExprEval {
                                ty: None,
                                tainted: inner.tainted,
                            }
                        }
                    }
                }
            }
            ExprKind::Try(inner_id) => {
                let inner = self.check_expr(inner_id);
                let Some(Type::Result { ok, err }) = inner.ty else {
                    if let Some(ty) = inner.ty {
                        let s = self.fmt_ty(ty);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Operator `?` Requires `Result<T, E>`",
                            format!("Cannot apply `?` to `{s}`."),
                            "Use `?` only on a `Result<T, E>` expression.",
                            expr.span,
                        ));
                    }
                    return ExprEval {
                        ty: None,
                        tainted: inner.tainted,
                    };
                };
                match self.current_task_return {
                    Some((Some(Type::Result { err: fn_err, .. }), _)) => {
                        if err != fn_err {
                            let got_e = self.fmt_ty(err.to_type());
                            let exp_e = self.fmt_ty(fn_err.to_type());
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Incompatible `?` Error Type",
                                format!(
                                    "Cannot propagate error of type `{got_e}` into task returning `{exp_e}`."
                                ),
                                "Convert the error first with `.map_err(...)` before `?`.",
                                expr.span,
                            ));
                        }
                    }
                    _ => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Operator `?` Requires `Result` Return Type",
                            "The `?` operator can only be used inside a `task` returning `Result<T, E>`.",
                            "Update the enclosing `task` signature to `-> Result<T, E>`.",
                            expr.span,
                        ));
                    }
                }
                ExprEval {
                    ty: Some(ok.to_type()),
                    tainted: inner.tainted,
                }
            }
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
            ExprKind::SliceRange { target, start, end } => {
                let t_eval = self.check_expr(target);
                let ok_t = match t_eval.ty {
                    Some(Type::Text | Type::Slice) => true,
                    Some(other) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Slice range `[..]` requires TEXT or SLICE, found {other}."),
                            "Slice a TEXT or SLICE expression, e.g. `s[0..5]`.",
                            self.program.expr(target).span,
                        ));
                        false
                    }
                    None => false,
                };
                let mut ok_bounds = true;
                for bound in [start, end].into_iter().flatten() {
                    let b_eval = self.check_expr(bound);
                    match b_eval.ty {
                        Some(Type::Number) => {}
                        Some(other) => {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("Slice range bound must be NUMBER, found {other}."),
                                "Use a numeric index for slice bounds, e.g. `s[0..5]`.",
                                self.program.expr(bound).span,
                            ));
                            ok_bounds = false;
                        }
                        None => ok_bounds = false,
                    }
                }
                ExprEval {
                    ty: if ok_t && ok_bounds {
                        Some(Type::Slice)
                    } else {
                        None
                    },
                    tainted: t_eval.tainted,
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
                    self.check_definite_init(sym_idx, expr.span);
                    self.check_not_moved(sym_idx, expr.span);
                    self.mark_sym_read(sym_idx);
                    let sym = &self.symbols[sym_idx];
                    ExprEval {
                        ty: Some(sym.ty),
                        tainted: sym.tainted,
                    }
                } else if name == "args" {
                    ExprEval {
                        ty: Some(Type::List(Some(ElemType::Text))),
                        tainted: true,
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
                    (UnaryOp::Neg, Some(Type::Number)) | (UnaryOp::BitNot, Some(Type::Number)) => {
                        ExprEval {
                            ty: Some(Type::Number),
                            tainted: inner.tainted,
                        }
                    }
                    (UnaryOp::Neg, Some(other)) | (UnaryOp::BitNot, Some(other)) => {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("Unary `-` / `~` requires NUMBER, found {other}."),
                            "Apply `-` or `~` only to NUMBER values.",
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
                    (UnaryOp::Trim | UnaryOp::Lower | UnaryOp::Upper, Some(Type::Text)) => {
                        ExprEval {
                            ty: Some(Type::Text),
                            tainted: inner.tainted,
                        }
                    }
                    (op @ (UnaryOp::Trim | UnaryOp::Lower | UnaryOp::Upper), Some(other)) => {
                        let fn_name = match op {
                            UnaryOp::Trim => "trim",
                            UnaryOp::Lower => "lower",
                            UnaryOp::Upper => "upper",
                            _ => unreachable!(),
                        };
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`{fn_name}` requires TEXT, found {other}."),
                            format!("Apply `{fn_name}` only to TEXT values."),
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
                    Some(
                        Type::Text | Type::Slice | Type::List(_) | Type::MapText | Type::MapNumber,
                    ) => {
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
                    Some(Type::Slice | Type::List(_) | Type::MapText | Type::MapNumber) => {
                        ExprEval {
                            ty: Some(Type::Number),
                            tainted: inner.tainted,
                        }
                    }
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
            } => self.check_task_call(name, name_span, &args, true, Some(expr_id), None),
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
                            BinOp::BitAnd
                            | BinOp::BitOr
                            | BinOp::BitXor
                            | BinOp::Shl
                            | BinOp::Shr => {
                                if lt == Type::Number && rt == Type::Number {
                                    Some(Type::Number)
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("Bitwise operator requires NUMBER on both sides, found {lt} and {rt}."),
                                        "Apply `&`, `|`, `^`, `<<`, `>>` only to NUMBER values.",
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
                                            | (Type::Slice, Type::Text)
                                            | (Type::Text, Type::Slice)
                                    );
                                if same_or_empty_list {
                                    if lt == Type::Number && rt == Type::Number && !self.suppress_shadow_warnings {
                                        let is_exact_int_lit = |eid: ExprId| matches!(
                                            self.program.expr(eid).kind,
                                            ExprKind::Num { value, .. }
                                                if value.is_finite()
                                                    && value.fract() == 0.0
                                                    && value.abs() <= 9_007_199_254_740_992.0
                                        );
                                        if !(is_exact_int_lit(lhs) || is_exact_int_lit(rhs)) {
                                            self.diags.push(Diagnostic::warning(
                                                "W014",
                                                "Direct Float Equality Comparison",
                                                "Direct `==` / `!=` comparison on `NUMBER` (IEEE-754 double) can fail due to rounding precision.",
                                                "Use a tolerance check like `([a] - [b]) < 0.000001 and ([b] - [a]) < 0.000001` for floating-point values.",
                                                expr.span,
                                            ));
                                        }
                                    }
                                    Some(Type::Flag)
                                } else {
                                    let lt_str = self.fmt_ty(lt);
                                    let rt_str = self.fmt_ty(rt);
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("Cannot compare {lt_str} with {rt_str}; Chant forbids implicit coercion."),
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
                                if matches!(lt, Type::Text | Type::Slice)
                                    && matches!(rt, Type::Text | Type::Slice)
                                {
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
                            BinOp::Matches => {
                                if lt == Type::Text && rt == Type::Text {
                                    if let ExprKind::Str { parts, .. } = &self.program.expr(rhs).kind {
                                        if parts.iter().all(|p| matches!(p, InterpPart::Lit(_))) {
                                            let mut pat = String::new();
                                            for p in parts {
                                                if let InterpPart::Lit(lit) = p {
                                                    pat.push_str(&crate::ir::unescape_chant_str(lit));
                                                }
                                            }
                                            if let Err(reason) = validate_posix_ere(&pat) {
                                                self.diags.push(Diagnostic::error(
                                                    "E012",
                                                    "Invalid Regular Expression Pattern",
                                                    format!("Invalid POSIX ERE pattern `{pat}`: {reason}."),
                                                    "Fix the POSIX Extended Regular Expression syntax (check brackets `[...]`, groups `(...)`, or `{m,n}` bounds).",
                                                    self.program.expr(rhs).span,
                                                ));
                                            }
                                        }
                                    }
                                    Some(Type::Flag)
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Strict Type Lock Violation",
                                        format!("`matches` requires TEXT on both sides, found {lt} and {rt}."),
                                        "Compare a TEXT value with a TEXT regex pattern, e.g. `[line] matches \"^[0-9]+\"`.",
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

    fn check_builtin_sys_call(
        &mut self,
        name: &'src str,
        name_span: Span,
        arg_evals: &[(ExprId, ExprEval)],
        any_tainted: bool,
    ) -> Option<ExprEval> {
        use crate::ast::{ElemType, ScalarType};
        let res_text = Type::Result {
            ok: ScalarType::Text,
            err: ScalarType::Text,
        };
        let res_num = Type::Result {
            ok: ScalarType::Number,
            err: ScalarType::Text,
        };
        let res_unit = Type::Result {
            ok: ScalarType::Unit,
            err: ScalarType::Text,
        };
        let check_arg_ty = |this: &mut Self, idx: usize, expected: Type| {
            if let Some((eid, ev)) = arg_evals.get(idx) {
                if let Some(got) = ev.ty {
                    let ok = got == expected
                        || (expected == Type::Text && got == Type::Slice);
                    if !ok {
                        let exp_s = this.fmt_ty(expected);
                        let got_s = this.fmt_ty(got);
                        this.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`{name}` argument #{} expects {exp_s}, found {got_s}.", idx + 1),
                            format!("Pass a {exp_s} value."),
                            this.program.expr(*eid).span,
                        ));
                    }
                }
            }
        };
        let check_argc = |this: &mut Self, expected: usize| -> bool {
            if arg_evals.len() != expected {
                this.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`{name}` expects {expected} argument(s), got {}.", arg_evals.len()),
                    format!("Call `{name}` with {expected} argument(s)."),
                    name_span,
                ));
                false
            } else {
                true
            }
        };

        let ret_ty = match name {
            "cmd_run" => {
                if check_argc(self, 3) {
                    check_arg_ty(self, 0, Type::List(Some(ElemType::Text)));
                    check_arg_ty(self, 1, Type::Text);
                    check_arg_ty(self, 2, Type::Number);
                }
                res_text
            }
            "cmd_last_exit" => {
                check_argc(self, 0);
                Type::Number
            }
            "cmd_last_stderr" => {
                check_argc(self, 0);
                Type::Text
            }
            "cmd_stream" => {
                if check_argc(self, 2) {
                    check_arg_ty(self, 0, Type::List(Some(ElemType::Text)));
                    check_arg_ty(self, 1, Type::Text);
                }
                res_num
            }
            "which" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                res_text
            }
            "path_join" => {
                if check_argc(self, 2) {
                    check_arg_ty(self, 0, Type::Text);
                    check_arg_ty(self, 1, Type::Text);
                }
                Type::Text
            }
            "path_parent" | "path_filename" | "path_stem" | "path_ext" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                Type::Text
            }
            "fs_mkdir_all" | "fs_remove" | "fs_remove_all" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                res_unit
            }
            "fs_rename" => {
                if check_argc(self, 2) {
                    check_arg_ty(self, 0, Type::Text);
                    check_arg_ty(self, 1, Type::Text);
                }
                res_unit
            }
            "fs_stat" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                res_text
            }
            "fs_size" | "fs_mtime" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                res_num
            }
            "fs_is_dir" | "fs_is_file" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                Type::Flag
            }
            "fs_glob" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                Type::List(Some(ElemType::Text))
            }
            "regex_captures" => {
                if check_argc(self, 2) {
                    check_arg_ty(self, 0, Type::Text);
                    check_arg_ty(self, 1, Type::Text);
                    if let ExprKind::Str { parts, .. } = &self.program.expr(arg_evals[1].0).kind {
                        if parts.iter().all(|p| matches!(p, InterpPart::Lit(_))) {
                            let pat: String = parts
                                .iter()
                                .filter_map(|p| match p {
                                    InterpPart::Lit(s) => Some(*s),
                                    _ => None,
                                })
                                .collect();
                            if let Err(reason) = validate_posix_ere(&pat) {
                                self.diags.push(Diagnostic::error(
                                    "E012",
                                    "Invalid Regex Pattern",
                                    format!("Regex `{pat}` is not valid POSIX ERE: {reason}."),
                                    "Fix the POSIX Extended Regular Expression syntax.",
                                    self.program.expr(arg_evals[1].0).span,
                                ));
                            }
                        }
                    }
                }
                Type::List(Some(ElemType::Text))
            }
            "regex_replace" | "regex_replace_all" => {
                if check_argc(self, 3) {
                    check_arg_ty(self, 0, Type::Text);
                    check_arg_ty(self, 1, Type::Text);
                    check_arg_ty(self, 2, Type::Text);
                    if let ExprKind::Str { parts, .. } = &self.program.expr(arg_evals[1].0).kind {
                        if parts.iter().all(|p| matches!(p, InterpPart::Lit(_))) {
                            let pat: String = parts
                                .iter()
                                .filter_map(|p| match p {
                                    InterpPart::Lit(s) => Some(*s),
                                    _ => None,
                                })
                                .collect();
                            if let Err(reason) = validate_posix_ere(&pat) {
                                self.diags.push(Diagnostic::error(
                                    "E012",
                                    "Invalid Regex Pattern",
                                    format!("Regex `{pat}` is not valid POSIX ERE: {reason}."),
                                    "Fix the POSIX Extended Regular Expression syntax.",
                                    self.program.expr(arg_evals[1].0).span,
                                ));
                            }
                        }
                    }
                }
                Type::Text
            }
            "env_get" => {
                if check_argc(self, 1) {
                    check_arg_ty(self, 0, Type::Text);
                }
                res_text
            }
            "env_set" => {
                if check_argc(self, 2) {
                    check_arg_ty(self, 0, Type::Text);
                    check_arg_ty(self, 1, Type::Text);
                }
                res_unit
            }
            "read_stdin_line" => {
                check_argc(self, 0);
                res_text
            }
            "signal_trap" | "on_signal_check" => {
                check_argc(self, 0);
                Type::Unit
            }
            "signal_interrupted" => {
                check_argc(self, 0);
                Type::Flag
            }
            _ => return None,
        };

        let tainted = any_tainted
            || matches!(
                name,
                "cmd_run" | "cmd_last_stderr" | "env_get" | "read_stdin_line" | "fs_glob"
            );
        Some(ExprEval {
            ty: Some(ret_ty),
            tainted,
        })
    }

    fn check_task_call(
        &mut self,
        name: &'src str,
        name_span: Span,
        args: &[ExprId],
        expect_value: bool,
        call_expr_id: Option<ExprId>,
        call_stmt_id: Option<StmtId>,
    ) -> ExprEval {
        let mut arg_evals = Vec::with_capacity(args.len());
        let mut any_tainted = false;
        for &arg_id in args {
            let ev = self.check_expr(arg_id);
            any_tainted |= ev.tainted;
            arg_evals.push((arg_id, ev));
        }

        if self.loop_depth > 0
            && !self.suppress_shadow_warnings
            && matches!(name, "arena_create" | "chant_bump_create" | "arena_new")
        {
            self.diags.push(Diagnostic::warning(
                "W008",
                "Loop-Invariant Allocation",
                format!("`{name}` allocates a new arena inside a loop body."),
                "Hoist `arena_create(...)` before the loop and reset it per iteration (`arena_reset`).",
                name_span,
            ));
        }

        if name == "buf_writer_new" {
            if arg_evals.len() != 1 {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`buf_writer_new` expects 1 NUMBER fd argument, got {}.", arg_evals.len()),
                    "Call `buf_writer_new(1)` for stdout or `buf_writer_new(2)` for stderr.",
                    name_span,
                ));
            }
            return ExprEval {
                ty: Some(Type::Number),
                tainted: false,
            };
        }

        if name == "buf_writer_write" {
            if arg_evals.len() != 2 {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`buf_writer_write` expects 2 arguments (handle, SLICE), got {}.", arg_evals.len()),
                    "Call `buf_writer_write(w, s)`.",
                    name_span,
                ));
            }
            return ExprEval {
                ty: Some(Type::Flag),
                tainted: any_tainted,
            };
        }

        if name == "buf_writer_flush" {
            if arg_evals.len() != 1 {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`buf_writer_flush` expects 1 handle argument, got {}.", arg_evals.len()),
                    "Call `buf_writer_flush(w)`.",
                    name_span,
                ));
            }
            return ExprEval {
                ty: Some(Type::Flag),
                tainted: false,
            };
        }

        if name == "arena_trim" {
            if !arg_evals.is_empty() {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`arena_trim` expects 0 arguments, got {}.", arg_evals.len()),
                    "Call `call arena_trim()` with no arguments.",
                    name_span,
                ));
            }
            return ExprEval {
                ty: None,
                tainted: false,
            };
        }

        if name == "byte_at" {
            if arg_evals.len() != 2 {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`byte_at` expects 2 arguments (SLICE, NUMBER), got {}.", arg_evals.len()),
                    "Call `byte_at(slice, index)`.",
                    name_span,
                ));
            } else {
                if let Some(ty0) = arg_evals[0].1.ty {
                    if ty0 != Type::Slice && ty0 != Type::Text {
                        let s = self.fmt_ty(ty0);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`byte_at` expects SLICE or TEXT as first argument, found {s}."),
                            "Pass a SLICE or TEXT.",
                            self.program.expr(args[0]).span,
                        ));
                    }
                }
                if let Some(ty1) = arg_evals[1].1.ty {
                    if ty1 != Type::Number {
                        let s = self.fmt_ty(ty1);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Strict Type Lock Violation",
                            format!("`byte_at` expects NUMBER index, found {s}."),
                            "Pass a NUMBER index.",
                            self.program.expr(args[1]).span,
                        ));
                    }
                }
            }
            return ExprEval {
                ty: Some(Type::Number),
                tainted: any_tainted,
            };
        }

        if name == "black_box" {
            if arg_evals.len() != 1 {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`black_box` expects 1 argument, got {}.", arg_evals.len()),
                    "Call `black_box(x)` with 1 expression.",
                    name_span,
                ));
                return ExprEval {
                    ty: None,
                    tainted: any_tainted,
                };
            }
            return arg_evals.into_iter().next().unwrap().1;
        }

        if name == "clone" {
            if arg_evals.len() != 1 {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`clone` expects 1 argument, got {}.", arg_evals.len()),
                    "Call `x.clone()` or `clone(x)` with 1 argument.",
                    name_span,
                ));
                return ExprEval {
                    ty: None,
                    tainted: any_tainted,
                };
            }
            if let Some(Type::Enum(eid)) = arg_evals[0].1.ty {
                let def = &self.enums[eid as usize];
                if !def.derive.clone {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Missing `#[derive(Clone)]`",
                        format!("Enum `{}` does not derive `Clone`.", def.name),
                        format!("Add `#[derive(Clone)]` above `enum {}:`.", def.name),
                        name_span,
                    ));
                    return ExprEval {
                        ty: None,
                        tainted: any_tainted,
                    };
                }
            }
            return arg_evals.into_iter().next().unwrap().1;
        }

        if name == "debug" && arg_evals.len() == 1 {
            if let Some(Type::Enum(eid)) = arg_evals[0].1.ty {
                let def = &self.enums[eid as usize];
                if !def.derive.debug {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Missing `#[derive(Debug)]`",
                        format!("Enum `{}` does not derive `Debug`.", def.name),
                        format!("Add `#[derive(Debug)]` above `enum {}:`.", def.name),
                        name_span,
                    ));
                    return ExprEval {
                        ty: None,
                        tainted: any_tainted,
                    };
                }
                return ExprEval {
                    ty: Some(Type::Text),
                    tainted: arg_evals[0].1.tainted,
                };
            }
        }

        if name == "eq" && arg_evals.len() == 2 {
            if let Some(Type::Enum(eid)) = arg_evals[0].1.ty {
                let def = &self.enums[eid as usize];
                if !def.derive.eq {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Missing `#[derive(Eq)]`",
                        format!("Enum `{}` does not derive `Eq`.", def.name),
                        format!("Add `#[derive(Eq)]` above `enum {}:`.", def.name),
                        name_span,
                    ));
                    return ExprEval {
                        ty: None,
                        tainted: any_tainted,
                    };
                }
                if arg_evals[1].1.ty != Some(Type::Enum(eid)) {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Strict Type Lock Violation",
                        format!("`eq` expects another `{}` value.", def.name),
                        "Pass two values of the same enum type.",
                        name_span,
                    ));
                    return ExprEval {
                        ty: None,
                        tainted: any_tainted,
                    };
                }
                return ExprEval {
                    ty: Some(Type::Flag),
                    tainted: any_tainted,
                };
            }
        }

        if is_handle_closer_name(name) {
            for &arg_id in args {
                if let ExprKind::Var(vname) = self.program.expr(arg_id).kind {
                    if let Some(sym_idx) = self.lookup(vname) {
                        self.sym_must_close[sym_idx] = None;
                        if !self.in_defer {
                            self.sym_moved[sym_idx] = Some(self.program.expr(arg_id).span);
                        }
                    }
                }
            }
        } else if !self.suppress_shadow_warnings
            && !self.in_defer
            && !matches!(
                name,
                "io_write_str"
                    | "io_write_bytes"
                    | "io_flush"
                    | "buf_writer_write"
                    | "buf_writer_flush"
            )
        {
            for &arg_id in args {
                let arg_span = self.program.expr(arg_id).span;
                if let ExprKind::Var(vname) = self.program.expr(arg_id).kind {
                    if let Some(sym_idx) = self.lookup(vname) {
                        if self.sym_move_only[sym_idx] {
                            self.sym_moved[sym_idx] = Some(arg_span);
                            self.sym_must_close[sym_idx] = None;
                        }
                    }
                }
            }
        }

        if matches!(
            name,
            "wrapping_add"
            | "byte_at"
                | "wrapping_sub"
                | "wrapping_mul"
                | "checked_add"
                | "checked_sub"
                | "checked_mul"
                | "checked_div"
        ) {
            if !expect_value {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Unused Math Intrinsic Result",
                    format!("`{name}` returns a NUMBER and cannot be called as a statement."),
                    format!("Assign the result, e.g. `res: NUMBER = call {name}(a, b)`."),
                    name_span,
                ));
            }
            if arg_evals.len() != 2 {
                self.diags.push(Diagnostic::error(
                    "E001",
                    "Wrong Argument Count",
                    format!("`{name}` expects 2 NUMBER arguments, got {}.", arg_evals.len()),
                    format!("Call `{name}(a, b)` with 2 NUMBER values."),
                    name_span,
                ));
            } else {
                for (arg_id, ev) in &arg_evals {
                    if let Some(ty) = ev.ty {
                        if ty != Type::Number {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Strict Type Lock Violation",
                                format!("`{name}` requires NUMBER arguments, found {ty}."),
                                "Pass NUMBER values.",
                                self.program.expr(*arg_id).span,
                            ));
                        }
                    }
                }
            }
            return ExprEval {
                ty: Some(Type::Number),
                tainted: any_tainted,
            };
        }

        if let Some(ev) = self.check_builtin_sys_call(name, name_span, &arg_evals, any_tainted) {
            return ev;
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

        if call_expr_id.is_some_and(|eid| self.program.pipe_calls.contains(&eid.0)) {
            let mut visiting = std::collections::HashSet::new();
            if !task_body_is_pure(&self.program, name, &mut visiting) {
                self.diags.push(Diagnostic::error(
                    "E014",
                    "Pipe `|>` Requires `[pure]` Task",
                    format!("Task `{name}` has side effects and cannot be used with `|>`."),
                    format!("Ensure `{name}` performs no I/O or global mutation (pure), or call it with `call {name}(...)`."),
                    name_span,
                ));
            }
        }

        let named_labels_opt = call_expr_id
            .and_then(|eid| self.program.expr_arg_names.get(&eid.0).cloned())
            .or_else(|| call_stmt_id.and_then(|sid| self.program.stmt_arg_names.get(&sid.0).cloned()));
        if let Some(arg_names) = named_labels_opt {
            let param_names: Vec<&'src str> = self.tasks[sig_idx]
                .raw_params
                .iter()
                .map(|p| p.name)
                .collect();
            let mut slots: Vec<Option<usize>> = vec![None; param_names.len()];
            let mut seen_named = false;
            let mut had_err = false;
            for (idx, label_opt) in arg_names.iter().enumerate() {
                match label_opt {
                    None => {
                        if seen_named {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Positional Argument After Named Argument",
                                format!("Positional argument #{} in call to `{name}` cannot follow a named argument.", idx + 1),
                                "Place all positional arguments before named arguments.",
                                self.program.expr(arg_evals[idx].0).span,
                            ));
                            had_err = true;
                            break;
                        }
                        if idx < slots.len() {
                            slots[idx] = Some(idx);
                        } else {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Too Many Arguments",
                                format!("Task `{name}` expects {} argument(s), got {}.", param_names.len(), arg_evals.len()),
                                format!("Pass at most {} argument(s) to `{name}`.", param_names.len()),
                                self.program.expr(arg_evals[idx].0).span,
                            ));
                            had_err = true;
                            break;
                        }
                    }
                    Some((arg_name, arg_span)) => {
                        seen_named = true;
                        let Some(p_idx) = param_names.iter().position(|&pn| pn == *arg_name) else {
                            let valid_list = param_names.join(", ");
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Unknown Named Argument",
                                format!("Task `{name}` has no parameter named `{arg_name}`."),
                                format!("Valid parameter(s) for `{name}`: {valid_list}."),
                                *arg_span,
                            ));
                            had_err = true;
                            continue;
                        };
                        if slots[p_idx].is_some() {
                            self.diags.push(Diagnostic::error(
                                "E001",
                                "Duplicate Argument",
                                format!("Parameter `{arg_name}` in call to `{name}` was provided more than once."),
                                format!("Pass `{arg_name}` only once."),
                                *arg_span,
                            ));
                            had_err = true;
                            continue;
                        }
                        slots[p_idx] = Some(idx);
                    }
                }
            }
            if !had_err {
                let missing: Vec<&str> = slots
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| if s.is_none() { Some(param_names[i]) } else { None })
                    .collect();
                if !missing.is_empty() {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Missing Required Argument(s)",
                        format!("Call to `{name}` is missing parameter(s): {}.", missing.join(", ")),
                        format!("Provide all required parameter(s) for `{name}`."),
                        name_span,
                    ));
                } else {
                    let mut reordered_evals = Vec::with_capacity(slots.len());
                    let mut reordered_ids = Vec::with_capacity(slots.len());
                    for s in slots {
                        let orig_idx = s.unwrap();
                        reordered_ids.push(arg_evals[orig_idx].0);
                        reordered_evals.push((arg_evals[orig_idx].0, ExprEval {
                            ty: arg_evals[orig_idx].1.ty,
                            tainted: arg_evals[orig_idx].1.tainted,
                        }));
                    }
                    arg_evals = reordered_evals;
                    if let Some(eid) = call_expr_id {
                        self.reordered_expr_calls.insert(eid.0, reordered_ids);
                    } else if let Some(sid) = call_stmt_id {
                        self.reordered_stmt_calls.insert(sid.0, reordered_ids);
                    }
                }
            }
        }

        let (expected_params, return_ty, body_tainted, sink_mask) =
            if !self.tasks[sig_idx].generics.is_empty() {
                let generics = self.tasks[sig_idx].generics.clone();
                let raw_params = self.tasks[sig_idx].raw_params.clone();
                let raw_return_ty = self.tasks[sig_idx].raw_return_ty;
                let raw_return_span = self.tasks[sig_idx].raw_return_span;
                let body = self.tasks[sig_idx].body.clone();
                let attrs = self.tasks[sig_idx].attrs;
                let task_span = self.tasks[sig_idx].span;

                if arg_evals.len() != raw_params.len() {
                    self.diags.push(Diagnostic::error(
                        "E001",
                        "Task Argument Count Mismatch",
                        format!(
                            "Generic task `{name}` expects {} argument(s), but got {}.",
                            raw_params.len(),
                            arg_evals.len()
                        ),
                        format!("Pass {} argument(s) to `{name}(...)`.", raw_params.len()),
                        name_span,
                    ));
                    return ExprEval {
                        ty: None,
                        tainted: any_tainted,
                    };
                }

                // Infer concrete type arguments from parameter type annotations.
                let mut concrete_types: Vec<Option<Type>> = vec![None; generics.len()];
                for (p, (_, ev)) in raw_params.iter().zip(arg_evals.iter()) {
                    if let (TypeSpec::Named(tname), Some(arg_ty)) = (p.ty, ev.ty) {
                        if let Some(g_idx) = generics.iter().position(|g| g.name == tname) {
                            if let Some(prev_ty) = concrete_types[g_idx] {
                                if prev_ty != arg_ty {
                                    let prev_s = self.fmt_ty(prev_ty);
                                    let got_s = self.fmt_ty(arg_ty);
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Generic Type Inference Mismatch",
                                        format!(
                                            "Type parameter `{tname}` of `{name}` inferred as both `{prev_s}` and `{got_s}`."
                                        ),
                                        "Pass arguments of matching types for the same generic parameter.",
                                        name_span,
                                    ));
                                    return ExprEval {
                                        ty: None,
                                        tainted: any_tainted,
                                    };
                                }
                            } else {
                                concrete_types[g_idx] = Some(arg_ty);
                            }
                        }
                    }
                }

                let mut resolved_generics = Vec::with_capacity(generics.len());
                for (g_idx, gp) in generics.iter().enumerate() {
                    let Some(ty) = concrete_types[g_idx] else {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Cannot Infer Generic Type",
                            format!(
                                "Could not infer type parameter `{}` in call to generic task `{name}`.",
                                gp.name
                            ),
                            "Ensure all generic type parameters appear in task parameter types.",
                            name_span,
                        ));
                        return ExprEval {
                            ty: None,
                            tainted: any_tainted,
                        };
                    };
                    resolved_generics.push(ty);
                }

                // Verify contract bounds statically (no vtables / no dynamic dispatch).
                for (gp, &concrete_ty) in generics.iter().zip(resolved_generics.iter()) {
                    if let Some((contract_name, _)) = gp.contract {
                        if let Some((_, _, methods)) = self
                            .contracts
                            .iter()
                            .find(|(c, _, _)| *c == contract_name)
                            .cloned()
                        {
                            let ty_disp = self.fmt_ty(concrete_ty);
                            let ty_prefix = ty_disp.to_lowercase();
                            for method in methods {
                                let satisfied = self.tasks.iter().any(|t| {
                                    (t.name == method
                                        && t.params
                                            .first()
                                            .is_some_and(|p| p.1 == concrete_ty))
                                        || t.name == format!("{ty_prefix}_{method}")
                                });
                                if !satisfied {
                                    self.diags.push(Diagnostic::error(
                                        "E001",
                                        "Contract Bound Not Satisfied",
                                        format!(
                                            "Type `{ty_disp}` does not satisfy contract `{contract_name}` required by `{name}` (missing task `{method}({ty_disp})` or `{ty_prefix}_{method}`).",
                                        ),
                                        format!(
                                            "Define `task {method}(x: {ty_disp})` or `task {ty_prefix}_{method}(x: {ty_disp})`."
                                        ),
                                        name_span,
                                    ));
                                    return ExprEval {
                                        ty: None,
                                        tainted: any_tainted,
                                    };
                                }
                            }
                        }
                    }
                }

                let mangled = mangle_generic_name(name, &resolved_generics, &self.enums);
                if let Some(eid) = call_expr_id {
                    self.mono_call_targets.insert(eid.0, mangled.clone());
                }
                if let Some(sid) = call_stmt_id {
                    self.mono_stmt_call_targets.insert(sid.0, mangled.clone());
                }

                if !self.mono_instantiated_names.contains(&mangled) {
                    if self.mono_recursion_depth >= 16 {
                        self.diags.push(Diagnostic::error(
                            "E020",
                            "Infinite Generic Instantiation",
                            format!(
                                "Generic task `{name}` exceeded maximum monomorphization depth (16) while instantiating `{mangled}`."
                            ),
                            "Ensure recursive generic calls terminate with a concrete base case.",
                            name_span,
                        ));
                        return ExprEval {
                            ty: None,
                            tainted: any_tainted,
                        };
                    }

                    self.mono_instantiated_names.insert(mangled.clone());
                    self.mono_instantiations
                        .push((name.to_string(), resolved_generics.clone()));

                    let saved_tp_len = self.active_type_params.len();
                    for (gp, &ty) in generics.iter().zip(resolved_generics.iter()) {
                        self.active_type_params.push((gp.name, ty));
                    }
                    self.mono_recursion_depth += 1;

                    let concrete_params: Vec<(&'src str, Type, Span)> = raw_params
                        .iter()
                        .map(|p| {
                            (
                                p.name,
                                self.resolve_type_spec(p.ty, p.ty_span).unwrap_or(Type::Text),
                                p.name_span,
                            )
                        })
                        .collect();
                    let concrete_ret = raw_return_ty.and_then(|rt| {
                        self.resolve_type_spec(rt, raw_return_span.unwrap_or(task_span))
                    });

                    // Pre-register signature so recursive calls within the same specialization find it.
                    self.mono_sigs.insert(
                        mangled.clone(),
                        (concrete_params.clone(), concrete_ret, false, 0),
                    );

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
                    let saved_scopes = std::mem::replace(
                        &mut self.scopes,
                        vec![global_consts, Vec::new()],
                    );
                    let saved_loop_depth = self.loop_depth;
                    let saved_loop_labels = std::mem::take(&mut self.loop_labels);
                    let saved_scope_label = std::mem::replace(
                        &mut self.current_scope_label,
                        format!("task {mangled}"),
                    );
                    let saved_task_ret = self.current_task_return.take();
                    let saved_task_taint = self.current_task_tainted_return;
                    let saved_task_params = std::mem::replace(
                        &mut self.current_task_params,
                        concrete_params.iter().map(|(n, _, _)| *n).collect(),
                    );
                    self.loop_depth = 0;
                    self.current_task_return =
                        Some((concrete_ret, raw_return_span.unwrap_or(task_span)));
                    self.current_task_tainted_return = false;

                    for (p_name, p_ty, p_span) in &concrete_params {
                        self.declare(Symbol {
                            name: p_name,
                            ty: *p_ty,
                            mutable: false,
                            tainted: false,
                            scope: self.current_scope_label.clone(),
                            span: *p_span,
                        });
                    }
                    self.check_block(&body, 1);
                    if concrete_ret.is_some()
                        && !block_definitely_returns(&self.program, &body, &self.enums)
                    {
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Missing Return Statement",
                            format!(
                                "Task `{name}` declares a return type but does not return a value on all code paths."
                            ),
                            format!("Ensure every path in task `{name}` ends with `return <expr>`."),
                            raw_return_span.unwrap_or(task_span),
                        ));
                    }
                    let mono_tainted = self.current_task_tainted_return;
                    self.mono_sigs.insert(
                        mangled.clone(),
                        (concrete_params.clone(), concrete_ret, mono_tainted, 0),
                    );

                    self.current_task_tainted_return = saved_task_taint;
                    self.current_task_params = saved_task_params;
                    self.current_task_return = saved_task_ret;
                    self.current_scope_label = saved_scope_label;
                    self.loop_depth = saved_loop_depth;
                    self.loop_labels = saved_loop_labels;
                    self.scopes = saved_scopes;
                    self.mono_recursion_depth -= 1;
                    self.active_type_params.truncate(saved_tp_len);
                    let _ = attrs;
                }

                self.mono_sigs
                    .get(&mangled)
                    .cloned()
                    .unwrap_or_default()
            } else {
                (
                    self.tasks[sig_idx].params.clone(),
                    self.tasks[sig_idx].return_ty,
                    self.tasks[sig_idx].returns_tainted_from_body,
                    self.tasks[sig_idx].shell_sink_param_mask,
                )
            };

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
                    let slice_from_text = *p_ty == Type::Slice && got_ty == Type::Text;
                    if got_ty != *p_ty && !slice_from_text {
                        let p_str = self.fmt_ty(*p_ty);
                        let got_str = self.fmt_ty(got_ty);
                        self.diags.push(Diagnostic::error(
                            "E001",
                            "Task Argument Type Mismatch",
                            format!(
                                "Parameter `{p_name}` of task `{name}` expects {p_str}, got {got_str}."
                            ),
                            format!("Pass a {p_str} expression for `{p_name}`."),
                            self.program.expr(*arg_id).span,
                        ));
                    }
                }
                if idx < 64 && ev.tainted && (sink_mask & (1u64 << idx)) != 0 {
                    self.diags.push(Diagnostic::error(
                        "E006",
                        "Command Injection Shield Triggered",
                        format!(
                            "Tainted argument passed to parameter `{p_name}` of task `{name}`, which executes it inside a shell command. (Universal concept: never pass untrusted input to a shell parser; use shell-free argv arrays like Rust `Command::args` or Python `subprocess.run([...])`.)"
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
            | StmtKind::Break { .. }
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
            StmtKind::Each { body, .. }
            | StmtKind::EachFileLine { body, .. }
            | StmtKind::EachStdinLine { body, .. }
            | StmtKind::Repeat { body, .. } => {
                if block_has_daemon_pacing_or_exit(program, body) {
                    return true;
                }
            }
            StmtKind::Ask { guard, .. }
            | StmtKind::ToNumber { guard, .. }
            | StmtKind::Read { guard, .. }
            | StmtKind::Write { guard, .. }
            | StmtKind::Capture { guard, .. }
            | StmtKind::CaptureExec { guard, .. }
            | StmtKind::Run { guard, .. }
            | StmtKind::RunExec { guard, .. }
            | StmtKind::Env { guard, .. }
            | StmtKind::Arg { guard, .. }
            | StmtKind::Extract { guard, .. }
            | StmtKind::SplitDestruct { guard, .. } => {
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

pub fn task_body_is_pure<'src>(
    program: &Program<'src>,
    task_name: &'src str,
    visiting: &mut std::collections::HashSet<&'src str>,
) -> bool {
    if matches!(
        task_name,
        "wrapping_add"
            | "byte_at"
            | "wrapping_sub"
            | "wrapping_mul"
            | "checked_add"
            | "checked_sub"
            | "checked_mul"
            | "path_join"
            | "path_parent"
            | "path_filename"
            | "path_stem"
            | "path_ext"
            | "regex_captures"
            | "regex_replace"
            | "regex_replace_all"
    ) {
        return true;
    }
    if !visiting.insert(task_name) {
        return true;
    }
    let res = program.root.iter().any(|&sid| {
        if let StmtKind::Task { name, body, .. } = &program.stmt(sid).kind {
            if *name == task_name {
                return ast_block_is_pure(program, body, visiting);
            }
        }
        false
    });
    visiting.remove(task_name);
    res
}

fn ast_block_is_pure<'src>(
    program: &Program<'src>,
    stmts: &[StmtId],
    visiting: &mut std::collections::HashSet<&'src str>,
) -> bool {
    stmts.iter().all(|&id| match &program.stmt(id).kind {
        StmtKind::Decl { value, .. } => value
            .is_none_or(|v| ast_expr_is_pure(program, v, visiting)),
        StmtKind::Assign { value, .. } => value
            .is_none_or(|v| ast_expr_is_pure(program, v, visiting)),
        StmtKind::Return { value } => value
            .is_none_or(|v| ast_expr_is_pure(program, v, visiting)),
        StmtKind::If {
            cond,
            then_body,
            else_body,
            ..
        } => {
            ast_expr_is_pure(program, *cond, visiting)
                && ast_block_is_pure(program, then_body, visiting)
                && else_body
                    .as_ref()
                    .is_none_or(|eb| ast_block_is_pure(program, eb, visiting))
        }
        StmtKind::Match { target, arms } => {
            ast_expr_is_pure(program, *target, visiting)
                && arms
                    .iter()
                    .all(|a| ast_block_is_pure(program, &a.body, visiting))
        }
        StmtKind::LetElse {
            expr, else_body, ..
        } => {
            ast_expr_is_pure(program, *expr, visiting)
                && ast_block_is_pure(program, else_body, visiting)
        }
        StmtKind::Each { body, .. }
        | StmtKind::EachRange { body, .. }
        | StmtKind::Repeat { body, .. }
        | StmtKind::Defer { body }
        | StmtKind::ErrDefer { body } => ast_block_is_pure(program, body, visiting),
        StmtKind::StaticAssert { .. } | StmtKind::Break { .. } | StmtKind::Skip { .. } => true,
        StmtKind::Call { name, args, .. } => {
            task_body_is_pure(program, name, visiting)
                && args.iter().all(|&a| ast_expr_is_pure(program, a, visiting))
        }
        StmtKind::Do { name, .. } => task_body_is_pure(program, name, visiting),
        StmtKind::Add { value, .. } | StmtKind::Remove { value, .. } => {
            ast_expr_is_pure(program, *value, visiting)
        }
        StmtKind::MapSet { key, value, .. } => {
            ast_expr_is_pure(program, *key, visiting) && ast_expr_is_pure(program, *value, visiting)
        }
        StmtKind::MapRemove { key, .. } => ast_expr_is_pure(program, *key, visiting),
        StmtKind::MapGet { key, default_val, .. } => {
            ast_expr_is_pure(program, *key, visiting)
                && default_val.is_none_or(|d| ast_expr_is_pure(program, d, visiting))
        }
        StmtKind::SplitDestruct { text, sep, .. } => {
            ast_expr_is_pure(program, *text, visiting) && ast_expr_is_pure(program, *sep, visiting)
        }
        StmtKind::Calc { expr, .. } => ast_expr_is_pure(program, *expr, visiting),
        StmtKind::ToNumber { .. } => true,
        _ => false,
    })
}

fn ast_expr_is_pure<'src>(
    program: &Program<'src>,
    expr_id: ExprId,
    visiting: &mut std::collections::HashSet<&'src str>,
) -> bool {
    match &program.expr(expr_id).kind {
        ExprKind::Num { .. }
        | ExprKind::Bool(_)
        | ExprKind::Str { .. }
        | ExprKind::EmbedAsset { .. }
        | ExprKind::EnumVariant { .. }
        | ExprKind::MapInit(_)
        | ExprKind::Var(_)
        | ExprKind::Os
        | ExprKind::Arch => true,
        ExprKind::FStr { parts, .. } => parts.iter().all(|p| match p {
            crate::ast::FStrPart::Lit(_) => true,
            crate::ast::FStrPart::Expr(eid) => ast_expr_is_pure(program, *eid, visiting),
        }),
        ExprKind::List(items) => items.iter().all(|&i| ast_expr_is_pure(program, i, visiting)),
        ExprKind::Unary { expr, .. }
        | ExprKind::ResultOk(expr)
        | ExprKind::ResultErr(expr)
        | ExprKind::ResultIsOk(expr)
        | ExprKind::Try(expr)
        | ExprKind::MapErr { expr, .. }
        | ExprKind::IsEmpty(expr)
        | ExprKind::IsNotEmpty(expr)
        | ExprKind::CountOf(expr) => ast_expr_is_pure(program, *expr, visiting),
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Split { text: lhs, sep: rhs }
        | ExprKind::Join { list: lhs, sep: rhs } => {
            ast_expr_is_pure(program, *lhs, visiting) && ast_expr_is_pure(program, *rhs, visiting)
        }
        ExprKind::Replace { old, new, text } => {
            ast_expr_is_pure(program, *old, visiting)
                && ast_expr_is_pure(program, *new, visiting)
                && ast_expr_is_pure(program, *text, visiting)
        }
        ExprKind::SliceRange { target, start, end } => {
            ast_expr_is_pure(program, *target, visiting)
                && start.is_none_or(|s| ast_expr_is_pure(program, s, visiting))
                && end.is_none_or(|e| ast_expr_is_pure(program, e, visiting))
        }
        ExprKind::ListAt { list, index, default } => {
            ast_expr_is_pure(program, *list, visiting)
                && ast_expr_is_pure(program, *index, visiting)
                && default.is_none_or(|d| ast_expr_is_pure(program, d, visiting))
        }
        ExprKind::Call { name, args, .. } => {
            task_body_is_pure(program, name, visiting)
                && args.iter().all(|&a| ast_expr_is_pure(program, a, visiting))
        }
        ExprKind::Args
        | ExprKind::Now
        | ExprKind::Timestamp
        | ExprKind::FilesIn(_)
        | ExprKind::Exists(_)
        | ExprKind::NotExists(_) => false,
        ExprKind::Unit => true,
    }
}

fn block_diverges<'src>(program: &Program<'src>, stmts: &[StmtId], enums: &[EnumDef]) -> bool {
    for &id in stmts {
        match &program.stmt(id).kind {
            StmtKind::Return { .. }
            | StmtKind::Stop { .. }
            | StmtKind::Exit { .. }
            | StmtKind::Break { .. }
            | StmtKind::Skip { .. } => return true,
            StmtKind::If {
                then_body,
                else_body: Some(eb),
                ..
            } => {
                if block_diverges(program, then_body, enums) && block_diverges(program, eb, enums) {
                    return true;
                }
            }
            StmtKind::LetElse { else_body, .. } => {
                if block_diverges(program, else_body, enums) {
                    return true;
                }
            }
            StmtKind::Match { arms, .. } => {
                if !arms.is_empty() && arms.iter().all(|a| block_diverges(program, &a.body, enums))
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn block_definitely_returns<'src>(
    program: &Program<'src>,
    stmts: &[StmtId],
    enums: &[EnumDef],
) -> bool {
    for &id in stmts {
        match &program.stmt(id).kind {
            StmtKind::Return { .. } | StmtKind::Stop { .. } | StmtKind::Exit { .. } => return true,
            StmtKind::If {
                then_body,
                else_body: Some(eb),
                ..
            } => {
                if block_definitely_returns(program, then_body, enums)
                    && block_definitely_returns(program, eb, enums)
                {
                    return true;
                }
            }
            StmtKind::Match { arms, .. } => {
                let has_wildcard = arms
                    .iter()
                    .any(|a| matches!(a.pattern, MatchPattern::Wildcard(_)));
                let all_enum_variants = if !has_wildcard {
                    let mut target_enum: Option<(usize, Vec<bool>)> = None;
                    let mut valid = !arms.is_empty();
                    for arm in arms {
                        if let MatchPattern::EnumVariant {
                            enum_name,
                            variant_name,
                            ..
                        } = arm.pattern
                        {
                            if let Some((e_idx, def)) =
                                enums.iter().enumerate().find(|(_, e)| e.name == enum_name)
                            {
                                let (eid, seen) = target_enum
                                    .get_or_insert_with(|| (e_idx, vec![false; def.variants.len()]));
                                if *eid != e_idx {
                                    valid = false;
                                    break;
                                }
                                if let Some(v_idx) =
                                    def.variants.iter().position(|v| v == variant_name)
                                {
                                    seen[v_idx] = true;
                                }
                            } else {
                                valid = false;
                                break;
                            }
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    valid && target_enum.is_some_and(|(_, seen)| seen.into_iter().all(|s| s))
                } else {
                    false
                };
                if (has_wildcard || all_enum_variants)
                    && arms
                        .iter()
                        .all(|a| block_definitely_returns(program, &a.body, enums))
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn is_local_dangling_slice_expr(checker: &Checker<'_>, expr_id: ExprId) -> bool {
    match &checker.program.expr(expr_id).kind {
        ExprKind::Var(var_name) => {
            !checker.current_task_params.contains(var_name)
                && checker
                    .lookup(var_name)
                    .is_some_and(|idx| checker.symbols[idx].scope == checker.current_scope_label)
        }
        ExprKind::Str { parts, .. } => parts
            .iter()
            .any(|p| matches!(p, crate::lexer::InterpPart::Var(_, _))),
        ExprKind::FStr { parts, .. } => parts
            .iter()
            .any(|p| matches!(p, crate::ast::FStrPart::Expr(_))),
        ExprKind::SliceRange { target, .. } => is_local_dangling_slice_expr(checker, *target),
        _ => false,
    }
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
        ExprKind::SliceRange { target, start, end } => {
            expr_is_precheckable(checker, *target)
                && start.is_none_or(|s| expr_is_precheckable(checker, s))
                && end.is_none_or(|e| expr_is_precheckable(checker, e))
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
        ExprKind::Var(name) => *name != "args" && checker.lookup(name).is_some(),
        ExprKind::EmbedAsset { .. } | ExprKind::Str { .. } => true,
        ExprKind::FStr { parts, .. } => parts.iter().all(|p| match p {
            crate::ast::FStrPart::Lit(_) => true,
            crate::ast::FStrPart::Expr(eid) => expr_is_precheckable(checker, *eid),
        }),
        ExprKind::List(items) => items.iter().all(|&e| expr_is_precheckable(checker, e)),
        ExprKind::Unary { expr, .. }
        | ExprKind::IsEmpty(expr)
        | ExprKind::ResultOk(expr)
        | ExprKind::ResultErr(expr)
        | ExprKind::ResultIsOk(expr)
        | ExprKind::Try(expr)
        | ExprKind::MapErr { expr, .. }
        | ExprKind::IsNotEmpty(expr)
        | ExprKind::CountOf(expr)
        | ExprKind::Exists(expr)
        | ExprKind::NotExists(expr) => expr_is_precheckable(checker, *expr),
        ExprKind::Binary { lhs, rhs, .. } => {
            expr_is_precheckable(checker, *lhs) && expr_is_precheckable(checker, *rhs)
        }
        ExprKind::Num { .. }
        | ExprKind::Bool(_)
        | ExprKind::Unit
        | ExprKind::MapInit(_)
        | ExprKind::EnumVariant { .. } => true,
    }
}

/// Validates POSIX Extended Regular Expression (ERE) syntax for compile-time literal checks.
fn validate_posix_ere(pattern: &str) -> Result<(), &'static str> {
    let bytes = pattern.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut paren_depth = 0usize;
    let mut has_atom = false;

    while i < len {
        match bytes[i] {
            b'\\' => {
                if i + 1 >= len {
                    return Err("trailing backslash `\\` at end of pattern");
                }
                i += 2;
                has_atom = true;
            }
            b'[' => {
                i += 1;
                if i < len && bytes[i] == b'^' {
                    i += 1;
                }
                if i < len && bytes[i] == b']' {
                    i += 1;
                }
                let mut closed = false;
                let mut prev_char: Option<u8> = None;
                let mut in_range = false;
                while i < len {
                    if bytes[i] == b']' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    if bytes[i] == b'[' && i + 1 < len && matches!(bytes[i + 1], b':' | b'.' | b'=') {
                        let delim = bytes[i + 1];
                        i += 2;
                        let mut sub_closed = false;
                        while i + 1 < len {
                            if bytes[i] == delim && bytes[i + 1] == b']' {
                                i += 2;
                                sub_closed = true;
                                break;
                            }
                            i += 1;
                        }
                        if !sub_closed {
                            return Err("unclosed POSIX character class inside `[...]`");
                        }
                        prev_char = None;
                        in_range = false;
                        continue;
                    }
                    if bytes[i] == b'-' && !in_range && prev_char.is_some() && i + 1 < len && bytes[i + 1] != b']' {
                        in_range = true;
                        i += 1;
                        continue;
                    }
                    let ch = bytes[i];
                    if in_range {
                        if let Some(start_ch) = prev_char {
                            if start_ch > ch {
                                return Err("invalid character range inside `[...]` (start > end)");
                            }
                        }
                        in_range = false;
                        prev_char = None;
                    } else {
                        prev_char = Some(ch);
                    }
                    i += 1;
                }
                if !closed {
                    return Err("unclosed character class `[`");
                }
                has_atom = true;
            }
            b'(' => {
                paren_depth += 1;
                i += 1;
                has_atom = false;
            }
            b')' => {
                if paren_depth > 0 {
                    paren_depth -= 1;
                    has_atom = true;
                }
                i += 1;
            }
            b'|' | b'^' | b'$' => {
                i += 1;
                has_atom = false;
            }
            b'*' | b'+' | b'?' => {
                if !has_atom {
                    return Err("quantifier has no preceding expression to repeat");
                }
                i += 1;
            }
            b'{' => {
                if !has_atom {
                    return Err("interval quantifier `{...}` has no preceding expression");
                }
                i += 1;
                let m_start = i;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i == m_start {
                    return Err("invalid interval quantifier `{...}` (expected digits)");
                }
                let m: u32 = std::str::from_utf8(&bytes[m_start..i])
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .ok_or("interval count out of range")?;
                if i >= len {
                    return Err("unclosed interval quantifier `{`");
                }
                if bytes[i] == b'}' {
                    i += 1;
                } else if bytes[i] == b',' {
                    i += 1;
                    if i < len && bytes[i] == b'}' {
                        i += 1;
                    } else {
                        let n_start = i;
                        while i < len && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                        if i == n_start || i >= len || bytes[i] != b'}' {
                            return Err("invalid interval quantifier `{m,n}`");
                        }
                        let n: u32 = std::str::from_utf8(&bytes[n_start..i])
                            .ok()
                            .and_then(|s| s.parse().ok())
                            .ok_or("interval bound out of range")?;
                        if m > n {
                            return Err("invalid interval bounds `{m,n}` where m > n");
                        }
                        i += 1;
                    }
                } else {
                    return Err("invalid interval quantifier `{...}`");
                }
            }
            _ => {
                i += 1;
                has_atom = true;
            }
        }
    }

    if paren_depth > 0 {
        return Err("unclosed group `(`");
    }
    Ok(())
}

/// Returns `true` if a callee name represents a handle-closing operation for `#[must_close]`.
fn is_handle_closer_name(name: &str) -> bool {
    matches!(name, "close" | "destroy" | "free")
        || name.starts_with("close_")
        || name.ends_with("_close")
        || name.starts_with("destroy_")
        || name.ends_with("_destroy")
        || name.starts_with("free_")
        || name.ends_with("_free")
}

/// Returns the span of an unconditional self-recursive call in `body` before any branch or return.
fn has_unconditional_self_call<'src>(
    program: &Program<'src>,
    body: &[StmtId],
    task_name: &'src str,
) -> Option<Span> {
    for &sid in body {
        let stmt = program.stmt(sid);
        match &stmt.kind {
            StmtKind::If { .. }
            | StmtKind::Match { .. }
            | StmtKind::LetElse { .. }
            | StmtKind::Return { .. }
            | StmtKind::Exit { .. }
            | StmtKind::Stop { .. } => return None,
            _ => {
                if stmt_contains_call(program, sid, task_name) {
                    return Some(stmt.span);
                }
            }
        }
    }
    None
}

fn stmt_contains_call<'src>(program: &Program<'src>, sid: StmtId, target: &'src str) -> bool {
    match &program.stmt(sid).kind {
        StmtKind::Call { name, args, .. } => {
            *name == target || args.iter().any(|&a| expr_contains_call(program, a, target))
        }
        StmtKind::Do { name, .. } => *name == target,
        StmtKind::Decl { value: Some(v), .. } => expr_contains_call(program, *v, target),
        StmtKind::Assign { value: Some(v), .. } => expr_contains_call(program, *v, target),
        _ => false,
    }
}

fn expr_contains_call<'src>(program: &Program<'src>, eid: ExprId, target: &'src str) -> bool {
    match &program.expr(eid).kind {
        ExprKind::Call { name, args, .. } => {
            *name == target || args.iter().any(|&a| expr_contains_call(program, a, target))
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            expr_contains_call(program, *lhs, target) || expr_contains_call(program, *rhs, target)
        }
        ExprKind::Unary { expr, .. } => expr_contains_call(program, *expr, target),
        _ => false,
    }
}

/// Checks whether a static stack frame exceeds the 64 KiB budget (`[W012]`).
pub fn analyze_stack_frame_budget(
    frame_name: &str,
    total_bytes: usize,
    span: Span,
) -> Option<Diagnostic> {
    if total_bytes > 65536 {
        Some(Diagnostic::warning(
            "W012",
            "Large Stack Frame",
            format!(
                "Stack frame `{frame_name}` allocates ~{total_bytes} bytes, exceeding the 64 KiB (65536 B) stack budget."
            ),
            "Move large buffers to heap/arena allocation (`arena_create`) to avoid stack overflow.",
            span,
        ))
    } else {
        None
    }
}

pub fn mangle_generic_name(base: &str, types: &[Type], enums: &[EnumDef]) -> String {
    let parts: Vec<String> = types.iter().map(|t| mangle_type_part(*t, enums)).collect();
    format!("{base}__{}", parts.join("_"))
}

fn mangle_type_part(ty: Type, enums: &[EnumDef]) -> String {
    match ty {
        Type::Text => "TEXT".to_string(),
        Type::Number => "NUMBER".to_string(),
        Type::Flag => "FLAG".to_string(),
        Type::Slice => "SLICE".to_string(),
        Type::Unit => "UNIT".to_string(),
        Type::List(None) => "LIST".to_string(),
        Type::List(Some(ElemType::Text)) => "LIST_TEXT".to_string(),
        Type::List(Some(ElemType::Number)) => "LIST_NUMBER".to_string(),
        Type::List(Some(ElemType::Flag)) => "LIST_FLAG".to_string(),
        Type::MapText => "MAP_TEXT".to_string(),
        Type::MapNumber => "MAP_NUMBER".to_string(),
        Type::Enum(id) => enums
            .get(id as usize)
            .map(|e| format!("ENUM_{}", e.name))
            .unwrap_or_else(|| format!("ENUM_{id}")),
        Type::Result { ok, err } => format!(
            "RES_{}_{}",
            mangle_type_part(ok.to_type(), enums),
            mangle_type_part(err.to_type(), enums)
        ),
    }
}
