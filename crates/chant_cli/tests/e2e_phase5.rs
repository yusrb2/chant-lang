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
            "chant_e2e_p5_{}_{}_{}",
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
fn test_arrow_target_alias() {
    let tmp = TempDirGuard::new("arrow_alias");

    let into_script = tmp.path.join("into_style.chs");
    let arrow_script = tmp.path.join("arrow_style.chs");

    let sample_file = tmp.path.join("data.txt");
    fs::write(&sample_file, "alpha\nbeta\n").expect("write sample data");
    let sample_str = sample_file.display();

    let into_src = format!(
        r#"arg 1 or "default" into [mode]
env "CHANT_P5_ALIAS_ENV" or "nvim" into [editor]
capture exec ["uname", "-s"] into [os_name] or stop "err"
read text from "{sample_str}" into [body] or stop "read err"
cols: ["x", "y"]
get [cols][1] into [second] or skip
show "mode=[mode]|editor=[editor]|os=[os_name]|second=[second]|has=[body]"
"#
    );

    let arrow_src = format!(
        r#"arg 1 or "default" -> [mode]
env "CHANT_P5_ALIAS_ENV" or "nvim" -> [editor]
capture exec ["uname", "-s"] -> [os_name] or stop "err"
read text from "{sample_str}" -> [body] or stop "read err"
cols: ["x", "y"]
get [cols][1] -> [second] or skip
show "mode=[mode]|editor=[editor]|os=[os_name]|second=[second]|has=[body]"
"#
    );

    fs::write(&into_script, into_src).expect("write into_script");
    fs::write(&arrow_script, arrow_src).expect("write arrow_script");

    let out_into = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&into_script)
        .args(["--", "prod"])
        .env_remove("CHANT_P5_ALIAS_ENV")
        .output()
        .expect("run into_script");
    assert!(
        out_into.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out_into.stderr)
    );

    let out_arrow = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&arrow_script)
        .args(["--", "prod"])
        .env_remove("CHANT_P5_ALIAS_ENV")
        .output()
        .expect("run arrow_script");
    assert!(
        out_arrow.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out_arrow.stderr)
    );

    assert_eq!(out_into.stdout, out_arrow.stdout);
    let stdout = String::from_utf8_lossy(&out_arrow.stdout);
    assert!(stdout.contains("mode=prod|editor=nvim|os="), "stdout: {stdout}");
    assert!(stdout.contains("|second=y|"), "stdout: {stdout}");

    // Helpful 1-line fixes for common beginner syntax mistakes: `[cols] at 1` & `get 1 from [cols]`.
    let e_at = chant_core::compile_frontend("cols: [\"a\", \"b\"]\n[cols] at 1\n").unwrap_err();
    let rendered_at = e_at[0].render("cols: [\"a\", \"b\"]\n[cols] at 1\n", "bad_at.chs");
    assert!(
        rendered_at.contains("How to fix:") && rendered_at.contains("get [cols][1] -> [val] or skip"),
        "rendered_at:\n{rendered_at}"
    );

    let e_get = chant_core::compile_frontend("cols: [\"a\", \"b\"]\nget 1 from [cols] -> [v] or skip\n").unwrap_err();
    let rendered_get = e_get[0].render("cols: [\"a\", \"b\"]\nget 1 from [cols] -> [v] or skip\n", "bad_get.chs");
    assert!(
        rendered_get.contains("How to fix:") && rendered_get.contains("get [cols][1] -> [val] or skip"),
        "rendered_get:\n{rendered_get}"
    );
}

