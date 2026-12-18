use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const CHANT_BIN: &str = env!("CARGO_BIN_EXE_chant");

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "chant_e2e_p4_{}_{}_{}",
            label,
            std::process::id(),
            nanos
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self { path: dir }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn compile_with_asan(chs_src: &str, dir: &TempDirGuard, name: &str) -> (PathBuf, String) {
    let checked = chant_core::compile_frontend(chs_src)
        .unwrap_or_else(|diags| panic!("frontend failed for {name}: {diags:#?}"));
    let c_src = chant_codegen::c_backend::emit_c(&checked);
    let c_path = dir.path.join(format!("{name}.c"));
    let bin_path = dir.path.join(format!("{name}_bin"));
    fs::write(&c_path, &c_src).expect("write C source");

    let cc = Command::new("gcc")
        .args([
            "-std=c99",
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .expect("run gcc with sanitizers");
    assert!(
        cc.status.success(),
        "gcc -Wall -Wextra -Werror -fsanitize=address,undefined failed for {name}:\n{}\nC source:\n{}",
        String::from_utf8_lossy(&cc.stderr),
        c_src
    );
    (bin_path, c_src)
}

#[test]
fn test_shorthand_and_optional_types() {
    let tmp = TempDirGuard::new("shorthand_types");

    let chs = r#"arg 1 or "default_mode" into [mode]
env "CHANT_P4_TEST_EDITOR" or "nvim" into [editor]

name: TEXT = "chant"
mut score: NUMBER = 0
w: NUMBER = 4
score += 1
score += [w] * 3

tags: LIST<TEXT> = ["  Alpha ", "beta  "]
mut empty_nums: LIST<NUMBER> = []
add [score] to [empty_nums]

mut counts: MAP<TEXT, NUMBER> = map of NUMBER
set [counts]["k"] = [score]

mut results: []
each raw in [tags]:
    t: trim [raw] |> lower
    u: [raw] |> trim |> upper
    add "[t]/[u]" to [results]

show "mode=[mode] editor=[editor] name=[name] score=[score] empty_nums=[empty_nums] counts=[counts] results=[results]"
"#;

    let (bin, _) = compile_with_asan(chs, &tmp, "shorthand_types");

    // Fallback defaults when arg 1 and env var are absent.
    let out_def = Command::new(&bin)
        .env_remove("CHANT_P4_TEST_EDITOR")
        .output()
        .expect("run shorthand binary with defaults");
    assert!(
        out_def.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out_def.stderr)
    );
    let stdout_def = String::from_utf8_lossy(&out_def.stdout);
    assert!(
        stdout_def.contains("mode=default_mode editor=nvim name=chant score=13 "),
        "stdout_def: {stdout_def}"
    );
    assert!(
        stdout_def.contains("results=[alpha/ALPHA, beta/BETA]"),
        "stdout_def: {stdout_def}"
    );

    // Provided CLI arg and env override defaults.
    let out_set = Command::new(&bin)
        .arg("fast")
        .env("CHANT_P4_TEST_EDITOR", "hx")
        .output()
        .expect("run shorthand binary with values");
    assert!(out_set.status.success());
    let stdout_set = String::from_utf8_lossy(&out_set.stdout);
    assert!(
        stdout_set.contains("mode=fast editor=hx "),
        "stdout_set: {stdout_set}"
    );

    // Values from `arg 1 or "..."` and `env "..." or "..."` must stay TAINTED ([E006]).
    let e006_arg = chant_core::compile_frontend(
        "arg 1 or \"def\" into [mode]\nrun \"echo [mode]\" or stop \"e\"\n",
    )
    .unwrap_err();
    assert!(e006_arg.iter().any(|d| d.code == "E006"));

    let e006_env = chant_core::compile_frontend(
        "env \"EDITOR\" or \"nvim\" into [ed]\ncapture text from \"[ed] --version\" into [v] or skip\n",
    )
    .unwrap_err();
    assert!(e006_env.iter().any(|d| d.code == "E006"));

    // Immutable `+=` must trigger [E002].
    let e002 = chant_core::compile_frontend("count: 0\ncount += 1\n").unwrap_err();
    assert!(e002.iter().any(|d| d.code == "E002"));

    // Mismatched type annotation and implicit string+number magic coercion must fail ([E001]).
    let e001_ann = chant_core::compile_frontend("mut score: NUMBER = \"bad\"\n").unwrap_err();
    assert!(e001_ann.iter().any(|d| d.code == "E001"));

    let e001_magic =
        chant_core::compile_frontend("s: \"5\"\nn: 3\ncalc [s] + [n] -> [bad]\n").unwrap_err();
    assert!(e001_magic.iter().any(|d| d.code == "E001"));
}

#[test]
fn test_best_practice_lints() {
    let tmp = TempDirGuard::new("best_practice_lints");
    let chs_path = tmp.path.join("lint_sample.chs");
    let chs = r#"task helper() -> TEXT:
    return "done"
    show "unreachable_in_task"

unused_var: 42
_ignored: 99
mut dead_mut: "fixed"
show [dead_mut]

read lines from "/etc/hosts" into [host_lines] or skip
each row in [host_lines]:
    show [row]

capture text from "uname -r" into [kernel] or skip
show [kernel]

h: helper()
show [h]
"#;
    fs::write(&chs_path, chs).expect("write lint_sample.chs");

    // Non-strict `chant check` warns W001..W004 but exits 0.
    let non_strict = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&chs_path)
        .output()
        .expect("chant check non-strict");
    assert!(
        non_strict.status.success(),
        "non-strict check failed: stderr={}",
        String::from_utf8_lossy(&non_strict.stderr)
    );
    let stderr = String::from_utf8_lossy(&non_strict.stderr);
    assert!(stderr.contains("[W001]"), "expected W001 in stderr: {stderr}");
    assert!(stderr.contains("[W002]"), "expected W002 in stderr: {stderr}");
    assert!(stderr.contains("[W003]"), "expected W003 in stderr: {stderr}");
    assert!(stderr.contains("[W004]"), "expected W004 in stderr: {stderr}");
    assert!(
        !stderr.contains("_ignored"),
        "`_`-prefixed unused var should not warn: {stderr}"
    );

    // `chant check --strict` fails with non-zero exit when warnings exist.
    let strict_fail = Command::new(CHANT_BIN)
        .args(["check", "--strict"])
        .arg(&chs_path)
        .output()
        .expect("chant check --strict");
    assert!(
        !strict_fail.status.success(),
        "strict check must fail on warnings"
    );

    // Clean script passes `chant check --strict`.
    let clean_path = tmp.path.join("clean.chs");
    fs::write(
        &clean_path,
        "msg: \"clean\"\nshow [msg]\n",
    )
    .expect("write clean.chs");
    let strict_ok = Command::new(CHANT_BIN)
        .args(["check", "--strict"])
        .arg(&clean_path)
        .output()
        .expect("chant check --strict clean");
    assert!(
        strict_ok.status.success(),
        "strict check failed on clean script: stderr={}",
        String::from_utf8_lossy(&strict_ok.stderr)
    );
}

