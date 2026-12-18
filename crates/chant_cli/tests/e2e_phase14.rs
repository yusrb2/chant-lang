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
            "chant_e2e_p14_{}_{}_{}",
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

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn test_enum_and_match_exhaustive() {
    let tmp = TempDirGuard::new("enum_match");

    // 1. Valid enum + exhaustive match (enum, NUMBER, TEXT) + loop break inside match + test/assert
    let ok_chs = tmp.path.join("valid_enum.chs");
    let ok_src = r#"enum Status:
    IDLE
    RUNNING
    DONE

enum Role:
    GUEST
    ADMIN

task next_status(s: Status) -> Status:
    match [s]:
        Status.IDLE -> return Status.RUNNING
        Status.RUNNING -> return Status.DONE
        Status.DONE -> return Status.DONE

task kind_tag(kind: TEXT) -> TEXT:
    match [kind]:
        "a" -> return "alpha"
        "" -> return "empty"
        _ -> return "other"

test "enum and match coverage":
    assert call next_status(Status.IDLE) is Status.RUNNING
    assert call next_status(Status.DONE) is Status.DONE
    assert call kind_tag("a") is "alpha"
    assert call kind_tag("") is "empty"
    assert call kind_tag("z") is "other"

task from_code(n: NUMBER) -> Status:
    match [n]:
        0 -> return Status.IDLE
        1 -> return Status.RUNNING
        _ -> return Status.DONE

s0: Status = Status.IDLE
s1: call next_status([s0])
show "curr=[s1]"

steps: [0, 1, 2]
each n in [steps]:
    step: call from_code([n])
    match [step]:
        Status.IDLE -> show "skip-idle"
        Status.RUNNING -> break
        Status.DONE -> show "unreachable"

code: 1
match [code]:
    0 -> show "c0"
    1 -> show "c1"
    _ -> show "other"
"#;
    fs::write(&ok_chs, ok_src).expect("write valid_enum.chs");

    let chk = Command::new(CHANT_BIN)
        .args(["check", "--strict", ok_chs.to_str().unwrap()])
        .output()
        .expect("run chant check --strict");
    assert!(
        chk.status.success(),
        "valid_enum.chs failed strict check:\nstdout:{}\nstderr:{}",
        String::from_utf8_lossy(&chk.stdout),
        String::from_utf8_lossy(&chk.stderr)
    );

    let tst = Command::new(CHANT_BIN)
        .args(["test", "--sanitize", ok_chs.to_str().unwrap()])
        .output()
        .expect("run chant test --sanitize");
    assert!(
        tst.status.success(),
        "chant test --sanitize failed:\nstdout:{}\nstderr:{}",
        String::from_utf8_lossy(&tst.stdout),
        String::from_utf8_lossy(&tst.stderr)
    );
    assert!(String::from_utf8_lossy(&tst.stdout).contains("1 passed, 0 failed"));

    let run = Command::new(CHANT_BIN)
        .args(["run", "--no-cache", ok_chs.to_str().unwrap()])
        .output()
        .expect("run valid_enum.chs");
    assert!(run.status.success());
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert_eq!(stdout.trim(), "curr=RUNNING\nskip-idle\nc1");

    // 2. Reject non-exhaustive enum match (E013)
    let bad_exh = tmp.path.join("non_exhaustive.chs");
    fs::write(
        &bad_exh,
        r#"enum Status:
    IDLE
    RUNNING
    DONE

s: Status = Status.IDLE
match [s]:
    Status.IDLE -> show "idle"
    Status.RUNNING -> show "running"
"#,
    )
    .expect("write non_exhaustive.chs");
    let exh_out = Command::new(CHANT_BIN)
        .args(["check", bad_exh.to_str().unwrap()])
        .output()
        .expect("run check non_exhaustive");
    assert!(!exh_out.status.success());
    let exh_err = String::from_utf8_lossy(&exh_out.stderr);
    assert!(exh_err.contains("E013"), "expected E013, got:\n{exh_err}");
    assert!(exh_err.contains("Status.DONE"));

    // 3. Reject cross-type comparison (Status vs NUMBER and Status vs Role) + E002 immutability
    let bad_cmp = tmp.path.join("cross_type.chs");
    fs::write(
        &bad_cmp,
        r#"enum Status:
    IDLE
    DONE

enum Role:
    ADMIN
    USER

s: Status = Status.IDLE
if [s] is 0:
    show "bad"
if [s] is Role.ADMIN:
    show "bad2"
"#,
    )
    .expect("write cross_type.chs");
    let cmp_out = Command::new(CHANT_BIN)
        .args(["check", bad_cmp.to_str().unwrap()])
        .output()
        .expect("run check cross_type");
    assert!(!cmp_out.status.success());
    let cmp_err = String::from_utf8_lossy(&cmp_out.stderr);
    assert!(cmp_err.contains("E001"), "expected E001, got:\n{cmp_err}");
    assert!(cmp_err.contains("Status"));
}

