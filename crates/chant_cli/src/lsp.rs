use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use chant_core::ast::StmtKind;
use chant_core::diagnostics::{Diagnostic, Severity};
use chant_core::{compile_loaded, lexer, load_sources, parser};

/// Runs the zero-dependency Chant Language Server over stdio.
pub fn run_stdio() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    serve(stdin.lock(), stdout.lock())
}

/// Serves LSP JSON-RPC messages over generic buffered streams (testable in-memory).
pub fn serve<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> i32 {
    let mut shutdown_requested = false;
    let mut docs: HashMap<String, String> = HashMap::new();

    while let Some(body) = read_message(&mut reader) {
        let Ok(msg) = parse_json(&body) else {
            continue;
        };
        let Some(method) = msg.get("method").and_then(JsonVal::as_str) else {
            continue;
        };
        let id = msg.get("id");

        match method {
            "initialize" => {
                if let Some(req_id) = id {
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"capabilities\":{{\"textDocumentSync\":1,\"definitionProvider\":true,\"hoverProvider\":true,\"documentFormattingProvider\":true,\"inlayHintProvider\":true,\"completionProvider\":{{\"triggerCharacters\":[\".\"]}}}},\"serverInfo\":{{\"name\":\"chant-lsp\",\"version\":\"{}\"}}}}}}",
                        req_id.to_json_raw(),
                        json_escape(env!("CARGO_PKG_VERSION"))
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
            "initialized" => {}
            "shutdown" => {
                shutdown_requested = true;
                if let Some(req_id) = id {
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}",
                        req_id.to_json_raw()
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
            "exit" => {
                return if shutdown_requested { 0 } else { 1 };
            }
            "textDocument/didOpen" => {
                if let Some(doc) = msg.get("params").and_then(|p| p.get("textDocument")) {
                    if let (Some(uri), Some(text)) = (
                        doc.get("uri").and_then(JsonVal::as_str),
                        doc.get("text").and_then(JsonVal::as_str),
                    ) {
                        docs.insert(uri.to_string(), text.to_string());
                        let note = build_publish_diagnostics(uri, text);
                        if write_message(&mut writer, &note).is_err() {
                            return 1;
                        }
                    }
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = msg.get("params") {
                    let uri = params
                        .get("textDocument")
                        .and_then(|d| d.get("uri"))
                        .and_then(JsonVal::as_str);
                    let text = params
                        .get("contentChanges")
                        .and_then(JsonVal::as_array)
                        .and_then(|arr| arr.last())
                        .and_then(|c| c.get("text"))
                        .and_then(JsonVal::as_str);
                    if let (Some(uri), Some(text)) = (uri, text) {
                        docs.insert(uri.to_string(), text.to_string());
                        let note = build_publish_diagnostics(uri, text);
                        if write_message(&mut writer, &note).is_err() {
                            return 1;
                        }
                    }
                }
            }
            "textDocument/didSave" => {
                if let Some(params) = msg.get("params") {
                    let uri = params
                        .get("textDocument")
                        .and_then(|d| d.get("uri"))
                        .and_then(JsonVal::as_str);
                    if let Some(uri) = uri {
                        let text_opt = params
                            .get("text")
                            .and_then(JsonVal::as_str)
                            .map(str::to_string)
                            .or_else(|| docs.get(uri).cloned())
                            .or_else(|| uri_to_path(uri).and_then(|p| std::fs::read_to_string(p).ok()));
                        if let Some(text) = text_opt {
                            docs.insert(uri.to_string(), text.clone());
                            let note = build_publish_diagnostics(uri, &text);
                            if write_message(&mut writer, &note).is_err() {
                                return 1;
                            }
                        }
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = msg
                    .get("params")
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|d| d.get("uri"))
                    .and_then(JsonVal::as_str)
                {
                    docs.remove(uri);
                    let note = format!(
                        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[]}}}}",
                        json_escape(uri)
                    );
                    if write_message(&mut writer, &note).is_err() {
                        return 1;
                    }
                }
            }
            "textDocument/definition" => {
                if let Some(req_id) = id {
                    let result = handle_definition(&msg, &docs);
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        req_id.to_json_raw(),
                        result
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
            "textDocument/hover" => {
                if let Some(req_id) = id {
                    let result = handle_hover(&msg, &docs);
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        req_id.to_json_raw(),
                        result
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
            "textDocument/formatting" => {
                if let Some(req_id) = id {
                    let result = handle_formatting(&msg, &docs);
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        req_id.to_json_raw(),
                        result
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
            "textDocument/completion" => {
                if let Some(req_id) = id {
                    let result = handle_completion(&msg, &docs);
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        req_id.to_json_raw(),
                        result
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
            "textDocument/inlayHint" => {
                if let Some(req_id) = id {
                    let result = handle_inlay_hints(&msg, &docs);
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        req_id.to_json_raw(),
                        result
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
            _ => {
                if let Some(req_id) = id {
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":\"Method not found\"}}}}",
                        req_id.to_json_raw()
                    );
                    if write_message(&mut writer, &resp).is_err() {
                        return 1;
                    }
                }
            }
        }
    }

    0
}

fn get_doc_text(uri: &str, docs: &HashMap<String, String>) -> Option<String> {
    if let Some(t) = docs.get(uri) {
        return Some(t.clone());
    }
    uri_to_path(uri).and_then(|p| std::fs::read_to_string(p).ok())
}

fn extract_uri_and_pos(msg: &JsonVal) -> Option<(&str, usize, usize)> {
    let params = msg.get("params")?;
    let uri = params
        .get("textDocument")
        .and_then(|d| d.get("uri"))
        .and_then(JsonVal::as_str)?;
    let pos = params.get("position")?;
    let line = pos.get("line").and_then(JsonVal::as_usize)?;
    let ch = pos.get("character").and_then(JsonVal::as_usize)?;
    Some((uri, line, ch))
}

fn ident_at_position(source: &str, line_0: usize, char_0: usize) -> Option<String> {
    let line = source.lines().nth(line_0)?;
    let bytes = line.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut idx = char_0.min(bytes.len().saturating_sub(1));
    if !is_ident_char(bytes[idx]) && idx > 0 && is_ident_char(bytes[idx - 1]) {
        idx -= 1;
    }
    if !is_ident_char(bytes[idx]) {
        return None;
    }
    let mut start = idx;
    while start > 0 && is_ident_char(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < bytes.len() && is_ident_char(bytes[end]) {
        end += 1;
    }
    std::str::from_utf8(&bytes[start..end])
        .ok()
        .map(str::to_string)
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn handle_definition(msg: &JsonVal, docs: &HashMap<String, String>) -> String {
    let Some((uri, line, ch)) = extract_uri_and_pos(msg) else {
        return "null".to_string();
    };
    let Some(source) = get_doc_text(uri, docs) else {
        return "null".to_string();
    };
    let Some(sym) = ident_at_position(&source, line, ch) else {
        return "null".to_string();
    };
    let entry_path = uri_to_path(uri);
    let Ok(loaded) = load_sources(source, entry_path.as_deref()) else {
        return "null".to_string();
    };

    for file in &loaded.files {
        let Ok(toks) = lexer::tokenize(&file.source) else {
            continue;
        };
        let Ok(prog) = parser::parse(&toks) else {
            continue;
        };
        for &sid in &prog.root {
            let stmt = prog.stmt(sid);
            let matched = match &stmt.kind {
                StmtKind::Task { name, .. } if *name == sym => true,
                StmtKind::Enum { name, .. } if *name == sym => true,
                StmtKind::Decl { name, .. } if *name == sym => true,
                _ => false,
            };
            if matched {
                let target_uri = if file.path == Path::new("<input>") {
                    uri.to_string()
                } else {
                    path_to_uri(&file.path)
                };
                let l = stmt.span.line.saturating_sub(1);
                let cs = stmt.span.col_start.saturating_sub(1);
                let ce = stmt.span.col_end.saturating_sub(1).max(cs + 1);
                return format!(
                    "{{\"uri\":\"{}\",\"range\":{{\"start\":{{\"line\":{l},\"character\":{cs}}},\"end\":{{\"line\":{l},\"character\":{ce}}}}}}}",
                    json_escape(&target_uri)
                );
            }
        }
    }

    "null".to_string()
}

fn handle_hover(msg: &JsonVal, docs: &HashMap<String, String>) -> String {
    let Some((uri, line, ch)) = extract_uri_and_pos(msg) else {
        return "null".to_string();
    };
    let Some(source) = get_doc_text(uri, docs) else {
        return "null".to_string();
    };
    let Some(sym) = ident_at_position(&source, line, ch) else {
        return "null".to_string();
    };
    let entry_path = uri_to_path(uri);
    let Ok(loaded) = load_sources(source, entry_path.as_deref()) else {
        return "null".to_string();
    };
    let checked = compile_loaded(&loaded).ok();

    for file in &loaded.files {
        let Ok(toks) = lexer::tokenize(&file.source) else {
            continue;
        };
        let Ok(prog) = parser::parse(&toks) else {
            continue;
        };
        let lines: Vec<&str> = file.source.lines().collect();
        for &sid in &prog.root {
            let stmt = prog.stmt(sid);
            match &stmt.kind {
                StmtKind::Task {
                    name,
                    params,
                    return_ty,
                    ..
                } if *name == sym => {
                    let params_sig = params
                        .iter()
                        .map(|p| format!("{}: {}", p.name, p.ty))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let ret_sig = return_ty
                        .map(|rt| format!(" -> {rt}"))
                        .unwrap_or_default();
                    let purity = if let Some(ref cp) = checked {
                        let mut visiting = HashSet::new();
                        if crate::task_is_pure(&cp.program, name, &mut visiting) {
                            "[pure]"
                        } else {
                            "[effect]"
                        }
                    } else {
                        ""
                    };
                    let doc_lines = crate::extract_leading_doc_comments(&lines, stmt.span.line);
                    let mut md = format!("```chant\ntask {name}({params_sig}){ret_sig}\n```\n{purity}");
                    if !doc_lines.is_empty() {
                        md.push_str("\n\n");
                        md.push_str(&doc_lines.join("\n"));
                    }
                    return format!(
                        "{{\"contents\":{{\"kind\":\"markdown\",\"value\":\"{}\"}}}}",
                        json_escape(&md)
                    );
                }
                StmtKind::Enum { name, variants, .. } if *name == sym => {
                    let doc_lines = crate::extract_leading_doc_comments(&lines, stmt.span.line);
                    let vars = variants
                        .iter()
                        .map(|(v, _)| v.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let mut md = format!("```chant\nenum {name}: {vars}\n```");
                    if !doc_lines.is_empty() {
                        md.push_str("\n\n");
                        md.push_str(&doc_lines.join("\n"));
                    }
                    return format!(
                        "{{\"contents\":{{\"kind\":\"markdown\",\"value\":\"{}\"}}}}",
                        json_escape(&md)
                    );
                }
                _ => {}
            }
        }
    }

    "null".to_string()
}

fn handle_formatting(msg: &JsonVal, docs: &HashMap<String, String>) -> String {
    let Some(uri) = msg
        .get("params")
        .and_then(|p| p.get("textDocument"))
        .and_then(|d| d.get("uri"))
        .and_then(JsonVal::as_str)
    else {
        return "[]".to_string();
    };
    let Some(source) = get_doc_text(uri, docs) else {
        return "[]".to_string();
    };
    let formatted = crate::format_chant_source(&source);
    if formatted == source {
        return "[]".to_string();
    }
    let line_count = source.lines().count();
    let end_line = if source.ends_with('\n') {
        line_count
    } else {
        line_count.saturating_sub(1)
    };
    let end_char = if source.ends_with('\n') {
        0
    } else {
        source.lines().last().map(|l| l.len()).unwrap_or(0)
    };

    format!(
        "[{{\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":{end_line},\"character\":{end_char}}}}},\"newText\":\"{}\"}}]",
        json_escape(&formatted)
    )
}

fn path_to_uri(path: &Path) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!("file://{}", abs.display())
}

fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    out.push(byte as char);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    Some(PathBuf::from(out))
}

fn handle_inlay_hints(msg: &JsonVal, docs: &HashMap<String, String>) -> String {
    let Some(uri) = msg
        .get("params")
        .and_then(|p| p.get("textDocument"))
        .and_then(|d| d.get("uri"))
        .and_then(JsonVal::as_str)
    else {
        return "[]".to_string();
    };
    let Some(source) = docs.get(uri) else {
        return "[]".to_string();
    };
    let Ok(checked) = chant_core::compile_frontend(source) else {
        return "[]".to_string();
    };

    use chant_core::ast::{ExprKind, Type};
    let mut hints: Vec<String> = Vec::new();
    let mut move_only_tasks: HashSet<&str> = HashSet::new();
    for &sid in &checked.program.root {
        if let StmtKind::Task { attrs, name, .. } = &checked.program.stmt(sid).kind {
            if attrs.move_only || attrs.must_close {
                move_only_tasks.insert(*name);
            }
        }
    }

    let push_hint = |hints: &mut Vec<String>, line1: u32, col1: u16, label: &str| {
        let line0 = line1.saturating_sub(1);
        let col0 = col1.saturating_sub(1);
        hints.push(format!(
            "{{\"position\":{{\"line\":{line0},\"character\":{col0}}},\"label\":\"{label}\",\"paddingLeft\":true}}"
        ));
    };

    let mut move_vars: HashSet<&str> = HashSet::new();
    let mut collect_moves = |stmts: &[chant_core::ast::StmtId], hints: &mut Vec<String>| {
        for &id in stmts {
            match &checked.program.stmt(id).kind {
                StmtKind::Decl {
                    name,
                    value: Some(vid),
                    ..
                } => match &checked.program.expr(*vid).kind {
                    ExprKind::Call { name: callee, .. }
                        if *callee == "clone" || move_only_tasks.contains(*callee) =>
                    {
                        move_vars.insert(*name);
                    }
                    ExprKind::Var(src) if move_vars.contains(*src) => {
                        let sp = checked.program.expr(*vid).span;
                        push_hint(hints, sp.line, sp.col_end, "[moved]");
                        move_vars.insert(*name);
                    }
                    _ => {}
                },
                StmtKind::Call {
                    name: callee, args, ..
                } if *callee != "clone" => {
                    for &aid in args {
                        if let ExprKind::Var(v) = checked.program.expr(aid).kind {
                            if move_vars.contains(v) {
                                let sp = checked.program.expr(aid).span;
                                push_hint(hints, sp.line, sp.col_end, "[moved]");
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    };

    for &sid in &checked.program.root {
        if let StmtKind::Task {
            name,
            params,
            return_ty,
            return_span,
            body,
            ..
        } = &checked.program.stmt(sid).kind
        {
            let mut visiting = HashSet::new();
            let is_pure = crate::task_is_pure(&checked.program, name, &mut visiting);
            if is_pure {
                for p in params {
                    if matches!(
                        p.ty,
                        chant_core::ast::TypeSpec::Known(Type::Slice | Type::Text)
                    ) {
                        push_hint(&mut hints, p.ty_span.line, p.ty_span.col_end, "[const*]");
                    }
                }
            }
            if let (Some(rt), Some(rsp)) = (return_ty, return_span) {
                if matches!(rt, chant_core::ast::TypeSpec::Known(Type::Slice | Type::Text)) {
                    push_hint(&mut hints, rsp.line, rsp.col_end, "[NRVO]");
                }
            }
            collect_moves(body, &mut hints);
        }
    }
    collect_moves(&checked.program.root, &mut hints);

    format!("[{}]", hints.join(","))
}

fn build_publish_diagnostics(uri: &str, source: &str) -> String {
    let entry_path = uri_to_path(uri);
    let diags: Vec<Diagnostic> = match load_sources(source.to_string(), entry_path.as_deref()) {
        Ok(loaded) => match compile_loaded(&loaded) {
            Ok(checked) => {
                let mut out = Vec::new();
                let pure_errs = crate::check_pure_annotations(&loaded, &checked);
                for fd in pure_errs {
                    out.push(fd.diag);
                }
                out
            }
            Err(file_diags) => file_diags.into_iter().map(|fd| fd.diag).collect(),
        },
        Err(file_diags) => file_diags.into_iter().map(|fd| fd.diag).collect(),
    };

    let items: Vec<String> = diags.iter().map(diagnostic_to_json).collect();
    format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
        json_escape(uri),
        items.join(",")
    )
}

fn diagnostic_to_json(d: &Diagnostic) -> String {
    let line = d.span.line.saturating_sub(1);
    let start_char = d.span.col_start.saturating_sub(1);
    let end_char = d.span.col_end.saturating_sub(1).max(start_char + 1);
    let severity = match d.severity {
        Severity::Error => 1,
        Severity::Warning => 2,
    };
    let message = format!("{}: {}\nHow to fix: {}", d.title, d.reason, d.fix_hint);

    format!(
        "{{\"range\":{{\"start\":{{\"line\":{line},\"character\":{start_char}}},\"end\":{{\"line\":{line},\"character\":{end_char}}}}},\"severity\":{severity},\"code\":\"{}\",\"source\":\"chant\",\"message\":\"{}\"}}",
        json_escape(d.code),
        json_escape(&message)
    )
}

fn read_message<R: BufRead>(reader: &mut R) -> Option<String> {
    let mut content_length: Option<usize> = None;
    let mut header = String::new();

    loop {
        header.clear();
        let n = reader.read_line(&mut header).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed = header.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("Content-Length") {
                content_length = v.trim().parse::<usize>().ok();
            }
        }
    }

    let len = content_length?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn write_message<W: Write>(writer: &mut W, body: &str) -> io::Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

// --- Self-contained minimal JSON parser ---

#[derive(Debug, Clone, PartialEq)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Array(Vec<JsonVal>),
    Object(HashMap<String, JsonVal>),
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            JsonVal::Object(map) => map.get(key),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_usize(&self) -> Option<usize> {
        match self {
            JsonVal::Num(s) => s.parse::<usize>().ok(),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    fn to_json_raw(&self) -> String {
        match self {
            JsonVal::Null => "null".to_string(),
            JsonVal::Bool(b) => b.to_string(),
            JsonVal::Num(s) => s.clone(),
            JsonVal::Str(s) => format!("\"{}\"", json_escape(s)),
            _ => "null".to_string(),
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

fn parse_json(src: &str) -> Result<JsonVal, ()> {
    let mut p = JsonParser {
        bytes: src.as_bytes(),
        pos: 0,
    };
    p.parse_value()
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self) -> Result<JsonVal, ()> {
        self.skip_ws();
        let &b = self.bytes.get(self.pos).ok_or(())?;
        match b {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => {
                if self.bytes[self.pos..].starts_with(b"true") {
                    self.pos += 4;
                    Ok(JsonVal::Bool(true))
                } else {
                    Err(())
                }
            }
            b'f' => {
                if self.bytes[self.pos..].starts_with(b"false") {
                    self.pos += 5;
                    Ok(JsonVal::Bool(false))
                } else {
                    Err(())
                }
            }
            b'n' => {
                if self.bytes[self.pos..].starts_with(b"null") {
                    self.pos += 4;
                    Ok(JsonVal::Null)
                } else {
                    Err(())
                }
            }
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(()),
        }
    }

    fn parse_number(&mut self) -> Result<JsonVal, ()> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
        if s.is_empty() {
            Err(())
        } else {
            Ok(JsonVal::Num(s.to_string()))
        }
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos).ok_or(())?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = self.bytes.get(self.pos..self.pos + 4).ok_or(())?;
                        let hex_str = std::str::from_utf8(hex).map_err(|_| ())?;
                        let code = u32::from_str_radix(hex_str, 16).map_err(|_| ())?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                        self.pos += 4;
                    }
                    _ => return Err(()),
                }
            } else {
                let rest = std::str::from_utf8(&self.bytes[self.pos..]).map_err(|_| ())?;
                let ch = rest.chars().next().ok_or(())?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(())
    }

    fn parse_array(&mut self) -> Result<JsonVal, ()> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => return Err(()),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonVal, ()> {
        self.pos += 1; // '{'
        let mut map = HashMap::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(());
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(map));
                }
                _ => return Err(()),
            }
        }
    }
}

fn extract_ufcs_receiver(source: &str, line: usize, ch: usize) -> Option<(String, String, String)> {
    let lines: Vec<&str> = source.lines().collect();
    let line_str = *lines.get(line)?;
    let byte_idx: usize = line_str.chars().take(ch).map(char::len_utf8).sum::<usize>().min(line_str.len());
    let before = &line_str[..byte_idx];
    let dot_pos = before.rfind('.')?;
    let partial = &before[dot_pos + 1..];
    if !partial.is_empty() && !partial.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let lhs = &before[..dot_pos];
    let recv_start = lhs
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map(|i| i + 1)
        .unwrap_or(0);
    let recv = &lhs[recv_start..];
    if recv.is_empty() {
        return None;
    }
    // Strip the incomplete `.partial` on this line so the checker can resolve receiver's type.
    let mut sanitized_lines: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
    let mut fixed = line_str[..dot_pos].to_string();
    fixed.push_str(&line_str[byte_idx..]);
    if fixed.trim() == recv {
        fixed.clear();
    }
    sanitized_lines[line] = fixed;
    Some((recv.to_string(), partial.to_string(), sanitized_lines.join("\n")))
}

fn resolve_type_spec(spec: chant_core::ast::TypeSpec<'_>, enums: &[chant_core::ast::EnumDef]) -> Option<chant_core::ast::Type> {
    match spec {
        chant_core::ast::TypeSpec::Known(t) => Some(t),
        chant_core::ast::TypeSpec::Named(name) => enums
            .iter()
            .position(|e| e.name == name)
            .map(|idx| chant_core::ast::Type::Enum(idx as u16)),
        chant_core::ast::TypeSpec::Namespaced(ns, name) => {
            let cand = format!("mod_{ns}__{name}");
            enums
                .iter()
                .position(|e| e.name == cand || e.name.ends_with(&format!("__{name}")))
                .map(|idx| chant_core::ast::Type::Enum(idx as u16))
        }
        chant_core::ast::TypeSpec::Result(_, _)
        | chant_core::ast::TypeSpec::Option(_)
        | chant_core::ast::TypeSpec::Tuple(_) => None,
    }
}

fn handle_completion(msg: &JsonVal, docs: &HashMap<String, String>) -> String {
    let Some((uri, line, ch)) = extract_uri_and_pos(msg) else {
        return "[]".to_string();
    };
    let Some(source) = get_doc_text(uri, docs) else {
        return "[]".to_string();
    };
    let Some((recv, partial, sanitized)) = extract_ufcs_receiver(&source, line, ch) else {
        return "[]".to_string();
    };
    let entry_path = uri_to_path(uri);
    let Ok(loaded) = load_sources(sanitized, entry_path.as_deref()) else {
        return "[]".to_string();
    };
    let Ok(cp) = compile_loaded(&loaded) else {
        return "[]".to_string();
    };
    let Some(recv_ty) = cp
        .symbols
        .iter()
        .rev()
        .find(|s| s.name == recv)
        .map(|s| s.ty)
    else {
        return "[]".to_string();
    };

    let mut items = Vec::new();
    for &sid in &cp.program.root {
        let stmt = cp.program.stmt(sid);
        let StmtKind::Task {
            name,
            params,
            return_ty,
            ..
        } = &stmt.kind
        else {
            continue;
        };
        if !partial.is_empty() && !name.starts_with(&partial) {
            continue;
        }
        let Some(first_param) = params.first() else {
            continue;
        };
        let Some(first_ty) = resolve_type_spec(first_param.ty, &cp.enums) else {
            continue;
        };
        let compatible = first_ty == recv_ty
            || (first_ty == chant_core::ast::Type::Slice && recv_ty == chant_core::ast::Type::Text);
        if !compatible {
            continue;
        }
        let params_sig = params
            .iter()
            .map(|p| format!("{}: {}", p.name, p.ty))
            .collect::<Vec<_>>()
            .join(", ");
        let ret_sig = return_ty
            .map(|rt| format!(" -> {rt}"))
            .unwrap_or_default();
        let mut visiting = HashSet::new();
        let purity = if crate::task_is_pure(&cp.program, name, &mut visiting) {
            "[pure]"
        } else {
            "[effect]"
        };
        let detail = format!("task {name}({params_sig}){ret_sig} {purity}");
        items.push(format!(
            "{{\"label\":\"{}\",\"kind\":3,\"detail\":\"{}\"}}",
            json_escape(name),
            json_escape(&detail)
        ));
    }
    format!("[{}]", items.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(body: &str) -> String {
        format!("Content-Length: {}\r\n\r\n{}", body.len(), body)
    }

    #[test]
    fn lsp_publishes_and_clears_diagnostics() {
        let mut input = String::new();
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///tmp/a.chs","text":"count: 0\ncount++\n"}}}"#,
        ));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///tmp/a.chs"},"contentChanges":[{"text":"mut count: 0\ncount++\n"}]}}"#,
        ));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#,
        ));
        input.push_str(&frame(r#"{"jsonrpc":"2.0","method":"exit"}"#));

        let mut output = Vec::new();
        let exit_code = serve(io::Cursor::new(input.into_bytes()), &mut output);
        assert_eq!(exit_code, 0);

        let out_str = String::from_utf8(output).expect("valid utf-8");
        assert!(out_str.contains("\"chant-lsp\""));
        assert!(out_str.contains("\"code\":\"E002\""));
        assert!(out_str.contains("\"diagnostics\":[]"));
    }

    #[test]
    fn lsp_supports_hover_definition_formatting_and_pure_audit() {
        let src = "# Computes double.\n# @param x Input\n# @return 2*x\n# @pure\ntask dbl(x: NUMBER) -> NUMBER:\n    return [x] * 2\n\nval: call dbl(5)\n";
        let mut input = String::new();
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ));
        let open_msg = format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///tmp/b.chs\",\"text\":\"{}\"}}}}}}",
            json_escape(src)
        );
        input.push_str(&frame(&open_msg));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///tmp/b.chs"},"position":{"line":7,"character":11}}}"#,
        ));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":"file:///tmp/b.chs"},"position":{"line":7,"character":11}}}"#,
        ));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":4,"method":"textDocument/formatting","params":{"textDocument":{"uri":"file:///tmp/b.chs"}}}"#,
        ));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":5,"method":"shutdown"}"#,
        ));
        input.push_str(&frame(r#"{"jsonrpc":"2.0","method":"exit"}"#));

        let mut output = Vec::new();
        let exit_code = serve(io::Cursor::new(input.into_bytes()), &mut output);
        assert_eq!(exit_code, 0);

        let out_str = String::from_utf8(output).expect("valid utf-8");
        assert!(out_str.contains("\"definitionProvider\":true"));
        assert!(out_str.contains("\"hoverProvider\":true"));
        assert!(out_str.contains("\"documentFormattingProvider\":true"));
        assert!(out_str.contains("task dbl(x: NUMBER) -> NUMBER"));
        assert!(out_str.contains("[pure]"));
        assert!(out_str.contains("\"start\":{\"line\":4,\"character\":0}"));
    }

    #[test]
    fn lsp_provides_ufcs_method_completions_by_receiver_type() {
        let src = "# @pure\ntask trim_it(s: SLICE) -> TEXT:\n    return \"[s]\"\n\n# @pure\ntask double_it(n: NUMBER) -> NUMBER:\n    return [n] * 2\n\nreq: TEXT = \"hello\"\nreq.\n";
        let mut input = String::new();
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ));
        let open_msg = format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///tmp/c.chs\",\"text\":\"{}\"}}}}}}",
            json_escape(src)
        );
        input.push_str(&frame(&open_msg));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///tmp/c.chs"},"position":{"line":9,"character":4}}}"#,
        ));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":3,"method":"shutdown"}"#,
        ));
        input.push_str(&frame(r#"{"jsonrpc":"2.0","method":"exit"}"#));

        let mut output = Vec::new();
        let exit_code = serve(io::Cursor::new(input.into_bytes()), &mut output);
        assert_eq!(exit_code, 0);

        let out_str = String::from_utf8(output).expect("valid utf-8");
        assert!(out_str.contains("\"completionProvider\""));
        assert!(out_str.contains("\"label\":\"trim_it\""));
        assert!(!out_str.contains("\"label\":\"double_it\""));
    }

    #[test]
    fn lsp_provides_cost_and_ownership_inlay_hints() {
        let src = r#"#[must_close]
task open_h() -> NUMBER:
    return 1

task close(h: NUMBER):
    show "[h]"

task greet(s: SLICE) -> TEXT:
    return "hi [s]"

h: NUMBER = call open_h()
h2: NUMBER = [h]
call close([h2])
"#;
        let mut input = String::new();
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        ));
        let open_msg = format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///tmp/inlay.chs\",\"text\":\"{}\"}}}}}}",
            json_escape(src)
        );
        input.push_str(&frame(&open_msg));
        input.push_str(&frame(
            r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/inlayHint","params":{"textDocument":{"uri":"file:///tmp/inlay.chs"}}}"#,
        ));
        input.push_str(&frame(r#"{"jsonrpc":"2.0","id":3,"method":"shutdown"}"#));
        input.push_str(&frame(r#"{"jsonrpc":"2.0","id":4,"method":"exit"}"#));

        let mut output = Vec::new();
        let exit_code = serve(io::Cursor::new(input.into_bytes()), &mut output);
        assert_eq!(exit_code, 0);

        let out_str = String::from_utf8(output).expect("valid utf-8");
        assert!(out_str.contains("\"inlayHintProvider\":true"), "{out_str}");
        assert!(out_str.contains("[const*]"), "{out_str}");
        assert!(out_str.contains("[NRVO]"), "{out_str}");
        assert!(out_str.contains("[moved]"), "{out_str}");
    }
}
