use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use chant_core::ast::{
    split_shell_free_literal, AssignOp, BinOp, ElemType, EnumDef, MapValType, ReadMode, SleepUnit,
    Type, UnaryOp,
};
use chant_core::checker::CheckedProgram;
use chant_core::ir::{
    normalize_zero, IrGuard, IrInstr, IrInterpPart, IrMatchPattern, IrOp, IrProgram, IrRepeatKind,
    IrTask, IrValue,
};
use chant_core::ir_opt::format_chant_num;

#[derive(Default)]
struct UsageFlags {
    uses_cli_args: bool,
    uses_text_list: bool,
    uses_text_list_at: bool,
    uses_text_list_get: bool,
    uses_text_list_remove: bool,
    uses_text_list_clear: bool,
    uses_num_list: bool,
    uses_num_list_at: bool,
    uses_num_list_get: bool,
    uses_num_list_remove: bool,
    uses_flag_list: bool,
    uses_flag_list_at: bool,
    uses_flag_list_get: bool,
    uses_flag_list_remove: bool,
    uses_stop: bool,
    uses_ask: bool,
    uses_to_number: bool,
    uses_to_flag: bool,
    uses_run: bool,
    uses_run_capture: bool,
    uses_exec: bool,
    uses_exec_list: bool,
    uses_capture_exec: bool,
    uses_capture_exec_list: bool,
    uses_read_text: bool,
    uses_read_lines: bool,
    uses_each_file_line: bool,
    uses_write: bool,
    uses_capture_text: bool,
    uses_capture_lines: bool,
    uses_env: bool,
    uses_exists: bool,
    uses_contains: bool,
    uses_starts_with: bool,
    uses_ends_with: bool,
    uses_trim: bool,
    uses_lower: bool,
    uses_upper: bool,
    uses_interp: bool,
    uses_norm_zero: bool,
    uses_fmt_double: bool,
    uses_fmt_num: bool,
    uses_fmt_text_list: bool,
    uses_fmt_num_list: bool,
    uses_fmt_flag_list: bool,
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
    uses_int_math: bool,
    uses_os: bool,
    uses_arch: bool,
    uses_split: bool,
    uses_split_destruct: bool,
    uses_join: bool,
    uses_replace: bool,
    uses_files_in: bool,
    uses_regex: bool,
    uses_regex_dyn: bool,
    uses_cmd: bool,
    uses_path: bool,
    uses_fs: bool,
    uses_glob: bool,
    uses_regex_ext: bool,
    uses_signal: bool,
    uses_stdin_line: bool,
    uses_env_fn: bool,
    uses_slice: bool,
    uses_perm_dup: bool,
    uses_perm_intern: bool,
    uses_loop_show: bool,
    uses_arena_trim: bool,
    uses_tests: bool,
    uses_stdio: bool,
    uses_buf_writer: bool,
    used_enums: HashSet<u16>,
    used_enum_names: HashSet<u16>,
    used_results: Vec<(chant_core::ast::ScalarType, chant_core::ast::ScalarType)>,
    used_options: std::collections::BTreeSet<chant_core::ast::ScalarType>,
}

impl UsageFlags {
    fn needs_posix(&self) -> bool {
        self.uses_run
            || self.uses_capture_text
            || self.uses_capture_lines
            || self.uses_each_file_line
            || self.uses_exec
            || self.uses_capture_exec
            || self.uses_exists
            || self.uses_sleep
            || self.uses_timestamp
            || self.uses_files_in
            || self.uses_regex
            || self.uses_cmd
            || self.uses_fs
            || self.uses_glob
            || self.uses_regex_ext
            || self.uses_signal
            || self.uses_stdin_line
    }

    fn needs_list_alloc(&self) -> bool {
        self.uses_text_list || self.uses_num_list || self.uses_flag_list
    }

    fn needs_stream_lines(&self) -> bool {
        self.uses_read_lines || self.uses_capture_lines
    }

    fn needs_slice_type(&self) -> bool {
        self.uses_slice
            || self.uses_trim
            || self.uses_lower
            || self.uses_upper
            || self.uses_split_destruct
            || self.uses_split
            || self.uses_contains
            || self.uses_starts_with
            || self.uses_ends_with
            || self.uses_text_map
            || self.uses_num_map
            || self.uses_to_number
            || self.uses_regex
            || self.uses_each_file_line
    }

    fn needs_arena(&self) -> bool {
        self.uses_arena_trim
            || self.needs_list_alloc()
            || self.needs_stream_lines()
            || self.uses_exec_list
            || self.uses_capture_exec
            || self.uses_capture_exec_list
            || self.uses_text_map
            || self.uses_num_map
            || self.uses_text_return
            || self.uses_read_text
            || self.uses_capture_text
            || self.uses_run_capture
            || self.uses_ask
            || self.uses_env
            || self.uses_trim
            || self.uses_lower
            || self.uses_upper
            || self.uses_interp
            || self.uses_fmt_text_list
            || self.uses_fmt_num_list
            || self.uses_fmt_flag_list
            || self.uses_fmt_text_map
            || self.uses_fmt_num_map
            || self.uses_split
            || self.uses_split_destruct
            || self.uses_join
            || self.uses_replace
            || self.uses_files_in
            || self.uses_slice
            || self.uses_perm_dup
            || self.uses_perm_intern
            || self.uses_cmd
            || self.uses_path
            || self.uses_fs
            || self.uses_glob
            || self.uses_regex_ext
            || self.uses_env
            || self.uses_env_fn
            || self.uses_stdin_line
            || self.needs_strndup()
            || self.needs_strdup()
    }

    fn needs_strdup(&self) -> bool {
        self.uses_text_list
            || self.uses_text_map
            || self.uses_num_map
            || self.uses_text_return
            || self.uses_env
            || self.needs_stream_lines()
            || self.uses_split
            || self.uses_files_in
            || self.uses_each_file_line
            || self.uses_perm_dup
            || self.uses_perm_intern
            || self.uses_cmd
            || self.uses_path
            || self.uses_fs
            || self.uses_glob
            || self.uses_regex_ext
            || self.uses_env
            || self.uses_env_fn
            || self.uses_stdin_line
    }

    fn needs_strndup(&self) -> bool {
        self.uses_split
            || self.uses_text_list
            || self.uses_slice
            || self.uses_trim
            || self.uses_lower
            || self.uses_upper
            || self.uses_split_destruct
            || self.uses_text_map
            || self.uses_num_map
            || self.uses_regex
            || self.uses_each_file_line
            || self.uses_perm_dup
            || self.uses_perm_intern
            || self.uses_cmd
            || self.uses_path
            || self.uses_fs
            || self.uses_glob
            || self.uses_regex_ext
            || self.uses_stdin_line
    }
}

fn mark_list_type(ty: Type, u: &mut UsageFlags) {
    match ty {
        Type::List(Some(ElemType::Number)) => u.uses_num_list = true,
        Type::List(Some(ElemType::Flag)) => u.uses_flag_list = true,
        Type::List(_) => u.uses_text_list = true,
        Type::MapText => u.uses_text_map = true,
        Type::MapNumber => u.uses_num_map = true,
        Type::Slice => u.uses_slice = true,
        Type::Enum(eid) => {
            u.used_enums.insert(eid);
        }
        Type::Option(inner) => {
            mark_list_type(inner.to_type(), u);
            u.used_options.insert(inner);
        }
        Type::Result { ok, err } => {
            mark_list_type(ok.to_type(), u);
            mark_list_type(err.to_type(), u);
            if !u.used_results.contains(&(ok, err)) {
                u.used_results.push((ok, err));
            }
        }
        _ => {}
    }
}

fn mark_fmt_for_type(ty: Type, u: &mut UsageFlags) {
    match ty {
        Type::Number => {
            u.uses_norm_zero = true;
            u.uses_fmt_double = true;
            u.uses_fmt_num = true;
        }
        Type::List(Some(ElemType::Number)) => {
            u.uses_fmt_double = true;
            u.uses_fmt_num = true;
            u.uses_fmt_num_list = true;
        }
        Type::List(Some(ElemType::Flag)) => u.uses_fmt_flag_list = true,
        Type::List(_) => u.uses_fmt_text_list = true,
        Type::MapText => u.uses_fmt_text_map = true,
        Type::MapNumber => {
            u.uses_fmt_double = true;
            u.uses_fmt_num = true;
            u.uses_fmt_num_map = true;
        }
        Type::Enum(eid) => {
            u.used_enums.insert(eid);
            u.used_enum_names.insert(eid);
        }
        _ => {}
    }
}

fn static_shell_free_argv(val: &IrValue) -> Option<Vec<&str>> {
    let IrValue::ConstText(cmd) = val else {
        return None;
    };
    split_shell_free_literal(cmd)
}

fn interp_static_bound(parts: &[IrInterpPart]) -> Option<usize> {
    let mut max_len = 0usize;
    for part in parts {
        match part {
            IrInterpPart::Lit(s) => max_len = max_len.saturating_add(s.len()),
            IrInterpPart::Val { ty, .. } => match ty {
                Type::Number => max_len = max_len.saturating_add(24),
                Type::Flag => max_len = max_len.saturating_add(5),
                _ => return None,
            },
        }
    }
    Some(max_len)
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
        | IrOp::FilesIn(v)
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
        | IrOp::OptionUnwrap(v) => collect_temp_uses_val(v, counts, exec_only, false),
        IrOp::OptionNone { .. } => {}
        IrOp::RecordInit { fields, .. } => {
            for (_, v) in fields {
                collect_temp_uses_val(v, counts, exec_only, false);
            }
        }
        IrOp::TupleInit { elems, .. } => {
            for v in elems {
                collect_temp_uses_val(v, counts, exec_only, false);
            }
        }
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
        IrOp::SliceRange {
            target,
            start,
            end,
            ..
        } => {
            collect_temp_uses_val(target, counts, exec_only, false);
            if let Some(s) = start {
                collect_temp_uses_val(s, counts, exec_only, false);
            }
            if let Some(e) = end {
                collect_temp_uses_val(e, counts, exec_only, false);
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
        IrOp::BlackBox { val, .. } => {
            collect_temp_uses_val(val, counts, exec_only, false);
        }
    }
}

fn collect_temp_uses_guard(
    guard: &IrGuard,
    counts: &mut HashMap<u32, usize>,
    exec_only: &mut HashMap<u32, usize>,
) {
    match guard {
        IrGuard::Stop { message } => collect_temp_uses_val(message, counts, exec_only, false),
        IrGuard::Break | IrGuard::Skip => {}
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
            IrInstr::AssignVar { val, .. } | IrInstr::FieldAssign { val, .. } => {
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
            IrInstr::Match { target, arms, .. } => {
                collect_temp_uses_val(target, counts, exec_only, false);
                for arm in arms {
                    collect_temp_uses_block(&arm.body, counts, exec_only);
                }
            }
            IrInstr::Each { list, body, .. } => {
                collect_temp_uses_val(list, counts, exec_only, false);
                collect_temp_uses_block(body, counts, exec_only);
            }
            IrInstr::EachFileLine {
                path, guard, body, ..
            } => {
                collect_temp_uses_val(path, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
                collect_temp_uses_block(body, counts, exec_only);
            }
            IrInstr::EachStdinLine { body, .. } => {
                collect_temp_uses_block(body, counts, exec_only);
            }
            IrInstr::Repeat { kind, body, .. } => {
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
            IrInstr::ListGet {
                index,
                default_val,
                guard,
                ..
            } => {
                collect_temp_uses_val(index, counts, exec_only, false);
                if let Some(dv) = default_val {
                    collect_temp_uses_val(dv, counts, exec_only, false);
                }
                if let Some(g) = guard {
                    collect_temp_uses_guard(g, counts, exec_only);
                }
            }
            IrInstr::SplitDestruct {
                text, sep, guard, ..
            } => {
                collect_temp_uses_val(text, counts, exec_only, false);
                collect_temp_uses_val(sep, counts, exec_only, false);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::EachMap { body, .. } | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                collect_temp_uses_block(body, counts, exec_only);
            }
            IrInstr::EachSlice { slice, body, .. } => {
                collect_temp_uses_val(slice, counts, exec_only, false);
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
            IrInstr::ToText { source, .. } => {
                collect_temp_uses_val(source, counts, exec_only, false);
            }
            IrInstr::ToFlag { source, guard, .. } => {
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
            IrInstr::RunExec { args, guard }
            | IrInstr::CaptureExec { args, guard, .. } => {
                collect_temp_uses_val(args, counts, exec_only, true);
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::Env {
                name,
                default_val,
                guard,
                ..
            } => {
                collect_temp_uses_val(name, counts, exec_only, false);
                if let Some(d) = default_val {
                    collect_temp_uses_val(d, counts, exec_only, false);
                }
                collect_temp_uses_guard(guard, counts, exec_only);
            }
            IrInstr::Arg {
                index,
                default_val,
                guard,
                ..
            } => {
                collect_temp_uses_val(index, counts, exec_only, false);
                if let Some(d) = default_val {
                    collect_temp_uses_val(d, counts, exec_only, false);
                }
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
            IrInstr::Assert { cond, .. } => {
                collect_temp_uses_val(cond, counts, exec_only, false);
            }
            IrInstr::AssertEq { actual, expected, .. } => {
                collect_temp_uses_val(actual, counts, exec_only, false);
                collect_temp_uses_val(expected, counts, exec_only, false);
            }
            IrInstr::Break(_) | IrInstr::Continue(_) | IrInstr::Return { val: None, .. } => {}
        }
    }
}

fn find_inline_exec_lists_blocks<'a>(
    blocks: impl Iterator<Item = &'a [IrInstr]>,
) -> HashSet<u32> {
    let mut total_uses = HashMap::new();
    let mut exec_uses = HashMap::new();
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
                IrInstr::Match { arms, .. } => {
                    for arm in arms {
                        scan_make_lists(&arm.body, out);
                    }
                }
                IrInstr::Each { body, .. }
                | IrInstr::EachFileLine { body, .. }
                | IrInstr::EachStdinLine { body, .. }
                | IrInstr::Repeat { body, .. } => {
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
                | IrInstr::RunShell {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::RunExec {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::CaptureExec {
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
                | IrInstr::Extract {
                    guard: IrGuard::Block(b),
                    ..
                } => scan_make_lists(b, out),
                _ => {}
            }
        }
    }
    for b in blocks {
        collect_temp_uses_block(b, &mut total_uses, &mut exec_uses);
        scan_make_lists(b, &mut make_list_temps);
    }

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
                IrInstr::Match { arms, .. } => {
                    for arm in arms {
                        scan(&arm.body, show_uses, interp_temps);
                    }
                }
                IrInstr::Each { body, .. }
                | IrInstr::EachFileLine { body, .. }
                | IrInstr::EachStdinLine { body, .. }
                | IrInstr::Repeat { body, .. } => {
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
                | IrInstr::RunShell {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::RunExec {
                    guard: IrGuard::Block(b),
                    ..
                }
                | IrInstr::CaptureExec {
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

fn find_stack_interp_temps(
    ir: &IrProgram,
    inline_show_interp: &HashSet<u32>,
    shared_globals: &[(String, Type)],
) -> HashSet<u32> {
    let mut candidates = HashSet::new();
    let mut unsafe_temps = HashSet::new();
    let mut unsafe_vars: HashSet<String> =
        shared_globals.iter().map(|(n, _)| n.clone()).collect();
    let mut decl_sources: Vec<(String, u32)> = Vec::new();

    fn scan_stack_guard(
        g: &IrGuard,
        inline_show_interp: &HashSet<u32>,
        candidates: &mut HashSet<u32>,
        unsafe_temps: &mut HashSet<u32>,
        unsafe_vars: &mut HashSet<String>,
        decl_sources: &mut Vec<(String, u32)>,
    ) {
        if let IrGuard::Block(b) = g {
            scan_stack_block(
                b,
                inline_show_interp,
                candidates,
                unsafe_temps,
                unsafe_vars,
                decl_sources,
            );
        }
    }

    fn scan_stack_block(
        instrs: &[IrInstr],
        inline_show_interp: &HashSet<u32>,
        candidates: &mut HashSet<u32>,
        unsafe_temps: &mut HashSet<u32>,
        unsafe_vars: &mut HashSet<String>,
        decl_sources: &mut Vec<(String, u32)>,
    ) {
        for instr in instrs {
            match instr {
                IrInstr::AssignTemp {
                    dst,
                    op: IrOp::Interpolate { parts },
                    ..
                } => {
                    if !inline_show_interp.contains(dst)
                        && interp_static_bound(parts).is_some_and(|b| b <= 63)
                    {
                        candidates.insert(*dst);
                    }
                }
                IrInstr::DeclVar { name, val, .. } => {
                    if let IrValue::Temp(id) = val {
                        decl_sources.push((name.clone(), *id));
                    }
                }
                IrInstr::AssignVar { val: Some(v), .. }
                | IrInstr::FieldAssign { val: Some(v), .. } => {
                    if let IrValue::Temp(id) = v {
                        unsafe_temps.insert(*id);
                    }
                }
                IrInstr::Return { val: Some(v), .. } => match v {
                    IrValue::Temp(id) => {
                        unsafe_temps.insert(*id);
                    }
                    IrValue::Var(n) => {
                        unsafe_vars.insert(n.clone());
                    }
                    _ => {}
                },
                IrInstr::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    scan_stack_block(
                        then_body,
                        inline_show_interp,
                        candidates,
                        unsafe_temps,
                        unsafe_vars,
                        decl_sources,
                    );
                    scan_stack_block(
                        else_body,
                        inline_show_interp,
                        candidates,
                        unsafe_temps,
                        unsafe_vars,
                        decl_sources,
                    );
                }
                IrInstr::Match { arms, .. } => {
                    for arm in arms {
                        scan_stack_block(
                            &arm.body,
                            inline_show_interp,
                            candidates,
                            unsafe_temps,
                            unsafe_vars,
                            decl_sources,
                        );
                    }
                }
                IrInstr::Each { body, .. }
                | IrInstr::EachFileLine { body, .. }
                | IrInstr::EachStdinLine { body, .. }
                | IrInstr::EachMap { body, .. }
                | IrInstr::EachSlice { body, .. }
                | IrInstr::Repeat { body, .. }
                | IrInstr::Defer(body)
                | IrInstr::ErrDefer(body) => {
                    scan_stack_block(
                        body,
                        inline_show_interp,
                        candidates,
                        unsafe_temps,
                        unsafe_vars,
                        decl_sources,
                    );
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
                | IrInstr::SplitDestruct { guard, .. } => {
                    scan_stack_guard(
                        guard,
                        inline_show_interp,
                        candidates,
                        unsafe_temps,
                        unsafe_vars,
                        decl_sources,
                    );
                }
                IrInstr::MapGet { guard: Some(g), .. }
                | IrInstr::ListGet { guard: Some(g), .. } => {
                    scan_stack_guard(
                        g,
                        inline_show_interp,
                        candidates,
                        unsafe_temps,
                        unsafe_vars,
                        decl_sources,
                    );
                }
                _ => {}
            }
        }
    }

    for task in &ir.tasks {
        scan_stack_block(
            &task.body,
            inline_show_interp,
            &mut candidates,
            &mut unsafe_temps,
            &mut unsafe_vars,
            &mut decl_sources,
        );
    }
    scan_stack_block(
        &ir.main,
        inline_show_interp,
        &mut candidates,
        &mut unsafe_temps,
        &mut unsafe_vars,
        &mut decl_sources,
    );

    for (name, temp_id) in decl_sources {
        if unsafe_vars.contains(&name) {
            unsafe_temps.insert(temp_id);
        }
    }
    candidates
        .into_iter()
        .filter(|id| !unsafe_temps.contains(id))
        .collect()
}

fn collect_regex_in_block(
    instrs: &[IrInstr],
    patterns: &mut Vec<String>,
    indices: &mut HashMap<String, usize>,
) {
    fn visit_val(_v: &IrValue) {}
    fn visit_guard(
        g: &IrGuard,
        patterns: &mut Vec<String>,
        indices: &mut HashMap<String, usize>,
    ) {
        if let IrGuard::Block(b) = g {
            collect_regex_in_block(b, patterns, indices);
        }
    }
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp {
                op:
                    IrOp::Binary {
                        op: BinOp::Matches,
                        rhs: IrValue::ConstText(pat),
                        ..
                    },
                ..
            } => {
                if !indices.contains_key(pat) {
                    let idx = patterns.len();
                    patterns.push(pat.clone());
                    indices.insert(pat.clone(), idx);
                }
            }
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                collect_regex_in_block(then_body, patterns, indices);
                collect_regex_in_block(else_body, patterns, indices);
            }
            IrInstr::Match { arms, .. } => {
                for arm in arms {
                    collect_regex_in_block(&arm.body, patterns, indices);
                }
            }
            IrInstr::Each { body, .. }
            | IrInstr::EachMap { body, .. }
            | IrInstr::Repeat { body, .. }
            | IrInstr::Defer(body)
            | IrInstr::ErrDefer(body) => {
                collect_regex_in_block(body, patterns, indices);
            }
            IrInstr::EachFileLine { guard, body, .. } => {
                visit_guard(guard, patterns, indices);
                collect_regex_in_block(body, patterns, indices);
            }
            IrInstr::EachStdinLine { body, .. } => {
                collect_regex_in_block(body, patterns, indices);
            }
            IrInstr::Ask { guard, .. }
            | IrInstr::ToNumber { guard, .. }
            | IrInstr::Read { guard, .. }
            | IrInstr::Write { guard, .. }
            | IrInstr::Capture { guard, .. }
            | IrInstr::RunShell { guard, .. }
            | IrInstr::RunExec { guard, .. }
            | IrInstr::CaptureExec { guard, .. }
            | IrInstr::Env { guard, .. }
            | IrInstr::Arg { guard, .. }
            | IrInstr::Extract { guard, .. }
            | IrInstr::SplitDestruct { guard, .. } => visit_guard(guard, patterns, indices),
            IrInstr::MapGet {
                guard: Some(g), ..
            }
            | IrInstr::ListGet {
                guard: Some(g), ..
            } => visit_guard(g, patterns, indices),
            _ => {
                let _ = visit_val;
            }
        }
    }
}

fn check_ir_val_args(v: &IrValue, u: &mut UsageFlags) {
    match v {
        IrValue::Args => {
            u.uses_cli_args = true;
            u.uses_text_list = true;
        }
        IrValue::ConstEnum { enum_id, .. } => {
            u.used_enums.insert(*enum_id);
        }
        IrValue::EmbeddedAsset { .. } => {
            u.uses_slice = true;
        }
        _ => {}
    }
}

fn check_ir_guard(
    g: &IrGuard,
    inline_exec_lists: &HashSet<u32>,
    inline_show_interp: &HashSet<u32>,
    stack_interp_temps: &HashSet<u32>,
    loop_depth: usize,
    u: &mut UsageFlags,
) {
    match g {
        IrGuard::Stop { message } => check_ir_val_args(message, u),
        IrGuard::Break | IrGuard::Skip => {}
        IrGuard::Block(body) => analyze_block_usage(
            body,
            inline_exec_lists,
            inline_show_interp,
            stack_interp_temps,
            loop_depth,
            u,
        ),
    }
    if matches!(g, IrGuard::Stop { .. }) {
        u.uses_stop = true;
    }
}

fn analyze_block_usage(
    instrs: &[IrInstr],
    inline_exec_lists: &HashSet<u32>,
    inline_show_interp: &HashSet<u32>,
    stack_interp_temps: &HashSet<u32>,
    loop_depth: usize,
    u: &mut UsageFlags,
) {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                if !matches!(op, IrOp::MakeList { .. } if inline_exec_lists.contains(dst)) {
                    mark_list_type(*ty, u);
                }
                match op {
                    IrOp::Value(v) => check_ir_val_args(v, u),
                    IrOp::ResultOk { val: v, .. }
                    | IrOp::ResultErr { val: v, .. }
                    | IrOp::ResultIsOk(v)
                    | IrOp::ResultUnwrap(v)
                    | IrOp::ResultUnwrapErr(v)
                    | IrOp::OptionSome { val: v, .. }
                    | IrOp::OptionIsSome(v)
                    | IrOp::OptionUnwrap(v) => check_ir_val_args(v, u),
                    IrOp::OptionNone { .. } => {}
                    IrOp::EnumDebug { val: v, enum_id } => {
                        u.used_enums.insert(*enum_id);
                        u.used_enum_names.insert(*enum_id);
                        check_ir_val_args(v, u);
                    }
                    IrOp::RecordInit { fields, .. } => {
                        for (_, v) in fields {
                            check_ir_val_args(v, u);
                        }
                    }
                    IrOp::FieldAccess { target, .. } | IrOp::TupleIndex { target, .. } => {
                        check_ir_val_args(target, u);
                    }
                    IrOp::TupleInit { elems, .. } => {
                        for v in elems {
                            check_ir_val_args(v, u);
                        }
                    }
                    IrOp::Unary {
                        op: UnaryOp::Trim,
                        val,
                    } => {
                        u.uses_trim = true;
                        check_ir_val_args(val, u);
                    }
                    IrOp::Unary {
                        op: UnaryOp::Lower,
                        val,
                    } => {
                        u.uses_lower = true;
                        u.uses_slice = true;
                        check_ir_val_args(val, u);
                    }
                    IrOp::Unary {
                        op: UnaryOp::Upper,
                        val,
                    } => {
                        u.uses_upper = true;
                        u.uses_slice = true;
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
                            BinOp::Div | BinOp::Mod => {
                                u.uses_int_math = true;
                                u.uses_stop = true;
                            }
                            BinOp::Shl | BinOp::Shr => {
                                u.uses_int_math = true;
                            }
                            BinOp::Matches => {
                                u.uses_regex = true;
                                if !matches!(rhs, IrValue::ConstText(_)) {
                                    u.uses_regex_dyn = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    IrOp::Interpolate { parts } => {
                        if !inline_show_interp.contains(dst) && !stack_interp_temps.contains(dst) {
                            u.uses_interp = true;
                        }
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
                    IrOp::BlackBox { val, .. } => check_ir_val_args(val, u),
                    IrOp::Call { name, args } => {
                        if name == "byte_at" {
                            u.uses_slice = true;
                        }
                        if matches!(
                            name.as_str(),
                            "buf_writer_new" | "buf_writer_write" | "buf_writer_flush"
                        ) {
                            u.uses_buf_writer = true;
                            u.uses_slice = true;
                        }
                        if matches!(
                            name.as_str(),
                            "wrapping_add"
                                | "wrapping_sub"
                                | "wrapping_mul"
                                | "checked_add"
                                | "checked_sub"
                                | "checked_mul"
                                | "checked_div"
                        ) {
                            u.uses_int_math = true;
                            u.uses_stop = true;
                        }
                        if matches!(
                            name.as_str(),
                            "cmd_run" | "cmd_stream" | "cmd_last_exit" | "cmd_last_stderr" | "which"
                        ) {
                            u.uses_cmd = true;
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Text,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Number,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                        }
                        if matches!(
                            name.as_str(),
                            "path_join"
                                | "path_parent"
                                | "path_filename"
                                | "path_stem"
                                | "path_ext"
                        ) {
                            u.uses_path = true;
                        }
                        if matches!(
                            name.as_str(),
                            "fs_mkdir_all"
                                | "fs_remove"
                                | "fs_remove_all"
                                | "fs_rename"
                                | "fs_stat"
                                | "fs_size"
                                | "fs_mtime"
                                | "fs_is_dir"
                                | "fs_is_file"
                        ) {
                            u.uses_fs = true;
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Unit,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Text,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Number,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                        }
                        if name == "fs_glob" {
                            u.uses_glob = true;
                            u.uses_text_list = true;
                        }
                        if matches!(
                            name.as_str(),
                            "regex_captures" | "regex_replace" | "regex_replace_all"
                        ) {
                            u.uses_regex_ext = true;
                            u.uses_regex = true;
                            u.uses_text_list = true;
                        }
                        if matches!(name.as_str(), "env_get" | "env_set") {
                            u.uses_env_fn = true;
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Text,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Unit,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                        }
                        if name == "read_stdin_line" {
                            u.uses_stdin_line = true;
                            mark_list_type(
                                Type::Result {
                                    ok: chant_core::ast::ScalarType::Text,
                                    err: chant_core::ast::ScalarType::Text,
                                },
                                u,
                            );
                        }
                        if matches!(
                            name.as_str(),
                            "signal_trap" | "signal_interrupted" | "on_signal_check"
                        ) {
                            u.uses_signal = true;
                        }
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
                    IrOp::SliceRange {
                        target,
                        start,
                        end,
                        ..
                    } => {
                        u.uses_slice = true;
                        check_ir_val_args(target, u);
                        if let Some(s) = start {
                            check_ir_val_args(s, u);
                        }
                        if let Some(e) = end {
                            check_ir_val_args(e, u);
                        }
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
                mark_list_type(*ty, u);
                check_ir_val_args(val, u);
            }
            IrInstr::AssignVar {
                ty: Type::Text,
                val,
                ..
            } => {
                if loop_depth > 0 {
                    u.uses_perm_dup = true;
                    u.uses_perm_intern = true;
                }
                if let Some(v) = val {
                    check_ir_val_args(v, u);
                }
            }
            IrInstr::AssignVar { val, .. } | IrInstr::FieldAssign { val, .. } => {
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
                analyze_block_usage(
                    then_body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
                analyze_block_usage(
                    else_body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::Match {
                target,
                target_ty,
                arms,
            } => {
                check_ir_val_args(target, u);
                mark_list_type(*target_ty, u);
                for arm in arms {
                    if let IrMatchPattern::Enum { enum_id, .. } = arm.pattern {
                        u.used_enums.insert(enum_id);
                    }
                    analyze_block_usage(
                        &arm.body,
                        inline_exec_lists,
                        inline_show_interp,
                        stack_interp_temps,
                        loop_depth,
                        u,
                    );
                }
            }
            IrInstr::Each { list, body, .. } => {
                check_ir_val_args(list, u);
                analyze_block_usage(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth + 1,
                    u,
                );
            }
            IrInstr::EachFileLine {
                path, guard, body, ..
            } => {
                u.uses_each_file_line = true;
                u.uses_slice = true;
                check_ir_val_args(path, u);
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
                analyze_block_usage(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth + 1,
                    u,
                );
            }
            IrInstr::EachStdinLine { body, .. } => {
                u.uses_stdin_line = true;
                u.uses_slice = true;
                analyze_block_usage(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth + 1,
                    u,
                );
            }
            IrInstr::Repeat { kind, body, .. } => {
                if let IrRepeatKind::Times(c) = kind {
                    check_ir_val_args(c, u);
                }
                analyze_block_usage(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth + 1,
                    u,
                );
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
                if matches!(val, IrValue::Temp(tid) if inline_show_interp.contains(tid))
                    || matches!(
                        ty,
                        Type::List(_) | Type::MapText | Type::MapNumber | Type::Result { .. }
                    )
                {
                    u.uses_stdio = true;
                }
                if loop_depth > 0 {
                    u.uses_loop_show = true;
                }
                if *ty == Type::Number {
                    if !matches!(val, IrValue::ConstNum(_)) {
                        u.uses_fmt_double = true;
                    }
                } else if matches!((ty, val), (Type::Enum(_), IrValue::ConstEnum { .. })) {
                    // Constant enum print emits static literal directly without enum_names table.
                } else {
                    mark_fmt_for_type(*ty, u);
                }
            }
            IrInstr::Ask { prompt, guard, .. } => {
                u.uses_ask = true;
                check_ir_val_args(prompt, u);
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::ToNumber { source, guard, .. } => {
                u.uses_to_number = true;
                check_ir_val_args(source, u);
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::ToText { source, src_ty, .. } => {
                match src_ty {
                    Type::Number => u.uses_fmt_num = true,
                    Type::Slice => u.uses_slice = true,
                    _ => {}
                }
                check_ir_val_args(source, u);
            }
            IrInstr::ToFlag { source, guard, .. } => {
                u.uses_to_flag = true;
                check_ir_val_args(source, u);
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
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
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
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
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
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
                        if static_shell_free_argv(command).is_some() {
                            u.uses_capture_exec = true;
                        } else {
                            u.uses_capture_text = true;
                        }
                    }
                    ReadMode::Lines => {
                        u.uses_capture_lines = true;
                        u.uses_text_list = true;
                        u.uses_text_list_clear = true;
                    }
                }
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::RunShell {
                command,
                target,
                guard,
            } => {
                if static_shell_free_argv(command).is_some() {
                    if target.is_some() {
                        u.uses_capture_exec = true;
                    } else {
                        u.uses_exec = true;
                    }
                } else {
                    u.uses_run = true;
                    if target.is_some() {
                        u.uses_run_capture = true;
                    }
                }
                check_ir_val_args(command, u);
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::RunExec { args, guard } => {
                u.uses_exec = true;
                let is_inline = matches!(args, IrValue::Temp(id) if inline_exec_lists.contains(id));
                if !is_inline {
                    u.uses_exec_list = true;
                    u.uses_text_list = true;
                    check_ir_val_args(args, u);
                }
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::CaptureExec { args, guard, .. } => {
                u.uses_capture_exec = true;
                let is_inline = matches!(args, IrValue::Temp(id) if inline_exec_lists.contains(id));
                if !is_inline {
                    u.uses_capture_exec_list = true;
                    u.uses_text_list = true;
                    check_ir_val_args(args, u);
                }
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::Env {
                name,
                default_val,
                guard,
                ..
            } => {
                u.uses_env = true;
                check_ir_val_args(name, u);
                if let Some(d) = default_val {
                    check_ir_val_args(d, u);
                }
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::Arg {
                index,
                default_val,
                guard,
                ..
            } => {
                u.uses_cli_args = true;
                u.uses_text_list = true;
                check_ir_val_args(index, u);
                if let Some(d) = default_val {
                    check_ir_val_args(d, u);
                }
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::ListAdd { elem_ty, val, .. } => {
                mark_list_type(Type::List(Some(*elem_ty)), u);
                if loop_depth > 0 && *elem_ty == ElemType::Text {
                    u.uses_perm_intern = true;
                }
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
                if loop_depth > 0 && *val_ty == MapValType::Text {
                    u.uses_perm_intern = true;
                }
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
                        if loop_depth > 0 {
                            u.uses_perm_intern = true;
                        }
                    }
                    MapValType::Number => u.uses_num_map = true,
                }
                check_ir_val_args(key, u);
                if let Some(dv) = default_val {
                    check_ir_val_args(dv, u);
                }
                if let Some(g) = guard {
                    check_ir_guard(
                        g,
                        inline_exec_lists,
                        inline_show_interp,
                        stack_interp_temps,
                        loop_depth,
                        u,
                    );
                }
            }
            IrInstr::ListGet {
                elem_ty,
                index,
                default_val,
                guard,
                ..
            } => {
                match elem_ty {
                    ElemType::Text => {
                        u.uses_text_list = true;
                        u.uses_text_list_get = true;
                        if loop_depth > 0 {
                            u.uses_perm_intern = true;
                        }
                    }
                    ElemType::Number => {
                        u.uses_num_list = true;
                        u.uses_num_list_get = true;
                    }
                    ElemType::Flag => {
                        u.uses_flag_list = true;
                        u.uses_flag_list_get = true;
                    }
                }
                check_ir_val_args(index, u);
                if let Some(dv) = default_val {
                    check_ir_val_args(dv, u);
                }
                if let Some(g) = guard {
                    check_ir_guard(
                        g,
                        inline_exec_lists,
                        inline_show_interp,
                        stack_interp_temps,
                        loop_depth,
                        u,
                    );
                }
            }
            IrInstr::SplitDestruct {
                text, sep, guard, ..
            } => {
                u.uses_split_destruct = true;
                u.uses_slice = true;
                u.uses_perm_dup = true;
                check_ir_val_args(text, u);
                check_ir_val_args(sep, u);
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::EachSlice { slice, body, .. } => {
                u.uses_slice = true;
                check_ir_val_args(slice, u);
                analyze_block_usage(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth + 1,
                    u,
                );
            }
            IrInstr::EachMap { val_ty, body, .. } => {
                match val_ty {
                    MapValType::Text => u.uses_text_map = true,
                    MapValType::Number => u.uses_num_map = true,
                }
                analyze_block_usage(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth + 1,
                    u,
                );
            }
            IrInstr::Extract { source, guard, .. } => {
                u.uses_extract = true;
                u.uses_text_map = true;
                u.uses_text_map_clear = true;
                check_ir_val_args(source, u);
                check_ir_guard(
                    guard,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::CallTask { name, args } => {
                if name == "arena_trim" {
                    u.uses_arena_trim = true;
                }
                if matches!(name.as_str(), "signal_trap" | "on_signal_check") {
                    u.uses_signal = true;
                }
                if matches!(
                    name.as_str(),
                    "fs_mkdir_all" | "fs_remove" | "fs_remove_all" | "fs_rename"
                ) {
                    u.uses_fs = true;
                }
                if name == "env_set" {
                    u.uses_env_fn = true;
                }
                if matches!(name.as_str(), "cmd_run" | "cmd_stream") {
                    u.uses_cmd = true;
                }
                for a in args {
                    check_ir_val_args(a, u);
                }
            }
            IrInstr::Return { val: Some(v), ty } => {
                if *ty == Some(Type::Text) {
                    u.uses_perm_dup = true;
                    u.uses_perm_intern = true;
                }
                check_ir_val_args(v, u);
            }
            IrInstr::Assert { cond, .. } => {
                check_ir_val_args(cond, u);
            }
            IrInstr::AssertEq { actual, expected, .. } => {
                check_ir_val_args(actual, u);
                check_ir_val_args(expected, u);
            }
            IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                analyze_block_usage(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                    loop_depth,
                    u,
                );
            }
            IrInstr::Break(_) | IrInstr::Continue(_) | IrInstr::Return { val: None, .. } => {}
        }
    }
}

fn analyze_usage(
    ir: &IrProgram,
    inline_exec_lists: &HashSet<u32>,
    inline_show_interp: &HashSet<u32>,
    stack_interp_temps: &HashSet<u32>,
) -> UsageFlags {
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
        analyze_block_usage(
            &task.body,
            inline_exec_lists,
            inline_show_interp,
            stack_interp_temps,
            0,
            &mut u,
        );
    }
    analyze_block_usage(
        &ir.main,
        inline_exec_lists,
        inline_show_interp,
        stack_interp_temps,
        0,
        &mut u,
    );
    if u.needs_arena() {
        u.uses_stop = true;
    }
    u
}

fn block_allocates_in_arena(
    instrs: &[IrInstr],
    inline_exec_lists: &HashSet<u32>,
    inline_show_interp: &HashSet<u32>,
    stack_interp_temps: &HashSet<u32>,
) -> bool {
    for instr in instrs {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                if matches!(op, IrOp::MakeList { .. }) && !inline_exec_lists.contains(dst) {
                    return true;
                }
                if matches!(op, IrOp::Interpolate { .. })
                    && !inline_show_interp.contains(dst)
                    && !stack_interp_temps.contains(dst)
                {
                    return true;
                }
                if matches!(
                    op,
                    IrOp::MakeMap(_)
                        | IrOp::Split { .. }
                        | IrOp::Join { .. }
                        | IrOp::Replace { .. }
                        | IrOp::FilesIn(_)
                        | IrOp::Unary {
                            op: UnaryOp::Trim | UnaryOp::Lower | UnaryOp::Upper,
                            ..
                        }
                ) {
                    return true;
                }
                if matches!(op, IrOp::Call { .. }) && *ty == Type::Text {
                    return true;
                }
            }
            IrInstr::Read { .. }
            | IrInstr::Capture { .. }
            | IrInstr::CaptureExec { .. }
            | IrInstr::Write { .. }
            | IrInstr::RunShell { .. }
            | IrInstr::RunExec { .. }
            | IrInstr::Env { .. }
            | IrInstr::Ask { .. }
            | IrInstr::Extract { .. }
            | IrInstr::SplitDestruct { .. }
            | IrInstr::ListAdd { .. }
            | IrInstr::MapSet { .. } => return true,
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                if block_allocates_in_arena(
                    then_body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                ) || block_allocates_in_arena(
                    else_body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                ) {
                    return true;
                }
            }
            IrInstr::Match { arms, .. } => {
                if arms.iter().any(|arm| {
                    block_allocates_in_arena(
                        &arm.body,
                        inline_exec_lists,
                        inline_show_interp,
                        stack_interp_temps,
                    )
                }) {
                    return true;
                }
            }
            IrInstr::Each { body, .. }
            | IrInstr::EachFileLine { body, .. }
            | IrInstr::EachStdinLine { body, .. }
            | IrInstr::EachMap { body, .. }
            | IrInstr::Repeat { body, .. } => {
                if block_allocates_in_arena(
                    body,
                    inline_exec_lists,
                    inline_show_interp,
                    stack_interp_temps,
                ) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn lookup_decl_depth(
    declared_vars: &[HashMap<String, (String, Type, usize)>],
    name: &str,
) -> Option<(Type, usize)> {
    for scope in declared_vars.iter().rev() {
        if let Some((_, ty, d)) = scope.get(name) {
            return Some((*ty, *d));
        }
    }
    None
}

fn mutates_enclosing_loop_state(
    instrs: &[IrInstr],
    cur_loop_depth: usize,
    declared_vars: &[HashMap<String, (String, Type, usize)>],
) -> bool {
    let check_target = |name: &str, is_text_or_container: bool| -> bool {
        if !is_text_or_container {
            return false;
        }
        if let Some((_, d)) = lookup_decl_depth(declared_vars, name) {
            d > 0 && d <= cur_loop_depth
        } else {
            false
        }
    };
    let check_guard = |g: &IrGuard| -> bool {
        if let IrGuard::Block(b) = g {
            mutates_enclosing_loop_state(b, cur_loop_depth, declared_vars)
        } else {
            false
        }
    };
    for instr in instrs {
        match instr {
            IrInstr::ListAdd { list, .. } | IrInstr::ListRemove { list, .. } => {
                if check_target(list, true) {
                    return true;
                }
            }
            IrInstr::MapSet { map, .. } | IrInstr::MapRemove { map, .. } => {
                if check_target(map, true) {
                    return true;
                }
            }
            IrInstr::AssignVar { name, ty, .. } => {
                if matches!(ty, Type::List(_) | Type::MapText | Type::MapNumber) {
                    if let Some((_, d)) = lookup_decl_depth(declared_vars, name) {
                        if d <= cur_loop_depth {
                            return true;
                        }
                    }
                } else if *ty == Type::Text && check_target(name, true) {
                    return true;
                }
            }
            IrInstr::Read {
                target,
                target_is_decl: false,
                mode,
                guard,
                ..
            } => {
                if check_target(target, *mode == ReadMode::Text) || check_guard(guard) {
                    return true;
                }
            }
            IrInstr::Capture {
                target,
                target_is_decl: false,
                mode,
                guard,
                ..
            } => {
                if check_target(target, *mode == ReadMode::Text) || check_guard(guard) {
                    return true;
                }
            }
            IrInstr::CaptureExec {
                target,
                target_is_decl: false,
                guard,
                ..
            }
            | IrInstr::Env {
                target,
                target_is_decl: false,
                guard,
                ..
            }
            | IrInstr::Arg {
                target,
                target_is_decl: false,
                guard,
                ..
            }
            | IrInstr::Ask {
                target,
                target_is_decl: false,
                guard,
                ..
            } => {
                if check_target(target, true) || check_guard(guard) {
                    return true;
                }
            }
            IrInstr::Extract {
                target,
                target_is_decl: false,
                guard,
                ..
            } => {
                if check_target(target, true) || check_guard(guard) {
                    return true;
                }
            }
            IrInstr::MapGet {
                target,
                val_ty,
                target_is_decl: false,
                guard,
                ..
            } => {
                if check_target(target, *val_ty == MapValType::Text)
                    || guard.as_ref().is_some_and(&check_guard)
                {
                    return true;
                }
            }
            IrInstr::ListGet {
                target,
                elem_ty,
                target_is_decl: false,
                guard,
                ..
            } => {
                if check_target(target, *elem_ty == ElemType::Text)
                    || guard.as_ref().is_some_and(&check_guard)
                {
                    return true;
                }
            }
            IrInstr::SplitDestruct { targets, guard, .. } => {
                for (t, is_decl) in targets {
                    if !*is_decl && check_target(t, true) {
                        return true;
                    }
                }
                if check_guard(guard) {
                    return true;
                }
            }
            IrInstr::RunShell {
                target: Some((t, false)),
                guard,
                ..
            } => {
                if check_target(t, true) || check_guard(guard) {
                    return true;
                }
            }
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                if mutates_enclosing_loop_state(then_body, cur_loop_depth, declared_vars)
                    || mutates_enclosing_loop_state(else_body, cur_loop_depth, declared_vars)
                {
                    return true;
                }
            }
            IrInstr::Match { arms, .. } => {
                if arms
                    .iter()
                    .any(|arm| mutates_enclosing_loop_state(&arm.body, cur_loop_depth, declared_vars))
                {
                    return true;
                }
            }
            IrInstr::Each { body, .. }
            | IrInstr::EachFileLine { body, .. }
            | IrInstr::EachStdinLine { body, .. }
            | IrInstr::EachMap { body, .. }
            | IrInstr::Repeat { body, .. } => {
                if mutates_enclosing_loop_state(body, cur_loop_depth, declared_vars) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

#[derive(Clone)]
struct LoopTarget {
    user_label: Option<String>,
    brk_c: Option<String>,
    cont_c: Option<String>,
    brk_stream_len: usize,
    cont_stream_len: usize,
    loop_marks_len: usize,
    defer_len: usize,
}

struct CEmitter {
    enums: Vec<EnumDef>,
    records: Vec<chant_core::ast::RecordDef>,
    tuples: Vec<Vec<Type>>,
    task_param_types: HashMap<String, Vec<Type>>,
    usage: UsageFlags,
    inline_exec_lists: HashSet<u32>,
    inline_show_interp: HashSet<u32>,
    stack_interp_temps: HashSet<u32>,
    deferred_make_lists: HashMap<u32, Vec<IrValue>>,
    deferred_interp: HashMap<u32, Vec<IrInterpPart>>,
    temp_total_uses: HashMap<u32, usize>,
    inlined_exprs: HashMap<u32, String>,
    regex_patterns: Vec<String>,
    regex_indices: HashMap<String, usize>,
    interned_strs: HashMap<String, usize>,
    out: String,
    declared_vars: Vec<HashMap<String, (String, Type, usize)>>,
    dyn_text_vars: HashSet<String>,
    slice_vars: Vec<HashSet<String>>,
    slice_temps: HashSet<u32>,
    cstr_lens: Vec<HashMap<String, String>>,
    immutable_vars: Vec<HashSet<String>>,
    mut_param_vars: HashSet<String>,
    global_vars: HashSet<String>,
    temp_types: HashMap<u32, Type>,
    tmp_counter: usize,
    loop_depth: usize,
    active_stream_cleanups: Vec<String>,
    active_loop_marks: Vec<String>,
    active_loop_breaks: Vec<(Option<String>, usize)>,
    active_loop_targets: Vec<LoopTarget>,
    active_defers: Vec<(bool, Vec<IrInstr>)>,
    switch_depth: usize,
    in_task_fn: bool,
    current_test_name: Option<String>,
    task_param_zst: HashMap<String, Vec<bool>>,
    current_tail_task: Option<(String, Vec<(String, Type)>)>,
    emit_line_directives: bool,
    source_filename: String,
    readable_comments: bool,
    task_lines: HashMap<String, u32>,
    multi_tu: bool,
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
                | IrOp::FilesIn(v)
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
                | IrOp::OptionUnwrap(v) => collect_vars_in_val(v, out),
                IrOp::OptionNone { .. } => {}
                IrOp::RecordInit { fields, .. } => {
                    for (_, v) in fields {
                        collect_vars_in_val(v, out);
                    }
                }
                IrOp::TupleInit { elems, .. } => {
                    for v in elems {
                        collect_vars_in_val(v, out);
                    }
                }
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
                IrOp::SliceRange {
                    target,
                    start,
                    end,
                    ..
                } => {
                    collect_vars_in_val(target, out);
                    if let Some(s) = start {
                        collect_vars_in_val(s, out);
                    }
                    if let Some(e) = end {
                        collect_vars_in_val(e, out);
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
                IrOp::BlackBox { val, .. } => collect_vars_in_val(val, out),
            },
            IrInstr::DeclVar { val, .. } => collect_vars_in_val(val, out),
            IrInstr::AssignVar { val: Some(v), .. }
            | IrInstr::FieldAssign { val: Some(v), .. }
            | IrInstr::Return { val: Some(v), .. } => {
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
            IrInstr::Match { target, arms, .. } => {
                collect_vars_in_val(target, out);
                for arm in arms {
                    collect_vars_in_block(&arm.body, out);
                }
            }
            IrInstr::Each { list, body, .. } => {
                collect_vars_in_val(list, out);
                collect_vars_in_block(body, out);
            }
            IrInstr::EachFileLine { path, body, .. } => {
                collect_vars_in_val(path, out);
                collect_vars_in_block(body, out);
            }
            IrInstr::EachStdinLine { body, .. } => {
                collect_vars_in_block(body, out);
            }
            IrInstr::Repeat { kind, body, .. } => {
                if let IrRepeatKind::Times(c) = kind {
                    collect_vars_in_val(c, out);
                }
                collect_vars_in_block(body, out);
            }
            IrInstr::EachMap { map, body, .. } => {
                out.insert(map.clone());
                collect_vars_in_block(body, out);
            }
            IrInstr::EachSlice { slice, body, .. } => {
                collect_vars_in_val(slice, out);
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
            IrInstr::ListGet {
                list,
                index,
                default_val,
                guard,
                ..
            } => {
                out.insert(list.clone());
                collect_vars_in_val(index, out);
                if let Some(d) = default_val {
                    collect_vars_in_val(d, out);
                }
                if let Some(IrGuard::Block(b)) = guard {
                    collect_vars_in_block(b, out);
                }
            }
            IrInstr::SplitDestruct {
                text, sep, guard, ..
            } => {
                collect_vars_in_val(text, out);
                collect_vars_in_val(sep, out);
                if let IrGuard::Block(b) = guard {
                    collect_vars_in_block(b, out);
                }
            }
            IrInstr::Arg {
                index,
                default_val,
                guard,
                ..
            } => {
                collect_vars_in_val(index, out);
                if let Some(d) = default_val {
                    collect_vars_in_val(d, out);
                }
                if let IrGuard::Block(b) = guard {
                    collect_vars_in_block(b, out);
                }
            }
            IrInstr::Env {
                name,
                default_val,
                guard,
                ..
            } => {
                collect_vars_in_val(name, out);
                if let Some(d) = default_val {
                    collect_vars_in_val(d, out);
                }
                if let IrGuard::Block(b) = guard {
                    collect_vars_in_block(b, out);
                }
            }
            IrInstr::CallTask { args, .. } => {
                for a in args {
                    collect_vars_in_val(a, out);
                }
            }
            IrInstr::Assert { cond, .. } => {
                collect_vars_in_val(cond, out);
            }
            IrInstr::AssertEq { actual, expected, .. } => {
                collect_vars_in_val(actual, out);
                collect_vars_in_val(expected, out);
            }
            _ => {}
        }
    }
}

fn find_shared_globals(ir: &IrProgram, include_tests: bool) -> Vec<(String, Type)> {
    if ir.tasks.is_empty() && (!include_tests || ir.tests.is_empty()) {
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
    if include_tests {
        for test in &ir.tests {
            let mut refs = HashSet::new();
            collect_vars_in_block(&test.body, &mut refs);
            for instr in &test.body {
                if let IrInstr::DeclVar { name, .. } = instr {
                    refs.remove(name);
                }
            }
            task_refs.extend(refs);
        }
    }
    // Transitively include global constants referenced by shared globals' initializers.
    let mut temp_vars: HashMap<u32, HashSet<String>> = HashMap::new();
    for instr in &ir.main {
        if let IrInstr::AssignTemp { dst, op, .. } = instr {
            let mut vs = HashSet::new();
            match op {
                IrOp::Value(v)
                | IrOp::Unary { val: v, .. }
                | IrOp::IsEmpty { val: v, .. }
                | IrOp::IsNotEmpty { val: v, .. }
                | IrOp::CountOf { val: v, .. }
                | IrOp::Exists(v)
                | IrOp::NotExists(v)
                | IrOp::FilesIn(v)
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
                | IrOp::OptionUnwrap(v) => collect_vars_in_val(v, &mut vs),
                IrOp::OptionNone { .. } => {}
                IrOp::RecordInit { fields, .. } => {
                    for (_, v) in fields {
                        collect_vars_in_val(v, &mut vs);
                    }
                }
                IrOp::TupleInit { elems, .. } => {
                    for v in elems {
                        collect_vars_in_val(v, &mut vs);
                    }
                }
                IrOp::Binary { lhs, rhs, .. }
                | IrOp::Split { text: lhs, sep: rhs }
                | IrOp::Join { list: lhs, sep: rhs } => {
                    collect_vars_in_val(lhs, &mut vs);
                    collect_vars_in_val(rhs, &mut vs);
                }
                _ => {}
            }
            temp_vars.insert(*dst, vs);
        }
    }
    for instr in ir.main.iter().rev() {
        if let IrInstr::DeclVar {
            name,
            mutable: false,
            val,
            ..
        } = instr
        {
            if task_refs.contains(name) {
                match val {
                    IrValue::Var(v) => {
                        task_refs.insert(v.clone());
                    }
                    IrValue::Temp(tid) => {
                        if let Some(vs) = temp_vars.get(tid) {
                            task_refs.extend(vs.iter().cloned());
                        }
                    }
                    _ => {}
                }
            }
        }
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

/// Extracts top-level pure constant initializers needed by `shared_globals` during `chant test`.
fn extract_shared_global_inits(
    main: &[IrInstr],
    shared_globals: &[(String, Type)],
) -> Vec<IrInstr> {
    if shared_globals.is_empty() {
        return Vec::new();
    }
    let global_set: HashSet<&str> = shared_globals.iter().map(|(n, _)| n.as_str()).collect();
    let mut needed_temps = HashSet::new();
    for instr in main {
        if let IrInstr::DeclVar {
            name,
            mutable: false,
            val: IrValue::Temp(id),
            ..
        } = instr
        {
            if global_set.contains(name.as_str()) {
                needed_temps.insert(*id);
            }
        }
    }
    main.iter()
        .filter(|instr| match instr {
            IrInstr::DeclVar {
                name,
                mutable: false,
                ..
            } => global_set.contains(name.as_str()),
            IrInstr::AssignTemp { dst, .. } => needed_temps.contains(dst),
            _ => false,
        })
        .cloned()
        .collect()
}

/// Options controlling C codegen debuggability and human-readability.
#[derive(Debug, Clone, Default)]
pub struct EmitCOptions {
    pub emit_line_directives: bool,
    pub source_filename: Option<String>,
    pub readable_comments: bool,
    pub task_lines: HashMap<String, u32>,
}

/// Stage 4 of the staged lowering pipeline:
/// compiles a validated Chant AST through Stages 2–3 (IR lowering & optimization) into
/// minimal C99 source with ZST elimination, auto-shrunk enum tags, string interning,
/// jump-table `switch` lowering, and tail-call `goto` lowering (when no `defer`s are active).
pub fn emit_c(checked: &CheckedProgram<'_>) -> String {
    let ir = chant_core::compile_to_ir(checked);
    emit_c_from_ir(&ir)
}

/// Compiles a validated Chant AST to C99 with explicit debuggability/readability options (`#line`, comments).
pub fn emit_c_with_options(checked: &CheckedProgram<'_>, opts: &EmitCOptions) -> String {
    let mut full_opts = opts.clone();
    if full_opts.emit_line_directives && full_opts.task_lines.is_empty() {
        for &sid in &checked.program.root {
            if let chant_core::ast::StmtKind::Task { name, name_span, .. } =
                &checked.program.stmt(sid).kind
            {
                full_opts.task_lines.insert((*name).to_string(), name_span.line);
            }
        }
    }
    let ir = chant_core::compile_to_ir(checked);
    emit_c_internal(&ir, false, false, &full_opts)
}

/// Compiles all embedded `test "..."` blocks into a standalone C99 test-runner executable.
pub fn emit_c_tests(checked: &CheckedProgram<'_>) -> String {
    let ir = chant_core::compile_to_ir(checked);
    emit_c_tests_from_ir(&ir)
}

/// Compiles embedded `test "..."` blocks matching `filter` into a standalone C99 test-runner executable.
pub fn emit_c_tests_filtered(checked: &CheckedProgram<'_>, filter: Option<&str>) -> String {
    let mut ir = chant_core::compile_to_ir(checked);
    if let Some(sub) = filter {
        ir.tests.retain(|t| t.name.contains(sub));
    }
    emit_c_internal(&ir, true, false, &EmitCOptions::default())
}

/// Compiles embedded `bench "..."` blocks matching `filter` into a standalone C99 benchmark runner.
pub fn emit_c_benches(checked: &CheckedProgram<'_>, filter: Option<&str>) -> String {
    let mut ir = chant_core::compile_to_ir(checked);
    if let Some(sub) = filter {
        ir.benches.retain(|b| b.name.contains(sub));
    }
    emit_c_internal(&ir, false, true, &EmitCOptions::default())
}

/// Separate-compilation C units for incremental multi-module builds.
pub struct ModuleCUnits {
    pub header: String,
    pub units: Vec<(usize, String)>,
}

/// Emits a shared internal header (`chant_shared.h`) and one `.c` unit per module.
pub fn emit_c_modules_from_ir(
    ir: &IrProgram,
    opts: &EmitCOptions,
    module_count: usize,
    task_modules: &HashMap<String, usize>,
) -> ModuleCUnits {
    let reachable = chant_core::ir_opt::reachable_task_names(ir, false);
    let filtered_ir;
    let ir: &IrProgram = if reachable.len() < ir.tasks.len() {
        filtered_ir = IrProgram {
            enums: ir.enums.clone(),
            records: ir.records.clone(),
            tuples: ir.tuples.clone(),
            embedded_assets: ir.embedded_assets.clone(),
            tasks: ir
                .tasks
                .iter()
                .filter(|t| reachable.contains(&t.name))
                .cloned()
                .collect(),
            tests: Vec::new(),
            benches: Vec::new(),
            main: ir.main.clone(),
            folded_constants: ir.folded_constants,
            eliminated_instrs: ir.eliminated_instrs,
        };
        &filtered_ir
    } else {
        ir
    };
    let shared_globals = find_shared_globals(ir, false);
    let main_slice: &[IrInstr] = &ir.main;
    let inline_exec_lists = find_inline_exec_lists_blocks(
        ir.tasks
            .iter()
            .map(|t| t.body.as_slice())
            .chain(std::iter::once(main_slice)),
    );
    let inline_show_interp = find_inline_show_interps(ir);
    let stack_interp_temps = find_stack_interp_temps(ir, &inline_show_interp, &shared_globals);
    let mut temp_total_uses = HashMap::new();
    let mut dummy_exec = HashMap::new();
    for task in &ir.tasks {
        collect_temp_uses_block(&task.body, &mut temp_total_uses, &mut dummy_exec);
    }
    collect_temp_uses_block(main_slice, &mut temp_total_uses, &mut dummy_exec);
    let usage = analyze_usage(ir, &inline_exec_lists, &inline_show_interp, &stack_interp_temps);

    let mut regex_patterns = Vec::new();
    let mut regex_indices = HashMap::new();
    for task in &ir.tasks {
        collect_regex_in_block(&task.body, &mut regex_patterns, &mut regex_indices);
    }
    collect_regex_in_block(main_slice, &mut regex_patterns, &mut regex_indices);

    let task_param_types: HashMap<String, Vec<Type>> = ir
        .tasks
        .iter()
        .map(|t| (t.name.clone(), t.params.iter().map(|(_, ty)| *ty).collect()))
        .collect();
    let mut str_counts: HashMap<String, usize> = HashMap::new();
    for task in &ir.tasks {
        count_const_strs_block(&task.body, &mut str_counts);
    }
    count_const_strs_block(main_slice, &mut str_counts);
    let mut interned_str_list: Vec<String> = str_counts
        .into_iter()
        .filter(|(s, c)| *c >= 2 && !s.is_empty() && !s.contains('\0'))
        .map(|(s, _)| s)
        .collect();
    interned_str_list.sort();
    let interned_strs: HashMap<String, usize> = interned_str_list
        .iter()
        .enumerate()
        .map(|(i, s)| (s.clone(), i))
        .collect();

    let mut emitter = CEmitter {
        enums: ir.enums.clone(),
        records: ir.records.clone(),
        tuples: ir.tuples.clone(),
        task_param_types,
        usage,
        inline_exec_lists,
        inline_show_interp,
        stack_interp_temps,
        deferred_make_lists: HashMap::new(),
        deferred_interp: HashMap::new(),
        temp_total_uses,
        inlined_exprs: HashMap::new(),
        regex_patterns,
        regex_indices,
        interned_strs,
        task_param_zst: ir
            .tasks
            .iter()
            .map(|t| (t.name.clone(), t.params.iter().map(|(_, ty)| ty.is_zst()).collect()))
            .collect(),
        current_tail_task: None,
        out: String::with_capacity(4096),
        declared_vars: vec![HashMap::new()],
        dyn_text_vars: HashSet::new(),
        slice_vars: vec![HashSet::new()],
        slice_temps: HashSet::new(),
        cstr_lens: vec![HashMap::new()],
        immutable_vars: vec![HashSet::new()],
        mut_param_vars: HashSet::new(),
        global_vars: HashSet::new(),
        temp_types: HashMap::new(),
        tmp_counter: 0,
        loop_depth: 0,
        active_stream_cleanups: Vec::new(),
        active_loop_marks: Vec::new(),
        active_loop_breaks: Vec::new(),
        active_loop_targets: Vec::new(),
        active_defers: Vec::new(),
        switch_depth: 0,
        in_task_fn: false,
        current_test_name: None,
        emit_line_directives: opts.emit_line_directives,
        source_filename: opts
            .source_filename
            .clone()
            .unwrap_or_else(|| "input.chs".to_string()),
        readable_comments: opts.readable_comments,
        task_lines: opts.task_lines.clone(),
        multi_tu: true,
    };

    emitter.out.push_str("#ifndef CHANT_SHARED_H\n#define CHANT_SHARED_H\n\n");
    emitter.emit_prelude();

    for (id, s) in interned_str_list.iter().enumerate() {
        let _ = writeln!(
            emitter.out,
            "CHANT_UNUSED static const char __chant_str_{id}[] = \"{}\";",
            escape_c_str(s)
        );
    }
    for (id, bytes) in ir.embedded_assets.iter().enumerate() {
        let _ = write!(emitter.out, "CHANT_UNUSED static const unsigned char _chant_asset_{id}[] = {{ ");
        for b in bytes {
            let _ = write!(emitter.out, "{b}, ");
        }
        emitter.out.push_str("0 };\n");
    }
    if !emitter.usage.used_enums.is_empty() {
        for (eid, def) in ir.enums.iter().enumerate() {
            if !emitter.usage.used_enums.contains(&(eid as u16)) {
                continue;
            }
            let tag_ty = if def.variants.len() <= 256 {
                "uint8_t"
            } else if def.variants.len() <= 65536 {
                "uint16_t"
            } else {
                "uint32_t"
            };
            let _ = writeln!(emitter.out, "typedef {tag_ty} chant_enum_{};", def.name);
            let _ = writeln!(emitter.out, "enum {{");
            for (vid, vname) in def.variants.iter().enumerate() {
                let comma = if vid + 1 < def.variants.len() { "," } else { "" };
                let _ = writeln!(emitter.out, "    CHANT_ENUM_{}_{vname} = {vid}{comma}", def.name);
            }
            let _ = writeln!(emitter.out, "}};");
            if emitter.usage.used_enum_names.contains(&(eid as u16)) {
                let lits: Vec<String> = def
                    .variants
                    .iter()
                    .map(|v| format!("\"{}\"", escape_c_str(v)))
                    .collect();
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static const char * const chant_enum_names_{}[] = {{ {} }};",
                    def.name,
                    lits.join(", ")
                );
            }
        }
    }

    for (g_name, g_ty) in &shared_globals {
        let c_name = format!("v_{g_name}");
        emitter.declared_vars[0].insert(g_name.clone(), (c_name.clone(), *g_ty, 0));
        emitter.immutable_vars[0].insert(g_name.clone());
        emitter.global_vars.insert(g_name.clone());
        let ty_str = c_value_type(*g_ty, &ir.enums, &ir.records, &ir.tuples);
        if *g_ty == Type::Unit {
            continue;
        }
        let _ = writeln!(emitter.out, "extern {ty_str} {c_name};");
    }

    for task in &ir.tasks {
        let sig = c_task_signature(task, &ir.enums, &ir.records, &ir.tuples);
        let _ = writeln!(emitter.out, "{sig};");
    }
    emitter.out.push_str("\n#endif /* CHANT_SHARED_H */\n");
    let header = std::mem::take(&mut emitter.out);

    let entry_idx = module_count.saturating_sub(1);
    let mut units = Vec::with_capacity(module_count);
    for m_idx in 0..module_count {
        emitter.out.clear();
        emitter.out.push_str("#include \"chant_shared.h\"\n\n");
        let mut has_content = m_idx == entry_idx;
        for task in &ir.tasks {
            let t_mod = task_modules.get(&task.name).copied().unwrap_or(entry_idx);
            if t_mod == m_idx {
                emitter.emit_task(task);
                has_content = true;
            }
        }
        if m_idx == entry_idx {
            if emitter.usage.uses_cli_args {
                emitter.out.push_str("ChantTextList chant_cli_args = NULL;\n");
            }
            emitter.out.push_str("#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)\nsize_t chant_recursion_depth = 0;\n#endif\n");
            for (g_name, g_ty) in &shared_globals {
                let c_name = format!("v_{g_name}");
                match g_ty {
                    Type::Text => {
                        let _ = writeln!(emitter.out, "const char *{c_name} = \"\";");
                    }
                    Type::Number => {
                        let _ = writeln!(emitter.out, "double {c_name} = 0.0;");
                    }
                    Type::Flag => {
                        let _ = writeln!(emitter.out, "bool {c_name} = false;");
                    }
                    Type::List(elem_opt) => {
                        let c_ty = c_list_type(elem_opt.unwrap_or(ElemType::Text));
                        let _ = writeln!(emitter.out, "{c_ty} {c_name} = NULL;");
                    }
                    Type::MapText => {
                        let _ = writeln!(emitter.out, "ChantTextMap {c_name} = NULL;");
                    }
                    Type::MapNumber => {
                        let _ = writeln!(emitter.out, "ChantNumMap {c_name} = NULL;");
                    }
                    Type::Enum(eid) => {
                        let ename = &ir.enums[*eid as usize].name;
                        let first_var = &ir.enums[*eid as usize].variants[0];
                        let _ = writeln!(
                            emitter.out,
                            "chant_enum_{ename} {c_name} = CHANT_ENUM_{ename}_{first_var};"
                        );
                    }
                    Type::Record(rid) => {
                        let rname = &ir.records[*rid as usize].name;
                        let _ = writeln!(emitter.out, "chant_rec_{rname} {c_name} = {{ 0 }};");
                    }
                    Type::Tuple(tid) => {
                        let tname = c_tuple_name(*tid, &ir.tuples);
                        let _ = writeln!(emitter.out, "{tname} {c_name} = {{ 0 }};");
                    }
                    Type::Option(inner) => {
                        let o_ty = c_option_typedef_name(*inner);
                        let _ = writeln!(emitter.out, "{o_ty} {c_name} = {{ false, 0 }};");
                    }
                    Type::Slice => {
                        let _ = writeln!(emitter.out, "ChantSlice {c_name} = {{ \"\", 0u }};");
                    }
                    Type::Result { ok, err } => {
                        let r_ty = c_result_typedef_name(*ok, *err, &ir.enums);
                        let _ = writeln!(emitter.out, "{r_ty} {c_name} = {{ false, {{ 0 }} }};");
                    }
                    Type::Unit => {}
                }
            }
            emitter.dyn_text_vars.clear();
            if emitter.usage.uses_cli_args {
                emitter.out.push_str("int main(int argc, char **argv) {\n");
                emitter.out.push_str("    chant_cli_args = chant_text_list_new(true);\n");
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
            if emitter.usage.uses_stdio {
                emitter.out.push_str("    setvbuf(stdout, NULL, _IONBF, 0);\n");
            }
            if emitter.usage.uses_loop_show {
                emitter.out.push_str(
                    "    if (!isatty(STDOUT_FILENO)) setvbuf(stdout, NULL, _IOFBF, 16384);\n",
                );
            }
            emitter.emit_block(&ir.main, 1);
            emitter.emit_defers(1);
            emitter
                .out
                .push_str("#ifdef CHANT_TRACE_MEM\n    chant_trace_mem_report();\n#endif\n");
            emitter.out.push_str("    return 0;\n}\n");
        }
        if has_content {
            units.push((m_idx, std::mem::take(&mut emitter.out)));
        }
    }

    ModuleCUnits { header, units }
}

/// Emits minimal dependency-free C99 source directly from a Chant IR program.
pub fn emit_c_from_ir(ir: &IrProgram) -> String {
    emit_c_internal(ir, false, false, &EmitCOptions::default())
}

/// Emits C99 source directly from a Chant IR program with explicit debuggability/readability options.
pub fn emit_c_from_ir_with_options(ir: &IrProgram, opts: &EmitCOptions) -> String {
    emit_c_internal(ir, false, false, opts)
}

/// Emits a standalone C99 test-runner source directly from a Chant IR program.
pub fn emit_c_tests_from_ir(ir: &IrProgram) -> String {
    emit_c_internal(ir, true, false, &EmitCOptions::default())
}

fn emit_c_internal(ir: &IrProgram, test_mode: bool, bench_mode: bool, opts: &EmitCOptions) -> String {
    let reachable = chant_core::ir_opt::reachable_task_names(ir, test_mode || bench_mode);
    let filtered_ir;
    let ir: &IrProgram = if !bench_mode && reachable.len() < ir.tasks.len() {
        filtered_ir = IrProgram {
            enums: ir.enums.clone(),
            records: ir.records.clone(),
            tuples: ir.tuples.clone(),
            embedded_assets: ir.embedded_assets.clone(),
            tasks: ir
                .tasks
                .iter()
                .filter(|t| reachable.contains(&t.name))
                .cloned()
                .collect(),
            tests: if test_mode {
                ir.tests.clone()
            } else {
                Vec::new()
            },
            benches: Vec::new(),
            main: ir.main.clone(),
            folded_constants: ir.folded_constants,
            eliminated_instrs: ir.eliminated_instrs,
        };
        &filtered_ir
    } else {
        ir
    };
    let shared_globals = find_shared_globals(ir, test_mode);
    let main_for_emit: Vec<IrInstr> = if test_mode {
        extract_shared_global_inits(&ir.main, &shared_globals)
    } else {
        Vec::new()
    };
    let main_slice: &[IrInstr] = if test_mode {
        &main_for_emit
    } else {
        &ir.main
    };

    let inline_exec_lists = {
        let iter = ir
            .tasks
            .iter()
            .map(|t| t.body.as_slice())
            .chain(std::iter::once(main_slice))
            .chain(
                if test_mode {
                    ir.tests.iter().map(|t| t.body.as_slice()).collect::<Vec<_>>()
                } else {
                    Vec::new()
                }
                .into_iter(),
            );
        find_inline_exec_lists_blocks(iter)
    };
    let test_ir_overlay;
    let ir_view: &IrProgram = if test_mode || bench_mode {
        test_ir_overlay = IrProgram {
            enums: ir.enums.clone(),
            records: ir.records.clone(),
            tuples: ir.tuples.clone(),
            embedded_assets: ir.embedded_assets.clone(),
            tasks: ir.tasks.clone(),
            tests: Vec::new(),
            benches: Vec::new(),
            main: main_for_emit
                .iter()
                .cloned()
                .chain(ir.tests.iter().flat_map(|t| t.body.iter().cloned()))
                .chain(ir.benches.iter().flat_map(|b| b.body.iter().cloned()))
                .collect(),
            folded_constants: 0,
            eliminated_instrs: 0,
        };
        &test_ir_overlay
    } else {
        ir
    };
    let inline_show_interp = find_inline_show_interps(ir_view);
    let stack_interp_temps = find_stack_interp_temps(ir_view, &inline_show_interp, &shared_globals);
    let mut temp_total_uses = HashMap::new();
    let mut dummy_exec = HashMap::new();
    for task in &ir.tasks {
        collect_temp_uses_block(&task.body, &mut temp_total_uses, &mut dummy_exec);
    }
    collect_temp_uses_block(main_slice, &mut temp_total_uses, &mut dummy_exec);
    if test_mode {
        for test in &ir.tests {
            collect_temp_uses_block(&test.body, &mut temp_total_uses, &mut dummy_exec);
        }
    }
    let mut usage = analyze_usage(
        ir_view,
        &inline_exec_lists,
        &inline_show_interp,
        &stack_interp_temps,
    );
    if bench_mode {
        usage.uses_timestamp = true;
    }
    if test_mode || bench_mode {
        usage.uses_tests = true;
    }
    let mut regex_patterns = Vec::new();
    let mut regex_indices = HashMap::new();
    for task in &ir.tasks {
        collect_regex_in_block(&task.body, &mut regex_patterns, &mut regex_indices);
    }
    collect_regex_in_block(main_slice, &mut regex_patterns, &mut regex_indices);
    if test_mode {
        for test in &ir.tests {
            collect_regex_in_block(&test.body, &mut regex_patterns, &mut regex_indices);
        }
    }
    let task_param_types: HashMap<String, Vec<Type>> = ir
        .tasks
        .iter()
        .map(|t| {
            (
                t.name.clone(),
                t.params.iter().map(|(_, ty)| *ty).collect(),
            )
        })
        .collect();
    let mut str_counts: HashMap<String, usize> = HashMap::new();
    for task in &ir.tasks {
        count_const_strs_block(&task.body, &mut str_counts);
    }
    count_const_strs_block(main_slice, &mut str_counts);
    if test_mode {
        for test in &ir.tests {
            count_const_strs_block(&test.body, &mut str_counts);
        }
    }
    let mut interned_str_list: Vec<String> = str_counts
        .into_iter()
        .filter(|(s, c)| *c >= 2 && !s.is_empty() && !s.contains('\0'))
        .map(|(s, _)| s)
        .collect();
    interned_str_list.sort();
    let interned_strs: HashMap<String, usize> = interned_str_list
        .iter()
        .enumerate()
        .map(|(i, s)| (s.clone(), i))
        .collect();
    let mut emitter = CEmitter {
        enums: ir.enums.clone(),
        records: ir.records.clone(),
        tuples: ir.tuples.clone(),
        task_param_types,
        usage,
        inline_exec_lists,
        inline_show_interp,
        stack_interp_temps,
        deferred_make_lists: HashMap::new(),
        deferred_interp: HashMap::new(),
        temp_total_uses,
        inlined_exprs: HashMap::new(),
        regex_patterns,
        regex_indices,
        interned_strs,
        task_param_zst: ir
            .tasks
            .iter()
            .map(|t| (t.name.clone(), t.params.iter().map(|(_, ty)| ty.is_zst()).collect()))
            .collect(),
        current_tail_task: None,
        out: String::with_capacity(2048),
        declared_vars: vec![HashMap::new()],
        dyn_text_vars: HashSet::new(),
        slice_vars: vec![HashSet::new()],
        slice_temps: HashSet::new(),
        cstr_lens: vec![HashMap::new()],
        immutable_vars: vec![HashSet::new()],
        mut_param_vars: HashSet::new(),
        global_vars: HashSet::new(),
        temp_types: HashMap::new(),
        tmp_counter: 0,
        loop_depth: 0,
        active_stream_cleanups: Vec::new(),
        active_loop_marks: Vec::new(),
        active_loop_breaks: Vec::new(),
        active_loop_targets: Vec::new(),
        active_defers: Vec::new(),
        switch_depth: 0,
        in_task_fn: false,
        current_test_name: None,
        emit_line_directives: opts.emit_line_directives,
        source_filename: opts
            .source_filename
            .clone()
            .unwrap_or_else(|| "input.chs".to_string()),
        readable_comments: opts.readable_comments,
        task_lines: opts.task_lines.clone(),
        multi_tu: false,
    };

    emitter.emit_prelude();

    for (id, s) in interned_str_list.iter().enumerate() {
        let _ = writeln!(
            emitter.out,
            "CHANT_UNUSED static const char __chant_str_{id}[] = \"{}\";",
            escape_c_str(s)
        );
    }
    if !interned_str_list.is_empty() {
        emitter.out.push('\n');
    }

    for (id, bytes) in ir.embedded_assets.iter().enumerate() {
        let _ = write!(emitter.out, "static const unsigned char _chant_asset_{id}[] = {{ ");
        for b in bytes {
            let _ = write!(emitter.out, "{b}, ");
        }
        emitter.out.push_str("0 };\n");
    }
    if !ir.embedded_assets.is_empty() {
        emitter.out.push('\n');
    }

    if !emitter.usage.used_enums.is_empty() {
        for (eid, def) in ir.enums.iter().enumerate() {
            if !emitter.usage.used_enums.contains(&(eid as u16)) {
                continue;
            }
            let tag_ty = if def.variants.len() <= 256 {
                "uint8_t"
            } else if def.variants.len() <= 65536 {
                "uint16_t"
            } else {
                "uint32_t"
            };
            let _ = writeln!(emitter.out, "typedef {tag_ty} chant_enum_{};{}", def.name, if emitter.readable_comments { " /* auto-shrunk enum tag */" } else { "" });
            let _ = writeln!(emitter.out, "enum {{");
            for (vid, vname) in def.variants.iter().enumerate() {
                let comma = if vid + 1 < def.variants.len() { "," } else { "" };
                let _ = writeln!(
                    emitter.out,
                    "    CHANT_ENUM_{}_{vname} = {vid}{comma}",
                    def.name
                );
            }
            let _ = writeln!(emitter.out, "}};");
            if emitter.usage.used_enum_names.contains(&(eid as u16)) {
                let lits: Vec<String> = def
                    .variants
                    .iter()
                    .map(|v| format!("\"{}\"", escape_c_str(v)))
                    .collect();
                let _ = writeln!(
                    emitter.out,
                    "static const char * const chant_enum_names_{}[] = {{ {} }};",
                    def.name,
                    lits.join(", ")
                );
            }
        }
        emitter.out.push('\n');
    }
    if !ir.records.is_empty() {
        for rec in &ir.records {
            let _ = writeln!(emitter.out, "typedef struct {{");
            if rec.fields.is_empty() {
                let _ = writeln!(emitter.out, "    uint8_t _zst;");
            } else {
                for f in &rec.fields {
                    let fty = c_value_type(f.ty, &ir.enums, &ir.records, &ir.tuples);
                    let _ = writeln!(emitter.out, "    {fty} {};", f.name);
                }
            }
            let _ = writeln!(emitter.out, "}} chant_rec_{};", rec.name);
        }
        emitter.out.push('\n');
    }
    if !ir.tuples.is_empty() {
        for (tid, elems) in ir.tuples.iter().enumerate() {
            let tname = c_tuple_name(tid as u16, &ir.tuples);
            let _ = writeln!(emitter.out, "typedef struct {{");
            for (idx, &ety) in elems.iter().enumerate() {
                let fty = c_value_type(ety, &ir.enums, &ir.records, &ir.tuples);
                let _ = writeln!(emitter.out, "    {fty} f{idx};");
            }
            let _ = writeln!(emitter.out, "}} {tname};");
        }
        emitter.out.push('\n');
    }
    emitter.emit_result_typedefs();
    emitter.emit_sys_helpers();

    for (g_name, g_ty) in &shared_globals {
        let c_name = format!("v_{g_name}");
        emitter.declared_vars[0].insert(g_name.clone(), (c_name.clone(), *g_ty, 0));
        emitter.immutable_vars[0].insert(g_name.clone());
        emitter.global_vars.insert(g_name.clone());
        match g_ty {
            Type::Text => {
                let _ = writeln!(emitter.out, "CHANT_UNUSED static const char *{c_name} = \"\";");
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
            Type::Enum(eid) => {
                let ename = &ir.enums[*eid as usize].name;
                let first_var = &ir.enums[*eid as usize].variants[0];
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static chant_enum_{ename} {c_name} = CHANT_ENUM_{ename}_{first_var};"
                );
            }
            Type::Record(rid) => {
                let rname = &ir.records[*rid as usize].name;
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static chant_rec_{rname} {c_name} = {{ 0 }};"
                );
            }
            Type::Tuple(tid) => {
                let tname = c_tuple_name(*tid, &ir.tuples);
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static {tname} {c_name} = {{ 0 }};"
                );
            }
            Type::Option(inner) => {
                let o_ty = c_option_typedef_name(*inner);
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static {o_ty} {c_name} = {{ false, 0 }};"
                );
            }
            Type::Slice => {
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static ChantSlice {c_name} = {{ \"\", 0u }};"
                );
            }
            Type::Result { ok, err } => {
                let r_ty = c_result_typedef_name(*ok, *err, &ir.enums);
                let _ = writeln!(
                    emitter.out,
                    "CHANT_UNUSED static {r_ty} {c_name} = {{ false, {{ 0 }} }};"
                );
            }
            Type::Unit => {}
        }
    }
    if !shared_globals.is_empty() {
        emitter.out.push('\n');
    }

    for task in &ir.tasks {
        let sig = c_task_signature(task, &ir.enums, &ir.records, &ir.tuples);
        let attr_kw = c_task_attr_prefix(task);
        let _ = writeln!(emitter.out, "CHANT_UNUSED static {attr_kw}{sig};");
    }
    if !ir.tasks.is_empty() {
        emitter.out.push('\n');
    }
    for task in &ir.tasks {
        emitter.emit_task(task);
    }
    emitter.dyn_text_vars.clear();

    if test_mode {
        for (idx, test) in ir.tests.iter().enumerate() {
            emitter.emit_test_fn(idx, test);
        }
        emitter.dyn_text_vars.clear();
        emitter.out.push_str("int main(void) {\n");
        if !main_for_emit.is_empty() {
            emitter.emit_block(&main_for_emit, 1);
        }
        let _ = writeln!(emitter.out, "    int _chant_passed = 0;");
        let _ = writeln!(emitter.out, "    int _chant_failed = 0;");
        let has_arena = emitter.usage.needs_arena();
        if has_arena {
            let _ = writeln!(emitter.out, "    ChantArenaMark _chant_tmark = chant_arena_mark();");
        }
        for idx in 0..ir.tests.len() {
            if has_arena {
                let _ = writeln!(emitter.out, "    chant_arena_reset(_chant_tmark);");
            }
            let _ = writeln!(
                emitter.out,
                "    if (chant_test_{idx}()) _chant_passed++; else _chant_failed++;"
            );
        }
        if has_arena {
            let _ = writeln!(emitter.out, "    chant_arena_reset(_chant_tmark);");
        }
        let _ = writeln!(
            emitter.out,
            "    printf(\"--------------------------------------------\\n\");"
        );
        let _ = writeln!(
            emitter.out,
            "    printf(\"%d passed, %d failed\\n\", _chant_passed, _chant_failed);"
        );
        let _ = writeln!(emitter.out, "    return _chant_failed > 0 ? 1 : 0;");
        emitter.out.push_str("}\n");
        return emitter.out;
    }

    if bench_mode {
        for (idx, bench) in ir.benches.iter().enumerate() {
            emitter.dyn_text_vars.clear();
            let _ = writeln!(emitter.out, "static void chant_bench_{idx}(void) {{");
            emitter.push_scope();
            emitter.emit_block(&bench.body, 1);
            emitter.pop_scope();
            emitter.out.push_str("}\n\n");
        }
        emitter.out.push_str("int main(void) {\n");
        if !main_for_emit.is_empty() {
            emitter.emit_block(&main_for_emit, 1);
        }
        let has_arena = emitter.usage.needs_arena();
        if has_arena {
            let _ = writeln!(emitter.out, "    ChantArenaMark _chant_bmark = chant_arena_mark();");
        }
        let _ = writeln!(
            emitter.out,
            "    printf(\"%-28s %10s %12s %12s %12s\\n\", \"Benchmark\", \"Iters\", \"ns/op\", \"allocs/op\", \"bytes/op\");"
        );
        for (idx, bench) in ir.benches.iter().enumerate() {
            let esc_name = escape_c_str(&bench.name);
            let _ = writeln!(emitter.out, "    {{");
            let _ = writeln!(emitter.out, "        size_t _iters = 1000u;");
            let _ = writeln!(emitter.out, "        struct timespec _t0, _t1;");
            let _ = writeln!(emitter.out, "#ifdef CHANT_TRACE_MEM");
            let _ = writeln!(emitter.out, "        size_t _a0 = chant_trace_allocs, _b0 = chant_trace_bytes;");
            let _ = writeln!(emitter.out, "#endif");
            let _ = writeln!(emitter.out, "        clock_gettime(CLOCK_MONOTONIC, &_t0);");
            let _ = writeln!(emitter.out, "        for (size_t _i = 0; _i < _iters; _i++) {{");
            if has_arena {
                let _ = writeln!(emitter.out, "            chant_arena_reset(_chant_bmark);");
            }
            let _ = writeln!(emitter.out, "            chant_bench_{idx}();");
            let _ = writeln!(emitter.out, "        }}");
            let _ = writeln!(emitter.out, "        clock_gettime(CLOCK_MONOTONIC, &_t1);");
            let _ = writeln!(
                emitter.out,
                "        double _ns = ((double)(_t1.tv_sec - _t0.tv_sec) * 1e9) + (double)(_t1.tv_nsec - _t0.tv_nsec);"
            );
            let _ = writeln!(emitter.out, "        double _ns_op = _ns / (double)_iters;");
            let _ = writeln!(emitter.out, "#ifdef CHANT_TRACE_MEM");
            let _ = writeln!(emitter.out, "        double _allocs_op = (double)(chant_trace_allocs - _a0) / (double)_iters;");
            let _ = writeln!(emitter.out, "        double _bytes_op = (double)(chant_trace_bytes - _b0) / (double)_iters;");
            let _ = writeln!(emitter.out, "#else");
            let _ = writeln!(emitter.out, "        double _allocs_op = 0.0, _bytes_op = 0.0;");
            let _ = writeln!(emitter.out, "#endif");
            let _ = writeln!(
                emitter.out,
                "        printf(\"%-28s %10zu %12.2f %12.2f %12.2f\\n\", \"{esc_name}\", _iters, _ns_op, _allocs_op, _bytes_op);"
            );
            let _ = writeln!(emitter.out, "    }}");
        }
        emitter.out.push_str("    return 0;\n}\n");
        return emitter.out;
    }

    if emitter.emit_line_directives {
        let esc_file = escape_c_str(&emitter.source_filename);
        let _ = writeln!(emitter.out, "#line 1 \"{esc_file}\"");
    }
    if emitter.usage.uses_cli_args {
        emitter.out.push_str("int main(int argc, char **argv) {\n");
        emitter.out.push_str("    chant_cli_args = chant_text_list_new(true);\n");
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

    if emitter.usage.uses_loop_show {
        // Unbuffered fd I/O via chant_write_fd bypasses stdio locking directly.
    }
    if emitter.usage.uses_stdio {
        emitter.out.push_str("    setvbuf(stdout, NULL, _IONBF, 0);\n");
    }

    emitter.emit_block(&ir.main, 1);
    emitter.emit_defers(1);
    emitter.out.push_str("#ifdef CHANT_TRACE_MEM\n    chant_trace_mem_report();\n#endif\n");
    emitter.out.push_str("    return 0;\n}\n");
    emitter.out
}

impl CEmitter {
    fn emit_result_typedefs(&mut self) {
        if !self.usage.used_options.is_empty() {
            let opts: Vec<_> = self.usage.used_options.iter().copied().collect();
            for inner in opts {
                let name = c_option_typedef_name(inner);
                let inner_c = c_scalar_type(inner, &self.enums, &self.records, &self.tuples);
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ bool is_some; {inner_c} val; }} {name};"
                );
            }
            self.out.push('\n');
        }
        if self.usage.used_results.is_empty() {
            return;
        }
        let pairs = self.usage.used_results.clone();
        for (ok, err) in pairs {
            let name = c_result_typedef_name(ok, err, &self.enums);
            let ok_c = c_scalar_type(ok, &self.enums, &self.records, &self.tuples);
            let err_c = c_scalar_type(err, &self.enums, &self.records, &self.tuples);
            let _ = writeln!(
                self.out,
                "typedef struct {{ bool is_ok; union {{ {ok_c} ok; {err_c} err; }} data; }} {name};"
            );
        }
        self.out.push('\n');
    }

    fn emit_sys_helpers(&mut self) {
        if self.usage.uses_cmd {
            self.out.push_str(
                r#"static int chant_last_cmd_exit = 0;
static char *chant_last_cmd_stderr = NULL;
static int chant_cmd_atexit_reg = 0;

static void chant_cmd_cleanup(void) {
    if (chant_last_cmd_stderr) {
        free(chant_last_cmd_stderr);
        chant_last_cmd_stderr = NULL;
    }
}

static void chant_cmd_set_stderr(const char *s, size_t len) {
    if (!chant_cmd_atexit_reg) {
        atexit(chant_cmd_cleanup);
        chant_cmd_atexit_reg = 1;
    }
    free(chant_last_cmd_stderr);
    chant_last_cmd_stderr = (char *)malloc(len + 1u);
    if (chant_last_cmd_stderr) {
        if (len > 0u) memcpy(chant_last_cmd_stderr, s, len);
        chant_last_cmd_stderr[len] = '\0';
    }
}

CHANT_UNUSED static inline double chant_cmd_last_exit(void) {
    return (double)chant_last_cmd_exit;
}

CHANT_UNUSED static inline const char *chant_cmd_last_stderr(void) {
    return chant_last_cmd_stderr ? chant_last_cmd_stderr : "";
}

static int chant_buf_append(char **buf, size_t *len, size_t *cap, const char *src, size_t n) {
    if (*len + n + 1u > *cap) {
        size_t ncap = (*cap == 0u) ? 256u : *cap;
        while (ncap < *len + n + 1u) ncap *= 2u;
        char *nb = (char *)realloc(*buf, ncap);
        if (!nb) return -1;
        *buf = nb;
        *cap = ncap;
    }
    memcpy(*buf + *len, src, n);
    *len += n;
    (*buf)[*len] = '\0';
    return 0;
}

CHANT_UNUSED static chant_res_t_t chant_cmd_run(ChantTextList argv, const char *cwd, double timeout_ms) {
    chant_res_t_t r;
    if (!argv || argv->len == 0u) {
        r.is_ok = false;
        r.data.err = "cmd_run: argv must not be empty";
        return r;
    }
    int out_p[2] = { -1, -1 };
    int err_p[2] = { -1, -1 };
    if (pipe(out_p) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    if (pipe(err_p) != 0) {
        int saved = errno;
        close(out_p[0]);
        close(out_p[1]);
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(saved));
        return r;
    }
    pid_t pid = fork();
    if (pid < 0) {
        int saved = errno;
        close(out_p[0]); close(out_p[1]);
        close(err_p[0]); close(err_p[1]);
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(saved));
        return r;
    }
    if (pid == 0) {
        close(out_p[0]);
        close(err_p[0]);
        if (dup2(out_p[1], STDOUT_FILENO) < 0 || dup2(err_p[1], STDERR_FILENO) < 0) _exit(127);
        close(out_p[1]);
        close(err_p[1]);
        if (cwd && cwd[0] != '\0') {
            if (chdir(cwd) != 0) _exit(127);
        }
        char **c_argv = (char **)malloc((argv->len + 1u) * sizeof(char *));
        if (!c_argv) _exit(127);
        for (size_t i = 0u; i < argv->len; i++) c_argv[i] = argv->items[i];
        c_argv[argv->len] = NULL;
        execvp(c_argv[0], c_argv);
        _exit(127);
    }
    close(out_p[1]);
    close(err_p[1]);
    int fl0 = fcntl(out_p[0], F_GETFL, 0);
    if (fl0 >= 0) fcntl(out_p[0], F_SETFL, fl0 | O_NONBLOCK);
    int fl1 = fcntl(err_p[0], F_GETFL, 0);
    if (fl1 >= 0) fcntl(err_p[0], F_SETFL, fl1 | O_NONBLOCK);

    char *out_buf = NULL; size_t out_len = 0u, out_cap = 0u;
    char *err_buf = NULL; size_t err_len = 0u, err_cap = 0u;
    struct timespec ts_start;
    clock_gettime(CLOCK_MONOTONIC, &ts_start);
    long long limit_ms = (timeout_ms > 0.0) ? (long long)timeout_ms : -1LL;
    bool timed_out = false;

    struct pollfd fds[2];
    fds[0].fd = out_p[0]; fds[0].events = POLLIN;
    fds[1].fd = err_p[0]; fds[1].events = POLLIN;

    while (fds[0].fd >= 0 || fds[1].fd >= 0) {
        int wait_ms = -1;
        if (limit_ms > 0LL) {
            struct timespec ts_now;
            clock_gettime(CLOCK_MONOTONIC, &ts_now);
            long long elapsed = (long long)(ts_now.tv_sec - ts_start.tv_sec) * 1000LL
                + (long long)(ts_now.tv_nsec - ts_start.tv_nsec) / 1000000LL;
            long long rem = limit_ms - elapsed;
            if (rem <= 0LL) {
                timed_out = true;
                break;
            }
            wait_ms = (rem > 2147483647LL) ? 2147483647 : (int)rem;
        }
        int prc = poll(fds, 2, wait_ms);
        if (prc < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (prc == 0 && limit_ms > 0LL) {
            timed_out = true;
            break;
        }
        for (int idx = 0; idx < 2; idx++) {
            if (fds[idx].fd < 0) continue;
            if (fds[idx].revents & (POLLIN | POLLHUP | POLLERR)) {
                char tmp[4096];
                for (;;) {
                    ssize_t nr = read(fds[idx].fd, tmp, sizeof(tmp));
                    if (nr > 0) {
                        if (idx == 0) chant_buf_append(&out_buf, &out_len, &out_cap, tmp, (size_t)nr);
                        else chant_buf_append(&err_buf, &err_len, &err_cap, tmp, (size_t)nr);
                    } else if (nr == 0) {
                        close(fds[idx].fd);
                        fds[idx].fd = -1;
                        break;
                    } else {
                        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) break;
                        close(fds[idx].fd);
                        fds[idx].fd = -1;
                        break;
                    }
                }
            }
        }
    }
    if (fds[0].fd >= 0) close(fds[0].fd);
    if (fds[1].fd >= 0) close(fds[1].fd);

    if (timed_out) {
        kill(pid, SIGKILL);
        int st = 0;
        waitpid(pid, &st, 0);
        chant_last_cmd_exit = -1;
        chant_cmd_set_stderr(err_buf ? err_buf : "", err_len);
        free(out_buf);
        free(err_buf);
        r.is_ok = false;
        r.data.err = "cmd_run: command timed out";
        return r;
    }

    int status = 0;
    while (waitpid(pid, &status, 0) < 0) {
        if (errno != EINTR) break;
    }
    if (WIFEXITED(status)) chant_last_cmd_exit = WEXITSTATUS(status);
    else if (WIFSIGNALED(status)) chant_last_cmd_exit = 128 + WTERMSIG(status);
    else chant_last_cmd_exit = -1;

    chant_cmd_set_stderr(err_buf ? err_buf : "", err_len);
    const char *res_out = chant_arena_strndup(out_buf ? out_buf : "", out_len);
    free(out_buf);
    free(err_buf);
    r.is_ok = true;
    r.data.ok = res_out;
    return r;
}

CHANT_UNUSED static chant_res_n_t chant_cmd_stream(ChantTextList argv, const char *cwd) {
    chant_res_n_t r;
    if (!argv || argv->len == 0u) {
        r.is_ok = false;
        r.data.err = "cmd_stream: argv must not be empty";
        return r;
    }
    pid_t pid = fork();
    if (pid < 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    if (pid == 0) {
        if (cwd && cwd[0] != '\0') {
            if (chdir(cwd) != 0) _exit(127);
        }
        char **c_argv = (char **)malloc((argv->len + 1u) * sizeof(char *));
        if (!c_argv) _exit(127);
        for (size_t i = 0u; i < argv->len; i++) c_argv[i] = argv->items[i];
        c_argv[argv->len] = NULL;
        execvp(c_argv[0], c_argv);
        _exit(127);
    }
    int status = 0;
    while (waitpid(pid, &status, 0) < 0) {
        if (errno != EINTR) break;
    }
    int code = -1;
    if (WIFEXITED(status)) code = WEXITSTATUS(status);
    else if (WIFSIGNALED(status)) code = 128 + WTERMSIG(status);
    chant_last_cmd_exit = code;
    r.is_ok = true;
    r.data.ok = (double)code;
    return r;
}

CHANT_UNUSED static chant_res_t_t chant_which(const char *name) {
    chant_res_t_t r;
    if (!name || name[0] == '\0') {
        r.is_ok = false;
        r.data.err = "which: empty binary name";
        return r;
    }
    if (strchr(name, '/') != NULL) {
        struct stat st;
        if (access(name, X_OK) == 0 && stat(name, &st) == 0 && S_ISREG(st.st_mode)) {
            r.is_ok = true;
            r.data.ok = chant_arena_strdup(name);
            return r;
        }
        r.is_ok = false;
        r.data.err = "which: executable not found";
        return r;
    }
    const char *path_env = getenv("PATH");
    if (!path_env || path_env[0] == '\0') {
        r.is_ok = false;
        r.data.err = "which: PATH not set";
        return r;
    }
    size_t nlen = strlen(name);
    const char *p = path_env;
    while (*p != '\0') {
        const char *colon = strchr(p, ':');
        size_t dlen = colon ? (size_t)(colon - p) : strlen(p);
        if (dlen > 0u) {
            char *cand = (char *)malloc(dlen + 1u + nlen + 1u);
            if (cand) {
                memcpy(cand, p, dlen);
                cand[dlen] = '/';
                memcpy(cand + dlen + 1u, name, nlen);
                cand[dlen + 1u + nlen] = '\0';
                struct stat st;
                if (access(cand, X_OK) == 0 && stat(cand, &st) == 0 && S_ISREG(st.st_mode)) {
                    r.is_ok = true;
                    r.data.ok = chant_arena_strdup(cand);
                    free(cand);
                    return r;
                }
                free(cand);
            }
        }
        if (!colon) break;
        p = colon + 1;
    }
    r.is_ok = false;
    r.data.err = "which: executable not found";
    return r;
}

"#,
            );
        }

        if self.usage.uses_path {
            self.out.push_str(
                r#"CHANT_UNUSED static const char *chant_path_join(const char *base, const char *child) {
    if (!child || child[0] == '\0') return chant_arena_strdup(base ? base : "");
    if (child[0] == '/' || !base || base[0] == '\0') return chant_arena_strdup(child);
    size_t blen = strlen(base);
    while (blen > 1u && base[blen - 1u] == '/') blen--;
    size_t clen = strlen(child);
    bool has_slash = (base[blen - 1u] == '/');
    size_t total = blen + (has_slash ? 0u : 1u) + clen;
    char *out = (char *)chant_arena_alloc(total + 1u);
    memcpy(out, base, blen);
    size_t pos = blen;
    if (!has_slash) out[pos++] = '/';
    memcpy(out + pos, child, clen);
    out[total] = '\0';
    return out;
}

CHANT_UNUSED static const char *chant_path_parent(const char *p) {
    if (!p || p[0] == '\0') return "";
    size_t len = strlen(p);
    while (len > 1u && p[len - 1u] == '/') len--;
    if (len == 1u && p[0] == '/') return "/";
    size_t slash = len;
    while (slash > 0u && p[slash - 1u] != '/') slash--;
    if (slash == 0u) return "";
    if (slash == 1u && p[0] == '/') return "/";
    return chant_arena_strndup(p, slash - 1u);
}

CHANT_UNUSED static const char *chant_path_filename(const char *p) {
    if (!p || p[0] == '\0') return "";
    size_t len = strlen(p);
    while (len > 1u && p[len - 1u] == '/') len--;
    if (len == 1u && p[0] == '/') return "";
    size_t slash = len;
    while (slash > 0u && p[slash - 1u] != '/') slash--;
    return chant_arena_strndup(p + slash, len - slash);
}

CHANT_UNUSED static const char *chant_path_stem(const char *p) {
    const char *fname = chant_path_filename(p);
    size_t len = strlen(fname);
    if (len == 0u) return "";
    size_t dot = len;
    while (dot > 0u && fname[dot - 1u] != '.') dot--;
    if (dot <= 1u) return fname;
    return chant_arena_strndup(fname, dot - 1u);
}

CHANT_UNUSED static const char *chant_path_ext(const char *p) {
    const char *fname = chant_path_filename(p);
    size_t len = strlen(fname);
    if (len == 0u) return "";
    size_t dot = len;
    while (dot > 0u && fname[dot - 1u] != '.') dot--;
    if (dot <= 1u || dot == len) return "";
    return chant_arena_strndup(fname + dot, len - dot);
}

"#,
            );
        }

        if self.usage.uses_fs {
            self.out.push_str(
                r#"CHANT_UNUSED static chant_res_u_t chant_fs_mkdir_all(const char *path) {
    chant_res_u_t r;
    if (!path || path[0] == '\0') {
        r.is_ok = false;
        r.data.err = "fs_mkdir_all: empty path";
        return r;
    }
    size_t len = strlen(path);
    char *tmp = (char *)malloc(len + 1u);
    if (!tmp) {
        r.is_ok = false;
        r.data.err = "fs_mkdir_all: out of memory";
        return r;
    }
    memcpy(tmp, path, len + 1u);
    for (size_t i = 1u; i <= len; i++) {
        if (tmp[i] == '/' || tmp[i] == '\0') {
            char saved = tmp[i];
            tmp[i] = '\0';
            if (tmp[0] != '\0') {
                if (mkdir(tmp, 0755) != 0 && errno != EEXIST) {
                    int e = errno;
                    free(tmp);
                    r.is_ok = false;
                    r.data.err = chant_arena_strdup(strerror(e));
                    return r;
                }
            }
            tmp[i] = saved;
        }
    }
    free(tmp);
    r.is_ok = true;
    r.data.ok = 0u;
    return r;
}

CHANT_UNUSED static chant_res_u_t chant_fs_remove(const char *path) {
    chant_res_u_t r;
    if (!path || remove(path) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    r.is_ok = true;
    r.data.ok = 0u;
    return r;
}

static int chant_fs_rm_rec(const char *path) {
    struct stat st;
    if (lstat(path, &st) != 0) return -1;
    if (!S_ISDIR(st.st_mode)) return unlink(path);
    DIR *d = opendir(path);
    if (!d) return -1;
    struct dirent *ent;
    size_t plen = strlen(path);
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        size_t nlen = strlen(ent->d_name);
        char *child = (char *)malloc(plen + 1u + nlen + 1u);
        if (!child) { closedir(d); errno = ENOMEM; return -1; }
        memcpy(child, path, plen);
        child[plen] = '/';
        memcpy(child + plen + 1u, ent->d_name, nlen + 1u);
        int rc = chant_fs_rm_rec(child);
        free(child);
        if (rc != 0) { closedir(d); return -1; }
    }
    closedir(d);
    return rmdir(path);
}

CHANT_UNUSED static chant_res_u_t chant_fs_remove_all(const char *path) {
    chant_res_u_t r;
    if (!path || chant_fs_rm_rec(path) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    r.is_ok = true;
    r.data.ok = 0u;
    return r;
}

CHANT_UNUSED static chant_res_u_t chant_fs_rename(const char *src, const char *dst) {
    chant_res_u_t r;
    if (!src || !dst || rename(src, dst) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    r.is_ok = true;
    r.data.ok = 0u;
    return r;
}

CHANT_UNUSED static chant_res_t_t chant_fs_stat(const char *path) {
    chant_res_t_t r;
    struct stat st;
    if (!path || stat(path, &st) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    char buf[128];
    int n = snprintf(buf, sizeof(buf), "%lld\x1f%lld\x1f%d\x1f%d",
                     (long long)st.st_size, (long long)st.st_mtime,
                     S_ISDIR(st.st_mode) ? 1 : 0, S_ISREG(st.st_mode) ? 1 : 0);
    if (n < 0) n = 0;
    r.is_ok = true;
    r.data.ok = chant_arena_strndup(buf, (size_t)n);
    return r;
}

CHANT_UNUSED static chant_res_n_t chant_fs_size(const char *path) {
    chant_res_n_t r;
    struct stat st;
    if (!path || stat(path, &st) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    r.is_ok = true;
    r.data.ok = (double)st.st_size;
    return r;
}

CHANT_UNUSED static chant_res_n_t chant_fs_mtime(const char *path) {
    chant_res_n_t r;
    struct stat st;
    if (!path || stat(path, &st) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    r.is_ok = true;
    r.data.ok = (double)st.st_mtime;
    return r;
}

CHANT_UNUSED static bool chant_fs_is_dir(const char *path) {
    struct stat st;
    return path && stat(path, &st) == 0 && S_ISDIR(st.st_mode);
}

CHANT_UNUSED static bool chant_fs_is_file(const char *path) {
    struct stat st;
    return path && stat(path, &st) == 0 && S_ISREG(st.st_mode);
}

"#,
            );
        }

        if self.usage.uses_glob {
            self.out.push_str(
                r#"static bool chant_glob_seg_match(const char *pat, size_t plen, const char *s) {
    size_t pi = 0u, si = 0u;
    size_t star_p = (size_t)-1, star_s = 0u;
    while (s[si] != '\0') {
        if (pi < plen && (pat[pi] == '?' || pat[pi] == s[si])) {
            pi++;
            si++;
        } else if (pi < plen && pat[pi] == '*') {
            star_p = pi++;
            star_s = si;
        } else if (star_p != (size_t)-1) {
            pi = star_p + 1u;
            si = ++star_s;
        } else {
            return false;
        }
    }
    while (pi < plen && pat[pi] == '*') pi++;
    return pi == plen;
}

static bool chant_glob_match_segs(const char * const *p_segs, size_t np, size_t pi,
                                  const char * const *f_segs, size_t nf, size_t fi) {
    while (pi < np) {
        if (strcmp(p_segs[pi], "**") == 0) {
            while (pi + 1u < np && strcmp(p_segs[pi + 1u], "**") == 0) pi++;
            if (pi + 1u == np) return true;
            for (size_t k = fi; k <= nf; k++) {
                if (chant_glob_match_segs(p_segs, np, pi + 1u, f_segs, nf, k)) return true;
            }
            return false;
        }
        if (fi >= nf) return false;
        if (!chant_glob_seg_match(p_segs[pi], strlen(p_segs[pi]), f_segs[fi])) return false;
        pi++;
        fi++;
    }
    return fi == nf;
}

static void chant_glob_walk(const char *dir, const char *prefix,
                            const char * const *p_segs, size_t np,
                            const char **f_segs, size_t depth, size_t max_depth,
                            ChantTextList out) {
    DIR *d = opendir(dir);
    if (!d) return;
    struct dirent *ent;
    size_t dlen = strlen(dir);
    size_t plen = prefix ? strlen(prefix) : 0u;
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        size_t nlen = strlen(ent->d_name);
        char *full = (char *)malloc(dlen + 1u + nlen + 1u);
        if (!full) continue;
        if (dlen == 1u && dir[0] == '/') {
            full[0] = '/';
            memcpy(full + 1u, ent->d_name, nlen + 1u);
        } else {
            memcpy(full, dir, dlen);
            full[dlen] = '/';
            memcpy(full + dlen + 1u, ent->d_name, nlen + 1u);
        }
        char *rel = (char *)malloc(plen + 1u + nlen + 1u);
        if (!rel) { free(full); continue; }
        if (plen == 0u) {
            memcpy(rel, ent->d_name, nlen + 1u);
        } else if (plen == 1u && prefix[0] == '/') {
            rel[0] = '/';
            memcpy(rel + 1u, ent->d_name, nlen + 1u);
        } else {
            memcpy(rel, prefix, plen);
            rel[plen] = '/';
            memcpy(rel + plen + 1u, ent->d_name, nlen + 1u);
        }
        if (depth < max_depth) {
            f_segs[depth] = ent->d_name;
            if (chant_glob_match_segs(p_segs, np, 0u, f_segs, depth + 1u, 0u)) {
                chant_text_list_add(out, rel);
            }
            struct stat st;
            if (stat(full, &st) == 0 && S_ISDIR(st.st_mode)) {
                chant_glob_walk(full, rel, p_segs, np, f_segs, depth + 1u, max_depth, out);
            }
        }
        free(rel);
        free(full);
    }
    closedir(d);
}

static int chant_glob_cstr_cmp(const void *a, const void *b) {
    const char *sa = *(const char * const *)a;
    const char *sb = *(const char * const *)b;
    return strcmp(sa, sb);
}

CHANT_UNUSED static ChantTextList chant_fs_glob(const char *pattern) {
    ChantTextList out = chant_text_list_new(false);
    if (!pattern || pattern[0] == '\0') return out;
    bool is_abs = (pattern[0] == '/');
    size_t len = strlen(pattern);
    char *copy = (char *)malloc(len + 1u);
    if (!copy) return out;
    memcpy(copy, pattern, len + 1u);
    size_t max_segs = 1u;
    for (size_t i = 0u; i < len; i++) {
        if (copy[i] == '/') max_segs++;
    }
    const char **all_segs = (const char **)malloc(max_segs * sizeof(char *));
    if (!all_segs) { free(copy); return out; }
    size_t n_all = 0u;
    char *cur = copy;
    while (*cur != '\0') {
        while (*cur == '/') cur++;
        if (*cur == '\0') break;
        all_segs[n_all++] = cur;
        while (*cur != '\0' && *cur != '/') cur++;
        if (*cur == '/') { *cur = '\0'; cur++; }
    }
    size_t static_prefix = 0u;
    while (static_prefix < n_all) {
        const char *s = all_segs[static_prefix];
        if (strchr(s, '*') || strchr(s, '?') || strcmp(s, "**") == 0) break;
        static_prefix++;
    }
    char *base_dir = (char *)malloc(len + 4u);
    if (!base_dir) { free(all_segs); free(copy); return out; }
    base_dir[0] = '\0';
    if (static_prefix == 0u) {
        strcpy(base_dir, is_abs ? "/" : ".");
    } else {
        if (is_abs) strcat(base_dir, "/");
        for (size_t i = 0u; i < static_prefix; i++) {
            if (i > 0u) strcat(base_dir, "/");
            strcat(base_dir, all_segs[i]);
        }
    }
    const char *prefix_str = (static_prefix == 0u) ? (is_abs ? "/" : "") : base_dir;
    if (static_prefix == n_all) {
        struct stat st;
        if (stat(base_dir, &st) == 0) chant_text_list_add(out, base_dir);
    } else {
        const char *f_segs[128];
        chant_glob_walk(base_dir, prefix_str,
                        all_segs + static_prefix, n_all - static_prefix,
                        f_segs, 0u, 128u, out);
    }
    if (out->len > 1u) {
        qsort(out->items, out->len, sizeof(char *), chant_glob_cstr_cmp);
    }
    free(base_dir);
    free(all_segs);
    free(copy);
    return out;
}

"#,
            );
        }

        if self.usage.uses_regex_ext {
            self.out.push_str(
                r#"CHANT_UNUSED static ChantTextList chant_regex_captures(const char *text, const char *pat) {
    ChantTextList out = chant_text_list_new(false);
    if (!text || !pat) return out;
    regex_t re;
    if (regcomp(&re, pat, REG_EXTENDED) != 0) return out;
    regmatch_t pm[32];
    if (regexec(&re, text, 32, pm, 0) == 0) {
        int max_i = 0;
        for (int i = 0; i < 32; i++) {
            if (pm[i].rm_so != -1) max_i = i;
        }
        for (int i = 0; i <= max_i; i++) {
            if (pm[i].rm_so >= 0 && pm[i].rm_eo >= pm[i].rm_so) {
                chant_text_list_add_n(out, text + pm[i].rm_so, (size_t)(pm[i].rm_eo - pm[i].rm_so));
            } else {
                chant_text_list_add(out, "");
            }
        }
    }
    regfree(&re);
    return out;
}

CHANT_UNUSED static const char *chant_regex_replace_impl(const char *text, const char *pat, const char *repl, bool all) {
    if (!text) return "";
    if (!pat || !repl) return chant_arena_strdup(text);
    regex_t re;
    if (regcomp(&re, pat, REG_EXTENDED) != 0) return chant_arena_strdup(text);
    size_t tlen = strlen(text);
    size_t rlen = strlen(repl);
    size_t cap = tlen + rlen + 32u;
    char *buf = (char *)malloc(cap);
    if (!buf) {
        regfree(&re);
        return chant_arena_strdup(text);
    }
    size_t out_len = 0u;
    size_t pos = 0u;
    regmatch_t pm[1];
    while (pos <= tlen && regexec(&re, text + pos, 1, pm, pos > 0u ? REG_NOTBOL : 0) == 0) {
        size_t so = (size_t)pm[0].rm_so;
        size_t eo = (size_t)pm[0].rm_eo;
        size_t need = out_len + so + rlen + 2u;
        if (need > cap) {
            while (cap < need) cap *= 2u;
            char *nb = (char *)realloc(buf, cap);
            if (!nb) break;
            buf = nb;
        }
        if (so > 0u) {
            memcpy(buf + out_len, text + pos, so);
            out_len += so;
        }
        if (rlen > 0u) {
            memcpy(buf + out_len, repl, rlen);
            out_len += rlen;
        }
        pos += eo;
        if (!all) break;
        if (so == eo) {
            if (text[pos] == '\0') break;
            if (out_len + 2u > cap) {
                cap *= 2u;
                char *nb = (char *)realloc(buf, cap);
                if (!nb) break;
                buf = nb;
            }
            buf[out_len++] = text[pos++];
        }
    }
    size_t rem = (pos <= tlen) ? (tlen - pos) : 0u;
    if (out_len + rem + 1u > cap) {
        cap = out_len + rem + 1u;
        char *nb = (char *)realloc(buf, cap);
        if (nb) buf = nb;
    }
    if (rem > 0u && out_len + rem < cap) {
        memcpy(buf + out_len, text + pos, rem);
        out_len += rem;
    }
    buf[out_len] = '\0';
    const char *res = chant_arena_strndup(buf, out_len);
    free(buf);
    regfree(&re);
    return res;
}

"#,
            );
        }

        if self.usage.uses_env_fn {
            self.out.push_str(
                r#"CHANT_UNUSED static chant_res_t_t chant_env_get(const char *key) {
    chant_res_t_t r;
    const char *v = key ? getenv(key) : NULL;
    if (!v) {
        r.is_ok = false;
        r.data.err = "env_get: variable not set";
        return r;
    }
    r.is_ok = true;
    r.data.ok = chant_arena_strdup(v);
    return r;
}

CHANT_UNUSED static chant_res_u_t chant_env_set(const char *key, const char *val) {
    chant_res_u_t r;
    if (!key || !val || setenv(key, val, 1) != 0) {
        r.is_ok = false;
        r.data.err = chant_arena_strdup(strerror(errno));
        return r;
    }
    r.is_ok = true;
    r.data.ok = 0u;
    return r;
}

"#,
            );
        }

        if self.usage.uses_stdin_line {
            self.out.push_str(
                r#"CHANT_UNUSED static chant_res_t_t chant_read_stdin_line(void) {
    chant_res_t_t r;
    char *line = NULL;
    size_t cap = 0u;
    ssize_t n = getline(&line, &cap, stdin);
    if (n < 0) {
        free(line);
        r.is_ok = false;
        r.data.err = "EOF";
        return r;
    }
    size_t len = (size_t)n;
    while (len > 0u && (line[len - 1u] == '\n' || line[len - 1u] == '\r')) {
        len--;
    }
    const char *res = chant_arena_strndup(line, len);
    free(line);
    r.is_ok = true;
    r.data.ok = res;
    return r;
}

"#,
            );
        }

        if self.usage.uses_signal {
            self.out.push_str(
                r#"static volatile sig_atomic_t chant_sig_interrupted = 0;

static void chant_sig_handler(int sig) {
    (void)sig;
    chant_sig_interrupted = 1;
}

CHANT_UNUSED static void chant_signal_trap(void) {
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = chant_sig_handler;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = 0;
    sigaction(SIGINT, &sa, NULL);
    sigaction(SIGTERM, &sa, NULL);
}

CHANT_UNUSED static inline bool chant_signal_interrupted(void) {
    return chant_sig_interrupted != 0;
}

"#,
            );
        }
    }

    fn emit_task(&mut self, task: &IrTask) {
        self.dyn_text_vars.clear();
        self.mut_param_vars.clear();
        self.active_stream_cleanups.clear();
        self.active_loop_marks.clear();
        self.active_loop_breaks.clear();
        self.active_loop_targets.clear();
        self.active_defers.clear();
        self.switch_depth = 0;
        let saved_in_task = self.in_task_fn;
        self.in_task_fn = true;
        let saved_loop_depth = self.loop_depth;
        self.loop_depth = 0;
        let sig = c_task_signature(task, &self.enums, &self.records, &self.tuples);
        let attr_kw = c_task_attr_prefix(task);
        if self.emit_line_directives {
            let line = self.task_lines.get(&task.name).copied().unwrap_or(1);
            let esc_file = escape_c_str(&self.source_filename);
            let _ = writeln!(self.out, "#line {line} \"{esc_file}\"");
        }
        if self.readable_comments && task.params.iter().any(|(_, ty)| ty.is_zst()) {
            self.out.push_str("/* ZST () parameters eliminated */\n");
        }
        let _ = if self.multi_tu {
            writeln!(self.out, "CHANT_UNUSED {sig} {{")
        } else {
            writeln!(self.out, "CHANT_UNUSED static {attr_kw}{sig} {{")
        };
        self.push_scope();
        let can_tail = !block_has_defer(&task.body) && block_has_self_tail_call(&task.body, &task.name);
        self.current_tail_task = if can_tail {
            Some((task.name.clone(), task.params.clone()))
        } else {
            None
        };
        for (p_idx, (p_name, p_ty)) in task.params.iter().enumerate() {
            let is_mut_param = task.mut_params.get(p_idx).copied().unwrap_or(false);
            let c_name = self.declare_c_var(p_name, *p_ty);
            if is_mut_param {
                self.mut_param_vars.insert(p_name.clone());
            } else if let Some(imm) = self.immutable_vars.last_mut() {
                imm.insert(p_name.clone());
            }
            if *p_ty == Type::Text {
                self.dyn_text_vars.insert(c_name.clone());
            }
            if !p_ty.is_zst() {
                self.indent(1);
                let _ = writeln!(self.out, "(void){c_name};");
            }
        }
        self.indent(1);
        self.out.push_str("chant_recursion_enter();\n");
        if can_tail {
            self.indent(1);
            if self.readable_comments {
                self.out.push_str("/* tail-call loop */\n");
                self.indent(1);
            }
            self.out.push_str("__chant_tail_start:;\n");
        }
        self.emit_block(&task.body, 1);
        self.current_tail_task = None;
        if !matches!(task.body.last(), Some(IrInstr::Return { .. })) {
            self.emit_defers(1);
            self.indent(1);
            self.out.push_str("chant_recursion_exit();\n");
        }
        self.active_defers.clear();
        if let Some(ret_ty) = task.return_ty {
            if !matches!(task.body.last(), Some(IrInstr::Return { .. })) {
                self.indent(1);
                match ret_ty {
                    Type::Text => self.out.push_str("return \"\";\n"),
                    Type::Number => self.out.push_str("return 0.0;\n"),
                    Type::Flag => self.out.push_str("return false;\n"),
                    Type::List(_) | Type::MapText | Type::MapNumber => {
                        self.out.push_str("return NULL;\n");
                    }
                    Type::Enum(eid) => {
                        let def = &self.enums[eid as usize];
                        let _ = writeln!(
                            self.out,
                            "return CHANT_ENUM_{}_{};",
                            def.name, def.variants[0]
                        );
                    }
                    Type::Record(rid) => {
                        let rname = &self.records[rid as usize].name;
                        let _ = writeln!(self.out, "return (chant_rec_{rname}){{ 0 }};");
                    }
                    Type::Tuple(tid) => {
                        let tname = c_tuple_name(tid, &self.tuples);
                        let _ = writeln!(self.out, "return ({tname}){{ 0 }};");
                    }
                    Type::Option(inner) => {
                        let o_ty = c_option_typedef_name(inner);
                        let _ = writeln!(self.out, "return ({o_ty}){{ .is_some = false }};");
                    }
                    Type::Slice => self.out.push_str("return (ChantSlice){ \"\", 0u };\n"),
                    Type::Result { ok, err } => {
                        let r_ty = c_result_typedef_name(ok, err, &self.enums);
                        let _ = writeln!(self.out, "return ({r_ty}){{ .is_ok = false }};");
                    }
                    Type::Unit => self.out.push_str("return;\n"),
                }
            }
        }
        self.pop_scope();
        self.out.push_str("}\n\n");
        self.in_task_fn = saved_in_task;
        self.loop_depth = saved_loop_depth;
    }

    fn emit_test_fn(&mut self, idx: usize, test: &chant_core::ir::IrTest) {
        self.dyn_text_vars.clear();
        self.mut_param_vars.clear();
        self.active_stream_cleanups.clear();
        self.active_loop_marks.clear();
        self.active_defers.clear();
        let saved_loop_depth = self.loop_depth;
        self.loop_depth = 0;
        self.current_test_name = Some(test.name.clone());
        let _ = writeln!(self.out, "static bool chant_test_{idx}(void) {{");
        self.push_scope();
        self.emit_block(&test.body, 1);
        self.emit_defers(1);
        self.active_defers.clear();
        self.pop_scope();
        self.indent(1);
        let _ = writeln!(
            self.out,
            "printf(\"PASS  {}\\n\");",
            escape_c_fmt(&test.name)
        );
        self.indent(1);
        self.out.push_str("return true;\n}\n\n");
        self.current_test_name = None;
        self.loop_depth = saved_loop_depth;
    }

    fn push_scope(&mut self) {
        self.declared_vars.push(HashMap::new());
        self.slice_vars.push(HashSet::new());
        self.cstr_lens.push(HashMap::new());
        self.immutable_vars.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        self.declared_vars.pop();
        self.slice_vars.pop();
        self.cstr_lens.pop();
        self.immutable_vars.pop();
    }

    fn lookup_var(&self, name: &str) -> Option<(String, Type)> {
        for scope in self.declared_vars.iter().rev() {
            if let Some((c, ty, _)) = scope.get(name) {
                return Some((c.clone(), *ty));
            }
        }
        None
    }

    fn lookup_var_depth(&self, name: &str) -> Option<usize> {
        for scope in self.declared_vars.iter().rev() {
            if let Some((_, _, d)) = scope.get(name) {
                return Some(*d);
            }
        }
        None
    }

    fn is_outer_var(&self, name: &str) -> bool {
        self.lookup_var_depth(name)
            .is_some_and(|d| d < self.loop_depth)
    }

    fn is_slice_var(&self, c_name: &str) -> bool {
        self.slice_vars.iter().rev().any(|s| s.contains(c_name))
    }

    fn lookup_cstr_len(&self, c_name: &str) -> Option<String> {
        for scope in self.cstr_lens.iter().rev() {
            if let Some(len_var) = scope.get(c_name) {
                return Some(len_var.clone());
            }
        }
        None
    }

    fn is_immutable_var(&self, name: &str) -> bool {
        self.immutable_vars.iter().rev().any(|s| s.contains(name))
    }

    fn is_immutable_text_source(&self, val: &IrValue) -> bool {
        match val {
            IrValue::ConstText(_) => true,
            IrValue::Var(name) => self.is_immutable_var(name),
            IrValue::Temp(id) => self.slice_temps.contains(id),
            _ => false,
        }
    }

    fn is_slice_or_len_val(&self, val: &IrValue) -> bool {
        match val {
            IrValue::Temp(id) => self.slice_temps.contains(id),
            IrValue::Var(name) => {
                let c_name = self.lookup_c_var(name);
                self.is_slice_var(&c_name)
                    || self.lookup_cstr_len(&c_name).is_some()
                    || self.lookup_var_type(name) == Type::Slice
            }
            _ => false,
        }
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
            scope.insert(name.to_string(), (c_ident.clone(), ty, self.loop_depth));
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
            IrValue::ConstEnum { enum_id, .. } => Type::Enum(*enum_id),
            IrValue::EmbeddedAsset { .. } => Type::Slice,
            IrValue::Args => Type::List(Some(ElemType::Text)),
            IrValue::Temp(id) => self.temp_types.get(id).copied().unwrap_or(Type::Text),
            IrValue::Var(name) | IrValue::MutRef(name) => self.lookup_var_type(name),
        }
    }

    fn val_to_c(&self, val: &IrValue) -> String {
        match val {
            IrValue::ConstNum(n) => format_c_num(*n),
            IrValue::ConstText(s) => {
                if let Some(idx) = self.interned_strs.get(s) {
                    format!("__chant_str_{idx}")
                } else {
                    format!("\"{}\"", escape_c_str(s))
                }
            }
            IrValue::ConstFlag(b) => (if *b { "true" } else { "false" }).to_string(),
            IrValue::ConstEnum {
                enum_id,
                variant_id,
            } => {
                let def = &self.enums[*enum_id as usize];
                let vname = &def.variants[*variant_id as usize];
                format!("CHANT_ENUM_{}_{vname}", def.name)
            }
            IrValue::EmbeddedAsset { id, len } => {
                format!("((ChantSlice){{ (const char *)_chant_asset_{id}, {len}u }})")
            }
            IrValue::Temp(id) => {
                if let Some(expr) = self.inlined_exprs.get(id) {
                    expr.clone()
                } else if self.slice_temps.contains(id) {
                    format!("chant_slice_cstr(_t{id})")
                } else {
                    format!("_t{id}")
                }
            }
            IrValue::Var(name) => {
                let c_name = self.lookup_c_var(name);
                if self.mut_param_vars.contains(name) {
                    return format!("(*{c_name})");
                }
                if self.is_slice_var(&c_name) {
                    format!("chant_slice_cstr({c_name})")
                } else {
                    c_name
                }
            }
            IrValue::MutRef(name) => {
                let c_name = self.lookup_c_var(name);
                if self.mut_param_vars.contains(name) {
                    c_name
                } else {
                    format!("(&{c_name})")
                }
            }
            IrValue::Args => "chant_cli_args".to_string(),
        }
    }

    fn val_as_slice_expr(&self, val: &IrValue) -> String {
        match val {
            IrValue::ConstText(s) => {
                if let Some(idx) = self.interned_strs.get(s) {
                    format!("((ChantSlice){{ __chant_str_{idx}, {}u }})", s.len())
                } else {
                    format!("((ChantSlice){{ \"{}\", {}u }})", escape_c_str(s), s.len())
                }
            }
            IrValue::EmbeddedAsset { id, len } => {
                format!("((ChantSlice){{ (const char *)_chant_asset_{id}, {len}u }})")
            }
            IrValue::Temp(id) => {
                if self.slice_temps.contains(id) {
                    format!("_t{id}")
                } else {
                    format!("chant_cstr_slice(_t{id})")
                }
            }
            IrValue::Var(name) => {
                let c_name = self.lookup_c_var(name);
                if self.is_slice_var(&c_name) || self.lookup_var_type(name) == Type::Slice {
                    c_name
                } else if let Some(len_var) = self.lookup_cstr_len(&c_name) {
                    format!("((ChantSlice){{ {c_name}, {len_var} }})")
                } else {
                    format!("chant_cstr_slice({c_name})")
                }
            }
            _ => format!("chant_cstr_slice({})", self.val_to_c(val)),
        }
    }

    fn val_to_perm_c(&self, val: &IrValue) -> String {
        match val {
            IrValue::ConstText(s) => {
                if let Some(idx) = self.interned_strs.get(s) {
                    format!("__chant_str_{idx}")
                } else {
                    format!("\"{}\"", escape_c_str(s))
                }
            }
            IrValue::Temp(id) if self.slice_temps.contains(id) => {
                format!("chant_arena_persist_dup(_t{id}.ptr, _t{id}.len)")
            }
            IrValue::Var(name) => {
                let c_name = self.lookup_c_var(name);
                if self.is_slice_var(&c_name) {
                    format!("chant_arena_persist_dup({c_name}.ptr, {c_name}.len)")
                } else if let Some(len_var) = self.lookup_cstr_len(&c_name) {
                    format!("chant_arena_persist_dup({c_name}, {len_var})")
                } else {
                    format!("chant_arena_persist_cstr({c_name})")
                }
            }
            _ => format!("chant_arena_persist_cstr({})", self.val_to_c(val)),
        }
    }

    fn emit_prelude(&mut self) {
        self.out.push_str("#ifndef _DEFAULT_SOURCE\n#define _DEFAULT_SOURCE\n#endif\n");
        if self.usage.needs_posix() {
            self.out.push_str("#define _POSIX_C_SOURCE 200809L\n");
        }
        if self.usage.uses_to_number
            || self.usage.uses_exec
            || self.usage.uses_capture_exec
            || self.usage.uses_sleep
        {
            self.out.push_str("#include <errno.h>\n");
        }
        if self.usage.uses_text_map
            || self.usage.uses_num_map
            || self.usage.uses_perm_intern
            || self.usage.uses_perm_dup
            || self.usage.uses_int_math
        {
            self.out.push_str("#include <stdint.h>\n");
        }
        if self.usage.uses_now || self.usage.uses_timestamp || self.usage.uses_sleep {
            self.out.push_str("#include <time.h>\n");
        }
        if self.usage.uses_interp {
            self.out.push_str("#include <stdarg.h>\n");
        }
        let needs_stdio = self.usage.uses_stdio
            || self.usage.uses_interp
            || self.usage.uses_fmt_double
            || self.usage.uses_ask
            || self.usage.uses_to_number
            || self.usage.uses_to_flag
            || self.usage.uses_text_list
            || self.usage.uses_num_list
            || self.usage.uses_flag_list
            || self.usage.uses_text_map
            || self.usage.uses_num_map
            || self.usage.needs_stream_lines()
            || self.usage.uses_each_file_line
            || self.usage.uses_read_text
            || self.usage.uses_write
            || self.usage.uses_files_in
            || self.usage.uses_tests
            || self.usage.uses_stdin_line
            || self.usage.uses_fs;
        self.out.push_str("#include <stdbool.h>\n#include <stdint.h>\n");
        if needs_stdio {
            self.out.push_str("#include <stdio.h>\n");
        }
        self.out.push_str("#include <stdlib.h>\n#include <string.h>\n");
        if self.usage.uses_exec || self.usage.uses_capture_exec || self.usage.uses_cmd {
            self.out.push_str("#include <sys/wait.h>\n");
        }
        if self.usage.uses_cmd {
            self.out.push_str("#include <poll.h>\n#include <time.h>\n#include <fcntl.h>\n#include <signal.h>\n#include <errno.h>\n");
        } else if self.usage.uses_signal {
            self.out.push_str("#include <signal.h>\n");
        }
        if self.usage.uses_fs && !self.usage.uses_cmd {
            self.out.push_str("#include <errno.h>\n");
        }
        if self.usage.uses_env_fn && !self.usage.uses_cmd && !self.usage.uses_fs {
            self.out.push_str("#include <errno.h>\n");
        }
        if self.usage.uses_exec
            || self.usage.uses_capture_exec
            || self.usage.uses_exists
            || self.usage.uses_each_file_line
            || self.usage.uses_loop_show
            || self.usage.uses_cmd
            || self.usage.uses_fs
        {
            self.out.push_str("#include <unistd.h>\n");
        }
        if self.usage.uses_fs || self.usage.uses_glob || self.usage.uses_cmd {
            self.out.push_str("#ifndef _WIN32\n#include <sys/stat.h>\n#endif\n");
        }
        if self.usage.uses_each_file_line {
            self.out.push_str(
                "#ifndef _WIN32\n#include <fcntl.h>\n#include <sys/mman.h>\n#include <sys/stat.h>\n#endif\n",
            );
        }
        if self.usage.uses_regex {
            self.out.push_str("#include <regex.h>\n");
        }
        if self.usage.uses_files_in || self.usage.uses_fs || self.usage.uses_glob {
            self.out.push_str(
                "#ifdef _WIN32\n#include <windows.h>\n#else\n#include <dirent.h>\n#endif\n",
            );
        } else if self.usage.uses_sleep {
            self.out.push_str("#ifdef _WIN32\n#include <windows.h>\n#endif\n");
        }
        self.out.push('\n');
        self.out
            .push_str(include_str!("../../../runtime/chant_compat.h"));
        self.out.push('\n');
        self.out.push_str(
            r#"#ifdef CHANT_TRACE_MEM
CHANT_UNUSED static size_t chant_trace_allocs = 0;
CHANT_UNUSED static size_t chant_trace_bytes = 0;
CHANT_UNUSED static size_t chant_trace_live_bytes = 0;
CHANT_UNUSED static size_t chant_trace_peak_bytes = 0;
CHANT_UNUSED static size_t chant_trace_resets = 0;
CHANT_UNUSED static void chant_trace_mem_report(void) {
    fprintf(stderr, "[chant:trace-mem] allocs=%zu total_bytes=%zu peak_bytes=%zu arena_resets=%zu\n",
            chant_trace_allocs, chant_trace_bytes, chant_trace_peak_bytes, chant_trace_resets);
}
#endif

"#,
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

        if self.usage.needs_slice_type() {
            self.out.push_str(
                "typedef struct {\n    const char *ptr;\n    size_t len;\n} ChantSlice;\n\n",
            );
        }

        if self.usage.uses_text_list {
            self.out.push_str(
                "typedef struct {\n    char **items;\n    size_t len;\n    size_t cap;\n    bool persist;\n} ChantTextListData;\ntypedef ChantTextListData *ChantTextList;\n\n",
            );
        }
        if self.usage.uses_num_list {
            self.out.push_str(
                "typedef struct {\n    double *items;\n    size_t len;\n    size_t cap;\n    bool persist;\n} ChantNumListData;\ntypedef ChantNumListData *ChantNumList;\n\n",
            );
        }
        if self.usage.uses_flag_list {
            self.out.push_str(
                "typedef struct {\n    bool *items;\n    size_t len;\n    size_t cap;\n    bool persist;\n} ChantFlagListData;\ntypedef ChantFlagListData *ChantFlagList;\n\n",
            );
        }
        if self.usage.uses_text_map || self.usage.uses_num_map {
            self.out.push_str(
                "static char CHANT_TOMB_SENTINEL = 0;\n#define CHANT_TOMBSTONE (&CHANT_TOMB_SENTINEL)\n#define CHANT_KEY_VALID(k) ((k) != NULL && (k) != CHANT_TOMBSTONE)\n\n",
            );
        }
        if self.usage.uses_text_map {
            self.out.push_str(
                "typedef struct {\n    char **keys;\n    size_t *klens;\n    char **vals;\n    size_t len;\n    size_t used;\n    size_t cap;\n    bool persist;\n} ChantTextMapData;\ntypedef ChantTextMapData *ChantTextMap;\n\n",
            );
        }
        if self.usage.uses_num_map {
            self.out.push_str(
                "typedef struct {\n    char **keys;\n    size_t *klens;\n    double *vals;\n    size_t len;\n    size_t used;\n    size_t cap;\n    bool persist;\n} ChantNumMapData;\ntypedef ChantNumMapData *ChantNumMap;\n\n",
            );
        }

        if self.usage.uses_buf_writer {
            self.out.push_str(
                r#"typedef struct {
    int fd;
    size_t pos;
    unsigned char buf[4096];
} ChantBufWriter;
static ChantBufWriter chant_bw_slots[4] = {
    { 1, 0u, {0} },
    { 2, 0u, {0} },
    { 1, 0u, {0} },
    { 1, 0u, {0} }
};
static inline double chant_buf_writer_new(double fd_num) {
    int fd = (int)fd_num;
    size_t idx = (fd == 2) ? 1u : 0u;
    chant_bw_slots[idx].fd = fd;
    chant_bw_slots[idx].pos = 0u;
    return (double)idx;
}
static inline bool chant_buf_writer_flush_id(double id_num) {
    size_t idx = (size_t)id_num;
    if (CHANT_UNLIKELY(idx >= 4u)) return false;
    ChantBufWriter *w = &chant_bw_slots[idx];
    if (w->pos > 0u) {
        chant_write_fd(w->fd, w->buf, w->pos);
        w->pos = 0u;
    }
    return true;
}
static inline bool chant_buf_writer_write_id(double id_num, ChantSlice s) {
    size_t idx = (size_t)id_num;
    if (CHANT_UNLIKELY(idx >= 4u)) return false;
    ChantBufWriter *w = &chant_bw_slots[idx];
    if (s.len == 0u) return true;
    if (w->pos + s.len > sizeof(w->buf)) {
        chant_buf_writer_flush_id(id_num);
    }
    if (s.len >= sizeof(w->buf)) {
        chant_write_fd(w->fd, s.ptr, s.len);
        return true;
    }
    memcpy(w->buf + w->pos, s.ptr, s.len);
    w->pos += s.len;
    return true;
}
"#,
            );
        }

        self.out.push_str(
            "CHANT_UNUSED CHANT_COLD static void chant_stop(const char *msg) {\n    chant_write_fd(2, \"Error: \", 7u);\n    if (msg) chant_write_fd(2, msg, strlen(msg));\n    chant_write_fd(2, \"\\n\", 1u);\n    exit(1);\n}\n\n",
        );

        if self.usage.needs_arena() {
            self.out.push_str(
                r#"typedef struct ChantArenaChunk {
    struct ChantArenaChunk *next;
    size_t used;
    size_t cap;
    size_t total_cap;
    size_t high_water;
    unsigned char data[];
} ChantArenaChunk;

typedef struct {
    ChantArenaChunk *head;
} ChantArena;

typedef struct {
    ChantArenaChunk *chunk;
    size_t used;
} ChantArenaMark;

static ChantArena chant_arena = { NULL };
static ChantArena chant_perm_arena = { NULL };
static int chant_atexit_registered = 0;
"#,
            );
            if self.usage.uses_perm_intern {
                self.out.push_str(
                    r#"typedef struct {
    char *ptr;
    size_t len;
    uint64_t hash;
} ChantInternSlot;
static ChantInternSlot *chant_intern_slots = NULL;
static size_t chant_intern_cap = 0;
static size_t chant_intern_used = 0;
"#,
                );
            }
            self.out.push_str(
                r#"
static void chant_arena_free_chain(ChantArena *a) {
    ChantArenaChunk *c = a->head;
    while (c) {
        ChantArenaChunk *next = c->next;
        CHANT_ASAN_UNPOISON(c->data, c->cap);
        chant_page_free(c, c->total_cap);
        c = next;
    }
    a->head = NULL;
}

static void chant_arena_destroy(void) {
    chant_arena_free_chain(&chant_arena);
    chant_arena_free_chain(&chant_perm_arena);
"#,
            );
            if self.usage.uses_perm_intern {
                self.out.push_str(
                    "    free(chant_intern_slots);\n    chant_intern_slots = NULL;\n    chant_intern_cap = 0;\n    chant_intern_used = 0;\n",
                );
            }
            self.out.push_str(
                r#"}

static void *chant_arena_alloc_in(ChantArena *a, size_t sz) {
    size_t aligned = (sz == 0u ? 8u : (sz + 7u) & ~(size_t)7u);
#if CHANT_HAS_ASAN
    size_t step = aligned + 16u;
#else
    size_t step = aligned;
#endif
    ChantArenaChunk *c = a->head;
    if (CHANT_UNLIKELY(!c || c->used + step > c->cap)) {
        size_t min_cap = step > 4096u ? step : 4096u;
        size_t total_cap = chant_align_page(sizeof(ChantArenaChunk) + min_cap);
        ChantArenaChunk *nc = (ChantArenaChunk *)chant_page_alloc(total_cap);
        if (CHANT_UNLIKELY(!nc)) chant_stop("Out of memory");
        nc->next = c;
        nc->used = 0;
        nc->cap = total_cap - sizeof(ChantArenaChunk);
        nc->total_cap = total_cap;
        nc->high_water = 0;
        CHANT_ASAN_POISON(nc->data, nc->cap);
        a->head = nc;
        if (!chant_atexit_registered) {
            atexit(chant_arena_destroy);
            chant_atexit_registered = 1;
        }
        c = nc;
    }
    void *ptr = c->data + c->used;
    c->used += step;
    if (c->used > c->high_water) c->high_water = c->used;
    CHANT_ASAN_UNPOISON(ptr, sz);
#ifdef CHANT_TRACE_MEM
    chant_trace_allocs++;
    chant_trace_bytes += aligned;
    chant_trace_live_bytes += aligned;
    if (chant_trace_live_bytes > chant_trace_peak_bytes) {
        chant_trace_peak_bytes = chant_trace_live_bytes;
    }
#endif
    return ptr;
}

static inline void *chant_arena_alloc(size_t sz) {
    return chant_arena_alloc_in(&chant_arena, sz);
}

CHANT_UNUSED static inline void *chant_perm_alloc(size_t sz) {
    return chant_arena_alloc_in(&chant_perm_arena, sz);
}

CHANT_UNUSED static inline void *chant_choose_alloc(bool persist, size_t sz) {
    return chant_arena_alloc_in(persist ? &chant_perm_arena : &chant_arena, sz);
}

CHANT_UNUSED static inline ChantArenaMark chant_arena_mark(void) {
    ChantArenaMark m = { chant_arena.head, chant_arena.head ? chant_arena.head->used : 0 };
    return m;
}

CHANT_UNUSED static void chant_arena_trim(void) {
    ChantArenaChunk *c = chant_arena.head;
    if (!c) return;
    uintptr_t base = (uintptr_t)c;
    uintptr_t used_end = chant_align_page((uintptr_t)(c->data + c->used));
    uintptr_t hw_end = chant_align_page((uintptr_t)(c->data + c->high_water));
    uintptr_t max_end = base + c->total_cap;
    if (hw_end > max_end) hw_end = max_end;
    if (hw_end > used_end) {
        chant_page_trim((void *)used_end, (size_t)(hw_end - used_end));
    }
    c->high_water = c->used;
}

CHANT_UNUSED static void chant_arena_reset(ChantArenaMark m) {
#ifdef CHANT_TRACE_MEM
    chant_trace_resets++;
#endif
    while (chant_arena.head && chant_arena.head != m.chunk) {
        ChantArenaChunk *old = chant_arena.head;
        chant_arena.head = old->next;
        CHANT_ASAN_UNPOISON(old->data, old->cap);
        chant_page_free(old, old->total_cap);
    }
    if (chant_arena.head) {
        if (chant_arena.head->used > m.used) {
            CHANT_ASAN_POISON(
                chant_arena.head->data + m.used,
                chant_arena.head->used - m.used
            );
        }
        chant_arena.head->used = m.used;
        if (chant_arena.head->high_water >= 65536u) {
            chant_arena_trim();
        }
    }
}

"#,
            );
            if self.usage.uses_perm_dup || self.usage.uses_perm_intern {
                self.out.push_str(
                    r#"CHANT_UNUSED static bool chant_in_perm_arena(const char *p, size_t len) {
    if (!p) return false;
    uintptr_t pu = (uintptr_t)p;
    for (ChantArenaChunk *c = chant_perm_arena.head; c; c = c->next) {
        uintptr_t lo = (uintptr_t)c->data;
        uintptr_t hi = lo + (uintptr_t)c->used;
        if (pu >= lo && pu < hi && (size_t)(hi - pu) > len && (len == 0 || p[len] == '\0')) {
            return true;
        }
    }
    return false;
}

"#,
                );
            }
        }

        if self.usage.uses_cli_args {
            if self.multi_tu {
                self.out
                    .push_str("extern ChantTextList chant_cli_args;\n\n");
            } else {
                self.out
                    .push_str("static ChantTextList chant_cli_args = NULL;\n\n");
            }
        }

        if self.usage.uses_perm_intern {
            self.out.push_str(
                r#"static char *chant_intern_short(const char * restrict s, size_t len) {
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < len; i++) {
        h ^= (unsigned char)s[i];
        h *= 1099511628211ULL;
    }
    if (CHANT_UNLIKELY(!chant_intern_slots || (chant_intern_used + 1u) * 10u >= chant_intern_cap * 7u)) {
        size_t new_cap = chant_intern_cap == 0 ? 128u : chant_intern_cap * 2u;
        ChantInternSlot *ns = (ChantInternSlot *)calloc(new_cap, sizeof(ChantInternSlot));
        if (CHANT_UNLIKELY(!ns)) chant_stop("Out of memory");
        if (chant_intern_slots) {
            for (size_t i = 0; i < chant_intern_cap; i++) {
                if (chant_intern_slots[i].ptr) {
                    size_t idx = (size_t)(chant_intern_slots[i].hash & (new_cap - 1u));
                    while (ns[idx].ptr) idx = (idx + 1u) & (new_cap - 1u);
                    ns[idx] = chant_intern_slots[i];
                }
            }
            free(chant_intern_slots);
        }
        chant_intern_slots = ns;
        chant_intern_cap = new_cap;
    }
    size_t idx = (size_t)(h & (chant_intern_cap - 1u));
    while (chant_intern_slots[idx].ptr) {
        if (chant_intern_slots[idx].hash == h && chant_intern_slots[idx].len == len &&
            (len == 0 || memcmp(chant_intern_slots[idx].ptr, s, len) == 0)) {
            return chant_intern_slots[idx].ptr;
        }
        idx = (idx + 1u) & (chant_intern_cap - 1u);
    }
    char *copy = (char *)chant_arena_alloc_in(&chant_perm_arena, len + 1u);
    if (len > 0) memcpy(copy, s, len);
    copy[len] = '\0';
    chant_intern_slots[idx].ptr = copy;
    chant_intern_slots[idx].len = len;
    chant_intern_slots[idx].hash = h;
    chant_intern_used++;
    return copy;
}

"#,
            );
        }

        if self.usage.needs_strndup() {
            let perm_check = if self.usage.uses_perm_dup || self.usage.uses_perm_intern {
                "    if (persist && chant_in_perm_arena(s, len)) return (char *)(uintptr_t)s;\n"
            } else {
                ""
            };
            let hook = if self.usage.uses_perm_intern {
                "    if (persist && len <= 64u) return chant_intern_short(s, len);\n"
            } else {
                ""
            };
            let _ = write!(
                self.out,
                "CHANT_UNUSED static char *chant_arena_strndup_in(bool persist, const char * restrict s, size_t len) {{\n{perm_check}{hook}    char *copy = (char *)chant_choose_alloc(persist, len + 1);\n    if (len > 0) memcpy(copy, s, len);\n    copy[len] = '\\0';\n    return copy;\n}}\n\n"
            );
            self.out.push_str(
                r#"CHANT_UNUSED static inline char *chant_arena_strndup(const char * restrict s, size_t len) {
    return chant_arena_strndup_in(false, s, len);
}

CHANT_UNUSED static inline char *chant_perm_strndup(const char * restrict s, size_t len) {
    return chant_arena_strndup_in(true, s, len);
}

CHANT_UNUSED static inline char *chant_arena_persist_dup(const char * restrict s, size_t len) {
    return chant_arena_strndup_in(true, s, len);
}

"#,
            );
        }

        if self.usage.needs_strdup() {
            let perm_check = if self.usage.uses_perm_dup || self.usage.uses_perm_intern {
                "    if (persist && chant_in_perm_arena(s, 0u)) return (char *)(uintptr_t)s;\n"
            } else {
                ""
            };
            let hook = if self.usage.uses_perm_intern {
                "    if (persist && n - 1u <= 64u) return chant_intern_short(s, n - 1u);\n"
            } else {
                ""
            };
            let _ = write!(
                self.out,
                "CHANT_UNUSED static char *chant_arena_strdup_in(bool persist, const char * restrict s) {{\n{perm_check}    size_t n = strlen(s) + 1;\n{hook}    char *copy = (char *)chant_choose_alloc(persist, n);\n    memcpy(copy, s, n);\n    return copy;\n}}\n\n"
            );
            self.out.push_str(
                r#"CHANT_UNUSED static inline char *chant_arena_strdup(const char * restrict s) {
    return chant_arena_strdup_in(false, s);
}

CHANT_UNUSED static inline char *chant_perm_strdup(const char * restrict s) {
    return chant_arena_strdup_in(true, s);
}

CHANT_UNUSED static inline char *chant_arena_persist_cstr(const char * restrict s) {
    if (!s) return "";
    return chant_arena_strdup_in(true, s);
}

"#,
            );
        }

        if self.usage.needs_slice_type() {
            self.out.push_str(
                r#"CHANT_UNUSED static inline ChantSlice chant_cstr_slice(const char *s) {
    ChantSlice sl = { s ? s : "", s ? strlen(s) : 0 };
    return sl;
}

CHANT_UNUSED static inline bool chant_slice_eq(ChantSlice a, ChantSlice b) {
    return a.len == b.len && (a.len == 0 || memcmp(a.ptr, b.ptr, a.len) == 0);
}

CHANT_UNUSED static inline ChantSlice chant_slice_range(
    ChantSlice s, double start, bool has_start, double end, bool has_end
) {
    size_t lo = (!has_start || start <= 0.0) ? 0u : (size_t)start;
    size_t hi = !has_end ? s.len : (end <= 0.0 ? 0u : (size_t)end);
    if (CHANT_UNLIKELY(lo > s.len)) lo = s.len;
    if (CHANT_UNLIKELY(hi > s.len)) hi = s.len;
    if (CHANT_UNLIKELY(hi < lo)) hi = lo;
    return (ChantSlice){ s.ptr + lo, hi - lo };
}

CHANT_UNUSED static inline double chant_byte_at(ChantSlice s, double idx) {
    if (CHANT_UNLIKELY(idx < 0.0 || (size_t)idx >= s.len)) return -1.0;
    return (double)(unsigned char)s.ptr[(size_t)idx];
}

"#,
            );
            if self.usage.needs_strndup() {
                self.out.push_str(
                    r#"CHANT_UNUSED static inline const char *chant_slice_cstr(ChantSlice s) {
    if (!s.ptr || s.len == 0) return "";
    return chant_arena_strndup(s.ptr, s.len);
}

"#,
                );
            }
        }

        if self.usage.uses_text_list {
            self.out.push_str(
                r#"CHANT_UNUSED static ChantTextList chant_text_list_new(bool persist) {
    ChantTextList l = (ChantTextList)chant_choose_alloc(persist, sizeof(ChantTextListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    l->persist = persist;
    return l;
}

CHANT_UNUSED static void chant_text_list_add(ChantTextList l, const char *s) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        char **new_items = (char **)chant_choose_alloc(l->persist, next * sizeof(char *));
        if (l->len > 0) memcpy(new_items, l->items, l->len * sizeof(char *));
        l->items = new_items;
        l->cap = next;
    }
    l->items[l->len++] = chant_arena_strdup_in(l->persist, s);
}

CHANT_UNUSED static void chant_text_list_add_n(ChantTextList l, const char *s, size_t len) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        char **new_items = (char **)chant_choose_alloc(l->persist, next * sizeof(char *));
        if (l->len > 0) memcpy(new_items, l->items, l->len * sizeof(char *));
        l->items = new_items;
        l->cap = next;
    }
    l->items[l->len++] = chant_arena_strndup_in(l->persist, s, len);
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
    if (CHANT_UNLIKELY(!l || idx < 0.0)) return def;
    size_t i = (size_t)idx;
    if (CHANT_UNLIKELY((double)i != idx || i >= l->len)) return def;
    return l->items[i];
}

"#,
                );
            }
            if self.usage.uses_text_list_get {
                self.out.push_str(
                    r#"static inline int chant_text_list_get(ChantTextList l, double idx, const char ** restrict out) {
    if (CHANT_UNLIKELY(!l || idx < 0.0)) return 0;
    size_t i = (size_t)idx;
    if (CHANT_UNLIKELY((double)i != idx || i >= l->len)) return 0;
    *out = l->items[i];
    return 1;
}

"#,
                );
            }
        }

        if self.usage.uses_num_list {
            self.out.push_str(
                r#"static ChantNumList chant_num_list_new(bool persist) {
    ChantNumList l = (ChantNumList)chant_choose_alloc(persist, sizeof(ChantNumListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    l->persist = persist;
    return l;
}

static void chant_num_list_add(ChantNumList l, double v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        double *new_items = (double *)chant_choose_alloc(l->persist, next * sizeof(double));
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
    if (CHANT_UNLIKELY(!l || idx < 0.0)) return def;
    size_t i = (size_t)idx;
    if (CHANT_UNLIKELY((double)i != idx || i >= l->len)) return def;
    return l->items[i];
}

"#,
                );
            }
            if self.usage.uses_num_list_get {
                self.out.push_str(
                    r#"static inline int chant_num_list_get(ChantNumList l, double idx, double * restrict out) {
    if (CHANT_UNLIKELY(!l || idx < 0.0)) return 0;
    size_t i = (size_t)idx;
    if (CHANT_UNLIKELY((double)i != idx || i >= l->len)) return 0;
    *out = l->items[i];
    return 1;
}

"#,
                );
            }
        }

        if self.usage.uses_flag_list {
            self.out.push_str(
                r#"static ChantFlagList chant_flag_list_new(bool persist) {
    ChantFlagList l = (ChantFlagList)chant_choose_alloc(persist, sizeof(ChantFlagListData));
    l->items = NULL;
    l->len = 0;
    l->cap = 0;
    l->persist = persist;
    return l;
}

static void chant_flag_list_add(ChantFlagList l, bool v) {
    if (l->len == l->cap) {
        size_t next = l->cap == 0 ? 4 : l->cap * 2;
        bool *new_items = (bool *)chant_choose_alloc(l->persist, next * sizeof(bool));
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
    if (CHANT_UNLIKELY(!l || idx < 0.0)) return def;
    size_t i = (size_t)idx;
    if (CHANT_UNLIKELY((double)i != idx || i >= l->len)) return def;
    return l->items[i];
}

"#,
                );
            }
            if self.usage.uses_flag_list_get {
                self.out.push_str(
                    r#"static inline int chant_flag_list_get(ChantFlagList l, double idx, bool * restrict out) {
    if (CHANT_UNLIKELY(!l || idx < 0.0)) return 0;
    size_t i = (size_t)idx;
    if (CHANT_UNLIKELY((double)i != idx || i >= l->len)) return 0;
    *out = l->items[i];
    return 1;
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
                r#"CHANT_UNUSED static double chant_timestamp(void) {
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

        if self.usage.uses_int_math {
            self.out.push_str(
                r#"CHANT_UNUSED static inline double chant_shl(double a, double b) {
    long long sh = (long long)(b);
    if (CHANT_UNLIKELY(sh < 0 || sh >= 64)) return 0.0;
    return (double)((long long)((uint64_t)(long long)(a) << (unsigned)sh));
}
CHANT_UNUSED static inline double chant_shr(double a, double b) {
    long long sh = (long long)(b);
    if (CHANT_UNLIKELY(sh < 0 || sh >= 64)) return 0.0;
    return (double)((long long)(a) >> (unsigned)sh);
}
"#,
            );
            self.out.push_str(
                r#"CHANT_UNUSED static inline double chant_div_guard(double a, double b, const char *file, int line) {
#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)
    if (CHANT_UNLIKELY(b == 0.0)) {
        fprintf(stderr, "panic: division by zero at %s:%d\n", file, line);
        exit(1);
    }
#else
    (void)file;
    (void)line;
#endif
    return a / b;
}
CHANT_UNUSED static inline double chant_mod_guard(double a, double b, const char *file, int line) {
#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)
    long long li = (long long)a;
    long long ri = (long long)b;
    if (CHANT_UNLIKELY(ri == 0)) {
        fprintf(stderr, "panic: division by zero at %s:%d\n", file, line);
        exit(1);
    }
    if (CHANT_UNLIKELY(li == INT64_MIN && ri == -1)) {
        return 0.0;
    }
    return (double)(li % ri);
#else
    (void)file;
    (void)line;
    return (double)((long long)a % (long long)b);
#endif
}
CHANT_UNUSED static inline double chant_checked_div(double a, double b) {
#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)
    if (CHANT_UNLIKELY(b == 0.0)) {
        fprintf(stderr, "Error: Division by zero in checked_div\n");
        exit(1);
    }
#endif
    return a / b;
}
CHANT_UNUSED static inline double chant_wrapping_add(double a, double b) {
    return (double)((long long)((uint64_t)(long long)(a) + (uint64_t)(long long)(b)));
}
CHANT_UNUSED static inline double chant_wrapping_sub(double a, double b) {
    return (double)((long long)((uint64_t)(long long)(a) - (uint64_t)(long long)(b)));
}
CHANT_UNUSED static inline double chant_wrapping_mul(double a, double b) {
    return (double)((long long)((uint64_t)(long long)(a) * (uint64_t)(long long)(b)));
}
CHANT_UNUSED static inline double chant_checked_add(double a, double b) {
#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)
    long long r = 0;
    if (CHANT_UNLIKELY(CHANT_ADD_OVERFLOW((long long)(a), (long long)(b), &r))) {
        chant_stop("Integer overflow in checked_add");
    }
    return (double)r;
#else
    return (double)((long long)(a) + (long long)(b));
#endif
}
CHANT_UNUSED static inline double chant_checked_sub(double a, double b) {
#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)
    long long r = 0;
    if (CHANT_UNLIKELY(CHANT_SUB_OVERFLOW((long long)(a), (long long)(b), &r))) {
        chant_stop("Integer overflow in checked_sub");
    }
    return (double)r;
#else
    return (double)((long long)(a) - (long long)(b));
#endif
}
CHANT_UNUSED static inline double chant_checked_mul(double a, double b) {
#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)
    long long r = 0;
    if (CHANT_UNLIKELY(CHANT_MUL_OVERFLOW((long long)(a), (long long)(b), &r))) {
        chant_stop("Integer overflow in checked_mul");
    }
    return (double)r;
#else
    return (double)((long long)(a) * (long long)(b));
#endif
}

"#,
            );
        }

        self.out.push_str(
            r#"#if !defined(CHANT_FAST_MATH) || defined(CHANT_CHECKED_MATH)
#ifndef CHANT_MAX_RECURSION_DEPTH
#define CHANT_MAX_RECURSION_DEPTH 1024u
#endif
"#,
        );
        if self.multi_tu {
            self.out.push_str("extern size_t chant_recursion_depth;\n");
        } else {
            self.out.push_str("CHANT_UNUSED static size_t chant_recursion_depth = 0;\n");
        }
        self.out.push_str(
            r#"CHANT_UNUSED static inline void chant_recursion_enter(void) {
    if (CHANT_UNLIKELY(++chant_recursion_depth > CHANT_MAX_RECURSION_DEPTH)) {
        chant_stop("Recursion depth exceeded");
    }
}
CHANT_UNUSED static inline void chant_recursion_exit(void) {
    if (chant_recursion_depth > 0u) chant_recursion_depth--;
}
#else
#define chant_recursion_enter() ((void)0)
#define chant_recursion_exit() ((void)0)
#endif
"#,
        );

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
                r#"static ChantTextList chant_split_slice(ChantSlice s, ChantSlice sep, bool persist) {
    ChantTextList out = chant_text_list_new(persist);
    if (!s.ptr) return out;
    if (sep.len == 0) {
        for (size_t i = 0; i < s.len; i++) {
            if (out->len == out->cap) {
                size_t next = out->cap == 0 ? 8 : out->cap * 2;
                char **ni = (char **)chant_choose_alloc(persist, next * sizeof(char *));
                if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
                out->items = ni;
                out->cap = next;
            }
            out->items[out->len++] = chant_arena_strndup_in(persist, s.ptr + i, 1);
        }
        return out;
    }
    const char *p = s.ptr;
    const char *end = s.ptr + s.len;
    for (;;) {
        const char *hit = NULL;
        size_t rem = (size_t)(end - p);
        if (sep.len == 1) {
            hit = rem > 0 ? (const char *)memchr(p, (unsigned char)sep.ptr[0], rem) : NULL;
        } else if (rem >= sep.len) {
            for (size_t i = 0; i + sep.len <= rem; i++) {
                if (p[i] == sep.ptr[0] && memcmp(p + i, sep.ptr, sep.len) == 0) {
                    hit = p + i;
                    break;
                }
            }
        }
        size_t part_len = hit ? (size_t)(hit - p) : rem;
        if (out->len == out->cap) {
            size_t next = out->cap == 0 ? 8 : out->cap * 2;
            char **ni = (char **)chant_choose_alloc(persist, next * sizeof(char *));
            if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
            out->items = ni;
            out->cap = next;
        }
        out->items[out->len++] = chant_arena_strndup_in(persist, p, part_len);
        if (!hit) break;
        p = hit + sep.len;
    }
    return out;
}

"#,
            );
        }

        if self.usage.uses_split_destruct {
            self.out.push_str(
                r#"static inline int chant_split_n(ChantSlice s, ChantSlice sep, ChantSlice * restrict out, size_t n) {
    if (n == 0) return 1;
    if (!s.ptr) {
        if (n == 1 && sep.len > 0) { out[0].ptr = ""; out[0].len = 0; return 1; }
        return 0;
    }
    if (sep.len == 0) {
        if (s.len < n) return 0;
        for (size_t i = 0; i < n; i++) {
            out[i].ptr = s.ptr + i;
            out[i].len = 1;
        }
        return 1;
    }
    const char *p = s.ptr;
    const char *end = s.ptr + s.len;
    size_t count = 0;
    if (sep.len == 1) {
        unsigned char c = (unsigned char)sep.ptr[0];
        while (count < n) {
            size_t rem = (size_t)(end - p);
            const void *hit = rem > 0 ? memchr(p, c, rem) : NULL;
            if (!hit) {
                out[count].ptr = p;
                out[count].len = rem;
                count++;
                break;
            }
            const char *hp = (const char *)hit;
            out[count].ptr = p;
            out[count].len = (size_t)(hp - p);
            count++;
            p = hp + 1;
        }
        return count == n;
    }
    while (count < n) {
        size_t rem = (size_t)(end - p);
        const char *hit = NULL;
        if (rem >= sep.len) {
            for (size_t i = 0; i + sep.len <= rem; i++) {
                if (p[i] == sep.ptr[0] && memcmp(p + i, sep.ptr, sep.len) == 0) {
                    hit = p + i;
                    break;
                }
            }
        }
        if (!hit) {
            out[count].ptr = p;
            out[count].len = rem;
            count++;
            break;
        }
        out[count].ptr = p;
        out[count].len = (size_t)(hit - p);
        count++;
        p = hit + sep.len;
    }
    return count == n;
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
static ChantTextList chant_files_in(const char * restrict dir, bool persist) {
    ChantTextList out = chant_text_list_new(persist);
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
            char **ni = (char **)chant_choose_alloc(persist, next * sizeof(char *));
            if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
            out->items = ni;
            out->cap = next;
        }
        out->items[out->len++] = chant_arena_strdup_in(persist, ffd.cFileName);
    } while (FindNextFileA(h, &ffd) != 0);
    FindClose(h);
    return out;
}
#else
static ChantTextList chant_files_in(const char * restrict dir, bool persist) {
    ChantTextList out = chant_text_list_new(persist);
    if (!dir || dir[0] == '\0') return out;
    DIR *dp = opendir(dir);
    if (!dp) return out;
    struct dirent *ent;
    while ((ent = readdir(dp)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        if (out->len == out->cap) {
            size_t next = out->cap == 0 ? 16 : out->cap * 2;
            char **ni = (char **)chant_choose_alloc(persist, next * sizeof(char *));
            if (out->len > 0) memcpy(ni, out->items, out->len * sizeof(char *));
            out->items = ni;
            out->cap = next;
        }
        out->items[out->len++] = chant_arena_strdup_in(persist, ent->d_name);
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
                r#"static int chant_ask(const char * restrict prompt, const char ** restrict out) {
    if (!out) return 0;
    if (prompt && prompt[0] != '\0') {
        printf("%s ", prompt);
        fflush(stdout);
    }
    size_t cap = 256;
    size_t len = 0;
    char *buf = (char *)malloc(cap);
    if (!buf) chant_stop("Out of memory");
    while (fgets(buf + len, (int)(cap - len), stdin)) {
        len += strlen(buf + len);
        if (len > 0 && buf[len - 1] == '\n') break;
        if (len + 1 < cap) break;
        cap *= 2;
        char *nb = (char *)realloc(buf, cap);
        if (!nb) {
            free(buf);
            chant_stop("Out of memory");
        }
        buf = nb;
    }
    if (len == 0) {
        free(buf);
        return 0;
    }
    while (len > 0 && (buf[len - 1] == '\n' || buf[len - 1] == '\r')) {
        buf[--len] = '\0';
    }
    if (len == 0) {
        free(buf);
        return 0;
    }
    char *abuf = (char *)chant_arena_alloc(len + 1);
    memcpy(abuf, buf, len + 1);
    free(buf);
    *out = abuf;
    return 1;
}

"#,
            );
        }

        if self.usage.uses_to_flag {
            self.out.push_str(
                r#"static int chant_to_flag_len(const char * restrict s, size_t len, bool * restrict out) {
    if (CHANT_UNLIKELY(!s || len == 0)) return 0;
    const char *p = s;
    const char *e = s + len;
    while (p < e && (*p == ' ' || *p == '\t')) p++;
    while (e > p && (e[-1] == ' ' || e[-1] == '\t')) e--;
    size_t n = (size_t)(e - p);
    if (n == 1 && *p == '1') { *out = true; return 1; }
    if (n == 1 && *p == '0') { *out = false; return 1; }
    if (n == 4 && (p[0] | 32) == 't' && (p[1] | 32) == 'r' && (p[2] | 32) == 'u' && (p[3] | 32) == 'e') { *out = true; return 1; }
    if (n == 5 && (p[0] | 32) == 'f' && (p[1] | 32) == 'a' && (p[2] | 32) == 'l' && (p[3] | 32) == 's' && (p[4] | 32) == 'e') { *out = false; return 1; }
    if (n == 3 && (p[0] | 32) == 'y' && (p[1] | 32) == 'e' && (p[2] | 32) == 's') { *out = true; return 1; }
    if (n == 2 && (p[0] | 32) == 'n' && (p[1] | 32) == 'o') { *out = false; return 1; }
    return 0;
}

CHANT_UNUSED static int chant_to_flag(const char * restrict s, bool * restrict out) {
    if (CHANT_UNLIKELY(!s)) return 0;
    return chant_to_flag_len(s, strlen(s), out);
}

"#,
            );
        }

        if self.usage.uses_to_number {
            self.out.push_str(
                r#"static int chant_to_number(const char * restrict s, double * restrict out) {
    if (CHANT_UNLIKELY(!s || s[0] == '\0')) return 0;
    const char *p = s;
    while (*p == ' ' || *p == '\t') p++;
    if (*p != '\0') {
        bool neg = false;
        const char *q = p;
        if (*q == '-') { neg = true; q++; }
        else if (*q == '+') { q++; }
        const char *d = q;
        long long acc = 0;
        size_t digits = 0;
        while ((unsigned)(*d - '0') < 10u && digits < 19u) {
            acc = acc * 10 + (long long)(*d - '0');
            d++;
            digits++;
        }
        if (digits > 0 && digits <= 18u && (*d == '\0' || *d == ' ' || *d == '\t')) {
            const char *t = d;
            while (*t == ' ' || *t == '\t') t++;
            if (*t == '\0') {
                *out = (double)(neg ? -acc : acc);
                return 1;
            }
        }
    }
    errno = 0;
    char *end = NULL;
    double val = strtod(s, &end);
    if (CHANT_UNLIKELY(errno == ERANGE || end == s)) return 0;
    while (*end == ' ' || *end == '\t') end++;
    if (CHANT_UNLIKELY(*end != '\0')) return 0;
    *out = val;
    return 1;
}

CHANT_UNUSED static int chant_slice_to_number(ChantSlice s, double * restrict out) {
    if (CHANT_UNLIKELY(!s.ptr || s.len == 0)) return 0;
    const char *p = s.ptr;
    const char *e = s.ptr + s.len;
    while (p < e && (*p == ' ' || *p == '\t')) p++;
    while (e > p && (e[-1] == ' ' || e[-1] == '\t')) e--;
    if (p < e) {
        bool neg = false;
        const char *q = p;
        if (*q == '-') { neg = true; q++; }
        else if (*q == '+') { q++; }
        if (q < e && (size_t)(e - q) <= 18u) {
            long long acc = 0;
            bool ok = true;
            for (const char *d = q; d < e; d++) {
                unsigned c = (unsigned)(*d - '0');
                if (c >= 10u) { ok = false; break; }
                acc = acc * 10 + (long long)c;
            }
            if (ok) {
                *out = (double)(neg ? -acc : acc);
                return 1;
            }
        }
    }
    char sbuf[128];
    char *heap = NULL;
    char *buf = sbuf;
    if (CHANT_UNLIKELY(s.len >= sizeof(sbuf))) {
        heap = (char *)malloc(s.len + 1);
        if (CHANT_UNLIKELY(!heap)) chant_stop("Out of memory");
        buf = heap;
    }
    memcpy(buf, s.ptr, s.len);
    buf[s.len] = '\0';
    int ok = chant_to_number(buf, out);
    if (heap) free(heap);
    return ok;
}

"#,
            );
        }

        if self.usage.uses_run {
            self.out.push_str(
                r#"static int chant_run(const char *cmd, const char ** restrict out) {
    if (!out) {
        return system(cmd) == 0;
    }
    FILE *fp = popen(cmd, "r");
    if (!fp) return 0;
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
    if (ok) {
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
                r#"static inline int chant_exec_list(ChantTextList l) {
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

        if self.usage.uses_capture_exec {
            self.out.push_str(
                r#"static int chant_capture_exec(char *const *argv, const char ** restrict out) {
    if (!argv || !argv[0] || !out) return 0;
    int pipefd[2];
    if (pipe(pipefd) != 0) return 0;
    pid_t pid = fork();
    if (pid < 0) {
        close(pipefd[0]);
        close(pipefd[1]);
        return 0;
    }
    if (pid == 0) {
        close(pipefd[0]);
        if (dup2(pipefd[1], STDOUT_FILENO) < 0) _exit(127);
        close(pipefd[1]);
        execvp(argv[0], argv);
        _exit(127);
    }
    close(pipefd[1]);
    size_t total = 0;
    size_t cap = 4096;
    char *buf = (char *)malloc(cap);
    if (!buf) {
        close(pipefd[0]);
        int st = 0;
        while (waitpid(pid, &st, 0) < 0 && errno == EINTR) {}
        chant_stop("Out of memory");
    }
    int read_ok = 1;
    for (;;) {
        if (total + 2048 >= cap) {
            cap *= 2;
            char *nb = (char *)realloc(buf, cap);
            if (!nb) {
                free(buf);
                close(pipefd[0]);
                int st = 0;
                while (waitpid(pid, &st, 0) < 0 && errno == EINTR) {}
                chant_stop("Out of memory");
            }
            buf = nb;
        }
        ssize_t n = read(pipefd[0], buf + total, cap - total - 1);
        if (n > 0) {
            total += (size_t)n;
        } else if (n == 0) {
            break;
        } else if (errno != EINTR) {
            read_ok = 0;
            break;
        }
    }
    close(pipefd[0]);
    int status = 0;
    while (waitpid(pid, &status, 0) < 0) {
        if (errno != EINTR) {
            free(buf);
            return 0;
        }
    }
    int ok = read_ok && WIFEXITED(status) && WEXITSTATUS(status) == 0;
    if (ok) {
        while (total > 0 && (buf[total - 1] == '\n' || buf[total - 1] == '\r')) {
            total--;
        }
        buf[total] = '\0';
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

        if self.usage.uses_capture_exec_list {
            self.out.push_str(
                r#"static int chant_capture_exec_list(ChantTextList l, const char ** restrict out) {
    if (!l || l->len == 0) return 0;
    if (l->len <= 64) {
        char *stack_argv[65];
        for (size_t i = 0; i < l->len; i++) stack_argv[i] = l->items[i];
        stack_argv[l->len] = NULL;
        return chant_capture_exec(stack_argv, out);
    }
    char **heap_argv = (char **)malloc((l->len + 1) * sizeof(char *));
    if (!heap_argv) chant_stop("Out of memory");
    for (size_t i = 0; i < l->len; i++) heap_argv[i] = l->items[i];
    heap_argv[l->len] = NULL;
    int ok = chant_capture_exec(heap_argv, out);
    free(heap_argv);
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
                r#"static int chant_read_text_dyn(const char * restrict path, const char ** restrict out) {
    if (!path || !out) return 0;
    FILE *fp = fopen(path, "rb");
    if (!fp) return 0;
    if (fseek(fp, 0, SEEK_END) == 0) {
        long fsz = ftell(fp);
        if (fsz >= 0 && fseek(fp, 0, SEEK_SET) == 0) {
            size_t len = (size_t)fsz;
            char *dst = (char *)chant_arena_alloc(len + 1);
            size_t n = len > 0 ? fread(dst, 1, len, fp) : 0;
            dst[n] = '\0';
            int ok = !ferror(fp);
            if (fclose(fp) != 0) ok = 0;
            if (ok) *out = dst;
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
    if (ok) {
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
                r#"static int chant_capture_text_dyn(const char * restrict cmd, const char ** restrict out) {
    if (!cmd || !out) return 0;
    FILE *fp = popen(cmd, "r");
    if (!fp) return 0;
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
    if (ok || total > 0) {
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
                r#"CHANT_UNUSED static inline int chant_arg(double idx, const char ** restrict out) {
    if (!chant_cli_args || !out) return 0;
    long long i = (long long)idx;
    if (i < 1 || (double)i != idx || (size_t)i > chant_cli_args->len) {
        return 0;
    }
    *out = chant_cli_args->items[i - 1];
    return 1;
}

"#,
            );
        }

        if self.usage.uses_env {
            self.out.push_str(
                r#"static inline int chant_env(const char * restrict name, const char ** restrict out) {
    if (!name || !out) return 0;
    const char *val = getenv(name);
    if (!val || val[0] == '\0') {
        return 0;
    }
    *out = chant_arena_strdup(val);
    return 1;
}

"#,
            );
        }

        if self.usage.uses_contains {
            self.out.push_str(
                r#"CHANT_UNUSED static inline bool chant_contains(const char * restrict hay, const char * restrict needle) {
    if (!hay || !needle) return false;
    return strstr(hay, needle) != NULL;
}

CHANT_UNUSED static inline bool chant_slice_contains(ChantSlice hay, ChantSlice needle) {
    if (needle.len == 0) return true;
    if (!hay.ptr || hay.len < needle.len) return false;
    if (needle.len == 1) return memchr(hay.ptr, (unsigned char)needle.ptr[0], hay.len) != NULL;
    size_t limit = hay.len - needle.len;
    unsigned char first = (unsigned char)needle.ptr[0];
    for (size_t i = 0; i <= limit; i++) {
        if ((unsigned char)hay.ptr[i] == first && memcmp(hay.ptr + i, needle.ptr, needle.len) == 0) {
            return true;
        }
    }
    return false;
}

"#,
            );
        }

        if self.usage.uses_starts_with {
            self.out.push_str(
                r#"CHANT_UNUSED static inline bool chant_starts_with(const char * restrict s, const char * restrict prefix) {
    if (!s || !prefix) return false;
    size_t plen = strlen(prefix);
    return strncmp(s, prefix, plen) == 0;
}

CHANT_UNUSED static inline bool chant_slice_starts_with(ChantSlice s, ChantSlice prefix) {
    return s.len >= prefix.len && (prefix.len == 0 || memcmp(s.ptr, prefix.ptr, prefix.len) == 0);
}

"#,
            );
        }

        if self.usage.uses_ends_with {
            self.out.push_str(
                r#"CHANT_UNUSED static inline bool chant_ends_with(const char * restrict s, const char * restrict suffix) {
    if (!s || !suffix) return false;
    size_t slen = strlen(s);
    size_t xlen = strlen(suffix);
    if (xlen > slen) return false;
    return strcmp(s + (slen - xlen), suffix) == 0;
}

CHANT_UNUSED static inline bool chant_ends_with_lit(const char * restrict s, const char * restrict suffix, size_t xlen) {
    if (!s) return false;
    size_t slen = strlen(s);
    if (xlen > slen) return false;
    return memcmp(s + (slen - xlen), suffix, xlen) == 0;
}

CHANT_UNUSED static inline bool chant_slice_ends_with(ChantSlice s, ChantSlice suffix) {
    return s.len >= suffix.len && (suffix.len == 0 || memcmp(s.ptr + (s.len - suffix.len), suffix.ptr, suffix.len) == 0);
}

"#,
            );
        }

        if self.usage.uses_trim {
            self.out.push_str(
                r#"CHANT_UNUSED static inline ChantSlice chant_trim_slice(ChantSlice s) {
    if (!s.ptr || s.len == 0) {
        ChantSlice empty = { "", 0 };
        return empty;
    }
    size_t start = 0;
    size_t end = s.len;
    while (start < end && (s.ptr[start] == ' ' || s.ptr[start] == '\t' || s.ptr[start] == '\n' || s.ptr[start] == '\r')) {
        start++;
    }
    while (end > start && (s.ptr[end - 1] == ' ' || s.ptr[end - 1] == '\t' || s.ptr[end - 1] == '\n' || s.ptr[end - 1] == '\r')) {
        end--;
    }
    ChantSlice out = { s.ptr + start, end - start };
    return out;
}

CHANT_UNUSED static inline const char *chant_trim(const char * restrict s) {
    if (!s) return "";
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    size_t slen = strlen(s);
    size_t len = slen;
    while (len > 0 && (s[len - 1] == ' ' || s[len - 1] == '\t' || s[len - 1] == '\n' || s[len - 1] == '\r')) {
        len--;
    }
    if (len == 0) return "";
    if (len == slen) return s;
    char *b = (char *)chant_arena_alloc(len + 1);
    memcpy(b, s, len);
    b[len] = '\0';
    return b;
}

"#,
            );
        }

        if self.usage.uses_lower {
            self.out.push_str(
                r#"CHANT_UNUSED static ChantSlice chant_lower_slice(ChantSlice s, bool persist) {
    if (!s.ptr || s.len == 0) {
        ChantSlice empty = { "", 0 };
        return empty;
    }
    char *b = (char *)chant_choose_alloc(persist, s.len + 1);
    for (size_t i = 0; i < s.len; i++) {
        unsigned char c = (unsigned char)s.ptr[i];
        b[i] = (c >= 'A' && c <= 'Z') ? (char)(c + 32) : (char)c;
    }
    b[s.len] = '\0';
    ChantSlice out = { b, s.len };
    return out;
}

"#,
            );
        }

        if self.usage.uses_upper {
            self.out.push_str(
                r#"CHANT_UNUSED static ChantSlice chant_upper_slice(ChantSlice s, bool persist) {
    if (!s.ptr || s.len == 0) {
        ChantSlice empty = { "", 0 };
        return empty;
    }
    char *b = (char *)chant_choose_alloc(persist, s.len + 1);
    for (size_t i = 0; i < s.len; i++) {
        unsigned char c = (unsigned char)s.ptr[i];
        b[i] = (c >= 'a' && c <= 'z') ? (char)(c - 32) : (char)c;
    }
    b[s.len] = '\0';
    ChantSlice out = { b, s.len };
    return out;
}

"#,
            );
        }

        if self.usage.uses_regex {
            if !self.regex_patterns.is_empty() {
                let n = self.regex_patterns.len();
                self.out.push_str(&format!(
                    r#"typedef struct {{
    regex_t re;
    int init;
}} ChantRegexSlot;

static ChantRegexSlot _chant_re_cache[{n}];
static int _chant_re_atexit = 0;

static void chant_re_cleanup(void) {{
    for (size_t i = 0; i < {n}u; i++) {{
        if (_chant_re_cache[i].init) {{
            regfree(&_chant_re_cache[i].re);
            _chant_re_cache[i].init = 0;
        }}
    }}
}}

CHANT_UNUSED static bool chant_regex_match_cached(size_t slot, const char * restrict pat, const char * restrict s) {{
    if (!s || !pat) return false;
    if (!_chant_re_cache[slot].init) {{
        if (regcomp(&_chant_re_cache[slot].re, pat, REG_EXTENDED | REG_NOSUB) != 0) return false;
        _chant_re_cache[slot].init = 1;
        if (!_chant_re_atexit) {{
            atexit(chant_re_cleanup);
            _chant_re_atexit = 1;
        }}
    }}
    return regexec(&_chant_re_cache[slot].re, s, 0, NULL, 0) == 0;
}}

CHANT_UNUSED static bool chant_regex_match_cached_slice(size_t slot, const char * restrict pat, ChantSlice s) {{
    if (!s.ptr) return false;
    char sbuf[512];
    char *heap = NULL;
    char *buf = sbuf;
    if (s.len >= sizeof(sbuf)) {{
        heap = (char *)malloc(s.len + 1);
        if (!heap) chant_stop("Out of memory");
        buf = heap;
    }}
    if (s.len > 0) memcpy(buf, s.ptr, s.len);
    buf[s.len] = '\0';
    bool ok = chant_regex_match_cached(slot, pat, buf);
    if (heap) free(heap);
    return ok;
}}

"#,
                ));
            }
            if self.usage.uses_regex_dyn {
                self.out.push_str(
                    r#"CHANT_UNUSED static bool chant_regex_match_dyn(const char * restrict s, const char * restrict pat) {
    if (!s || !pat) return false;
    regex_t re;
    if (regcomp(&re, pat, REG_EXTENDED | REG_NOSUB) != 0) return false;
    int rc = regexec(&re, s, 0, NULL, 0);
    regfree(&re);
    return rc == 0;
}

CHANT_UNUSED static bool chant_regex_match_dyn_slice(ChantSlice s, ChantSlice pat) {
    if (!s.ptr || !pat.ptr) return false;
    char sbuf[512];
    char pbuf[256];
    char *sheap = NULL;
    char *pheap = NULL;
    char *sb = sbuf;
    char *pb = pbuf;
    if (s.len >= sizeof(sbuf)) {
        sheap = (char *)malloc(s.len + 1);
        if (!sheap) chant_stop("Out of memory");
        sb = sheap;
    }
    if (pat.len >= sizeof(pbuf)) {
        pheap = (char *)malloc(pat.len + 1);
        if (!pheap) {
            if (sheap) free(sheap);
            chant_stop("Out of memory");
        }
        pb = pheap;
    }
    if (s.len > 0) memcpy(sb, s.ptr, s.len);
    sb[s.len] = '\0';
    if (pat.len > 0) memcpy(pb, pat.ptr, pat.len);
    pb[pat.len] = '\0';
    bool ok = chant_regex_match_dyn(sb, pb);
    if (sheap) free(sheap);
    if (pheap) free(pheap);
    return ok;
}

"#,
                );
            }
        }

        if self.usage.uses_interp {
            self.out.push_str(
                r#"static const char *chant_interp(const char *fmt, ...) {
    char sbuf[512];
    va_list ap, ap2;
    va_start(ap, fmt);
    va_copy(ap2, ap);
    int needed = vsnprintf(sbuf, sizeof(sbuf), fmt, ap);
    va_end(ap);
    if (needed < 0) {
        va_end(ap2);
        return "";
    }
    size_t sz = (size_t)needed + 1;
    char *buf = (char *)chant_arena_alloc(sz);
    if ((size_t)needed < sizeof(sbuf)) {
        memcpy(buf, sbuf, sz);
    } else {
        vsnprintf(buf, sz, fmt, ap2);
    }
    va_end(ap2);
    return buf;
}

"#,
            );
        }

        if self.usage.uses_norm_zero {
            self.out.push_str(
                "CHANT_UNUSED static inline double chant_norm_zero(double v) {\n    return v == 0.0 ? 0.0 : v;\n}\n\n",
            );
        }

        if self.usage.uses_fmt_double || self.usage.uses_fmt_num {
            self.out.push_str(
                r#"CHANT_UNUSED static size_t chant_format_double(double v, char * restrict buf) {
    v = (v == 0.0) ? 0.0 : v;
    if (v >= -9007199254740992.0 && v <= 9007199254740992.0) {
        long long iv = (long long)v;
        if ((double)iv == v) {
            char tmp[24];
            size_t tlen = 0;
            unsigned long long uv = (iv < 0) ? (unsigned long long)(-iv) : (unsigned long long)iv;
            do {
                tmp[tlen++] = (char)('0' + (uv % 10ULL));
                uv /= 10ULL;
            } while (uv);
            size_t pos = 0;
            if (iv < 0) buf[pos++] = '-';
            while (tlen > 0) buf[pos++] = tmp[--tlen];
            buf[pos] = '\0';
            return pos;
        }
    }
    int n = snprintf(buf, 32, "%.15g", v);
    return n > 0 ? (size_t)n : 0;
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
    chant_format_double(v, b);
    return b;
}

"#,
            );
        }

        if self.usage.uses_fmt_text_list {
            self.out.push_str(
                r#"static const char *chant_fmt_text_list(ChantTextList list) {
    size_t total = 2;
    for (size_t i = 0; i < list->len; i++) {
        if (i > 0) total += 2;
        total += strlen(list->items[i]);
    }
    char *b = (char *)chant_arena_alloc(total + 1);
    size_t pos = 0;
    b[pos++] = '[';
    for (size_t i = 0; i < list->len; i++) {
        if (i > 0) { b[pos++] = ','; b[pos++] = ' '; }
        size_t ilen = strlen(list->items[i]);
        if (ilen > 0) { memcpy(b + pos, list->items[i], ilen); pos += ilen; }
    }
    b[pos++] = ']';
    b[pos] = '\0';
    return b;
}

"#,
            );
        }

        if self.usage.uses_fmt_num_list {
            self.out.push_str(
                r#"static const char *chant_fmt_num_list(ChantNumList list) {
    size_t cap = 2 + list->len * 34;
    char *b = (char *)chant_arena_alloc(cap + 1);
    size_t pos = 0;
    b[pos++] = '[';
    for (size_t i = 0; i < list->len; i++) {
        if (i > 0) { b[pos++] = ','; b[pos++] = ' '; }
        const char *ns = chant_fmt_num(list->items[i]);
        size_t nlen = strlen(ns);
        memcpy(b + pos, ns, nlen);
        pos += nlen;
    }
    b[pos++] = ']';
    b[pos] = '\0';
    return b;
}

"#,
            );
        }

        if self.usage.uses_fmt_flag_list {
            self.out.push_str(
                r#"static const char *chant_fmt_flag_list(ChantFlagList list) {
    size_t cap = 2 + list->len * 7;
    char *b = (char *)chant_arena_alloc(cap + 1);
    size_t pos = 0;
    b[pos++] = '[';
    for (size_t i = 0; i < list->len; i++) {
        if (i > 0) { b[pos++] = ','; b[pos++] = ' '; }
        const char *fs = list->items[i] ? "true" : "false";
        size_t flen = list->items[i] ? 4 : 5;
        memcpy(b + pos, fs, flen);
        pos += flen;
    }
    b[pos++] = ']';
    b[pos] = '\0';
    return b;
}

"#,
            );
        }

        if self.usage.uses_text_map || self.usage.uses_num_map {
            self.out.push_str(
                r#"static inline uint64_t chant_hash_str_n(const char * restrict s, size_t len) {
    uint64_t h = UINT64_C(14695981039346656037);
    for (size_t i = 0; i < len; i++) {
        h ^= (unsigned char)s[i];
        h *= UINT64_C(1099511628211);
    }
    return h;
}

CHANT_UNUSED static inline uint64_t chant_hash_str(const char * restrict s) {
    return chant_hash_str_n(s, strlen(s));
}

"#,
            );
        }

        if self.usage.uses_text_map {
            self.out.push_str(
                r#"static ChantTextMap chant_text_map_new(bool persist) {
    ChantTextMap m = (ChantTextMap)chant_choose_alloc(persist, sizeof(ChantTextMapData));
    m->cap = 16;
    m->len = 0;
    m->used = 0;
    m->persist = persist;
    m->keys = (char **)chant_choose_alloc(persist, m->cap * sizeof(char *));
    m->klens = (size_t *)chant_choose_alloc(persist, m->cap * sizeof(size_t));
    m->vals = (char **)chant_choose_alloc(persist, m->cap * sizeof(char *));
    memset(m->keys, 0, m->cap * sizeof(char *));
    return m;
}

CHANT_UNUSED static void chant_text_map_set_n(ChantTextMap m, const char *k, size_t klen, const char *v, size_t vlen) {
    if ((m->used + 1) * 10 >= m->cap * 7) {
        size_t ocap = m->cap;
        char **okeys = m->keys;
        size_t *oklens = m->klens;
        char **ovals = m->vals;
        size_t ncap = ocap * 2;
        char **nkeys = (char **)chant_choose_alloc(m->persist, ncap * sizeof(char *));
        size_t *nklens = (size_t *)chant_choose_alloc(m->persist, ncap * sizeof(size_t));
        char **nvals = (char **)chant_choose_alloc(m->persist, ncap * sizeof(char *));
        memset(nkeys, 0, ncap * sizeof(char *));
        for (size_t i = 0; i < ocap; i++) {
            if (!CHANT_KEY_VALID(okeys[i])) continue;
            size_t idx = (size_t)(chant_hash_str_n(okeys[i], oklens[i]) & (ncap - 1));
            while (nkeys[idx]) idx = (idx + 1) & (ncap - 1);
            nkeys[idx] = okeys[i];
            nklens[idx] = oklens[i];
            nvals[idx] = ovals[i];
        }
        m->keys = nkeys;
        m->klens = nklens;
        m->vals = nvals;
        m->cap = ncap;
        m->used = m->len;
    }
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    size_t tomb_idx = 0;
    bool has_tomb = false;
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] == CHANT_TOMBSTONE) {
            if (!has_tomb) { tomb_idx = idx; has_tomb = true; }
        } else if (m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) {
            m->vals[idx] = chant_arena_strndup_in(m->persist, v, vlen);
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    size_t dst = has_tomb ? tomb_idx : idx;
    if (!has_tomb) m->used++;
    m->keys[dst] = chant_arena_strndup_in(m->persist, k, klen);
    m->klens[dst] = klen;
    m->vals[dst] = chant_arena_strndup_in(m->persist, v, vlen);
    m->len++;
}

CHANT_UNUSED static inline void chant_text_map_set(ChantTextMap m, const char *k, const char *v) {
    chant_text_map_set_n(m, k, strlen(k), v, strlen(v));
}

CHANT_UNUSED static bool chant_text_map_has_n(ChantTextMap m, const char *k, size_t klen) {
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) return true;
        idx = (idx + 1) & (m->cap - 1);
    }
    return false;
}

CHANT_UNUSED static inline bool chant_text_map_has(ChantTextMap m, const char *k) {
    return chant_text_map_has_n(m, k, strlen(k));
}

CHANT_UNUSED static int chant_text_map_get_n(ChantTextMap m, const char * restrict k, size_t klen, const char ** restrict out) {
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) {
            *out = m->vals[idx];
            return 1;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    return 0;
}

CHANT_UNUSED static inline int chant_text_map_get(ChantTextMap m, const char * restrict k, const char ** restrict out) {
    return chant_text_map_get_n(m, k, strlen(k), out);
}

"#,
            );
            if self.usage.uses_text_map_remove {
                self.out.push_str(
                    r#"CHANT_UNUSED static void chant_text_map_remove_n(ChantTextMap m, const char *k, size_t klen) {
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) {
            m->keys[idx] = CHANT_TOMBSTONE;
            m->len--;
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
}

CHANT_UNUSED static inline void chant_text_map_remove(ChantTextMap m, const char *k) {
    chant_text_map_remove_n(m, k, strlen(k));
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
                r#"static ChantNumMap chant_num_map_new(bool persist) {
    ChantNumMap m = (ChantNumMap)chant_choose_alloc(persist, sizeof(ChantNumMapData));
    m->cap = 16;
    m->len = 0;
    m->used = 0;
    m->persist = persist;
    m->keys = (char **)chant_choose_alloc(persist, m->cap * sizeof(char *));
    m->klens = (size_t *)chant_choose_alloc(persist, m->cap * sizeof(size_t));
    m->vals = (double *)chant_choose_alloc(persist, m->cap * sizeof(double));
    memset(m->keys, 0, m->cap * sizeof(char *));
    return m;
}

CHANT_UNUSED static void chant_num_map_set_n(ChantNumMap m, const char *k, size_t klen, double v) {
    if ((m->used + 1) * 10 >= m->cap * 7) {
        size_t ocap = m->cap;
        char **okeys = m->keys;
        size_t *oklens = m->klens;
        double *ovals = m->vals;
        size_t ncap = ocap * 2;
        char **nkeys = (char **)chant_choose_alloc(m->persist, ncap * sizeof(char *));
        size_t *nklens = (size_t *)chant_choose_alloc(m->persist, ncap * sizeof(size_t));
        double *nvals = (double *)chant_choose_alloc(m->persist, ncap * sizeof(double));
        memset(nkeys, 0, ncap * sizeof(char *));
        for (size_t i = 0; i < ocap; i++) {
            if (!CHANT_KEY_VALID(okeys[i])) continue;
            size_t idx = (size_t)(chant_hash_str_n(okeys[i], oklens[i]) & (ncap - 1));
            while (nkeys[idx]) idx = (idx + 1) & (ncap - 1);
            nkeys[idx] = okeys[i];
            nklens[idx] = oklens[i];
            nvals[idx] = ovals[i];
        }
        m->keys = nkeys;
        m->klens = nklens;
        m->vals = nvals;
        m->cap = ncap;
        m->used = m->len;
    }
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    size_t tomb_idx = 0;
    bool has_tomb = false;
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] == CHANT_TOMBSTONE) {
            if (!has_tomb) { tomb_idx = idx; has_tomb = true; }
        } else if (m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) {
            m->vals[idx] = v;
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    size_t dst = has_tomb ? tomb_idx : idx;
    if (!has_tomb) m->used++;
    m->keys[dst] = chant_arena_strndup_in(m->persist, k, klen);
    m->klens[dst] = klen;
    m->vals[dst] = v;
    m->len++;
}

CHANT_UNUSED static inline void chant_num_map_set(ChantNumMap m, const char *k, double v) {
    chant_num_map_set_n(m, k, strlen(k), v);
}

CHANT_UNUSED static bool chant_num_map_has_n(ChantNumMap m, const char *k, size_t klen) {
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) return true;
        idx = (idx + 1) & (m->cap - 1);
    }
    return false;
}

CHANT_UNUSED static inline bool chant_num_map_has(ChantNumMap m, const char *k) {
    return chant_num_map_has_n(m, k, strlen(k));
}

CHANT_UNUSED static int chant_num_map_get_n(ChantNumMap m, const char *k, size_t klen, double *out) {
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) {
            *out = m->vals[idx];
            return 1;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
    return 0;
}

CHANT_UNUSED static inline int chant_num_map_get(ChantNumMap m, const char * restrict k, double * restrict out) {
    return chant_num_map_get_n(m, k, strlen(k), out);
}

"#,
            );
            if self.usage.uses_num_map_remove {
                self.out.push_str(
                    r#"CHANT_UNUSED static void chant_num_map_remove_n(ChantNumMap m, const char *k, size_t klen) {
    size_t idx = (size_t)(chant_hash_str_n(k, klen) & (m->cap - 1));
    while (m->keys[idx] != NULL) {
        if (m->keys[idx] != CHANT_TOMBSTONE && m->klens[idx] == klen && (klen == 0 || memcmp(m->keys[idx], k, klen) == 0)) {
            m->keys[idx] = CHANT_TOMBSTONE;
            m->len--;
            return;
        }
        idx = (idx + 1) & (m->cap - 1);
    }
}

CHANT_UNUSED static inline void chant_num_map_remove(ChantNumMap m, const char *k) {
    chant_num_map_remove_n(m, k, strlen(k));
}

"#,
                );
            }
        }

        if self.usage.uses_fmt_text_map {
            self.out.push_str(
                r#"static const char *chant_fmt_text_map(ChantTextMap m) {
    size_t total = 2;
    int first = 1;
    for (size_t i = 0; i < m->cap; i++) {
        if (!CHANT_KEY_VALID(m->keys[i])) continue;
        if (!first) total += 2;
        first = 0;
        total += strlen(m->keys[i]) + 2 + strlen(m->vals[i]);
    }
    char *b = (char *)chant_arena_alloc(total + 1);
    size_t pos = 0;
    b[pos++] = '{';
    first = 1;
    for (size_t i = 0; i < m->cap; i++) {
        if (!CHANT_KEY_VALID(m->keys[i])) continue;
        if (!first) { b[pos++] = ','; b[pos++] = ' '; }
        first = 0;
        size_t kl = strlen(m->keys[i]);
        size_t vl = strlen(m->vals[i]);
        memcpy(b + pos, m->keys[i], kl); pos += kl;
        b[pos++] = ':'; b[pos++] = ' ';
        memcpy(b + pos, m->vals[i], vl); pos += vl;
    }
    b[pos++] = '}';
    b[pos] = '\0';
    return b;
}

"#,
            );
        }

        if self.usage.uses_fmt_num_map {
            self.out.push_str(
                r#"static const char *chant_fmt_num_map(ChantNumMap m) {
    size_t total = 2;
    int first = 1;
    for (size_t i = 0; i < m->cap; i++) {
        if (!CHANT_KEY_VALID(m->keys[i])) continue;
        if (!first) total += 2;
        first = 0;
        total += strlen(m->keys[i]) + 2 + 32;
    }
    char *b = (char *)chant_arena_alloc(total + 1);
    size_t pos = 0;
    b[pos++] = '{';
    first = 1;
    for (size_t i = 0; i < m->cap; i++) {
        if (!CHANT_KEY_VALID(m->keys[i])) continue;
        if (!first) { b[pos++] = ','; b[pos++] = ' '; }
        first = 0;
        size_t kl = strlen(m->keys[i]);
        const char *vs = chant_fmt_num(m->vals[i]);
        size_t vl = strlen(vs);
        memcpy(b + pos, m->keys[i], kl); pos += kl;
        b[pos++] = ':'; b[pos++] = ' ';
        memcpy(b + pos, vs, vl); pos += vl;
    }
    b[pos++] = '}';
    b[pos] = '\0';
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

    fn emit_tail_call(&mut self, params: &[(String, Type)], args: &[IrValue], level: usize) {
        self.indent(level);
        self.out.push_str("{\n");
        let mut updates = Vec::new();
        for (idx, ((pname, pty), arg)) in params.iter().zip(args.iter()).enumerate() {
            if pty.is_zst() {
                continue;
            }
            let c_ty = c_value_type(*pty, &self.enums, &self.records, &self.tuples);
            let arg_c = if *pty == Type::Slice {
                self.val_as_slice_expr(arg)
            } else {
                self.val_to_c(arg)
            };
            self.indent(level + 1);
            let _ = writeln!(self.out, "{c_ty} __tail_arg_{idx} = {arg_c};");
            let c_param = self.lookup_c_var(pname);
            updates.push((c_param, idx));
        }
        for (c_param, idx) in updates {
            self.indent(level + 1);
            let _ = writeln!(self.out, "{c_param} = __tail_arg_{idx};");
        }
        self.indent(level + 1);
        self.out.push_str("goto __chant_tail_start;\n");
        self.indent(level);
        self.out.push_str("}\n");
    }

    fn emit_block(&mut self, instrs: &[IrInstr], level: usize) {
        let saved_defer_len = self.active_defers.len();
        let mut i = 0usize;
        while i < instrs.len() {
            if let Some(first_line) = try_const_show_line(&instrs[i]) {
                let mut end = i + 1;
                let mut combined = String::from(first_line);
                combined.push('\n');
                while end < instrs.len() {
                    if let Some(next_line) = try_const_show_line(&instrs[end]) {
                        combined.push_str(&next_line);
                        combined.push('\n');
                        end += 1;
                    } else {
                        break;
                    }
                }
                if end - i >= 2 && !combined.contains('\0') {
                    let byte_len = combined.len();
                    let esc = escape_c_str(&combined);
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_write_fd(1, \"{esc}\", {byte_len}u);");
                    i = end;
                    continue;
                }
            }
            if matches!(instrs[i], IrInstr::AssignTemp { .. }) {
                let mut run_end = i;
                while run_end < instrs.len()
                    && matches!(instrs[run_end], IrInstr::AssignTemp { .. })
                {
                    run_end += 1;
                }
                let consumer = instrs.get(run_end);
                let mut consumed_tail = false;
                for k in i..run_end {
                    let IrInstr::AssignTemp { dst, ty, op } = &instrs[k] else {
                        unreachable!();
                    };
                    if k + 1 == run_end
                        && self.active_defers.is_empty()
                        && self.active_stream_cleanups.is_empty()
                        && self.active_loop_marks.is_empty()
                    {
                        if let (
                            Some(IrInstr::Return {
                                val: Some(IrValue::Temp(ret_dst)),
                                ..
                            }),
                            IrOp::Call { name, args },
                            Some((cur_name, cur_params)),
                        ) = (consumer, op, self.current_tail_task.clone())
                        {
                            if ret_dst == dst && name == &cur_name && args.len() == cur_params.len() {
                                self.emit_tail_call(&cur_params, args, level);
                                consumed_tail = true;
                                break;
                            }
                        }
                    }
                    self.temp_types.insert(*dst, *ty);
                    let can_inline = *ty == Type::Flag
                        && self.temp_total_uses.get(dst) == Some(&1)
                        && is_inlineable_flag_op(op)
                        && temp_used_in_run_or_consumer(
                            *dst,
                            &instrs[k + 1..run_end],
                            consumer,
                        );
                    if can_inline {
                        let expr_c = self.render_simple_op_c(op);
                        self.inlined_exprs.insert(*dst, expr_c);
                    } else {
                        self.emit_assign_temp(*dst, *ty, op, level);
                    }
                }
                if consumed_tail {
                    i = run_end + 1;
                } else if let Some(next_instr) = consumer {
                    self.emit_instr(next_instr, level);
                    i = run_end + 1;
                } else {
                    i = run_end;
                }
                continue;
            }
            self.emit_instr(&instrs[i], level);
            i += 1;
        }
        let ends_with_term = matches!(
            instrs.last(),
            Some(
                IrInstr::Return { .. }
                    | IrInstr::Break(_)
                    | IrInstr::Continue(_)
                    | IrInstr::Exit { .. }
                    | IrInstr::Stop { .. }
            )
        );
        if !ends_with_term && self.active_defers.len() > saved_defer_len {
            self.emit_defers_from(saved_defer_len, level, false);
        }
        self.active_defers.truncate(saved_defer_len);
    }

    fn emit_instr(&mut self, instr: &IrInstr, level: usize) {
        match instr {
            IrInstr::AssignTemp { dst, ty, op } => {
                self.temp_types.insert(*dst, *ty);
                self.emit_assign_temp(*dst, *ty, op, level);
            }

            IrInstr::DeclVar {
                name,
                ty,
                mutable,
                val,
            } => {
                let is_hoisted_global =
                    self.declared_vars.len() == 1 && self.global_vars.contains(name);
                if !*mutable {
                    if let Some(imm) = self.immutable_vars.last_mut() {
                        imm.insert(name.clone());
                    }
                }
                let is_slice_init = !is_hoisted_global
                    && !*mutable
                    && *ty == Type::Text
                    && matches!(val, IrValue::Temp(id) if self.slice_temps.contains(id));
                let c_name = if is_hoisted_global {
                    format!("v_{name}")
                } else {
                    self.declare_c_var(name, *ty)
                };
                if is_slice_init {
                    let IrValue::Temp(id) = val else {
                        unreachable!();
                    };
                    if let Some(sv) = self.slice_vars.last_mut() {
                        sv.insert(c_name.clone());
                    }
                    self.indent(level);
                    let _ = writeln!(self.out, "CHANT_UNUSED ChantSlice {c_name} = _t{id};");
                    return;
                }
                let val_c = self.val_to_c(val);
                if is_hoisted_global {
                    self.indent(level);
                    let _ = writeln!(self.out, "{c_name} = {val_c};");
                } else {
                    match ty {
                        Type::Text => {
                            self.dyn_text_vars.insert(c_name.clone());
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "CHANT_UNUSED const char *{c_name} = {val_c};"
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
                        Type::Enum(eid) => {
                            let ename = self.enums[*eid as usize].name.clone();
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "CHANT_UNUSED chant_enum_{ename} {c_name} = {val_c};"
                            );
                        }
                        Type::Slice => {
                            let slice_c = self.val_as_slice_expr(val);
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "CHANT_UNUSED ChantSlice {c_name} = {slice_c};"
                            );
                        }
                        Type::Result { ok, err } => {
                            let r_ty = c_result_typedef_name(*ok, *err, &self.enums);
                            let val_c = self.val_to_c(val);
                            self.indent(level);
                            let _ = writeln!(self.out, "CHANT_UNUSED {r_ty} {c_name} = {val_c};");
                        }
                        Type::Record(rid) => {
                            let rname = self.records[*rid as usize].name.clone();
                            let val_c = self.val_to_c(val);
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "CHANT_UNUSED chant_rec_{rname} {c_name} = {val_c};"
                            );
                        }
                        Type::Tuple(tid) => {
                            let tname = c_tuple_name(*tid, &self.tuples);
                            let val_c = self.val_to_c(val);
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "CHANT_UNUSED {tname} {c_name} = {val_c};"
                            );
                        }
                        Type::Option(inner) => {
                            let o_ty = c_option_typedef_name(*inner);
                            let val_c = self.val_to_c(val);
                            self.indent(level);
                            let _ = writeln!(self.out, "CHANT_UNUSED {o_ty} {c_name} = {val_c};");
                        }
                        Type::Unit => {}
                    }
                }
            }

            IrInstr::AssignVar { name, ty, op, val } => {
                let c_name = self.lookup_c_var(name);
                let lhs = if self.mut_param_vars.contains(name) {
                    format!("(*{c_name})")
                } else {
                    c_name
                };
                match op {
                    AssignOp::Inc => {
                        self.indent(level);
                        let _ = writeln!(self.out, "{lhs} += 1.0;");
                    }
                    AssignOp::AddAssign => {
                        let val_c = self.val_to_c(val.as_ref().expect("AddAssign value"));
                        self.indent(level);
                        let _ = writeln!(self.out, "{lhs} += {val_c};");
                    }
                    AssignOp::Set => {
                        let v_ref = val.as_ref().expect("Set value");
                        let val_c = if *ty == Type::Text && self.loop_depth > 0 && self.is_outer_var(name) {
                            self.val_to_perm_c(v_ref)
                        } else {
                            self.val_to_c(v_ref)
                        };
                        self.indent(level);
                        let _ = writeln!(self.out, "{lhs} = {val_c};");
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
                let c_target = self.lookup_c_var(target);
                let accessor = if self.mut_param_vars.contains(target) {
                    format!("{c_target}->{field}")
                } else {
                    format!("{c_target}.{field}")
                };
                match op {
                    AssignOp::Inc => {
                        self.indent(level);
                        let _ = writeln!(self.out, "{accessor} += 1.0;");
                    }
                    AssignOp::AddAssign => {
                        let val_c = self.val_to_c(val.as_ref().expect("AddAssign value"));
                        self.indent(level);
                        let _ = writeln!(self.out, "{accessor} += {val_c};");
                    }
                    AssignOp::Set => {
                        let val_c = self.val_to_c(val.as_ref().expect("Set value"));
                        self.indent(level);
                        let _ = writeln!(self.out, "{accessor} = {val_c};");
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
                let promote = self.loop_depth > 0 && self.is_outer_var(target);
                let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                let ok_var = self.next_tmp("ok");
                if promote {
                    let tmp_c = self.next_tmp("ask");
                    self.indent(level);
                    let _ = writeln!(self.out, "const char *{tmp_c} = {c_target};");
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = chant_ask({prompt_c}, &{tmp_c});");
                    self.indent(level);
                    let _ = writeln!(self.out, "if ({ok_var}) {{ {c_target} = chant_perm_strdup({tmp_c}); }}");
                } else {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_ask({prompt_c}, &{c_target});"
                    );
                }
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::ToNumber {
                source,
                target,
                guard,
                ..
            } => {
                let c_target = self.ensure_target_var(target, Type::Number, 0, level);
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                if self.is_slice_or_len_val(source) {
                    let s_expr = self.val_as_slice_expr(source);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_slice_to_number({s_expr}, &{c_target});"
                    );
                } else {
                    let src_c = self.val_to_c(source);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_to_number({src_c}, &{c_target});"
                    );
                }
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::ToText {
                source,
                src_ty,
                target,
                ..
            } => {
                let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                self.indent(level);
                match src_ty {
                    Type::Number => {
                        let src_c = self.val_to_c(source);
                        let _ = writeln!(self.out, "{c_target} = chant_fmt_num({src_c});");
                    }
                    Type::Flag => {
                        let src_c = self.val_to_c(source);
                        let _ = writeln!(self.out, "{c_target} = ({src_c} ? \"true\" : \"false\");");
                    }
                    Type::Slice => {
                        let s_expr = self.val_as_slice_expr(source);
                        let _ = writeln!(self.out, "{c_target} = chant_slice_to_cstr({s_expr});");
                    }
                    _ => {
                        let src_c = self.val_to_c(source);
                        let _ = writeln!(self.out, "{c_target} = {src_c};");
                    }
                }
            }

            IrInstr::ToFlag {
                source,
                target,
                guard,
                ..
            } => {
                let c_target = self.ensure_target_var(target, Type::Flag, 0, level);
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                if self.is_slice_or_len_val(source) {
                    let s_expr = self.val_as_slice_expr(source);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_to_flag_len(({s_expr}).ptr, ({s_expr}).len, &{c_target});"
                    );
                } else {
                    let src_c = self.val_to_c(source);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_to_flag({src_c}, &{c_target});"
                    );
                }
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::Show { val, ty } => {
                if let IrValue::Temp(id) = val {
                    if let Some(parts) = self.deferred_interp.remove(id) {
                        if parts.iter().all(|p| matches!(p, IrInterpPart::Lit(_))) {
                            let mut lit = String::new();
                            for part in &parts {
                                if let IrInterpPart::Lit(s) = part {
                                    lit.push_str(s);
                                }
                            }
                            if !lit.contains('\0') {
                                let byte_len = lit.len() + 1;
                                let esc = escape_c_str(&lit);
                                self.indent(level);
                                let _ = writeln!(
                                    self.out,
                                    "chant_write_fd(1, \"{esc}\\n\", {byte_len}u);"
                                );
                                return;
                            }
                        }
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
                if *ty == Type::Text {
                    if let IrValue::ConstText(s) = val {
                        if !s.contains('\0') {
                            let byte_len = s.len() + 1;
                            let esc = escape_c_str(s);
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "chant_write_fd(1, \"{esc}\\n\", {byte_len}u);"
                            );
                            return;
                        }
                    }
                }
                if *ty == Type::Text && self.is_slice_or_len_val(val) {
                    let s_expr = self.val_as_slice_expr(val);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "{{ ChantSlice _sv = {s_expr}; char _sb[1024]; if (_sv.len + 1u <= sizeof(_sb)) {{ if (_sv.len > 0) memcpy(_sb, _sv.ptr, _sv.len); _sb[_sv.len] = '\\n'; chant_write_fd(1, _sb, _sv.len + 1u); }} else {{ chant_write_fd(1, _sv.ptr, _sv.len); chant_write_fd(1, \"\\n\", 1u); }} }}"
                    );
                    return;
                }
                self.indent(level);
                match ty {
                    Type::Text => {
                        let val_c = self.val_to_c(val);
                        let _ = writeln!(
                            self.out,
                            "{{ const char *_s = {val_c}; size_t _l = strlen(_s); char _sb[1024]; if (_l + 1u <= sizeof(_sb)) {{ if (_l > 0) memcpy(_sb, _s, _l); _sb[_l] = '\\n'; chant_write_fd(1, _sb, _l + 1u); }} else {{ chant_write_fd(1, _s, _l); chant_write_fd(1, \"\\n\", 1u); }} }}"
                        );
                    }
                    Type::Number => {
                        if let IrValue::ConstNum(n) = val {
                            let s = format_chant_num(*n);
                            let byte_len = s.len() + 1;
                            let esc = escape_c_str(&s);
                            let _ = writeln!(
                                self.out,
                                "chant_write_fd(1, \"{esc}\\n\", {byte_len}u);"
                            );
                        } else {
                            let val_c = self.val_to_c(val);
                            let nbuf = self.next_tmp("nb");
                            let nlen = self.next_tmp("nl");
                            let _ = writeln!(
                                self.out,
                                "{{ char {nbuf}[32]; size_t {nlen} = chant_format_double({val_c}, {nbuf}); {nbuf}[{nlen}] = '\\n'; chant_write_fd(1, {nbuf}, {nlen} + 1u); }}"
                            );
                        }
                    }
                    Type::Flag => {
                        if let IrValue::ConstFlag(b) = val {
                            if *b {
                                let _ = writeln!(self.out, "chant_write_fd(1, \"true\\n\", 5u);");
                            } else {
                                let _ = writeln!(self.out, "chant_write_fd(1, \"false\\n\", 6u);");
                            }
                        } else {
                            let val_c = self.val_to_c(val);
                            let _ = writeln!(
                                self.out,
                                "chant_write_fd(1, ({val_c}) ? \"true\\n\" : \"false\\n\", ({val_c}) ? 5u : 6u);"
                            );
                        }
                    }
                    Type::List(elem_opt) => {
                        let val_c = self.val_to_c(val);
                        let fmt_fn = match elem_opt {
                            Some(ElemType::Number) => "chant_fmt_num_list",
                            Some(ElemType::Flag) => "chant_fmt_flag_list",
                            _ => "chant_fmt_text_list",
                        };
                        let _ = writeln!(self.out, "printf(\"%s\\n\", {fmt_fn}({val_c}));");
                    }
                    Type::MapText => {
                        let val_c = self.val_to_c(val);
                        let _ = writeln!(
                            self.out,
                            "printf(\"%s\\n\", chant_fmt_text_map({val_c}));"
                        );
                    }
                    Type::MapNumber => {
                        let val_c = self.val_to_c(val);
                        let _ = writeln!(
                            self.out,
                            "printf(\"%s\\n\", chant_fmt_num_map({val_c}));"
                        );
                    }
                    Type::Enum(eid) => {
                        if let IrValue::ConstEnum {
                            enum_id,
                            variant_id,
                        } = val
                        {
                            let vname = &self.enums[*enum_id as usize].variants[*variant_id as usize];
                            let escaped = escape_c_str(vname);
                            let _ = writeln!(
                                self.out,
                                "chant_write_fd(1, \"{escaped}\\n\", {}u);",
                                vname.len() + 1
                            );
                        } else {
                            let ename = &self.enums[*eid as usize].name;
                            let val_c = self.val_to_c(val);
                            let _ = writeln!(
                                self.out,
                                "{{ const char *_es = chant_enum_names_{ename}[(size_t)({val_c})]; chant_write_fd(1, _es, strlen(_es)); chant_write_fd(1, \"\\n\", 1u); }}"
                            );
                        }
                    }
                    Type::Slice => {
                        let s_c = self.val_as_slice_expr(val);
                        let _ = writeln!(
                            self.out,
                            "{{ ChantSlice _sv = {s_c}; if (_sv.len > 0) chant_write_fd(1, _sv.ptr, _sv.len); chant_write_fd(1, \"\\n\", 1u); }}"
                        );
                    }
                    Type::Unit => {
                        self.out.push_str("chant_write_fd(1, \"()\\n\", 3u);\n");
                    }
                    Type::Result { .. } => {
                        let val_c = self.val_to_c(val);
                        let _ = writeln!(
                            self.out,
                            "printf(\"%s\\n\", ({val_c}).is_ok ? \"Ok(...)\" : \"Err(...)\");"
                        );
                    }
                    Type::Option(_) => {
                        let val_c = self.val_to_c(val);
                        let _ = writeln!(
                            self.out,
                            "printf(\"%s\\n\", ({val_c}).is_some ? \"Some(...)\" : \"None\");"
                        );
                    }
                    Type::Record(rid) => {
                        let rname = &self.records[*rid as usize].name;
                        let _ = writeln!(self.out, "printf(\"{rname}(...)\\n\");");
                    }
                    Type::Tuple(_) => {
                        let _ = writeln!(self.out, "printf(\"(...)\\n\");");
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

            IrInstr::Match {
                target,
                target_ty,
                arms,
            } => {
                self.emit_match(target, *target_ty, arms, level);
            }

            IrInstr::Each {
                label,
                item,
                item_ty,
                list,
                body,
            } => {
                let list_c = self.val_to_c(list);
                let idx_var = self.next_tmp("i");
                let brk_lbl = (label.is_some() || block_has_break_in_match(body))
                    .then(|| self.next_tmp("brk"));
                let cont_lbl = label.as_ref().map(|_| self.next_tmp("cont"));
                let reset_arena = block_allocates_in_arena(
                    body,
                    &self.inline_exec_lists,
                    &self.inline_show_interp,
                    &self.stack_interp_temps,
                ) && !mutates_enclosing_loop_state(body, self.loop_depth, &self.declared_vars);
                let mark_var = if reset_arena {
                    let m = self.next_tmp("mark");
                    self.indent(level);
                    let _ = writeln!(self.out, "ChantArenaMark {m} = chant_arena_mark();");
                    Some(m)
                } else {
                    None
                };
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "for (size_t {idx_var} = 0; {idx_var} < {list_c}->len; {idx_var}++) {{"
                );
                if let Some(ref m) = mark_var {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.loop_depth += 1;
                self.active_loop_breaks.push((brk_lbl.clone(), self.switch_depth));
                if let Some(ref m) = mark_var {
                    self.active_loop_marks.push(m.clone());
                }
                self.active_loop_targets.push(LoopTarget {
                    user_label: label.clone(),
                    brk_c: brk_lbl.clone(),
                    cont_c: cont_lbl.clone(),
                    brk_stream_len: self.active_stream_cleanups.len(),
                    cont_stream_len: self.active_stream_cleanups.len(),
                    loop_marks_len: self.active_loop_marks.len(),
                    defer_len: self.active_defers.len(),
                });
                self.push_scope();
                let item_c = self.declare_c_var(item, item_ty.to_type());
                if let Some(imm) = self.immutable_vars.last_mut() {
                    imm.insert(item.clone());
                }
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
                if let Some(ref cl) = cont_lbl {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "if (0) goto {cl};");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "{cl}: ;");
                }
                self.pop_scope();
                self.active_loop_targets.pop();
                if mark_var.is_some() {
                    self.active_loop_marks.pop();
                }
                self.active_loop_breaks.pop();
                self.loop_depth -= 1;
                self.indent(level);
                self.out.push_str("}\n");
                if let Some(lbl) = brk_lbl {
                    self.indent(level);
                    let _ = writeln!(self.out, "if (0) goto {lbl};");
                    self.indent(level);
                    let _ = writeln!(self.out, "{lbl}: ;");
                }
                if let Some(m) = mark_var {
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
            }

            IrInstr::EachFileLine {
                label,
                item,
                path,
                guard,
                body,
            } => {
                let path_c = self.val_to_c(path);
                let fd_var = self.next_tmp("fd");
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(self.out, "int {fd_var} = open({path_c}, O_RDONLY);");
                self.indent(level);
                let _ = writeln!(self.out, "int {ok_var} = ({fd_var} >= 0);");
                self.emit_guard(&ok_var, guard, level);
                self.indent(level);
                let _ = writeln!(self.out, "if ({fd_var} >= 0) {{");
                let st_var = self.next_tmp("st");
                let maddr_var = self.next_tmp("mm");
                let mlen_var = self.next_tmp("ml");
                let fp_var = self.next_tmp("fp");
                let lbuf_var = self.next_tmp("lbuf");
                let lcap_var = self.next_tmp("lcap");
                let mp_var = self.next_tmp("mp");
                let mend_var = self.next_tmp("me");
                let cur_var = self.next_tmp("cl");
                let reset_arena = block_allocates_in_arena(
                    body,
                    &self.inline_exec_lists,
                    &self.inline_show_interp,
                    &self.stack_interp_temps,
                ) && !mutates_enclosing_loop_state(body, self.loop_depth, &self.declared_vars);
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "void *{maddr_var} = MAP_FAILED; size_t {mlen_var} = 0; FILE *{fp_var} = NULL; char *{lbuf_var} = NULL; size_t {lcap_var} = 0;"
                );
                self.indent(level + 1);
                let _ = writeln!(self.out, "struct stat {st_var};");
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "if (fstat({fd_var}, &{st_var}) == 0 && S_ISREG({st_var}.st_mode) && {st_var}.st_size >= 65536) {{"
                );
                self.indent(level + 2);
                let _ = writeln!(
                    self.out,
                    "{maddr_var} = mmap(NULL, (size_t){st_var}.st_size, PROT_READ, MAP_PRIVATE, {fd_var}, 0);"
                );
                self.indent(level + 2);
                let _ = writeln!(self.out, "if ({maddr_var} != MAP_FAILED) {{");
                self.indent(level + 3);
                let _ = writeln!(self.out, "{mlen_var} = (size_t){st_var}.st_size;");
                self.out.push_str("#ifdef POSIX_MADV_SEQUENTIAL\n");
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "posix_madvise({maddr_var}, {mlen_var}, POSIX_MADV_SEQUENTIAL);"
                );
                self.out.push_str("#endif\n");
                self.indent(level + 3);
                let _ = writeln!(self.out, "close({fd_var}); {fd_var} = -1;");
                self.indent(level + 2);
                self.out.push_str("}\n");
                self.indent(level + 1);
                self.out.push_str("}\n");
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "if ({maddr_var} == MAP_FAILED) {{ {fp_var} = fdopen({fd_var}, \"rb\"); if (CHANT_UNLIKELY(!{fp_var})) {{ close({fd_var}); }} {fd_var} = -1; }}"
                );
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "const char *{mp_var} = ({maddr_var} != MAP_FAILED) ? (const char *){maddr_var} : NULL;"
                );
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "const char *{mend_var} = ({maddr_var} != MAP_FAILED) ? ({mp_var} + {mlen_var}) : NULL;"
                );
                let mark_var = if reset_arena {
                    let m = self.next_tmp("mark");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "ChantArenaMark {m} = chant_arena_mark();");
                    Some(m)
                } else {
                    None
                };
                self.indent(level + 1);
                self.out.push_str("for (;;) {\n");
                self.indent(level + 2);
                let _ = writeln!(self.out, "ChantSlice {cur_var};");
                self.indent(level + 2);
                let _ = writeln!(self.out, "if ({maddr_var} != MAP_FAILED) {{");
                self.indent(level + 3);
                let _ = writeln!(self.out, "if ({mp_var} >= {mend_var}) break;");
                self.indent(level + 3);
                let _ = writeln!(self.out, "size_t _rem = (size_t)({mend_var} - {mp_var});");
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "const void *_nl = memchr({mp_var}, '\\n', _rem);"
                );
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "size_t _rlen = _nl ? (size_t)((const char *)_nl - {mp_var}) : _rem;"
                );
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "const char *_nxt = _nl ? ((const char *)_nl + 1) : {mend_var};"
                );
                self.indent(level + 3);
                self.out.push_str("size_t _tlen = _rlen;\n");
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "if (_tlen > 0 && {mp_var}[_tlen - 1] == '\\r') _tlen--;"
                );
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "{cur_var}.ptr = {mp_var}; {cur_var}.len = _tlen; {mp_var} = _nxt;"
                );
                self.indent(level + 2);
                self.out.push_str("} else {\n");
                self.indent(level + 3);
                let _ = writeln!(self.out, "if (!{fp_var}) break;");
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "ssize_t _nr = getline(&{lbuf_var}, &{lcap_var}, {fp_var});"
                );
                self.indent(level + 3);
                self.out.push_str("if (_nr == -1) break;\n");
                self.indent(level + 3);
                self.out.push_str("size_t _ll = (size_t)_nr;\n");
                self.indent(level + 3);
                let _ = writeln!(
                    self.out,
                    "while (_ll > 0 && ({lbuf_var}[_ll - 1] == '\\n' || {lbuf_var}[_ll - 1] == '\\r')) {{ {lbuf_var}[--_ll] = '\\0'; }}"
                );
                self.indent(level + 3);
                let _ = writeln!(self.out, "{cur_var}.ptr = {lbuf_var}; {cur_var}.len = _ll;");
                self.indent(level + 2);
                self.out.push_str("}\n");
                if let Some(ref m) = mark_var {
                    self.indent(level + 2);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                let brk_lbl = (label.is_some() || block_has_break_in_match(body))
                    .then(|| self.next_tmp("brk"));
                let cont_lbl = label.as_ref().map(|_| self.next_tmp("cont"));
                let brk_stream_len = self.active_stream_cleanups.len();
                self.loop_depth += 1;
                self.active_loop_breaks.push((brk_lbl.clone(), self.switch_depth));
                self.push_scope();
                let item_c = self.declare_c_var(item, Type::Text);
                if let Some(sv) = self.slice_vars.last_mut() {
                    sv.insert(item_c.clone());
                }
                if let Some(imm) = self.immutable_vars.last_mut() {
                    imm.insert(item.clone());
                }
                self.indent(level + 2);
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantSlice {item_c} = {cur_var};"
                );
                let cleanup_stmt = format!(
                    "if ({maddr_var} != MAP_FAILED) {{ munmap({maddr_var}, {mlen_var}); }} if ({lbuf_var}) {{ free({lbuf_var}); }} if ({fp_var}) {{ fclose({fp_var}); }} if ({fd_var} >= 0) {{ close({fd_var}); }}"
                );
                self.active_stream_cleanups.push(cleanup_stmt.clone());
                if let Some(ref m) = mark_var {
                    self.active_loop_marks.push(m.clone());
                }
                self.active_loop_targets.push(LoopTarget {
                    user_label: label.clone(),
                    brk_c: brk_lbl.clone(),
                    cont_c: cont_lbl.clone(),
                    brk_stream_len,
                    cont_stream_len: self.active_stream_cleanups.len(),
                    loop_marks_len: self.active_loop_marks.len(),
                    defer_len: self.active_defers.len(),
                });
                self.emit_block(body, level + 2);
                if let Some(ref cl) = cont_lbl {
                    self.indent(level + 2);
                    let _ = writeln!(self.out, "if (0) goto {cl};");
                    self.indent(level + 2);
                    let _ = writeln!(self.out, "{cl}: ;");
                }
                self.active_loop_targets.pop();
                if mark_var.is_some() {
                    self.active_loop_marks.pop();
                }
                self.active_stream_cleanups.pop();
                self.pop_scope();
                self.active_loop_breaks.pop();
                self.loop_depth -= 1;
                self.indent(level + 1);
                self.out.push_str("}\n");
                if let Some(lbl) = brk_lbl {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "if (0) goto {lbl};");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "{lbl}: ;");
                }
                if let Some(m) = mark_var {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.indent(level + 1);
                let _ = writeln!(self.out, "{cleanup_stmt}");
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::EachStdinLine { label, item, body } => {
                let lbuf_var = self.next_tmp("lbuf");
                let lcap_var = self.next_tmp("lcap");
                let cur_var = self.next_tmp("cl");
                let reset_arena = block_allocates_in_arena(
                    body,
                    &self.inline_exec_lists,
                    &self.inline_show_interp,
                    &self.stack_interp_temps,
                ) && !mutates_enclosing_loop_state(body, self.loop_depth, &self.declared_vars);
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "char *{lbuf_var} = NULL; size_t {lcap_var} = 0;"
                );
                let mark_var = if reset_arena {
                    let m = self.next_tmp("mark");
                    self.indent(level);
                    let _ = writeln!(self.out, "ChantArenaMark {m} = chant_arena_mark();");
                    Some(m)
                } else {
                    None
                };
                self.indent(level);
                self.out.push_str("for (;;) {\n");
                self.indent(level + 1);
                let _ = writeln!(self.out, "ChantSlice {cur_var};");
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "ssize_t _nr = getline(&{lbuf_var}, &{lcap_var}, stdin);"
                );
                self.indent(level + 1);
                self.out.push_str("if (_nr == -1) break;\n");
                self.indent(level + 1);
                self.out.push_str("size_t _ll = (size_t)_nr;\n");
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "while (_ll > 0 && ({lbuf_var}[_ll - 1] == '\\n' || {lbuf_var}[_ll - 1] == '\\r')) {{ {lbuf_var}[--_ll] = '\\0'; }}"
                );
                self.indent(level + 1);
                let _ = writeln!(self.out, "{cur_var}.ptr = {lbuf_var}; {cur_var}.len = _ll;");
                if let Some(ref m) = mark_var {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                let brk_lbl = (label.is_some() || block_has_break_in_match(body))
                    .then(|| self.next_tmp("brk"));
                let cont_lbl = label.as_ref().map(|_| self.next_tmp("cont"));
                let brk_stream_len = self.active_stream_cleanups.len();
                self.loop_depth += 1;
                self.active_loop_breaks.push((brk_lbl.clone(), self.switch_depth));
                self.push_scope();
                let item_c = self.declare_c_var(item, Type::Text);
                if let Some(sv) = self.slice_vars.last_mut() {
                    sv.insert(item_c.clone());
                }
                if let Some(imm) = self.immutable_vars.last_mut() {
                    imm.insert(item.clone());
                }
                self.indent(level + 1);
                let _ = writeln!(self.out, "CHANT_UNUSED ChantSlice {item_c} = {cur_var};");
                let cleanup_stmt = format!("if ({lbuf_var}) {{ free({lbuf_var}); {lbuf_var} = NULL; }}");
                self.active_stream_cleanups.push(cleanup_stmt.clone());
                if let Some(ref m) = mark_var {
                    self.active_loop_marks.push(m.clone());
                }
                self.active_loop_targets.push(LoopTarget {
                    user_label: label.clone(),
                    brk_c: brk_lbl.clone(),
                    cont_c: cont_lbl.clone(),
                    brk_stream_len,
                    cont_stream_len: self.active_stream_cleanups.len(),
                    loop_marks_len: self.active_loop_marks.len(),
                    defer_len: self.active_defers.len(),
                });
                self.emit_block(body, level + 1);
                if let Some(ref cl) = cont_lbl {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "if (0) goto {cl};");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "{cl}: ;");
                }
                self.active_loop_targets.pop();
                if mark_var.is_some() {
                    self.active_loop_marks.pop();
                }
                self.active_stream_cleanups.pop();
                self.pop_scope();
                self.active_loop_breaks.pop();
                self.loop_depth -= 1;
                self.indent(level);
                self.out.push_str("}\n");
                if let Some(lbl) = brk_lbl {
                    self.indent(level);
                    let _ = writeln!(self.out, "if (0) goto {lbl};");
                    self.indent(level);
                    let _ = writeln!(self.out, "{lbl}: ;");
                }
                if let Some(m) = mark_var {
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.indent(level);
                let _ = writeln!(self.out, "{cleanup_stmt}");
            }

            IrInstr::Repeat { label, kind, body } => {
                let brk_lbl = (label.is_some() || block_has_break_in_match(body))
                    .then(|| self.next_tmp("brk"));
                let cont_lbl = label.as_ref().map(|_| self.next_tmp("cont"));
                let reset_arena = block_allocates_in_arena(
                    body,
                    &self.inline_exec_lists,
                    &self.inline_show_interp,
                    &self.stack_interp_temps,
                ) && !mutates_enclosing_loop_state(body, self.loop_depth, &self.declared_vars);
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
                self.loop_depth += 1;
                self.active_loop_breaks.push((brk_lbl.clone(), self.switch_depth));
                self.push_scope();
                if let Some(ref m) = mark_var {
                    self.active_loop_marks.push(m.clone());
                }
                self.active_loop_targets.push(LoopTarget {
                    user_label: label.clone(),
                    brk_c: brk_lbl.clone(),
                    cont_c: cont_lbl.clone(),
                    brk_stream_len: self.active_stream_cleanups.len(),
                    cont_stream_len: self.active_stream_cleanups.len(),
                    loop_marks_len: self.active_loop_marks.len(),
                    defer_len: self.active_defers.len(),
                });
                self.emit_block(body, level + 1);
                if let Some(ref cl) = cont_lbl {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "if (0) goto {cl};");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "{cl}: ;");
                }
                self.active_loop_targets.pop();
                if mark_var.is_some() {
                    self.active_loop_marks.pop();
                }
                self.pop_scope();
                self.active_loop_breaks.pop();
                self.loop_depth -= 1;
                self.indent(level);
                self.out.push_str("}\n");
                if let Some(lbl) = brk_lbl {
                    self.indent(level);
                    let _ = writeln!(self.out, "if (0) goto {lbl};");
                    self.indent(level);
                    let _ = writeln!(self.out, "{lbl}: ;");
                }

                if let Some(m) = mark_var {
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
            }

            IrInstr::Stop { message } => {
                let msg_c = self.val_to_c(message);
                if self.active_stream_cleanups.is_empty() {
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_stop({msg_c});");
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "fprintf(stderr, \"Error: %s\\n\", {msg_c});");
                    self.emit_stream_cleanups(level);
                    self.indent(level);
                    self.out.push_str("exit(1);\n");
                }
            }

            IrInstr::Exit { code } => {
                let code_c = self.val_to_c(code);
                if self.active_stream_cleanups.is_empty() {
                    self.indent(level);
                    let _ = writeln!(self.out, "exit((int)({code_c}));");
                } else {
                    let code_var = self.next_tmp("ec");
                    self.indent(level);
                    let _ = writeln!(self.out, "int {code_var} = (int)({code_c});");
                    self.emit_stream_cleanups(level);
                    self.indent(level);
                    let _ = writeln!(self.out, "exit({code_var});");
                }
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

            IrInstr::Break(label) => {
                if let Some(lbl) = label {
                    self.emit_labeled_jump(lbl, true, level);
                } else {
                    if let Some(t) = self.active_loop_targets.last().cloned() {
                        self.emit_defers_from(t.defer_len, level, false);
                    }
                    self.emit_loop_break(level);
                }
            }

            IrInstr::Continue(label) => {
                if let Some(lbl) = label {
                    self.emit_labeled_jump(lbl, false, level);
                } else {
                    if let Some(t) = self.active_loop_targets.last().cloned() {
                        self.emit_defers_from(t.defer_len, level, false);
                    }
                    self.indent(level);
                    self.out.push_str("continue;\n");
                }
            }

            IrInstr::CallTask { name, args } => {
                if name == "arena_trim" {
                    self.indent(level);
                    self.out.push_str("chant_arena_trim();\n");
                    return;
                }
                if name == "signal_trap" && args.is_empty() {
                    self.indent(level);
                    self.out.push_str("chant_signal_trap();\n");
                    return;
                }
                if name == "on_signal_check" && args.is_empty() {
                    self.indent(level);
                    self.out.push_str("if (CHANT_UNLIKELY(chant_sig_interrupted)) {\n");
                    self.emit_defers(level + 1);
                    self.indent(level + 1);
                    self.out.push_str("exit(130);\n");
                    self.indent(level);
                    self.out.push_str("}\n");
                    return;
                }
                if name == "cmd_run" && args.len() == 3 {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "(void)chant_cmd_run({}, {}, {});",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1]),
                        self.val_to_c(&args[2])
                    );
                    return;
                }
                if name == "cmd_stream" && args.len() == 2 {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "(void)chant_cmd_stream({}, {});",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                    return;
                }
                if name == "fs_mkdir_all" && args.len() == 1 {
                    self.indent(level);
                    let _ = writeln!(self.out, "(void)chant_fs_mkdir_all({});", self.val_to_c(&args[0]));
                    return;
                }
                if name == "fs_remove" && args.len() == 1 {
                    self.indent(level);
                    let _ = writeln!(self.out, "(void)chant_fs_remove({});", self.val_to_c(&args[0]));
                    return;
                }
                if name == "fs_remove_all" && args.len() == 1 {
                    self.indent(level);
                    let _ = writeln!(self.out, "(void)chant_fs_remove_all({});", self.val_to_c(&args[0]));
                    return;
                }
                if name == "fs_rename" && args.len() == 2 {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "(void)chant_fs_rename({}, {});",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                    return;
                }
                if name == "env_set" && args.len() == 2 {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "(void)chant_env_set({}, {});",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                    return;
                }
                let zst_mask = self.task_param_zst.get(name).cloned();
                let args_c: Vec<String> = args
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        !zst_mask
                            .as_ref()
                            .and_then(|m| m.get(*i).copied())
                            .unwrap_or(false)
                    })
                    .map(|(_, a)| self.val_to_c(a))
                    .collect();
                self.indent(level);
                let _ = writeln!(self.out, "chant_task_{name}({});", args_c.join(", "));
            }

            IrInstr::Return { val, ty } => {
                let needs_cleanup = !self.active_stream_cleanups.is_empty()
                    || !self.active_loop_marks.is_empty()
                    || !self.active_defers.is_empty();
                if !needs_cleanup {
                    if self.in_task_fn {
                        self.indent(level);
                        self.out.push_str("chant_recursion_exit();\n");
                    }
                    self.indent(level);
                    if let Some(v) = val {
                        if *ty == Some(Type::Text) {
                            let perm_c = self.val_to_perm_c(v);
                            let _ = writeln!(self.out, "return {perm_c};");
                        } else if *ty == Some(Type::Slice) {
                            let s_c = self.val_as_slice_expr(v);
                            let _ = writeln!(self.out, "return {s_c};");
                        } else {
                            let v_c = self.val_to_c(v);
                            let _ = writeln!(self.out, "return {v_c};");
                        }
                    } else {
                        self.out.push_str("return;\n");
                    }
                } else if let Some(v) = val {
                    let ret_var = self.next_tmp("ret");
                    let c_ty = c_value_type(ty.unwrap_or(Type::Text), &self.enums, &self.records, &self.tuples);
                    self.indent(level);
                    if *ty == Some(Type::Text) {
                        let perm_c = self.val_to_perm_c(v);
                        let _ = writeln!(self.out, "{c_ty} {ret_var} = {perm_c};");
                    } else if *ty == Some(Type::Slice) {
                        let s_c = self.val_as_slice_expr(v);
                        let _ = writeln!(self.out, "{c_ty} {ret_var} = {s_c};");
                    } else {
                        let v_c = self.val_to_c(v);
                        let _ = writeln!(self.out, "{c_ty} {ret_var} = {v_c};");
                    }
                    if matches!(ty, Some(Type::Result { .. }))
                        && self.active_defers.iter().any(|(is_err, _)| *is_err)
                    {
                        self.indent(level);
                        let _ = writeln!(self.out, "if (!({ret_var}).is_ok) {{");
                        self.emit_defers_mode(level + 1, true);
                        self.indent(level);
                        self.out.push_str("} else {\n");
                        self.emit_defers_mode(level + 1, false);
                        self.indent(level);
                        self.out.push_str("}\n");
                    } else {
                        self.emit_defers(level);
                    }
                    self.emit_stream_cleanups(level);
                    let marks = self.active_loop_marks.clone();
                    for m in marks.iter().rev() {
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_arena_reset({m});");
                    }
                    if self.in_task_fn {
                        self.indent(level);
                        self.out.push_str("chant_recursion_exit();\n");
                    }
                    self.indent(level);
                    let _ = writeln!(self.out, "return {ret_var};");
                } else {
                    self.emit_defers(level);
                    self.emit_stream_cleanups(level);
                    let marks = self.active_loop_marks.clone();
                    for m in marks.iter().rev() {
                        self.indent(level);
                        let _ = writeln!(self.out, "chant_arena_reset({m});");
                    }
                    if self.in_task_fn {
                        self.indent(level);
                        self.out.push_str("chant_recursion_exit();\n");
                    }
                    self.indent(level);
                    self.out.push_str("return;\n");
                }
            }

            IrInstr::Defer(body) => {
                self.active_defers.push((false, body.clone()));
            }
            IrInstr::ErrDefer(body) => {
                self.active_defers.push((true, body.clone()));
            }

            IrInstr::ListAdd { list, elem_ty, val } => {
                let list_c = self.lookup_c_var(list);
                if *elem_ty == ElemType::Text && self.is_slice_or_len_val(val) {
                    let s_expr = self.val_as_slice_expr(val);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "chant_text_list_add_n({list_c}, ({s_expr}).ptr, ({s_expr}).len);"
                    );
                    return;
                }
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
                let ok_var = self.next_tmp("ok");
                if let Some(argv) = static_shell_free_argv(command) {
                    let mut c_elems: Vec<String> = argv
                        .iter()
                        .map(|a| format!("(char *)\"{}\"", escape_c_str(a)))
                        .collect();
                    c_elems.push("NULL".to_string());
                    let argv_var = self.next_tmp("argv");
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "char *{argv_var}[] = {{ {} }};",
                        c_elems.join(", ")
                    );
                    if let Some((t_name, _)) = target {
                        let promote = self.loop_depth > 0 && self.is_outer_var(t_name);
                        let t_c = self.ensure_target_var(t_name, Type::Text, 0, level);
                        if promote {
                            let tmp_c = self.next_tmp("run");
                            self.indent(level);
                            let _ = writeln!(self.out, "const char *{tmp_c} = {t_c};");
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "int {ok_var} = chant_capture_exec({argv_var}, &{tmp_c});"
                            );
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "if ({ok_var}) {{ {t_c} = chant_perm_strdup({tmp_c}); }}"
                            );
                        } else {
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "int {ok_var} = chant_capture_exec({argv_var}, &{t_c});"
                            );
                        }
                    } else {
                        self.indent(level);
                        let _ = writeln!(self.out, "int {ok_var} = chant_exec({argv_var});");
                    }
                    self.emit_guard(&ok_var, guard, level);
                    return;
                }
                let cmd_c = self.val_to_c(command);
                if let Some((t_name, _)) = target {
                    let promote = self.loop_depth > 0 && self.is_outer_var(t_name);
                    let t_c = self.ensure_target_var(t_name, Type::Text, 0, level);
                    if promote {
                        let tmp_c = self.next_tmp("run");
                        self.indent(level);
                        let _ = writeln!(self.out, "const char *{tmp_c} = {t_c};");
                        self.indent(level);
                        let _ = writeln!(self.out, "int {ok_var} = chant_run({cmd_c}, &{tmp_c});");
                        self.indent(level);
                        let _ = writeln!(self.out, "if ({ok_var}) {{ {t_c} = chant_perm_strdup({tmp_c}); }}");
                    } else {
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "int {ok_var} = chant_run({cmd_c}, &{t_c});"
                        );
                    }
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = chant_run({cmd_c}, NULL);");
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
                if *mode == ReadMode::Text {
                    if let Some(argv) = static_shell_free_argv(command) {
                        let mut c_elems: Vec<String> = argv
                            .iter()
                            .map(|a| format!("(char *)\"{}\"", escape_c_str(a)))
                            .collect();
                        c_elems.push("NULL".to_string());
                        let ok_var = self.next_tmp("ok");
                        let promote = self.loop_depth > 0 && self.is_outer_var(target);
                        let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                        let argv_var = self.next_tmp("argv");
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "char *{argv_var}[] = {{ {} }};",
                            c_elems.join(", ")
                        );
                        if promote {
                            let tmp_c = self.next_tmp("ce");
                            self.indent(level);
                            let _ = writeln!(self.out, "const char *{tmp_c} = {c_target};");
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "int {ok_var} = chant_capture_exec({argv_var}, &{tmp_c});"
                            );
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "if ({ok_var}) {{ {c_target} = chant_perm_strdup({tmp_c}); }}"
                            );
                        } else {
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "int {ok_var} = chant_capture_exec({argv_var}, &{c_target});"
                            );
                        }
                        self.emit_guard(&ok_var, guard, level);
                        return;
                    }
                }
                let cmd_c = self.val_to_c(command);
                self.emit_io_or_capture(*mode, false, &cmd_c, target, guard, level);
            }

            IrInstr::CaptureExec {
                args,
                target,
                guard,
                ..
            } => {
                let ok_var = self.next_tmp("ok");
                let promote = self.loop_depth > 0 && self.is_outer_var(target);
                let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                let dst_var = if promote {
                    let tmp_c = self.next_tmp("ce");
                    self.indent(level);
                    let _ = writeln!(self.out, "const char *{tmp_c} = {c_target};");
                    tmp_c
                } else {
                    c_target.clone()
                };
                let is_inline = if let IrValue::Temp(id) = args {
                    self.deferred_make_lists.remove(id)
                } else {
                    None
                };
                if let Some(items) = is_inline {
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
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_capture_exec({argv_var}, &{dst_var});"
                    );
                } else {
                    let list_c = self.val_to_c(args);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_capture_exec_list({list_c}, &{dst_var});"
                    );
                }
                if promote {
                    self.indent(level);
                    let _ = writeln!(self.out, "if ({ok_var}) {{ {c_target} = chant_perm_strdup({dst_var}); }}");
                }
                self.emit_guard(&ok_var, guard, level);
            }

            IrInstr::Arg {
                index,
                target,
                default_val,
                guard,
                ..
            } => {
                let idx_c = self.val_to_c(index);
                let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                let ok_var = self.next_tmp("ok");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_arg({idx_c}, &{c_target});"
                );
                if let Some(def) = default_val {
                    let def_c = if self.loop_depth > 0 && self.is_outer_var(target) {
                        self.val_to_perm_c(def)
                    } else {
                        self.val_to_c(def)
                    };
                    self.indent(level);
                    let _ = writeln!(self.out, "if (!{ok_var}) {{ {c_target} = {def_c}; }}");
                } else {
                    self.emit_guard(&ok_var, guard, level);
                }
            }

            IrInstr::Env {
                name,
                target,
                default_val,
                guard,
                ..
            } => {
                let name_c = self.val_to_c(name);
                let promote = self.loop_depth > 0 && self.is_outer_var(target);
                let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                let ok_var = self.next_tmp("ok");
                if promote {
                    let tmp_c = self.next_tmp("env");
                    self.indent(level);
                    let _ = writeln!(self.out, "const char *{tmp_c} = {c_target};");
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = chant_env({name_c}, &{tmp_c});");
                    if let Some(def) = default_val {
                        let def_c = self.val_to_perm_c(def);
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "{c_target} = {ok_var} ? chant_perm_strdup({tmp_c}) : {def_c};"
                        );
                    } else {
                        self.indent(level);
                        let _ = writeln!(self.out, "if ({ok_var}) {{ {c_target} = chant_perm_strdup({tmp_c}); }}");
                    }
                } else {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = chant_env({name_c}, &{c_target});"
                    );
                    if let Some(def) = default_val {
                        let def_c = self.val_to_c(def);
                        self.indent(level);
                        let _ = writeln!(self.out, "if (!{ok_var}) {{ {c_target} = {def_c}; }}");
                    }
                }
                if default_val.is_none() {
                    self.emit_guard(&ok_var, guard, level);
                }
            }

            IrInstr::MapSet {
                map,
                val_ty,
                key,
                val,
            } => {
                let map_c = self.lookup_c_var(map);
                let k_slice = self.val_as_slice_expr(key);
                match val_ty {
                    MapValType::Text => {
                        let v_slice = self.val_as_slice_expr(val);
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "chant_text_map_set_n({map_c}, ({k_slice}).ptr, ({k_slice}).len, ({v_slice}).ptr, ({v_slice}).len);"
                        );
                    }
                    MapValType::Number => {
                        let val_c = self.val_to_c(val);
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "chant_num_map_set_n({map_c}, ({k_slice}).ptr, ({k_slice}).len, {val_c});"
                        );
                    }
                }
            }

            IrInstr::MapRemove { map, val_ty, key } => {
                let map_c = self.lookup_c_var(map);
                let k_slice = self.val_as_slice_expr(key);
                let fn_name = match val_ty {
                    MapValType::Text => "chant_text_map_remove_n",
                    MapValType::Number => "chant_num_map_remove_n",
                };
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "{fn_name}({map_c}, ({k_slice}).ptr, ({k_slice}).len);"
                );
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
                let k_slice = self.val_as_slice_expr(key);
                let ok_var = self.next_tmp("ok");
                match val_ty {
                    MapValType::Text => {
                        let promote = self.loop_depth > 0 && self.is_outer_var(target);
                        let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                        if promote {
                            let tmp_c = self.next_tmp("mg");
                            self.indent(level);
                            let _ = writeln!(self.out, "const char *{tmp_c} = {c_target};");
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "int {ok_var} = chant_text_map_get_n({map_c}, ({k_slice}).ptr, ({k_slice}).len, &{tmp_c});"
                            );
                            if let Some(dv) = default_val {
                                let dv_c = self.val_to_perm_c(dv);
                                self.indent(level);
                                let _ = writeln!(
                                    self.out,
                                    "{c_target} = {ok_var} ? chant_perm_strdup({tmp_c}) : {dv_c};"
                                );
                            } else {
                                self.indent(level);
                                let _ = writeln!(
                                    self.out,
                                    "if ({ok_var}) {{ {c_target} = chant_perm_strdup({tmp_c}); }}"
                                );
                                if let Some(g) = guard {
                                    self.emit_guard(&ok_var, g, level);
                                }
                            }
                        } else {
                            self.indent(level);
                            let _ = writeln!(
                                self.out,
                                "int {ok_var} = chant_text_map_get_n({map_c}, ({k_slice}).ptr, ({k_slice}).len, &{c_target});"
                            );
                            if let Some(dv) = default_val {
                                let dv_c = self.val_to_c(dv);
                                self.indent(level);
                                let _ = writeln!(
                                    self.out,
                                    "if (!{ok_var}) {{ {c_target} = {dv_c}; }}"
                                );
                            } else if let Some(g) = guard {
                                self.emit_guard(&ok_var, g, level);
                            }
                        }
                    }
                    MapValType::Number => {
                        let c_target = self.ensure_target_var(target, Type::Number, 0, level);
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "int {ok_var} = chant_num_map_get_n({map_c}, ({k_slice}).ptr, ({k_slice}).len, &{c_target});"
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

            IrInstr::ListGet {
                list,
                elem_ty,
                index,
                target,
                target_is_decl,
                default_val,
                guard,
            } => {
                let list_c = self.lookup_c_var(list);
                let idx_c = self.val_to_c(index);
                let ok_var = self.next_tmp("ok");
                let promote = *elem_ty == ElemType::Text && self.loop_depth > 0 && self.is_outer_var(target);
                let c_target = self.ensure_target_var(target, elem_ty.to_type(), 0, level);
                if *target_is_decl {
                    if let Some(imm) = self.immutable_vars.last_mut() {
                        imm.insert(target.clone());
                    }
                }
                let fn_name = match elem_ty {
                    ElemType::Text => "chant_text_list_get",
                    ElemType::Number => "chant_num_list_get",
                    ElemType::Flag => "chant_flag_list_get",
                };
                if promote {
                    let tmp_c = self.next_tmp("lg");
                    self.indent(level);
                    let _ = writeln!(self.out, "const char *{tmp_c} = {c_target};");
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = {fn_name}({list_c}, {idx_c}, &{tmp_c});"
                    );
                    if let Some(dv) = default_val {
                        let dv_c = self.val_to_perm_c(dv);
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "{c_target} = {ok_var} ? chant_perm_strdup({tmp_c}) : {dv_c};"
                        );
                    } else {
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "if ({ok_var}) {{ {c_target} = chant_perm_strdup({tmp_c}); }}"
                        );
                        if let Some(g) = guard {
                            self.emit_loop_guard(&ok_var, g, level);
                        }
                    }
                } else {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = {fn_name}({list_c}, {idx_c}, &{c_target});"
                    );
                    if let Some(dv) = default_val {
                        let dv_c = self.val_to_c(dv);
                        self.indent(level);
                        let _ = writeln!(self.out, "if (!{ok_var}) {{ {c_target} = {dv_c}; }}");
                    } else if let Some(g) = guard {
                        self.emit_loop_guard(&ok_var, g, level);
                    }
                }
            }

            IrInstr::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            } => {
                let n = targets.len();
                let parts_var = self.next_tmp("parts");
                let ok_var = self.next_tmp("ok");
                let t_slice = self.val_as_slice_expr(text);
                let s_slice = self.val_as_slice_expr(sep);
                self.indent(level);
                let _ = writeln!(self.out, "ChantSlice {parts_var}[{n}];");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "int {ok_var} = chant_split_n({t_slice}, {s_slice}, {parts_var}, {n}u);"
                );
                self.emit_loop_guard(&ok_var, guard, level);
                let can_slice = self.is_immutable_text_source(text);
                for (idx, (t_name, is_decl)) in targets.iter().enumerate() {
                    if *is_decl && can_slice && !self.global_vars.contains(t_name) {
                        let c_name = self.declare_c_var(t_name, Type::Text);
                        if let Some(sv) = self.slice_vars.last_mut() {
                            sv.insert(c_name.clone());
                        }
                        if let Some(imm) = self.immutable_vars.last_mut() {
                            imm.insert(t_name.clone());
                        }
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "CHANT_UNUSED ChantSlice {c_name} = {parts_var}[{idx}];"
                        );
                    } else {
                        let promote = self.loop_depth > 0 && self.is_outer_var(t_name);
                        let c_target = self.ensure_target_var(t_name, Type::Text, 0, level);
                        if *is_decl {
                            if let Some(imm) = self.immutable_vars.last_mut() {
                                imm.insert(t_name.clone());
                            }
                        }
                        let dup_fn = if promote {
                            "chant_arena_persist_dup"
                        } else {
                            "chant_arena_strndup"
                        };
                        self.indent(level);
                        let _ = writeln!(
                            self.out,
                            "{c_target} = {dup_fn}({parts_var}[{idx}].ptr, {parts_var}[{idx}].len);"
                        );
                    }
                }
            }

            IrInstr::EachSlice {
                label,
                item,
                slice,
                body,
            } => {
                let sl_expr = self.val_as_slice_expr(slice);
                let sl_var = self.next_tmp("sl");
                let len_var = self.next_tmp("len");
                let idx_var = self.next_tmp("i");
                let brk_lbl = (label.is_some() || block_has_break_in_match(body))
                    .then(|| self.next_tmp("brk"));
                let cont_lbl = label.as_ref().map(|_| self.next_tmp("cont"));
                let reset_arena = block_allocates_in_arena(
                    body,
                    &self.inline_exec_lists,
                    &self.inline_show_interp,
                    &self.stack_interp_temps,
                ) && !mutates_enclosing_loop_state(body, self.loop_depth, &self.declared_vars);
                let mark_var = if reset_arena {
                    let m = self.next_tmp("mark");
                    self.indent(level);
                    let _ = writeln!(self.out, "ChantArenaMark {m} = chant_arena_mark();");
                    Some(m)
                } else {
                    None
                };

                self.indent(level);
                let _ = writeln!(self.out, "ChantSlice {sl_var} = {sl_expr};");
                self.indent(level);
                let _ = writeln!(self.out, "size_t {len_var} = {sl_var}.len;");
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "for (size_t {idx_var} = 0; {idx_var} < {len_var}; {idx_var}++) {{"
                );
                if let Some(ref m) = mark_var {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.loop_depth += 1;
                self.active_loop_breaks
                    .push((brk_lbl.clone(), self.switch_depth));
                if let Some(ref m) = mark_var {
                    self.active_loop_marks.push(m.clone());
                }
                self.active_loop_targets.push(LoopTarget {
                    user_label: label.clone(),
                    brk_c: brk_lbl.clone(),
                    cont_c: cont_lbl.clone(),
                    brk_stream_len: self.active_stream_cleanups.len(),
                    cont_stream_len: self.active_stream_cleanups.len(),
                    loop_marks_len: self.active_loop_marks.len(),
                    defer_len: self.active_defers.len(),
                });
                self.push_scope();
                let item_c = self.declare_c_var(item, Type::Slice);
                if let Some(sv) = self.slice_vars.last_mut() {
                    sv.insert(item_c.clone());
                }
                if let Some(imm) = self.immutable_vars.last_mut() {
                    imm.insert(item.clone());
                }
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantSlice {item_c} = {{ {sl_var}.ptr + {idx_var}, 1u }};"
                );
                self.emit_block(body, level + 1);
                if let Some(ref cl) = cont_lbl {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "if (0) goto {cl};");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "{cl}: ;");
                }
                self.pop_scope();
                self.active_loop_targets.pop();
                if mark_var.is_some() {
                    self.active_loop_marks.pop();
                }
                self.active_loop_breaks.pop();
                self.loop_depth -= 1;
                self.indent(level);
                self.out.push_str("}\n");
                if let Some(lbl) = brk_lbl {
                    self.indent(level);
                    let _ = writeln!(self.out, "if (0) goto {lbl};");
                    self.indent(level);
                    let _ = writeln!(self.out, "{lbl}: ;");
                }
                if let Some(m) = mark_var {
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
            }
            IrInstr::EachMap { label, item, map, body, .. } => {
                let map_c = self.lookup_c_var(map);
                let idx_var = self.next_tmp("mi");
                let reset_arena = block_allocates_in_arena(
                    body,
                    &self.inline_exec_lists,
                    &self.inline_show_interp,
                    &self.stack_interp_temps,
                ) && !mutates_enclosing_loop_state(body, self.loop_depth, &self.declared_vars);
                let mark_var = if reset_arena {
                    let m = self.next_tmp("mark");
                    self.indent(level);
                    let _ = writeln!(self.out, "ChantArenaMark {m} = chant_arena_mark();");
                    Some(m)
                } else {
                    None
                };
                self.indent(level);
                let _ = writeln!(
                    self.out,
                    "for (size_t {idx_var} = 0; {idx_var} < {map_c}->cap; {idx_var}++) {{"
                );
                if let Some(ref m) = mark_var {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "if (!CHANT_KEY_VALID({map_c}->keys[{idx_var}])) continue;"
                );
                let brk_lbl = label.as_ref().map(|_| self.next_tmp("brk"));
                let cont_lbl = label.as_ref().map(|_| self.next_tmp("cont"));
                self.loop_depth += 1;
                if let Some(ref m) = mark_var {
                    self.active_loop_marks.push(m.clone());
                }
                self.active_loop_targets.push(LoopTarget {
                    user_label: label.clone(),
                    brk_c: brk_lbl.clone(),
                    cont_c: cont_lbl.clone(),
                    brk_stream_len: self.active_stream_cleanups.len(),
                    cont_stream_len: self.active_stream_cleanups.len(),
                    loop_marks_len: self.active_loop_marks.len(),
                    defer_len: self.active_defers.len(),
                });
                self.push_scope();
                let item_c = self.declare_c_var(item, Type::Text);
                self.dyn_text_vars.insert(item_c.clone());
                if let Some(imm) = self.immutable_vars.last_mut() {
                    imm.insert(item.clone());
                }
                if let Some(cl) = self.cstr_lens.last_mut() {
                    cl.insert(item_c.clone(), format!("{map_c}->klens[{idx_var}]"));
                }
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED const char *{item_c} = {map_c}->keys[{idx_var}];"
                );
                self.emit_block(body, level + 1);
                if let Some(ref cl) = cont_lbl {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "if (0) goto {cl};");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "{cl}: ;");
                }
                self.pop_scope();
                self.active_loop_targets.pop();
                if mark_var.is_some() {
                    self.active_loop_marks.pop();
                }
                self.loop_depth -= 1;
                self.indent(level);
                self.out.push_str("}\n");
                if let Some(lbl) = brk_lbl {
                    self.indent(level);
                    let _ = writeln!(self.out, "if (0) goto {lbl};");
                    self.indent(level);
                    let _ = writeln!(self.out, "{lbl}: ;");
                }
                if let Some(m) = mark_var {
                    self.indent(level);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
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

            IrInstr::Assert { cond, line } => {
                let cond_c = self.val_to_c(cond);
                let tname = self
                    .current_test_name
                    .as_deref()
                    .unwrap_or("test")
                    .to_string();
                self.indent(level);
                let _ = writeln!(self.out, "if (CHANT_UNLIKELY(!({cond_c}))) {{");
                self.emit_stream_cleanups(level + 1);
                let marks = self.active_loop_marks.clone();
                for m in marks.iter().rev() {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "printf(\"FAIL  {} (line {line}: assertion failed)\\n\");",
                    escape_c_fmt(&tname)
                );
                self.indent(level + 1);
                self.out.push_str("return false;\n");
                self.indent(level);
                self.out.push_str("}\n");
            }

            IrInstr::AssertEq {
                actual,
                expected,
                ty,
                line,
            } => {
                let tname = self
                    .current_test_name
                    .as_deref()
                    .unwrap_or("test")
                    .to_string();
                let (eq_expr, fmt_spec, a_fmt, e_fmt) = match ty {
                    Type::Text => {
                        let a_c = self.val_to_c(actual);
                        let e_c = self.val_to_c(expected);
                        (
                            format!("(strcmp({a_c}, {e_c}) == 0)"),
                            "\\\"%s\\\"",
                            a_c,
                            e_c,
                        )
                    }
                    Type::Slice => {
                        let a_s = self.val_as_slice_expr(actual);
                        let e_s = self.val_as_slice_expr(expected);
                        (
                            format!("chant_slice_eq({a_s}, {e_s})"),
                            "\\\"%.*s\\\"",
                            format!("(int)({a_s}).len, ({a_s}).ptr"),
                            format!("(int)({e_s}).len, ({e_s}).ptr"),
                        )
                    }
                    Type::Flag => {
                        let a_c = self.val_to_c(actual);
                        let e_c = self.val_to_c(expected);
                        (
                            format!("({a_c} == {e_c})"),
                            "%s",
                            format!("({a_c} ? \"true\" : \"false\")"),
                            format!("({e_c} ? \"true\" : \"false\")"),
                        )
                    }
                    Type::Number => {
                        let a_c = self.val_to_c(actual);
                        let e_c = self.val_to_c(expected);
                        (format!("({a_c} == {e_c})"), "%.15g", a_c, e_c)
                    }
                    Type::Enum(_) => {
                        let a_c = self.val_to_c(actual);
                        let e_c = self.val_to_c(expected);
                        (
                            format!("({a_c} == {e_c})"),
                            "%d",
                            format!("(int)({a_c})"),
                            format!("(int)({e_c})"),
                        )
                    }
                    _ => {
                        let a_c = self.val_to_c(actual);
                        let e_c = self.val_to_c(expected);
                        (format!("({a_c} == {e_c})"), "%d", "0".to_string(), "0".to_string())
                    }
                };
                self.indent(level);
                let _ = writeln!(self.out, "if (CHANT_UNLIKELY(!({eq_expr}))) {{");
                self.emit_stream_cleanups(level + 1);
                let marks = self.active_loop_marks.clone();
                for m in marks.iter().rev() {
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "chant_arena_reset({m});");
                }
                self.indent(level + 1);
                let _ = writeln!(
                    self.out,
                    "printf(\"FAIL  {} (line {line}: assert_eq failed: expected {fmt_spec}, got {fmt_spec})\\n\", {e_fmt}, {a_fmt});",
                    escape_c_fmt(&tname)
                );
                self.indent(level + 1);
                self.out.push_str("return false;\n");
                self.indent(level);
                self.out.push_str("}\n");
            }
        }
    }

    fn ensure_target_var(
        &mut self,
        target: &str,
        ty: Type,
        _buf_len: usize,
        level: usize,
    ) -> String {
        if let Some((existing, _)) = self.lookup_var(target) {
            return existing;
        }
        let c_name = self.declare_c_var(target, ty);
        self.indent(level);
        match ty {
            Type::Text => {
                self.dyn_text_vars.insert(c_name.clone());
                let _ = writeln!(self.out, "CHANT_UNUSED const char *{c_name} = \"\";");
            }
            Type::Number => {
                let _ = writeln!(self.out, "CHANT_UNUSED double {c_name} = 0.0;");
            }
            Type::Flag => {
                let _ = writeln!(self.out, "CHANT_UNUSED bool {c_name} = false;");
            }
            Type::List(_) => {
                let persist = if self.loop_depth == 0 { "true" } else { "false" };
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantTextList {c_name} = chant_text_list_new({persist});"
                );
            }
            Type::MapText => {
                let persist = if self.loop_depth == 0 { "true" } else { "false" };
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantTextMap {c_name} = chant_text_map_new({persist});"
                );
            }
            Type::MapNumber => {
                let persist = if self.loop_depth == 0 { "true" } else { "false" };
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantNumMap {c_name} = chant_num_map_new({persist});"
                );
            }
            Type::Enum(eid) => {
                let ename = &self.enums[eid as usize].name;
                let first_var = &self.enums[eid as usize].variants[0];
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED chant_enum_{ename} {c_name} = CHANT_ENUM_{ename}_{first_var};"
                );
            }
            Type::Record(rid) => {
                let rname = &self.records[rid as usize].name;
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED chant_rec_{rname} {c_name} = {{ 0 }};"
                );
            }
            Type::Tuple(tid) => {
                let tname = c_tuple_name(tid, &self.tuples);
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED {tname} {c_name} = {{ 0 }};"
                );
            }
            Type::Option(inner) => {
                let o_ty = c_option_typedef_name(inner);
                let _ = writeln!(self.out, "CHANT_UNUSED {o_ty} {c_name} = {{ false, 0 }};");
            }
            Type::Slice => {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED ChantSlice {c_name} = {{ \"\", 0u }};"
                );
            }
            Type::Result { ok, err } => {
                let r_ty = c_result_typedef_name(ok, err, &self.enums);
                let _ = writeln!(self.out, "CHANT_UNUSED {r_ty} {c_name} = {{ false, {{ 0 }} }};");
            }
            Type::Unit => {}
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
            let persist = if self.loop_depth == 0 { "true" } else { "false" };
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} _t{dst} = {new_fn}({persist});");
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
            if self.stack_interp_temps.contains(&dst) {
                self.indent(level);
                let _ = writeln!(self.out, "char _sbuf{dst}[64];");
                self.indent(level);
                if args.is_empty() {
                    let _ = writeln!(
                        self.out,
                        "snprintf(_sbuf{dst}, sizeof(_sbuf{dst}), \"{fmt_str}\");"
                    );
                } else {
                    let _ = writeln!(
                        self.out,
                        "snprintf(_sbuf{dst}, sizeof(_sbuf{dst}), \"{fmt_str}\", {});",
                        args.join(", ")
                    );
                }
                self.indent(level);
                let _ = writeln!(self.out, "CHANT_UNUSED const char *_t{dst} = _sbuf{dst};");
                return;
            }
            self.indent(level);
            if args.is_empty() {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED const char *_t{dst} = chant_interp(\"{fmt_str}\");"
                );
            } else {
                let _ = writeln!(
                    self.out,
                    "CHANT_UNUSED const char *_t{dst} = chant_interp(\"{fmt_str}\", {});",
                    args.join(", ")
                );
            }
            return;
        }

        if let IrOp::Unary {
            op: u_op @ (UnaryOp::Trim | UnaryOp::Lower | UnaryOp::Upper),
            val,
        } = op
        {
            match u_op {
                UnaryOp::Trim if self.is_immutable_text_source(val) => {
                    let v_slice = self.val_as_slice_expr(val);
                    self.slice_temps.insert(dst);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "CHANT_UNUSED ChantSlice _t{dst} = chant_trim_slice({v_slice});"
                    );
                    return;
                }
                UnaryOp::Lower | UnaryOp::Upper => {
                    let v_slice = self.val_as_slice_expr(val);
                    let persist = if self.loop_depth == 0 { "true" } else { "false" };
                    let helper = if *u_op == UnaryOp::Lower {
                        "chant_lower_slice"
                    } else {
                        "chant_upper_slice"
                    };
                    self.slice_temps.insert(dst);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "CHANT_UNUSED ChantSlice _t{dst} = {helper}({v_slice}, {persist});"
                    );
                    return;
                }
                _ => {}
            }
        }

        if ty == Type::Unit {
            if matches!(op, IrOp::Call { .. }) {
                if let IrOp::BlackBox { val, .. } = op {
            let val_c = if ty == Type::Slice {
                self.val_as_slice_expr(val)
            } else {
                self.val_to_c(val)
            };
            let c_ty = c_value_type(ty, &self.enums, &self.records, &self.tuples);
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} _t{dst} = {val_c};");
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_BLACK_BOX(_t{dst});");
            return;
        }
        let expr_c = self.render_simple_op_c(op);
                self.indent(level);
                let _ = writeln!(self.out, "{expr_c};");
            }
            return;
        }
        if ty == Type::Unit {
            if matches!(op, IrOp::Call { .. }) {
                if let IrOp::BlackBox { val, .. } = op {
            let val_c = if ty == Type::Slice {
                self.val_as_slice_expr(val)
            } else {
                self.val_to_c(val)
            };
            let c_ty = c_value_type(ty, &self.enums, &self.records, &self.tuples);
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} _t{dst} = {val_c};");
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_BLACK_BOX(_t{dst});");
            return;
        }
        let expr_c = self.render_simple_op_c(op);
                self.indent(level);
                let _ = writeln!(self.out, "{expr_c};");
            }
            return;
        }
        if let IrOp::BlackBox { val, .. } = op {
            let val_c = if ty == Type::Slice {
                self.val_as_slice_expr(val)
            } else {
                self.val_to_c(val)
            };
            let c_ty = c_value_type(ty, &self.enums, &self.records, &self.tuples);
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} _t{dst} = {val_c};");
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_BLACK_BOX(_t{dst});");
            return;
        }
        if let IrOp::BlackBox { val, .. } = op {
            let val_c = if ty == Type::Slice {
                self.val_as_slice_expr(val)
            } else {
                self.val_to_c(val)
            };
            let c_ty = c_value_type(ty, &self.enums, &self.records, &self.tuples);
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_UNUSED {c_ty} _t{dst} = {val_c};");
            self.indent(level);
            let _ = writeln!(self.out, "CHANT_BLACK_BOX(_t{dst});");
            return;
        }
        let expr_c = self.render_simple_op_c(op);

        let c_ty = match ty {
            Type::Text => Cow::Borrowed("const char *"),
            Type::Number => Cow::Borrowed("double "),
            Type::Flag => Cow::Borrowed("bool "),
            Type::List(et) => match et.unwrap_or(ElemType::Text) {
                ElemType::Text => Cow::Borrowed("ChantTextList "),
                ElemType::Number => Cow::Borrowed("ChantNumList "),
                ElemType::Flag => Cow::Borrowed("ChantFlagList "),
            },
            Type::MapText => Cow::Borrowed("ChantTextMap "),
            Type::MapNumber => Cow::Borrowed("ChantNumMap "),
            Type::Enum(eid) => Cow::Owned(format!("chant_enum_{} ", self.enums[eid as usize].name)),
            Type::Record(rid) => Cow::Owned(format!("chant_rec_{} ", self.records[rid as usize].name)),
            Type::Tuple(tid) => Cow::Owned(format!("{} ", c_tuple_name(tid, &self.tuples))),
            Type::Option(inner) => Cow::Owned(format!("{} ", c_option_typedef_name(inner))),
            Type::Slice => {
                self.slice_temps.insert(dst);
                Cow::Borrowed("ChantSlice ")
            }
            Type::Result { ok, err } => {
                Cow::Owned(format!("{} ", c_result_typedef_name(ok, err, &self.enums)))
            }
            Type::Unit => Cow::Borrowed("void "),
        };
        self.indent(level);
        let _ = writeln!(self.out, "CHANT_UNUSED {c_ty}_t{dst} = {expr_c};");
    }

    fn render_simple_op_c(&self, op: &IrOp) -> String {
        match op {
            IrOp::ResultOk { val, res_ty } => {
                let Type::Result { ok, err } = *res_ty else {
                    return "0".to_string();
                };
                let r_ty = c_result_typedef_name(ok, err, &self.enums);
                if ok == chant_core::ast::ScalarType::Unit {
                    format!("(({r_ty}){{ .is_ok = true, .data = {{ .ok = 0 }} }})")
                } else if ok == chant_core::ast::ScalarType::Slice {
                    let s_c = self.val_as_slice_expr(val);
                    format!("(({r_ty}){{ .is_ok = true, .data = {{ .ok = {s_c} }} }})")
                } else {
                    let v_c = self.val_to_c(val);
                    format!("(({r_ty}){{ .is_ok = true, .data = {{ .ok = {v_c} }} }})")
                }
            }
            IrOp::ResultErr { val, res_ty } => {
                let Type::Result { ok, err } = *res_ty else {
                    return "0".to_string();
                };
                let r_ty = c_result_typedef_name(ok, err, &self.enums);
                if err == chant_core::ast::ScalarType::Unit {
                    format!("(({r_ty}){{ .is_ok = false, .data = {{ .err = 0 }} }})")
                } else if err == chant_core::ast::ScalarType::Slice {
                    let s_c = self.val_as_slice_expr(val);
                    format!("(({r_ty}){{ .is_ok = false, .data = {{ .err = {s_c} }} }})")
                } else {
                    let v_c = self.val_to_c(val);
                    format!("(({r_ty}){{ .is_ok = false, .data = {{ .err = {v_c} }} }})")
                }
            }
            IrOp::ResultIsOk(v) => format!("(({}).is_ok)", self.val_to_c(v)),
            IrOp::ResultUnwrap(v) => format!("(({}).data.ok)", self.val_to_c(v)),
            IrOp::ResultUnwrapErr(v) => format!("(({}).data.err)", self.val_to_c(v)),
            IrOp::OptionSome { val, opt_ty } => {
                let Type::Option(inner) = *opt_ty else {
                    unreachable!("OptionSome expects Type::Option");
                };
                let o_ty = c_option_typedef_name(inner);
                let v_c = self.val_to_c(val);
                format!("(({o_ty}){{ .is_some = true, .val = {v_c} }})")
            }
            IrOp::OptionNone { opt_ty } => {
                let Type::Option(inner) = *opt_ty else {
                    unreachable!("OptionNone expects Type::Option");
                };
                let o_ty = c_option_typedef_name(inner);
                format!("(({o_ty}){{ .is_some = false }})")
            }
            IrOp::OptionIsSome(v) => format!("(({}).is_some)", self.val_to_c(v)),
            IrOp::OptionUnwrap(v) => format!("(({}).val)", self.val_to_c(v)),
            IrOp::EnumDebug { val, enum_id } => {
                let ename = &self.enums[*enum_id as usize].name;
                let v_c = self.val_to_c(val);
                format!("chant_enum_names_{ename}[{v_c}]")
            }
            IrOp::RecordInit { rec_id, fields } => {
                let rname = &self.records[*rec_id as usize].name;
                if fields.is_empty() {
                    format!("((chant_rec_{rname}){{ 0 }})")
                } else {
                    let inits: Vec<String> = fields
                        .iter()
                        .map(|(k, v)| format!(".{k} = {}", self.val_to_c(v)))
                        .collect();
                    format!("((chant_rec_{rname}){{ {} }})", inits.join(", "))
                }
            }
            IrOp::FieldAccess { target, field, .. } => {
                if let IrValue::Var(vname) = target {
                    if self.mut_param_vars.contains(vname) {
                        return format!("({}->{field})", self.lookup_c_var(vname));
                    }
                }
                format!("(({}).{field})", self.val_to_c(target))
            }
            IrOp::TupleInit { tup_id, elems } => {
                let tname = c_tuple_name(*tup_id, &self.tuples);
                let inits: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(i, v)| format!(".f{i} = {}", self.val_to_c(v)))
                    .collect();
                format!("(({tname}){{ {} }})", inits.join(", "))
            }
            IrOp::TupleIndex { target, index, .. } => {
                if let IrValue::Var(vname) = target {
                    if self.mut_param_vars.contains(vname) {
                        return format!("({}->f{index})", self.lookup_c_var(vname));
                    }
                }
                format!("(({}).f{index})", self.val_to_c(target))
            }
            IrOp::Value(v) => self.val_to_c(v),
            IrOp::Unary { op: u_op, val } => {
                let v_c = self.val_to_c(val);
                match u_op {
                    UnaryOp::Neg => format!("(-({v_c}))"),
                    UnaryOp::Not => format!("(!({v_c}))"),
                    UnaryOp::BitNot => format!("((double)(~(long long)({v_c})))"),
                    UnaryOp::Trim => format!("chant_trim({v_c})"),
                    UnaryOp::Lower => {
                        let s_expr = self.val_as_slice_expr(val);
                        let persist = if self.loop_depth == 0 { "true" } else { "false" };
                        format!("chant_slice_cstr(chant_lower_slice({s_expr}, {persist}))")
                    }
                    UnaryOp::Upper => {
                        let s_expr = self.val_as_slice_expr(val);
                        let persist = if self.loop_depth == 0 { "true" } else { "false" };
                        format!("chant_slice_cstr(chant_upper_slice({s_expr}, {persist}))")
                    }
                }
            }
            IrOp::Binary { op: b_op, lhs, rhs } => self.emit_binary_c(*b_op, lhs, rhs),
            IrOp::IsEmpty { val, ty: inner_ty } => match inner_ty {
                Type::Slice => {
                    let s_expr = self.val_as_slice_expr(val);
                    format!("(({s_expr}).len == 0)")
                }
                Type::Text if self.is_slice_or_len_val(val) => {
                    let s_expr = self.val_as_slice_expr(val);
                    format!("(({s_expr}).len == 0)")
                }
                Type::Text => {
                    let v_c = self.val_to_c(val);
                    format!("({v_c}[0] == '\\0')")
                }
                Type::List(_) | Type::MapText | Type::MapNumber => {
                    let v_c = self.val_to_c(val);
                    format!("({v_c}->len == 0)")
                }
                _ => "false".to_string(),
            },
            IrOp::IsNotEmpty { val, ty: inner_ty } => match inner_ty {
                Type::Slice => {
                    let s_expr = self.val_as_slice_expr(val);
                    format!("(({s_expr}).len > 0)")
                }
                Type::Text if self.is_slice_or_len_val(val) => {
                    let s_expr = self.val_as_slice_expr(val);
                    format!("(({s_expr}).len > 0)")
                }
                Type::Text => {
                    let v_c = self.val_to_c(val);
                    format!("({v_c}[0] != '\\0')")
                }
                Type::List(_) | Type::MapText | Type::MapNumber => {
                    let v_c = self.val_to_c(val);
                    format!("({v_c}->len > 0)")
                }
                _ => "false".to_string(),
            },
            IrOp::CountOf { val, ty } => {
                if *ty == Type::Slice {
                    let s_expr = self.val_as_slice_expr(val);
                    format!("((double)(({s_expr}).len))")
                } else {
                    let v_c = self.val_to_c(val);
                    format!("((double)({v_c}->len))")
                }
            }
            IrOp::Exists(val) => {
                let v_c = self.val_to_c(val);
                format!("(access({v_c}, F_OK) == 0)")
            }
            IrOp::NotExists(val) => {
                let v_c = self.val_to_c(val);
                format!("(access({v_c}, F_OK) != 0)")
            }
            IrOp::MakeMap(MapValType::Text) => {
                let persist = if self.loop_depth == 0 { "true" } else { "false" };
                format!("chant_text_map_new({persist})")
            }
            IrOp::MakeMap(MapValType::Number) => {
                let persist = if self.loop_depth == 0 { "true" } else { "false" };
                format!("chant_num_map_new({persist})")
            }
            IrOp::Call { name, args } => {
                if name == "buf_writer_new" && args.len() == 1 {
                    return format!("chant_buf_writer_new({})", self.val_to_c(&args[0]));
                }
                if name == "buf_writer_write" && args.len() == 2 {
                    return format!(
                        "chant_buf_writer_write_id({}, {})",
                        self.val_to_c(&args[0]),
                        self.val_as_slice_expr(&args[1])
                    );
                }
                if name == "buf_writer_flush" && args.len() == 1 {
                    return format!("chant_buf_writer_flush_id({})", self.val_to_c(&args[0]));
                }
                if name == "byte_at" && args.len() == 2 {
                    return format!(
                        "chant_byte_at({}, {})",
                        self.val_as_slice_expr(&args[0]),
                        self.val_to_c(&args[1])
                    );
                }
                if name == "cmd_run" && args.len() == 3 {
                    return format!(
                        "chant_cmd_run({}, {}, {})",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1]),
                        self.val_to_c(&args[2])
                    );
                }
                if name == "cmd_stream" && args.len() == 2 {
                    return format!(
                        "chant_cmd_stream({}, {})",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                }
                if name == "cmd_last_exit" && args.is_empty() {
                    return "chant_cmd_last_exit()".to_string();
                }
                if name == "cmd_last_stderr" && args.is_empty() {
                    return "chant_cmd_last_stderr()".to_string();
                }
                if name == "which" && args.len() == 1 {
                    return format!("chant_which({})", self.val_to_c(&args[0]));
                }
                if name == "path_join" && args.len() == 2 {
                    return format!(
                        "chant_path_join({}, {})",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                }
                if name == "path_parent" && args.len() == 1 {
                    return format!("chant_path_parent({})", self.val_to_c(&args[0]));
                }
                if name == "path_filename" && args.len() == 1 {
                    return format!("chant_path_filename({})", self.val_to_c(&args[0]));
                }
                if name == "path_stem" && args.len() == 1 {
                    return format!("chant_path_stem({})", self.val_to_c(&args[0]));
                }
                if name == "path_ext" && args.len() == 1 {
                    return format!("chant_path_ext({})", self.val_to_c(&args[0]));
                }
                if name == "fs_mkdir_all" && args.len() == 1 {
                    return format!("chant_fs_mkdir_all({})", self.val_to_c(&args[0]));
                }
                if name == "fs_remove" && args.len() == 1 {
                    return format!("chant_fs_remove({})", self.val_to_c(&args[0]));
                }
                if name == "fs_remove_all" && args.len() == 1 {
                    return format!("chant_fs_remove_all({})", self.val_to_c(&args[0]));
                }
                if name == "fs_rename" && args.len() == 2 {
                    return format!(
                        "chant_fs_rename({}, {})",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                }
                if name == "fs_stat" && args.len() == 1 {
                    return format!("chant_fs_stat({})", self.val_to_c(&args[0]));
                }
                if name == "fs_size" && args.len() == 1 {
                    return format!("chant_fs_size({})", self.val_to_c(&args[0]));
                }
                if name == "fs_mtime" && args.len() == 1 {
                    return format!("chant_fs_mtime({})", self.val_to_c(&args[0]));
                }
                if name == "fs_is_dir" && args.len() == 1 {
                    return format!("chant_fs_is_dir({})", self.val_to_c(&args[0]));
                }
                if name == "fs_is_file" && args.len() == 1 {
                    return format!("chant_fs_is_file({})", self.val_to_c(&args[0]));
                }
                if name == "fs_glob" && args.len() == 1 {
                    return format!("chant_fs_glob({})", self.val_to_c(&args[0]));
                }
                if name == "regex_captures" && args.len() == 2 {
                    return format!(
                        "chant_regex_captures({}, {})",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                }
                if name == "regex_replace" && args.len() == 3 {
                    return format!(
                        "chant_regex_replace_impl({}, {}, {}, false)",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1]),
                        self.val_to_c(&args[2])
                    );
                }
                if name == "regex_replace_all" && args.len() == 3 {
                    return format!(
                        "chant_regex_replace_impl({}, {}, {}, true)",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1]),
                        self.val_to_c(&args[2])
                    );
                }
                if name == "env_get" && args.len() == 1 {
                    return format!("chant_env_get({})", self.val_to_c(&args[0]));
                }
                if name == "env_set" && args.len() == 2 {
                    return format!(
                        "chant_env_set({}, {})",
                        self.val_to_c(&args[0]),
                        self.val_to_c(&args[1])
                    );
                }
                if name == "read_stdin_line" && args.is_empty() {
                    return "chant_read_stdin_line()".to_string();
                }
                if name == "signal_interrupted" && args.is_empty() {
                    return "chant_signal_interrupted()".to_string();
                }
                let param_tys = self.task_param_types.get(name.as_str());
                let zst_mask = self.task_param_zst.get(name.as_str());
                let args_c: Vec<String> = args
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        !zst_mask
                            .and_then(|m| m.get(*i).copied())
                            .unwrap_or(false)
                    })
                    .map(|(i, a)| {
                        if param_tys.and_then(|v| v.get(i).copied()) == Some(Type::Slice) {
                            self.val_as_slice_expr(a)
                        } else {
                            self.val_to_c(a)
                        }
                    })
                    .collect();
                if matches!(
                    name.as_str(),
                    "wrapping_add"
                        | "wrapping_sub"
                        | "wrapping_mul"
                        | "checked_add"
                        | "checked_sub"
                        | "checked_mul"
                        | "checked_div"
                ) {
                    format!("chant_{name}({})", args_c.join(", "))
                } else {
                    format!("chant_task_{name}({})", args_c.join(", "))
                }
            }
            IrOp::Now => "chant_now()".to_string(),
            IrOp::Timestamp => "chant_timestamp()".to_string(),
            IrOp::Os => "CHANT_OS".to_string(),
            IrOp::Arch => "CHANT_ARCH".to_string(),
            IrOp::Split { text, sep } => {
                let t_s = self.val_as_slice_expr(text);
                let s_s = self.val_as_slice_expr(sep);
                let persist = if self.loop_depth == 0 { "true" } else { "false" };
                format!("chant_split_slice({t_s}, {s_s}, {persist})")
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
                let persist = if self.loop_depth == 0 { "true" } else { "false" };
                format!("chant_files_in({d_c}, {persist})")
            }
            IrOp::SliceRange {
                target,
                start,
                end,
                ..
            } => {
                let sl_c = self.val_as_slice_expr(target);
                let (s_c, has_s) = match start {
                    Some(s) => (self.val_to_c(s), "true"),
                    None => ("0.0".to_string(), "false"),
                };
                let (e_c, has_e) = match end {
                    Some(e) => (self.val_to_c(e), "true"),
                    None => ("0.0".to_string(), "false"),
                };
                format!("chant_slice_range({sl_c}, {s_c}, {has_s}, {e_c}, {has_e})")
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
            IrOp::Interpolate { .. } | IrOp::MakeList { .. } | IrOp::BlackBox { .. } => unreachable!(),
        }
    }

    fn emit_binary_c(&self, op: BinOp, lhs: &IrValue, rhs: &IrValue) -> String {
        match op {
            BinOp::Contains => {
                if self.is_slice_or_len_val(lhs) || self.is_slice_or_len_val(rhs) {
                    let l_s = self.val_as_slice_expr(lhs);
                    let r_s = self.val_as_slice_expr(rhs);
                    format!("chant_slice_contains({l_s}, {r_s})")
                } else {
                    let l_c = self.val_to_c(lhs);
                    let r_c = self.val_to_c(rhs);
                    format!("chant_contains({l_c}, {r_c})")
                }
            }
            BinOp::StartsWith => {
                if let IrValue::ConstText(lit) = rhs {
                    if lit.is_empty() {
                        return "true".to_string();
                    }
                    let lit_len = lit.len();
                    let c_lit = format!("\"{}\"", escape_c_str(lit));
                    if self.is_slice_or_len_val(lhs) {
                        let l_s = self.val_as_slice_expr(lhs);
                        return format!(
                            "(({l_s}).len >= {lit_len}u && memcmp(({l_s}).ptr, {c_lit}, {lit_len}u) == 0)"
                        );
                    }
                    let l_c = self.val_to_c(lhs);
                    return format!("(strncmp({l_c}, {c_lit}, {lit_len}u) == 0)");
                }
                if self.is_slice_or_len_val(lhs) || self.is_slice_or_len_val(rhs) {
                    let l_s = self.val_as_slice_expr(lhs);
                    let r_s = self.val_as_slice_expr(rhs);
                    format!("chant_slice_starts_with({l_s}, {r_s})")
                } else {
                    let l_c = self.val_to_c(lhs);
                    let r_c = self.val_to_c(rhs);
                    format!("chant_starts_with({l_c}, {r_c})")
                }
            }
            BinOp::EndsWith => {
                if let IrValue::ConstText(lit) = rhs {
                    if lit.is_empty() {
                        return "true".to_string();
                    }
                    let lit_len = lit.len();
                    let c_lit = format!("\"{}\"", escape_c_str(lit));
                    if self.is_slice_or_len_val(lhs) {
                        let l_s = self.val_as_slice_expr(lhs);
                        return format!(
                            "(({l_s}).len >= {lit_len}u && memcmp(({l_s}).ptr + (({l_s}).len - {lit_len}u), {c_lit}, {lit_len}u) == 0)"
                        );
                    }
                    let l_c = self.val_to_c(lhs);
                    return format!("chant_ends_with_lit({l_c}, {c_lit}, {lit_len}u)");
                }
                if self.is_slice_or_len_val(lhs) || self.is_slice_or_len_val(rhs) {
                    let l_s = self.val_as_slice_expr(lhs);
                    let r_s = self.val_as_slice_expr(rhs);
                    format!("chant_slice_ends_with({l_s}, {r_s})")
                } else {
                    let l_c = self.val_to_c(lhs);
                    let r_c = self.val_to_c(rhs);
                    format!("chant_ends_with({l_c}, {r_c})")
                }
            }
            BinOp::Matches => {
                if let IrValue::ConstText(pat) = rhs {
                    let slot = self.regex_indices.get(pat).copied().unwrap_or(0);
                    let c_pat = format!("\"{}\"", escape_c_str(pat));
                    if self.is_slice_or_len_val(lhs) {
                        let l_s = self.val_as_slice_expr(lhs);
                        return format!("chant_regex_match_cached_slice({slot}u, {c_pat}, {l_s})");
                    }
                    let l_c = self.val_to_c(lhs);
                    return format!("chant_regex_match_cached({slot}u, {c_pat}, {l_c})");
                }
                if self.is_slice_or_len_val(lhs) || self.is_slice_or_len_val(rhs) {
                    let l_s = self.val_as_slice_expr(lhs);
                    let r_s = self.val_as_slice_expr(rhs);
                    format!("chant_regex_match_dyn_slice({l_s}, {r_s})")
                } else {
                    let l_c = self.val_to_c(lhs);
                    let r_c = self.val_to_c(rhs);
                    format!("chant_regex_match_dyn({l_c}, {r_c})")
                }
            }
            BinOp::Has => {
                let l_c = self.val_to_c(lhs);
                let r_s = self.val_as_slice_expr(rhs);
                let fn_name = match self.val_type(lhs) {
                    Type::MapNumber => "chant_num_map_has_n",
                    _ => "chant_text_map_has_n",
                };
                format!("{fn_name}({l_c}, ({r_s}).ptr, ({r_s}).len)")
            }
            BinOp::Eq | BinOp::Ne | BinOp::Is
                if matches!(self.val_type(lhs), Type::Text | Type::Slice) =>
            {
                let is_ne = op == BinOp::Ne;
                let lit_pair = match (lhs, rhs) {
                    (_, IrValue::ConstText(lit)) => Some((lhs, lit)),
                    (IrValue::ConstText(lit), _) => Some((rhs, lit)),
                    _ => None,
                };
                if let Some((other, lit)) = lit_pair {
                    let lit_len = lit.len();
                    let c_lit = format!("\"{}\"", escape_c_str(lit));
                    if self.is_slice_or_len_val(other) {
                        let s_expr = self.val_as_slice_expr(other);
                        if lit_len == 0 {
                            return if is_ne {
                                format!("(({s_expr}).len != 0)")
                            } else {
                                format!("(({s_expr}).len == 0)")
                            };
                        }
                        return if is_ne {
                            format!(
                                "(({s_expr}).len != {lit_len}u || memcmp(({s_expr}).ptr, {c_lit}, {lit_len}u) != 0)"
                            )
                        } else {
                            format!(
                                "(({s_expr}).len == {lit_len}u && memcmp(({s_expr}).ptr, {c_lit}, {lit_len}u) == 0)"
                            )
                        };
                    }
                    let o_c = self.val_to_c(other);
                    if lit_len == 0 {
                        return if is_ne {
                            format!("({o_c}[0] != '\\0')")
                        } else {
                            format!("({o_c}[0] == '\\0')")
                        };
                    }
                    if !lit.contains('\0') {
                        return if is_ne {
                            format!(
                                "(strncmp({o_c}, {c_lit}, {lit_len}u) != 0 || {o_c}[{lit_len}u] != '\\0')"
                            )
                        } else {
                            format!(
                                "(strncmp({o_c}, {c_lit}, {lit_len}u) == 0 && {o_c}[{lit_len}u] == '\\0')"
                            )
                        };
                    }
                    return if is_ne {
                        format!(
                            "(strlen({o_c}) != {lit_len}u || memcmp({o_c}, {c_lit}, {lit_len}u) != 0)"
                        )
                    } else {
                        format!(
                            "(strlen({o_c}) == {lit_len}u && memcmp({o_c}, {c_lit}, {lit_len}u) == 0)"
                        )
                    };
                }
                if self.is_slice_or_len_val(lhs) || self.is_slice_or_len_val(rhs) {
                    let l_s = self.val_as_slice_expr(lhs);
                    let r_s = self.val_as_slice_expr(rhs);
                    if is_ne {
                        format!("(!chant_slice_eq({l_s}, {r_s}))")
                    } else {
                        format!("chant_slice_eq({l_s}, {r_s})")
                    }
                } else {
                    let l_c = self.val_to_c(lhs);
                    let r_c = self.val_to_c(rhs);
                    let cmp = if is_ne { "!= 0" } else { "== 0" };
                    format!("(strcmp({l_c}, {r_c}) {cmp})")
                }
            }
            _ => {
                let l_c = self.val_to_c(lhs);
                let r_c = self.val_to_c(rhs);
                match op {
                    BinOp::Add => format!("({l_c} + {r_c})"),
                    BinOp::Sub => format!("({l_c} - {r_c})"),
                    BinOp::Mul => format!("({l_c} * {r_c})"),
                    BinOp::Div => format!("chant_div_guard({l_c}, {r_c}, __FILE__, __LINE__)"),
                    BinOp::Mod => format!("chant_mod_guard({l_c}, {r_c}, __FILE__, __LINE__)"),
                    BinOp::BitAnd => format!("((double)((long long)({l_c}) & (long long)({r_c})))"),
                    BinOp::BitOr => format!("((double)((long long)({l_c}) | (long long)({r_c})))"),
                    BinOp::BitXor => format!("((double)((long long)({l_c}) ^ (long long)({r_c})))"),
                    BinOp::Shl => format!("chant_shl({l_c}, {r_c})"),
                    BinOp::Shr => format!("chant_shr({l_c}, {r_c})"),
                    BinOp::Eq | BinOp::Is => format!("({l_c} == {r_c})"),
                    BinOp::Ne => format!("({l_c} != {r_c})"),
                    BinOp::Lt => format!("({l_c} < {r_c})"),
                    BinOp::Le => format!("({l_c} <= {r_c})"),
                    BinOp::Gt => format!("({l_c} > {r_c})"),
                    BinOp::Ge => format!("({l_c} >= {r_c})"),
                    BinOp::And => format!("({l_c} && {r_c})"),
                    BinOp::Or => format!("({l_c} || {r_c})"),
                    _ => unreachable!(),
                }
            }
        }
    }

    fn build_interp_fmt(&self, parts: &[IrInterpPart]) -> (String, Vec<String>) {
        let mut fmt_str = String::new();
        let mut args = Vec::new();
        let mut num_slots_used = 0usize;
        for part in parts {
            match part {
                IrInterpPart::Lit(lit) => fmt_str.push_str(&escape_c_fmt(lit)),
                IrInterpPart::Val { val, ty } => match ty {
                    Type::Text if self.is_slice_or_len_val(val) => {
                        let s_expr = self.val_as_slice_expr(val);
                        fmt_str.push_str("%.*s");
                        args.push(format!("(int)({s_expr}).len, ({s_expr}).ptr"));
                    }
                    Type::Text => {
                        fmt_str.push_str("%s");
                        args.push(self.val_to_c(val));
                    }
                    Type::Number => {
                        let val_c = self.val_to_c(val);
                        if num_slots_used < 8 {
                            num_slots_used += 1;
                            fmt_str.push_str("%s");
                            args.push(format!("chant_fmt_num({val_c})"));
                        } else {
                            fmt_str.push_str("%.15g");
                            args.push(format!("chant_norm_zero({val_c})"));
                        }
                    }
                    Type::Slice => {
                        let s_expr = self.val_as_slice_expr(val);
                        fmt_str.push_str("%.*s");
                        args.push(format!(
                            "(int)(({s_expr}).len), (({s_expr}).ptr ? ({s_expr}).ptr : \"\")"
                        ));
                    }
                    _ => {
                        let val_c = self.val_to_c(val);
                        match ty {
                            Type::Slice => unreachable!(),
                            _ => {
                                fmt_str.push_str("%s");
                                match ty {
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
                                    Type::Enum(eid) => {
                                        let ename = &self.enums[*eid as usize].name;
                                        args.push(format!("chant_enum_names_{ename}[(size_t)({val_c})]"));
                                    }
                                    Type::Result { .. } => {
                                        args.push(format!("(({val_c}).is_ok ? \"Ok(...)\" : \"Err(...)\")"));
                                    }
                                    Type::Option(_) => {
                                        args.push(format!("(({val_c}).is_some ? \"Some(...)\" : \"None\")"));
                                    }
                                    Type::Text | Type::Number | Type::Slice | Type::Unit | Type::Record(_) | Type::Tuple(_) => unreachable!(),
                                }
                            }
                        }
                    }
                },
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
                let promote = self.loop_depth > 0 && self.is_outer_var(target);
                let c_target = self.ensure_target_var(target, Type::Text, 0, level);
                if promote {
                    let tmp_c = self.next_tmp("io");
                    self.indent(level);
                    let _ = writeln!(self.out, "const char *{tmp_c} = {c_target};");
                    self.indent(level);
                    let _ = writeln!(self.out, "int {ok_var} = {fn_name}({src_c}, &{tmp_c});");
                    self.indent(level);
                    let _ = writeln!(self.out, "if ({ok_var}) {{ {c_target} = chant_perm_strdup({tmp_c}); }}");
                } else {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "int {ok_var} = {fn_name}({src_c}, &{c_target});"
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

    fn emit_stream_cleanups(&mut self, level: usize) {
        let cleanups = self.active_stream_cleanups.clone();
        for stmt in cleanups.iter().rev() {
            self.indent(level);
            let _ = writeln!(self.out, "{stmt}");
        }
    }

    fn emit_loop_guard(&mut self, ok_var: &str, guard: &IrGuard, level: usize) {
        if matches!(guard, IrGuard::Skip) && self.loop_depth > 0 {
            self.indent(level);
            let _ = writeln!(self.out, "if (!{ok_var}) {{ continue; }}");
            return;
        }
        self.emit_guard(ok_var, guard, level);
    }

    fn emit_guard(&mut self, ok_var: &str, guard: &IrGuard, level: usize) {
        match guard {
            IrGuard::Stop { message } => {
                let msg_c = self.val_to_c(message);
                if self.active_stream_cleanups.is_empty() {
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "if (CHANT_UNLIKELY(!{ok_var})) {{ chant_stop({msg_c}); }}"
                    );
                } else {
                    self.indent(level);
                    let _ = writeln!(self.out, "if (CHANT_UNLIKELY(!{ok_var})) {{");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "fprintf(stderr, \"Error: %s\\n\", {msg_c});");
                    self.emit_stream_cleanups(level + 1);
                    self.indent(level + 1);
                    self.out.push_str("exit(1);\n");
                    self.indent(level);
                    self.out.push_str("}\n");
                }
            }
            IrGuard::Break => {
                let defer_from = self
                    .active_loop_targets
                    .last()
                    .map(|t| t.defer_len)
                    .unwrap_or(self.active_defers.len());
                let has_loop_defers = defer_from < self.active_defers.len();
                if has_loop_defers {
                    self.indent(level);
                    let _ = writeln!(self.out, "if (CHANT_UNLIKELY(!{ok_var})) {{");
                    self.emit_defers_from(defer_from, level + 1, false);
                    self.emit_loop_break(level + 1);
                    self.indent(level);
                    self.out.push_str("}\n");
                } else {
                    self.indent(level);
                    if let Some((Some(lbl), entry_sw)) = self.active_loop_breaks.last() {
                        if self.switch_depth > *entry_sw {
                            let _ = writeln!(self.out, "if (CHANT_UNLIKELY(!{ok_var})) {{ goto {lbl}; }}");
                        } else {
                            let _ = writeln!(self.out, "if (CHANT_UNLIKELY(!{ok_var})) {{ break; }}");
                        }
                    } else {
                        let _ = writeln!(self.out, "if (CHANT_UNLIKELY(!{ok_var})) {{ break; }}");
                    }
                }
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

    fn emit_defers(&mut self, level: usize) {
        self.emit_defers_mode(level, false);
    }

    fn emit_defers_from(&mut self, from_idx: usize, level: usize, include_err: bool) {
        if from_idx >= self.active_defers.len() {
            return;
        }
        let slice: Vec<(bool, Vec<IrInstr>)> = self.active_defers[from_idx..].to_vec();
        let saved = std::mem::take(&mut self.active_defers);
        for (is_err, body) in slice.iter().rev() {
            if !*is_err || include_err {
                self.emit_block(body, level);
            }
        }
        self.active_defers = saved;
    }

    fn emit_defers_mode(&mut self, level: usize, include_err: bool) {
        if self.active_defers.is_empty() {
            return;
        }
        let saved = std::mem::take(&mut self.active_defers);
        for (is_err, body) in saved.iter().rev() {
            if !*is_err || include_err {
                self.emit_block(body, level);
            }
        }
        self.active_defers = saved;
    }

    fn emit_labeled_jump(&mut self, label: &str, is_break: bool, level: usize) {
        if let Some(t) = self
            .active_loop_targets
            .iter()
            .rev()
            .find(|t| t.user_label.as_deref() == Some(label))
            .cloned()
        {
            self.emit_defers_from(t.defer_len, level, false);
            let stream_from = if is_break { t.brk_stream_len } else { t.cont_stream_len };
            let marks_from = t.loop_marks_len;
            let c_lbl = if is_break { t.brk_c.clone() } else { t.cont_c.clone() };
            let cleanups: Vec<String> = self.active_stream_cleanups[stream_from..].to_vec();
            let marks: Vec<String> = self.active_loop_marks[marks_from..].to_vec();
            for stmt in cleanups.iter().rev() {
                self.indent(level);
                let _ = writeln!(self.out, "{stmt}");
            }
            for m in marks.iter().rev() {
                self.indent(level);
                let _ = writeln!(self.out, "chant_arena_reset({m});");
            }
            if let Some(lbl) = c_lbl {
                self.indent(level);
                let _ = writeln!(self.out, "goto {lbl};");
                return;
            }
        }
        self.indent(level);
        self.out.push_str(if is_break { "break;\n" } else { "continue;\n" });
    }

    fn emit_loop_break(&mut self, level: usize) {
        self.indent(level);
        if let Some((Some(lbl), entry_sw)) = self.active_loop_breaks.last() {
            if self.switch_depth > *entry_sw {
                let _ = writeln!(self.out, "goto {lbl};");
                return;
            }
        }
        self.out.push_str("break;\n");
    }

    fn emit_match(
        &mut self,
        target: &IrValue,
        target_ty: Type,
        arms: &[chant_core::ir::IrMatchArm],
        level: usize,
    ) {
        match target_ty {
            Type::Enum(enum_id) => {
                let target_c = self.val_to_c(target);
                let ename = self.enums[enum_id as usize].name.clone();
                let mv = self.next_tmp("me");
                self.indent(level);
                let _ = writeln!(self.out, "chant_enum_{ename} {mv} = {target_c};");
                self.indent(level);
                let _ = writeln!(self.out, "switch ((int){mv}) {{");
                self.switch_depth += 1;
                let has_wildcard = arms
                    .iter()
                    .any(|a| matches!(a.pattern, IrMatchPattern::Wildcard));
                let mut seen_wildcard = false;
                for (arm_idx, arm) in arms.iter().enumerate() {
                    if seen_wildcard {
                        break;
                    }
                    match &arm.pattern {
                        IrMatchPattern::Enum {
                            enum_id: eid,
                            variant_id,
                        } => {
                            let ename = self.enums[*eid as usize].name.clone();
                            let vname = self.enums[*eid as usize].variants[*variant_id as usize].clone();
                            self.indent(level + 1);
                            if !has_wildcard && arm_idx + 1 == arms.len() {
                                let _ = writeln!(
                                    self.out,
                                    "case CHANT_ENUM_{ename}_{vname}: default: {{"
                                );
                            } else {
                                let _ = writeln!(self.out, "case CHANT_ENUM_{ename}_{vname}: {{");
                            }
                        }
                        IrMatchPattern::Wildcard => {
                            seen_wildcard = true;
                            self.indent(level + 1);
                            self.out.push_str("default: {\n");
                        }
                        _ => continue,
                    }
                    self.push_scope();
                    self.emit_block(&arm.body, level + 2);
                    self.pop_scope();
                    self.indent(level + 1);
                    self.out.push_str("} break;\n");
                }
                self.switch_depth -= 1;
                self.indent(level);
                self.out.push_str("}\n");
            }
            Type::Number => {
                let target_c = self.val_to_c(target);
                let mv = self.next_tmp("mn");
                self.indent(level);
                let _ = writeln!(self.out, "double {mv} = {target_c};");

                let mut active_arms = Vec::new();
                let mut wildcard_body: Option<&[IrInstr]> = None;
                let mut all_int = true;
                for arm in arms {
                    match &arm.pattern {
                        IrMatchPattern::Wildcard => {
                            wildcard_body = Some(&arm.body);
                            break;
                        }
                        IrMatchPattern::Num(n) => {
                            if !(n.is_finite() && n.fract() == 0.0 && n.abs() < 9e18) {
                                all_int = false;
                            }
                            active_arms.push((*n, &arm.body));
                        }
                        _ => {}
                    }
                }

                if active_arms.is_empty() {
                    if let Some(wb) = wildcard_body {
                        self.push_scope();
                        self.emit_block(wb, level);
                        self.pop_scope();
                    }
                    return;
                }

                if all_int {
                    let mi = self.next_tmp("mi");
                    let done = wildcard_body.map(|_| self.next_tmp("md"));
                    if let Some(ref d) = done {
                        self.indent(level);
                        let _ = writeln!(self.out, "bool {d} = false;");
                    }
                    self.indent(level);
                    let _ = writeln!(self.out, "long long {mi} = (long long){mv};");
                    self.indent(level);
                    let _ = writeln!(self.out, "if ({mv} == (double){mi}) {{");
                    self.indent(level + 1);
                    let _ = writeln!(self.out, "switch ({mi}) {{");
                    self.switch_depth += 1;
                    for (n, body) in active_arms {
                        let ni = n as i64;
                        self.indent(level + 2);
                        if let Some(ref d) = done {
                            let _ = writeln!(self.out, "case {ni}LL: {d} = true; {{");
                        } else {
                            let _ = writeln!(self.out, "case {ni}LL: {{");
                        }
                        self.push_scope();
                        self.emit_block(body, level + 3);
                        self.pop_scope();
                        self.indent(level + 2);
                        self.out.push_str("} break;\n");
                    }
                    self.switch_depth -= 1;
                    self.indent(level + 1);
                    self.out.push_str("}\n");
                    self.indent(level);
                    self.out.push_str("}\n");
                    if let (Some(d), Some(wb)) = (done, wildcard_body) {
                        self.indent(level);
                        let _ = writeln!(self.out, "if (!{d}) {{");
                        self.push_scope();
                        self.emit_block(wb, level + 1);
                        self.pop_scope();
                        self.indent(level);
                        self.out.push_str("}\n");
                    }
                } else {
                    for (idx, (n, body)) in active_arms.iter().enumerate() {
                        let n_c = format_c_num(*n);
                        self.indent(level);
                        if idx == 0 {
                            let _ = writeln!(self.out, "if ({mv} == {n_c}) {{");
                        } else {
                            let _ = writeln!(self.out, "}} else if ({mv} == {n_c}) {{");
                        }
                        self.push_scope();
                        self.emit_block(body, level + 1);
                        self.pop_scope();
                    }
                    if let Some(wb) = wildcard_body {
                        self.indent(level);
                        self.out.push_str("} else {\n");
                        self.push_scope();
                        self.emit_block(wb, level + 1);
                        self.pop_scope();
                    }
                    self.indent(level);
                    self.out.push_str("}\n");
                }
            }
            Type::Text => {
                let is_slice = self.is_slice_or_len_val(target);
                let (ptr_expr, len_expr) = if is_slice {
                    let s_var = self.next_tmp("ms");
                    let s_expr = self.val_as_slice_expr(target);
                    self.indent(level);
                    let _ = writeln!(self.out, "ChantSlice {s_var} = {s_expr};");
                    (format!("{s_var}.ptr"), format!("{s_var}.len"))
                } else {
                    let p_var = self.next_tmp("mp");
                    let l_var = self.next_tmp("ml");
                    let t_c = self.val_to_c(target);
                    self.indent(level);
                    let _ = writeln!(
                        self.out,
                        "const char *{p_var} = {t_c}; size_t {l_var} = strlen({p_var});"
                    );
                    (p_var, l_var)
                };

                let mut active_arms = Vec::new();
                let mut wildcard_body: Option<&[IrInstr]> = None;
                for arm in arms {
                    match &arm.pattern {
                        IrMatchPattern::Wildcard => {
                            wildcard_body = Some(&arm.body);
                            break;
                        }
                        IrMatchPattern::Text(s) => {
                            active_arms.push((s.as_str(), &arm.body));
                        }
                        _ => {}
                    }
                }

                if active_arms.is_empty() {
                    if let Some(wb) = wildcard_body {
                        self.push_scope();
                        self.emit_block(wb, level);
                        self.pop_scope();
                    }
                    return;
                }

                for (idx, (lit, body)) in active_arms.iter().enumerate() {
                    let kw = if idx == 0 { "if" } else { "} else if" };
                    self.indent(level);
                    if lit.is_empty() {
                        let _ = writeln!(self.out, "{kw} ({len_expr} == 0u) {{");
                    } else {
                        let esc = escape_c_str(lit);
                        let n = lit.len();
                        let _ = writeln!(
                            self.out,
                            "{kw} ({len_expr} == {n}u && memcmp({ptr_expr}, \"{esc}\", {n}u) == 0) {{"
                        );
                    }
                    self.push_scope();
                    self.emit_block(body, level + 1);
                    self.pop_scope();
                }
                if let Some(wb) = wildcard_body {
                    self.indent(level);
                    self.out.push_str("} else {\n");
                    self.push_scope();
                    self.emit_block(wb, level + 1);
                    self.pop_scope();
                }
                self.indent(level);
                self.out.push_str("}\n");
            }
            _ => {}
        }
    }
}

fn block_has_break_in_match(instrs: &[IrInstr]) -> bool {
    fn walk_guard(g: &IrGuard, in_match: bool) -> bool {
        if let IrGuard::Block(b) = g {
            walk_block(b, in_match)
        } else {
            matches!(g, IrGuard::Break) && in_match
        }
    }
    fn walk_block(instrs: &[IrInstr], in_match: bool) -> bool {
        for instr in instrs {
            match instr {
                IrInstr::Break(_) if in_match => return true,
                IrInstr::Match { arms, .. } => {
                    if arms.iter().any(|arm| walk_block(&arm.body, true)) {
                        return true;
                    }
                }
                IrInstr::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    if walk_block(then_body, in_match) || walk_block(else_body, in_match) {
                        return true;
                    }
                }
                // Inner loops establish their own `break` boundary, so don't recurse into them.
                IrInstr::Each { .. }
                | IrInstr::EachFileLine { .. }
                | IrInstr::EachStdinLine { .. }
                | IrInstr::EachMap { .. }
                | IrInstr::EachSlice { .. }
                | IrInstr::Repeat { .. } => {}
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
                | IrInstr::SplitDestruct { guard, .. } => {
                    if walk_guard(guard, in_match) {
                        return true;
                    }
                }
                IrInstr::MapGet { guard: Some(g), .. }
                | IrInstr::ListGet { guard: Some(g), .. } => {
                    if walk_guard(g, in_match) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
    walk_block(instrs, false)
}

fn c_scalar_type(
    s: chant_core::ast::ScalarType,
    enums: &[EnumDef],
    records: &[chant_core::ast::RecordDef],
    tuples: &[Vec<Type>],
) -> String {
    match s {
        chant_core::ast::ScalarType::Text => "const char *".to_string(),
        chant_core::ast::ScalarType::Number => "double".to_string(),
        chant_core::ast::ScalarType::Flag => "bool".to_string(),
        chant_core::ast::ScalarType::Slice => "ChantSlice".to_string(),
        chant_core::ast::ScalarType::Enum(eid) => format!("chant_enum_{}", enums[eid as usize].name),
        chant_core::ast::ScalarType::Record(rid) => format!("chant_rec_{}", records[rid as usize].name),
        chant_core::ast::ScalarType::Tuple(tid) => c_tuple_name(tid, tuples),
        chant_core::ast::ScalarType::Unit => "uint8_t".to_string(),
    }
}

fn c_option_typedef_name(inner: chant_core::ast::ScalarType) -> String {
    format!("chant_opt_{}", c_scalar_tag(inner))
}

fn c_scalar_tag(s: chant_core::ast::ScalarType) -> String {
    match s {
        chant_core::ast::ScalarType::Text => "t".to_string(),
        chant_core::ast::ScalarType::Number => "n".to_string(),
        chant_core::ast::ScalarType::Flag => "f".to_string(),
        chant_core::ast::ScalarType::Slice => "s".to_string(),
        chant_core::ast::ScalarType::Enum(id) => format!("e{id}"),
        chant_core::ast::ScalarType::Record(id) => format!("r{id}"),
        chant_core::ast::ScalarType::Tuple(id) => format!("tup{id}"),
        chant_core::ast::ScalarType::Unit => "u".to_string(),
    }
}

fn c_result_typedef_name(
    ok: chant_core::ast::ScalarType,
    err: chant_core::ast::ScalarType,
    _enums: &[EnumDef],
) -> String {
    format!("chant_res_{}_{}", c_scalar_tag(ok), c_scalar_tag(err))
}

fn c_tuple_name(tup_id: u16, tuples: &[Vec<Type>]) -> String {
    let Some(elems) = tuples.get(tup_id as usize) else {
        return format!("chs_tup_{tup_id}");
    };
    let mut parts = Vec::with_capacity(elems.len());
    for &t in elems {
        parts.push(match t {
            Type::Text => "TEXT".to_string(),
            Type::Number => "NUMBER".to_string(),
            Type::Flag => "FLAG".to_string(),
            Type::Slice => "SLICE".to_string(),
            Type::Unit => "UNIT".to_string(),
            Type::List(Some(ElemType::Text)) => "LIST_TEXT".to_string(),
            Type::List(Some(ElemType::Number)) => "LIST_NUMBER".to_string(),
            Type::List(Some(ElemType::Flag)) => "LIST_FLAG".to_string(),
            Type::List(None) => "LIST".to_string(),
            Type::MapText => "MAP_TEXT".to_string(),
            Type::MapNumber => "MAP_NUMBER".to_string(),
            Type::Enum(id) => format!("E{id}"),
            Type::Record(id) => format!("R{id}"),
            Type::Tuple(id) => format!("T{id}"),
            Type::Option(inner) => format!("OPT_{}", c_scalar_tag(inner)),
            Type::Result { ok, err } => format!("RES_{}_{}", c_scalar_tag(ok), c_scalar_tag(err)),
        });
    }
    format!("chs_tup_{}", parts.join("_"))
}

fn c_value_type(
    ty: Type,
    enums: &[EnumDef],
    records: &[chant_core::ast::RecordDef],
    tuples: &[Vec<Type>],
) -> Cow<'static, str> {
    match ty {
        Type::Text => Cow::Borrowed("const char *"),
        Type::Number => Cow::Borrowed("double"),
        Type::Flag => Cow::Borrowed("bool"),
        Type::List(et) => Cow::Borrowed(c_list_type(et.unwrap_or(ElemType::Text))),
        Type::MapText => Cow::Borrowed("ChantTextMap"),
        Type::MapNumber => Cow::Borrowed("ChantNumMap"),
        Type::Enum(eid) => Cow::Owned(format!("chant_enum_{}", enums[eid as usize].name)),
        Type::Record(rid) => Cow::Owned(format!("chant_rec_{}", records[rid as usize].name)),
        Type::Tuple(tid) => Cow::Owned(c_tuple_name(tid, tuples)),
        Type::Option(inner) => Cow::Owned(c_option_typedef_name(inner)),
        Type::Slice => Cow::Borrowed("ChantSlice"),
        Type::Result { ok, err } => Cow::Owned(c_result_typedef_name(ok, err, enums)),
        Type::Unit => Cow::Borrowed("void"),
    }
}

fn try_const_show_line(instr: &IrInstr) -> Option<String> {
    let IrInstr::Show { val, ty } = instr else {
        return None;
    };
    match (ty, val) {
        (Type::Text, IrValue::ConstText(s)) if !s.contains('\0') => Some(s.clone()),
        (Type::Number, IrValue::ConstNum(n)) => Some(format_chant_num(*n)),
        (Type::Flag, IrValue::ConstFlag(b)) => Some(if *b { "true" } else { "false" }.to_string()),
        _ => None,
    }
}

fn is_inlineable_task(task: &IrTask) -> bool {
    fn check_block(instrs: &[IrInstr], task_name: &str, count: &mut usize) -> bool {
        for instr in instrs {
            *count += 1;
            if *count > 12 {
                return false;
            }
            match instr {
                IrInstr::Each { .. }
                | IrInstr::EachFileLine { .. }
                | IrInstr::EachStdinLine { .. }
                | IrInstr::EachMap { .. }
                | IrInstr::EachSlice { .. }
                | IrInstr::Repeat { .. }
                | IrInstr::RunShell { .. }
                | IrInstr::RunExec { .. }
                | IrInstr::Capture { .. }
                | IrInstr::CaptureExec { .. }
                | IrInstr::Read { .. }
                | IrInstr::Write { .. }
                | IrInstr::Ask { .. }
                | IrInstr::Stop { .. }
                | IrInstr::Exit { .. } => return false,
                IrInstr::CallTask { name, .. } if name == task_name => return false,
                IrInstr::AssignTemp {
                    op: IrOp::Call { name, .. },
                    ..
                } if name == task_name => return false,
                IrInstr::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    if !check_block(then_body, task_name, count)
                        || !check_block(else_body, task_name, count)
                    {
                        return false;
                    }
                }
                IrInstr::Match { arms, .. } => {
                    for arm in arms {
                        if !check_block(&arm.body, task_name, count) {
                            return false;
                        }
                    }
                }
                _ => {}
            }
        }
        true
    }
    let mut count = 0usize;
    check_block(&task.body, &task.name, &mut count)
}

fn count_const_strs_val(v: &IrValue, counts: &mut HashMap<String, usize>) {
    if let IrValue::ConstText(s) = v {
        *counts.entry(s.clone()).or_insert(0) += 1;
    }
}

fn count_const_strs_op(op: &IrOp, counts: &mut HashMap<String, usize>) {
    match op {
        IrOp::Value(v)
        | IrOp::Unary { val: v, .. }
        | IrOp::IsEmpty { val: v, .. }
        | IrOp::IsNotEmpty { val: v, .. }
        | IrOp::CountOf { val: v, .. }
        | IrOp::Exists(v)
        | IrOp::NotExists(v)
        | IrOp::FilesIn(v)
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
        | IrOp::OptionUnwrap(v) => count_const_strs_val(v, counts),
        IrOp::OptionNone { .. } => {}
        IrOp::RecordInit { fields, .. } => {
            for (_, v) in fields {
                count_const_strs_val(v, counts);
            }
        }
        IrOp::TupleInit { elems, .. } => {
            for v in elems {
                count_const_strs_val(v, counts);
            }
        }
        IrOp::Binary { lhs, rhs, .. }
        | IrOp::Split { text: lhs, sep: rhs }
        | IrOp::Join { list: lhs, sep: rhs } => {
            count_const_strs_val(lhs, counts);
            count_const_strs_val(rhs, counts);
        }
        IrOp::Replace { old, new, text } => {
            count_const_strs_val(old, counts);
            count_const_strs_val(new, counts);
            count_const_strs_val(text, counts);
        }
        IrOp::ListAt {
            list,
            index,
            default,
            ..
        } => {
            count_const_strs_val(list, counts);
            count_const_strs_val(index, counts);
            if let Some(d) = default {
                count_const_strs_val(d, counts);
            }
        }
        IrOp::SliceRange {
            target, start, end, ..
        } => {
            count_const_strs_val(target, counts);
            if let Some(s) = start {
                count_const_strs_val(s, counts);
            }
            if let Some(e) = end {
                count_const_strs_val(e, counts);
            }
        }
        IrOp::Interpolate { parts } => {
            for p in parts {
                if let IrInterpPart::Val { val, .. } = p {
                    count_const_strs_val(val, counts);
                }
            }
        }
        IrOp::MakeList { items, .. } | IrOp::Call { args: items, .. } => {
            for it in items {
                count_const_strs_val(it, counts);
            }
        }
        IrOp::MakeMap(_) | IrOp::Now | IrOp::Timestamp | IrOp::Os | IrOp::Arch => {}
        IrOp::BlackBox { val, .. } => count_const_strs_val(val, counts),
    }
}

fn count_const_strs_block(block: &[IrInstr], counts: &mut HashMap<String, usize>) {
    for ins in block {
        match ins {
            IrInstr::DeclVar { val, .. }
            | IrInstr::Show { val, .. }
            | IrInstr::Assert { cond: val, .. }
            | IrInstr::Stop { message: val }
            | IrInstr::Exit { code: val }
            | IrInstr::Sleep { duration: val, .. }
            | IrInstr::ListAdd { val, .. }
            | IrInstr::ListRemove { val, .. } => count_const_strs_val(val, counts),
            IrInstr::AssignTemp { op, .. } => count_const_strs_op(op, counts),
            IrInstr::AssignVar { val: Some(v), .. }
            | IrInstr::FieldAssign { val: Some(v), .. }
            | IrInstr::Return { val: Some(v), .. } => {
                count_const_strs_val(v, counts)
            }
            IrInstr::If {
                cond,
                then_body,
                else_body,
            } => {
                count_const_strs_val(cond, counts);
                count_const_strs_block(then_body, counts);
                count_const_strs_block(else_body, counts);
            }
            IrInstr::Match { target, arms, .. } => {
                count_const_strs_val(target, counts);
                for arm in arms {
                    count_const_strs_block(&arm.body, counts);
                }
            }
            IrInstr::Each { list, body, .. } => {
                count_const_strs_val(list, counts);
                count_const_strs_block(body, counts);
            }
            IrInstr::EachSlice { slice, body, .. } => {
                count_const_strs_val(slice, counts);
                count_const_strs_block(body, counts);
            }
            IrInstr::EachFileLine { path, body, .. } => {
                count_const_strs_val(path, counts);
                count_const_strs_block(body, counts);
            }
            IrInstr::EachStdinLine { body, .. } => {
                count_const_strs_block(body, counts);
            }
            IrInstr::Repeat { kind, body, .. } => {
                if let IrRepeatKind::Times(c) = kind {
                    count_const_strs_val(c, counts);
                }
                count_const_strs_block(body, counts);
            }
            IrInstr::EachMap { body, .. } | IrInstr::Defer(body) | IrInstr::ErrDefer(body) => {
                count_const_strs_block(body, counts);
            }
            IrInstr::CallTask { args, .. } => {
                for a in args {
                    count_const_strs_val(a, counts);
                }
            }
            IrInstr::MapSet { key, val, .. } => {
                count_const_strs_val(key, counts);
                count_const_strs_val(val, counts);
            }
            IrInstr::MapRemove { key, .. } => count_const_strs_val(key, counts),
            IrInstr::MapGet {
                key, default_val, ..
            }
            | IrInstr::ListGet {
                index: key,
                default_val,
                ..
            } => {
                count_const_strs_val(key, counts);
                if let Some(d) = default_val {
                    count_const_strs_val(d, counts);
                }
            }
            _ => {}
        }
    }
}

fn c_task_attr_prefix(task: &IrTask) -> String {
    let mut prefix = String::new();
    if task.attrs.cold {
        prefix.push_str("CHANT_COLD ");
    }
    match task.attrs.inline {
        chant_core::ast::InlineAttr::Default => prefix.push_str("inline "),
        chant_core::ast::InlineAttr::Always => prefix.push_str("CHANT_ALWAYS_INLINE "),
        chant_core::ast::InlineAttr::Never => prefix.push_str("CHANT_NOINLINE "),
        chant_core::ast::InlineAttr::None => {
            if !task.attrs.cold && is_inlineable_task(task) {
                prefix.push_str("inline ");
            }
        }
    }
    prefix
}

fn c_task_signature(
    task: &IrTask,
    enums: &[EnumDef],
    records: &[chant_core::ast::RecordDef],
    tuples: &[Vec<Type>],
) -> String {
    let ret = match task.return_ty {
        Some(rt) => c_value_type(rt, enums, records, tuples),
        None => Cow::Borrowed("void"),
    };
    let text_param_count = task
        .params
        .iter()
        .filter(|(_, ty)| *ty == Type::Text)
        .count();
    let slice_param_count = task
        .params
        .iter()
        .filter(|(_, ty)| *ty == Type::Slice)
        .count();
    let can_restrict_text = task.is_pure && text_param_count == 1 && slice_param_count == 0;
    let non_zst_params: Vec<_> = task
        .params
        .iter()
        .enumerate()
        .filter(|(_, (_, ty))| !ty.is_zst())
        .collect();
    let params = if non_zst_params.is_empty() {
        "void".to_string()
    } else {
        non_zst_params
            .iter()
            .map(|&(idx, (n, ty))| {
                let is_mut = task.mut_params.get(idx).copied().unwrap_or(false);
                if is_mut {
                    format!(
                        "{} * CHANT_RESTRICT v_{n}",
                        c_value_type(*ty, enums, records, tuples)
                    )
                } else if task.is_pure && *ty == Type::Slice {
                    format!("const ChantSlice v_{n}")
                } else if can_restrict_text && *ty == Type::Text {
                    format!("const char * CHANT_RESTRICT v_{n}")
                } else {
                    format!("{} v_{n}", c_value_type(*ty, enums, records, tuples))
                }
            })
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

fn is_inlineable_flag_op(op: &IrOp) -> bool {
    matches!(
        op,
        IrOp::Value(_)
            | IrOp::Unary {
                op: UnaryOp::Not,
                ..
            }
            | IrOp::Binary { .. }
            | IrOp::IsEmpty { .. }
            | IrOp::IsNotEmpty { .. }
            | IrOp::Exists(_)
            | IrOp::NotExists(_)
            | IrOp::Call { .. }
    )
}

fn val_is_temp(val: &IrValue, dst: u32) -> bool {
    matches!(val, IrValue::Temp(id) if *id == dst)
}

fn op_uses_temp(op: &IrOp, dst: u32) -> bool {
    match op {
        IrOp::Value(v)
        | IrOp::Unary { val: v, .. }
        | IrOp::IsEmpty { val: v, .. }
        | IrOp::IsNotEmpty { val: v, .. }
        | IrOp::CountOf { val: v, .. }
        | IrOp::Exists(v)
        | IrOp::NotExists(v)
        | IrOp::FilesIn(v) => val_is_temp(v, dst),
        IrOp::Binary { lhs, rhs, .. }
        | IrOp::Split { text: lhs, sep: rhs }
        | IrOp::Join { list: lhs, sep: rhs } => val_is_temp(lhs, dst) || val_is_temp(rhs, dst),
        IrOp::Replace { old, new, text } => {
            val_is_temp(old, dst) || val_is_temp(new, dst) || val_is_temp(text, dst)
        }
        IrOp::ListAt {
            list,
            index,
            default,
            ..
        } => {
            val_is_temp(list, dst)
                || val_is_temp(index, dst)
                || default.as_ref().is_some_and(|d| val_is_temp(d, dst))
        }
        IrOp::SliceRange {
            target,
            start,
            end,
            ..
        } => {
            val_is_temp(target, dst)
                || start.as_ref().is_some_and(|s| val_is_temp(s, dst))
                || end.as_ref().is_some_and(|e| val_is_temp(e, dst))
        }
        IrOp::Interpolate { parts } => parts
            .iter()
            .any(|p| matches!(p, IrInterpPart::Val { val, .. } if val_is_temp(val, dst))),
        IrOp::MakeList { items, .. } | IrOp::Call { args: items, .. } => {
            items.iter().any(|v| val_is_temp(v, dst))
        }
        IrOp::MakeMap(_) | IrOp::Now | IrOp::Timestamp | IrOp::Os | IrOp::Arch => false,
        IrOp::BlackBox { val, .. }
        | IrOp::ResultOk { val, .. }
        | IrOp::ResultErr { val, .. }
        | IrOp::ResultIsOk(val)
        | IrOp::ResultUnwrap(val)
        | IrOp::ResultUnwrapErr(val)
        | IrOp::EnumDebug { val, .. }
        | IrOp::FieldAccess { target: val, .. }
        | IrOp::TupleIndex { target: val, .. }
        | IrOp::OptionSome { val, .. }
        | IrOp::OptionIsSome(val)
        | IrOp::OptionUnwrap(val) => val_is_temp(val, dst),
        IrOp::OptionNone { .. } => false,
        IrOp::RecordInit { fields, .. } => fields.iter().any(|(_, v)| val_is_temp(v, dst)),
        IrOp::TupleInit { elems, .. } => elems.iter().any(|v| val_is_temp(v, dst)),
    }
}

fn instr_uses_temp_immediately(instr: &IrInstr, dst: u32) -> bool {
    match instr {
        IrInstr::AssignTemp { op, .. } => op_uses_temp(op, dst),
        IrInstr::DeclVar { val, .. }
        | IrInstr::Show { val, .. }
        | IrInstr::Stop { message: val }
        | IrInstr::Exit { code: val }
        | IrInstr::Sleep { duration: val, .. }
        | IrInstr::ListAdd { val, .. }
        | IrInstr::ListRemove { val, .. } => val_is_temp(val, dst),
        IrInstr::AssignVar { val, .. }
        | IrInstr::FieldAssign { val, .. }
        | IrInstr::Return { val, .. } => {
            val.as_ref().is_some_and(|v| val_is_temp(v, dst))
        }
        IrInstr::If { cond, .. }
        | IrInstr::Assert { cond, .. }
        | IrInstr::Match { target: cond, .. } => val_is_temp(cond, dst),
        IrInstr::AssertEq { actual, expected, .. } => {
            val_is_temp(actual, dst) || val_is_temp(expected, dst)
        }
        IrInstr::CallTask { args, .. } => args.iter().any(|a| val_is_temp(a, dst)),
        IrInstr::Each { list, .. } => val_is_temp(list, dst),
        IrInstr::EachSlice { slice, .. } => val_is_temp(slice, dst),
        IrInstr::EachFileLine { path, .. } => val_is_temp(path, dst),
        IrInstr::EachStdinLine { .. } => false,
        IrInstr::Repeat {
            kind: IrRepeatKind::Times(c),
            ..
        } => val_is_temp(c, dst),
        IrInstr::MapSet { key, val, .. } => val_is_temp(key, dst) || val_is_temp(val, dst),
        IrInstr::MapRemove { key, .. } => val_is_temp(key, dst),
        IrInstr::MapGet {
            key, default_val, ..
        } => val_is_temp(key, dst) || default_val.as_ref().is_some_and(|d| val_is_temp(d, dst)),
        IrInstr::ListGet {
            index, default_val, ..
        } => val_is_temp(index, dst) || default_val.as_ref().is_some_and(|d| val_is_temp(d, dst)),
        IrInstr::SplitDestruct { text, sep, .. } => val_is_temp(text, dst) || val_is_temp(sep, dst),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::emit_c;
    use chant_core::compile_frontend;

    #[test]
    fn emits_branch_hints_attrs_and_pure_qualifiers() {
        let src = r#"
#[inline(always)]
task pure_len_check(s: SLICE) -> NUMBER:
    return count of [s]

#[cold]
#[inline(never)]
task cold_log(msg: TEXT):
    show [msg]

a: TEXT = "hello"
sl: SLICE = [a][0..3]
n: NUMBER = call pure_len_check([sl])
show "[n]"
do cold_log("done")
"#;
        let checked = compile_frontend(src).expect("frontend");
        let c_code = emit_c(&checked);
        assert!(c_code.contains("CHANT_LIKELY(x)"));
        assert!(c_code.contains("CHANT_UNLIKELY(x)"));
        assert!(c_code.contains("CHANT_UNLIKELY(lo > s.len)"));
        assert!(c_code.contains("CHANT_ALWAYS_INLINE"));
        assert!(c_code.contains("CHANT_COLD CHANT_NOINLINE"), "c_code:\n{c_code}");
        assert!(c_code.contains("const ChantSlice v_s"));
    }

    #[test]
    fn emits_bce_slice_loop_without_per_iter_bounds_check_and_keeps_manual_slice_bounds() {
        let src = r#"
s: TEXT = "abcd"
sl: SLICE = [s][0..3]
mut count: NUMBER = 0
each ch in [sl]:
    if [ch] != "":
        count += 1
show "[count]"
"#;
        let checked = compile_frontend(src).expect("frontend");
        let c_code = emit_c(&checked);
        assert!(c_code.contains("size_t _chant_len_"), "c_code:\n{c_code}");
        assert!(c_code.contains(".len;"));
        assert!(c_code.contains(".ptr + _chant_i_"));
        assert!(c_code.contains("CHANT_UNLIKELY(lo > s.len)"));
    }

    #[test]
    fn interns_duplicate_strings_and_emits_folded_pure_call() {
        let src = r#"
task pure_mul(a: NUMBER, b: NUMBER) -> NUMBER:
    return [a] * [b]

mut s1: TEXT = "shared-rodata-literal"
mut s2: TEXT = "shared-rodata-literal"
res: NUMBER = call pure_mul(6, 7)
show [s1]
show [s2]
show "[res]"
"#;
        let checked = compile_frontend(src).expect("frontend");
        let c_code = emit_c(&checked);
        assert!(
            c_code.contains("__chant_str_0"),
            "expected interned __chant_str_0 in C output:\n{c_code}"
        );
        assert!(
            c_code.contains("42"),
            "expected folded pure_mul(6, 7) == 42 in C output:\n{c_code}"
        );
    }

    #[test]
    fn emits_zst_elimination_uint8_enum_switch_and_tail_call_goto() {
        let src = r#"
enum Color:
    Red
    Green
    Blue

task sum_tail(n: NUMBER, acc: NUMBER, u: ()) -> NUMBER:
    if [n] <= 0:
        return [acc]
    return call sum_tail([n] - 1, [acc] + [n], [u])

c: Color = Color.Green
match [c]:
    Color.Red -> show "r"
    Color.Green -> show "g"
    Color.Blue -> show "b"

u: () = ()
mut n_in: NUMBER = 10
total: NUMBER = call sum_tail([n_in], 0, [u])
show "[total]"
"#;
        let checked = compile_frontend(src).expect("frontend");
        let c_code = emit_c(&checked);
        assert!(c_code.contains("typedef uint8_t chant_enum_Color;"), "c_code:\n{c_code}");
        assert!(c_code.contains("switch ("), "c_code:\n{c_code}");
        assert!(c_code.contains("__chant_tail_start:;"), "c_code:\n{c_code}");
        assert!(c_code.contains("goto __chant_tail_start;"), "c_code:\n{c_code}");
        assert!(
            c_code.contains("chant_task_sum_tail(double v_n, double v_acc)"),
            "ZST parameter `u: ()` should be eliminated from C signature:\n{c_code}"
        );
    }

    #[test]
    fn golden_snapshot_critical_c_patterns() {
        let src = r#"
enum State:
    Idle
    Busy

task div_step(n: NUMBER, d: NUMBER) -> NUMBER:
    if [n] <= 0:
        return call chant_div_wrap([n], [d])
    return call div_step([n] - 1, [d])

task chant_div_wrap(a: NUMBER, b: NUMBER) -> NUMBER:
    return [a] / [b]

mut k: NUMBER = 5
mut d: NUMBER = 2
mut st: State = State.Busy
match [st]:
    State.Idle -> show "idle"
    State.Busy -> show "busy"
res: NUMBER = call div_step([k], [d])
show "[res]"
"#;
        let checked = compile_frontend(src).expect("frontend");
        let c_code = emit_c(&checked);
        for pat in [
            "#define CHANT_UNLIKELY(x)",
            "typedef uint8_t chant_enum_State;",
            "switch ((int)",
            "__chant_tail_start:;",
            "goto __chant_tail_start;",
            "chant_div_guard(",
        ] {
            assert!(c_code.contains(pat), "missing golden C pattern `{pat}` in:\n{c_code}");
        }
    }

    #[test]
    fn emit_c_with_options_includes_line_directives_and_comments() {
        let src = r#"enum Kind:
    A
    B

task step(n: NUMBER, acc: NUMBER, _u: ()) -> NUMBER:
    if [n] <= 0:
        return [acc]
    return call step([n] - 1, [acc] + [n], ())

mut k: NUMBER = 3
r: NUMBER = call step([k], 0, ())
show "[r]"
"#;
        let checked = compile_frontend(src).expect("frontend");
        let opts = super::EmitCOptions {
            emit_line_directives: true,
            source_filename: Some("dir\\my\"file.chs".to_string()),
            readable_comments: true,
            task_lines: std::collections::HashMap::new(),
        };
        let c_code = super::emit_c_with_options(&checked, &opts);
        assert!(c_code.contains("#line 5 \"dir\\\\my\\\"file.chs\""), "{c_code}");
        assert!(c_code.contains("#line 1 \"dir\\\\my\\\"file.chs\""), "{c_code}");
        assert!(c_code.contains("/* ZST () parameters eliminated */"), "{c_code}");
        assert!(c_code.contains("/* tail-call loop */"), "{c_code}");
    }

    #[test]
    fn emits_bitwise_repeat_while_range_and_cross_type_try() {
        let src = r#"
enum E:
    FAIL
task sub() -> Result<NUMBER, E>:
    return Err(E.FAIL)
task main_t() -> Result<TEXT, E>:
    defer show "deferred"
    n: call sub()?
    return Ok("[n]")
flags: (1 | 4) & 255
sh: (1 << 3) >> 1
inv: ~[flags]
mut k: 0
repeat while [k] < 2:
    k += 1
each i in 0..3:
    show "[i]"
r: call main_t()
if [r].is_ok():
    stop "unexpected"
show "[sh] [inv]"
"#;
        let ir = chant_core::compile_frontend(src).expect("compile");
        let c = emit_c(&ir);
        assert!(c.contains("chant_shl(") && c.contains("chant_shr("));
        assert!(c.contains("& (long long)"));
        assert!(c.contains("~(long long)"));
        assert!(c.contains("deferred"));
    }

    #[test]
    fn emits_const_inlined_no_static_assert_and_lifo_errdefer() {
        let src = r#"
const C_VAL: 10 + 20
static_assert [C_VAL] == 30, "must be 30"
enum E:
    BAD
task work(fail: FLAG) -> Result<NUMBER, E>:
    defer:
        show "d1"
    errdefer:
        show "e1"
    if [fail]:
        return Err(E.BAD)
    return Ok([C_VAL])
r: call work(true)
if [r].is_ok():
    show "ok"
"#;
        let checked = chant_core::compile_frontend(src).expect("compile");
        let c = emit_c(&checked);
        assert!(!c.contains("must be 30"));
        assert!(c.contains("30"));
        assert!(c.contains("if (!(") && c.contains(".is_ok)"), "C:\n{c}");
        assert!(c.contains("e1") && c.contains("d1"));
    }

    #[test]
    fn emits_sys_cmd_fs_glob_regex_env_stdin_signal_helpers() {
        let src = r#"
r: call cmd_run(["echo", "ok"], "", 500)
p: call path_join("/tmp", "a.txt")
g: call fs_glob("/tmp/*.txt")
c: call regex_captures("v12", "v([0-9]+)")
s: call regex_replace_all("a1b2", "[0-9]", "X")
e: call env_get("PATH")
call signal_trap()
if call signal_interrupted():
    call on_signal_check()
each line in stdin:
    show "[line]"
"#;
        let checked = chant_core::compile_frontend(src).expect("compile");
        let c = emit_c(&checked);
        assert!(c.contains("chant_cmd_run("), "missing chant_cmd_run");
        assert!(c.contains("chant_path_join("), "missing chant_path_join");
        assert!(c.contains("chant_fs_glob("), "missing chant_fs_glob");
        assert!(c.contains("chant_regex_captures("), "missing chant_regex_captures");
        assert!(c.contains("chant_regex_replace_impl("), "missing chant_regex_replace_impl");
        assert!(c.contains("chant_env_get("), "missing chant_env_get");
        assert!(c.contains("chant_signal_trap()"), "missing chant_signal_trap");
        assert!(c.contains("chant_sig_interrupted"), "missing chant_sig_interrupted");
        assert!(c.contains("getline("), "missing stdin getline");
    }
}

fn temp_used_in_run_or_consumer(
    dst: u32,
    run_tail: &[IrInstr],
    consumer: Option<&IrInstr>,
) -> bool {
    run_tail
        .iter()
        .any(|ins| instr_uses_temp_immediately(ins, dst))
        || consumer.is_some_and(|ins| instr_uses_temp_immediately(ins, dst))
}

fn block_has_defer(instrs: &[IrInstr]) -> bool {
    for instr in instrs {
        match instr {
            IrInstr::Defer(_) | IrInstr::ErrDefer(_) => return true,
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                if block_has_defer(then_body) || block_has_defer(else_body) {
                    return true;
                }
            }
            IrInstr::Match { arms, .. } => {
                if arms.iter().any(|a| block_has_defer(&a.body)) {
                    return true;
                }
            }
            IrInstr::Each { body, .. }
            | IrInstr::EachMap { body, .. }
            | IrInstr::EachSlice { body, .. }
            | IrInstr::EachFileLine { body, .. }
            | IrInstr::EachStdinLine { body, .. }
            | IrInstr::Repeat { body, .. } => {
                if block_has_defer(body) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn block_has_self_tail_call(instrs: &[IrInstr], task_name: &str) -> bool {
    for (idx, instr) in instrs.iter().enumerate() {
        match instr {
            IrInstr::AssignTemp {
                dst,
                op: IrOp::Call { name, .. },
                ..
            } if name == task_name => {
                if matches!(
                    instrs.get(idx + 1),
                    Some(IrInstr::Return {
                        val: Some(IrValue::Temp(r)),
                        ..
                    }) if r == dst
                ) {
                    return true;
                }
            }
            IrInstr::If {
                then_body,
                else_body,
                ..
            } => {
                if block_has_self_tail_call(then_body, task_name)
                    || block_has_self_tail_call(else_body, task_name)
                {
                    return true;
                }
            }
            IrInstr::Match { arms, .. } => {
                if arms
                    .iter()
                    .any(|a| block_has_self_tail_call(&a.body, task_name))
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}
