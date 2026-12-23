use std::collections::{HashMap, HashSet};

use crate::ast::{AssignOp, BinOp, UnaryOp};
use crate::ir::{
    normalize_zero, IrGuard, IrInstr, IrInterpPart, IrMatchArm, IrOp, IrProgram, IrRepeatKind,
    IrTask, IrValue,
};

#[derive(Debug, Clone, PartialEq)]
enum ConstInfo {
    Num(f64),
    Text(String),
    Flag(bool),
    Enum(u16, u16),
    ListLen(usize),
}

impl ConstInfo {
    fn to_scalar_value(&self) -> Option<IrValue> {
        match self {
            ConstInfo::Num(n) => Some(IrValue::ConstNum(*n)),
            ConstInfo::Text(s) => Some(IrValue::ConstText(s.clone())),
            ConstInfo::Flag(b) => Some(IrValue::ConstFlag(*b)),
            ConstInfo::Enum(e, v) => Some(IrValue::ConstEnum {
                enum_id: *e,
                variant_id: *v,
            }),
            ConstInfo::ListLen(_) => None,
        }
    }
}

#[derive(Default)]
struct OptStats {
    folded: usize,
    eliminated: usize,
}

/// Runs iterative constant folding, algebraic simplification, immutable constant
/// propagation, and dead code elimination over a typed Chant IR program.
fn block_is_pure(instrs: &[IrInstr], pure_tasks: &HashSet<String>) -> bool {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { op, .. } => match op {
                IrOp::Call { name, .. } => {
                    if !pure_tasks.contains(name) {
                        return false;
                    }
                }
                IrOp::FilesIn { .. } => return false,
                _ => {}
            },
            IrInstr::DeclVar { .. }
            | IrInstr::AssignVar { .. }
            | IrInstr::Break(_)
            | IrInstr::Continue(_)
            | IrInstr::Return { .. } => {}
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                if !block_is_pure(then_body, pure_tasks) || !block_is_pure(else_body, pure_tasks) {
                    return false;
                }
            }
            IrInstr::Match { arms, .. } => {
                if !arms.iter().all(|a| block_is_pure(&a.body, pure_tasks)) {
                    return false;
                }
            }
            IrInstr::Repeat { body, .. }
            | IrInstr::Each { body, .. }
            | IrInstr::EachMap { body, .. }
            | IrInstr::EachSlice { body, .. }
            | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                if !block_is_pure(body, pure_tasks) {
                    return false;
                }
            }
            IrInstr::CallTask { name, .. } => {
                if !pure_tasks.contains(name) {
                    return false;
                }
            }
            IrInstr::EachFileLine { .. }
            | IrInstr::EachStdinLine { .. }
            | IrInstr::Show { .. }
            | IrInstr::Stop { .. }
            | IrInstr::Exit { .. }
            | IrInstr::Sleep { .. }
            | IrInstr::Ask { .. }
            | IrInstr::ToNumber { .. }
            | IrInstr::ToText { .. }
            | IrInstr::ToFlag { .. }
            | IrInstr::Read { .. }
            | IrInstr::Write { .. }
            | IrInstr::Capture { .. }
            | IrInstr::CaptureExec { .. }
            | IrInstr::RunShell { .. }
            | IrInstr::RunExec { .. }
            | IrInstr::Env { .. }
            | IrInstr::Arg { .. }
            | IrInstr::ListAdd { .. }
            | IrInstr::ListRemove { .. }
            | IrInstr::MapSet { .. }
            | IrInstr::MapRemove { .. }
            | IrInstr::MapGet { .. }
            | IrInstr::ListGet { .. }
            | IrInstr::SplitDestruct { .. }
            | IrInstr::Extract { .. }
            | IrInstr::Assert { .. }
            | IrInstr::AssertEq { .. }
            | IrInstr::FieldAssign { .. } => return false,
        }
    }
    true
}

