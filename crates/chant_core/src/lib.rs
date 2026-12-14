pub mod ast;
pub mod checker;
pub mod diagnostics;
pub mod lexer;
pub mod parser;
pub mod span;

use crate::checker::CheckedProgram;
use crate::diagnostics::Diagnostic;

/// Runs the full Chant frontend pipeline (`lex -> parse -> check`).
pub fn compile_frontend<'src>(source: &'src str) -> Result<CheckedProgram<'src>, Vec<Diagnostic>> {
    let tokens = lexer::tokenize(source)?;
    let program = parser::parse(&tokens)?;
    checker::check(program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::{tokenize, TokenKind};
    use crate::span::Span;
    use std::mem::size_of;

    #[test]
    fn span_is_8_bytes() {
        assert_eq!(size_of::<Span>(), 8);
    }

    #[test]
    fn zero_copy_lexing_and_accurate_spans() {
        let src = "user: \"Budi\"\nmut count: 42\n";
        let tokens = tokenize(src).expect("should lex cleanly");

        let base = src.as_ptr() as usize;
        let end = base + src.len();

        let ident_tok = tokens[0];
        assert_eq!(ident_tok.kind, TokenKind::Ident("user"));
        assert_eq!(ident_tok.span, Span::new(1, 1, 5));
        if let TokenKind::Ident(s) = ident_tok.kind {
            let ptr = s.as_ptr() as usize;
            assert!(ptr >= base && ptr < end, "token slice must borrow source");
        }

        let str_tok = tokens[2];
        assert_eq!(str_tok.kind, TokenKind::Str("Budi"));
        assert_eq!(str_tok.span, Span::new(1, 7, 13));
        if let TokenKind::Str(s) = str_tok.kind {
            let ptr = s.as_ptr() as usize;
            assert!(ptr >= base && ptr < end, "string slice must borrow source");
        }

        let num_tok = tokens
            .iter()
            .find(|t| matches!(t.kind, TokenKind::Number(_)))
            .expect("number token");
        assert_eq!(num_tok.kind, TokenKind::Number("42"));
        assert_eq!(num_tok.span, Span::new(2, 12, 14));
    }

    #[test]
    fn rejects_strict_type_lock_violations() {
        let src = "name: \"Budi\"\nage: 10\ncalc [name] + [age] -> [bad]\n";
        let errs = compile_frontend(src).expect_err("TEXT + NUMBER must fail");
        assert!(errs.iter().any(|d| d.code == "E001"));

        let reassign_src = "mut n: 5\nn = \"five\"\n";
        let errs2 = compile_frontend(reassign_src).expect_err("type change on mut must fail");
        assert!(errs2.iter().any(|d| d.code == "E001"));
    }

    #[test]
    fn rejects_immutability_violations() {
        let inc_src = "counter: 0\ncounter++\n";
        let errs = compile_frontend(inc_src).expect_err("++ on immutable var must fail");
        assert!(errs.iter().any(|d| d.code == "E002"));

        let add_assign_src = "counter: 0\ncounter += 2\n";
        let errs2 = compile_frontend(add_assign_src).expect_err("+= on immutable var must fail");
        assert!(errs2.iter().any(|d| d.code == "E002"));

        let set_src = "counter: 0\ncounter = 3\n";
        let errs3 = compile_frontend(set_src).expect_err("= on immutable var must fail");
        assert!(errs3.iter().any(|d| d.code == "E002"));
    }

    #[test]
    fn enforces_boolean_condition_mandatory_guard_depth_and_injection_shield() {
        // Non-boolean condition
        let bad_if = "n: 5\nif [n]:\n    show \"hi\"\n";
        assert!(compile_frontend(bad_if)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E003"));

        // Missing or guard
        let no_guard = "ask \"Name:\" -> [u]\n";
        assert!(compile_frontend(no_guard)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E004"));

        // Depth == 3 allowed
        let depth_3 = "\
ok: true
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            show \"ok\"
";
        assert!(compile_frontend(depth_3).is_ok());

        // Depth == 4 rejected
        let depth_4 = "\
ok: true
if [ok] is true:
    if [ok] is true:
        if [ok] is true:
            if [ok] is true:
                show \"too deep\"
";
        assert!(compile_frontend(depth_4)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E005"));

        // Command injection shield
        let taint = "\
ask \"Cmd:\" -> [user_cmd] or stop \"Required\"
run \"echo [user_cmd]\" or stop \"Failed\"
";
        assert!(compile_frontend(taint)
            .unwrap_err()
            .iter()
            .any(|d| d.code == "E006"));
    }

    #[test]
    fn checks_examples_hello_chs_end_to_end() {
        let src = include_str!("../../../examples/hello.chs");
        let checked = compile_frontend(src).expect("examples/hello.chs must pass check");
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "app" && s.ty == ast::Type::Text));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "tax" && s.ty == ast::Type::Number));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "active" && s.ty == ast::Type::Flag));
        assert!(checked
            .symbols
            .iter()
            .any(|s| s.name == "tags" && s.ty == ast::Type::List));
    }
}
