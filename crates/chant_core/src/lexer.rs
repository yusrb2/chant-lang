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
    RawStr(&'src str),
    FStr(&'src str),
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
    Dot,
    DotDot,
    DotDotEq,
    Question,
    At,
    HashBracket,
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
    Pipe,
    Amp,
    BitOr,
    Caret,
    Shl,
    Shr,
    Tilde,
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

/// A zero-copy segment inside an `f"..."` string literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FInterpPart<'src> {
    Lit(&'src str),
    Expr(&'src str, Span),
}

/// Parses `{expr}` segments and `{{` / `}}` escapes from an `f"..."` string slice.
pub fn parse_f_interpolation<'src>(
    raw: &'src str,
    str_span: Span,
) -> Result<Vec<FInterpPart<'src>>, Diagnostic> {
    let mut parts = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let mut lit_start = 0usize;
    let base_col = str_span.col_start.saturating_add(2);

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                if i > lit_start {
                    parts.push(FInterpPart::Lit(&raw[lit_start..i]));
                }
                parts.push(FInterpPart::Lit("{"));
                i += 2;
                lit_start = i;
                continue;
            }
            if i > lit_start {
                parts.push(FInterpPart::Lit(&raw[lit_start..i]));
            }
            let open = i;
            let mut j = i + 1;
            let mut depth = 1usize;
            let mut in_str = false;
            let mut close_pos = None;
            while j < bytes.len() {
                let c = bytes[j];
                if in_str {
                    if c == b'\\' && j + 1 < bytes.len() {
                        j += 2;
                        continue;
                    }
                    if c == b'"' {
                        in_str = false;
                    }
                    j += 1;
                    continue;
                }
                if c == b'"' {
                    in_str = true;
                } else if c == b'{' {
                    depth += 1;
                } else if c == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        close_pos = Some(j);
                        break;
                    }
                }
                j += 1;
            }
            let Some(end) = close_pos else {
                let c_s = base_col.saturating_add(open as u16);
                return Err(Diagnostic::error(
                    "L007",
                    "Unclosed `{` in f-string",
                    "Expected matching `}` for `{` in `f\"...\"`.",
                    "Close the expression with `}` or escape literal braces with `{{`.",
                    Span::new(str_span.line, c_s, c_s.saturating_add(1)),
                ));
            };
            let inner = raw[open + 1..end].trim();
            if inner.is_empty() {
                let c_s = base_col.saturating_add(open as u16);
                let c_e = base_col.saturating_add((end + 1) as u16);
                return Err(Diagnostic::error(
                    "L007",
                    "Empty `{}` in f-string",
                    "Interpolation `{}` inside `f\"...\"` must contain an expression.",
                    "Provide an expression inside `{...}` or use `{{}}` for literal braces.",
                    Span::new(str_span.line, c_s, c_e),
                ));
            }
            let c_s = base_col.saturating_add((open + 1) as u16);
            let c_e = base_col.saturating_add(end as u16);
            parts.push(FInterpPart::Expr(
                inner,
                Span::new(str_span.line, c_s, c_e.max(c_s + 1)),
            ));
            i = end + 1;
            lit_start = i;
            continue;
        }
        if bytes[i] == b'}' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'}' {
                if i > lit_start {
                    parts.push(FInterpPart::Lit(&raw[lit_start..i]));
                }
                parts.push(FInterpPart::Lit("}"));
                i += 2;
                lit_start = i;
                continue;
            }
            let c_s = base_col.saturating_add(i as u16);
            return Err(Diagnostic::error(
                "L007",
                "Unmatched `}` in f-string",
                "Found single `}` outside an interpolation expression in `f\"...\"`.",
                "Escape a literal closing brace as `}}`.",
                Span::new(str_span.line, c_s, c_s.saturating_add(1)),
            ));
        }
        let ch_len = raw[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        i += ch_len;
    }

    if lit_start < bytes.len() {
        parts.push(FInterpPart::Lit(&raw[lit_start..]));
    }
    Ok(parts)
}

/// Parses `[var]` interpolation segments from a raw string slice without allocating strings.
/// Unpaired `[`, nested `[`, or bracketed sequences that are not valid identifiers (e.g. ANSI
/// escapes like `\e[1;32m` or `\x1b[0m`) are kept as literal text.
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
            let open_pos = i;
            let mut close_pos = None;
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b']' {
                    close_pos = Some(j);
                    break;
                }
                if bytes[j] == b'[' || bytes[j] == b'\\' {
                    break;
                }
                j += 1;
            }
            if let Some(end) = close_pos {
                let inner = &raw[open_pos + 1..end];
                if is_valid_interp_target(inner) {
                    if open_pos > lit_start {
                        parts.push(InterpPart::Lit(&raw[lit_start..open_pos]));
                    }
                    let var_col_s =
                        base_col.saturating_add(raw[..open_pos].chars().count() as u16);
                    let var_col_e = base_col.saturating_add(raw[..=end].chars().count() as u16);
                    parts.push(InterpPart::Var(
                        inner,
                        Span::new(str_span.line, var_col_s, var_col_e),
                    ));
                    i = end + 1;
                    lit_start = i;
                    continue;
                }
            }
            i += 1;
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

