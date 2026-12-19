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
        format!(
            "import \"mod_a.chs\"\nimport \"mod_b.chs\"\nenv \"CHANT_INC_X\" or \"1\" -> raw\nto number [raw] -> [n] or:\n    n: 1\na: call fn_a([n])\nb: call fn_b([n])\ncalc sum = [a] + [b]\nshow \"sum=[sum] ({salt})\"\n"
        ),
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

#[test]
fn e2e_demand_paged_arena_trim_and_unbuffered_io() {
    let dir = temp_dir("arena_trim");
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    // 1. Test C runtime ChantBumpArena (4 MB demand-paged mmap, 1 KB write, trim, ASan/UBSan).
    let c_test = dir.join("test_arena.c");
    let c_bin = dir.join("test_arena");
    fs::write(
        &c_test,
        r#"#define _DEFAULT_SOURCE
#include <assert.h>
#include <string.h>
#include "runtime/chant_runtime.h"

int main(void) {
    ChantBumpArena a = chant_bump_create(4u * 1024u * 1024u);
    assert(a.buf != NULL);
    assert(a.cap >= 4u * 1024u * 1024u);

    char *p1 = (char *)chant_bump_alloc(&a, 1024u, 8u);
    assert(p1 != NULL);
    memset(p1, 'A', 1024u);

    /* Touch >64 KB so high_water exceeds trim threshold, then reset & trim */
    char *p2 = (char *)chant_bump_alloc(&a, 128u * 1024u, 8u);
    assert(p2 != NULL);
    p2[0] = 'Z';

    a.offset = 1024u;
    chant_bump_trim(&a);
    assert(p1[0] == 'A' && p1[1023] == 'A');

    chant_bump_reset(&a);
    assert(a.offset == 0u);
    chant_bump_destroy(&a);
    return 0;
}
"#,
    )
    .unwrap();

    let cc = Command::new("gcc")
        .args([
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-fsanitize=address,undefined",
            "-I",
            repo_root.to_str().unwrap(),
            "-I",
            repo_root.join("runtime").to_str().unwrap(),
            c_test.to_str().unwrap(),
            "-o",
            c_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile test_arena.c");
    assert!(
        cc.status.success(),
        "test_arena.c failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_c = Command::new(&c_bin).output().expect("run test_arena");
    assert!(run_c.status.success());

    // 2. Test Chant unbuffered fd I/O (short + >1024 byte string) and call arena_trim().
    let chs = dir.join("io_trim.chs");
    let long_s = "x".repeat(1500);
    fs::write(
        &chs,
        format!(
            "short_s: \"hello-fd\"\nlong_s: \"{long_s}\"\nshow \"[short_s]\"\nshow \"[long_s]\"\ncall arena_trim()\n"
        ),
    )
    .unwrap();
    let run_chs = Command::new(chant_bin())
        .args(["run", "--sanitize", chs.to_str().unwrap()])
        .output()
        .expect("run io_trim.chs");
    assert!(
        run_chs.status.success(),
        "io_trim.chs failed: {}",
        String::from_utf8_lossy(&run_chs.stderr)
    );
    let stdout = String::from_utf8_lossy(&run_chs.stdout);
    assert!(stdout.contains("hello-fd"));
    assert!(stdout.contains(&long_s));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_libc_musl_and_invalid_libc_flag() {
    let dir = temp_dir("musl_flag");
    let src = dir.join("hello.chs");
    let out = dir.join("hello_musl");
    fs::write(&src, "show \"musl-ok\"\n").unwrap();

    // Invalid --libc= value should always fail with [E012].
    let bad = Command::new(chant_bin())
        .args(["build", src.to_str().unwrap(), "--libc=dietlibc"])
        .output()
        .expect("run bad libc");
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("E012"));

    // --libc=musl should succeed if musl-gcc is installed, or emit clean [E012] diagnostic.
    let res = Command::new(chant_bin())
        .args([
            "build",
            src.to_str().unwrap(),
            "--libc=musl",
            "--release",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run musl build");
    if res.status.success() {
        let run = Command::new(&out).output().expect("run musl binary");
        assert!(run.status.success());
        assert!(String::from_utf8_lossy(&run.stdout).contains("musl-ok"));
    } else {
        assert!(String::from_utf8_lossy(&res.stderr).contains("E012"));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_asan_arena_redzone_and_use_after_reset() {
    let dir = temp_dir("asan_poison");
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    // 1. Overflow by 1 byte into 16-byte redzone must trigger ASan use-after-poison.
    let overflow_c = dir.join("overflow.c");
    let overflow_bin = dir.join("overflow");
    fs::write(
        &overflow_c,
        r#"#define _DEFAULT_SOURCE
#include "runtime/chant_runtime.h"
int main(void) {
    ChantBumpArena a = chant_bump_create(8192u);
    char *p = (char *)chant_bump_alloc(&a, 16u, 8u);
    p[16] = 'X'; /* 1 byte past allocation -> hits poisoned 16-byte redzone */
    chant_bump_destroy(&a);
    return 0;
}
"#,
    )
    .unwrap();
    let cc1 = Command::new("gcc")
        .args([
            "-std=c99",
            "-fsanitize=address,undefined",
            "-g",
            "-I",
            repo_root.to_str().unwrap(),
            "-I",
            repo_root.join("runtime").to_str().unwrap(),
            overflow_c.to_str().unwrap(),
            "-o",
            overflow_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile overflow.c");
    assert!(cc1.status.success(), "{}", String::from_utf8_lossy(&cc1.stderr));
    let r1 = Command::new(&overflow_bin).output().expect("run overflow");
    assert!(!r1.status.success(), "ASan should catch redzone overflow");
    let err1 = String::from_utf8_lossy(&r1.stderr);
    assert!(
        err1.contains("use-after-poison") || err1.contains("AddressSanitizer"),
        "expected ASan use-after-poison, got:\n{err1}"
    );

    // 2. Use-after-reset must trigger ASan use-after-poison.
    let uar_c = dir.join("uar.c");
    let uar_bin = dir.join("uar");
    fs::write(
        &uar_c,
        r#"#define _DEFAULT_SOURCE
#include "runtime/chant_runtime.h"
int main(void) {
    ChantBumpArena a = chant_bump_create(8192u);
    char *p = (char *)chant_bump_alloc(&a, 32u, 8u);
    p[0] = 'A';
    chant_bump_reset(&a);
    p[0] = 'B'; /* use-after-reset */
    chant_bump_destroy(&a);
    return 0;
}
"#,
    )
    .unwrap();
    let cc2 = Command::new("gcc")
        .args([
            "-std=c99",
            "-fsanitize=address,undefined",
            "-g",
            "-I",
            repo_root.to_str().unwrap(),
            "-I",
            repo_root.join("runtime").to_str().unwrap(),
            uar_c.to_str().unwrap(),
            "-o",
            uar_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile uar.c");
    assert!(cc2.status.success(), "{}", String::from_utf8_lossy(&cc2.stderr));
    let r2 = Command::new(&uar_bin).output().expect("run uar");
    assert!(!r2.status.success(), "ASan should catch use-after-reset");
    let err2 = String::from_utf8_lossy(&r2.stderr);
    assert!(
        err2.contains("use-after-poison") || err2.contains("AddressSanitizer"),
        "expected ASan use-after-poison, got:\n{err2}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_buf_writer_10k_lines_and_io_module() {
    let dir = temp_dir("buf_writer");
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let io_path = repo_root.join("stdlib/std/io.chs");
    let t_io = Command::new(chant_bin())
        .args(["test", io_path.to_str().unwrap()])
        .output()
        .expect("test std/io.chs");
    assert!(
        t_io.status.success(),
        "std/io.chs test failed: {}",
        String::from_utf8_lossy(&t_io.stderr)
    );

    let mass = dir.join("mass_bw.chs");
    fs::write(
        &mass,
        r#"
import "std/io"
w: call io_stdout_writer()
defer call io_close([w])
repeat 10000 times:
    _r: call io_write_str([w], "line\n")
"#,
    )
    .unwrap();
    let run = Command::new(chant_bin())
        .current_dir(&repo_root)
        .args(["run", mass.to_str().unwrap()])
        .output()
        .expect("run mass_bw.chs");
    assert!(
        run.status.success(),
        "mass_bw.chs failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let line_count = String::from_utf8_lossy(&run.stdout).lines().count();
    assert_eq!(line_count, 10000);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn e2e_release_strip_and_split_debuginfo() {
    let dir = temp_dir("split_dbg");
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = repo_root.join("examples/01_hello_vars.chs");
    let bin_rel = dir.join("app_rel");
    let bin_strip = dir.join("app_strip");
    let bin_split = dir.join("app_split");
    let dbg_split = dir.join("app_split.debug");

    let b1 = Command::new(chant_bin())
        .args(["build", src.to_str().unwrap(), "--release", "--no-cache", "-o", bin_rel.to_str().unwrap()])
        .output()
        .expect("build release");
    assert!(b1.status.success(), "{}", String::from_utf8_lossy(&b1.stderr));

    let b2 = Command::new(chant_bin())
        .args(["build", src.to_str().unwrap(), "--release", "--strip", "--no-cache", "-o", bin_strip.to_str().unwrap()])
        .output()
        .expect("build strip");
    assert!(b2.status.success(), "{}", String::from_utf8_lossy(&b2.stderr));

    let b3 = Command::new(chant_bin())
        .args(["build", src.to_str().unwrap(), "--release", "--split-debuginfo", "--no-cache", "-o", bin_split.to_str().unwrap()])
        .output()
        .expect("build split-debuginfo");
    assert!(b3.status.success(), "{}", String::from_utf8_lossy(&b3.stderr));

    assert!(dbg_split.is_file(), "expected app_split.debug to exist");
    let rel_size = fs::metadata(&bin_rel).unwrap().len();
    let strip_size = fs::metadata(&bin_strip).unwrap().len();
    assert!(
        strip_size <= rel_size,
        "stripped binary ({strip_size}) should not be larger than unstripped release ({rel_size})"
    );

    let _ = fs::remove_dir_all(&dir);
}
