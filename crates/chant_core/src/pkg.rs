use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

// ============================================================================
// Pure-Rust SHA-256 (FIPS 180-4) — Zero External Dependencies
// ============================================================================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub struct Sha256 {
    state: [u32; 8],
    bit_len: u64,
    buf: [u8; 64],
    buf_len: usize,
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            bit_len: 0,
            buf: [0u8; 64],
            buf_len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.bit_len = self.bit_len.wrapping_add((data.len() as u64).wrapping_mul(8));
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let block: [u8; 64] = data[..64].try_into().unwrap();
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize_hex(mut self) -> String {
        let total_bits = self.bit_len;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write as _;
            let _ = write!(out, "{word:08x}");
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            let j = i * 4;
            w[i] = u32::from_be_bytes([block[j], block[j + 1], block[j + 2], block[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

/// Computes deterministic `sha256:<hex>` over all regular files in `dir`, sorted by relative path.
pub fn compute_tree_checksum(dir: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    collect_files_sorted(dir, dir, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for rel in files {
        hasher.update(rel.as_bytes());
        hasher.update(&[0u8]);
        let full = dir.join(&rel);
        let bytes = fs::read(&full)
            .map_err(|e| format!("failed to read `{}` for checksum: {e}", full.display()))?;
        hasher.update(&(bytes.len() as u64).to_be_bytes());
        hasher.update(&bytes);
    }
    Ok(format!("sha256:{}", hasher.finalize_hex()))
}

fn collect_files_sorted(root: &Path, cur: &Path, out: &mut Vec<String>) -> Result<(), String> {
    let entries = fs::read_dir(cur)
        .map_err(|e| format!("failed to read directory `{}`: {e}", cur.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("failed to stat `{}`: {e}", path.display()))?;
        if meta.is_dir() {
            collect_files_sorted(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("strip_prefix error: {e}"))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            out.push(rel_str);
        }
    }
    Ok(())
}

// ============================================================================
// Validation Helpers
// ============================================================================

pub fn validate_pkg_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("package name cannot be empty".to_string());
    }
    if name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        Ok(())
    } else {
        Err(format!(
            "invalid package name `{name}`: only lowercase ASCII letters, digits, `-`, and `_` are allowed"
        ))
    }
}

pub fn validate_git_url(url: &str) -> Result<(), String> {
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("invalid git URL `{url}`"));
    }
    let valid_scheme = url.starts_with("https://")
        || url.starts_with("http://")
        || url.starts_with("ssh://")
        || url.starts_with("git@")
        || url.starts_with("file://");
    if !valid_scheme {
        return Err(format!(
            "unsupported git URL scheme `{url}` (expected https://, http://, ssh://, git@, or file://)"
        ));
    }
    Ok(())
}

pub fn sanitize_pkg_subpath(subpath: &str) -> Result<PathBuf, String> {
    if subpath.is_empty() {
        return Err("package import subpath cannot be empty".to_string());
    }
    let p = Path::new(subpath);
    if p.is_absolute() {
        return Err(format!("package import `{subpath}` must be relative"));
    }
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(c) => clean.push(c),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "path traversal rejected in package import `{subpath}`"
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("invalid package import subpath `{subpath}`"));
    }
    Ok(clean)
}

