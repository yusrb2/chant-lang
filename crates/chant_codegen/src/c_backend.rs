use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use chant_core::ast::{AssignOp, BinOp, ElemType, MapValType, ReadMode, SleepUnit, Type, UnaryOp};
use chant_core::checker::CheckedProgram;
use chant_core::ir::{
    normalize_zero, IrGuard, IrInstr, IrInterpPart, IrOp, IrProgram, IrRepeatKind, IrTask, IrValue,
};
use chant_core::ir_opt::format_chant_num;

#[derive(Default)]
struct UsageFlags {
    uses_cli_args: bool,
    uses_text_list: bool,
    uses_text_list_at: bool,
    uses_text_list_remove: bool,
    uses_text_list_clear: bool,
    uses_num_list: bool,
    uses_num_list_at: bool,
    uses_num_list_remove: bool,
    uses_flag_list: bool,
    uses_flag_list_at: bool,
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
    uses_text_copy: bool,
    uses_text_return: bool,
    uses_text_map: bool,
    uses_text_map_remove: bool,
    uses_text_map_clear: bool,
    uses_num_map: bool,
    uses_num_map_remove: bool,
    uses_fmt_text_map: bool,
    uses_fmt_num_map: bool,
    uses_extract: bool,
    uses_now: bool,
    uses_timestamp: bool,
    uses_sleep: bool,
    uses_os: bool,
    uses_arch: bool,
    uses_split: bool,
    uses_join: bool,
    uses_replace: bool,
    uses_files_in: bool,
}

impl UsageFlags {
    fn needs_posix(&self) -> bool {
        self.uses_run
            || self.uses_capture_text
            || self.uses_capture_lines
            || self.uses_exec
            || self.uses_exists
            || self.uses_sleep
            || self.uses_timestamp
            || self.uses_files_in
    }

    fn needs_list_alloc(&self) -> bool {
        self.uses_text_list || self.uses_num_list || self.uses_flag_list
    }

    fn needs_stream_lines(&self) -> bool {
        self.uses_read_lines || self.uses_capture_lines
    }

    fn needs_arena(&self) -> bool {
        self.needs_list_alloc()
            || self.needs_stream_lines()
            || self.uses_exec_list
            || self.uses_text_map
            || self.uses_num_map
            || self.uses_text_return
            || self.uses_read_text
            || self.uses_capture_text
            || self.uses_split
            || self.uses_join
            || self.uses_replace
            || self.uses_files_in
    }

    fn needs_strdup(&self) -> bool {
        self.uses_text_list
            || self.uses_text_map
            || self.uses_num_map
            || self.uses_text_return
            || self.needs_stream_lines()
            || self.uses_split
            || self.uses_files_in
    }

    fn needs_strndup(&self) -> bool {
        self.uses_split
    }
}

fn mark_list_type(ty: Type, u: &mut UsageFlags) {
    match ty {
        Type::List(Some(ElemType::Number)) => u.uses_num_list = true,
        Type::List(Some(ElemType::Flag)) => u.uses_flag_list = true,
        Type::List(_) => u.uses_text_list = true,
        Type::MapText => u.uses_text_map = true,
        Type::MapNumber => u.uses_num_map = true,
        _ => {}
    }
}

fn mark_fmt_for_type(ty: Type, u: &mut UsageFlags) {
    match ty {
        Type::Number => u.uses_fmt_num = true,
        Type::List(Some(ElemType::Number)) => {
            u.uses_fmt_num = true;
            u.uses_fmt_num_list = true;
        }
        Type::List(Some(ElemType::Flag)) => u.uses_fmt_flag_list = true,
        Type::List(_) => u.uses_fmt_text_list = true,
        Type::MapText => u.uses_fmt_text_map = true,
        Type::MapNumber => {
            u.uses_fmt_num = true;
            u.uses_fmt_num_map = true;
        }
        _ => {}
    }
}

fn collect_temp_uses_val(
    val: &IrValue,
    counts: &mut HashMap<u32, usize>,
    exec_only: &mut HashMap<u32, usize>,
    in_exec: bool,
) {
    if let IrValue::Temp(id) = val {
        *counts.entry(*id).or_insert(0) += 1;
        if in_exec {
            *exec_only.entry(*id).or_insert(0) += 1;
        }
    }
}

fn collect_temp_uses_op(
    op: &IrOp,
    counts: &mut HashMap<u32, usize>,
    exec_only: &mut HashMap<u32, usize>,
) {
    match op {
        IrOp::Value(v)
        | IrOp::Unary { val: v, .. }
        | IrOp::IsEmpty { val: v, .. }
        | IrOp::IsNotEmpty { val: v, .. }
        | IrOp::CountOf { val: v, .. }
        | IrOp::Exists(v)
        | IrOp::NotExists(v)
        | IrOp::FilesIn(v) => collect_temp_uses_val(v, counts, exec_only, false),
        IrOp::Binary { lhs, rhs, .. }
        | IrOp::Split { text: lhs, sep: rhs }
        | IrOp::Join { list: lhs, sep: rhs } => {
            collect_temp_uses_val(lhs, counts, exec_only, false);
            collect_temp_uses_val(rhs, counts, exec_only, false);
        }
        IrOp::Replace { old, new, text } => {
            collect_temp_uses_val(old, counts, exec_only, false);
            collect_temp_uses_val(new, counts, exec_only, false);
            collect_temp_uses_val(text, counts, exec_only, false);
        }
        IrOp::ListAt {
            list,
            index,
            default,
            ..
        } => {
            collect_temp_uses_val(list, counts, exec_only, false);
            collect_temp_uses_val(index, counts, exec_only, false);
            if let Some(d) = default {
                collect_temp_uses_val(d, counts, exec_only, false);
            }
        }
        IrOp::Interpolate { parts } => {
            for p in parts {
                if let IrInterpPart::Val { val, .. } = p {
                    collect_temp_uses_val(val, counts, exec_only, false);
                }
            }
        }
        IrOp::MakeList { items, .. } | IrOp::Call { args: items, .. } => {
            for it in items {
                collect_temp_uses_val(it, counts, exec_only, false);
            }
        }
        IrOp::MakeMap(_) | IrOp::Now | IrOp::Timestamp | IrOp::Os | IrOp::Arch => {}
    }
}

fn collect_temp_uses_guard(
    guard: &IrGuard,
    counts: &mut HashMap<u32, usize>,
    exec_only: &mut HashMap<u32, usize>,
) {
    match guard {
        IrGuard::Stop { message } => collect_temp_uses_val(message, counts, exec_only, false),
        IrGuard::Skip => {}
        IrGuard::Block(body) => collect_temp_uses_block(body, counts, exec_only),
    }
}