#[inline]
fn is_valid_interp_target(s: &str) -> bool {
    let mut parts = s.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    if !is_valid_ident(first) {
        return false;
    }
    parts.all(|seg| is_valid_ident(seg) || (!seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit())))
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
        if scan >= len
            || bytes[scan] == b'\n'
            || bytes[scan] == b'\r'
            || (bytes[scan] == b'#' && !(scan + 1 < len && bytes[scan + 1] == b'['))
        {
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
            if b == b'#' && pos + 1 < len && bytes[pos + 1] == b'[' {
                tokens.push(Token {
                    kind: TokenKind::HashBracket,
                    span: Span::new(line_num, col, col.saturating_add(2)),
                });
                pos += 2;
                col += 2;
                continue;
            }
            if b == b'#' {
                while pos < len && bytes[pos] != b'\n' && bytes[pos] != b'\r' {
                    pos += 1;
                }
                continue;
            }

            // Multi-line raw string literal (`""" ... """`)
            if b == b'"'
                && pos + 2 < len
                && bytes[pos + 1] == b'"'
                && bytes[pos + 2] == b'"'
            {
                let start_line = line_num;
                let start_col = col;
                pos += 3;
                col += 3;
                let str_start = pos;
                let mut closed = false;
                while pos < len {
                    if bytes[pos] == b'"'
                        && pos + 2 < len
                        && bytes[pos + 1] == b'"'
                        && bytes[pos + 2] == b'"'
                    {
                        let raw = &source[str_start..pos];
                        pos += 3;
                        col += 3;
                        tokens.push(Token {
                            kind: TokenKind::RawStr(raw),
                            span: Span::new(start_line, start_col, col),
                        });
                        closed = true;
                        break;
                    }
                    if bytes[pos] == b'\n' {
                        pos += 1;
                        line_num += 1;
                        col = 1;
                        continue;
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
                        "Unterminated Multi-Line String Literal",
                        "Reached the end of the file before finding the closing `\"\"\"`.",
                        "Add a closing triple quote `\"\"\"` at the end of the string.",
                        Span::new(start_line, start_col, start_col + 3),
                    ));
                }
                continue;
            }

            // f-string or String literal
            if (b == b'f' && pos + 1 < len && bytes[pos + 1] == b'"') || b == b'"' {
                let is_fstr = b == b'f';
                let start_col = col;
                if is_fstr {
                    pos += 1;
                    col += 1;
                }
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
                            kind: if is_fstr {
                                TokenKind::FStr(raw)
                            } else {
                                TokenKind::Str(raw)
                            },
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

            // Three-character / idiom-translator operators
            let next_b = if pos + 1 < len { Some(bytes[pos + 1]) } else { None };
            let next2_b = if pos + 2 < len { Some(bytes[pos + 2]) } else { None };
            if (b == b'=' && next_b == Some(b'=') && next2_b == Some(b'='))
                || (b == b'!' && next_b == Some(b'=') && next2_b == Some(b'='))
            {
                let op = if b == b'=' { "===" } else { "!==" };
                let rep = if b == b'=' { "==" } else { "!=" };
                diags.push(Diagnostic::error(
                    "P061",
                    "Strict Equality Operator Not Needed",
                    format!("Chant does not perform implicit type coercion, so `{op}` does not exist."),
                    format!("Use `{rep}` (or `is` / `is not`) instead."),
                    Span::new(line_num, col, col.saturating_add(3)),
                ));
                pos += 3;
                col += 3;
                continue;
            }
            if b == b'-' && next_b == Some(b'-') {
                diags.push(Diagnostic::error(
                    "P061",
                    "Decrement Operator `--` Not Supported",
                    "Chant requires explicit mutation instead of `--`.",
                    "Use `i -= 1` or `i = [i] - 1`.",
                    Span::new(line_num, col, col.saturating_add(2)),
                ));
                pos += 2;
                col += 2;
                continue;
            }

            // Three-character operator `..=`
            if b == b'.' && next_b == Some(b'.') && bytes.get(pos + 2) == Some(&b'=') {
                tokens.push(Token {
                    kind: TokenKind::DotDotEq,
                    span: Span::new(line_num, col, col.saturating_add(3)),
                });
                pos += 3;
                col += 3;
                continue;
            }

            // Two-character operators
            let two_char = match (b, next_b) {
                (b'-', Some(b'>')) => Some(TokenKind::Arrow),
                (b'.', Some(b'.')) => Some(TokenKind::DotDot),
                (b'|', Some(b'>')) => Some(TokenKind::Pipe),
                (b'+', Some(b'=')) => Some(TokenKind::PlusEq),
                (b'+', Some(b'+')) => Some(TokenKind::PlusPlus),
                (b'>', Some(b'=')) => Some(TokenKind::Ge),
                (b'<', Some(b'=')) => Some(TokenKind::Le),
                (b'=', Some(b'=')) => Some(TokenKind::EqEq),
                (b'!', Some(b'=')) => Some(TokenKind::BangEq),
                (b'<', Some(b'<')) => Some(TokenKind::Shl),
                (b'>', Some(b'>')) => Some(TokenKind::Shr),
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
                b'.' => Some(TokenKind::Dot),
                b'?' => Some(TokenKind::Question),
                b'@' => Some(TokenKind::At),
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
                b'&' => Some(TokenKind::Amp),
                b'|' => Some(TokenKind::BitOr),
                b'^' => Some(TokenKind::Caret),
                b'~' => Some(TokenKind::Tilde),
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