// ============================================================================
// Manifest (`chant.toml`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepSource {
    Git {
        git: String,
        tag: Option<String>,
        rev: Option<String>,
    },
    Path {
        path: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencySpec {
    pub name: String,
    pub source: DepSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub entry: Option<String>,
    pub dependencies: Vec<DependencySpec>,
}

impl Manifest {
    pub fn parse(content: &str) -> Result<Self, String> {
        let mut section = String::new();
        let mut name: Option<String> = None;
        let mut version: Option<String> = None;
        let mut entry: Option<String> = None;
        let mut deps: BTreeMap<String, DependencySpec> = BTreeMap::new();

        for (idx, raw_line) in content.lines().enumerate() {
            let line_no = idx + 1;
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_string();
                if section != "package" && section != "dependencies" {
                    return Err(format!(
                        "chant.toml:{line_no}: unknown section `[{section}]`"
                    ));
                }
                continue;
            }

            let eq_pos = line
                .find('=')
                .ok_or_else(|| format!("chant.toml:{line_no}: expected `key = value`"))?;
            let key = line[..eq_pos].trim();
            let val = line[eq_pos + 1..].trim();

            match section.as_str() {
                "package" => match key {
                    "name" => {
                        let parsed = parse_toml_string(val, line_no, "chant.toml")?;
                        validate_pkg_name(&parsed)
                            .map_err(|e| format!("chant.toml:{line_no}: {e}"))?;
                        name = Some(parsed);
                    }
                    "version" => {
                        let parsed = parse_toml_string(val, line_no, "chant.toml")?;
                        if parsed.trim().is_empty() {
                            return Err(format!("chant.toml:{line_no}: `version` cannot be empty"));
                        }
                        version = Some(parsed);
                    }
                    "entry" => {
                        let parsed = parse_toml_string(val, line_no, "chant.toml")?;
                        if parsed.trim().is_empty() {
                            return Err(format!("chant.toml:{line_no}: `entry` cannot be empty"));
                        }
                        entry = Some(parsed);
                    }
                    other => {
                        return Err(format!(
                            "chant.toml:{line_no}: unknown [package] field `{other}`"
                        ));
                    }
                },
                "dependencies" => {
                    validate_pkg_name(key).map_err(|e| format!("chant.toml:{line_no}: {e}"))?;
                    if deps.contains_key(key) {
                        return Err(format!(
                            "chant.toml:{line_no}: duplicate dependency `{key}`"
                        ));
                    }
                    let fields = parse_inline_table(val, line_no, "chant.toml")?;
                    let dep_source = if let Some(path) = fields.get("path") {
                        if fields.len() != 1 {
                            return Err(format!(
                                "chant.toml:{line_no}: path dependency `{key}` may only specify `path`"
                            ));
                        }
                        if path.is_empty() {
                            return Err(format!(
                                "chant.toml:{line_no}: `path` for `{key}` cannot be empty"
                            ));
                        }
                        DepSource::Path { path: path.clone() }
                    } else if let Some(git) = fields.get("git") {
                        validate_git_url(git)
                            .map_err(|e| format!("chant.toml:{line_no}: {e}"))?;
                        let tag = fields.get("tag").cloned();
                        let rev = fields.get("rev").cloned();
                        if tag.is_none() && rev.is_none() {
                            return Err(format!(
                                "chant.toml:{line_no}: git dependency `{key}` must specify `tag` or `rev`"
                            ));
                        }
                        for k in fields.keys() {
                            if !matches!(k.as_str(), "git" | "tag" | "rev") {
                                return Err(format!(
                                    "chant.toml:{line_no}: unknown dependency field `{k}` for `{key}`"
                                ));
                            }
                        }
                        DepSource::Git {
                            git: git.clone(),
                            tag,
                            rev,
                        }
                    } else {
                        return Err(format!(
                            "chant.toml:{line_no}: dependency `{key}` must specify `git` or `path`"
                        ));
                    };
                    deps.insert(
                        key.to_string(),
                        DependencySpec {
                            name: key.to_string(),
                            source: dep_source,
                        },
                    );
                }
                _ => {
                    return Err(format!(
                        "chant.toml:{line_no}: key `{key}` must appear under [package] or [dependencies]"
                    ));
                }
            }
        }

        let pkg_name =
            name.ok_or_else(|| "chant.toml: missing required `[package]` field `name`".to_string())?;
        let pkg_version = version
            .ok_or_else(|| "chant.toml: missing required `[package]` field `version`".to_string())?;

        Ok(Self {
            name: pkg_name,
            version: pkg_version,
            entry,
            dependencies: deps.into_values().collect(),
        })
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str("[package]\n");
        out.push_str(&format!("name = \"{}\"\n", escape_toml_str(&self.name)));
        out.push_str(&format!("version = \"{}\"\n", escape_toml_str(&self.version)));
        if let Some(entry) = &self.entry {
            out.push_str(&format!("entry = \"{}\"\n", escape_toml_str(entry)));
        }
        out.push_str("\n[dependencies]\n");
        let mut sorted = self.dependencies.clone();
        sorted.sort_by(|a, b| a.name.cmp(&b.name));
        for dep in sorted {
            match dep.source {
                DepSource::Git { git, tag, rev } => {
                    let mut parts = vec![format!("git = \"{}\"", escape_toml_str(&git))];
                    if let Some(t) = tag {
                        parts.push(format!("tag = \"{}\"", escape_toml_str(&t)));
                    }
                    if let Some(r) = rev {
                        parts.push(format!("rev = \"{}\"", escape_toml_str(&r)));
                    }
                    out.push_str(&format!("{} = {{ {} }}\n", dep.name, parts.join(", ")));
                }
                DepSource::Path { path } => {
                    out.push_str(&format!(
                        "{} = {{ path = \"{}\" }}\n",
                        dep.name,
                        escape_toml_str(&path)
                    ));
                }
            }
        }
        out
    }
}