#[test]
fn test_chant_run_and_explain() {
    let tmp = TempDirGuard::new("run_and_explain");
    let script = tmp.path.join("greet.chs");
    fs::write(
        &script,
        "arg 1 or \"guest\" into [who]\narg 2 or \"0\" into [code_s]\nto number [code_s] -> [code] or stop \"bad code\"\nshow \"hello [who]\"\nexit [code]\n",
    )
    .expect("write greet.chs");

    // `chant run --no-cache` executes with `-- args...` and leaves no /tmp/chant_run_<pid>_* artifact.
    let child = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&script)
        .args(["--", "budi", "0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn chant run");
    let child_pid = child.id();
    let run_out = child.wait_with_output().expect("wait chant run");
    assert!(
        run_out.status.success(),
        "chant run failed: stderr={}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_out.stdout), "hello budi\n");

    let pid_bin_prefix = format!("chant_run_{child_pid}_");
    let pid_c_prefix = format!("chant_{child_pid}_");
    for entry in fs::read_dir("/tmp").expect("read /tmp") {
        let fname = entry.expect("dir entry").file_name();
        let name = fname.to_string_lossy();
        assert!(
            !name.starts_with(&pid_bin_prefix) && !name.starts_with(&pid_c_prefix),
            "leftover temp file in /tmp: {name}"
        );
    }

    // Propagate non-zero exit code faithfully.
    let fail_out = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&script)
        .args(["--", "ani", "7"])
        .output()
        .expect("chant run non-zero exit");
    assert_eq!(fail_out.status.code(), Some(7));
    assert_eq!(String::from_utf8_lossy(&fail_out.stdout), "hello ani\n");

    // `chant explain` covers core error and warning codes cleanly.
    for code in ["E002", "e005", "E006", "W001", "W002", "W003", "W004"] {
        let exp = Command::new(CHANT_BIN)
            .args(["explain", code])
            .output()
            .expect("chant explain");
        assert!(exp.status.success(), "explain failed for {code}");
        let stdout = String::from_utf8_lossy(&exp.stdout);
        assert!(stdout.contains("Why:"), "missing Why in {code}: {stdout}");
        assert!(
            stdout.contains("Wrong:") && stdout.contains("Right:"),
            "missing Wrong/Right examples in {code}: {stdout}"
        );
        assert!(
            stdout.contains("Equivalent:"),
            "missing universal Equivalent in {code}: {stdout}"
        );
    }
}

