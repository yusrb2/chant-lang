use std::fmt::{self, Write};

use crate::ast::{
    AssignOp, BinOp, ElemType, ExprId, ExprKind, Guard, MapValType, ReadMode, RepeatKind,
    SleepUnit, StmtId, StmtKind, Type, UnaryOp,
};
use crate::checker::CheckedProgram;
use crate::lexer::InterpPart;
use crate::span::Span;

/// Top-level typed Intermediate Representation of a Chant program.
#[derive(Debug, Clone, PartialEq)]
pub struct IrProgram {
    pub tasks: Vec<IrTask>,
    pub main: Vec<IrInstr>,
    pub folded_constants: usize,
    pub eliminated_instrs: usize,
}

/// Reusable `task` block lowered to typed IR.
#[derive(Debug, Clone, PartialEq)]
pub struct IrTask {
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub return_ty: Option<Type>,
    pub body: Vec<IrInstr>,
}

/// Atomic operand in Chant IR (literal constant, SSA-style temp, named variable, or CLI `args`).
#[derive(Debug, Clone, PartialEq)]
pub enum IrValue {
    ConstNum(f64),
    ConstText(String),
    ConstFlag(bool),
    Temp(u32),
    Var(String),
    Args,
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
    If {
        cond: IrValue,
        then_body: Vec<IrInstr>,
        else_body: Vec<IrInstr>,
    },
    Each {
        item: String,
        item_ty: ElemType,
        list: IrValue,
        body: Vec<IrInstr>,
    },
    Repeat {
        kind: IrRepeatKind,
        body: Vec<IrInstr>,
    },
    Break,
    Continue,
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
        guard: IrGuard,
    },
    Arg {
        index: IrValue,
        target: String,
        target_is_decl: bool,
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
    EachMap {
        item: String,
        map: String,
        val_ty: MapValType,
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
}

/// Lowers a validated AST into typed Chant IR instructions.
pub fn lower_to_ir(checked: &CheckedProgram<'_>) -> IrProgram {
    let mut lowerer = Lowerer {
        checked,
        next_temp: 0,
        scopes: vec![Vec::with_capacity(16)],
    };

    let root = checked.program.root.clone();
    let mut tasks = Vec::new();
    for &id in &root {
        if let StmtKind::Task {
            name,
            params,
            return_ty,
            body,
            ..
        } = &checked.program.stmt(id).kind
        {
            let mut task_scope = Vec::with_capacity(params.len());
            let mut ir_params = Vec::with_capacity(params.len());
            for p in params {
                task_scope.push(ScopedVar {
                    name: p.name.to_string(),
                    ty: p.ty,
                });
                ir_params.push((p.name.to_string(), p.ty));
            }
            let saved_scopes = std::mem::replace(&mut lowerer.scopes, vec![task_scope]);
            let mut task_body = Vec::with_capacity(body.len() * 2);
            lowerer.lower_block(body, &mut task_body);
            lowerer.scopes = saved_scopes;
            tasks.push(IrTask {
                name: (*name).to_string(),
                params: ir_params,
                return_ty: *return_ty,
                body: task_body,
            });
        }
    }

    let mut main = Vec::with_capacity(root.len() * 2);
    lowerer.lower_block(&root, &mut main);

    IrProgram {
        tasks,
        main,
        folded_constants: 0,
        eliminated_instrs: 0,
    }
}

impl<'a, 'src> Lowerer<'a, 'src> {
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
        for &id in stmts {
            self.lower_stmt(id, out);
        }
    }

    fn lower_stmt(&mut self, stmt_id: StmtId, out: &mut Vec<IrInstr>) {
        let stmt = self.checked.program.stmt(stmt_id).clone();
        match stmt.kind {
            StmtKind::Task { .. } => {
                // Emitted into `IrProgram::tasks` before lowering `main`.
            }

            StmtKind::Decl {
                mutable,
                name,
                name_span,
                value,
            } => {
                let expr_ty = self.expr_type(value);
                let ty = self.resolved_symbol_type(name, name_span, expr_ty);
                let val = self.lower_expr_with_hint(value, Some(ty), out);
                self.register_var(name, ty);
                out.push(IrInstr::DeclVar {
                    name: name.to_string(),
                    ty,
                    mutable,
                    val,
                });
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
                let ir_guard = self.lower_guard(guard);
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
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::ToNumber {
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

            StmtKind::Break => out.push(IrInstr::Break),
            StmtKind::Skip => out.push(IrInstr::Continue),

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

            StmtKind::Repeat { kind, body } => {
                let ir_kind = match kind {
                    RepeatKind::Forever => IrRepeatKind::Forever,
                    RepeatKind::Times(count) => IrRepeatKind::Times(self.lower_expr(count, out)),
                };
                self.push_scope();
                let mut ir_body = Vec::with_capacity(body.len());
                self.lower_block(&body, &mut ir_body);
                self.pop_scope();
                out.push(IrInstr::Repeat {
                    kind: ir_kind,
                    body: ir_body,
                });
            }

            StmtKind::Each {
                item, list, body, ..
            } => {
                match self.lookup_var(list).map(|v| v.ty) {
                    Some(Type::MapText) => {
                        self.push_scope();
                        self.register_var(item, Type::Text);
                        let mut ir_body = Vec::with_capacity(body.len());
                        self.lower_block(&body, &mut ir_body);
                        self.pop_scope();
                        out.push(IrInstr::EachMap {
                            item: item.to_string(),
                            map: list.to_string(),
                            val_ty: MapValType::Text,
                            body: ir_body,
                        });
                    }
                    Some(Type::MapNumber) => {
                        self.push_scope();
                        self.register_var(item, Type::Text);
                        let mut ir_body = Vec::with_capacity(body.len());
                        self.lower_block(&body, &mut ir_body);
                        self.pop_scope();
                        out.push(IrInstr::EachMap {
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
                        let mut ir_body = Vec::with_capacity(body.len());
                        self.lower_block(&body, &mut ir_body);
                        self.pop_scope();
                        out.push(IrInstr::Each {
                            item: item.to_string(),
                            item_ty,
                            list: list_val,
                            body: ir_body,
                        });
                    }
                }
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
                guard,
                ..
            } => {
                let name_val = self.lower_expr(name, out);
                let target_is_decl = self.bind_target(target, Type::Text);
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::Env {
                    name: name_val,
                    target: target.to_string(),
                    target_is_decl,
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

            StmtKind::Arg {
                index,
                target,
                guard,
                ..
            } => {
                let idx_val = self.lower_expr(index, out);
                let target_is_decl = self.bind_target(target, Type::Text);
                let ir_guard = self.lower_guard(guard);
                out.push(IrInstr::Arg {
                    index: idx_val,
                    target: target.to_string(),
                    target_is_decl,
                    guard: ir_guard,
                });
            }

            StmtKind::Do { name, .. } => {
                out.push(IrInstr::CallTask {
                    name: name.to_string(),
                    args: Vec::new(),
                });
            }

            StmtKind::Call { name, args, .. } => {
                let mut ir_args = Vec::with_capacity(args.len());
                for a in args {
                    ir_args.push(self.lower_expr(a, out));
                }
                out.push(IrInstr::CallTask {
                    name: name.to_string(),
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
                let val_ty = match self.lookup_var(map).map(|v| v.ty) {
                    Some(Type::MapNumber) => MapValType::Number,
                    _ => MapValType::Text,
                };
                let key_val = self.lower_expr(key, out);
                let def_ir = default_val.map(|id| self.lower_expr(id, out));
                let target_is_decl = self.bind_target(target, val_ty.to_type());
                let guard_ir = if def_ir.is_some() {
                    None
                } else {
                    Some(self.lower_guard(guard))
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
        }
    }

    fn lower_guard(&mut self, guard: Option<Guard>) -> IrGuard {
        match guard {
            None => IrGuard::Skip,
            Some(Guard::Skip { .. }) => IrGuard::Skip,
            Some(Guard::Stop { message, .. }) => {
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
            ExprKind::Var(name) => IrValue::Var(name.to_string()),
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
            ExprKind::Str { raw, parts } => {
                let has_vars = parts.iter().any(|p| matches!(p, InterpPart::Var(_, _)));
                if !has_vars {
                    return IrValue::ConstText(unescape_chant_str(raw));
                }
                let mut ir_parts = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        InterpPart::Lit(lit) => ir_parts.push(IrInterpPart::Lit(unescape_chant_str(lit))),
                        InterpPart::Var(name, _) => {
                            let ty = self
                                .lookup_var(name)
                                .map(|v| v.ty)
                                .unwrap_or(Type::Text);
                            ir_parts.push(IrInterpPart::Val {
                                val: IrValue::Var(name.to_string()),
                                ty,
                            });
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
                let ty = self.expr_type(expr_id);
                let mut ir_args = Vec::with_capacity(args.len());
                for a in args {
                    ir_args.push(self.lower_expr(a, out));
                }
                let dst = self.alloc_temp();
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: IrOp::Call {
                        name: name.to_string(),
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

/// Decodes Chant string literal escapes (`\"`, `\\`, `\n`, `\t`, `\r`) into actual characters.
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
            IrValue::Temp(id) => write!(f, "t{id}"),
            IrValue::Var(name) => write!(f, "{name}"),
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
            _ => out.push(c),
        }
    }
    out
}

fn format_op(op: &IrOp) -> String {
    match op {
        IrOp::Value(v) => format!("const {v}"),
        IrOp::Unary { op, val } => {
            let sym = match op {
                UnaryOp::Neg => "-",
                UnaryOp::Not => "not ",
                UnaryOp::Trim => "trim ",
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
    }
}

fn format_guard(guard: &IrGuard, level: usize, out: &mut String) {
    match guard {
        IrGuard::Stop { message } => {
            let _ = writeln!(out, " or stop {message}");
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
        IrInstr::Each {
            item,
            item_ty,
            list,
            body,
        } => {
            let _ = writeln!(out, "each {item}: {} in {list}:", item_ty.to_type());
            format_block(body, level + 1, out);
        }
        IrInstr::Repeat { kind, body } => {
            match kind {
                IrRepeatKind::Forever => out.push_str("repeat forever:
"),
                IrRepeatKind::Times(count) => {
                    let _ = writeln!(out, "repeat {count} times:");
                }
            }
            format_block(body, level + 1, out);
        }
        IrInstr::Break => out.push_str("break\n"),
        IrInstr::Continue => out.push_str("continue\n"),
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
        IrInstr::Show { val, ty } => {
            let _ = writeln!(out, "show [{ty}] {val}");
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
            guard,
            ..
        } => {
            let _ = write!(out, "env {name} -> {target}");
            format_guard(guard, level, out);
        }
        IrInstr::Arg {
            index,
            target,
            guard,
            ..
        } => {
            let _ = write!(out, "arg {index} -> {target}");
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
        IrInstr::EachMap {
            item,
            map,
            val_ty,
            body,
        } => {
            let _ = writeln!(out, "each_key {item} in {map}<{}>:", val_ty.to_type());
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
    }
}