// ============================================================================
// Lockfile (`chant.lock`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub git: String,
    pub tag: Option<String>,
    pub rev: Option<String>,
    pub commit: String,
    pub checksum: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lockfile {
    pub lock_version: u32,
    pub packages: Vec<LockedPackage>,
}

impl Lockfile {
    pub fn parse(content: &str) -> Result<Self, String> {
        let mut lock_version: Option<u32> = None;
        let mut packages: Vec<LockedPackage> = Vec::new();
        let mut cur_name: Option<String> = None;
        let mut cur_git: Option<String> = None;
        let mut cur_tag: Option<String> = None;
        let mut cur_rev: Option<String> = None;
        let mut cur_commit: Option<String> = None;
        let mut cur_checksum: Option<String> = None;
        let mut in_package = false;

        let flush = |in_pkg: bool,
                     packages: &mut Vec<LockedPackage>,
                     c_name: &mut Option<String>,
                     c_git: &mut Option<String>,
                     c_tag: &mut Option<String>,
                     c_rev: &mut Option<String>,
                     c_commit: &mut Option<String>,
                     c_checksum: &mut Option<String>|
         -> Result<(), String> {
            if !in_pkg {
                return Ok(());
            }
            let name = c_name
                .take()
                .ok_or_else(|| "chant.lock: [[package]] missing `name`".to_string())?;
            let git = c_git
                .take()
                .ok_or_else(|| format!("chant.lock: package `{name}` missing `git`"))?;
            let commit = c_commit
                .take()
                .ok_or_else(|| format!("chant.lock: package `{name}` missing `commit`"))?;
            let checksum = c_checksum
                .take()
                .ok_or_else(|| format!("chant.lock: package `{name}` missing `checksum`"))?;
            packages.push(LockedPackage {
                name,
                git,
                tag: c_tag.take(),
                rev: c_rev.take(),
                commit,
                checksum,
            });
            Ok(())
        };

        for (idx, raw_line) in content.lines().enumerate() {
            let line_no = idx + 1;
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line == "[[package]]" {
                flush(
                    in_package,
                    &mut packages,
                    &mut cur_name,
                    &mut cur_git,
                    &mut cur_tag,
                    &mut cur_rev,
                    &mut cur_commit,
                    &mut cur_checksum,
                )?;
                in_package = true;
                continue;
            }
            let eq_pos = line
                .find('=')
                .ok_or_else(|| format!("chant.lock:{line_no}: expected `key = value`"))?;
            let key = line[..eq_pos].trim();
            let val = line[eq_pos + 1..].trim();
            if !in_package {
                if key == "lock_version" {
                    let v: u32 = val
                        .parse()
                        .map_err(|_| format!("chant.lock:{line_no}: invalid `lock_version`"))?;
                    lock_version = Some(v);
                } else {
                    return Err(format!("chant.lock:{line_no}: unexpected key `{key}`"));
                }
            } else {
                let s = parse_toml_string(val, line_no, "chant.lock")?;
                match key {
                    "name" => {
                        validate_pkg_name(&s).map_err(|e| format!("chant.lock:{line_no}: {e}"))?;
                        cur_name = Some(s);
                    }
                    "git" => cur_git = Some(s),
                    "tag" => cur_tag = Some(s),
                    "rev" => cur_rev = Some(s),
                    "commit" => cur_commit = Some(s),
                    "checksum" => cur_checksum = Some(s),
                    other => {
                        return Err(format!(
                            "chant.lock:{line_no}: unknown [[package]] field `{other}`"
                        ));
                    }
                }
            }
        }
        flush(
            in_package,
            &mut packages,
            &mut cur_name,
            &mut cur_git,
            &mut cur_tag,
            &mut cur_rev,
            &mut cur_commit,
            &mut cur_checksum,
        )?;
        packages.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Self {
            lock_version: lock_version.unwrap_or(1),
            packages,
        })
    }

    pub fn render(&self) -> String {
        let mut out = String::from("# Generated by chant pkg. Do not edit manually.\n");
        out.push_str(&format!("lock_version = {}\n", self.lock_version));
        let mut sorted = self.packages.clone();
        sorted.sort_by(|a, b| a.name.cmp(&b.name));
        for pkg in sorted {
            out.push_str("\n[[package]]\n");
            out.push_str(&format!("name = \"{}\"\n", escape_toml_str(&pkg.name)));
            out.push_str(&format!("git = \"{}\"\n", escape_toml_str(&pkg.git)));
            if let Some(tag) = &pkg.tag {
                out.push_str(&format!("tag = \"{}\"\n", escape_toml_str(tag)));
            }
            if let Some(rev) = &pkg.rev {
                out.push_str(&format!("rev = \"{}\"\n", escape_toml_str(rev)));
            }
            out.push_str(&format!("commit = \"{}\"\n", escape_toml_str(&pkg.commit)));
            out.push_str(&format!(
                "checksum = \"{}\"\n",
                escape_toml_str(&pkg.checksum)
            ));
        }
        out
    }

    pub fn find(&self, name: &str) -> Option<&LockedPackage> {
        self.packages.iter().find(|p| p.name == name)
    }
}

