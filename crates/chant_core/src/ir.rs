use std::fmt::{self, Write};

use crate::ast::{
    AssignOp, BinOp, ElemType, EnumDef, ExprId, ExprKind, Guard, MapValType, MatchPattern,
    ReadMode, RepeatKind, SleepUnit, StmtId, StmtKind, TaskAttrs, Type, TypeSpec, UnaryOp,
};
use crate::checker::CheckedProgram;
use crate::lexer::InterpPart;
use crate::span::Span;

/// Top-level typed Intermediate Representation of a Chant program.
#[derive(Debug, Clone, PartialEq)]
pub struct IrProgram {
    pub enums: Vec<EnumDef>,
    pub records: Vec<crate::ast::RecordDef>,
    pub tuples: Vec<Vec<Type>>,
    pub tasks: Vec<IrTask>,
    pub tests: Vec<IrTest>,
    pub benches: Vec<IrBench>,
    pub main: Vec<IrInstr>,
    pub folded_constants: usize,
    pub eliminated_instrs: usize,
    pub embedded_assets: Vec<Vec<u8>>,
}

/// Embedded `test "..."` block lowered to typed IR (only compiled during `chant test`).
#[derive(Debug, Clone, PartialEq)]
pub struct IrTest {
    pub name: String,
    pub body: Vec<IrInstr>,
}

/// Embedded `bench "..."` block lowered to typed IR (only compiled during `chant bench`).
#[derive(Debug, Clone, PartialEq)]
pub struct IrBench {
    pub name: String,
    pub body: Vec<IrInstr>,
}

/// Reusable `task` block lowered to typed IR.
#[derive(Debug, Clone, PartialEq)]
pub struct IrTask {
    pub name: String,
    pub attrs: TaskAttrs,
    pub is_pure: bool,
    pub params: Vec<(String, Type)>,
    pub mut_params: Vec<bool>,
    pub return_ty: Option<Type>,
    pub body: Vec<IrInstr>,
}

/// Atomic operand in Chant IR (literal constant, SSA-style temp, named variable, or CLI `args`).
#[derive(Debug, Clone, PartialEq)]
pub enum IrValue {
    ConstNum(f64),
    ConstText(String),
    ConstFlag(bool),
    ConstEnum { enum_id: u16, variant_id: u16 },
    EmbeddedAsset { id: u32, len: usize },
    Temp(u32),
    Var(String),
    MutRef(String),
    Args,
}

/// Pattern in a lowered `IrInstr::Match`.
#[derive(Debug, Clone, PartialEq)]
pub enum IrMatchPattern {
    Enum { enum_id: u16, variant_id: u16 },
    Num(f64),
    Text(String),
    Wildcard,
}

/// Arm in a lowered `IrInstr::Match`.
#[derive(Debug, Clone, PartialEq)]
pub struct IrMatchArm {
    pub pattern: IrMatchPattern,
    pub body: Vec<IrInstr>,
}

/// Segment inside a lowered string interpolation operation.
#[derive(Debug, Clone, PartialEq)]
pub enum IrInterpPart {
    Lit(String),
    Val { val: IrValue, ty: Type },
}

/// Pure typed operations yielding a temporary value.
#[derive(Debug, Clone, PartialEq)]
pub enum IrOp {
    Value(IrValue),
    Unary {
        op: UnaryOp,
        val: IrValue,
    },
    Binary {
        op: BinOp,
        lhs: IrValue,
        rhs: IrValue,
    },
    Interpolate {
        parts: Vec<IrInterpPart>,
    },
    MakeList {
        elem: Option<ElemType>,
        items: Vec<IrValue>,
    },
    MakeMap(MapValType),
    IsEmpty {
        val: IrValue,
        ty: Type,
    },
    IsNotEmpty {
        val: IrValue,
        ty: Type,
    },
    CountOf {
        val: IrValue,
        ty: Type,
    },
    Exists(IrValue),
    NotExists(IrValue),
    Call {
        name: String,
        args: Vec<IrValue>,
    },
    BlackBox {
        val: IrValue,
        ty: Type,
    },
    Now,
    Timestamp,
    Os,
    Arch,
    Split {
        text: IrValue,
        sep: IrValue,
    },
    Join {
        list: IrValue,
        sep: IrValue,
    },
    Replace {
        old: IrValue,
        new: IrValue,
        text: IrValue,
    },
    FilesIn(IrValue),
    ListAt {
        list: IrValue,
        elem_ty: ElemType,
        index: IrValue,
        default: Option<IrValue>,
    },
    SliceRange {
        target: IrValue,
        target_is_slice: bool,
        start: Option<IrValue>,
        end: Option<IrValue>,
    },
    ResultOk {
        val: IrValue,
        res_ty: Type,
    },
    ResultErr {
        val: IrValue,
        res_ty: Type,
    },
    ResultIsOk(IrValue),
    ResultUnwrap(IrValue),
    ResultUnwrapErr(IrValue),
    EnumDebug {
        val: IrValue,
        enum_id: u16,
    },
    RecordInit {
        rec_id: u16,
        fields: Vec<(String, IrValue)>,
    },
    FieldAccess {
        target: IrValue,
        rec_id: u16,
        field: String,
    },
    TupleInit {
        tup_id: u16,
        elems: Vec<IrValue>,
    },
    TupleIndex {
        target: IrValue,
        tup_id: u16,
        index: usize,
    },
    OptionSome {
        val: IrValue,
        opt_ty: Type,
    },
    OptionNone {
        opt_ty: Type,
    },
    OptionIsSome(IrValue),
    OptionUnwrap(IrValue),
}

/// Lowered loop bound for `repeat forever:` or `repeat <N> times:`.
#[derive(Debug, Clone, PartialEq)]
pub enum IrRepeatKind {
    Forever,
    Times(IrValue),
}

/// Lowered failure guard attached to risky I/O or OS instructions.
#[derive(Debug, Clone, PartialEq)]
pub enum IrGuard {
    Stop { message: IrValue },
    Break,
    Skip,
    Block(Vec<IrInstr>),
}

/// Typed linear/structured IR instruction.
#[derive(Debug, Clone, PartialEq)]
pub enum IrInstr {
    AssignTemp {
        dst: u32,
        ty: Type,
        op: IrOp,
    },
    DeclVar {
        name: String,
        ty: Type,
        mutable: bool,
        val: IrValue,
    },
    AssignVar {
        name: String,
        ty: Type,
        op: AssignOp,
        val: Option<IrValue>,
    },
    FieldAssign {
        target: String,
        rec_id: u16,
        field: String,
        op: AssignOp,
        val: Option<IrValue>,
    },
    If {
        cond: IrValue,
        then_body: Vec<IrInstr>,
        else_body: Vec<IrInstr>,
    },
    Match {
        target: IrValue,
        target_ty: Type,
        arms: Vec<IrMatchArm>,
    },
    Each {
        label: Option<String>,
        item: String,
        item_ty: ElemType,
        list: IrValue,
        body: Vec<IrInstr>,
    },
    EachFileLine {
        label: Option<String>,
        item: String,
        path: IrValue,
        guard: IrGuard,
        body: Vec<IrInstr>,
    },
    EachStdinLine {
        label: Option<String>,
        item: String,
        body: Vec<IrInstr>,
    },
    Repeat {
        label: Option<String>,
        kind: IrRepeatKind,
        body: Vec<IrInstr>,
    },
    Break(Option<String>),
    Continue(Option<String>),
    Stop {
        message: IrValue,
    },
    Exit {
        code: IrValue,
    },
    Sleep {
        duration: IrValue,
        unit: SleepUnit,
    },
    CallTask {
        name: String,
        args: Vec<IrValue>,
    },
    Return {
        val: Option<IrValue>,
        ty: Option<Type>,
    },
    Defer(Vec<IrInstr>),
    ErrDefer(Vec<IrInstr>),
    Show {
        val: IrValue,
        ty: Type,
    },
    Ask {
        prompt: IrValue,
        target: String,
        target_is_decl: bool,
        guard: IrGuard,
    },
    ToNumber {
        source: IrValue,
        target: String,
        target_is_decl: bool,
        guard: IrGuard,
    },
    ToText {
        source: IrValue,
        src_ty: Type,
        target: String,
        target_is_decl: bool,
    },
    ToFlag {
        source: IrValue,
        target: String,
        target_is_decl: bool,
        guard: IrGuard,
    },
    Read {
        mode: ReadMode,
        path: IrValue,
        target: String,
        target_is_decl: bool,
        guard: IrGuard,
    },
    Write {
        content: IrValue,
        path: IrValue,
        append: bool,
        guard: IrGuard,
    },
    Capture {
        mode: ReadMode,
        command: IrValue,
        target: String,
        target_is_decl: bool,
        guard: IrGuard,
    },
    CaptureExec {
        args: IrValue,
        target: String,
        target_is_decl: bool,
        guard: IrGuard,
    },
    RunShell {
        command: IrValue,
        target: Option<(String, bool)>,
        guard: IrGuard,
    },
    RunExec {
        args: IrValue,
        guard: IrGuard,
    },
    Env {
        name: IrValue,
        target: String,
        target_is_decl: bool,
        default_val: Option<IrValue>,
        guard: IrGuard,
    },
    Arg {
        index: IrValue,
        target: String,
        target_is_decl: bool,
        default_val: Option<IrValue>,
        guard: IrGuard,
    },
    ListAdd {
        list: String,
        elem_ty: ElemType,
        val: IrValue,
    },
    ListRemove {
        list: String,
        elem_ty: ElemType,
        val: IrValue,
    },
    MapSet {
        map: String,
        val_ty: MapValType,
        key: IrValue,
        val: IrValue,
    },
    MapRemove {
        map: String,
        val_ty: MapValType,
        key: IrValue,
    },
    MapGet {
        map: String,
        val_ty: MapValType,
        key: IrValue,
        target: String,
        target_is_decl: bool,
        default_val: Option<IrValue>,
        guard: Option<IrGuard>,
    },
    ListGet {
        list: String,
        elem_ty: ElemType,
        index: IrValue,
        target: String,
        target_is_decl: bool,
        default_val: Option<IrValue>,
        guard: Option<IrGuard>,
    },
    SplitDestruct {
        text: IrValue,
        sep: IrValue,
        targets: Vec<(String, bool)>,
        guard: IrGuard,
    },
    EachMap {
        label: Option<String>,
        item: String,
        map: String,
        val_ty: MapValType,
        body: Vec<IrInstr>,
    },
    EachSlice {
        label: Option<String>,
        item: String,
        slice: IrValue,
        body: Vec<IrInstr>,
    },
    Extract {
        literals: Vec<String>,
        keys: Vec<String>,
        source: IrValue,
        target: String,
        target_is_decl: bool,
        guard: IrGuard,
    },
    Assert {
        cond: IrValue,
        line: u32,
    },
    AssertEq {
        actual: IrValue,
        expected: IrValue,
        ty: Type,
        line: u32,
    },
}

#[derive(Debug, Clone)]
struct ScopedVar {
    name: String,
    ty: Type,
}

struct Lowerer<'a, 'src> {
    checked: &'a CheckedProgram<'src>,
    next_temp: u32,
    scopes: Vec<Vec<ScopedVar>>,
    loop_depth: usize,
    active_type_params: Vec<(String, Type)>,
    current_task_ret_ty: Option<Type>,
    current_file_idx: usize,
}

