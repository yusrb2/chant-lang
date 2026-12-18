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
            "chant_e2e_p11_{}_{}_{}",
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
fn test_fmt_canonical_arrow() {
    let tmp = TempDirGuard::new("fmt_arrow");
    let script = tmp.path.join("legacy.chs");
    let src = r#"# arg 1 into [comment] must not change
arg 1 or "default" into [mode]
env "EDITOR" or "nvim" into [editor]
capture exec ["uname", "-s"] into [os_name] or stop "err"
read text from "/etc/hostname" into [host] or skip
note: "text literal into [quoted] stays untouched"
line: "a\tb\tc"
split [line] by "\t" into [c0, c1, c2] or skip
raw_num: "42"
to number [raw_num] into [num] or stop "bad"
show "[mode] [editor] [os_name] [host] [note] [c0] [c1] [c2] [num]"
"#;
    fs::write(&script, src).expect("write legacy.chs");

    let fmt_out = Command::new(CHANT_BIN)
        .arg("fmt")
        .arg(&script)
        .output()
        .expect("chant fmt");
    assert!(
        fmt_out.status.success(),
        "fmt failed: {}",
        String::from_utf8_lossy(&fmt_out.stderr)
    );

    let formatted = fs::read_to_string(&script).expect("read formatted");
    assert!(
        formatted.contains("# arg 1 into [comment] must not change"),
        "comment mutated:\n{formatted}"
    );
    assert!(
        formatted.contains("arg 1 or \"default\" -> [mode]"),
        "{formatted}"
    );
    assert!(
        formatted.contains("env \"EDITOR\" or \"nvim\" -> [editor]"),
        "{formatted}"
    );
    assert!(
        formatted.contains("capture exec [\"uname\", \"-s\"] -> [os_name] or stop \"err\""),
        "{formatted}"
    );
    assert!(
        formatted.contains("read text from \"/etc/hostname\" -> [host] or skip"),
        "{formatted}"
    );
    assert!(
        formatted.contains("\"text literal into [quoted] stays untouched\""),
        "string literal mutated:\n{formatted}"
    );
    assert!(
        formatted.contains("split [line] by \"\\t\" into [c0, c1, c2] or skip"),
        "split destructuring should keep `into [...]`:\n{formatted}"
    );
    assert!(
        formatted.contains("to number [raw_num] -> [num] or stop \"bad\""),
        "{formatted}"
    );

    // Must be idempotent under `chant fmt --check`.
    let fmt_check = Command::new(CHANT_BIN)
        .args(["fmt", "--check"])
        .arg(&script)
        .output()
        .expect("chant fmt --check");
    assert!(fmt_check.status.success(), "expected idempotent fmt");
}

#[test]
fn test_untaint_after_to_number() {
    let tmp = TempDirGuard::new("untaint");
    let script = tmp.path.join("untaint.chs");
    fs::write(
        &script,
        r#"arg 1 or "7" -> [raw]
to number [raw] -> [n] or stop "bad number"
run "echo validated=[n]" or stop "exec err"
show "num=[n]"
"#,
    )
    .expect("write untaint.chs");

    let insp = Command::new(CHANT_BIN)
        .arg("inspect")
        .arg(&script)
        .output()
        .expect("chant inspect");
    assert!(insp.status.success());
    let insp_out = String::from_utf8_lossy(&insp.stdout);
    assert!(
        insp_out.lines().any(|l| l.contains("raw") && l.contains("TAINTED")),
        "raw arg should be TAINTED:\n{insp_out}"
    );
    assert!(
        insp_out
            .lines()
            .any(|l| l.contains(" n ") && l.contains("NUMBER") && l.contains("CLEAN")),
        "validated number [n] should be CLEAN:\n{insp_out}"
    );

    let chk = Command::new(CHANT_BIN)
        .arg("check")
        .arg(&script)
        .output()
        .expect("chant check");
    assert!(
        chk.status.success(),
        "expected validated NUMBER to pass without [E006]:\n{}",
        String::from_utf8_lossy(&chk.stderr)
    );
}

#[test]
fn test_inspect_map_concrete_equivalents() {
    let ex04 = repo_root().join("examples/04_stream_file.chs");
    let insp4 = Command::new(CHANT_BIN)
        .args(["inspect", "--map"])
        .arg(&ex04)
        .output()
        .expect("inspect --map ex04");
    assert!(insp4.status.success());
    let out4 = String::from_utf8_lossy(&insp4.stdout);
    assert!(out4.contains("1:1 Code Equivalents"), "{out4}");
    assert!(
        out4.contains("BufReader::new(file).lines()") && out4.contains("scanner.Scan()"),
        "expected concrete Rust/Go streaming iterator equivalents:\n{out4}"
    );
    assert!(
        out4.contains("let mut shown") && out4.contains("var shown"),
        "expected concrete mut Rust/Go equivalents:\n{out4}"
    );

    let ex06 = repo_root().join("examples/06_functions_and_tests.chs");
    let insp6 = Command::new(CHANT_BIN)
        .args(["inspect", "--map"])
        .arg(&ex06)
        .output()
        .expect("inspect --map ex06");
    assert!(insp6.status.success());
    let out6 = String::from_utf8_lossy(&insp6.stdout);
    assert!(
        out6.contains("Rust: fn hitung_skor")
            && out6.contains("Python: def hitung_skor")
            && out6.contains("Go: func hitung_skor"),
        "expected concrete 1:1 task equivalents:\n{out6}"
    );
}

#[test]
fn test_default_build_is_optimized() {
    let tmp = TempDirGuard::new("default_opt");
    let script = tmp.path.join("app.chs");
    fs::write(
        &script,
        r#"arg 1 or "chant" -> [who]
mut total: 0
items: ["a", "b", "c"]
each ch in [items]:
    total += 1
    show "[who]:[ch]"
show "total=[total]"
"#,
    )
    .expect("write app.chs");

    let def_bin = tmp.path.join("app_default");
    let rel_bin = tmp.path.join("app_rel");
    let dbg_bin = tmp.path.join("app_dbg");

    let out_def = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&script)
        .args(["--stats", "-o"])
        .arg(&def_bin)
        .output()
        .expect("default build");
    assert!(out_def.status.success());
    assert!(
        String::from_utf8_lossy(&out_def.stdout).contains("mode=release"),
        "default build should use release mode: {}",
        String::from_utf8_lossy(&out_def.stdout)
    );

    let out_rel = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&script)
        .args(["--release", "-o"])
        .arg(&rel_bin)
        .output()
        .expect("release build");
    assert!(out_rel.status.success());

    let out_dbg = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&script)
        .args(["--debug", "--stats", "-o"])
        .arg(&dbg_bin)
        .output()
        .expect("debug build");
    assert!(out_dbg.status.success());
    assert!(
        String::from_utf8_lossy(&out_dbg.stdout).contains("mode=debug"),
        "{}",
        String::from_utf8_lossy(&out_dbg.stdout)
    );

    let def_size = fs::metadata(&def_bin).expect("def meta").len();
    let rel_size = fs::metadata(&rel_bin).expect("rel meta").len();
    let dbg_size = fs::metadata(&dbg_bin).expect("dbg meta").len();
    assert_eq!(def_size, rel_size, "default build should equal --release");
    assert!(
        def_size < dbg_size,
        "expected default build ({def_size} B) < --debug ({dbg_size} B)"
    );

    let run = Command::new(&def_bin).arg("ok").output().expect("run def_bin");
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "ok:a\nok:b\nok:c\ntotal=3\n"
    );
}
