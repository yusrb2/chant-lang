use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{Expr, ExprId, ExprKind, Guard, MatchArm, MatchPattern, Program, Stmt, StmtId, StmtKind};
use crate::checker::{self, CheckedProgram};
use crate::diagnostics::Diagnostic;
use crate::lexer;
use crate::parser;
use crate::span::Span;

/// Single source file loaded during import resolution.
#[derive(Debug, Clone)]
pub struct LoadedFile {
    pub path: PathBuf,
    pub canon_path: PathBuf,
    pub source: String,
}

/// Topologically ordered collection of source files (dependencies first, entry file last).
#[derive(Debug, Clone)]
pub struct LoadedSources {
    pub files: Vec<LoadedFile>,
}

impl LoadedSources {
    /// Returns the entry file (always the last item in [`Self::files`]).
    pub fn entry(&self) -> &LoadedFile {
        self.files.last().expect("LoadedSources always contains entry file")
    }
}

/// Diagnostic paired with the exact source file and text where it originated.
#[derive(Debug, Clone)]
pub struct FileDiagnostic {
    pub path: PathBuf,
    pub source: String,
    pub diag: Diagnostic,
}

impl FileDiagnostic {
    /// Renders this diagnostic using its originating file's source buffer and path.
    pub fn render(&self) -> String {
        let display = self.path.display().to_string();
        self.diag.render(&self.source, &display)
    }
}

struct LoaderState {
    visiting: Vec<PathBuf>,
    visited: HashSet<PathBuf>,
    files: Vec<LoadedFile>,
    errors: Vec<FileDiagnostic>,
    project_root: Option<PathBuf>,
    vendor_root: Option<PathBuf>,
    cache_root: PathBuf,
}

/// Recursively resolves relative `import "..."` statements starting from an entry source buffer.
///
/// Dependencies are returned in topological order with duplicate diamond imports deduplicated
/// and circular imports rejected with `E011`.
pub fn load_sources(
    entry_source: String,
    entry_path: Option<&Path>,
) -> Result<LoadedSources, Vec<FileDiagnostic>> {
    let search_start = entry_path
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let project_root = crate::pkg::find_project_root(&search_start);
    let vendor_root = crate::pkg::find_vendor_root(&search_start);
    let cache_root = crate::pkg::resolve_pkg_cache_dir();

    let mut state = LoaderState {
        visiting: Vec::new(),
        visited: HashSet::new(),
        files: Vec::new(),
        errors: Vec::new(),
        project_root,
        vendor_root,
        cache_root,
    };

    let display_path = entry_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("<input>"));
    let visit_key = entry_path
        .and_then(|p| fs::canonicalize(p).ok())
        .unwrap_or_else(|| display_path.clone());
    let base_dir = entry_path
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    visit_module(visit_key, display_path, base_dir, entry_source, &mut state);

    if state.errors.is_empty() {
        Ok(LoadedSources { files: state.files })
    } else {
        Err(state.errors)
    }
}