/// Stage 2 of the staged lowering pipeline:
/// lowers a validated AST into typed Chant IR, desugaring `if let`, `let ... else`,
/// UFCS method calls, and `defer` blocks into explicit control flow before optimization and C codegen.
pub fn lower_to_ir(checked: &CheckedProgram<'_>) -> IrProgram {
    let mut lowerer = Lowerer {
        checked,
        next_temp: 0,
        scopes: vec![Vec::with_capacity(16)],
        loop_depth: 0,
        active_type_params: Vec::new(),
        current_task_ret_ty: None,
        current_file_idx: 0,
    };

    let root = checked.program.root.clone();
    let mut tasks = Vec::new();
    for &id in &root {
        if let StmtKind::Task {
            attrs,
            name,
            generics,
            params,
            return_ty,
            body,
            ..
        } = &checked.program.stmt(id).kind
        {
            if !generics.is_empty() {
                continue;
            }
            let fidx = checked.program.stmt_owner.get(&id.0).copied().unwrap_or(0);
            lowerer.current_file_idx = fidx;
            let canon_name = if let Some(prefix) = checked.program.module_mangle_prefixes.get(&fidx) {
                format!("{prefix}{name}")
            } else {
                name.to_string()
            };
            let mut visiting = std::collections::HashSet::new();
            let is_pure = !params.iter().any(|p| p.is_mut)
                && crate::checker::task_body_is_pure(&checked.program, name, &mut visiting);
            let mut task_scope = Vec::with_capacity(params.len());
            let mut ir_params = Vec::with_capacity(params.len());
            for p in params {
                let resolved_ty = lowerer.resolve_type_spec(p.ty);
                task_scope.push(ScopedVar {
                    name: p.name.to_string(),
                    ty: resolved_ty,
                });
                ir_params.push((p.name.to_string(), resolved_ty));
            }
            let resolved_ret = return_ty.map(|rt| lowerer.resolve_type_spec(rt));
            lowerer.current_task_ret_ty = resolved_ret;
            let saved_scopes = std::mem::replace(&mut lowerer.scopes, vec![task_scope]);
            let mut task_body = Vec::with_capacity(body.len() * 2);
            lowerer.lower_block(body, &mut task_body);
            lowerer.scopes = saved_scopes;
            lowerer.current_task_ret_ty = None;
            lowerer.current_file_idx = 0;
            tasks.push(IrTask {
                name: canon_name,
                attrs: *attrs,
                is_pure,
                params: ir_params,
                mut_params: params.iter().map(|p| p.is_mut).collect(),
                return_ty: return_ty.map(|rt| lowerer.resolve_type_spec(rt)),
                body: task_body,
            });
        }
    }

    // Emit monomorphized specializations for generic tasks.
    for (base_name, concrete_types) in &checked.mono_instantiations {
        for &id in &root {
            if let StmtKind::Task {
                attrs,
                name,
                generics,
                params,
                return_ty,
                body,
                ..
            } = &checked.program.stmt(id).kind
            {
                if *name != base_name.as_str() || generics.is_empty() {
                    continue;
                }
                lowerer.active_type_params = generics
                    .iter()
                    .zip(concrete_types.iter())
                    .map(|(gp, &ty)| (gp.name.to_string(), ty))
                    .collect();
                let mangled =
                    crate::checker::mangle_generic_name(name, concrete_types, &checked.enums);
                let mut visiting = std::collections::HashSet::new();
                let is_pure = !params.iter().any(|p| p.is_mut)
                    && crate::checker::task_body_is_pure(&checked.program, name, &mut visiting);
                let mut task_scope = Vec::with_capacity(params.len());
                let mut ir_params = Vec::with_capacity(params.len());
                for p in params {
                    let resolved_ty = lowerer.resolve_type_spec(p.ty);
                    task_scope.push(ScopedVar {
                        name: p.name.to_string(),
                        ty: resolved_ty,
                    });
                    ir_params.push((p.name.to_string(), resolved_ty));
                }
                let resolved_ret = return_ty.map(|rt| lowerer.resolve_type_spec(rt));
                lowerer.current_task_ret_ty = resolved_ret;
                let saved_scopes = std::mem::replace(&mut lowerer.scopes, vec![task_scope]);
                let mut task_body = Vec::with_capacity(body.len() * 2);
                lowerer.lower_block(body, &mut task_body);
                lowerer.scopes = saved_scopes;
                lowerer.current_task_ret_ty = None;
                lowerer.active_type_params.clear();
                tasks.push(IrTask {
                    name: mangled,
                    attrs: *attrs,
                    is_pure,
                    params: ir_params,
                    mut_params: params.iter().map(|p| p.is_mut).collect(),
                    return_ty: resolved_ret,
                    body: task_body,
                });
                break;
            }
        }
    }

    let mut tests = Vec::new();
    let mut benches = Vec::new();
    for &id in &root {
        match &checked.program.stmt(id).kind {
            StmtKind::Test { name, body, .. } => {
                let saved_scopes = std::mem::replace(&mut lowerer.scopes, vec![Vec::new()]);
                let saved_loop = lowerer.loop_depth;
                lowerer.loop_depth = 0;
                let mut test_body = Vec::with_capacity(body.len() * 2);
                lowerer.lower_block(body, &mut test_body);
                lowerer.loop_depth = saved_loop;
                lowerer.scopes = saved_scopes;
                tests.push(IrTest {
                    name: (*name).to_string(),
                    body: test_body,
                });
            }
            StmtKind::Bench { name, body, .. } => {
                let saved_scopes = std::mem::replace(&mut lowerer.scopes, vec![Vec::new()]);
                let saved_loop = lowerer.loop_depth;
                lowerer.loop_depth = 0;
                let mut bench_body = Vec::with_capacity(body.len() * 2);
                lowerer.lower_block(body, &mut bench_body);
                lowerer.loop_depth = saved_loop;
                lowerer.scopes = saved_scopes;
                benches.push(IrBench {
                    name: (*name).to_string(),
                    body: bench_body,
                });
            }
            _ => {}
        }
    }

    let mut main = Vec::with_capacity(root.len() * 2);
    lowerer.lower_block(&root, &mut main);

    IrProgram {
        enums: checked.enums.clone(),
        records: checked.records.clone(),
        tuples: checked.tuples.clone(),
        tasks,
        tests,
        benches,
        main,
        folded_constants: 0,
        eliminated_instrs: 0,
        embedded_assets: checked.embedded_assets.clone(),
    }
}

impl<'a, 'src> Lowerer<'a, 'src> {
    fn resolve_type_spec(&self, spec: TypeSpec<'_>) -> Type {
        match spec {
            TypeSpec::Known(ty) => ty,
            TypeSpec::Option(inner_spec) => {
                let inner_ty = match inner_spec {
                    crate::ast::ScalarTypeSpec::Known(t) => t,
                    crate::ast::ScalarTypeSpec::Named(n) => {
                        self.resolve_type_spec(TypeSpec::Named(n))
                    }
                    crate::ast::ScalarTypeSpec::Namespaced(ns, n) => {
                        self.resolve_type_spec(TypeSpec::Namespaced(ns, n))
                    }
                };
                Type::Option(
                    crate::ast::ScalarType::from_type(inner_ty)
                        .unwrap_or(crate::ast::ScalarType::Unit),
                )
            }
            TypeSpec::Result(ok_spec, err_spec) => {
                let ok_ty = match ok_spec {
                    crate::ast::ScalarTypeSpec::Known(t) => t,
                    crate::ast::ScalarTypeSpec::Named(n) => {
                        self.resolve_type_spec(TypeSpec::Named(n))
                    }
                    crate::ast::ScalarTypeSpec::Namespaced(ns, n) => {
                        self.resolve_type_spec(TypeSpec::Namespaced(ns, n))
                    }
                };
                let err_ty = match err_spec {
                    crate::ast::ScalarTypeSpec::Known(t) => t,
                    crate::ast::ScalarTypeSpec::Named(n) => {
                        self.resolve_type_spec(TypeSpec::Named(n))
                    }
                    crate::ast::ScalarTypeSpec::Namespaced(ns, n) => {
                        self.resolve_type_spec(TypeSpec::Namespaced(ns, n))
                    }
                };
                Type::Result {
                    ok: crate::ast::ScalarType::from_type(ok_ty)
                        .unwrap_or(crate::ast::ScalarType::Unit),
                    err: crate::ast::ScalarType::from_type(err_ty)
                        .unwrap_or(crate::ast::ScalarType::Text),
                }
            }
            TypeSpec::Tuple(spec_id) => {
                if let Some(specs) = self.checked.program.tuple_type_specs.get(spec_id as usize) {
                    let tys: Vec<Type> = specs.iter().map(|&s| self.resolve_type_spec(s)).collect();
                    if let Some(pos) = self.checked.tuples.iter().position(|t| *t == tys) {
                        return Type::Tuple(pos as u16);
                    }
                }
                Type::Text
            }
            TypeSpec::Namespaced(ns, name) => {
                let target_prefix = self
                    .checked
                    .program
                    .namespaces
                    .get(&(self.current_file_idx, ns.to_string()))
                    .and_then(|(fi, _)| self.checked.program.module_mangle_prefixes.get(fi));
                if let Some(prefix) = target_prefix {
                    let cand = format!("{prefix}{name}");
                    if let Some(idx) = self.checked.enums.iter().position(|e| e.name == cand) {
                        return Type::Enum(idx as u16);
                    }
                    if let Some(idx) = self.checked.records.iter().position(|r| r.name == cand) {
                        return Type::Record(idx as u16);
                    }
                }
                let cand = format!("mod_{ns}__{name}");
                self.checked
                    .enums
                    .iter()
                    .position(|e| e.name == cand || e.name.ends_with(&format!("__{name}")))
                    .map(|idx| Type::Enum(idx as u16))
                    .or_else(|| {
                        self.checked
                            .records
                            .iter()
                            .position(|r| r.name == cand || r.name.ends_with(&format!("__{name}")))
                            .map(|idx| Type::Record(idx as u16))
                    })
                    .unwrap_or(Type::Text)
            }
            TypeSpec::Named(name) => {
                if let Some((_, ty)) = self
                    .active_type_params
                    .iter()
                    .rev()
                    .find(|(gp, _)| gp == name)
                {
                    return *ty;
                }
                if let Some(prefix) = self
                    .checked
                    .program
                    .module_mangle_prefixes
                    .get(&self.current_file_idx)
                {
                    let cand = format!("{prefix}{name}");
                    if let Some(idx) = self.checked.enums.iter().position(|e| e.name == cand) {
                        return Type::Enum(idx as u16);
                    }
                    if let Some(idx) = self.checked.records.iter().position(|r| r.name == cand) {
                        return Type::Record(idx as u16);
                    }
                }
                self.checked
                    .enums
                    .iter()
                    .position(|e| e.name == name)
                    .map(|idx| Type::Enum(idx as u16))
                    .or_else(|| {
                        self.checked
                            .records
                            .iter()
                            .position(|r| r.name == name)
                            .map(|idx| Type::Record(idx as u16))
                    })
                    .unwrap_or(Type::Text)
            }
        }
    }

    fn lookup_const_val(&self, name: &str) -> Option<&crate::checker::ConstVal> {
        if let Some(prefix) = self
            .checked
            .program
            .module_mangle_prefixes
            .get(&self.current_file_idx)
        {
            let mangled = format!("{prefix}{name}");
            if let Some(cv) = self.checked.const_values.get(&mangled) {
                return Some(cv);
            }
        }
        self.checked.const_values.get(name)
    }

    fn alloc_temp(&mut self) -> u32 {
        let id = self.next_temp;
        self.next_temp += 1;
        id
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn lookup_var(&self, name: &str) -> Option<&ScopedVar> {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.iter().rev().find(|v| v.name == name) {
                return Some(v);
            }
        }
        None
    }

