pub use crate::explain_catalog::{
    all_explain_entries, lookup_explain, ExplainCategory, ExplainEntry,
};
use crate::span::Span;

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// Decoupled mentor diagnostic returned by lexer, parser, and checker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub title: String,
    pub reason: String,
    pub fix_hint: String,
    pub span: Span,
}

impl Diagnostic {
    /// Creates an error diagnostic with mentor explanation and fix hint.
    pub fn error(
        code: &'static str,
        title: impl Into<String>,
        reason: impl Into<String>,
        fix_hint: impl Into<String>,
        span: Span,
    ) -> Self {
        Self {
            severity: Severity::Error,
            code,
            title: title.into(),
            reason: reason.into(),
            fix_hint: fix_hint.into(),
            span,
        }
    }

    /// Creates a non-fatal best-practice warning diagnostic (promoted to error under `--strict`).
    pub fn warning(
        code: &'static str,
        title: impl Into<String>,
        reason: impl Into<String>,
        fix_hint: impl Into<String>,
        span: Span,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            code,
            title: title.into(),
            reason: reason.into(),
            fix_hint: fix_hint.into(),
            span,
        }
    }

    /// Formats the diagnostic cleanly with source context and caret underline.
    pub fn render(&self, source: &str, filename: &str) -> String {
        let line_idx = self.span.line.saturating_sub(1) as usize;
        let line_text = source.lines().nth(line_idx).unwrap_or("");
        let line_num_str = self.span.line.to_string();
        let gutter_width = line_num_str.len();

        let col_start = self.span.col_start.saturating_sub(1) as usize;
        let col_end = self.span.col_end.saturating_sub(1) as usize;
        let caret_len = col_end.saturating_sub(col_start).max(1);

        let prefix_spaces: String = line_text
            .chars()
            .take(col_start)
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .collect();
        let carets = "^".repeat(caret_len);

        let sev_tag = match self.severity {
            Severity::Error => "",
            Severity::Warning => " (Warning)",
        };

        let pad = " ".repeat(gutter_width);
        let has_explain = lookup_explain(self.code).is_some();
        let tip_line = if has_explain {
            format!(
                "{pad}  Tip: jalankan 'chant explain {code}' untuk contoh & padanan bahasa lain.\n",
                code = self.code
            )
        } else {
            String::new()
        };

        format!(
            "[{code}]{sev_tag} Line {line} | {title}\n\
             {pad} --> {file}:{line}:{col}\n\
             {pad}  |\n\
             {line_num} | {src}\n\
             {pad}  | {spaces}{carets}\n\
             {pad}  Reason: {reason}\n\
             {pad}  How to fix: {fix}\n\
             {tip_line}",
            code = self.code,
            sev_tag = sev_tag,
            line = self.span.line,
            title = self.title,
            pad = pad,
            file = filename,
            col = self.span.col_start.max(1),
            line_num = line_num_str,
            src = line_text,
            spaces = prefix_spaces,
            carets = carets,
            reason = self.reason,
            fix = self.fix_hint,
            tip_line = tip_line,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::Path;

    fn scan_dir_for_codes(dir: &Path, out: &mut HashSet<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                scan_dir_for_codes(&p, out);
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).expect("read rs file");
            for marker in ["Diagnostic::error(", "Diagnostic::warning(", "Diagnostic::info("] {
                let mut search_from = 0;
                while let Some(pos) = text[search_from..].find(marker) {
                    let after = &text[search_from + pos + marker.len()..];
                    let trimmed = after.trim_start();
                    if let Some(rest) = trimmed.strip_prefix('"') {
                        if let Some(end_q) = rest.find('"') {
                            let code = &rest[..end_q];
                            if code.len() == 4 && code.as_bytes()[0].is_ascii_uppercase() {
                                out.insert(code.to_string());
                            }
                        }
                    }
                    search_from += pos + marker.len();
                }
            }
        }
    }

    #[test]
    fn explain_catalog_has_no_duplicates_and_covers_all_emitted_codes() {
        let entries = all_explain_entries();
        let mut seen = HashSet::new();
        for e in entries {
            assert!(seen.insert(e.code), "duplicate explain code: {}", e.code);
            assert!(!e.title.trim().is_empty(), "empty title for {}", e.code);
            assert!(!e.doc.trim().is_empty(), "empty doc for {}", e.code);
        }

        let core_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let crates_dir = core_dir.parent().expect("crates dir");
        let mut emitted = HashSet::new();
        for sub in ["chant_core/src", "chant_codegen/src", "chant_cli/src"] {
            scan_dir_for_codes(&crates_dir.join(sub), &mut emitted);
        }
        assert!(!emitted.is_empty(), "expected emitted diagnostic codes");
        let mut missing: Vec<String> = emitted
            .into_iter()
            .filter(|c| lookup_explain(c).is_none())
            .collect();
        missing.sort();
        assert!(
            missing.is_empty(),
            "diagnostic codes missing from `chant explain`: {missing:?}"
        );

        assert!(lookup_explain("e001").is_some());
        assert!(lookup_explain("[P045]").is_some());
        assert!(lookup_explain("L001").is_some());
        assert!(lookup_explain("Z999").is_none());
    }
}
