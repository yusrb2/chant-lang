use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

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
            "chant_e2e_p3_{}_{}_{}",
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

fn run_asan_bin(bin_path: &PathBuf, args: &[&str]) -> std::process::Output {
    Command::new(bin_path)
        .args(args)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .expect("execute compiled binary")
}

#[test]
fn test_escape_promotion_from_loop_scratch() {
    let tmp = TempDirGuard::new("escape_promo");
    let data_path = tmp.path.join("events_50k.tsv");

    let mut content = String::with_capacity(50_000 * 32);
    for i in 0..50_000 {
        let tag = match i {
            100 => "TARGET_A",
            25_000 => "TARGET_B",
            49_999 => "TARGET_FINAL",
            _ => "NOISE",
        };
        content.push_str(&format!("  row_{i}\t{tag}\tpayload_{i}_ok  \n"));
    }
    fs::write(&data_path, &content).expect("write 50k TSV");

    let chs = r#"arg 1 into [path] or stop "missing path"
mut last_match: ""
mut last_payload: ""
mut saved_rows: [""]
remove "" from [saved_rows]
mut saved_map: map of TEXT

each line in file [path] or stop "cannot read file":
    t: trim [line]
    skip if [t] is empty
    split [t] by "\t" into [id, tag, payload] or skip
    if [tag] is not "NOISE":
        last_match = [t]
        last_payload = [payload]
        add [t] to [saved_rows]
        set saved_map[[id]] = [payload]
    if [id] is "row_49999":
        break

show "last_match=[last_match]"
show "last_payload=[last_payload]"
calc count of [saved_rows] -> [n_saved]
show "saved_count=[n_saved]"
each item in [saved_rows]:
    show "saved=[item]"
get saved_map["row_25000"] or "MISSING" into [m25k]
show "map_25k=[m25k]"
"#;

    let (bin, c_src) = compile_with_asan(chs, &tmp, "escape_promo");
    assert!(
        c_src.contains("chant_arena_persist_dup("),
        "expected chant_arena_persist_dup in generated C"
    );
    assert!(
        c_src.contains("chant_arena_reset("),
        "expected chant_arena_reset in generated C"
    );

    let out = run_asan_bin(&bin, &[data_path.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "escape_promo failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected ASan/UBSan stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("last_match=row_49999\tTARGET_FINAL\tpayload_49999_ok\n"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("last_payload=payload_49999_ok\n"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("saved_count=3\n"), "stdout: {stdout}");
    assert!(
        stdout.contains("saved=row_100\tTARGET_A\tpayload_100_ok\n"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("saved=row_25000\tTARGET_B\tpayload_25000_ok\n"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("saved=row_49999\tTARGET_FINAL\tpayload_49999_ok\n"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("map_25k=payload_25000_ok\n"), "stdout: {stdout}");
}

#[test]
fn test_flat_guards_and_short_circuit() {
    let tmp = TempDirGuard::new("flat_guards_sc");

    let chs = r##"task probe(tag: TEXT) -> FLAG:
    show "PROBE:[tag]"
    return true

arg 1 into [mode] or stop "Argumen hilang"
stop "Argumen tidak valid" if [mode] is empty

n: 500
stop "File terlalu besar" if [n] > 100000

# Short-circuit: RHS `probe(...)` MUST NOT execute when LHS fails `and` or succeeds `or`.
flag_f: false
if [flag_f] is true and probe("AND_SKIPPED") is true:
    show "unreachable_and"

flag_t: true
if [flag_t] is true or probe("OR_SKIPPED") is true:
    show "or_ok"

if [flag_t] is true and probe("AND_HIT") is true:
    show "and_ok"

lines: ["", "#ignored", "skip_IGNORE_row", "app.log", "keep.txt"]
each raw in [lines]:
    t: trim [raw]
    skip if [t] is empty or [t] starts with "#"
    if [t] is not empty and [t] does not start with "#" and [t] does not contain "IGNORE":
        if [t] ends with ".log":
            show "log:[t]"
        else:
            show "other:[t]"
        break if [t] is "keep.txt"
"##;

    let (bin, c_src) = compile_with_asan(chs, &tmp, "flat_guards_sc");
    assert!(
        c_src.contains("chant_ends_with_lit("),
        "expected compile-time length fast-path chant_ends_with_lit in C"
    );
    assert!(
        c_src.contains("memcmp("),
        "expected compile-time memcmp fast-path in C"
    );

    let out = run_asan_bin(&bin, &["ok"]);
    assert!(
        out.status.success(),
        "flat_guards_sc failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("PROBE:AND_SKIPPED"), "and did not short-circuit: {stdout}");
    assert!(!stdout.contains("PROBE:OR_SKIPPED"), "or did not short-circuit: {stdout}");
    assert!(stdout.contains("PROBE:AND_HIT\n"), "stdout: {stdout}");
    assert!(stdout.contains("or_ok\n"), "stdout: {stdout}");
    assert!(stdout.contains("and_ok\n"), "stdout: {stdout}");
    assert!(stdout.contains("log:app.log\n"), "stdout: {stdout}");
    assert!(stdout.contains("other:keep.txt\n"), "stdout: {stdout}");

    // Triggering `stop "..." if <cond>` must exit non-zero with the stop message.
    let fail_out = run_asan_bin(&bin, &[""]);
    assert!(!fail_out.status.success());
    assert!(
        String::from_utf8_lossy(&fail_out.stderr).contains("Argumen tidak valid"),
        "stderr: {}",
        String::from_utf8_lossy(&fail_out.stderr)
    );
}

#[test]
fn test_regex_loop_no_leak() {
    let tmp = TempDirGuard::new("regex_loop");
    let chs = r#"arg 1 into [dyn_pat] or stop "missing dyn pattern"
mut lit_hits: 0
mut dyn_hits: 0
mut i: 0
repeat 10000 times:
    line: "2026-12-17 item=[i] status=OK"
    if [line] matches "^[0-9]{4}-[0-9]{2}-[0-9]{2} item=[0-9]+":
        lit_hits += 1
    if [line] matches [dyn_pat]:
        dyn_hits += 1
    i++
show "lit=[lit_hits] dyn=[dyn_hits]"
"#;

    let (bin, c_src) = compile_with_asan(chs, &tmp, "regex_loop");
    assert!(c_src.contains("_chant_re_cache["), "expected static regex cache");
    assert!(c_src.contains("regfree(&re);"), "expected regfree for dynamic regex");

    let out = run_asan_bin(&bin, &["status=(OK|WARN)$"]);
    assert!(
        out.status.success(),
        "regex_loop failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected ASan/UBSan leak or error: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "lit=10000 dyn=10000\n");
}

#[test]
fn test_security_invariants_preserved() {
    // [E002] Immutability by default.
    let e002 = chant_core::compile_frontend("name: \"chant\"\nname = \"other\"\n").unwrap_err();
    assert!(e002.iter().any(|d| d.code == "E002"), "expected E002: {e002:#?}");

    // [E005] Complexity depth limit max 3.
    let e005 = chant_core::compile_frontend(
        "a: true\nif [a] is true:\n    if [a] is true:\n        if [a] is true:\n            if [a] is true:\n                show \"deep\"\n",
    )
    .unwrap_err();
    assert!(e005.iter().any(|d| d.code == "E005"), "expected E005: {e005:#?}");

    // [E006] Taint shield into `run "..."` and `capture text from "..."`.
    let e006_run = chant_core::compile_frontend(
        "ask \"cmd:\" -> [u] or stop \"e\"\nrun \"echo [u]\" or stop \"e\"\n",
    )
    .unwrap_err();
    assert!(
        e006_run.iter().any(|d| d.code == "E006"),
        "expected E006 on run: {e006_run:#?}"
    );

    let e006_cap = chant_core::compile_frontend(
        "read text from \"in.txt\" into [u] or stop \"e\"\ncapture text from \"grep [u]\" into [out] or stop \"e\"\n",
    )
    .unwrap_err();
    assert!(
        e006_cap.iter().any(|d| d.code == "E006"),
        "expected E006 on capture: {e006_cap:#?}"
    );
}