fn visit_module(
    canon_key: PathBuf,
    display_path: PathBuf,
    base_dir: PathBuf,
    source: String,
    state: &mut LoaderState,
) {
    state.visiting.push(canon_key.clone());

    let tokens = match lexer::tokenize(&source) {
        Ok(t) => t,
        Err(diags) => {
            for diag in diags {
                state.errors.push(FileDiagnostic {
                    path: display_path.clone(),
                    source: source.clone(),
                    diag,
                });
            }
            state.visiting.pop();
            return;
        }
    };

    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(diags) => {
            for diag in diags {
                state.errors.push(FileDiagnostic {
                    path: display_path.clone(),
                    source: source.clone(),
                    diag,
                });
            }
            state.visiting.pop();
            return;
        }
    };

    for &stmt_id in &program.root {
        if let StmtKind::Import {
            path,
            path_span,
            ..
        } = program.stmt(stmt_id).kind
        {
            let joined = if let Some(std_rel) = path.strip_prefix("std/") {
                resolve_stdlib_import(std_rel, state.project_root.as_deref(), &base_dir)
                    .unwrap_or_else(|| base_dir.join(path))
            } else {
                match crate::pkg::resolve_package_import(
                    path,
                    state.project_root.as_deref(),
                    state.vendor_root.as_deref(),
                    &state.cache_root,
                ) {
                    Ok(Some(resolved)) => resolved,
                    Ok(None) => base_dir.join(path),
                    Err(msg) => {
                        state.errors.push(FileDiagnostic {
                            path: display_path.clone(),
                            source: source.clone(),
                            diag: Diagnostic::error(
                                "E011",
                                "Package Import Resolution Failed",
                                msg,
                                "Check `chant.toml`, `chant.lock`, or run `chant sync` / `chant vendor`.",
                                path_span,
                            ),
                        });
                        continue;
                    }
                }
            };
            let dep_canon = match fs::canonicalize(&joined) {
                Ok(c) => c,
                Err(e) => {
                    state.errors.push(FileDiagnostic {
                        path: display_path.clone(),
                        source: source.clone(),
                        diag: Diagnostic::error(
                            "E011",
                            "Import File Not Found",
                            format!("Could not resolve import `{path}` (`{}`): {e}.", joined.display()),
                            "Check the relative path inside `import \"...\"`.",
                            path_span,
                        ),
                    });
                    continue;
                }
            };

            if state.visiting.contains(&dep_canon) {
                state.errors.push(FileDiagnostic {
                    path: display_path.clone(),
                    source: source.clone(),
                    diag: Diagnostic::error(
                        "E011",
                        "Circular Import Detected",
                        format!("Importing `{path}` creates a circular dependency."),
                        "Break the cycle by extracting shared `task` definitions into a separate helper `.chs` file.",
                        path_span,
                    ),
                });
                continue;
            }

            if state.visited.contains(&dep_canon) {
                continue;
            }

            let dep_src = match fs::read_to_string(&dep_canon) {
                Ok(s) => s,
                Err(e) => {
                    state.errors.push(FileDiagnostic {
                        path: display_path.clone(),
                        source: source.clone(),
                        diag: Diagnostic::error(
                            "E011",
                            "Failed to Read Imported File",
                            format!("Could not read `{path}`: {e}."),
                            "Verify file permissions and UTF-8 encoding of the imported `.chs` file.",
                            path_span,
                        ),
                    });
                    continue;
                }
            };

            let dep_base = dep_canon
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            visit_module(dep_canon, joined, dep_base, dep_src, state);
        }
    }

    state.visiting.pop();
    state.visited.insert(canon_key.clone());
    state.files.push(LoadedFile {
        path: display_path,
        canon_path: canon_key,
        source,
    });
}

fn resolve_stdlib_import(
    std_rel: &str,
    project_root: Option<&Path>,
    base_dir: &Path,
) -> Option<PathBuf> {
    let clean = std_rel.trim_end_matches(".chs");
    if clean.is_empty() || clean.contains("..") || clean.starts_with('/') {
        return None;
    }
    let rel_chs = format!("{clean}.chs");

    if let Some(env_dir) = std::env::var_os("CHANT_STDLIB_DIR") {
        let p1 = PathBuf::from(&env_dir).join("std").join(&rel_chs);
        if p1.is_file() {
            return Some(p1);
        }
        let p2 = PathBuf::from(&env_dir).join(&rel_chs);
        if p2.is_file() {
            return Some(p2);
        }
    }

    for start in [project_root, Some(base_dir)].into_iter().flatten() {
        let mut cur = Some(start);
        while let Some(dir) = cur {
            let candidate = dir.join("stdlib").join("std").join(&rel_chs);
            if candidate.is_file() {
                return Some(candidate);
            }
            cur = dir.parent();
        }
    }

    let manifest_stdlib = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../stdlib/std")
        .join(&rel_chs);
    if manifest_stdlib.is_file() {
        return Some(manifest_stdlib);
    }

    None
}