    fn register_var(&mut self, name: &str, ty: Type) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(ScopedVar {
                name: name.to_string(),
                ty,
            });
        }
    }

    fn resolved_symbol_type(&self, name: &str, span: Span, fallback: Type) -> Type {
        self.checked
            .symbols
            .iter()
            .find(|s| s.name == name && s.span == span)
            .map(|s| s.ty)
            .unwrap_or(fallback)
    }

    fn expr_type(&self, id: ExprId) -> Type {
        match &self.checked.program.expr(id).kind {
            ExprKind::Var(name) => self
                .lookup_var(name)
                .map(|v| v.ty)
                .unwrap_or_else(|| self.checked.expr_types[id.0 as usize]),
            _ => self.checked.expr_types[id.0 as usize],
        }
    }

    /// Binds an arrow/`into` target; returns `true` when this introduces a new variable.
    fn bind_target(&mut self, name: &str, ty: Type) -> bool {
        if self.lookup_var(name).is_some() {
            false
        } else {
            self.register_var(name, ty);
            true
        }
    }

    fn lower_block(&mut self, stmts: &[StmtId], out: &mut Vec<IrInstr>) {
        let saved_file = self.current_file_idx;
        for &id in stmts {
            if let Some(&fidx) = self.checked.program.stmt_owner.get(&id.0) {
                self.current_file_idx = fidx;
            }
            self.lower_stmt(id, out);
        }
        self.current_file_idx = saved_file;
    }

    fn lower_stmt(&mut self, stmt_id: StmtId, out: &mut Vec<IrInstr>) {
        let stmt = self.checked.program.stmt(stmt_id).clone();
        match stmt.kind {
            StmtKind::Task { .. }
            | StmtKind::Test { .. }
            | StmtKind::Bench { .. }
            | StmtKind::Enum { .. }
            | StmtKind::Record { .. }
            | StmtKind::Contract { .. } => {
                // Emitted into `IrProgram::enums` / `records` / `tasks` / `tests` before lowering `main`.
            }

            StmtKind::FieldAssign {
                target,
                field,
                op,
                value,
                ..
            } => {
                let rec_id = match self.lookup_var(target).map(|v| v.ty) {
                    Some(Type::Record(id)) => id,
                    _ => 0,
                };
                let val = value.map(|v| self.lower_expr(v, out));
                out.push(IrInstr::FieldAssign {
                    target: target.to_string(),
                    rec_id,
                    field: field.to_string(),
                    op,
                    val,
                });
            }

            StmtKind::TupleDestruct { targets, value } => {
                let val_ty = self.expr_type(value);
                let tup_id = match val_ty {
                    Type::Tuple(id) => id,
                    _ => 0,
                };
                let val = self.lower_expr(value, out);
                let elem_tys = self
                    .checked
                    .tuples
                    .get(tup_id as usize)
                    .cloned()
                    .unwrap_or_default();
                for (idx, (tname, _)) in targets.into_iter().enumerate() {
                    if tname == "_" {
                        continue;
                    }
                    let ety = elem_tys.get(idx).copied().unwrap_or(Type::Text);
                    let dst = self.alloc_temp();
                    out.push(IrInstr::AssignTemp {
                        dst,
                        ty: ety,
                        op: IrOp::TupleIndex {
                            target: val.clone(),
                            tup_id,
                            index: idx,
                        },
                    });
                    self.register_var(tname, ety);
                    out.push(IrInstr::DeclVar {
                        name: tname.to_string(),
                        ty: ety,
                        mutable: false,
                        val: IrValue::Temp(dst),
                    });
                }
            }

            StmtKind::Decl {
                mutable,
                is_const,
                name,
                name_span,
                value,
                ..
            } => {
                if is_const && self.lookup_const_val(name).is_some() {
                    return;
                }
                if let Some(v_id) = value {
                    let expr_ty = self.expr_type(v_id);
                    let ty = self.resolved_symbol_type(name, name_span, expr_ty);
                    let val = self.lower_expr_with_hint(v_id, Some(ty), out);
                    self.register_var(name, ty);
                    out.push(IrInstr::DeclVar {
                        name: name.to_string(),
                        ty,
                        mutable,
                        val,
                    });
                } else {
                    let ty = self.resolved_symbol_type(name, name_span, Type::Number);
                    let val = match ty {
                        Type::Text => IrValue::ConstText(String::new()),
                        Type::Number => IrValue::ConstNum(0.0),
                        Type::Flag => IrValue::ConstFlag(false),
                        Type::Enum(eid) => IrValue::ConstEnum {
                            enum_id: eid,
                            variant_id: 0,
                        },
                        _ => IrValue::ConstNum(0.0),
                    };
                    self.register_var(name, ty);
                    out.push(IrInstr::DeclVar {
                        name: name.to_string(),
                        ty,
                        mutable: true,
                        val,
                    });
                }
            }

            StmtKind::Assign {
                name, op, value, ..
            } => {
                let ty = self
                    .lookup_var(name)
                    .map(|v| v.ty)
                    .unwrap_or(Type::Number);
                let lowered_val = value.map(|v| self.lower_expr_with_hint(v, Some(ty), out));
                out.push(IrInstr::AssignVar {
                    name: name.to_string(),
                    ty,
                    op,
                    val: lowered_val,
                });
            }

            StmtKind::Calc { expr, target, .. } => {
                let expr_ty = self.expr_type(expr);
                let val = self.lower_expr(expr, out);
                let is_decl = self.bind_target(target, expr_ty);
                if is_decl {
                    out.push(IrInstr::DeclVar {
                        name: target.to_string(),
                        ty: expr_ty,
                        mutable: false,
                        val,
                    });
                } else {
                    out.push(IrInstr::AssignVar {
                        name: target.to_string(),
                        ty: expr_ty,
                        op: AssignOp::Set,
                        val: Some(val),
                    });
                }
            }

            StmtKind::Ask {
                prompt,
                target,
                guard,
                ..
            } => {
                let prompt_val = self.lower_expr(prompt, out);
                let target_is_decl = self.bind_target(target, Type::Text);
                let ir_guard = self.lower_guard_with_target(guard, Some((target, Type::Text)));
                out.push(IrInstr::Ask {
                    prompt: prompt_val,
                    target: target.to_string(),
                    target_is_decl,
                    guard: ir_guard,
                });
            }

            StmtKind::ToNumber {
                source,
                target,
                guard,
                ..
            } => {
                let target_is_decl = self.bind_target(target, Type::Number);
                let ir_guard = self.lower_guard_with_target(guard, Some((target, Type::Number)));
                out.push(IrInstr::ToNumber {
                    source: IrValue::Var(source.to_string()),
                    target: target.to_string(),
                    target_is_decl,
                    guard: ir_guard,
                });
            }

            StmtKind::ToText {
                source,
                target,
                ..
            } => {
                let src_ty = self
                    .lookup_var(source)
                    .map(|v| v.ty)
                    .unwrap_or(Type::Text);
                let target_is_decl = self.bind_target(target, Type::Text);
                out.push(IrInstr::ToText {
                    source: IrValue::Var(source.to_string()),
                    src_ty,
                    target: target.to_string(),
                    target_is_decl,
                });
            }

            StmtKind::ToFlag {
                source,
                target,
                guard,
                ..
            } => {
                let target_is_decl = self.bind_target(target, Type::Flag);
                let ir_guard = self.lower_guard_with_target(guard, Some((target, Type::Flag)));
                out.push(IrInstr::ToFlag {
                    source: IrValue::Var(source.to_string()),
                    target: target.to_string(),
                    target_is_decl,
                    guard: ir_guard,
                });
            }

            StmtKind::Show { value } => {
                let ty = self.expr_type(value);
                let val = self.lower_expr(value, out);
                out.push(IrInstr::Show { val, ty });
            }

            StmtKind::If {
                cond,
                then_body,
                else_body,
                ..
            } => {
                let cond_val = self.lower_expr(cond, out);
                self.push_scope();
                let mut then_ir = Vec::with_capacity(then_body.len());
                self.lower_block(&then_body, &mut then_ir);
                self.pop_scope();

                let mut else_ir = Vec::new();
                if let Some(eb) = else_body {
                    self.push_scope();
                    else_ir.reserve(eb.len());
                    self.lower_block(&eb, &mut else_ir);
                    self.pop_scope();
                }

                out.push(IrInstr::If {
                    cond: cond_val,
                    then_body: then_ir,
                    else_body: else_ir,
                });
            }

            StmtKind::LetElse {
                pattern,
                expr,
                else_body,
            } => {
                let target_ty = self.expr_type(expr);
                let target_val = self.lower_expr(expr, out);
                let ir_pat = match pattern {
                    MatchPattern::Wildcard(_)
                    | MatchPattern::OptionSome { .. }
                    | MatchPattern::OptionNone(_) => IrMatchPattern::Wildcard,
                    MatchPattern::Num { value, .. } => IrMatchPattern::Num(normalize_zero(value)),
                    MatchPattern::Text { value, .. } => {
                        IrMatchPattern::Text(unescape_chant_str(value))
                    }
                    MatchPattern::EnumVariant {
                        namespace,
                        enum_name,
                        variant_name,
                        ..
                    } => {
                        let resolved_ename = namespace.and_then(|ns| {
                            let fidx = self.checked.program.stmt_owner.get(&stmt_id.0).copied().unwrap_or(0);
                            self.checked
                                .program
                                .namespaces
                                .get(&(fidx, ns.to_string()))
                                .map(|(_, p)| format!("{p}{enum_name}"))
                        });
                        let enum_id = resolved_ename
                            .as_deref()
                            .and_then(|rn| self.checked.enums.iter().position(|e| e.name == rn))
                            .or_else(|| {
                                self.checked
                                    .enums
                                    .iter()
                                    .position(|e| e.name == enum_name || e.name.ends_with(&format!("__{enum_name}")))
                            })
                            .unwrap_or(0);
                        let variant_id = self
                            .checked
                            .enums
                            .get(enum_id)
                            .and_then(|e| e.variants.iter().position(|v| v == variant_name))
                            .unwrap_or(0);
                        IrMatchPattern::Enum {
                            enum_id: enum_id as u16,
                            variant_id: variant_id as u16,
                        }
                    }
                };
                self.push_scope();
                let mut ir_else = Vec::with_capacity(else_body.len());
                self.lower_block(&else_body, &mut ir_else);
                self.pop_scope();
                out.push(IrInstr::Match {
                    target: target_val,
                    target_ty,
                    arms: vec![
                        IrMatchArm {
                            pattern: ir_pat,
                            body: Vec::new(),
                        },
                        IrMatchArm {
                            pattern: IrMatchPattern::Wildcard,
                            body: ir_else,
                        },
                    ],
                });
            }

            StmtKind::Match { target, arms } => {
                let target_ty = self.expr_type(target);
                let target_val = self.lower_expr(target, out);
                if let Type::Option(inner) = target_ty {
                    let inner_ty = inner.to_type();
                    let is_some_tmp = self.alloc_temp();
                    out.push(IrInstr::AssignTemp {
                        dst: is_some_tmp,
                        ty: Type::Flag,
                        op: IrOp::OptionIsSome(target_val.clone()),
                    });
                    let mut some_body = Vec::new();
                    let mut none_body = Vec::new();
                    for arm in arms {
                        match arm.pattern {
                            MatchPattern::OptionSome { bind, .. } => {
                                self.push_scope();
                                if bind != "_" {
                                    let uw_tmp = self.alloc_temp();
                                    some_body.push(IrInstr::AssignTemp {
                                        dst: uw_tmp,
                                        ty: inner_ty,
                                        op: IrOp::OptionUnwrap(target_val.clone()),
                                    });
                                    self.register_var(bind, inner_ty);
                                    some_body.push(IrInstr::DeclVar {
                                        name: bind.to_string(),
                                        ty: inner_ty,
                                        mutable: false,
                                        val: IrValue::Temp(uw_tmp),
                                    });
                                }
                                self.lower_block(&arm.body, &mut some_body);
                                self.pop_scope();
                            }
                            MatchPattern::OptionNone(_) => {
                                self.push_scope();
                                self.lower_block(&arm.body, &mut none_body);
                                self.pop_scope();
                            }
                            MatchPattern::Wildcard(_) => {
                                if some_body.is_empty() {
                                    self.push_scope();
                                    self.lower_block(&arm.body, &mut some_body);
                                    self.pop_scope();
                                }
                                if none_body.is_empty() {
                                    self.push_scope();
                                    self.lower_block(&arm.body, &mut none_body);
                                    self.pop_scope();
                                }
                            }
                            _ => {}
                        }
                    }
                    out.push(IrInstr::If {
                        cond: IrValue::Temp(is_some_tmp),
                        then_body: some_body,
                        else_body: none_body,
                    });
                    return;
                }
                let mut ir_arms = Vec::with_capacity(arms.len());
                for arm in arms {
                    let pattern = match arm.pattern {
                        MatchPattern::Wildcard(_)
                        | MatchPattern::OptionSome { .. }
                        | MatchPattern::OptionNone(_) => IrMatchPattern::Wildcard,
                        MatchPattern::Num { value, .. } => IrMatchPattern::Num(normalize_zero(value)),
                        MatchPattern::Text { value, .. } => {
                            IrMatchPattern::Text(unescape_chant_str(value))
                        }
                        MatchPattern::EnumVariant {
                            enum_name,
                            variant_name,
                            ..
                        } => {
                            let enum_id = self
                                .checked
                                .enums
                                .iter()
                                .position(|e| e.name == enum_name)
                                .unwrap_or(0);
                            let variant_id = self
                                .checked
                                .enums
                                .get(enum_id)
                                .and_then(|e| e.variants.iter().position(|v| v == variant_name))
                                .unwrap_or(0);
                            IrMatchPattern::Enum {
                                enum_id: enum_id as u16,
                                variant_id: variant_id as u16,
                            }
                        }
                    };
                    self.push_scope();
                    let mut arm_ir = Vec::with_capacity(arm.body.len());
                    self.lower_block(&arm.body, &mut arm_ir);
                    self.pop_scope();
                    ir_arms.push(IrMatchArm {
                        pattern,
                        body: arm_ir,
                    });
                }
                out.push(IrInstr::Match {
                    target: target_val,
                    target_ty,
                    arms: ir_arms,
                });
            }

            StmtKind::Stop { message } => {
                let msg_val = self.lower_expr(message, out);
                out.push(IrInstr::Stop { message: msg_val });
            }

            StmtKind::Exit { code } => {
                let code_val = self.lower_expr(code, out);
                out.push(IrInstr::Exit { code: code_val });
            }

            StmtKind::Sleep { duration, unit } => {
                let dur_val = self.lower_expr(duration, out);
                out.push(IrInstr::Sleep {
                    duration: dur_val,
                    unit,
                });
            }

            StmtKind::Break { label } => out.push(IrInstr::Break(label.map(|s| s.to_string()))),
            StmtKind::Skip { label } => out.push(IrInstr::Continue(label.map(|s| s.to_string()))),

            StmtKind::Add { value, list, .. } => {
                let elem_ty = match self.lookup_var(list).map(|v| v.ty) {
                    Some(Type::List(Some(et))) => et,
                    _ => ElemType::from_type(self.expr_type(value)).unwrap_or(ElemType::Text),
                };
                let val = self.lower_expr(value, out);
                out.push(IrInstr::ListAdd {
                    list: list.to_string(),
                    elem_ty,
                    val,
                });
            }

            StmtKind::Remove { value, list, .. } => {
                let elem_ty = match self.lookup_var(list).map(|v| v.ty) {
                    Some(Type::List(Some(et))) => et,
                    _ => ElemType::from_type(self.expr_type(value)).unwrap_or(ElemType::Text),
                };
                let val = self.lower_expr(value, out);
                out.push(IrInstr::ListRemove {
                    list: list.to_string(),
                    elem_ty,
                    val,
                });
            }

            StmtKind::Repeat { label, kind, body } => {
                let ir_label = label.map(|s| s.to_string());
                match kind {
                    RepeatKind::While(cond) => {
                        self.push_scope();
                        self.loop_depth += 1;
                        let mut ir_body = Vec::with_capacity(body.len() + 4);
                        let cond_val = self.lower_expr(cond, &mut ir_body);
                        let not_tmp = self.alloc_temp();
                        ir_body.push(IrInstr::AssignTemp {
                            dst: not_tmp,
                            ty: Type::Flag,
                            op: IrOp::Unary {
                                op: UnaryOp::Not,
                                val: cond_val,
                            },
                        });
                        ir_body.push(IrInstr::If {
                            cond: IrValue::Temp(not_tmp),
                            then_body: vec![IrInstr::Break(ir_label.clone())],
                            else_body: Vec::new(),
                        });
                        self.lower_block(&body, &mut ir_body);
                        self.loop_depth -= 1;
                        self.pop_scope();
                        out.push(IrInstr::Repeat {
                            label: ir_label,
                            kind: IrRepeatKind::Forever,
                            body: ir_body,
                        });
                    }
                    _ => {
                        let ir_kind = match kind {
                            RepeatKind::Forever => IrRepeatKind::Forever,
                            RepeatKind::Times(count) => {
                                IrRepeatKind::Times(self.lower_expr(count, out))
                            }
                            RepeatKind::While(_) => unreachable!(),
                        };
                        self.push_scope();
                        self.loop_depth += 1;
                        let mut ir_body = Vec::with_capacity(body.len());
                        self.lower_block(&body, &mut ir_body);
                        self.loop_depth -= 1;
                        self.pop_scope();
                        out.push(IrInstr::Repeat {
                            label: ir_label,
                            kind: ir_kind,
                            body: ir_body,
                        });
                    }
                }
            }

            StmtKind::EachRange {
                label,
                var,
                start,
                end,
                inclusive,
                body,
                ..
            } => {
                let ir_label = label.map(|s| s.to_string());
                let start_val = self.lower_expr(start, out);
                let end_val = self.lower_expr(end, out);
                let counter_name = format!("__range_i_{}", self.alloc_temp());
                let init_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: init_tmp,
                    ty: Type::Number,
                    op: IrOp::Binary {
                        op: BinOp::Sub,
                        lhs: start_val,
                        rhs: IrValue::ConstNum(1.0),
                    },
                });
                self.register_var(&counter_name, Type::Number);
                out.push(IrInstr::DeclVar {
                    name: counter_name.clone(),
                    ty: Type::Number,
                    mutable: true,
                    val: IrValue::Temp(init_tmp),
                });
                self.push_scope();
                self.register_var(var, Type::Number);
                self.loop_depth += 1;
                let mut ir_body = Vec::with_capacity(body.len() + 4);
                ir_body.push(IrInstr::AssignVar {
                    name: counter_name.clone(),
                    ty: Type::Number,
                    op: AssignOp::AddAssign,
                    val: Some(IrValue::ConstNum(1.0)),
                });
                let done_tmp = self.alloc_temp();
                ir_body.push(IrInstr::AssignTemp {
                    dst: done_tmp,
                    ty: Type::Flag,
                    op: IrOp::Binary {
                        op: if inclusive { BinOp::Gt } else { BinOp::Ge },
                        lhs: IrValue::Var(counter_name.clone()),
                        rhs: end_val,
                    },
                });
                ir_body.push(IrInstr::If {
                    cond: IrValue::Temp(done_tmp),
                    then_body: vec![IrInstr::Break(ir_label.clone())],
                    else_body: Vec::new(),
                });
                ir_body.push(IrInstr::DeclVar {
                    name: var.to_string(),
                    ty: Type::Number,
                    mutable: false,
                    val: IrValue::Var(counter_name),
                });
                self.lower_block(&body, &mut ir_body);
                self.loop_depth -= 1;
                self.pop_scope();
                out.push(IrInstr::Repeat {
                    label: ir_label,
                    kind: IrRepeatKind::Forever,
                    body: ir_body,
                });
            }

            StmtKind::Each {
                label,
                idx_var,
                item,
                list,
                list_expr,
                body,
                ..
            } => {
                let ir_label = label.map(|s| s.to_string());
                let idx_counter = idx_var.map(|(idx_name, _)| {
                    let cname = format!("__each_i_{}", self.alloc_temp());
                    self.register_var(&cname, Type::Number);
                    out.push(IrInstr::DeclVar {
                        name: cname.clone(),
                        ty: Type::Number,
                        mutable: true,
                        val: IrValue::ConstNum(-1.0),
                    });
                    (cname, idx_name)
                });
                let inject_idx =
                    |this: &mut Self, ir_body: &mut Vec<IrInstr>| {
                        if let Some((ref cname, idx_name)) = idx_counter {
                            this.register_var(idx_name, Type::Number);
                            ir_body.push(IrInstr::AssignVar {
                                name: cname.clone(),
                                ty: Type::Number,
                                op: AssignOp::AddAssign,
                                val: Some(IrValue::ConstNum(1.0)),
                            });
                            ir_body.push(IrInstr::DeclVar {
                                name: idx_name.to_string(),
                                ty: Type::Number,
                                mutable: false,
                                val: IrValue::Var(cname.clone()),
                            });
                        }
                    };
                if let Some(eid) = list_expr {
                    let slice_val = self.lower_expr(eid, out);
                    self.push_scope();
                    self.register_var(item, Type::Slice);
                    self.loop_depth += 1;
                    let mut ir_body = Vec::with_capacity(body.len() + 2);
                    inject_idx(self, &mut ir_body);
                    self.lower_block(&body, &mut ir_body);
                    self.loop_depth -= 1;
                    self.pop_scope();
                    out.push(IrInstr::EachSlice {
                        label: ir_label,
                        item: item.to_string(),
                        slice: slice_val,
                        body: ir_body,
                    });
                } else {
                match self.lookup_var(list).map(|v| v.ty) {
                    Some(Type::Slice | Type::Text) => {
                        self.push_scope();
                        self.register_var(item, Type::Slice);
                        self.loop_depth += 1;
                        let mut ir_body = Vec::with_capacity(body.len() + 2);
                        inject_idx(self, &mut ir_body);
                        self.lower_block(&body, &mut ir_body);
                        self.loop_depth -= 1;
                        self.pop_scope();
                        out.push(IrInstr::EachSlice {
                            label: ir_label,
                            item: item.to_string(),
                            slice: IrValue::Var(list.to_string()),
                            body: ir_body,
                        });
                    }
                    Some(Type::MapText) => {
                        self.push_scope();
                        self.register_var(item, Type::Text);
                        self.loop_depth += 1;
                        let mut ir_body = Vec::with_capacity(body.len() + 2);
                        inject_idx(self, &mut ir_body);
                        self.lower_block(&body, &mut ir_body);
                        self.loop_depth -= 1;
                        self.pop_scope();
                        out.push(IrInstr::EachMap {
                            label: ir_label,
                            item: item.to_string(),
                            map: list.to_string(),
                            val_ty: MapValType::Text,
                            body: ir_body,
                        });
                    }
                    Some(Type::MapNumber) => {
                        self.push_scope();
                        self.register_var(item, Type::Text);
                        self.loop_depth += 1;
                        let mut ir_body = Vec::with_capacity(body.len() + 2);
                        inject_idx(self, &mut ir_body);
                        self.lower_block(&body, &mut ir_body);
                        self.loop_depth -= 1;
                        self.pop_scope();
                        out.push(IrInstr::EachMap {
                            label: ir_label,
                            item: item.to_string(),
                            map: list.to_string(),
                            val_ty: MapValType::Number,
                            body: ir_body,
                        });
                    }
                    other_ty => {
                        let (list_val, item_ty) =
                            if list == "args" && self.lookup_var("args").is_none() {
                                (IrValue::Args, ElemType::Text)
                            } else {
                                let elem = match other_ty {
                                    Some(Type::List(Some(et))) => et,
                                    _ => ElemType::Text,
                                };
                                (IrValue::Var(list.to_string()), elem)
                            };
                        self.push_scope();
                        self.register_var(item, item_ty.to_type());
                        self.loop_depth += 1;
                        let mut ir_body = Vec::with_capacity(body.len() + 2);
                        inject_idx(self, &mut ir_body);
                        self.lower_block(&body, &mut ir_body);
                        self.loop_depth -= 1;
                        self.pop_scope();
                        out.push(IrInstr::Each {
                            label: ir_label,
                            item: item.to_string(),
                            item_ty,
                            list: list_val,
                            body: ir_body,
                        });
                    }
                }
                }
            }

            StmtKind::EachFileLine {
                label,
                item,
                path,
                guard,
                body,
                ..
            } => {
                let path_val = self.lower_expr(path, out);
                let ir_guard = self.lower_guard(guard);
                self.push_scope();
                self.register_var(item, Type::Text);
                self.loop_depth += 1;
                let mut ir_body = Vec::with_capacity(body.len());
                self.lower_block(&body, &mut ir_body);
                self.loop_depth -= 1;
                self.pop_scope();
                out.push(IrInstr::EachFileLine {
                    label: label.map(|s| s.to_string()),
                    item: item.to_string(),
                    path: path_val,
                    guard: ir_guard,
                    body: ir_body,
                });
            }

            StmtKind::EachStdinLine {
                label,
                item,
                body,
                ..
            } => {
                self.push_scope();
                self.register_var(item, Type::Text);
                self.loop_depth += 1;
                let mut ir_body = Vec::with_capacity(body.len());
                self.lower_block(&body, &mut ir_body);
                self.loop_depth -= 1;
                self.pop_scope();
                out.push(IrInstr::EachStdinLine {
                    label: label.map(|s| s.to_string()),
                    item: item.to_string(),
                    body: ir_body,
                });
            }

            StmtKind::Run {
                command,
                target,
                guard,
            } => {
                let cmd_val = self.lower_expr(command, out);
                let target_ir = target.map(|(name, _)| {
                    let is_decl = self.bind_target(name, Type::Text);
                    (name.to_string(), is_decl)
                });
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::RunShell {
                    command: cmd_val,
                    target: target_ir,
                    guard: ir_guard,
                });
            }

            StmtKind::RunExec { args, guard } => {
                let args_val = self.lower_expr_with_hint(
                    args,
                    Some(Type::List(Some(ElemType::Text))),
                    out,
                );
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::RunExec {
                    args: args_val,
                    guard: ir_guard,
                });
            }

            StmtKind::Env {
                name,
                target,
                default_val,
                guard,
                ..
            } => {
                let name_val = self.lower_expr(name, out);
                let def_ir = default_val.map(|d| self.lower_expr(d, out));
                let target_is_decl = self.bind_target(target, Type::Text);
                let ir_guard = self.lower_guard_with_target(guard, Some((target, Type::Text)));
                out.push(IrInstr::Env {
                    name: name_val,
                    target: target.to_string(),
                    target_is_decl,
                    default_val: def_ir,
                    guard: ir_guard,
                });
            }

            StmtKind::Read {
                mode,
                path,
                target,
                guard,
                ..
            } => {
                let path_val = self.lower_expr(path, out);
                let target_ty = match mode {
                    ReadMode::Text => Type::Text,
                    ReadMode::Lines => Type::List(Some(ElemType::Text)),
                };
                let target_is_decl = self.bind_target(target, target_ty);
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::Read {
                    mode,
                    path: path_val,
                    target: target.to_string(),
                    target_is_decl,
                    guard: ir_guard,
                });
            }

            StmtKind::Write {
                content,
                path,
                append,
                guard,
            } => {
                let content_val = self.lower_expr(content, out);
                let path_val = self.lower_expr(path, out);
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::Write {
                    content: content_val,
                    path: path_val,
                    append,
                    guard: ir_guard,
                });
            }

            StmtKind::Capture {
                mode,
                command,
                target,
                guard,
                ..
            } => {
                let cmd_val = self.lower_expr(command, out);
                let target_ty = match mode {
                    ReadMode::Text => Type::Text,
                    ReadMode::Lines => Type::List(Some(ElemType::Text)),
                };
                let target_is_decl = self.bind_target(target, target_ty);
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::Capture {
                    mode,
                    command: cmd_val,
                    target: target.to_string(),
                    target_is_decl,
                    guard: ir_guard,
                });
            }

            StmtKind::CaptureExec {
                args,
                target,
                guard,
                ..
            } => {
                let args_val = self.lower_expr_with_hint(
                    args,
                    Some(Type::List(Some(ElemType::Text))),
                    out,
                );
                let target_is_decl = self.bind_target(target, Type::Text);
                let ir_guard = self.lower_guard_with_target(guard, Some((target, Type::Text)));
                out.push(IrInstr::CaptureExec {
                    args: args_val,
                    target: target.to_string(),
                    target_is_decl,
                    guard: ir_guard,
                });
            }

            StmtKind::Arg {
                index,
                target,
                default_val,
                guard,
                ..
            } => {
                let idx_val = self.lower_expr(index, out);
                let def_ir = default_val.map(|d| self.lower_expr(d, out));
                let target_is_decl = self.bind_target(target, Type::Text);
                let ir_guard = self.lower_guard_with_target(guard, Some((target, Type::Text)));
                out.push(IrInstr::Arg {
                    index: idx_val,
                    target: target.to_string(),
                    target_is_decl,
                    default_val: def_ir,
                    guard: ir_guard,
                });
            }

            StmtKind::Do { name, .. } => {
                let target_name = self
                    .checked
                    .mono_stmt_call_targets
                    .get(&stmt_id.0)
                    .cloned()
                    .unwrap_or_else(|| name.to_string());
                out.push(IrInstr::CallTask {
                    name: target_name,
                    args: Vec::new(),
                });
            }

            StmtKind::Call { name, args, .. } => {
                let target_name = self
                    .checked
                    .mono_stmt_call_targets
                    .get(&stmt_id.0)
                    .cloned()
                    .unwrap_or_else(|| name.to_string());
                let call_args = self
                    .checked
                    .reordered_stmt_calls
                    .get(&stmt_id.0)
                    .map(|v| v.as_slice())
                    .unwrap_or(&args);
                let mut ir_args = Vec::with_capacity(call_args.len());
                for &a in call_args {
                    ir_args.push(self.lower_expr(a, out));
                }
                out.push(IrInstr::CallTask {
                    name: target_name,
                    args: ir_args,
                });
            }

            StmtKind::Return { value } => {
                let (val, ty) = match value {
                    Some(v) => {
                        let t = self.expr_type(v);
                        (Some(self.lower_expr(v, out)), Some(t))
                    }
                    None => (None, None),
                };
                out.push(IrInstr::Return { val, ty });
            }

            StmtKind::Defer { body } => {
                let mut ir_body = Vec::with_capacity(body.len());
                self.lower_block(&body, &mut ir_body);
                out.push(IrInstr::Defer(ir_body));
            }

            StmtKind::ErrDefer { body } => {
                let mut ir_body = Vec::with_capacity(body.len());
                self.lower_block(&body, &mut ir_body);
                out.push(IrInstr::ErrDefer(ir_body));
            }

            StmtKind::StaticAssert { .. } => {}

            StmtKind::Import { .. } => {}

            StmtKind::MapSet {
                map, key, value, ..
            } => {
                let val_ty = match self.lookup_var(map).map(|v| v.ty) {
                    Some(Type::MapNumber) => MapValType::Number,
                    _ => MapValType::Text,
                };
                let key_val = self.lower_expr(key, out);
                let val_val = self.lower_expr(value, out);
                out.push(IrInstr::MapSet {
                    map: map.to_string(),
                    val_ty,
                    key: key_val,
                    val: val_val,
                });
            }

            StmtKind::MapRemove { map, key, .. } => {
                let val_ty = match self.lookup_var(map).map(|v| v.ty) {
                    Some(Type::MapNumber) => MapValType::Number,
                    _ => MapValType::Text,
                };
                let key_val = self.lower_expr(key, out);
                out.push(IrInstr::MapRemove {
                    map: map.to_string(),
                    val_ty,
                    key: key_val,
                });
            }

            StmtKind::MapGet {
                map,
                key,
                target,
                default_val,
                guard,
                ..
            } => {
                let container_ty = self.lookup_var(map).map(|v| v.ty);
                let key_val = self.lower_expr(key, out);
                let def_ir = default_val.map(|id| self.lower_expr(id, out));
                match container_ty {
                    Some(Type::List(elem_opt)) => {
                        let elem_ty = elem_opt.unwrap_or(ElemType::Text);
                        let target_is_decl = self.bind_target(target, elem_ty.to_type());
                        let guard_ir = if def_ir.is_some() {
                            None
                        } else {
                            Some(self.lower_guard_with_target(guard, Some((target, elem_ty.to_type()))))
                        };
                        out.push(IrInstr::ListGet {
                            list: map.to_string(),
                            elem_ty,
                            index: key_val,
                            target: target.to_string(),
                            target_is_decl,
                            default_val: def_ir,
                            guard: guard_ir,
                        });
                    }
                    _ => {
                        let val_ty = match container_ty {
                            Some(Type::MapNumber) => MapValType::Number,
                            _ => MapValType::Text,
                        };
                        let target_is_decl = self.bind_target(target, val_ty.to_type());
                        let guard_ir = if def_ir.is_some() {
                            None
                        } else {
                            Some(self.lower_guard_with_target(guard, Some((target, val_ty.to_type()))))
                        };
                        out.push(IrInstr::MapGet {
                            map: map.to_string(),
                            val_ty,
                            key: key_val,
                            target: target.to_string(),
                            target_is_decl,
                            default_val: def_ir,
                            guard: guard_ir,
                        });
                    }
                }
            }

            StmtKind::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            } => {
                let text_val = self.lower_expr(text, out);
                let sep_val = self.lower_expr(sep, out);
                let guard_ir = self.lower_guard(guard);
                let mut bound_targets = Vec::with_capacity(targets.len());
                for (t_name, _) in targets {
                    let is_decl = self.bind_target(t_name, Type::Text);
                    bound_targets.push((t_name.to_string(), is_decl));
                }
                out.push(IrInstr::SplitDestruct {
                    text: text_val,
                    sep: sep_val,
                    targets: bound_targets,
                    guard: guard_ir,
                });
            }

            StmtKind::Extract {
                literals,
                keys,
                source,
                target,
                guard,
                ..
            } => {
                let src_val = self.lower_expr(source, out);
                let target_is_decl = self.bind_target(target, Type::MapText);
                let guard_ir = self.lower_guard(guard);
                out.push(IrInstr::Extract {
                    literals: literals.into_iter().map(unescape_chant_str).collect(),
                    keys: keys.into_iter().map(str::to_string).collect(),
                    source: src_val,
                    target: target.to_string(),
                    target_is_decl,
                    guard: guard_ir,
                });
            }

            StmtKind::Assert { cond, line } => {
                let cond_val = self.lower_expr(cond, out);
                out.push(IrInstr::Assert {
                    cond: cond_val,
                    line,
                });
            }

            StmtKind::AssertEq {
                actual,
                expected,
                line,
            } => {
                let ty = self.expr_type(actual);
                let a_val = self.lower_expr_with_hint(actual, Some(ty), out);
                let e_val = self.lower_expr_with_hint(expected, Some(ty), out);
                out.push(IrInstr::AssertEq {
                    actual: a_val,
                    expected: e_val,
                    ty,
                    line,
                });
            }
        }
    }

    fn lower_guard(&mut self, guard: Option<Guard>) -> IrGuard {
        self.lower_guard_with_target(guard, None)
    }

    fn lower_guard_with_target(
        &mut self,
        guard: Option<Guard>,
        target: Option<(&str, Type)>,
    ) -> IrGuard {
        match guard {
            None => IrGuard::Skip,
            Some(Guard::Skip { .. }) => IrGuard::Skip,
            Some(Guard::Stop {
                message,
                explicit_message,
                ..
            }) => {
                if !explicit_message && self.loop_depth > 0 {
                    return IrGuard::Break;
                }
                let mut block = Vec::new();
                let msg_val = self.lower_expr(message, &mut block);
                if block.is_empty() {
                    IrGuard::Stop { message: msg_val }
                } else {
                    block.push(IrInstr::Stop { message: msg_val });
                    IrGuard::Block(block)
                }
            }
            Some(Guard::Block { body, .. }) => {
                self.push_scope();
                let mut ir_body = Vec::with_capacity(body.len());
                self.lower_block(&body, &mut ir_body);
                self.pop_scope();
                IrGuard::Block(ir_body)
            }
            Some(Guard::Expr { value, .. }) => {
                let mut block = Vec::new();
                if let Some((t_name, t_ty)) = target {
                    let val = self.lower_expr_with_hint(value, Some(t_ty), &mut block);
                    block.push(IrInstr::AssignVar {
                        name: t_name.to_string(),
                        ty: t_ty,
                        op: AssignOp::Set,
                        val: Some(val),
                    });
                }
                IrGuard::Block(block)
            }
        }
    }

    fn lower_expr(&mut self, expr_id: ExprId, out: &mut Vec<IrInstr>) -> IrValue {
        self.lower_expr_with_hint(expr_id, None, out)
    }

    fn lower_expr_with_hint(
        &mut self,
        expr_id: ExprId,
        type_hint: Option<Type>,
        out: &mut Vec<IrInstr>,
    ) -> IrValue {
        let expr = self.checked.program.expr(expr_id).clone();
        match expr.kind {
            ExprKind::Num { value, .. } => IrValue::ConstNum(normalize_zero(value)),
            ExprKind::Bool(b) => IrValue::ConstFlag(b),
            ExprKind::Unit => IrValue::ConstFlag(false),
            ExprKind::Var(name) => {
                if let Some(cv) = self.lookup_const_val(name) {
                    match cv {
                        crate::checker::ConstVal::Num(n) => IrValue::ConstNum(*n),
                        crate::checker::ConstVal::Flag(b) => IrValue::ConstFlag(*b),
                        crate::checker::ConstVal::Text(s) => IrValue::ConstText(s.clone()),
                    }
                } else if name == "args" && self.lookup_var("args").is_none() {
                    IrValue::Args
                } else {
                    IrValue::Var(name.to_string())
                }
            }
            ExprKind::Args => IrValue::Args,
            ExprKind::MapInit(mvt) => {
                let ty = match mvt {
                    MapValType::Text => Type::MapText,
                    MapValType::Number => Type::MapNumber,
                };
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::MakeMap(mvt),
                });
                IrValue::Temp(dst)
            }
            ExprKind::FStr { parts, .. } => {
                let has_exprs = parts
                    .iter()
                    .any(|p| matches!(p, crate::ast::FStrPart::Expr(_)));
                if !has_exprs {
                    let mut text = String::new();
                    for part in parts {
                        if let crate::ast::FStrPart::Lit(lit) = part {
                            text.push_str(&unescape_chant_str(lit));
                        }
                    }
                    return IrValue::ConstText(text);
                }
                let mut ir_parts = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        crate::ast::FStrPart::Lit(lit) => {
                            ir_parts.push(IrInterpPart::Lit(unescape_chant_str(lit)))
                        }
                        crate::ast::FStrPart::Expr(eid) => {
                            let ty = self.expr_type(eid);
                            let val = self.lower_expr(eid, out);
                            ir_parts.push(IrInterpPart::Val { val, ty });
                        }
                    }
                }
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Text,
                    op: IrOp::Interpolate { parts: ir_parts },
                });
                IrValue::Temp(dst)
            }
            ExprKind::Str { parts, .. } => {
                let has_vars = parts.iter().any(|p| match p {
                    InterpPart::Var(name, _) => {
                        if let Some((base, _)) = name.split_once('.') {
                            self.lookup_var(base)
                                .is_some_and(|v| matches!(v.ty, Type::Record(_) | Type::Tuple(_)))
                        } else {
                            self.lookup_var(name).is_some()
                                || self.lookup_const_val(name).is_some()
                                || *name == "args"
                        }
                    }
                    InterpPart::Lit(_) => false,
                });
                if !has_vars {
                    let mut text = String::new();
                    for part in parts {
                        match part {
                            InterpPart::Lit(lit) => text.push_str(&unescape_chant_str(lit)),
                            InterpPart::Var(name, _) => {
                                text.push('[');
                                text.push_str(name);
                                text.push(']');
                            }
                        }
                    }
                    return IrValue::ConstText(text);
                }
                let mut ir_parts = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        InterpPart::Lit(lit) => {
                            ir_parts.push(IrInterpPart::Lit(unescape_chant_str(lit)))
                        }
                        InterpPart::Var(name, _) => {
                            if let Some((base, rest)) = name.split_once('.') {
                                if let Some(var) = self.lookup_var(base) {
                                    let mut cur_val = IrValue::Var(base.to_string());
                                    let mut cur_ty = var.ty;
                                    for seg in rest.split('.') {
                                        if let Type::Record(rec_id) = cur_ty {
                                            let fty = self
                                                .checked
                                                .records
                                                .get(rec_id as usize)
                                                .and_then(|r| r.fields.iter().find(|f| f.name == seg))
                                                .map(|f| f.ty)
                                                .unwrap_or(Type::Text);
                                            let dst = self.alloc_temp();
                                            out.push(IrInstr::AssignTemp {
                                                dst,
                                                ty: fty,
                                                op: IrOp::FieldAccess {
                                                    target: cur_val,
                                                    rec_id,
                                                    field: seg.to_string(),
                                                },
                                            });
                                            cur_val = IrValue::Temp(dst);
                                            cur_ty = fty;
                                        } else if let Type::Tuple(tup_id) = cur_ty {
                                            let idx = seg.parse::<usize>().unwrap_or(0);
                                            let ety = self
                                                .checked
                                                .tuples
                                                .get(tup_id as usize)
                                                .and_then(|ts| ts.get(idx).copied())
                                                .unwrap_or(Type::Text);
                                            let dst = self.alloc_temp();
                                            out.push(IrInstr::AssignTemp {
                                                dst,
                                                ty: ety,
                                                op: IrOp::TupleIndex {
                                                    target: cur_val,
                                                    tup_id,
                                                    index: idx,
                                                },
                                            });
                                            cur_val = IrValue::Temp(dst);
                                            cur_ty = ety;
                                        }
                                    }
                                    ir_parts.push(IrInterpPart::Val {
                                        val: cur_val,
                                        ty: cur_ty,
                                    });
                                } else {
                                    ir_parts.push(IrInterpPart::Lit(format!("[{name}]")));
                                }
                            } else if let Some(var) = self.lookup_var(name) {
                                ir_parts.push(IrInterpPart::Val {
                                    val: IrValue::Var(name.to_string()),
                                    ty: var.ty,
                                });
                            } else if let Some(cv) = self.lookup_const_val(name) {
                                match cv {
                                    crate::checker::ConstVal::Num(n) => ir_parts.push(IrInterpPart::Val {
                                        val: IrValue::ConstNum(*n),
                                        ty: Type::Number,
                                    }),
                                    crate::checker::ConstVal::Flag(b) => ir_parts.push(IrInterpPart::Val {
                                        val: IrValue::ConstFlag(*b),
                                        ty: Type::Flag,
                                    }),
                                    crate::checker::ConstVal::Text(s) => {
                                        ir_parts.push(IrInterpPart::Lit(s.clone()))
                                    }
                                }
                            } else if name == "args" {
                                ir_parts.push(IrInterpPart::Val {
                                    val: IrValue::Args,
                                    ty: Type::List(Some(ElemType::Text)),
                                });
                            } else {
                                ir_parts.push(IrInterpPart::Lit(format!("[{name}]")));
                            }
                        }
                    }
                }
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Text,
                    op: IrOp::Interpolate { parts: ir_parts },
                });
                IrValue::Temp(dst)
            }
            ExprKind::List(items) => {
                let ty = match type_hint {
                    Some(Type::List(Some(et))) => Type::List(Some(et)),
                    _ => self.expr_type(expr_id),
                };
                let elem = match ty {
                    Type::List(et) => et,
                    _ => None,
                };
                let mut lowered_items = Vec::with_capacity(items.len());
                for item_id in items {
                    lowered_items.push(self.lower_expr(item_id, out));
                }
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::List(elem),
                    op: IrOp::MakeList {
                        elem,
                        items: lowered_items,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::Unary { op, expr: inner } => {
                let val = self.lower_expr(inner, out);
                let ty = self.expr_type(expr_id);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::Unary { op, val },
                });
                IrValue::Temp(dst)
            }
            ExprKind::Binary {
                op: BinOp::Or,
                lhs,
                rhs,
            } if matches!(self.expr_type(lhs), Type::Option(_)) => {
                let Type::Option(inner) = self.expr_type(lhs) else {
                    unreachable!()
                };
                let inner_ty = inner.to_type();
                let opt_val = self.lower_expr(lhs, out);
                let is_some_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: is_some_tmp,
                    ty: Type::Flag,
                    op: IrOp::OptionIsSome(opt_val.clone()),
                });
                let res_var = format!("__chant_opt_or_{}", self.alloc_temp());
                let uw_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: uw_tmp,
                    ty: inner_ty,
                    op: IrOp::OptionUnwrap(opt_val),
                });
                out.push(IrInstr::DeclVar {
                    name: res_var.clone(),
                    ty: inner_ty,
                    mutable: true,
                    val: IrValue::Temp(uw_tmp),
                });
                let mut else_b = Vec::new();
                let dv = self.lower_expr_with_hint(rhs, Some(inner_ty), &mut else_b);
                else_b.push(IrInstr::AssignVar {
                    name: res_var.clone(),
                    ty: inner_ty,
                    op: AssignOp::Set,
                    val: Some(dv),
                });
                let mut not_ir = Vec::new();
                let not_tmp = self.alloc_temp();
                not_ir.push(IrInstr::AssignTemp {
                    dst: not_tmp,
                    ty: Type::Flag,
                    op: IrOp::Unary {
                        op: UnaryOp::Not,
                        val: IrValue::Temp(is_some_tmp),
                    },
                });
                out.extend(not_ir);
                out.push(IrInstr::If {
                    cond: IrValue::Temp(not_tmp),
                    then_body: else_b,
                    else_body: Vec::new(),
                });
                IrValue::Var(res_var)
            }
            ExprKind::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => {
                let l_val = self.lower_expr(lhs, out);
                let mut rhs_ir = Vec::new();
                let r_val = self.lower_expr(rhs, &mut rhs_ir);
                let rhs_needs_branch = rhs_ir.iter().any(|instr| !is_pure_inlineable_flag_ir(instr));
                if !rhs_needs_branch {
                    out.extend(rhs_ir);
                    let ty = self.expr_type(expr_id);
                    let dst = self.alloc_temp();
                    out.push(IrInstr::AssignTemp {
                        dst,
                        ty,
                        op: IrOp::Binary {
                            op,
                            lhs: l_val,
                            rhs: r_val,
                        },
                    });
                    IrValue::Temp(dst)
                } else {
                    let sc_id = self.alloc_temp();
                    let sc_var = format!("__chant_sc_{sc_id}");
                    let init_val = match op {
                        BinOp::And => IrValue::ConstFlag(false),
                        BinOp::Or => IrValue::ConstFlag(true),
                        _ => unreachable!(),
                    };
                    out.push(IrInstr::DeclVar {
                        name: sc_var.clone(),
                        ty: Type::Flag,
                        mutable: true,
                        val: init_val,
                    });
                    rhs_ir.push(IrInstr::AssignVar {
                        name: sc_var.clone(),
                        ty: Type::Flag,
                        op: AssignOp::Set,
                        val: Some(r_val),
                    });
                    match op {
                        BinOp::And => {
                            out.push(IrInstr::If {
                                cond: l_val,
                                then_body: rhs_ir,
                                else_body: Vec::new(),
                            });
                        }
                        BinOp::Or => {
                            let not_dst = self.alloc_temp();
                            out.push(IrInstr::AssignTemp {
                                dst: not_dst,
                                ty: Type::Flag,
                                op: IrOp::Unary {
                                    op: UnaryOp::Not,
                                    val: l_val,
                                },
                            });
                            out.push(IrInstr::If {
                                cond: IrValue::Temp(not_dst),
                                then_body: rhs_ir,
                                else_body: Vec::new(),
                            });
                        }
                        _ => unreachable!(),
                    }
                    IrValue::Var(sc_var)
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l_val = self.lower_expr(lhs, out);
                let r_val = self.lower_expr(rhs, out);
                let ty = self.expr_type(expr_id);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::Binary {
                        op,
                        lhs: l_val,
                        rhs: r_val,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::IsEmpty(inner) => {
                let inner_ty = self.expr_type(inner);
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Flag,
                    op: IrOp::IsEmpty { val, ty: inner_ty },
                });
                IrValue::Temp(dst)
            }
            ExprKind::IsNotEmpty(inner) => {
                let inner_ty = self.expr_type(inner);
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Flag,
                    op: IrOp::IsNotEmpty { val, ty: inner_ty },
                });
                IrValue::Temp(dst)
            }
            ExprKind::CountOf(inner) => {
                let ty = self.expr_type(inner);
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Number,
                    op: IrOp::CountOf { val, ty },
                });
                IrValue::Temp(dst)
            }
            ExprKind::Exists(inner) => {
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Flag,
                    op: IrOp::Exists(val),
                });
                IrValue::Temp(dst)
            }
            ExprKind::NotExists(inner) => {
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Flag,
                    op: IrOp::NotExists(val),
                });
                IrValue::Temp(dst)
            }
            ExprKind::Call { name, args, .. } => {
                let reordered_args = self
                    .checked
                    .reordered_expr_calls
                    .get(&expr_id.0)
                    .map(|v| v.as_slice())
                    .unwrap_or(&args);
                let args = reordered_args;
                if name == "clone" && args.len() == 1 {
                    return self.lower_expr(args[0], out);
                }
                if name == "debug" && args.len() == 1 {
                    if let Type::Enum(enum_id) = self.expr_type(args[0]) {
                        let val = self.lower_expr(args[0], out);
                        let dst = self.alloc_temp();
                        out.push(IrInstr::AssignTemp {
                            dst,
                            ty: Type::Text,
                            op: IrOp::EnumDebug { val, enum_id },
                        });
                        return IrValue::Temp(dst);
                    }
                }
                if name == "eq" && args.len() == 2 {
                    if let Type::Enum(_) = self.expr_type(args[0]) {
                        let lhs = self.lower_expr(args[0], out);
                        let rhs = self.lower_expr(args[1], out);
                        let dst = self.alloc_temp();
                        out.push(IrInstr::AssignTemp {
                            dst,
                            ty: Type::Flag,
                            op: IrOp::Binary {
                                op: BinOp::Eq,
                                lhs,
                                rhs,
                            },
                        });
                        return IrValue::Temp(dst);
                    }
                }
                if name == "black_box" && args.len() == 1 {
                    let ty = self.expr_type(expr_id);
                    let val = self.lower_expr(args[0], out);
                    let dst = self.alloc_temp();
                    out.push(IrInstr::AssignTemp {
                        dst,
                        ty,
                        op: IrOp::BlackBox { val, ty },
                    });
                    return IrValue::Temp(dst);
                }
                let ty = self.expr_type(expr_id);
                let mut ir_args = Vec::with_capacity(args.len());
                for &a in args {
                    ir_args.push(self.lower_expr(a, out));
                }
                let target_name = self
                    .checked
                    .mono_call_targets
                    .get(&expr_id.0)
                    .cloned()
                    .unwrap_or_else(|| name.to_string());
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::Call {
                        name: target_name,
                        args: ir_args,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::Now => {
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Text,
                    op: IrOp::Now,
                });
                IrValue::Temp(dst)
            }
            ExprKind::Timestamp => {
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Number,
                    op: IrOp::Timestamp,
                });
                IrValue::Temp(dst)
            }
            ExprKind::Os => {
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Text,
                    op: IrOp::Os,
                });
                IrValue::Temp(dst)
            }
            ExprKind::Arch => {
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Text,
                    op: IrOp::Arch,
                });
                IrValue::Temp(dst)
            }
            ExprKind::Split { text, sep } => {
                let t_val = self.lower_expr(text, out);
                let s_val = self.lower_expr(sep, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::List(Some(ElemType::Text)),
                    op: IrOp::Split {
                        text: t_val,
                        sep: s_val,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::Join { list, sep } => {
                let l_val = self.lower_expr(list, out);
                let s_val = self.lower_expr(sep, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Text,
                    op: IrOp::Join {
                        list: l_val,
                        sep: s_val,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::Replace { old, new, text } => {
                let o_val = self.lower_expr(old, out);
                let n_val = self.lower_expr(new, out);
                let t_val = self.lower_expr(text, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Text,
                    op: IrOp::Replace {
                        old: o_val,
                        new: n_val,
                        text: t_val,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::FilesIn(dir) => {
                let d_val = self.lower_expr(dir, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::List(Some(ElemType::Text)),
                    op: IrOp::FilesIn(d_val),
                });
                IrValue::Temp(dst)
            }
            ExprKind::SliceRange { target, start, end } => {
                let target_is_slice = self.expr_type(target) == Type::Slice;
                let t_val = self.lower_expr(target, out);
                let s_val = start.map(|s| self.lower_expr(s, out));
                let e_val = end.map(|e| self.lower_expr(e, out));
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Slice,
                    op: IrOp::SliceRange {
                        target: t_val,
                        target_is_slice,
                        start: s_val,
                        end: e_val,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::ListAt {
                list,
                index,
                default,
            } => {
                let elem_ty = match self.expr_type(list) {
                    Type::List(Some(et)) => et,
                    _ => ElemType::Text,
                };
                let l_val = self.lower_expr(list, out);
                let i_val = self.lower_expr(index, out);
                let d_val = default.map(|d| self.lower_expr(d, out));
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: elem_ty.to_type(),
                    op: IrOp::ListAt {
                        list: l_val,
                        elem_ty,
                        index: i_val,
                        default: d_val,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::EmbedAsset { .. } => {
                let asset_id = self
                    .checked
                    .embedded_asset_ids
                    .get(&expr_id.0)
                    .copied()
                    .unwrap_or(0);
                let len = self
                    .checked
                    .embedded_assets
                    .get(asset_id as usize)
                    .map(|b| b.len())
                    .unwrap_or(0);
                IrValue::EmbeddedAsset { id: asset_id, len }
            }
            ExprKind::EnumVariant {
                enum_name,
                variant_name,
                ..
            } => {
                let enum_id = self
                    .checked
                    .resolved_enum_ids
                    .get(&expr_id.0)
                    .copied()
                    .or_else(|| {
                        self.checked
                            .enums
                            .iter()
                            .position(|e| e.name == enum_name)
                    })
                    .unwrap_or(0);
                let variant_id = self
                    .checked
                    .enums
                    .get(enum_id)
                    .and_then(|e| e.variants.iter().position(|v| v == variant_name))
                    .unwrap_or(0);
                IrValue::ConstEnum {
                    enum_id: enum_id as u16,
                    variant_id: variant_id as u16,
                }
            }
            ExprKind::NamespaceConst { .. } => {
                match self.checked.resolved_const_values.get(&expr_id.0) {
                    Some(crate::checker::ConstVal::Num(n)) => IrValue::ConstNum(*n),
                    Some(crate::checker::ConstVal::Flag(b)) => IrValue::ConstFlag(*b),
                    Some(crate::checker::ConstVal::Text(s)) => IrValue::ConstText(s.clone()),
                    None => IrValue::ConstText(String::new()),
                }
            }
            ExprKind::ResultOk(inner) => {
                let res_ty = self.expr_type(expr_id);
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: res_ty,
                    op: IrOp::ResultOk { val, res_ty },
                });
                IrValue::Temp(dst)
            }
            ExprKind::ResultErr(inner) => {
                let res_ty = self.expr_type(expr_id);
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: res_ty,
                    op: IrOp::ResultErr { val, res_ty },
                });
                IrValue::Temp(dst)
            }
            ExprKind::ResultIsOk(inner) => {
                let val = self.lower_expr(inner, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: Type::Flag,
                    op: IrOp::ResultIsOk(val),
                });
                IrValue::Temp(dst)
            }
            ExprKind::RecordInit { fields, .. } => {
                let ty = self.expr_type(expr_id);
                let rec_id = match ty {
                    Type::Record(id) => id,
                    _ => 0,
                };
                let mut ir_fields = Vec::with_capacity(fields.len());
                for (fname, _, fid) in fields {
                    let fty = self
                        .checked
                        .records
                        .get(rec_id as usize)
                        .and_then(|r| r.fields.iter().find(|f| f.name == fname))
                        .map(|f| f.ty);
                    let val = self.lower_expr_with_hint(fid, fty, out);
                    ir_fields.push((fname.to_string(), val));
                }
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::RecordInit {
                        rec_id,
                        fields: ir_fields,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::FieldAccess { target, field, .. } => {
                let target_ty = self.expr_type(target);
                let rec_id = match target_ty {
                    Type::Record(id) => id,
                    _ => 0,
                };
                let target_val = self.lower_expr(target, out);
                let ty = self.expr_type(expr_id);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::FieldAccess {
                        target: target_val,
                        rec_id,
                        field: field.to_string(),
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::MutRef(inner) => {
                if let ExprKind::Var(vname) = self.checked.program.expr(inner).kind {
                    IrValue::MutRef(vname.to_string())
                } else {
                    self.lower_expr(inner, out)
                }
            }
            ExprKind::Tuple(elems) => {
                let ty = self.expr_type(expr_id);
                let tup_id = match ty {
                    Type::Tuple(id) => id,
                    _ => 0,
                };
                let mut ir_elems = Vec::with_capacity(elems.len());
                for (idx, eid) in elems.into_iter().enumerate() {
                    let ety = self
                        .checked
                        .tuples
                        .get(tup_id as usize)
                        .and_then(|ts| ts.get(idx).copied());
                    ir_elems.push(self.lower_expr_with_hint(eid, ety, out));
                }
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::TupleInit {
                        tup_id,
                        elems: ir_elems,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::OptionSome(inner_id) => {
                let opt_ty = self.expr_type(expr_id);
                let inner_hint = match opt_ty {
                    Type::Option(s) => Some(s.to_type()),
                    _ => None,
                };
                let val = self.lower_expr_with_hint(inner_id, inner_hint, out);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: opt_ty,
                    op: IrOp::OptionSome { val, opt_ty },
                });
                IrValue::Temp(dst)
            }
            ExprKind::OptionNone => {
                let opt_ty = match type_hint {
                    Some(t @ Type::Option(_)) => t,
                    _ => self.expr_type(expr_id),
                };
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: opt_ty,
                    op: IrOp::OptionNone { opt_ty },
                });
                IrValue::Temp(dst)
            }
            ExprKind::OptionUnwrapOr {
                expr: opt_id,
                default: def_id,
            } => {
                let Type::Option(inner) = self.expr_type(opt_id) else {
                    return self.lower_expr(def_id, out);
                };
                let inner_ty = inner.to_type();
                let opt_val = self.lower_expr(opt_id, out);
                let is_some_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: is_some_tmp,
                    ty: Type::Flag,
                    op: IrOp::OptionIsSome(opt_val.clone()),
                });
                let res_var = format!("__chant_opt_or_{}", self.alloc_temp());
                let uw_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: uw_tmp,
                    ty: inner_ty,
                    op: IrOp::OptionUnwrap(opt_val),
                });
                out.push(IrInstr::DeclVar {
                    name: res_var.clone(),
                    ty: inner_ty,
                    mutable: true,
                    val: IrValue::Temp(uw_tmp),
                });
                let not_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: not_tmp,
                    ty: Type::Flag,
                    op: IrOp::Unary {
                        op: UnaryOp::Not,
                        val: IrValue::Temp(is_some_tmp),
                    },
                });
                let mut else_b = Vec::new();
                let dv = self.lower_expr_with_hint(def_id, Some(inner_ty), &mut else_b);
                else_b.push(IrInstr::AssignVar {
                    name: res_var.clone(),
                    ty: inner_ty,
                    op: AssignOp::Set,
                    val: Some(dv),
                });
                out.push(IrInstr::If {
                    cond: IrValue::Temp(not_tmp),
                    then_body: else_b,
                    else_body: Vec::new(),
                });
                IrValue::Var(res_var)
            }
            ExprKind::OrReturn {
                expr: inner_id,
                ret_val,
            } => {
                let inner_ty = self.expr_type(inner_id);
                let inner_val = self.lower_expr(inner_id, out);
                let (is_ok_op, unwrap_op, ok_ty) = match inner_ty {
                    Type::Option(s) => (
                        IrOp::OptionIsSome(inner_val.clone()),
                        IrOp::OptionUnwrap(inner_val),
                        s.to_type(),
                    ),
                    Type::Result { ok, .. } => (
                        IrOp::ResultIsOk(inner_val.clone()),
                        IrOp::ResultUnwrap(inner_val),
                        ok.to_type(),
                    ),
                    _ => return inner_val,
                };
                let ok_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: ok_tmp,
                    ty: Type::Flag,
                    op: is_ok_op,
                });
                let not_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: not_tmp,
                    ty: Type::Flag,
                    op: IrOp::Unary {
                        op: UnaryOp::Not,
                        val: IrValue::Temp(ok_tmp),
                    },
                });
                let mut ret_body = Vec::new();
                let rv_ir = ret_val.map(|rv| self.lower_expr_with_hint(rv, self.current_task_ret_ty, &mut ret_body));
                ret_body.push(IrInstr::Return {
                    val: rv_ir,
                    ty: self.current_task_ret_ty,
                });
                out.push(IrInstr::If {
                    cond: IrValue::Temp(not_tmp),
                    then_body: ret_body,
                    else_body: Vec::new(),
                });
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty: ok_ty,
                    op: unwrap_op,
                });
                IrValue::Temp(dst)
            }
            ExprKind::TupleIndex { target, index, .. } => {
                let target_ty = self.expr_type(target);
                let tup_id = match target_ty {
                    Type::Tuple(id) => id,
                    _ => 0,
                };
                let target_val = self.lower_expr(target, out);
                let ty = self.expr_type(expr_id);
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::TupleIndex {
                        target: target_val,
                        tup_id,
                        index,
                    },
                });
                IrValue::Temp(dst)
            }
            ExprKind::MapErr { expr: inner, mapper, .. } => {
                let in_ty = self.expr_type(inner);
                let out_ty = self.expr_type(expr_id);
                let res_val = self.lower_expr(inner, out);
                let (ok_scalar, err_scalar) = match in_ty {
                    Type::Result { ok, err } => (ok, err),
                    _ => (crate::ast::ScalarType::Unit, crate::ast::ScalarType::Text),
                };
                let is_ok_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: is_ok_tmp,
                    ty: Type::Flag,
                    op: IrOp::ResultIsOk(res_val.clone()),
                });
                let out_var = format!("__chant_map_err_{}", self.alloc_temp());
                let dummy_ok = match ok_scalar {
                    crate::ast::ScalarType::Number => IrValue::ConstNum(0.0),
                    crate::ast::ScalarType::Flag => IrValue::ConstFlag(false),
                    crate::ast::ScalarType::Unit => IrValue::ConstNum(0.0),
                    crate::ast::ScalarType::Enum(id) => IrValue::ConstEnum {
                        enum_id: id,
                        variant_id: 0,
                    },
                    crate::ast::ScalarType::Record(id) => {
                        let dst = self.alloc_temp();
                        out.push(IrInstr::AssignTemp {
                            dst,
                            ty: Type::Record(id),
                            op: IrOp::RecordInit {
                                rec_id: id,
                                fields: Vec::new(),
                            },
                        });
                        IrValue::Temp(dst)
                    }
                    crate::ast::ScalarType::Tuple(id) => {
                        let dst = self.alloc_temp();
                        out.push(IrInstr::AssignTemp {
                            dst,
                            ty: Type::Tuple(id),
                            op: IrOp::TupleInit {
                                tup_id: id,
                                elems: Vec::new(),
                            },
                        });
                        IrValue::Temp(dst)
                    }
                    crate::ast::ScalarType::Text | crate::ast::ScalarType::Slice => {
                        IrValue::ConstText(String::new())
                    }
                };
                let init_dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: init_dst,
                    ty: out_ty,
                    op: IrOp::ResultOk {
                        val: dummy_ok,
                        res_ty: out_ty,
                    },
                });
                out.push(IrInstr::DeclVar {
                    name: out_var.clone(),
                    ty: out_ty,
                    mutable: true,
                    val: IrValue::Temp(init_dst),
                });

                let mut then_body = Vec::new();
                let ok_tmp = self.alloc_temp();
                then_body.push(IrInstr::AssignTemp {
                    dst: ok_tmp,
                    ty: ok_scalar.to_type(),
                    op: IrOp::ResultUnwrap(res_val.clone()),
                });
                let ok_res_tmp = self.alloc_temp();
                then_body.push(IrInstr::AssignTemp {
                    dst: ok_res_tmp,
                    ty: out_ty,
                    op: IrOp::ResultOk {
                        val: IrValue::Temp(ok_tmp),
                        res_ty: out_ty,
                    },
                });
                then_body.push(IrInstr::AssignVar {
                    name: out_var.clone(),
                    ty: out_ty,
                    op: AssignOp::Set,
                    val: Some(IrValue::Temp(ok_res_tmp)),
                });

                let mut else_body = Vec::new();
                let err_tmp = self.alloc_temp();
                else_body.push(IrInstr::AssignTemp {
                    dst: err_tmp,
                    ty: err_scalar.to_type(),
                    op: IrOp::ResultUnwrapErr(res_val),
                });
                let mapped_val = match mapper {
                    crate::ast::MapErrTarget::EnumVariant {
                        enum_name,
                        variant_name,
                    } => {
                        let eid = self
                            .checked
                            .enums
                            .iter()
                            .position(|e| e.name == enum_name)
                            .unwrap_or(0);
                        let vid = self
                            .checked
                            .enums
                            .get(eid)
                            .and_then(|e| e.variants.iter().position(|v| v == variant_name))
                            .unwrap_or(0);
                        IrValue::ConstEnum {
                            enum_id: eid as u16,
                            variant_id: vid as u16,
                        }
                    }
                    crate::ast::MapErrTarget::TaskName(tname) => {
                        let call_tmp = self.alloc_temp();
                        let new_err_ty = match out_ty {
                            Type::Result { err, .. } => err.to_type(),
                            _ => Type::Text,
                        };
                        else_body.push(IrInstr::AssignTemp {
                            dst: call_tmp,
                            ty: new_err_ty,
                            op: IrOp::Call {
                                name: tname.to_string(),
                                args: vec![IrValue::Temp(err_tmp)],
                            },
                        });
                        IrValue::Temp(call_tmp)
                    }
                };
                let err_res_tmp = self.alloc_temp();
                else_body.push(IrInstr::AssignTemp {
                    dst: err_res_tmp,
                    ty: out_ty,
                    op: IrOp::ResultErr {
                        val: mapped_val,
                        res_ty: out_ty,
                    },
                });
                else_body.push(IrInstr::AssignVar {
                    name: out_var.clone(),
                    ty: out_ty,
                    op: AssignOp::Set,
                    val: Some(IrValue::Temp(err_res_tmp)),
                });

                out.push(IrInstr::If {
                    cond: IrValue::Temp(is_ok_tmp),
                    then_body,
                    else_body,
                });
                IrValue::Var(out_var)
            }
            ExprKind::Try(inner) => {
                let in_ty = self.expr_type(inner);
                let ok_ty = self.expr_type(expr_id);
                let res_val = self.lower_expr(inner, out);
                let err_scalar = match in_ty {
                    Type::Result { err, .. } => err,
                    _ => crate::ast::ScalarType::Text,
                };
                let is_ok_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: is_ok_tmp,
                    ty: Type::Flag,
                    op: IrOp::ResultIsOk(res_val.clone()),
                });
                let not_ok_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: not_ok_tmp,
                    ty: Type::Flag,
                    op: IrOp::Unary {
                        op: UnaryOp::Not,
                        val: IrValue::Temp(is_ok_tmp),
                    },
                });
                let mut early_body = Vec::new();
                let err_tmp = self.alloc_temp();
                early_body.push(IrInstr::AssignTemp {
                    dst: err_tmp,
                    ty: err_scalar.to_type(),
                    op: IrOp::ResultUnwrapErr(res_val.clone()),
                });
                let ret_ty = self.current_task_ret_ty.unwrap_or(in_ty);
                let ret_res_tmp = self.alloc_temp();
                early_body.push(IrInstr::AssignTemp {
                    dst: ret_res_tmp,
                    ty: ret_ty,
                    op: IrOp::ResultErr {
                        val: IrValue::Temp(err_tmp),
                        res_ty: ret_ty,
                    },
                });
                early_body.push(IrInstr::Return {
                    val: Some(IrValue::Temp(ret_res_tmp)),
                    ty: Some(ret_ty),
                });
                out.push(IrInstr::If {
                    cond: IrValue::Temp(not_ok_tmp),
                    then_body: early_body,
                    else_body: Vec::new(),
                });
                let ok_tmp = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst: ok_tmp,
                    ty: ok_ty,
                    op: IrOp::ResultUnwrap(res_val),
                });
                IrValue::Temp(ok_tmp)
            }
        }
    }
}

