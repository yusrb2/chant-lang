use std::process::Command;

#[test]
fn dx_inspect_fix_run_and_learn() {
    let chant_bin = env!("CARGO_BIN_EXE_chant");
    let tmp_dir = std::env::temp_dir().join(format!("chant_dx_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);

    // 1. chant inspect <file.chs> <Type>
    let inspect_file = tmp_dir.join("types.chs");
    std::fs::write(
        &inspect_file,
        "enum Color:\n    Red\n    Green\n    Blue\n\nc: Color = Color.Red\nshow \"[c]\"\n",
    )
    .expect("write types.chs");

    let insp_enum = Command::new(chant_bin)
        .args(["inspect", inspect_file.to_str().unwrap(), "Color"])
        .output()
        .expect("inspect Color");
    assert!(insp_enum.status.success());
    let insp_out = String::from_utf8_lossy(&insp_enum.stdout);
    assert!(insp_out.contains("typedef uint8_t chant_enum_Color"), "{insp_out}");
    assert!(insp_out.contains("offset | size | field / [PADDING]"), "{insp_out}");

    let insp_niche = Command::new(chant_bin)
        .args(["inspect", inspect_file.to_str().unwrap(), "Option<bool>"])
        .output()
        .expect("inspect Option<bool>");
    assert!(insp_niche.status.success());
    assert!(String::from_utf8_lossy(&insp_niche.stdout).contains("niche optimization"));

    let insp_zst = Command::new(chant_bin)
        .args(["inspect", inspect_file.to_str().unwrap(), "()"])
        .output()
        .expect("inspect ()");
    assert!(insp_zst.status.success());
    assert!(String::from_utf8_lossy(&insp_zst.stdout).contains("Zero-Sized Type (ZST)"));

    // 2. chant fix --dry-run and chant fix
    let fix_file = tmp_dir.join("fix_me.chs");
    let orig_fix = "count: 0\ncount += 1\nshow \"[count]\"\n";
    std::fs::write(&fix_file, orig_fix).expect("write fix_me.chs");

    let dry = Command::new(chant_bin)
        .args(["fix", "--dry-run", fix_file.to_str().unwrap()])
        .output()
        .expect("fix --dry-run");
    assert!(dry.status.success());
    let dry_out = String::from_utf8_lossy(&dry.stdout);
    assert!(dry_out.contains("-count: 0") && dry_out.contains("+mut count: 0"), "{dry_out}");
    assert_eq!(std::fs::read_to_string(&fix_file).unwrap(), orig_fix, "dry-run must not modify");

    let apply = Command::new(chant_bin)
        .args(["fix", fix_file.to_str().unwrap()])
        .output()
        .expect("fix apply");
    assert!(apply.status.success());
    let fixed_src = std::fs::read_to_string(&fix_file).unwrap();
    assert!(fixed_src.contains("mut count: 0"), "{fixed_src}");

    let strict_after = Command::new(chant_bin)
        .args(["check", "--strict", fix_file.to_str().unwrap()])
        .output()
        .expect("check --strict after fix");
    assert!(strict_after.status.success());

    // 3. Zero-config chant run in /tmp with -- args and non-zero exit code
    let run_file = tmp_dir.join("standalone.chs");
    std::fs::write(
        &run_file,
        "arg 1 -> [first] or stop \"missing\"\nshow \"got=[first]\"\nexit 7\n",
    )
    .expect("write standalone.chs");
    let run_out = Command::new(chant_bin)
        .current_dir(&tmp_dir)
        .args(["run", run_file.to_str().unwrap(), "--", "hello-arg"])
        .output()
        .expect("chant run");
    assert_eq!(run_out.status.code(), Some(7));
    assert_eq!(String::from_utf8_lossy(&run_out.stdout), "got=hello-arg\n");

    // 4. chant learn status & verify on temp copy
    let ex_src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("exercises");
    let status = Command::new(chant_bin)
        .args(["learn", "status", "--dir", ex_src.to_str().unwrap()])
        .output()
        .expect("learn status");
    assert!(status.status.success());
    let status_out = String::from_utf8_lossy(&status.stdout);
    assert!(status_out.contains("0/10 exercise(s) passing."), "{status_out}");

    let tmp_ex = tmp_dir.join("exercises");
    std::fs::create_dir_all(&tmp_ex).unwrap();
    let ex02_dst = tmp_ex.join("02_immutability.chs");
    std::fs::copy(ex_src.join("02_immutability.chs"), &ex02_dst).unwrap();

    let verify_fail = Command::new(chant_bin)
        .args(["learn", "verify", "--dir", tmp_ex.to_str().unwrap(), "02"])
        .output()
        .expect("learn verify fail");
    assert!(!verify_fail.status.success());

    std::fs::write(&ex02_dst, "mut count: 0\ncount += 1\nshow \"[count]\"\n").unwrap();
    let verify_ok = Command::new(chant_bin)
        .args(["learn", "verify", "--dir", tmp_ex.to_str().unwrap(), "02"])
        .output()
        .expect("learn verify ok");
    assert!(verify_ok.status.success());
    assert!(String::from_utf8_lossy(&verify_ok.stdout).contains("[PASS] 02_immutability.chs"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
