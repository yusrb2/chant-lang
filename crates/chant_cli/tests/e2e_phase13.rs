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
            "chant_e2e_p13_{}_{}_{}",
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
fn test_mmap_and_getline_fallback() {
    let tmp = TempDirGuard::new("mmap_tsv");

    // 1. Large file (> 64 KB) exercises read-only mmap + memchr zero-copy slice path.
    let big_tsv = tmp.path.join("big_80k.tsv");
    let mut buf = String::with_capacity(110 * 1024);
    for i in 0..2500 {
        buf.push_str(&format!(
            "  row_{i:04}\tsys\t{}\tpayload_block_{i:05}_extra_padding  \n",
            (i % 10) + 1
        ));
    }
    assert!(buf.len() >= 70_000, "file must exceed 64 KB mmap threshold");
    fs::write(&big_tsv, &buf).expect("write big_80k.tsv");

    // 2. Small file (< 64 KB) exercises getline fallback path.
    let small_tsv = tmp.path.join("small.tsv");
    fs::write(&small_tsv, "row_0001\tnet\t7\tshort\n").expect("write small.tsv");

    let script = tmp.path.join("stream.chs");
    let src = r#"arg 1 -> [path] or stop "missing path"
mut sum: 0
mut rows: 0
mut last_id: ""
each line in file [path] or stop "open failed":
    t: trim [line]
    skip if [t] is empty
    split [t] by "\t" into [id, cat, w_str, _pad] or skip
    to number [w_str] -> [w] or skip
    if [cat] is "sys":
        last_id = [id]
    sum += [w]
    rows += 1
show "rows=[rows] sum=[sum] last=[last_id]"
"#;
    fs::write(&script, src).expect("write stream.chs");

    let c_src = chant_codegen::c_backend::emit_c(
        &chant_core::compile_frontend(src).expect("check"),
    );
    assert!(
        c_src.contains("mmap(") && c_src.contains("munmap("),
        "expected mmap/munmap in generated C"
    );
    assert!(c_src.contains("getline("), "expected getline fallback in C");

    let out_big = Command::new(CHANT_BIN)
        .args(["run", "--sanitize"])
        .arg(&script)
        .arg("--")
        .arg(&big_tsv)
        .output()
        .expect("run big sanitize");
    assert!(
        out_big.status.success(),
        "big mmap sanitize failed:\n{}",
        String::from_utf8_lossy(&out_big.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out_big.stdout).trim(),
        "rows=2500 sum=13750 last=row_2499"
    );

    let out_small = Command::new(CHANT_BIN)
        .args(["run", "--sanitize"])
        .arg(&script)
        .arg("--")
        .arg(&small_tsv)
        .output()
        .expect("run small sanitize");
    assert!(out_small.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out_small.stdout).trim(),
        "rows=1 sum=7 last="
    );
}

#[test]
fn test_fast_18digit_int_and_interp_num() {
    let tmp = TempDirGuard::new("fast_int");
    let script = tmp.path.join("int18.chs");
    fs::write(
        &script,
        r#"s1: "9007199254740991"
s2: "  -123456789012345  "
s3: "123456789012345678"
to number [s1] -> [n1] or stop "bad1"
to number [s2] -> [n2] or stop "bad2"
to number [s3] -> [n3] or stop "bad3"
if [n3] <= 0:
    stop "unexpected non-positive"
show "n1=[n1] n2=[n2]"
"#,
    )
    .expect("write int18.chs");

    let run = Command::new(CHANT_BIN)
        .args(["run", "--sanitize"])
        .arg(&script)
        .output()
        .expect("run int18 sanitize");
    assert!(
        run.status.success(),
        "int18 failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "n1=9007199254740991 n2=-123456789012345"
    );
}

#[test]
fn test_inline_task_and_static_perm_promo() {
    let src = r#"task triple(x: NUMBER) -> NUMBER:
    return [x] * 3

task fact(n: NUMBER) -> NUMBER:
    if [n] <= 1:
        return 1
    next: [n] - 1
    sub: call fact([next])
    return [n] * [sub]

a: call triple(7)
b: call fact(5)
show "a=[a] b=[b]"
"#;
    let checked = chant_core::compile_frontend(src).expect("check");
    let c_code = chant_codegen::c_backend::emit_c(&checked);
    assert!(
        c_code.contains("CHANT_UNUSED static inline double chant_task_triple("),
        "small pure non-recursive task should be static inline:\n{c_code}"
    );
    assert!(
        !c_code.contains("static inline double chant_task_fact("),
        "recursive task must NOT be marked static inline:\n{c_code}"
    );

    let tmp = TempDirGuard::new("inline_task");
    let script = tmp.path.join("tasks.chs");
    fs::write(&script, src).expect("write tasks.chs");
    let run = Command::new(CHANT_BIN)
        .args(["run", "--sanitize"])
        .arg(&script)
        .output()
        .expect("run tasks sanitize");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "a=21 b=120");
}

#[test]
fn test_coalesced_show_and_size_musl() {
    let coal_src = r#"show "alpha"
show "beta"
show 42
"#;
    let checked = chant_core::compile_frontend(coal_src).expect("check");
    let c_code = chant_codegen::c_backend::emit_c(&checked);
    assert!(
        c_code.contains("fwrite(\"alpha\\nbeta\\n42\\n\", 1, 14u, stdout);"),
        "expected consecutive constant shows to coalesce into one fwrite:\n{c_code}"
    );

    let tmp = TempDirGuard::new("size_musl");
    let script = tmp.path.join("hello.chs");
    fs::write(&script, coal_src).expect("write hello.chs");

    let size_bin = tmp.path.join("hello_size");
    let sz_out = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&script)
        .args(["--size", "--stats", "-o"])
        .arg(&size_bin)
        .output()
        .expect("size build");
    assert!(sz_out.status.success(), "{}", String::from_utf8_lossy(&sz_out.stderr));
    let sz_run = Command::new(&size_bin).output().expect("exec size_bin");
    assert!(sz_run.status.success());
    assert_eq!(String::from_utf8_lossy(&sz_run.stdout), "alpha\nbeta\n42\n");

    let has_musl = Command::new("musl-gcc")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if has_musl {
        let musl_bin = tmp.path.join("hello_musl");
        let musl_out = Command::new(CHANT_BIN)
            .arg("build")
            .arg(&script)
            .args(["--musl", "--size", "--stats", "-o"])
            .arg(&musl_bin)
            .output()
            .expect("musl build");
        assert!(
            musl_out.status.success(),
            "musl build failed:\n{}",
            String::from_utf8_lossy(&musl_out.stderr)
        );
        let musl_run = Command::new(&musl_bin).output().expect("exec musl_bin");
        assert!(musl_run.status.success());
        assert_eq!(
            String::from_utf8_lossy(&musl_run.stdout),
            "alpha\nbeta\n42\n"
        );
    }
}
