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
            "chant_e2e_p10_{}_{}_{}",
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
fn test_sanitizer_clean_execution() {
    let tmp = TempDirGuard::new("sanitize");
    let data = tmp.path.join("stream.tsv");
    fs::write(&data, "alpha\t10\nbeta\t20\ngamma\t30\n").expect("write tsv");

    let script = tmp.path.join("san_all.chs");
    fs::write(
        &script,
        format!(
            r#"task rec_tag(prefix: TEXT, depth: NUMBER) -> TEXT:
    if [depth] <= 0:
        return trim [prefix] |> upper
    next: "[prefix]-[depth]"
    return call rec_tag([next], [depth] - 1)

test "sanitizer recursive text promotion":
    t: call rec_tag("p", 2)
    assert [t] is "P-2-1"

mut last_k: ""
mut seen: [""]
remove "" from [seen]
mut totals: map of NUMBER
each line in file "{}" or stop "open failed":
    split [line] by "\t" into [k, v_str] or skip
    to number [v_str] -> [v] or skip
    last_k = trim [k] |> upper
    add [last_k] to [seen]
    set totals[last_k] = [v]

r: call rec_tag("hi", 1)
cnt: count of [seen]
show "REC=[r] LAST=[last_k] COUNT=[cnt]"
"#,
            data.display()
        ),
    )
    .expect("write san_all.chs");

    let test_san = Command::new(CHANT_BIN)
        .args(["test", "--sanitize"])
        .arg(&script)
        .output()
        .expect("chant test --sanitize");
    assert!(
        test_san.status.success(),
        "chant test --sanitize failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&test_san.stdout),
        String::from_utf8_lossy(&test_san.stderr)
    );
    assert!(
        String::from_utf8_lossy(&test_san.stdout).contains("1 passed, 0 failed"),
        "{}",
        String::from_utf8_lossy(&test_san.stdout)
    );

    let run_san = Command::new(CHANT_BIN)
        .args(["run", "--sanitize"])
        .arg(&script)
        .output()
        .expect("chant run --sanitize");
    assert!(
        run_san.status.success(),
        "chant run --sanitize failed:\nstderr={}",
        String::from_utf8_lossy(&run_san.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_san.stdout).trim(),
        "REC=HI-1 LAST=GAMMA COUNT=3"
    );

    // Examples under --sanitize
    let ex04 = repo_root().join("examples/04_stream_file.chs");
    let ex04_run = Command::new(CHANT_BIN)
        .args(["run", "--sanitize"])
        .arg(&ex04)
        .output()
        .expect("run ex04 sanitize");
    assert!(
        ex04_run.status.success(),
        "ex04 --sanitize failed:\n{}",
        String::from_utf8_lossy(&ex04_run.stderr)
    );

    let ex06 = repo_root().join("examples/06_functions_and_tests.chs");
    let ex06_test = Command::new(CHANT_BIN)
        .args(["test", "--sanitize"])
        .arg(&ex06)
        .output()
        .expect("test ex06 sanitize");
    assert!(
        ex06_test.status.success(),
        "ex06 test --sanitize failed:\n{}",
        String::from_utf8_lossy(&ex06_test.stderr)
    );
}

