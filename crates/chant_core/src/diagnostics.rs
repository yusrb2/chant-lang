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
        let has_explain = matches!(
            self.code,
            "E001" | "E002" | "E003" | "E004" | "E005" | "E006" | "E007" | "E012" | "E013"
                | "E014" | "E015" | "E016" | "E017" | "E018" | "E019"
                | "W001" | "W002" | "W003" | "W004" | "W005" | "W006" | "W007" | "W008"
                | "W009" | "W010" | "W011" | "W012" | "W013" | "W014"
        );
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