/// Normalizes `-0.0` to `0.0` so numeric values compare and format predictably.
#[inline]
pub fn normalize_zero(n: f64) -> f64 {
    if n == 0.0 {
        0.0
    } else {
        n
    }
}

/// Decodes Chant string literal escapes (`\"`, `\\`, `\n`, `\t`, `\r`, `\e`, `\xHH`, `\[`, `\]`) into actual characters.
pub fn unescape_chant_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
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
    out
}

/// Formats a Chant IR program in a human-readable textual dump for `chant peek --to ir`.
pub fn format_ir(ir: &IrProgram, raw_mode: bool) -> String {
    let mut out = String::with_capacity(1024);
    if raw_mode {
        let _ = writeln!(out, "# Chant IR (raw, unoptimized)");
    } else {
        let _ = writeln!(
            out,
            "# Chant IR (folded: {} constants, eliminated: {} dead instructions)",
            ir.folded_constants, ir.eliminated_instrs
        );
    }

    for task in &ir.tasks {
        let params_s: Vec<String> = task
            .params
            .iter()
            .map(|(n, t)| format!("{n}: {t}"))
            .collect();
        let ret_s = match task.return_ty {
            Some(rt) => format!(" -> {rt}"),
            None => String::new(),
        };
        if params_s.is_empty() && task.return_ty.is_none() {
            let _ = writeln!(out, "\ntask {}:", task.name);
        } else {
            let _ = writeln!(out, "\ntask {}({}){ret_s}:", task.name, params_s.join(", "));
        }
        if task.body.is_empty() {
            out.push_str("    <empty>\n");
        } else {
            format_block(&task.body, 1, &mut out);
        }
    }

    out.push_str("\nmain:\n");
    if ir.main.is_empty() {
        out.push_str("    <empty>\n");
    } else {
        format_block(&ir.main, 1, &mut out);
    }

    for test in &ir.tests {
        let _ = writeln!(out, "\ntest \"{}\":", test.name);
        if test.body.is_empty() {
            out.push_str("    <empty>\n");
        } else {
            format_block(&test.body, 1, &mut out);
        }
    }

    out
}

