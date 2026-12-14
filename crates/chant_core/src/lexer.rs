use crate::diagnostics::Diagnostic;
use crate::span::Span;

/// Zero-copy token borrowing directly from the source string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token<'src> {
    pub kind: TokenKind<'src>,
    pub span: Span,
}

/// Token variants for Chant V0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind<'src> {
    Ident(&'src str),
    Str(&'src str),
    Number(&'src str),

    Mut,
    Ask,
    To,
    NumberKw,
    Show,
    Calc,
    If,
    Else,
    Or,
    Stop,
    Skip,
    And,
    Not,
    Is,
    Empty,
    True,
    False,
    Run,
    Read,
    Write,
    Find,
    Add,
    Remove,
    Each,

    Colon,
    Comma,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Arrow,
    PlusEq,
    PlusPlus,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Ge,
    Le,
    EqEq,
    BangEq,
    Gt,
    Lt,
    Eq,

    Newline,
    Indent,
    Dedent,
    Eof,
}

/// A zero-copy segment inside an interpolated string literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterpPart<'src> {
    Lit(&'src str),
    Var(&'src str, Span),
}

/// Parses `[var]` interpolation segments from a raw string slice without allocating strings.
pub fn parse_interpolation<'src>(
    raw: &'src str,
    str_span: Span,
) -> Result<Vec<InterpPart<'src>>, Diagnostic> {
    let mut parts = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let mut lit_start = 0usize;
    // str_span.col_start points at the opening `"`, so raw[0] is at col_start + 1.
    let base_col = str_span.col_start.saturating_add(1);

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'[' {
            if i > lit_start {
                parts.push(InterpPart::Lit(&raw[lit_start..i]));
            }
            let open_pos = i;
            let mut close_pos = None;
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b']' {
                    close_pos = Some(j);
                    break;
                }
                j += 1;
            }
            let Some(end) = close_pos else {
                let col = base_col.saturating_add(raw[..open_pos].chars().count() as u16);
                return Err(Diagnostic::error(
                    "L003",
                    "Unclosed Interpolation Bracket",
                    "Found `[` inside string literal without a matching `]`.",
                    "Close the variable reference like `[name]`, or remove the stray `[`.",
                    Span::new(str_span.line, col, col.saturating_add(1)),
                ));
            };

            let inner = &raw[open_pos + 1..end];
            if !is_valid_ident(inner) {
                let col_s = base_col.saturating_add(raw[..open_pos].chars().count() as u16);
                let col_e = base_col.saturating_add(raw[..=end].chars().count() as u16);
                return Err(Diagnostic::error(
                    "L004",
                    "Invalid Interpolation Variable",
                    format!("`[{inner}]` is not a valid variable name inside string interpolation."),
                    "Use a valid identifier inside brackets, e.g., `[user_name]`.",
                    Span::new(str_span.line, col_s, col_e),
                ));
            }
            let var_col_s = base_col.saturating_add(raw[..open_pos].chars().count() as u16);
            let var_col_e = base_col.saturating_add(raw[..=end].chars().count() as u16);
            parts.push(InterpPart::Var(
                inner,
                Span::new(str_span.line, var_col_s, var_col_e),
            ));
            i = end + 1;
            lit_start = i;
        } else {
            i += 1;
        }
    }

    if lit_start < raw.len() {
        parts.push(InterpPart::Lit(&raw[lit_start..]));
    }
    Ok(parts)
}

#[inline]
fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn keyword_or_ident<'src>(word: &'src str) -> TokenKind<'src> {
    match word {
        "mut" => TokenKind::Mut,
        "ask" => TokenKind::Ask,
        "to" => TokenKind::To,
        "number" => TokenKind::NumberKw,
        "show" => TokenKind::Show,
        "calc" => TokenKind::Calc,
        "if" => TokenKind::If,
        "else" => TokenKind::Else,
        "or" => TokenKind::Or,
        "stop" => TokenKind::Stop,
        "skip" => TokenKind::Skip,
        "and" => TokenKind::And,
        "not" => TokenKind::Not,
        "is" => TokenKind::Is,
        "empty" => TokenKind::Empty,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        "run" => TokenKind::Run,
        "read" => TokenKind::Read,
        "write" => TokenKind::Write,
        "find" => TokenKind::Find,
        "add" => TokenKind::Add,
        "remove" => TokenKind::Remove,
        "each" => TokenKind::Each,
        _ => TokenKind::Ident(word),
    }
}

