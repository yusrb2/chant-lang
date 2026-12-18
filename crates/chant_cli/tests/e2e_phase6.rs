use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const CHANT_BIN: &str = env!("CARGO_BIN_EXE_chant");

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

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
            "chant_e2e_p6_{}_{}_{}",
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

#[test]
fn test_task_return_and_early_return() {
    let tmp = TempDirGuard::new("task_return");

    // 1. Pure NUMBER + TEXT returns, early return, and escape promotion of returned
    //    scratch-arena TEXT values across outer loop iterations.
    let src = r#"task hitung_skor(bobot: NUMBER) -> NUMBER:
    if [bobot] < 0:
        return 0
    if [bobot] > 100:
        return 300
    return [bobot] * 3

task format_tag(prefix: TEXT, idx: NUMBER) -> TEXT:
    parts: ["item", "[idx]"]
    mut out: ""
    each p in [parts]:
        raw: "[prefix]:[p]"
        out = trim [raw] |> upper
    return [out]

a: call hitung_skor(5)
b: call hitung_skor(-4)
c: call hitung_skor(150)

mut saved: ""
mut results: ["seed"]
mut i: 1
repeat 400 times:
    tag: call format_tag("ok", [i])
    if [i] is 1:
        saved = [tag]
    if [i] is 400:
        add [tag] to [results]
    i += 1

show "NUM=[a],[b],[c]"
show "FIRST=[saved]"
get [results][1] -> [last_tag] or stop "missing"
show "LAST=[last_tag]"
"#;
    let script = tmp.path.join("ret_test.chs");
    fs::write(&script, src).expect("write script");

    let run_out = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&script)
        .output()
        .expect("run script");
    assert!(
        run_out.status.success(),
        "script failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&run_out.stdout);
    assert!(stdout.contains("NUM=15,0,300"), "stdout: {stdout}");
    assert!(stdout.contains("FIRST=OK:1"), "stdout: {stdout}");
    assert!(stdout.contains("LAST=OK:400"), "stdout: {stdout}");

    // 2. [TAINTED] propagation through task return value into shell `run "..."`.
    let tainted_src = r#"task wrap_cmd(arg_val: TEXT) -> TEXT:
    return "echo [arg_val]"

arg 1 or "safe" -> [user_in]
cmd: call wrap_cmd([user_in])
run "[cmd]" or stop "err"
"#;
    let tainted_script = tmp.path.join("taint_ret.chs");
    fs::write(&tainted_script, tainted_src).expect("write tainted script");
    let chk = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&tainted_script)
        .output()
        .expect("check tainted");
    assert!(!chk.status.success(), "expected [E006] failure");
    let stderr = String::from_utf8_lossy(&chk.stderr);
    assert!(
        stderr.contains("[E006]"),
        "expected [E006] for tainted task return, got:\n{stderr}"
    );
}

#[test]
fn test_task_return_type_mismatch() {
    let tmp = TempDirGuard::new("ret_mismatch");

    // Wrong return value type (TEXT inside -> NUMBER task).
    let wrong_type = tmp.path.join("wrong_type.chs");
    fs::write(
        &wrong_type,
        r#"task bad(n: NUMBER) -> NUMBER:
    if [n] < 0:
        return "negatif"
    return [n]
"#,
    )
    .expect("write wrong_type");

    let out1 = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&wrong_type)
        .output()
        .expect("check wrong_type");
    assert!(!out1.status.success());
    let err1 = String::from_utf8_lossy(&out1.stderr);
    assert!(err1.contains("[E001]"), "expected [E001], got:\n{err1}");

    // Missing guaranteed return path on typed task.
    let missing_ret = tmp.path.join("missing_ret.chs");
    fs::write(
        &missing_ret,
        r#"task incomplete(n: NUMBER) -> NUMBER:
    if [n] > 0:
        return [n]
"#,
    )
    .expect("write missing_ret");

    let out2 = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&missing_ret)
        .output()
        .expect("check missing_ret");
    assert!(!out2.status.success());
    let err2 = String::from_utf8_lossy(&out2.stderr);
    assert!(
        err2.contains("[E001]") && err2.contains("does not return a value"),
        "expected missing-return [E001], got:\n{err2}"
    );
}