fn format_block(instrs: &[IrInstr], level: usize, out: &mut String) {
    for instr in instrs {
        format_instr(instr, level, out);
    }
}

fn push_indent(level: usize, out: &mut String) {
    for _ in 0..level {
        out.push_str("    ");
    }
}

impl fmt::Display for IrValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IrValue::ConstNum(n) => {
                let v = normalize_zero(*n);
                if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
                    write!(f, "{}", v as i64)
                } else {
                    write!(f, "{v}")
                }
            }
            IrValue::ConstText(s) => write!(f, "\"{}\"", escape_ir_display(s)),
            IrValue::ConstFlag(b) => write!(f, "{b}"),
            IrValue::ConstEnum {
                enum_id,
                variant_id,
            } => write!(f, "enum#{enum_id}.{variant_id}"),
            IrValue::EmbeddedAsset { id, len } => write!(f, "asset#{id}({len}B)"),
            IrValue::Temp(id) => write!(f, "t{id}"),
            IrValue::Var(name) => write!(f, "{name}"),
            IrValue::MutRef(name) => write!(f, "&{name}"),
            IrValue::Args => f.write_str("args"),
        }
    }
}

fn escape_ir_display(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x1b' => out.push_str("\\e"),
            _ => out.push(c),
        }
    }
    out
}

