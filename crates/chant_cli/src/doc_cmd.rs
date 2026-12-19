use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chant_core::ast::StmtKind;
use chant_core::{lexer, parser};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFormat {
    Html,
    Markdown,
}

#[derive(Debug, Clone)]
struct ModuleDoc {
    title: String,
    slug: String,
    enums: Vec<EnumDoc>,
    tasks: Vec<TaskDoc>,
}

#[derive(Debug, Clone)]
struct EnumDoc {
    name: String,
    docs: Vec<String>,
    variants: Vec<String>,
}

#[derive(Debug, Clone)]
struct TaskDoc {
    name: String,
    params: Vec<(String, String)>,
    return_ty: Option<String>,
    pure_tag: &'static str,
    summary_lines: Vec<String>,
    param_docs: Vec<(String, String)>,
    return_doc: Option<String>,
}

pub fn cmd_doc(args: &[String]) -> i32 {
    let mut input_path: Option<&str> = None;
    let mut out_path: Option<&str> = None;
    let mut explicit_format: Option<DocFormat> = None;
    let mut i = 0usize;

    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                if i + 1 >= args.len() {
                    eprintln!("Expected output path after `{}`.", args[i]);
                    return 1;
                }
                out_path = Some(&args[i + 1]);
                i += 2;
            }
            "--format" => {
                if i + 1 >= args.len() {
                    eprintln!("Expected `html` or `markdown` after `--format`.");
                    return 1;
                }
                match args[i + 1].as_str() {
                    "html" => explicit_format = Some(DocFormat::Html),
                    "markdown" | "md" => explicit_format = Some(DocFormat::Markdown),
                    other => {
                        eprintln!("Unknown `--format` value `{other}` (expected `html` or `markdown`).");
                        return 1;
                    }
                }
                i += 2;
            }
            a if a.starts_with('-') => {
                eprintln!(
                    "Unknown flag `{a}` for `doc`.\nUsage: chant doc <file_or_dir> [--format html|markdown] [-o <out>]"
                );
                return 1;
            }
            a => {
                if input_path.is_some() {
                    eprintln!("Usage: chant doc <file_or_dir> [--format html|markdown] [-o <out>]");
                    return 1;
                }
                input_path = Some(a);
                i += 1;
            }
        }
    }

    let Some(raw_input) = input_path else {
        eprintln!("Usage: chant doc <file_or_dir> [--format html|markdown] [-o <out>]");
        return 1;
    };

    let input = Path::new(raw_input);
    let is_dir = input.is_dir();

    // Preserve backward compatibility for `chant doc file.chs [--out file.md]`:
    // default to Markdown for single files unless `--format html` or a non-.md `-o` is given.
    let format = explicit_format.unwrap_or_else(|| {
        if is_dir {
            DocFormat::Html
        } else if let Some(out) = out_path {
            if out.ends_with(".md") {
                DocFormat::Markdown
            } else {
                DocFormat::Html
            }
        } else {
            DocFormat::Markdown
        }
    });

    let chs_files = match collect_chs_files(input) {
        Ok(files) if !files.is_empty() => files,
        Ok(_) => {
            eprintln!("No `.chs` files found in `{}`.", input.display());
            return 1;
        }
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };

    let mut modules = Vec::with_capacity(chs_files.len());
    for file in &chs_files {
        let f_str = file.to_string_lossy();
        let Ok((source, checked)) = crate::read_and_check(&f_str) else {
            return 1;
        };
        let entry_prog = match lexer::tokenize(&source).and_then(|toks| parser::parse(&toks)) {
            Ok(p) => p,
            Err(diags) => {
                for d in &diags {
                    eprintln!("{}", d.render(&source, &f_str));
                }
                return 1;
            }
        };
        let title = if is_dir {
            file.strip_prefix(input)
                .unwrap_or(file)
                .to_string_lossy()
                .replace('\\', "/")
        } else {
            file.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&f_str)
                .to_string()
        };
        modules.push(extract_module_doc(&title, &source, &entry_prog, &checked.program));
    }

    match format {
        DocFormat::Markdown => {
            let mut md = String::new();
            for (idx, m) in modules.iter().enumerate() {
                if idx > 0 {
                    md.push_str("\n---\n\n");
                }
                md.push_str(&render_module_markdown(m));
            }
            if let Some(out_file) = out_path {
                if let Err(e) = fs::write(out_file, &md) {
                    eprintln!("Failed to write `{out_file}`: {e}");
                    return 1;
                }
                println!("Generated documentation: {out_file}");
            } else {
                print!("{md}");
            }
        }
        DocFormat::Html => {
            let out_dir = PathBuf::from(out_path.unwrap_or("target/doc"));
            if let Err(e) = write_html_site(&out_dir, &modules) {
                eprintln!("Failed to generate HTML docs: {e}");
                return 1;
            }
            println!(
                "Generated HTML documentation ({} module(s)) in `{}`.",
                modules.len(),
                out_dir.display()
            );
        }
    }

    0
}

