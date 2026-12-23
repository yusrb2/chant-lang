pub mod ast;
pub mod checker;
pub mod diagnostics;
pub mod explain_catalog;
pub mod ir;
pub mod ir_opt;
pub mod lexer;
pub mod loader;
pub mod parser;
pub mod pkg;
pub mod span;

use crate::checker::CheckedProgram;
use crate::diagnostics::Diagnostic;
use crate::ir::IrProgram;
pub use loader::{compile_loaded, load_sources, FileDiagnostic, LoadedFile, LoadedSources};

/// Runs Stage 1 of the Chant staged lowering pipeline (`lex -> parse -> static AST analysis`):
/// type checking, purity (`[pure]`), definite assignment (`[E019]`), move semantics (`[E018]`),
/// `#[must_close]` (`[W013]`), and lints (`[W001]`–`[W014]`).
pub fn compile_frontend<'src>(source: &'src str) -> Result<CheckedProgram<'src>, Vec<Diagnostic>> {
    let tokens = lexer::tokenize(source)?;
    let program = parser::parse(&tokens)?;
    checker::check(program)
}

/// Runs Stages 2–3 of the Chant staged lowering pipeline:
/// - Stage 2 (`ir::lower_to_ir`): control-flow desugaring (`if let`, `let ... else`, UFCS) and `defer` lowering.
/// - Stage 3 (`ir_opt::optimize_ir`): constant/`[pure]` folding, CSE, DCE, and dead-task elimination.
pub fn compile_to_ir(checked: &CheckedProgram<'_>) -> IrProgram {
    let mut ir = ir::lower_to_ir(checked);
    ir_opt::optimize_ir(&mut ir);
    ir
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::{tokenize, TokenKind};
    use crate::span::Span;
    use std::mem::size_of;

    #[test]
    fn span_is_8_bytes() {
        assert_eq!(size_of::<Span>(), 8);
    }

    #[test]
    fn zero_copy_lexing_and_accurate_spans() {
        let src = "user: \"Budi\"\nmut count: 42\n";
        let tokens = tokenize(src).expect("should lex cleanly");

        let base = src.as_ptr() as usize;
        let end = base + src.len();

        let ident_tok = tokens[0];
        assert_eq!(ident_tok.kind, TokenKind::Ident("user"));
        assert_eq!(ident_tok.span, Span::new(1, 1, 5));
        if let TokenKind::Ident(s) = ident_tok.kind {
            let ptr = s.as_ptr() as usize;
            assert!(ptr >= base && ptr < end, "token slice must borrow source");
        }

        let str_tok = tokens[2];
        assert_eq!(str_tok.kind, TokenKind::Str("Budi"));
        assert_eq!(str_tok.span, Span::new(1, 7, 13));
        if let TokenKind::Str(s) = str_tok.kind {
            let ptr = s.as_ptr() as usize;
            assert!(ptr >= base && ptr < end, "string slice must borrow source");
        }

        let num_tok = tokens
            .iter()
            .find(|t| matches!(t.kind, TokenKind::Number(_)))
            .expect("number token");
        assert_eq!(num_tok.kind, TokenKind::Number("42"));
        assert_eq!(num_tok.span, Span::new(2, 12, 14));
    }

    #[test]
    fn rejects_strict_type_lock_violations() {
        let src = "name: \"Budi\"\nage: 10\ncalc [name] + [age] -> [bad]\n";
        let errs = compile_frontend(src).expect_err("TEXT + NUMBER must fail");
        assert!(errs.iter().any(|d| d.code == "E001"));

        let reassign_src = "mut n: 5\nn = \"five\"\n";
        let errs2 = compile_frontend(reassign_src).expect_err("type change on mut must fail");
        assert!(errs2.iter().any(|d| d.code == "E001"));
    }

    #[test]
    fn rejects_immutability_violations() {
        let inc_src = "counter: 0\ncounter++\n";
        let errs = compile_frontend(inc_src).expect_err("++ on immutable var must fail");
        assert!(errs.iter().any(|d| d.code == "E002"));

        let add_assign_src = "counter: 0\ncounter += 2\n";
        let errs2 = compile_frontend(add_assign_src).expect_err("+= on immutable var must fail");
        assert!(errs2.iter().any(|d| d.code == "E002"));

        let set_src = "counter: 0\ncounter = 3\n";
        let errs3 = compile_frontend(set_src).expect_err("= on immutable var must fail");
        assert!(errs3.iter().any(|d| d.code == "E002"));
    }

    #[test]
    fn enforces_boolean_condition_mandatory_guard_depth_and_injection_shield() {
        // Non-boolean condition
        let bad_if = "n: 5\nif [n]:\n    show \"hi\"\n";
        assert!(compile_frontend(bad_if)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E003"));

        // Missing or guard
        let no_guard = "ask \"Name:\" -> [u]\n";
        assert!(compile_frontend(no_guard)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E004"));

        // Depth == 3 allowed
        let depth_3 = "\
ok: true
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            show \"ok\"
";
        assert!(compile_frontend(depth_3).is_ok());

        // Depth == 4 rejected
        let depth_4 = "\
ok: true
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            if [ok] is true:
                show \"too deep\"
";
        assert!(compile_frontend(depth_4)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E005"));

        // Command injection shield
        let taint = "\
ask \"Cmd:\" -> [user_cmd] or stop \"Required\"
run \"echo [user_cmd]\" or stop \"Failed\"
";
        assert!(compile_frontend(taint)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));
    }

    #[test]
    fn checks_examples_hello_chs_end_to_end() {
        let src = include_str!("../../../examples/hello.chs");
        let checked = compile_frontend(src).expect("examples/hello.chs must pass check");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "app" && s.ty == ast::Type::Text));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "tax" && s.ty == ast::Type::Number));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "active" && s.ty == ast::Type::Flag));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "tags" && s.ty == ast::Type::List(Some(ast::ElemType::Text))));
    }

    #[test]
    fn enforces_list_type_lock_and_immutability() {
        // Locking an empty mutable list on first `add`, then rejecting mismatched `add`.
        let mismatch = "\
mut nums: []
add 10 to [nums]
add \"oops\" to [nums]
";
        assert!(compile_frontend(mismatch)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // Immutable list cannot be mutated with `add` or `remove`.
        let immut_add = "\
items: [\"a\", \"b\"]
add \"c\" to [items]
";
        assert!(compile_frontend(immut_add)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E002"));

        let immut_rem = "\
items: [\"a\", \"b\"]
remove \"a\" from [items]
";
        assert!(compile_frontend(immut_rem)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E002"));
    }

    #[test]
    fn enforces_each_depth_limit_and_loop_control_scope() {
        // Depth 4 with `each` triggers E005.
        let deep = "\
ok: true
items: [\"a\"]
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            each x in [items]:
                show [x]
";
        assert!(compile_frontend(deep)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E005"));

        // Bare `stop` and `skip` outside an `each` loop trigger E009.
        assert!(compile_frontend("stop\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E009"));
        assert!(compile_frontend("skip\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E009"));

        // Loop item is immutable by default inside `each`.
        let mut_item = "\
items: [1, 2]
each n in [items]:
    n++
";
        assert!(compile_frontend(mut_item)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E002"));
    }

    #[test]
    fn propagates_taint_through_list_and_each_into_run() {
        let src = "\
mut cmds: [\"whoami\"]
ask \"Extra cmd:\" -> [user_cmd] or stop \"Required\"
add [user_cmd] to [cmds]
each c in [cmds]:
    run \"echo [c]\" or stop \"Failed\"
";
        assert!(compile_frontend(src)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));
    }

    #[test]
    fn checks_examples_list_ops_chs_end_to_end() {
        let src = include_str!("../../../examples/list_ops.chs");
        let checked = compile_frontend(src).expect("examples/list_ops.chs must pass check");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "tasks" && s.ty == ast::Type::List(Some(ast::ElemType::Text))));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "scores" && s.ty == ast::Type::List(Some(ast::ElemType::Number))));
    }

    #[test]
    fn enforces_file_io_and_capture_guards_and_types() {
        // Missing `or` guards must trigger E004
        for bad in [
            "read text from \"/tmp/a.txt\" into [s]\n",
            "read lines from \"/tmp/a.txt\" into [xs]\n",
            "write \"hi\" to \"/tmp/a.txt\"\n",
            "append \"hi\" to \"/tmp/a.txt\"\n",
            "capture text from \"uname\" into [s]\n",
            "capture lines from \"uname\" into [xs]\n",
        ] {
            assert!(
                compile_frontend(bad)
                    .unwrap_err()
                    .iter()
                    .any(|d| d.code == "E004"),
                "expected E004 for: {bad}"
            );
        }

        // Type mismatch on write content / read path
        let bad_type = "n: 42\nwrite [n] to \"/tmp/a.txt\" or stop \"fail\"\n";
        assert!(compile_frontend(bad_type)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // Overwriting immutable target fails with E002
        let immut = "out: \"init\"\nread text from \"/tmp/a.txt\" into [out] or stop \"fail\"\n";
        assert!(compile_frontend(immut)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E002"));

        // Empty mutable list locks to LIST<TEXT> on read lines
        let lock_empty = "\
mut lines_buf: []
read lines from \"/tmp/a.txt\" into [lines_buf] or stop \"fail\"
add \"extra\" to [lines_buf]
";
        let checked = compile_frontend(lock_empty).expect("mut [] should lock to LIST<TEXT>");
        assert!(checked.symbols.iter().any(|s| {
            s.name == "lines_buf" && s.ty == ast::Type::List(Some(ast::ElemType::Text))
        }));
    }

    #[test]
    fn propagates_taint_from_read_and_capture_into_run_and_capture() {
        let read_to_run = "\
read text from \"/tmp/a.txt\" into [data] or stop \"fail\"
run \"echo [data]\" or stop \"fail\"
";
        assert!(compile_frontend(read_to_run)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        let read_lines_to_capture = "\
read lines from \"/tmp/a.txt\" into [rows] or stop \"fail\"
each row in [rows]:
    capture text from \"echo [row]\" into [out] or stop \"fail\"
";
        assert!(compile_frontend(read_lines_to_capture)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        let capture_to_run = "\
capture text from \"uname\" into [os] or stop \"fail\"
run \"echo [os]\" or stop \"fail\"
";
        assert!(compile_frontend(capture_to_run)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));
    }

    #[test]
    fn checks_examples_file_and_capture_chs_end_to_end() {
        let src = include_str!("../../../examples/file_and_capture.chs");
        let checked =
            compile_frontend(src).expect("examples/file_and_capture.chs must pass check");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "raw_body" && s.ty == ast::Type::Text && s.tainted));
        assert!(checked.symbols.iter().any(|s| {
            s.name == "lines" && s.ty == ast::Type::List(Some(ast::ElemType::Text)) && s.tainted
        }));
        assert!(checked.symbols.iter().any(|s| {
            s.name == "captured" && s.ty == ast::Type::List(Some(ast::ElemType::Text)) && s.tainted
        }));
    }

    #[test]
    fn enforces_cli_args_text_predicates_and_tasks() {
        // `arg` without `or` guard triggers E004
        assert!(compile_frontend("arg 1 into [x]\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E004"));

        // Non-number index in `arg` triggers E001
        assert!(compile_frontend("arg \"one\" into [x] or stop \"bad\"\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // Tainted `arg` / `args` into `run` or `capture` triggers E006
        let tainted_arg = "\
arg 1 into [file] or stop \"Missing\"
run \"cat [file]\" or stop \"Failed\"
";
        assert!(compile_frontend(tainted_arg)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        let tainted_args = "\
each a in args:
    capture text from \"echo [a]\" into [out] or stop \"Failed\"
";
        assert!(compile_frontend(tainted_args)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        // Text predicates & trim reject NUMBER operands with E001
        assert!(compile_frontend("n: 5\nif [n] contains \"5\":\n    show \"x\"\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));
        assert!(compile_frontend("n: 5\nx: trim [n]\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // Undefined `do` target triggers E007
        assert!(compile_frontend("do missing_task\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E007"));

        // `task` resets depth inside extracted block (allowed) and works before/after `do`
        let task_ok = "\
ok: true
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            do helper
task helper:
    inner_ok: true
    if [inner_ok] is true:
        if [inner_ok] is true:
            show \"extracted cleanly\"
";
        assert!(compile_frontend(task_ok).is_ok());
    }

    #[test]
    fn checks_examples_log_filter_chs_end_to_end() {
        let src = include_str!("../../../examples/log_filter.chs");
        let checked = compile_frontend(src).expect("examples/log_filter.chs must pass check");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "log_path" && s.ty == ast::Type::Text && s.tainted));
        assert!(checked.symbols.iter().any(|s| {
            s.name == "matches" && s.ty == ast::Type::List(Some(ast::ElemType::Text)) && s.tainted
        }));
    }

    #[test]
    fn enforces_run_exec_env_and_exists_rules() {
        // `run exec` explicitly permits tainted inputs (`ask`, `arg`, `env`)
        let safe_exec = "\
arg 1 into [file] or stop \"Missing\"
env \"CHANT_MODE\" into [mode] or skip
if [file] exists:
    run exec [\"echo\", [file], [mode]] or stop \"Exec failed\"
if [file] does not exist:
    show \"Missing path\"
";
        assert!(compile_frontend(safe_exec).is_ok());

        // `env` output is tainted for shell `run`
        let env_taint = "\
env \"USER_CMD\" into [cmd] or stop \"Unset\"
run \"echo [cmd]\" or stop \"Failed\"
";
        assert!(compile_frontend(env_taint)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        // Missing `or` guards on `run exec` and `env` trigger E004
        assert!(compile_frontend("run exec [\"true\"]\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E004"));
        assert!(compile_frontend("env \"HOME\" into [h]\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E004"));

        // `run exec` rejects empty list & non-TEXT list; `exists` rejects NUMBER
        assert!(compile_frontend("run exec [] or stop \"fail\"\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));
        assert!(compile_frontend("run exec [1, 2] or stop \"fail\"\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));
        assert!(compile_frontend("n: 10\nif [n] exists:\n    show \"x\"\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));
    }

    #[test]
    fn checks_examples_safe_exec_chs_end_to_end() {
        let src = include_str!("../../../examples/safe_exec.chs");
        let checked = compile_frontend(src).expect("examples/safe_exec.chs must pass check");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "actor" && s.ty == ast::Type::Text && s.tainted));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "target" && s.ty == ast::Type::Text && s.tainted));
    }

    #[test]
    fn lowers_checked_ast_to_typed_ir() {
        let src = "\
calc 2 + 3 * 4 -> [total]
show \"Total: [total]\"
";
        let checked = compile_frontend(src).expect("should compile");
        let ir = ir::lower_to_ir(&checked);
        let text = ir::format_ir(&ir, true);
        assert!(text.contains("# Chant IR (raw, unoptimized)"));
        assert!(text.contains("let total: NUMBER"));
        assert!(text.contains("show [TEXT]"));
    }

    #[test]
    fn ir_constant_folding_and_identities() {
        let src = "\
calc 2 + 3 * 4 -> [res]
show [res]
mut x: 5
x += 1
calc [x] + 0 -> [add_zero]
calc [x] * 1 -> [mul_one]
calc [x] * 0 -> [mul_zero]
show \"[add_zero] [mul_one] [mul_zero]\"
div_zero: 10
calc [div_zero] / 0 -> [runtime_div]
show [runtime_div]
";
        let checked = compile_frontend(src).expect("should compile");
        let ir = compile_to_ir(&checked);
        assert!(ir.folded_constants >= 5);

        let dumped = ir::format_ir(&ir, false);
        assert!(dumped.contains("show [NUMBER] 14"), "expected folded 14 in:\n{dumped}");
        // Constant 0 from `x * 0` folds directly into the interpolated string.
        assert!(dumped.contains("\" 0\""), "expected folded zero in interp:\n{dumped}");
        // Division by zero must remain a runtime Binary Div.
        assert!(dumped.contains("10 / 0"), "div by zero must not fold:\n{dumped}");
    }

    #[test]
    fn ir_constant_propagation_strings_and_branch_dce() {
        let src = "\
a: \"hello\"
b: \"world\"
unused_dead: 999
greeting: \"  [a] [b]  \"
clean: trim [greeting]
has_world: [clean] contains \"world\"
debug: false
if [debug] is true:
    show \"DEAD BRANCH SHOULD VANISH\"
else:
    show \"[clean] -> [has_world]\"
";
        let checked = compile_frontend(src).expect("should compile");
        let ir = compile_to_ir(&checked);
        assert!(ir.folded_constants >= 4);
        assert!(ir.eliminated_instrs >= 4);

        let dumped = ir::format_ir(&ir, false);
        assert!(!dumped.contains("unused_dead"), "DCE must strip unused immutable var:\n{dumped}");
        assert!(!dumped.contains("DEAD BRANCH"), "DCE must prune dead if branch:\n{dumped}");
        assert!(
            dumped.contains("show [TEXT] \"hello world -> true\""),
            "expected full string/flag constant propagation in:\n{dumped}"
        );
    }

    #[test]
    fn ir_preserves_mutable_state_and_side_effects() {
        let src = "\
items: [\"a\", \"b\", \"c\"]
n: count of [items]
show [n]
mut counter: 0
each item in [items]:
    counter += 1
    show \"[counter]: [item]\"
";
        let checked = compile_frontend(src).expect("should compile");
        let ir = compile_to_ir(&checked);
        let dumped = ir::format_ir(&ir, false);
        assert!(dumped.contains("show [NUMBER] 3"), "count_of const list should fold:\n{dumped}");
        assert!(dumped.contains("counter: NUMBER += 1"), "mut increment must stay:\n{dumped}");
        assert!(dumped.contains("each item: TEXT in items:"), "each loop must stay:\n{dumped}");
    }

    #[test]
    fn enforces_typed_map_rules_and_taint_propagation() {
        // Valid MAP<TEXT, NUMBER> and MAP<TEXT, TEXT> with default, guard, has, each, count of
        let ok = "\
mut counts = map of NUMBER
set counts[\"ERROR\"] = 2
get counts[\"ERROR\"] or 0 into [errs]
if [counts] has \"ERROR\":
    each k in [counts]:
        show \"[k]=[errs]\"
";
        let checked = compile_frontend(ok).expect("valid map ops should pass");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "counts" && s.ty == ast::Type::MapNumber));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "errs" && s.ty == ast::Type::Number));

        // E001: type mismatch inserting TEXT into MAP<TEXT, NUMBER>
        let bad_val = "mut counts: map of NUMBER\nset counts[\"k\"] = \"oops\"\n";
        assert!(compile_frontend(bad_val)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // E001: wrong fallback type in get ... or
        let bad_def = "mut counts: map of NUMBER\nget counts[\"k\"] or \"zero\" into [v]\n";
        assert!(compile_frontend(bad_def)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // E002: set on immutable map rejected
        let immut = "cfg: map of TEXT\nset cfg[\"a\"] = \"b\"\n";
        assert!(compile_frontend(immut)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E002"));

        // E004: get without default or guard rejected
        let no_guard = "cfg: map of TEXT\nget cfg[\"a\"] into [v]\n";
        assert!(compile_frontend(no_guard)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E004"));

        // E006: taint propagation through map set -> map get -> shell run
        let taint = "\
ask \"Val:\" -> [u] or stop \"req\"
mut m: map of TEXT
set m[\"key\"] = [u]
get m[\"key\"] or \"fallback\" into [extracted]
run \"echo [extracted]\" or stop \"fail\"
";
        assert!(compile_frontend(taint)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));
    }

    #[test]
    fn enforces_extract_template_guards_and_taint() {
        let valid = "\
line: \"INFO IP=10.0.0.1 status=200\"
extract \"IP={ip} status={code}\" from [line] into [fields] or skip
get fields[\"ip\"] or \"0.0.0.0\" into [ip]
show \"[ip]\"
";
        let checked = compile_frontend(valid).expect("valid extract should pass");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "fields" && s.ty == ast::Type::MapText));

        // Malformed template cases -> P041
        assert!(compile_frontend("l: \"abc\"\nextract \"no_fields\" from [l] into [m] or skip\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "P041"));
        assert!(compile_frontend("l: \"abc\"\nextract \"{a}{b}\" from [l] into [m] or skip\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "P041"));
        assert!(compile_frontend("l: \"abc\"\nextract \"{a}\" from [l] into [m]\n")
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E004"));

        // Taint from read lines -> extract -> get -> shell run blocked (E006), run exec allowed
        let taint_shell = "\
read text from \"/tmp/log.txt\" into [raw] or stop \"err\"
extract \"user={u}\" from [raw] into [fields] or skip
get fields[\"u\"] or \"anon\" into [u]
run \"id [u]\" or stop \"fail\"
";
        assert!(compile_frontend(taint_shell)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        let safe_exec = "\
read text from \"/tmp/log.txt\" into [raw] or stop \"err\"
extract \"user={u}\" from [raw] into [fields] or skip
get fields[\"u\"] or \"anon\" into [u]
run exec [\"echo\", [u]] or stop \"fail\"
";
        assert!(compile_frontend(safe_exec).is_ok());
    }

    #[test]
    fn enforces_parameterized_tasks_return_types_and_taint() {
        let valid = r#"
task add(a is NUMBER, b is NUMBER) -> NUMBER:
    return a + b

task log_msg(level is TEXT, msg is TEXT):
    show "[level]: [msg]"

task ping:
    show "pong"

calc sum = add(10, 20)
call log_msg("INFO", "Ready")
ping
"#;
        let checked = compile_frontend(valid).expect("valid parameterized tasks must pass");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "sum" && s.ty == ast::Type::Number));

        // Argument type mismatch -> E001
        let bad_arg_ty = r#"
task add(a is NUMBER, b is NUMBER) -> NUMBER:
    return a + b
calc x = add("ten", 20)
"#;
        assert!(compile_frontend(bad_arg_ty)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // Missing return on branch -> E001
        let missing_ret = r#"
task classify(n is NUMBER) -> TEXT:
    if n > 0:
        return "pos"
calc c = classify(5)
"#;
        assert!(compile_frontend(missing_ret)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));

        // Taint propagates through task return into shell sink -> E006
        let taint_ret = r#"
task wrap(s is TEXT) -> TEXT:
    return "cmd-" + s
arg 1 into u or stop "missing"
calc wrapped = wrap(u)
run "echo [wrapped]" or stop "fail"
"#;
        assert!(compile_frontend(taint_ret)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        // Taint passed into task parameter that reaches shell sink -> E006
        let taint_sink_param = r#"
task dangerous(x is TEXT):
    run "echo [x]" or stop "fail"
arg 1 into u or stop "missing"
call dangerous(u)
"#;
        assert!(compile_frontend(taint_sink_param)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));

        // Safe untainted call to same task or tainted call to run exec task -> OK
        let safe_sink_param = r#"
task dangerous(x is TEXT):
    run "echo [x]" or stop "fail"
task safe_proc(x is TEXT):
    run exec ["echo", x] or stop "fail"
arg 1 into u or stop "missing"
call dangerous("constant")
call safe_proc(u)
"#;
        assert!(compile_frontend(safe_sink_param).is_ok());
    }

    #[test]
    fn resolves_imports_deduplicates_diamonds_and_detects_cycles() {
        let dir = std::env::temp_dir().join(format!("chant_import_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        let base_p = dir.join("base.chs");
        let mid_p = dir.join("mid.chs");
        let main_p = dir.join("main.chs");

        std::fs::write(
            &base_p,
            "calc BASE_OFFSET = 100\ntask with_offset(n is NUMBER) -> NUMBER:\n    return n + BASE_OFFSET\n",
        )
        .unwrap();
        std::fs::write(
            &mid_p,
            "import \"base.chs\"\ntask double_offset(n is NUMBER) -> NUMBER:\n    return with_offset(n) * 2\n",
        )
        .unwrap();
        let main_src = "import \"base.chs\"\nimport \"mid.chs\"\ncalc ans = double_offset(5)\nshow \"[ans]\"\n".to_string();
        std::fs::write(&main_p, &main_src).unwrap();

        let loaded = load_sources(main_src, Some(&main_p)).expect("diamond import should load");
        assert_eq!(loaded.files.len(), 3, "base.chs must be deduplicated");
        let checked = compile_loaded(&loaded).expect("merged program should type-check");
        let ir = compile_to_ir(&checked);
        assert!(
            format!("{:?}", ir.main).contains("210"),
            "pure diamond call double_offset(5) should fold to 210 in IR: {:?}",
            ir.main
        );

        // Circular import A -> B -> A -> E011
        let cyc_a = dir.join("cyc_a.chs");
        let cyc_b = dir.join("cyc_b.chs");
        std::fs::write(&cyc_a, "import \"cyc_b.chs\"\n").unwrap();
        std::fs::write(&cyc_b, "import \"cyc_a.chs\"\n").unwrap();
        let cyc_err = load_sources("import \"cyc_b.chs\"\n".to_string(), Some(&cyc_a))
            .expect_err("circular import must fail");
        assert!(cyc_err.iter().any(|fd| fd.diag.code == "E011"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn enforces_map_remove_and_count_of_rules() {
        let valid = r#"
mut counts = map of NUMBER
set counts["ERROR"] = 2
set counts["WARN"] = 1
remove counts["ERROR"]
calc total_keys = count of counts
show "[total_keys]"
"#;
        let checked = compile_frontend(valid).expect("valid map remove and count of must pass");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "total_keys" && s.ty == ast::Type::Number));

        // Removing from immutable map -> E002
        let immut_rem = "counts: map of NUMBER\nremove counts[\"ERROR\"]\n";
        assert!(compile_frontend(immut_rem)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E002"));

        // Non-TEXT key in remove -> E001
        let bad_key = "mut counts = map of NUMBER\nremove counts[123]\n";
        assert!(compile_frontend(bad_key)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E001"));
    }

    #[test]
    fn rejects_non_exhaustive_enum_match_and_accepts_exhaustive_or_wildcard() {
        let non_exhaustive = r#"
enum Status:
    IDLE
    RUNNING
    DONE

task label(s: Status) -> TEXT:
    match [s]:
        Status.IDLE -> return "idle"
        Status.RUNNING -> return "running"
"#;
        let errs = compile_frontend(non_exhaustive).expect_err("missing DONE must fail E013");
        assert!(
            errs.iter()
                .any(|d| d.code == "E013" && d.reason.contains("Status.DONE")),
            "expected E013 naming Status.DONE, got: {:?}",
            errs
        );

        let exhaustive = r#"
enum Status:
    IDLE
    RUNNING
    DONE

task label(s: Status) -> TEXT:
    match [s]:
        Status.IDLE -> return "idle"
        Status.RUNNING -> return "running"
        Status.DONE -> return "done"
"#;
        assert!(compile_frontend(exhaustive).is_ok());

        let with_wildcard = r#"
enum Status:
    IDLE
    RUNNING
    DONE

task label(s: Status) -> TEXT:
    match [s]:
        Status.IDLE -> return "idle"
        _ -> return "other"
"#;
        assert!(compile_frontend(with_wildcard).is_ok());
    }

    #[test]
    fn pure_aware_dce_drops_unused_pure_call_and_keeps_effect_call() {
        let src = r#"
task pure_double(x: NUMBER) -> NUMBER:
    return [x] * 2

task effect_log(x: NUMBER) -> NUMBER:
    show "side=[x]"
    return [x] + 1

unused_pure: call pure_double(5)
unused_effect: call effect_log(7)
show "done"
"#;
        let checked = compile_frontend(src).expect("frontend check");
        let ir = compile_to_ir(&checked);
        assert!(
            !ir.tasks.iter().any(|t| t.name == "pure_double"),
            "unused pure task should be eliminated by pure-aware DCE + reachability"
        );
        assert!(
            ir.tasks.iter().any(|t| t.name == "effect_log"),
            "unused effectful task must be preserved"
        );
    }

    #[test]
    fn ufcs_desugars_method_call_and_chaining_and_rejects_bad_receiver() {
        let src = r#"
task add_one(x: NUMBER) -> NUMBER:
    return [x] + 1

task add_n(x: NUMBER, n: NUMBER) -> NUMBER:
    return [x] + [n]

res: 10.add_one().add_n(5)
show "[res]"
"#;
        let checked = compile_frontend(src).expect("UFCS chaining must typecheck");
        let ir = compile_to_ir(&checked);
        assert!(
            format!("{:?}", ir.main).contains("16"),
            "pure UFCS chain 10.add_one().add_n(5) should fold to 16 in IR: {:?}",
            ir.main
        );

        // Receiver type mismatch -> E001
        let bad_recv = r#"
task add_one(x: NUMBER) -> NUMBER:
    return [x] + 1

bad: "hello".add_one()
"#;
        let errs = compile_frontend(bad_recv).expect_err("wrong receiver type must fail");
        assert!(errs.iter().any(|d| d.code == "E001"));

        // Unknown method -> E007
        let missing = "x: 10\ny: x.no_such_method()\n";
        let errs2 = compile_frontend(missing).expect_err("missing method must fail");
        assert!(errs2.iter().any(|d| d.code == "E007"));
    }

    #[test]
    fn warns_w006_on_returning_local_dangling_slice() {
        let bad = r#"
task make_dangling(s: TEXT) -> SLICE:
    local_buf: TEXT = "prefix:[s]"
    return [local_buf]
"#;
        let checked = compile_frontend(bad).expect("W006 is a warning in non-strict mode");
        assert!(
            checked.warnings.iter().any(|w| w.code == "W006"),
            "expected W006 dangling slice warning, got: {:?}",
            checked.warnings
        );

        let safe = r#"
task pass_through(s: SLICE) -> SLICE:
    return [s]
"#;
        let checked_safe = compile_frontend(safe).expect("parameter slice return must pass");
        assert!(
            !checked_safe.warnings.iter().any(|w| w.code == "W006"),
            "unexpected W006 on parameter slice: {:?}",
            checked_safe.warnings
        );
    }

    #[test]
    fn pure_cse_reuses_identical_pure_call_in_block() {
        let src = r#"
task sq(x: NUMBER) -> NUMBER:
    return [x] * [x]

a: call sq(6)
b: call sq(6)
show "[a] [b]"
"#;
        let checked = compile_frontend(src).expect("frontend check");
        let ir = compile_to_ir(&checked);
        assert!(
            ir.folded_constants >= 1,
            "expected CSE to fold duplicate pure call, got folded={}",
            ir.folded_constants
        );
    }

    #[test]
    fn slice_range_syntax_checks_types_and_w006() {
        let valid = r#"
s: TEXT = "abcdef"
a: SLICE = [s][1..4]
b: SLICE = [s][2..]
c: SLICE = [s][..3]
d: SLICE = [s][..]
show "[a] [b] [c] [d]"
"#;
        let checked = compile_frontend(valid).expect("valid slice ranges must pass");
        let _ = compile_to_ir(&checked);

        let bad_bound = r#"
s: TEXT = "abc"
x: SLICE = [s]["0"..2]
"#;
        let errs = compile_frontend(bad_bound).unwrap_err();
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        let dangling = r#"
task make_slice() -> SLICE:
    local: TEXT = "hello"
    return [local][0..2]
"#;
        let checked_dangling = compile_frontend(dangling).expect("frontend passes with W006");
        assert!(
            checked_dangling.warnings.iter().any(|w| w.code == "W006"),
            "expected W006 on local slice range, got: {:?}",
            checked_dangling.warnings
        );
    }

    #[test]
    fn labeled_loops_validate_enclosing_labels() {
        let valid = r#"
nums: LIST<NUMBER> = [1, 2, 3]
outer: each x in [nums]:
    inner: repeat 3 times:
        break outer if [x] == 2
        skip inner
"#;
        let checked = compile_frontend(valid).expect("valid labeled loops must pass");
        let _ = compile_to_ir(&checked);

        let unknown = r#"
nums: LIST<NUMBER> = [1, 2]
outer: each x in [nums]:
    break missing_lbl
"#;
        let errs = compile_frontend(unknown).unwrap_err();
        assert!(errs.iter().any(|d| d.code == "E009"), "got: {errs:?}");
    }

    #[test]
    fn defer_lowers_cleanly() {
        let valid = r#"
task work(flag: FLAG) -> NUMBER:
    defer show "first"
    defer:
        show "second"
    if [flag]:
        return 1
    return 0

r: NUMBER = call work(true)
show "[r]"
"#;
        let checked = compile_frontend(valid).expect("defer must pass");
        let _ = compile_to_ir(&checked);
    }

    #[test]
    fn if_let_and_let_else_validate_patterns_and_diverging_else() {
        let valid = r#"
enum Status:
    Ok
    Err

task handle(st: Status) -> NUMBER:
    if let Status.Ok = [st]:
        show "ok"
    else:
        show "not ok"
    let Status.Ok = [st] else:
        return -1
    return 0
"#;
        let checked = compile_frontend(valid).expect("if let and let else must pass");
        let _ = compile_to_ir(&checked);

        let non_div = r#"
enum Status:
    Ok
    Err

task bad(st: Status) -> NUMBER:
    let Status.Ok = [st] else:
        show "falls through"
    return 0
"#;
        let errs = compile_frontend(non_div).unwrap_err();
        assert!(errs.iter().any(|d| d.code == "E015"), "got: {errs:?}");
    }

    #[test]
    fn fstring_supports_exprs_escapes_and_rejects_bad_types() {
        let valid = r#"
x: NUMBER = 4
msg: TEXT = f"val={{[x]}} next={[x] + 1}"
show [msg]
"#;
        let checked = compile_frontend(valid).expect("f-string must pass");
        let _ = compile_to_ir(&checked);

        let bad_brace = "s: TEXT = f\"oops }\"\n";
        let errs = compile_frontend(bad_brace).unwrap_err();
        assert!(errs.iter().any(|d| d.code == "L007"), "got: {errs:?}");

        let bad_ty = "xs: LIST<NUMBER> = [1, 2]\ns: TEXT = f\"{[xs]}\"\n";
        let errs_ty = compile_frontend(bad_ty).unwrap_err();
        assert!(errs_ty.iter().any(|d| d.code == "E001"), "got: {errs_ty:?}");
    }

    #[test]
    fn const_requires_pure_tasks_and_constant_values() {
        let valid = r#"
task dbl(n: NUMBER) -> NUMBER:
    return [n] * 2

const BASE: NUMBER = 5
const TWICE: NUMBER = call dbl([BASE]) + 1
show "[TWICE]"
"#;
        let checked = compile_frontend(valid).expect("pure const must pass");
        let _ = compile_to_ir(&checked);

        let impure = r#"
task noisy(n: NUMBER) -> NUMBER:
    show "[n]"
    return [n]

const BAD: NUMBER = call noisy(3)
"#;
        let errs = compile_frontend(impure).unwrap_err();
        assert!(errs.iter().any(|d| d.code == "E016"), "got: {errs:?}");
    }

    #[test]
    fn embed_asset_rejects_missing_traversal_and_invalid_utf8() {
        let tmp_dir =
            std::env::temp_dir().join(format!("chant_embed_unit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(tmp_dir.join("sub")).expect("create tmp dir");
        std::fs::write(tmp_dir.join("sub/hello.txt"), "hello-embed").expect("write asset");
        std::fs::write(tmp_dir.join("sub/raw.bin"), &[0xff, 0xfe, 0x00]).expect("write bin");
        let entry = tmp_dir.join("main.chs");
        let check_src = |src: &str| -> Result<(), Vec<String>> {
            let loaded = crate::loader::load_sources(src.to_string(), Some(&entry))
                .expect("load_sources");
            crate::loader::compile_loaded(&loaded)
                .map(|_| ())
                .map_err(|errs| errs.into_iter().map(|d| d.diag.code.to_string()).collect())
        };

        let ok_res = check_src(
            r#"s: SLICE = @embed_str("sub/hello.txt")
b: SLICE = @embed_bytes("sub/raw.bin")
show "[s] [b]"
"#,
        );
        assert!(ok_res.is_ok(), "valid embed failed: {:?}", ok_res.err());

        let missing_res = check_src("s: SLICE = @embed_str(\"sub/nope.txt\")\n").unwrap_err();
        assert!(missing_res.iter().any(|c| c == "E017"), "got: {missing_res:?}");

        let trav_res = check_src("s: SLICE = @embed_str(\"../outside.txt\")\n").unwrap_err();
        assert!(trav_res.iter().any(|c| c == "E017"), "got: {trav_res:?}");

        let utf8_res = check_src("s: SLICE = @embed_str(\"sub/raw.bin\")\n").unwrap_err();
        assert!(utf8_res.iter().any(|c| c == "E017"), "got: {utf8_res:?}");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn task_attrs_and_align_power_of_two_validation() {
        let valid = r#"
#[inline(always)]
task fast_add(a: NUMBER, b: NUMBER) -> NUMBER:
    return [a] + [b]

#[cold]
#[inline(never)]
task slow_err(msg: TEXT):
    show [msg]

x: NUMBER = call fast_add(2, 3)
show "[x]"
do slow_err("warn")
"#;
        let checked = compile_frontend(valid).expect("attributed tasks must pass");
        let _ = compile_to_ir(&checked);

        assert_eq!(
            ast::validate_align_power_of_two(64.0, span::Span::new(1, 1, 2)).unwrap(),
            64
        );
        assert!(ast::validate_align_power_of_two(12.0, span::Span::new(1, 1, 2)).is_err());

        let bad_align = "#[align(12)]\ntask nope():\n    show \"x\"\n";
        let errs = compile_frontend(bad_align).unwrap_err();
        assert!(errs.iter().any(|d| d.code == "P059"), "got: {errs:?}");
    }

    #[test]
    fn struct_padding_analyzer_detects_wasted_bytes_and_skips_packed() {
        let fields = [
            ast::StructFieldLayout { name: "a", size: 1, align: 1 },
            ast::StructFieldLayout { name: "b", size: 8, align: 8 },
            ast::StructFieldLayout { name: "c", size: 1, align: 1 },
        ];
        let rep = ast::analyze_struct_padding(
            "Packet",
            &fields,
            ast::LayoutAttrs::default(),
            false,
            span::Span::new(1, 1, 10),
        );
        assert_eq!(rep.actual_size, 24);
        assert_eq!(rep.optimal_size, 16);
        assert_eq!(rep.wasted_padding, 8);
        assert_eq!(rep.recommended_order, vec!["b", "a", "c"]);
        let w = rep.warning.expect("expected W007 padding warning");
        assert_eq!(w.code, "W007");

        let packed = ast::analyze_struct_padding(
            "Packet",
            &fields,
            ast::LayoutAttrs { align: None, packed: true },
            false,
            span::Span::new(1, 1, 10),
        );
        assert!(packed.warning.is_none());
    }

    #[test]
    fn wrapping_and_checked_math_typecheck_and_purity() {
        let valid = r#"
a: NUMBER = call wrapping_add(10, 20)
b: NUMBER = call wrapping_sub([a], 5)
c: NUMBER = call wrapping_mul([b], 2)
d: NUMBER = call checked_add(1, 2)
show "[c] [d]"
"#;
        let checked = compile_frontend(valid).expect("math intrinsics must pass");
        let _ = compile_to_ir(&checked);

        let bad = "x: NUMBER = call wrapping_add(\"1\", 2)\n";
        let errs = compile_frontend(bad).unwrap_err();
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }

    #[test]
    fn resource_lints_w008_through_w013_and_pure_folding() {
        // W008: loop-invariant arena_create, W009: dead store, W010: dead pure call,
        // W011: unbounded self-recursion, W013: unclosed #[must_close] handle
        let src = r#"
task arena_create(sz: NUMBER) -> NUMBER:
    return [sz]

#[must_close]
task open_handle() -> NUMBER:
    return 1

task close(h: NUMBER):
    show "closed [h]"

task pure_double(x: NUMBER) -> NUMBER:
    return [x] * 2

task pure_noop(x: NUMBER):
    _y: NUMBER = [x] + 1

task bad_rec(n: NUMBER) -> NUMBER:
    r: NUMBER = call bad_rec([n] - 1)
    return [r]

mut x: NUMBER = 10
x = 20
show "[x]"

repeat 2 times:
    a: NUMBER = call arena_create(64)
    show "[a]"

call pure_noop(5)

h: NUMBER = call open_handle()
show "[h]"

folded: NUMBER = call pure_double(21)
show "[folded]"
"#;
        let checked = compile_frontend(src).expect("warnings should not fail non-strict check");
        let codes: Vec<&str> = checked.warnings.iter().map(|w| w.code).collect();
        assert!(codes.contains(&"W008"), "missing W008 in {codes:?}");
        assert!(codes.contains(&"W009"), "missing W009 in {codes:?}");
        assert!(codes.contains(&"W010"), "missing W010 in {codes:?}");
        assert!(codes.contains(&"W011"), "missing W011 in {codes:?}");
        assert!(codes.contains(&"W013"), "missing W013 in {codes:?}");

        let ir = compile_to_ir(&checked);
        assert!(
            format!("{:?}", ir.main).contains("42"),
            "pure_double(21) should fold to 42 in IR: {:?}",
            ir.main
        );

        // W012: stack frame budget guard
        assert!(checker::analyze_stack_frame_budget("small", 1024, span::Span::new(1, 1, 1)).is_none());
        let w012 = checker::analyze_stack_frame_budget("huge", 70000, span::Span::new(1, 1, 1))
            .expect("expected W012");
        assert_eq!(w012.code, "W012");

        // Closing #[must_close] handle via defer close(...) clears W013
        let clean = r#"
#[must_close]
task open_handle() -> NUMBER:
    return 1

task close(h: NUMBER):
    show "closed [h]"

task use_handle():
    h: NUMBER = call open_handle()
    defer call close([h])
    show "[h]"

do use_handle()
"#;
        let clean_checked = compile_frontend(clean).expect("clean handle usage");
        assert!(
            !clean_checked.warnings.iter().any(|w| w.code == "W013"),
            "unexpected W013: {:?}",
            clean_checked.warnings
        );
    }

    #[test]
    fn zst_move_semantics_definite_assignment_and_float_guard() {
        // 1. ZST Unit () and eliminate_zst_fields
        let zst_src = r#"
task sink(u: (), x: NUMBER) -> NUMBER:
    return [x] + 1

u: () = ()
res: NUMBER = call sink([u], 9)
show "[res]"
"#;
        let zst_checked = compile_frontend(zst_src).expect("ZST Unit should typecheck");
        let _ = compile_to_ir(&zst_checked);
        let zst_fields = [
            ast::StructFieldLayout { name: "tag", size: 0, align: 1 },
            ast::StructFieldLayout { name: "val", size: 8, align: 8 },
        ];
        assert_eq!(ast::eliminate_zst_fields(&zst_fields).len(), 1);

        // 2. Move-by-default: use-after-move -> E018; move transfer + clone passes without W013
        let uam_src = r#"
#[move_only]
task make_buf() -> NUMBER:
    return 1

a: NUMBER = call make_buf()
b: NUMBER = [a]
show "[a] [b]"
"#;
        let uam_errs = compile_frontend(uam_src).expect_err("use after move must fail");
        assert!(uam_errs.iter().any(|d| d.code == "E018"), "got: {uam_errs:?}");

        let move_ok_src = r#"
#[must_close]
task make_res() -> NUMBER:
    return 5

task close(r: NUMBER):
    show "closed [r]"

a: NUMBER = call make_res()
b: NUMBER = [a].clone()
c: NUMBER = [a]
call close([b])
call close([c])
"#;
        let move_ok = compile_frontend(move_ok_src).expect("move + clone must typecheck");
        assert!(
            !move_ok.warnings.iter().any(|w| w.code == "W013"),
            "moved handle should not trigger W013: {:?}",
            move_ok.warnings
        );

        // 3. Definite assignment: all-branch init passes, partial init -> E019, double init -> E002
        let def_ok = r#"
task pick(flag: FLAG) -> NUMBER:
    out: NUMBER
    if [flag]:
        out = 10
    else:
        out = 20
    return [out]

r: NUMBER = call pick(true)
show "[r]"
"#;
        assert!(compile_frontend(def_ok).is_ok());

        let def_bad = r#"
task pick_bad(flag: FLAG) -> NUMBER:
    out: NUMBER
    if [flag]:
        out = 10
    return [out]
"#;
        let def_errs = compile_frontend(def_bad).expect_err("partial init must fail");
        assert!(def_errs.iter().any(|d| d.code == "E019"), "got: {def_errs:?}");

        let double_init = r#"
x: NUMBER
x = 1
x = 2
show "[x]"
"#;
        let dbl_errs = compile_frontend(double_init).expect_err("second init to immutable must fail");
        assert!(dbl_errs.iter().any(|d| d.code == "E002"), "got: {dbl_errs:?}");

        // 4. Float equality guard -> W014
        let flt_src = r#"
a: NUMBER = 0.1 + 0.2
b: NUMBER = 0.3
if [a] == [b]:
    show "eq"
"#;
        let flt_checked = compile_frontend(flt_src).expect("float eq is a warning");
        assert!(
            flt_checked.warnings.iter().any(|w| w.code == "W014"),
            "expected W014 in {:?}",
            flt_checked.warnings
        );
    }

    #[test]
    fn golden_snapshot_three_part_diagnostics() {
        let uam_src = "#[move_only]\ntask mk() -> NUMBER:\n    return 1\na: NUMBER = call mk()\nb: NUMBER = [a]\nshow \"[a] [b]\"\n";
        let e018 = compile_frontend(uam_src)
            .unwrap_err()
            .into_iter()
            .find(|d| d.code == "E018")
            .expect("E018")
            .render(uam_src, "golden.chs");
        assert!(e018.contains("[E018] Line 6 | Use After Move"), "{e018}");
        assert!(e018.contains("--> golden.chs:6:6"), "{e018}");
        assert!(e018.contains("Reason: Variable `a` was already moved on line 5"), "{e018}");
        assert!(e018.contains("How to fix: Pass a borrowed view instead or call `[a].clone()`"), "{e018}");
        assert!(e018.contains("Tip: jalankan 'chant explain E018'"), "{e018}");

        let uninit_src = "x: NUMBER\nshow \"[x]\"\n";
        let e019 = compile_frontend(uninit_src)
            .unwrap_err()
            .into_iter()
            .find(|d| d.code == "E019")
            .expect("E019")
            .render(uninit_src, "golden.chs");
        assert!(e019.contains("[E019] Line 2 | Use of Uninitialized Variable"), "{e019}");
        assert!(e019.contains("--> golden.chs:2:6"), "{e019}");
        assert!(e019.contains("Reason: Variable `x` is read before being initialized."), "{e019}");
        assert!(e019.contains("How to fix: Assign a value to `x` on all paths"), "{e019}");
        assert!(e019.contains("Tip: jalankan 'chant explain E019'"), "{e019}");
    }

    #[test]
    fn scoped_allow_lints_and_fuel_limit() {
        // 1. #[allow(W001, W014)] suppresses W001 and W014 inside that task
        let ok_allow = r#"
#[allow(W001, W014)]
task noisy(unused_p: NUMBER) -> FLAG:
    a: NUMBER = 0.1 + 0.2
    b: NUMBER = 0.3
    return [a] == [b]

res: FLAG = call noisy(1)
show "[res]"
"#;
        let checked = compile_frontend(ok_allow).expect("allowed warnings should pass");
        assert!(
            !checked.warnings.iter().any(|w| w.code == "W001" || w.code == "W014"),
            "expected W001 and W014 suppressed, got: {:?}",
            checked.warnings
        );

        // 2. #[allow(all)] and #[allow(E001)] must be rejected with P060
        let bad_all = "#[allow(all)]\ntask t():\n    show \"x\"\n";
        let errs_all = compile_frontend(bad_all).expect_err("allow(all) must fail");
        assert!(errs_all.iter().any(|d| d.code == "P060"), "got: {errs_all:?}");

        let bad_err = "#[allow(E001)]\ntask t():\n    show \"x\"\n";
        let errs_e = compile_frontend(bad_err).expect_err("allow(E001) must fail");
        assert!(errs_e.iter().any(|d| d.code == "P060"), "got: {errs_e:?}");

        // 3. Fuel limit prevents hang on deep/infinite [pure] compile-time recursion
        let deep_rec = r#"
task inf_pure(n: NUMBER) -> NUMBER:
    if [n] <= 0:
        return 0
    return call inf_pure([n] - 1)

r: NUMBER = call inf_pure(500)
show "[r]"
"#;
        let checked_deep = compile_frontend(deep_rec).expect("deep pure recursion");
        let ir_deep = compile_to_ir(&checked_deep);
        assert!(
            ir_deep.tasks.iter().any(|t| t.name == "inf_pure"),
            "exceeding MAX_CONST_EVAL_DEPTH should fall back cleanly to runtime task"
        );
    }

    #[test]
    fn fuzz_lexer_and_parser_never_panic_or_hang() {
        let seeds = [
            "name: \"chant\"\nshow \"[name]\"\n",
            "enum E:\n    A\n    B\ntask f(x: NUMBER, u: ()) -> NUMBER:\n    defer show \"x\"\n    return [x]\n",
            "#[allow(W001)]\ntask g():\n    mut i: NUMBER = 0\n    repeat 3 times:\n        i += 1\n",
            "out: NUMBER\nif true:\n    out = 1\nelse:\n    out = 2\nshow \"[out]\"\n",
        ];
        let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next_u64 = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };

        let mut buf = String::new();
        for iter in 0..2000 {
            let base = seeds[iter % seeds.len()];
            buf.clear();
            buf.push_str(base);
            let bytes = unsafe { buf.as_bytes_mut() };
            if !bytes.is_empty() {
                let ops = (next_u64() % 4) + 1;
                for _ in 0..ops {
                    let idx = (next_u64() as usize) % bytes.len();
                    let ch = match next_u64() % 6 {
                        0 => b' ',
                        1 => b':',
                        2 => b'\n',
                        3 => b'"',
                        4 => b'[',
                        _ => b'!' + ((next_u64() % 90) as u8),
                    };
                    if bytes[idx].is_ascii() {
                        bytes[idx] = ch;
                    }
                }
            }
            if let Ok(toks) = lexer::tokenize(&buf) {
                let _ = parser::parse(&toks);
            }
        }
    }

    #[test]
    fn idiom_translator_catches_foreign_reflexes_cleanly() {
        for bad in [
            "x: null\n",
            "x: nil\n",
            "class Foo:\n    x: 1\n",
            "try:\n    show \"hi\"\n",
            "mut i: 5\ni--\n",
            "if 1 === 1:\n    show \"ok\"\n",
            "if 1 !== 2:\n    show \"ok\"\n",
        ] {
            let errs = compile_frontend(bad).expect_err("foreign idiom should emit P061");
            assert!(
                errs.iter().any(|d| d.code == "P061"),
                "expected P061 for `{bad}`, got: {errs:?}"
            );
        }
    }

    #[test]
    fn generics_monomorphization_and_contracts() {
        let src = r#"
contract Printable:
    fmt_val

task fmt_val(n: NUMBER) -> TEXT:
    return "[n]"

task identity<T>(x: T) -> T:
    return [x]

task render_with<T: Printable>(v: T) -> TEXT:
    return call fmt_val([v])

a: call identity(42)
b: call identity("hi")
c: call render_with([a])
show "[b] [c]"
"#;
        let checked = compile_frontend(src).expect("generic program should type-check");
        assert!(
            checked
                .mono_instantiations
                .iter()
                .any(|(n, tys)| n == "identity" && tys == &[ast::Type::Number]),
            "expected identity__NUMBER instantiation"
        );
        assert!(
            checked
                .mono_instantiations
                .iter()
                .any(|(n, tys)| n == "identity" && tys == &[ast::Type::Text]),
            "expected identity__TEXT instantiation"
        );
        let ir_prog = ir::lower_to_ir(&checked);
        assert!(ir_prog.tasks.iter().any(|t| t.name == "identity__NUMBER"));
        assert!(ir_prog.tasks.iter().any(|t| t.name == "identity__TEXT"));
        assert!(ir_prog.tasks.iter().any(|t| t.name == "render_with__NUMBER"));
        assert!(!ir_prog.tasks.iter().any(|t| t.name == "identity"));

        let bad_contract = r#"
contract Printable:
    fmt_val

task fmt_val(n: NUMBER) -> TEXT:
    return "[n]"

task render_with<T: Printable>(v: T) -> TEXT:
    return call fmt_val([v])

bad: call render_with(true)
show "[bad]"
"#;
        let errs = compile_frontend(bad_contract).expect_err("unsatisfied contract should fail");
        assert!(
            errs.iter().any(|d| d.code == "E001" && d.title.contains("Contract")),
            "expected contract error, got: {errs:?}"
        );
    }

    #[test]
    fn manifest_parses_optional_entry() {
        let toml = r#"
[package]
name = "demo-app"
version = "0.1.0"
entry = "src/main.chs"

[dependencies]
"#;
        let m = pkg::Manifest::parse(toml).expect("manifest with entry should parse");
        assert_eq!(m.entry.as_deref(), Some("src/main.chs"));
        assert!(m.render().contains("entry = \"src/main.chs\""));
    }

    #[test]
    fn six_syntax_features_valid_and_diagnostics() {
        let valid = r#"
enum AppErr:
    BAD

task inner_ok() -> Result<NUMBER, AppErr>:
    return Ok(7)

task unit_fail() -> Result<(), AppErr>:
    return Err(AppErr.BAD)

task outer_ok() -> Result<TEXT, AppErr>:
    defer show "cleanup"
    n: call inner_ok()?
    call unit_fail()?
    return Ok("ok:[n]")

sql: """
    CREATE TABLE users (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL
    );
"""

flags: 1 | 4
masked: [flags] & 255
shifted: 1 << 4
xored: [shifted] ^ 3
rshift: [xored] >> 1
inv: ~[masked]

mut i: 0
outer: repeat while [i] < 4:
    i += 1
    if [i] == 2:
        skip outer

each idx in 0..3:
    show "[idx]"

tasks: ["a", "b"]
each pos, item in [tasks]:
    show "[pos]:[item]"

mut meta = map of TEXT
set [meta]["started"] = "yes"
get [meta]["missing"] -> [ts] or "unknown"
arg 99 -> [port] or "8080"
show "[sql] [rshift] [inv] [ts] [port]"
"#;
        let checked = compile_frontend(valid).expect("all 6 syntax features should compile");
        let ir = ir::lower_to_ir(&checked);
        assert!(!ir.tasks.is_empty());

        // 1. repeat while with non-FLAG condition
        let bad_while = "repeat while 123:\n    show \"x\"\n";
        let errs = compile_frontend(bad_while).expect_err("non-FLAG repeat while should fail");
        assert!(errs.iter().any(|d| d.code == "E001"));

        // 2. ? outside Result task
        let bad_try = "task f() -> NUMBER:\n    return Ok(1)?\n";
        let errs = compile_frontend(bad_try).expect_err("? outside Result task should fail");
        assert!(errs.iter().any(|d| d.code == "E001"));

        // 3. inline or fallback type mismatch
        let bad_or = "mut m = map of TEXT\nset [m][\"a\"] = \"b\"\nget [m][\"x\"] -> [v] or 42\n";
        let errs = compile_frontend(bad_or).expect_err("mismatched inline or fallback should fail");
        assert!(errs.iter().any(|d| d.code == "E001"));

        // 4. bitwise on TEXT
        let bad_bit = "x: \"abc\" & 1\n";
        let errs = compile_frontend(bad_bit).expect_err("bitwise on TEXT should fail");
        assert!(errs.iter().any(|d| d.code == "E001"));

        // 5. accurate line tracking after multi-line string
        let span_after_multiline = "s: \"\"\"\nline1\nline2\n\"\"\"\nx: \"abc\" & 1\n";
        let errs = compile_frontend(span_after_multiline).expect_err("error on line 5");
        assert!(
            errs.iter().any(|d| d.span.line == 5),
            "expected error on line 5 after multiline string, got: {errs:?}"
        );
    }

    #[test]
    fn phase2_const_static_assert_pipe_named_args_and_defer_blocks() {
        let valid = r#"
const MAX_POOL: 16
const PAGE_SIZE: 4096
const TOTAL_BUF: [MAX_POOL] * [PAGE_SIZE]
static_assert [MAX_POOL] > 0, "Pool size must be positive"
static_assert [TOTAL_BUF] <= 1048576, "Buffer exceeds 1MB limit"

# @pure
task add_suffix(s: TEXT, suf: TEXT) -> TEXT:
    return "[s][suf]"

# @pure
task exclaim(s: TEXT) -> TEXT:
    return "[s]!"

res: "  hello  " |> trim |> upper |> add_suffix("!") |> exclaim
show "[res]"

task connect(path: TEXT, wal: FLAG, timeout_ms: NUMBER) -> TEXT:
    return "[path]:[wal]:[timeout_ms]"

c1: call connect(timeout_ms: 5000, path: "app.db", wal: true)
c2: call connect("app.db", timeout_ms: 1000, wal: false)
show "[c1] [c2]"

enum ErrK:
    FAIL

#[must_close]
task open_res() -> NUMBER:
    return 1

task close_res(h: NUMBER):
    _x: [h]

task use_res(fail: FLAG) -> Result<TEXT, ErrK>:
    h: call open_res()
    defer:
        call close_res([h])
        show "closed"
    errdefer:
        show "err-rollback"
    if [fail]:
        return Err(ErrK.FAIL)
    return Ok("ok")

r: call use_res(false)
if [r].is_ok():
    show "done"
"#;
        let checked = compile_frontend(valid).expect("phase 2 valid program should compile");
        let ir = ir::lower_to_ir(&checked);
        assert!(ir.main.iter().all(|i| !matches!(i, ir::IrInstr::ErrDefer(_))));

        // 1. static_assert false fails compilation with message
        let bad_sa = "const N: 0\nstatic_assert [N] > 0, \"N must be positive\"\n";
        let errs = compile_frontend(bad_sa).expect_err("false static_assert should fail");
        assert!(
            errs.iter().any(|d| d.code == "E016" && d.reason.contains("N must be positive")),
            "got: {errs:?}"
        );

        // 2. runtime var in const fails
        let bad_const = "x: 5\nconst Y: [x] + 1\n";
        let errs = compile_frontend(bad_const).expect_err("runtime var in const should fail");
        assert!(errs.iter().any(|d| d.code == "E016"));

        // 3. non-pure task in pipe fails
        let bad_pipe = "task noisy(s: TEXT) -> TEXT:\n    show \"[s]\"\n    return [s]\nx: \"a\" |> noisy\n";
        let errs = compile_frontend(bad_pipe).expect_err("impure pipe should fail");
        assert!(errs.iter().any(|d| d.code == "E014"));

        // 4. named args errors: positional after named, unknown name, duplicate
        let bad_named_pos = "task f(a: NUMBER, b: NUMBER) -> NUMBER:\n    return [a] + [b]\nx: call f(a: 1, 2)\n";
        assert!(compile_frontend(bad_named_pos).is_err());
        let bad_named_unk = "task f(a: NUMBER) -> NUMBER:\n    return [a]\nx: call f(z: 1)\n";
        assert!(compile_frontend(bad_named_unk).is_err());
        let bad_named_dup = "task f(a: NUMBER, b: NUMBER) -> NUMBER:\n    return [a] + [b]\nx: call f(1, a: 2)\n";
        assert!(compile_frontend(bad_named_dup).is_err());

        // 5. return inside defer/errdefer fails
        let bad_defer_ret = "task f() -> NUMBER:\n    defer:\n        return 1\n    return 0\n";
        let errs = compile_frontend(bad_defer_ret).expect_err("return in defer should fail");
        assert!(errs.iter().any(|d| d.code == "E019"));
    }

    #[test]
    fn phase3_sys_scripting_builtins_and_purity_checks() {
        let valid = r#"
task parse_info(p: TEXT) -> TEXT:
    ext: [p] |> path_ext
    stem: [p] |> path_stem
    caps: call regex_captures([stem], "([a-z]+)_([0-9]+)")
    cleaned: call regex_replace_all([ext], "[0-9]+", "X")
    if (count of [caps]) >= 3:
        return "[caps.1]:[cleaned]"
    return [cleaned]

piped_info: "/tmp/file_42.v1" |> parse_info
r_cmd: call cmd_run(["echo", "hi"], "", 1000)
ec: call cmd_last_exit()
es: call cmd_last_stderr()
w: call which("sh")
j: call path_join("/tmp", "a/b.txt")
par: call path_parent([j])
fnm: call path_filename([j])
d_mk: call fs_mkdir_all("/tmp/chant_test_dir")
d_is: call fs_is_dir("/tmp/chant_test_dir")
f_is: call fs_is_file("/tmp/chant_test_dir")
st: call fs_stat("/tmp/chant_test_dir")
sz: call fs_size("/tmp/chant_test_dir")
mt: call fs_mtime("/tmp/chant_test_dir")
gl: call fs_glob("/tmp/*.txt")
rn: call fs_rename("/tmp/a", "/tmp/b")
rm: call fs_remove("/tmp/b")
rma: call fs_remove_all("/tmp/chant_test_dir")
ev: call env_get("PATH")
es_res: call env_set("CHANT_TEST_VAR", "1")
call signal_trap()
if call signal_interrupted():
    call on_signal_check()
each line in stdin:
    show "[line]"
r_line: call read_stdin_line()
"#;
        let checked = compile_frontend(valid).expect("valid phase 3 script should compile");
        let ir = ir::lower_to_ir(&checked);
        assert!(
            ir.main.iter().any(|i| matches!(i, ir::IrInstr::EachStdinLine { .. })),
            "expected IrInstr::EachStdinLine in IR"
        );

        // 1. Invalid literal regex in regex_captures triggers E012
        let bad_re = r#"c: call regex_captures("abc", "[unclosed")"#;
        let errs = compile_frontend(bad_re).expect_err("invalid regex must fail");
        assert!(errs.iter().any(|d| d.code == "E012"), "got: {errs:?}");

        let bad_re_rep = r#"c: call regex_replace_all("abc", "(unclosed", "x")"#;
        let errs = compile_frontend(bad_re_rep).expect_err("invalid regex_replace_all must fail");
        assert!(errs.iter().any(|d| d.code == "E012"), "got: {errs:?}");

        // 2. Impure fs_is_file inside pure pipe task fails E014
        let bad_pure_fs = r#"
task check_f(p: TEXT) -> TEXT:
    if call fs_is_file([p]):
        return "yes"
    return "no"
res: "/tmp/x" |> check_f
"#;
        let errs = compile_frontend(bad_pure_fs).expect_err("impure fs in pure pipe must fail");
        assert!(errs.iter().any(|d| d.code == "E014"), "got: {errs:?}");

        // 3. each line in stdin: inside pure pipe task fails E014
        let bad_pure_stdin = r#"
task read_all(s: TEXT) -> TEXT:
    each line in stdin:
        _x: [line]
    return [s]
res: "a" |> read_all
"#;
        let errs = compile_frontend(bad_pure_stdin).expect_err("stdin in pure pipe must fail");
        assert!(errs.iter().any(|d| d.code == "E014"), "got: {errs:?}");
    }

    #[test]
    fn phase1_ergonomics_capture_get_scoping_and_empty_list_inference() {
        let valid = r#"
task get_text_rows(empty_flag: FLAG) -> LIST<TEXT>:
    if [empty_flag]:
        return []
    return ["a", "b"]

task get_num_rows(empty_flag: FLAG) -> LIST<NUMBER>:
    if [empty_flag]:
        return []
    return [1, 2]

task db_query_params(sql: TEXT, params: LIST<TEXT>) -> LIST<TEXT>:
    if [sql] is empty:
        return []
    return [params]

task doctor_like():
    gcc_bin: capture exec ["echo", "gcc"] or ""
    dparts: split "sqlite\x1fapp.db" by "\x1f"
    driver: get [dparts][0] or "unknown"
    missing: get [dparts][9] or "fallback"

    mut ssl_bin: ""
    capture exec ["echo", "openssl"] -> [ssl_bin] or:
        ssl_bin = ""

    rows: LIST<TEXT> = []
    res: call db_query_params("SELECT 1", [])
    t_empty: call get_text_rows(true)
    n_empty: call get_num_rows(true)
    show "[gcc_bin]|[driver]|[missing]|[ssl_bin]"
    show "[rows.len]|[res.len]|[t_empty.len]|[n_empty.len]"

do doctor_like
"#;
        let checked = compile_frontend(valid).expect("phase 1 valid program should compile");
        let _ir = ir::lower_to_ir(&checked);

        // 1. Accessing success-path-only binding inside `or:` emits clear E007
        let bad_or_scope = r#"
capture exec ["echo", "hi"] -> [found] or:
    found = ""
"#;
        let errs = compile_frontend(bad_or_scope).expect_err("success-only binding in or: must fail");
        assert!(
            errs.iter().any(|d| d.code == "E007" && d.reason.contains("success path")),
            "got: {errs:?}"
        );

        let bad_get_scope = r#"
xs: ["a"]
get [xs][0] -> [val] or:
    show "[val]"
"#;
        let errs = compile_frontend(bad_get_scope).expect_err("get success-only binding in or: must fail");
        assert!(
            errs.iter().any(|d| d.code == "E007" && d.reason.contains("success path")),
            "got: {errs:?}"
        );

        // 2. Genuine E001 when returning [] for non-list task
        let bad_ret_empty = r#"
task bad() -> TEXT:
    return []
"#;
        let errs = compile_frontend(bad_ret_empty).expect_err("return [] for TEXT must fail E001");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }

    #[test]
    fn phase1_namespaces_and_pub_visibility() {
        let tmp = std::env::temp_dir().join(format!(
            "chant_ns_unit_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let models = tmp.join("models");
        std::fs::create_dir_all(&models).unwrap();

        std::fs::write(
            models.join("user.chs"),
            r#"
pub const MAX_ITEMS: 10

pub enum Role:
    ADMIN
    GUEST

task secret_helper(n: TEXT) -> TEXT:
    return "u:[n]"

pub task create(name: TEXT, r: Role) -> TEXT:
    tag: call secret_helper([name])
    match [r]:
        Role.ADMIN -> return "admin:[tag]:[MAX_ITEMS]"
        Role.GUEST -> return "guest:[tag]:[MAX_ITEMS]"
"#,
        )
        .unwrap();

        std::fs::write(
            models.join("item.chs"),
            r#"
pub const MAX_ITEMS: 99

pub enum Role:
    ADMIN
    GUEST

task secret_helper(n: TEXT) -> TEXT:
    return "i:[n]"

pub task create(name: TEXT, r: Role) -> TEXT:
    tag: call secret_helper([name])
    match [r]:
        Role.ADMIN -> return "item-admin:[tag]:[MAX_ITEMS]"
        Role.GUEST -> return "item-guest:[tag]:[MAX_ITEMS]"
"#,
        )
        .unwrap();

        let entry_path = tmp.join("main.chs");
        let entry_src = r#"
import "./models/user.chs" as user
import "./models/item.chs" as item

r_u: user.Role.ADMIN
r_i: item.Role.GUEST
u_res: call user.create("alice", [r_u])
i_res: call item.create("widget", [r_i])
u_max: user.MAX_ITEMS
i_max: item.MAX_ITEMS
match [r_u]:
    user.Role.ADMIN -> show "[u_res]|[i_res]|[u_max]|[i_max]"
    user.Role.GUEST -> show "guest"
"#;
        std::fs::write(&entry_path, entry_src).unwrap();
        let loaded = loader::load_sources(entry_src.to_string(), Some(&entry_path))
            .expect("load_sources should succeed");
        let checked = loader::compile_loaded(&loaded).expect("namespaced program should compile");
        let ir = ir::lower_to_ir(&checked);
        assert!(ir.tasks.iter().any(|t| t.name == "mod_user__create"));
        assert!(ir.tasks.iter().any(|t| t.name == "mod_item__create"));

        // Private symbol access via namespace triggers E011
        let priv_src = r#"
import "./models/user.chs" as user
x: call user.secret_helper("bob")
"#;
        let loaded_priv = loader::load_sources(priv_src.to_string(), Some(&entry_path)).unwrap();
        let errs = loader::compile_loaded(&loaded_priv).expect_err("private task access must fail");
        assert!(errs.iter().any(|d| d.diag.code == "E011"), "got: {errs:?}");

        // Unknown alias triggers E007
        let unk_alias = r#"
import "./models/user.chs" as user
x: call missing_mod.create("bob", user.Role.ADMIN)
"#;
        let loaded_unk = loader::load_sources(unk_alias.to_string(), Some(&entry_path)).unwrap();
        let errs = loader::compile_loaded(&loaded_unk).expect_err("unknown alias must fail");
        assert!(errs.iter().any(|d| d.diag.code == "E007"), "got: {errs:?}");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn phase1_primitives_conversions_and_assertions() {
        let valid = r#"
n: 42
b: true
to text [n] -> [ns]
to text [b] -> [bs]
raw_flag: "yes"
to flag [raw_flag] -> [parsed_flag] or false
raw_num: "17"
to number [raw_num] -> [parsed_num] or 0

d: 0
if [d] != 0 and 10 / [d] > 1:
    show "safe"

calc 2 + 3 * 4 % 5 -> [prec]
show "[ns]|[bs]|[parsed_flag]|[parsed_num]|[prec]"

test "conversions and math":
    assert_eq 2 + 3 * 4 % 5, 4
    assert_eq([ns], "42")
    assert_eq [bs], "true"
    assert_eq [parsed_flag], true
"#;
        let checked = compile_frontend(valid).expect("phase 1 primitives should compile");
        let ir = ir::lower_to_ir(&checked);
        assert_eq!(ir.tests.len(), 1);

        // Negative 1: `to text` with `or` guard is rejected
        let bad_to_text = "n: 10\nto text [n] -> [s] or \"fallback\"\n";
        let errs = compile_frontend(bad_to_text).expect_err("to text with or guard must fail");
        assert!(errs.iter().any(|d| d.code == "P014"), "got: {errs:?}");

        // Negative 2: `to flag` on NUMBER is rejected with E001
        let bad_to_flag = "n: 1\nto flag [n] -> [f] or false\n";
        let errs = compile_frontend(bad_to_flag).expect_err("to flag on NUMBER must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 3: `to flag` with mismatched fallback type
        let bad_to_flag_guard = "raw: \"true\"\nto flag [raw] -> [f] or 123\n";
        let errs = compile_frontend(bad_to_flag_guard).expect_err("mismatched or guard must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }

    #[test]
    fn phase3_records_and_mut_params() {
        let valid = r#"
pub record DbPair:
    driver: TEXT
    target: TEXT

pub record ItemData:
    id: NUMBER
    sku: TEXT
    stock: NUMBER

task restock(mut item: ItemData, delta: NUMBER):
    item.stock += [delta]

task describe(p: DbPair) -> TEXT:
    return "[p.driver]->[p.target]"

pair: DbPair(driver: "sqlite", target: "app.db")
mut item: ItemData(id: 1, sku: "SKU-01", stock: 10)
item.stock = 12
call restock(mut [item], 5)
desc: call describe([pair])
show "[desc]|[item.sku]|[item.stock]"
"#;
        let checked = compile_frontend(valid).expect("phase 3 records should compile");
        let ir = ir::lower_to_ir(&checked);
        assert_eq!(ir.records.len(), 2);

        // Negative 1: mutating immutable record field triggers E002
        let bad_immut = r#"
record Box:
    val: NUMBER
b: Box(val: 1)
b.val = 2
"#;
        let errs = compile_frontend(bad_immut).expect_err("immutable field assign must fail");
        assert!(errs.iter().any(|d| d.code == "E002"), "got: {errs:?}");

        // Negative 2: missing `mut` at call site triggers E001
        let bad_missing_mut = r#"
record Box:
    val: NUMBER
task inc(mut b: Box):
    b.val += 1
mut b: Box(val: 1)
call inc([b])
"#;
        let errs = compile_frontend(bad_missing_mut).expect_err("missing mut at call site must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 3: passing immutable variable as `mut` triggers E002
        let bad_immut_ref = r#"
record Box:
    val: NUMBER
task inc(mut b: Box):
    b.val += 1
b: Box(val: 1)
call inc(mut [b])
"#;
        let errs = compile_frontend(bad_immut_ref).expect_err("immutable mut ref must fail");
        assert!(errs.iter().any(|d| d.code == "E002"), "got: {errs:?}");

        // Negative 4: missing record field triggers E001
        let bad_missing_field = r#"
record Box:
    a: NUMBER
    b: NUMBER
x: Box(a: 1)
"#;
        let errs = compile_frontend(bad_missing_field).expect_err("missing field must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }

    #[test]
    fn phase4_tuples_and_destructuring() {
        let valid = r#"
task read_db_pair() -> (TEXT, TEXT):
    return ("sqlite", "app.db")

task parse_line(raw: TEXT) -> (FLAG, NUMBER):
    return (true, 42)

pair: call read_db_pair()
(driver, target): call read_db_pair()
(ok, _): call parse_line("x")
show "[pair.0]|[pair.1]|[driver]|[target]|[ok]"
"#;
        let checked = compile_frontend(valid).expect("phase 4 tuples should compile");
        let ir = ir::lower_to_ir(&checked);
        assert_eq!(ir.tuples.len(), 2);

        // Negative 1: arity mismatch in destructuring
        let bad_arity = r#"
task pair() -> (TEXT, NUMBER):
    return ("a", 1)
(a, b, c): call pair()
"#;
        let errs = compile_frontend(bad_arity).expect_err("arity mismatch must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 2: out-of-bounds tuple index
        let bad_idx = r#"
p: ("a", 1)
x: [p.2]
"#;
        let errs = compile_frontend(bad_idx).expect_err("tuple index out of bounds must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 3: destructuring non-tuple
        let bad_nontup = "(a, b): 123\n";
        let errs = compile_frontend(bad_nontup).expect_err("non-tuple destructuring must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }

    #[test]
    fn phase5_default_parameters() {
        let valid = r#"
pub task render_page(
    status: NUMBER,
    view: TEXT,
    title: TEXT,
    content: TEXT,
    escape: FLAG = true,
    cache_policy: TEXT = "no-store"
) -> TEXT:
    return "[status]|[view]|[title]|[content]|[escape]|[cache_policy]"

a: call render_page(200, "home", "Home", "hi")
b: call render_page(200, "home", "Home", "hi", false)
c: call render_page(
    status: 201,
    view: "api",
    title: "API",
    content: "ok",
    cache_policy: "public"
)
show "[a]\n[b]\n[c]"
"#;
        let checked = compile_frontend(valid).expect("phase 5 default params should compile");
        let ir = ir::lower_to_ir(&checked);
        assert_eq!(ir.tasks.len(), 1);

        // Negative 1: non-default parameter after defaulted parameter
        let bad_order = r#"
task f(a: NUMBER = 1, b: TEXT) -> TEXT:
    return [b]
"#;
        let errs = compile_frontend(bad_order).expect_err("non-default after default must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 2: default expression type mismatch
        let bad_type = r#"
task f(a: NUMBER = "oops") -> NUMBER:
    return [a]
"#;
        let errs = compile_frontend(bad_type).expect_err("default type mismatch must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 3: missing required argument even with defaults
        let bad_missing = r#"
task f(req: TEXT, opt: NUMBER = 5) -> TEXT:
    return [req]
x: call f()
"#;
        let errs = compile_frontend(bad_missing).expect_err("missing required arg must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }

    #[test]
    fn phase6_option_or_return_and_scoping() {
        let valid = r#"
task find_email(id: NUMBER) -> Option<TEXT>:
    if [id] == 1:
        return Some("alice@example.com")
    return None

task greet(id: NUMBER) -> TEXT:
    email: call find_email([id]) or return "missing"
    return "hi:[email]"

e1: call find_email(1)
e2: call find_email(2)
u1: [e1].unwrap_or("anon")
u2: [e2] or "anon"
match [e1]:
    Some(v) -> show "found:[v]"
    None -> show "none"
g1: call greet(1)
g2: call greet(2)
show "[u1]|[u2]|[g1]|[g2]"
"#;
        let checked = compile_frontend(valid).expect("phase 6 Option should compile");
        let ir = ir::lower_to_ir(&checked);
        assert_eq!(ir.tasks.len(), 2);

        // Negative 1: non-exhaustive match on Option<T>
        let bad_match = r#"
task f() -> Option<TEXT>:
    return None
x: call f()
match [x]:
    Some(v) -> show "[v]"
"#;
        let errs = compile_frontend(bad_match).expect_err("non-exhaustive Option match must fail");
        assert!(errs.iter().any(|d| d.code == "E013"), "got: {errs:?}");

        // Negative 2: unwrap_or type mismatch
        let bad_unwrap = r#"
x: Some("a")
y: [x].unwrap_or(123)
"#;
        let errs = compile_frontend(bad_unwrap).expect_err("unwrap_or type mismatch must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 3: or return wrong type
        let bad_or_ret = r#"
task f() -> NUMBER:
    x: Some("a")
    y: [x] or return "wrong"
    return 1
"#;
        let errs = compile_frontend(bad_or_ret).expect_err("or return wrong type must fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }

    #[test]
    fn phase7_while_range_slice_and_recursion() {
        let valid = r#"
task is_even(n: NUMBER) -> FLAG:
    if [n] == 0:
        return true
    return call is_odd([n] - 1)

task is_odd(n: NUMBER) -> FLAG:
    if [n] == 0:
        return false
    return call is_even([n] - 1)

mut i: 0
outer: while [i] < 5:
    i += 1
    if [i] == 2:
        continue outer
    if [i] == 4:
        break

each page in 1..5:
    show "[page]"

each inc in 0..=4:
    show "[inc]"

word: "abcdef"
each ch in word[1..4]:
    show "[ch]"
each ch2 in [word][1..4]:
    show "[ch2]"

ev: call is_even(6)
od: call is_odd(6)
show "[ev]|[od]"
"#;
        let checked = compile_frontend(valid).expect("phase 7 valid program should compile");
        let ir = ir::lower_to_ir(&checked);
        assert_eq!(ir.tasks.len(), 2);

        // Negative 1: while with non-FLAG condition
        let bad_while = "while 123:\n    show \"x\"\n";
        let errs = compile_frontend(bad_while).expect_err("non-FLAG while should fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");

        // Negative 2: continue outside loop
        let bad_cont = "continue\n";
        let errs = compile_frontend(bad_cont).expect_err("continue outside loop should fail");
        assert!(errs.iter().any(|d| d.code == "E009"), "got: {errs:?}");

        // Negative 3: break outside loop
        let bad_brk = "break\n";
        let errs = compile_frontend(bad_brk).expect_err("break outside loop should fail");
        assert!(errs.iter().any(|d| d.code == "E009"), "got: {errs:?}");

        // Negative 4: invalid range bounds
        let bad_range = "each i in \"a\"..=10:\n    show \"[i]\"\n";
        let errs = compile_frontend(bad_range).expect_err("string range bound should fail");
        assert!(errs.iter().any(|d| d.code == "E001"), "got: {errs:?}");
    }
}