#[test]
fn test_dead_task_elimination() {
    let tmp = TempDirGuard::new("dte");
    let lib_path = tmp.path.join("lib.chs");
    fs::write(
        &lib_path,
        r#"task used_task(x: NUMBER) -> NUMBER:
    return [x] + 7

task unused_task(s: TEXT) -> TEXT:
    if [s] matches "^[0-9]+$":
        return "num"
    return "other"

task test_only_helper(x: NUMBER) -> NUMBER:
    return [x] * 10
"#,
    )
    .expect("write lib.chs");

    let main_path = tmp.path.join("entry.chs");
    let main_src = r#"import "./lib.chs"

test "calls test_only_helper":
    assert call test_only_helper(3) is 30

res: call used_task(5)
show "[res]"
"#;
    fs::write(&main_path, main_src).expect("write entry.chs");

    let loaded =
        chant_core::load_sources(main_src.to_string(), Some(&main_path)).expect("load sources");
    let leaked: &'static chant_core::LoadedSources = Box::leak(Box::new(loaded));
    let checked = chant_core::compile_loaded(leaked).expect("compile loaded");

    let prod_c = chant_codegen::c_backend::emit_c(&checked);
    assert!(prod_c.contains("chant_task_used_task"), "{prod_c}");
    assert!(
        !prod_c.contains("chant_task_unused_task"),
        "unused_task should be eliminated from C:\n{prod_c}"
    );
    assert!(
        !prod_c.contains("chant_task_test_only_helper"),
        "test-only task should be excluded from production C:\n{prod_c}"
    );
    assert!(
        !prod_c.contains("chant_regex_match"),
        "helpers only used by dead tasks must be eliminated:\n{prod_c}"
    );

    let test_c = chant_codegen::c_backend::emit_c_tests(&checked);
    assert!(
        test_c.contains("chant_task_test_only_helper")
            && !test_c.contains("chant_task_unused_task"),
        "test C should include test_only_helper but still eliminate unused_task:\n{test_c}"
    );

    let test_run = Command::new(CHANT_BIN)
        .args(["test", "--sanitize"])
        .arg(&main_path)
        .output()
        .expect("chant test entry");
    assert!(test_run.status.success());
}

#[test]
fn test_string_interning_bounded_memory() {
    let tmp = TempDirGuard::new("intern");
    let tsv = tmp.path.join("cats_50k.tsv");
    let mut buf = String::with_capacity(50_000 * 16);
    let cats = ["sys_daemon", "network_ctl", "app_worker", "security_audit"];
    for i in 0..50_000 {
        buf.push_str(&format!("{}\t{}\n", cats[i % cats.len()], i % 10));
    }
    fs::write(&tsv, &buf).expect("write 50k tsv");

    // Verify minimal script does NOT emit interning table.
    let min_checked = chant_core::compile_frontend("show \"ok\"\n").expect("check min");
    let min_c = chant_codegen::c_backend::emit_c(&min_checked);
    assert!(!min_c.contains("chant_intern_short"));

    let script = tmp.path.join("intern.chs");
    let src = format!(
        r#"mut all_cats: [""]
remove "" from [all_cats]
mut cat_sum: map of NUMBER
each line in file "{}" or stop "open err":
    split [line] by "\t" into [cat, v_str] or skip
    to number [v_str] -> [v] or skip
    add [cat] to [all_cats]
    get [cat_sum][cat] or 0 into [cur]
    set [cat_sum][cat] = [cur] + [v]
cnt: count of [all_cats]
show "COUNT=[cnt]"
"#,
        tsv.display()
    );
    fs::write(&script, &src).expect("write intern.chs");

    let checked = chant_core::compile_frontend(&src).expect("check intern.chs");
    let c_code = chant_codegen::c_backend::emit_c(&checked);
    assert!(
        c_code.contains("chant_intern_short"),
        "expected string interning helper when promoting repeated strings in loops"
    );

    // Must run cleanly under ASan + LSan + UBSan (zero leaks on intern slot table!).
    let run_san = Command::new(CHANT_BIN)
        .args(["run", "--sanitize"])
        .arg(&script)
        .output()
        .expect("run intern sanitize");
    assert!(
        run_san.status.success(),
        "intern sanitize failed:\n{}",
        String::from_utf8_lossy(&run_san.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_san.stdout).trim(), "COUNT=50000");
}

#[test]
fn test_release_native_build() {
    let tmp = TempDirGuard::new("native_build");
    let script = tmp.path.join("hello_native.chs");
    fs::write(
        &script,
        r#"arg 1 or "chant-1.0" -> [name]
show "native:[name]"
"#,
    )
    .expect("write script");

    let out_bin = tmp.path.join("hello_native");
    let build = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&script)
        .args(["--release", "--native", "--stats", "-o"])
        .arg(&out_bin)
        .output()
        .expect("build --release --native");
    assert!(
        build.status.success(),
        "build --native failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let build_stdout = String::from_utf8_lossy(&build.stdout);
    assert!(
        build_stdout.contains("mode=release, arch=native"),
        "{build_stdout}"
    );

    let run = Command::new(&out_bin).arg("artix").output().expect("exec native");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "native:artix");
}