fn collect_chs_files(input: &Path) -> Result<Vec<PathBuf>, String> {
    if input.is_file() {
        return Ok(vec![input.to_path_buf()]);
    }
    if !input.is_dir() {
        return Err(format!("Path `{}` does not exist.", input.display()));
    }
    let mut out = Vec::new();
    collect_dir_recursive(input, &mut out)?;
    out.sort();
    Ok(out)
}

fn collect_dir_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory `{}`: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_dir_recursive(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("chs") {
            out.push(path);
        }
    }
    Ok(())
}

fn extract_module_doc<'a>(
    title: &str,
    source: &str,
    entry_prog: &chant_core::ast::Program<'a>,
    checked_prog: &chant_core::ast::Program<'a>,
) -> ModuleDoc {
    let src_lines: Vec<&str> = source.lines().collect();
    let slug = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        + ".html";

    let mut enums = Vec::new();
    let mut tasks = Vec::new();

    for &sid in &entry_prog.root {
        let stmt = entry_prog.stmt(sid);
        match &stmt.kind {
            StmtKind::Enum { name, variants, .. } => {
                let docs = crate::extract_leading_doc_comments(&src_lines, stmt.span.line);
                enums.push(EnumDoc {
                    name: (*name).to_string(),
                    docs,
                    variants: variants.iter().map(|(v, _)| (*v).to_string()).collect(),
                });
            }
            StmtKind::Task {
                name,
                params,
                return_ty,
                ..
            } => {
                let raw_docs = crate::extract_leading_doc_comments(&src_lines, stmt.span.line);
                let mut summary_lines = Vec::new();
                let mut param_docs = Vec::new();
                let mut return_doc = None;
                let mut has_pure_tag = false;

                for line in &raw_docs {
                    let trimmed = line.trim();
                    if let Some(rest) = trimmed.strip_prefix("@param ") {
                        let mut parts = rest.trim().splitn(2, char::is_whitespace);
                        let pname = parts.next().unwrap_or("").to_string();
                        let pdesc = parts.next().unwrap_or("").trim().to_string();
                        param_docs.push((pname, pdesc));
                    } else if let Some(rest) = trimmed.strip_prefix("@return ") {
                        return_doc = Some(rest.trim().to_string());
                    } else if trimmed == "@pure" {
                        has_pure_tag = true;
                    } else if !trimmed.is_empty() {
                        summary_lines.push(trimmed.to_string());
                    }
                }

                let mut visiting = HashSet::new();
                let pure_tag = if has_pure_tag
                    || crate::task_is_pure(checked_prog, name, &mut visiting)
                {
                    "[pure]"
                } else {
                    "[effect]"
                };

                tasks.push(TaskDoc {
                    name: (*name).to_string(),
                    params: params
                        .iter()
                        .map(|p| (p.name.to_string(), p.ty.to_string()))
                        .collect(),
                    return_ty: return_ty.map(|rt| rt.to_string()),
                    pure_tag,
                    summary_lines,
                    param_docs,
                    return_doc,
                });
            }
            _ => {}
        }
    }

    ModuleDoc {
        title: title.to_string(),
        slug,
        enums,
        tasks,
    }
}

