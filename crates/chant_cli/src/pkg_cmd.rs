use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use chant_core::pkg::{
    cache_entry_dir, clean_stale_cache, commit_short, compute_tree_checksum, fetch_to_cache,
    find_project_root, resolve_pkg_cache_dir, validate_git_url, validate_pkg_name, DepSource,
    DependencySpec, LockedPackage, Lockfile, Manifest,
};

pub fn cmd_init(args: &[String]) -> i32 {
    let mut name_opt: Option<String> = None;
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--force" => force = true,
            "--name" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Usage: chant init [--name <name>] [--force]");
                    return 1;
                }
                name_opt = Some(args[i].clone());
            }
            other => {
                eprintln!("Unknown flag `{other}`.\nUsage: chant init [--name <name>] [--force]");
                return 1;
            }
        }
        i += 1;
    }

    let cwd = match env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: failed to determine current directory: {e}");
            return 1;
        }
    };

    let manifest_path = cwd.join("chant.toml");
    if manifest_path.exists() && !force {
        eprintln!("error: `chant.toml` already exists (pass `--force` to overwrite).");
        return 1;
    }

    let pkg_name = match name_opt {
        Some(n) => {
            if let Err(e) = validate_pkg_name(&n) {
                eprintln!("error: {e}");
                return 1;
            }
            n
        }
        None => default_pkg_name(&cwd),
    };

    let manifest = Manifest {
        name: pkg_name.clone(),
        version: "0.1.0".to_string(),
        entry: None,
        dependencies: Vec::new(),
    };

    if let Err(e) = fs::write(&manifest_path, manifest.render()) {
        eprintln!("error: failed to write `chant.toml`: {e}");
        return 1;
    }

    println!("Initialized `chant.toml` for package `{pkg_name}`.");
    0
}

pub fn cmd_add(args: &[String]) -> i32 {
    if args.is_empty() {
        eprintln!("Usage: chant add <git-url>@<tag> | chant add <name> <git-url> [--tag <tag> | --rev <sha>]");
        return 1;
    }

    let mut pos: Vec<String> = Vec::new();
    let mut tag: Option<String> = None;
    let mut rev: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tag" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: `--tag` requires a value");
                    return 1;
                }
                tag = Some(args[i].clone());
            }
            "--rev" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: `--rev` requires a value");
                    return 1;
                }
                rev = Some(args[i].clone());
            }
            other if other.starts_with('-') => {
                eprintln!("Unknown flag `{other}`.");
                return 1;
            }
            other => pos.push(other.to_string()),
        }
        i += 1;
    }

    let (name, url, final_tag, final_rev) = match pos.len() {
        1 => {
            let spec = &pos[0];
            if let Some((u, t)) = split_url_at_tag(spec) {
                let inferred = infer_name_from_url(u);
                (inferred, u.to_string(), tag.or_else(|| Some(t.to_string())), rev)
            } else {
                if tag.is_none() && rev.is_none() {
                    eprintln!("error: specify `@<tag>`, `--tag <tag>`, or `--rev <sha>`");
                    return 1;
                }
                let inferred = infer_name_from_url(spec);
                (inferred, spec.clone(), tag, rev)
            }
        }
        2 => {
            let n = pos[0].clone();
            let u = pos[1].clone();
            if tag.is_none() && rev.is_none() {
                if let Some((base_u, t)) = split_url_at_tag(&u) {
                    (n, base_u.to_string(), Some(t.to_string()), rev)
                } else {
                    eprintln!("error: git dependency requires `--tag <tag>` or `--rev <sha>`");
                    return 1;
                }
            } else {
                (n, u, tag, rev)
            }
        }
        _ => {
            eprintln!("Usage: chant add <git-url>@<tag> | chant add <name> <git-url> [--tag <tag> | --rev <sha>]");
            return 1;
        }
    };

    if let Err(e) = validate_pkg_name(&name) {
        eprintln!("error: {e}");
        return 1;
    }
    if let Err(e) = validate_git_url(&url) {
        eprintln!("error: {e}");
        return 1;
    }

    let root = match locate_manifest_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    let mut manifest = match load_manifest(&root) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    let cache_root = resolve_pkg_cache_dir();
    let fetched = match fetch_to_cache(
        &cache_root,
        &name,
        &url,
        final_tag.as_deref(),
        final_rev.as_deref(),
        None,
        None,
    ) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    manifest.dependencies.retain(|d| d.name != name);
    manifest.dependencies.push(DependencySpec {
        name: name.clone(),
        source: DepSource::Git {
            git: url.clone(),
            tag: final_tag.clone(),
            rev: final_rev.clone(),
        },
    });

    let mut lock = load_lockfile_or_empty(&root).unwrap_or(Lockfile {
        lock_version: 1,
        packages: Vec::new(),
    });
    lock.packages.retain(|p| p.name != name);
    lock.packages.push(LockedPackage {
        name: name.clone(),
        git: url,
        tag: final_tag,
        rev: final_rev,
        commit: fetched.commit.clone(),
        checksum: fetched.checksum.clone(),
    });

    if let Err(e) = fs::write(root.join("chant.toml"), manifest.render()) {
        eprintln!("error: failed to write `chant.toml`: {e}");
        return 1;
    }
    if let Err(e) = fs::write(root.join("chant.lock"), lock.render()) {
        eprintln!("error: failed to write `chant.lock`: {e}");
        return 1;
    }

    println!(
        "Added `{name}` ({}, {})",
        commit_short(&fetched.commit),
        fetched.checksum
    );
    0
}