/// Tokenizes Chant source code into zero-copy tokens with indentation tracking.
pub fn tokenize<'src>(source: &'src str) -> Result<Vec<Token<'src>>, Vec<Diagnostic>> {
    let mut tokens = Vec::with_capacity((source.len() / 5).max(16));
    let mut diags = Vec::new();
    let mut indent_stack: Vec<usize> = vec![0];

    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    let mut line_num: u32 = 1;

    while pos < len {
        // Compute current line boundaries for indentation and empty/comment skipping.
        let line_start = pos;
        let mut indent_spaces = 0usize;
        let mut saw_tab = false;
        let mut scan = pos;

        while scan < len {
            match bytes[scan] {
                b' ' => {
                    indent_spaces += 1;
                    scan += 1;
                }
                b'\t' => {
                    saw_tab = true;
                    scan += 1;
                }
                _ => break,
            }
        }

        // Check if blank line or comment-only line.
        if scan >= len || bytes[scan] == b'\n' || bytes[scan] == b'\r' || bytes[scan] == b'#' {
            while scan < len && bytes[scan] != b'\n' {
                scan += 1;
            }
            if scan < len && bytes[scan] == b'\n' {
                scan += 1;
            }
            pos = scan;
            line_num += 1;
            continue;
        }

        if saw_tab {
            diags.push(Diagnostic::error(
                "L001",
                "Tab Indentation Not Allowed",
                "Chant uses spaces for indentation; a tab character was found in leading whitespace.",
                "Replace leading tabs with 4 spaces.",
                Span::new(line_num, 1, (scan - line_start + 1) as u16),
            ));
        }

        // Handle indentation changes.
        let current_indent = *indent_stack.last().unwrap_or(&0);
        if indent_spaces > current_indent {
            indent_stack.push(indent_spaces);
            tokens.push(Token {
                kind: TokenKind::Indent,
                span: Span::new(line_num, 1, (indent_spaces + 1) as u16),
            });
        } else if indent_spaces < current_indent {
            while let Some(&top) = indent_stack.last() {
                if top > indent_spaces {
                    indent_stack.pop();
                    tokens.push(Token {
                        kind: TokenKind::Dedent,
                        span: Span::new(line_num, 1, (indent_spaces + 1) as u16),
                    });
                } else {
                    break;
                }
            }
            if *indent_stack.last().unwrap_or(&0) != indent_spaces {
                diags.push(Diagnostic::error(
                    "L002",
                    "Inconsistent Indentation",
                    format!(
                        "Expected indentation of {} spaces to match an outer block, found {}.",
                        indent_stack.last().unwrap_or(&0),
                        indent_spaces
                    ),
                    "Align this line's indentation with an enclosing block.",
                    Span::new(line_num, 1, (indent_spaces + 1) as u16),
                ));
            }
        }

        // Lex tokens on this line.
        pos = scan;
        let mut col: u16 = (scan - line_start + 1) as u16;

        while pos < len {
            let b = bytes[pos];
            if b == b'\n' {
                tokens.push(Token {
                    kind: TokenKind::Newline,
                    span: Span::new(line_num, col, col.saturating_add(1)),
                });
                pos += 1;
                line_num += 1;
                break;
            }
            if b == b'\r' {
                pos += 1;
                if pos < len && bytes[pos] == b'\n' {
                    pos += 1;
                }
                tokens.push(Token {
                    kind: TokenKind::Newline,
                    span: Span::new(line_num, col, col.saturating_add(1)),
                });
                line_num += 1;
                break;
            }
            if b == b' ' || b == b'\t' {
                pos += 1;
                col += 1;
                continue;
            }
            if b == b'#' {
                while pos < len && bytes[pos] != b'\n' && bytes[pos] != b'\r' {
                    pos += 1;
                }
                continue;
            }

            // String literal
            if b == b'"' {
                let start_col = col;
                pos += 1;
                col += 1;
                let str_start = pos;
                let mut closed = false;
                while pos < len {
                    let ch_b = bytes[pos];
                    if ch_b == b'\n' || ch_b == b'\r' {
                        break;
                    }
                    if ch_b == b'\\' && pos + 1 < len {
                        pos += 2;
                        col += 2;
                        continue;
                    }
                    if ch_b == b'"' {
                        let raw = &source[str_start..pos];
                        pos += 1;
                        col += 1;
                        tokens.push(Token {
                            kind: TokenKind::Str(raw),
                            span: Span::new(line_num, start_col, col),
                        });
                        closed = true;
                        break;
                    }
                    let ch_len = source[pos..]
                        .chars()
                        .next()
                        .map(|c| c.len_utf8())
                        .unwrap_or(1);
                    pos += ch_len;
                    col = col.saturating_add(1);
                }
                if !closed {
                    diags.push(Diagnostic::error(
                        "L005",
                        "Unterminated String Literal",
                        "Reached the end of the line before finding the closing `\"`.",
                        "Add a closing double quote `\"` at the end of the string.",
                        Span::new(line_num, start_col, col.max(start_col + 1)),
                    ));
                }
                continue;
            }

            // Number literal
            if b.is_ascii_digit() {
                let start = pos;
                let start_col = col;
                while pos < len && bytes[pos].is_ascii_digit() {
                    pos += 1;
                    col += 1;
                }
                if pos + 1 < len && bytes[pos] == b'.' && bytes[pos + 1].is_ascii_digit() {
                    pos += 1;
                    col += 1;
                    while pos < len && bytes[pos].is_ascii_digit() {
                        pos += 1;
                        col += 1;
                    }
                }
                tokens.push(Token {
                    kind: TokenKind::Number(&source[start..pos]),
                    span: Span::new(line_num, start_col, col),
                });
                continue;
            }

            // Identifier / keyword
            if b.is_ascii_alphabetic() || b == b'_' {
                let start = pos;
                let start_col = col;
                while pos < len && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
                    pos += 1;
                    col += 1;
                }
                let word = &source[start..pos];
                tokens.push(Token {
                    kind: keyword_or_ident(word),
                    span: Span::new(line_num, start_col, col),
                });
                continue;
            }

            // Two-character operators
            let next_b = if pos + 1 < len { Some(bytes[pos + 1]) } else { None };
            let two_char = match (b, next_b) {
                (b'-', Some(b'>')) => Some(TokenKind::Arrow),
                (b'+', Some(b'=')) => Some(TokenKind::PlusEq),
                (b'+', Some(b'+')) => Some(TokenKind::PlusPlus),
                (b'>', Some(b'=')) => Some(TokenKind::Ge),
                (b'<', Some(b'=')) => Some(TokenKind::Le),
                (b'=', Some(b'=')) => Some(TokenKind::EqEq),
                (b'!', Some(b'=')) => Some(TokenKind::BangEq),
                _ => None,
            };
            if let Some(kind) = two_char {
                tokens.push(Token {
                    kind,
                    span: Span::new(line_num, col, col.saturating_add(2)),
                });
                pos += 2;
                col += 2;
                continue;
            }

            // Single-character operators and delimiters
            let one_char = match b {
                b':' => Some(TokenKind::Colon),
                b',' => Some(TokenKind::Comma),
                b'[' => Some(TokenKind::LBracket),
                b']' => Some(TokenKind::RBracket),
                b'(' => Some(TokenKind::LParen),
                b')' => Some(TokenKind::RParen),
                b'+' => Some(TokenKind::Plus),
                b'-' => Some(TokenKind::Minus),
                b'*' => Some(TokenKind::Star),
                b'/' => Some(TokenKind::Slash),
                b'%' => Some(TokenKind::Percent),
                b'>' => Some(TokenKind::Gt),
                b'<' => Some(TokenKind::Lt),
                b'=' => Some(TokenKind::Eq),
                _ => None,
            };
            if let Some(kind) = one_char {
                tokens.push(Token {
                    kind,
                    span: Span::new(line_num, col, col.saturating_add(1)),
                });
                pos += 1;
                col += 1;
                continue;
            }

            // Unexpected character
            let ch = source[pos..].chars().next().unwrap_or('?');
            let ch_len = ch.len_utf8();
            diags.push(Diagnostic::error(
                "L006",
                "Unexpected Character",
                format!("Character `{ch}` is not valid in Chant syntax."),
                "Remove or replace the unexpected character.",
                Span::new(line_num, col, col.saturating_add(1)),
            ));
            pos += ch_len;
            col += 1;
        }

        // If EOF was reached at the end of a non-newline-terminated line, emit Newline.
        if pos >= len
            && tokens
                .last()
                .map(|t| t.kind != TokenKind::Newline)
                .unwrap_or(false)
        {
            tokens.push(Token {
                kind: TokenKind::Newline,
                span: Span::new(line_num, col, col.saturating_add(1)),
            });
            line_num += 1;
        }
    }

    // Close remaining open indentation levels at EOF.
    while indent_stack.len() > 1 {
        indent_stack.pop();
        tokens.push(Token {
            kind: TokenKind::Dedent,
            span: Span::new(line_num, 1, 2),
        });
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(line_num, 1, 1),
    });

    if diags.is_empty() {
        Ok(tokens)
    } else {
        Err(diags)
    }
}
