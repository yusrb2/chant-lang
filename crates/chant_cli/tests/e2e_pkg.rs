use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn chant_bin() -> &'static str {
    env!("CARGO_BIN_EXE_chant")
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = PathBuf::from(format!(
            "/tmp/test-chant-pkg-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn e2e_pkg_init_add_sync_vendor_build_and_clean() {
    let repo_dir = TempDir::new("repo");
    let app_dir = TempDir::new("app");
    let xdg_cache = TempDir::new("xdg");

    // 1. Create a local Git package repository with tag v0.1.0
    fs::create_dir_all(repo_dir.path.join("lib")).unwrap();
    fs::write(
        repo_dir.path.join("lib/greet.chs"),
        "# @pure\ntask greet_msg(who: TEXT) -> TEXT:\n    return \"Hello, [who]!\"\n",
    )
    .unwrap();
    run_git(&repo_dir.path, &["init", "-b", "main"]);
    run_git(&repo_dir.path, &["config", "user.name", "Chant Test"]);
    run_git(&repo_dir.path, &["config", "user.email", "test@example.com"]);
    run_git(&repo_dir.path, &["add", "."]);
    run_git(&repo_dir.path, &["commit", "-m", "initial"]);
    run_git(&repo_dir.path, &["tag", "v0.1.0"]);

    let repo_url = format!("file://{}", repo_dir.path.display());

    // 2. chant init
    let init_out = Command::new(chant_bin())
        .current_dir(&app_dir.path)
        .env("XDG_CACHE_HOME", &xdg_cache.path)
        .args(["init", "--name", "demo-app"])
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "chant init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(app_dir.path.join("chant.toml").is_file());

    // 3. chant add <name> <url> --tag v0.1.0
    let add_out = Command::new(chant_bin())
        .current_dir(&app_dir.path)
        .env("XDG_CACHE_HOME", &xdg_cache.path)
        .args(["add", "greet-pkg", &repo_url, "--tag", "v0.1.0"])
        .output()
        .unwrap();
    assert!(
        add_out.status.success(),
        "chant add failed: {}",
        String::from_utf8_lossy(&add_out.stderr)
    );
    assert!(app_dir.path.join("chant.lock").is_file());

    // 4. chant sync --frozen
    let sync_out = Command::new(chant_bin())
        .current_dir(&app_dir.path)
        .env("XDG_CACHE_HOME", &xdg_cache.path)
        .args(["sync", "--frozen"])
        .output()
        .unwrap();
    assert!(
        sync_out.status.success(),
        "chant sync --frozen failed: {}",
        String::from_utf8_lossy(&sync_out.stderr)
    );

    // 5. chant pkg list
    let list_out = Command::new(chant_bin())
        .current_dir(&app_dir.path)
        .env("XDG_CACHE_HOME", &xdg_cache.path)
        .args(["pkg", "list"])
        .output()
        .unwrap();
    assert!(list_out.status.success());
    let list_stdout = String::from_utf8_lossy(&list_out.stdout);
    assert!(list_stdout.contains("greet-pkg"));
    assert!(list_stdout.contains("cached"));

    // 6. Write main.chs importing from greet-pkg and build via global cache
    fs::write(
        app_dir.path.join("main.chs"),
        "import \"greet-pkg/lib/greet.chs\"\nmsg: call greet_msg(\"Chant\")\nshow \"[msg]\"\n",
    )
    .unwrap();
    let build_out = Command::new(chant_bin())
        .current_dir(&app_dir.path)
        .env("XDG_CACHE_HOME", &xdg_cache.path)
        .args(["build", "main.chs", "-o", "app_bin"])
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "chant build failed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );
    let run_bin = Command::new(app_dir.path.join("app_bin")).output().unwrap();
    assert!(run_bin.status.success());
    assert_eq!(String::from_utf8_lossy(&run_bin.stdout).trim(), "Hello, Chant!");

    // 7. chant vendor -> builds offline using ./vendor/greet-pkg/
    let vendor_out = Command::new(chant_bin())
        .current_dir(&app_dir.path)
        .env("XDG_CACHE_HOME", &xdg_cache.path)
        .arg("vendor")
        .output()
        .unwrap();
    assert!(
        vendor_out.status.success(),
        "chant vendor failed: {}",
        String::from_utf8_lossy(&vendor_out.stderr)
    );
    assert!(app_dir.path.join("vendor/greet-pkg/lib/greet.chs").is_file());

    // 8. chant pkg clean
    let clean_out = Command::new(chant_bin())
        .current_dir(&app_dir.path)
        .env("XDG_CACHE_HOME", &xdg_cache.path)
        .args(["pkg", "clean"])
        .output()
        .unwrap();
    assert!(clean_out.status.success());
}