fn format_op(op: &IrOp) -> String {
    match op {
        IrOp::ResultOk { val, res_ty } => format!("Ok({val}): {res_ty}"),
        IrOp::ResultErr { val, res_ty } => format!("Err({val}): {res_ty}"),
        IrOp::ResultIsOk(v) => format!("is_ok({v})"),
        IrOp::ResultUnwrap(v) => format!("unwrap({v})"),
        IrOp::ResultUnwrapErr(v) => format!("unwrap_err({v})"),
        IrOp::EnumDebug { val, enum_id } => format!("debug_enum#{enum_id}({val})"),
        IrOp::RecordInit { rec_id, fields } => {
            let fs: Vec<String> = fields.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            format!("record#{rec_id}({})", fs.join(", "))
        }
        IrOp::FieldAccess { target, field, .. } => format!("{target}.{field}"),
        IrOp::TupleInit { elems, .. } => {
            let es: Vec<String> = elems.iter().map(|v| v.to_string()).collect();
            format!("({})", es.join(", "))
        }
        IrOp::TupleIndex { target, index, .. } => format!("{target}.{index}"),
        IrOp::OptionSome { val, opt_ty } => format!("Some({val}): {opt_ty}"),
        IrOp::OptionNone { opt_ty } => format!("None: {opt_ty}"),
        IrOp::OptionIsSome(v) => format!("is_some({v})"),
        IrOp::OptionUnwrap(v) => format!("unwrap_opt({v})"),
        IrOp::Value(v) => format!("const {v}"),
        IrOp::Unary { op, val } => {
            let sym = match op {
                UnaryOp::Neg => "-",
                UnaryOp::Not => "not ",
                UnaryOp::BitNot => "~",
                UnaryOp::Trim => "trim ",
                UnaryOp::Lower => "lower ",
                UnaryOp::Upper => "upper ",
            };
            format!("{sym}{val}")
        }
        IrOp::Binary { op, lhs, rhs } => {
            let sym = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Mod => "%",
                BinOp::BitAnd => "&",
                BinOp::BitOr => "|",
                BinOp::BitXor => "^",
                BinOp::Shl => "<<",
                BinOp::Shr => ">>",
                BinOp::Eq => "==",
                BinOp::Ne => "!=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "and",
                BinOp::Or => "or",
                BinOp::Is => "is",
                BinOp::Has => "has",
                BinOp::Contains => "contains",
                BinOp::StartsWith => "starts_with",
                BinOp::EndsWith => "ends_with",
                BinOp::Matches => "matches",
            };
            format!("{lhs} {sym} {rhs}")
        }
        IrOp::Interpolate { parts } => {
            let segs: Vec<String> = parts
                .iter()
                .map(|p| match p {
                    IrInterpPart::Lit(s) => format!("\"{}\"", escape_ir_display(s)),
                    IrInterpPart::Val { val, ty } => format!("[{val}: {ty}]"),
                })
                .collect();
            format!("interp({})", segs.join(", "))
        }
        IrOp::MakeList { elem, items } => {
            let items_s: Vec<String> = items.iter().map(|i| i.to_string()).collect();
            match elem {
                Some(e) => format!("list<{}> [{}]", e.to_type(), items_s.join(", ")),
                None => format!("list [{}]", items_s.join(", ")),
            }
        }
        IrOp::MakeMap(mvt) => format!("map<{}>", mvt.to_type()),
        IrOp::IsEmpty { val, .. } => format!("is_empty {val}"),
        IrOp::IsNotEmpty { val, .. } => format!("is_not_empty {val}"),
        IrOp::CountOf { val, .. } => format!("count_of {val}"),
        IrOp::Exists(val) => format!("exists {val}"),
        IrOp::NotExists(val) => format!("not_exists {val}"),
        IrOp::Call { name, args } => {
            let args_s: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            format!("call {name}({})", args_s.join(", "))
        }
        IrOp::Now => "now".to_string(),
        IrOp::Timestamp => "timestamp".to_string(),
        IrOp::Os => "os".to_string(),
        IrOp::Arch => "arch".to_string(),
        IrOp::Split { text, sep } => format!("split {text} by {sep}"),
        IrOp::Join { list, sep } => format!("join {list} with {sep}"),
        IrOp::Replace { old, new, text } => format!("replace {old} with {new} in {text}"),
        IrOp::FilesIn(dir) => format!("files_in {dir}"),
        IrOp::ListAt {
            list,
            index,
            default,
            ..
        } => match default {
            Some(d) => format!("at {index} in {list} or {d}"),
            None => format!("at {index} in {list}"),
        },
        IrOp::SliceRange { target, start, end, .. } => {
            let s = start.as_ref().map_or(String::new(), |v| format!("{v}"));
            let e = end.as_ref().map_or(String::new(), |v| format!("{v}"));
            format!("{target}[{s}..{e}]")
        }
        IrOp::BlackBox { val, .. } => format!("black_box({val})"),
    }
}