pub fn cmd_sync(args: &[String]) -> i32 {
    let mut frozen = false;
    for arg in args {
        match arg.as_str() {
            "--frozen" => frozen = true,
            other => {
                eprintln!("Unknown flag `{other}`.\nUsage: chant sync [--frozen]");
                return 1;
            }
        }
    }

    let root = match locate_manifest_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let manifest = match load_manifest(&root) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    let lock_path = root.join("chant.lock");
    let existing_lock = if lock_path.is_file() {
        match fs::read_to_string(&lock_path).and_then(|s| {
            Lockfile::parse(&s).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        }) {
            Ok(l) => Some(l),
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        }
    } else {
        if frozen {
            eprintln!("error: `--frozen` requires an existing `chant.lock`.");
            return 1;
        }
        None
    };

    if frozen {
        let lock = existing_lock.as_ref().unwrap();
        if let Err(e) = verify_lock_matches_manifest(&manifest, lock) {
            eprintln!("error: `chant.lock` is out of sync with `chant.toml` ({e}).");
            return 1;
        }
    }

    let cache_root = resolve_pkg_cache_dir();
    let mut new_packages: Vec<LockedPackage> = Vec::new();

    for dep in &manifest.dependencies {
        match &dep.source {
            DepSource::Path { path } => {
                let p = root.join(path);
                if !p.exists() {
                    eprintln!(
                        "error: local path dependency `{}` does not exist (`{}`).",
                        dep.name,
                        p.display()
                    );
                    return 1;
                }
            }
            DepSource::Git { git, tag, rev } => {
                let locked = existing_lock.as_ref().and_then(|l| {
                    l.find(&dep.name).filter(|lp| {
                        lp.git == *git && lp.tag == *tag && lp.rev == *rev
                    })
                });
                let exp_commit = locked.map(|l| l.commit.as_str());
                let exp_sum = locked.map(|l| l.checksum.as_str());

                let fetched = match fetch_to_cache(
                    &cache_root,
                    &dep.name,
                    git,
                    tag.as_deref(),
                    rev.as_deref(),
                    exp_commit,
                    exp_sum,
                ) {
                    Ok(f) => f,
                    Err(e) => {
                        eprintln!("error: {e}");
                        return 1;
                    }
                };
                new_packages.push(LockedPackage {
                    name: dep.name.clone(),
                    git: git.clone(),
                    tag: tag.clone(),
                    rev: rev.clone(),
                    commit: fetched.commit,
                    checksum: fetched.checksum,
                });
            }
        }
    }

    if !frozen {
        let lock = Lockfile {
            lock_version: 1,
            packages: new_packages,
        };
        if let Err(e) = fs::write(&lock_path, lock.render()) {
            eprintln!("error: failed to write `chant.lock`: {e}");
            return 1;
        }
    }

    println!("Synced {} dependencies.", manifest.dependencies.len());
    0
}