fn render_module_markdown(m: &ModuleDoc) -> String {
    let mut md = format!("# `{}`\n\n", m.title);
    if !m.enums.is_empty() {
        md.push_str("## Enums\n\n");
        for e in &m.enums {
            md.push_str(&format!("### `enum {}`\n\n", e.name));
            if !e.docs.is_empty() {
                md.push_str(&e.docs.join("\n"));
                md.push_str("\n\n");
            }
            for v in &e.variants {
                md.push_str(&format!("- `{v}`\n"));
            }
            md.push('\n');
        }
    }
    if !m.tasks.is_empty() {
        md.push_str("## Tasks\n\n");
        for t in &m.tasks {
            let params_sig = t
                .params
                .iter()
                .map(|(n, ty)| format!("{n}: {ty}"))
                .collect::<Vec<_>>()
                .join(", ");
            let ret_sig = t
                .return_ty
                .as_ref()
                .map(|rt| format!(" -> {rt}"))
                .unwrap_or_default();
            md.push_str(&format!(
                "### `task {}({params_sig}){ret_sig}` `{}`\n\n",
                t.name, t.pure_tag
            ));
            if !t.summary_lines.is_empty() {
                md.push_str(&t.summary_lines.join("\n"));
                md.push_str("\n\n");
            }
            if !t.params.is_empty() {
                md.push_str("- Parameters:\n");
                for (pn, pt) in &t.params {
                    let desc = t
                        .param_docs
                        .iter()
                        .find(|(n, _)| n == pn)
                        .map(|(_, d)| format!(" — {d}"))
                        .unwrap_or_default();
                    md.push_str(&format!("  - `{pn}`: `{pt}`{desc}\n"));
                }
            }
            if let Some(rt) = &t.return_ty {
                let rdesc = t
                    .return_doc
                    .as_ref()
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default();
                md.push_str(&format!("- Returns: `{rt}`{rdesc}\n"));
            }
            md.push('\n');
        }
    }
    if md.ends_with("\n\n") {
        md.pop();
    }
    md
}

fn write_html_site(out_dir: &Path, modules: &[ModuleDoc]) -> std::io::Result<()> {
    fs::create_dir_all(out_dir)?;

    let sidebar = build_sidebar_html(modules, None);
    let mut index_body = String::from("<h1>Chant API Documentation</h1>\n<p>Generated by <code>chant doc</code>.</p>\n<table><thead><tr><th>Module</th><th>Enums</th><th>Tasks</th></tr></thead><tbody>\n");
    for m in modules {
        index_body.push_str(&format!(
            "<tr><td><a href=\"{}\"><code>{}</code></a></td><td>{}</td><td>{}</td></tr>\n",
            html_escape(&m.slug),
            html_escape(&m.title),
            m.enums.len(),
            m.tasks.len()
        ));
    }
    index_body.push_str("</tbody></table>\n");
    fs::write(
        out_dir.join("index.html"),
        wrap_html_shell("Chant API Documentation", &sidebar, &index_body),
    )?;

    for m in modules {
        let mod_sidebar = build_sidebar_html(modules, Some(&m.slug));
        let mod_body = render_module_html(m);
        fs::write(
            out_dir.join(&m.slug),
            wrap_html_shell(&m.title, &mod_sidebar, &mod_body),
        )?;
    }

    Ok(())
}

fn build_sidebar_html(modules: &[ModuleDoc], active_slug: Option<&str>) -> String {
    let mut out = String::from("<aside class=\"sidebar\"><div class=\"nav-title\">Modules</div><ul>\n");
    out.push_str("<li><a href=\"index.html\">Overview</a></li>\n");
    for m in modules {
        let cls = if active_slug == Some(m.slug.as_str()) {
            " class=\"active\""
        } else {
            ""
        };
        out.push_str(&format!(
            "<li><a href=\"{}\"{cls}>{}</a></li>\n",
            html_escape(&m.slug),
            html_escape(&m.title)
        ));
    }
    out.push_str("</ul></aside>");
    out
}