// ============================================================================
// Global Cache & Git Fetch
// ============================================================================

pub fn resolve_pkg_cache_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CACHE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("chant").join("pkg");
        }
    }
    if let Ok(home) = env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home).join(".cache").join("chant").join("pkg");
        }
    }
    PathBuf::from("/tmp/chant-cache/pkg")
}

pub fn commit_short(commit: &str) -> &str {
    let n = commit.len().min(12);
    &commit[..n]
}

pub fn cache_entry_dir(cache_root: &Path, name: &str, commit: &str) -> PathBuf {
    cache_root.join(format!("{name}@{}", commit_short(commit)))
}

#[derive(Debug, Clone)]
pub struct FetchResult {
    pub commit: String,
    pub checksum: String,
    pub cache_dir: PathBuf,
    pub cache_hit: bool,
}

pub fn fetch_to_cache(
    cache_root: &Path,
    name: &str,
    url: &str,
    tag: Option<&str>,
    rev: Option<&str>,
    expected_commit: Option<&str>,
    expected_checksum: Option<&str>,
) -> Result<FetchResult, String> {
    validate_pkg_name(name)?;
    validate_git_url(url)?;

    if let (Some(commit), Some(checksum)) = (expected_commit, expected_checksum) {
        let target_dir = cache_entry_dir(cache_root, name, commit);
        if target_dir.is_dir() {
            let actual = compute_tree_checksum(&target_dir)?;
            if actual != checksum {
                return Err(format!(
                    "integrity mismatch for `{name}` in cache `{}`: expected {checksum}, got {actual}",
                    target_dir.display()
                ));
            }
            return Ok(FetchResult {
                commit: commit.to_string(),
                checksum: actual,
                cache_dir: target_dir,
                cache_hit: true,
            });
        }
    }

    fs::create_dir_all(cache_root)
        .map_err(|e| format!("failed to create cache dir `{}`: {e}", cache_root.display()))?;

    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_dir = cache_root.join(format!("tmp-{name}-{pid}-{nanos}"));

    let res = (|| -> Result<FetchResult, String> {
        if let Some(pin_commit) = expected_commit {
            fetch_rev_into(&tmp_dir, url, pin_commit)?;
        } else if let Some(t) = tag {
            let out = Command::new("git")
                .args(["clone", "--depth", "1", "--branch", t, url])
                .arg(&tmp_dir)
                .output()
                .map_err(|e| format!("failed to invoke git: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "git clone failed for `{name}` ({url} @ {t}): {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
        } else if let Some(r) = rev {
            fetch_rev_into(&tmp_dir, url, r)?;
        } else {
            return Err(format!("package `{name}` has neither `tag`, `rev`, nor `commit`"));
        }

        let rev_out = Command::new("git")
            .arg("-C")
            .arg(&tmp_dir)
            .args(["rev-parse", "HEAD"])
            .output()
            .map_err(|e| format!("failed to run git rev-parse: {e}"))?;
        if !rev_out.status.success() {
            return Err(format!(
                "git rev-parse HEAD failed for `{name}`: {}",
                String::from_utf8_lossy(&rev_out.stderr).trim()
            ));
        }
        let commit = String::from_utf8_lossy(&rev_out.stdout).trim().to_string();
        if commit.len() < 12 {
            return Err(format!("unexpected commit SHA `{commit}` for `{name}`"));
        }
        if let Some(exp_c) = expected_commit {
            if commit != exp_c {
                return Err(format!(
                    "commit mismatch for `{name}`: expected {exp_c}, got {commit}"
                ));
            }
        }

        let git_meta = tmp_dir.join(".git");
        if git_meta.exists() {
            fs::remove_dir_all(&git_meta)
                .map_err(|e| format!("failed to strip .git from cache: {e}"))?;
        }

        let checksum = compute_tree_checksum(&tmp_dir)?;
        if let Some(exp_sum) = expected_checksum {
            if checksum != exp_sum {
                return Err(format!(
                    "checksum mismatch for `{name}`: expected {exp_sum}, got {checksum}"
                ));
            }
        }

        let target_dir = cache_entry_dir(cache_root, name, &commit);
        if target_dir.exists() {
            let existing = compute_tree_checksum(&target_dir)?;
            if existing != checksum {
                return Err(format!(
                    "existing cache entry `{}` checksum mismatch ({existing} != {checksum})",
                    target_dir.display()
                ));
            }
            let _ = fs::remove_dir_all(&tmp_dir);
        } else {
            fs::rename(&tmp_dir, &target_dir).map_err(|e| {
                format!(
                    "failed to move `{}` into cache `{}`: {e}",
                    tmp_dir.display(),
                    target_dir.display()
                )
            })?;
        }

        Ok(FetchResult {
            commit,
            checksum,
            cache_dir: target_dir,
            cache_hit: false,
        })
    })();

    if res.is_err() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
    res
}

fn fetch_rev_into(tmp_dir: &Path, url: &str, rev: &str) -> Result<(), String> {
    fs::create_dir_all(tmp_dir)
        .map_err(|e| format!("failed to create temp dir `{}`: {e}", tmp_dir.display()))?;
    let init = Command::new("git")
        .arg("-C")
        .arg(tmp_dir)
        .arg("init")
        .output()
        .map_err(|e| format!("failed to invoke git init: {e}"))?;
    if !init.status.success() {
        return Err(format!(
            "git init failed: {}",
            String::from_utf8_lossy(&init.stderr).trim()
        ));
    }
    let remote = Command::new("git")
        .arg("-C")
        .arg(tmp_dir)
        .args(["remote", "add", "origin", url])
        .output()
        .map_err(|e| format!("failed to invoke git remote add: {e}"))?;
    if !remote.status.success() {
        return Err(format!(
            "git remote add failed: {}",
            String::from_utf8_lossy(&remote.stderr).trim()
        ));
    }
    let fetch = Command::new("git")
        .arg("-C")
        .arg(tmp_dir)
        .args(["fetch", "--depth", "1", "origin", rev])
        .output()
        .map_err(|e| format!("failed to invoke git fetch: {e}"))?;
    if !fetch.status.success() {
        return Err(format!(
            "git fetch `{rev}` from `{url}` failed: {}",
            String::from_utf8_lossy(&fetch.stderr).trim()
        ));
    }
    let checkout = Command::new("git")
        .arg("-C")
        .arg(tmp_dir)
        .args(["checkout", "FETCH_HEAD"])
        .output()
        .map_err(|e| format!("failed to invoke git checkout: {e}"))?;
    if !checkout.status.success() {
        return Err(format!(
            "git checkout FETCH_HEAD failed: {}",
            String::from_utf8_lossy(&checkout.stderr).trim()
        ));
    }
    Ok(())
}

// ============================================================================
// Package Root Discovery & Import Resolution
// ============================================================================

pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    let mut cur = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start.to_path_buf()
    };
    if let Ok(canon) = fs::canonicalize(&cur) {
        cur = canon;
    }
    loop {
        if cur.join("chant.toml").is_file() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}

pub fn find_vendor_root(start: &Path) -> Option<PathBuf> {
    let mut cur = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start.to_path_buf()
    };
    if let Ok(canon) = fs::canonicalize(&cur) {
        cur = canon;
    }
    loop {
        if cur.join("vendor").is_dir() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}

/// Resolves package-qualified imports such as `chs-math/lib/core.chs`.
/// Returns `Ok(None)` for normal relative paths (`./`, `../`) or when no project manifest/vendor exists.
pub fn resolve_package_import(
    import_str: &str,
    project_root: Option<&Path>,
    vendor_root: Option<&Path>,
    cache_root: &Path,
) -> Result<Option<PathBuf>, String> {
    if import_str.starts_with("./")
        || import_str.starts_with("../")
        || Path::new(import_str).is_absolute()
    {
        return Ok(None);
    }

    let Some(slash_idx) = import_str.find('/') else {
        return Ok(None);
    };

    if project_root.is_none() && vendor_root.is_none() {
        return Ok(None);
    }

    let pkg_name = &import_str[..slash_idx];
    let raw_subpath = &import_str[slash_idx + 1..];
    if pkg_name.is_empty() || pkg_name == "." || pkg_name == ".." {
        return Ok(None);
    }

    // Reject path traversal escaping the package root before checking filesystem.
    let subpath = sanitize_pkg_subpath(raw_subpath)?;
    validate_pkg_name(pkg_name)?;

    // 1. Offline-first: ./vendor/<pkg>/<subpath>
    let base_for_vendor = project_root.or(vendor_root);
    if let Some(root) = base_for_vendor {
        let vendored = root.join("vendor").join(pkg_name).join(&subpath);
        if vendored.is_file() {
            return Ok(Some(vendored));
        }
    }

    // 2 & 3. Consult chant.lock + chant.toml in project_root
    let Some(root) = project_root else {
        return Err(format!(
            "package `{pkg_name}` not found in vendor/ and no `chant.toml` was found. Run `chant sync` in a project root."
        ));
    };

    let manifest_path = root.join("chant.toml");
    let manifest_src = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read `{}`: {e}", manifest_path.display()))?;
    let manifest = Manifest::parse(&manifest_src)?;

    let dep = manifest.dependencies.iter().find(|d| d.name == pkg_name);

    // Check lockfile for pinned Git package in global cache
    let lock_path = root.join("chant.lock");
    if lock_path.is_file() {
        let lock_src = fs::read_to_string(&lock_path)
            .map_err(|e| format!("failed to read `{}`: {e}", lock_path.display()))?;
        let lock = Lockfile::parse(&lock_src)?;
        if let Some(locked) = lock.find(pkg_name) {
            let cached_pkg = cache_entry_dir(cache_root, pkg_name, &locked.commit);
            if !cached_pkg.is_dir() {
                return Err(format!(
                    "package `{pkg_name}` not found in cache. Run `chant sync` to fetch dependencies."
                ));
            }
            let actual = compute_tree_checksum(&cached_pkg)?;
            if actual != locked.checksum {
                return Err(format!(
                    "integrity check failed for `{pkg_name}` in cache: expected {}, got {actual}",
                    locked.checksum
                ));
            }
            let candidate = cached_pkg.join(&subpath);
            if candidate.is_file() {
                return Ok(Some(candidate));
            }
            return Err(format!(
                "file `{}` not found inside cached package `{pkg_name}`",
                subpath.display()
            ));
        }
    }

    // 3. Local path dependency in chant.toml
    if let Some(spec) = dep {
        if let DepSource::Path { path } = &spec.source {
            let pkg_dir = root.join(path);
            let candidate = pkg_dir.join(&subpath);
            if candidate.is_file() {
                return Ok(Some(candidate));
            }
            return Err(format!(
                "file `{}` not found inside local path package `{pkg_name}` (`{}`)",
                subpath.display(),
                pkg_dir.display()
            ));
        }
        return Err(format!(
            "package `{pkg_name}` is declared in `chant.toml` but not locked/cached. Run `chant sync` to fetch dependencies."
        ));
    }

    Err(format!(
        "package `{pkg_name}` is not declared in `chant.toml` or `vendor/`"
    ))
}

pub fn clean_stale_cache(cache_root: &Path, active_entries: &HashSet<PathBuf>) -> Result<(usize, usize), String> {
    if !cache_root.is_dir() {
        return Ok((0, 0));
    }
    let mut removed_tmp = 0usize;
    let mut removed_unused = 0usize;
    let entries = fs::read_dir(cache_root)
        .map_err(|e| format!("failed to read `{}`: {e}", cache_root.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cache dir entry error: {e}"))?;
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with("tmp-") {
            if path.is_dir() {
                fs::remove_dir_all(&path)
                    .map_err(|e| format!("failed to remove `{}`: {e}", path.display()))?;
            } else {
                fs::remove_file(&path)
                    .map_err(|e| format!("failed to remove `{}`: {e}", path.display()))?;
            }
            removed_tmp += 1;
        } else if path.is_dir() && !active_entries.contains(&path) {
            fs::remove_dir_all(&path)
                .map_err(|e| format!("failed to remove `{}`: {e}", path.display()))?;
            removed_unused += 1;
        }
    }
    Ok((removed_tmp, removed_unused))
}

// ============================================================================
// TOML Subset Helpers
// ============================================================================

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == '#' {
            return &line[..i];
        }
    }
    line
}

fn parse_toml_string(raw: &str, line_no: usize, file_name: &str) -> Result<String, String> {
    let t = raw.trim();
    if !(t.starts_with('"') && t.ends_with('"') && t.len() >= 2) {
        return Err(format!("{file_name}:{line_no}: expected quoted string, found `{t}`"));
    }
    let inner = &t[1..t.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {
                    return Err(format!("{file_name}:{line_no}: trailing backslash in string"));
                }
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn parse_inline_table(
    raw: &str,
    line_no: usize,
    file_name: &str,
) -> Result<BTreeMap<String, String>, String> {
    let t = raw.trim();
    if !(t.starts_with('{') && t.ends_with('}')) {
        return Err(format!(
            "{file_name}:{line_no}: expected inline table `{{ ... }}`"
        ));
    }
    let inner = t[1..t.len() - 1].trim();
    let mut map = BTreeMap::new();
    if inner.is_empty() {
        return Ok(map);
    }

    // Split on commas outside quotes
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in inner.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == ',' {
            parts.push(&inner[start..i]);
            start = i + 1;
        }
    }
    parts.push(&inner[start..]);

    for part in parts {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let eq = p.find('=').ok_or_else(|| {
            format!("{file_name}:{line_no}: expected `key = \"value\"` in inline table")
        })?;
        let k = p[..eq].trim().to_string();
        let v = parse_toml_string(&p[eq + 1..], line_no, file_name)?;
        map.insert(k, v);
    }
    Ok(map)
}

fn escape_toml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_pkg_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = env::temp_dir().join(format!("chant_pkg_unit_{label}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn manifest_parse_valid_and_rejects_invalid_names() {
        let valid = r#"
[package]
name = "my-app"
version = "0.1.0"

[dependencies]
chs-math = { git = "https://github.com/yusrb2/chs-math", tag = "v0.1.0" }
local-lib = { path = "../chs-local" }
"#;
        let m = Manifest::parse(valid).expect("valid manifest");
        assert_eq!(m.name, "my-app");
        assert_eq!(m.dependencies.len(), 2);

        let bad_name = "[package]\nname = \"../evil\"\nversion = \"0.1.0\"\n";
        assert!(Manifest::parse(bad_name).is_err());

        let missing_pin = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { git = \"https://example.com/foo.git\" }\n";
        assert!(Manifest::parse(missing_pin).is_err());
    }

    #[test]
    fn lockfile_serializes_alphabetically() {
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![
                LockedPackage {
                    name: "z-pkg".to_string(),
                    git: "https://example.com/z.git".to_string(),
                    tag: Some("v1.0.0".to_string()),
                    rev: None,
                    commit: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
                    checksum: "sha256:00".to_string(),
                },
                LockedPackage {
                    name: "a-pkg".to_string(),
                    git: "https://example.com/a.git".to_string(),
                    tag: Some("v0.1.0".to_string()),
                    rev: None,
                    commit: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
                    checksum: "sha256:11".to_string(),
                },
            ],
        };
        let rendered = lock.render();
        let pos_a = rendered.find("name = \"a-pkg\"").unwrap();
        let pos_z = rendered.find("name = \"z-pkg\"").unwrap();
        assert!(pos_a < pos_z);
        let reparsed = Lockfile::parse(&rendered).expect("reparse");
        assert_eq!(reparsed.packages[0].name, "a-pkg");
        assert_eq!(reparsed.packages[1].name, "z-pkg");
    }

    #[test]
    fn tree_checksum_is_deterministic_and_detects_tampering() {
        let dir = temp_pkg_dir("checksum");
        fs::write(dir.join("b.chs"), "x: 1\n").unwrap();
        fs::create_dir_all(dir.join("lib")).unwrap();
        fs::write(dir.join("lib/a.chs"), "y: 2\n").unwrap();
        // .git must be ignored
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();

        let sum1 = compute_tree_checksum(&dir).unwrap();
        let sum2 = compute_tree_checksum(&dir).unwrap();
        assert_eq!(sum1, sum2);
        assert!(sum1.starts_with("sha256:"));

        fs::write(dir.join("lib/a.chs"), "y: 3\n").unwrap();
        let sum3 = compute_tree_checksum(&dir).unwrap();
        assert_ne!(sum1, sum3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolver_enforces_vendor_precedence_and_rejects_traversal() {
        let root = temp_pkg_dir("resolve");
        let cache = temp_pkg_dir("cache");
        let commit = "1234567890abcdef1234567890abcdef12345678";

        let cached_pkg = cache_entry_dir(&cache, "demo-lib", commit);
        fs::create_dir_all(cached_pkg.join("lib")).unwrap();
        fs::write(cached_pkg.join("lib/mod.chs"), "VAL: 1\n").unwrap();
        let csum = compute_tree_checksum(&cached_pkg).unwrap();

        let manifest = Manifest {
            name: "app".to_string(),
            version: "0.1.0".to_string(),
            entry: None,
            dependencies: vec![DependencySpec {
                name: "demo-lib".to_string(),
                source: DepSource::Git {
                    git: "https://example.com/demo-lib.git".to_string(),
                    tag: Some("v0.1.0".to_string()),
                    rev: None,
                },
            }],
        };
        fs::write(root.join("chant.toml"), manifest.render()).unwrap();
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![LockedPackage {
                name: "demo-lib".to_string(),
                git: "https://example.com/demo-lib.git".to_string(),
                tag: Some("v0.1.0".to_string()),
                rev: None,
                commit: commit.to_string(),
                checksum: csum,
            }],
        };
        fs::write(root.join("chant.lock"), lock.render()).unwrap();

        // Path traversal must fail
        let trav = resolve_package_import("demo-lib/../../etc/passwd", Some(&root), None, &cache);
        assert!(trav.is_err());

        // Without vendor/, resolves to cache
        let res_cache = resolve_package_import("demo-lib/lib/mod.chs", Some(&root), None, &cache)
            .unwrap()
            .unwrap();
        assert_eq!(res_cache, cached_pkg.join("lib/mod.chs"));

        // With vendor/, vendor/ takes precedence over cache
        let vendored = root.join("vendor/demo-lib/lib");
        fs::create_dir_all(&vendored).unwrap();
        fs::write(vendored.join("mod.chs"), "VAL: 2\n").unwrap();
        let res_vendor = resolve_package_import("demo-lib/lib/mod.chs", Some(&root), None, &cache)
            .unwrap()
            .unwrap();
        assert_eq!(res_vendor, root.join("vendor/demo-lib/lib/mod.chs"));

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&cache);
    }
}