/// Parses and merges all modules inside [`LoadedSources`] and runs the Chant type/guardrail checker.
pub fn compile_loaded<'src>(
    loaded: &'src LoadedSources,
) -> Result<CheckedProgram<'src>, Vec<FileDiagnostic>> {
    let mut parsed_programs = Vec::with_capacity(loaded.files.len());
    let mut parse_errors = Vec::new();

    for file in &loaded.files {
        match lexer::tokenize(&file.source).and_then(|t| parser::parse(&t)) {
            Ok(prog) => parsed_programs.push(prog),
            Err(diags) => {
                for diag in diags {
                    parse_errors.push(FileDiagnostic {
                        path: file.path.clone(),
                        source: file.source.clone(),
                        diag,
                    });
                }
            }
        }
    }

    if !parse_errors.is_empty() {
        return Err(parse_errors);
    }

    let total_exprs: usize = parsed_programs.iter().map(|p| p.exprs.len()).sum();
    let total_stmts: usize = parsed_programs.iter().map(|p| p.stmts.len()).sum();
    let mut merged = Program::with_capacity(total_exprs, total_stmts);
    let entry_path = &loaded.entry().path;
    merged.project_root = Some(
        crate::pkg::find_project_root(entry_path)
            .or_else(|| entry_path.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from(".")),
    );
    let mut span_origins: Vec<(Span, usize)> = Vec::with_capacity(total_stmts + total_exprs);
    let mut module_errors = Vec::new();

    let mut canon_to_idx: std::collections::HashMap<PathBuf, usize> =
        std::collections::HashMap::with_capacity(loaded.files.len());
    for (idx, f) in loaded.files.iter().enumerate() {
        canon_to_idx.insert(f.canon_path.clone(), idx);
    }
    let cache_root = crate::pkg::resolve_pkg_cache_dir();
    let vendor_root = crate::pkg::find_vendor_root(entry_path);
    let mut flat_imported: HashSet<usize> = HashSet::new();
    let mut used_prefixes: HashSet<String> = HashSet::new();

    let last_idx = parsed_programs.len().saturating_sub(1);
    for (file_idx, prog) in parsed_programs.into_iter().enumerate() {
        let is_entry = file_idx == last_idx;
        let file_dir = loaded.files[file_idx]
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let dir_idx = merged.embed_dirs.len() as u32;
        merged.embed_dirs.push(file_dir.clone());
        let expr_offset = merged.exprs.len() as u32;
        let stmt_offset = merged.stmts.len() as u32;
        let tuple_offset = merged.tuple_type_specs.len() as u32;

        for tspec in &prog.tuple_type_specs {
            let rebased_spec: Vec<_> = tspec
                .iter()
                .map(|&ts| rebase_type_spec(ts, tuple_offset))
                .collect();
            merged.tuple_type_specs.push(rebased_spec);
        }

        let mut exports = std::collections::HashMap::new();
        for &root_stmt in &prog.root {
            match &prog.stmt(root_stmt).kind {
                StmtKind::Task { is_pub, name, .. }
                | StmtKind::Enum { is_pub, name, .. }
                | StmtKind::Record { is_pub, name, .. } => {
                    exports.insert((*name).to_string(), *is_pub);
                }
                StmtKind::Decl {
                    is_pub,
                    mutable: false,
                    name,
                    ..
                } => {
                    exports.insert((*name).to_string(), *is_pub);
                }
                StmtKind::Import { path, alias, .. } => {
                    let joined = if let Some(std_rel) = path.strip_prefix("std/") {
                        resolve_stdlib_import(std_rel, merged.project_root.as_deref(), &file_dir)
                            .unwrap_or_else(|| file_dir.join(path))
                    } else if let Ok(Some(resolved)) = crate::pkg::resolve_package_import(
                        path,
                        merged.project_root.as_deref(),
                        vendor_root.as_deref(),
                        &cache_root,
                    ) {
                        resolved
                    } else {
                        file_dir.join(path)
                    };
                    if let Ok(canon) = fs::canonicalize(&joined) {
                        if let Some(&target_idx) = canon_to_idx.get(&canon) {
                            if let Some(al) = alias {
                                let prefix = if let Some(existing) = merged.module_mangle_prefixes.get(&target_idx) {
                                    existing.clone()
                                } else {
                                    let mut cand = format!("mod_{al}__");
                                    if !used_prefixes.insert(cand.clone()) {
                                        cand = format!("mod_{al}_{target_idx}__");
                                        used_prefixes.insert(cand.clone());
                                    }
                                    merged.module_mangle_prefixes.insert(target_idx, cand.clone());
                                    cand
                                };
                                merged.namespaces.insert((file_idx, (*al).to_string()), (target_idx, prefix));
                            } else {
                                flat_imported.insert(target_idx);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        merged.module_exports.insert(file_idx, exports);

        for (i, e) in prog.exprs.iter().enumerate() {
            span_origins.push((e.span, file_idx));
            merged.expr_owner.insert(expr_offset + i as u32, file_idx);
            merged.exprs.push(rebase_expr(e, expr_offset, dir_idx));
        }
        for (i, s) in prog.stmts.iter().enumerate() {
            span_origins.push((s.span, file_idx));
            merged.stmt_owner.insert(stmt_offset + i as u32, file_idx);
            merged.stmts.push(rebase_stmt(s, expr_offset, stmt_offset, tuple_offset));
        }
        for &pid in &prog.pipe_calls {
            merged.pipe_calls.insert(pid + expr_offset);
        }
        for (eid, names) in &prog.expr_arg_names {
            merged.expr_arg_names.insert(*eid + expr_offset, names.clone());
        }
        for (sid, names) in &prog.stmt_arg_names {
            merged.stmt_arg_names.insert(*sid + stmt_offset, names.clone());
        }

        for root_stmt in prog.root {
            let rebased_id = StmtId(root_stmt.0 + stmt_offset);
            let stmt = merged.stmt(rebased_id);
            match &stmt.kind {
                StmtKind::Import { .. } => {
                    // Already resolved during `load_sources`.
                }
                StmtKind::Test { .. } | StmtKind::Bench { .. } if !is_entry => {
                    // Inline tests/benchmarks in imported modules are skipped during entry compilation.
                }
                StmtKind::Task { .. }
                | StmtKind::Enum { .. }
                | StmtKind::Record { .. }
                | StmtKind::Contract { .. }
                | StmtKind::Decl { mutable: false, .. }
                | StmtKind::Calc { .. } => {
                    merged.root.push(rebased_id);
                }
                _ if is_entry => {
                    merged.root.push(rebased_id);
                }
                _ => {
                    let src_file = &loaded.files[file_idx];
                    module_errors.push(FileDiagnostic {
                        path: src_file.path.clone(),
                        source: src_file.source.clone(),
                        diag: Diagnostic::error(
                            "E011",
                            "Imperative Statement in Imported Module",
                            "Imported `.chs` modules may only export `task` definitions and immutable top-level constants.",
                            "Wrap executable code inside a `task` and invoke it from your main script.",
                            stmt.span,
                        ),
                    });
                }
            }
        }
    }

    if !module_errors.is_empty() {
        return Err(module_errors);
    }

    for flat_idx in flat_imported {
        merged.module_mangle_prefixes.remove(&flat_idx);
    }

    checker::check(merged).map_err(|diags| {
        let entry = loaded.entry();
        diags
            .into_iter()
            .map(|diag| {
                let file_idx = span_origins
                    .iter()
                    .rev()
                    .find(|(sp, _)| *sp == diag.span)
                    .map(|(_, idx)| *idx)
                    .unwrap_or(loaded.files.len() - 1);
                let owner = &loaded.files[file_idx];
                let _ = entry;
                FileDiagnostic {
                    path: owner.path.clone(),
                    source: owner.source.clone(),
                    diag,
                }
            })
            .collect()
    })
}

fn rebase_expr<'src>(expr: &Expr<'src>, expr_offset: u32, dir_idx: u32) -> Expr<'src> {
    let reb = |id: ExprId| ExprId(id.0 + expr_offset);
    let kind = match &expr.kind {
        ExprKind::Str { raw, parts } => ExprKind::Str {
            raw,
            parts: parts.clone(),
        },
        ExprKind::FStr { raw, parts } => ExprKind::FStr {
            raw,
            parts: parts
                .iter()
                .map(|p| match p {
                    crate::ast::FStrPart::Lit(s) => crate::ast::FStrPart::Lit(s),
                    crate::ast::FStrPart::Expr(id) => crate::ast::FStrPart::Expr(reb(*id)),
                })
                .collect(),
        },
        ExprKind::Num { value, raw } => ExprKind::Num { value: *value, raw },
        ExprKind::Unit => ExprKind::Unit,
        ExprKind::Bool(b) => ExprKind::Bool(*b),
        ExprKind::List(items) => ExprKind::List(items.iter().copied().map(reb).collect()),
        ExprKind::MapInit(m) => ExprKind::MapInit(*m),
        ExprKind::Var(s) => ExprKind::Var(s),
        ExprKind::Args => ExprKind::Args,
        ExprKind::Unary { op, expr: inner } => ExprKind::Unary {
            op: *op,
            expr: reb(*inner),
        },
        ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary {
            op: *op,
            lhs: reb(*lhs),
            rhs: reb(*rhs),
        },
        ExprKind::IsEmpty(id) => ExprKind::IsEmpty(reb(*id)),
        ExprKind::IsNotEmpty(id) => ExprKind::IsNotEmpty(reb(*id)),
        ExprKind::CountOf(id) => ExprKind::CountOf(reb(*id)),
        ExprKind::Exists(id) => ExprKind::Exists(reb(*id)),
        ExprKind::NotExists(id) => ExprKind::NotExists(reb(*id)),
        ExprKind::Call {
            namespace,
            name,
            name_span,
            args,
        } => ExprKind::Call {
            namespace: *namespace,
            name,
            name_span: *name_span,
            args: args.iter().copied().map(reb).collect(),
        },
        ExprKind::NamespaceConst {
            namespace,
            ns_span,
            name,
            name_span,
        } => ExprKind::NamespaceConst {
            namespace: *namespace,
            ns_span: *ns_span,
            name: *name,
            name_span: *name_span,
        },
        ExprKind::Now => ExprKind::Now,
        ExprKind::Timestamp => ExprKind::Timestamp,
        ExprKind::Os => ExprKind::Os,
        ExprKind::Arch => ExprKind::Arch,
        ExprKind::Split { text, sep } => ExprKind::Split {
            text: reb(*text),
            sep: reb(*sep),
        },
        ExprKind::Join { list, sep } => ExprKind::Join {
            list: reb(*list),
            sep: reb(*sep),
        },
        ExprKind::Replace { old, new, text } => ExprKind::Replace {
            old: reb(*old),
            new: reb(*new),
            text: reb(*text),
        },
        ExprKind::FilesIn(dir) => ExprKind::FilesIn(reb(*dir)),
        ExprKind::ListAt {
            list,
            index,
            default,
        } => ExprKind::ListAt {
            list: reb(*list),
            index: reb(*index),
            default: default.map(|d| reb(d)),
        },
        ExprKind::SliceRange { target, start, end } => ExprKind::SliceRange {
            target: reb(*target),
            start: start.map(|s| reb(s)),
            end: end.map(|e| reb(e)),
        },
        ExprKind::EmbedAsset {
            path,
            is_str,
            dir_idx: existing_dir,
        } => ExprKind::EmbedAsset {
            path,
            is_str: *is_str,
            dir_idx: existing_dir.or(Some(dir_idx)),
        },
        ExprKind::EnumVariant {
            namespace,
            enum_name,
            enum_span,
            variant_name,
            variant_span,
        } => ExprKind::EnumVariant {
            namespace: *namespace,
            enum_name,
            enum_span: *enum_span,
            variant_name,
            variant_span: *variant_span,
        },
        ExprKind::ResultOk(inner) => ExprKind::ResultOk(reb(*inner)),
        ExprKind::ResultErr(inner) => ExprKind::ResultErr(reb(*inner)),
        ExprKind::ResultIsOk(inner) => ExprKind::ResultIsOk(reb(*inner)),
        ExprKind::Try(inner) => ExprKind::Try(reb(*inner)),
        ExprKind::MapErr {
            expr,
            mapper,
            mapper_span,
        } => ExprKind::MapErr {
            expr: reb(*expr),
            mapper: *mapper,
            mapper_span: *mapper_span,
        },
        ExprKind::RecordInit {
            namespace,
            name,
            name_span,
            fields,
        } => ExprKind::RecordInit {
            namespace: *namespace,
            name,
            name_span: *name_span,
            fields: fields.iter().map(|&(f, sp, e)| (f, sp, reb(e))).collect(),
        },
        ExprKind::FieldAccess {
            target,
            field,
            field_span,
        } => ExprKind::FieldAccess {
            target: reb(*target),
            field,
            field_span: *field_span,
        },
        ExprKind::MutRef(inner) => ExprKind::MutRef(reb(*inner)),
        ExprKind::Tuple(elems) => ExprKind::Tuple(elems.iter().map(|&e| reb(e)).collect()),
        ExprKind::TupleIndex {
            target,
            index,
            index_span,
        } => ExprKind::TupleIndex {
            target: reb(*target),
            index: *index,
            index_span: *index_span,
        },
        ExprKind::OptionSome(inner) => ExprKind::OptionSome(reb(*inner)),
        ExprKind::OptionNone => ExprKind::OptionNone,
        ExprKind::OptionUnwrapOr { expr, default } => ExprKind::OptionUnwrapOr {
            expr: reb(*expr),
            default: reb(*default),
        },
        ExprKind::OrReturn { expr, ret_val } => ExprKind::OrReturn {
            expr: reb(*expr),
            ret_val: ret_val.map(reb),
        },
    };
    Expr {
        kind,
        span: expr.span,
    }
}

fn rebase_guard(guard: &Guard, expr_offset: u32, stmt_offset: u32) -> Guard {
    match guard {
        Guard::Stop {
            message,
            explicit_message,
            span,
        } => Guard::Stop {
            message: ExprId(message.0 + expr_offset),
            explicit_message: *explicit_message,
            span: *span,
        },
        Guard::Skip { span } => Guard::Skip { span: *span },
        Guard::Block { body, span } => Guard::Block {
            body: body.iter().map(|s| StmtId(s.0 + stmt_offset)).collect(),
            span: *span,
        },
        Guard::Expr { value, span } => Guard::Expr {
            value: ExprId(value.0 + expr_offset),
            span: *span,
        },
    }
}

fn rebase_type_spec<'src>(
    ts: crate::ast::TypeSpec<'src>,
    tuple_offset: u32,
) -> crate::ast::TypeSpec<'src> {
    match ts {
        crate::ast::TypeSpec::Tuple(id) => crate::ast::TypeSpec::Tuple(id + tuple_offset),
        other => other,
    }
}

fn rebase_stmt<'src>(
    stmt: &Stmt<'src>,
    expr_offset: u32,
    stmt_offset: u32,
    tuple_offset: u32,
) -> Stmt<'src> {
    let re = |id: ExprId| ExprId(id.0 + expr_offset);
    let rs = |id: StmtId| StmtId(id.0 + stmt_offset);
    let rg = |g: &Option<Guard>| g.as_ref().map(|inner| rebase_guard(inner, expr_offset, stmt_offset));

    let kind = match &stmt.kind {
        StmtKind::Decl {
            mutable,
            is_const,
            is_pub,
            name,
            name_span,
            declared_ty,
            value,
        } => StmtKind::Decl {
            mutable: *mutable,
            is_const: *is_const,
            is_pub: *is_pub,
            name,
            name_span: *name_span,
            declared_ty: declared_ty.map(|(ts, sp)| (rebase_type_spec(ts, tuple_offset), sp)),
            value: value.map(&re),
        },
        StmtKind::Assign {
            name,
            name_span,
            op,
            value,
        } => StmtKind::Assign {
            name,
            name_span: *name_span,
            op: *op,
            value: value.map(re),
        },
        StmtKind::Ask {
            prompt,
            target,
            target_span,
            guard,
        } => StmtKind::Ask {
            prompt: re(*prompt),
            target,
            target_span: *target_span,
            guard: rg(guard),
        },
        StmtKind::ToNumber {
            source,
            source_span,
            target,
            target_span,
            guard,
        } => StmtKind::ToNumber {
            source,
            source_span: *source_span,
            target,
            target_span: *target_span,
            guard: rg(guard),
        },
        StmtKind::ToText {
            source,
            source_span,
            target,
            target_span,
        } => StmtKind::ToText {
            source,
            source_span: *source_span,
            target,
            target_span: *target_span,
        },
        StmtKind::ToFlag {
            source,
            source_span,
            target,
            target_span,
            guard,
        } => StmtKind::ToFlag {
            source,
            source_span: *source_span,
            target,
            target_span: *target_span,
            guard: rg(guard),
        },
        StmtKind::Show { value } => StmtKind::Show { value: re(*value) },
        StmtKind::Calc {
            expr,
            target,
            target_span,
            allow_any_type,
        } => StmtKind::Calc {
            expr: re(*expr),
            target,
            target_span: *target_span,
            allow_any_type: *allow_any_type,
        },
        StmtKind::If {
            cond,
            then_body,
            else_body,
            inline,
        } => StmtKind::If {
            cond: re(*cond),
            then_body: then_body.iter().copied().map(rs).collect(),
            else_body: else_body
                .as_ref()
                .map(|b| b.iter().copied().map(rs).collect()),
            inline: *inline,
        },
        StmtKind::Stop { message } => StmtKind::Stop {
            message: re(*message),
        },
        StmtKind::Exit { code } => StmtKind::Exit { code: re(*code) },
        StmtKind::Sleep { duration, unit } => StmtKind::Sleep {
            duration: re(*duration),
            unit: *unit,
        },
        StmtKind::Break { label } => StmtKind::Break { label: *label },
        StmtKind::Skip { label } => StmtKind::Skip { label: *label },
        StmtKind::Add {
            value,
            list,
            list_span,
        } => StmtKind::Add {
            value: re(*value),
            list,
            list_span: *list_span,
        },
        StmtKind::Remove {
            value,
            list,
            list_span,
        } => StmtKind::Remove {
            value: re(*value),
            list,
            list_span: *list_span,
        },
        StmtKind::Each {
            label,
            idx_var,
            item,
            item_span,
            list,
            list_span,
            list_expr,
            body,
        } => StmtKind::Each {
            label: *label,
            idx_var: *idx_var,
            item,
            item_span: *item_span,
            list,
            list_span: *list_span,
            list_expr: list_expr.map(re),
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::EachRange {
            label,
            var,
            var_span,
            start,
            end,
            inclusive,
            body,
        } => StmtKind::EachRange {
            label: *label,
            var,
            var_span: *var_span,
            start: re(*start),
            end: re(*end),
            inclusive: *inclusive,
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::EachFileLine {
            label,
            item,
            item_span,
            path,
            guard,
            body,
        } => StmtKind::EachFileLine {
            label: *label,
            item,
            item_span: *item_span,
            path: re(*path),
            guard: rg(guard),
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::EachStdinLine {
            label,
            item,
            item_span,
            body,
        } => StmtKind::EachStdinLine {
            label: *label,
            item,
            item_span: *item_span,
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::Repeat { label, kind, body } => StmtKind::Repeat {
            label: *label,
            kind: match kind {
                crate::ast::RepeatKind::Forever => crate::ast::RepeatKind::Forever,
                crate::ast::RepeatKind::Times(c) => crate::ast::RepeatKind::Times(re(*c)),
                crate::ast::RepeatKind::While(c) => crate::ast::RepeatKind::While(re(*c)),
            },
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::Run {
            command,
            target,
            guard,
        } => StmtKind::Run {
            command: re(*command),
            target: *target,
            guard: rg(guard),
        },
        StmtKind::RunExec { args, guard } => StmtKind::RunExec {
            args: re(*args),
            guard: rg(guard),
        },
        StmtKind::Env {
            name,
            target,
            target_span,
            default_val,
            guard,
        } => StmtKind::Env {
            name: re(*name),
            target,
            target_span: *target_span,
            default_val: default_val.map(re),
            guard: rg(guard),
        },
        StmtKind::Read {
            mode,
            path,
            target,
            target_span,
            guard,
        } => StmtKind::Read {
            mode: *mode,
            path: re(*path),
            target,
            target_span: *target_span,
            guard: rg(guard),
        },
        StmtKind::Write {
            content,
            path,
            append,
            guard,
        } => StmtKind::Write {
            content: re(*content),
            path: re(*path),
            append: *append,
            guard: rg(guard),
        },
        StmtKind::Capture {
            mode,
            command,
            target,
            target_span,
            guard,
        } => StmtKind::Capture {
            mode: *mode,
            command: re(*command),
            target,
            target_span: *target_span,
            guard: rg(guard),
        },
        StmtKind::CaptureExec {
            args,
            target,
            target_span,
            guard,
        } => StmtKind::CaptureExec {
            args: re(*args),
            target,
            target_span: *target_span,
            guard: rg(guard),
        },
        StmtKind::Arg {
            index,
            target,
            target_span,
            default_val,
            guard,
        } => StmtKind::Arg {
            index: re(*index),
            target,
            target_span: *target_span,
            default_val: default_val.map(re),
            guard: rg(guard),
        },
        StmtKind::Task {
            attrs,
            is_pub,
            name,
            name_span,
            generics,
            params,
            return_ty,
            return_span,
            body,
        } => StmtKind::Task {
            attrs: *attrs,
            is_pub: *is_pub,
            name,
            name_span: *name_span,
            generics: generics.clone(),
            params: params
                .iter()
                .map(|p| {
                    let mut np = p.clone();
                    np.ty = rebase_type_spec(np.ty, tuple_offset);
                    np.default = np.default.map(re);
                    np
                })
                .collect(),
            return_ty: return_ty.map(|rt| rebase_type_spec(rt, tuple_offset)),
            return_span: *return_span,
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::Contract {
            name,
            name_span,
            methods,
        } => StmtKind::Contract {
            name,
            name_span: *name_span,
            methods: methods.clone(),
        },
        StmtKind::Do {
            namespace,
            name,
            name_span,
        } => StmtKind::Do {
            namespace: *namespace,
            name,
            name_span: *name_span,
        },
        StmtKind::Call {
            namespace,
            name,
            name_span,
            args,
        } => StmtKind::Call {
            namespace: *namespace,
            name,
            name_span: *name_span,
            args: args.iter().copied().map(re).collect(),
        },
        StmtKind::Return { value } => StmtKind::Return {
            value: value.map(re),
        },
        StmtKind::Defer { body } => StmtKind::Defer {
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::ErrDefer { body } => StmtKind::ErrDefer {
            body: body.iter().copied().map(rs).collect(),
        },
        StmtKind::StaticAssert {
            cond,
            msg,
            msg_span,
        } => StmtKind::StaticAssert {
            cond: re(*cond),
            msg,
            msg_span: *msg_span,
        },
        StmtKind::Import {
            path,
            path_span,
            alias,
            alias_span,
        } => StmtKind::Import {
            path,
            path_span: *path_span,
            alias: *alias,
            alias_span: *alias_span,
        },
        StmtKind::MapSet {
            map,
            map_span,
            key,
            value,
        } => StmtKind::MapSet {
            map,
            map_span: *map_span,
            key: re(*key),
            value: re(*value),
        },
        StmtKind::MapRemove {
            map,
            map_span,
            key,
        } => StmtKind::MapRemove {
            map,
            map_span: *map_span,
            key: re(*key),
        },
        StmtKind::MapGet {
            map,
            map_span,
            key,
            target,
            target_span,
            default_val,
            guard,
        } => StmtKind::MapGet {
            map,
            map_span: *map_span,
            key: re(*key),
            target,
            target_span: *target_span,
            default_val: default_val.map(re),
            guard: rg(guard),
        },
        StmtKind::Extract {
            template,
            template_span,
            literals,
            keys,
            source,
            target,
            target_span,
            guard,
        } => StmtKind::Extract {
            template,
            template_span: *template_span,
            literals: literals.clone(),
            keys: keys.clone(),
            source: re(*source),
            target,
            target_span: *target_span,
            guard: rg(guard),
        },
        StmtKind::SplitDestruct {
            text,
            sep,
            targets,
            guard,
        } => StmtKind::SplitDestruct {
            text: re(*text),
            sep: re(*sep),
            targets: targets.clone(),
            guard: rg(guard),
        },
        StmtKind::Test {
            name,
            name_span,
            body,
        } => StmtKind::Test {
            name,
            name_span: *name_span,
            body: body.iter().map(|s| rs(*s)).collect(),
        },
        StmtKind::Bench {
            name,
            name_span,
            body,
        } => StmtKind::Bench {
            name,
            name_span: *name_span,
            body: body.iter().map(|s| rs(*s)).collect(),
        },
        StmtKind::Assert { cond, line } => StmtKind::Assert {
            cond: re(*cond),
            line: *line,
        },
        StmtKind::AssertEq {
            actual,
            expected,
            line,
        } => StmtKind::AssertEq {
            actual: re(*actual),
            expected: re(*expected),
            line: *line,
        },
        StmtKind::Enum {
            is_pub,
            name,
            name_span,
            variants,
            derive,
        } => StmtKind::Enum {
            is_pub: *is_pub,
            name,
            name_span: *name_span,
            variants: variants.clone(),
            derive: *derive,
        },
        StmtKind::Record {
            is_pub,
            name,
            name_span,
            fields,
        } => StmtKind::Record {
            is_pub: *is_pub,
            name,
            name_span: *name_span,
            fields: fields
                .iter()
                .map(|f| {
                    let mut nf = f.clone();
                    nf.ty = rebase_type_spec(nf.ty, tuple_offset);
                    nf
                })
                .collect(),
        },
        StmtKind::FieldAssign {
            target,
            target_span,
            field,
            field_span,
            op,
            value,
        } => StmtKind::FieldAssign {
            target,
            target_span: *target_span,
            field,
            field_span: *field_span,
            op: *op,
            value: value.map(re),
        },
        StmtKind::TupleDestruct { targets, value } => StmtKind::TupleDestruct {
            targets: targets.clone(),
            value: re(*value),
        },
        StmtKind::Match { target, arms } => StmtKind::Match {
            target: re(*target),
            arms: arms
                .iter()
                .map(|arm| MatchArm {
                    pattern: match &arm.pattern {
                        MatchPattern::EnumVariant {
                            namespace,
                            enum_name,
                            enum_span,
                            variant_name,
                            variant_span,
                        } => MatchPattern::EnumVariant {
                            namespace: *namespace,
                            enum_name,
                            enum_span: *enum_span,
                            variant_name,
                            variant_span: *variant_span,
                        },
                        MatchPattern::Num { value, span } => MatchPattern::Num {
                            value: *value,
                            span: *span,
                        },
                        MatchPattern::Text { value, span } => MatchPattern::Text {
                            value,
                            span: *span,
                        },
                        MatchPattern::Wildcard(span) => MatchPattern::Wildcard(*span),
                        MatchPattern::OptionSome { bind, bind_span } => MatchPattern::OptionSome {
                            bind,
                            bind_span: *bind_span,
                        },
                        MatchPattern::OptionNone(span) => MatchPattern::OptionNone(*span),
                    },
                    body: arm.body.iter().map(|s| rs(*s)).collect(),
                    span: arm.span,
                })
                .collect(),
        },
        StmtKind::LetElse {
            pattern,
            expr,
            else_body,
        } => StmtKind::LetElse {
            pattern: pattern.clone(),
            expr: re(*expr),
            else_body: else_body.iter().map(|s| rs(*s)).collect(),
        },
    };
    Stmt {
        kind,
        span: stmt.span,
    }
}