fn render_module_html(m: &ModuleDoc) -> String {
    let mut out = format!("<h1><code>{}</code></h1>\n", html_escape(&m.title));
    if !m.enums.is_empty() {
        out.push_str("<h2>Enums</h2>\n");
        for e in &m.enums {
            out.push_str(&format!(
                "<section class=\"item\"><h3><code>enum {}</code></h3>\n",
                html_escape(&e.name)
            ));
            if !e.docs.is_empty() {
                out.push_str(&format!("<p>{}</p>\n", html_escape(&e.docs.join(" "))));
            }
            out.push_str("<ul>\n");
            for v in &e.variants {
                out.push_str(&format!("<li><code>{}</code></li>\n", html_escape(v)));
            }
            out.push_str("</ul></section>\n");
        }
    }

    if !m.tasks.is_empty() {
        out.push_str("<h2>Tasks</h2>\n");
        for t in &m.tasks {
            let params_sig = t
                .params
                .iter()
                .map(|(n, ty)| format!("{n}: {ty}"))
                .collect::<Vec<_>>()
                .join(", ");
            let ret_sig = t
                .return_ty
                .as_ref()
                .map(|rt| format!(" -> {rt}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "<section class=\"item\"><h3><code>task {}({}){}</code> <span class=\"badge\">{}</span></h3>\n",
                html_escape(&t.name),
                html_escape(&params_sig),
                html_escape(&ret_sig),
                t.pure_tag
            ));
            if !t.summary_lines.is_empty() {
                out.push_str(&format!(
                    "<p>{}</p>\n",
                    html_escape(&t.summary_lines.join(" "))
                ));
            }
            if !t.params.is_empty() {
                out.push_str("<table><thead><tr><th>Parameter</th><th>Type</th><th>Description</th></tr></thead><tbody>\n");
                for (pn, pt) in &t.params {
                    let desc = t
                        .param_docs
                        .iter()
                        .find(|(n, _)| n == pn)
                        .map(|(_, d)| d.as_str())
                        .unwrap_or("-");
                    out.push_str(&format!(
                        "<tr><td><code>{}</code></td><td><code>{}</code></td><td>{}</td></tr>\n",
                        html_escape(pn),
                        html_escape(pt),
                        html_escape(desc)
                    ));
                }
                out.push_str("</tbody></table>\n");
            }
            if let Some(rt) = &t.return_ty {
                let rdesc = t.return_doc.as_deref().unwrap_or("-");
                out.push_str(&format!(
                    "<p><strong>Returns:</strong> <code>{}</code> — {}</p>\n",
                    html_escape(rt),
                    html_escape(rdesc)
                ));
            }
            out.push_str("</section>\n");
        }
    }
    out
}

