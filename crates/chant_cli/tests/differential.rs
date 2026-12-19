use std::process::Command;

fn assert_debug_release_identical(name: &str, src: &str, stdin_data: Option<&str>) {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_diff_{name}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let script = tmp_dir.join(format!("{name}.chs"));
    let dbg_bin = tmp_dir.join(format!("{name}_dbg"));
    let rel_bin = tmp_dir.join(format!("{name}_rel"));
    std::fs::write(&script, src).expect("write diff script");

    let dbg_build = Command::new(chant_bin)
        .args([
            "build",
            "--debug",
            "--no-cache",
            script.to_str().unwrap(),
            "-o",
            dbg_bin.to_str().unwrap(),
        ])
        .output()
        .expect("debug build");
    assert!(
        dbg_build.status.success(),
        "{name} debug build failed:\n{}",
        String::from_utf8_lossy(&dbg_build.stderr)
    );

    let rel_build = Command::new(chant_bin)
        .args([
            "build",
            "--release",
            "--no-cache",
            script.to_str().unwrap(),
            "-o",
            rel_bin.to_str().unwrap(),
        ])
        .output()
        .expect("release build");
    assert!(
        rel_build.status.success(),
        "{name} release build failed:\n{}",
        String::from_utf8_lossy(&rel_build.stderr)
    );

    let run_bin = |bin: &std::path::Path| {
        if let Some(input) = stdin_data {
            use std::io::Write;
            let mut child = Command::new(bin)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("spawn");
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            child.wait_with_output().unwrap()
        } else {
            Command::new(bin).output().unwrap()
        }
    };

    let dbg_out = run_bin(&dbg_bin);
    let rel_out = run_bin(&rel_bin);

    assert_eq!(dbg_out.status.code(), rel_out.status.code(), "{name} exit code mismatch");
    assert_eq!(
        String::from_utf8_lossy(&dbg_out.stdout),
        String::from_utf8_lossy(&rel_out.stdout),
        "{name} stdout mismatch"
    );
    assert_eq!(
        String::from_utf8_lossy(&dbg_out.stderr),
        String::from_utf8_lossy(&rel_out.stderr),
        "{name} stderr mismatch"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn differential_debug_vs_release_matrix() {
    assert_debug_release_identical(
        "tail_and_enum",
        r#"enum Mode:
    Fast
    Safe

task sum_down(n: NUMBER, acc: NUMBER) -> NUMBER:
    if [n] <= 0:
        return [acc]
    return call sum_down([n] - 1, [acc] + [n])

mut n: NUMBER = 1000
r: NUMBER = call sum_down([n], 0)
m: Mode = Mode.Safe
match [m]:
    Mode.Fast -> show "fast:[r]"
    Mode.Safe -> show "safe:[r]"
"#,
        None,
    );

    assert_debug_release_identical(
        "slice_bce_and_defer",
        r#"task count_chars(s: SLICE) -> NUMBER:
    defer show "done"
    mut c: NUMBER = 0
    each ch in [s]:
        if [ch] != "":
            c += 1
    return [c]

txt: TEXT = "chant-lang"
sub: SLICE = [txt][0..5]
res: NUMBER = call count_chars([sub])
show "len=[res]"
"#,
        None,
    );

    assert_debug_release_identical(
        "definite_assign_and_math",
        r#"task pick(flag: FLAG) -> NUMBER:
    out: NUMBER
    if [flag]:
        out = call wrapping_add(10, 32)
    else:
        out = 0
    return [out]

a: NUMBER = call pick(true)
b: NUMBER = call pick(false)
show "[a] [b]"
"#,
        None,
    );
}

#[test]
fn build_emit_c_and_timings_flags() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_emit_c_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let script = tmp_dir.join("sample.chs");
    let out_bin = tmp_dir.join("sample_bin");
    let out_c = tmp_dir.join("sample_out.c");
    std::fs::write(
        &script,
        r#"enum FlagKind:
    On
    Off

task tail_sum(n: NUMBER, acc: NUMBER, _u: ()) -> NUMBER:
    if [n] <= 0:
        return [acc]
    return call tail_sum([n] - 1, [acc] + [n], ())

mut k: NUMBER = 5
res: NUMBER = call tail_sum([k], 0, ())
show "[res]"
"#,
    )
    .expect("write sample.chs");

    let build = Command::new(chant_bin)
        .args([
            "build",
            "--no-cache",
            "--timings",
            &format!("--emit-c={}", out_c.display()),
            script.to_str().unwrap(),
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .expect("chant build --timings --emit-c");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let stdout = String::from_utf8_lossy(&build.stdout);
    for stage in [
        "Compile timings:",
        "Lexer:",
        "Parser:",
        "Type & Safety Analysis:",
        "Staged Lowering / IR:",
        "C Codegen:",
        "C Compiler (gcc):",
        "Total:",
    ] {
        assert!(stdout.contains(stage), "missing timing `{stage}` in:\n{stdout}");
    }

    let c_src = std::fs::read_to_string(&out_c).expect("read emitted C");
    assert!(c_src.contains("#line "), "missing #line directive in:\n{c_src}");
    assert!(c_src.contains("sample.chs"), "missing source filename in #line:\n{c_src}");
    assert!(c_src.contains("/* tail-call loop */"), "missing readable comment:\n{c_src}");
    assert!(c_src.contains("/* ZST () parameters eliminated */"), "missing ZST comment:\n{c_src}");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