pub fn cmd_vendor(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("Usage: chant vendor");
        return 1;
    }

    let root = match locate_manifest_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let manifest = match load_manifest(&root) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let lock = match load_lockfile_or_empty(&root) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };

    let cache_root = resolve_pkg_cache_dir();
    let vendor_dir = root.join("vendor");
    if let Err(e) = fs::create_dir_all(&vendor_dir) {
        eprintln!("error: failed to create `vendor/`: {e}");
        return 1;
    }

    let mut vendored_count = 0usize;
    for dep in &manifest.dependencies {
        let src_dir = match &dep.source {
            DepSource::Path { path } => root.join(path),
            DepSource::Git { .. } => {
                let Some(locked) = lock.find(&dep.name) else {
                    eprintln!(
                        "error: package `{}` is not locked. Run `chant sync` first.",
                        dep.name
                    );
                    return 1;
                };
                let cdir = cache_entry_dir(&cache_root, &dep.name, &locked.commit);
                if !cdir.is_dir() {
                    eprintln!(
                        "error: package `{}` not found in cache. Run `chant sync` to fetch dependencies.",
                        dep.name
                    );
                    return 1;
                }
                match compute_tree_checksum(&cdir) {
                    Ok(actual) if actual == locked.checksum => cdir,
                    Ok(actual) => {
                        eprintln!(
                            "error: checksum mismatch for `{}` in cache (expected {}, got {actual}).",
                            dep.name, locked.checksum
                        );
                        return 1;
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        return 1;
                    }
                }
            }
        };

        let dst = vendor_dir.join(&dep.name);
        if dst.exists() {
            if let Err(e) = fs::remove_dir_all(&dst) {
                eprintln!("error: failed to clean `{}`: {e}", dst.display());
                return 1;
            }
        }
        if let Err(e) = copy_dir_recursive(&src_dir, &dst) {
            eprintln!("error: failed to vendor `{}`: {e}", dep.name);
            return 1;
        }
        vendored_count += 1;
    }

    println!("Vendored {vendored_count} package(s) into `./vendor/`.");
    0
}

pub fn cmd_pkg(args: &[String]) -> i32 {
    if args.is_empty() {
        eprintln!("Usage: chant pkg <list|clean>");
        return 1;
    }
    match args[0].as_str() {
        "list" => cmd_pkg_list(),
        "clean" => cmd_pkg_clean(),
        other => {
            eprintln!("Unknown `chant pkg` subcommand `{other}`.\nUsage: chant pkg <list|clean>");
            1
        }
    }
}

fn cmd_pkg_list() -> i32 {
    let root = match locate_manifest_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let manifest = match load_manifest(&root) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let lock = load_lockfile_or_empty(&root).unwrap_or(Lockfile {
        lock_version: 1,
        packages: Vec::new(),
    });
    let cache_root = resolve_pkg_cache_dir();

    println!(
        "{:<18} | {:<14} | {:<12} | {:<32} | {}",
        "NAME", "VERSION/TAG", "COMMIT", "SOURCE", "STATUS"
    );
    println!("{}", "-".repeat(92));

    for dep in &manifest.dependencies {
        match &dep.source {
            DepSource::Path { path } => {
                let status = if root.join("vendor").join(&dep.name).is_dir() {
                    "vendored"
                } else if root.join(path).is_dir() {
                    "local"
                } else {
                    "missing"
                };
                println!(
                    "{:<18} | {:<14} | {:<12} | {:<32} | {}",
                    dep.name, "-", "-", path, status
                );
            }
            DepSource::Git { git, tag, rev } => {
                let ver = tag
                    .as_deref()
                    .or(rev.as_deref())
                    .unwrap_or("-");
                let locked = lock.find(&dep.name);
                let commit_str = locked.map(|l| commit_short(&l.commit)).unwrap_or("-");
                let status = if root.join("vendor").join(&dep.name).is_dir() {
                    "vendored"
                } else if let Some(l) = locked {
                    if cache_entry_dir(&cache_root, &dep.name, &l.commit).is_dir() {
                        "cached"
                    } else {
                        "missing"
                    }
                } else {
                    "unlocked"
                };
                println!(
                    "{:<18} | {:<14} | {:<12} | {:<32} | {}",
                    dep.name, ver, commit_str, git, status
                );
            }
        }
    }
    0
}

