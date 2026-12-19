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

#[test]
fn e2e_incremental_module_build_cache() {
    let dir = temp_dir("inc_cache");
    let salt = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .subsec_nanos()
        % 1000;
    let out_bin = dir.join("app_bin");
    fs::write(
        dir.join("mod_a.chs"),
        format!("task fn_a(x: NUMBER) -> NUMBER:\n    return [x] + 10 + {salt}\n"),
    )
    .unwrap();
    fs::write(
        dir.join("mod_b.chs"),
        format!("task fn_b(x: NUMBER) -> NUMBER:\n    return [x] + 20 + {salt}\n"),
    )
    .unwrap();
    fs::write(
        dir.join("main.chs"),
        "import \"mod_a.chs\"\nimport \"mod_b.chs\"\nenv \"CHANT_INC_X\" or \"1\" -> raw\nto number [raw] -> [n] or:\n    n: 1\na: call fn_a([n])\nb: call fn_b([n])\ncalc sum = [a] + [b]\nshow \"sum=[sum]\"\n",
    )
    .unwrap();

    let b1 = Command::new(chant_bin())
        .current_dir(&dir)
        .args(["build", "main.chs", "--timings", "-o", out_bin.to_str().unwrap()])
        .output()
        .expect("build 1");
    assert!(b1.status.success(), "build 1 failed: {}", String::from_utf8_lossy(&b1.stderr));
    let out1 = String::from_utf8_lossy(&b1.stdout);
    assert!(out1.contains("modules: 3 compiled, 0 cached"), "expected 3 compiled, got:\n{out1}");

    let b2 = Command::new(chant_bin())
        .current_dir(&dir)
        .args(["build", "main.chs", "--timings", "-o", out_bin.to_str().unwrap()])
        .output()
        .expect("build 2");
    assert!(b2.status.success(), "build 2 failed: {}", String::from_utf8_lossy(&b2.stderr));
    let out2 = String::from_utf8_lossy(&b2.stdout);
    assert!(out2.contains("modules: 0 compiled, 3 cached"), "expected 0 compiled / 3 cached, got:\n{out2}");

    // Modify only mod_a.chs body (signature unchanged) -> only 1 module should recompile.
    fs::write(
        dir.join("mod_a.chs"),
        format!("task fn_a(x: NUMBER) -> NUMBER:\n    return [x] + 15 + {salt}\n"),
    )
    .unwrap();
    let b3 = Command::new(chant_bin())
        .current_dir(&dir)
        .args(["build", "main.chs", "--timings", "-o", out_bin.to_str().unwrap()])
        .output()
        .expect("build 3");
    assert!(b3.status.success(), "build 3 failed: {}", String::from_utf8_lossy(&b3.stderr));
    let out3 = String::from_utf8_lossy(&b3.stdout);
    assert!(out3.contains("modules: 1 compiled, 2 cached"), "expected 1 compiled / 2 cached, got:\n{out3}");

    let run = Command::new(&out_bin).output().expect("run rebuilt binary");
    assert!(run.status.success());
    let expected = 37 + 2 * salt;
    assert!(String::from_utf8_lossy(&run.stdout).contains(&format!("sum={expected}")));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_result_map_err_try_and_defer_must_close() {
    let dir = temp_dir("map_err");
    let main_path = dir.join("main.chs");
    fs::write(
        &main_path,
        r#"
enum IoErr:
    NOT_FOUND

enum AppErr:
    IO
    BAD_INPUT

#[must_close]
task open_res(name: TEXT) -> TEXT:
    return [name]

task close_res(h: TEXT):
    show "closed:[h]"

task read_num(ok_flag: FLAG) -> Result<NUMBER, IoErr>:
    if not [ok_flag]:
        return Err(IoErr.NOT_FOUND)
    return Ok(42)

task wrap_io(e: IoErr) -> AppErr:
    return AppErr.IO

task process(flag: FLAG) -> Result<NUMBER, AppErr>:
    h: call open_res("db")
    defer call close_res([h])
    val: call read_num([flag]).map_err(wrap_io)?
    return Ok([val] + 1)

task process_variant(flag: FLAG) -> Result<NUMBER, AppErr>:
    h: call open_res("cfg")
    defer call close_res([h])
    val: call read_num([flag]).map_err(AppErr.BAD_INPUT)?
    return Ok([val])

r1: call process(true)
r2: call process(false)
r3: call process_variant(false)
stop "r1 failed" if not [r1].is_ok()
stop "r2 failed" if [r2].is_ok()
stop "r3 failed" if [r3].is_ok()
show "done"
"#,
    )
    .unwrap();

    let run = Command::new(chant_bin())
        .args(["run", "--sanitize", main_path.to_str().unwrap()])
        .output()
        .expect("run map_err with sanitize");
    assert!(
        run.status.success(),
        "chant run --sanitize failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("closed:db"), "expected defer cleanup on db: {stdout}");
    assert!(stdout.contains("closed:cfg"), "expected defer cleanup on cfg: {stdout}");
    assert!(stdout.contains("done"), "expected done: {stdout}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_derive_debug_eq_clone_and_rejection() {
    let dir = temp_dir("derive");
    let ok_path = dir.join("ok.chs");
    fs::write(
        &ok_path,
        r#"
#[derive(Debug, Eq, Clone)]
enum Color:
    RED
    GREEN

c1: Color.RED
c2: [c1].clone()
same: [c1].eq([c2])
lbl: [c1].debug()
show "[lbl] [same]"
"#,
    )
    .unwrap();

    let run = Command::new(chant_bin())
        .args(["run", ok_path.to_str().unwrap()])
        .output()
        .expect("run derive ok");
    assert!(run.status.success(), "derive ok failed: {}", String::from_utf8_lossy(&run.stderr));
    assert!(String::from_utf8_lossy(&run.stdout).contains("RED true"));

    let bad_trait = dir.join("bad_trait.chs");
    fs::write(&bad_trait, "#[derive(Serialize)]\nenum X:\n    A\n").unwrap();
    let chk = Command::new(chant_bin())
        .args(["check", bad_trait.to_str().unwrap()])
        .output()
        .expect("check bad derive");
    assert!(!chk.status.success());
    assert!(String::from_utf8_lossy(&chk.stderr).contains("P059"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_utf8_and_heterogeneous_dispatch() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let utf8_path = repo_root.join("stdlib/std/utf8.chs");
    let t_utf8 = Command::new(chant_bin())
        .args(["test", utf8_path.to_str().unwrap()])
        .output()
        .expect("test std/utf8");
    assert!(
        t_utf8.status.success(),
        "utf8 test failed: {}",
        String::from_utf8_lossy(&t_utf8.stderr)
    );

    let het_path = repo_root.join("examples/heterogeneous_dispatch.chs");
    let chk = Command::new(chant_bin())
        .args(["check", "--strict", het_path.to_str().unwrap()])
        .output()
        .expect("check heterogeneous_dispatch");
    assert!(chk.status.success(), "check failed: {}", String::from_utf8_lossy(&chk.stderr));
    let run = Command::new(chant_bin())
        .args(["run", het_path.to_str().unwrap()])
        .output()
        .expect("run heterogeneous_dispatch");
    assert!(run.status.success());
    assert!(String::from_utf8_lossy(&run.stdout).contains("req#1:auth_ok:rate_ok:logged"));
}
