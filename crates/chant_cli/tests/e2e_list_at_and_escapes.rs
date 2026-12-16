use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nanos));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn e2e_list_at_bracket_escapes_and_colon_params() {
    let chant = env!("CARGO_BIN_EXE_chant");
    let dir = unique_temp_dir("chant_list_at_ok");
    let script = dir.join("valid.chs");

    let src = r#"task get_col(row: TEXT, idx: NUMBER, fallback: TEXT) -> TEXT:
    cols: split [row] by "\t"
    val: at [idx] in [cols] or [fallback]
    return [val]

raw: "\[host-alpha\]\t192.168.1.10"
clean: replace "\[" with "" in [raw]
clean2: replace "\]" with "" in [clean]
host: get_col([clean2], 0, "unknown")
bcast: get_col([clean2], 2, "255.255.255.255")
neg_val: get_col([clean2], -1, "neg-fallback")
nums: [10, 20, 30]
second: at 1 in [nums]
missing_num: at 9 in [nums]
ansi: "\e\[0m"
has_ansi_bracket: [ansi] contains "\[0m"
show "[host]|[bcast]|[neg_val]|[second]|[missing_num]|[has_ansi_bracket]"
"#;
    fs::write(&script, src).expect("write valid.chs");

    let peek = Command::new(chant)
        .args(["peek", "--to", "ir", script.to_str().unwrap()])
        .output()
        .expect("run chant peek");
    assert!(
        peek.status.success(),
        "chant peek failed: {}",
        String::from_utf8_lossy(&peek.stderr)
    );

    let run = Command::new(chant)
        .args(["run", script.to_str().unwrap()])
        .output()
        .expect("run chant run");
    assert!(
        run.status.success(),
        "chant run failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "host-alpha|255.255.255.255|neg-fallback|20|0|true"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_list_at_type_lock_and_taint_propagation() {
    let chant = env!("CARGO_BIN_EXE_chant");
    let dir = unique_temp_dir("chant_list_at_err");

    // 1. Non-numeric index must fail with E001
    let bad_idx = dir.join("bad_idx.chs");
    fs::write(
        &bad_idx,
        "items: [\"a\", \"b\"]\nx: at \"0\" in [items]\nshow [x]\n",
    )
    .unwrap();
    let out_idx = Command::new(chant)
        .args(["check", bad_idx.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out_idx.status.success());
    assert!(String::from_utf8_lossy(&out_idx.stderr).contains("E001"));

    // 2. Mismatched `or` fallback type must fail with E001
    let bad_def = dir.join("bad_def.chs");
    fs::write(
        &bad_def,
        "items: [\"a\", \"b\"]\nx: at 1 in [items] or 42\nshow [x]\n",
    )
    .unwrap();
    let out_def = Command::new(chant)
        .args(["check", bad_def.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out_def.status.success());
    assert!(String::from_utf8_lossy(&out_def.stderr).contains("E001"));

    // 3. Taint from list must propagate through `at` into shell `run` (E006)
    let tainted = dir.join("tainted.chs");
    fs::write(
        &tainted,
        "env \"USER\" into [raw_env] or stop \"missing\"\nparts: split [raw_env] by \":\"\nfirst: at 0 in [parts] or \"nobody\"\nrun \"echo [first]\" or stop \"failed\"\n",
    )
    .unwrap();
    let out_taint = Command::new(chant)
        .args(["check", tainted.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out_taint.status.success());
    assert!(String::from_utf8_lossy(&out_taint.stderr).contains("E006"));

    let _ = fs::remove_dir_all(&dir);
}
