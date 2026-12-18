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
            "chant_e2e_imp_{}_{}_{}",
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
fn test_large_join_no_truncation() {
    let tmp = TempDirGuard::new("large_join");
    let chs = r#"mut items: [""]
remove "" from [items]
mut i: 1
repeat 250 times:
    add "entry-row-number-[i]-payload" to [items]
    i++
joined: join [items] with "\n"
wrapped: "HEADER\n[joined]\nFOOTER"
show "[wrapped]"
"#;

    let bin = compile_with_asan(chs, &tmp, "large_join");
    let out = run_asan_bin(&bin, &[]);
    assert!(
        out.status.success(),
        "large_join failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected ASan/UBSan stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.len() > 5 * 1024,
        "expected output > 5 KB, got {} bytes",
        stdout.len()
    );
    assert!(stdout.starts_with("HEADER\nentry-row-number-1-payload\n"));
    assert!(stdout.contains("entry-row-number-250-payload\nFOOTER\n"));
}

#[test]
fn test_capture_exec_special_chars() {
    let tmp = TempDirGuard::new("capture_exec");

    // 1. Tainted argument with spaces, single quote, double quote, and $VAR must pass `chant check`
    // and be passed literally without shell evaluation.
    let chs = r#"env "CHANT_SPECIAL_PAYLOAD" into [payload] or stop "missing payload"
capture exec ["printf", "%s", [payload]] into [captured] or stop "capture exec failed"
mut fallback_val: "kept"
capture exec ["sh", "-c", "exit 7"] into [fallback_val] or skip
mut block_hit: "no"
capture exec ["/nonexistent/chant_no_such_bin_xyz"] into [missing_out] or:
    block_hit = "yes"
show "CAP=[captured]|FB=[fallback_val]|BLK=[block_hit]"
"#;

    let chs_file = tmp.path.join("cap_exec.chs");
    fs::write(&chs_file, chs).expect("write cap_exec.chs");
    let check = Command::new(CHANT_BIN)
        .args(["check", chs_file.to_str().unwrap()])
        .output()
        .expect("run chant check");
    assert!(
        check.status.success(),
        "chant check failed on capture exec with tainted arg: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let bin = compile_with_asan(chs, &tmp, "cap_exec");
    let special = "hello 'single' \"double\" $HOME $(uname) `id`";
    let out = Command::new(&bin)
        .env("CHANT_SPECIAL_PAYLOAD", special)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .expect("run cap_exec_bin");
    assert!(
        out.status.success(),
        "cap_exec failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected ASan/UBSan stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("CAP={special}|FB=kept|BLK=yes")
    );

    // 2. Output of `capture exec` must be [TAINTED] and blocked by [E006] in shell `run`
    let taint_chs = r#"capture exec ["echo", "hi"] into [out] or stop "failed"
run "echo [out]" or stop "run failed"
"#;
    let taint_err = chant_core::compile_frontend(taint_chs).expect_err("expected E006");
    assert!(
        taint_err.iter().any(|d| d.code == "E006"),
        "expected E006 for tainted capture exec output in shell run, got: {taint_err:#?}"
    );
}

#[test]
fn test_cli_args_and_env_fallback() {
    let tmp = TempDirGuard::new("cli_args_env");
    let chs = r#"mut collected: [""]
remove "" from [collected]
mut i: 1
repeat 16 times:
    mut v: ""
    arg [i] into [v] or stop
    add [v] to [collected]
    i++
joined_loop: join [collected] with ","

mut each_list: [""]
remove "" from [each_list]
each a in [args]:
    add [a] to [each_list]
joined_each: join [each_list] with ","
total_args: count of [args]

mut x: "initial-value"
env "UNSET_VAR_XYZ_999" into [x] or skip
mut y: "default-arg"
arg 99 into [y] or skip

show "LOOP=[joined_loop]|EACH=[joined_each]|CNT=[total_args]|X=[x]|Y=[y]"
"#;

    let bin = compile_with_asan(chs, &tmp, "cli_args_env");
    let out = Command::new(&bin)
        .args(["alpha", "beta gamma", "delta"])
        .env_remove("UNSET_VAR_XYZ_999")
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .expect("run cli_args_env_bin");
    assert!(
        out.status.success(),
        "cli_args_env failed cleanly expected exit 0: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "expected empty stderr (no Error: Operation failed), got: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "LOOP=alpha,beta gamma,delta|EACH=alpha,beta gamma,delta|CNT=3|X=initial-value|Y=default-arg"
    );
}

#[test]
fn test_ansi_escape_and_interpolation() {
    let tmp = TempDirGuard::new("ansi_escape");
    let chs = r#"interpolated_var: "Chant-TUI"
banner: "\e[1;32m[OK]\e[0m \x1b[36m[interpolated_var]\x1b[0m [literal]"
cls: "\x1b[2J\x1b[H"
show "[banner]|[cls]"
"#;

    let chs_file = tmp.path.join("ansi.chs");
    fs::write(&chs_file, chs).expect("write ansi.chs");
    let check = Command::new(CHANT_BIN)
        .args(["check", chs_file.to_str().unwrap()])
        .output()
        .expect("run chant check on ansi.chs");
    assert!(
        check.status.success(),
        "chant check failed on ANSI escapes: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let bin = compile_with_asan(chs, &tmp, "ansi_escape");
    let out = run_asan_bin(&bin, &[]);
    assert!(
        out.status.success(),
        "ansi_escape failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());

    let expected = "\x1b[1;32m[OK]\x1b[0m \x1b[36mChant-TUI\x1b[0m [literal]|\x1b[2J\x1b[H\n";
    assert_eq!(out.stdout, expected.as_bytes());
}

#[test]
fn test_streaming_file_iteration() {
    let tmp = TempDirGuard::new("stream_file");
    let tsv_path = tmp.path.join("big_25k.tsv");

    // Generate 25,000 TSV rows + some blank rows
    let mut tsv_data = String::with_capacity(25_000 * 64);
    for idx in 1..=25_000 {
        if idx % 1000 == 0 {
            tsv_data.push_str("   \n");
        }
        let tag = if idx % 10 == 0 {
            "ERROR"
        } else if idx % 3 == 0 {
            "WARN"
        } else {
            "INFO"
        };
        tsv_data.push_str(&format!("row_{idx}\t{tag}\tpayload_value_{idx}\n"));
    }
    fs::write(&tsv_path, &tsv_data).expect("write 25k tsv");

    let stream_chs = r#"task find_first_error(p: TEXT) -> TEXT:
    each ln in file [p] or stop "open failed":
        if [ln] contains "ERROR":
            return [ln]
    return "none"

arg 1 into [path] or stop "missing path"
mut total: 0
mut errors: 0
mut warns: 0
each line in file [path] or stop "Gagal membuka file":
    t: trim [line]
    if [t] is empty:
        skip
    total += 1
    if [t] contains "ERROR":
        errors += 1
    if [t] contains "WARN":
        warns += 1

first_err: find_first_error([path])
show "Lines=[total]|Errors=[errors]|Warns=[warns]|First=[first_err]"
"#;

    let batch_chs = r#"arg 1 into [path] or stop "missing path"
read lines from [path] into [rows] or stop "Gagal membuka file"
mut total: 0
mut errors: 0
mut warns: 0
each row in [rows]:
    t: trim [row]
    if [t] is empty:
        skip
    total += 1
    if [t] contains "ERROR":
        errors += 1
    if [t] contains "WARN":
        warns += 1
show "Lines=[total]|Errors=[errors]|Warns=[warns]"
"#;

    let stream_bin = compile_with_asan(stream_chs, &tmp, "stream_file");
    let batch_bin = compile_with_asan(batch_chs, &tmp, "batch_file");

    let stream_out = run_asan_bin(&stream_bin, &[tsv_path.to_str().unwrap()]);
    let batch_out = run_asan_bin(&batch_bin, &[tsv_path.to_str().unwrap()]);

    assert!(
        stream_out.status.success(),
        "stream_file failed: {}",
        String::from_utf8_lossy(&stream_out.stderr)
    );
    assert!(
        stream_out.stderr.is_empty(),
        "ASan/UBSan reported leak or error in streaming file iteration: {}",
        String::from_utf8_lossy(&stream_out.stderr)
    );
    assert!(batch_out.status.success());

    let stream_s = String::from_utf8_lossy(&stream_out.stdout);
    let batch_s = String::from_utf8_lossy(&batch_out.stdout);
    assert!(
        stream_s.contains(batch_s.trim()),
        "streaming output ({stream_s}) did not match batch output ({batch_s})"
    );
    assert!(stream_s.contains("Lines=25000|Errors=2500|Warns=7500|First=row_10\tERROR\tpayload_value_10"));

    // Verify E004 (missing guard) and E005 (depth > 3) and E006 (tainted streamed line -> shell run)
    let missing_guard = "each line in file \"a.txt\":\n    show [line]\n";
    let errs_guard = chant_core::compile_frontend(missing_guard).expect_err("expected E004");
    assert!(errs_guard.iter().any(|d| d.code == "E004"));

    let tainted_stream = "each line in file \"a.txt\" or skip:\n    run \"echo [line]\" or skip\n";
    let errs_taint = chant_core::compile_frontend(tainted_stream).expect_err("expected E006");
    assert!(errs_taint.iter().any(|d| d.code == "E006"));

    let too_deep = "ok: true\nif [ok] is true:\n    if [ok] is true:\n        if [ok] is true:\n            each line in file \"a.txt\" or skip:\n                show [line]\n";
    let errs_depth = chant_core::compile_frontend(too_deep).expect_err("expected E005");
    assert!(errs_depth.iter().any(|d| d.code == "E005"));
}