#[test]
fn test_selective_codegen_helpers() {
    let tmp = TempDirGuard::new("selective_helpers");

    // Minimal script: no regex, no exec, no arena, no interp.
    let min_src = "show \"hi\"\n";
    let min_checked = chant_core::compile_frontend(min_src).expect("check minimal");
    let min_c = chant_codegen::c_backend::emit_c(&min_checked);
    assert!(!min_c.contains("chant_regex_"), "unexpected regex helper:\n{min_c}");
    assert!(!min_c.contains("chant_capture_exec"), "unexpected exec helper:\n{min_c}");
    assert!(!min_c.contains("chant_run("), "unexpected run helper:\n{min_c}");
    assert!(!min_c.contains("chant_arena_"), "unexpected arena helper:\n{min_c}");
    assert!(!min_c.contains("chant_interp("), "unexpected interp helper:\n{min_c}");
    assert!(!min_c.contains("chant_fmt_num("), "unexpected fmt_num helper:\n{min_c}");

    // Bounded stack interpolation: `char _sbufN[64]` + `snprintf` without `chant_interp` / `chant_arena`.
    let stack_src = "mut n: 7\nn += 5\nlabel: \"item=[n]\"\nshow [label]\n";
    let stack_checked = chant_core::compile_frontend(stack_src).expect("check stack interp");
    let stack_c = chant_codegen::c_backend::emit_c(&stack_checked);
    assert!(stack_c.contains("char _sbuf"), "expected stack buffer:\n{stack_c}");
    assert!(stack_c.contains("snprintf(_sbuf"), "expected snprintf:\n{stack_c}");
    assert!(!stack_c.contains("chant_interp("), "unexpected heap interp:\n{stack_c}");
    assert!(!stack_c.contains("chant_arena_"), "unexpected arena in stack interp:\n{stack_c}");

    let (stack_bin, _) = compile_with_asan(stack_src, &tmp, "stack_interp");
    let stack_out = Command::new(&stack_bin).output().expect("run stack interp");
    assert!(stack_out.status.success());
    assert_eq!(String::from_utf8_lossy(&stack_out.stdout), "item=12\n");

    // Safe literal shell-free command automatically bypasses `/bin/sh -c` via `chant_capture_exec`.
    let shell_free_src = "capture text from \"uname -s\" into [sys] or stop \"err\"\nshow [sys]\n";
    let sf_checked = chant_core::compile_frontend(shell_free_src).expect("check shell-free");
    let sf_c = chant_codegen::c_backend::emit_c(&sf_checked);
    assert!(sf_c.contains("chant_capture_exec("), "expected chant_capture_exec:\n{sf_c}");
    assert!(
        !sf_c.contains("chant_capture_text_dyn"),
        "expected no /bin/sh popen helper:\n{sf_c}"
    );

    // Minimal release ELF is strictly smaller than heavy regex + exec ELF.
    let min_chs = tmp.path.join("min.chs");
    let heavy_chs = tmp.path.join("heavy.chs");
    let min_bin = tmp.path.join("min_rel");
    let heavy_bin = tmp.path.join("heavy_rel");
    fs::write(&min_chs, min_src).expect("write min.chs");
    fs::write(
        &heavy_chs,
        "arg 1 or \"2026-01-01\" into [d]\ncapture exec [\"uname\", \"-a\"] into [u] or stop \"e\"\nif [d] matches \"^[0-9]{4}-[0-9]{2}-[0-9]{2}\":\n    show [u]\n",
    )
    .expect("write heavy.chs");

    assert!(Command::new(CHANT_BIN)
        .args(["build", "--release"])
        .arg(&min_chs)
        .arg("-o")
        .arg(&min_bin)
        .status()
        .expect("build min")
        .success());
    assert!(Command::new(CHANT_BIN)
        .args(["build", "--release"])
        .arg(&heavy_chs)
        .arg("-o")
        .arg(&heavy_bin)
        .status()
        .expect("build heavy")
        .success());

    let min_sz = fs::metadata(&min_bin).expect("min stat").len();
    let heavy_sz = fs::metadata(&heavy_bin).expect("heavy stat").len();
    assert!(
        min_sz < heavy_sz,
        "expected selective minimal ELF ({min_sz} B) < heavy ELF ({heavy_sz} B)"
    );
}

