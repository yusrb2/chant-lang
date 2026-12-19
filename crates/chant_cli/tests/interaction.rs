use std::process::Command;

fn run_sanitized_interaction(name: &str, src: &str, expected_stdout: &str) {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_interact_{name}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let script = tmp_dir.join(format!("{name}.chs"));
    std::fs::write(&script, src).expect("write interaction script");

    let check = Command::new(chant_bin)
        .args(["check", "--strict", script.to_str().unwrap()])
        .output()
        .expect("chant check --strict");
    assert!(
        check.status.success(),
        "{name} failed `chant check --strict`:\n{}",
        String::from_utf8_lossy(&check.stderr)
    );

    let run = Command::new(chant_bin)
        .args(["run", "--sanitize", script.to_str().unwrap()])
        .output()
        .expect("chant run --sanitize");
    assert!(
        run.status.success(),
        "{name} failed `chant run --sanitize`:\nstderr:\n{}\nstdout:\n{}",
        String::from_utf8_lossy(&run.stderr),
        String::from_utf8_lossy(&run.stdout)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        expected_stdout,
        "{name} unexpected stdout"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn interaction_1_must_close_defer_early_return_and_zst() {
    let src = r#"#[must_close]
task open_res(id: NUMBER) -> NUMBER:
    return [id]

task close_res(h: NUMBER):
    show "closed=[h]"

task process(early: FLAG, _u: ()) -> NUMBER:
    h: NUMBER = call open_res(42)
    defer call close_res([h])
    if [early]:
        return 1
    return 2

u1: () = ()
a: NUMBER = call process(true, [u1])
b: NUMBER = call process(false, [u1])
show "[a] [b]"
"#;
    run_sanitized_interaction(
        "must_close_defer_early_return",
        src,
        "closed=42\nclosed=42\n1 2\n",
    );
}

#[test]
fn interaction_2_enum_uint8_let_else_switch_and_slice() {
    let src = r#"enum Kind:
    Header
    Body
    Footer

task classify(k: Kind, line: TEXT) -> TEXT:
    let Kind.Header = [k] else:
        return "non-header"
    head: SLICE = [line][0..3]
    match [k]:
        Kind.Header -> return "hdr:[head]"
        Kind.Body -> return "body"
        Kind.Footer -> return "foot"

a: TEXT = call classify(Kind.Header, "GET /index")
b: TEXT = call classify(Kind.Body, "payload")
show "[a]|[b]"
"#;
    run_sanitized_interaction("enum_let_else_slice", src, "hdr:GET|non-header\n");
}

#[test]
fn interaction_3_pure_slice_restrict_and_bce_loop() {
    let src = r#"task count_non_empty(s: SLICE, tag: TEXT) -> NUMBER:
    mut n: NUMBER = 0
    each ch in [s]:
        if [ch] != "":
            n += 1
    if [tag] is "ok":
        return [n]
    return 0

raw: TEXT = "chant-lang"
sub: SLICE = [raw][0..5]
res: NUMBER = call count_non_empty([sub], "ok")
show "[res]"
"#;
    run_sanitized_interaction("pure_slice_bce", src, "5\n");
}

#[test]
fn interaction_4_tail_call_with_active_defer_does_not_skip_cleanup() {
    let src = r#"task countdown_with_defer(n: NUMBER) -> NUMBER:
    defer show "exit=[n]"
    if [n] <= 0:
        return 0
    return call countdown_with_defer([n] - 1)

start_n: NUMBER = 2
res: NUMBER = call countdown_with_defer([start_n])
show "done=[res]"
"#;
    let checked = chant_core::compile_frontend(src).expect("frontend");
    let c_code = chant_codegen::c_backend::emit_c(&checked);
    assert!(
        !c_code.contains("goto __chant_tail_start;"),
        "tail-call goto must NOT be emitted when defer is active:\n{c_code}"
    );
    run_sanitized_interaction(
        "tail_call_defer",
        src,
        "exit=0\nexit=1\nexit=2\ndone=0\n",
    );
}

#[test]
fn interaction_5_move_semantics_must_close_clone_each_and_definite_assign() {
    let src = r#"#[must_close]
task acquire(id: NUMBER) -> NUMBER:
    return [id]

task close(h: NUMBER):
    show "free=[h]"

enum Route:
    Fast
    Slow

task run_flow(r: Route) -> NUMBER:
    h1: NUMBER = call acquire(7)
    h2: NUMBER = [h1].clone()
    h3: NUMBER = [h1]
    out: NUMBER
    match [r]:
        Route.Fast -> out = [h2] + 10
        Route.Slow -> out = [h2] + 20
    items: LIST<NUMBER> = [1, 2, 3]
    mut acc: NUMBER = [out]
    each it in [items]:
        acc += [it]
    call close([h2])
    call close([h3])
    return [acc]

ans: NUMBER = call run_flow(Route.Fast)
show "ans=[ans]"
"#;
    run_sanitized_interaction(
        "move_clone_each_def_assign",
        src,
        "free=7\nfree=7\nans=23\n",
    );
}
