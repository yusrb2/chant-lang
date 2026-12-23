use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CHANT_BIN: &str = env!("CARGO_BIN_EXE_chant");
const MAX_BINARY_BYTES: u64 = 20 * 1024;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let dir = PathBuf::from(format!(
            "/tmp/chant_e2e_{}_{}",
            std::process::id(),
            label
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

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

fn build_example(chs_path: &Path, out_bin: &Path) {
    let out = Command::new(CHANT_BIN)
        .arg("build")
        .arg(chs_path)
        .arg("-o")
        .arg(out_bin)
        .output()
        .expect("run chant build");

    assert!(
        out.status.success(),
        "chant build failed for {}: stdout={} stderr={}",
        chs_path.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let size = fs::metadata(out_bin).expect("stat built binary").len();
    assert!(
        size < MAX_BINARY_BYTES,
        "binary {} size ({size} bytes) exceeded {MAX_BINARY_BYTES} bytes",
        out_bin.display()
    );
}

#[test]
fn e2e_hello_valid_and_invalid_stdin() {
    let tmp = TempDirGuard::new("hello");
    let bin = tmp.path.join("hello_bin");
    let src = repo_root().join("examples/hello.chs");
    build_example(&src, &bin);

    // Valid input
    let mut child = Command::new(&bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn hello_bin");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(b"Budi\n25\n")
        .expect("write stdin");
    let ok_out = child.wait_with_output().expect("wait hello_bin");
    assert!(ok_out.status.success(), "expected exit 0 on valid input");
    assert!(ok_out.stderr.is_empty(), "unexpected stderr");
    let stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(stdout.contains("Access granted for Budi on Chant!"));
    assert!(stdout.contains("Age: 25, Score: 31, Tags: [fast, tiny, safe]"));

    // Invalid non-numeric age triggers `or stop` guard
    let mut bad_child = Command::new(&bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn hello_bin invalid");
    bad_child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(b"Budi\nabc\n")
        .expect("write invalid stdin");
    let bad_out = bad_child.wait_with_output().expect("wait invalid");
    assert_eq!(bad_out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&bad_out.stderr);
    assert!(stderr.contains("Error: Age must be a valid number"));
}

#[test]
fn e2e_list_ops() {
    let tmp = TempDirGuard::new("list_ops");
    let bin = tmp.path.join("list_ops_bin");
    let src = repo_root().join("examples/list_ops.chs");
    build_example(&src, &bin);

    let out = Command::new(&bin).output().expect("run list_ops_bin");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Active tasks (3): [lex, check, codegen]"));
    assert!(stdout.contains(" -> Running stage: lex"));
    assert!(stdout.contains(" -> Running stage: codegen"));
    assert!(!stdout.contains(" -> Running stage: check"));
    assert!(stdout.contains("Score: 10"));
    assert!(stdout.contains("Score: 42"));
    assert!(!stdout.contains("Score: 99"));
}

#[test]
fn e2e_file_and_capture() {
    let tmp = TempDirGuard::new("file_and_capture");
    let bin = tmp.path.join("file_cap_bin");
    let src = repo_root().join("examples/file_and_capture.chs");
    build_example(&src, &bin);

    let out = Command::new(&bin).output().expect("run file_cap_bin");
    let _ = fs::remove_file("/tmp/chant_v03_demo.txt");

    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("File bytes captured cleanly."));
    assert!(stdout.contains("Read 3 line(s) from /tmp/chant_v03_demo.txt:"));
    assert!(stdout.contains(" - alpha"));
    assert!(stdout.contains(" - beta"));
    assert!(stdout.contains(" - gamma"));
    assert!(stdout.contains(" * captured: one"));
    assert!(stdout.contains(" * captured: two"));
}

#[test]
fn e2e_log_filter() {
    let tmp = TempDirGuard::new("log_filter");
    let bin = tmp.path.join("log_filter_bin");
    let src = repo_root().join("examples/log_filter.chs");
    build_example(&src, &bin);

    let sample_log = tmp.path.join("app.log");
    fs::write(
        &sample_log,
        "# ignored comment\nINFO ok\n  ERROR disk full  \n\nERROR timeout\n",
    )
    .expect("write sample log");

    let out = Command::new(&bin)
        .arg(&sample_log)
        .arg("ERROR")
        .output()
        .expect("run log_filter_bin");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Matched 2 line(s) containing 'ERROR':"));
    assert!(stdout.contains("  ERROR disk full"));
    assert!(stdout.contains("  ERROR timeout"));

    // Missing args triggers `arg` guard
    let fail = Command::new(&bin).output().expect("run without args");
    assert_eq!(fail.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&fail.stderr).contains("Error: Usage: log_filter"));
}

#[test]
fn e2e_safe_exec_env_exists_prevents_shell_injection() {
    let tmp = TempDirGuard::new("safe_exec");
    let chs = tmp.path.join("safe_exec_test.chs");
    let bin = tmp.path.join("safe_exec_bin");

    let script = r#"env "CHANT_TEST_FILE" into [target] or stop "CHANT_TEST_FILE missing"
if [target] does not exist:
    run exec ["touch", [target]] or stop "Touch failed"
if [target] exists:
    show "SAFE_EXEC_OK"
"#;
    fs::write(&chs, script).expect("write safe_exec_test.chs");
    build_example(&chs, &bin);

    // Shell metacharacters must be treated literally by execvp, NEVER executed by a shell.
    let metachar_name = "evil; touch pwned.txt";
    let ok = Command::new(&bin)
        .current_dir(&tmp.path)
        .env("CHANT_TEST_FILE", metachar_name)
        .output()
        .expect("run safe_exec_bin");

    assert!(
        ok.status.success(),
        "expected exit 0, stderr={}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(String::from_utf8_lossy(&ok.stdout).contains("SAFE_EXEC_OK"));
    assert!(
        tmp.path.join(metachar_name).exists(),
        "literal file with metacharacters should have been created"
    );
    assert!(
        !tmp.path.join("pwned.txt").exists(),
        "shell injection occurred: pwned.txt must NOT exist"
    );

    // Missing env var triggers `or stop` guard
    let missing = Command::new(&bin)
        .current_dir(&tmp.path)
        .env_remove("CHANT_TEST_FILE")
        .output()
        .expect("run without env var");
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Error: CHANT_TEST_FILE missing"));
}

#[test]
fn e2e_run_cache_hit_and_miss() {
    let tmp = TempDirGuard::new("run_cache");
    let src = repo_root().join("examples/list_ops.chs");

    let first = Command::new(CHANT_BIN)
        .arg("run")
        .arg(&src)
        .arg("--verbose")
        .env("XDG_CACHE_HOME", &tmp.path)
        .output()
        .expect("first chant run");
    assert!(first.status.success());
    let first_err = String::from_utf8_lossy(&first.stderr);
    assert!(
        first_err.contains("cache miss"),
        "expected cache miss on first run, got: {first_err}"
    );

    let second = Command::new(CHANT_BIN)
        .arg("run")
        .arg(&src)
        .arg("--verbose")
        .env("XDG_CACHE_HOME", &tmp.path)
        .output()
        .expect("second chant run");
    assert!(second.status.success());
    let second_err = String::from_utf8_lossy(&second.stderr);
    assert!(
        second_err.contains("cache hit"),
        "expected cache hit on second run, got: {second_err}"
    );
    assert_eq!(first.stdout, second.stdout);
}

#[test]
fn e2e_build_static() {
    let tmp = TempDirGuard::new("build_static");
    let src = repo_root().join("examples/list_ops.chs");
    let out_bin = tmp.path.join("list_ops_static");

    let build = Command::new(CHANT_BIN)
        .arg("build")
        .arg(&src)
        .arg("--static")
        .arg("-o")
        .arg(&out_bin)
        .output()
        .expect("run chant build --static");
    assert!(
        build.status.success(),
        "static build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(String::from_utf8_lossy(&build.stdout).contains("Built static"));

    let run = Command::new(&out_bin).output().expect("run static binary");
    assert!(run.status.success());
    assert!(String::from_utf8_lossy(&run.stdout).contains("Active tasks (3): [lex, check, codegen]"));
}

#[test]
fn e2e_lsp_stdio_diagnostics() {
    fn frame(body: &str) -> String {
        format!("Content-Length: {}\r\n\r\n{}", body.len(), body)
    }

    let mut child = Command::new(CHANT_BIN)
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn chant lsp");

    let mut payload = String::new();
    payload.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    ));
    payload.push_str(&frame(
        r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///tmp/test.chs","text":"x: 1\nx++\n"}}}"#,
    ));
    payload.push_str(&frame(
        r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///tmp/test.chs"},"contentChanges":[{"text":"mut x: 1\nx++\n"}]}}"#,
    ));
    payload.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#,
    ));
    payload.push_str(&frame(r#"{"jsonrpc":"2.0","method":"exit"}"#));

    child
        .stdin
        .as_mut()
        .expect("lsp stdin")
        .write_all(payload.as_bytes())
        .expect("write lsp frames");

    let out = child.wait_with_output().expect("wait chant lsp");
    assert!(out.status.success(), "chant lsp exited non-zero");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"chant-lsp\""));
    assert!(stdout.contains("\"code\":\"E002\""));
    assert!(stdout.contains("\"diagnostics\":[]"));
}

#[test]
fn e2e_ir_opt_demo() {
    let tmp = TempDirGuard::new("ir_opt_demo");
    let bin = tmp.path.join("ir_opt_bin");
    let src = repo_root().join("examples/ir_opt_demo.chs");
    build_example(&src, &bin);

    let out = Command::new(&bin).output().expect("run ir_opt_bin");
    assert!(out.status.success(), "ir_opt_bin exited non-zero");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Chant IR: 62"));
    assert!(stdout.contains("Runtime identities: 15, 15, 0"));
    assert!(!stdout.contains("DEAD DEBUG TRACE"));
}

#[test]
fn e2e_peek_ir_raw_vs_optimized() {
    let src = repo_root().join("examples/ir_opt_demo.chs");

    let raw = Command::new(CHANT_BIN)
        .args(["peek", &src.to_string_lossy(), "--to", "ir", "--raw"])
        .output()
        .expect("run chant peek --to ir --raw");
    assert!(raw.status.success());
    let raw_out = String::from_utf8_lossy(&raw.stdout);
    assert!(raw_out.contains("# Chant IR (raw, unoptimized)"));
    assert!(raw_out.contains("unused_secret"));
    assert!(raw_out.contains("DEAD DEBUG TRACE"));

    let opt = Command::new(CHANT_BIN)
        .args(["peek", &src.to_string_lossy(), "--to", "ir"])
        .output()
        .expect("run chant peek --to ir");
    assert!(opt.status.success());
    let opt_out = String::from_utf8_lossy(&opt.stdout);
    assert!(opt_out.contains("# Chant IR (folded:"));
    assert!(!opt_out.contains("folded: 0 constants"));
    assert!(!opt_out.contains("eliminated: 0 dead instructions"));
    assert!(!opt_out.contains("unused_secret"));
    assert!(!opt_out.contains("DEAD DEBUG TRACE"));
    assert!(opt_out.contains("\"Chant IR: 62\""));
}

#[test]
fn e2e_chant_arena_asan_ubsan_zero_leaks() {
    let tmp = TempDirGuard::new("asan_arena");

    // Create a multi-line file with >120 lines plus a line >4100 bytes without trailing newline
    let data_file = tmp.path.join("rows.txt");
    let mut file_body = String::new();
    for i in 0..120 {
        file_body.push_str(&format!("row-{i}\n"));
    }
    file_body.push_str(&"A".repeat(4200));
    fs::write(&data_file, &file_body).expect("write rows.txt");

    // 1. Normal workload spanning multiple list growths, remove, read lines, and CLI args
    let chs_normal = format!(
        "mut tags: [\"alpha\", \"beta\", \"gamma\"]\n\
         add \"delta\" to [tags]\n\
         remove \"beta\" from [tags]\n\
         mut nums: [1, 2]\n\
         add 3 to [nums]\n\
         remove 2 from [nums]\n\
         mut flags: [true]\n\
         add false to [flags]\n\
         read lines from \"{}\" into [rows] or stop \"read failed\"\n\
         calc count of [rows] -> [row_count]\n\
         each a in args:\n    add [a] to [tags]\n\
         calc count of [tags] -> [tag_count]\n\
         show \"rows=[row_count], tags=[tag_count]\"\n",
        data_file.display()
    );

    let checked = chant_core::compile_frontend(&chs_normal).expect("frontend ok");
    let c_src = chant_codegen::c_backend::emit_c(&checked);
    let c_path = tmp.path.join("arena_normal.c");
    let bin_path = tmp.path.join("arena_normal_bin");
    fs::write(&c_path, &c_src).expect("write arena_normal.c");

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
        .expect("run gcc asan");
    assert!(
        cc.status.success(),
        "ASan compile failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&bin_path)
        .args(["x", "y"])
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .expect("run arena_normal_bin");
    assert!(
        run.status.success(),
        "ASan normal run failed: stderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(
        run.stderr.is_empty(),
        "expected clean ASan/UBSan stderr, got: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("rows=121, tags=5"));

    // 2. Early-exit `or stop` after arena allocations must trigger atexit(chant_arena_destroy) with 0 leaks
    let missing_file = tmp.path.join("does_not_exist.txt");
    let chs_early = format!(
        "mut items: [\"one\", \"two\", \"three\"]\n\
         add \"four\" to [items]\n\
         read lines from \"{}\" into [rows] or stop \"Read aborted cleanly\"\n\
         read text from \"{}\" into [text_out] or stop \"Missing text file\"\n",
        data_file.display(),
        missing_file.display()
    );

    let checked_early = chant_core::compile_frontend(&chs_early).expect("early frontend ok");
    let c_early = chant_codegen::c_backend::emit_c(&checked_early);
    let c_early_path = tmp.path.join("arena_early.c");
    let bin_early_path = tmp.path.join("arena_early_bin");
    fs::write(&c_early_path, &c_early).expect("write arena_early.c");

    let cc_early = Command::new("gcc")
        .args([
            "-std=c99",
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .arg(&c_early_path)
        .arg("-o")
        .arg(&bin_early_path)
        .output()
        .expect("run gcc asan early");
    assert!(
        cc_early.status.success(),
        "ASan early compile failed: {}",
        String::from_utf8_lossy(&cc_early.stderr)
    );

    let run_early = Command::new(&bin_early_path)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .expect("run arena_early_bin");
    assert!(!run_early.status.success(), "expected exit 1 on or stop");
    let early_err = String::from_utf8_lossy(&run_early.stderr);
    assert!(early_err.contains("Error: Missing text file"));
    assert!(
        !early_err.contains("LeakSanitizer") && !early_err.contains("AddressSanitizer") && !early_err.contains("runtime error:"),
        "sanitizer detected issue on early exit: {early_err}"
    );
}

#[test]
fn e2e_tool_sysinfo() {
    let tmp = TempDirGuard::new("tool_sysinfo");
    let bin = tmp.path.join("sysinfo");
    let src = repo_root().join("examples/tools/sysinfo.chs");
    build_example(&src, &bin);

    let out = Command::new(&bin).output().expect("run sysinfo");
    assert!(out.status.success(), "sysinfo exited non-zero");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("=== Chant System Info ==="));
    assert!(stdout.contains("Loadavg:"));
    assert!(stdout.contains("MemTotal:"));
}

#[test]
fn e2e_tool_log_audit() {
    let tmp = TempDirGuard::new("tool_log_audit");
    let bin = tmp.path.join("log_audit");
    let src = repo_root().join("examples/tools/log_audit.chs");
    build_example(&src, &bin);

    let log_file = tmp.path.join("app.log");
    let report_file = tmp.path.join("report.txt");
    fs::write(
        &log_file,
        "2026-12-14 INFO startup complete\n\n2026-12-14 WARN cache miss\n2026-12-14 ERROR disk timeout\n2026-12-14 INFO healthy\n",
    )
    .expect("write app.log");

    let out = Command::new(&bin)
        .args([&log_file, &report_file])
        .output()
        .expect("run log_audit");
    assert!(
        out.status.success(),
        "log_audit failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("4 lines, 1 errors, 1 warnings"));

    let report = fs::read_to_string(&report_file).expect("read report");
    assert!(report.contains("Lines: 4 | Errors: 1 | Warnings: 1"));
    assert!(report.contains("WRN: 2026-12-14 WARN cache miss"));
    assert!(report.contains("ERR: 2026-12-14 ERROR disk timeout"));
}

#[test]
fn e2e_tool_safe_backup() {
    let tmp = TempDirGuard::new("tool_safe_backup");
    let bin = tmp.path.join("safe_backup");
    let src = repo_root().join("examples/tools/safe_backup.chs");
    build_example(&src, &bin);

    let tricky_name = "data; echo pwned.txt";
    let src_file = tmp.path.join(tricky_name);
    let marker = tmp.path.join("pwned.txt");
    let dest_dir = tmp.path.join("backups/nested");
    fs::write(&src_file, "snapshot=ok\n").expect("write tricky source file");

    let out = Command::new(&bin)
        .args([&src_file, &dest_dir])
        .output()
        .expect("run safe_backup");
    assert!(
        out.status.success(),
        "safe_backup failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!marker.exists(), "shell injection should be impossible");
    let copied = dest_dir.join(tricky_name);
    assert_eq!(fs::read_to_string(&copied).expect("read backed-up file"), "snapshot=ok\n");
}

#[test]
fn e2e_map_and_extract_log_aggregation() {
    let tmp = TempDirGuard::new("map_extract");
    let log_file = tmp.path.join("traffic.log");
    fs::write(
        &log_file,
        "2026-12-14 INFO IP=10.0.0.1 status=200\n\
         2026-12-14 WARN IP=10.0.0.2 status=429\n\
         malformed line without kv fields\n\
         2026-12-14 ERROR IP=10.0.0.1 status=500\n\
         2026-12-14 INFO IP=10.0.0.1 status=200\n",
    )
    .expect("write traffic.log");

    let chs_file = tmp.path.join("agg.chs");
    let out_bin = tmp.path.join("agg_bin");
    fs::write(
        &chs_file,
        "arg 1 into [log_path] or stop \"missing path\"
read lines from [log_path] into [rows] or stop \"read error\"
mut ip_counts = map of NUMBER
mut meta = map of TEXT
set meta[\"source\"] = \"traffic\"
each row in [rows]:
    extract \"IP={ip} status={code}\" from [row] into [fields] or:
        skip
    get fields[\"ip\"] or \"unknown\" into [ip]
    get ip_counts[[ip]] or 0 into [cur]
    calc [cur] + 1 -> [next_n]
    set ip_counts[[ip]] = [next_n]
get ip_counts[\"10.0.0.1\"] or 0 into [n1]
get ip_counts[\"10.0.0.2\"] or 0 into [n2]
calc count of [ip_counts] -> [uniq]
get meta[\"source\"] into [src_tag] or stop \"missing tag\"
mut has_one: false
if [ip_counts] has \"10.0.0.1\":
    has_one = true
show \"src=[src_tag] uniq=[uniq] has1=[has_one] ip1=[n1] ip2=[n2]\"
each k in [ip_counts]:
    get ip_counts[[k]] or 0 into [c]
    show \"host=[k] hits=[c]\"\n",
    )
    .expect("write agg.chs");

    let build = Command::new(CHANT_BIN)
        .args(["build", &chs_file.to_string_lossy(), "-o", &out_bin.to_string_lossy()])
        .output()
        .expect("build agg.chs");
    assert!(
        build.status.success(),
        "build agg.chs failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let size = fs::metadata(&out_bin).expect("stat agg_bin").len();
    assert!(
        size < 26 * 1024,
        "binary size ({size} bytes) exceeded 26 KB limit"
    );

    let run = Command::new(&out_bin)
        .arg(&log_file)
        .output()
        .expect("run agg_bin");
    assert!(run.status.success(), "agg_bin exited non-zero");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("src=traffic uniq=2 has1=true ip1=3 ip2=1"));
    assert!(stdout.contains("host=10.0.0.1 hits=3"));
    assert!(stdout.contains("host=10.0.0.2 hits=1"));
}

#[test]
fn e2e_map_and_extract_asan_ubsan() {
    let tmp = TempDirGuard::new("asan_map_extract");
    let mut chs = String::from(
        "mut num_map = map of NUMBER\n\
         mut txt_map = map of TEXT\n",
    );
    // Insert 32 keys to trigger open-addressing hash table resizing inside ChantArena.
    for i in 0..32 {
        chs.push_str(&format!("set num_map[\"k{i}\"] = {i}\n"));
        chs.push_str(&format!("set txt_map[\"k{i}\"] = \"val-{i}\"\n"));
    }
    chs.push_str(
        "line: \"host=db-01 port=5432\"\n\
         extract \"host={host} port={port}\" from [line] into [kv] or stop \"no match\"\n\
         get kv[\"host\"] into [h] or stop \"missing host\"\n\
         get num_map[\"k31\"] or -1 into [n31]\n\
         show \"[h]:[n31]\"\n",
    );

    let checked = chant_core::compile_frontend(&chs).expect("frontend ok");
    let c_src = chant_codegen::c_backend::emit_c(&checked);
    let c_path = tmp.path.join("map_asan.c");
    let bin_path = tmp.path.join("map_asan_bin");
    fs::write(&c_path, &c_src).expect("write map_asan.c");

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
        .expect("compile map_asan.c");
    assert!(
        cc.status.success(),
        "gcc asan failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let run = Command::new(&bin_path)
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "print_stacktrace=1:halt_on_error=1")
        .output()
        .expect("run map_asan_bin");
    assert!(
        run.status.success(),
        "map_asan_bin failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(run.stderr.is_empty(), "unexpected ASan/UBSan stderr: {}", String::from_utf8_lossy(&run.stderr));
    assert!(String::from_utf8_lossy(&run.stdout).contains("db-01:31"));
}

#[test]
fn e2e_cli_eval_oneliner_and_dry_run() {
    let tmp = TempDirGuard::new("eval_cache");
    let cache_dir = tmp.path.join("cache");
    let snippet = "mut m = map of NUMBER; set m[\"ok\"] = 7; get m[\"ok\"] or 0 into [n]; show \"val=[n];raw\"";

    let first = Command::new(CHANT_BIN)
        .env("XDG_CACHE_HOME", &cache_dir)
        .args(["-e", snippet, "--verbose"])
        .output()
        .expect("run chant -e miss");
    assert!(
        first.status.success(),
        "chant -e first failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(String::from_utf8_lossy(&first.stdout).contains("val=7;raw"));
    assert!(String::from_utf8_lossy(&first.stderr).contains("cache miss"));

    let second = Command::new(CHANT_BIN)
        .env("XDG_CACHE_HOME", &cache_dir)
        .args(["--eval", snippet, "--verbose"])
        .output()
        .expect("run chant --eval hit");
    assert!(second.status.success());
    assert!(String::from_utf8_lossy(&second.stdout).contains("val=7;raw"));
    assert!(String::from_utf8_lossy(&second.stderr).contains("cache hit"));

    let dry = Command::new(CHANT_BIN)
        .args([
            "-e",
            "each a in args: show \"arg=[a]\"",
            "--dry-run",
            "--",
            "alpha",
            "beta",
        ])
        .output()
        .expect("run chant -e --dry-run");
    assert!(dry.status.success());
    let dry_out = String::from_utf8_lossy(&dry.stdout);
    assert!(dry_out.contains("arg=alpha"));
    assert!(dry_out.contains("arg=beta"));
}

#[test]
fn e2e_example_log_extract_map() {
    let tmp = TempDirGuard::new("ex_log_extract_map");
    let bin = tmp.path.join("log_extract_map");
    let src = repo_root().join("examples/log_extract_map.chs");

    let build = Command::new(CHANT_BIN)
        .args(["build", &src.to_string_lossy(), "-o", &bin.to_string_lossy()])
        .output()
        .expect("build log_extract_map");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let size = fs::metadata(&bin).expect("stat log_extract_map").len();
    assert!(size < 26 * 1024, "binary ({size} bytes) exceeded 26 KB");

    let log_file = tmp.path.join("access.log");
    fs::write(
        &log_file,
        "2026-12-14 IP=192.168.1.10 status=200\n\
         # ignore comment line\n\
         2026-12-14 IP=192.168.1.20 status=502\n\
         2026-12-14 IP=192.168.1.10 status=200\n",
    )
    .expect("write access.log");

    let run = Command::new(&bin)
        .arg(&log_file)
        .output()
        .expect("run log_extract_map");
    assert!(run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("Matched 3 records across 2 unique IPs:"));
    assert!(stdout.contains("IP 192.168.1.10: 2"));
    assert!(stdout.contains("IP 192.168.1.20: 1"));
    assert!(stdout.contains("HTTP 200: 2"));
    assert!(stdout.contains("HTTP 502: 1"));
}

#[test]
fn e2e_os_arch_text_transforms_and_files_in() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_builtins_{}", std::process::id()));
    let scan_dir = tmp_dir.join("scan");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&scan_dir).expect("create scan dir");
    std::fs::write(scan_dir.join("alpha.log"), "ok\n").expect("write alpha");
    std::fs::write(scan_dir.join("beta.log"), "ok\n").expect("write beta");

    let script_path = tmp_dir.join("builtins.chs");
    let bin_path = tmp_dir.join("builtins_bin");
    let scan_str = scan_dir.to_string_lossy().replace('\\', "/");

    let script = format!(
        r#"target_os: os
target_arch: arch
if [target_os] is "" or [target_arch] is "":
    stop "missing platform"

raw: "eth0:UP:1000Mbps"
cols: split [raw] by ":"
joined: join [cols] with " | "
cleaned: replace "1000Mbps" with "1Gbps" in [joined]
show "[target_os]/[target_arch] -> [cleaned]"

entries: files in "{scan_str}"
calc count of [entries] -> [total]
show "count=[total]"
"#
    );
    std::fs::write(&script_path, script).expect("write script");

    let build = std::process::Command::new(chant_bin)
        .args([
            "build",
            script_path.to_str().unwrap(),
            "-o",
            bin_path.to_str().unwrap(),
        ])
        .output()
        .expect("run chant build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = std::process::Command::new(&bin_path)
        .output()
        .expect("run compiled binary");
    assert!(run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains(" -> eth0 | UP | 1Gbps\n"), "stdout: {stdout}");
    assert!(stdout.contains("count=2\n"), "stdout: {stdout}");

    let taint_script = tmp_dir.join("taint_files.chs");
    std::fs::write(
        &taint_script,
        format!(
            r#"entries: files in "{scan_str}"
each [f] in [entries]:
    run "echo [f]" or stop "err"
"#
        ),
    )
    .expect("write taint script");

    let taint_check = std::process::Command::new(chant_bin)
        .args(["check", taint_script.to_str().unwrap()])
        .output()
        .expect("run chant check");
    assert!(
        !taint_check.status.success(),
        "expected taint error when `files in` output flows into `run`"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_syntax_slices_labels_defer_and_guards() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_syntax_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create tmp dir");

    let script = tmp_dir.join("syntax.chs");
    let bin = tmp_dir.join("syntax_bin");
    std::fs::write(
        &script,
        r#"enum State:
    Ready
    Busy

task run_demo(st: State) -> NUMBER:
    defer show "d1"
    defer:
        show "d2"
    if let State.Ready = [st]:
        show "iflet-ready"
    else:
        show "iflet-other"
    let State.Ready = [st] else:
        return 99
    return 7

s: TEXT = "abcdef"
p1: SLICE = [s][1..4]
p2: SLICE = [s][3..]
p3: SLICE = [s][..2]
p4: SLICE = [s][..]
show "[p1]|[p2]|[p3]|[p4]"

rows: LIST<NUMBER> = [1, 2, 3]
mut hits: NUMBER = 0
outer: each r in [rows]:
    inner: repeat 3 times:
        hits += 1
        skip outer if [r] == 1
        break outer if [r] == 2
show "hits=[hits]"

r_ok: NUMBER = call run_demo(State.Ready)
r_busy: NUMBER = call run_demo(State.Busy)
show "r=[r_ok],[r_busy]"
"#,
    )
    .expect("write syntax.chs");

    let check = std::process::Command::new(chant_bin)
        .args(["check", "--strict", script.to_str().unwrap()])
        .output()
        .expect("run chant check --strict");
    assert!(
        check.status.success(),
        "chant check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let build = std::process::Command::new(chant_bin)
        .args(["build", script.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("run chant build");
    assert!(
        build.status.success(),
        "chant build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = std::process::Command::new(&bin)
        .output()
        .expect("run syntax_bin");
    assert!(run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    let expected = "bcd|def|ab|abcdef\nhits=2\niflet-ready\nd2\nd1\niflet-other\nd2\nd1\nr=7,99\n";
    assert_eq!(stdout, expected, "unexpected stdout: {stdout}");

    // Verify `[pure]` rejects side effects inside `defer` with E014
    let impure_defer = tmp_dir.join("impure_defer.chs");
    std::fs::write(
        &impure_defer,
        r#"# @pure
task pure_bad() -> NUMBER:
    defer show "side-effect"
    return 1
"#,
    )
    .expect("write impure_defer.chs");
    let pure_check = std::process::Command::new(chant_bin)
        .args(["check", "--strict", impure_defer.to_str().unwrap()])
        .output()
        .expect("run chant check --strict on impure defer");
    assert!(!pure_check.status.success(), "expected E014 on impure defer");
    let pure_err = format!(
        "{}{}",
        String::from_utf8_lossy(&pure_check.stdout),
        String::from_utf8_lossy(&pure_check.stderr)
    );
    assert!(pure_err.contains("E014"), "expected E014, got: {pure_err}");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_fstring_embed_and_pure_const() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_ext_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(tmp_dir.join("assets")).expect("create assets dir");
    std::fs::write(tmp_dir.join("assets/banner.txt"), "ChantWeb").expect("write banner");
    std::fs::write(tmp_dir.join("assets/blob.bin"), b"AB\x01").expect("write blob");

    let script = tmp_dir.join("app.chs");
    let bin = tmp_dir.join("app_bin");
    std::fs::write(
        &script,
        r#"# @pure
task triple(n: NUMBER) -> NUMBER:
    return [n] * 3

const PORT: NUMBER = call triple(10)
banner: SLICE = @embed_str("assets/banner.txt")
blob: SLICE = @embed_bytes("assets/blob.bin")
blob_len: NUMBER = count of [blob]
out: TEXT = f"{{banner}}={banner} port={[PORT] + 5} len={blob_len}"
show [out]
"#,
    )
    .expect("write app.chs");

    let check = std::process::Command::new(chant_bin)
        .args(["check", "--strict", script.to_str().unwrap()])
        .output()
        .expect("run chant check --strict");
    assert!(
        check.status.success(),
        "chant check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let build = std::process::Command::new(chant_bin)
        .args(["build", script.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("run chant build");
    assert!(
        build.status.success(),
        "chant build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    // Delete assets on disk to prove runtime is 100% self-contained without disk I/O
    let _ = std::fs::remove_dir_all(tmp_dir.join("assets"));

    let run = std::process::Command::new(&bin)
        .output()
        .expect("run app_bin");
    assert!(run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert_eq!(stdout, "{banner}=ChantWeb port=35 len=3\n");

    // Verify `[pure]` rejects impure call inside f-string `{...}` with E014
    let impure_fstr = tmp_dir.join("impure_fstr.chs");
    std::fs::write(
        &impure_fstr,
        r#"task side() -> NUMBER:
    show "io"
    return 1

# @pure
task pure_fn() -> TEXT:
    return f"v={call side()}"
"#,
    )
    .expect("write impure_fstr.chs");
    let pure_check = std::process::Command::new(chant_bin)
        .args(["check", "--strict", impure_fstr.to_str().unwrap()])
        .output()
        .expect("run chant check --strict on impure fstr");
    assert!(!pure_check.status.success(), "expected E014 on impure fstr");
    let pure_err = format!(
        "{}{}",
        String::from_utf8_lossy(&pure_check.stdout),
        String::from_utf8_lossy(&pure_check.stderr)
    );
    assert!(pure_err.contains("E014"), "expected E014, got: {pure_err}");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_perf_attributes_and_runtime_arena_sso() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_perf_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create tmp dir");

    let script = tmp_dir.join("perf.chs");
    let bin = tmp_dir.join("perf_bin");
    std::fs::write(
        &script,
        r#"#[inline(always)]
task fast_double(n: NUMBER) -> NUMBER:
    return [n] * 2

#[cold]
#[inline(never)]
task cold_note(msg: TEXT):
    show [msg]

v: NUMBER = call fast_double(21)
show "v=[v]"
do cold_note("ok")
"#,
    )
    .expect("write perf.chs");

    let build = std::process::Command::new(chant_bin)
        .args(["build", script.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("build perf.chs");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = std::process::Command::new(&bin)
        .output()
        .expect("run perf_bin");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "v=42\nok\n");

    // Compile and run C test for runtime/chant_runtime.h (ChantBumpArena + ChantShortStr)
    let c_test = tmp_dir.join("test_runtime.c");
    let c_bin = tmp_dir.join("test_runtime_bin");
    let runtime_h = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runtime/chant_runtime.h");
    std::fs::write(
        &c_test,
        format!(
            r#"#include <assert.h>
#include <stdint.h>
#include "{}"

int main(void) {{
    unsigned char stack_buf[64];
    ChantBumpArena s_arena;
    chant_bump_init_stack(&s_arena, stack_buf, sizeof(stack_buf));
    void *p1 = chant_bump_alloc(&s_arena, 5, 1);
    void *p2 = chant_bump_alloc(&s_arena, 8, 16);
    assert(p1 != NULL && p2 != NULL);
    assert(((uintptr_t)p2 % 16u) == 0u);
    assert(chant_bump_alloc(&s_arena, 128, 8) == NULL);
    chant_bump_reset(&s_arena);
    assert(s_arena.offset == 0u);
    void *p3 = chant_bump_alloc(&s_arena, 16, 16);
    assert(p3 != NULL);
    chant_bump_destroy(&s_arena);

    ChantBumpArena h_arena = chant_bump_create(128);
    assert(chant_bump_alloc(&h_arena, 32, 8) != NULL);
    chant_bump_destroy(&h_arena);

    ChantShortStr ss;
    assert(chant_short_str_from("Content-Type", 12, &ss));
    assert(ss.len == 12);
    assert(!chant_short_str_from("012345678901234567890123", 24, &ss));
    return 0;
}}
"#,
            runtime_h.display()
        ),
    )
    .expect("write test_runtime.c");

    let gcc = std::process::Command::new("gcc")
        .args([
            "-std=c11",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            c_test.to_str().unwrap(),
            "-o",
            c_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile test_runtime.c");
    assert!(
        gcc.status.success(),
        "gcc failed: {}",
        String::from_utf8_lossy(&gcc.stderr)
    );
    let c_run = std::process::Command::new(&c_bin)
        .output()
        .expect("run test_runtime_bin");
    assert!(c_run.status.success());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_slice_bce_and_checked_wrapping_math() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_bce_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create tmp dir");

    let script = tmp_dir.join("bce.chs");
    let bin = tmp_dir.join("bce_bin");
    std::fs::write(
        &script,
        r#"s: TEXT = "hello!"
sl: SLICE = [s][1..5]
mut n: NUMBER = 0
each ch in [sl]:
    show "[ch]"
    n += 1
w: NUMBER = call wrapping_add(9223372036854775807, 1)
c: NUMBER = call checked_add(40, 2)
show "n=[n] w=[w] c=[c]"
"#,
    )
    .expect("write bce.chs");

    let check = std::process::Command::new(chant_bin)
        .args(["check", "--strict", script.to_str().unwrap()])
        .output()
        .expect("check --strict");
    assert!(
        check.status.success(),
        "check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let build = std::process::Command::new(chant_bin)
        .args([
            "build",
            "--checked-math",
            script.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("build bce.chs");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = std::process::Command::new(&bin)
        .output()
        .expect("run bce_bin");
    assert!(run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert_eq!(stdout, "e\nl\nl\no\nn=4 w=-9.22337203685478e+18 c=42\n");

    // Verify checked_add panics on overflow with --checked-math
    let ovf_script = tmp_dir.join("ovf.chs");
    let ovf_bin = tmp_dir.join("ovf_bin");
    std::fs::write(
        &ovf_script,
        "x: NUMBER = call checked_add(9223372036854775807, 1)\nshow \"[x]\"\n",
    )
    .expect("write ovf.chs");
    let ovf_build = std::process::Command::new(chant_bin)
        .args([
            "build",
            "--checked-math",
            ovf_script.to_str().unwrap(),
            "-o",
            ovf_bin.to_str().unwrap(),
        ])
        .output()
        .expect("build ovf.chs");
    assert!(ovf_build.status.success());
    let ovf_run = std::process::Command::new(&ovf_bin)
        .output()
        .expect("run ovf_bin");
    assert!(!ovf_run.status.success(), "expected overflow trap");
    assert!(String::from_utf8_lossy(&ovf_run.stderr).contains("Integer overflow"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_must_close_lints_and_pure_folding() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_res_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);

    let bad_script = tmp_dir.join("bad_lints.chs");
    std::fs::write(
        &bad_script,
        r#"task arena_create(sz: NUMBER) -> NUMBER:
    return [sz]

#[must_close]
task open_handle() -> NUMBER:
    return 7

task pure_noop(x: NUMBER):
    _y: NUMBER = [x] + 1

task bad_rec(n: NUMBER) -> NUMBER:
    v: NUMBER = call bad_rec([n] - 1)
    return [v]

mut x: NUMBER = 1
x = 2
show "[x]"
repeat 2 times:
    a: NUMBER = call arena_create(32)
    show "[a]"
call pure_noop(1)
h: NUMBER = call open_handle()
show "[h]"
"#,
    )
    .expect("write bad_lints.chs");

    let strict = std::process::Command::new(chant_bin)
        .args(["check", "--strict", bad_script.to_str().unwrap()])
        .output()
        .expect("check --strict");
    assert!(!strict.status.success(), "strict check should fail on warnings");
    let stderr = String::from_utf8_lossy(&strict.stderr);
    for code in ["W008", "W009", "W010", "W011", "W013"] {
        assert!(stderr.contains(code), "missing {code} in stderr:\n{stderr}");
    }

    let ok_script = tmp_dir.join("ok_must_close.chs");
    let ok_bin = tmp_dir.join("ok_must_close_bin");
    std::fs::write(
        &ok_script,
        r#"#[must_close]
task open_handle() -> NUMBER:
    return 9

task close(h: NUMBER):
    show "closed=[h]"

task pure_mul(a: NUMBER, b: NUMBER) -> NUMBER:
    return [a] * [b]

task run_ok():
    h: NUMBER = call open_handle()
    defer call close([h])
    ans: NUMBER = call pure_mul(6, 7)
    s1: TEXT = "intern-me"
    s2: TEXT = "intern-me"
    show "[s1] [s2] [ans]"

do run_ok()
"#,
    )
    .expect("write ok_must_close.chs");

    let check_ok = std::process::Command::new(chant_bin)
        .args(["check", "--strict", ok_script.to_str().unwrap()])
        .output()
        .expect("check --strict ok");
    assert!(
        check_ok.status.success(),
        "ok_must_close.chs failed strict check:\n{}",
        String::from_utf8_lossy(&check_ok.stderr)
    );

    let build_ok = std::process::Command::new(chant_bin)
        .args([
            "build",
            ok_script.to_str().unwrap(),
            "-o",
            ok_bin.to_str().unwrap(),
        ])
        .output()
        .expect("build ok_must_close.chs");
    assert!(build_ok.status.success());

    let run_ok = std::process::Command::new(&ok_bin).output().expect("run ok_bin");
    assert!(run_ok.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_ok.stdout),
        "intern-me intern-me 42\nclosed=9\n"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_tail_call_100k_definite_assign_and_div_by_zero_trap() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_zero_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);

    // 1. 100,000-deep tail recursion + definite assignment + uint8_t enum + ZST ()
    let ok_script = tmp_dir.join("tail_and_def.chs");
    let ok_bin = tmp_dir.join("tail_and_def_bin");
    std::fs::write(
        &ok_script,
        r#"enum Mode:
    Fast
    Safe

task sum_down(n: NUMBER, acc: NUMBER, u: ()) -> NUMBER:
    if [n] <= 0:
        return [acc]
    return call sum_down([n] - 1, [acc] + [n], [u])

task choose_val(m: Mode) -> NUMBER:
    res: NUMBER
    match [m]:
        Mode.Fast -> res = 10
        Mode.Safe -> res = 20
    return [res]

unit_arg: () = ()
ans: NUMBER = call sum_down(100000, 0, [unit_arg])
v: NUMBER = call choose_val(Mode.Safe)
show "[ans] [v]"
"#,
    )
    .expect("write tail_and_def.chs");

    let check_ok = std::process::Command::new(chant_bin)
        .args(["check", "--strict", ok_script.to_str().unwrap()])
        .output()
        .expect("check --strict");
    assert!(
        check_ok.status.success(),
        "tail_and_def.chs failed strict check:\n{}",
        String::from_utf8_lossy(&check_ok.stderr)
    );

    let build_ok = std::process::Command::new(chant_bin)
        .args(["build", ok_script.to_str().unwrap(), "-o", ok_bin.to_str().unwrap()])
        .output()
        .expect("build tail_and_def.chs");
    assert!(build_ok.status.success());

    let run_ok = std::process::Command::new(&ok_bin).output().expect("run tail_and_def_bin");
    assert!(run_ok.status.success());
    assert_eq!(String::from_utf8_lossy(&run_ok.stdout), "5000050000 20\n");

    // 2. Division by zero traps with file:line in debug/checked mode
    let div_script = tmp_dir.join("divzero.chs");
    let div_bin = tmp_dir.join("divzero_bin");
    std::fs::write(
        &div_script,
        "mut d: NUMBER = 0\nx: NUMBER = 10 / [d]\nshow \"[x]\"\n",
    )
    .expect("write divzero.chs");
    let div_build = std::process::Command::new(chant_bin)
        .args([
            "build",
            "--checked-math",
            div_script.to_str().unwrap(),
            "-o",
            div_bin.to_str().unwrap(),
        ])
        .output()
        .expect("build divzero.chs");
    assert!(
        div_build.status.success(),
        "div_build failed: {}",
        String::from_utf8_lossy(&div_build.stderr)
    );
    let div_run = std::process::Command::new(&div_bin).output().expect("run divzero_bin");
    assert!(!div_run.status.success(), "division by zero must panic");
    assert!(
        String::from_utf8_lossy(&div_run.stderr).contains("division by zero"),
        "stderr: {}",
        String::from_utf8_lossy(&div_run.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_six_syntax_features_with_sanitize() {
    let tmp_dir = std::env::temp_dir().join("chant_e2e_six_syntax");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src = tmp_dir.join("six.chs");
    std::fs::write(
        &src,
        r#"
enum DbErr:
    FAILED

task prepare_id() -> Result<NUMBER, DbErr>:
    return Ok(42)

task bind_fail() -> Result<(), DbErr>:
    return Err(DbErr.FAILED)

task run_query(fail_now: FLAG) -> Result<TEXT, DbErr>:
    defer show "defer-ran"
    id: call prepare_id()?
    if [fail_now]:
        call bind_fail()?
    return Ok("id=[id]")

sql: """
    SELECT id, "name"
    FROM users;
"""
show "[sql]"

flags: (1 | 4) & 7
shifted: (1 << 4) ^ 2
rsh: [shifted] >> 1
inv: ~0
show "bit:[flags]:[shifted]:[rsh]:[inv]"

mut i: 0
outer: repeat while [i] < 4:
    i += 1
    if [i] == 2:
        skip outer
    if [i] == 3:
        break outer
show "while:[i]"

mut rsum: 0
each idx in 0..5:
    rsum += [idx]
show "range:[rsum]"

items: ["x", "y", "z"]
each pos, val in [items]:
    show "idx:[pos]=[val]"

mut meta = map of TEXT
set [meta]["host"] = "127.0.0.1"
get [meta]["port"] -> [port] or "8080"
arg 99 -> [mode] or "prod"
show "or:[port]:[mode]"

r_err: call run_query(true)
if [r_err].is_ok():
    stop "expected err"
r_ok: call run_query(false)
if not [r_ok].is_ok():
    stop "expected ok"

test "sanitize six syntax features":
    assert not call run_query(true).is_ok()
    assert call run_query(false).is_ok()
"#,
    )
    .unwrap();

    let check = std::process::Command::new(CHANT_BIN)
        .args(["check", "--strict", src.to_str().unwrap()])
        .output()
        .expect("chant check --strict");
    assert!(
        check.status.success(),
        "check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let san_test = std::process::Command::new(CHANT_BIN)
        .args(["test", "--sanitize", src.to_str().unwrap()])
        .output()
        .expect("chant test --sanitize");
    assert!(
        san_test.status.success(),
        "test --sanitize failed: {}",
        String::from_utf8_lossy(&san_test.stderr)
    );

    let bin = tmp_dir.join("six_bin");
    let build = std::process::Command::new(CHANT_BIN)
        .args(["build", "--no-cache", src.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("chant build");
    assert!(
        build.status.success(),
        "build --sanitize failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = std::process::Command::new(&bin).output().expect("run six_bin");
    assert!(
        run.status.success(),
        "six_bin failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("SELECT id, \"name\"\nFROM users;"), "stdout:\n{stdout}");
    assert!(stdout.contains("bit:5:18:9:-1"), "stdout:\n{stdout}");
    assert!(stdout.contains("while:3"), "stdout:\n{stdout}");
    assert!(stdout.contains("range:10"), "stdout:\n{stdout}");
    assert!(stdout.contains("idx:0=x") && stdout.contains("idx:2=z"), "stdout:\n{stdout}");
    assert!(stdout.contains("or:8080:prod"), "stdout:\n{stdout}");
    assert!(stdout.contains("defer-ran"), "stdout:\n{stdout}");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase2_const_pipe_named_args_and_errdefer() {
    let tmp_dir = std::env::temp_dir().join("chant_e2e_phase2");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src = tmp_dir.join("phase2.chs");
    std::fs::write(
        &src,
        r#"
const POOL: 4
const SZ: 64
const TOT: [POOL] * [SZ]
static_assert [TOT] == 256, "TOT must be 256"

# @pure
task tag(s: TEXT, prefix: TEXT) -> TEXT:
    return "[prefix]:[s]"

piped: "  abc  " |> trim |> upper |> tag("KEY")
show "pipe=[piped]"

task fmt_cfg(host: TEXT, port: NUMBER, tls: FLAG) -> TEXT:
    return "[host]:[port]:[tls]"

n1: call fmt_cfg(tls: true, port: 8443, host: "api.local")
n2: call fmt_cfg("db.local", tls: false, port: 5432)
show "named=[n1]|[n2]"

enum TxErr:
    ABORT

task step_fail() -> Result<(), TxErr>:
    return Err(TxErr.ABORT)

task run_tx(should_fail: FLAG) -> Result<NUMBER, TxErr>:
    defer:
        show "defer-outer-1"
        show "defer-outer-2"
    errdefer:
        show "errdefer-mid"
    defer show "defer-inner"
    if [should_fail]:
        call step_fail()?
    return Ok([TOT])

r_ok: call run_tx(false)
if not [r_ok].is_ok():
    stop "expected ok"
show "sep"
r_err: call run_tx(true)
if [r_err].is_ok():
    stop "expected err"
"#,
    )
    .unwrap();

    let check = std::process::Command::new(CHANT_BIN)
        .args(["check", "--strict", src.to_str().unwrap()])
        .output()
        .expect("chant check --strict");
    assert!(
        check.status.success(),
        "check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let bin = tmp_dir.join("phase2_bin");
    let build = std::process::Command::new(CHANT_BIN)
        .args(["build", "--no-cache", src.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("chant build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = std::process::Command::new(&bin).output().expect("run phase2_bin");
    assert!(run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("pipe=KEY:ABC"), "stdout:\n{stdout}");
    assert!(stdout.contains("named=api.local:8443:true|db.local:5432:false"), "stdout:\n{stdout}");
    // Verify LIFO order: on ok path, defer-inner runs before defer-outer-1/2 and NO errdefer-mid
    let parts: Vec<&str> = stdout.split("sep\n").collect();
    assert_eq!(parts.len(), 2, "stdout:\n{stdout}");
    assert!(parts[0].contains("defer-inner\ndefer-outer-1\ndefer-outer-2"), "ok part:\n{}", parts[0]);
    assert!(!parts[0].contains("errdefer-mid"), "ok part should not run errdefer:\n{}", parts[0]);
    // On error path (? propagation), LIFO: defer-inner -> errdefer-mid -> defer-outer-1 -> defer-outer-2
    assert!(parts[1].contains("defer-inner\nerrdefer-mid\ndefer-outer-1\ndefer-outer-2"), "err part:\n{}", parts[1]);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_sys_scripting_and_asan_ubsan() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_sys_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let work_dir = tmp_dir.join("sandbox");
    let src = tmp_dir.join("sys_test.chs");
    let work_dir_str = work_dir.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");

    let code = format!(
        r#"
call signal_trap()

task run_all() -> Result<NUMBER, TEXT>:
    root: "{work_dir_str}"
    _mk: call fs_mkdir_all("[root]/sub/nested")?
    defer call fs_remove_all([root])

    # Create files for globbing & stat
    f1: call path_join([root], "b.txt")
    f2: call path_join([root], "sub/nested/a.txt")
    write "hello" to [f1] or stop "write failed"
    write "world!" to [f2] or stop "write failed"

    is_d: call fs_is_dir([root])
    is_f: call fs_is_file([f1])
    sz: call fs_size([f1])?
    _st: call fs_stat([f1])?
    show "fs=[is_d]:[is_f]:[sz]"

    # Deterministic globbing with **
    glob_pat: call path_join([root], "**/*.txt")
    matched: call fs_glob([glob_pat])
    mlen: count of [matched]
    show "glob_len=[mlen]"
    each m in [matched]:
        fnm: [m] |> path_filename
        stm: [m] |> path_stem
        ext: [m] |> path_ext
        show "glob_item=[fnm]|[stm]|[ext]"

    # Path parent
    par: call path_parent([f1])
    par_eq: [par] == [root]
    show "parent_is_root=[par_eq]"

    # Safe subprocess (no shell injection on `; echo INJECTED`)
    r_echo: call cmd_run(["printf", "%s", "a; echo INJECTED && false"], "", 2000)?
    ec1: call cmd_last_exit()
    show "cmd_out=[r_echo]"
    show "cmd_exit=[ec1]"

    # Subprocess non-zero exit + stderr
    _r_err: call cmd_run(["sh", "-c", "echo err_msg 1>&2; exit 7"], "", 2000)?
    ec2: call cmd_last_exit()
    es2: call cmd_last_stderr()
    show "err_exit=[ec2]"
    show "err_msg=[es2]"

    # Subprocess timeout
    r_to: call cmd_run(["sleep", "2"], "", 80)
    to_b: not [r_to].is_ok()
    show "timed_out=[to_b]"

    # which
    w_ok: call which("sh")
    w_bad: call which("chant_nonexistent_bin_xyz_999")
    w_ok_b: [w_ok].is_ok()
    w_bad_b: not [w_bad].is_ok()
    show "which=[w_ok_b]:[w_bad_b]"

    # Regex captures & replace
    caps: call regex_captures("user=alice id=42", "user=([a-z]+) id=([0-9]+)")
    clen: count of [caps]
    get [caps][1] -> [c1] or ""
    get [caps][2] -> [c2] or ""
    show "caps=[clen]:[c1]:[c2]"
    r1: call regex_replace("a1b2c3", "[0-9]", "X")
    r2: call regex_replace_all("a1b2c3", "[0-9]", "X")
    r3: call regex_replace_all("ab", "z*", "-")
    show "r=[r1]|[r2]|[r3]"

    # Env
    _es: call env_set("CHANT_E2E_ENV", "ok_val")?
    ev: call env_get("CHANT_E2E_ENV")?
    show "env=[ev]"

    # Signal check (not interrupted)
    call on_signal_check()
    si_b: call signal_interrupted()
    show "sig_int=[si_b]"

    return Ok(0)

res: call run_all()
if not [res].is_ok():
    stop "run_all failed"

each line in stdin:
    show "stdin:[line]"
"#
    );
    std::fs::write(&src, &code).unwrap();

    let check = std::process::Command::new(CHANT_BIN)
        .args(["check", "--strict", src.to_str().unwrap()])
        .output()
        .expect("chant check --strict");
    assert!(
        check.status.success(),
        "check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    // 1. Build normal release/debug binary (compiles with -Wall -Wextra -Werror)
    let bin = tmp_dir.join("sys_bin");
    let build = std::process::Command::new(CHANT_BIN)
        .args(["build", "--no-cache", src.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("chant build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    // 2. Build ASan + UBSan binary (--emit-c + gcc -fsanitize=address,undefined -Wall -Wextra -Werror)
    let emit_c = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", "--emit-c", src.to_str().unwrap()])
        .output()
        .expect("chant build --emit-c");
    assert!(
        emit_c.status.success(),
        "build --emit-c failed: {}",
        String::from_utf8_lossy(&emit_c.stderr)
    );
    let c_path = tmp_dir.join("sys_test.c");
    let bin_san = tmp_dir.join("sys_bin_san");
    let cc_san = std::process::Command::new("gcc")
        .args([
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_san)
        .output()
        .expect("gcc asan/ubsan");
    assert!(
        cc_san.status.success(),
        "gcc asan/ubsan failed: {}",
        String::from_utf8_lossy(&cc_san.stderr)
    );

    for (label, b) in [("normal", &bin), ("sanitize", &bin_san)] {
        let mut child = std::process::Command::new(b)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("spawn sys_bin");
        {
            use std::io::Write;
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(b"alpha\nbeta\n").unwrap();
        }
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "[{label}] failed: stderr:\n{stderr}\nstdout:\n{stdout}");
        assert!(stdout.contains("fs=true:true:5"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("glob_len=2"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("glob_item=b.txt|b|txt"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("glob_item=a.txt|a|txt"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("parent_is_root=true"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("cmd_out=a; echo INJECTED && false"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("cmd_exit=0"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("err_exit=7"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("err_msg=err_msg"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("timed_out=true"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("which=true:true"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("caps=3:alice:42"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("r=aXb2c3|aXbXcX|-a-b-"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("env=ok_val"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("sig_int=false"), "[{label}] stdout:\n{stdout}");
        assert!(stdout.contains("stdin:alpha\nstdin:beta"), "[{label}] stdout:\n{stdout}");
        // Verify defer fs_remove_all cleaned up work_dir
        assert!(!work_dir.exists(), "[{label}] work_dir should have been removed by defer");
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase1_capture_get_fallback_and_empty_list_inference() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_p1_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let src = tmp_dir.join("p1_test.chs");

    std::fs::write(
        &src,
        r#"
task get_text_rows(empty_flag: FLAG) -> LIST<TEXT>:
    if [empty_flag]:
        return []
    return ["ok"]

task get_num_rows(empty_flag: FLAG) -> LIST<NUMBER>:
    if [empty_flag]:
        return []
    return [42]

task db_query_params(sql: TEXT, params: LIST<TEXT>) -> LIST<TEXT>:
    if [sql] is empty:
        return []
    return [params]

task run_checks():
    gcc_bin: capture exec ["sh", "-c", "printf hello"] or ""
    bad_bin: capture exec ["chant_nonexistent_cmd_999"] or "fallback_cmd"
    dparts: split "sqlite\x1fapp.db" by "\x1f"
    driver: get [dparts][0] or "unknown"
    missing: get [dparts][9] or "fallback_idx"

    mut ssl_bin: ""
    capture exec ["chant_nonexistent_cmd_999"] -> [ssl_bin] or:
        ssl_bin = "or_block_fallback"

    t_rows: call get_text_rows(true)
    n_rows: call get_num_rows(true)
    q_rows: call db_query_params("SELECT 1", [])
    c1: count of [t_rows]
    c2: count of [n_rows]
    c3: count of [q_rows]
    show "cap=[gcc_bin]|[bad_bin]|[ssl_bin]"
    show "get=[driver]|[missing]"
    show "lists=[c1]:[c2]:[c3]"

do run_checks
"#,
    )
    .unwrap();

    let check = std::process::Command::new(CHANT_BIN)
        .args(["check", "--strict", src.to_str().unwrap()])
        .output()
        .expect("chant check --strict");
    assert!(
        check.status.success(),
        "check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let bin = tmp_dir.join("p1_bin");
    let build = std::process::Command::new(CHANT_BIN)
        .args(["build", "--no-cache", src.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("chant build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let out = std::process::Command::new(&bin).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("cap=hello|fallback_cmd|or_block_fallback"), "stdout:\n{stdout}");
    assert!(stdout.contains("get=sqlite|fallback_idx"), "stdout:\n{stdout}");
    assert!(stdout.contains("lists=0:0:0"), "stdout:\n{stdout}");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase1_namespaces_pub_c99_and_sanitize() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_ns_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let models = tmp_dir.join("models");
    std::fs::create_dir_all(&models).unwrap();

    std::fs::write(
        models.join("user.chs"),
        r#"
pub const LIMIT: 10
pub enum Role:
    ADMIN
    GUEST
task internal_fmt(s: TEXT) -> TEXT:
    return "U:[s]"
pub task create(name: TEXT, r: Role) -> TEXT:
    f: call internal_fmt([name])
    match [r]:
        Role.ADMIN -> return "admin([f]):[LIMIT]"
        Role.GUEST -> return "guest([f]):[LIMIT]"
"#,
    )
    .unwrap();

    std::fs::write(
        models.join("item.chs"),
        r#"
pub const LIMIT: 99
pub enum Role:
    ADMIN
    GUEST
task internal_fmt(s: TEXT) -> TEXT:
    return "I:[s]"
pub task create(name: TEXT, r: Role) -> TEXT:
    f: call internal_fmt([name])
    match [r]:
        Role.ADMIN -> return "itemA([f]):[LIMIT]"
        Role.GUEST -> return "itemG([f]):[LIMIT]"
"#,
    )
    .unwrap();

    let src = tmp_dir.join("main.chs");
    std::fs::write(
        &src,
        r#"
import "./models/user.chs" as user
import "./models/item.chs" as item

ur: user.Role.ADMIN
ir: item.Role.GUEST
u_out: call user.create("alice", [ur])
i_out: call item.create("book", [ir])
u_lim: user.LIMIT
i_lim: item.LIMIT
show "[u_out]|[i_out]|[u_lim]|[i_lim]"
"#,
    )
    .unwrap();

    let check = std::process::Command::new(CHANT_BIN)
        .args(["check", "--strict", src.to_str().unwrap()])
        .output()
        .expect("chant check --strict");
    assert!(
        check.status.success(),
        "check --strict failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let bin = tmp_dir.join("ns_bin");
    let build = std::process::Command::new(CHANT_BIN)
        .args(["build", "--no-cache", src.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("chant build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let out = std::process::Command::new(&bin).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("admin(U:alice):10|itemG(I:book):99|10|99"),
        "stdout:\n{stdout}"
    );

    // Emit C and verify ASan/UBSan + -Wall -Wextra -Werror
    let emit_c = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", "--emit-c", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(emit_c.status.success());
    let c_path = tmp_dir.join("main.c");
    let c_src = std::fs::read_to_string(&c_path).unwrap();
    assert!(c_src.contains("chant_task_mod_user__create"), "missing mangled user.create");
    assert!(c_src.contains("chant_task_mod_item__create"), "missing mangled item.create");

    let bin_san = tmp_dir.join("ns_bin_san");
    let cc = std::process::Command::new("gcc")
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
        .arg(&bin_san)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "gcc -std=c99 asan/ubsan failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let out_san = std::process::Command::new(&bin_san).output().unwrap();
    assert!(out_san.status.success());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase1_primitives_short_circuit_conversions_and_assert_eq() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_p1_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src = tmp_dir.join("main.chs");
    std::fs::write(
        &src,
        r#"
task parse_flag_or_false(raw: TEXT) -> FLAG:
    to flag [raw] -> [f] or return false
    return [f]

task main_check() -> TEXT:
    d: 0
    mut guard_hit: false
    if [d] != 0 and 10 / [d] > 1:
        guard_hit = true
    mut or_hit: false
    if [d] == 0 or 10 / [d] > 1:
        or_hit = true

    n: 42
    b: true
    to text [n] -> [ns]
    to text [b] -> [bs]

    f_yes: call parse_flag_or_false("YES")
    f_bad: call parse_flag_or_false("maybe")

    calc 2 + 3 * 4 % 5 -> [p1]
    calc (2 + 3) * 4 % 6 -> [p2]
    return "[guard_hit]|[or_hit]|[ns]|[bs]|[f_yes]|[f_bad]|[p1]|[p2]"

res: call main_check()
show "[res]"

test "phase1 passing assertions":
    assert_eq 2 + 3 * 4 % 5, 4
    assert_eq (2 + 3) * 4 % 6, 2
    n: 7
    to text [n] -> [s]
    assert_eq [s], "7"
    raw: "true"
    to flag [raw] -> [ok] or false
    assert_eq [ok], true
"#,
    )
    .unwrap();

    let test_run = std::process::Command::new(CHANT_BIN)
        .args(["test", "--sanitize", src.to_str().unwrap()])
        .output()
        .expect("chant test --sanitize");
    assert!(
        test_run.status.success(),
        "chant test --sanitize failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&test_run.stdout),
        String::from_utf8_lossy(&test_run.stderr)
    );

    let bin = tmp_dir.join("p1_bin");
    let build = std::process::Command::new(CHANT_BIN)
        .args(["build", "--no-cache", src.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("chant build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let out = std::process::Command::new(&bin).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("false|true|42|true|true|false|4|2"),
        "stdout:\n{stdout}"
    );

    // Also verify failing assert_eq prints expected and actual with line number
    let fail_src = tmp_dir.join("fail_test.chs");
    std::fs::write(
        &fail_src,
        "test \"failing eq\":\n    assert_eq 2 + 2, 5\n",
    )
    .unwrap();
    let fail_run = std::process::Command::new(CHANT_BIN)
        .args(["test", fail_src.to_str().unwrap()])
        .output()
        .expect("chant test failing");
    assert!(!fail_run.status.success());
    let fail_out = String::from_utf8_lossy(&fail_run.stdout);
    assert!(
        fail_out.contains("assert_eq failed: expected 5, got 4") && fail_out.contains("line 2"),
        "fail_out:\n{fail_out}"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase3_records_mut_params_c99_and_sanitize() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_p3_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let models = tmp_dir.join("models");
    std::fs::create_dir_all(&models).unwrap();

    std::fs::write(
        models.join("item.chs"),
        r#"
pub record ItemData:
    id: NUMBER
    sku: TEXT
    name: TEXT
    stock: NUMBER
    price: NUMBER

pub task restock(mut item: ItemData, delta: NUMBER):
    item.stock += [delta]
"#,
    )
    .unwrap();

    let src = tmp_dir.join("main.chs");
    std::fs::write(
        &src,
        r#"
import "./models/item.chs" as item_mod

record DbPair:
    driver: TEXT
    target: TEXT

task fmt_pair(p: DbPair) -> TEXT:
    return "[p.driver]->[p.target]"

pair: DbPair(driver: "sqlite", target: "app.db")
mut it: item_mod.ItemData(id: 1, sku: "SKU-01", name: "Buku", stock: 10, price: 25000)
it.stock = 12
call item_mod.restock(mut [it], 5)
p_str: call fmt_pair([pair])
show "[p_str]|[it.sku]|[it.stock]"

test "record mut ref":
    mut local_it: item_mod.ItemData(id: 2, sku: "SKU-02", name: "Pena", stock: 3, price: 5000)
    call item_mod.restock(mut [local_it], 7)
    assert_eq [local_it.stock], 10
"#,
    )
    .unwrap();

    let test_run = std::process::Command::new(CHANT_BIN)
        .args(["test", "--sanitize", src.to_str().unwrap()])
        .output()
        .expect("chant test --sanitize");
    assert!(
        test_run.status.success(),
        "chant test --sanitize failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&test_run.stdout),
        String::from_utf8_lossy(&test_run.stderr)
    );

    let emit_c = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", "--emit-c", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        emit_c.status.success(),
        "emit-c failed: {}",
        String::from_utf8_lossy(&emit_c.stderr)
    );
    let c_path = tmp_dir.join("main.c");
    let c_src = std::fs::read_to_string(&c_path).unwrap();
    assert!(c_src.contains("typedef struct {"), "missing typedef struct:\n{c_src}");
    assert!(c_src.contains("chant_rec_DbPair"), "missing chant_rec_DbPair");
    assert!(c_src.contains("chant_rec_mod_item_mod__ItemData"), "missing mangled ItemData");
    assert!(c_src.contains("* CHANT_RESTRICT v_item"), "missing pointer mut param");

    let bin_san = tmp_dir.join("p3_bin_san");
    let cc = std::process::Command::new("gcc")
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
        .arg(&bin_san)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "gcc -std=c99 asan/ubsan failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let out = std::process::Command::new(&bin_san).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("sqlite->app.db|SKU-01|17"),
        "stdout:\n{stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase4_tuples_destructuring_c99_and_sanitize() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_p4_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src = tmp_dir.join("main.chs");
    std::fs::write(
        &src,
        r#"
task read_db_pair() -> (TEXT, TEXT):
    return ("sqlite", "app.db")

task parse_line(raw: TEXT) -> (FLAG, NUMBER):
    return (true, 99)

pair: call read_db_pair()
(driver, target): call read_db_pair()
(ok, _): call parse_line("row")
show "[pair.0]|[pair.1]|[driver]|[target]|[ok]"

test "tuple destructuring and indexing":
    (d, t): call read_db_pair()
    assert_eq [d], "sqlite"
    assert_eq [t], "app.db"
    p: (10, "hi", false)
    assert_eq [p.0], 10
    assert_eq [p.1], "hi"
    assert_eq [p.2], false
"#,
    )
    .unwrap();

    let test_run = std::process::Command::new(CHANT_BIN)
        .args(["test", "--sanitize", src.to_str().unwrap()])
        .output()
        .expect("chant test --sanitize");
    assert!(
        test_run.status.success(),
        "chant test --sanitize failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&test_run.stdout),
        String::from_utf8_lossy(&test_run.stderr)
    );

    let emit_c = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", "--emit-c", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        emit_c.status.success(),
        "emit-c failed: {}",
        String::from_utf8_lossy(&emit_c.stderr)
    );
    let c_path = tmp_dir.join("main.c");
    let c_src = std::fs::read_to_string(&c_path).unwrap();
    assert!(c_src.contains("chs_tup_TEXT_TEXT"), "missing chs_tup_TEXT_TEXT:\n{c_src}");
    assert!(c_src.contains("chs_tup_FLAG_NUMBER"), "missing chs_tup_FLAG_NUMBER");

    let bin_san = tmp_dir.join("p4_bin_san");
    let cc = std::process::Command::new("gcc")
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
        .arg(&bin_san)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "gcc -std=c99 asan/ubsan failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let out = std::process::Command::new(&bin_san).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("sqlite|app.db|sqlite|app.db|true"),
        "stdout:\n{stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase5_default_parameters_c99_and_sanitize() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_p5_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src = tmp_dir.join("main.chs");
    std::fs::write(
        &src,
        r#"
pub task render_page(
    status: NUMBER,
    view: TEXT,
    title: TEXT,
    content: TEXT,
    escape: FLAG = true,
    cache_policy: TEXT = "no-store"
) -> TEXT:
    return "[status]|[view]|[title]|[content]|[escape]|[cache_policy]"

p1: call render_page(200, "home", "Home", "body")
p2: call render_page(404, "err", "Not Found", "missing", false)
p3: call render_page(
    status: 201,
    view: "item",
    title: "Created",
    content: "ok",
    cache_policy: "max-age=60"
)
show "[p1]"
show "[p2]"
show "[p3]"

test "default parameters":
    r1: call render_page(200, "v", "t", "c")
    assert_eq [r1], "200|v|t|c|true|no-store"
    r2: call render_page(status: 200, view: "v", title: "t", content: "c", cache_policy: "public")
    assert_eq [r2], "200|v|t|c|true|public"
"#,
    )
    .unwrap();

    let test_run = std::process::Command::new(CHANT_BIN)
        .args(["test", "--sanitize", src.to_str().unwrap()])
        .output()
        .expect("chant test --sanitize");
    assert!(
        test_run.status.success(),
        "chant test --sanitize failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&test_run.stdout),
        String::from_utf8_lossy(&test_run.stderr)
    );

    let emit_c = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", "--emit-c", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        emit_c.status.success(),
        "emit-c failed: {}",
        String::from_utf8_lossy(&emit_c.stderr)
    );
    let c_path = tmp_dir.join("main.c");

    let bin_san = tmp_dir.join("p5_bin_san");
    let cc = std::process::Command::new("gcc")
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
        .arg(&bin_san)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "gcc -std=c99 asan/ubsan failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let out = std::process::Command::new(&bin_san).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("200|home|Home|body|true|no-store")
            && stdout.contains("404|err|Not Found|missing|false|no-store")
            && stdout.contains("201|item|Created|ok|true|max-age=60"),
        "stdout:\n{stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase6_option_or_return_c99_and_sanitize() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "chant_e2e_p6_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src = tmp_dir.join("main.chs");
    std::fs::write(
        &src,
        r#"
enum AppErr:
    BAD_REQUEST

task find_user_email(id: NUMBER) -> Option<TEXT>:
    if [id] == 1:
        return Some("alice@example.com")
    return None

task parse_and_greet(raw_id: TEXT) -> Result<TEXT, AppErr>:
    defer:
        show "cleanup_ran"
    to number [raw_id] -> [num_id] or return Err(AppErr.BAD_REQUEST)
    email: call find_user_email([num_id]) or "anon@example.com"
    return Ok([email])

task unwrap_test(id: NUMBER) -> TEXT:
    e: call find_user_email([id]) or return "none"
    return "ok:[e]"

r1: call parse_and_greet("1")
r2: call parse_and_greet("bad")
r3: call parse_and_greet("9")
u1: call unwrap_test(1)
u2: call unwrap_test(2)

opt1: call find_user_email(1)
opt2: call find_user_email(2)
m1: [opt1].unwrap_or("fallback")
m2: [opt2].unwrap_or("fallback")

match [opt1]:
    Some(v) -> show "matched:[v]"
    None -> show "matched:none"

show "[u1]|[u2]|[m1]|[m2]"
ok1: [r1].is_ok()
ok2: [r2].is_ok()
show "[ok1]|[ok2]"

test "Option and or return":
    o1: call find_user_email(1)
    o2: call find_user_email(2)
    assert_eq [o1].unwrap_or("x"), "alice@example.com"
    assert_eq [o2].unwrap_or("x"), "x"
    g1: call unwrap_test(1)
    g2: call unwrap_test(2)
    assert_eq [g1], "ok:alice@example.com"
    assert_eq [g2], "none"
"#,
    )
    .unwrap();

    let test_run = std::process::Command::new(CHANT_BIN)
        .args(["test", "--sanitize", src.to_str().unwrap()])
        .output()
        .expect("chant test --sanitize");
    assert!(
        test_run.status.success(),
        "chant test --sanitize failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&test_run.stdout),
        String::from_utf8_lossy(&test_run.stderr)
    );

    let emit_c = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", "--emit-c", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        emit_c.status.success(),
        "emit-c failed: {}",
        String::from_utf8_lossy(&emit_c.stderr)
    );
    let c_path = tmp_dir.join("main.c");
    let c_src = std::fs::read_to_string(&c_path).unwrap();
    assert!(c_src.contains("chant_opt_t"), "missing chant_opt_t:\n{c_src}");

    let bin_san = tmp_dir.join("p6_bin_san");
    let cc = std::process::Command::new("gcc")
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
        .arg(&bin_san)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "gcc -std=c99 asan/ubsan failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let out = std::process::Command::new(&bin_san).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("cleanup_ran")
            && stdout.contains("matched:alice@example.com")
            && stdout.contains("ok:alice@example.com|none|alice@example.com|fallback")
            && stdout.contains("true|false"),
        "stdout:\n{stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn e2e_phase7_loops_slice_and_recursion_c99_and_sanitize() {
    let tmp_dir = std::env::temp_dir().join(format!("chant_e2e_p7_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let src = tmp_dir.join("main.chs");
    let code = r#"
task is_even(n: NUMBER) -> FLAG:
    if [n] == 0:
        return true
    return call is_odd([n] - 1)

task is_odd(n: NUMBER) -> FLAG:
    if [n] == 0:
        return false
    return call is_even([n] - 1)

task run_phase7() -> TEXT:
    mut log_buf: ""
    mut i: 0
    while [i] < 5:
        i += 1
        defer:
            log_buf = "[log_buf]d[i];"
        if [i] == 2:
            continue
        if [i] == 4:
            break
        log_buf = "[log_buf]b[i];"

    mut rng_sum: 0
    each page in 1..5:
        rng_sum += [page]

    mut inc_sum: 0
    each k in 0..=4:
        inc_sum += [k]

    word: "abcdef"
    mut sliced: ""
    each ch in word[1..4]:
        sliced = "[sliced][ch]"
    mut sliced2: ""
    each ch2 in [word][1..4]:
        sliced2 = "[sliced2][ch2]"

    ev: call is_even(8)
    od: call is_odd(8)
    return "[log_buf]|[rng_sum]|[inc_sum]|[sliced]|[sliced2]|[ev]|[od]"

res: call run_phase7()
show "[res]"

test "phase7 loops, slices, and mutual recursion":
    assert_eq call run_phase7(), "b1;d1;d2;b3;d3;d4;|10|10|bcd|bcd|true|false"
    assert_eq call is_even(8), true
    assert_eq call is_odd(8), false
"#;
    std::fs::write(&src, code).unwrap();

    let test_run = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["test", "--sanitize", src.to_str().unwrap()])
        .output()
        .expect("chant test --sanitize");
    assert!(
        test_run.status.success(),
        "chant test --sanitize failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&test_run.stdout),
        String::from_utf8_lossy(&test_run.stderr)
    );

    let emit_c = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", "--emit-c", src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        emit_c.status.success(),
        "emit-c failed: {}",
        String::from_utf8_lossy(&emit_c.stderr)
    );
    let c_path = tmp_dir.join("main.c");

    let bin_san = tmp_dir.join("p7_bin_san");
    let cc = std::process::Command::new("gcc")
        .args([
            "-std=c99",
            "-O1",
            "-g",
            "-DCHANT_CHECKED_MATH",
            "-fsanitize=address,undefined",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_san)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "gcc -std=c99 asan/ubsan failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let out = std::process::Command::new(&bin_san).output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("b1;d1;d2;b3;d3;d4;|10|10|bcd|bcd|true|false"),
        "stdout:\n{stdout}"
    );

    // Verify recursion depth guard in debug build prints "Recursion depth exceeded"
    let rec_src = tmp_dir.join("rec.chs");
    let rec_code = r#"
task a(n: NUMBER) -> NUMBER:
    if [n] < 0:
        return 0
    return call b([n] + 1)

task b(n: NUMBER) -> NUMBER:
    if [n] < 0:
        return 0
    return call a([n] + 1)

r: call a(0)
show "[r]"
"#;
    std::fs::write(&rec_src, rec_code).unwrap();
    let rec_bin = tmp_dir.join("rec_bin");
    let build_rec = std::process::Command::new(CHANT_BIN)
        .current_dir(&tmp_dir)
        .args(["build", "--no-cache", rec_src.to_str().unwrap(), "-o", rec_bin.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        build_rec.status.success(),
        "build rec failed: {}",
        String::from_utf8_lossy(&build_rec.stderr)
    );
    let rec_out = std::process::Command::new(&rec_bin).output().unwrap();
    assert!(!rec_out.status.success(), "expected recursion guard exit");
    let rec_err = String::from_utf8_lossy(&rec_out.stderr);
    assert!(
        rec_err.contains("Recursion depth exceeded"),
        "expected 'Recursion depth exceeded', got stderr:\n{rec_err}"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