fn cmd_pkg_clean() -> i32 {
    let cache_root = resolve_pkg_cache_dir();
    let mut active = HashSet::new();
    if let Ok(root) = locate_manifest_root() {
        if let Ok(lock) = load_lockfile_or_empty(&root) {
            for p in &lock.packages {
                active.insert(cache_entry_dir(&cache_root, &p.name, &p.commit));
            }
        }
    }
    match clean_stale_cache(&cache_root, &active) {
        Ok((tmp_n, unused_n)) => {
            println!("Cleaned {tmp_n} temporary and {unused_n} unused cache entry/entries.");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

// ============================================================================
// Helpers
// ============================================================================

fn locate_manifest_root() -> Result<PathBuf, String> {
    let cwd = env::current_dir().map_err(|e| format!("failed to read cwd: {e}"))?;
    find_project_root(&cwd)
        .ok_or_else(|| "no `chant.toml` found in current or parent directories. Run `chant init` first.".to_string())
}

fn load_manifest(root: &Path) -> Result<Manifest, String> {
    let p = root.join("chant.toml");
    let src = fs::read_to_string(&p)
        .map_err(|e| format!("failed to read `{}`: {e}", p.display()))?;
    Manifest::parse(&src)
}

fn load_lockfile_or_empty(root: &Path) -> Result<Lockfile, String> {
    let p = root.join("chant.lock");
    if !p.is_file() {
        return Ok(Lockfile {
            lock_version: 1,
            packages: Vec::new(),
        });
    }
    let src = fs::read_to_string(&p)
        .map_err(|e| format!("failed to read `{}`: {e}", p.display()))?;
    Lockfile::parse(&src)
}

fn verify_lock_matches_manifest(manifest: &Manifest, lock: &Lockfile) -> Result<(), String> {
    let git_deps: Vec<&DependencySpec> = manifest
        .dependencies
        .iter()
        .filter(|d| matches!(d.source, DepSource::Git { .. }))
        .collect();
    if git_deps.len() != lock.packages.len() {
        return Err("dependency count mismatch".to_string());
    }
    for dep in git_deps {
        let Some(lp) = lock.find(&dep.name) else {
            return Err(format!("missing `{}` in chant.lock", dep.name));
        };
        if let DepSource::Git { git, tag, rev } = &dep.source {
            if lp.git != *git || lp.tag != *tag || lp.rev != *rev {
                return Err(format!("spec mismatch for `{}`", dep.name));
            }
        }
    }
    Ok(())
}

fn default_pkg_name(dir: &Path) -> String {
    let raw = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("my-app");
    let cleaned: String = raw
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "my-app".to_string()
    } else {
        cleaned
    }
}

fn split_url_at_tag(spec: &str) -> Option<(&str, &str)> {
    let at = spec.rfind('@')?;
    let before = &spec[..at];
    let after = &spec[at + 1..];
    if after.is_empty() || after.contains('/') || after.contains(':') || before.is_empty() {
        return None;
    }
    Some((before, after))
}

fn infer_name_from_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let last = trimmed.rsplit('/').next().unwrap_or("pkg");
    let stem = last.strip_suffix(".git").unwrap_or(last);
    let cleaned: String = stem
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "pkg".to_string()
    } else {
        cleaned
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("failed to create `{}`: {e}", dst.display()))?;
    let entries = fs::read_dir(src)
        .map_err(|e| format!("failed to read `{}`: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let meta = fs::symlink_metadata(&from)
            .map_err(|e| format!("stat failed for `{}`: {e}", from.display()))?;
        if meta.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if meta.is_file() {
            fs::copy(&from, &to)
                .map_err(|e| format!("copy failed `{}` -> `{}`: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}