fn collect_temp_uses_block(
    instrs: &[IrInstr],
    counts: &mut HashMap<u32, usize>,
    exec_only: &mut HashMap<u32, usize>,
) {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { op, .. } => collect_temp_uses_op(op, counts, exec_only),
            IrInstr::DeclVar { val, .. }
            | IrInstr::Show { val, .. }
            | IrInstr::Exit { code: val }
            | IrInstr::Sleep { duration: val, .. }
            | IrInstr::ListAdd { val, .. }
            | IrInstr::ListRemove { val, .. } => {
                collect_temp_uses_val(val, counts, exec_only, false);
            }
            IrInstr::AssignVar { val, .. } => {
                if let Some(v) = val {
                    collect_temp_uses_val(v, counts, exec_only, false);
                }
            }
            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                collect_temp_uses_val(cond, counts, exec_only, false);
                collect_temp_uses_block(then_body, counts, exec_only);
                collect_temp_uses_block(else_body, counts, exec_only);
            }
            IrInstr::Each { list, body, .. } => {
                collect_temp_uses_val(list, counts, exec_only, false);
                collect_temp_uses_block(body, counts, exec_only);
            }
            IrInstr::Repeat { kind, body } => {
                if let IrRepeatKind::Times(c) = kind {
                    collect_temp_uses_val(c, counts, exec_only, false);
                }
                collect_temp_uses_block(body, counts, exec_only);
            }
            IrInstr::MapSet { key, val, .. } => {
                collect_temp_uses_val(key, counts, exec_only, false);
                collect_temp_uses_val(val, counts, exec_only, false);
            }
            IrInstr::MapRemove { key, .. } => {
                collect_temp_uses_val(key, counts, exec_only, false);
            }
            IrInstr::MapGet {
                key,
                default_val,
                guard,
                ..
            } => {
                collect_temp_uses_val(key, counts, exec_only, false);
                if let Some(dv) = default_val {
                    collect_temp_uses_val(dv, counts, exec_only, false);
                }
                if let Some(g) = guard {
                    collect_temp_uses_guard(g, counts, exec_only);
                }
            }
            IrInstr::EachMap { body, .. } => {
                collect_temp_uses_block(body, counts, exec_only);
            }
            IrInstr::Extract { source, guard, .. } => {
                collect_temp_uses_val(source, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::Stop { message } => collect_temp_uses_val(message, counts, exec_only, false),
            IrInstr::Ask { prompt, guard, .. } => {
                collect_temp_uses_val(prompt, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::ToNumber { source, guard, .. } => {
                collect_temp_uses_val(source, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::Read { path, guard, .. }
            | IrInstr::Capture {
                command: path,
                guard,
                ..
            } => {
                collect_temp_uses_val(path, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::Write {
                content,
                path,
                guard,
                ..
            } => {
                collect_temp_uses_val(content, counts, exec_only, false);
                collect_temp_uses_val(path, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::RunShell { command, guard, .. } => {
                collect_temp_uses_val(command, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::RunExec { args, guard } => {
                collect_temp_uses_val(args, counts, exec_only, true);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::Env { name, guard, .. } => {
                collect_temp_uses_val(name, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::Arg { index, guard, .. } => {
                collect_temp_uses_val(index, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::CallTask { args, .. } => {
                for a in args {
                    collect_temp_uses_val(a, counts, exec_only, false);
                }
            }
            IrInstr::Return { val: Some(v), .. } => {
                collect_temp_uses_val(v, counts, exec_only, false);
            }
            IrInstr::Break | IrInstr::Continue | IrInstr::Return { val: None, .. } => {}
        }
    }
}

fn find_inline_exec_lists(ir: &IrProgram) -> HashSet<u32> {
    let mut total_uses = HashMap::new();
    let mut exec_uses = HashMap::new();
    for task in &ir.tasks {
        collect_temp_uses_block(&task.body, &mut total_uses, &mut exec_uses);
    }
    collect_temp_uses_block(&ir.main, &mut total_uses, &mut exec_uses);

    let mut make_list_temps = HashSet::new();
    fn scan_make_lists(instrs: &[IrInstr], out: &mut HashSet<u32>) {
        for instr in instrs {
            match instr {
                IrInstr::AssignTemp {
                    dst,
                    op: IrOp::MakeList { .. },
                    ..
                } => {
                    out.insert(*dst);
                }
                IrInstr::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    scan_make_lists(then_body, out);
                    scan_make_lists(else_body, out);
                }
                IrInstr::Each { body, .. } | IrInstr::Repeat { body, .. } => {
                    scan_make_lists(body, out);
                }
                IrInstr::Ask {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::ToNumber {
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
                } => scan_make_lists(b, out),
                IrInstr::MapGet {
                    guard: Some(IrGuard::Block(b)),
                    ..
                }
                | IrInstr::EachMap { body: b, .. }
                | IrInstr::Extract {
                    guard: IrGuard::Block(b),
                    ..
                } => scan_make_lists(b, out),
                _ => {}
            }
        }
    }
    for task in &ir.tasks {
        scan_make_lists(&task.body, &mut make_list_temps);
    }
    scan_make_lists(&ir.main, &mut make_list_temps);

    make_list_temps
        .into_iter()
        .filter(|id| total_uses.get(id) == Some(&1) && exec_uses.get(id) == Some(&1))
        .collect()
}

fn find_inline_show_interps(ir: &IrProgram) -> HashSet<u32> {
    let mut total_uses = HashMap::new();
    let mut dummy = HashMap::new();
    let mut show_uses = HashMap::new();
    let mut interp_temps = HashSet::new();

    fn scan(
        instrs: &[IrInstr],
        show_uses: &mut HashMap<u32, usize>,
        interp_temps: &mut HashSet<u32>,
    ) {
        for instr in instrs {
            match instr {
                IrInstr::AssignTemp {
                    dst,
                    op: IrOp::Interpolate { .. },
                    ..
                } => {
                    interp_temps.insert(*dst);
                }
                IrInstr::Show {
                    val: IrValue::Temp(id),
                    ..
                } => {
                    *show_uses.entry(*id).or_insert(0) += 1;
                }
                IrInstr::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    scan(then_body, show_uses, interp_temps);
                    scan(else_body, show_uses, interp_temps);
                }
                IrInstr::Each { body, .. } | IrInstr::Repeat { body, .. } => {
                    scan(body, show_uses, interp_temps);
                }
                IrInstr::Ask {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::ToNumber {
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
                    scan(b, show_uses, interp_temps);
                }
                IrInstr::MapGet {
                    guard: Some(IrGuard::Block(b)),
                    ..
                }
                | IrInstr::EachMap { body: b, .. }
                | IrInstr::Extract {
                    guard: IrGuard::Block(b),
                    ..
                } => {
                    scan(b, show_uses, interp_temps);
                }
                _ => {}
            }
        }
    }

    for task in &ir.tasks {
        collect_temp_uses_block(&task.body, &mut total_uses, &mut dummy);
        scan(&task.body, &mut show_uses, &mut interp_temps);
    }
    collect_temp_uses_block(&ir.main, &mut total_uses, &mut dummy);
    scan(&ir.main, &mut show_uses, &mut interp_temps);

    interp_temps
        .into_iter()
        .filter(|id| total_uses.get(id) == Some(&1) && show_uses.get(id) == Some(&1))
        .collect()
}

fn check_ir_val_args(v: &IrValue, u: &mut UsageFlags) {
    if matches!(v, IrValue::Args) {
        u.uses_cli_args = true;
        u.uses_text_list = true;
    }
}

fn check_ir_guard(g: &IrGuard, inline_exec_lists: &HashSet<u32>, u: &mut UsageFlags) {
    match g {
        IrGuard::Stop { message } => check_ir_val_args(message, u),
        IrGuard::Skip => {}
        IrGuard::Block(body) => analyze_block_usage(body, inline_exec_lists, u),
    }
    if matches!(g, IrGuard::Stop { .. }) {
        u.uses_stop = true;
    }
}

fn analyze_block_usage(instrs: &[IrInstr], inline_exec_lists: &HashSet<u32>, u: &mut UsageFlags) {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                if !matches!(op, IrOp::MakeList { .. } if inline_exec_lists.contains(dst)) {
                    mark_list_type(*ty, u);
                }
                match op {
                    IrOp::Value(v) => check_ir_val_args(v, u),
                    IrOp::Unary {
                        op: UnaryOp::Trim,
                        val,
                    } => {
                        u.uses_trim = true;
                        check_ir_val_args(val, u);
                    }
                    IrOp::Unary { val, .. }
                    | IrOp::IsEmpty { val, .. }
                    | IrOp::IsNotEmpty { val, .. }
                    | IrOp::CountOf { val, .. } => check_ir_val_args(val, u),
                    IrOp::Exists(val) | IrOp::NotExists(val) => {
                        u.uses_exists = true;
                        check_ir_val_args(val, u);
                    }
                    IrOp::Binary { op, lhs, rhs } => {
                        check_ir_val_args(lhs, u);
                        check_ir_val_args(rhs, u);
                        match op {
                            BinOp::Contains => u.uses_contains = true,
                            BinOp::StartsWith => u.uses_starts_with = true,
                            BinOp::EndsWith => u.uses_ends_with = true,
                            _ => {}
                        }
                    }
                    IrOp::Interpolate { parts } => {
                        for part in parts {
                            if let IrInterpPart::Val { val, ty } = part {
                                check_ir_val_args(val, u);
                                mark_fmt_for_type(*ty, u);
                            }
                        }
                    }
                    IrOp::MakeList { elem, items } => {
                        if !inline_exec_lists.contains(dst) {
                            mark_list_type(Type::List(*elem), u);
                        }
                        for it in items {
                            check_ir_val_args(it, u);
                        }
                    }
                    IrOp::MakeMap(mvt) => match mvt {
                        MapValType::Text => u.uses_text_map = true,
                        MapValType::Number => u.uses_num_map = true,
                    },
                    IrOp::Call { args, .. } => {
                        for a in args {
                            check_ir_val_args(a, u);
                        }
                    }
                    IrOp::Now => u.uses_now = true,
                    IrOp::Timestamp => u.uses_timestamp = true,
                    IrOp::Os => u.uses_os = true,
                    IrOp::Arch => u.uses_arch = true,
                    IrOp::Split { text, sep } => {
                        u.uses_split = true;
                        u.uses_text_list = true;
                        check_ir_val_args(text, u);
                        check_ir_val_args(sep, u);
                    }
                    IrOp::Join { list, sep } => {
                        u.uses_join = true;
                        u.uses_text_list = true;
                        check_ir_val_args(list, u);
                        check_ir_val_args(sep, u);
                    }
                    IrOp::Replace { old, new, text } => {
                        u.uses_replace = true;
                        check_ir_val_args(old, u);
                        check_ir_val_args(new, u);
                        check_ir_val_args(text, u);
                    }
                    IrOp::FilesIn(dir) => {
                        u.uses_files_in = true;
                        u.uses_text_list = true;
                        check_ir_val_args(dir, u);
                    }
                    IrOp::ListAt {
                        list,
                        elem_ty,
                        index,
                        default,
                    } => {
                        match elem_ty {
                            ElemType::Text => {
                                u.uses_text_list = true;
                                u.uses_text_list_at = true;
                            }
                            ElemType::Number => {
                                u.uses_num_list = true;
                                u.uses_num_list_at = true;
                            }
                            ElemType::Flag => {
                                u.uses_flag_list = true;
                                u.uses_flag_list_at = true;
                            }
                        }
                        check_ir_val_args(list, u);
                        check_ir_val_args(index, u);
                        if let Some(d) = default {
                            check_ir_val_args(d, u);
                        }
                    }
                }
            }
            IrInstr::DeclVar { ty, val, .. } => {
                if *ty == Type::Text {
                    u.uses_text_copy = true;
                }
                mark_list_type(*ty, u);
                check_ir_val_args(val, u);
            }
            IrInstr::AssignVar { ty, op, val, .. } => {
                if *ty == Type::Text && *op == AssignOp::Set {
                    u.uses_text_copy = true;
                }
                if let Some(v) = val {
                    check_ir_val_args(v, u);
                }
            }
            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                check_ir_val_args(cond, u);
                analyze_block_usage(then_body, inline_exec_lists, u);
                analyze_block_usage(else_body, inline_exec_lists, u);
            }
            IrInstr::Each { list, body, .. } => {
                check_ir_val_args(list, u);
                analyze_block_usage(body, inline_exec_lists, u);
            }
            IrInstr::Repeat { kind, body } => {
                if let IrRepeatKind::Times(c) = kind {
                    check_ir_val_args(c, u);
                }
                analyze_block_usage(body, inline_exec_lists, u);
            }
            IrInstr::Stop { message } => {
                u.uses_stop = true;
                check_ir_val_args(message, u);
            }
            IrInstr::Exit { code } => {
                check_ir_val_args(code, u);
            }
            IrInstr::Sleep { duration, .. } => {
                u.uses_sleep = true;
                check_ir_val_args(duration, u);
            }
            IrInstr::Show { val, ty } => {
                check_ir_val_args(val, u);
                mark_fmt_for_type(*ty, u);
            }
            IrInstr::Ask { prompt, guard, .. } => {
                u.uses_ask = true;
                check_ir_val_args(prompt, u);
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::ToNumber { source, guard, .. } => {
                u.uses_to_number = true;
                check_ir_val_args(source, u);
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::Read {
                mode, path, guard, ..
            } => {
                check_ir_val_args(path, u);
                match mode {
                    ReadMode::Text => u.uses_read_text = true,
                    ReadMode::Lines => {
                        u.uses_read_lines = true;
                        u.uses_text_list = true;
                        u.uses_text_list_clear = true;
                    }
                }
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::Write {
                content,
                path,
                guard,
                ..
            } => {
                u.uses_write = true;
                check_ir_val_args(content, u);
                check_ir_val_args(path, u);
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::Capture {
                mode,
                command,
                guard,
                ..
            } => {
                check_ir_val_args(command, u);
                match mode {
                    ReadMode::Text => {
                        u.uses_capture_text = true;
                    }
                    ReadMode::Lines => {
                        u.uses_capture_lines = true;
                        u.uses_text_list = true;
                        u.uses_text_list_clear = true;
                    }
                }
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::RunShell { command, guard, .. } => {
                u.uses_run = true;
                check_ir_val_args(command, u);
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::RunExec { args, guard } => {
                u.uses_exec = true;
                let is_inline = matches!(args, IrValue::Temp(id) if inline_exec_lists.contains(id));
                if !is_inline {
                    u.uses_exec_list = true;
                    u.uses_text_list = true;
                    check_ir_val_args(args, u);
                }
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::Env { name, guard, .. } => {
                u.uses_env = true;
                check_ir_val_args(name, u);
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::Arg { index, guard, .. } => {
                u.uses_cli_args = true;
                u.uses_text_list = true;
                check_ir_val_args(index, u);
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::ListAdd { elem_ty, val, .. } => {
                mark_list_type(Type::List(Some(*elem_ty)), u);
                check_ir_val_args(val, u);
            }
            IrInstr::ListRemove { elem_ty, val, .. } => {
                check_ir_val_args(val, u);
                match elem_ty {
                    ElemType::Text => {
                        u.uses_text_list = true;
                        u.uses_text_list_remove = true;
                    }
                    ElemType::Number => {
                        u.uses_num_list = true;
                        u.uses_num_list_remove = true;
                    }
                    ElemType::Flag => {
                        u.uses_flag_list = true;
                        u.uses_flag_list_remove = true;
                    }
                }
            }
            IrInstr::MapSet {
                val_ty, key, val, ..
            } => {
                match val_ty {
                    MapValType::Text => u.uses_text_map = true,
                    MapValType::Number => u.uses_num_map = true,
                }
                check_ir_val_args(key, u);
                check_ir_val_args(val, u);
            }
            IrInstr::MapRemove { val_ty, key, .. } => {
                match val_ty {
                    MapValType::Text => {
                        u.uses_text_map = true;
                        u.uses_text_map_remove = true;
                    }
                    MapValType::Number => {
                        u.uses_num_map = true;
                        u.uses_num_map_remove = true;
                    }
                }
                check_ir_val_args(key, u);
            }
            IrInstr::MapGet {
                val_ty,
                key,
                default_val,
                guard,
                ..
            } => {
                match val_ty {
                    MapValType::Text => {
                        u.uses_text_map = true;
                        u.uses_text_copy = true;
                    }
                    MapValType::Number => u.uses_num_map = true,
                }
                check_ir_val_args(key, u);
                if let Some(dv) = default_val {
                    check_ir_val_args(dv, u);
                }
                if let Some(g) = guard {
                    check_ir_guard(g, inline_exec_lists, u);
                }
            }
            IrInstr::EachMap { val_ty, body, .. } => {
                match val_ty {
                    MapValType::Text => u.uses_text_map = true,
                    MapValType::Number => u.uses_num_map = true,
                }
                analyze_block_usage(body, inline_exec_lists, u);
            }
            IrInstr::Extract { source, guard, .. } => {
                u.uses_extract = true;
                u.uses_text_map = true;
                u.uses_text_map_clear = true;
                check_ir_val_args(source, u);
                check_ir_guard(guard, inline_exec_lists, u);
            }
            IrInstr::CallTask { args, .. } => {
                for a in args {
                    check_ir_val_args(a, u);
                }
            }
            IrInstr::Return { val: Some(v), .. } => {
                check_ir_val_args(v, u);
            }
            IrInstr::Break | IrInstr::Continue | IrInstr::Return { val: None, .. } => {}
        }
    }
}

fn analyze_usage(ir: &IrProgram, inline_exec_lists: &HashSet<u32>) -> UsageFlags {
    let mut u = UsageFlags::default();
    for task in &ir.tasks {
        if task.return_ty == Some(Type::Text) {
            u.uses_text_return = true;
        }
        if let Some(rt) = task.return_ty {
            mark_list_type(rt, &mut u);
        }
        for (_, pt) in &task.params {
            mark_list_type(*pt, &mut u);
        }
        analyze_block_usage(&task.body, inline_exec_lists, &mut u);
    }
    analyze_block_usage(&ir.main, inline_exec_lists, &mut u);
    if u.needs_arena() {
        u.uses_stop = true;
    }
    u
}

fn block_allocates_in_arena(instrs: &[IrInstr], inline_exec_lists: &HashSet<u32>) -> bool {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                if matches!(op, IrOp::MakeList { .. }) && !inline_exec_lists.contains(dst) {
                    return true;
                }
                if matches!(
                    op,
                    IrOp::MakeMap(_)
                        | IrOp::Split { .. }
                        | IrOp::Join { .. }
                        | IrOp::Replace { .. }
                        | IrOp::FilesIn(_)
                ) {
                    return true;
                }
                if matches!(op, IrOp::Call { .. }) && *ty == Type::Text {
                    return true;
                }
            }
            IrInstr::Read { .. }
            | IrInstr::Capture { .. }
            | IrInstr::Extract { .. }
            | IrInstr::ListAdd { .. }
            | IrInstr::MapSet { .. } => return true,
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                if block_allocates_in_arena(then_body, inline_exec_lists)
                    || block_allocates_in_arena(else_body, inline_exec_lists)
                {
                    return true;
                }
            }
            IrInstr::Each { body, .. } | IrInstr::Repeat { body, .. } => {
                if block_allocates_in_arena(body, inline_exec_lists) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn block_mutates_outer_state(instrs: &[IrInstr]) -> bool {
    for instr in instrs {
        match instr {
            IrInstr::ListAdd { .. }
            | IrInstr::ListRemove { .. }
            | IrInstr::MapSet { .. }
            | IrInstr::MapRemove { .. }
            | IrInstr::AssignVar {
                ty: Type::List(_) | Type::MapText | Type::MapNumber,
                ..
            } => return true,
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                if block_mutates_outer_state(then_body) || block_mutates_outer_state(else_body) {
                    return true;
                }
            }
            IrInstr::Each { body, .. } | IrInstr::Repeat { body, .. } => {
                if block_mutates_outer_state(body) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

struct CEmitter {
    usage: UsageFlags,
    inline_exec_lists: HashSet<u32>,
    inline_show_interp: HashSet<u32>,
    deferred_make_lists: HashMap<u32, Vec<IrValue>>,
    deferred_interp: HashMap<u32, Vec<IrInterpPart>>,
    out: String,
    declared_vars: Vec<HashMap<String, (String, Type)>>,
    dyn_text_vars: HashSet<String>,
    global_vars: HashSet<String>,
    temp_types: HashMap<u32, Type>,
    tmp_counter: usize,
}

fn collect_vars_in_val(val: &IrValue, out: &mut HashSet<String>) {
    if let IrValue::Var(v) = val {
        out.insert(v.clone());
    }
}

fn collect_vars_in_block(instrs: &[IrInstr], out: &mut HashSet<String>) {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { op, .. } => match op {
                IrOp::Value(v)
                | IrOp::Unary { val: v, .. }
                | IrOp::IsEmpty { val: v, .. }
                | IrOp::IsNotEmpty { val: v, .. }
                | IrOp::CountOf { val: v, .. }
                | IrOp::Exists(v)
                | IrOp::NotExists(v)
                | IrOp::FilesIn(v) => collect_vars_in_val(v, out),
                IrOp::Binary { lhs, rhs, .. }
                | IrOp::Split { text: lhs, sep: rhs }
                | IrOp::Join { list: lhs, sep: rhs } => {
                    collect_vars_in_val(lhs, out);
                    collect_vars_in_val(rhs, out);
                }
                IrOp::Replace { old, new, text } => {
                    collect_vars_in_val(old, out);
                    collect_vars_in_val(new, out);
                    collect_vars_in_val(text, out);
                }
                IrOp::ListAt {
                    list,
                    index,
                    default,
                    ..
                } => {
                    collect_vars_in_val(list, out);
                    collect_vars_in_val(index, out);
                    if let Some(d) = default {
                        collect_vars_in_val(d, out);
                    }
                }
                IrOp::Interpolate { parts } => {
                    for p in parts {
                        if let IrInterpPart::Val { val, .. } = p {
                            collect_vars_in_val(val, out);
                        }
                    }
                }
                IrOp::MakeList { items, .. } | IrOp::Call { args: items, .. } => {
                    for it in items {
                        collect_vars_in_val(it, out);
                    }
                }
                IrOp::MakeMap(_) | IrOp::Now | IrOp::Timestamp | IrOp::Os | IrOp::Arch => {}
            },
            IrInstr::DeclVar { val, .. } => collect_vars_in_val(val, out),
            IrInstr::AssignVar { val: Some(v), .. } | IrInstr::Return { val: Some(v), .. } => {
                collect_vars_in_val(v, out);
            }
            IrInstr::Show { val, .. }
            | IrInstr::Stop { message: val }
            | IrInstr::Exit { code: val }
            | IrInstr::Sleep { duration: val, .. } => {
                collect_vars_in_val(val, out);
            }
            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                collect_vars_in_val(cond, out);
                collect_vars_in_block(then_body, out);
                collect_vars_in_block(else_body, out);
            }
            IrInstr::Each { list, body, .. } => {
                collect_vars_in_val(list, out);
                collect_vars_in_block(body, out);
            }
            IrInstr::Repeat { kind, body } => {
                if let IrRepeatKind::Times(c) = kind {
                    collect_vars_in_val(c, out);
                }
                collect_vars_in_block(body, out);
            }
            IrInstr::EachMap { map, body, .. } => {
                out.insert(map.clone());
                collect_vars_in_block(body, out);
            }
            IrInstr::ListAdd { list, val, .. } | IrInstr::ListRemove { list, val, .. } => {
                out.insert(list.clone());
                collect_vars_in_val(val, out);
            }
            IrInstr::MapSet { map, key, val, .. } => {
                out.insert(map.clone());
                collect_vars_in_val(key, out);
                collect_vars_in_val(val, out);
            }
            IrInstr::MapRemove { map, key, .. } => {
                out.insert(map.clone());
                collect_vars_in_val(key, out);
            }
            IrInstr::MapGet {
                map,
                key,
                default_val,
                guard,
                ..
            } => {
                out.insert(map.clone());
                collect_vars_in_val(key, out);
                if let Some(d) = default_val {
                    collect_vars_in_val(d, out);
                }
                if let Some(IrGuard::Block(b)) = guard {
                    collect_vars_in_block(b, out);
                }
            }
            IrInstr::CallTask { args, .. } => {
                for a in args {
                    collect_vars_in_val(a, out);
                }
            }
            _ => {}
        }
    }
}

fn find_shared_globals(ir: &IrProgram) -> Vec<(String, Type)> {
    if ir.tasks.is_empty() {
        return Vec::new();
    }
    let mut task_refs = HashSet::new();
    for t in &ir.tasks {
        let mut refs = HashSet::new();
        collect_vars_in_block(&t.body, &mut refs);
        for (p, _) in &t.params {
            refs.remove(p);
        }
        for instr in &t.body {
            if let IrInstr::DeclVar { name, .. } = instr {
                refs.remove(name);
            }
        }
        task_refs.extend(refs);
    }
    let mut globals = Vec::new();
    let mut seen = HashSet::new();
    for instr in &ir.main {
        if let IrInstr::DeclVar {
            name,
            ty,
            mutable: false,
            ..
        } = instr
        {
            if task_refs.contains(name) && seen.insert(name.clone()) {
                globals.push((name.clone(), *ty));
            }
        }
    }
    globals
}

/// Compiles a validated Chant AST via optimized IR into minimal dependency-free C99 source.
pub fn emit_c(checked: &CheckedProgram<'_>) -> String {
    let ir = chant_core::compile_to_ir(checked);
    emit_c_from_ir(&ir)
}

/// Emits minimal dependency-free C99 source directly from a Chant IR program.
pub fn emit_c_from_ir(ir: &IrProgram) -> String {
    let inline_exec_lists = find_inline_exec_lists(ir);
    let inline_show_interp = find_inline_show_interps(ir);
    let usage = analyze_usage(ir, &inline_exec_lists);
    let shared_globals = find_shared_globals(ir);
    let mut emitter = CEmitter {
        usage,
        inline_exec_lists,
        inline_show_interp,
        deferred_make_lists: HashMap::new(),
        deferred_interp: HashMap::new(),
        out: String::with_capacity(2048),
        declared_vars: vec![HashMap::new()],
        dyn_text_vars: HashSet::new(),
        global_vars: HashSet::new(),
        temp_types: HashMap::new(),
        tmp_counter: 0,
    };

    emitter.emit_prelude();

    for (g_name, g_ty) in &shared_globals {
        let c_name = format!("v_{g_name}");
        emitter.declared_vars[0].insert(g_name.clone(), (c_name.clone(), *g_ty));
        emitter.global_vars.insert(g_name.clone());
        match g_ty {
            Type::Text => {
                let _ = writeln!(emitter.out, "CHANT_UNUSED static char {c_name}[1024] = \"\";");
            }
            Type::Number => {
                let _ = writeln!(emitter.out, "CHANT_UNUSED static double {c_name} = 0.0;");
            }
            Type::Flag => {
                let _ = writeln!(emitter.out, "CHANT_UNUSED static bool {c_name} = false;");
            }
            Type::List(elem_opt) => {
                let c_ty = c_list_type(elem_opt.unwrap_or(ElemType::Text));
                let _ = writeln!(emitter.out, "CHANT_UNUSED static {c_ty} {c_name} = NULL;");
            }
            Type::MapText => {
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static ChantTextMap {c_name} = NULL;"
                );
            }
            Type::MapNumber => {
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static ChantNumMap {c_name} = NULL;"
                );
            }
        }
    }
    if !shared_globals.is_empty() {
        emitter.out.push('\n');
    }

    for task in &ir.tasks {
        let sig = c_task_signature(task);
        let _ = writeln!(emitter.out, "static {sig};");
    }
    if !ir.tasks.is_empty() {
        emitter.out.push('\n');
    }
    for task in &ir.tasks {
        emitter.emit_task(task);
    }
    emitter.dyn_text_vars.clear();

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

    emitter.emit_block(&ir.main, 1);
    emitter.out.push_str("    return 0;\n}\n");
    emitter.out
}

impl CEmitter {
    fn emit_task(&mut self, task: &IrTask) {
        self.dyn_text_vars.clear();
        let sig = c_task_signature(task);
        let _ = writeln!(self.out, "static {sig} {{");
        self.push_scope();
        for (p_name, p_ty) in &task.params {
            let c_name = self.declare_c_var(p_name, *p_ty);
            if *p_ty == Type::Text {
                self.dyn_text_vars.insert(c_name.clone());
            }
            self.indent(1);
            let _ = writeln!(self.out, "(void){c_name};");
        }
        self.emit_block(&task.body, 1);
        self.pop_scope();
        self.out.push_str("}\n\n");
    }

    fn push_scope(&mut self) {
        self.declared_vars.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.declared_vars.pop();
    }

    fn lookup_var(&self, name: &str) -> Option<(String, Type)> {
        for scope in self.declared_vars.iter().rev() {
            if let Some(entry) = scope.get(name) {
                return Some(entry.clone());
            }
        }
        None
    }

    fn lookup_c_var(&self, name: &str) -> String {
        self.lookup_var(name)
            .map(|(c, _)| c)
            .unwrap_or_else(|| format!("v_{name}"))
    }

    fn lookup_var_type(&self, name: &str) -> Type {
        self.lookup_var(name).map(|(_, ty)| ty).unwrap_or(Type::Text)
    }

    fn declare_c_var(&mut self, name: &str, ty: Type) -> String {
        let already_in_top = self
            .declared_vars
            .last()
            .is_some_and(|s| s.contains_key(name));
        let c_ident = if already_in_top {
            let n = self.tmp_counter;
            self.tmp_counter += 1;
            format!("v_{name}_{n}")
        } else {
            format!("v_{name}")
        };
        if let Some(scope) = self.declared_vars.last_mut() {
            scope.insert(name.to_string(), (c_ident.clone(), ty));
        }
        c_ident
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

    fn val_type(&self, val: &IrValue) -> Type {
        match val {
            IrValue::ConstNum(_) => Type::Number,
            IrValue::ConstText(_) => Type::Text,
            IrValue::ConstFlag(_) => Type::Flag,
            IrValue::Args => Type::List(Some(ElemType::Text)),
            IrValue::Temp(id) => self.temp_types.get(id).copied().unwrap_or(Type::Text),
            IrValue::Var(name) => self.lookup_var_type(name),
        }
    }

    fn val_to_c(&self, val: &IrValue) -> String {
        match val {
            IrValue::ConstNum(n) => format_c_num(*n),
            IrValue::ConstText(s) => format!("\"{}\"", escape_c_str(s)),
            IrValue::ConstFlag(b) => (if *b { "true" } else { "false" }).to_string(),
            IrValue::Temp(id) => format!("_t{id}"),
            IrValue::Var(name) => self.lookup_c_var(name),
            IrValue::Args => "chant_cli_args".to_string(),
        }
    }

    fn emit_prelude(&mut self) {
        if self.usage.needs_posix() {
            self.out.push_str("#define _POSIX_C_SOURCE 200809L\n");
        }
        if self.usage.uses_to_number || self.usage.uses_exec || self.usage.uses_sleep {
            self.out.push_str("#include <errno.h>\n");
        }
        if self.usage.uses_text_map || self.usage.uses_num_map {
            self.out.push_str("#include <stdint.h>\n");
        }
        if self.usage.uses_now || self.usage.uses_timestamp || self.usage.uses_sleep {
            self.out.push_str("#include <time.h>\n");
        }
        self.out
            .push_str("#include <stdbool.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n");
        if self.usage.uses_exec {
            self.out.push_str("#include <sys/wait.h>\n");
        }
        if self.usage.uses_exec || self.usage.uses_exists {
            self.out.push_str("#include <unistd.h>\n");
        }
        if self.usage.uses_files_in {
            self.out.push_str(
                "#ifdef _WIN32\n#include <windows.h>\n#else\n#include <dirent.h>\n#endif\n",
            );
        } else if self.usage.uses_sleep {
            self.out.push_str("#ifdef _WIN32\n#include <windows.h>\n#endif\n");
        }
        self.out.push_str(
            "\n#if defined(__GNUC__) || defined(__clang__)\n#define CHANT_UNUSED __attribute__((unused))\n#else\n#define CHANT_UNUSED\n#endif\n\n",
        );

        if self.usage.uses_os {
            self.out.push_str(
                r#"#if defined(_WIN32)
#define CHANT_OS "windows"
#elif defined(__APPLE__)
#define CHANT_OS "macos"
#elif defined(__linux__)
#define CHANT_OS "linux"
#else
#define CHANT_OS "unknown"
#endif

"#,
            );
        }

        if self.usage.uses_arch {
            self.out.push_str(
                r#"#if defined(__x86_64__) || defined(_M_X64)
#define CHANT_ARCH "x64"
#elif defined(__aarch64__) || defined(_M_ARM64)
#define CHANT_ARCH "arm64"
#elif defined(__arm__) || defined(_M_ARM)
#define CHANT_ARCH "armv7"
#else
#define CHANT_ARCH "unknown"
#endif

"#,
            );
        }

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
        if self.usage.uses_text_map || self.usage.uses_num_map {
            self.out.push_str(
                "static char CHANT_TOMB_SENTINEL = 0;\n#define CHANT_TOMBSTONE (&CHANT_TOMB_SENTINEL)\n#define CHANT_KEY_VALID(k) ((k) != NULL && (k) != CHANT_TOMBSTONE)\n\n",
            );
        }
        if self.usage.uses_text_map {
            self.out.push_str(
                "typedef struct {\n    char **keys;\n    char **vals;\n    size_t len;\n    size_t used;\n    size_t cap;\n} ChantTextMapData;\ntypedef ChantTextMapData *ChantTextMap;\n\n",
            );
        }
        if self.usage.uses_num_map {
            self.out.push_str(
                "typedef struct {\n    char **keys;\n    double *vals;\n    size_t len;\n    size_t used;\n    size_t cap;\n} ChantNumMapData;\ntypedef ChantNumMapData *ChantNumMap;\n\n",
            );
        }

        if self.usage.uses_stop {
            self.out.push_str(
                "static void chant_stop(const char *msg) {\n    fprintf(stderr, \"Error: %s\\n\", msg);\n    exit(1);\n}\n\n",
            );
        }

        if self.usage.needs_arena() {
            self.out.push_str(
                r#"typedef struct ChantArenaChunk {
    struct ChantArenaChunk *next;
    size_t used;
    size_t cap;
    unsigned char data[];
} ChantArenaChunk;

typedef struct {
    ChantArenaChunk *head;
    int atexit_registered;
} ChantArena;

typedef struct {
    ChantArenaChunk *chunk;
    size_t used;
} ChantArenaMark;

static ChantArena chant_arena = { NULL, 0 };

static void chant_arena_destroy(void) {
    ChantArenaChunk *c = chant_arena.head;
    while (c) {
        ChantArenaChunk *next = c->next;
        free(c);
        c = next;
    }
    chant_arena.head = NULL;
}

static void *chant_arena_alloc(size_t sz) {
    size_t aligned = (sz == 0u ? 8u : (sz + 7u) & ~(size_t)7u);
    ChantArenaChunk *c = chant_arena.head;
    if (!c || c->used + aligned > c->cap) {
        size_t cap = aligned > 4096u ? aligned : 4096u;
        ChantArenaChunk *nc = (ChantArenaChunk *)malloc(sizeof(ChantArenaChunk) + cap);
        if (!nc) chant_stop("Out of memory");
        nc->next = c;
        nc->used = 0;
        nc->cap = cap;
        chant_arena.head = nc;
        if (!chant_arena.atexit_registered) {
            atexit(chant_arena_destroy);
            chant_arena.atexit_registered = 1;
        }
        c = nc;
    }
    void *ptr = c->data + c->used;
    c->used += aligned;
    return ptr;
}

CHANT_UNUSED static inline ChantArenaMark chant_arena_mark(void) {
    ChantArenaMark m = { chant_arena.head, chant_arena.head ? chant_arena.head->used : 0 };
    return m;
}

CHANT_UNUSED static void chant_arena_reset(ChantArenaMark m) {
    while (chant_arena.head && chant_arena.head != m.chunk) {
        ChantArenaChunk *old = chant_arena.head;
        chant_arena.head = old->next;
        free(old);
    }
    if (chant_arena.head) chant_arena.head->used = m.used;
}

"#,
            );
        }

        if self.usage.uses_cli_args {
            self.out
                .push_str("static ChantTextList chant_cli_args = NULL;\n\n");
        }

        if self.usage.needs_strndup() {
            self.out.push_str(
                r#"static char *chant_arena_strndup(const char * restrict s, size_t len) {
    char *copy = (char *)chant_arena_alloc(len + 1);
    if (len > 0) memcpy(copy, s, len);
    copy[len] = '\0';
    return copy;
}

"#,
            );
        }

        if self.usage.needs_strdup() {
            self.out.push_str(
                r#"static char *chant_arena_strdup(const char * restrict s) {
    size_t n = strlen(s) + 1;
    char *copy = (char *)chant_arena_alloc(n);
    memcpy(copy, s, n);
    return copy;
}

"#,
            );
        }

        if self.usage.uses_text_list {
            self.out.push_str(
                r#"static ChantTextList chant_text_list_new(void) {
    ChantTextList l = (ChantTextList)chant_arena_alloc(sizeof(ChantTextListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    return l;
}

CHANT_UNUSED static void chant_text_list_add(ChantTextList l, const char *s) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 8 : l->cap * 2;
        char **new_items = (char **)chant_arena_alloc(next * sizeof(char *));
        if (l->len > 0) memcpy(new_items, l->items, l->len * sizeof(char *));
        l->items = new_items;
        l->cap = next;
    }
    l->items[l->len++] = chant_arena_strdup(s);
}

"#,
            );
            if self.usage.uses_text_list_remove {
                self.out.push_str(
                    r#"static void chant_text_list_remove(ChantTextList l, const char *s) {
    size_t write = 0;
    for (size_t i = 0; i < l->len; i++) {
        if (strcmp(l->items[i], s) != 0) {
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
                    r#"static inline void chant_text_list_clear(ChantTextList l) {
    l->len = 0;
}

"#,
                );
            }
            if self.usage.uses_text_list_at {
                self.out.push_str(
                    r#"static inline const char *chant_text_list_at(ChantTextList l, double idx, const char *def) {
    if (!l || idx < 0.0) return def;
    size_t i = (size_t)idx;
    if ((double)i != idx || i >= l->len) return def;
    return l->items[i];
}

"#,
                );
            }
        }

        if self.usage.uses_num_list {
            self.out.push_str(
                r#"static ChantNumList chant_num_list_new(void) {
    ChantNumList l = (ChantNumList)chant_arena_alloc(sizeof(ChantNumListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    return l;
}

static void chant_num_list_add(ChantNumList l, double v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 8 : l->cap * 2;
        double *new_items = (double *)chant_arena_alloc(next * sizeof(double));
        if (l->len > 0) memcpy(new_items, l->items, l->len * sizeof(double));
        l->items = new_items;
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
            if self.usage.uses_num_list_at {
                self.out.push_str(
                    r#"static inline double chant_num_list_at(ChantNumList l, double idx, double def) {
    if (!l || idx < 0.0) return def;
    size_t i = (size_t)idx;
    if ((double)i != idx || i >= l->len) return def;
    return l->items[i];
}

"#,
                );
            }
        }

        if self.usage.uses_flag_list {
            self.out.push_str(
                r#"static ChantFlagList chant_flag_list_new(void) {
    ChantFlagList l = (ChantFlagList)chant_arena_alloc(sizeof(ChantFlagListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    return l;
}

static void chant_flag_list_add(ChantFlagList l, bool v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 8 : l->cap * 2;
        bool *new_items = (bool *)chant_arena_alloc(next * sizeof(bool));
        if (l->len > 0) memcpy(new_items, l->items, l->len * sizeof(bool));
        l->items = new_items;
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
            if self.usage.uses_flag_list_at {
                self.out.push_str(
                    r#"static inline bool chant_flag_list_at(ChantFlagList l, double idx, bool def) {
    if (!l || idx < 0.0) return def;
    size_t i = (size_t)idx;
    if ((double)i != idx || i >= l->len) return def;
    return l->items[i];
}

"#,
                );
            }
        }

        if self.usage.uses_now {
            self.out.push_str(
                r#"static const char *chant_now(void) {
    static char buf[32];
    time_t t = time(NULL);
    struct tm *tm_info = localtime(&t);
    if (tm_info && strftime(buf, sizeof(buf), "%Y-%m-%d %H:%M:%S", tm_info) > 0) {
        return buf;
    }
    return "1970-01-01 00:00:00";
}

"#,
            );
        }

        if self.usage.uses_timestamp {
            self.out.push_str(
                r#"static double chant_timestamp(void) {
#ifdef _WIN32
    return (double)time(NULL);
#else
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts) == 0) {
        return (double)ts.tv_sec + ((double)ts.tv_nsec / 1e9);
    }
    return (double)time(NULL);
#endif
}

"#,
            );
        }

        if self.usage.uses_sleep {
            self.out.push_str(
                r#"static void chant_sleep(double duration, int is_ms) {
    if (duration <= 0.0) return;
#ifdef _WIN32
    double ms = is_ms ? duration : (duration * 1000.0);
    Sleep((DWORD)ms);
#else
    double secs = is_ms ? (duration / 1000.0) : duration;
    struct timespec req;
    req.tv_sec = (time_t)secs;
    req.tv_nsec = (long)((secs - (double)req.tv_sec) * 1e9);
    while (nanosleep(&req, &req) < 0 && errno == EINTR) {}
#endif
}

"#,
            );
        }

        if self.usage.uses_split {
            self.out.push_str(
                r#"static ChantTextList chant_split(const char * restrict s, const char * restrict sep) {
    ChantTextList out = chant_text_list_new();
    if (!s) return out;
    size_t sep_len = sep ? strlen(sep) : 0;
    if (sep_len == 0) {
        size_t slen = strlen(s);
        for (size_t i = 0; i < slen; i++) {
            if (out->len == out->cap) {
                size_t next = out->cap == 0 ? 16 : out->cap * 2;
                char **ni = (char **)chant_arena_alloc(next * sizeof(char *));
                if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
                out->items = ni;
                out->cap = next;
            }
            out->items[out->len++] = chant_arena_strndup(s + i, 1);
        }
        return out;
    }
    const char *p = s;
    for (;;) {
        const char *hit = strstr(p, sep);
        size_t part_len = hit ? (size_t)(hit - p) : strlen(p);
        if (out->len == out->cap) {
            size_t next = out->cap == 0 ? 16 : out->cap * 2;
            char **ni = (char **)chant_arena_alloc(next * sizeof(char *));
            if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
            out->items = ni;
            out->cap = next;
        }
        out->items[out->len++] = chant_arena_strndup(p, part_len);
        if (!hit) break;
        p = hit + sep_len;
    }
    return out;
}

"#,
            );
        }

        if self.usage.uses_join {
            self.out.push_str(
                r#"static const char *chant_join(ChantTextList l, const char * restrict sep) {
    if (!l || l->len == 0) return "";
    size_t sep_len = sep ? strlen(sep) : 0;
    size_t total = (l->len - 1) * sep_len;
    for (size_t i = 0; i < l->len; i++) {
        total += strlen(l->items[i]);
    }
    char *buf = (char *)chant_arena_alloc(total + 1);
    size_t pos = 0;
    for (size_t i = 0; i < l->len; i++) {
        if (i > 0 && sep_len > 0) {
            memcpy(buf + pos, sep, sep_len);
            pos += sep_len;
        }
        size_t ilen = strlen(l->items[i]);
        if (ilen > 0) {
            memcpy(buf + pos, l->items[i], ilen);
            pos += ilen;
        }
    }
    buf[pos] = '\0';
    return buf;
}

"#,
            );
        }

        if self.usage.uses_replace {
            self.out.push_str(
                r#"static const char *chant_replace(const char * restrict old_s, const char * restrict new_s, const char * restrict s) {
    if (!s) return "";
    if (!old_s || old_s[0] == '\0') return s;
    size_t old_len = strlen(old_s);
    size_t new_len = new_s ? strlen(new_s) : 0;
    size_t count = 0;
    const char *p = s;
    while ((p = strstr(p, old_s)) != NULL) {
        count++;
        p += old_len;
    }
    if (count == 0) return s;
    size_t s_len = strlen(s);
    size_t out_len = s_len + count * new_len - count * old_len;
    char *buf = (char *)chant_arena_alloc(out_len + 1);
    size_t pos = 0;
    p = s;
    for (;;) {
        const char *hit = strstr(p, old_s);
        if (!hit) {
            size_t tail = strlen(p);
            if (tail > 0) {
                memcpy(buf + pos, p, tail);
                pos += tail;
            }
            break;
        }
        size_t seg = (size_t)(hit - p);
        if (seg > 0) {
            memcpy(buf + pos, p, seg);
            pos += seg;
        }
        if (new_len > 0) {
            memcpy(buf + pos, new_s, new_len);
            pos += new_len;
        }
        p = hit + old_len;
    }
    buf[pos] = '\0';
    return buf;
}

"#,
            );
        }

        if self.usage.uses_files_in {
            self.out.push_str(
                r#"#ifdef _WIN32
static ChantTextList chant_files_in(const char * restrict dir) {
    ChantTextList out = chant_text_list_new();
    if (!dir || dir[0] == '\0') return out;
    char pattern[1024];
    size_t dlen = strlen(dir);
    if (dlen + 3 >= sizeof(pattern)) return out;
    memcpy(pattern, dir, dlen);
    if (pattern[dlen - 1] != '\\' && pattern[dlen - 1] != '/') pattern[dlen++] = '\\';
    pattern[dlen++] = '*';
    pattern[dlen] = '\0';
    WIN32_FIND_DATAA ffd;
    HANDLE h = FindFirstFileA(pattern, &ffd);
    if (h == INVALID_HANDLE_VALUE) return out;
    do {
        if (strcmp(ffd.cFileName, ".") == 0 || strcmp(ffd.cFileName, "..") == 0) continue;
        if (out->len == out->cap) {
            size_t next = out->cap == 0 ? 16 : out->cap * 2;
            char **ni = (char **)chant_arena_alloc(next * sizeof(char *));
            if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
            out->items = ni;
            out->cap = next;
        }
        out->items[out->len++] = chant_arena_strdup(ffd.cFileName);
    } while (FindNextFileA(h, &ffd) != 0);
    FindClose(h);
    return out;
}
#else
static ChantTextList chant_files_in(const char * restrict dir) {
    ChantTextList out = chant_text_list_new();
    if (!dir || dir[0] == '\0') return out;
    DIR *dp = opendir(dir);
    if (!dp) return out;
    struct dirent *ent;
    while ((ent = readdir(dp)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        if (out->len == out->cap) {
            size_t next = out->cap == 0 ? 16 : out->cap * 2;
            char **ni = (char **)chant_arena_alloc(next * sizeof(char *));
            if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
            out->items = ni;
            out->cap = next;
        }
        out->items[out->len++] = chant_arena_strdup(ent->d_name);
    }
    closedir(dp);
    return out;
}
#endif

"#,
            );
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
    ChantArenaMark m = chant_arena_mark();
    char **heap_argv = (char **)chant_arena_alloc((l->len + 1) * sizeof(char *));
    for (size_t i = 0; i < l->len; i++) heap_argv[i] = l->items[i];
    heap_argv[l->len] = NULL;
    int ok = chant_exec(heap_argv);
    chant_arena_reset(m);
    return ok;
}

"#,
            );
        }

        if self.usage.needs_stream_lines() {
            self.out.push_str(
                r#"static void chant_read_stream_lines(FILE *fp, ChantTextList out) {
    char sbuf[4096];
    char *long_buf = NULL;
    size_t long_len = 0;
    size_t long_cap = 0;
    while (fgets(sbuf, (int)sizeof(sbuf), fp)) {
        size_t slen = strlen(sbuf);
        int has_nl = (slen > 0 && sbuf[slen - 1] == '\n');
        if (has_nl) {
            slen--;
            if (slen > 0 && sbuf[slen - 1] == '\r') slen--;
            sbuf[slen] = '\0';
        }
        if (!long_buf && has_nl) {
            chant_text_list_add(out, sbuf);
        } else {
            if (long_len + slen + 1 > long_cap) {
                size_t ncap = long_cap == 0 ? 8192 : long_cap * 2;
                while (ncap < long_len + slen + 1) ncap *= 2;
                char *nb = (char *)realloc(long_buf, ncap);
                if (!nb) {
                    free(long_buf);
                    chant_stop("Out of memory");
                }
                long_buf = nb;
                long_cap = ncap;
            }
            memcpy(long_buf + long_len, sbuf, slen);
            long_len += slen;
            long_buf[long_len] = '\0';
            if (has_nl) {
                if (long_len > 0 && long_buf[long_len - 1] == '\r') long_buf[--long_len] = '\0';
                chant_text_list_add(out, long_buf);
                long_len = 0;
            }
        }
    }
    if (long_len > 0 && long_buf) {
        if (long_buf[long_len - 1] == '\r') long_buf[--long_len] = '\0';
        chant_text_list_add(out, long_buf);
    }
    free(long_buf);
}

"#,
            );
        }

        if self.usage.uses_read_text {
            self.out.push_str(
                r#"static int chant_read_text_dyn(const char * restrict path, char * restrict sbuf, size_t scap, const char ** restrict out) {
    if (!path || !out) return 0;
    FILE *fp = fopen(path, "rb");
    if (!fp) {
        if (sbuf && scap > 0) sbuf[0] = '\0';
        *out = sbuf ? sbuf : "";
        return 0;
    }
    if (fseek(fp, 0, SEEK_END) == 0) {
        long fsz = ftell(fp);
        if (fsz >= 0 && fseek(fp, 0, SEEK_SET) == 0) {
            size_t len = (size_t)fsz;
            char *dst = (sbuf && len < scap) ? sbuf : (char *)chant_arena_alloc(len + 1);
            size_t n = len > 0 ? fread(dst, 1, len, fp) : 0;
            dst[n] = '\0';
            int ok = !ferror(fp);
            if (fclose(fp) != 0) ok = 0;
            *out = dst;
            return ok;
        }
    }
    size_t total = 0;
    size_t cap = 4096;
    char *buf = (char *)malloc(cap);
    if (!buf) {
        fclose(fp);
        chant_stop("Out of memory");
    }
    for (;;) {
        if (total + 2048 >= cap) {
            cap *= 2;
            char *nb = (char *)realloc(buf, cap);
            if (!nb) {
                free(buf);
                fclose(fp);
                chant_stop("Out of memory");
            }
            buf = nb;
        }
        size_t n = fread(buf + total, 1, cap - total - 1, fp);
        total += n;
        if (n == 0) break;
    }
    buf[total] = '\0';
    int ok = !ferror(fp);
    if (fclose(fp) != 0) ok = 0;
    if (sbuf && total < scap) {
        memcpy(sbuf, buf, total + 1);
        *out = sbuf;
    } else {
        char *abuf = (char *)chant_arena_alloc(total + 1);
        memcpy(abuf, buf, total + 1);
        *out = abuf;
    }
    free(buf);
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
                r#"static int chant_capture_text_dyn(const char * restrict cmd, char * restrict sbuf, size_t scap, const char ** restrict out) {
    if (!cmd || !out) return 0;
    FILE *fp = popen(cmd, "r");
    if (!fp) {
        if (sbuf && scap > 0) sbuf[0] = '\0';
        *out = sbuf ? sbuf : "";
        return 0;
    }
    size_t total = 0;
    size_t cap = 4096;
    char *buf = (char *)malloc(cap);
    if (!buf) {
        pclose(fp);
        chant_stop("Out of memory");
    }
    for (;;) {
        if (total + 2048 >= cap) {
            cap *= 2;
            char *nb = (char *)realloc(buf, cap);
            if (!nb) {
                free(buf);
                pclose(fp);
                chant_stop("Out of memory");
            }
            buf = nb;
        }
        size_t n = fread(buf + total, 1, cap - total - 1, fp);
        total += n;
        if (n == 0) break;
    }
    while (total > 0 && (buf[total - 1] == '\n' || buf[total - 1] == '\r')) {
        total--;
    }
    buf[total] = '\0';
    int ok = (pclose(fp) == 0);
    if (sbuf && total < scap) {
        memcpy(sbuf, buf, total + 1);
        *out = sbuf;
    } else {
        char *abuf = (char *)chant_arena_alloc(total + 1);
        memcpy(abuf, buf, total + 1);
        *out = abuf;
    }
    free(buf);
    return ok;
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

        if self.usage.uses_text_copy || self.usage.uses_text_map {
            self.out.push_str(
                r#"static inline void chant_copy_text(char *dst, size_t cap, const char *src) {
    if (!dst || cap == 0 || dst == src) return;
    if (!src) { dst[0] = '\0'; return; }
    size_t n = strlen(src);
    if (n >= cap) n = cap - 1;
    memcpy(dst, src, n);
    dst[n] = '\0';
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

        if self.usage.uses_text_map || self.usage.uses_num_map {
            self.out.push_str(
                r#"static uint64_t chant_hash_str(const char *s) {
    uint64_t h = UINT64_C(14695981039346656037);
    while (*s) {
        h ^= (unsigned char)(*s++);
        h *= UINT64_C(1099511628211);
    }
    return h;
}

"#,
            );
        }

        if self.usage.uses_text_map {
            self.out.push_str(
                r#"static ChantTextMap chant_text_map_new(void) {
    ChantTextMap m = (ChantTextMap)chant_arena_alloc(sizeof(ChantTextMapData));
    m->cap = 16;
    m->len = 0;
    m->used = 0;
    m->keys = (char **)chant_arena_alloc(m->cap * sizeof(char *));
    m->vals = (char **)chant_arena_alloc(m->cap * sizeof(char *));
    memset(m->keys, 0, m->cap * sizeof(char *));
    return m;
}

static void chant_text_map_set(ChantTextMap m, const char *k, const char *v) {
    if ((m->used + 1) * 10 >= m->cap * 7) {
        size_t ocap = m->cap;
        char **okeys = m->keys;
        char **ovals = m->vals;
        size_t ncap = ocap * 2;
        char **nkeys = (char **)chant_arena_alloc(ncap * sizeof(char *));
        char **nvals = (char **)chant_arena_alloc(ncap * sizeof(char *));
        memset(nkeys, 0, ncap * sizeof(char *));
        for (size_t i = 0; i < ocap; i++) {
            if (!CHANT_KEY_VALID(okeys[i])) continue;
            size_t idx = (size_t)(chant_hash_str(okeys[i]) & (ncap - 1));
            while (nkeys[idx]) idx = (idx + 1) & (ncap - 1);
            nkeys[idx] = okeys[i];
            nvals[idx] = ovals[i];
        }
        m->keys = nkeys;
        m->vals = nvals;
        m->cap = ncap;
        m->used = m->len;
    }
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    size_t tomb_idx = 0;
    bool has_tomb = false;
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] == CHANT_TOMBSTONE) {
            if (!has_tomb) { tomb_idx = idx; has_tomb = true; }
        } else if (strcmp(m->keys[idx], k) == 0) {
            m->vals[idx] = chant_arena_strdup(v);
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    size_t dst = has_tomb ? tomb_idx : idx;
    if (!has_tomb) m->used++;
    m->keys[dst] = chant_arena_strdup(k);
    m->vals[dst] = chant_arena_strdup(v);
    m->len++;
}

CHANT_UNUSED static bool chant_text_map_has(ChantTextMap m, const char *k) {
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && strcmp(m->keys[idx], k) == 0) return true;
        idx = (idx + 1) & (m->cap - 1);
    }
    return false;
}

CHANT_UNUSED static int chant_text_map_get(ChantTextMap m, const char *k, char *out, size_t cap) {
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && strcmp(m->keys[idx], k) == 0) {
            chant_copy_text(out, cap, m->vals[idx]);
            return 1;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    return 0;
}

"#,
            );
            if self.usage.uses_text_map_remove {
                self.out.push_str(
                    r#"static void chant_text_map_remove(ChantTextMap m, const char *k) {
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && strcmp(m->keys[idx], k) == 0) {
            m->keys[idx] = CHANT_TOMBSTONE;
            m->len--;
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
}

"#,
                );
            }
            if self.usage.uses_text_map_clear {
                self.out.push_str(
                    r#"static inline void chant_text_map_clear(ChantTextMap m) {
    memset(m->keys, 0, m->cap * sizeof(char *));
    m->len = 0;
    m->used = 0;
}

"#,
                );
            }
        }

        if self.usage.uses_num_map {
            self.out.push_str(
                r#"static ChantNumMap chant_num_map_new(void) {
    ChantNumMap m = (ChantNumMap)chant_arena_alloc(sizeof(ChantNumMapData));
    m->cap = 16;
    m->len = 0;
    m->used = 0;
    m->keys = (char **)chant_arena_alloc(m->cap * sizeof(char *));
    m->vals = (double *)chant_arena_alloc(m->cap * sizeof(double));
    memset(m->keys, 0, m->cap * sizeof(char *));
    return m;
}

static void chant_num_map_set(ChantNumMap m, const char *k, double v) {
    if ((m->used + 1) * 10 >= m->cap * 7) {
        size_t ocap = m->cap;
        char **okeys = m->keys;
        double *ovals = m->vals;
        size_t ncap = ocap * 2;
        char **nkeys = (char **)chant_arena_alloc(ncap * sizeof(char *));
        double *nvals = (double *)chant_arena_alloc(ncap * sizeof(double));
        memset(nkeys, 0, ncap * sizeof(char *));
        for (size_t i = 0; i < ocap; i++) {
            if (!CHANT_KEY_VALID(okeys[i])) continue;
            size_t idx = (size_t)(chant_hash_str(okeys[i]) & (ncap - 1));
            while (nkeys[idx]) idx = (idx + 1) & (ncap - 1);
            nkeys[idx] = okeys[i];
            nvals[idx] = ovals[i];
        }
        m->keys = nkeys;
        m->vals = nvals;
        m->cap = ncap;
        m->used = m->len;
    }
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    size_t tomb_idx = 0;
    bool has_tomb = false;
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] == CHANT_TOMBSTONE) {
            if (!has_tomb) { tomb_idx = idx; has_tomb = true; }
        } else if (strcmp(m->keys[idx], k) == 0) {
            m->vals[idx] = v;
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    size_t dst = has_tomb ? tomb_idx : idx;
    if (!has_tomb) m->used++;
    m->keys[dst] = chant_arena_strdup(k);
    m->vals[dst] = v;
    m->len++;
}

CHANT_UNUSED static bool chant_num_map_has(ChantNumMap m, const char *k) {
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && strcmp(m->keys[idx], k) == 0) return true;
        idx = (idx + 1) & (m->cap - 1);
    }
    return false;
}

CHANT_UNUSED static int chant_num_map_get(ChantNumMap m, const char *k, double *out) {
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && strcmp(m->keys[idx], k) == 0) {
            *out = m->vals[idx];
            return 1;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    return 0;
}

"#,
            );
            if self.usage.uses_num_map_remove {
                self.out.push_str(
                    r#"static void chant_num_map_remove(ChantNumMap m, const char *k) {
    size_t idx = (size_t)(chant_hash_str(k) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && strcmp(m->keys[idx], k) == 0) {
            m->keys[idx] = CHANT_TOMBSTONE;
            m->len--;
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
}

"#,
                );
            }
        }

        if self.usage.uses_fmt_text_map {
            self.out.push_str(
                r#"static const char *chant_fmt_text_map(ChantTextMap m) {
    static char bufs[4][2048];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 3;
    size_t pos = 0;
    pos += (size_t)snprintf(b + pos, 2048 - pos, "{");
    int first = 1;
    for (size_t i = 0; i < m->cap && pos + 16 < 2048; i++) {
        if (!CHANT_KEY_VALID(m->keys[i])) continue;
        if (!first) pos += (size_t)snprintf(b + pos, 2048 - pos, ", ");
        first = 0;
        pos += (size_t)snprintf(b + pos, 2048 - pos, "%s: %s", m->keys[i], m->vals[i]);
    }
    snprintf(b + pos, 2048 - pos, "}");
    return b;
}

"#,
            );
        }

        if self.usage.uses_fmt_num_map {
            self.out.push_str(
                r#"static const char *chant_fmt_num_map(ChantNumMap m) {
    static char bufs[4][2048];
    static int idx = 0;
    char *b = bufs[idx];
    idx = (idx + 1) & 3;
    size_t pos = 0;
    pos += (size_t)snprintf(b + pos, 2048 - pos, "{");
    int first = 1;
    for (size_t i = 0; i < m->cap && pos + 16 < 2048; i++) {
        if (!CHANT_KEY_VALID(m->keys[i])) continue;
        if (!first) pos += (size_t)snprintf(b + pos, 2048 - pos, ", ");
        first = 0;
        pos += (size_t)snprintf(b + pos, 2048 - pos, "%s: %s", m->keys[i], chant_fmt_num(m->vals[i]));
    }
    snprintf(b + pos, 2048 - pos, "}");
    return b;
}

"#,
            );
        }

        if self.usage.uses_extract {
            self.out.push_str(
                r#"static int chant_extract(const char *src, const char *const *lits, const char *const *keys, size_t nkeys, ChantTextMap out) {
    if (!src || !out || nkeys == 0) return 0;
    chant_text_map_clear(out);
    const char *p = src;
    if (lits[0][0] != '\0') {
        const char *start = strstr(p, lits[0]);
        if (!start) return 0;
        p = start + strlen(lits[0]);
    }
    char sbuf[1024];
    for (size_t i = 0; i < nkeys; i++) {
        const char *sep = lits[i + 1];
        size_t cap_len;
        const char *next_p;
        if (sep[0] == '\0') {
            cap_len = strlen(p);
            next_p = p + cap_len;
        } else {
            const char *hit = strstr(p, sep);
            if (!hit) {
                chant_text_map_clear(out);
                return 0;
            }
            cap_len = (size_t)(hit - p);
            next_p = hit + strlen(sep);
        }
        if (cap_len < sizeof(sbuf)) {
            memcpy(sbuf, p, cap_len);
            sbuf[cap_len] = '\0';
            chant_text_map_set(out, keys[i], sbuf);
        } else {
            char *heap_cap = (char *)malloc(cap_len + 1);
            if (!heap_cap) chant_stop("Out of memory");
            memcpy(heap_cap, p, cap_len);
            heap_cap[cap_len] = '\0';
            chant_text_map_set(out, keys[i], heap_cap);
            free(heap_cap);
        }
        p = next_p;
    }
    return 1;
}

"#,
            );
        }
    }

    fn emit_block(&mut self, instrs: &[IrInstr], level: usize) {
        for instr in instrs {
            self.emit_instr(instr, level);
        }
    }

    fn emit_instr(&mut self, instr: &IrInstr, level: usize) {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                self.temp_types.insert(*dst, *ty);
                self.emit_assign_temp(*dst, *ty, op, level);
            }

            IrInstr::DeclVar { name, ty, val, .. } => {
                let is_hoisted_global =
                    self.declared_vars.len() == 1 && self.global_vars.contains(name);
                let c_name = if is_hoisted_global {
                    format!("v_{name}")
                } else {
                    self.declare_c_var(name, *ty)
                };
                let val_c = self.val_to_c(val);
                if is_hoisted_global {
                    self.indent(level);
                    if *ty == Type::Text {
                        let _ = writeln!(
                            self.out,
                            "chant_copy_text({c_name}, sizeof({c_name}), {val_c});"
                        );
                    } else {
                        let _ = writeln!(self.out, "{c_name} = {val_c};");
                    }
                } else {
                    match ty {
                        Type::Text => {
                            self.indent(level);
                            let _ = writeln!(self.out, "CHANT_UNUSED char {c_name}[1024] = \"\";");
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "chant_copy_text({c_name}, sizeof({c_name}), {val_c});"
                            );
                        }
                        Type::Number => {
                            self.indent(level);
                            let _ = writeln!(self.out, "CHANT_UNUSED double {c_name} = {val_c};");
                        }
                        Type::Flag => {
                            self.indent(level);
                            let _ = writeln!(self.out, "CHANT_UNUSED bool {c_name} = {val_c};");
                        }
                        Type::List(elem_opt) => {
                            let elem = elem_opt.unwrap_or(ElemType::Text);
                            let c_ty = c_list_type(elem);
                            self.indent(level);
                            let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} {c_name} = {val_c};");
                        }
                        Type::MapText => {
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "CHANT_UNUSED ChantTextMap {c_name} = {val_c};"
                            );
                        }
                        Type::MapNumber => {
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "CHANT_UNUSED ChantNumMap {c_name} = {val_c};"
                            );
                        }
                    }
                }
            }

            IrInstr::AssignVar { name, ty, op, val } => {
                let c_name = self.lookup_c_var(name);
                match op {
                    AssignOp::Inc => {
                        self.indent(level);
                        let _ = writeln!(self.out, "{c_name} += 1.0;");
                    }
                    AssignOp::AddAssign => {
                        let val_c = self.val_to_c(val.as_ref().expect("AddAssign value"));
                        self.indent(level);
                        let _ = writeln!(self.out, "{c_name} += {val_c};");
                    }
                    AssignOp::Set => {
                        let val_c = self.val_to_c(val.as_ref().expect("Set value"));
                        self.indent(level);
                        match ty {
                            Type::Text => {
                                if self.dyn_text_vars.contains(&c_name) {
                                    let _ = writeln!(self.out, "{c_name} = {val_c};");
                                } else {
                                    let _ = writeln!(
                                        self.out,
                                        "chant_copy_text({c_name}, sizeof({c_name}), {val_c});"
                                    );
                                }
                            }
                            _ => {
                                let _ = writeln!(self.out, "{c_name} = {val_c};");
                            }
                        }
                    }
                }
            }

            IrInstr::Ask {
                prompt,
                target,
                guard,
                ..
            } => {
                let prompt_c = self.val_to_c(prompt);
                let c_target = self.ensure_target_var(target, Type::Text, 1024, level);
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_ask({prompt_c}, {c_target}, sizeof({c_target}));"
                );
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::ToNumber {
                source,
                target,
                guard,
                ..
            } => {
                let src_c = self.val_to_c(source);
                let c_target = self.ensure_target_var(target, Type::Number, 0, level);
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_to_number({src_c}, &{c_target});"
                );
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::Show { val, ty } => {
                if let IrValue::Temp(id) = val {
                    if let Some(parts) = self.deferred_interp.remove(id) {
                        let (fmt_str, args) = self.build_interp_fmt(&parts);
                        self.indent(level);
                        if args.is_empty() {
                            let _ = writeln!(self.out, "printf(\"{fmt_str}\\n\");");
                        } else {
                            let _ = writeln!(
                                self.out,
                                "printf(\"{fmt_str}\\n\", {});",
                                args.join(", ")
                            );
                        }
                        return;
                    }
                }
                let val_c = self.val_to_c(val);
                self.indent(level);
                match ty {
                    Type::Text => {
                        let _ = writeln!(self.out, "printf(\"%s\\n\", {val_c});");
                    }
                    Type::Number => {
                        let _ = writeln!(self.out, "printf(\"%s\\n\", chant_fmt_num({val_c}));");
                    }
                    Type::Flag => {
                        let _ = writeln!(
                            self.out,
                            "printf(\"%s\\n\", ({val_c}) ? \"true\" : \"false\");"
                        );
                    }
                    Type::List(elem_opt) => {
                        let fmt_fn = match elem_opt {
                            Some(ElemType::Number) => "chant_fmt_num_list",
                            Some(ElemType::Flag) => "chant_fmt_flag_list",
                            _ => "chant_fmt_text_list",
                        };
                        let _ = writeln!(self.out, "printf(\"%s\\n\", {fmt_fn}({val_c}));");
                    }
                    Type::MapText => {
                        let _ = writeln!(
                            self.out,
                            "printf(\"%s\\n\", chant_fmt_text_map({val_c}));"
                        );
                    }
                    Type::MapNumber => {
                        let _ = writeln!(
                            self.out,
                            "printf(\"%s\\n\", chant_fmt_num_map({val_c}));"
                        );
                    }
                }
            }

            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                let cond_c = self.val_to_c(cond);
                self.indent(level);
                let _ = writeln!(self.out, "if ({cond_c}) {{");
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

            IrInstr::Each {
                item,
                item_ty,
                list,
                body,
            } => {
                let list_c = self.val_to_c(list);
                let idx_var = self.next_tmp("i");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "for (size_t {idx_var} = 0; {idx_var} < {list_c}->len; {idx_var}++) {{"
                );
                self.push_scope();
                let item_c = self.declare_c_var(item, item_ty.to_type());
                let c_ty = match item_ty {
                    ElemType::Text => {
                        self.dyn_text_vars.insert(item_c.clone());
                        "const char *"
                    }
                    ElemType::Number => "double ",
                    ElemType::Flag => "bool ",
                };
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED {c_ty}{item_c} = {list_c}->items[{idx_var}];"
                );
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::Repeat { kind, body } => {
                let reset_arena = block_allocates_in_arena(body, &self.inline_exec_lists)
                    && !block_mutates_outer_state(body);
                let mark_var = if reset_arena {
                    let m = self.next_tmp("mark");
                    self.indent(level);
                    let _ = writeln!(self.out, "ChantArenaMark {m} = chant_arena_mark();");
                    Some(m)
                } else {
                    None
                };

                match kind {
                    IrRepeatKind::Forever => {
                        self.indent(level);
                        self.out.push_str("for (;;) {\n");
                    }
                    IrRepeatKind::Times(count_val) => {
                        let count_c = self.val_to_c(count_val);
                        let limit_var = self.next_tmp("lim");
                        let iter_var = self.next_tmp("rep");
                        self.indent(level);
                        let _ = writeln!(self.out, "long long {limit_var} = (long long)({count_c});");
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "for (long long {iter_var} = 0; {iter_var} < {limit_var}; {iter_var}++) {{"
                        );
                    }
                }

                if let Some(ref m) = mark_var {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.push_scope();
                self.emit_block(body, level + 1);
                self.pop_scope();
                self.indent(level);
                self.out.push_str("}\n");

                if let Some(m) = mark_var {
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
            }

            IrInstr::Stop { message } => {
                let msg_c = self.val_to_c(message);
                self.indent(level);
                let _ = writeln!(self.out, "chant_stop({msg_c});");
            }

            IrInstr::Exit { code } => {
                let code_c = self.val_to_c(code);
                self.indent(level);
                let _ = writeln!(self.out, "exit((int)({code_c}));");
            }

            IrInstr::Sleep { duration, unit } => {
                let dur_c = self.val_to_c(duration);
                let is_ms = match unit {
                    SleepUnit::Ms => 1,
                    SleepUnit::Sec => 0,
                };
                self.indent(level);
                let _ = writeln!(self.out, "chant_sleep({dur_c}, {is_ms});");
            }

            IrInstr::Break => {
                self.indent(level);
                self.out.push_str("break;\n");
            }

            IrInstr::Continue => {
                self.indent(level);
                self.out.push_str("continue;\n");
            }

            IrInstr::CallTask { name, args } => {
                let args_c: Vec<String> = args.iter().map(|a| self.val_to_c(a)).collect();
                self.indent(level);
                let _ = writeln!(self.out, "chant_task_{name}({});", args_c.join(", "));
            }

            IrInstr::Return { val, ty } => {
                self.indent(level);
                if let Some(v) = val {
                    let v_c = self.val_to_c(v);
                    if *ty == Some(Type::Text) {
                        let _ = writeln!(self.out, "return chant_arena_strdup({v_c});");
                    } else {
                        let _ = writeln!(self.out, "return {v_c};");
                    }
                } else {
                    self.out.push_str("return;\n");
                }
            }

            IrInstr::ListAdd { list, elem_ty, val } => {
                let list_c = self.lookup_c_var(list);
                let val_c = self.val_to_c(val);
                let add_fn = match elem_ty {
                    ElemType::Text => "chant_text_list_add",
                    ElemType::Number => "chant_num_list_add",
                    ElemType::Flag => "chant_flag_list_add",
                };
                self.indent(level);
                let _ = writeln!(self.out, "{add_fn}({list_c}, {val_c});");
            }

            IrInstr::ListRemove { list, elem_ty, val } => {
                let list_c = self.lookup_c_var(list);
                let val_c = self.val_to_c(val);
                let rem_fn = match elem_ty {
                    ElemType::Text => "chant_text_list_remove",
                    ElemType::Number => "chant_num_list_remove",
                    ElemType::Flag => "chant_flag_list_remove",
                };
                self.indent(level);
                let _ = writeln!(self.out, "{rem_fn}({list_c}, {val_c});");
            }

            IrInstr::RunShell {
                command,
                target,
                guard,
            } => {
                let cmd_c = self.val_to_c(command);
                let ok_var = self.next_tmp("ok");
                if let Some((t_name, _)) = target {
                    let t_c = self.ensure_target_var(t_name, Type::Text, 1024, level);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_run({cmd_c}, {t_c}, sizeof({t_c}));"
                    );
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = chant_run({cmd_c}, NULL, 0);");
                }
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::RunExec { args, guard } => {
                let ok_var = self.next_tmp("ok");
                if let IrValue::Temp(id) = args {
                    if let Some(items) = self.deferred_make_lists.remove(id) {
                        let mut c_elems: Vec<String> = items
                            .iter()
                            .map(|it| format!("(char *)({})", self.val_to_c(it)))
                            .collect();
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
                        self.emit_guard(&ok_var, guard, level);
                        return;
                    }
                }
                let list_c = self.val_to_c(args);
                self.indent(level);
                let _ = writeln!(self.out, "int {ok_var} = chant_exec_list({list_c});");
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::Read {
                mode,
                path,
                target,
                guard,
                ..
            } => {
                let path_c = self.val_to_c(path);
                self.emit_io_or_capture(*mode, true, &path_c, target, guard, level);
            }

            IrInstr::Write {
                content,
                path,
                append,
                guard,
            } => {
                let content_c = self.val_to_c(content);
                let path_c = self.val_to_c(path);
                let ok_var = self.next_tmp("ok");
                let append_flag = if *append { 1 } else { 0 };
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_write_file({path_c}, {content_c}, {append_flag});"
                );
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::Capture {
                mode,
                command,
                target,
                guard,
                ..
            } => {
                let cmd_c = self.val_to_c(command);
                self.emit_io_or_capture(*mode, false, &cmd_c, target, guard, level);
            }

            IrInstr::Arg {
                index,
                target,
                guard,
                ..
            } => {
                let idx_c = self.val_to_c(index);
                let c_target = self.ensure_target_var(target, Type::Text, 1024, level);
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_arg({idx_c}, {c_target}, sizeof({c_target}));"
                );
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::Env {
                name,
                target,
                guard,
                ..
            } => {
                let name_c = self.val_to_c(name);
                let c_target = self.ensure_target_var(target, Type::Text, 1024, level);
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_env({name_c}, {c_target}, sizeof({c_target}));"
                );
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::MapSet {
                map,
                val_ty,
                key,
                val,
            } => {
                let map_c = self.lookup_c_var(map);
                let key_c = self.val_to_c(key);
                let val_c = self.val_to_c(val);
                let fn_name = match val_ty {
                    MapValType::Text => "chant_text_map_set",
                    MapValType::Number => "chant_num_map_set",
                };
                self.indent(level);
                let _ = writeln!(self.out, "{fn_name}({map_c}, {key_c}, {val_c});");
            }

            IrInstr::MapRemove { map, val_ty, key } => {
                let map_c = self.lookup_c_var(map);
                let key_c = self.val_to_c(key);
                let fn_name = match val_ty {
                    MapValType::Text => "chant_text_map_remove",
                    MapValType::Number => "chant_num_map_remove",
                };
                self.indent(level);
                let _ = writeln!(self.out, "{fn_name}({map_c}, {key_c});");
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
                let map_c = self.lookup_c_var(map);
                let key_c = self.val_to_c(key);
                let ok_var = self.next_tmp("ok");
                match val_ty {
                    MapValType::Text => {
                        let c_target = self.ensure_target_var(target, Type::Text, 1024, level);
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "int {ok_var} = chant_text_map_get({map_c}, {key_c}, {c_target}, sizeof({c_target}));"
                        );
                        if let Some(dv) = default_val {
                            let dv_c = self.val_to_c(dv);
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "if (!{ok_var}) {{ chant_copy_text({c_target}, sizeof({c_target}), {dv_c}); }}"
                            );
                        } else if let Some(g) = guard {
                            self.emit_guard(&ok_var, g, level);
                        }
                    }
                    MapValType::Number => {
                        let c_target = self.ensure_target_var(target, Type::Number, 0, level);
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "int {ok_var} = chant_num_map_get({map_c}, {key_c}, &{c_target});"
                        );
                        if let Some(dv) = default_val {
                            let dv_c = self.val_to_c(dv);
                            self.indent(level);
                            let _ = writeln!(self.out, "if (!{ok_var}) {{ {c_target} = {dv_c}; }}");
                        } else if let Some(g) = guard {
                            self.emit_guard(&ok_var, g, level);
                        }
                    }
                }
            }

            IrInstr::EachMap { item, map, body, .. } => {
                let map_c = self.lookup_c_var(map);
                let idx_var = self.next_tmp("mi");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "for (size_t {idx_var} = 0; {idx_var} < {map_c}->cap; {idx_var}++) {{"
                );
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "if (!CHANT_KEY_VALID({map_c}->keys[{idx_var}])) continue;"
                );
                self.push_scope();
                let item_c = self.declare_c_var(item, Type::Text);
                self.dyn_text_vars.insert(item_c.clone());
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED const char *{item_c} = {map_c}->keys[{idx_var}];"
                );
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
                let src_c = self.val_to_c(source);
                let target_c = self.ensure_target_var(target, Type::MapText, 0, level);
                let lits_var = self.next_tmp("lits");
                let keys_var = self.next_tmp("keys");
                let ok_var = self.next_tmp("ok");
                let lit_elems: Vec<String> = literals
                    .iter()
                    .map(|l| format!("\"{}\"", escape_c_str(l)))
                    .collect();
                let key_elems: Vec<String> = keys
                    .iter()
                    .map(|k| format!("\"{}\"", escape_c_str(k)))
                    .collect();
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "static const char *const {lits_var}[] = {{ {} }};",
                    lit_elems.join(", ")
                );
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "static const char *const {keys_var}[] = {{ {} }};",
                    key_elems.join(", ")
                );
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_extract({src_c}, {lits_var}, {keys_var}, {}, {target_c});",
                    keys.len()
                );
                self.emit_guard(&ok_var, guard, level);
            }
        }
    }

    fn ensure_target_var(&mut self, target: &str, ty: Type, buf_len: usize, level: usize) -> String {
        if let Some((existing, _)) = self.lookup_var(target) {
            return existing;
        }
        let c_name = self.declare_c_var(target, ty);
        self.indent(level);
        match ty {
            Type::Text => {
                let _ = writeln!(self.out, "CHANT_UNUSED char {c_name}[{buf_len}] = \"\";");
            }
            Type::Number => {
                let _ = writeln!(self.out, "CHANT_UNUSED double {c_name} = 0.0;");
            }
            Type::Flag => {
                let _ = writeln!(self.out, "CHANT_UNUSED bool {c_name} = false;");
            }
            Type::List(_) => {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantTextList {c_name} = chant_text_list_new();"
                );
            }
            Type::MapText => {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantTextMap {c_name} = chant_text_map_new();"
                );
            }
            Type::MapNumber => {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantNumMap {c_name} = chant_num_map_new();"
                );
            }
        }
        c_name
    }

    fn emit_assign_temp(&mut self, dst: u32, ty: Type, op: &IrOp, level: usize) {
        if let IrOp::MakeList { elem, items } = op {
            if self.inline_exec_lists.contains(&dst) {
                self.deferred_make_lists.insert(dst, items.clone());
                return;
            }
            let et = elem.unwrap_or(ElemType::Text);
            let c_ty = c_list_type(et);
            let new_fn = match et {
                ElemType::Text => "chant_text_list_new",
                ElemType::Number => "chant_num_list_new",
                ElemType::Flag => "chant_flag_list_new",
            };
            let add_fn = match et {
                ElemType::Text => "chant_text_list_add",
                ElemType::Number => "chant_num_list_add",
                ElemType::Flag => "chant_flag_list_add",
            };
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} _t{dst} = {new_fn}();");
            for item in items {
                let it_c = self.val_to_c(item);
                self.indent(level);
                let _ = writeln!(self.out, "{add_fn}(_t{dst}, {it_c});");
            }
            return;
        }

        if let IrOp::Interpolate { parts } = op {
            if self.inline_show_interp.contains(&dst) {
                self.deferred_interp.insert(dst, parts.clone());
                return;
            }
            let (fmt_str, args) = self.build_interp_fmt(parts);
            self.indent(level);
            if args.is_empty() {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED char _t{dst}[8192]; snprintf(_t{dst}, sizeof(_t{dst}), \"{fmt_str}\");"
                );
            } else {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED char _t{dst}[8192]; snprintf(_t{dst}, sizeof(_t{dst}), \"{fmt_str}\", {});",
                    args.join(", ")
                );
            }
            return;
        }

        let expr_c = match op {
            IrOp::Value(v) => self.val_to_c(v),
            IrOp::Unary { op: u_op, val } => {
                let v_c = self.val_to_c(val);
                match u_op {
                    UnaryOp::Neg => format!("(-({v_c}))"),
                    UnaryOp::Not => format!("(!({v_c}))"),
                    UnaryOp::Trim => format!("chant_trim({v_c})"),
                }
            }
            IrOp::Binary { op: b_op, lhs, rhs } => self.emit_binary_c(*b_op, lhs, rhs),
            IrOp::IsEmpty { val, ty: inner_ty } => {
                let v_c = self.val_to_c(val);
                match inner_ty {
                    Type::Text => format!("({v_c}[0] == '\\0')"),
                    Type::List(_) | Type::MapText | Type::MapNumber => {
                        format!("({v_c}->len == 0)")
                    }
                    _ => "false".to_string(),
                }
            }
            IrOp::IsNotEmpty { val, ty: inner_ty } => {
                let v_c = self.val_to_c(val);
                match inner_ty {
                    Type::Text => format!("({v_c}[0] != '\\0')"),
                    Type::List(_) | Type::MapText | Type::MapNumber => {
                        format!("({v_c}->len > 0)")
                    }
                    _ => "false".to_string(),
                }
            }
            IrOp::CountOf { val, .. } => {
                let v_c = self.val_to_c(val);
                format!("((double)({v_c}->len))")
            }
            IrOp::Exists(val) => {
                let v_c = self.val_to_c(val);
                format!("(access({v_c}, F_OK) == 0)")
            }
            IrOp::NotExists(val) => {
                let v_c = self.val_to_c(val);
                format!("(access({v_c}, F_OK) != 0)")
            }
            IrOp::MakeMap(MapValType::Text) => "chant_text_map_new()".to_string(),
            IrOp::MakeMap(MapValType::Number) => "chant_num_map_new()".to_string(),
            IrOp::Call { name, args } => {
                let args_c: Vec<String> = args.iter().map(|a| self.val_to_c(a)).collect();
                format!("chant_task_{name}({})", args_c.join(", "))
            }
            IrOp::Now => "chant_now()".to_string(),
            IrOp::Timestamp => "chant_timestamp()".to_string(),
            IrOp::Os => "CHANT_OS".to_string(),
            IrOp::Arch => "CHANT_ARCH".to_string(),
            IrOp::Split { text, sep } => {
                let t_c = self.val_to_c(text);
                let s_c = self.val_to_c(sep);
                format!("chant_split({t_c}, {s_c})")
            }
            IrOp::Join { list, sep } => {
                let l_c = self.val_to_c(list);
                let s_c = self.val_to_c(sep);
                format!("chant_join({l_c}, {s_c})")
            }
            IrOp::Replace { old, new, text } => {
                let o_c = self.val_to_c(old);
                let n_c = self.val_to_c(new);
                let t_c = self.val_to_c(text);
                format!("chant_replace({o_c}, {n_c}, {t_c})")
            }
            IrOp::FilesIn(dir) => {
                let d_c = self.val_to_c(dir);
                format!("chant_files_in({d_c})")
            }
            IrOp::ListAt {
                list,
                elem_ty,
                index,
                default,
            } => {
                let l_c = self.val_to_c(list);
                let i_c = self.val_to_c(index);
                match elem_ty {
                    ElemType::Text => {
                        let def_c = default
                            .as_ref()
                            .map(|d| self.val_to_c(d))
                            .unwrap_or_else(|| r#""""#.to_string());
                        format!("chant_text_list_at({l_c}, {i_c}, {def_c})")
                    }
                    ElemType::Number => {
                        let def_c = default
                            .as_ref()
                            .map(|d| self.val_to_c(d))
                            .unwrap_or_else(|| "0.0".to_string());
                        format!("chant_num_list_at({l_c}, {i_c}, {def_c})")
                    }
                    ElemType::Flag => {
                        let def_c = default
                            .as_ref()
                            .map(|d| self.val_to_c(d))
                            .unwrap_or_else(|| "false".to_string());
                        format!("chant_flag_list_at({l_c}, {i_c}, {def_c})")
                    }
                }
            }
            IrOp::Interpolate { .. } | IrOp::MakeList { .. } => unreachable!(),
        };

        let c_ty = match ty {
            Type::Text => "const char *",
            Type::Number => "double ",
            Type::Flag => "bool ",
            Type::List(et) => match et.unwrap_or(ElemType::Text) {
                ElemType::Text => "ChantTextList ",
                ElemType::Number => "ChantNumList ",
                ElemType::Flag => "ChantFlagList ",
            },
            Type::MapText => "ChantTextMap ",
            Type::MapNumber => "ChantNumMap ",
        };
        self.indent(level);
        let _ = writeln!(self.out, "CHANT_UNUSED {c_ty}_t{dst} = {expr_c};");
    }

    fn emit_binary_c(&self, op: BinOp, lhs: &IrValue, rhs: &IrValue) -> String {
        let l_c = self.val_to_c(lhs);
        let r_c = self.val_to_c(rhs);
        match op {
            BinOp::Contains => format!("chant_contains({l_c}, {r_c})"),
            BinOp::StartsWith => format!("chant_starts_with({l_c}, {r_c})"),
            BinOp::EndsWith => format!("chant_ends_with({l_c}, {r_c})"),
            BinOp::Has => {
                let fn_name = match self.val_type(lhs) {
                    Type::MapNumber => "chant_num_map_has",
                    _ => "chant_text_map_has",
                };
                format!("{fn_name}({l_c}, {r_c})")
            }
            BinOp::Eq | BinOp::Ne | BinOp::Is if self.val_type(lhs) == Type::Text => {
                let cmp = if op == BinOp::Ne { "!= 0" } else { "== 0" };
                format!("(strcmp({l_c}, {r_c}) {cmp})")
            }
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

    fn build_interp_fmt(&self, parts: &[IrInterpPart]) -> (String, Vec<String>) {
        let mut fmt_str = String::new();
        let mut args = Vec::new();
        for part in parts {
            match part {
                IrInterpPart::Lit(lit) => fmt_str.push_str(&escape_c_fmt(lit)),
                IrInterpPart::Val { val, ty } => {
                    fmt_str.push_str("%s");
                    let val_c = self.val_to_c(val);
                    match ty {
                        Type::Text => args.push(val_c),
                        Type::Number => args.push(format!("chant_fmt_num({val_c})")),
                        Type::Flag => args.push(format!("({val_c} ? \"true\" : \"false\")")),
                        Type::List(elem_opt) => {
                            let fmt_fn = match elem_opt {
                                Some(ElemType::Number) => "chant_fmt_num_list",
                                Some(ElemType::Flag) => "chant_fmt_flag_list",
                                _ => "chant_fmt_text_list",
                            };
                            args.push(format!("{fmt_fn}({val_c})"));
                        }
                        Type::MapText => args.push(format!("chant_fmt_text_map({val_c})")),
                        Type::MapNumber => args.push(format!("chant_fmt_num_map({val_c})")),
                    }
                }
            }
        }
        (fmt_str, args)
    }

    fn emit_io_or_capture(
        &mut self,
        mode: ReadMode,
        is_file: bool,
        src_c: &str,
        target: &str,
        guard: &IrGuard,
        level: usize,
    ) {
        let ok_var = self.next_tmp("ok");
        match mode {
            ReadMode::Text => {
                let fn_name = if is_file {
                    "chant_read_text_dyn"
                } else {
                    "chant_capture_text_dyn"
                };
                if let Some((existing, _)) = self.lookup_var(target) {
                    if self.dyn_text_vars.contains(&existing) {
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "int {ok_var} = {fn_name}({src_c}, NULL, 0, &{existing});"
                        );
                    } else {
                        let ptr_var = self.next_tmp("ptr");
                        self.indent(level);
                        let _ = writeln!(self.out, "const char *{ptr_var} = {existing};");
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "int {ok_var} = {fn_name}({src_c}, {existing}, sizeof({existing}), &{ptr_var});"
                        );
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "if ({ptr_var} != {existing}) {{ chant_copy_text({existing}, sizeof({existing}), {ptr_var}); }}"
                        );
                    }
                } else {
                    let sbuf_var = self.next_tmp("sbuf");
                    let c_target = self.declare_c_var(target, Type::Text);
                    self.dyn_text_vars.insert(c_target.clone());
                    self.indent(level);
                    let _ = writeln!(self.out, "char {sbuf_var}[4096] = \"\";");
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "CHANT_UNUSED const char *{c_target} = {sbuf_var};"
                    );
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = {fn_name}({src_c}, {sbuf_var}, sizeof({sbuf_var}), &{c_target});"
                    );
                }
            }
            ReadMode::Lines => {
                let c_target =
                    self.ensure_target_var(target, Type::List(Some(ElemType::Text)), 0, level);
                let fn_name = if is_file {
                    "chant_read_lines"
                } else {
                    "chant_capture_lines"
                };
                self.indent(level);
                let _ = writeln!(self.out, "int {ok_var} = {fn_name}({src_c}, {c_target});");
            }
        }
        self.emit_guard(&ok_var, guard, level);
    }

    fn emit_guard(&mut self, ok_var: &str, guard: &IrGuard, level: usize) {
        match guard {
            IrGuard::Stop { message } => {
                let msg_c = self.val_to_c(message);
                self.indent(level);
                let _ = writeln!(self.out, "if (!{ok_var}) {{ chant_stop({msg_c}); }}");
            }
            IrGuard::Skip => {
                self.indent(level);
                let _ = writeln!(self.out, "(void){ok_var}; /* or skip */");
            }
            IrGuard::Block(body) => {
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
}

fn c_value_type(ty: Type) -> &'static str {
    match ty {
        Type::Text => "const char *",
        Type::Number => "double",
        Type::Flag => "bool",
        Type::List(et) => c_list_type(et.unwrap_or(ElemType::Text)),
        Type::MapText => "ChantTextMap",
        Type::MapNumber => "ChantNumMap",
    }
}

fn c_task_signature(task: &IrTask) -> String {
    let ret = match task.return_ty {
        Some(rt) => c_value_type(rt),
        None => "void",
    };
    let params = if task.params.is_empty() {
        "void".to_string()
    } else {
        task.params
            .iter()
            .map(|(n, ty)| format!("{} v_{n}", c_value_type(*ty)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("{ret} chant_task_{}({params})", task.name)
}

fn c_list_type(elem: ElemType) -> &'static str {
    match elem {
        ElemType::Text => "ChantTextList",
        ElemType::Number => "ChantNumList",
        ElemType::Flag => "ChantFlagList",
    }
}

fn format_c_num(v: f64) -> String {
    let n = normalize_zero(v);
    if !n.is_finite() {
        return "0.0".to_string();
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{:.1}", n)
    } else {
        let s = format_chant_num(n);
        if s.contains('.') || s.contains('e') {
            s
        } else {
            format!("{s}.0")
        }
    }
}

fn escape_c_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x1b' => out.push_str("\\033"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_c_fmt(s: &str) -> String {
    escape_c_str(s).replace('%', "%%")
}