#[test]
fn test_inspect_output() {
    let tmp = TempDirGuard::new("inspect_cli");
    let chs_path = tmp.path.join("sample.chs");
    let src = r#"arg 1 or "guest" -> [user_arg]
task badge(label: TEXT) -> TEXT:
    prefix: "tag"
    return "[prefix]:[label]"

mut total: 10
tags: ["a", "b"]
mut scores: map of NUMBER
set [scores]["alice"] = [total]
out: badge([user_arg])
show "[out] [tags] [scores]"
"#;
    fs::write(&chs_path, src).expect("write sample.chs");

    let insp = Command::new(CHANT_BIN)
        .arg("inspect")
        .arg(&chs_path)
        .output()
        .expect("chant inspect");
    assert!(
        insp.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&insp.stderr)
    );
    let out = String::from_utf8_lossy(&insp.stdout);
    assert!(out.contains("user_arg") && out.contains("TEXT") && out.contains("immutable") && out.contains("TAINTED"), "inspect out:\n{out}");
    assert!(out.contains("total") && out.contains("NUMBER") && out.contains("mut") && out.contains("CLEAN"), "inspect out:\n{out}");
    assert!(out.contains("tags") && out.contains("LIST<TEXT>"), "inspect out:\n{out}");
    assert!(out.contains("scores") && out.contains("MAP<TEXT, NUMBER>"), "inspect out:\n{out}");
    assert!(out.contains("task badge") && out.contains("prefix"), "inspect out:\n{out}");

    let insp_map = Command::new(CHANT_BIN)
        .args(["inspect", "--map"])
        .arg(&chs_path)
        .output()
        .expect("chant inspect --map");
    assert!(insp_map.status.success());
    let map_out = String::from_utf8_lossy(&insp_map.stdout);
    assert!(map_out.contains("Concept Mapping"), "map_out:\n{map_out}");
    assert!(map_out.contains("task ..."), "map_out:\n{map_out}");
    assert!(map_out.contains("[TAINTED] tracking"), "map_out:\n{map_out}");
}

#[test]
fn test_error_educational_hints() {
    let cases = [
        ("E002", "x: 1\nx = 2\n"),
        (
            "E005",
            "a: true\nif [a] is true:\n    if [a] is true:\n        if [a] is true:\n            if [a] is true:\n                show \"deep\"\n",
        ),
        (
            "E006",
            "arg 1 or \"x\" -> [u]\nrun \"echo [u]\" or stop \"e\"\n",
        ),
    ];

    for (code, src) in cases {
        let errs = chant_core::compile_frontend(src).expect_err("expected diagnostic error");
        let diag = errs
            .iter()
            .find(|d| d.code == code)
            .unwrap_or_else(|| panic!("missing {code} in {errs:#?}"));
        let rendered = diag.render(src, "hint_test.chs");
        assert!(rendered.contains("Line "), "missing line in {code}:\n{rendered}");
        assert!(rendered.contains("Reason:"), "missing Reason in {code}:\n{rendered}");
        assert!(rendered.contains("How to fix:"), "missing How to fix in {code}:\n{rendered}");
        assert!(
            rendered.contains(&format!("chant explain {code}")),
            "missing chant explain reference in {code}:\n{rendered}"
        );
    }
}

#[test]
fn test_examples_pass_strict_check() {
    let examples_dir = repo_root().join("examples");
    let curated = [
        "01_hello_vars.chs",
        "02_input_guards.chs",
        "03_lists_and_loops.chs",
        "04_stream_file.chs",
        "05_safe_exec.chs",
    ];
    for name in curated {
        let path = examples_dir.join(name);
        assert!(path.is_file(), "missing curated example {}", path.display());
        let out = Command::new(CHANT_BIN)
            .args(["check", "--strict"])
            .arg(&path)
            .output()
            .expect("run chant check --strict");
        assert!(
            out.status.success(),
            "curated example `{name}` failed `chant check --strict`:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // All non-negative scripts in `examples/` must still pass standard `chant check`.
    for entry in fs::read_dir(&examples_dir).expect("read examples dir") {
        let p = entry.expect("entry").path();
        if p.extension().is_some_and(|e| e == "chs")
            && p.file_name().is_some_and(|n| n != "guard_demo.chs")
        {
            let out = Command::new(CHANT_BIN)
                .arg("check")
                .arg(&p)
                .output()
                .expect("chant check example");
            assert!(
                out.status.success(),
                "example `{}` failed `chant check`: {}",
                p.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}