fn format_guard(guard: &IrGuard, level: usize, out: &mut String) {
    match guard {
        IrGuard::Stop { message } => {
            let _ = writeln!(out, " or stop {message}");
        }
        IrGuard::Break => {
            let _ = writeln!(out, " or break");
        }
        IrGuard::Skip => {
            let _ = writeln!(out, " or skip");
        }
        IrGuard::Block(body) => {
            out.push_str(" or:\n");
            format_block(body, level + 1, out);
        }
    }
}

fn format_instr(instr: &IrInstr, level: usize, out: &mut String) {
    push_indent(level, out);
    match instr {
        IrInstr::AssignTemp { dst, ty, op } => {
            let _ = writeln!(out, "t{dst}: {ty} = {}", format_op(op));
        }
        IrInstr::DeclVar {
            name,
            ty,
            mutable,
            val,
        } => {
            let kw = if *mutable { "let mut" } else { "let" };
            let _ = writeln!(out, "{kw} {name}: {ty} = {val}");
        }
        IrInstr::AssignVar { name, ty, op, val } => match op {
            AssignOp::Inc => {
                let _ = writeln!(out, "{name}: {ty} += 1");
            }
            AssignOp::AddAssign => {
                let v = val.as_ref().expect("AddAssign value");
                let _ = writeln!(out, "{name}: {ty} += {v}");
            }
            AssignOp::Set => {
                let v = val.as_ref().expect("Set value");
                let _ = writeln!(out, "{name}: {ty} = {v}");
            }
        },
        IrInstr::If {
            cond,
            then_body,
            else_body,
        } => {
            let _ = writeln!(out, "if {cond}:");
            format_block(then_body, level + 1, out);
            if !else_body.is_empty() {
                push_indent(level, out);
                out.push_str("else:\n");
                format_block(else_body, level + 1, out);
            }
        }
        IrInstr::Match {
            target,
            target_ty,
            arms,
        } => {
            let _ = writeln!(out, "match {target}: {target_ty}");
            for arm in arms {
                push_indent(level + 1, out);
                match &arm.pattern {
                    IrMatchPattern::Enum {
                        enum_id,
                        variant_id,
                    } => {
                        let _ = writeln!(out, "enum#{enum_id}.{variant_id} ->:");
                    }
                    IrMatchPattern::Num(n) => {
                        let _ = writeln!(out, "{n} ->:");
                    }
                    IrMatchPattern::Text(s) => {
                        let _ = writeln!(out, "\"{}\" ->:", escape_ir_display(s));
                    }
                    IrMatchPattern::Wildcard => {
                        let _ = writeln!(out, "_ ->:");
                    }
                }
                format_block(&arm.body, level + 2, out);
            }
        }
        IrInstr::Each {
            label,
            item,
            item_ty,
            list,
            body,
        } => {
            if let Some(l) = label {
                let _ = write!(out, "{l}: ");
            }
            let _ = writeln!(out, "each {item}: {} in {list}:", item_ty.to_type());
            format_block(body, level + 1, out);
        }
        IrInstr::EachFileLine {
            label,
            item,
            path,
            guard,
            body,
        } => {
            if let Some(l) = label {
                let _ = write!(out, "{l}: ");
            }
            let _ = write!(out, "each {item}: TEXT in file {path}");
            format_guard(guard, level, out);
            format_block(body, level + 1, out);
        }
        IrInstr::EachStdinLine {
            label,
            item,
            body,
        } => {
            if let Some(l) = label {
                let _ = write!(out, "{l}: ");
            }
            let _ = writeln!(out, "each {item}: TEXT in stdin:");
            format_block(body, level + 1, out);
        }
        IrInstr::Repeat { label, kind, body } => {
            if let Some(l) = label {
                let _ = write!(out, "{l}: ");
            }
            match kind {
                IrRepeatKind::Forever => out.push_str("repeat forever:\n"),
                IrRepeatKind::Times(count) => {
                    let _ = writeln!(out, "repeat {count} times:");
                }
            }
            format_block(body, level + 1, out);
        }
        IrInstr::Break(label) => match label {
            Some(l) => {
                let _ = writeln!(out, "break {l}");
            }
            None => out.push_str("break\n"),
        },
        IrInstr::Continue(label) => match label {
            Some(l) => {
                let _ = writeln!(out, "continue {l}");
            }
            None => out.push_str("continue\n"),
        },
        IrInstr::Stop { message } => {
            let _ = writeln!(out, "stop {message}");
        }
        IrInstr::Exit { code } => {
            let _ = writeln!(out, "exit {code}");
        }
        IrInstr::Sleep { duration, unit } => {
            let u = match unit {
                SleepUnit::Ms => "ms",
                SleepUnit::Sec => "s",
            };
            let _ = writeln!(out, "sleep {duration} {u}");
        }
        IrInstr::CallTask { name, args } => {
            let args_s: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            if args_s.is_empty() {
                let _ = writeln!(out, "call {name}");
            } else {
                let _ = writeln!(out, "call {name}({})", args_s.join(", "));
            }
        }
        IrInstr::Return { val, .. } => match val {
            Some(v) => {
                let _ = writeln!(out, "return {v}");
            }
            None => out.push_str("return\n"),
        },
        IrInstr::Defer(body) => {
            out.push_str("defer:\n");
            format_block(body, level + 1, out);
        }
        IrInstr::ErrDefer(body) => {
            out.push_str("errdefer:\n");
            format_block(body, level + 1, out);
        }
        IrInstr::Show { val, ty } => {
            let _ = writeln!(out, "show [{ty}] {val}");
        }
        IrInstr::FieldAssign {
            target,
            field,
            op,
            val,
            ..
        } => {
            let op_s = match op {
                AssignOp::Set => "=",
                AssignOp::AddAssign => "+=",
                AssignOp::Inc => "++",
            };
            if let Some(v) = val {
                let _ = writeln!(out, "{target}.{field} {op_s} {v}");
            } else {
                let _ = writeln!(out, "{target}.{field}{op_s}");
            }
        }
        IrInstr::Ask {
            prompt,
            target,
            guard,
            ..
        } => {
            let _ = write!(out, "ask {prompt} -> {target}");
            format_guard(guard, level, out);
        }
        IrInstr::ToNumber {
            source,
            target,
            guard,
            ..
        } => {
            let _ = write!(out, "to_number {source} -> {target}");
            format_guard(guard, level, out);
        }
        IrInstr::ToText {
            source,
            target,
            ..
        } => {
            let _ = writeln!(out, "to_text {source} -> {target}");
        }
        IrInstr::ToFlag {
            source,
            target,
            guard,
            ..
        } => {
            let _ = write!(out, "to_flag {source} -> {target}");
            format_guard(guard, level, out);
        }
        IrInstr::Read {
            mode,
            path,
            target,
            guard,
            ..
        } => {
            let m = match mode {
                ReadMode::Text => "text",
                ReadMode::Lines => "lines",
            };
            let _ = write!(out, "read_{m} {path} -> {target}");
            format_guard(guard, level, out);
        }
        IrInstr::Write {
            content,
            path,
            append,
            guard,
        } => {
            let verb = if *append { "append" } else { "write" };
            let _ = write!(out, "{verb} {content} -> {path}");
            format_guard(guard, level, out);
        }
        IrInstr::Capture {
            mode,
            command,
            target,
            guard,
            ..
        } => {
            let m = match mode {
                ReadMode::Text => "text",
                ReadMode::Lines => "lines",
            };
            let _ = write!(out, "capture_{m} {command} -> {target}");
            format_guard(guard, level, out);
        }
        IrInstr::CaptureExec {
            args,
            target,
            guard,
            ..
        } => {
            let _ = write!(out, "capture_exec {args} -> {target}");
            format_guard(guard, level, out);
        }
        IrInstr::RunShell {
            command,
            target,
            guard,
        } => {
            match target {
                Some((t, _)) => {
                    let _ = write!(out, "run_shell {command} -> {t}");
                }
                None => {
                    let _ = write!(out, "run_shell {command}");
                }
            }
            format_guard(guard, level, out);
        }
        IrInstr::RunExec { args, guard } => {
            let _ = write!(out, "run_exec {args}");
            format_guard(guard, level, out);
        }
        IrInstr::Env {
            name,
            target,
            default_val,
            guard,
            ..
        } => {
            if let Some(d) = default_val {
                let _ = write!(out, "env {name} or {d} -> {target}");
            } else {
                let _ = write!(out, "env {name} -> {target}");
            }
            format_guard(guard, level, out);
        }
        IrInstr::Arg {
            index,
            target,
            default_val,
            guard,
            ..
        } => {
            if let Some(d) = default_val {
                let _ = write!(out, "arg {index} or {d} -> {target}");
            } else {
                let _ = write!(out, "arg {index} -> {target}");
            }
            format_guard(guard, level, out);
        }
        IrInstr::ListAdd { list, elem_ty, val } => {
            let _ = writeln!(out, "list_add<{}> {list}, {val}", elem_ty.to_type());
        }
        IrInstr::ListRemove { list, elem_ty, val } => {
            let _ = writeln!(out, "list_remove<{}> {list}, {val}", elem_ty.to_type());
        }
        IrInstr::MapSet {
            map,
            val_ty,
            key,
            val,
        } => {
            let _ = writeln!(out, "map_set<{}> {map}[{key}] = {val}", val_ty.to_type());
        }
        IrInstr::MapRemove { map, val_ty, key } => {
            let _ = writeln!(out, "map_remove<{}> {map}[{key}]", val_ty.to_type());
        }
        IrInstr::MapGet {
            map,
            val_ty,
            key,
            target,
            default_val,
            guard,
            ..
        } => {
            let _ = write!(out, "map_get<{}> {map}[{key}]", val_ty.to_type());
            if let Some(def_val) = default_val {
                let _ = writeln!(out, " or {def_val} -> {target}");
            } else {
                let _ = write!(out, " -> {target}");
                if let Some(g) = guard {
                    format_guard(g, level, out);
                } else {
                    out.push('\n');
                }
            }
        }
        IrInstr::ListGet {
            list,
            elem_ty,
            index,
            target,
            default_val,
            guard,
            ..
        } => {
            let _ = write!(out, "list_get<{}> {list}[{index}]", elem_ty.to_type());
            if let Some(def_val) = default_val {
                let _ = writeln!(out, " or {def_val} -> {target}");
            } else {
                let _ = write!(out, " -> {target}");
                if let Some(g) = guard {
                    format_guard(g, level, out);
                } else {
                    out.push('\n');
                }
            }
        }
        IrInstr::SplitDestruct {
            text,
            sep,
            targets,
            guard,
        } => {
            let names: Vec<&str> = targets.iter().map(|(n, _)| n.as_str()).collect();
            let _ = write!(out, "split {text} by {sep} -> [{}]", names.join(", "));
            format_guard(guard, level, out);
        }
        IrInstr::EachMap {
            label,
            item,
            map,
            val_ty,
            body,
        } => {
            if let Some(l) = label {
                let _ = write!(out, "{l}: ");
            }
            let _ = writeln!(out, "each_key {item} in {map}<{}>:", val_ty.to_type());
            format_block(body, level + 1, out);
        }
        IrInstr::EachSlice {
            label,
            item,
            slice,
            body,
        } => {
            if let Some(l) = label {
                let _ = write!(out, "{l}: ");
            }
            let _ = writeln!(out, "each_byte {item}: SLICE in {slice}:");
            format_block(body, level + 1, out);
        }
        IrInstr::Extract {
            keys,
            source,
            target,
            guard,
            ..
        } => {
            let _ = write!(out, "extract {{{}}} from {source} -> {target}", keys.join(", "));
            format_guard(guard, level, out);
        }
        IrInstr::Assert { cond, line } => {
            let _ = writeln!(out, "assert {cond} (line {line})");
        }
        IrInstr::AssertEq {
            actual,
            expected,
            line,
            ..
        } => {
            let _ = writeln!(out, "assert_eq({actual}, {expected}) (line {line})");
        }
    }
}

/// Returns `true` only when an IR instruction is a pure, cheap flag op
/// safe to inline directly into C `&&` / `||` expressions.
fn is_pure_inlineable_flag_ir(instr: &IrInstr) -> bool {
    matches!(
        instr,
        IrInstr::AssignTemp {
            ty: Type::Flag,
            op: IrOp::Value(_)
                | IrOp::Unary {
                    op: UnaryOp::Not,
                    ..
                }
                | IrOp::IsEmpty { .. }
                | IrOp::IsNotEmpty { .. }
                | IrOp::Binary {
                    op: BinOp::Eq
                        | BinOp::Ne
                        | BinOp::Is
                        | BinOp::Lt
                        | BinOp::Le
                        | BinOp::Gt
                        | BinOp::Ge
                        | BinOp::And
                        | BinOp::Or
                        | BinOp::StartsWith
                        | BinOp::EndsWith
                        | BinOp::Contains
                        | BinOp::Has,
                    ..
                },
            ..
        }
    )
}
