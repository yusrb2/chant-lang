use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn chant_bin() -> &'static str {
    env!("CARGO_BIN_EXE_chant")
}

#[test]
fn e2e_oop_patterns_examples_run_cleanly() {
    let cases = [
        ("examples/oop-patterns/bank_account.chs", "Final balance: 400"),
        ("examples/oop-patterns/shapes.chs", "rect=20 tri=12"),
        ("examples/oop-patterns/game_entity.chs", "pos=(3,4) hp=75/100"),
    ];

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (rel, expected) in cases {
        let full = root.join(rel);
        let full_str = full.to_str().unwrap();
        let chk = Command::new(chant_bin())
            .args(["check", "--strict", full_str])
            .output()
            .expect("run chant check --strict");
        assert!(
            chk.status.success(),
            "chant check --strict failed for {rel}:\n{}",
            String::from_utf8_lossy(&chk.stderr)
        );

        let run = Command::new(chant_bin())
            .args(["run", full_str])
            .output()
            .expect("run chant run");
        assert!(
            run.status.success(),
            "chant run failed for {rel}:\n{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let stdout = String::from_utf8_lossy(&run.stdout);
        assert!(
            stdout.contains(expected),
            "expected `{expected}` in {rel} stdout, got: {stdout}"
        );
    }
}

#[test]
fn e2e_ufcs_respects_pure_annotation_audit() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = PathBuf::from(format!("/tmp/chant_ufcs_pure_{}_{nanos}.chs", std::process::id()));
    let src = r#"
task log_and_inc(x: NUMBER) -> NUMBER:
    show "effect=[x]"
    return [x] + 1

# @pure
task bad_pure(v: NUMBER) -> NUMBER:
    return v.log_and_inc()

out: call bad_pure(3)
show "[out]"
"#;
    fs::write(&tmp, src).unwrap();
    let chk = Command::new(chant_bin())
        .args(["check", tmp.to_str().unwrap()])
        .output()
        .expect("run chant check");
    let _ = fs::remove_file(&tmp);
    assert!(
        !chk.status.success(),
        "calling non-pure UFCS method inside # @pure must fail"
    );
    let stderr = String::from_utf8_lossy(&chk.stderr);
    assert!(
        stderr.contains("E014"),
        "expected E014 in stderr, got: {stderr}"
    );
}
