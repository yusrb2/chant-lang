use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use chant_core::ast::{AssignOp, BinOp, ElemType, MapValType, ReadMode, SleepUnit, Type, UnaryOp};
use chant_core::checker::CheckedProgram;
use chant_core::ir::{
    normalize_zero, IrGuard, IrInstr, IrInterpPart, IrOp, IrProgram, IrRepeatKind, IrTask,
    IrValue,
};
use chant_core::ir_opt::format_chant_num;

struct RustEmitter {
    out: String,
    declared: Vec<HashSet<String>>,
    needs_ask_helper: bool,
    temp_uses: HashMap<u32, usize>,
    inlined_exprs: HashMap<u32, String>,
    inlined_interp: HashMap<u32, Vec<IrInterpPart>>,
}

/// Generates an idiomatic Rust equivalent of a validated Chant program via optimized IR.
pub fn emit_rust(checked: &CheckedProgram<'_>) -> String {
    let ir = chant_core::compile_to_ir(checked);
    emit_rust_from_ir(&ir)
}

/// Generates an idiomatic Rust equivalent directly from a Chant IR program.
pub fn emit_rust_from_ir(ir: &IrProgram) -> String {
    let needs_ask_helper = any_instr_matches(ir, &|i| {
        matches!(i, IrInstr::Ask { .. } | IrInstr::RunShell { .. })
    });
    let needs_args = any_val_matches(ir, &|v| matches!(v, IrValue::Args))
        || any_instr_matches(ir, &|i| matches!(i, IrInstr::Arg { .. }));
    let needs_extract_helper = any_instr_matches(ir, &|i| matches!(i, IrInstr::Extract { .. }));
    let needs_map_import = any_instr_matches(ir, &|i| {
        matches!(
            i,
            IrInstr::AssignTemp {
                op: IrOp::MakeMap(_),
                ..
            } | IrInstr::MapSet { .. }
                | IrInstr::MapRemove { .. }
                | IrInstr::MapGet { .. }
                | IrInstr::EachMap { .. }
                | IrInstr::EachSlice { .. }
                | IrInstr::Extract { .. }
        )
    });

    let mut temp_uses = HashMap::new();
    for task in &ir.tasks {
        count_uses_block(&task.body, &mut temp_uses);
    }
    count_uses_block(&ir.main, &mut temp_uses);

    let mut emitter = RustEmitter {
        out: String::with_capacity(1024),
        declared: vec![HashSet::new()],
        needs_ask_helper,
        temp_uses,
        inlined_exprs: HashMap::new(),
        inlined_interp: HashMap::new(),
    };

    if emitter.needs_ask_helper {
        emitter.out.push_str("use std::io::{self, Write};\n");
    }
    if needs_map_import {
        emitter.out.push_str("use std::collections::HashMap;\n");
    }
    if emitter.needs_ask_helper || needs_map_import {
        emitter.out.push('\n');
    }

    emitter.out.push_str("fn main() {\n");
    if needs_args {
        emitter
            .out
            .push_str("    let args: Vec<String> = std::env::args().skip(1).collect();\n");
    }
    emitter.emit_block(&ir.main, 1);
    emitter.out.push_str("}\n");

    for task in &ir.tasks {
        emitter.emit_task(task);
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

    if needs_extract_helper {
        emitter.out.push_str(
            r#"
fn extract_pattern(src: &str, lits: &[&str], keys: &[&str]) -> Option<HashMap<String, String>> {
    let mut rest = src;
    if !lits[0].is_empty() {
        let pos = rest.find(lits[0])?;
        rest = &rest[pos + lits[0].len()..];
    }
    let mut out = HashMap::with_capacity(keys.len());
    for (i, key) in keys.iter().enumerate() {
        let sep = lits[i + 1];
        if sep.is_empty() {
            out.insert((*key).to_string(), rest.to_string());
            rest = "";
        } else {
            let hit = rest.find(sep)?;
            out.insert((*key).to_string(), rest[..hit].to_string());
            rest = &rest[hit + sep.len()..];
        }
    }
    Some(out)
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

fn any_instr_matches(ir: &IrProgram, pred: &dyn Fn(&IrInstr) -> bool) -> bool {
    fn walk(instrs: &[IrInstr], pred: &dyn Fn(&IrInstr) -> bool) -> bool {
        for instr in instrs {
            if pred(instr) {
                return true;
            }
            match instr {
                IrInstr::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    if walk(then_body, pred) || walk(else_body, pred) {
                        return true;
                    }
                }
                IrInstr::Match { arms, .. } => {
                    if arms.iter().any(|arm| walk(&arm.body, pred)) {
                        return true;
                    }
                }
                IrInstr::Each { body, .. }
                | IrInstr::EachFileLine { body, .. }
                | IrInstr::EachStdinLine { body, .. }
                | IrInstr::Repeat { body, .. }
                | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                    if walk(body, pred) {
                        return true;
                    }
                }
                IrInstr::Ask {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::ToNumber {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::ToFlag {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::Read {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::Write {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::Capture {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::CaptureExec {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::RunShell {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::RunExec {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::Env {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::Arg {
                    guard: IrGuard::Block(b),
                    ..
                } => {
                    if walk(b, pred) {
                        return true;
                    }
                }
                IrInstr::MapGet {
                    guard: Some(IrGuard::Block(b)),
                    ..
                }
                | IrInstr::ListGet {
                    guard: Some(IrGuard::Block(b)),
                    ..
                }
                | IrInstr::SplitDestruct {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::EachMap { body: b, .. }
                | IrInstr::EachSlice { body: b, .. }
                | IrInstr::Extract { guard: IrGuard::Block(b), .. } => {
                    if walk(b, pred) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
    ir.tasks.iter().any(|t| walk(&t.body, pred)) || walk(&ir.main, pred)
}

fn any_val_matches(ir: &IrProgram, pred: &dyn Fn(&IrValue) -> bool) -> bool {
    fn walk_op(op: &IrOp, pred: &dyn Fn(&IrValue) -> bool) -> bool {
        match op {
            IrOp::Value(v)
            | IrOp::Unary { val: v, .. }
            | IrOp::IsEmpty { val: v, .. }
            | IrOp::IsNotEmpty { val: v, .. }
            | IrOp::CountOf { val: v, .. }
            | IrOp::Exists(v)
            | IrOp::NotExists(v) => pred(v),
            IrOp::Binary { lhs, rhs, .. } => pred(lhs) || pred(rhs),
            IrOp::Interpolate { parts } => parts
                .iter()
                .any(|p| matches!(p, IrInterpPart::Val { val, .. } if pred(val))),
            IrOp::MakeList { items, .. } | IrOp::Call { args: items, .. } => items.iter().any(pred),
            IrOp::BlackBox { val, .. } => pred(val),
            IrOp::MakeMap(_) | IrOp::Now | IrOp::Timestamp | IrOp::Os | IrOp::Arch => false,
            IrOp::FilesIn(v) => pred(v),
            IrOp::Split { text: a, sep: b } | IrOp::Join { list: a, sep: b } => pred(a) || pred(b),
            IrOp::Replace { old, new, text } => pred(old) || pred(new) || pred(text),
            IrOp::ListAt {
                list,
                index,
                default,
                ..
            } => pred(list) || pred(index) || default.as_ref().is_some_and(pred),
            IrOp::SliceRange {
                target,
                start,
                end,
                ..
            } => pred(target) || start.as_ref().is_some_and(pred) || end.as_ref().is_some_and(pred),
            IrOp::ResultOk { val, .. }
            | IrOp::ResultErr { val, .. }
            | IrOp::ResultIsOk(val)
            | IrOp::ResultUnwrap(val)
            | IrOp::ResultUnwrapErr(val)
            | IrOp::EnumDebug { val, .. }
            | IrOp::FieldAccess { target: val, .. }
            | IrOp::TupleIndex { target: val, .. }
            | IrOp::OptionSome { val, .. }
            | IrOp::OptionIsSome(val)
            | IrOp::OptionUnwrap(val) => pred(val),
            IrOp::OptionNone { .. } => false,
            IrOp::RecordInit { fields, .. } => fields.iter().any(|(_, v)| pred(v)),
            IrOp::TupleInit { elems, .. } => elems.iter().any(pred),
        }
    }
    fn walk_guard(g: &IrGuard, pred: &dyn Fn(&IrValue) -> bool) -> bool {
        match g {
            IrGuard::Stop { message } => pred(message),
            IrGuard::Break | IrGuard::Skip => false,
            IrGuard::Block(b) => walk(b, pred),
        }
    }
    fn walk(instrs: &[IrInstr], pred: &dyn Fn(&IrValue) -> bool) -> bool {
        for instr in instrs {
            let hit = match instr {
                IrInstr::AssignTemp { op, .. } => walk_op(op, pred),
                IrInstr::DeclVar { val, .. }
                | IrInstr::Show { val, .. }
                | IrInstr::Exit { code: val }
                | IrInstr::Sleep { duration: val, .. }
                | IrInstr::ListAdd { val, .. }
                | IrInstr::ListRemove { val, .. } => pred(val),
                IrInstr::AssignVar { val, .. } | IrInstr::FieldAssign { val, .. } => {
                    val.as_ref().is_some_and(pred)
                }
                IrInstr::If {
                    cond,
                    then_body,
                    else_body,
                } => pred(cond) || walk(then_body, pred) || walk(else_body, pred),
                IrInstr::Match { target, arms, .. } => {
                    pred(target) || arms.iter().any(|arm| walk(&arm.body, pred))
                }
                IrInstr::Each { list, body, .. } => pred(list) || walk(body, pred),
                IrInstr::EachFileLine {
                    path, guard, body, ..
                } => pred(path) || walk_guard(guard, pred) || walk(body, pred),
                IrInstr::EachStdinLine { body, .. } => walk(body, pred),
                IrInstr::Repeat { kind, body, .. } => {
                    let k_hit = match kind {
                        IrRepeatKind::Forever => false,
                        IrRepeatKind::Times(c) => pred(c),
                    };
                    k_hit || walk(body, pred)
                }
                IrInstr::Stop { message } => pred(message),
                IrInstr::Ask { prompt, guard, .. } => pred(prompt) || walk_guard(guard, pred),
                IrInstr::ToNumber { source, guard, .. }
                | IrInstr::ToFlag { source, guard, .. } => pred(source) || walk_guard(guard, pred),
                IrInstr::ToText { source, .. } => pred(source),
                IrInstr::Read { path, guard, .. }
                | IrInstr::Capture {
                    command: path,
                    guard,
                    ..
                } => pred(path) || walk_guard(guard, pred),
                IrInstr::Write {
                    content,
                    path,
                    guard,
                    ..
                } => pred(content) || pred(path) || walk_guard(guard, pred),
                IrInstr::RunShell { command, guard, .. } => {
                    pred(command) || walk_guard(guard, pred)
                }
                IrInstr::RunExec { args, guard }
                | IrInstr::CaptureExec { args, guard, .. } => pred(args) || walk_guard(guard, pred),
                IrInstr::Env {
                    name,
                    default_val,
                    guard,
                    ..
                } => {
                    pred(name)
                        || default_val.as_ref().is_some_and(pred)
                        || walk_guard(guard, pred)
                }
                IrInstr::Arg {
                    index,
                    default_val,
                    guard,
                    ..
                } => {
                    pred(index)
                        || default_val.as_ref().is_some_and(pred)
                        || walk_guard(guard, pred)
                }
                IrInstr::MapSet { key, val, .. } => pred(key) || pred(val),
                IrInstr::MapRemove { key, .. } => pred(key),
                IrInstr::MapGet {
                    key,
                    default_val,
                    guard,
                    ..
                } => {
                    pred(key)
                        || default_val.as_ref().is_some_and(pred)
                        || guard.as_ref().is_some_and(|g| walk_guard(g, pred))
                }
                IrInstr::ListGet {
                    index,
                    default_val,
                    guard,
                    ..
                } => {
                    pred(index)
                        || default_val.as_ref().is_some_and(pred)
                        || guard.as_ref().is_some_and(|g| walk_guard(g, pred))
                }
                IrInstr::SplitDestruct {
                    text, sep, guard, ..
                } => pred(text) || pred(sep) || walk_guard(guard, pred),
                IrInstr::EachMap { body, .. }
                | IrInstr::EachSlice { body, .. }
                | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => walk(body, pred),
                IrInstr::Extract { source, guard, .. } => pred(source) || walk_guard(guard, pred),
                IrInstr::Assert { cond, .. } => pred(cond),
                IrInstr::AssertEq { actual, expected, .. } => pred(actual) || pred(expected),
                IrInstr::CallTask { args, .. } => args.iter().any(pred),
                IrInstr::Return { val: Some(v), .. } => pred(v),
                IrInstr::Break(_) | IrInstr::Continue(_) | IrInstr::Return { val: None, .. } => false,
            };
            if hit {
                return true;
            }
        }
        false
    }
    ir.tasks.iter().any(|t| walk(&t.body, pred)) || walk(&ir.main, pred)
}

fn count_val(v: &IrValue, uses: &mut HashMap<u32, usize>) {
    if let IrValue::Temp(id) = v {
        *uses.entry(*id).or_insert(0) += 1;
    }
}

fn count_uses_block(instrs: &[IrInstr], uses: &mut HashMap<u32, usize>) {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { op, .. } => match op {
                IrOp::Value(v)
                | IrOp::Unary { val: v, .. }
                | IrOp::IsEmpty { val: v, .. }
                | IrOp::IsNotEmpty { val: v, .. }
                | IrOp::CountOf { val: v, .. }
                | IrOp::Exists(v)
                | IrOp::NotExists(v) => count_val(v, uses),
                IrOp::Binary { lhs, rhs, .. } => {
                    count_val(lhs, uses);
                    count_val(rhs, uses);
                }
                IrOp::Interpolate { parts } => {
                    for p in parts {
                        if let IrInterpPart::Val { val, .. } = p {
                            count_val(val, uses);
                        }
                    }
                }
                IrOp::MakeList { items, .. } | IrOp::Call { args: items, .. } => {
                    for it in items {
                        count_val(it, uses);
                    }
                }
                IrOp::BlackBox { val, .. } => count_val(val, uses),
                IrOp::MakeMap(_) | IrOp::Now | IrOp::Timestamp | IrOp::Os | IrOp::Arch => {}
                IrOp::FilesIn(v) => count_val(v, uses),
                IrOp::Split { text: a, sep: b } | IrOp::Join { list: a, sep: b } => {
                    count_val(a, uses);
                    count_val(b, uses);
                }
                IrOp::Replace { old, new, text } => {
                    count_val(old, uses);
                    count_val(new, uses);
                    count_val(text, uses);
                }
                IrOp::ListAt {
                    list,
                    index,
                    default,
                    ..
                } => {
                    count_val(list, uses);
                    count_val(index, uses);
                    if let Some(d) = default {
                        count_val(d, uses);
                    }
                }
                IrOp::SliceRange {
                    target,
                    start,
                    end,
                    ..
                } => {
                    count_val(target, uses);
                    if let Some(s) = start {
                        count_val(s, uses);
                    }
                    if let Some(e) = end {
                        count_val(e, uses);
                    }
                }
                IrOp::ResultOk { val, .. }
                | IrOp::ResultErr { val, .. }
                | IrOp::ResultIsOk(val)
                | IrOp::ResultUnwrap(val)
                | IrOp::ResultUnwrapErr(val)
                | IrOp::EnumDebug { val, .. }
                | IrOp::FieldAccess { target: val, .. }
                | IrOp::TupleIndex { target: val, .. }
                | IrOp::OptionSome { val, .. }
                | IrOp::OptionIsSome(val)
                | IrOp::OptionUnwrap(val) => count_val(val, uses),
                IrOp::OptionNone { .. } => {}
                IrOp::RecordInit { fields, .. } => {
                    for (_, v) in fields {
                        count_val(v, uses);
                    }
                }
                IrOp::TupleInit { elems, .. } => {
                    for v in elems {
                        count_val(v, uses);
                    }
                }
            },
            IrInstr::DeclVar { val, .. }
            | IrInstr::Show { val, .. }
            | IrInstr::Exit { code: val }
            | IrInstr::Sleep { duration: val, .. }
            | IrInstr::ListAdd { val, .. }
            | IrInstr::ListRemove { val, .. } => count_val(val, uses),
            IrInstr::AssignVar { val, .. } | IrInstr::FieldAssign { val, .. } => {
                if let Some(v) = val {
                    count_val(v, uses);
                }
            }
            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                count_val(cond, uses);
                count_uses_block(then_body, uses);
                count_uses_block(else_body, uses);
            }
            IrInstr::Match { target, arms, .. } => {
                count_val(target, uses);
                for arm in arms {
                    count_uses_block(&arm.body, uses);
                }
            }
            IrInstr::Each { list, body, .. } => {
                count_val(list, uses);
                count_uses_block(body, uses);
            }
            IrInstr::EachFileLine {
                path, guard, body, ..
            } => {
                count_val(path, uses);
                count_uses_guard(guard, uses);
                count_uses_block(body, uses);
            }
            IrInstr::EachStdinLine { body, .. } => {
                count_uses_block(body, uses);
            }
            IrInstr::Repeat { kind, body, .. } => {
                if let IrRepeatKind::Times(c) = kind {
                    count_val(c, uses);
                }
                count_uses_block(body, uses);
            }
            IrInstr::Stop { message } => count_val(message, uses),
            IrInstr::Ask { prompt, guard, .. } => {
                count_val(prompt, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::ToNumber { source, guard, .. }
            | IrInstr::ToFlag { source, guard, .. } => {
                count_val(source, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::ToText { source, .. } => {
                count_val(source, uses);
            }
            IrInstr::Read { path, guard, .. }
            | IrInstr::Capture {
                command: path,
                guard,
                ..
            } => {
                count_val(path, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::Write {
                content,
                path,
                guard,
                ..
            } => {
                count_val(content, uses);
                count_val(path, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::RunShell { command, guard, .. } => {
                count_val(command, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::RunExec { args, guard }
            | IrInstr::CaptureExec { args, guard, .. } => {
                count_val(args, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::Env {
                name,
                default_val,
                guard,
                ..
            } => {
                count_val(name, uses);
                if let Some(d) = default_val {
                    count_val(d, uses);
                }
                count_uses_guard(guard, uses);
            }
            IrInstr::Arg {
                index,
                default_val,
                guard,
                ..
            } => {
                count_val(index, uses);
                if let Some(d) = default_val {
                    count_val(d, uses);
                }
                count_uses_guard(guard, uses);
            }
            IrInstr::MapSet { key, val, .. } => {
                count_val(key, uses);
                count_val(val, uses);
            }
            IrInstr::MapRemove { key, .. } => count_val(key, uses),
            IrInstr::MapGet {
                key,
                default_val,
                guard,
                ..
            } => {
                count_val(key, uses);
                if let Some(dv) = default_val {
                    count_val(dv, uses);
                }
                if let Some(g) = guard {
                    count_uses_guard(g, uses);
                }
            }
            IrInstr::ListGet {
                index,
                default_val,
                guard,
                ..
            } => {
                count_val(index, uses);
                if let Some(dv) = default_val {
                    count_val(dv, uses);
                }
                if let Some(g) = guard {
                    count_uses_guard(g, uses);
                }
            }
            IrInstr::SplitDestruct {
                text, sep, guard, ..
            } => {
                count_val(text, uses);
                count_val(sep, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::EachMap { body, .. }
            | IrInstr::EachSlice { body, .. }
            | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => count_uses_block(body, uses),
            IrInstr::Extract { source, guard, .. } => {
                count_val(source, uses);
                count_uses_guard(guard, uses);
            }
            IrInstr::CallTask { args, .. } => {
                for a in args {
                    count_val(a, uses);
                }
            }
            IrInstr::Return { val: Some(v), .. } => count_val(v, uses),
            IrInstr::Assert { cond, .. } => count_val(cond, uses),
            IrInstr::AssertEq { actual, expected, .. } => {
                count_val(actual, uses);
                count_val(expected, uses);
            }
            IrInstr::Break(_) | IrInstr::Continue(_) | IrInstr::Return { val: None, .. } => {}
        }
    }
}

fn count_uses_guard(guard: &IrGuard, uses: &mut HashMap<u32, usize>) {
    match guard {
        IrGuard::Stop { message } => count_val(message, uses),
        IrGuard::Break | IrGuard::Skip => {}
        IrGuard::Block(b) => count_uses_block(b, uses),
    }
}

impl RustEmitter {
    fn emit_task(&mut self, task: &IrTask) {
        let params: Vec<String> = task
            .params
            .iter()
            .map(|(n, ty)| format!("{n}: {}", rust_type_name(*ty)))
            .collect();
        let ret = match task.return_ty {
            Some(rt) => format!(" -> {}", rust_type_name(rt)),
            None => String::new(),
        };
        let _ = writeln!(self.out, "\nfn {}({}){ret} {{", task.name, params.join(", "));
        self.push_scope();
        for (n, _) in &task.params {
            self.mark_declared(n);
        }
        self.emit_block(&task.body, 1);
        self.pop_scope();
        self.out.push_str("}\n");
    }

    fn push_scope(&mut self) {
        self.declared.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        self.declared.pop();
    }

    fn is_declared(&self, name: &str) -> bool {
        self.declared.iter().rev().any(|s| s.contains(name))
    }

    fn mark_declared(&mut self, name: &str) {
        if let Some(s) = self.declared.last_mut() {
            s.insert(name.to_string());
        }
    }

    fn indent(&mut self, level: usize) {
        for _ in 0..level {
            self.out.push_str("    ");
        }
    }

    fn val_to_rust(&mut self, val: &IrValue) -> String {
        match val {
            IrValue::ConstNum(n) => {
                let s = format_chant_num(normalize_zero(*n));
                if s.contains('.') || s.contains('e') {
                    s
                } else {
                    format!("{s}.0")
                }
            }
            IrValue::ConstText(s) => format!("\"{}\".to_string()", escape_rust_str(s)),
            IrValue::ConstFlag(b) => b.to_string(),
            IrValue::ConstEnum {
                enum_id,
                variant_id,
            } => format!("Enum{enum_id}::V{variant_id}"),
            IrValue::EmbeddedAsset { id, len } => format!("CHANT_ASSET_{id} /* {len} bytes */"),
            IrValue::Var(name) => name.clone(),
            IrValue::MutRef(name) => format!("&mut {name}"),
            IrValue::Args => "args".to_string(),
            IrValue::Temp(id) => {
                if let Some(inlined) = self.inlined_exprs.remove(id) {
                    inlined
                } else if let Some(parts) = self.inlined_interp.remove(id) {
                    self.render_interp_format(&parts)
                } else {
                    format!("t{id}")
                }
            }
        }
    }

    fn val_to_str_arg(&mut self, val: &IrValue) -> String {
        match val {
            IrValue::ConstText(s) => format!("\"{}\"", escape_rust_str(s)),
            IrValue::Var(name) => format!("&{name}"),
            IrValue::MutRef(name) => format!("&mut {name}"),
            _ => format!("&{}", self.val_to_rust(val)),
        }
    }

    fn render_interp_format(&mut self, parts: &[IrInterpPart]) -> String {
        let (fmt_str, args) = self.build_interp_args(parts);
        format!("format!(\"{fmt_str}\", {})", args.join(", "))
    }

    fn build_interp_args(&mut self, parts: &[IrInterpPart]) -> (String, Vec<String>) {
        let mut fmt_str = String::new();
        let mut args = Vec::new();
        for part in parts {
            match part {
                IrInterpPart::Lit(l) => fmt_str.push_str(&escape_rust_fmt(l)),
                IrInterpPart::Val { val, ty } => {
                    if matches!(ty, Type::List(_) | Type::MapText | Type::MapNumber) {
                        fmt_str.push_str("{:?}");
                    } else {
                        fmt_str.push_str("{}");
                    }
                    args.push(self.val_to_rust(val));
                }
            }
        }
        (fmt_str, args)
    }

    fn emit_block(&mut self, instrs: &[IrInstr], level: usize) {
        for instr in instrs {
            self.emit_instr(instr, level);
        }
    }

    fn emit_instr(&mut self, instr: &IrInstr, level: usize) {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                let single_use = self.temp_uses.get(dst).copied().unwrap_or(0) == 1;
                if single_use {
                    if let IrOp::Interpolate { parts } = op {
                        self.inlined_interp.insert(*dst, parts.clone());
                        return;
                    }
                    let rs = self.render_op(*ty, op);
                    self.inlined_exprs.insert(*dst, rs);
                    return;
                }
                let rs = self.render_op(*ty, op);
                self.indent(level);
                let _ = writeln!(self.out, "let t{dst} = {rs};");
            }

            IrInstr::DeclVar {
                name,
                mutable,
                val,
                ..
            } => {
                self.mark_declared(name);
                let kw = if *mutable { "let mut" } else { "let" };
                let rs = self.val_to_rust(val);
                self.indent(level);
                let _ = writeln!(self.out, "{kw} {name} = {rs};");
            }

            IrInstr::AssignVar { name, op, val, .. } => {
                self.indent(level);
                match op {
                    AssignOp::Inc => {
                        let _ = writeln!(self.out, "{name} += 1.0;");
                    }
                    AssignOp::AddAssign => {
                        let rhs = self.val_to_rust(val.as_ref().expect("AddAssign value"));
                        let _ = writeln!(self.out, "{name} += {rhs};");
                    }
                    AssignOp::Set => {
                        let rhs = self.val_to_rust(val.as_ref().expect("Set value"));
                        let _ = writeln!(self.out, "{name} = {rhs};");
                    }
                }
            }
            IrInstr::FieldAssign {
                target,
                field,
                op,
                val,
                ..
            } => {
                self.indent(level);
                match op {
                    AssignOp::Inc => {
                        let _ = writeln!(self.out, "{target}.{field} += 1.0;");
                    }
                    AssignOp::AddAssign => {
                        let rhs = self.val_to_rust(val.as_ref().expect("AddAssign value"));
                        let _ = writeln!(self.out, "{target}.{field} += {rhs};");
                    }
                    AssignOp::Set => {
                        let rhs = self.val_to_rust(val.as_ref().expect("Set value"));
                        let _ = writeln!(self.out, "{target}.{field} = {rhs};");
                    }
                }
            }

            IrInstr::Ask {
                prompt,
                target,
                guard,
                ..
            } => {
                let prompt_rs = self.val_to_str_arg(prompt);
                self.emit_fallible_bind(
                    target,
                    &format!("ask({prompt_rs})"),
                    guard,
                    level,
                    "\"\"",
                );
            }

            IrInstr::ToNumber {
                source,
                target,
                guard,
                ..
            } => {
                let src_rs = self.val_to_rust(source);
                self.emit_fallible_bind(
                    target,
                    &format!("{src_rs}.trim().parse::<f64>().ok()"),
                    guard,
                    level,
                    "0.0",
                );
            }

            IrInstr::ToText {
                source,
                target,
                ..
            } => {
                let src_rs = self.val_to_rust(source);
                self.indent(level);
                let _ = writeln!(self.out, "let {target} = ({src_rs}).to_string();");
            }

            IrInstr::ToFlag {
                source,
                target,
                guard,
                ..
            } => {
                let src_rs = self.val_to_rust(source);
                self.emit_fallible_bind(
                    target,
                    &format!("match {src_rs}.trim().to_ascii_lowercase().as_str() {{ \"true\" | \"1\" | \"yes\" => Some(true), \"false\" | \"0\" | \"no\" => Some(false), _ => None }}"),
                    guard,
                    level,
                    "false",
                );
            }

            IrInstr::Show { val, ty } => {
                self.indent(level);
                if let IrValue::Temp(id) = val {
                    if let Some(parts) = self.inlined_interp.remove(id) {
                        let (fmt_str, args) = self.build_interp_args(&parts);
                        let _ = writeln!(self.out, "println!(\"{fmt_str}\", {});", args.join(", "));
                        return;
                    }
                }
                if let IrValue::ConstText(s) = val {
                    let _ = writeln!(self.out, "println!(\"{}\");", escape_rust_fmt(s));
                    return;
                }
                let rs = self.val_to_rust(val);
                if matches!(ty, Type::List(_) | Type::MapText | Type::MapNumber) {
                    let _ = writeln!(self.out, "println!(\"{{:?}}\", {rs});");
                } else {
                    let _ = writeln!(self.out, "println!(\"{{}}\", {rs});");
                }
            }

            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                let cond_rs = self.val_to_rust(cond);
                self.indent(level);
                let _ = writeln!(self.out, "if {cond_rs} {{");
                self.push_scope();
                self.emit_block(then_body, level + 1);
                self.pop_scope();
                if !else_body.is_empty() {
                    self.indent(level);
                    self.out.push_str("} else {\n");
                    self.push_scope();
                    self.emit_block(else_body, level + 1);
                    self.pop_scope();
                }
                self.indent(level);
                self.out.push_str("}\n");
            }
            IrInstr::Match { target, arms, .. } => {
                let target_rs = self.val_to_rust(target);
                self.indent(level);
                let _ = writeln!(self.out, "match {target_rs} {{");
                for arm in arms {
                    self.indent(level + 1);
                    match &arm.pattern {
                        chant_core::ir::IrMatchPattern::Enum {
                            enum_id,
                            variant_id,
                        } => {
                            let _ = writeln!(self.out, "Enum{enum_id}::V{variant_id} => {{");
                        }
                        chant_core::ir::IrMatchPattern::Num(n) => {
                            let _ = writeln!(self.out, "{n} => {{");
                        }
                        chant_core::ir::IrMatchPattern::Text(s) => {
                            let _ = writeln!(self.out, "\"{}\" => {{", escape_rust_str(s));
                        }
                        chant_core::ir::IrMatchPattern::Wildcard => {
                            let _ = writeln!(self.out, "_ => {{");
                        }
                    }
                    self.push_scope();
                    self.emit_block(&arm.body, level + 2);
                    self.pop_scope();
                    self.indent(level + 1);
                    self.out.push_str("}\n");
                }
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::Stop { message } => {
                let msg_rs = self.val_to_rust(message);
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "eprintln!(\"Error: {{}}\", {msg_rs}); std::process::exit(1);"
                );
            }

            IrInstr::Exit { code } => {
                let code_rs = self.val_to_rust(code);
                self.indent(level);
                let _ = writeln!(self.out, "std::process::exit({code_rs} as i32);");
            }

            IrInstr::Sleep { duration, unit } => {
                let dur_rs = self.val_to_rust(duration);
                self.indent(level);
                match unit {
                    SleepUnit::Ms => {
                        let _ = writeln!(
                            self.out,
                            "std::thread::sleep(std::time::Duration::from_millis({dur_rs} as u64));"
                        );
                    }
                    SleepUnit::Sec => {
                        let _ = writeln!(
                            self.out,
                            "std::thread::sleep(std::time::Duration::from_secs_f64({dur_rs}));"
                        );
                    }
                }
            }

            IrInstr::Break(_) => {
                self.indent(level);
                self.out.push_str("break;\n");
            }

            IrInstr::Continue(_) => {
                self.indent(level);
                self.out.push_str("continue;\n");
            }

            IrInstr::CallTask { name, args } => {
                let args_rs: Vec<String> = args.iter().map(|a| self.val_to_rust(a)).collect();
                self.indent(level);
                let _ = writeln!(self.out, "{name}({});", args_rs.join(", "));
            }

            IrInstr::Return { val, .. } => {
                self.indent(level);
                if let Some(v) = val {
                    let v_rs = self.val_to_rust(v);
                    let _ = writeln!(self.out, "return {v_rs};");
                } else {
                    self.out.push_str("return;\n");
                }
            }
            IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                self.indent(level);
                self.out.push_str("// defer:\n");
                self.emit_block(body, level);
            }

            IrInstr::ListAdd { list, val, .. } => {
                let val_rs = self.val_to_rust(val);
                self.indent(level);
                let _ = writeln!(self.out, "{list}.push({val_rs});");
            }

            IrInstr::ListRemove { list, elem_ty, val } => {
                let val_rs = self.val_to_rust(val);
                self.indent(level);
                if *elem_ty == ElemType::Text {
                    let _ = writeln!(self.out, "{list}.retain(|x| x != &{val_rs});");
                } else {
                    let _ = writeln!(self.out, "{list}.retain(|&x| x != {val_rs});");
                }
            }

            IrInstr::Each {
                item, list, body, ..
            } => {
                let list_rs = self.val_to_rust(list);
                self.indent(level);
                let _ = writeln!(self.out, "for {item} in &{list_rs} {{");
                self.push_scope();
                self.mark_declared(item);
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::EachStdinLine {
                item,
                body,
                ..
            } => {
                self.indent(level);
                self.out.push_str("for _line in std::io::BufRead::lines(std::io::stdin().lock()) {\n");
                self.indent(level + 1);
                let _ = writeln!(self.out, "let {item} = _line.unwrap_or_default();");
                self.emit_block(body, level + 1);
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::EachFileLine {
                item,
                path,
                guard,
                body,
                ..
            } => {
                let path_rs = self.val_to_str_arg(path);
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "let _file = std::fs::File::open({path_rs}).ok();"
                );
                self.indent(level);
                self.out.push_str("let _ok = _file.is_some();\n");
                self.emit_ok_guard(guard, level);
                self.indent(level);
                self.out.push_str("if let Some(f) = _file {\n");
                self.indent(level + 1);
                self.out.push_str("use std::io::BufRead;\n");
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "for _res in std::io::BufReader::new(f).lines() {{"
                );
                self.push_scope();
                self.mark_declared(item);
                self.indent(level + 2);
                let _ = writeln!(self.out, "let {item} = _res.unwrap_or_default();");
                self.emit_block(body, level + 2);
                self.pop_scope();
                self.indent(level + 1);
                self.out.push_str("}\n");
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::Repeat { kind, body, .. } => {
                self.indent(level);
                match kind {
                    IrRepeatKind::Forever => self.out.push_str("loop {\n"),
                    IrRepeatKind::Times(c) => {
                        let c_rs = self.val_to_rust(c);
                        let _ = writeln!(self.out, "for _ in 0..({c_rs}.max(0.0) as usize) {{");
                    }
                }
                self.push_scope();
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::RunShell {
                command,
                target,
                guard,
            } => {
                let cmd_rs = self.val_to_str_arg(command);
                if let Some((t_name, _)) = target {
                    self.emit_fallible_bind(
                        t_name,
                        &format!("std::process::Command::new(\"sh\").arg(\"-c\").arg({cmd_rs}).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())"),
                        guard,
                        level,
                        "String::new()",
                    );
                } else {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "let _ok = std::process::Command::new(\"sh\").arg(\"-c\").arg({cmd_rs}).status().map(|s| s.success()).unwrap_or(false);"
                    );
                    self.emit_ok_guard(guard, level);
                }
            }

            IrInstr::RunExec { args, guard } => {
                let args_rs = self.val_to_rust(args);
                self.indent(level);
                let _ = writeln!(self.out, "let _cmd = {args_rs};");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "let _ok = _cmd.first().and_then(|bin| std::process::Command::new(bin).args(&_cmd[1..]).status().ok()).map(|s| s.success()).unwrap_or(false);"
                );
                self.emit_ok_guard(guard, level);
            }

            IrInstr::CaptureExec {
                args,
                target,
                guard,
                ..
            } => {
                let args_rs = self.val_to_rust(args);
                self.indent(level);
                let _ = writeln!(self.out, "let _cmd = {args_rs};");
                let opt_expr = "_cmd.first().and_then(|bin| std::process::Command::new(bin).args(&_cmd[1..]).output().ok()).filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_string())";
                self.emit_fallible_bind(target, opt_expr, guard, level, "String::new()");
            }

            IrInstr::Read {
                mode,
                path,
                target,
                guard,
                ..
            } => {
                let path_rs = self.val_to_str_arg(path);
                let (opt_expr, fallback) = match mode {
                    ReadMode::Text => (
                        format!("std::fs::read_to_string({path_rs}).ok()"),
                        "String::new()",
                    ),
                    ReadMode::Lines => (
                        format!("std::fs::read_to_string({path_rs}).ok().map(|s| s.lines().map(String::from).collect::<Vec<String>>())"),
                        "Vec::<String>::new()",
                    ),
                };
                self.emit_fallible_bind(target, &opt_expr, guard, level, fallback);
            }

            IrInstr::Write {
                content,
                path,
                append,
                guard,
            } => {
                let path_rs = self.val_to_str_arg(path);
                let content_rs = self.val_to_str_arg(content);
                self.indent(level);
                if *append {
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
                self.emit_ok_guard(guard, level);
            }

            IrInstr::Capture {
                mode,
                command,
                target,
                guard,
                ..
            } => {
                let cmd_rs = self.val_to_str_arg(command);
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
                self.emit_fallible_bind(target, &opt_expr, guard, level, fallback);
            }

            IrInstr::Arg {
                index,
                target,
                default_val,
                guard,
                ..
            } => {
                let idx_rs = self.val_to_rust(index);
                let opt_expr = format!("args.get((({idx_rs} as usize).saturating_sub(1))).cloned()");
                if let Some(def) = default_val {
                    let def_rs = self.val_to_rust(def);
                    self.indent(level);
                    let _ = writeln!(self.out, "let {target} = {opt_expr}.unwrap_or({def_rs});");
                } else {
                    self.emit_fallible_bind(target, &opt_expr, guard, level, "String::new()");
                }
            }

            IrInstr::Env {
                name,
                target,
                default_val,
                guard,
                ..
            } => {
                let name_rs = self.val_to_str_arg(name);
                let opt_expr =
                    format!("std::env::var({name_rs}).ok().filter(|v| !v.is_empty())");
                if let Some(def) = default_val {
                    let def_rs = self.val_to_rust(def);
                    self.indent(level);
                    let _ = writeln!(self.out, "let {target} = {opt_expr}.unwrap_or({def_rs});");
                } else {
                    self.emit_fallible_bind(target, &opt_expr, guard, level, "String::new()");
                }
            }

            IrInstr::MapSet { map, key, val, .. } => {
                let k_rs = self.val_to_rust(key);
                let v_rs = self.val_to_rust(val);
                self.indent(level);
                let _ = writeln!(self.out, "{map}.insert({k_rs}, {v_rs});");
            }

            IrInstr::MapRemove { map, key, .. } => {
                let k_rs = self.val_to_str_arg(key);
                self.indent(level);
                let _ = writeln!(self.out, "{map}.remove({k_rs});");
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
                let k_rs = self.val_to_str_arg(key);
                let clone_fn = if *val_ty == MapValType::Text {
                    ".cloned()"
                } else {
                    ".copied()"
                };
                if let Some(dv) = default_val {
                    let dv_rs = self.val_to_rust(dv);
                    let already = self.is_declared(target);
                    if !already {
                        self.mark_declared(target);
                    }
                    let prefix = if already { "" } else { "let " };
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "{prefix}{target} = {map}.get({k_rs}){clone_fn}.unwrap_or({dv_rs});"
                    );
                } else {
                    let fallback = if *val_ty == MapValType::Text {
                        "String::new()"
                    } else {
                        "0.0"
                    };
                    let g = guard.as_ref().unwrap_or(&IrGuard::Skip);
                    self.emit_fallible_bind(
                        target,
                        &format!("{map}.get({k_rs}){clone_fn}"),
                        g,
                        level,
                        fallback,
                    );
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
                let i_rs = self.val_to_rust(index);
                let clone_fn = if *elem_ty == ElemType::Text {
                    ".cloned()"
                } else {
                    ".copied()"
                };
                let lookup_expr = format!("({i_rs} >= 0.0).then(|| {list}.get({i_rs} as usize){clone_fn}).flatten()");
                if let Some(dv) = default_val {
                    let dv_rs = self.val_to_rust(dv);
                    let already = self.is_declared(target);
                    if !already {
                        self.mark_declared(target);
                    }
                    let prefix = if already { "" } else { "let " };
                    self.indent(level);
                    let _ = writeln!(self.out, "{prefix}{target} = {lookup_expr}.unwrap_or({dv_rs});");
                } else {
                    let fallback = match elem_ty {
                        ElemType::Text => "String::new()",
                        ElemType::Number => "0.0",
                        ElemType::Flag => "false",
                    };
                    let g = guard.as_ref().unwrap_or(&IrGuard::Skip);
                    self.emit_fallible_bind(target, &lookup_expr, g, level, fallback);
                }
            }

            IrInstr::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            } => {
                let t_rs = self.val_to_rust(text);
                let s_rs = self.val_to_str_arg(sep);
                let tmp = format!("_split_parts_{level}_{}", targets.len());
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "let {tmp}: Vec<&str> = {t_rs}.split({s_rs}).collect();"
                );
                self.indent(level);
                let _ = writeln!(self.out, "let _ok = {tmp}.len() >= {};", targets.len());
                self.emit_ok_guard(guard, level);
                for (idx, (t_name, _)) in targets.iter().enumerate() {
                    let already = self.is_declared(t_name);
                    if !already {
                        self.mark_declared(t_name);
                    }
                    let prefix = if already { "" } else { "let " };
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "{prefix}{t_name} = {tmp}.get({idx}).copied().unwrap_or(\"\").to_string();"
                    );
                }
            }

            IrInstr::EachSlice { item, slice, body, .. } => {
                let sl_rs = self.val_to_rust(slice);
                self.indent(level);
                let _ = writeln!(self.out, "for {item} in {sl_rs}.as_bytes() {{");
                self.push_scope();
                self.mark_declared(item);
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }
            IrInstr::EachMap { item, map, body, .. } => {
                self.indent(level);
                let _ = writeln!(self.out, "for {item} in {map}.keys() {{");
                self.push_scope();
                self.mark_declared(item);
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::Extract {
                literals,
                keys,
                source,
                target,
                guard,
                ..
            } => {
                let src_rs = self.val_to_str_arg(source);
                let lits_rs: Vec<String> = literals
                    .iter()
                    .map(|l| format!("\"{}\"", escape_rust_str(l)))
                    .collect();
                let keys_rs: Vec<String> = keys
                    .iter()
                    .map(|k| format!("\"{}\"", escape_rust_str(k)))
                    .collect();
                let call = format!(
                    "extract_pattern({src_rs}, &[{}], &[{}])",
                    lits_rs.join(", "),
                    keys_rs.join(", ")
                );
                self.emit_fallible_bind(target, &call, guard, level, "HashMap::new()");
            }
            IrInstr::Assert { cond, .. } => {
                let c_rs = self.val_to_rust(cond);
                self.indent(level);
                let _ = writeln!(self.out, "assert!({c_rs});");
            }
            IrInstr::AssertEq {
                actual, expected, ..
            } => {
                let a_rs = self.val_to_rust(actual);
                let e_rs = self.val_to_rust(expected);
                self.indent(level);
                let _ = writeln!(self.out, "assert_eq!({a_rs}, {e_rs});");
            }
        }
    }

    fn render_op(&mut self, ty: Type, op: &IrOp) -> String {
        match op {
            IrOp::Value(v) => self.val_to_rust(v),
            IrOp::Unary { op: u_op, val } => {
                let inner = self.val_to_rust(val);
                match u_op {
                    UnaryOp::Neg => format!("-{inner}"),
                    UnaryOp::Not => format!("!{inner}"),
                    UnaryOp::BitNot => format!("(!({inner} as i64))"),
                    UnaryOp::Trim => format!("{inner}.trim().to_string()"),
                    UnaryOp::Lower => format!("{inner}.to_ascii_lowercase()"),
                    UnaryOp::Upper => format!("{inner}.to_ascii_uppercase()"),
                }
            }
            IrOp::Binary { op: b_op, lhs, rhs } => {
                if matches!(b_op, BinOp::Contains | BinOp::StartsWith | BinOp::EndsWith) {
                    let l = self.val_to_rust(lhs);
                    let r = self.val_to_str_arg(rhs);
                    let method = match b_op {
                        BinOp::Contains => "contains",
                        BinOp::StartsWith => "starts_with",
                        BinOp::EndsWith => "ends_with",
                        _ => unreachable!(),
                    };
                    return format!("{l}.{method}({r})");
                }
                if *b_op == BinOp::Matches {
                    let l = self.val_to_rust(lhs);
                    let r = self.val_to_str_arg(rhs);
                    return format!("regex_is_match({l}, {r})");
                }
                if *b_op == BinOp::Has {
                    let l = self.val_to_rust(lhs);
                    let r = self.val_to_str_arg(rhs);
                    return format!("{l}.contains_key({r})");
                }
                let l = self.val_to_rust(lhs);
                let r = self.val_to_rust(rhs);
                let sym = match b_op {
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
                    BinOp::Eq | BinOp::Is => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::Has
                    | BinOp::Contains
                    | BinOp::StartsWith
                    | BinOp::EndsWith
                    | BinOp::Matches => {
                        unreachable!()
                    }
                };
                format!("({l} {sym} {r})")
            }
            IrOp::Interpolate { parts } => self.render_interp_format(parts),
            IrOp::MakeList { elem, items } => {
                if items.is_empty() {
                    let et = elem.or(match ty {
                        Type::List(e) => e,
                        _ => None,
                    });
                    if let Some(et) = et {
                        let ty_str = match et {
                            ElemType::Text => "String",
                            ElemType::Number => "f64",
                            ElemType::Flag => "bool",
                        };
                        return format!("Vec::<{ty_str}>::new()");
                    }
                    return "Vec::new()".to_string();
                }
                let elems: Vec<String> = items.iter().map(|it| self.val_to_rust(it)).collect();
                format!("vec![{}]", elems.join(", "))
            }
            IrOp::MakeMap(MapValType::Text) => "HashMap::<String, String>::new()".to_string(),
            IrOp::MakeMap(MapValType::Number) => "HashMap::<String, f64>::new()".to_string(),
            IrOp::Now => {
                "std::process::Command::new(\"date\").arg(\"+%Y-%m-%d %H:%M:%S\").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()".to_string()
            }
            IrOp::Timestamp => {
                "std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)".to_string()
            }
            IrOp::Os => "std::env::consts::OS.to_string()".to_string(),
            IrOp::Arch => "std::env::consts::ARCH.to_string()".to_string(),
            IrOp::Split { text, sep } => {
                let t = self.val_to_str_arg(text);
                let s = self.val_to_str_arg(sep);
                format!("{t}.split({s}).map(|x| x.to_string()).collect::<Vec<String>>()")
            }
            IrOp::Join { list, sep } => {
                let l = self.val_to_rust(list);
                let s = self.val_to_str_arg(sep);
                format!("{l}.join({s})")
            }
            IrOp::Replace { old, new, text } => {
                let o = self.val_to_str_arg(old);
                let n = self.val_to_str_arg(new);
                let t = self.val_to_str_arg(text);
                format!("{t}.replace({o}, {n})")
            }
            IrOp::FilesIn(dir) => {
                let d = self.val_to_str_arg(dir);
                format!("std::fs::read_dir({d}).map(|rd| rd.filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().into_owned())).collect::<Vec<String>>()).unwrap_or_default()")
            }
            IrOp::IsEmpty { val, .. } => {
                let inner = self.val_to_rust(val);
                format!("{inner}.is_empty()")
            }
            IrOp::IsNotEmpty { val, .. } => {
                let inner = self.val_to_rust(val);
                format!("!{inner}.is_empty()")
            }
            IrOp::CountOf { val, .. } => {
                let inner = self.val_to_rust(val);
                format!("({inner}.len() as f64)")
            }
            IrOp::Exists(val) => {
                let path_rs = self.val_to_str_arg(val);
                format!("std::path::Path::new({path_rs}).exists()")
            }
            IrOp::NotExists(val) => {
                let path_rs = self.val_to_str_arg(val);
                format!("!std::path::Path::new({path_rs}).exists()")
            }
            IrOp::BlackBox { val, .. } => format!("std::hint::black_box({})", self.val_to_rust(val)),
            IrOp::Call { name, args } => {
                let args_rs: Vec<String> = args.iter().map(|a| self.val_to_rust(a)).collect();
                format!("{name}({})", args_rs.join(", "))
            }
            IrOp::ListAt {
                list,
                index,
                default,
                ..
            } => {
                let list_rs = self.val_to_rust(list);
                let idx_rs = self.val_to_rust(index);
                let fallback = match default {
                    Some(d) => format!("unwrap_or({})", self.val_to_rust(d)),
                    None => "unwrap_or_default()".to_string(),
                };
                format!("({idx_rs} >= 0.0).then(|| {list_rs}.get(({idx_rs}) as usize)).flatten().cloned().{fallback}")
            }
            IrOp::SliceRange {
                target,
                start,
                end,
                ..
            } => {
                let t_rs = self.val_to_rust(target);
                let s_rs = start.as_ref().map_or_else(|| "0".to_string(), |s| format!("({} as usize)", self.val_to_rust(s)));
                let e_rs = end.as_ref().map_or_else(String::new, |e| format!("({} as usize)", self.val_to_rust(e)));
                format!("&{t_rs}[{s_rs}..{e_rs}]")
            }
            IrOp::ResultOk { val, .. } => format!("Ok({})", self.val_to_rust(val)),
            IrOp::ResultErr { val, .. } => format!("Err({})", self.val_to_rust(val)),
            IrOp::ResultIsOk(val) => format!("{}.is_ok()", self.val_to_rust(val)),
            IrOp::ResultUnwrap(val) => format!("{}.unwrap()", self.val_to_rust(val)),
            IrOp::ResultUnwrapErr(val) => format!("{}.unwrap_err()", self.val_to_rust(val)),
            IrOp::EnumDebug { val, .. } => format!("format!(\"{{:?}}\", {})", self.val_to_rust(val)),
            IrOp::RecordInit { rec_id, fields } => {
                let fs: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", self.val_to_rust(v)))
                    .collect();
                format!("Record#{rec_id} {{ {} }}", fs.join(", "))
            }
            IrOp::FieldAccess { target, field, .. } => {
                format!("{}.{field}", self.val_to_rust(target))
            }
            IrOp::TupleInit { elems, .. } => {
                let es: Vec<String> = elems.iter().map(|v| self.val_to_rust(v)).collect();
                format!("({})", es.join(", "))
            }
            IrOp::TupleIndex { target, index, .. } => {
                format!("{}.{index}", self.val_to_rust(target))
            }
            IrOp::OptionSome { val, .. } => format!("Some({})", self.val_to_rust(val)),
            IrOp::OptionNone { .. } => "None".to_string(),
            IrOp::OptionIsSome(v) => format!("{}.is_some()", self.val_to_rust(v)),
            IrOp::OptionUnwrap(v) => format!("{}.unwrap()", self.val_to_rust(v)),
        }
    }

    fn emit_ok_guard(&mut self, guard: &IrGuard, level: usize) {
        match guard {
            IrGuard::Stop { message } => {
                let msg_rs = self.val_to_rust(message);
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "if !_ok {{ eprintln!(\"Error: {{}}\", {msg_rs}); std::process::exit(1); }}"
                );
            }
            IrGuard::Block(body) => {
                self.indent(level);
                self.out.push_str("if !_ok {\n");
                self.push_scope();
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }
            IrGuard::Break => {
                self.indent(level);
                self.out.push_str("if !_ok { break; }\n");
            }
            IrGuard::Skip => {}
        }
    }

    fn emit_fallible_bind(
        &mut self,
        target: &str,
        opt_expr: &str,
        guard: &IrGuard,
        level: usize,
        fallback_default: &str,
    ) {
        let already = self.is_declared(target);
        if !already {
            self.mark_declared(target);
        }
        let prefix = if already { "" } else { "let " };
        match guard {
            IrGuard::Stop { message } => {
                let msg_rs = self.val_to_rust(message);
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
            IrGuard::Break => {
                self.indent(level);
                let _ = writeln!(self.out, "{prefix}{target} = match {opt_expr} {{");
                self.indent(level + 1);
                self.out.push_str("Some(v) => v,\n");
                self.indent(level + 1);
                self.out.push_str("None => break,\n");
                self.indent(level);
                self.out.push_str("};\n");
            }
            IrGuard::Skip => {
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "{prefix}{target} = {opt_expr}.unwrap_or_else(|| {fallback_default}.into());"
                );
            }
            IrGuard::Block(body) => {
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
}

fn rust_type_name(ty: Type) -> &'static str {
    match ty {
        Type::Text => "String",
        Type::Number => "f64",
        Type::Flag => "bool",
        Type::List(Some(ElemType::Number)) => "Vec<f64>",
        Type::List(Some(ElemType::Flag)) => "Vec<bool>",
        Type::List(_) => "Vec<String>",
        Type::MapText => "HashMap<String, String>",
        Type::MapNumber => "HashMap<String, f64>",
        Type::Enum(_) => "i32",
        Type::Slice => "&str",
        Type::Unit => "()",
        Type::Result { .. } => "Result<_, _>",
        Type::Option(_) => "Option<_>",
        Type::Record(_) => "Record",
        Type::Tuple(_) => "Tuple",
    }
}

fn escape_rust_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x1b' => out.push_str("\\x1b"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_rust_fmt(s: &str) -> String {
    escape_rust_str(s).replace('{', "{{").replace('}', "}}")
}