#[test]
fn test_chant_test_pass_and_fail() {
    let tmp = TempDirGuard::new("chant_test");

    // 1. Passing suite + verify `chant build` excludes test assertions.
    let pass_script = tmp.path.join("pass_suite.chs");
    fs::write(
        &pass_script,
        r#"task double_num(x: NUMBER) -> NUMBER:
    return [x] * 2

test "double positive and zero":
    assert call double_num(5) is 10
    assert call double_num(0) is 0
    assert "chant" starts with "ch"

test "compound assert condition":
    word: "hello world"
    assert [word] is not empty and [word] does not contain "xyz"

show "PROD_ONLY_OUTPUT"
"#,
    )
    .expect("write pass_suite");

    let test_pass = Command::new(CHANT_BIN)
        .arg("test")
        .arg(&pass_script)
        .output()
        .expect("run chant test pass");
    assert!(
        test_pass.status.success(),
        "chant test failed: {}",
        String::from_utf8_lossy(&test_pass.stderr)
    );
    let pass_out = String::from_utf8_lossy(&test_pass.stdout);
    assert!(
        pass_out.contains("PASS  double positive and zero"),
        "{pass_out}"
    );
    assert!(
        pass_out.contains("PASS  compound assert condition"),
        "{pass_out}"
    );
    assert!(pass_out.contains("2 passed, 0 failed"), "{pass_out}");
    assert!(
        !pass_out.contains("PROD_ONLY_OUTPUT"),
        "chant test should not execute top-level main side effects: {pass_out}"
    );

    // Production binary must exclude test blocks and run only main program.
    let prod_bin = tmp.path.join("prod_bin");
    let build_out = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&pass_script)
        .arg("-o")
        .arg(&prod_bin)
        .output()
        .expect("build prod binary");
    assert!(
        build_out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );
    let prod_run = Command::new(&prod_bin).output().expect("run prod_bin");
    assert!(prod_run.status.success());
    let prod_stdout = String::from_utf8_lossy(&prod_run.stdout);
    assert_eq!(prod_stdout.trim(), "PROD_ONLY_OUTPUT");

    // 2. Failing suite returns exit code 1 with line number & test name.
    let fail_script = tmp.path.join("fail_suite.chs");
    fs::write(
        &fail_script,
        r#"task double_num(x: NUMBER) -> NUMBER:
    return [x] * 2

test "ok test":
    assert call double_num(3) is 6

test "failing edge case":
    assert call double_num(4) is 99
"#,
    )
    .expect("write fail_suite");

    let test_fail = Command::new(CHANT_BIN)
        .arg("test")
        .arg(&fail_script)
        .output()
        .expect("run chant test fail");
    assert_eq!(test_fail.status.code(), Some(1));
    let fail_out = String::from_utf8_lossy(&test_fail.stdout);
    assert!(fail_out.contains("PASS  ok test"), "{fail_out}");
    assert!(
        fail_out.contains("FAIL  failing edge case (line 8: assertion failed)"),
        "{fail_out}"
    );
    assert!(fail_out.contains("1 passed, 1 failed"), "{fail_out}");

    // 3. File without tests exits 0 cleanly with informative message.
    let no_tests = tmp.path.join("no_tests.chs");
    fs::write(&no_tests, "show \"just a script\"\n").expect("write no_tests");
    let test_empty = Command::new(CHANT_BIN)
        .arg("test")
        .arg(&no_tests)
        .output()
        .expect("run chant test empty");
    assert!(test_empty.status.success());
    let empty_out = String::from_utf8_lossy(&test_empty.stdout);
    assert!(empty_out.contains("No tests found"), "{empty_out}");

    // 4. Curated example 06_functions_and_tests.chs must pass strict check & chant test.
    let ex06 = repo_root().join("examples/06_functions_and_tests.chs");
    let ex_chk = Command::new(CHANT_BIN)
        .args(["check", "--strict"])
        .arg(&ex06)
        .output()
        .expect("strict check ex06");
    assert!(
        ex_chk.status.success(),
        "06_functions_and_tests.chs strict failed:\n{}",
        String::from_utf8_lossy(&ex_chk.stderr)
    );
    let ex_test = Command::new(CHANT_BIN)
        .arg("test")
        .arg(&ex06)
        .output()
        .expect("chant test ex06");
    assert!(
        ex_test.status.success(),
        "chant test ex06 failed:\n{}",
        String::from_utf8_lossy(&ex_test.stdout)
    );

    // 5. `chant inspect` shows [pure]/[effect] task markers and test block count.
    let insp = Command::new(CHANT_BIN)
        .arg("inspect")
        .arg(&ex06)
        .output()
        .expect("chant inspect ex06");
    assert!(insp.status.success());
    let insp_out = String::from_utf8_lossy(&insp.stdout);
    assert!(
        insp_out.contains("[pure]") && insp_out.contains("hitung_skor"),
        "{insp_out}"
    );
    assert!(
        insp_out.contains("Tests: 2 test block(s)"),
        "{insp_out}"
    );
    assert!(
        insp_out.contains("hasil_skor") && !insp_out.contains("TAINTED"),
        "clean arguments to pure tasks should produce CLEAN results:\n{insp_out}"
    );
}