fn wrap_html_shell(title: &str, sidebar: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{} — Chant API Docs</title>
  <link rel="preconnect" href="https://fonts.googleapis.com">
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
  <link href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&family=IBM+Plex+Serif:wght@500;600&display=swap" rel="stylesheet">
  <style>
    :root {{
      --bg: #faf9f6;
      --bg-alt: #f2f0ea;
      --ink: #1f1e1b;
      --ink-muted: #5c5850;
      --rule: #dcd7cc;
      --accent: #1241b0;
      --accent-bg: #e9eef8;
    }}
    @media (prefers-color-scheme: dark) {{
      :root {{
        --bg: #171715;
        --bg-alt: #1f1f1c;
        --ink: #e8e5dc;
        --ink-muted: #9e9a8f;
        --rule: #34332e;
        --accent: #7da2f7;
        --accent-bg: #222b3d;
      }}
    }}
    body {{ margin: 0; font-family: "IBM Plex Sans", system-ui, -apple-system, sans-serif; color: var(--ink); background: var(--bg); line-height: 1.68; }}
    a {{ color: var(--accent); text-decoration: underline; text-underline-offset: 2px; }}
    a:hover {{ background: var(--accent-bg); }}
    .wrap {{ max-width: 1120px; margin: 0 auto; display: grid; grid-template-columns: 240px minmax(0, 1fr); min-height: 100vh; }}
    .sidebar {{ border-right: 1px solid var(--rule); padding: 1.5rem 1rem; font-size: 0.88rem; }}
    .nav-title {{ font-size: 0.74rem; font-weight: 600; text-transform: uppercase; letter-spacing: 0.04em; color: var(--ink-muted); margin-bottom: 0.5rem; }}
    .sidebar ul {{ list-style: none; padding: 0; margin: 0; }}
    .sidebar li {{ margin: 0.25rem 0; }}
    .sidebar a {{ color: var(--ink); text-decoration: none; display: block; padding: 0.16rem 0.5rem; border-left: 2px solid transparent; }}
    .sidebar a:hover {{ color: var(--accent); background: transparent; text-decoration: underline; }}
    .sidebar a.active {{ font-weight: 600; color: var(--accent); border-left-color: var(--accent); }}
    main {{ padding: 2rem 2.5rem; max-width: 72ch; }}
    h1, h2, h3 {{ font-family: "IBM Plex Serif", Charter, Georgia, serif; color: var(--ink); }}
    h1 {{ font-size: 1.9rem; font-weight: 600; border-bottom: 1px solid var(--rule); padding-bottom: 0.35rem; margin-top: 0; }}
    h2 {{ font-size: 1.3rem; font-weight: 600; border-bottom: 1px solid var(--rule); padding-bottom: 0.2rem; margin-top: 2rem; }}
    h3 {{ font-size: 1.04rem; font-weight: 500; margin-bottom: 0.4rem; }}
    code {{ font-family: "IBM Plex Mono", ui-monospace, monospace; background: var(--bg-alt); padding: 0.08em 0.3em; border-radius: 2px; font-size: 0.9em; }}
    .badge {{ font-family: "IBM Plex Mono", ui-monospace, monospace; font-size: 0.78rem; color: var(--accent); background: var(--bg-alt); border: 1px solid var(--rule); padding: 0.08rem 0.38rem; border-radius: 2px; }}
    .item {{ border-left: 2px solid var(--rule); padding-left: 0.95rem; margin-bottom: 1.5rem; }}
    table {{ width: 100%; border-collapse: collapse; margin: 0.75rem 0 1rem; font-size: 0.88rem; }}
    th, td {{ border-bottom: 1px solid var(--rule); padding: 0.45rem 0.6rem; text-align: left; }}
    th {{ border-top: 1px solid var(--rule); border-bottom: 2px solid var(--rule); font-weight: 600; }}
    @media (max-width: 760px) {{ .wrap {{ grid-template-columns: 1fr; }} .sidebar {{ border-right: none; border-bottom: 1px solid var(--rule); }} }}
  </style>
</head>
<body>
  <div class="wrap">
    {sidebar}
    <main>{body}</main>
  </div>
</body>
</html>
"#,
        html_escape(title)
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chant_core::compile_frontend;

    #[test]
    fn extracts_chantdoc_tags_and_renders_html_and_markdown() {
        let src = "# Computes square.\n# @param x Input number\n# @return x * x\n# @pure\ntask sq(x: NUMBER) -> NUMBER:\n    return [x] * [x]\n";
        let toks = lexer::tokenize(src).unwrap();
        let prog = parser::parse(&toks).unwrap();
        let checked = compile_frontend(src).unwrap();
        let mod_doc = extract_module_doc("math.chs", src, &prog, &checked.program);

        assert_eq!(mod_doc.tasks.len(), 1);
        let t = &mod_doc.tasks[0];
        assert_eq!(t.pure_tag, "[pure]");
        assert_eq!(t.param_docs, vec![("x".to_string(), "Input number".to_string())]);
        assert_eq!(t.return_doc.as_deref(), Some("x * x"));

        let md = render_module_markdown(&mod_doc);
        assert!(md.contains("### `task sq(x: NUMBER) -> NUMBER` `[pure]`"));
        assert!(md.contains("Input number"));

        let html = render_module_html(&mod_doc);
        assert!(html.contains("<span class=\"badge\">[pure]</span>"));
        assert!(html.contains("<td><code>x</code></td>"));
    }
}
