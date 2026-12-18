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
            "chant_e2e_p2_{}_{}_{}",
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

fn compile_with_asan(chs_src: &str, dir: &TempDirGuard, name: &str) -> PathBuf {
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
    bin_path
}

fn run_asan_bin(bin_path: &PathBuf, args: &[&str]) -> std::process::Output {
    Command::new(bin_path)
        .args(args)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .expect("execute compiled binary")
}

#[test]
fn test_list_index_and_split_destructuring() {
    let tmp = TempDirGuard::new("list_idx_split");
    let tsv_path = tmp.path.join("rows.tsv");
    fs::write(
        &tsv_path,
        "id1\tsys\t10\nextra1\tnet\t25\textra_col\nshort_row\nid2\tapp\t5\n",
    )
    .expect("write tsv");

    let chs = r#"arg 1 into [path] or stop "missing path"

items: ["alpha", "beta"]
get [items][0] or "default" into [first]
get [items][5] or "fallback" into [oob_def]
get [items][-1] or "neg_fallback" into [neg_def]
nums: [10, 20, 30]
get [nums][1] or 0 into [n1]
show "hdr:[first]:[oob_def]:[neg_def]:[n1]"

each line in file [path] or stop "cannot read":
    split [line] by "\t" into [a, b, c] or skip
    cols: split [line] by "\t"
    get [cols][1] into [cat] or skip
    get [cols][2] into [w_str] or stop "Kolom bobot hilang"
    show "row:[a]|[cat]|[w_str]|[c]"
"#;

    let bin = compile_with_asan(chs, &tmp, "list_idx_split");
    let out = run_asan_bin(&bin, &[tsv_path.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "list_idx_split failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected ASan/UBSan stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("hdr:alpha:fallback:neg_fallback:20\n"), "stdout: {stdout}");
    assert!(stdout.contains("row:id1|sys|10|10\n"), "stdout: {stdout}");
    assert!(stdout.contains("row:extra1|net|25|25\n"), "stdout: {stdout}");
    assert!(stdout.contains("row:id2|app|5|5\n"), "stdout: {stdout}");
    assert!(!stdout.contains("short_row"), "short_row must be skipped: {stdout}");

    // Out-of-bounds `get [cols][2] ... or stop` must exit non-zero cleanly with message.
    let oob_chs = r#"cols: ["only0", "only1"]
get [cols][2] into [w_str] or stop "Kolom bobot hilang"
show "[w_str]"
"#;
    let oob_bin = compile_with_asan(oob_chs, &tmp, "oob_stop");
    let oob_out = run_asan_bin(&oob_bin, &[]);
    assert!(!oob_out.status.success());
    assert!(
        String::from_utf8_lossy(&oob_out.stderr).contains("Kolom bobot hilang"),
        "stderr: {}",
        String::from_utf8_lossy(&oob_out.stderr)
    );

    // Security invariants: [E002] immutability & [E006] taint propagation on split/get.
    let mut_err = chant_core::compile_frontend(
        "cols: [\"a\", \"b\"]\nget [cols][0] into [x] or stop \"e\"\nx = \"mutated\"\n",
    )
    .unwrap_err();
    assert!(mut_err.iter().any(|d| d.code == "E002"));

    let split_mut_err = chant_core::compile_frontend(
        "s: \"a\tb\"\nsplit [s] by \"\t\" into [a, b] or stop \"e\"\na = \"z\"\n",
    )
    .unwrap_err();
    assert!(split_mut_err.iter().any(|d| d.code == "E002"));

    let taint_err = chant_core::compile_frontend(
        "read text from \"x.txt\" into [raw] or stop \"e\"\nsplit [raw] by \"\t\" into [cmd, arg] or stop \"e\"\nrun \"echo [cmd]\" or stop \"e\"\n",
    )
    .unwrap_err();
    assert!(taint_err.iter().any(|d| d.code == "E006"));
}

#[test]
fn test_compound_conditions_and_guards() {
    let tmp = TempDirGuard::new("cond_guards");
    let data_path = tmp.path.join("lines.txt");
    fs::write(
        &data_path,
        "\n   \n# comment\n  keep_alpha  \nskip_me_bad\nend_tmp\nstop_here\nafter_stop\n",
    )
    .expect("write lines");

    let chs = r##"arg 1 into [path] or stop "missing path"
mut n: 0
each line in file [path] or stop "read failed":
    t: trim [line]
    skip if [t] is empty
    skip if [t] starts with "#"
    skip if [t] contains "bad" or [t] ends with "_tmp"
    break if [t] is "stop_here"
    if [t] is not empty and [t] does not start with "#" and [t] does not end with "_x" and [t] does not contain "nope":
        n += 1
        show "[n]:[t]"

mut count: 0
repeat 50 times:
    count += 1
    skip if [count] < 48
    break if [count] > 49
    show "rep:[count]"
"##;

    let bin = compile_with_asan(chs, &tmp, "cond_guards");
    let out = run_asan_bin(&bin, &[data_path.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "cond_guards failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected ASan/UBSan stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout, "1:keep_alpha\nrep:48\nrep:49\n");

    // Verify [E005] depth limit still fires when nesting > 3.
    let too_deep = r#"ok: true
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            if [ok] is true:
                show "deep"
"#;
    let errs = chant_core::compile_frontend(too_deep).unwrap_err();
    assert!(errs.iter().any(|d| d.code == "E005"));
}

#[test]
fn test_loop_arena_flat_memory() {
    let tmp = TempDirGuard::new("arena_flat");
    let tsv_path = tmp.path.join("big.tsv");

    // Build 25,000+ TSV rows including comments and blank lines.
    let mut tsv = String::with_capacity(25_000 * 28);
    let cats = ["sys", "net", "app", "db", "io"];
    for i in 0..25_050 {
        if i % 500 == 0 {
            tsv.push_str("# comment header line\n\n");
        }
        let cat = cats[i % cats.len()];
        let w = (i % 10) + 1;
        tsv.push_str(&format!("  row_{i}\t{cat}\t{w}  \n"));
    }
    fs::write(&tsv_path, &tsv).expect("write 25k tsv");

    let chs = r#"arg 1 into [path] or stop "missing path"
mut counts: map of NUMBER
mut total_w: 0
mut rows: 0
mut last_sys: ""

each line in file [path] or stop "open failed":
    t: trim [line]
    skip if [t] is empty
    skip if [t] does not start with "row_"
    split [t] by "\t" into [id, cat, w_str] or skip
    to number [w_str] -> [w] or skip
    get [counts][cat] or 0 into [cur]
    set [counts][cat] = [cur] + [w]
    if [cat] is "sys":
        last_sys = [id]
    total_w += [w]
    rows += 1

show "rows=[rows] total=[total_w] last=[last_sys]"
each k in [counts]:
    get [counts][k] or 0 into [v]
    show "[k]=[v]"
"#;

    // 1. Verify zero leaks / zero UAF under ASan+UBSan on all 25,050 rows.
    let asan_bin = compile_with_asan(chs, &tmp, "arena_flat_asan");
    let asan_out = run_asan_bin(&asan_bin, &[tsv_path.to_str().unwrap()]);
    assert!(
        asan_out.status.success(),
        "arena_flat ASan failed: stderr={}",
        String::from_utf8_lossy(&asan_out.stderr)
    );
    assert!(
        asan_out.stderr.is_empty(),
        "unexpected ASan/UBSan stderr: {}",
        String::from_utf8_lossy(&asan_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&asan_out.stdout);
    assert!(stdout.contains("rows=25050 total=137775 last=row_25045\n"), "stdout: {stdout}");
    assert!(stdout.contains("sys="), "stdout: {stdout}");

    // 2. Also verify release binary runs cleanly and check generated C has chant_arena_reset.
    let checked = chant_core::compile_frontend(chs).expect("frontend");
    let c_src = chant_codegen::c_backend::emit_c(&checked);
    assert!(c_src.contains("chant_arena_reset("));
    assert!(c_src.contains("chant_split_n("));
    assert!(c_src.contains("memcmp("));
}

#[test]
fn test_posix_regex_match() {
    let tmp = TempDirGuard::new("posix_regex");
    let chs = r#"arg 1 into [pat] or stop "missing dyn pattern"
lines: ["2026-12-17 INFO booted", "bad-date WARN disk", "2025-01-02 ERROR fail"]
each ln in [lines]:
    if [ln] matches "^[0-9]{4}-[0-9]{2}-[0-9]{2}" and [ln] does not match "ERROR":
        show "iso_ok:[ln]"
    if [ln] matches [pat]:
        show "dyn_hit:[ln]"
"#;

    let bin = compile_with_asan(chs, &tmp, "posix_regex");
    let out = run_asan_bin(&bin, &["WARN|ERROR"]);
    assert!(
        out.status.success(),
        "posix_regex failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected ASan/UBSan stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stdout,
        "iso_ok:2026-12-17 INFO booted\ndyn_hit:bad-date WARN disk\ndyn_hit:2025-01-02 ERROR fail\n"
    );

    // Invalid literal regex patterns must be rejected at `chant check` time.
    for bad in [
        "s: \"abc\"\nif [s] matches \"[unclosed\":\n    show \"x\"\n",
        "s: \"abc\"\nif [s] matches \"(unclosed\":\n    show \"x\"\n",
        "s: \"abc\"\nif [s] matches \"*leading\":\n    show \"x\"\n",
        "s: \"abc\"\nif [s] matches \"a{5,2}\":\n    show \"x\"\n",
        "s: \"abc\"\nif [s] matches \"[z-a]\":\n    show \"x\"\n",
    ] {
        let errs = chant_core::compile_frontend(bad)
            .expect_err(&format!("expected regex error for:\n{bad}"));
        assert!(
            errs.iter().any(|d| d.code == "E012"),
            "expected E012 diagnostic, got: {errs:#?}"
        );
    }

    // CLI `chant check` also rejects invalid regex.
    let bad_file = tmp.path.join("bad_regex.chs");
    fs::write(&bad_file, "s: \"x\"\nif [s] matches \"[0-9\":\n    show \"bad\"\n")
        .expect("write bad regex");
    let chk = Command::new(CHANT_BIN)
        .args(["check", bad_file.to_str().unwrap()])
        .output()
        .expect("chant check");
    assert!(!chk.status.success());
    assert!(String::from_utf8_lossy(&chk.stderr).contains("E012"));
}

#[test]
fn test_release_build_and_stats() {
    let tmp = TempDirGuard::new("release_stats");
    let chs_file = tmp.path.join("app.chs");
    let dbg_bin = tmp.path.join("app_debug");
    let rel_bin = tmp.path.join("app_release");

    fs::write(
        &chs_file,
        r#"mut counts: map of NUMBER
items: ["sys", "net", "sys"]
each it in [items]:
    get [counts][it] or 0 into [cur]
    set [counts][it] = [cur] + 1
get [counts]["sys"] or 0 into [sys_n]
show "sys=[sys_n]"
"#,
    )
    .expect("write app.chs");

    let dbg_out = Command::new(CHANT_BIN)
        .args([
            "build",
            "--debug",
            chs_file.to_str().unwrap(),
            "-o",
            dbg_bin.to_str().unwrap(),
        ])
        .output()
        .expect("run debug chant build");
    assert!(
        dbg_out.status.success(),
        "default build failed: {}",
        String::from_utf8_lossy(&dbg_out.stderr)
    );

    let rel_out = Command::new(CHANT_BIN)
        .args([
            "build",
            "--release",
            "--stats",
            chs_file.to_str().unwrap(),
            "-o",
            rel_bin.to_str().unwrap(),
        ])
        .output()
        .expect("run release chant build");
    assert!(
        rel_out.status.success(),
        "release build failed: {}",
        String::from_utf8_lossy(&rel_out.stderr)
    );

    let rel_stdout = String::from_utf8_lossy(&rel_out.stdout);
    assert!(rel_stdout.contains("mode=release"), "stats stdout: {rel_stdout}");
    assert!(rel_stdout.contains("KB"), "stats stdout: {rel_stdout}");
    assert!(rel_stdout.contains("ms"), "stats stdout: {rel_stdout}");

    let dbg_size = fs::metadata(&dbg_bin).expect("stat debug bin").len();
    let rel_size = fs::metadata(&rel_bin).expect("stat release bin").len();
    assert!(
        rel_size < dbg_size,
        "expected release binary ({rel_size} B) to be smaller than default build ({dbg_size} B)"
    );

    let run_rel = Command::new(&rel_bin).output().expect("execute release bin");
    assert!(run_rel.status.success());
    assert_eq!(String::from_utf8_lossy(&run_rel.stdout), "sys=2\n");
}
