use std::process::Command;

#[test]
fn obs_bench_trace_mem_inspect_c_and_assert_eq() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_obs_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);

    let script = tmp_dir.join("obs.chs");
    std::fs::write(
        &script,
        r#"task add_nums(a: NUMBER, b: NUMBER) -> NUMBER:
    return [a] + [b]

task greet_user(name: TEXT) -> TEXT:
    return "hello-[name]"

test "add_nums_ok":
    assert_eq(call add_nums(2, 3), 5)

test "add_nums_fail":
    assert_eq(call add_nums(2, 3), 99)

bench "bench_add":
    x: NUMBER = call black_box(call add_nums(10, 20))
    _y: NUMBER = [x] + 1

bench "bench_greet":
    mut i: NUMBER = 0
    repeat 2 times:
        s: TEXT = call black_box(call greet_user("chant"))
        if [s] != "":
            i += 1

mut n: NUMBER = 5
g: TEXT = call greet_user("world")
r: NUMBER = call add_nums([n], 7)
show "[g] [r]"
"#,
    )
    .expect("write obs.chs");

    // 1. chant bench
    let bench = Command::new(chant_bin)
        .args(["bench", script.to_str().unwrap()])
        .output()
        .expect("chant bench");
    assert!(
        bench.status.success(),
        "bench failed: {}",
        String::from_utf8_lossy(&bench.stderr)
    );
    let bench_out = String::from_utf8_lossy(&bench.stdout);
    assert!(bench_out.contains("ns/op"), "{bench_out}");
    assert!(bench_out.contains("allocs/op"), "{bench_out}");
    assert!(bench_out.contains("bytes/op"), "{bench_out}");
    assert!(bench_out.contains("bench_add"), "{bench_out}");
    assert!(bench_out.contains("bench_greet"), "{bench_out}");

    // 2. chant run --trace-mem vs normal run
    let normal_run = Command::new(chant_bin)
        .args(["run", "--no-cache", script.to_str().unwrap()])
        .output()
        .expect("normal run");
    assert!(normal_run.status.success());
    assert!(
        !String::from_utf8_lossy(&normal_run.stderr).contains("[chant:trace-mem]"),
        "normal run must NOT print trace-mem"
    );

    let trace_run = Command::new(chant_bin)
        .args(["run", "--trace-mem", script.to_str().unwrap()])
        .output()
        .expect("trace-mem run");
    assert!(trace_run.status.success());
    assert_eq!(String::from_utf8_lossy(&trace_run.stdout), "hello-world 12\n");
    let trace_err = String::from_utf8_lossy(&trace_run.stderr);
    assert!(trace_err.contains("[chant:trace-mem]"), "{trace_err}");
    assert!(trace_err.contains("allocs="), "{trace_err}");
    assert!(trace_err.contains("peak_bytes="), "{trace_err}");
    assert!(trace_err.contains("arena_resets="), "{trace_err}");

    // 3. chant inspect --c <file> <fn_name>
    let insp_c = Command::new(chant_bin)
        .args(["inspect", "--c", script.to_str().unwrap(), "greet_user"])
        .output()
        .expect("inspect --c");
    assert!(insp_c.status.success());
    let insp_out = String::from_utf8_lossy(&insp_c.stdout);
    assert!(insp_out.contains("chant_task_greet_user("), "{insp_out}");
    assert!(!insp_out.contains("int main("), "should only print target fn:\n{insp_out}");

    // 4. chant test with --filter and assert_eq diff
    let test_pass = Command::new(chant_bin)
        .args(["test", "--filter", "add_nums_ok", script.to_str().unwrap()])
        .output()
        .expect("chant test --filter");
    assert!(
        test_pass.status.success(),
        "filtered test failed:\n{}\n{}",
        String::from_utf8_lossy(&test_pass.stdout),
        String::from_utf8_lossy(&test_pass.stderr)
    );
    assert!(String::from_utf8_lossy(&test_pass.stdout).contains("1 passed, 0 failed"));

    let test_fail = Command::new(chant_bin)
        .args(["test", script.to_str().unwrap()])
        .output()
        .expect("chant test all");
    assert!(!test_fail.status.success());
    let fail_out = String::from_utf8_lossy(&test_fail.stdout);
    assert!(fail_out.contains("expected 99, got 5"), "{fail_out}");
    assert!(fail_out.contains("1 passed, 1 failed"), "{fail_out}");

    // 5. chant build --release excludes test/bench blocks (0 bytes)
    let rel_bin = tmp_dir.join("obs_rel");
    let build_rel = Command::new(chant_bin)
        .args([
            "build",
            "--release",
            "--no-cache",
            script.to_str().unwrap(),
            "-o",
            rel_bin.to_str().unwrap(),
        ])
        .output()
        .expect("build --release");
    assert!(build_rel.status.success());
    let bin_bytes = std::fs::read(&rel_bin).expect("read release bin");
    let bin_str = String::from_utf8_lossy(&bin_bytes);
    assert!(!bin_str.contains("add_nums_fail"), "test block leaked into release binary");
    assert!(!bin_str.contains("bench_greet"), "bench block leaked into release binary");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
