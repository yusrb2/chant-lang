use std::fs;
use std::path::PathBuf;
use std::process::{self, Command};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let pid = process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = PathBuf::from(format!("/tmp/chant_e2e_p15_{label}_{pid}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn test_pure_annotation_violation_diagnostic() {
    let dir = temp_dir("pure_diag");
    let src = dir.join("pure_bad.chs");
    fs::write(
        &src,
        "# Check positive\n# @pure\ntask is_pos(n: NUMBER) -> FLAG:\n    show \"debug\"\n    return [n] > 0\n",
    )
    .expect("write src");

    let chant = env!("CARGO_BIN_EXE_chant");
    let out = Command::new(chant)
        .args(["check", "--strict", src.to_str().unwrap()])
        .output()
        .expect("run chant check");
    assert!(!out.status.success(), "expected non-zero exit code");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("[E014]"), "stderr: {stderr}");
    assert!(stderr.contains("pure_bad.chs:4:"), "stderr: {stderr}");
    assert!(stderr.contains("^"), "stderr: {stderr}");
    assert!(stderr.contains("Reason:"), "stderr: {stderr}");
    assert!(stderr.contains("How to fix:"), "stderr: {stderr}");
    assert!(stderr.contains("show"), "stderr: {stderr}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_incremental_build_and_test_cache() {
    let dir = temp_dir("inc_cache");
    let cache_dir = dir.join("cache");
    let src = dir.join("app.chs");
    let bin = dir.join("app_bin");
    fs::write(
        &src,
        "task add_one(x: NUMBER) -> NUMBER:\n    return [x] + 1\n\ntest \"add_one\":\n    assert call add_one(4) is 5\n\nshow \"ok\"\n",
    )
    .expect("write src");

    let chant = env!("CARGO_BIN_EXE_chant");

    // 1. Cold build (--no-cache forces compile, still populates cache if omitted; first normal build populates)
    let cold = Command::new(chant)
        .env("XDG_CACHE_HOME", &cache_dir)
        .args([
            "build",
            "--stats",
            src.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("cold build");
    assert!(cold.status.success(), "cold build failed: {}", String::from_utf8_lossy(&cold.stderr));
    let cold_out = String::from_utf8_lossy(&cold.stdout);
    assert!(!cold_out.contains("cached=true"), "cold build shouldn't hit cache: {cold_out}");

    // 2. Warm cached build
    let warm = Command::new(chant)
        .env("XDG_CACHE_HOME", &cache_dir)
        .args([
            "build",
            "--stats",
            src.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("warm build");
    assert!(warm.status.success());
    let warm_out = String::from_utf8_lossy(&warm.stdout);
    assert!(warm_out.contains("[cached]"), "expected [cached]: {warm_out}");
    assert!(warm_out.contains("cached=true"), "expected cached=true: {warm_out}");

    // 3. --no-cache forces full rebuild
    let forced = Command::new(chant)
        .env("XDG_CACHE_HOME", &cache_dir)
        .args([
            "build",
            "--no-cache",
            "--stats",
            src.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("no-cache build");
    assert!(forced.status.success());
    let forced_out = String::from_utf8_lossy(&forced.stdout);
    assert!(!forced_out.contains("cached=true"), "expected rebuild: {forced_out}");

    // 4. Cached `chant test`
    let t1 = Command::new(chant)
        .env("XDG_CACHE_HOME", &cache_dir)
        .args(["test", src.to_str().unwrap()])
        .output()
        .expect("test 1");
    assert!(t1.status.success());
    let t2 = Command::new(chant)
        .env("XDG_CACHE_HOME", &cache_dir)
        .args(["test", src.to_str().unwrap()])
        .output()
        .expect("test 2");
    assert!(t2.status.success());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_zero_copy_slice_interop_and_sanitize() {
    let dir = temp_dir("slice_ffi");
    let src = dir.join("slice_demo.chs");
    let bin = dir.join("slice_bin");
    fs::write(
        &src,
        "task has_prefix(buf: SLICE, pre: SLICE) -> FLAG:\n    if [buf] is empty:\n        return false\n    return [buf] starts with [pre]\n\ntask slice_len(buf: SLICE) -> NUMBER:\n    calc count of [buf] -> [n]\n    return [n]\n\ntest \"zero-copy slice ops\":\n    msg: TEXT = \"hello-chant\"\n    view: SLICE = [msg]\n    assert call has_prefix([view], \"hello\") is true\n    assert call has_prefix(\"world\", \"hello\") is false\n    assert call slice_len([view]) is 11\n\ns: SLICE = \"slice-ok\"\nshow \"[s]\"\n",
    )
    .expect("write src");

    let chant = env!("CARGO_BIN_EXE_chant");
    let t = Command::new(chant)
        .args(["test", "--sanitize", "--no-cache", src.to_str().unwrap()])
        .output()
        .expect("chant test slice");
    assert!(
        t.status.success(),
        "slice test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&t.stdout),
        String::from_utf8_lossy(&t.stderr)
    );

    let b = Command::new(chant)
        .args(["build", "--no-cache", src.to_str().unwrap(), "-o", bin.to_str().unwrap()])
        .output()
        .expect("build slice");
    assert!(b.status.success());
    let run = Command::new(&bin).output().expect("run slice bin");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "slice-ok");

    let _ = fs::remove_dir_all(&dir);
}