#[test]
fn test_lexical_scope_isolation() {
    let tmp = TempDirGuard::new("scope_iso");

    // 1. Local variable declared inside task cannot be read outside task ([E007]).
    let leak_to_top = tmp.path.join("leak_top.chs");
    fs::write(
        &leak_to_top,
        r#"task helper(x: NUMBER) -> NUMBER:
    secret_local: [x] + 1
    return [secret_local]

v: call helper(10)
show [v]
show [secret_local]
"#,
    )
    .expect("write leak_top");
    let out1 = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&leak_to_top)
        .output()
        .expect("check leak_top");
    assert!(!out1.status.success());
    let err1 = String::from_utf8_lossy(&out1.stderr);
    assert!(err1.contains("[E007]"), "expected [E007], got:\n{err1}");

    // 2. Local variable declared in task A cannot be read in task B ([E007]).
    let leak_between_tasks = tmp.path.join("leak_tasks.chs");
    fs::write(
        &leak_between_tasks,
        r#"task first() -> NUMBER:
    inner_a: 42
    return [inner_a]

task second() -> NUMBER:
    return [inner_a]

r: call second()
show [r]
"#,
    )
    .expect("write leak_tasks");
    let out2 = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&leak_between_tasks)
        .output()
        .expect("check leak_tasks");
    assert!(!out2.status.success());
    let err2 = String::from_utf8_lossy(&out2.stderr);
    assert!(err2.contains("[E007]"), "expected [E007], got:\n{err2}");

    // 3. Shadowing outer variable inside task emits optional [W005] warning (non-blocking).
    let shadow_script = tmp.path.join("shadow.chs");
    fs::write(
        &shadow_script,
        r#"total: 100

task add_one(total: NUMBER) -> NUMBER:
    return [total] + 1

ans: call add_one([total])
show [ans]
"#,
    )
    .expect("write shadow_script");
    let non_strict = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&shadow_script)
        .output()
        .expect("check shadow non-strict");
    assert!(
        non_strict.status.success(),
        "shadowing should be non-blocking without --strict: {}",
        String::from_utf8_lossy(&non_strict.stderr)
    );
    let warn_err = String::from_utf8_lossy(&non_strict.stderr);
    assert!(warn_err.contains("[W005]"), "expected [W005], got:\n{warn_err}");

    let strict = Command::new(CHANT_BIN)
        .args(["check", "--strict"])
        .arg(&shadow_script)
        .output()
        .expect("check shadow strict");
    assert!(!strict.status.success(), "expected --strict to fail on [W005]");
}