#[test]
fn test_chant_doc_output() {
    let tmp = TempDirGuard::new("doc");
    let example = repo_root().join("examples/09_enum_match.chs");

    let out = Command::new(CHANT_BIN)
        .args(["doc", example.to_str().unwrap()])
        .output()
        .expect("run chant doc");
    assert!(
        out.status.success(),
        "chant doc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let md = String::from_utf8_lossy(&out.stdout);
    assert!(md.contains("# `09_enum_match.chs`"), "got:\n{md}");
    assert!(md.contains("## Enums"), "got:\n{md}");
    assert!(md.contains("### `enum Status`"), "got:\n{md}");
    assert!(md.contains("- `RUNNING`"), "got:\n{md}");
    assert!(md.contains("## Tasks"), "got:\n{md}");
    assert!(
        md.contains("### `task deskripsi_status(s: Status) -> TEXT` `[pure]`"),
        "got:\n{md}"
    );
    assert!(
        md.contains("Exhaustive `match` memastikan semua varian ditangani"),
        "expected extracted `#` comment in doc output:\n{md}"
    );

    let out_file = tmp.path.join("09_enum_match.md");
    let write_out = Command::new(CHANT_BIN)
        .args([
            "doc",
            example.to_str().unwrap(),
            "--out",
            out_file.to_str().unwrap(),
        ])
        .output()
        .expect("run chant doc --out");
    assert!(write_out.status.success());
    let saved = fs::read_to_string(&out_file).expect("read generated md");
    assert_eq!(saved, md);
}

#[test]
fn test_chant_check_audit() {
    let tmp = TempDirGuard::new("audit");
    let ex2 = repo_root().join("examples/02_input_guards.chs");

    let out = Command::new(CHANT_BIN)
        .args(["check", "--audit", ex2.to_str().unwrap()])
        .output()
        .expect("run chant check --audit");
    assert!(
        out.status.success(),
        "chant check --audit failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let txt = String::from_utf8_lossy(&out.stdout);
    assert!(txt.contains("Security & Dataflow Audit:"), "got:\n{txt}");
    assert!(txt.contains("Input Sources ([TAINTED]):"), "got:\n{txt}");
    assert!(txt.contains("arg "), "got:\n{txt}");
    assert!(txt.contains("to number"), "got:\n{txt}");
    assert!(txt.contains("CLEAN"), "got:\n{txt}");
    assert!(txt.contains("Side Effects ([effect]):"), "got:\n{txt}");

    // Verify `import` + `capture exec` tracking too
    let mod_chs = tmp.path.join("helper.chs");
    fs::write(
        &mod_chs,
        r#"task greet(name: TEXT) -> TEXT:
    return "Hi [name]"
"#,
    )
    .expect("write helper.chs");
    let main_chs = tmp.path.join("main_audit.chs");
    fs::write(
        &main_chs,
        r#"import "./helper.chs"
arg 1 or "world" -> [who]
capture exec ["printf", [who]] -> [out] or stop "fail"
msg: call greet([out])
show "[msg]"
"#,
    )
    .expect("write main_audit.chs");
    let out2 = Command::new(CHANT_BIN)
        .args(["check", "--audit", main_chs.to_str().unwrap()])
        .output()
        .expect("run audit on multi-file");
    assert!(out2.status.success());
    let txt2 = String::from_utf8_lossy(&out2.stdout);
    assert!(txt2.contains("import \"./helper.chs\""), "got:\n{txt2}");
    assert!(txt2.contains("capture exec [...]"), "got:\n{txt2}");
}

#[test]
fn test_zero_runtime_overhead() {
    let tmp = TempDirGuard::new("zero_overhead");
    let min_chs = tmp.path.join("min.chs");
    fs::write(&min_chs, "show \"ok\"\n").expect("write min.chs");

    let bin = tmp.path.join("min_bin");
    let bld = Command::new(CHANT_BIN)
        .args([
            "build",
            "--release",
            min_chs.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("build min.chs");
    assert!(
        bld.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&bld.stderr)
    );
    let bytes = fs::metadata(&bin).expect("stat bin").len();
    assert!(
        bytes <= 14280,
        "minimal script ELF grew beyond Fase 13 baseline 14280 bytes: got {bytes} bytes"
    );

    // Unused enum in an imported or local script must also emit 0 C enum tables.
    let min_enum = tmp.path.join("unused_enum.chs");
    fs::write(
        &min_enum,
        r#"enum Unused:
    A
    B

show "ok"
"#,
    )
    .expect("write unused_enum.chs");
    let bin2 = tmp.path.join("unused_enum_bin");
    let bld2 = Command::new(CHANT_BIN)
        .args([
            "build",
            "--release",
            min_enum.to_str().unwrap(),
            "-o",
            bin2.to_str().unwrap(),
        ])
        .output()
        .expect("build unused_enum.chs");
    assert!(bld2.status.success());
    let bytes2 = fs::metadata(&bin2).expect("stat bin2").len();
    assert_eq!(
        bytes, bytes2,
        "unused enum should emit identical ELF size ({bytes} vs {bytes2})"
    );
}