#[test]
fn test_chant_fmt() {
    let tmp = TempDirGuard::new("chant_fmt");
    let fpath = tmp.path.join("messy.chs");

    // 2-space mixed indentation + trailing spaces + extra blank lines.
    let messy = "# Header comment\n\n\nmut x: 1   \nif [x] > 0:\n  # Nested comment\n  show \"pos=[x]\"\n\n\n";
    fs::write(&fpath, messy).expect("write messy.chs");

    // Behavior before formatting.
    let before = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&fpath)
        .output()
        .expect("run before fmt");
    assert!(before.status.success());

    // `--check` reports needing format.
    let chk1 = Command::new(CHANT_BIN)
        .args(["fmt", "--check"])
        .arg(&fpath)
        .output()
        .expect("fmt check before");
    assert!(!chk1.status.success());

    // Apply formatting.
    let fmt = Command::new(CHANT_BIN)
        .arg("fmt")
        .arg(&fpath)
        .output()
        .expect("chant fmt");
    assert!(fmt.status.success());

    let formatted = fs::read_to_string(&fpath).expect("read formatted");
    let expected = "# Header comment\n\nmut x: 1\nif [x] > 0:\n    # Nested comment\n    show \"pos=[x]\"\n";
    assert_eq!(formatted, expected);

    // Idempotent check.
    let chk2 = Command::new(CHANT_BIN)
        .args(["fmt", "--check"])
        .arg(&fpath)
        .output()
        .expect("fmt check after");
    assert!(chk2.status.success());

    let after = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&fpath)
        .output()
        .expect("run after fmt");
    assert_eq!(before.stdout, after.stdout);

    // Also verify `chant fmt` cleans mixed tab indentation into canonical 4-space style.
    let tabbed_path = tmp.path.join("tabbed.chs");
    fs::write(&tabbed_path, "if true:\n\tshow \"clean\"\n").expect("write tabbed.chs");
    let fmt_tab = Command::new(CHANT_BIN)
        .arg("fmt")
        .arg(&tabbed_path)
        .output()
        .expect("fmt tabbed");
    assert!(fmt_tab.status.success());
    assert_eq!(
        fs::read_to_string(&tabbed_path).expect("read cleaned tabbed"),
        "if true:\n    show \"clean\"\n"
    );
}

#[test]
fn test_constant_folding() {
    let tmp = TempDirGuard::new("const_fold");
    let chs = r#"arg 1 or "0" into [dummy]
to number [dummy] -> [d] or stop "bad"

calc 2 * 60 -> [secs]
clean: trim "  Chant_OK  " |> lower
if 10 > 2:
    show "folded:[secs]:[clean]:[d]"
else:
    show "DEAD_BRANCH_MARKER"
"#;

    let checked = chant_core::compile_frontend(chs).expect("check const fold");
    let ir = chant_core::compile_to_ir(&checked);
    assert!(
        ir.folded_constants > 0,
        "expected constant folding in IR: {ir:?}"
    );
    let c_src = chant_codegen::c_backend::emit_c(&checked);
    assert!(
        c_src.contains("120") && c_src.contains("chant_ok"),
        "expected folded constants 120 and chant_ok in C:\n{c_src}"
    );
    assert!(
        !c_src.contains("DEAD_BRANCH_MARKER"),
        "dead constant branch was not pruned:\n{c_src}"
    );

    let (bin, _) = compile_with_asan(chs, &tmp, "const_fold");
    let out = Command::new(&bin).output().expect("run const fold");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "folded:120:chant_ok:0\n"
    );
}
