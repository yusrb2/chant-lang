use std::fs;
use std::path::PathBuf;
use std::process::Command;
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
            "chant_e2e_p9_{}_{}_{}",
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
fn test_fast_show_fwrite_and_integer_fmt() {
    let min_checked = chant_core::compile_frontend("show \"hello\"\n").expect("check min");
    let min_c = chant_codegen::c_backend::emit_c(&min_checked);
    assert!(
        min_c.contains("fwrite(\"hello\\n\", 1, 6u, stdout);"),
        "expected fwrite fast-path for literal show:\n{min_c}"
    );
    assert!(
        !min_c.contains("chant_arena_alloc")
            && !min_c.contains("chant_regex")
            && !min_c.contains("chant_capture")
            && !min_c.contains("chant_format_double"),
        "minimal script emitted unused runtime helpers:\n{min_c}"
    );

    let tmp = TempDirGuard::new("fast_fmt");
    let script = tmp.path.join("fmt.chs");
    fs::write(
        &script,
        r#"arg 1 or "42" -> [raw]
to number [raw] -> [n] or stop "bad"
mut frac: 3.14159
mut neg: -17
mut z: -0
ok: [n] > 0
show "hello"
show [n]
show [frac]
show [neg]
show [z]
show [ok]
show "val=[n]"
"#,
    )
    .expect("write fmt.chs");

    let c_src = chant_codegen::c_backend::emit_c(
        &chant_core::compile_frontend(&fs::read_to_string(&script).unwrap()).expect("check"),
    );
    assert!(c_src.contains("CHANT_UNLIKELY("), "{c_src}");
    assert!(c_src.contains("chant_format_double("), "{c_src}");

    let run = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&script)
        .args(["--", "-99"])
        .output()
        .expect("run fmt");
    assert!(
        run.status.success(),
        "run failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "hello\n-99\n3.14159\n-17\n0\nfalse\nval=-99\n"
    );
}

#[test]
fn test_size_flag_and_release_stripping() {
    let tmp = TempDirGuard::new("size_flag");
    let script = tmp.path.join("app.chs");
    fs::write(
        &script,
        r#"arg 1 or "ok" -> [msg]
if [msg] is not "bad":
    show [msg]
"#,
    )
    .expect("write app.chs");

    let dbg_bin = tmp.path.join("app_dbg");
    let rel_bin = tmp.path.join("app_rel");
    let size_bin = tmp.path.join("app_size");

    let out_dbg = Command::new(CHANT_BIN)
        .arg("build")
        .arg("--debug")
        .arg(&script)
        .arg("-o")
        .arg(&dbg_bin)
        .output()
        .expect("dbg build");
    assert!(out_dbg.status.success());

    let out_rel = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&script)
        .args(["--release", "--stats", "-o"])
        .arg(&rel_bin)
        .output()
        .expect("rel build");
    assert!(
        out_rel.status.success(),
        "rel build failed: {}",
        String::from_utf8_lossy(&out_rel.stderr)
    );

    let out_size = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&script)
        .args(["--size", "--stats", "-o"])
        .arg(&size_bin)
        .output()
        .expect("size build");
    assert!(
        out_size.status.success(),
        "size build failed: {}",
        String::from_utf8_lossy(&out_size.stderr)
    );
    let size_stdout = String::from_utf8_lossy(&out_size.stdout);
    assert!(size_stdout.contains("mode=size"), "{size_stdout}");

    let dbg_bytes = fs::metadata(&dbg_bin).expect("dbg meta").len();
    let rel_bytes = fs::metadata(&rel_bin).expect("rel meta").len();
    let size_bytes = fs::metadata(&size_bin).expect("size meta").len();
    assert!(rel_bytes <= dbg_bytes);
    assert!(size_bytes <= dbg_bytes);

    let exec_rel = Command::new(&rel_bin)
        .arg("hello_p9")
        .output()
        .expect("exec rel");
    assert!(exec_rel.status.success());
    assert_eq!(String::from_utf8_lossy(&exec_rel.stdout), "hello_p9\n");

    let exec_size = Command::new(&size_bin)
        .arg("hello_p9_sz")
        .output()
        .expect("exec size");
    assert!(exec_size.status.success());
    assert_eq!(String::from_utf8_lossy(&exec_size.stdout), "hello_p9_sz\n");
}

#[test]
fn test_ir_opt_boolean_identities_and_dce() {
    let src = r#"arg 1 or "yes" -> [v]
flag: [v] is "yes"
unused_calc: 2 * 60 + 5
dead_flag: not true
a: [flag] is true
b: [flag] is false
c: [flag] != false
d: [flag] != true
if true and [a]:
    if [c]:
        show "T"
if [b] and [d]:
    show "F"
"#;
    let checked = chant_core::compile_frontend(src).expect("check");
    let mut ir = chant_core::ir::lower_to_ir(&checked);
    chant_core::ir_opt::optimize_ir(&mut ir);
    let ir_text = chant_core::ir::format_ir(&ir, false);
    assert!(
        !ir_text.contains("unused_calc") && !ir_text.contains("dead_flag"),
        "expected DCE to prune unread immutable vars:\n{ir_text}"
    );
    assert!(ir.folded_constants > 0, "expected folded constants > 0");

    let tmp = TempDirGuard::new("ir_bool");
    let script = tmp.path.join("bool_opt.chs");
    fs::write(&script, src).expect("write bool_opt.chs");
    let run1 = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&script)
        .args(["--", "yes"])
        .output()
        .expect("run yes");
    assert!(run1.status.success());
    assert_eq!(String::from_utf8_lossy(&run1.stdout), "T\n");

    let run2 = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&script)
        .args(["--", "no"])
        .output()
        .expect("run no");
    assert!(run2.status.success());
    assert_eq!(String::from_utf8_lossy(&run2.stdout), "F\n");
}

#[test]
fn test_fast_slice_to_number_and_literal_strncmp() {
    let tmp = TempDirGuard::new("slice_num");
    let tsv = tmp.path.join("rows.tsv");
    fs::write(
        &tsv,
        "  sys\t 42 \n\
         net\t-7\n\
         app\t+15\n\
         db\t2.5\n\
         bad\t12abc\n\
         empty\t\n",
    )
    .expect("write tsv");

    let script = tmp.path.join("parse.chs");
    fs::write(
        &script,
        format!(
            r#"arg 1 or "" -> [filter]
mut sum: 0
each line in file "{}" or stop "err":
    split [line] by "\t" into [k, v] or skip
    tk: trim [k]
    to number [v] -> [n] or:
        skip
    sum += [n]
    if [tk] is "sys":
        show "SYS=[n]"
    if [filter] is "all":
        if [tk] is not "sys":
            show "[tk]=[n]"
show "SUM=[sum]"
"#,
            tsv.display()
        ),
    )
    .expect("write parse.chs");

    let out = Command::new(CHANT_BIN)
        .args(["run", "--no-cache"])
        .arg(&script)
        .args(["--", "all"])
        .output()
        .expect("run parse");
    assert!(
        out.status.success(),
        "failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "SYS=42\nnet=-7\napp=15\ndb=2.5\nSUM=52.5\n"
    );
}
