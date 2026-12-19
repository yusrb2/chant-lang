use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn chant_bin() -> &'static str {
    env!("CARGO_BIN_EXE_chant")
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("chant_rw_{tag}_{nanos}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn e2e_generics_monomorphization_and_contracts() {
    let dir = temp_dir("generics");
    let src_path = dir.join("main.chs");
    fs::write(
        &src_path,
        r#"
contract Describable:
    describe

task describe(n: NUMBER) -> TEXT:
    return "num:[n]"

task echo_any<T>(val: T) -> T:
    return [val]

task show_described<T: Describable>(item: T) -> TEXT:
    return call describe([item])

n1: call echo_any(7)
s1: call echo_any("ok")
d1: call show_described([n1])
show "[s1] [d1]"
"#,
    )
    .unwrap();

    let out = Command::new(chant_bin())
        .args(["run", src_path.to_str().unwrap()])
        .output()
        .expect("run chant run");
    assert!(
        out.status.success(),
        "chant run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("ok num:7"), "unexpected stdout: {stdout}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_pkg_toml_path_dep_vendor_and_lock() {
    let root = temp_dir("pkg");
    let lib_dir = root.join("mylib");
    let app_dir = root.join("myapp");
    fs::create_dir_all(&lib_dir).unwrap();
    fs::create_dir_all(&app_dir).unwrap();

    fs::write(
        lib_dir.join("chant.toml"),
        "[package]\nname = \"mylib\"\nversion = \"0.1.0\"\n\n[dependencies]\n",
    )
    .unwrap();
    fs::write(
        lib_dir.join("greet.chs"),
        "task hello_pkg(who: TEXT) -> TEXT:\n    return \"hello [who]\"\n",
    )
    .unwrap();

    fs::write(
        app_dir.join("chant.toml"),
        "[package]\nname = \"myapp\"\nversion = \"0.1.0\"\nentry = \"main.chs\"\n\n[dependencies]\nmylib = { path = \"../mylib\" }\n",
    )
    .unwrap();
    fs::write(
        app_dir.join("main.chs"),
        "import \"mylib/greet.chs\"\nmsg: call hello_pkg(\"chant\")\nshow \"[msg]\"\n",
    )
    .unwrap();

    let sync = Command::new(chant_bin())
        .current_dir(&app_dir)
        .args(["sync"])
        .output()
        .expect("run chant sync");
    assert!(
        sync.status.success(),
        "chant sync failed: {}",
        String::from_utf8_lossy(&sync.stderr)
    );

    let vendor = Command::new(chant_bin())
        .current_dir(&app_dir)
        .args(["vendor"])
        .output()
        .expect("run chant vendor");
    assert!(
        vendor.status.success(),
        "chant vendor failed: {}",
        String::from_utf8_lossy(&vendor.stderr)
    );
    assert!(app_dir.join("chant.lock").is_file());
    assert!(app_dir.join("vendor/mylib/greet.chs").is_file());

    let run = Command::new(chant_bin())
        .current_dir(&app_dir)
        .args(["run", "main.chs"])
        .output()
        .expect("run vendored app");
    assert!(
        run.status.success(),
        "chant run failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("hello chant"), "unexpected stdout: {stdout}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn e2e_stdlib_time_os_net_and_sqlite_wrapper() {
    let dir = temp_dir("stdlib");
    let main_path = dir.join("app.chs");
    fs::write(
        &main_path,
        r#"
import "std/time"
import "std/os"
import "std/net"

dur: call time_format_duration(125)
joined: call os_join_path("/var", "log")
addr: call net_format_addr("127.0.0.1", 8080)
conn: call net_open("127.0.0.1", 8080)
defer call net_close([conn])
show "[dur] | [joined] | [addr]"
"#,
    )
    .unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let run = Command::new(chant_bin())
        .current_dir(&repo_root)
        .args(["run", main_path.to_str().unwrap()])
        .output()
        .expect("run stdlib consumer");
    assert!(
        run.status.success(),
        "chant run failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        stdout.contains("2m 5s | /var/log | 127.0.0.1:8080"),
        "unexpected stdout: {stdout}"
    );

    let sqlite = repo_root.join("examples/sqlite_wrapper.chs");
    let chk = Command::new(chant_bin())
        .args(["check", "--strict", sqlite.to_str().unwrap()])
        .output()
        .expect("check sqlite_wrapper.chs");
    assert!(
        chk.status.success(),
        "sqlite_wrapper.chs failed check: {}",
        String::from_utf8_lossy(&chk.stderr)
    );

    let _ = fs::remove_dir_all(&dir);
}