fn compute_pure_tasks(tasks: &[IrTask]) -> HashSet<String> {
    let mut pure: HashSet<String> = tasks.iter().map(|t| t.name.clone()).collect();
    loop {
        let mut changed = false;
        for t in tasks {
            if pure.contains(&t.name) && !block_is_pure(&t.body, &pure) {
                pure.remove(&t.name);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    pure
}

pub fn optimize_ir(program: &mut IrProgram) {
    for _ in 0..8 {
        let mut stats = OptStats::default();
        let pure_tasks = compute_pure_tasks(&program.tasks);

        let mut main_const_temps = HashMap::new();
        let mut main_const_vars = HashMap::new();
        let mut main_not_origins = HashMap::new();
        let mut folded_main = Vec::with_capacity(program.main.len());
        fold_block(
            std::mem::take(&mut program.main),
            &mut main_const_temps,
            &mut main_const_vars,
            &mut main_not_origins,
            &mut folded_main,
            &mut stats,
        );

        let task_map: HashMap<String, IrTask> = program
            .tasks
            .iter()
            .map(|t| (t.name.clone(), t.clone()))
            .collect();
        fold_pure_calls_block(&mut folded_main, &task_map, &pure_tasks, &mut stats.folded);

        let mut task_free_vars = HashSet::new();
        for task in &mut program.tasks {
            let free = optimize_task(task, &main_const_vars, &pure_tasks, &mut stats);
            fold_pure_calls_block(&mut task.body, &task_map, &pure_tasks, &mut stats.folded);
            task_free_vars.extend(free);
        }
        for test in &mut program.tests {
            let mut const_temps = HashMap::new();
            let mut const_vars = main_const_vars.clone();
            let mut not_origins = HashMap::new();
            let mut folded_body = Vec::with_capacity(test.body.len());
            fold_block(
                std::mem::take(&mut test.body),
                &mut const_temps,
                &mut const_vars,
                &mut not_origins,
                &mut folded_body,
                &mut stats,
            );
            let body_cse = cse_pure_block(folded_body, &pure_tasks, &mut stats.folded);
            let mut live_temps = HashSet::new();
            let mut live_vars = HashSet::new();
            test.body = dce_block(body_cse, &mut live_temps, &mut live_vars, &pure_tasks, &mut stats.eliminated);
            task_free_vars.extend(live_vars);
        }

        let main_cse = cse_pure_block(folded_main, &pure_tasks, &mut stats.folded);
        let mut main_live_temps = HashSet::new();
        let mut main_live_vars = task_free_vars;
        program.main = dce_block(
            main_cse,
            &mut main_live_temps,
            &mut main_live_vars,
            &pure_tasks,
            &mut stats.eliminated,
        );

        let keep_tasks = reachable_task_names(program, true);
        if keep_tasks.len() < program.tasks.len() {
            let before = program.tasks.len();
            program.tasks.retain(|t| keep_tasks.contains(&t.name));
            stats.eliminated += before - program.tasks.len();
        }

        program.folded_constants += stats.folded;
        program.eliminated_instrs += stats.eliminated;

        if stats.folded == 0 && stats.eliminated == 0 {
            break;
        }
    }
}

/// Computes all `IrTask` names transitively reachable from `main` (and `tests` when `include_tests`).
pub fn reachable_task_names(ir: &IrProgram, include_tests: bool) -> HashSet<String> {
    fn scan_guard(guard: &IrGuard, out: &mut Vec<String>) {
        if let IrGuard::Block(b) = guard {
            scan_block(b, out);
        }
    }
    fn scan_block(instrs: &[IrInstr], out: &mut Vec<String>) {
        for instr in instrs {
            match instr {
                IrInstr::AssignTemp {
                    op: IrOp::Call { name, .. },
                    ..
                }
                | IrInstr::CallTask { name, .. } => out.push(name.clone()),
                IrInstr::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    scan_block(then_body, out);
                    scan_block(else_body, out);
                }
                IrInstr::Match { arms, .. } => {
                    for arm in arms {
                        scan_block(&arm.body, out);
                    }
                }
                IrInstr::Each { body, .. }
                | IrInstr::EachMap { body, .. }
                | IrInstr::EachSlice { body, .. }
                | IrInstr::EachStdinLine { body, .. }
                | IrInstr::Repeat { body, .. }
                | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => scan_block(body, out),
                IrInstr::EachFileLine { guard, body, .. } => {
                    scan_guard(guard, out);
                    scan_block(body, out);
                }
                IrInstr::Ask { guard, .. }
                | IrInstr::ToNumber { guard, .. }
                | IrInstr::ToFlag { guard, .. }
                | IrInstr::Read { guard, .. }
                | IrInstr::Write { guard, .. }
                | IrInstr::Capture { guard, .. }
                | IrInstr::RunShell { guard, .. }
                | IrInstr::RunExec { guard, .. }
                | IrInstr::CaptureExec { guard, .. }
                | IrInstr::Env { guard, .. }
                | IrInstr::Arg { guard, .. }
                | IrInstr::Extract { guard, .. }
                | IrInstr::SplitDestruct { guard, .. } => scan_guard(guard, out),
                IrInstr::MapGet { guard: Some(g), .. }
                | IrInstr::ListGet { guard: Some(g), .. } => scan_guard(g, out),
                _ => {}
            }
        }
    }

    let task_map: HashMap<&str, &[IrInstr]> = ir
        .tasks
        .iter()
        .map(|t| (t.name.as_str(), t.body.as_slice()))
        .collect();
    let mut visited = HashSet::new();
    let mut worklist = Vec::new();
    scan_block(&ir.main, &mut worklist);
    if include_tests {
        for test in &ir.tests {
            scan_block(&test.body, &mut worklist);
        }
        for bench in &ir.benches {
            scan_block(&bench.body, &mut worklist);
        }
    }
    while let Some(name) = worklist.pop() {
        if !visited.insert(name.clone()) {
            continue;
        }
        if let Some(body) = task_map.get(name.as_str()) {
            scan_block(body, &mut worklist);
        }
    }
    visited
}

fn optimize_task(
    task: &mut IrTask,
    global_consts: &HashMap<String, ConstInfo>,
    pure_tasks: &HashSet<String>,
    stats: &mut OptStats,
) -> HashSet<String> {
    let mut const_temps = HashMap::new();
    let mut const_vars = global_consts.clone();
    for (p_name, _) in &task.params {
        const_vars.remove(p_name);
    }
    let mut not_origins = HashMap::new();
    let mut folded_body = Vec::with_capacity(task.body.len());
    fold_block(
        std::mem::take(&mut task.body),
        &mut const_temps,
        &mut const_vars,
        &mut not_origins,
        &mut folded_body,
        stats,
    );
    let body_cse = cse_pure_block(folded_body, pure_tasks, &mut stats.folded);
    let mut live_temps = HashSet::new();
    let mut live_vars = HashSet::new();
    task.body = dce_block(body_cse, &mut live_temps, &mut live_vars, pure_tasks, &mut stats.eliminated);
    for (p_name, _) in &task.params {
        live_vars.remove(p_name);
    }
    live_vars
}

fn resolve_val(
    val: &IrValue,
    const_temps: &HashMap<u32, ConstInfo>,
    const_vars: &HashMap<String, ConstInfo>,
    stats: &mut OptStats,
) -> IrValue {
    match val {
        IrValue::Temp(id) => {
            if let Some(sv) = const_temps.get(id).and_then(ConstInfo::to_scalar_value) {
                sv
            } else {
                val.clone()
            }
        }
        IrValue::Var(name) => {
            if let Some(sv) = const_vars.get(name).and_then(ConstInfo::to_scalar_value) {
                stats.folded += 1;
                sv
            } else {
                val.clone()
            }
        }
        _ => val.clone(),
    }
}

fn lookup_list_len(
    val: &IrValue,
    const_temps: &HashMap<u32, ConstInfo>,
    const_vars: &HashMap<String, ConstInfo>,
) -> Option<usize> {
    match val {
        IrValue::Temp(id) => match const_temps.get(id) {
            Some(ConstInfo::ListLen(len)) => Some(*len),
            _ => None,
        },
        IrValue::Var(name) => match const_vars.get(name) {
            Some(ConstInfo::ListLen(len)) => Some(*len),
            _ => None,
        },
        _ => None,
    }
}

fn fold_block(
    instrs: Vec<IrInstr>,
    const_temps: &mut HashMap<u32, ConstInfo>,
    const_vars: &mut HashMap<String, ConstInfo>,
    not_origins: &mut HashMap<u32, IrValue>,
    out: &mut Vec<IrInstr>,
    stats: &mut OptStats,
) {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                let (folded_op, did_fold) = fold_op(op, const_temps, const_vars, not_origins, stats);
                if did_fold {
                    stats.folded += 1;
                }
                match &folded_op {
                    IrOp::Value(IrValue::ConstNum(n)) => {
                        const_temps.insert(dst, ConstInfo::Num(*n));
                    }
                    IrOp::Value(IrValue::ConstText(s)) => {
                        const_temps.insert(dst, ConstInfo::Text(s.clone()));
                    }
                    IrOp::Value(IrValue::ConstFlag(b)) => {
                        const_temps.insert(dst, ConstInfo::Flag(*b));
                    }
                    IrOp::Value(IrValue::ConstEnum {
                        enum_id,
                        variant_id,
                    }) => {
                        const_temps.insert(dst, ConstInfo::Enum(*enum_id, *variant_id));
                    }
                    IrOp::MakeList { items, .. } => {
                        const_temps.insert(dst, ConstInfo::ListLen(items.len()));
                    }
                    IrOp::Unary {
                        op: UnaryOp::Not,
                        val,
                    } => {
                        not_origins.insert(dst, val.clone());
                    }
                    _ => {
                        const_temps.remove(&dst);
                    }
                }
                out.push(IrInstr::AssignTemp {
                    dst,
                    ty,
                    op: folded_op,
                });
            }

            IrInstr::DeclVar {
                name,
                ty,
                mutable,
                val,
            } => {
                let val = resolve_val(&val, const_temps, const_vars, stats);
                if !mutable {
                    match &val {
                        IrValue::ConstNum(n) => {
                            const_vars.insert(name.clone(), ConstInfo::Num(*n));
                        }
                        IrValue::ConstText(s) => {
                            const_vars.insert(name.clone(), ConstInfo::Text(s.clone()));
                        }
                        IrValue::ConstFlag(b) => {
                            const_vars.insert(name.clone(), ConstInfo::Flag(*b));
                        }
                        IrValue::ConstEnum {
                            enum_id,
                            variant_id,
                        } => {
                            const_vars
                                .insert(name.clone(), ConstInfo::Enum(*enum_id, *variant_id));
                        }
                        IrValue::Temp(id) => {
                            if let Some(info) = const_temps.get(id) {
                                const_vars.insert(name.clone(), info.clone());
                            } else {
                                const_vars.remove(&name);
                            }
                        }
                        _ => {
                            const_vars.remove(&name);
                        }
                    }
                } else {
                    const_vars.remove(&name);
                }
                out.push(IrInstr::DeclVar {
                    name,
                    ty,
                    mutable,
                    val,
                });
            }

            IrInstr::AssignVar { name, ty, op, val } => {
                let val = val.map(|v| resolve_val(&v, const_temps, const_vars, stats));
                const_vars.remove(&name);
                out.push(IrInstr::AssignVar { name, ty, op, val });
            }

            IrInstr::FieldAssign {
                target,
                rec_id,
                field,
                op,
                val,
            } => {
                let val = val.map(|v| resolve_val(&v, const_temps, const_vars, stats));
                const_vars.remove(&target);
                out.push(IrInstr::FieldAssign {
                    target,
                    rec_id,
                    field,
                    op,
                    val,
                });
            }

            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                let cond = resolve_val(&cond, const_temps, const_vars, stats);
                match cond {
                    IrValue::ConstFlag(true) => {
                        stats.eliminated += 1 + count_instrs(&else_body);
                        let mut child_temps = const_temps.clone();
                        let mut child_vars = const_vars.clone();
                        let mut child_nots = not_origins.clone();
                        fold_block(
                            then_body,
                            &mut child_temps,
                            &mut child_vars,
                            &mut child_nots,
                            out,
                            stats,
                        );
                    }
                    IrValue::ConstFlag(false) => {
                        stats.eliminated += 1 + count_instrs(&then_body);
                        let mut child_temps = const_temps.clone();
                        let mut child_vars = const_vars.clone();
                        let mut child_nots = not_origins.clone();
                        fold_block(
                            else_body,
                            &mut child_temps,
                            &mut child_vars,
                            &mut child_nots,
                            out,
                            stats,
                        );
                    }
                    other => {
                        let mut then_folded = Vec::with_capacity(then_body.len());
                        fold_block(
                            then_body,
                            &mut const_temps.clone(),
                            &mut const_vars.clone(),
                            &mut not_origins.clone(),
                            &mut then_folded,
                            stats,
                        );
                        let mut else_folded = Vec::with_capacity(else_body.len());
                        fold_block(
                            else_body,
                            &mut const_temps.clone(),
                            &mut const_vars.clone(),
                            &mut not_origins.clone(),
                            &mut else_folded,
                            stats,
                        );
                        out.push(IrInstr::If {
                            cond: other,
                            then_body: then_folded,
                            else_body: else_folded,
                        });
                    }
                }
            }

            IrInstr::Match {
                target,
                target_ty,
                arms,
            } => {
                let target = resolve_val(&target, const_temps, const_vars, stats);
                let mut folded_arms = Vec::with_capacity(arms.len());
                for arm in arms {
                    let mut arm_folded = Vec::with_capacity(arm.body.len());
                    fold_block(
                        arm.body,
                        &mut const_temps.clone(),
                        &mut const_vars.clone(),
                        &mut not_origins.clone(),
                        &mut arm_folded,
                        stats,
                    );
                    folded_arms.push(IrMatchArm {
                        pattern: arm.pattern,
                        body: arm_folded,
                    });
                }
                const_vars.clear();
                out.push(IrInstr::Match {
                    target,
                    target_ty,
                    arms: folded_arms,
                });
            }

            IrInstr::Repeat { label, kind, body } => {
                let kind = match kind {
                    IrRepeatKind::Forever => IrRepeatKind::Forever,
                    IrRepeatKind::Times(c) => {
                        IrRepeatKind::Times(resolve_val(&c, const_temps, const_vars, stats))
                    }
                };
                let mut child_vars = const_vars.clone();
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut child_vars,
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::Repeat {
                    label,
                    kind,
                    body: child_body,
                });
            }

            IrInstr::Each {
                label,
                item,
                item_ty,
                list,
                body,
            } => {
                // Only invalidate mutable loop state; immutable outer vars remain constant.
                let mut child_vars = const_vars.clone();
                child_vars.remove(&item);
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut child_vars,
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::Each {
                    label,
                    item,
                    item_ty,
                    list,
                    body: child_body,
                });
            }

            IrInstr::EachFileLine {
                label,
                item,
                path,
                guard,
                body,
            } => {
                let path = resolve_val(&path, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                let mut child_vars = const_vars.clone();
                child_vars.remove(&item);
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut child_vars,
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::EachFileLine {
                    label,
                    item,
                    path,
                    guard,
                    body: child_body,
                });
            }

            IrInstr::EachStdinLine { label, item, body } => {
                let mut child_vars = const_vars.clone();
                child_vars.remove(&item);
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut child_vars,
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::EachStdinLine {
                    label,
                    item,
                    body: child_body,
                });
            }

            IrInstr::Show { val, ty } => {
                let val = resolve_val(&val, const_temps, const_vars, stats);
                out.push(IrInstr::Show { val, ty });
            }

            IrInstr::Stop { message } => {
                let message = resolve_val(&message, const_temps, const_vars, stats);
                out.push(IrInstr::Stop { message });
            }

            IrInstr::Exit { code } => {
                let code = resolve_val(&code, const_temps, const_vars, stats);
                out.push(IrInstr::Exit { code });
            }

            IrInstr::Sleep { duration, unit } => {
                let duration = resolve_val(&duration, const_temps, const_vars, stats);
                out.push(IrInstr::Sleep { duration, unit });
            }

            IrInstr::Ask {
                prompt,
                target,
                target_is_decl,
                guard,
            } => {
                let prompt = resolve_val(&prompt, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::Ask {
                    prompt,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::ToNumber {
                source,
                target,
                target_is_decl,
                guard,
            } => {
                let source = resolve_val(&source, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::ToNumber {
                    source,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::ToText {
                source,
                src_ty,
                target,
                target_is_decl,
            } => {
                let source = resolve_val(&source, const_temps, const_vars, stats);
                const_vars.remove(&target);
                out.push(IrInstr::ToText {
                    source,
                    src_ty,
                    target,
                    target_is_decl,
                });
            }

            IrInstr::ToFlag {
                source,
                target,
                target_is_decl,
                guard,
            } => {
                let source = resolve_val(&source, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::ToFlag {
                    source,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::Read {
                mode,
                path,
                target,
                target_is_decl,
                guard,
            } => {
                let path = resolve_val(&path, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::Read {
                    mode,
                    path,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::Write {
                content,
                path,
                append,
                guard,
            } => {
                let content = resolve_val(&content, const_temps, const_vars, stats);
                let path = resolve_val(&path, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                out.push(IrInstr::Write {
                    content,
                    path,
                    append,
                    guard,
                });
            }

            IrInstr::Capture {
                mode,
                command,
                target,
                target_is_decl,
                guard,
            } => {
                let command = resolve_val(&command, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::Capture {
                    mode,
                    command,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::CaptureExec {
                args,
                target,
                target_is_decl,
                guard,
            } => {
                let args = resolve_val(&args, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::CaptureExec {
                    args,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::RunShell {
                command,
                target,
                guard,
            } => {
                let command = resolve_val(&command, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                if let Some((ref name, _)) = target {
                    const_vars.remove(name);
                }
                out.push(IrInstr::RunShell {
                    command,
                    target,
                    guard,
                });
            }

            IrInstr::RunExec { args, guard } => {
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                out.push(IrInstr::RunExec { args, guard });
            }

            IrInstr::Env {
                name,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let name = resolve_val(&name, const_temps, const_vars, stats);
                let default_val = default_val.map(|d| resolve_val(&d, const_temps, const_vars, stats));
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::Env {
                    name,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::Arg {
                index,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let index = resolve_val(&index, const_temps, const_vars, stats);
                let default_val = default_val.map(|d| resolve_val(&d, const_temps, const_vars, stats));
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::Arg {
                    index,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::ListAdd { list, elem_ty, val } => {
                let val = resolve_val(&val, const_temps, const_vars, stats);
                const_vars.remove(&list);
                out.push(IrInstr::ListAdd { list, elem_ty, val });
            }

            IrInstr::ListRemove { list, elem_ty, val } => {
                let val = resolve_val(&val, const_temps, const_vars, stats);
                const_vars.remove(&list);
                out.push(IrInstr::ListRemove { list, elem_ty, val });
            }

            IrInstr::MapSet {
                map,
                val_ty,
                key,
                val,
            } => {
                let key = resolve_val(&key, const_temps, const_vars, stats);
                let val = resolve_val(&val, const_temps, const_vars, stats);
                const_vars.remove(&map);
                out.push(IrInstr::MapSet {
                    map,
                    val_ty,
                    key,
                    val,
                });
            }

            IrInstr::MapRemove { map, val_ty, key } => {
                let key = resolve_val(&key, const_temps, const_vars, stats);
                const_vars.remove(&map);
                out.push(IrInstr::MapRemove { map, val_ty, key });
            }

            IrInstr::MapGet {
                map,
                val_ty,
                key,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let key = resolve_val(&key, const_temps, const_vars, stats);
                let default_val = default_val.map(|v| resolve_val(&v, const_temps, const_vars, stats));
                let guard = guard.map(|g| fold_guard(g, const_temps, const_vars, not_origins, stats));
                const_vars.remove(&target);
                out.push(IrInstr::MapGet {
                    map,
                    val_ty,
                    key,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::ListGet {
                list,
                elem_ty,
                index,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let index = resolve_val(&index, const_temps, const_vars, stats);
                let default_val =
                    default_val.map(|v| resolve_val(&v, const_temps, const_vars, stats));
                let guard = guard.map(|g| fold_guard(g, const_temps, const_vars, not_origins, stats));
                const_vars.remove(&target);
                out.push(IrInstr::ListGet {
                    list,
                    elem_ty,
                    index,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            } => {
                let text = resolve_val(&text, const_temps, const_vars, stats);
                let sep = resolve_val(&sep, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                for (t, _) in &targets {
                    const_vars.remove(t);
                }
                out.push(IrInstr::SplitDestruct {
                    text,
                    sep,
                    targets,
                    guard,
                });
            }

            IrInstr::EachMap {
                label,
                item,
                map,
                val_ty,
                body,
            } => {
                let mut child_vars = const_vars.clone();
                child_vars.remove(&item);
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut child_vars,
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::EachMap {
                    label,
                    item,
                    map,
                    val_ty,
                    body: child_body,
                });
            }
            IrInstr::EachSlice {
                label,
                item,
                slice,
                body,
            } => {
                let slice = resolve_val(&slice, const_temps, const_vars, stats);
                let mut child_vars = const_vars.clone();
                child_vars.remove(&item);
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut child_vars,
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::EachSlice {
                    label,
                    item,
                    slice,
                    body: child_body,
                });
            }

            IrInstr::Extract {
                literals,
                keys,
                source,
                target,
                target_is_decl,
                guard,
            } => {
                let source = resolve_val(&source, const_temps, const_vars, stats);
                let guard = fold_guard(guard, const_temps, const_vars, not_origins, stats);
                const_vars.remove(&target);
                out.push(IrInstr::Extract {
                    literals,
                    keys,
                    source,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::CallTask { name, args } => {
                let args = args
                    .into_iter()
                    .map(|a| resolve_val(&a, const_temps, const_vars, stats))
                    .collect();
                out.push(IrInstr::CallTask { name, args });
            }

            IrInstr::Return { val, ty } => {
                let val = val.map(|v| resolve_val(&v, const_temps, const_vars, stats));
                out.push(IrInstr::Return { val, ty });
            }
            IrInstr::Defer(body) => {
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut const_vars.clone(),
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::Defer(child_body));
            }
            IrInstr::ErrDefer(body) => {
                let mut child_body = Vec::with_capacity(body.len());
                fold_block(
                    body,
                    &mut const_temps.clone(),
                    &mut const_vars.clone(),
                    &mut not_origins.clone(),
                    &mut child_body,
                    stats,
                );
                out.push(IrInstr::ErrDefer(child_body));
            }

            IrInstr::Assert { cond, line } => {
                let cond = resolve_val(&cond, const_temps, const_vars, stats);
                out.push(IrInstr::Assert { cond, line });
            }

            IrInstr::AssertEq {
                actual,
                expected,
                ty,
                line,
            } => {
                let actual = resolve_val(&actual, const_temps, const_vars, stats);
                let expected = resolve_val(&expected, const_temps, const_vars, stats);
                out.push(IrInstr::AssertEq {
                    actual,
                    expected,
                    ty,
                    line,
                });
            }

            other @ (IrInstr::Break(_) | IrInstr::Continue(_)) => {
                out.push(other);
            }
        }
    }
}

fn fold_guard(
    guard: IrGuard,
    const_temps: &HashMap<u32, ConstInfo>,
    const_vars: &HashMap<String, ConstInfo>,
    not_origins: &HashMap<u32, IrValue>,
    stats: &mut OptStats,
) -> IrGuard {
    match guard {
        IrGuard::Stop { message } => IrGuard::Stop {
            message: resolve_val(&message, const_temps, const_vars, stats),
        },
        IrGuard::Break => IrGuard::Break,
        IrGuard::Skip => IrGuard::Skip,
        IrGuard::Block(body) => {
            let mut out = Vec::with_capacity(body.len());
            fold_block(
                body,
                &mut const_temps.clone(),
                &mut const_vars.clone(),
                &mut not_origins.clone(),
                &mut out,
                stats,
            );
            IrGuard::Block(out)
        }
    }
}

fn fold_op(
    op: IrOp,
    const_temps: &HashMap<u32, ConstInfo>,
    const_vars: &HashMap<String, ConstInfo>,
    not_origins: &HashMap<u32, IrValue>,
    stats: &mut OptStats,
) -> (IrOp, bool) {
    match op {
        IrOp::Value(v) => (
            IrOp::Value(resolve_val(&v, const_temps, const_vars, stats)),
            false,
        ),
        IrOp::ResultOk { val, res_ty } => (
            IrOp::ResultOk {
                val: resolve_val(&val, const_temps, const_vars, stats),
                res_ty,
            },
            false,
        ),
        IrOp::ResultErr { val, res_ty } => (
            IrOp::ResultErr {
                val: resolve_val(&val, const_temps, const_vars, stats),
                res_ty,
            },
            false,
        ),
        IrOp::ResultIsOk(v) => (
            IrOp::ResultIsOk(resolve_val(&v, const_temps, const_vars, stats)),
            false,
        ),
        IrOp::ResultUnwrap(v) => (
            IrOp::ResultUnwrap(resolve_val(&v, const_temps, const_vars, stats)),
            false,
        ),
        IrOp::ResultUnwrapErr(v) => (
            IrOp::ResultUnwrapErr(resolve_val(&v, const_temps, const_vars, stats)),
            false,
        ),
        IrOp::EnumDebug { val, enum_id } => (
            IrOp::EnumDebug {
                val: resolve_val(&val, const_temps, const_vars, stats),
                enum_id,
            },
            false,
        ),
        IrOp::RecordInit { rec_id, fields } => (
            IrOp::RecordInit {
                rec_id,
                fields: fields
                    .into_iter()
                    .map(|(k, v)| (k, resolve_val(&v, const_temps, const_vars, stats)))
                    .collect(),
            },
            false,
        ),
        IrOp::FieldAccess {
            target,
            rec_id,
            field,
        } => (
            IrOp::FieldAccess {
                target: resolve_val(&target, const_temps, const_vars, stats),
                rec_id,
                field,
            },
            false,
        ),
        IrOp::TupleInit { tup_id, elems } => (
            IrOp::TupleInit {
                tup_id,
                elems: elems
                    .into_iter()
                    .map(|v| resolve_val(&v, const_temps, const_vars, stats))
                    .collect(),
            },
            false,
        ),
        IrOp::TupleIndex {
            target,
            tup_id,
            index,
        } => (
            IrOp::TupleIndex {
                target: resolve_val(&target, const_temps, const_vars, stats),
                tup_id,
                index,
            },
            false,
        ),
        IrOp::OptionSome { val, opt_ty } => (
            IrOp::OptionSome {
                val: resolve_val(&val, const_temps, const_vars, stats),
                opt_ty,
            },
            false,
        ),
        IrOp::OptionNone { opt_ty } => (IrOp::OptionNone { opt_ty }, false),
        IrOp::OptionIsSome(v) => (
            IrOp::OptionIsSome(resolve_val(&v, const_temps, const_vars, stats)),
            false,
        ),
        IrOp::OptionUnwrap(v) => (
            IrOp::OptionUnwrap(resolve_val(&v, const_temps, const_vars, stats)),
            false,
        ),

        IrOp::Unary { op, val } => {
            let v = resolve_val(&val, const_temps, const_vars, stats);
            match (op, &v) {
                (UnaryOp::Neg, IrValue::ConstNum(n)) => {
                    (IrOp::Value(IrValue::ConstNum(normalize_zero(-*n))), true)
                }
                (UnaryOp::Not, IrValue::ConstFlag(b)) => (IrOp::Value(IrValue::ConstFlag(!*b)), true),
                (UnaryOp::Not, IrValue::Temp(id)) => {
                    if let Some(inner) = not_origins.get(id) {
                        (IrOp::Value(inner.clone()), true)
                    } else {
                        (IrOp::Unary { op, val: v }, false)
                    }
                }
                (UnaryOp::Trim, IrValue::ConstText(s)) => {
                    (IrOp::Value(IrValue::ConstText(s.trim().to_string())), true)
                }
                (UnaryOp::Lower, IrValue::ConstText(s)) => (
                    IrOp::Value(IrValue::ConstText(s.to_ascii_lowercase())),
                    true,
                ),
                (UnaryOp::Upper, IrValue::ConstText(s)) => (
                    IrOp::Value(IrValue::ConstText(s.to_ascii_uppercase())),
                    true,
                ),
                _ => (IrOp::Unary { op, val: v }, false),
            }
        }

        IrOp::Binary { op, lhs, rhs } => {
            let l = resolve_val(&lhs, const_temps, const_vars, stats);
            let r = resolve_val(&rhs, const_temps, const_vars, stats);

            if let Some(folded) = eval_const_binary(op, &l, &r) {
                return (IrOp::Value(folded), true);
            }

            if let Some(simplified) = simplify_identity(op, &l, &r) {
                return (IrOp::Value(simplified), true);
            }

            match (op, &l, &r) {
                (BinOp::Eq | BinOp::Is, other, IrValue::ConstFlag(false))
                | (BinOp::Eq | BinOp::Is, IrValue::ConstFlag(false), other)
                | (BinOp::Ne, other, IrValue::ConstFlag(true))
                | (BinOp::Ne, IrValue::ConstFlag(true), other) => {
                    return (
                        IrOp::Unary {
                            op: UnaryOp::Not,
                            val: other.clone(),
                        },
                        true,
                    );
                }
                _ => {}
            }

            (
                IrOp::Binary {
                    op,
                    lhs: l,
                    rhs: r,
                },
                false,
            )
        }

        IrOp::Interpolate { parts } => {
            let mut merged: Vec<IrInterpPart> = Vec::with_capacity(parts.len());
            let mut changed = false;

            for part in parts {
                match part {
                    IrInterpPart::Lit(s) => push_lit(&mut merged, s),
                    IrInterpPart::Val { val, ty } => {
                        let resolved = resolve_val(&val, const_temps, const_vars, stats);
                        match resolved {
                            IrValue::ConstText(s) => {
                                changed = true;
                                push_lit(&mut merged, s);
                            }
                            IrValue::ConstNum(n) => {
                                changed = true;
                                push_lit(&mut merged, format_chant_num(n));
                            }
                            IrValue::ConstFlag(b) => {
                                changed = true;
                                push_lit(&mut merged, if b { "true" } else { "false" }.to_string());
                            }
                            other => merged.push(IrInterpPart::Val { val: other, ty }),
                        }
                    }
                }
            }

            if merged.is_empty() {
                return (IrOp::Value(IrValue::ConstText(String::new())), true);
            }
            if merged.len() == 1 {
                if let IrInterpPart::Lit(s) = &merged[0] {
                    return (IrOp::Value(IrValue::ConstText(s.clone())), true);
                }
            }

            (IrOp::Interpolate { parts: merged }, changed)
        }

        IrOp::MakeList { elem, items } => {
            let new_items: Vec<IrValue> = items
                .iter()
                .map(|it| resolve_val(it, const_temps, const_vars, stats))
                .collect();
            (
                IrOp::MakeList {
                    elem,
                    items: new_items,
                },
                false,
            )
        }

        IrOp::MakeMap(mvt) => (IrOp::MakeMap(mvt), false),

        IrOp::Now => (IrOp::Now, false),

        IrOp::Timestamp => (IrOp::Timestamp, false),

        IrOp::Os => (IrOp::Os, false),

        IrOp::Arch => (IrOp::Arch, false),

        IrOp::Split { text, sep } => (
            IrOp::Split {
                text: resolve_val(&text, const_temps, const_vars, stats),
                sep: resolve_val(&sep, const_temps, const_vars, stats),
            },
            false,
        ),

        IrOp::Join { list, sep } => (
            IrOp::Join {
                list: resolve_val(&list, const_temps, const_vars, stats),
                sep: resolve_val(&sep, const_temps, const_vars, stats),
            },
            false,
        ),

        IrOp::Replace { old, new, text } => (
            IrOp::Replace {
                old: resolve_val(&old, const_temps, const_vars, stats),
                new: resolve_val(&new, const_temps, const_vars, stats),
                text: resolve_val(&text, const_temps, const_vars, stats),
            },
            false,
        ),

        IrOp::FilesIn(dir) => (
            IrOp::FilesIn(resolve_val(&dir, const_temps, const_vars, stats)),
            false,
        ),
        IrOp::ListAt {
            list,
            elem_ty,
            index,
            default,
        } => (
            IrOp::ListAt {
                list: resolve_val(&list, const_temps, const_vars, stats),
                elem_ty,
                index: resolve_val(&index, const_temps, const_vars, stats),
                default: default.map(|d| resolve_val(&d, const_temps, const_vars, stats)),
            },
            false,
        ),
        IrOp::SliceRange {
            target,
            target_is_slice,
            start,
            end,
        } => (
            IrOp::SliceRange {
                target: resolve_val(&target, const_temps, const_vars, stats),
                target_is_slice,
                start: start.map(|s| resolve_val(&s, const_temps, const_vars, stats)),
                end: end.map(|e| resolve_val(&e, const_temps, const_vars, stats)),
            },
            false,
        ),

        IrOp::IsEmpty { val, ty } => {
            let v = resolve_val(&val, const_temps, const_vars, stats);
            if let IrValue::ConstText(s) = &v {
                return (IrOp::Value(IrValue::ConstFlag(s.is_empty())), true);
            }
            if let Some(len) = lookup_list_len(&v, const_temps, const_vars) {
                return (IrOp::Value(IrValue::ConstFlag(len == 0)), true);
            }
            (IrOp::IsEmpty { val: v, ty }, false)
        }

        IrOp::IsNotEmpty { val, ty } => {
            let v = resolve_val(&val, const_temps, const_vars, stats);
            if let IrValue::ConstText(s) = &v {
                return (IrOp::Value(IrValue::ConstFlag(!s.is_empty())), true);
            }
            if let Some(len) = lookup_list_len(&v, const_temps, const_vars) {
                return (IrOp::Value(IrValue::ConstFlag(len > 0)), true);
            }
            (IrOp::IsNotEmpty { val: v, ty }, false)
        }

        IrOp::CountOf { val, ty } => {
            let v = resolve_val(&val, const_temps, const_vars, stats);
            if let Some(len) = lookup_list_len(&v, const_temps, const_vars) {
                return (IrOp::Value(IrValue::ConstNum(len as f64)), true);
            }
            (IrOp::CountOf { val: v, ty }, false)
        }

        IrOp::Exists(val) => (
            IrOp::Exists(resolve_val(&val, const_temps, const_vars, stats)),
            false,
        ),

        IrOp::NotExists(val) => (
            IrOp::NotExists(resolve_val(&val, const_temps, const_vars, stats)),
            false,
        ),

        IrOp::Call { name, args } => {
            let args = args
                .into_iter()
                .map(|a| resolve_val(&a, const_temps, const_vars, stats))
                .collect();
            (IrOp::Call { name, args }, false)
        }
        IrOp::BlackBox { val, ty } => (
            IrOp::BlackBox {
                val: resolve_val(&val, const_temps, const_vars, stats),
                ty,
            },
            false,
        ),
    }
}

fn push_lit(parts: &mut Vec<IrInterpPart>, s: String) {
    if let Some(IrInterpPart::Lit(prev)) = parts.last_mut() {
        prev.push_str(&s);
    } else if !s.is_empty() {
        parts.push(IrInterpPart::Lit(s));
    }
}

fn eval_const_binary(op: BinOp, lhs: &IrValue, rhs: &IrValue) -> Option<IrValue> {
    match (lhs, rhs) {
        (IrValue::ConstNum(a), IrValue::ConstNum(b)) => match op {
            BinOp::Add => {
                let res = a + b;
                res.is_finite().then(|| IrValue::ConstNum(normalize_zero(res)))
            }
            BinOp::Sub => {
                let res = a - b;
                res.is_finite().then(|| IrValue::ConstNum(normalize_zero(res)))
            }
            BinOp::Mul => {
                let res = a * b;
                res.is_finite().then(|| IrValue::ConstNum(normalize_zero(res)))
            }
            BinOp::Div => {
                if *b == 0.0 {
                    None
                } else {
                    let res = a / b;
                    res.is_finite().then(|| IrValue::ConstNum(normalize_zero(res)))
                }
            }
            BinOp::Mod => {
                // Match C backend integer truncation semantics only on whole numbers with non-zero divisor.
                if a.fract() == 0.0 && b.fract() == 0.0 && *b != 0.0 {
                    let bi = *b as i64;
                    if bi != 0 {
                        let ai = *a as i64;
                        return Some(IrValue::ConstNum(normalize_zero((ai % bi) as f64)));
                    }
                }
                None
            }
            BinOp::Eq | BinOp::Is => Some(IrValue::ConstFlag(a == b)),
            BinOp::Ne => Some(IrValue::ConstFlag(a != b)),
            BinOp::Lt => Some(IrValue::ConstFlag(a < b)),
            BinOp::Le => Some(IrValue::ConstFlag(a <= b)),
            BinOp::Gt => Some(IrValue::ConstFlag(a > b)),
            BinOp::Ge => Some(IrValue::ConstFlag(a >= b)),
            _ => None,
        },

        (IrValue::ConstText(a), IrValue::ConstText(b)) => match op {
            BinOp::Eq | BinOp::Is => Some(IrValue::ConstFlag(a == b)),
            BinOp::Ne => Some(IrValue::ConstFlag(a != b)),
            BinOp::Contains => Some(IrValue::ConstFlag(a.contains(b.as_str()))),
            BinOp::StartsWith => Some(IrValue::ConstFlag(a.starts_with(b.as_str()))),
            BinOp::EndsWith => Some(IrValue::ConstFlag(a.ends_with(b.as_str()))),
            _ => None,
        },

        (IrValue::ConstFlag(a), IrValue::ConstFlag(b)) => match op {
            BinOp::Eq | BinOp::Is => Some(IrValue::ConstFlag(a == b)),
            BinOp::Ne => Some(IrValue::ConstFlag(a != b)),
            BinOp::And => Some(IrValue::ConstFlag(*a && *b)),
            BinOp::Or => Some(IrValue::ConstFlag(*a || *b)),
            _ => None,
        },

        (
            IrValue::ConstEnum {
                enum_id: ea,
                variant_id: va,
            },
            IrValue::ConstEnum {
                enum_id: eb,
                variant_id: vb,
            },
        ) => match op {
            BinOp::Eq | BinOp::Is => Some(IrValue::ConstFlag(ea == eb && va == vb)),
            BinOp::Ne => Some(IrValue::ConstFlag(ea != eb || va != vb)),
            _ => None,
        },

        _ => None,
    }
}

fn simplify_identity(op: BinOp, lhs: &IrValue, rhs: &IrValue) -> Option<IrValue> {
    match op {
        BinOp::Add => {
            if matches!(rhs, IrValue::ConstNum(n) if *n == 0.0) {
                Some(lhs.clone())
            } else if matches!(lhs, IrValue::ConstNum(n) if *n == 0.0) {
                Some(rhs.clone())
            } else {
                None
            }
        }
        BinOp::Sub => {
            if matches!(rhs, IrValue::ConstNum(n) if *n == 0.0) {
                Some(lhs.clone())
            } else {
                None
            }
        }
        BinOp::Mul => {
            if matches!(rhs, IrValue::ConstNum(n) if *n == 1.0) {
                Some(lhs.clone())
            } else if matches!(lhs, IrValue::ConstNum(n) if *n == 1.0) {
                Some(rhs.clone())
            } else if matches!(rhs, IrValue::ConstNum(n) if *n == 0.0)
                || matches!(lhs, IrValue::ConstNum(n) if *n == 0.0)
            {
                Some(IrValue::ConstNum(0.0))
            } else {
                None
            }
        }
        BinOp::Div => {
            if matches!(rhs, IrValue::ConstNum(n) if *n == 1.0) {
                Some(lhs.clone())
            } else {
                None
            }
        }
        BinOp::And => match (lhs, rhs) {
            (_, IrValue::ConstFlag(true)) => Some(lhs.clone()),
            (IrValue::ConstFlag(true), _) => Some(rhs.clone()),
            (_, IrValue::ConstFlag(false)) | (IrValue::ConstFlag(false), _) => {
                Some(IrValue::ConstFlag(false))
            }
            _ => None,
        },
        BinOp::Or => match (lhs, rhs) {
            (_, IrValue::ConstFlag(false)) => Some(lhs.clone()),
            (IrValue::ConstFlag(false), _) => Some(rhs.clone()),
            (_, IrValue::ConstFlag(true)) | (IrValue::ConstFlag(true), _) => {
                Some(IrValue::ConstFlag(true))
            }
            _ => None,
        },
        BinOp::Eq | BinOp::Is => match (lhs, rhs) {
            (other, IrValue::ConstFlag(true)) | (IrValue::ConstFlag(true), other) => {
                Some(other.clone())
            }
            _ => None,
        },
        BinOp::Ne => match (lhs, rhs) {
            (other, IrValue::ConstFlag(false)) | (IrValue::ConstFlag(false), other) => {
                Some(other.clone())
            }
            _ => None,
        },
        _ => None,
    }
}

/// Formats numbers consistently with C's `snprintf("%.15g", v)` when folding string interpolation.
pub fn format_chant_num(n: f64) -> String {
    let v = normalize_zero(n);
    if !v.is_finite() {
        return v.to_string();
    }
    if v == 0.0 {
        return "0".to_string();
    }
    // Parse scientific notation with 15 significant digits (`.14e`) so rounding matches `%.15g`.
    let sci = format!("{v:.14e}");
    let (sign, rest) = if let Some(s) = sci.strip_prefix('-') {
        ("-", s)
    } else {
        ("", sci.as_str())
    };
    let (mant, exp_str) = rest.split_once('e').expect("scientific format");
    let exp: i32 = exp_str.parse().expect("valid exponent");

    let mut digits = String::with_capacity(15);
    for ch in mant.chars() {
        if ch != '.' {
            digits.push(ch);
        }
    }
    while digits.ends_with('0') && digits.len() > 1 {
        digits.pop();
    }

    if exp < -4 || exp >= 15 {
        let mut out = String::with_capacity(24);
        out.push_str(sign);
        out.push(digits.as_bytes()[0] as char);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        if exp >= 0 {
            out.push('+');
        }
        out.push_str(&format!("{exp:02}"));
        return out;
    }

    let mut out = String::with_capacity(24);
    out.push_str(sign);
    if exp < 0 {
        out.push_str("0.");
        for _ in 0..(-exp - 1) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        let int_digits = (exp as usize) + 1;
        if int_digits >= digits.len() {
            out.push_str(&digits);
            for _ in 0..(int_digits - digits.len()) {
                out.push('0');
            }
        } else {
            out.push_str(&digits[..int_digits]);
            out.push('.');
            out.push_str(&digits[int_digits..]);
        }
    }
    out
}

fn is_scalar_const(v: &IrValue) -> bool {
    matches!(
        v,
        IrValue::ConstNum(_)
            | IrValue::ConstFlag(_)
            | IrValue::ConstText(_)
            | IrValue::ConstEnum { .. }
    )
}

fn fold_pure_calls_block(
    block: &mut [IrInstr],
    tasks: &HashMap<String, IrTask>,
    pure_tasks: &HashSet<String>,
    folded: &mut usize,
) {
    for instr in block.iter_mut() {
        match instr {
            IrInstr::AssignTemp { op, .. } => {
                if let IrOp::Call { name, args } = op {
                    if pure_tasks.contains(name) && args.iter().all(is_scalar_const) {
                        let mut steps = 0usize;
                        if let Some(res) = eval_pure_task(tasks, pure_tasks, name, args, &mut steps, 0) {
                            *op = IrOp::Value(res);
                            *folded += 1;
                        }
                    }
                }
            }
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                fold_pure_calls_block(then_body, tasks, pure_tasks, folded);
                fold_pure_calls_block(else_body, tasks, pure_tasks, folded);
            }
            IrInstr::Match { arms, .. } => {
                for arm in arms {
                    fold_pure_calls_block(&mut arm.body, tasks, pure_tasks, folded);
                }
            }
            IrInstr::Each { body, .. }
            | IrInstr::EachMap { body, .. }
            | IrInstr::EachSlice { body, .. }
            | IrInstr::EachFileLine { body, .. }
            | IrInstr::EachStdinLine { body, .. }
            | IrInstr::Repeat { body, .. }
            | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                fold_pure_calls_block(body, tasks, pure_tasks, folded);
            }
            _ => {}
        }
    }
}

/// Maximum compile-time evaluation steps before falling back cleanly to runtime.
pub const MAX_CONST_EVAL_STEPS: usize = 10_000;
/// Maximum compile-time constant recursion depth.
pub const MAX_CONST_EVAL_DEPTH: usize = 64;

fn eval_pure_task(
    tasks: &HashMap<String, IrTask>,
    pure_tasks: &HashSet<String>,
    name: &str,
    args: &[IrValue],
    steps: &mut usize,
    depth: usize,
) -> Option<IrValue> {
    if depth >= MAX_CONST_EVAL_DEPTH {
        return None;
    }
    let task = tasks.get(name)?;
    if !pure_tasks.contains(name) || task.params.len() != args.len() {
        return None;
    }
    let mut env: HashMap<String, IrValue> = HashMap::new();
    for ((pname, _), arg) in task.params.iter().zip(args.iter()) {
        env.insert(pname.clone(), arg.clone());
    }
    let mut temps: HashMap<u32, IrValue> = HashMap::new();
    eval_pure_block(&task.body, tasks, pure_tasks, &mut env, &mut temps, steps, depth + 1)
}

fn eval_pure_val(
    v: &IrValue,
    env: &HashMap<String, IrValue>,
    temps: &HashMap<u32, IrValue>,
) -> Option<IrValue> {
    match v {
        IrValue::ConstNum(_)
        | IrValue::ConstFlag(_)
        | IrValue::ConstText(_)
        | IrValue::ConstEnum { .. } => Some(v.clone()),
        IrValue::Var(n) => env.get(n).cloned(),
        IrValue::Temp(id) => temps.get(id).cloned(),
        _ => None,
    }
}

fn eval_pure_block(
    block: &[IrInstr],
    tasks: &HashMap<String, IrTask>,
    pure_tasks: &HashSet<String>,
    env: &mut HashMap<String, IrValue>,
    temps: &mut HashMap<u32, IrValue>,
    steps: &mut usize,
    depth: usize,
) -> Option<IrValue> {
    for instr in block {
        *steps += 1;
        if *steps > MAX_CONST_EVAL_STEPS {
            return None;
        }
        match instr {
            IrInstr::AssignTemp { dst, op, .. } => {
                let val = match op {
                    IrOp::Value(v) => eval_pure_val(v, env, temps)?,
                    IrOp::Unary { op: uo, val } => {
                        let ev = eval_pure_val(val, env, temps)?;
                        match (uo, ev) {
                            (UnaryOp::Neg, IrValue::ConstNum(n)) => IrValue::ConstNum(-n),
                            (UnaryOp::Not, IrValue::ConstFlag(b)) => IrValue::ConstFlag(!b),
                            (UnaryOp::Trim, IrValue::ConstText(s)) => {
                                IrValue::ConstText(s.trim().to_string())
                            }
                            _ => return None,
                        }
                    }
                    IrOp::Binary { op: bo, lhs, rhs } => {
                        let lv = eval_pure_val(lhs, env, temps)?;
                        let rv = eval_pure_val(rhs, env, temps)?;
                        eval_const_binary(*bo, &lv, &rv)?
                    }
                    IrOp::Call { name, args } => {
                        let mut e_args = Vec::with_capacity(args.len());
                        for a in args {
                            e_args.push(eval_pure_val(a, env, temps)?);
                        }
                        eval_pure_task(tasks, pure_tasks, name, &e_args, steps, depth)?
                    }
                    _ => return None,
                };
                temps.insert(*dst, val);
            }
            IrInstr::DeclVar { name, val, .. } => {
                let ev = eval_pure_val(val, env, temps)?;
                env.insert(name.clone(), ev);
            }
            IrInstr::AssignVar { name, op, val, .. } => {
                let cur = env.get(name).cloned();
                let next = match (op, cur, val) {
                    (AssignOp::Set, _, Some(v)) => eval_pure_val(v, env, temps)?,
                    (AssignOp::AddAssign, Some(IrValue::ConstNum(a)), Some(v)) => {
                        let IrValue::ConstNum(b) = eval_pure_val(v, env, temps)? else {
                            return None;
                        };
                        IrValue::ConstNum(a + b)
                    }
                    (AssignOp::Inc, Some(IrValue::ConstNum(a)), None) => {
                        IrValue::ConstNum(a + 1.0)
                    }
                    _ => return None,
                };
                env.insert(name.clone(), next);
            }
            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                let IrValue::ConstFlag(b) = eval_pure_val(cond, env, temps)? else {
                    return None;
                };
                let branch = if b { then_body } else { else_body };
                if let Some(ret) = eval_pure_block(branch, tasks, pure_tasks, env, temps, steps, depth) {
                    return Some(ret);
                }
            }
            IrInstr::Return { val: Some(v), .. } => {
                return eval_pure_val(v, env, temps);
            }
            IrInstr::Return { val: None, .. } => return None,
            _ => return None,
        }
    }
    None
}

fn count_instrs(instrs: &[IrInstr]) -> usize {
    let mut count = 0usize;
    for instr in instrs {
        count += 1;
        match instr {
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                count += count_instrs(then_body) + count_instrs(else_body);
            }
            IrInstr::Match { arms, .. } => {
                for arm in arms {
                    count += count_instrs(&arm.body);
                }
            }
            IrInstr::Each { body, .. }
            | IrInstr::EachMap { body, .. }
            | IrInstr::EachSlice { body, .. }
            | IrInstr::Repeat { body, .. }
            | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                count += count_instrs(body);
            }
            _ => {}
        }
    }
    count
}

fn mark_val_live(
    val: &IrValue,
    live_temps: &mut HashSet<u32>,
    live_vars: &mut HashSet<String>,
) {
    match val {
        IrValue::Temp(id) => {
            live_temps.insert(*id);
        }
        IrValue::Var(name) | IrValue::MutRef(name) => {
            live_vars.insert(name.clone());
        }
        IrValue::ConstNum(_)
        | IrValue::ConstText(_)
        | IrValue::ConstFlag(_)
        | IrValue::ConstEnum { .. }
        | IrValue::EmbeddedAsset { .. }
        | IrValue::Args => {}
    }
}

fn mark_op_live(op: &IrOp, live_temps: &mut HashSet<u32>, live_vars: &mut HashSet<String>) {
    match op {
        IrOp::Value(v)
        | IrOp::Unary { val: v, .. }
        | IrOp::IsEmpty { val: v, .. }
        | IrOp::IsNotEmpty { val: v, .. }
        | IrOp::CountOf { val: v, .. }
        | IrOp::Exists(v)
        | IrOp::NotExists(v)
        | IrOp::ResultOk { val: v, .. }
        | IrOp::ResultErr { val: v, .. }
        | IrOp::ResultIsOk(v)
        | IrOp::ResultUnwrap(v)
        | IrOp::ResultUnwrapErr(v)
        | IrOp::EnumDebug { val: v, .. }
        | IrOp::FieldAccess { target: v, .. }
        | IrOp::TupleIndex { target: v, .. }
        | IrOp::OptionSome { val: v, .. }
        | IrOp::OptionIsSome(v)
        | IrOp::OptionUnwrap(v) => mark_val_live(v, live_temps, live_vars),
        IrOp::OptionNone { .. } => {}
        IrOp::RecordInit { fields, .. } => {
            for (_, v) in fields {
                mark_val_live(v, live_temps, live_vars);
            }
        }
        IrOp::TupleInit { elems, .. } => {
            for v in elems {
                mark_val_live(v, live_temps, live_vars);
            }
        }
        IrOp::Binary { lhs, rhs, .. } => {
            mark_val_live(lhs, live_temps, live_vars);
            mark_val_live(rhs, live_temps, live_vars);
        }
        IrOp::Interpolate { parts } => {
            for part in parts {
                if let IrInterpPart::Val { val, .. } = part {
                    mark_val_live(val, live_temps, live_vars);
                }
            }
        }
        IrOp::MakeMap(_) | IrOp::Now | IrOp::Timestamp | IrOp::Os | IrOp::Arch => {}
        IrOp::FilesIn(v) => mark_val_live(v, live_temps, live_vars),
        IrOp::ListAt {
            list,
            index,
            default,
            ..
        } => {
            mark_val_live(list, live_temps, live_vars);
            mark_val_live(index, live_temps, live_vars);
            if let Some(d) = default {
                mark_val_live(d, live_temps, live_vars);
            }
        }
        IrOp::SliceRange {
            target,
            start,
            end,
            ..
        } => {
            mark_val_live(target, live_temps, live_vars);
            if let Some(s) = start {
                mark_val_live(s, live_temps, live_vars);
            }
            if let Some(e) = end {
                mark_val_live(e, live_temps, live_vars);
            }
        }
        IrOp::Split { text: a, sep: b } | IrOp::Join { list: a, sep: b } => {
            mark_val_live(a, live_temps, live_vars);
            mark_val_live(b, live_temps, live_vars);
        }
        IrOp::Replace { old, new, text } => {
            mark_val_live(old, live_temps, live_vars);
            mark_val_live(new, live_temps, live_vars);
            mark_val_live(text, live_temps, live_vars);
        }
        IrOp::MakeList { items, .. } => {
            for item in items {
                mark_val_live(item, live_temps, live_vars);
            }
        }
        IrOp::Call { args, .. } => {
            for arg in args {
                mark_val_live(arg, live_temps, live_vars);
            }
        }
        IrOp::BlackBox { val, .. } => {
            mark_val_live(val, live_temps, live_vars);
        }
    }
}

fn dce_guard(
    guard: IrGuard,
    live_temps: &mut HashSet<u32>,
    live_vars: &mut HashSet<String>,
    pure_tasks: &HashSet<String>,
    eliminated: &mut usize,
) -> IrGuard {
    match guard {
        IrGuard::Stop { message } => {
            mark_val_live(&message, live_temps, live_vars);
            IrGuard::Stop { message }
        }
        IrGuard::Break => IrGuard::Break,
        IrGuard::Skip => IrGuard::Skip,
        IrGuard::Block(body) => {
            let mut g_temps = live_temps.clone();
            let mut g_vars = live_vars.clone();
            let new_body = dce_block(body, &mut g_temps, &mut g_vars, pure_tasks, eliminated);
            live_temps.extend(g_temps);
            live_vars.extend(g_vars);
            IrGuard::Block(new_body)
        }
    }
}

fn dce_block(
    instrs: Vec<IrInstr>,
    live_temps: &mut HashSet<u32>,
    live_vars: &mut HashSet<String>,
    pure_tasks: &HashSet<String>,
    eliminated: &mut usize,
) -> Vec<IrInstr> {
    let mut kept_rev = Vec::with_capacity(instrs.len());

    for instr in instrs.into_iter().rev() {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                let dead_pure = !live_temps.contains(&dst)
                    && match &op {
                        IrOp::Call { name, .. } => pure_tasks.contains(name),
                        _ => true,
                    };
                if dead_pure {
                    *eliminated += 1;
                    continue;
                }
                live_temps.remove(&dst);
                mark_op_live(&op, live_temps, live_vars);
                kept_rev.push(IrInstr::AssignTemp { dst, ty, op });
            }

            IrInstr::DeclVar {
                name,
                ty,
                mutable,
                val,
            } => {
                // Keep all mutable bindings intact; only strip dead pure immutable bindings.
                if !mutable && !live_vars.contains(&name) {
                    *eliminated += 1;
                    continue;
                }
                live_vars.remove(&name);
                mark_val_live(&val, live_temps, live_vars);
                kept_rev.push(IrInstr::DeclVar {
                    name,
                    ty,
                    mutable,
                    val,
                });
            }

            IrInstr::AssignVar { name, ty, op, val } => {
                if matches!(op, AssignOp::AddAssign | AssignOp::Inc) {
                    live_vars.insert(name.clone());
                } else {
                    live_vars.remove(&name);
                }
                if let Some(ref v) = val {
                    mark_val_live(v, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::AssignVar { name, ty, op, val });
            }

            IrInstr::FieldAssign {
                target,
                rec_id,
                field,
                op,
                val,
            } => {
                live_vars.insert(target.clone());
                if let Some(ref v) = val {
                    mark_val_live(v, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::FieldAssign {
                    target,
                    rec_id,
                    field,
                    op,
                    val,
                });
            }

            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                let mut then_temps = live_temps.clone();
                let mut then_vars = live_vars.clone();
                let then_dce = dce_block(then_body, &mut then_temps, &mut then_vars, pure_tasks, eliminated);

                let mut else_temps = live_temps.clone();
                let mut else_vars = live_vars.clone();
                let else_dce = dce_block(else_body, &mut else_temps, &mut else_vars, pure_tasks, eliminated);

                if then_dce.is_empty() && else_dce.is_empty() {
                    *eliminated += 1;
                    continue;
                }

                live_temps.clear();
                live_temps.extend(then_temps);
                live_temps.extend(else_temps);
                live_vars.clear();
                live_vars.extend(then_vars);
                live_vars.extend(else_vars);
                mark_val_live(&cond, live_temps, live_vars);

                kept_rev.push(IrInstr::If {
                    cond,
                    then_body: then_dce,
                    else_body: else_dce,
                });
            }

            IrInstr::Match {
                target,
                target_ty,
                arms,
            } => {
                let mut merged_temps = HashSet::new();
                let mut merged_vars = HashSet::new();
                let mut kept_arms = Vec::with_capacity(arms.len());
                for arm in arms {
                    let mut arm_temps = live_temps.clone();
                    let mut arm_vars = live_vars.clone();
                    let arm_dce = dce_block(arm.body, &mut arm_temps, &mut arm_vars, pure_tasks, eliminated);
                    merged_temps.extend(arm_temps);
                    merged_vars.extend(arm_vars);
                    kept_arms.push(IrMatchArm {
                        pattern: arm.pattern,
                        body: arm_dce,
                    });
                }
                *live_temps = merged_temps;
                *live_vars = merged_vars;
                mark_val_live(&target, live_temps, live_vars);
                kept_rev.push(IrInstr::Match {
                    target,
                    target_ty,
                    arms: kept_arms,
                });
            }

            IrInstr::Repeat { label, kind, body } => {
                let mut loop_out_temps = live_temps.clone();
                let mut loop_out_vars = live_vars.clone();
                for _ in 0..8 {
                    let mut iter_temps = loop_out_temps.clone();
                    let mut iter_vars = loop_out_vars.clone();
                    let mut dummy_elim = 0usize;
                    let _ = dce_block(body.clone(), &mut iter_temps, &mut iter_vars, pure_tasks, &mut dummy_elim);
                    if let IrRepeatKind::Times(ref c) = kind {
                        mark_val_live(c, &mut iter_temps, &mut iter_vars);
                    }
                    let prev_t_len = loop_out_temps.len();
                    let prev_v_len = loop_out_vars.len();
                    loop_out_temps.extend(iter_temps);
                    loop_out_vars.extend(iter_vars);
                    if loop_out_temps.len() == prev_t_len && loop_out_vars.len() == prev_v_len {
                        break;
                    }
                }

                let body_dce = dce_block(body, &mut loop_out_temps, &mut loop_out_vars, pure_tasks, eliminated);
                live_temps.extend(loop_out_temps);
                live_vars.extend(loop_out_vars);
                if let IrRepeatKind::Times(ref c) = kind {
                    mark_val_live(c, live_temps, live_vars);
                }

                kept_rev.push(IrInstr::Repeat {
                    label,
                    kind,
                    body: body_dce,
                });
            }

            IrInstr::Each {
                label,
                item,
                item_ty,
                list,
                body,
            } => {
                // Compute loop live-out fixed point across iterations before pruning `body`.
                let mut loop_out_temps = live_temps.clone();
                let mut loop_out_vars = live_vars.clone();
                for _ in 0..8 {
                    let mut iter_temps = loop_out_temps.clone();
                    let mut iter_vars = loop_out_vars.clone();
                    let mut dummy_elim = 0usize;
                    let _ = dce_block(body.clone(), &mut iter_temps, &mut iter_vars, pure_tasks, &mut dummy_elim);
                    iter_vars.remove(&item);
                    mark_val_live(&list, &mut iter_temps, &mut iter_vars);

                    let prev_t_len = loop_out_temps.len();
                    let prev_v_len = loop_out_vars.len();
                    loop_out_temps.extend(iter_temps);
                    loop_out_vars.extend(iter_vars);
                    if loop_out_temps.len() == prev_t_len && loop_out_vars.len() == prev_v_len {
                        break;
                    }
                }

                let body_dce = dce_block(body, &mut loop_out_temps, &mut loop_out_vars, pure_tasks, eliminated);
                live_temps.extend(loop_out_temps);
                live_vars.extend(loop_out_vars);
                live_vars.remove(&item);
                mark_val_live(&list, live_temps, live_vars);

                kept_rev.push(IrInstr::Each {
                    label,
                    item,
                    item_ty,
                    list,
                    body: body_dce,
                });
            }

            IrInstr::EachFileLine {
                label,
                item,
                path,
                guard,
                body,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                let mut loop_out_temps = live_temps.clone();
                let mut loop_out_vars = live_vars.clone();
                for _ in 0..8 {
                    let mut iter_temps = loop_out_temps.clone();
                    let mut iter_vars = loop_out_vars.clone();
                    let mut dummy_elim = 0usize;
                    let _ = dce_block(
                        body.clone(),
                        &mut iter_temps,
                        &mut iter_vars,
                        pure_tasks,
                        &mut dummy_elim,
                    );
                    iter_vars.remove(&item);
                    mark_val_live(&path, &mut iter_temps, &mut iter_vars);

                    let prev_t_len = loop_out_temps.len();
                    let prev_v_len = loop_out_vars.len();
                    loop_out_temps.extend(iter_temps);
                    loop_out_vars.extend(iter_vars);
                    if loop_out_temps.len() == prev_t_len && loop_out_vars.len() == prev_v_len {
                        break;
                    }
                }

                let body_dce = dce_block(body, &mut loop_out_temps, &mut loop_out_vars, pure_tasks, eliminated);
                live_temps.extend(loop_out_temps);
                live_vars.extend(loop_out_vars);
                live_vars.remove(&item);
                mark_val_live(&path, live_temps, live_vars);

                kept_rev.push(IrInstr::EachFileLine {
                    label,
                    item,
                    path,
                    guard,
                    body: body_dce,
                });
            }

            IrInstr::EachStdinLine { label, item, body } => {
                let mut loop_out_temps = live_temps.clone();
                let mut loop_out_vars = live_vars.clone();
                for _ in 0..8 {
                    let mut iter_temps = loop_out_temps.clone();
                    let mut iter_vars = loop_out_vars.clone();
                    let mut dummy_elim = 0usize;
                    let _ = dce_block(
                        body.clone(),
                        &mut iter_temps,
                        &mut iter_vars,
                        pure_tasks,
                        &mut dummy_elim,
                    );
                    iter_vars.remove(&item);

                    let prev_t_len = loop_out_temps.len();
                    let prev_v_len = loop_out_vars.len();
                    loop_out_temps.extend(iter_temps);
                    loop_out_vars.extend(iter_vars);
                    if loop_out_temps.len() == prev_t_len && loop_out_vars.len() == prev_v_len {
                        break;
                    }
                }

                let body_dce = dce_block(body, &mut loop_out_temps, &mut loop_out_vars, pure_tasks, eliminated);
                live_temps.extend(loop_out_temps);
                live_vars.extend(loop_out_vars);
                live_vars.remove(&item);

                kept_rev.push(IrInstr::EachStdinLine {
                    label,
                    item,
                    body: body_dce,
                });
            }

            IrInstr::Show { val, ty } => {
                mark_val_live(&val, live_temps, live_vars);
                kept_rev.push(IrInstr::Show { val, ty });
            }

            IrInstr::Stop { message } => {
                mark_val_live(&message, live_temps, live_vars);
                kept_rev.push(IrInstr::Stop { message });
            }

            IrInstr::Exit { code } => {
                mark_val_live(&code, live_temps, live_vars);
                kept_rev.push(IrInstr::Exit { code });
            }

            IrInstr::Sleep { duration, unit } => {
                mark_val_live(&duration, live_temps, live_vars);
                kept_rev.push(IrInstr::Sleep { duration, unit });
            }

            IrInstr::Ask {
                prompt,
                target,
                target_is_decl,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&prompt, live_temps, live_vars);
                kept_rev.push(IrInstr::Ask {
                    prompt,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::ToNumber {
                source,
                target,
                target_is_decl,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&source, live_temps, live_vars);
                kept_rev.push(IrInstr::ToNumber {
                    source,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::ToText {
                source,
                src_ty,
                target,
                target_is_decl,
            } => {
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&source, live_temps, live_vars);
                kept_rev.push(IrInstr::ToText {
                    source,
                    src_ty,
                    target,
                    target_is_decl,
                });
            }

            IrInstr::ToFlag {
                source,
                target,
                target_is_decl,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&source, live_temps, live_vars);
                kept_rev.push(IrInstr::ToFlag {
                    source,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::Read {
                mode,
                path,
                target,
                target_is_decl,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&path, live_temps, live_vars);
                kept_rev.push(IrInstr::Read {
                    mode,
                    path,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::Write {
                content,
                path,
                append,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                mark_val_live(&content, live_temps, live_vars);
                mark_val_live(&path, live_temps, live_vars);
                kept_rev.push(IrInstr::Write {
                    content,
                    path,
                    append,
                    guard,
                });
            }

            IrInstr::Capture {
                mode,
                command,
                target,
                target_is_decl,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&command, live_temps, live_vars);
                kept_rev.push(IrInstr::Capture {
                    mode,
                    command,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::CaptureExec {
                args,
                target,
                target_is_decl,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&args, live_temps, live_vars);
                kept_rev.push(IrInstr::CaptureExec {
                    args,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::RunShell {
                command,
                target,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if let Some((ref name, is_decl)) = target {
                    if is_decl {
                        live_vars.remove(name);
                    }
                }
                mark_val_live(&command, live_temps, live_vars);
                kept_rev.push(IrInstr::RunShell {
                    command,
                    target,
                    guard,
                });
            }

            IrInstr::RunExec { args, guard } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                mark_val_live(&args, live_temps, live_vars);
                kept_rev.push(IrInstr::RunExec { args, guard });
            }

            IrInstr::Env {
                name,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&name, live_temps, live_vars);
                if let Some(ref d) = default_val {
                    mark_val_live(d, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::Env {
                    name,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::Arg {
                index,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&index, live_temps, live_vars);
                if let Some(ref d) = default_val {
                    mark_val_live(d, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::Arg {
                    index,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::ListAdd { list, elem_ty, val } => {
                live_vars.insert(list.clone());
                mark_val_live(&val, live_temps, live_vars);
                kept_rev.push(IrInstr::ListAdd { list, elem_ty, val });
            }

            IrInstr::ListRemove { list, elem_ty, val } => {
                live_vars.insert(list.clone());
                mark_val_live(&val, live_temps, live_vars);
                kept_rev.push(IrInstr::ListRemove { list, elem_ty, val });
            }

            IrInstr::MapSet {
                map,
                val_ty,
                key,
                val,
            } => {
                live_vars.insert(map.clone());
                mark_val_live(&key, live_temps, live_vars);
                mark_val_live(&val, live_temps, live_vars);
                kept_rev.push(IrInstr::MapSet {
                    map,
                    val_ty,
                    key,
                    val,
                });
            }

            IrInstr::MapRemove { map, val_ty, key } => {
                live_vars.insert(map.clone());
                mark_val_live(&key, live_temps, live_vars);
                kept_rev.push(IrInstr::MapRemove { map, val_ty, key });
            }

            IrInstr::MapGet {
                map,
                val_ty,
                key,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let guard = guard.map(|g| dce_guard(g, live_temps, live_vars, pure_tasks, eliminated));
                if target_is_decl {
                    live_vars.remove(&target);
                }
                live_vars.insert(map.clone());
                mark_val_live(&key, live_temps, live_vars);
                if let Some(ref dv) = default_val {
                    mark_val_live(dv, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::MapGet {
                    map,
                    val_ty,
                    key,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::ListGet {
                list,
                elem_ty,
                index,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let guard = guard.map(|g| dce_guard(g, live_temps, live_vars, pure_tasks, eliminated));
                if target_is_decl {
                    live_vars.remove(&target);
                }
                live_vars.insert(list.clone());
                mark_val_live(&index, live_temps, live_vars);
                if let Some(ref dv) = default_val {
                    mark_val_live(dv, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::ListGet {
                    list,
                    elem_ty,
                    index,
                    target,
                    target_is_decl,
                    default_val,
                    guard,
                });
            }

            IrInstr::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                for (t, is_decl) in &targets {
                    if *is_decl {
                        live_vars.remove(t);
                    }
                }
                mark_val_live(&text, live_temps, live_vars);
                mark_val_live(&sep, live_temps, live_vars);
                kept_rev.push(IrInstr::SplitDestruct {
                    text,
                    sep,
                    targets,
                    guard,
                });
            }

            IrInstr::EachMap {
                label,
                item,
                map,
                val_ty,
                body,
            } => {
                let mut loop_out_temps = live_temps.clone();
                let mut loop_out_vars = live_vars.clone();
                for _ in 0..8 {
                    let mut iter_temps = loop_out_temps.clone();
                    let mut iter_vars = loop_out_vars.clone();
                    let mut dummy_elim = 0usize;
                    let _ = dce_block(body.clone(), &mut iter_temps, &mut iter_vars, pure_tasks, &mut dummy_elim);
                    iter_vars.remove(&item);
                    iter_vars.insert(map.clone());

                    let prev_t_len = loop_out_temps.len();
                    let prev_v_len = loop_out_vars.len();
                    loop_out_temps.extend(iter_temps);
                    loop_out_vars.extend(iter_vars);
                    if loop_out_temps.len() == prev_t_len && loop_out_vars.len() == prev_v_len {
                        break;
                    }
                }

                let body_dce = dce_block(body, &mut loop_out_temps, &mut loop_out_vars, pure_tasks, eliminated);
                live_temps.extend(loop_out_temps);
                live_vars.extend(loop_out_vars);
                live_vars.remove(&item);
                live_vars.insert(map.clone());

                kept_rev.push(IrInstr::EachMap {
                    label,
                    item,
                    map,
                    val_ty,
                    body: body_dce,
                });
            }
            IrInstr::EachSlice {
                label,
                item,
                slice,
                body,
            } => {
                let mut loop_out_temps = live_temps.clone();
                let mut loop_out_vars = live_vars.clone();
                for _ in 0..8 {
                    let mut iter_temps = loop_out_temps.clone();
                    let mut iter_vars = loop_out_vars.clone();
                    let mut dummy_elim = 0usize;
                    let _ = dce_block(body.clone(), &mut iter_temps, &mut iter_vars, pure_tasks, &mut dummy_elim);
                    iter_vars.remove(&item);
                    mark_val_live(&slice, &mut iter_temps, &mut iter_vars);

                    let prev_t_len = loop_out_temps.len();
                    let prev_v_len = loop_out_vars.len();
                    loop_out_temps.extend(iter_temps);
                    loop_out_vars.extend(iter_vars);
                    if loop_out_temps.len() == prev_t_len && loop_out_vars.len() == prev_v_len {
                        break;
                    }
                }

                let body_dce = dce_block(body, &mut loop_out_temps, &mut loop_out_vars, pure_tasks, eliminated);
                live_temps.extend(loop_out_temps);
                live_vars.extend(loop_out_vars);
                live_vars.remove(&item);
                mark_val_live(&slice, live_temps, live_vars);

                kept_rev.push(IrInstr::EachSlice {
                    label,
                    item,
                    slice,
                    body: body_dce,
                });
            }

            IrInstr::Extract {
                literals,
                keys,
                source,
                target,
                target_is_decl,
                guard,
            } => {
                let guard = dce_guard(guard, live_temps, live_vars, pure_tasks, eliminated);
                if target_is_decl {
                    live_vars.remove(&target);
                }
                mark_val_live(&source, live_temps, live_vars);
                kept_rev.push(IrInstr::Extract {
                    literals,
                    keys,
                    source,
                    target,
                    target_is_decl,
                    guard,
                });
            }

            IrInstr::CallTask { name, args } => {
                if pure_tasks.contains(&name) {
                    *eliminated += 1;
                    continue;
                }
                for a in &args {
                    mark_val_live(a, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::CallTask { name, args });
            }

            IrInstr::Return { val, ty } => {
                if let Some(ref v) = val {
                    mark_val_live(v, live_temps, live_vars);
                }
                kept_rev.push(IrInstr::Return { val, ty });
            }
            IrInstr::Defer(body) => {
                let body_dce = dce_block(body, live_temps, live_vars, pure_tasks, eliminated);
                if !body_dce.is_empty() {
                    kept_rev.push(IrInstr::Defer(body_dce));
                }
            }
            IrInstr::ErrDefer(body) => {
                let body_dce = dce_block(body, live_temps, live_vars, pure_tasks, eliminated);
                if !body_dce.is_empty() {
                    kept_rev.push(IrInstr::ErrDefer(body_dce));
                }
            }

            IrInstr::Assert { cond, line } => {
                mark_val_live(&cond, live_temps, live_vars);
                kept_rev.push(IrInstr::Assert { cond, line });
            }

            IrInstr::AssertEq {
                actual,
                expected,
                ty,
                line,
            } => {
                mark_val_live(&actual, live_temps, live_vars);
                mark_val_live(&expected, live_temps, live_vars);
                kept_rev.push(IrInstr::AssertEq {
                    actual,
                    expected,
                    ty,
                    line,
                });
            }

            other @ (IrInstr::Break(_) | IrInstr::Continue(_)) => {
                kept_rev.push(other);
            }
        }
    }

    kept_rev.reverse();
    kept_rev
}

#[derive(Hash, PartialEq, Eq)]
enum CseValKey {
    Temp(u32),
    Var(String),
    Num(u64),
    Text(String),
    Flag(bool),
    Enum(u16, u16),
}

fn cse_val_key(val: &IrValue) -> Option<CseValKey> {
    match val {
        IrValue::Temp(id) => Some(CseValKey::Temp(*id)),
        IrValue::Var(name) => Some(CseValKey::Var(name.clone())),
        IrValue::ConstNum(n) => Some(CseValKey::Num(n.to_bits())),
        IrValue::ConstText(s) => Some(CseValKey::Text(s.clone())),
        IrValue::ConstFlag(b) => Some(CseValKey::Flag(*b)),
        IrValue::ConstEnum {
            enum_id,
            variant_id,
        } => Some(CseValKey::Enum(*enum_id, *variant_id)),
        _ => None,
    }
}

/// Eliminates duplicate calls to `# @pure` tasks with identical arguments within a linear block.
fn cse_pure_block(
    instrs: Vec<IrInstr>,
    pure_tasks: &HashSet<String>,
    folded: &mut usize,
) -> Vec<IrInstr> {
    let mut cache: HashMap<(String, Vec<CseValKey>), u32> = HashMap::new();
    let mut out = Vec::with_capacity(instrs.len());

    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                if let IrOp::Call { ref name, ref args } = op {
                    if pure_tasks.contains(name) {
                        if let Some(arg_keys) = args.iter().map(cse_val_key).collect::<Option<Vec<_>>>()
                        {
                            let key = (name.clone(), arg_keys);
                            if let Some(&prev_dst) = cache.get(&key) {
                                *folded += 1;
                                out.push(IrInstr::AssignTemp {
                                    dst,
                                    ty,
                                    op: IrOp::Value(IrValue::Temp(prev_dst)),
                                });
                                continue;
                            }
                            cache.insert(key, dst);
                        }
                    } else {
                        cache.clear();
                    }
                }
                out.push(IrInstr::AssignTemp { dst, ty, op });
            }
            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                cache.clear();
                let then_cse = cse_pure_block(then_body, pure_tasks, folded);
                let else_cse = cse_pure_block(else_body, pure_tasks, folded);
                out.push(IrInstr::If {
                    cond,
                    then_body: then_cse,
                    else_body: else_cse,
                });
            }
            IrInstr::Match {
                target,
                target_ty,
                mut arms,
            } => {
                cache.clear();
                for arm in &mut arms {
                    let body = std::mem::take(&mut arm.body);
                    arm.body = cse_pure_block(body, pure_tasks, folded);
                }
                out.push(IrInstr::Match {
                    target,
                    target_ty,
                    arms,
                });
            }
            IrInstr::Repeat { label, kind, body } => {
                cache.clear();
                let body_cse = cse_pure_block(body, pure_tasks, folded);
                out.push(IrInstr::Repeat {
                    label,
                    kind,
                    body: body_cse,
                });
            }
            IrInstr::Each {
                label,
                item,
                item_ty,
                list,
                body,
            } => {
                cache.clear();
                let body_cse = cse_pure_block(body, pure_tasks, folded);
                out.push(IrInstr::Each {
                    label,
                    item,
                    item_ty,
                    list,
                    body: body_cse,
                });
            }
            IrInstr::EachFileLine {
                label,
                item,
                path,
                guard,
                body,
            } => {
                cache.clear();
                let body_cse = cse_pure_block(body, pure_tasks, folded);
                out.push(IrInstr::EachFileLine {
                    label,
                    item,
                    path,
                    guard,
                    body: body_cse,
                });
            }
            IrInstr::EachStdinLine { label, item, body } => {
                cache.clear();
                let body_cse = cse_pure_block(body, pure_tasks, folded);
                out.push(IrInstr::EachStdinLine {
                    label,
                    item,
                    body: body_cse,
                });
            }
            IrInstr::Defer(body) => {
                cache.clear();
                let body_cse = cse_pure_block(body, pure_tasks, folded);
                out.push(IrInstr::Defer(body_cse));
            }
            IrInstr::ErrDefer(body) => {
                cache.clear();
                let body_cse = cse_pure_block(body, pure_tasks, folded);
                out.push(IrInstr::ErrDefer(body_cse));
            }
            other @ (IrInstr::DeclVar { .. }
            | IrInstr::Return { .. }
            | IrInstr::Assert { .. }
            | IrInstr::AssertEq { .. }
            | IrInstr::Break(_)
            | IrInstr::Continue(_)) => out.push(other),
            other => {
                cache.clear();
                out.push(other);
            }
        }
    }

    out
}
