use crate::ast::{
    AssignOp, BinOp, ElemType, Expr, ExprId, ExprKind, Guard, MapValType, MatchArm, MatchPattern,
    Program, ReadMode, RepeatKind, SleepUnit, Stmt, StmtId, StmtKind, TaskParam, Type, TypeSpec,
    UnaryOp,
};
use crate::diagnostics::Diagnostic;
use crate::lexer::{parse_interpolation, InterpPart, Token, TokenKind};
use crate::span::Span;

struct Parser<'a, 'src> {
    tokens: &'a [Token<'src>],
    pos: usize,
    program: Program<'src>,
    diags: Vec<Diagnostic>,
}

/// Parses a slice of tokens into a flat arena [`Program`].
pub fn parse<'src>(tokens: &[Token<'src>]) -> Result<Program<'src>, Vec<Diagnostic>> {
    let mut p = Parser {
        tokens,
        pos: 0,
        program: Program::with_capacity(tokens.len() / 2, tokens.len() / 4),
        diags: Vec::new(),
    };

    p.skip_newlines();
    while !p.at(TokenKind::Eof) {
        if let Some(stmt_id) = p.parse_stmt() {
            p.program.root.push(stmt_id);
        } else {
            p.recover_line();
        }
        p.skip_newlines();
    }

    if p.diags.is_empty() {
        Ok(p.program)
    } else {
        Err(p.diags)
    }
}

impl<'a, 'src> Parser<'a, 'src> {
    #[inline]
    fn peek(&self, offset: usize) -> Token<'src> {
        let idx = (self.pos + offset).min(self.tokens.len().saturating_sub(1));
        self.tokens[idx]
    }

    #[inline]
    fn current(&self) -> Token<'src> {
        self.peek(0)
    }

    #[inline]
    fn at(&self, kind: TokenKind<'_>) -> bool {
        self.current().kind == kind
    }

    #[inline]
    fn advance(&mut self) -> Token<'src> {
        let tok = self.current();
        if tok.kind != TokenKind::Eof {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while self.at(TokenKind::Newline) {
            self.advance();
        }
    }

    fn recover_line(&mut self) {
        while !self.at(TokenKind::Newline)
            && !self.at(TokenKind::Dedent)
            && !self.at(TokenKind::Eof)
        {
            self.advance();
        }
        if self.at(TokenKind::Newline) {
            self.advance();
        }
    }

    fn expect_line_end(&mut self, context: &str) -> bool {
        if self.at(TokenKind::Newline) {
            self.advance();
            true
        } else if self.at(TokenKind::Dedent) || self.at(TokenKind::Eof) {
            true
        } else {
            let tok = self.current();
            self.diags.push(Diagnostic::error(
                "P001",
                "Unexpected Trailing Token",
                format!("Unexpected token after {context}."),
                "End the statement on this line or check for missing operators.",
                tok.span,
            ));
            false
        }
    }

    fn expect_bracketed_ident(&mut self, context: &str) -> Option<(&'src str, Span)> {
        let open = self.current();
        if open.kind != TokenKind::LBracket {
            self.diags.push(Diagnostic::error(
                "P002",
                "Expected Bracketed Variable",
                format!("Expected `[variable]` for {context}."),
                "Wrap the variable name in square brackets, e.g. `[result]`.",
                open.span,
            ));
            return None;
        }
        self.advance();

        let ident_tok = self.current();
        let name = match ident_tok.kind {
            TokenKind::Ident(s) => {
                self.advance();
                s
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P003",
                    "Expected Variable Name Inside Brackets",
                    format!("Expected an identifier inside `[...]` for {context}."),
                    "Provide a valid variable name like `[user]` or `[total]`.",
                    ident_tok.span,
                ));
                return None;
            }
        };

        let close = self.current();
        if close.kind != TokenKind::RBracket {
            self.diags.push(Diagnostic::error(
                "P004",
                "Unclosed Variable Bracket",
                "Expected closing `]` after variable name.",
                "Add `]` after the variable name.",
                close.span,
            ));
            return None;
        }
        self.advance();
        Some((name, open.span.merge(close.span)))
    }

    fn expect_var_target(&mut self, context: &str) -> Option<(&'src str, Span)> {
        if self.at(TokenKind::LBracket) {
            return self.expect_bracketed_ident(context);
        }
        let tok = self.current();
        if let TokenKind::Ident(name) = tok.kind {
            self.advance();
            return Some((name, tok.span));
        }
        self.diags.push(Diagnostic::error(
            "P002",
            "Expected Variable Name",
            format!("Expected `[variable]` or `variable` for {context}."),
            "Provide a list variable like `[items]` or `items`.",
            tok.span,
        ));
        None
    }

    fn at_target_sep(&self) -> bool {
        matches!(self.current().kind, TokenKind::Ident("into") | TokenKind::Arrow)
    }

    fn expect_arrow(&mut self, context: &str) -> bool {
        if self.at(TokenKind::Arrow) {
            self.advance();
            true
        } else {
            let tok = self.current();
            self.diags.push(Diagnostic::error(
                "P005",
                "Expected Flow Arrow `->`",
                format!("Expected `->` to route output in {context}."),
                "Use `-> [target]` to direct the result into a variable.",
                tok.span,
            ));
            false
        }
    }

    fn parse_block(&mut self, header: &str) -> Option<Vec<StmtId>> {
        if !matches!(self.current().kind, TokenKind::Colon | TokenKind::Eq) {
            let tok = self.current();
            self.diags.push(Diagnostic::error(
                "P006",
                "Expected `:` Before Block",
                format!("Expected `:` at the end of {header}."),
                "Add `:` at the end of the header line, followed by an indented block.",
                tok.span,
            ));
            return None;
        }
        self.advance();
        // Support single-statement inline blocks (e.g., `each x in [m]: show [x]`) for CLI `-e`.
        if !self.at(TokenKind::Newline) && !self.at(TokenKind::Dedent) && !self.at(TokenKind::Eof)
        {
            let single = self.parse_stmt()?;
            return Some(vec![single]);
        }
        if !self.expect_line_end(header) {
            return None;
        }
        self.skip_newlines();

        if !self.at(TokenKind::Indent) {
            let tok = self.current();
            self.diags.push(Diagnostic::error(
                "P007",
                "Expected Indented Block",
                format!("Expected an indented body after {header}."),
                "Indent the statements inside this block by 4 spaces.",
                tok.span,
            ));
            return None;
        }
        self.advance();

        let mut stmts = Vec::new();
        self.skip_newlines();
        while !self.at(TokenKind::Dedent) && !self.at(TokenKind::Eof) {
            if let Some(id) = self.parse_stmt() {
                stmts.push(id);
            } else {
                self.recover_line();
            }
            self.skip_newlines();
        }
        if self.at(TokenKind::Dedent) {
            self.advance();
        }
        Some(stmts)
    }

    fn parse_optional_guard(&mut self) -> Option<Result<Option<Guard>, ()>> {
        if !self.at(TokenKind::Or) {
            return Some(Ok(None));
        }
        let or_tok = self.advance();

        if self.at(TokenKind::Stop) {
            let stop_tok = self.advance();
            let (msg, explicit_message, msg_span) = if self.at(TokenKind::Newline)
                || self.at(TokenKind::Dedent)
                || self.at(TokenKind::Eof)
                || self.at(TokenKind::Colon)
            {
                let msg_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::Str {
                        raw: "Operation failed",
                        parts: vec![InterpPart::Lit("Operation failed")],
                    },
                    span: stop_tok.span,
                });
                (msg_id, false, stop_tok.span)
            } else {
                let msg_id = self.parse_expr(true)?;
                let span = self.program.expr(msg_id).span;
                (msg_id, true, span)
            };
            return Some(Ok(Some(Guard::Stop {
                message: msg,
                explicit_message,
                span: or_tok.span.merge(msg_span),
            })));
        }
        if self.at(TokenKind::Skip) {
            let skip_tok = self.advance();
            return Some(Ok(Some(Guard::Skip {
                span: or_tok.span.merge(skip_tok.span),
            })));
        }
        if self.at(TokenKind::Ident("return")) {
            let ret_tok = self.advance();
            let (value, end_span) = if self.at(TokenKind::Newline)
                || self.at(TokenKind::Dedent)
                || self.at(TokenKind::Eof)
            {
                (None, ret_tok.span)
            } else {
                let expr_id = self.parse_expr(true)?;
                let span = self.program.expr(expr_id).span;
                (Some(expr_id), span)
            };
            let ret_stmt = self.program.alloc_stmt(Stmt {
                kind: StmtKind::Return { value },
                span: ret_tok.span.merge(end_span),
            });
            return Some(Ok(Some(Guard::Block {
                body: vec![ret_stmt],
                span: or_tok.span.merge(end_span),
            })));
        }
        if self.at(TokenKind::Colon) {
            let body = self.parse_block("`or` fallback block")?;
            let end_span = body
                .last()
                .map(|id| self.program.stmt(*id).span)
                .unwrap_or(or_tok.span);
            return Some(Ok(Some(Guard::Block {
                body,
                span: or_tok.span.merge(end_span),
            })));
        }
        if !self.at(TokenKind::Newline) && !self.at(TokenKind::Dedent) && !self.at(TokenKind::Eof) {
            let val_id = self.parse_expr(true)?;
            let val_span = self.program.expr(val_id).span;
            return Some(Ok(Some(Guard::Expr {
                value: val_id,
                span: or_tok.span.merge(val_span),
            })));
        }

        let tok = self.current();
        self.diags.push(Diagnostic::error(
            "P008",
            "Invalid `or` Guard Clause",
            "Expected `stop \"...\"`, `skip`, `return`, `<expr>`, or `:` after `or`.",
            "Write `or stop \"Error message\"`, `or skip`, `or return`, `or <fallback>`, or an `or:` fallback block.",
            tok.span,
        ));
        None
    }

    fn parse_stmt(&mut self) -> Option<StmtId> {
        let tok = self.current();
        match tok.kind {
            TokenKind::Mut => self.parse_prefixed_decl(true, false, false),
            TokenKind::Ident("const")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                self.parse_prefixed_decl(false, true, false)
            }
            TokenKind::Read => self.parse_read(),
            TokenKind::Write => self.parse_write(false),
            TokenKind::Ident("append")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_write(true)
            }
            TokenKind::Ident("capture")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_capture()
            }
            TokenKind::Ident("arg")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_arg()
            }
            TokenKind::HashBracket => self.parse_attributed_item(),
            TokenKind::Ident("class")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus | TokenKind::LParen
                ) =>
            {
                let t = self.advance();
                self.diags.push(Diagnostic::error(
                    "P061",
                    "`class` Is Not Supported in Chant",
                    "Chant uses data-oriented design (`enum` + `task` / UFCS) without `class` or inheritance.",
                    "Replace `class` with an `enum` or free `task` functions.",
                    t.span,
                ));
                while !self.at(TokenKind::Newline) && !self.at(TokenKind::Eof) {
                    self.advance();
                }
                None
            }
            TokenKind::Ident("try" | "catch" | "throw")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus | TokenKind::LParen
                ) =>
            {
                let t = self.advance();
                let kw = match t.kind {
                    TokenKind::Ident(s) => s,
                    _ => "try",
                };
                self.diags.push(Diagnostic::error(
                    "P061",
                    format!("Exception Keyword `{kw}` Not Supported"),
                    "Chant handles errors explicitly through `or stop` / `or skip` guards and `let ... else:` rather than exceptions.",
                    "Use an explicit `or stop \"...\"` guard or `if ... return` instead.",
                    t.span,
                ));
                while !self.at(TokenKind::Newline) && !self.at(TokenKind::Eof) {
                    self.advance();
                }
                None
            }
            TokenKind::Ident("pub")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus | TokenKind::LParen
                ) =>
            {
                self.parse_pub_stmt()
            }
            TokenKind::Ident("task")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_task(crate::ast::TaskAttrs::default(), false)
            }
            TokenKind::Ident("enum")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_enum(crate::ast::DeriveFlags::default(), false)
            }
            TokenKind::Ident("record")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_record(false)
            }
            TokenKind::Ident("contract")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_contract()
            }
            TokenKind::Ident("match")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_match()
            }
            TokenKind::Ident("test")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_test()
            }
            TokenKind::Ident("bench")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_bench()
            }
            TokenKind::Ident("assert")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_assert()
            }
            TokenKind::Ident("assert_eq")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_assert_eq()
            }
            TokenKind::Ident("do")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_do()
            }
            TokenKind::Ident("call")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_call_stmt()
            }
            TokenKind::Ident("return")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_return()
            }
            TokenKind::Ident("let")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                self.parse_let_else()
            }
            TokenKind::Ident("defer")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus | TokenKind::LParen
                ) =>
            {
                self.parse_defer(false)
            }
            TokenKind::Ident("errdefer")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus | TokenKind::LParen
                ) =>
            {
                self.parse_defer(true)
            }
            TokenKind::Ident("static_assert")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus | TokenKind::LParen
                ) =>
            {
                self.parse_static_assert()
            }
            TokenKind::Ident("import")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_import()
            }
            TokenKind::Ident("env")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_env()
            }
            TokenKind::Ident("set")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_map_set()
            }
            TokenKind::Ident("get")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_map_get()
            }
            TokenKind::Ident("extract")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_extract()
            }
            TokenKind::Ident("split")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                self.parse_split_stmt()
            }
            TokenKind::Ident("break")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                let b_tok = self.advance();
                let label = if let TokenKind::Ident(lbl) = self.current().kind {
                    self.advance();
                    Some(lbl)
                } else {
                    None
                };
                if self.at(TokenKind::If) {
                    self.advance();
                    let cond = self.parse_expr(true)?;
                    let cond_span = self.program.expr(cond).span;
                    if !self.expect_line_end("`break if` guard") {
                        return None;
                    }
                    let brk = self.program.alloc_stmt(Stmt {
                        kind: StmtKind::Break { label },
                        span: b_tok.span,
                    });
                    return Some(self.program.alloc_stmt(Stmt {
                        kind: StmtKind::If {
                            cond,
                            then_body: vec![brk],
                            else_body: None,
                            inline: true,
                        },
                        span: b_tok.span.merge(cond_span),
                    }));
                }
                if !self.expect_line_end("`break`") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Break { label },
                    span: b_tok.span,
                }))
            }
            TokenKind::Ident("exit")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                self.parse_exit()
            }
            TokenKind::Ident("sleep")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                self.parse_sleep()
            }
            TokenKind::Ident(lbl)
                if self.peek(1).kind == TokenKind::Colon
                    && matches!(
                        self.peek(2).kind,
                        TokenKind::Each | TokenKind::Ident("repeat") | TokenKind::Ident("while")
                    ) =>
            {
                self.advance(); // label
                self.advance(); // `:`
                if self.at(TokenKind::Each) {
                    self.parse_each(Some(lbl))
                } else if matches!(self.current().kind, TokenKind::Ident("while")) {
                    self.parse_while(Some(lbl))
                } else {
                    self.parse_repeat(Some(lbl))
                }
            }
            TokenKind::Ident("while")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                self.parse_while(None)
            }
            TokenKind::Ident("repeat")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                self.parse_repeat(None)
            }
            TokenKind::Ident("continue")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon
                        | TokenKind::Eq
                        | TokenKind::PlusEq
                        | TokenKind::PlusPlus
                        | TokenKind::LParen
                ) =>
            {
                let t = self.advance();
                let label = if let TokenKind::Ident(lbl) = self.current().kind {
                    self.advance();
                    Some(lbl)
                } else {
                    None
                };
                if self.at(TokenKind::If) {
                    self.advance();
                    let cond = self.parse_expr(true)?;
                    let cond_span = self.program.expr(cond).span;
                    if !self.expect_line_end("`continue if` guard") {
                        return None;
                    }
                    let skip_stmt = self.program.alloc_stmt(Stmt {
                        kind: StmtKind::Skip { label },
                        span: t.span,
                    });
                    return Some(self.program.alloc_stmt(Stmt {
                        kind: StmtKind::If {
                            cond,
                            then_body: vec![skip_stmt],
                            else_body: None,
                            inline: true,
                        },
                        span: t.span.merge(cond_span),
                    }));
                }
                if !self.expect_line_end("`continue`") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Skip { label },
                    span: t.span,
                }))
            }
            TokenKind::Ident(_) => self.parse_ident_stmt(),
            TokenKind::Ask => self.parse_ask(),
            TokenKind::To => self.parse_to_number(),
            TokenKind::Show => self.parse_show(),
            TokenKind::Calc => self.parse_calc(),
            TokenKind::If => self.parse_if(),
            TokenKind::Stop => self.parse_stop(),
            TokenKind::Add => self.parse_add(),
            TokenKind::Remove => self.parse_remove(),
            TokenKind::Each => self.parse_each(None),
            TokenKind::Skip => {
                let t = self.advance();
                let label = if let TokenKind::Ident(lbl) = self.current().kind {
                    self.advance();
                    Some(lbl)
                } else {
                    None
                };
                if self.at(TokenKind::If) {
                    self.advance();
                    let cond = self.parse_expr(true)?;
                    let cond_span = self.program.expr(cond).span;
                    if !self.expect_line_end("`skip if` guard") {
                        return None;
                    }
                    let skip_stmt = self.program.alloc_stmt(Stmt {
                        kind: StmtKind::Skip { label },
                        span: t.span,
                    });
                    return Some(self.program.alloc_stmt(Stmt {
                        kind: StmtKind::If {
                            cond,
                            then_body: vec![skip_stmt],
                            else_body: None,
                            inline: true,
                        },
                        span: t.span.merge(cond_span),
                    }));
                }
                if !self.expect_line_end("`skip`") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Skip { label },
                    span: t.span,
                }))
            }
            TokenKind::Run => self.parse_run(),
            TokenKind::Else => {
                self.advance();
                self.diags.push(Diagnostic::error(
                    "P009",
                    "Unexpected `else` Without Matching `if`",
                    "Found `else` with no preceding `if` block at the same indentation level.",
                    "Make sure `else:` immediately follows and aligns with its `if ...:` block.",
                    tok.span,
                ));
                None
            }
            TokenKind::LBracket
                if matches!(self.peek(1).kind, TokenKind::Ident(_))
                    && self.peek(2).kind == TokenKind::RBracket
                    && matches!(self.peek(3).kind, TokenKind::Ident("at")) =>
            {
                let var = match self.peek(1).kind {
                    TokenKind::Ident(v) => v,
                    _ => "list",
                };
                self.advance();
                self.advance();
                self.advance();
                self.advance();
                self.diags.push(Diagnostic::error(
                    "P010",
                    "List Indexing Requires `get` or Target Binding",
                    "`[list] at <idx>` is an expression and cannot stand alone as a statement.",
                    format!("Use `get [{var}][1] -> [val] or skip` (or `item: [{var}] at 1`)."),
                    tok.span,
                ));
                None
            }
            TokenKind::LParen => self.parse_tuple_destruct(),
            _ => {
                self.advance();
                self.diags.push(Diagnostic::error(
                    "P010",
                    "Unexpected Statement Start",
                    "Cannot start a statement with this token.",
                    "Start statements with a variable declaration (`name: ...`), `ask`, `to number`, `calc`, `show`, `if`, `get`, `run`, or `stop`.",
                    tok.span,
                ));
                None
            }
        }
    }

    fn parse_pub_stmt(&mut self) -> Option<StmtId> {
        let pub_tok = self.advance();
        match self.current().kind {
            TokenKind::Ident("task") => self.parse_task(crate::ast::TaskAttrs::default(), true),
            TokenKind::Ident("enum") => self.parse_enum(crate::ast::DeriveFlags::default(), true),
            TokenKind::Ident("record") => self.parse_record(true),
            TokenKind::Ident("const") => self.parse_prefixed_decl(false, true, true),
            _ => {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P010",
                    "Expected `task`, `enum`, or `const` After `pub`",
                    "`pub` visibility modifier may only precede `task`, `enum`, or `const` declarations.",
                    "Write `pub task ...`, `pub enum ...`, or `pub const ...`.",
                    pub_tok.span.merge(t.span),
                ));
                None
            }
        }
    }

    fn parse_prefixed_decl(&mut self, mutable: bool, is_const: bool, is_pub: bool) -> Option<StmtId> {
        let kw = if is_const { "const" } else { "mut" };
        let mut_tok = self.advance();
        let name_tok = self.current();
        let name = match name_tok.kind {
            TokenKind::Ident(s) => {
                self.advance();
                s
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P011",
                    format!("Expected Variable Name After `{kw}`"),
                    format!("Expected an identifier after `{kw}`."),
                    format!("Write `{kw} counter: 0`."),
                    name_tok.span,
                ));
                return None;
            }
        };

        if !matches!(self.current().kind, TokenKind::Colon | TokenKind::Eq) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P012",
                "Expected `:` in Variable Declaration",
                "Variable declarations use `:` between the name and initial value.",
                format!("Write `{kw} {name}: <value>`."),
                t.span,
            ));
            return None;
        }
        let had_colon = self.at(TokenKind::Colon);
        self.advance();

        let declared_ty = if had_colon {
            self.try_parse_decl_type_eq()
        } else {
            None
        };
        if !is_const && declared_ty.is_none() && had_colon {
            let saved_pos = self.pos;
            let saved_diags = self.diags.len();
            if let Some((ty, ty_span)) = self.parse_type_annotation() {
                let is_valid_uninit_ty = match ty {
                    TypeSpec::Known(_)
                    | TypeSpec::Result(_, _)
                    | TypeSpec::Option(_)
                    | TypeSpec::Tuple(_) => true,
                    TypeSpec::Namespaced(_, s) => {
                        s.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                            && s.chars().any(|c| c.is_ascii_lowercase())
                    }
                    TypeSpec::Named(s) => s.chars().next().is_some_and(|c| c.is_ascii_uppercase()),
                };
                if is_valid_uninit_ty && (self.at(TokenKind::Newline) || self.at(TokenKind::Eof)) {
                    let _ = self.expect_line_end("declaration");
                    return Some(self.program.alloc_stmt(Stmt {
                        kind: StmtKind::Decl {
                            mutable,
                            is_const: false,
                            is_pub: false,
                            name,
                            name_span: name_tok.span,
                            declared_ty: Some((ty, ty_span)),
                            value: None,
                        },
                        span: mut_tok.span.merge(ty_span),
                    }));
                }
            }
            self.pos = saved_pos;
            self.diags.truncate(saved_diags);
        }
        if !is_const && declared_ty.is_none() {
            if let Some(stmt_id) = self.try_parse_decl_op_stmt(name, name_tok.span, mut_tok.span)? {
                return Some(stmt_id);
            }
        }
        let value = self.parse_expr(true)?;
        let end_span = self.program.expr(value).span;
        if !self.expect_line_end(if is_const { "`const` declaration" } else { "mutable declaration" }) {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Decl {
                mutable,
                is_const,
                is_pub,
                name,
                name_span: name_tok.span,
                declared_ty,
                value: Some(value),
            },
            span: mut_tok.span.merge(end_span),
        }))
    }

    fn parse_tuple_destruct(&mut self) -> Option<StmtId> {
        let open_tok = self.advance(); // `(`
        let mut targets = Vec::new();
        while !self.at(TokenKind::RParen) && !self.at(TokenKind::Eof) {
            let t_tok = self.current();
            let t_name = match t_tok.kind {
                TokenKind::Ident(s) => {
                    self.advance();
                    s
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        "P063",
                        "Expected Variable Name in Tuple Destructuring",
                        "Tuple destructuring expects variable names or `_`: `(a, b): expr`.",
                        "Write `(driver, target): call read_db_pair()`.",
                        t_tok.span,
                    ));
                    return None;
                }
            };
            targets.push((t_name, t_tok.span));
            if self.at(TokenKind::Comma) {
                self.advance();
                if self.at(TokenKind::RParen) {
                    break;
                }
            } else {
                break;
            }
        }
        if !self.at(TokenKind::RParen) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P063",
                "Expected `)` in Tuple Destructuring",
                "Close tuple destructuring pattern with `)`.",
                "Write `(a, b): expr`.",
                t.span,
            ));
            return None;
        }
        self.advance(); // `)`
        if targets.len() < 2 {
            self.diags.push(Diagnostic::error(
                "P063",
                "Tuple Destructuring Requires At Least 2 Targets",
                "Tuple destructuring must bind at least 2 elements, e.g. `(a, b): ...`.",
                "Use a normal variable declaration or add another target.",
                open_tok.span,
            ));
            return None;
        }
        if !self.at(TokenKind::Colon) && !self.at(TokenKind::Eq) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P012",
                "Expected `:` After Tuple Destructuring Pattern",
                "Tuple destructuring requires `:` before the expression.",
                "Write `(a, b): call read_pair()`.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let value = self.parse_expr(true)?;
        let end_span = self.program.expr(value).span;
        if !self.expect_line_end("tuple destructuring") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::TupleDestruct { targets, value },
            span: open_tok.span.merge(end_span),
        }))
    }

    fn parse_ident_stmt(&mut self) -> Option<StmtId> {
        let name_tok = self.advance();
        let TokenKind::Ident(name) = name_tok.kind else {
            return None;
        };

        let next = self.current();
        match next.kind {
            TokenKind::Colon => {
                self.advance();
                let declared_ty = self.try_parse_decl_type_eq();
                if declared_ty.is_none() {
                    let saved_pos = self.pos;
                    let saved_diags = self.diags.len();
                    if let Some((ty, ty_span)) = self.parse_type_annotation() {
                        let is_valid_uninit_ty = match ty {
                            TypeSpec::Known(_)
                    | TypeSpec::Result(_, _)
                    | TypeSpec::Option(_)
                    | TypeSpec::Tuple(_) => true,
                            TypeSpec::Namespaced(_, s) => {
                                s.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                                    && s.chars().any(|c| c.is_ascii_lowercase())
                            }
                            TypeSpec::Named(s) => s.chars().next().is_some_and(|c| c.is_ascii_uppercase()),
                        };
                        if is_valid_uninit_ty && (self.at(TokenKind::Newline) || self.at(TokenKind::Eof)) {
                            let _ = self.expect_line_end("declaration");
                            return Some(self.program.alloc_stmt(Stmt {
                                kind: StmtKind::Decl {
                                    mutable: false,
                                    is_const: false,
                                    is_pub: false,
                                    name,
                                    name_span: name_tok.span,
                                    declared_ty: Some((ty, ty_span)),
                                    value: None,
                                },
                                span: name_tok.span.merge(ty_span),
                            }));
                        }
                    }
                    self.pos = saved_pos;
                    self.diags.truncate(saved_diags);
                }
                if declared_ty.is_none() {
                    if let Some(stmt_id) = self.try_parse_decl_op_stmt(name, name_tok.span, name_tok.span)? {
                        return Some(stmt_id);
                    }
                }
                let value = self.parse_expr(true)?;
                let end_span = self.program.expr(value).span;
                if !self.expect_line_end("declaration") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Decl {
                        mutable: false,
                        is_const: false,
                        is_pub: false,
                        name,
                        name_span: name_tok.span,
                        declared_ty,
                        value: Some(value),
                    },
                    span: name_tok.span.merge(end_span),
                }))
            }
            TokenKind::PlusPlus => {
                let op_tok = self.advance();
                if !self.expect_line_end("increment statement") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Assign {
                        name,
                        name_span: name_tok.span,
                        op: AssignOp::Inc,
                        value: None,
                    },
                    span: name_tok.span.merge(op_tok.span),
                }))
            }
            TokenKind::PlusEq => {
                self.advance();
                let value = self.parse_expr(true)?;
                let end_span = self.program.expr(value).span;
                if !self.expect_line_end("`+=` assignment") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Assign {
                        name,
                        name_span: name_tok.span,
                        op: AssignOp::AddAssign,
                        value: Some(value),
                    },
                    span: name_tok.span.merge(end_span),
                }))
            }
            TokenKind::Eq => {
                self.advance();
                let value = self.parse_expr(true)?;
                let end_span = self.program.expr(value).span;
                if !self.expect_line_end("assignment") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Assign {
                        name,
                        name_span: name_tok.span,
                        op: AssignOp::Set,
                        value: Some(value),
                    },
                    span: name_tok.span.merge(end_span),
                }))
            }
            TokenKind::Dot
                if token_as_task_name(self.peek(1).kind).is_some()
                    && self.peek(2).kind == TokenKind::LParen =>
            {
                let recv_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::Var(name),
                    span: name_tok.span,
                });
                let call_id = self.parse_postfix_methods(recv_id)?;
                if !self.expect_line_end("method call") {
                    return None;
                }
                match self.program.expr(call_id).kind.clone() {
                    ExprKind::Call {
                        namespace,
                        name,
                        name_span,
                        args,
                    } => {
                        let span = self.program.expr(call_id).span;
                        Some(self.program.alloc_stmt(Stmt {
                            kind: StmtKind::Call {
                                namespace,
                                name,
                                name_span,
                                args,
                            },
                            span,
                        }))
                    }
                    ExprKind::Try(_) => {
                        let span = self.program.expr(call_id).span;
                        Some(self.program.alloc_stmt(Stmt {
                            kind: StmtKind::Decl {
                                mutable: false,
                                is_const: false,
                                is_pub: false,
                                name: "_",
                                name_span: span,
                                declared_ty: None,
                                value: Some(call_id),
                            },
                            span,
                        }))
                    }
                    _ => None,
                }
            }
            TokenKind::Dot
                if matches!(self.peek(1).kind, TokenKind::Ident(_)) =>
            {
                self.advance(); // `.`
                let f_tok = self.advance();
                let TokenKind::Ident(field) = f_tok.kind else {
                    unreachable!();
                };
                let (op, value, end_span) = match self.current().kind {
                    TokenKind::Eq => {
                        self.advance();
                        let v = self.parse_expr(true)?;
                        let sp = self.program.expr(v).span;
                        (AssignOp::Set, Some(v), sp)
                    }
                    TokenKind::PlusEq => {
                        self.advance();
                        let v = self.parse_expr(true)?;
                        let sp = self.program.expr(v).span;
                        (AssignOp::AddAssign, Some(v), sp)
                    }
                    TokenKind::PlusPlus => {
                        let op_tok = self.advance();
                        (AssignOp::Inc, None, op_tok.span)
                    }
                    _ => {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P012",
                            "Expected Assignment Operator After Field",
                            format!("Expected `=`, `+=`, or `++` after `{name}.{field}`."),
                            format!("Write `{name}.{field} = <value>`."),
                            t.span,
                        ));
                        return None;
                    }
                };
                if !self.expect_line_end("field assignment") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::FieldAssign {
                        target: name,
                        target_span: name_tok.span,
                        field,
                        field_span: f_tok.span,
                        op,
                        value,
                    },
                    span: name_tok.span.merge(end_span),
                }))
            }
            TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof => {
                if !self.expect_line_end("task invocation") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Do {
                        namespace: None,
                        name,
                        name_span: name_tok.span,
                    },
                    span: name_tok.span,
                }))
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P013",
                    "Expected `:`, `=`, `+=`, or `++` After Identifier",
                    format!("Found unexpected token after `{name}`."),
                    format!("To declare a variable, use `{name}: <value>`; to mutate, use `+=`, `++`, or `=`; to call a parameterized task, use `call {name}(...)`."),
                    next.span,
                ));
                None
            }
        }
    }

    fn parse_ask(&mut self) -> Option<StmtId> {
        let ask_tok = self.advance();
        let prompt = self.parse_expr(false)?;
        if !self.expect_arrow("`ask` statement") {
            return None;
        }
        let (target, target_span) = self.expect_bracketed_ident("`ask` target")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. })
            | Some(Guard::Skip { span })
            | Some(Guard::Block { span, .. })
            | Some(Guard::Expr { span, .. }) => *span,
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. })) && !self.expect_line_end("`ask` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Ask {
                prompt,
                target,
                target_span,
                guard,
            },
            span: ask_tok.span.merge(end_span),
        }))
    }

    fn parse_to_number(&mut self) -> Option<StmtId> {
        let to_tok = self.advance();
        enum ConvKind {
            Number,
            Text,
            Flag,
        }
        let kind = if self.at(TokenKind::NumberKw) {
            self.advance();
            ConvKind::Number
        } else if self.at(TokenKind::Ident("text")) {
            self.advance();
            ConvKind::Text
        } else if self.at(TokenKind::Ident("flag")) {
            self.advance();
            ConvKind::Flag
        } else {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P014",
                "Expected `number`, `text`, or `flag` After `to`",
                "Conversion syntax is `to number|text|flag [<source>] -> [<target>]`.",
                "Write `to number [raw] -> [num] or stop \"Must be a number\"`, `to text [num] -> [str]`, or `to flag [raw] -> [b] or false`.",
                t.span,
            ));
            return None;
        };

        let ctx = match kind {
            ConvKind::Number => "`to number`",
            ConvKind::Text => "`to text`",
            ConvKind::Flag => "`to flag`",
        };
        let (source, source_span) = self.expect_bracketed_ident(&format!("{ctx} source"))?;
        if !self.expect_arrow(&format!("{ctx} conversion")) {
            return None;
        }
        let (target, target_span) = self.expect_bracketed_ident(&format!("{ctx} target"))?;
        if matches!(kind, ConvKind::Text) {
            if self.at(TokenKind::Or) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P014",
                    "Unexpected `or` Guard on `to text`",
                    "`to text` is an infallible conversion and does not accept an `or` guard.",
                    "Write `to text [val] -> [str]` without `or`.",
                    t.span,
                ));
                return None;
            }
            if !self.expect_line_end("`to text` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::ToText {
                    source,
                    source_span,
                    target,
                    target_span,
                },
                span: to_tok.span.merge(target_span),
            }));
        }

        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. })
            | Some(Guard::Skip { span })
            | Some(Guard::Block { span, .. })
            | Some(Guard::Expr { span, .. }) => *span,
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. }))
            && !self.expect_line_end(&format!("{ctx} statement"))
        {
            return None;
        }
        let stmt_kind = match kind {
            ConvKind::Number => StmtKind::ToNumber {
                source,
                source_span,
                target,
                target_span,
                guard,
            },
            ConvKind::Flag => StmtKind::ToFlag {
                source,
                source_span,
                target,
                target_span,
                guard,
            },
            ConvKind::Text => unreachable!(),
        };
        Some(self.program.alloc_stmt(Stmt {
            kind: stmt_kind,
            span: to_tok.span.merge(end_span),
        }))
    }

    fn parse_show(&mut self) -> Option<StmtId> {
        let show_tok = self.advance();
        let value = self.parse_expr(true)?;
        let end_span = self.program.expr(value).span;
        if !self.expect_line_end("`show` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Show { value },
            span: show_tok.span.merge(end_span),
        }))
    }

    fn parse_calc(&mut self) -> Option<StmtId> {
        let calc_tok = self.advance();
        if matches!(self.current().kind, TokenKind::Ident(_))
            && self.peek(1).kind == TokenKind::Eq
        {
            let name_tok = self.advance();
            let TokenKind::Ident(target) = name_tok.kind else {
                unreachable!();
            };
            self.advance(); // consume `=`
            let expr = self.parse_expr(true)?;
            let end_span = self.program.expr(expr).span;
            if !self.expect_line_end("`calc` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Calc {
                    expr,
                    target,
                    target_span: name_tok.span,
                    allow_any_type: true,
                },
                span: calc_tok.span.merge(end_span),
            }));
        }
        let expr = self.parse_expr(false)?;
        if !self.expect_arrow("`calc` statement") {
            return None;
        }
        let (target, target_span) = self.expect_bracketed_ident("`calc` target")?;
        if !self.expect_line_end("`calc` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Calc {
                expr,
                target,
                target_span,
                allow_any_type: false,
            },
            span: calc_tok.span.merge(target_span),
        }))
    }

    fn parse_stop(&mut self) -> Option<StmtId> {
        let stop_tok = self.advance();
        if self.at(TokenKind::Newline) || self.at(TokenKind::Dedent) || self.at(TokenKind::Eof) {
            if !self.expect_line_end("`stop` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Break { label: None },
                span: stop_tok.span,
            }));
        }
        let message = self.parse_expr(true)?;
        let msg_span = self.program.expr(message).span;
        if self.at(TokenKind::If) {
            self.advance();
            let cond = self.parse_expr(true)?;
            let cond_span = self.program.expr(cond).span;
            if !self.expect_line_end("`stop ... if` guard") {
                return None;
            }
            let stop_stmt = self.program.alloc_stmt(Stmt {
                kind: StmtKind::Stop { message },
                span: stop_tok.span.merge(msg_span),
            });
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::If {
                    cond,
                    then_body: vec![stop_stmt],
                    else_body: None,
                    inline: true,
                },
                span: stop_tok.span.merge(cond_span),
            }));
        }
        if !self.expect_line_end("`stop` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Stop { message },
            span: stop_tok.span.merge(msg_span),
        }))
    }

    fn parse_exit(&mut self) -> Option<StmtId> {
        let exit_tok = self.advance();
        let code = self.parse_expr(true)?;
        let end_span = self.program.expr(code).span;
        if !self.expect_line_end("`exit` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Exit { code },
            span: exit_tok.span.merge(end_span),
        }))
    }

    fn parse_sleep(&mut self) -> Option<StmtId> {
        let sleep_tok = self.advance();
        let duration = self.parse_expr(true)?;
        let unit_tok = self.current();
        let unit = match unit_tok.kind {
            TokenKind::Ident("ms") => {
                self.advance();
                SleepUnit::Ms
            }
            TokenKind::Ident("s") => {
                self.advance();
                SleepUnit::Sec
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P044",
                    "Expected Time Unit (`ms` or `s`) After `sleep`",
                    "Sleep duration must specify milliseconds (`ms`) or seconds (`s`).",
                    "Write `sleep 500 ms` or `sleep 2 s`.",
                    unit_tok.span,
                ));
                return None;
            }
        };
        if !self.expect_line_end("`sleep` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Sleep { duration, unit },
            span: sleep_tok.span.merge(unit_tok.span),
        }))
    }

    fn parse_add(&mut self) -> Option<StmtId> {
        let add_tok = self.advance();
        let value = self.parse_expr(false)?;
        if !self.at(TokenKind::To) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P021",
                "Expected `to` in `add` Statement",
                "List append syntax is `add <expr> to [list]`.",
                "Write `add \"item\" to [my_list]`.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let (list, list_span) = self.expect_var_target("`add` target list")?;
        if !self.expect_line_end("`add` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Add {
                value,
                list,
                list_span,
            },
            span: add_tok.span.merge(list_span),
        }))
    }

    fn parse_remove(&mut self) -> Option<StmtId> {
        let rem_tok = self.advance();
        let is_bare_map_idx = matches!(self.current().kind, TokenKind::Ident(_))
            && self.peek(1).kind == TokenKind::LBracket;
        let is_bracket_map_idx = self.current().kind == TokenKind::LBracket
            && matches!(self.peek(1).kind, TokenKind::Ident(_))
            && self.peek(2).kind == TokenKind::RBracket
            && self.peek(3).kind == TokenKind::LBracket;

        if is_bare_map_idx || is_bracket_map_idx {
            let (map, map_span) = self.expect_var_target("`remove` target map")?;
            self.advance(); // consume `[`
            let key = self.parse_expr(true)?;
            if !self.at(TokenKind::RBracket) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P004",
                    "Unclosed Key Bracket",
                    "Expected closing `]` after map key expression.",
                    "Add `]` after the map key.",
                    t.span,
                ));
                return None;
            }
            let close_tok = self.advance();
            if !self.expect_line_end("`remove` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::MapRemove {
                    map,
                    map_span,
                    key,
                },
                span: rem_tok.span.merge(close_tok.span),
            }));
        }

        let value = self.parse_expr(false)?;
        if !matches!(self.current().kind, TokenKind::Ident("from")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P022",
                "Expected `from` in `remove` Statement",
                "Removal syntax is `remove <expr> from [list]` or `remove <map>[<key>]`.",
                "Write `remove \"item\" from [my_list]` or `remove counts[\"ERROR\"]`.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let (list, list_span) = self.expect_var_target("`remove` target list")?;
        if !self.expect_line_end("`remove` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Remove {
                value,
                list,
                list_span,
            },
            span: rem_tok.span.merge(list_span),
        }))
    }

    fn parse_defer(&mut self, is_err: bool) -> Option<StmtId> {
        let defer_tok = self.advance();
        let ctx = if is_err { "`errdefer` block" } else { "`defer` block" };
        let body = if self.at(TokenKind::Colon) {
            self.parse_block(ctx)?
        } else {
            let inner = self.parse_stmt()?;
            vec![inner]
        };
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(defer_tok.span);
        Some(self.program.alloc_stmt(Stmt {
            kind: if is_err {
                StmtKind::ErrDefer { body }
            } else {
                StmtKind::Defer { body }
            },
            span: defer_tok.span.merge(end_span),
        }))
    }

    fn parse_static_assert(&mut self) -> Option<StmtId> {
        let sa_tok = self.advance();
        let cond = self.parse_expr(true)?;
        if !self.at(TokenKind::Comma) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P020",
                "Expected `,` After `static_assert` Condition",
                "Compile-time assertion syntax is `static_assert <cond>, \"message\"`.",
                "Add `, \"message\"` after the condition.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let msg_tok = self.current();
        let TokenKind::Str(msg) = msg_tok.kind else {
            self.diags.push(Diagnostic::error(
                "P020",
                "Expected String Literal Message in `static_assert`",
                "`static_assert` requires a quoted message string after `,`.",
                "Write e.g. `static_assert [MAX_POOL] > 0, \"Pool size must be positive\"`.",
                msg_tok.span,
            ));
            return None;
        };
        self.advance();
        if !self.expect_line_end("`static_assert` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::StaticAssert {
                cond,
                msg,
                msg_span: msg_tok.span,
            },
            span: sa_tok.span.merge(msg_tok.span),
        }))
    }

    fn parse_each(&mut self, label: Option<&'src str>) -> Option<StmtId> {
        let each_tok = self.advance();
        let first_tok = self.current();
        let first_name = match first_tok.kind {
            TokenKind::Ident(name) => {
                self.advance();
                name
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P023",
                    "Expected Loop Variable Name After `each`",
                    "Loop syntax is `each item in [list]:`.",
                    "Provide an identifier for the loop item, e.g. `each item in [tasks]:`.",
                    first_tok.span,
                ));
                return None;
            }
        };

        let (idx_var, item, item_span) = if self.at(TokenKind::Comma) {
            self.advance();
            let second_tok = self.current();
            let second_name = match second_tok.kind {
                TokenKind::Ident(name) => {
                    self.advance();
                    name
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        "P023",
                        "Expected Item Variable Name After `,`",
                        "Indexed loop syntax is `each idx, item in [list]:`.",
                        format!("Write `each {first_name}, item in [tasks]:`."),
                        second_tok.span,
                    ));
                    return None;
                }
            };
            (Some((first_name, first_tok.span)), second_name, second_tok.span)
        } else {
            (None, first_name, first_tok.span)
        };

        if !matches!(self.current().kind, TokenKind::Ident("in")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P024",
                "Expected `in` After Loop Variable",
                "Loop syntax is `each <item> in [list]:`.",
                format!("Write `each {item} in [my_list]:`."),
                t.span,
            ));
            return None;
        }
        self.advance();

        if idx_var.is_none() && matches!(self.current().kind, TokenKind::Ident("stdin")) {
            let stdin_tok = self.advance();
            let body = self.parse_block("`each ... in stdin` loop")?;
            let end_span = body
                .last()
                .map(|id| self.program.stmt(*id).span)
                .unwrap_or(stdin_tok.span);
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::EachStdinLine {
                    label,
                    item,
                    item_span,
                    body,
                },
                span: each_tok.span.merge(end_span),
            }));
        }

        if idx_var.is_none() && matches!(self.current().kind, TokenKind::Ident("file")) {
            self.advance();
            let path = self.parse_expr(false)?;
            let guard = match self.parse_optional_guard()? {
                Ok(g) => g,
                Err(()) => return None,
            };
            if matches!(guard, Some(Guard::Block { .. })) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P008",
                    "Invalid `or` Guard Clause on `each ... in file`",
                    "`each <item> in file <path>` only supports `or stop \"...\"` or `or skip` before `:`.",
                    "Write `each line in file [path] or stop \"Failed to open file\":`.",
                    t.span,
                ));
                return None;
            }
            let body = self.parse_block("`each ... in file` loop")?;
            let end_span = body
                .last()
                .map(|id| self.program.stmt(*id).span)
                .unwrap_or_else(|| self.program.expr(path).span);
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::EachFileLine {
                    label,
                    item,
                    item_span,
                    path,
                    guard,
                    body,
                },
                span: each_tok.span.merge(end_span),
            }));
        }

        if idx_var.is_none() {
            let saved_pos = self.pos;
            let saved_diags = self.diags.len();
            if let Some(start) = self.parse_expr(true) {
                if self.at(TokenKind::DotDot) || self.at(TokenKind::DotDotEq) {
                    let inclusive = self.at(TokenKind::DotDotEq);
                    self.advance();
                    let end = self.parse_expr(true)?;
                    let end_expr_span = self.program.expr(end).span;
                    let body = self.parse_block("`each` range loop")?;
                    let end_span = body
                        .last()
                        .map(|id| self.program.stmt(*id).span)
                        .unwrap_or(end_expr_span);
                    return Some(self.program.alloc_stmt(Stmt {
                        kind: StmtKind::EachRange {
                            label,
                            var: item,
                            var_span: item_span,
                            start,
                            end,
                            inclusive,
                            body,
                        },
                        span: each_tok.span.merge(end_span),
                    }));
                }
            }
            self.pos = saved_pos;
            self.diags.truncate(saved_diags);
        }

        let is_plain_bracket_var = self.at(TokenKind::LBracket)
            && matches!(self.peek(1).kind, TokenKind::Ident(_))
            && self.peek(2).kind == TokenKind::RBracket
            && !matches!(self.peek(3).kind, TokenKind::LBracket | TokenKind::Dot);
        let is_plain_ident_var = matches!(self.current().kind, TokenKind::Ident(_))
            && !matches!(self.peek(1).kind, TokenKind::LBracket | TokenKind::Dot);
        let (list, list_span, list_expr) = if is_plain_bracket_var || is_plain_ident_var {
            let (l, ls) = self.expect_var_target("`each` list")?;
            (l, ls, None)
        } else {
            let expr = self.parse_expr(true)?;
            let es = self.program.expr(expr).span;
            ("", es, Some(expr))
        };
        let body = self.parse_block("`each` loop")?;
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(list_span);

        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Each {
                label,
                idx_var,
                item,
                item_span,
                list,
                list_span,
                list_expr,
                body,
            },
            span: each_tok.span.merge(end_span),
        }))
    }

    fn parse_repeat(&mut self, label: Option<&'src str>) -> Option<StmtId> {
        let rep_tok = self.advance();
        let (kind, header_end) = if matches!(self.current().kind, TokenKind::Ident("forever")) {
            let f_tok = self.advance();
            (RepeatKind::Forever, f_tok.span)
        } else if matches!(self.current().kind, TokenKind::Ident("while")) {
            self.advance();
            let cond = self.parse_expr(true)?;
            let cond_span = self.program.expr(cond).span;
            (RepeatKind::While(cond), cond_span)
        } else {
            let count = self.parse_expr(true)?;
            let count_span = self.program.expr(count).span;
            if matches!(self.current().kind, TokenKind::Ident("times")) {
                let t_tok = self.advance();
                (RepeatKind::Times(count), t_tok.span)
            } else {
                let tok = self.current();
                self.diags.push(Diagnostic::error(
                    "P045",
                    "Expected `forever`, `while <cond>`, or `<count> times` After `repeat`",
                    "A `repeat` loop must specify `repeat forever:`, `repeat while <cond>:`, or `repeat <number> times:`.",
                    "Write `repeat while [i] < 10:`, `repeat forever:`, or `repeat 10 times:`.",
                    tok.span.merge(count_span),
                ));
                return None;
            }
        };

        let body = self.parse_block("`repeat` loop")?;
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(header_end);

        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Repeat { label, kind, body },
            span: rep_tok.span.merge(end_span),
        }))
    }

    fn parse_while(&mut self, label: Option<&'src str>) -> Option<StmtId> {
        let while_tok = self.advance();
        let cond = self.parse_expr(true)?;
        let cond_span = self.program.expr(cond).span;
        let body = self.parse_block("`while` loop")?;
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(cond_span);
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Repeat {
                label,
                kind: RepeatKind::While(cond),
                body,
            },
            span: while_tok.span.merge(end_span),
        }))
    }

    fn parse_run(&mut self) -> Option<StmtId> {
        let run_tok = self.advance();
        if matches!(self.current().kind, TokenKind::Ident("exec")) {
            self.advance();
            let args = self.parse_expr(false)?;
            let mut end_span = self.program.expr(args).span;
            let guard = match self.parse_optional_guard()? {
                Ok(g) => g,
                Err(()) => return None,
            };
            if let Some(
                Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. },
            ) = &guard
            {
                end_span = *span;
            }
            if !matches!(guard, Some(Guard::Block { .. }))
                && !self.expect_line_end("`run exec` statement")
            {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::RunExec { args, guard },
                span: run_tok.span.merge(end_span),
            }));
        }

        let command = self.parse_expr(false)?;
        let mut end_span = self.program.expr(command).span;
        let target = if self.at(TokenKind::Arrow) {
            self.advance();
            let (name, span) = self.expect_bracketed_ident("`run` target")?;
            end_span = span;
            Some((name, span))
        } else {
            None
        };
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        if let Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) =
            &guard
        {
            end_span = *span;
        }
        if !matches!(guard, Some(Guard::Block { .. })) && !self.expect_line_end("`run` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Run {
                command,
                target,
                guard,
            },
            span: run_tok.span.merge(end_span),
        }))
    }

    fn parse_env(&mut self) -> Option<StmtId> {
        let env_tok = self.advance();
        let name = self.parse_expr(false)?;
        if self.at(TokenKind::Or) {
            self.advance();
            let default_val = self.parse_expr(false)?;
            if !self.at_target_sep() {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P035",
                    "Expected `into` or `->` After Fallback in `env` Statement",
                    "Environment variable default syntax is `env <name> or <default> -> [target]` (or `into [target]`).",
                    "Write `env \"EDITOR\" or \"nvim\" -> [editor]`.",
                    t.span,
                ));
                return None;
            }
            self.advance();
            let (target, target_span) = self.expect_var_target("`env` target")?;
            if !self.expect_line_end("`env` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Env {
                    name,
                    target,
                    target_span,
                    default_val: Some(default_val),
                    guard: None,
                },
                span: env_tok.span.merge(target_span),
            }));
        }
        if !self.at_target_sep() {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P035",
                "Expected `into` or `->` in `env` Statement",
                "Environment variable syntax is `env <name> -> [target] or ...` (or `into [target]`).",
                "Write `env \"HOME\" -> [home_dir] or stop \"HOME is unset\"`.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let (target, target_span) = self.expect_var_target("`env` target")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) => {
                *span
            }
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. })) && !self.expect_line_end("`env` statement")
        {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Env {
                name,
                target,
                target_span,
                default_val: None,
                guard,
            },
            span: env_tok.span.merge(end_span),
        }))
    }

    fn expect_read_mode(&mut self, op_name: &str) -> Option<ReadMode> {
        let tok = self.current();
        match tok.kind {
            TokenKind::Ident("text") => {
                self.advance();
                Some(ReadMode::Text)
            }
            TokenKind::Ident("lines") => {
                self.advance();
                Some(ReadMode::Lines)
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P026",
                    format!("Expected `text` or `lines` After `{op_name}`"),
                    format!("`{op_name}` requires specifying `text` or `lines`."),
                    format!("Write `{op_name} text from ...` or `{op_name} lines from ...`."),
                    tok.span,
                ));
                None
            }
        }
    }

    fn parse_read(&mut self) -> Option<StmtId> {
        let read_tok = self.advance();
        let mode = self.expect_read_mode("read")?;
        if !matches!(self.current().kind, TokenKind::Ident("from")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P027",
                "Expected `from` in `read` Statement",
                "File read syntax is `read text|lines from <path> into [target] or ...`.",
                "Add `from <path>` after `read text` or `read lines`.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let path = self.parse_expr(false)?;
        if !self.at_target_sep() {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P028",
                "Expected `into` or `->` in `read` Statement",
                "File read syntax is `read text|lines from <path> -> [target] or ...` (or `into [target]`).",
                "Add `-> [variable]` or `into [variable]` after the file path.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let (target, target_span) = self.expect_var_target("`read` target")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) => {
                *span
            }
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. })) && !self.expect_line_end("`read` statement")
        {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Read {
                mode,
                path,
                target,
                target_span,
                guard,
            },
            span: read_tok.span.merge(end_span),
        }))
    }

    fn parse_write(&mut self, append: bool) -> Option<StmtId> {
        let op_tok = self.advance();
        let op_name = if append { "append" } else { "write" };
        let content = self.parse_expr(false)?;
        if !self.at(TokenKind::To) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P029",
                format!("Expected `to` in `{op_name}` Statement"),
                format!("File {op_name} syntax is `{op_name} <text> to <path> or ...`."),
                format!("Add `to \"path\"` after the content in `{op_name}`."),
                t.span,
            ));
            return None;
        }
        self.advance();

        let path = self.parse_expr(false)?;
        let mut end_span = self.program.expr(path).span;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        if let Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) =
            &guard
        {
            end_span = *span;
        }
        if !matches!(guard, Some(Guard::Block { .. }))
            && !self.expect_line_end(&format!("`{op_name}` statement"))
        {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Write {
                content,
                path,
                append,
                guard,
            },
            span: op_tok.span.merge(end_span),
        }))
    }

    fn parse_capture(&mut self) -> Option<StmtId> {
        let cap_tok = self.advance();
        if matches!(self.current().kind, TokenKind::Ident("exec")) {
            self.advance();
            let args = self.parse_expr(false)?;
            if !self.at_target_sep() {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P031",
                    "Expected `into` or `->` in `capture exec` Statement",
                    "Capture exec syntax is `capture exec [\"cmd\", ...] -> [target] or ...` (or `into [target]`).",
                    "Add `-> [variable]` or `into [variable]` after the argument list.",
                    t.span,
                ));
                return None;
            }
            self.advance();

            let (target, target_span) = self.expect_var_target("`capture exec` target")?;
            let guard = match self.parse_optional_guard()? {
                Ok(g) => g,
                Err(()) => return None,
            };
            let end_span = match &guard {
                Some(
                    Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. },
                ) => *span,
                None => target_span,
            };
            if !matches!(guard, Some(Guard::Block { .. }))
                && !self.expect_line_end("`capture exec` statement")
            {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::CaptureExec {
                    args,
                    target,
                    target_span,
                    guard,
                },
                span: cap_tok.span.merge(end_span),
            }));
        }

        let mode = self.expect_read_mode("capture")?;
        if !matches!(self.current().kind, TokenKind::Ident("from")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P030",
                "Expected `from` in `capture` Statement",
                "Capture syntax is `capture text|lines from <cmd> into [target] or ...`.",
                "Add `from <command>` after `capture text` or `capture lines`.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let command = self.parse_expr(false)?;
        if !self.at_target_sep() {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P031",
                "Expected `into` or `->` in `capture` Statement",
                "Capture syntax is `capture text|lines from <cmd> -> [target] or ...` (or `into [target]`).",
                "Add `-> [variable]` or `into [variable]` after the command.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let (target, target_span) = self.expect_var_target("`capture` target")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) => {
                *span
            }
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. }))
            && !self.expect_line_end("`capture` statement")
        {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Capture {
                mode,
                command,
                target,
                target_span,
                guard,
            },
            span: cap_tok.span.merge(end_span),
        }))
    }

    fn parse_arg(&mut self) -> Option<StmtId> {
        let arg_tok = self.advance();
        let index = self.parse_expr(false)?;
        if self.at(TokenKind::Or) {
            self.advance();
            let default_val = self.parse_expr(false)?;
            if !self.at_target_sep() {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P032",
                    "Expected `into` or `->` After Fallback in `arg` Statement",
                    "CLI argument default syntax is `arg <index> or <default> -> [target]` (or `into [target]`).",
                    "Write `arg 1 or \"default\" -> [mode]`.",
                    t.span,
                ));
                return None;
            }
            self.advance();
            let (target, target_span) = self.expect_var_target("`arg` target")?;
            if !self.expect_line_end("`arg` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Arg {
                    index,
                    target,
                    target_span,
                    default_val: Some(default_val),
                    guard: None,
                },
                span: arg_tok.span.merge(target_span),
            }));
        }
        if !self.at_target_sep() {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P032",
                "Expected `into` or `->` in `arg` Statement",
                "CLI argument syntax is `arg <index> -> [target] or ...` or `arg <index> or <default> -> [target]`.",
                "Write `arg 1 -> [input] or stop \"Usage: ...\"`.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let (target, target_span) = self.expect_var_target("`arg` target")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) => {
                *span
            }
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. })) && !self.expect_line_end("`arg` statement")
        {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Arg {
                index,
                target,
                target_span,
                default_val: None,
                guard,
            },
            span: arg_tok.span.merge(end_span),
        }))
    }

    fn parse_map_set(&mut self) -> Option<StmtId> {
        let set_tok = self.advance();
        let (map, map_span) = self.expect_var_target("`set` target map")?;
        if !self.at(TokenKind::LBracket) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P037",
                "Expected `[key]` After Map Name",
                "Map insertion syntax is `set <map>[\"key\"] = <value>`.",
                format!("Write `set {map}[\"key\"] = <value>`."),
                t.span,
            ));
            return None;
        }
        self.advance();
        let key = self.parse_expr(true)?;
        if !self.at(TokenKind::RBracket) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P004",
                "Unclosed Key Bracket",
                "Expected closing `]` after map key expression.",
                "Add `]` after the map key.",
                t.span,
            ));
            return None;
        }
        self.advance();
        if !self.at(TokenKind::Eq) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P038",
                "Expected `=` in `set` Statement",
                "Map assignment syntax is `set <map>[<key>] = <value>`.",
                "Add `= <value>` after `[<key>]`.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let value = self.parse_expr(true)?;
        let end_span = self.program.expr(value).span;
        if !self.expect_line_end("`set` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::MapSet {
                map,
                map_span,
                key,
                value,
            },
            span: set_tok.span.merge(end_span),
        }))
    }

    fn parse_map_get(&mut self) -> Option<StmtId> {
        let get_tok = self.advance();
        if matches!(
            self.current().kind,
            TokenKind::Number(_) | TokenKind::Str(_)
        ) && matches!(self.peek(1).kind, TokenKind::Ident("from"))
        {
            let bad_tok = self.advance();
            self.advance(); // `from`
            let sample_src = if let TokenKind::LBracket = self.current().kind {
                if let TokenKind::Ident(v) = self.peek(1).kind {
                    v
                } else {
                    "cols"
                }
            } else if let TokenKind::Ident(v) = self.current().kind {
                v
            } else {
                "cols"
            };
            let idx_ex = match bad_tok.kind {
                TokenKind::Number(n) => n.to_string(),
                TokenKind::Str(s) => format!("\"{s}\""),
                _ => "1".to_string(),
            };
            self.diags.push(Diagnostic::error(
                "P037",
                "Expected Source Container Before Key/Index in `get`",
                "Chant places the container before the key/index (`get [container][key]`), not `get <key> from <container>`.",
                format!("Write `get [{sample_src}][{idx_ex}] -> [val] or skip`."),
                get_tok.span.merge(bad_tok.span),
            ));
            return None;
        }
        let (map, map_span, key) = self.parse_get_container_and_key()?;

        if self.at(TokenKind::Or) {
            self.advance();
            let default_val = self.parse_expr(false)?;
            if !self.at_target_sep() {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P039",
                    "Expected `into` or `->` After Default Value in `get`",
                    "Lookup default syntax is `get <container>[<key>] or <default> -> [target]` (or `into [target]`).",
                    "Add `-> [variable]` or `into [variable]` after the default value.",
                    t.span,
                ));
                return None;
            }
            self.advance();
            let (target, target_span) = self.expect_var_target("`get` target")?;
            if !self.expect_line_end("`get` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::MapGet {
                    map,
                    map_span,
                    key,
                    target,
                    target_span,
                    default_val: Some(default_val),
                    guard: None,
                },
                span: get_tok.span.merge(target_span),
            }));
        }

        if !self.at_target_sep() {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P039",
                "Expected `or <default>`, `->`, or `into [target]` in `get`",
                "Lookup syntax is `get <container>[<key>] or <default> -> [target]` or `get <container>[<key>] -> [target] or <guard>`.",
                "Provide a default fallback or `-> [target] or stop/skip`.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let (target, target_span) = self.expect_var_target("`get` target")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) => {
                *span
            }
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. })) && !self.expect_line_end("`get` statement")
        {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::MapGet {
                map,
                map_span,
                key,
                target,
                target_span,
                default_val: None,
                guard,
            },
            span: get_tok.span.merge(end_span),
        }))
    }

    fn parse_get_container_and_key(&mut self) -> Option<(&'src str, Span, ExprId)> {
        let (map, map_span) = self.expect_var_target("`get` source map or list")?;
        if !self.at(TokenKind::LBracket) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P037",
                "Expected `[key]` or `[index]` After Variable Name",
                "Lookup syntax is `get <map>[\"key\"] or <default> -> [target]` or `get <list>[idx] -> [target] or <guard>`.",
                format!("Write `get [{map}][1] -> [val] or skip`."),
                t.span,
            ));
            return None;
        }
        self.advance();
        let key = self.parse_expr(true)?;
        if !self.at(TokenKind::RBracket) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P004",
                "Unclosed Key Bracket",
                "Expected closing `]` after map key expression.",
                "Add `]` after the map key.",
                t.span,
            ));
            return None;
        }
        self.advance();
        Some((map, map_span, key))
    }

    fn try_parse_decl_op_stmt(
        &mut self,
        target: &'src str,
        target_span: Span,
        start_span: Span,
    ) -> Option<Option<StmtId>> {
        if self.at(TokenKind::Ident("capture"))
            && matches!(self.peek(1).kind, TokenKind::Ident("exec"))
        {
            self.advance();
            self.advance();
            let args = self.parse_expr(false)?;
            let guard = match self.parse_optional_guard()? {
                Ok(g) => g,
                Err(()) => return None,
            };
            let end_span = match &guard {
                Some(
                    Guard::Stop { span, .. }
                    | Guard::Skip { span }
                    | Guard::Block { span, .. }
                    | Guard::Expr { span, .. },
                ) => *span,
                None => self.program.expr(args).span,
            };
            if !matches!(guard, Some(Guard::Block { .. }))
                && !self.expect_line_end("`capture exec` declaration")
            {
                return None;
            }
            return Some(Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::CaptureExec {
                    args,
                    target,
                    target_span,
                    guard,
                },
                span: start_span.merge(end_span),
            })));
        }
        if self.at(TokenKind::Ident("get")) {
            self.advance();
            let (map, map_span, key) = self.parse_get_container_and_key()?;
            if self.at(TokenKind::Or) {
                if matches!(
                    self.peek(1).kind,
                    TokenKind::Ident("stop" | "skip") | TokenKind::Colon
                ) {
                    let guard = match self.parse_optional_guard()? {
                        Ok(g) => g,
                        Err(()) => return None,
                    };
                    let end_span = match &guard {
                        Some(
                            Guard::Stop { span, .. }
                            | Guard::Skip { span }
                            | Guard::Block { span, .. }
                            | Guard::Expr { span, .. },
                        ) => *span,
                        None => target_span,
                    };
                    if !matches!(guard, Some(Guard::Block { .. }))
                        && !self.expect_line_end("`get` declaration")
                    {
                        return None;
                    }
                    return Some(Some(self.program.alloc_stmt(Stmt {
                        kind: StmtKind::MapGet {
                            map,
                            map_span,
                            key,
                            target,
                            target_span,
                            default_val: None,
                            guard,
                        },
                        span: start_span.merge(end_span),
                    })));
                }
                self.advance();
                let default_val = self.parse_expr(true)?;
                let end_span = self.program.expr(default_val).span;
                if !self.expect_line_end("`get` declaration") {
                    return None;
                }
                return Some(Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::MapGet {
                        map,
                        map_span,
                        key,
                        target,
                        target_span,
                        default_val: Some(default_val),
                        guard: None,
                    },
                    span: start_span.merge(end_span),
                })));
            }
            if !self.expect_line_end("`get` declaration") {
                return None;
            }
            return Some(Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::MapGet {
                    map,
                    map_span,
                    key,
                    target,
                    target_span,
                    default_val: None,
                    guard: None,
                },
                span: start_span.merge(self.program.expr(key).span),
            })));
        }
        Some(None)
    }

    fn parse_split_stmt(&mut self) -> Option<StmtId> {
        let split_tok = self.advance();
        let text = self.parse_additive()?;
        if !matches!(self.current().kind, TokenKind::Ident("by")) {
            self.diags.push(Diagnostic::error(
                "P033",
                "Expected `by` in `split` Statement",
                "Expected `by` followed by a delimiter after the text to split.",
                "Write `split [text] by \"\\t\" into [c0, c1] or skip`.",
                self.current().span,
            ));
            return None;
        }
        self.advance();
        let sep = self.parse_additive()?;

        if !self.at_target_sep() {
            self.diags.push(Diagnostic::error(
                "P047",
                "Expected `into` or `->` in `split` Statement",
                "Destructuring `split` statement syntax is `split <text> by <sep> -> [v0, v1, ...] or <guard>` (or `into [...]`).",
                "Write `split [line] by \"\\t\" -> [c0, c1] or skip`, or assign a list with `cols: split [line] by \"\\t\"`.",
                self.current().span,
            ));
            return None;
        }
        self.advance();

        if !self.at(TokenKind::LBracket) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P047",
                "Expected `[var1, var2, ...]` After `into` in `split`",
                "Destructuring `split` requires a bracketed list of target variables.",
                "Write `into [c0, c1, c2]`.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let mut targets = Vec::new();
        loop {
            let tok = self.current();
            let TokenKind::Ident(name) = tok.kind else {
                self.diags.push(Diagnostic::error(
                    "P003",
                    "Expected Variable Name in `split` Target List",
                    "Expected an identifier inside `into [...]`.",
                    "Provide comma-separated variable names like `into [c0, c1, c2]`.",
                    tok.span,
                ));
                return None;
            };
            self.advance();
            targets.push((name, tok.span));
            if self.at(TokenKind::Comma) {
                self.advance();
                if self.at(TokenKind::RBracket) {
                    break;
                }
            } else {
                break;
            }
        }

        if !self.at(TokenKind::RBracket) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P004",
                "Unclosed Target List in `split`",
                "Expected closing `]` after destructuring variable list.",
                "Add `]` after the last target variable.",
                t.span,
            ));
            return None;
        }
        let close_tok = self.advance();

        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) => {
                *span
            }
            None => close_tok.span,
        };
        if !matches!(guard, Some(Guard::Block { .. }))
            && !self.expect_line_end("`split` statement")
        {
            return None;
        }

        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::SplitDestruct {
                text,
                sep,
                targets,
                guard,
            },
            span: split_tok.span.merge(end_span),
        }))
    }

    fn parse_extract(&mut self) -> Option<StmtId> {
        let ext_tok = self.advance();
        let tmpl_tok = self.current();
        let TokenKind::Str(raw_tmpl) = tmpl_tok.kind else {
            self.diags.push(Diagnostic::error(
                "P040",
                "Expected Template String After `extract`",
                "Extract syntax is `extract \"key={val}\" from [line] into [fields] or ...`.",
                "Provide a double-quoted template literal containing `{placeholder}` fields.",
                tmpl_tok.span,
            ));
            return None;
        };
        self.advance();

        let (literals, keys) = match parse_extract_template(raw_tmpl, tmpl_tok.span) {
            Ok(parsed) => parsed,
            Err(diag) => {
                self.diags.push(diag);
                return None;
            }
        };

        if !matches!(self.current().kind, TokenKind::Ident("from")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P042",
                "Expected `from` in `extract` Statement",
                "Extract syntax is `extract \"<template>\" from <text> into [map] or ...`.",
                "Add `from [line]` after the pattern template.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let source = self.parse_expr(false)?;
        if !self.at_target_sep() {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P043",
                "Expected `into` or `->` in `extract` Statement",
                "Extract syntax is `extract \"<template>\" from <text> -> [map] or ...` (or `into [map]`).",
                "Add `-> [fields]` or `into [fields]` after the source text expression.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let (target, target_span) = self.expect_var_target("`extract` target map")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. } | Guard::Expr { span, .. }) => {
                *span
            }
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. }))
            && !self.expect_line_end("`extract` statement")
        {
            return None;
        }

        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Extract {
                template: raw_tmpl,
                template_span: tmpl_tok.span,
                literals,
                keys,
                source,
                target,
                target_span,
                guard,
            },
            span: ext_tok.span.merge(end_span),
        }))
    }

    fn try_parse_decl_type_eq(&mut self) -> Option<(TypeSpec<'src>, Span)> {
        let is_type_kw = matches!(self.current().kind, TokenKind::NumberKw)
            || (self.at(TokenKind::LParen) && self.peek(1).kind == TokenKind::RParen)
            || matches!(
                self.current().kind,
                TokenKind::Ident(s)
                    if matches!(s, "TEXT" | "NUMBER" | "FLAG" | "LIST" | "MAP" | "SLICE" | "UNIT")
            )
            || (matches!(self.current().kind, TokenKind::Ident(_))
                && self.peek(1).kind == TokenKind::Eq);
        if !is_type_kw {
            return None;
        }
        let saved_pos = self.pos;
        let saved_diags = self.diags.len();
        if let Some((ty, span)) = self.parse_type_annotation() {
            if self.at(TokenKind::Eq) {
                self.advance();
                return Some((ty, span));
            }
        }
        self.pos = saved_pos;
        self.diags.truncate(saved_diags);
        None
    }

    fn parse_scalar_type_spec(&mut self) -> Option<(crate::ast::ScalarTypeSpec<'src>, Span)> {
        let tok = self.current();
        match tok.kind {
            TokenKind::LParen if self.peek(1).kind == TokenKind::RParen => {
                self.advance();
                let close = self.advance();
                Some((
                    crate::ast::ScalarTypeSpec::Known(Type::Unit),
                    tok.span.merge(close.span),
                ))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("UNIT") => {
                self.advance();
                Some((crate::ast::ScalarTypeSpec::Known(Type::Unit), tok.span))
            }
            TokenKind::NumberKw => {
                self.advance();
                Some((crate::ast::ScalarTypeSpec::Known(Type::Number), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("NUMBER") => {
                self.advance();
                Some((crate::ast::ScalarTypeSpec::Known(Type::Number), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("TEXT") => {
                self.advance();
                Some((crate::ast::ScalarTypeSpec::Known(Type::Text), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("SLICE") => {
                self.advance();
                Some((crate::ast::ScalarTypeSpec::Known(Type::Slice), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("FLAG") => {
                self.advance();
                Some((crate::ast::ScalarTypeSpec::Known(Type::Flag), tok.span))
            }
            TokenKind::Ident(name) => {
                self.advance();
                if self.at(TokenKind::Dot) {
                    if let TokenKind::Ident(ty_name) = self.peek(1).kind {
                        self.advance(); // `.`
                        let ty_tok = self.advance();
                        return Some((
                            crate::ast::ScalarTypeSpec::Namespaced(name, ty_name),
                            tok.span.merge(ty_tok.span),
                        ));
                    }
                }
                Some((crate::ast::ScalarTypeSpec::Named(name), tok.span))
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P042",
                    "Invalid Type Inside `Result<T, E>`",
                    "Expected `TEXT`, `NUMBER`, `FLAG`, `SLICE`, `()`, or an `enum` name.",
                    "Use a scalar, slice, unit, or enum type inside `Result<T, E>`.",
                    tok.span,
                ));
                None
            }
        }
    }

    fn parse_type_annotation(&mut self) -> Option<(TypeSpec<'src>, Span)> {
        let tok = self.current();
        match tok.kind {
            TokenKind::LParen if self.peek(1).kind == TokenKind::RParen => {
                self.advance();
                let close = self.advance();
                Some((TypeSpec::Known(Type::Unit), tok.span.merge(close.span)))
            }
            TokenKind::LParen => {
                self.advance(); // `(`
                let mut elems = Vec::new();
                while !self.at(TokenKind::RParen) && !self.at(TokenKind::Eof) {
                    let (ty, _) = self.parse_type_annotation()?;
                    elems.push(ty);
                    if self.at(TokenKind::Comma) {
                        self.advance();
                        if self.at(TokenKind::RParen) {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P063",
                        "Expected `)` After Tuple Type",
                        "Tuple type annotations must close with `)`.",
                        "Write e.g. `(TEXT, NUMBER)`.",
                        t.span,
                    ));
                    return None;
                }
                let close = self.advance();
                if elems.len() < 2 {
                    self.diags.push(Diagnostic::error(
                        "P063",
                        "Tuple Type Requires At Least 2 Elements",
                        "A tuple type must contain 2 or more element types, e.g. `(TEXT, NUMBER)`.",
                        "Use a plain type without parentheses or add another element type.",
                        tok.span.merge(close.span),
                    ));
                    return None;
                }
                let id = self.program.tuple_type_specs.len() as u32;
                self.program.tuple_type_specs.push(elems);
                Some((TypeSpec::Tuple(id), tok.span.merge(close.span)))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("UNIT") => {
                self.advance();
                Some((TypeSpec::Known(Type::Unit), tok.span))
            }
            TokenKind::NumberKw => {
                self.advance();
                Some((TypeSpec::Known(Type::Number), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("NUMBER") => {
                self.advance();
                Some((TypeSpec::Known(Type::Number), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("TEXT") => {
                self.advance();
                Some((TypeSpec::Known(Type::Text), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("SLICE") => {
                self.advance();
                Some((TypeSpec::Known(Type::Slice), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("FLAG") => {
                self.advance();
                Some((TypeSpec::Known(Type::Flag), tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("LIST") => {
                self.advance();
                if self.at(TokenKind::Lt) {
                    self.advance();
                    let inner_tok = self.current();
                    let elem = match inner_tok.kind {
                        TokenKind::NumberKw => ElemType::Number,
                        TokenKind::Ident(k) if k.eq_ignore_ascii_case("NUMBER") => ElemType::Number,
                        TokenKind::Ident(k) if k.eq_ignore_ascii_case("TEXT") => ElemType::Text,
                        TokenKind::Ident(k) if k.eq_ignore_ascii_case("FLAG") => ElemType::Flag,
                        _ => {
                            self.diags.push(Diagnostic::error(
                                "P042",
                                "Invalid `LIST` Element Type",
                                "Supported `LIST` element types are `TEXT`, `NUMBER`, and `FLAG`.",
                                "Write `LIST<TEXT>`, `LIST<NUMBER>`, or `LIST<FLAG>`.",
                                inner_tok.span,
                            ));
                            return None;
                        }
                    };
                    self.advance();
                    if !self.at(TokenKind::Gt) {
                        let gt = self.current();
                        self.diags.push(Diagnostic::error(
                            "P042",
                            "Expected `>` After `LIST` Element Type",
                            "Expected closing `>` in generic `LIST<...>` type annotation.",
                            "Close the type annotation with `>`.",
                            gt.span,
                        ));
                        return None;
                    }
                    let close_tok = self.advance();
                    Some((
                        TypeSpec::Known(Type::List(Some(elem))),
                        tok.span.merge(close_tok.span),
                    ))
                } else {
                    Some((TypeSpec::Known(Type::List(None)), tok.span))
                }
            }
            TokenKind::Ident(s) if s == "Option" => {
                self.advance();
                if !self.at(TokenKind::Lt) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `<` After `Option`",
                        "`Option` requires one type parameter: `Option<T>`.",
                        "Write e.g. `Option<TEXT>`.",
                        t.span,
                    ));
                    return None;
                }
                self.advance();
                let (inner_spec, _) = self.parse_scalar_type_spec()?;
                if !self.at(TokenKind::Gt) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `>` After `Option<T>`",
                        "Expected closing `>` in `Option<T>`.",
                        "Close the type annotation with `>`.",
                        t.span,
                    ));
                    return None;
                }
                let close_tok = self.advance();
                Some((TypeSpec::Option(inner_spec), tok.span.merge(close_tok.span)))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("Result") => {
                self.advance();
                if !self.at(TokenKind::Lt) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `<` After `Result`",
                        "`Result` requires two type parameters: `Result<T, E>`.",
                        "Write e.g. `Result<TEXT, AppErr>`.",
                        t.span,
                    ));
                    return None;
                }
                self.advance();
                let (ok_spec, _) = self.parse_scalar_type_spec()?;
                if !self.at(TokenKind::Comma) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `,` In `Result<T, E>`",
                        "`Result<T, E>` requires a comma between the `Ok` and `Err` types.",
                        "Write e.g. `Result<TEXT, AppErr>`.",
                        t.span,
                    ));
                    return None;
                }
                self.advance();
                let (err_spec, _) = self.parse_scalar_type_spec()?;
                if !self.at(TokenKind::Gt) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `>` After `Result<T, E>`",
                        "Expected closing `>` in `Result<T, E>`.",
                        "Close the type annotation with `>`.",
                        t.span,
                    ));
                    return None;
                }
                let close_tok = self.advance();
                Some((
                    TypeSpec::Result(ok_spec, err_spec),
                    tok.span.merge(close_tok.span),
                ))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("MAP") => {
                self.advance();
                if !self.at(TokenKind::Lt) {
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `<TEXT, ...>` After `MAP`",
                        "Map type annotations must specify key and value types.",
                        "Write `MAP<TEXT, TEXT>` or `MAP<TEXT, NUMBER>`.",
                        self.current().span,
                    ));
                    return None;
                }
                self.advance();
                let key_tok = self.current();
                if !matches!(key_tok.kind, TokenKind::Ident(k) if k.eq_ignore_ascii_case("TEXT")) {
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Invalid `MAP` Key Type",
                        "Chant maps always use `TEXT` keys.",
                        "Write `MAP<TEXT, TEXT>` or `MAP<TEXT, NUMBER>`.",
                        key_tok.span,
                    ));
                    return None;
                }
                self.advance();
                if !self.at(TokenKind::Comma) {
                    let c = self.current();
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `,` Inside `MAP<TEXT, ...>`",
                        "Expected `,` between `MAP` key and value types.",
                        "Write `MAP<TEXT, TEXT>` or `MAP<TEXT, NUMBER>`.",
                        c.span,
                    ));
                    return None;
                }
                self.advance();
                let val_tok = self.current();
                let map_ty = match val_tok.kind {
                    TokenKind::Ident(k) if k.eq_ignore_ascii_case("TEXT") => Type::MapText,
                    TokenKind::NumberKw => Type::MapNumber,
                    TokenKind::Ident(k) if k.eq_ignore_ascii_case("NUMBER") => Type::MapNumber,
                    _ => {
                        self.diags.push(Diagnostic::error(
                            "P042",
                            "Invalid `MAP` Value Type",
                            "Chant maps only support `TEXT` or `NUMBER` values.",
                            "Write `MAP<TEXT, TEXT>` or `MAP<TEXT, NUMBER>`.",
                            val_tok.span,
                        ));
                        return None;
                    }
                };
                self.advance();
                if !self.at(TokenKind::Gt) {
                    let gt = self.current();
                    self.diags.push(Diagnostic::error(
                        "P042",
                        "Expected `>` After `MAP` Value Type",
                        "Expected closing `>` in `MAP<TEXT, ...>` type annotation.",
                        "Close the type annotation with `>`.",
                        gt.span,
                    ));
                    return None;
                }
                let close_tok = self.advance();
                Some((TypeSpec::Known(map_ty), tok.span.merge(close_tok.span)))
            }
            TokenKind::Ident("null" | "nil") => {
                let t = self.advance();
                let kw = match t.kind {
                    TokenKind::Ident(s) => s,
                    _ => "null",
                };
                self.diags.push(Diagnostic::error(
                    "P061",
                    format!("Chant Has No `{kw}`"),
                    format!("Chant forbids implicit `{kw}` values to prevent null-pointer bugs."),
                    "Use an explicit value, `()` for unit, or `Option<T>` (`Some(val)` / `None`) when supported.",
                    t.span,
                ));
                None
            }
            TokenKind::Ident(name) => {
                self.advance();
                if self.at(TokenKind::Dot) {
                    if let TokenKind::Ident(ty_name) = self.peek(1).kind {
                        self.advance(); // `.`
                        let ty_tok = self.advance();
                        return Some((
                            TypeSpec::Namespaced(name, ty_name),
                            tok.span.merge(ty_tok.span),
                        ));
                    }
                }
                Some((TypeSpec::Named(name), tok.span))
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P042",
                    "Expected Chant Type Annotation",
                    "Expected a valid Chant type (`TEXT`, `NUMBER`, `FLAG`, `LIST<...>`, `MAP<TEXT, ...>`, or an enum name).",
                    "Use `TEXT`, `NUMBER`, `FLAG`, `LIST<TEXT>`, `MAP<TEXT, NUMBER>`, or an enum name.",
                    tok.span,
                ));
                None
            }
        }
    }

    fn parse_arg_list(&mut self, context: &str) -> Option<(Vec<ExprId>, Span)> {
        let (args, _names, close) = self.parse_arg_list_named(context)?;
        Some((args, close))
    }

    fn parse_arg_list_named(
        &mut self,
        context: &str,
    ) -> Option<(Vec<ExprId>, Vec<Option<(&'src str, Span)>>, Span)> {
        self.advance(); // consume `(`
        let mut args = Vec::new();
        let mut names = Vec::new();
        if !self.at(TokenKind::RParen) {
            loop {
                while matches!(
                    self.current().kind,
                    TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                ) {
                    self.advance();
                }
                if self.at(TokenKind::RParen) {
                    break;
                }
                let arg_name = if let TokenKind::Ident(n) = self.current().kind {
                    if self.peek(1).kind == TokenKind::Colon {
                        let tok = self.advance();
                        self.advance(); // consume `:`
                        Some((n, tok.span))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let mut_tok = if self.at(TokenKind::Mut) {
                    Some(self.advance().span)
                } else {
                    None
                };
                let expr = self.parse_expr(true)?;
                let expr = if let Some(mspan) = mut_tok {
                    let espan = self.program.expr(expr).span;
                    self.program.alloc_expr(Expr {
                        kind: ExprKind::MutRef(expr),
                        span: mspan.merge(espan),
                    })
                } else {
                    expr
                };
                args.push(expr);
                names.push(arg_name);
                if self.at(TokenKind::Comma) {
                    self.advance();
                    while matches!(
                        self.current().kind,
                        TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                    ) {
                        self.advance();
                    }
                    if self.at(TokenKind::RParen) {
                        break;
                    }
                } else {
                    while matches!(
                        self.current().kind,
                        TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                    ) {
                        self.advance();
                    }
                    break;
                }
            }
        }
        if !self.at(TokenKind::RParen) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P035",
                "Expected Closing `)`",
                format!("Expected `)` to close arguments in {context}."),
                "Separate arguments with `,` and end with `)`.",
                t.span,
            ));
            return None;
        }
        let close = self.advance();
        Some((args, names, close.span))
    }

    fn parse_record_init(
        &mut self,
        namespace: Option<&'src str>,
        name: &'src str,
        name_span: Span,
    ) -> Option<ExprId> {
        self.advance(); // consume `(`
        let mut fields = Vec::new();
        if !self.at(TokenKind::RParen) {
            loop {
                let f_tok = self.current();
                let TokenKind::Ident(fname) = f_tok.kind else {
                    self.diags.push(Diagnostic::error(
                        "P062",
                        "Expected Field Name in Record Literal",
                        format!("Record `{name}(...)` expects `field: value` arguments."),
                        format!("Write `{name}(field: value)`."),
                        f_tok.span,
                    ));
                    return None;
                };
                self.advance();
                if !self.at(TokenKind::Colon) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P062",
                        "Expected `:` After Field Name",
                        format!("Expected `:` after `{fname}` in `{name}(...)`."),
                        format!("Write `{fname}: <value>`."),
                        t.span,
                    ));
                    return None;
                }
                self.advance();
                let val = self.parse_expr(true)?;
                fields.push((fname, f_tok.span, val));
                if self.at(TokenKind::Comma) {
                    self.advance();
                    while matches!(
                        self.current().kind,
                        TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                    ) {
                        self.advance();
                    }
                    if self.at(TokenKind::RParen) {
                        break;
                    }
                } else {
                    while matches!(
                        self.current().kind,
                        TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                    ) {
                        self.advance();
                    }
                    break;
                }
            }
        }
        if !self.at(TokenKind::RParen) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P035",
                "Expected Closing `)`",
                format!("Expected `)` to close `{name}(...)` record literal."),
                "Separate fields with `,` and end with `)`.",
                t.span,
            ));
            return None;
        }
        let close = self.advance();
        Some(self.program.alloc_expr(Expr {
            kind: ExprKind::RecordInit {
                namespace,
                name,
                name_span,
                fields,
            },
            span: name_span.merge(close.span),
        }))
    }

    fn parse_attributed_item(&mut self) -> Option<StmtId> {
        let mut attrs = crate::ast::TaskAttrs::default();
        let mut derive_flags = crate::ast::DeriveFlags::default();
        let mut has_derive = false;
        let mut has_layout_attr = false;
        let mut first_span = self.current().span;
        while self.at(TokenKind::HashBracket) {
            let hb_tok = self.advance();
            let name_tok = self.current();
            match name_tok.kind {
                TokenKind::Ident("inline") => {
                    self.advance();
                    if self.at(TokenKind::LParen) {
                        self.advance();
                        let mode_tok = self.current();
                        match mode_tok.kind {
                            TokenKind::Ident("always") => {
                                self.advance();
                                attrs.inline = crate::ast::InlineAttr::Always;
                            }
                            TokenKind::Ident("never") => {
                                self.advance();
                                attrs.inline = crate::ast::InlineAttr::Never;
                            }
                            _ => {
                                self.diags.push(Diagnostic::error(
                                    "P059",
                                    "Invalid `#[inline(...)]` Mode",
                                    "Expected `always` or `never` inside `#[inline(...)]`.",
                                    "Use `#[inline]`, `#[inline(always)]`, or `#[inline(never)]`.",
                                    mode_tok.span,
                                ));
                                return None;
                            }
                        }
                        if !self.at(TokenKind::RParen) {
                            let t = self.current();
                            self.diags.push(Diagnostic::error(
                                "P059",
                                "Expected `)` After Inline Mode",
                                "Expected closing `)` in `#[inline(...)]`.",
                                "Close with `)`.",
                                t.span,
                            ));
                            return None;
                        }
                        self.advance();
                    } else {
                        attrs.inline = crate::ast::InlineAttr::Default;
                    }
                }
                TokenKind::Ident("cold") => {
                    self.advance();
                    attrs.cold = true;
                }
                TokenKind::Ident("must_close") => {
                    self.advance();
                    attrs.must_close = true;
                }
                TokenKind::Ident("move_only") => {
                    self.advance();
                    attrs.move_only = true;
                }
                TokenKind::Ident("derive") => {
                    self.advance();
                    has_derive = true;
                    if !self.at(TokenKind::LParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P059",
                            "Expected `(` After `#[derive`",
                            "Expected `#[derive(Debug, Eq, Clone)]`.",
                            "List one or more built-in traits: `Debug`, `Eq`, `Clone`.",
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                    loop {
                        let tr_tok = self.current();
                        let TokenKind::Ident(tr_name) = tr_tok.kind else {
                            self.diags.push(Diagnostic::error(
                                "P059",
                                "Invalid `#[derive(...)]` Trait",
                                "Expected a built-in trait name (`Debug`, `Eq`, or `Clone`).",
                                "Use only supported built-in derives: `Debug`, `Eq`, `Clone`.",
                                tr_tok.span,
                            ));
                            return None;
                        };
                        self.advance();
                        match tr_name {
                            "Debug" => derive_flags.debug = true,
                            "Eq" => derive_flags.eq = true,
                            "Clone" => derive_flags.clone = true,
                            other => {
                                self.diags.push(Diagnostic::error(
                                    "P059",
                                    "Unsupported `#[derive(...)]` Trait",
                                    format!("Unknown derive trait `{other}`; Chant has no general macro system."),
                                    "Use only the closed built-in derives: `Debug`, `Eq`, `Clone`.",
                                    tr_tok.span,
                                ));
                                return None;
                            }
                        }
                        if self.at(TokenKind::Comma) {
                            self.advance();
                            if self.at(TokenKind::RParen) {
                                break;
                            }
                            continue;
                        }
                        break;
                    }
                    if !self.at(TokenKind::RParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P059",
                            "Expected `)` After `#[derive(...)]`",
                            "Expected closing `)` in `#[derive(...)]`.",
                            "Close the derive list with `)`.",
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                }
                TokenKind::Ident("allow") => {
                    self.advance();
                    if !self.at(TokenKind::LParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P060",
                            "Expected `(` After `#[allow`",
                            "Expected `#[allow(W001)]` with one or more `W...` lint codes.",
                            "Write e.g. `#[allow(W001)]`.",
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                    loop {
                        let code_tok = self.current();
                        let code_str = match code_tok.kind {
                            TokenKind::Ident(s) => s,
                            TokenKind::Star => "all",
                            _ => {
                                self.diags.push(Diagnostic::error(
                                    "P060",
                                    "Invalid `#[allow(...)]` Lint Code",
                                    "Expected a specific `W...` strict lint code inside `#[allow(...)]`.",
                                    "Specify exact warning codes, e.g. `#[allow(W001, W014)]`.",
                                    code_tok.span,
                                ));
                                return None;
                            }
                        };
                        self.advance();
                        if code_str.eq_ignore_ascii_case("all") {
                            self.diags.push(Diagnostic::error(
                                "P060",
                                "Wildcard `#[allow(all)]` Forbidden",
                                "`#[allow(all)]` is disallowed because it hides safety and quality lints.",
                                "List specific `W...` codes instead, e.g. `#[allow(W001)]`.",
                                code_tok.span,
                            ));
                            return None;
                        }
                        if code_str.starts_with('E') || code_str.starts_with('P') {
                            self.diags.push(Diagnostic::error(
                                "P060",
                                "Hard Errors Cannot Be Suppressed",
                                format!("Hard error `{code_str}` cannot be suppressed with `#[allow(...)]`."),
                                "Fix the underlying error; only `W...` strict lints can be allowed.",
                                code_tok.span,
                            ));
                            return None;
                        }
                        let Some(bit) = crate::ast::parse_allow_warning_bit(code_str) else {
                            self.diags.push(Diagnostic::error(
                                "P060",
                                "Unknown Lint Code in `#[allow(...)]`",
                                format!("`{code_str}` is not a recognized `W001`..`W030` lint code."),
                                "Use a valid lint code such as `W001` or `W014`.",
                                code_tok.span,
                            ));
                            return None;
                        };
                        attrs.allow_mask |= 1u32 << bit;
                        if self.at(TokenKind::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    if !self.at(TokenKind::RParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P060",
                            "Expected `)` After `#[allow(...)]`",
                            "Expected closing `)` in `#[allow(...)]`.",
                            "Close with `)`.",
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                }
                TokenKind::Ident("align") => {
                    self.advance();
                    has_layout_attr = true;
                    if !self.at(TokenKind::LParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P059",
                            "Expected `(N)` After `#[align`",
                            "Expected `#[align(N)]` with a power-of-two integer.",
                            "Write `#[align(64)]`.",
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                    let num_tok = self.current();
                    let TokenKind::Number(raw) = num_tok.kind else {
                        self.diags.push(Diagnostic::error(
                            "P059",
                            "Invalid `#[align(N)]` Argument",
                            "Expected a positive integer power of two inside `#[align(...)]`.",
                            "Write `#[align(16)]` or `#[align(64)]`.",
                            num_tok.span,
                        ));
                        return None;
                    };
                    self.advance();
                    let val = raw.parse::<f64>().unwrap_or(f64::NAN);
                    if let Err(diag) = crate::ast::validate_align_power_of_two(val, num_tok.span) {
                        self.diags.push(diag);
                        return None;
                    }
                    if !self.at(TokenKind::RParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P059",
                            "Expected `)` After Alignment",
                            "Expected closing `)` in `#[align(N)]`.",
                            "Close with `)`.",
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                }
                TokenKind::Ident("packed") => {
                    self.advance();
                    has_layout_attr = true;
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        "P059",
                        "Unknown Attribute",
                        "Supported attributes are `#[inline]`, `#[inline(always)]`, `#[inline(never)]`, `#[cold]`, `#[align(N)]`, and `#[packed]`.",
                        "Use a supported attribute before `task`.",
                        hb_tok.span.merge(name_tok.span),
                    ));
                    return None;
                }
            }
            if !self.at(TokenKind::RBracket) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P059",
                    "Expected `]` After Attribute",
                    "Attribute must end with `]`.",
                    "Close the attribute with `]`.",
                    t.span,
                ));
                return None;
            }
            self.advance();
            let _ = self.expect_line_end("attribute");
            self.skip_newlines();
            first_span = hb_tok.span;
        }
        if has_layout_attr {
            self.diags.push(Diagnostic::error(
                "P059",
                "Layout Attribute Requires `struct`",
                "`#[align(N)]` and `#[packed]` are memory-layout attributes for `struct` definitions.",
                "Remove layout attributes from `task` declarations.",
                first_span,
            ));
            return None;
        }
        let is_pub = if matches!(self.current().kind, TokenKind::Ident("pub")) {
            self.advance();
            true
        } else {
            false
        };
        if has_derive {
            if matches!(self.current().kind, TokenKind::Ident("enum")) {
                return self.parse_enum(derive_flags, is_pub);
            }
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P059",
                "Expected `enum` After `#[derive(...)]`",
                "`#[derive(Debug, Eq, Clone)]` currently applies to `enum` declarations.",
                "Place `#[derive(...)]` immediately above `enum <Name>:`.",
                t.span,
            ));
            return None;
        }
        if matches!(self.current().kind, TokenKind::Ident("task")) {
            self.parse_task(attrs, is_pub)
        } else {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P059",
                "Expected `task` After Attribute",
                "Function attributes must precede a `task` declaration.",
                "Place `#[inline]` or `#[cold]` immediately above `task <name>:`.",
                t.span,
            ));
            None
        }
    }

    fn parse_task(&mut self, attrs: crate::ast::TaskAttrs, is_pub: bool) -> Option<StmtId> {
        let task_tok = self.advance();
        let name_tok = self.current();
        let Some(name) = token_as_task_name(name_tok.kind) else {
            self.diags.push(Diagnostic::error(
                "P033",
                "Expected Task Name After `task`",
                "Task definitions use `task <name>:` or `task <name>(param is TYPE) -> TYPE:`.",
                "Write `task greet:`.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();

        let mut generics = Vec::new();
        if self.at(TokenKind::Lt) {
            self.advance();
            while !self.at(TokenKind::Gt) && !self.at(TokenKind::Eof) && !self.at(TokenKind::Newline) {
                let g_tok = self.current();
                let TokenKind::Ident(g_name) = g_tok.kind else {
                    self.diags.push(Diagnostic::error(
                        "P033",
                        "Expected Generic Type Parameter Name",
                        "Generic parameters use `<T>` or `<R: Contract>`.",
                        "Write e.g. `task id<T>(x: T) -> T:`.",
                        g_tok.span,
                    ));
                    return None;
                };
                self.advance();
                let contract = if self.at(TokenKind::Colon) {
                    self.advance();
                    let c_tok = self.current();
                    let TokenKind::Ident(c_name) = c_tok.kind else {
                        self.diags.push(Diagnostic::error(
                            "P033",
                            "Expected Contract Name After `:`",
                            "Generic contract bounds use `<T: ContractName>`.",
                            "Write e.g. `<R: Reader>`.",
                            c_tok.span,
                        ));
                        return None;
                    };
                    self.advance();
                    Some((c_name, c_tok.span))
                } else {
                    None
                };
                generics.push(crate::ast::GenericParam {
                    name: g_name,
                    name_span: g_tok.span,
                    contract,
                });
                if self.at(TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            if !self.at(TokenKind::Gt) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P033",
                    "Expected `>` After Generic Parameters",
                    "Close generic parameter list with `>`.",
                    "Write `>`.",
                    t.span,
                ));
                return None;
            }
            self.advance();
        }

        let mut params = Vec::new();
        if self.at(TokenKind::LParen) {
            self.advance();
            while matches!(
                self.current().kind,
                TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
            ) {
                self.advance();
            }
            if !self.at(TokenKind::RParen) {
                loop {
                    while matches!(
                        self.current().kind,
                        TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                    ) {
                        self.advance();
                    }
                    if self.at(TokenKind::RParen) {
                        break;
                    }
                    let is_mut = if self.at(TokenKind::Mut) {
                        self.advance();
                        true
                    } else {
                        false
                    };
                    let p_tok = self.current();
                    let p_name = match p_tok.kind {
                        TokenKind::Ident(s) => {
                            self.advance();
                            s
                        }
                        _ => {
                            self.diags.push(Diagnostic::error(
                                "P033",
                                "Expected Parameter Name in `task`",
                                "Task parameters must be written as `<name> is <TYPE>`.",
                                "Write `task add(a is NUMBER, b is NUMBER) -> NUMBER:`.",
                                p_tok.span,
                            ));
                            return None;
                        }
                    };
                    if !self.at(TokenKind::Is) && !self.at(TokenKind::Colon) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P033",
                            "Expected `is` or `:` Before Parameter Type",
                            format!("Parameter `{p_name}` must specify its locked type using `is <TYPE>` or `: <TYPE>`."),
                            format!("Write `{p_name}: TEXT` or `{p_name} is TEXT`."),
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                    let (ty, ty_span) = self.parse_type_annotation()?;
                    let default = if self.at(TokenKind::Eq) {
                        self.advance();
                        Some(self.parse_expr(true)?)
                    } else {
                        None
                    };
                    params.push(TaskParam {
                        name: p_name,
                        name_span: p_tok.span,
                        ty,
                        ty_span,
                        is_mut,
                        default,
                    });
                    if self.at(TokenKind::Comma) {
                        self.advance();
                        while matches!(
                            self.current().kind,
                            TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                        ) {
                            self.advance();
                        }
                        if self.at(TokenKind::RParen) {
                            break;
                        }
                    } else {
                        while matches!(
                            self.current().kind,
                            TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                        ) {
                            self.advance();
                        }
                        break;
                    }
                }
            }
            if !self.at(TokenKind::RParen) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P033",
                    "Expected `)` After Task Parameters",
                    "Expected closing `)` after parameter list.",
                    "Close the task parameter list with `)`.",
                    t.span,
                ));
                return None;
            }
            self.advance();
        }

        let (return_ty, return_span) = if self.at(TokenKind::Arrow) {
            self.advance();
            let (ty, sp) = self.parse_type_annotation()?;
            (Some(ty), Some(sp))
        } else {
            (None, None)
        };

        let body = self.parse_block("`task` definition")?;
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .or(return_span)
            .unwrap_or(name_tok.span);
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Task {
                attrs,
                is_pub,
                name,
                name_span: name_tok.span,
                generics,
                params,
                return_ty,
                return_span,
                body,
            },
            span: task_tok.span.merge(end_span),
        }))
    }

    fn parse_do(&mut self) -> Option<StmtId> {
        let do_tok = self.advance();
        let (namespace, name, name_tok_span) = self.parse_call_target("`do`")?;
        if self.at(TokenKind::LParen) {
            let (args, end_span) = self.parse_arg_list("`do` statement")?;
            if !self.expect_line_end("`do` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Call {
                    namespace,
                    name,
                    name_span: name_tok_span,
                    args,
                },
                span: do_tok.span.merge(end_span),
            }));
        }
        if !self.expect_line_end("`do` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Do {
                namespace,
                name,
                name_span: name_tok_span,
            },
            span: do_tok.span.merge(name_tok_span),
        }))
    }

    fn parse_call_target(&mut self, ctx: &str) -> Option<(Option<&'src str>, &'src str, Span)> {
        let first_tok = self.current();
        if let TokenKind::Ident(ns) = first_tok.kind {
            if self.peek(1).kind == TokenKind::Dot {
                if let Some(member) = token_as_task_name(self.peek(2).kind) {
                    self.advance();
                    self.advance(); // `.`
                    let member_tok = self.advance();
                    return Some((Some(ns), member, first_tok.span.merge(member_tok.span)));
                }
            }
        }
        let Some(name) = token_as_task_name(first_tok.kind) else {
            self.diags.push(Diagnostic::error(
                "P034",
                format!("Expected Task Name After {ctx}"),
                "Task call syntax is `call <task_name>(...)` or `call <module>.<task_name>(...)`.",
                "Write `call log_msg(\"INFO\", \"Ready\")`.",
                first_tok.span,
            ));
            return None;
        };
        self.advance();
        Some((None, name, first_tok.span))
    }

    fn parse_call_stmt(&mut self) -> Option<StmtId> {
        let call_tok = self.advance();
        let (namespace, name, name_span) = self.parse_call_target("`call`")?;
        let (args, arg_names, mut end_span) = if self.at(TokenKind::LParen) {
            self.parse_arg_list_named("`call` statement")?
        } else {
            (Vec::new(), Vec::new(), name_span)
        };
        let has_named = arg_names.iter().any(|n| n.is_some());
        if self.at(TokenKind::Question) {
            let q_tok = self.advance();
            end_span = q_tok.span;
            if !self.expect_line_end("`call` statement") {
                return None;
            }
            let call_expr = self.program.alloc_expr(Expr {
                kind: ExprKind::Call {
                    namespace,
                    name,
                    name_span,
                    args,
                },
                span: call_tok.span.merge(end_span),
            });
            if has_named {
                self.program.expr_arg_names.insert(call_expr.0, arg_names);
            }
            let try_expr = self.program.alloc_expr(Expr {
                kind: ExprKind::Try(call_expr),
                span: call_tok.span.merge(q_tok.span),
            });
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Decl {
                    mutable: false,
                    is_const: false,
                    is_pub: false,
                    name: "_",
                    name_span: call_tok.span,
                    declared_ty: None,
                    value: Some(try_expr),
                },
                span: call_tok.span.merge(q_tok.span),
            }));
        }
        if !self.expect_line_end("`call` statement") {
            return None;
        }
        let stmt_id = self.program.alloc_stmt(Stmt {
            kind: StmtKind::Call {
                namespace,
                name,
                name_span,
                args,
            },
            span: call_tok.span.merge(end_span),
        });
        if has_named {
            self.program.stmt_arg_names.insert(stmt_id.0, arg_names);
        }
        Some(stmt_id)
    }

    fn parse_test(&mut self) -> Option<StmtId> {
        let test_tok = self.advance();
        let name_tok = self.current();
        let TokenKind::Str(name) = name_tok.kind else {
            self.diags.push(Diagnostic::error(
                "P049",
                "Expected Test Name String After `test`",
                "Test blocks require a quoted name: `test \"description\":`.",
                "Write `test \"computes expected score\":`.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();
        let body = self.parse_block("`test` block")?;
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(name_tok.span);
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Test {
                name,
                name_span: name_tok.span,
                body,
            },
            span: test_tok.span.merge(end_span),
        }))
    }

    fn parse_bench(&mut self) -> Option<StmtId> {
        let bench_tok = self.advance();
        let name_tok = self.current();
        let TokenKind::Str(name) = name_tok.kind else {
            self.diags.push(Diagnostic::error(
                "P054",
                "Expected Benchmark Name String After `bench`",
                "`bench` blocks require a quoted description: `bench \"my_bench\":`.",
                "Write `bench \"description\":` followed by an indented block.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();
        let body = self.parse_block("`bench` block")?;
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(name_tok.span);
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Bench {
                name,
                name_span: name_tok.span,
                body,
            },
            span: bench_tok.span.merge(end_span),
        }))
    }

    fn parse_contract(&mut self) -> Option<StmtId> {
        let c_tok = self.advance();
        let name_tok = self.current();
        let TokenKind::Ident(name) = name_tok.kind else {
            self.diags.push(Diagnostic::error(
                "P056",
                "Expected Contract Name After `contract`",
                "Contract definitions use `contract Reader:`.",
                "Write `contract Reader:` followed by indented method names.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();
        if !self.at(TokenKind::Colon) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P056",
                "Expected `:` After Contract Name",
                format!("Expected `:` after `contract {name}`."),
                format!("Write `contract {name}:`."),
                t.span,
            ));
            return None;
        }
        self.advance();
        if !self.expect_line_end("`contract` header") {
            return None;
        }
        self.skip_newlines();
        if !self.at(TokenKind::Indent) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P056",
                "Expected Indented Methods in `contract`",
                format!("Expected indented required method names inside `contract {name}`."),
                "Indent each required method name by 4 spaces.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let mut methods = Vec::new();
        let mut end_span = name_tok.span;
        loop {
            self.skip_newlines();
            if self.at(TokenKind::Dedent) || self.at(TokenKind::Eof) {
                if self.at(TokenKind::Dedent) {
                    self.advance();
                }
                break;
            }
            if matches!(self.current().kind, TokenKind::Ident("task")) {
                self.advance();
            }
            let m_tok = self.current();
            let TokenKind::Ident(m_name) = m_tok.kind else {
                self.diags.push(Diagnostic::error(
                    "P056",
                    "Expected Method Name in `contract`",
                    "Each line inside `contract` must name a required task/method.",
                    "Write e.g. `read_into`.",
                    m_tok.span,
                ));
                return None;
            };
            self.advance();
            methods.push((m_name, m_tok.span));
            end_span = m_tok.span;
            while !self.at(TokenKind::Newline) && !self.at(TokenKind::Eof) && !self.at(TokenKind::Dedent) {
                self.advance();
            }
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Contract {
                name,
                name_span: name_tok.span,
                methods,
            },
            span: c_tok.span.merge(end_span),
        }))
    }

    fn parse_record(&mut self, is_pub: bool) -> Option<StmtId> {
        let rec_tok = self.advance();
        let name_tok = self.current();
        let TokenKind::Ident(name) = name_tok.kind else {
            self.diags.push(Diagnostic::error(
                "P062",
                "Expected Record Name After `record`",
                "Record definitions require a type name: `record Item:`.",
                "Write `record Item:` followed by indented `field: TYPE` lines.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();
        if !self.at(TokenKind::Colon) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P062",
                "Expected `:` After Record Name",
                format!("Expected `:` at the end of `record {name}` header."),
                format!("Write `record {name}:` followed by indented `field: TYPE` lines."),
                t.span,
            ));
            return None;
        }
        self.advance();
        if !self.expect_line_end("`record` header") {
            return None;
        }
        self.skip_newlines();
        if !self.at(TokenKind::Indent) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P062",
                "Expected Indented Fields Inside `record`",
                format!("`record {name}:` requires an indented block of field declarations."),
                "Indent each `field: TYPE` line by 4 spaces.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let mut fields = Vec::new();
        let mut end_span = name_tok.span;
        loop {
            self.skip_newlines();
            if self.at(TokenKind::Dedent) || self.at(TokenKind::Eof) {
                break;
            }
            let f_tok = self.current();
            let TokenKind::Ident(fname) = f_tok.kind else {
                self.diags.push(Diagnostic::error(
                    "P062",
                    "Expected Field Name in `record`",
                    "Each line inside a `record` block must declare a field: `name: TYPE`.",
                    "Write `field_name: TEXT`.",
                    f_tok.span,
                ));
                return None;
            };
            self.advance();
            if !self.at(TokenKind::Colon) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P062",
                    "Expected `:` After Field Name",
                    format!("Expected `:` between field `{fname}` and its type."),
                    format!("Write `{fname}: TEXT`."),
                    t.span,
                ));
                return None;
            }
            self.advance();
            let (ty, ty_span) = self.parse_type_annotation()?;
            end_span = ty_span;
            fields.push(crate::ast::RecordFieldDecl {
                name: fname,
                name_span: f_tok.span,
                ty,
                ty_span,
            });
            if !self.expect_line_end("`record` field") {
                return None;
            }
        }
        if self.at(TokenKind::Dedent) {
            self.advance();
        }
        if fields.is_empty() {
            self.diags.push(Diagnostic::error(
                "P062",
                "Empty `record` Definition",
                format!("`record {name}` must declare at least one field."),
                "Add one or more `field: TYPE` lines.",
                rec_tok.span.merge(name_tok.span),
            ));
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Record {
                is_pub,
                name,
                name_span: name_tok.span,
                fields,
            },
            span: rec_tok.span.merge(end_span),
        }))
    }

    fn parse_enum(&mut self, derive: crate::ast::DeriveFlags, is_pub: bool) -> Option<StmtId> {
        let enum_tok = self.advance();
        let name_tok = self.current();
        let TokenKind::Ident(name) = name_tok.kind else {
            self.diags.push(Diagnostic::error(
                "P050",
                "Expected Enum Name After `enum`",
                "Enum definitions require a type name: `enum Status:`.",
                "Write `enum Status:` followed by indented variant names.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();
        if !self.at(TokenKind::Colon) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P050",
                "Expected `:` After Enum Name",
                format!("Expected `:` at the end of `enum {name}` header."),
                format!("Write `enum {name}:` followed by indented variants."),
                t.span,
            ));
            return None;
        }
        self.advance();
        if !self.expect_line_end("`enum` header") {
            return None;
        }
        self.skip_newlines();
        if !self.at(TokenKind::Indent) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P050",
                "Expected Indented Variants in `enum`",
                format!("Expected indented variant names inside `enum {name}`."),
                "Indent each enum variant by 4 spaces.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let mut variants = Vec::new();
        self.skip_newlines();
        while !self.at(TokenKind::Dedent) && !self.at(TokenKind::Eof) {
            let v_tok = self.current();
            let TokenKind::Ident(v_name) = v_tok.kind else {
                self.diags.push(Diagnostic::error(
                    "P050",
                    "Invalid Enum Variant Name",
                    "Each line inside an `enum` block must be a valid variant identifier.",
                    "Write one uppercase variant name per line, e.g., `IDLE`.",
                    v_tok.span,
                ));
                self.recover_line();
                self.skip_newlines();
                continue;
            };
            self.advance();
            if !self.expect_line_end("`enum` variant") {
                self.recover_line();
                self.skip_newlines();
                continue;
            }
            variants.push((v_name, v_tok.span));
            self.skip_newlines();
        }
        if self.at(TokenKind::Dedent) {
            self.advance();
        }
        if variants.is_empty() {
            self.diags.push(Diagnostic::error(
                "P050",
                "Empty Enum Definition",
                format!("Enum `{name}` must declare at least one variant."),
                "Add at least one indented variant name inside the `enum` block.",
                name_tok.span,
            ));
            return None;
        }
        let end_span = variants.last().map(|&(_, sp)| sp).unwrap_or(name_tok.span);
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Enum {
                is_pub,
                name,
                name_span: name_tok.span,
                variants,
                derive,
            },
            span: enum_tok.span.merge(end_span),
        }))
    }

    fn parse_match(&mut self) -> Option<StmtId> {
        let match_tok = self.advance();
        let target = self.parse_expr(true)?;
        if !self.at(TokenKind::Colon) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P051",
                "Expected `:` After `match` Expression",
                "Expected `:` at the end of the `match` header.",
                "Write `match [value]:` followed by indented `pattern -> statement` arms.",
                t.span,
            ));
            return None;
        }
        self.advance();
        if !self.expect_line_end("`match` header") {
            return None;
        }
        self.skip_newlines();
        if !self.at(TokenKind::Indent) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P051",
                "Expected Indented Arms in `match`",
                "Expected indented `pattern -> action` arms inside `match`.",
                "Indent each match arm by 4 spaces.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let mut arms = Vec::new();
        self.skip_newlines();
        while !self.at(TokenKind::Dedent) && !self.at(TokenKind::Eof) {
            let pat_tok = self.current();
            let pattern = match pat_tok.kind {
                TokenKind::Ident("_") => {
                    self.advance();
                    MatchPattern::Wildcard(pat_tok.span)
                }
                TokenKind::Ident("None") if self.peek(1).kind != TokenKind::LParen => {
                    self.advance();
                    MatchPattern::OptionNone(pat_tok.span)
                }
                TokenKind::Ident("Some") if self.peek(1).kind == TokenKind::LParen => {
                    self.advance(); // `Some`
                    self.advance(); // `(`
                    let b_tok = self.current();
                    let TokenKind::Ident(bind) = b_tok.kind else {
                        self.diags.push(Diagnostic::error(
                            "P051",
                            "Expected Binding Name Inside `Some(...)`",
                            "Expected a variable name or `_` inside `Some(...)`.",
                            "Write `Some(val) -> ...`.",
                            b_tok.span,
                        ));
                        self.recover_line();
                        self.skip_newlines();
                        continue;
                    };
                    self.advance();
                    if !self.at(TokenKind::RParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P051",
                            "Expected `)` After `Some(...)`",
                            "Expected closing `)` in `Some(val)` pattern.",
                            "Write `Some(val) -> ...`.",
                            t.span,
                        ));
                        self.recover_line();
                        self.skip_newlines();
                        continue;
                    }
                    self.advance();
                    MatchPattern::OptionSome {
                        bind,
                        bind_span: b_tok.span,
                    }
                }
                TokenKind::Ident(enum_name)
                if self.peek(1).kind == TokenKind::Dot
                    && self.peek(3).kind != TokenKind::LParen =>
            {
                    self.advance(); // enum_name
                    self.advance(); // `.`
                    let v_tok = self.current();
                    let TokenKind::Ident(variant_name) = v_tok.kind else {
                        self.diags.push(Diagnostic::error(
                            "P051",
                            "Expected Variant Name After `.`",
                            format!("Expected variant name after `{enum_name}.` in match pattern."),
                            format!("Write `{enum_name}.VARIANT -> ...`."),
                            v_tok.span,
                        ));
                        self.recover_line();
                        self.skip_newlines();
                        continue;
                    };
                    self.advance();
                    if self.at(TokenKind::Dot) {
                        if let TokenKind::Ident(v2) = self.peek(1).kind {
                            let v2_tok = self.peek(1);
                            self.advance(); // `.`
                            self.advance(); // variant
                            MatchPattern::EnumVariant {
                                namespace: Some(enum_name),
                                enum_name: variant_name,
                                enum_span: pat_tok.span.merge(v_tok.span),
                                variant_name: v2,
                                variant_span: v2_tok.span,
                            }
                        } else {
                            MatchPattern::EnumVariant {
                                namespace: None,
                                enum_name,
                                enum_span: pat_tok.span,
                                variant_name,
                                variant_span: v_tok.span,
                            }
                        }
                    } else {
                        MatchPattern::EnumVariant {
                            namespace: None,
                            enum_name,
                            enum_span: pat_tok.span,
                            variant_name,
                            variant_span: v_tok.span,
                        }
                    }
                }
                TokenKind::Number(raw) => {
                    self.advance();
                    let Ok(value) = raw.parse::<f64>() else {
                        self.diags.push(Diagnostic::error(
                            "P051",
                            "Invalid Numeric Match Pattern",
                            format!("Could not parse `{raw}` as a number pattern."),
                            "Use a numeric literal like `0 -> ...`.",
                            pat_tok.span,
                        ));
                        self.recover_line();
                        self.skip_newlines();
                        continue;
                    };
                    MatchPattern::Num {
                        value,
                        span: pat_tok.span,
                    }
                }
                TokenKind::Minus if matches!(self.peek(1).kind, TokenKind::Number(_)) => {
                    self.advance();
                    let n_tok = self.current();
                    let TokenKind::Number(raw) = n_tok.kind else {
                        unreachable!();
                    };
                    self.advance();
                    let Ok(value) = raw.parse::<f64>() else {
                        self.diags.push(Diagnostic::error(
                            "P051",
                            "Invalid Numeric Match Pattern",
                            format!("Could not parse `-{raw}` as a number pattern."),
                            "Use a numeric literal like `-1 -> ...`.",
                            pat_tok.span.merge(n_tok.span),
                        ));
                        self.recover_line();
                        self.skip_newlines();
                        continue;
                    };
                    MatchPattern::Num {
                        value: -value,
                        span: pat_tok.span.merge(n_tok.span),
                    }
                }
                TokenKind::Str(raw) => {
                    self.advance();
                    match parse_interpolation(raw, pat_tok.span) {
                        Ok(parts)
                            if parts
                                .iter()
                                .all(|p| matches!(p, InterpPart::Lit(_))) =>
                        {
                            MatchPattern::Text {
                                value: raw,
                                span: pat_tok.span,
                            }
                        }
                        Ok(_) => {
                            self.diags.push(Diagnostic::error(
                                "P051",
                                "Dynamic Interpolation Not Allowed in Match Pattern",
                                "String patterns in `match` must be constant literals without `[var]` interpolation.",
                                "Use a constant string literal like `\"ok\" -> ...`.",
                                pat_tok.span,
                            ));
                            self.recover_line();
                            self.skip_newlines();
                            continue;
                        }
                        Err(diag) => {
                            self.diags.push(diag);
                            self.recover_line();
                            self.skip_newlines();
                            continue;
                        }
                    }
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        "P051",
                        "Invalid `match` Pattern",
                        "Expected `Enum.VARIANT`, a number literal, a string literal, or `_`.",
                        "Write e.g. `Status.IDLE -> show \"idle\"` or `_ -> show \"other\"`.",
                        pat_tok.span,
                    ));
                    self.recover_line();
                    self.skip_newlines();
                    continue;
                }
            };

            if !self.at(TokenKind::Arrow) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P051",
                    "Expected `->` After `match` Pattern",
                    "Each `match` arm separates its pattern from its action using `->`.",
                    "Write `pattern -> statement` or `pattern ->:` for a multi-line block.",
                    t.span,
                ));
                self.recover_line();
                self.skip_newlines();
                continue;
            }
            self.advance();

            let arm_body = if self.at(TokenKind::Colon) {
                let Some(b) = self.parse_block("`match` arm") else {
                    self.skip_newlines();
                    continue;
                };
                b
            } else {
                let Some(single) = self.parse_stmt() else {
                    self.recover_line();
                    self.skip_newlines();
                    continue;
                };
                vec![single]
            };

            let arm_start = match &pattern {
                MatchPattern::EnumVariant { enum_span, .. } => *enum_span,
                MatchPattern::Num { span, .. }
                | MatchPattern::Text { span, .. }
                | MatchPattern::Wildcard(span)
            | MatchPattern::OptionSome { bind_span: span, .. }
            | MatchPattern::OptionNone(span) => *span,
            };
            let arm_end = arm_body
                .last()
                .map(|id| self.program.stmt(*id).span)
                .unwrap_or(arm_start);
            arms.push(MatchArm {
                pattern,
                body: arm_body,
                span: arm_start.merge(arm_end),
            });
            self.skip_newlines();
        }
        if self.at(TokenKind::Dedent) {
            self.advance();
        }
        if arms.is_empty() {
            self.diags.push(Diagnostic::error(
                "P051",
                "Empty `match` Statement",
                "`match` requires at least one pattern arm.",
                "Add indented `pattern -> action` arms inside `match`.",
                match_tok.span,
            ));
            return None;
        }
        let end_span = arms
            .last()
            .map(|a| a.span)
            .unwrap_or(self.program.expr(target).span);
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Match { target, arms },
            span: match_tok.span.merge(end_span),
        }))
    }

    fn parse_assert(&mut self) -> Option<StmtId> {
        let assert_tok = self.advance();
        let cond = self.parse_expr(true)?;
        let cond_span = self.program.expr(cond).span;
        if !self.expect_line_end("`assert` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Assert {
                cond,
                line: assert_tok.span.line,
            },
            span: assert_tok.span.merge(cond_span),
        }))
    }

    fn parse_assert_eq(&mut self) -> Option<StmtId> {
        let tok = self.advance();
        let has_parens = if self.at(TokenKind::LParen) {
            let mut depth = 1usize;
            let mut offset = 1usize;
            let mut found_top_comma = false;
            loop {
                let k = &self.peek(offset).kind;
                match k {
                    TokenKind::LParen => depth += 1,
                    TokenKind::RParen => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    TokenKind::Comma if depth == 1 => {
                        found_top_comma = true;
                        break;
                    }
                    TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof => break,
                    _ => {}
                }
                offset += 1;
            }
            found_top_comma
        } else {
            false
        };
        if has_parens {
            self.advance();
        }
        let actual = self.parse_expr(true)?;
        if !self.at(TokenKind::Comma) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P055",
                "Expected `,` in `assert_eq`",
                "`assert_eq` requires two expressions separated by `,`: `assert_eq(actual, expected)`.",
                "Write `assert_eq(actual, expected)`.",
                t.span,
            ));
            return None;
        }
        self.advance();
        let expected = self.parse_expr(true)?;
        let end_span = if has_parens {
            if !self.at(TokenKind::RParen) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P055",
                    "Expected `)` After `assert_eq`",
                    "Expected closing `)` in `assert_eq(actual, expected)`.",
                    "Close with `)`.",
                    t.span,
                ));
                return None;
            }
            self.advance().span
        } else {
            self.program.expr(expected).span
        };
        if !self.expect_line_end("`assert_eq` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::AssertEq {
                actual,
                expected,
                line: tok.span.line,
            },
            span: tok.span.merge(end_span),
        }))
    }

    fn parse_match_pattern(&mut self) -> Option<MatchPattern<'src>> {
        let pat_tok = self.current();
        match pat_tok.kind {
            TokenKind::Ident("_") => {
                self.advance();
                Some(MatchPattern::Wildcard(pat_tok.span))
            }
            TokenKind::Ident("None") if self.peek(1).kind != TokenKind::LParen => {
                self.advance();
                Some(MatchPattern::OptionNone(pat_tok.span))
            }
            TokenKind::Ident("Some") if self.peek(1).kind == TokenKind::LParen => {
                self.advance(); // `Some`
                self.advance(); // `(`
                let b_tok = self.current();
                let TokenKind::Ident(bind) = b_tok.kind else {
                    self.diags.push(Diagnostic::error(
                        "P051",
                        "Expected Binding Name Inside `Some(...)`",
                        "Expected a variable name or `_` inside `Some(...)`.",
                        "Write `Some(val) -> ...`.",
                        b_tok.span,
                    ));
                    return None;
                };
                self.advance();
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P051",
                        "Expected `)` After `Some(...)`",
                        "Expected closing `)` in `Some(val)` pattern.",
                        "Write `Some(val)`.",
                        t.span,
                    ));
                    return None;
                }
                self.advance();
                Some(MatchPattern::OptionSome {
                    bind,
                    bind_span: b_tok.span,
                })
            }
            TokenKind::Ident(enum_name)
                if self.peek(1).kind == TokenKind::Dot
                    && self.peek(3).kind != TokenKind::LParen =>
            {
                self.advance(); // enum_name
                self.advance(); // `.`
                let v_tok = self.current();
                let TokenKind::Ident(variant_name) = v_tok.kind else {
                    self.diags.push(Diagnostic::error(
                        "P051",
                        "Expected Variant Name After `.`",
                        format!("Expected variant name after `{enum_name}.` in pattern."),
                        format!("Write `{enum_name}.VARIANT`."),
                        v_tok.span,
                    ));
                    return None;
                };
                self.advance();
                Some(MatchPattern::EnumVariant {
                    namespace: None,
                    enum_name,
                    enum_span: pat_tok.span,
                    variant_name,
                    variant_span: v_tok.span,
                })
            }
            TokenKind::Number(raw) => {
                self.advance();
                let Ok(value) = raw.parse::<f64>() else {
                    self.diags.push(Diagnostic::error(
                        "P051",
                        "Invalid Numeric Pattern",
                        format!("Could not parse `{raw}` as a number pattern."),
                        "Use a numeric literal like `0`.",
                        pat_tok.span,
                    ));
                    return None;
                };
                Some(MatchPattern::Num {
                    value,
                    span: pat_tok.span,
                })
            }
            TokenKind::Minus if matches!(self.peek(1).kind, TokenKind::Number(_)) => {
                self.advance();
                let n_tok = self.current();
                let TokenKind::Number(raw) = n_tok.kind else {
                    unreachable!();
                };
                self.advance();
                let Ok(value) = raw.parse::<f64>() else {
                    self.diags.push(Diagnostic::error(
                        "P051",
                        "Invalid Numeric Pattern",
                        format!("Could not parse `-{raw}` as a number pattern."),
                        "Use a numeric literal like `-1`.",
                        pat_tok.span.merge(n_tok.span),
                    ));
                    return None;
                };
                Some(MatchPattern::Num {
                    value: -value,
                    span: pat_tok.span.merge(n_tok.span),
                })
            }
            TokenKind::Str(value) => {
                self.advance();
                Some(MatchPattern::Text {
                    value,
                    span: pat_tok.span,
                })
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P051",
                    "Invalid Pattern",
                    "Expected an enum variant (`Enum.Variant`), number literal, or string literal.",
                    "Use e.g. `Status.Ok`, `200`, or `\"ok\"`.",
                    pat_tok.span,
                ));
                None
            }
        }
    }

    fn parse_if_let(&mut self, if_span: Span) -> Option<StmtId> {
        self.advance(); // `let`
        let pattern = self.parse_match_pattern()?;
        if !self.at(TokenKind::Eq) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P056",
                "Expected `=` in `if let` Pattern",
                "Expected `=` between the pattern and expression in `if let`.",
                "Write `if let Status.Ok = [res]:`.",
                t.span,
            ));
            return None;
        }
        self.advance(); // `=`
        let target = self.parse_expr(true)?;
        let then_body = self.parse_block("`if let` block")?;
        let mut end_span = then_body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or_else(|| self.program.expr(target).span);

        self.skip_newlines();
        let else_body = if self.at(TokenKind::Else) {
            self.advance();
            let eb = self.parse_block("`else` block")?;
            if let Some(last) = eb.last() {
                end_span = self.program.stmt(*last).span;
            }
            eb
        } else {
            Vec::new()
        };

        let pat_span = match &pattern {
            MatchPattern::EnumVariant { enum_span, variant_span, .. } => enum_span.merge(*variant_span),
            MatchPattern::Num { span, .. }
            | MatchPattern::Text { span, .. }
            | MatchPattern::Wildcard(span)
            | MatchPattern::OptionSome { bind_span: span, .. }
            | MatchPattern::OptionNone(span) => *span,
        };
        let arms = vec![
            MatchArm {
                pattern,
                body: then_body,
                span: pat_span,
            },
            MatchArm {
                pattern: MatchPattern::Wildcard(end_span),
                body: else_body,
                span: end_span,
            },
        ];
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Match { target, arms },
            span: if_span.merge(end_span),
        }))
    }

    fn parse_let_else(&mut self) -> Option<StmtId> {
        let let_tok = self.advance();
        let pattern = self.parse_match_pattern()?;
        if !self.at(TokenKind::Eq) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P057",
                "Expected `=` in `let ... else`",
                "Expected `=` between the pattern and expression in `let ... else`.",
                "Write `let Status.Ok = [res] else:` followed by a diverging block.",
                t.span,
            ));
            return None;
        }
        self.advance(); // `=`
        let expr = self.parse_expr(true)?;
        if !self.at(TokenKind::Else) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P057",
                "Expected `else` in `let ... else`",
                "`let <Pattern> = <expr>` requires an `else:` diverging fallback.",
                "Write `let Status.Ok = [res] else:` or `let Status.Ok = [res] else return`.",
                t.span,
            ));
            return None;
        }
        self.advance(); // `else`
        let else_body = if self.at(TokenKind::Colon) {
            self.parse_block("`let ... else` block")?
        } else {
            let inner = self.parse_stmt()?;
            vec![inner]
        };
        let end_span = else_body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or_else(|| self.program.expr(expr).span);
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::LetElse {
                pattern,
                expr,
                else_body,
            },
            span: let_tok.span.merge(end_span),
        }))
    }

    fn parse_return(&mut self) -> Option<StmtId> {
        let ret_tok = self.advance();
        if self.at(TokenKind::Newline) || self.at(TokenKind::Dedent) || self.at(TokenKind::Eof) {
            if !self.expect_line_end("`return` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Return { value: None },
                span: ret_tok.span,
            }));
        }
        let val = self.parse_expr(true)?;
        let end_span = self.program.expr(val).span;
        if !self.expect_line_end("`return` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Return { value: Some(val) },
            span: ret_tok.span.merge(end_span),
        }))
    }

    fn parse_import(&mut self) -> Option<StmtId> {
        let imp_tok = self.advance();
        let path_tok = self.current();
        let path = match path_tok.kind {
            TokenKind::Str(s) => {
                self.advance();
                s
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P043",
                    "Expected String Path After `import`",
                    "`import` requires a literal quoted file path.",
                    "Write `import \"helper.chs\"`.",
                    path_tok.span,
                ));
                return None;
            }
        };
        if path.contains('[') {
            self.diags.push(Diagnostic::error(
                "P043",
                "Dynamic Import Paths Are Not Allowed",
                "Import paths must be static string literals resolved at compile time.",
                "Use a fixed relative path like `import \"lib_checks.chs\"`.",
                path_tok.span,
            ));
            return None;
        }
        let (alias, alias_span) = if matches!(self.current().kind, TokenKind::Ident("as")) {
            self.advance();
            let a_tok = self.current();
            match a_tok.kind {
                TokenKind::Ident(a) => {
                    self.advance();
                    (Some(a), Some(a_tok.span))
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        "P043",
                        "Expected Module Alias After `as`",
                        "Namespaced import syntax is `import \"path.chs\" as <alias>`.",
                        "Provide an identifier alias after `as`, e.g. `import \"./user.chs\" as user`.",
                        a_tok.span,
                    ));
                    return None;
                }
            }
        } else {
            (None, None)
        };
        if !self.expect_line_end("`import` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Import {
                path,
                path_span: path_tok.span,
                alias,
                alias_span,
            },
            span: imp_tok.span.merge(alias_span.unwrap_or(path_tok.span)),
        }))
    }

    fn parse_if(&mut self) -> Option<StmtId> {
        let if_tok = self.advance();
        if matches!(self.current().kind, TokenKind::Ident("let")) {
            return self.parse_if_let(if_tok.span);
        }
        let cond = self.parse_expr(true)?;

        // Inline guard shortcut: `if <cond> -> stop "..."` or `if <cond> -> skip`
        if self.at(TokenKind::Arrow) {
            self.advance();
            let action_tok = self.current();
            let action_stmt = match action_tok.kind {
                TokenKind::Stop => {
                    self.advance();
                    if self.at(TokenKind::Newline)
                        || self.at(TokenKind::Dedent)
                        || self.at(TokenKind::Eof)
                    {
                        self.program.alloc_stmt(Stmt {
                            kind: StmtKind::Break { label: None },
                            span: action_tok.span,
                        })
                    } else {
                        let msg = self.parse_expr(true)?;
                        let msg_span = self.program.expr(msg).span;
                        self.program.alloc_stmt(Stmt {
                            kind: StmtKind::Stop { message: msg },
                            span: action_tok.span.merge(msg_span),
                        })
                    }
                }
                TokenKind::Skip => {
                    self.advance();
                    self.program.alloc_stmt(Stmt {
                        kind: StmtKind::Skip { label: None },
                        span: action_tok.span,
                    })
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        "P015",
                        "Invalid Inline Guard Action",
                        "Expected `stop \"...\"` or `skip` after `->` in inline `if` guard.",
                        "Write `if [name] is empty -> stop \"Invalid\"` or use a multi-line `if ...:` block.",
                        action_tok.span,
                    ));
                    return None;
                }
            };
            let end_span = self.program.stmt(action_stmt).span;
            if !self.expect_line_end("inline `if` guard") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::If {
                    cond,
                    then_body: vec![action_stmt],
                    else_body: None,
                    inline: true,
                },
                span: if_tok.span.merge(end_span),
            }));
        }

        let then_body = self.parse_block("`if` condition")?;
        let mut end_span = then_body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(if_tok.span);

        self.skip_newlines();
        let else_body = if self.at(TokenKind::Else) {
            self.advance();
            if self.at(TokenKind::If) {
                let nested_if = self.parse_if()?;
                end_span = self.program.stmt(nested_if).span;
                Some(vec![nested_if])
            } else {
                let body = self.parse_block("`else` branch")?;
                if let Some(last_id) = body.last() {
                    end_span = self.program.stmt(*last_id).span;
                }
                Some(body)
            }
        } else {
            None
        };
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::If {
                cond,
                then_body,
                else_body,
                inline: false,
            },
            span: if_tok.span.merge(end_span),
        }))
    }

    // --- Expressions (precedence climbing) ---

    fn parse_expr(&mut self, allow_or: bool) -> Option<ExprId> {
        self.parse_or(allow_or)
    }

    fn parse_or(&mut self, allow_or: bool) -> Option<ExprId> {
        let mut lhs = self.parse_and()?;
        while allow_or && self.at(TokenKind::Or) {
            if matches!(
                self.peek(1).kind,
                TokenKind::Stop | TokenKind::Skip | TokenKind::Colon
            ) {
                break;
            }
            if self.peek(1).kind == TokenKind::Ident("return") {
                self.advance(); // `or`
                let ret_tok = self.advance(); // `return`
                let (ret_val, end_span) = if self.at(TokenKind::Newline)
                    || self.at(TokenKind::Dedent)
                    || self.at(TokenKind::Eof)
                {
                    (None, ret_tok.span)
                } else {
                    let rv = self.parse_expr(false)?;
                    let sp = self.program.expr(rv).span;
                    (Some(rv), sp)
                };
                let span = self.program.expr(lhs).span.merge(end_span);
                lhs = self.program.alloc_expr(Expr {
                    kind: ExprKind::OrReturn { expr: lhs, ret_val },
                    span,
                });
                break;
            }
            self.advance();
            let rhs = self.parse_and()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary {
                    op: BinOp::Or,
                    lhs,
                    rhs,
                },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_and(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_comparison()?;
        while self.at(TokenKind::And) {
            self.advance();
            let rhs = self.parse_comparison()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary {
                    op: BinOp::And,
                    lhs,
                    rhs,
                },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_comparison(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_bit_or()?;
        loop {
            let op = match self.current().kind {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::BangEq => BinOp::Ne,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Ge => BinOp::Ge,
                TokenKind::Ident("has") => BinOp::Has,
                TokenKind::Ident("contains") => BinOp::Contains,
                TokenKind::Ident("matches") => BinOp::Matches,
                TokenKind::Ident("starts")
                    if matches!(self.peek(1).kind, TokenKind::Ident("with")) =>
                {
                    self.advance();
                    BinOp::StartsWith
                }
                TokenKind::Ident("ends")
                    if matches!(self.peek(1).kind, TokenKind::Ident("with")) =>
                {
                    self.advance();
                    BinOp::EndsWith
                }
                TokenKind::Ident("does")
                    if self.peek(1).kind == TokenKind::Not
                        && matches!(self.peek(2).kind, TokenKind::Ident("start"))
                        && matches!(self.peek(3).kind, TokenKind::Ident("with")) =>
                {
                    self.advance();
                    self.advance();
                    self.advance();
                    self.advance();
                    let rhs = self.parse_additive()?;
                    let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
                    let inner = self.program.alloc_expr(Expr {
                        kind: ExprKind::Binary {
                            op: BinOp::StartsWith,
                            lhs,
                            rhs,
                        },
                        span,
                    });
                    lhs = self.program.alloc_expr(Expr {
                        kind: ExprKind::Unary {
                            op: UnaryOp::Not,
                            expr: inner,
                        },
                        span,
                    });
                    continue;
                }
                TokenKind::Ident("does")
                    if self.peek(1).kind == TokenKind::Not
                        && matches!(self.peek(2).kind, TokenKind::Ident("end"))
                        && matches!(self.peek(3).kind, TokenKind::Ident("with")) =>
                {
                    self.advance();
                    self.advance();
                    self.advance();
                    self.advance();
                    let rhs = self.parse_additive()?;
                    let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
                    let inner = self.program.alloc_expr(Expr {
                        kind: ExprKind::Binary {
                            op: BinOp::EndsWith,
                            lhs,
                            rhs,
                        },
                        span,
                    });
                    lhs = self.program.alloc_expr(Expr {
                        kind: ExprKind::Unary {
                            op: UnaryOp::Not,
                            expr: inner,
                        },
                        span,
                    });
                    continue;
                }
                TokenKind::Ident("does")
                    if self.peek(1).kind == TokenKind::Not
                        && matches!(self.peek(2).kind, TokenKind::Ident("contain")) =>
                {
                    self.advance();
                    self.advance();
                    self.advance();
                    let rhs = self.parse_additive()?;
                    let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
                    let inner = self.program.alloc_expr(Expr {
                        kind: ExprKind::Binary {
                            op: BinOp::Contains,
                            lhs,
                            rhs,
                        },
                        span,
                    });
                    lhs = self.program.alloc_expr(Expr {
                        kind: ExprKind::Unary {
                            op: UnaryOp::Not,
                            expr: inner,
                        },
                        span,
                    });
                    continue;
                }
                TokenKind::Ident("does")
                    if self.peek(1).kind == TokenKind::Not
                        && matches!(self.peek(2).kind, TokenKind::Ident("match")) =>
                {
                    self.advance();
                    self.advance();
                    self.advance();
                    let rhs = self.parse_additive()?;
                    let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
                    let inner = self.program.alloc_expr(Expr {
                        kind: ExprKind::Binary {
                            op: BinOp::Matches,
                            lhs,
                            rhs,
                        },
                        span,
                    });
                    lhs = self.program.alloc_expr(Expr {
                        kind: ExprKind::Unary {
                            op: UnaryOp::Not,
                            expr: inner,
                        },
                        span,
                    });
                    continue;
                }
                TokenKind::Is => {
                    self.advance();
                    if self.at(TokenKind::Empty) {
                        let empty_tok = self.advance();
                        let span = self.program.expr(lhs).span.merge(empty_tok.span);
                        lhs = self.program.alloc_expr(Expr {
                            kind: ExprKind::IsEmpty(lhs),
                            span,
                        });
                        continue;
                    }
                    if self.at(TokenKind::Not) && self.peek(1).kind == TokenKind::Empty {
                        self.advance();
                        let empty_tok = self.advance();
                        let span = self.program.expr(lhs).span.merge(empty_tok.span);
                        lhs = self.program.alloc_expr(Expr {
                            kind: ExprKind::IsNotEmpty(lhs),
                            span,
                        });
                        continue;
                    }
                    let op = if self.at(TokenKind::Not) {
                        self.advance();
                        BinOp::Ne
                    } else {
                        BinOp::Is
                    };
                    let rhs = self.parse_additive()?;
                    let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
                    lhs = self.program.alloc_expr(Expr {
                        kind: ExprKind::Binary { op, lhs, rhs },
                        span,
                    });
                    continue;
                }
                TokenKind::Ident("exists") => {
                    let exists_tok = self.advance();
                    let span = self.program.expr(lhs).span.merge(exists_tok.span);
                    lhs = self.program.alloc_expr(Expr {
                        kind: ExprKind::Exists(lhs),
                        span,
                    });
                    continue;
                }
                TokenKind::Ident("does")
                    if self.peek(1).kind == TokenKind::Not
                        && matches!(self.peek(2).kind, TokenKind::Ident("exist")) =>
                {
                    self.advance();
                    self.advance();
                    let exist_tok = self.advance();
                    let span = self.program.expr(lhs).span.merge(exist_tok.span);
                    lhs = self.program.alloc_expr(Expr {
                        kind: ExprKind::NotExists(lhs),
                        span,
                    });
                    continue;
                }
                _ => break,
            };
            self.advance();
            let rhs = self.parse_bit_or()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary { op, lhs, rhs },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_bit_or(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_bit_xor()?;
        while self.at(TokenKind::BitOr) {
            self.advance();
            let rhs = self.parse_bit_xor()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary {
                    op: BinOp::BitOr,
                    lhs,
                    rhs,
                },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_bit_xor(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_bit_and()?;
        while self.at(TokenKind::Caret) {
            self.advance();
            let rhs = self.parse_bit_and()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary {
                    op: BinOp::BitXor,
                    lhs,
                    rhs,
                },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_bit_and(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_shift()?;
        while self.at(TokenKind::Amp) {
            self.advance();
            let rhs = self.parse_shift()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary {
                    op: BinOp::BitAnd,
                    lhs,
                    rhs,
                },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_shift(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_additive()?;
        loop {
            let op = match self.current().kind {
                TokenKind::Shl => BinOp::Shl,
                TokenKind::Shr => BinOp::Shr,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_additive()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary { op, lhs, rhs },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_additive(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_multiplicative()?;
        loop {
            let op = match self.current().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_multiplicative()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary { op, lhs, rhs },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_multiplicative(&mut self) -> Option<ExprId> {
        let mut lhs = self.parse_pipe()?;
        loop {
            let op = match self.current().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_pipe()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary { op, lhs, rhs },
                span,
            });
        }
        Some(lhs)
    }

    fn parse_pipe(&mut self) -> Option<ExprId> {
        let mut current = self.parse_unary()?;
        while self.at(TokenKind::Pipe) {
            self.advance();
            let fn_tok = self.current();
            if !self.peek(1).kind.eq(&TokenKind::LParen) {
                let builtin = match fn_tok.kind {
                    TokenKind::Ident("trim") => Some(UnaryOp::Trim),
                    TokenKind::Ident("lower") => Some(UnaryOp::Lower),
                    TokenKind::Ident("upper") => Some(UnaryOp::Upper),
                    _ => None,
                };
                if let Some(op) = builtin {
                    self.advance();
                    let span = self.program.expr(current).span.merge(fn_tok.span);
                    current = self.program.alloc_expr(Expr {
                        kind: ExprKind::Unary { op, expr: current },
                        span,
                    });
                    continue;
                }
            }
            let Some(task_name) = token_as_task_name(fn_tok.kind) else {
                self.diags.push(Diagnostic::error(
                    "P048",
                    "Invalid Pipe Transform",
                    "Pipe operator `|>` only supports built-in text transforms (`trim`, `lower`, `upper`) or `[pure]` task calls.",
                    "Write e.g. `[line] |> trim |> lower` or `[input] |> my_pure_task(16)`.",
                    fn_tok.span,
                ));
                return None;
            };
            self.advance();
            let (args, arg_names, end_span) = if self.at(TokenKind::LParen) {
                let (mut rest, mut rest_names, close_span) =
                    self.parse_arg_list_named("pipe call")?;
                let mut all = Vec::with_capacity(1 + rest.len());
                all.push(current);
                all.append(&mut rest);
                let mut all_names = Vec::with_capacity(1 + rest_names.len());
                all_names.push(None);
                all_names.append(&mut rest_names);
                (all, all_names, close_span)
            } else {
                (vec![current], vec![None], fn_tok.span)
            };
            let span = self.program.expr(current).span.merge(end_span);
            let call_id = self.program.alloc_expr(Expr {
                kind: ExprKind::Call {
                    namespace: None,
                    name: task_name,
                    name_span: fn_tok.span,
                    args,
                },
                span,
            });
            self.program.pipe_calls.insert(call_id.0);
            if arg_names.iter().any(|n| n.is_some()) {
                self.program.expr_arg_names.insert(call_id.0, arg_names);
            }
            current = call_id;
        }
        Some(current)
    }

    fn parse_unary(&mut self) -> Option<ExprId> {
        let tok = self.current();
        match tok.kind {
            TokenKind::Minus => {
                self.advance();
                let inner = self.parse_unary()?;
                let span = tok.span.merge(self.program.expr(inner).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr: inner,
                    },
                    span,
                }))
            }
            TokenKind::Not => {
                self.advance();
                let inner = self.parse_unary()?;
                let span = tok.span.merge(self.program.expr(inner).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Not,
                        expr: inner,
                    },
                    span,
                }))
            }
            TokenKind::Tilde => {
                self.advance();
                let inner = self.parse_unary()?;
                let span = tok.span.merge(self.program.expr(inner).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::BitNot,
                        expr: inner,
                    },
                    span,
                }))
            }
            TokenKind::Ident("trim") => {
                self.advance();
                let inner = self.parse_unary()?;
                let span = tok.span.merge(self.program.expr(inner).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Trim,
                        expr: inner,
                    },
                    span,
                }))
            }
            TokenKind::Ident("lower") => {
                self.advance();
                let inner = self.parse_unary()?;
                let span = tok.span.merge(self.program.expr(inner).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Lower,
                        expr: inner,
                    },
                    span,
                }))
            }
            TokenKind::Ident("upper") => {
                self.advance();
                let inner = self.parse_unary()?;
                let span = tok.span.merge(self.program.expr(inner).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Upper,
                        expr: inner,
                    },
                    span,
                }))
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<ExprId> {
        let tok = self.current();
        let base_id = match tok.kind {
            TokenKind::At => {
                let at_tok = self.advance();
                let dir_tok = self.current();
                let is_str = match dir_tok.kind {
                    TokenKind::Ident("embed_str") => {
                        self.advance();
                        true
                    }
                    TokenKind::Ident("embed_bytes") => {
                        self.advance();
                        false
                    }
                    _ => {
                        self.diags.push(Diagnostic::error(
                            "P058",
                            "Unknown Compile-Time Directive",
                            "Expected `@embed_str(\"...\")` or `@embed_bytes(\"...\")` after `@`.",
                            "Use `@embed_str(\"relative/path\")` or `@embed_bytes(\"relative/path\")`.",
                            at_tok.span.merge(dir_tok.span),
                        ));
                        return None;
                    }
                };
                if !self.at(TokenKind::LParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P058",
                        "Expected `(` After `@embed` Directive",
                        "Expected `(\"relative/path\")` after `@embed_str` / `@embed_bytes`.",
                        "Write `@embed_str(\"assets/file.txt\")`.",
                        t.span,
                    ));
                    return None;
                }
                self.advance(); // `(`
                let path_tok = self.current();
                let TokenKind::Str(path) = path_tok.kind else {
                    self.diags.push(Diagnostic::error(
                        "P058",
                        "Expected String Literal Path in `@embed`",
                        "`@embed_str` and `@embed_bytes` require a constant string literal path.",
                        "Write `@embed_str(\"relative/path.txt\")`.",
                        path_tok.span,
                    ));
                    return None;
                };
                self.advance();
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P058",
                        "Expected `)` After `@embed` Path",
                        "Expected closing `)` after embedded asset path.",
                        "Close with `)`.",
                        t.span,
                    ));
                    return None;
                }
                let close_tok = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::EmbedAsset {
                        path,
                        is_str,
                        dir_idx: None,
                    },
                    span: at_tok.span.merge(close_tok.span),
                }))
            }
            TokenKind::Str(raw) => {
                self.advance();
                match parse_interpolation(raw, tok.span) {
                    Ok(parts) => Some(self.program.alloc_expr(Expr {
                        kind: ExprKind::Str { raw, parts },
                        span: tok.span,
                    })),
                    Err(diag) => {
                        self.diags.push(diag);
                        None
                    }
                }
            }
            TokenKind::RawStr(raw) => {
                self.advance();
                let parts = dedent_raw_str(raw);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Str { raw, parts },
                    span: tok.span,
                }))
            }
            TokenKind::FStr(raw) => {
                self.advance();
                match crate::lexer::parse_f_interpolation(raw, tok.span) {
                    Ok(raw_parts) => {
                        let mut parts = Vec::with_capacity(raw_parts.len());
                        for p in raw_parts {
                            match p {
                                crate::lexer::FInterpPart::Lit(s) => {
                                    parts.push(crate::ast::FStrPart::Lit(s));
                                }
                                crate::lexer::FInterpPart::Expr(expr_src, expr_span) => {
                                    let eid = self.parse_fstr_sub_expr(expr_src, expr_span)?;
                                    parts.push(crate::ast::FStrPart::Expr(eid));
                                }
                            }
                        }
                        Some(self.program.alloc_expr(Expr {
                            kind: ExprKind::FStr { raw, parts },
                            span: tok.span,
                        }))
                    }
                    Err(diag) => {
                        self.diags.push(diag);
                        None
                    }
                }
            }
            TokenKind::Number(raw) => {
                self.advance();
                let Ok(value) = raw.parse::<f64>() else {
                    self.diags.push(Diagnostic::error(
                        "P016",
                        "Invalid Number Literal",
                        format!("Could not parse `{raw}` as a number."),
                        "Write a valid integer or decimal number like `42` or `3.14`.",
                        tok.span,
                    ));
                    return None;
                };
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Num { value, raw },
                    span: tok.span,
                }))
            }
            TokenKind::True => {
                self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Bool(true),
                    span: tok.span,
                }))
            }
            TokenKind::False => {
                self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Bool(false),
                    span: tok.span,
                }))
            }
            TokenKind::LParen => {
                let open_span = self.advance().span;
                if self.at(TokenKind::RParen) {
                    let close_span = self.advance().span;
                    return Some(self.program.alloc_expr(Expr {
                        kind: ExprKind::Unit,
                        span: open_span.merge(close_span),
                    }));
                }
                let first = self.parse_expr(true)?;
                if self.at(TokenKind::Comma) {
                    let mut elems = vec![first];
                    while self.at(TokenKind::Comma) {
                        self.advance();
                        if self.at(TokenKind::RParen) {
                            break;
                        }
                        elems.push(self.parse_expr(true)?);
                    }
                    if !self.at(TokenKind::RParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P017",
                            "Expected Closing `)`",
                            "Expected `)` to close tuple literal.",
                            "Add a matching `)`.",
                            t.span,
                        ));
                        return None;
                    }
                    let close_span = self.advance().span;
                    if elems.len() < 2 {
                        self.diags.push(Diagnostic::error(
                            "P063",
                            "Tuple Literal Requires At Least 2 Elements",
                            "A tuple literal must contain at least 2 elements, e.g. `(\"a\", 1)`.",
                            "Add another element or remove the trailing comma.",
                            open_span.merge(close_span),
                        ));
                        return None;
                    }
                    Some(self.program.alloc_expr(Expr {
                        kind: ExprKind::Tuple(elems),
                        span: open_span.merge(close_span),
                    }))
                } else {
                    if !self.at(TokenKind::RParen) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P017",
                            "Expected Closing `)`",
                            "Expected `)` to close parenthesized expression.",
                            "Add a matching `)`.",
                            t.span,
                        ));
                        return None;
                    }
                    self.advance();
                    Some(first)
                }
            }
            TokenKind::LBracket => {
                // Disambiguate `[var]` reference vs `[elem1, elem2]` list literal.
                if matches!(self.peek(1).kind, TokenKind::Ident(_))
                    && self.peek(2).kind == TokenKind::RBracket
                {
                    let open = self.advance();
                    let TokenKind::Ident(name) = self.advance().kind else {
                        unreachable!();
                    };
                    let close = self.advance();
                    Some(self.program.alloc_expr(Expr {
                        kind: ExprKind::Var(name),
                        span: open.span.merge(close.span),
                    }))
                } else if matches!(self.peek(1).kind, TokenKind::Ident(_))
                    && self.peek(2).kind == TokenKind::Dot
                {
                    let open = self.advance();
                    let v_tok = self.advance();
                    let TokenKind::Ident(base) = v_tok.kind else {
                        unreachable!();
                    };
                    let mut expr_id = self.program.alloc_expr(Expr {
                        kind: ExprKind::Var(base),
                        span: v_tok.span,
                    });
                    while self.at(TokenKind::Dot) {
                        self.advance();
                        let f_tok = self.current();
                        match f_tok.kind {
                            TokenKind::Ident(field) => {
                                self.advance();
                                let cur_span = self.program.expr(expr_id).span;
                                expr_id = self.program.alloc_expr(Expr {
                                    kind: ExprKind::FieldAccess {
                                        target: expr_id,
                                        field,
                                        field_span: f_tok.span,
                                    },
                                    span: cur_span.merge(f_tok.span),
                                });
                            }
                            TokenKind::Number(raw) if raw.bytes().all(|b| b.is_ascii_digit()) => {
                                self.advance();
                                let index: usize = raw.parse().unwrap_or(usize::MAX);
                                let cur_span = self.program.expr(expr_id).span;
                                expr_id = self.program.alloc_expr(Expr {
                                    kind: ExprKind::TupleIndex {
                                        target: expr_id,
                                        index,
                                        index_span: f_tok.span,
                                    },
                                    span: cur_span.merge(f_tok.span),
                                });
                            }
                            _ => {
                                self.diags.push(Diagnostic::error(
                                    "P020",
                                    "Expected Field or Tuple Index After `.`",
                                    "Expected a field name or tuple index (`0`, `1`, ...) after `.` inside `[...]`.",
                                    "Write `[record.field]` or `[tuple.0]`.",
                                    f_tok.span,
                                ));
                                return None;
                            }
                        }
                    }
                    if !self.at(TokenKind::RBracket) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P018",
                            "Expected `]`",
                            "Expected `]` after field access.",
                            "Close with `]`.",
                            t.span,
                        ));
                        return None;
                    }
                    let close = self.advance();
                    let _ = (open, close);
                    Some(expr_id)
                } else {
                    let open = self.advance();
                    let mut items = Vec::new();
                    if !self.at(TokenKind::RBracket) {
                        loop {
                            let item = self.parse_expr(true)?;
                            items.push(item);
                            if self.at(TokenKind::Comma) {
                                self.advance();
                                if self.at(TokenKind::RBracket) {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    if !self.at(TokenKind::RBracket) {
                        let t = self.current();
                        self.diags.push(Diagnostic::error(
                            "P018",
                            "Unclosed List Literal",
                            "Expected `]` to close list literal.",
                            "Separate elements with `,` and end the list with `]`.",
                            t.span,
                        ));
                        return None;
                    }
                    let close = self.advance();
                    Some(self.program.alloc_expr(Expr {
                        kind: ExprKind::List(items),
                        span: open.span.merge(close.span),
                    }))
                }
            }
            TokenKind::Ident("count")
                if matches!(self.peek(1).kind, TokenKind::Ident("of")) =>
            {
                let count_tok = self.advance();
                self.advance(); // consume `of`
                let target_expr = if self.at(TokenKind::LBracket) {
                    self.parse_primary()?
                } else if matches!(self.current().kind, TokenKind::Ident("args")) {
                    let t = self.advance();
                    self.program.alloc_expr(Expr {
                        kind: ExprKind::Args,
                        span: t.span,
                    })
                } else if let TokenKind::Ident(name) = self.current().kind {
                    let t = self.advance();
                    self.program.alloc_expr(Expr {
                        kind: ExprKind::Var(name),
                        span: t.span,
                    })
                } else {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P025",
                        "Expected List After `count of`",
                        "Expected `[list]` or `list` after `count of`.",
                        "Write `count of [items]`.",
                        t.span,
                    ));
                    return None;
                };
                let span = count_tok.span.merge(self.program.expr(target_expr).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::CountOf(target_expr),
                    span,
                }))
            }
            TokenKind::Ident("map")
                if matches!(self.peek(1).kind, TokenKind::Ident("of")) =>
            {
                let map_tok = self.advance();
                self.advance(); // consume `of`
                let val_tok = self.current();
                let val_ty = match val_tok.kind {
                    TokenKind::Ident("TEXT") | TokenKind::Ident("text") => MapValType::Text,
                    TokenKind::Ident("NUMBER") | TokenKind::NumberKw => MapValType::Number,
                    _ => {
                        self.diags.push(Diagnostic::error(
                            "P036",
                            "Invalid Map Value Type",
                            "`map of` only supports `TEXT` or `NUMBER` values.",
                            "Write `map of TEXT` or `map of NUMBER`.",
                            val_tok.span,
                        ));
                        return None;
                    }
                };
                self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::MapInit(val_ty),
                    span: map_tok.span.merge(val_tok.span),
                }))
            }
            TokenKind::Ident("args") => {
                let t = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Args,
                    span: t.span,
                }))
            }
            TokenKind::Ident("now") if self.peek(1).kind != TokenKind::LParen => {
                let t = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Now,
                    span: t.span,
                }))
            }
            TokenKind::Ident("timestamp") if self.peek(1).kind != TokenKind::LParen => {
                let t = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Timestamp,
                    span: t.span,
                }))
            }
            TokenKind::Ident("os") if self.peek(1).kind != TokenKind::LParen => {
                let t = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Os,
                    span: t.span,
                }))
            }
            TokenKind::Ident("arch") if self.peek(1).kind != TokenKind::LParen => {
                let t = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Arch,
                    span: t.span,
                }))
            }
            TokenKind::Ident("split") if self.peek(1).kind != TokenKind::LParen => {
                let start_tok = self.advance();
                let text = self.parse_additive()?;
                if !matches!(self.current().kind, TokenKind::Ident("by")) {
                    self.diags.push(Diagnostic::error(
                        "P033",
                        "Expected `by` in `split` Expression",
                        "Expected `by` followed by a delimiter after the text to split.",
                        "Write `split [text] by \",\"`.",
                        self.current().span,
                    ));
                    return None;
                }
                self.advance();
                let sep = self.parse_additive()?;
                let span = start_tok.span.merge(self.program.expr(sep).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Split { text, sep },
                    span,
                }))
            }
            TokenKind::Ident("join") if self.peek(1).kind != TokenKind::LParen => {
                let start_tok = self.advance();
                let list = self.parse_additive()?;
                if !matches!(self.current().kind, TokenKind::Ident("with")) {
                    self.diags.push(Diagnostic::error(
                        "P034",
                        "Expected `with` in `join` Expression",
                        "Expected `with` followed by a separator after the list to join.",
                        "Write `join [items] with \", \"`.",
                        self.current().span,
                    ));
                    return None;
                }
                self.advance();
                let sep = self.parse_additive()?;
                let span = start_tok.span.merge(self.program.expr(sep).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Join { list, sep },
                    span,
                }))
            }
            TokenKind::Ident("replace") if self.peek(1).kind != TokenKind::LParen => {
                let start_tok = self.advance();
                let old = self.parse_additive()?;
                if !matches!(self.current().kind, TokenKind::Ident("with")) {
                    self.diags.push(Diagnostic::error(
                        "P035",
                        "Expected `with` in `replace` Expression",
                        "Expected `with` followed by replacement text.",
                        "Write `replace \"old\" with \"new\" in [text]`.",
                        self.current().span,
                    ));
                    return None;
                }
                self.advance();
                let new = self.parse_additive()?;
                if !matches!(self.current().kind, TokenKind::Ident("in")) {
                    self.diags.push(Diagnostic::error(
                        "P036",
                        "Expected `in` in `replace` Expression",
                        "Expected `in` followed by the source text.",
                        "Write `replace \"old\" with \"new\" in [text]`.",
                        self.current().span,
                    ));
                    return None;
                }
                self.advance();
                let text = self.parse_additive()?;
                let span = start_tok.span.merge(self.program.expr(text).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Replace { old, new, text },
                    span,
                }))
            }
            TokenKind::Ident("files") if matches!(self.peek(1).kind, TokenKind::Ident("in")) => {
                let start_tok = self.advance();
                self.advance();
                let dir = self.parse_unary()?;
                let span = start_tok.span.merge(self.program.expr(dir).span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::FilesIn(dir),
                    span,
                }))
            }
            TokenKind::Ident("at") if self.peek(1).kind != TokenKind::LParen => {
                let start_tok = self.advance();
                let index = self.parse_additive()?;
                if !matches!(self.current().kind, TokenKind::Ident("in")) {
                    self.diags.push(Diagnostic::error(
                        "P046",
                        "Expected `in` in `at` Index Expression",
                        "Expected `in` followed by a list after the index.",
                        "Write `at 0 in [items]` or `at [idx] in [items] or \"default\"`.",
                        self.current().span,
                    ));
                    return None;
                }
                self.advance();
                let list = self.parse_unary()?;
                let (default, end_span) = if self.at(TokenKind::Or) {
                    self.advance();
                    let def_expr = self.parse_additive()?;
                    let sp = self.program.expr(def_expr).span;
                    (Some(def_expr), sp)
                } else {
                    (None, self.program.expr(list).span)
                };
                let span = start_tok.span.merge(end_span);
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::ListAt {
                        list,
                        index,
                        default,
                    },
                    span,
                }))
            }
            TokenKind::Ident("do" | "call")
                if token_as_task_name(self.peek(1).kind).is_some()
                    || (matches!(self.peek(1).kind, TokenKind::Ident(_))
                        && self.peek(2).kind == TokenKind::Dot
                        && token_as_task_name(self.peek(3).kind).is_some()) =>
            {
                let kw_tok = self.advance();
                let (namespace, name, name_span) = self.parse_call_target("`call`")?;
                let (args, arg_names, end_span) = if self.at(TokenKind::LParen) {
                    self.parse_arg_list_named("task call")?
                } else {
                    (Vec::new(), Vec::new(), name_span)
                };
                let eid = self.program.alloc_expr(Expr {
                    kind: ExprKind::Call {
                        namespace,
                        name,
                        name_span,
                        args,
                    },
                    span: kw_tok.span.merge(end_span),
                });
                if arg_names.iter().any(|n| n.is_some()) {
                    self.program.expr_arg_names.insert(eid.0, arg_names);
                }
                Some(eid)
            }
            TokenKind::Ident("Some") if self.peek(1).kind == TokenKind::LParen => {
                let tok = self.advance();
                self.advance(); // `(`
                let val = self.parse_expr(true)?;
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P020",
                        "Expected `)` After `Some(...)`",
                        "Expected closing `)` in `Some(...)`.",
                        "Write `Some(value)`.",
                        t.span,
                    ));
                    return None;
                }
                let close = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::OptionSome(val),
                    span: tok.span.merge(close.span),
                }))
            }
            TokenKind::Ident("None") if self.peek(1).kind != TokenKind::LParen => {
                let tok = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::OptionNone,
                    span: tok.span,
                }))
            }
            TokenKind::Ident("Ok") if self.peek(1).kind == TokenKind::LParen => {
                let tok = self.advance();
                self.advance(); // `(`
                let val = self.parse_expr(true)?;
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P020",
                        "Expected `)` After `Ok(...)`",
                        "Expected closing `)` in `Ok(...)`.",
                        "Write `Ok(value)`.",
                        t.span,
                    ));
                    return None;
                }
                let close = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::ResultOk(val),
                    span: tok.span.merge(close.span),
                }))
            }
            TokenKind::Ident("Err") if self.peek(1).kind == TokenKind::LParen => {
                let tok = self.advance();
                self.advance(); // `(`
                let val = self.parse_expr(true)?;
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P020",
                        "Expected `)` After `Err(...)`",
                        "Expected closing `)` in `Err(...)`.",
                        "Write `Err(error)`.",
                        t.span,
                    ));
                    return None;
                }
                let close = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::ResultErr(val),
                    span: tok.span.merge(close.span),
                }))
            }
            TokenKind::Ident(name)
                if name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    && self.peek(1).kind == TokenKind::LParen
                    && (self.peek(2).kind == TokenKind::RParen
                        || (matches!(self.peek(2).kind, TokenKind::Ident(_))
                            && self.peek(3).kind == TokenKind::Colon)) =>
            {
                let name_tok = self.advance();
                self.parse_record_init(None, name, name_tok.span)
            }
            TokenKind::Ident(ns)
                if self.peek(1).kind == TokenKind::Dot
                    && matches!(self.peek(2).kind, TokenKind::Ident(rname) if rname.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
                    && self.peek(3).kind == TokenKind::LParen =>
            {
                let ns_tok = self.advance();
                self.advance(); // `.`
                let rec_tok = self.advance();
                let TokenKind::Ident(rname) = rec_tok.kind else { unreachable!() };
                self.parse_record_init(Some(ns), rname, ns_tok.span.merge(rec_tok.span))
            }
            kind if token_as_task_name(kind).is_some()
                && self.peek(1).kind == TokenKind::LParen =>
            {
                let name = token_as_task_name(kind).unwrap();
                let name_tok = self.advance();
                let (args, close_span) = self.parse_arg_list("task call")?;
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Call {
                        namespace: None,
                        name,
                        name_span: name_tok.span,
                        args,
                    },
                    span: name_tok.span.merge(close_span),
                }))
            }
            TokenKind::Ident(enum_name)
                if self.peek(1).kind == TokenKind::Dot
                    && self.peek(3).kind != TokenKind::LParen
                    && (enum_name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                        || matches!(self.peek(2).kind, TokenKind::Ident(v) if v.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                        || self.peek(3).kind == TokenKind::Dot) =>
            {
                let e_tok = self.advance();
                self.advance(); // `.`
                let v_tok = self.current();
                let TokenKind::Ident(variant_name) = v_tok.kind else {
                    self.diags.push(Diagnostic::error(
                        "P050",
                        "Expected Variant Name After `.`",
                        format!("Expected variant name after `{enum_name}.`."),
                        format!("Write `{enum_name}.VARIANT`."),
                        v_tok.span,
                    ));
                    return None;
                };
                self.advance();
                if self.at(TokenKind::Dot) {
                    if let TokenKind::Ident(v2) = self.peek(1).kind {
                        self.advance(); // `.`
                        let v2_tok = self.advance();
                        return Some(self.program.alloc_expr(Expr {
                            kind: ExprKind::EnumVariant {
                                namespace: Some(enum_name),
                                enum_name: variant_name,
                                enum_span: e_tok.span.merge(v_tok.span),
                                variant_name: v2,
                                variant_span: v2_tok.span,
                            },
                            span: e_tok.span.merge(v2_tok.span),
                        }));
                    }
                }
                if variant_name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') {
                    // Could be Enum.VARIANT or ns.CONST; if enum exists checker handles EnumVariant,
                    // if ns exists checker handles NamespaceConst? Let's emit EnumVariant if uppercase-enum or NamespaceConst!
                    // Actually: Enum names in Chant are PascalCase (`Role.ADMIN`), whereas module aliases are lowercase (`user.MAX_AGE`).
                    if enum_name.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
                        return Some(self.program.alloc_expr(Expr {
                            kind: ExprKind::NamespaceConst {
                                namespace: enum_name,
                                ns_span: e_tok.span,
                                name: variant_name,
                                name_span: v_tok.span,
                            },
                            span: e_tok.span.merge(v_tok.span),
                        }));
                    }
                }
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::EnumVariant {
                        namespace: None,
                        enum_name,
                        enum_span: e_tok.span,
                        variant_name,
                        variant_span: v_tok.span,
                    },
                    span: e_tok.span.merge(v_tok.span),
                }))
            }
            TokenKind::Ident("null" | "nil") => {
                let t = self.advance();
                let kw = match t.kind {
                    TokenKind::Ident(s) => s,
                    _ => "null",
                };
                self.diags.push(Diagnostic::error(
                    "P061",
                    format!("Chant Has No `{kw}`"),
                    format!("Chant forbids implicit `{kw}` values to prevent null-pointer bugs."),
                    "Use an explicit value, `()` for unit, or `Option<T>` (`Some(val)` / `None`) when supported.",
                    t.span,
                ));
                None
            }
            TokenKind::Ident(name) => {
                let t = self.advance();
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Var(name),
                    span: t.span,
                }))
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P020",
                    "Expected Expression",
                    "Expected a value, `[variable]`, or expression here.",
                    "Provide a string, number, boolean (`true`/`false`), list `[...]`, or `[variable]`.",
                    tok.span,
                ));
                None
            }
        }?;
        self.parse_postfix_methods(base_id)
    }

    fn parse_fstr_sub_expr(&mut self, expr_src: &'src str, expr_span: Span) -> Option<ExprId> {
        let sub_tokens = match crate::lexer::tokenize(expr_src) {
            Ok(t) => t,
            Err(mut errs) => {
                for d in &mut errs {
                    d.span = expr_span;
                }
                self.diags.extend(errs);
                return None;
            }
        };
        let mut sub = Parser {
            tokens: &sub_tokens,
            pos: 0,
            program: std::mem::replace(&mut self.program, Program::with_capacity(0, 0)),
            diags: std::mem::take(&mut self.diags),
        };
        let res = sub.parse_expr(true);
        if res.is_some() && !matches!(sub.current().kind, TokenKind::Newline | TokenKind::Eof) {
            sub.diags.push(Diagnostic::error(
                "P020",
                "Unexpected Trailing Token in f-string",
                "Unexpected token after expression inside `{...}` in `f\"...\"`.",
                "Ensure `{...}` contains a single valid expression.",
                expr_span,
            ));
            self.program = sub.program;
            self.diags = sub.diags;
            return None;
        }
        self.program = sub.program;
        self.diags = sub.diags;
        res
    }

    fn parse_postfix_methods(&mut self, mut expr_id: ExprId) -> Option<ExprId> {
        loop {
            if self.at(TokenKind::Question) {
                let q_tok = self.advance();
                let recv_span = self.program.expr(expr_id).span;
                expr_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::Try(expr_id),
                    span: recv_span.merge(q_tok.span),
                });
            } else if self.at(TokenKind::Dot)
                && matches!(self.peek(1).kind, TokenKind::Ident("map_err"))
                && self.peek(2).kind == TokenKind::LParen
            {
                self.advance(); // `.`
                self.advance(); // `map_err`
                self.advance(); // `(`
                let first_tok = self.current();
                let TokenKind::Ident(first_name) = first_tok.kind else {
                    self.diags.push(Diagnostic::error(
                        "P020",
                        "Invalid `map_err` Mapper",
                        "`map_err(...)` expects an enum variant (`AppErr.Fs`) or a task name (`wrap_err`).",
                        "Pass `Enum.Variant` or a task name.",
                        first_tok.span,
                    ));
                    return None;
                };
                self.advance();
                let (mapper, mapper_span) = if self.at(TokenKind::Dot) {
                    self.advance(); // `.`
                    let v_tok = self.current();
                    let TokenKind::Ident(v_name) = v_tok.kind else {
                        self.diags.push(Diagnostic::error(
                            "P050",
                            "Expected Variant Name After `.`",
                            format!("Expected variant name after `{first_name}.`."),
                            format!("Write `{first_name}.VARIANT`."),
                            v_tok.span,
                        ));
                        return None;
                    };
                    self.advance();
                    (
                        crate::ast::MapErrTarget::EnumVariant {
                            enum_name: first_name,
                            variant_name: v_name,
                        },
                        first_tok.span.merge(v_tok.span),
                    )
                } else {
                    (
                        crate::ast::MapErrTarget::TaskName(first_name),
                        first_tok.span,
                    )
                };
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P020",
                        "Expected `)` After `map_err(...)`",
                        "Expected closing `)` in `.map_err(...)`.",
                        "Close with `)`.",
                        t.span,
                    ));
                    return None;
                }
                let close_tok = self.advance();
                let recv_span = self.program.expr(expr_id).span;
                expr_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::MapErr {
                        expr: expr_id,
                        mapper,
                        mapper_span,
                    },
                    span: recv_span.merge(close_tok.span),
                });
            } else if self.at(TokenKind::Dot)
                && matches!(self.peek(1).kind, TokenKind::Ident("unwrap_or"))
                && self.peek(2).kind == TokenKind::LParen
            {
                self.advance(); // `.`
                self.advance(); // `unwrap_or`
                self.advance(); // `(`
                let def_expr = self.parse_expr(true)?;
                if !self.at(TokenKind::RParen) {
                    let t = self.current();
                    self.diags.push(Diagnostic::error(
                        "P020",
                        "Expected `)` After `unwrap_or(...)`",
                        "Expected closing `)` in `.unwrap_or(default)`.",
                        "Close with `)`.",
                        t.span,
                    ));
                    return None;
                }
                let close_tok = self.advance();
                let recv_span = self.program.expr(expr_id).span;
                expr_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::OptionUnwrapOr {
                        expr: expr_id,
                        default: def_expr,
                    },
                    span: recv_span.merge(close_tok.span),
                });
            } else if self.at(TokenKind::Dot)
                && matches!(self.peek(1).kind, TokenKind::Ident("is_ok"))
                && self.peek(2).kind == TokenKind::LParen
                && self.peek(3).kind == TokenKind::RParen
            {
                self.advance(); // `.`
                self.advance(); // `is_ok`
                self.advance(); // `(`
                let close_tok = self.advance(); // `)`
                let recv_span = self.program.expr(expr_id).span;
                expr_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::ResultIsOk(expr_id),
                    span: recv_span.merge(close_tok.span),
                });
            } else if self.at(TokenKind::Dot)
                && matches!(self.peek(1).kind, TokenKind::Number(raw) if raw.bytes().all(|b| b.is_ascii_digit()))
            {
                self.advance(); // `.`
                let i_tok = self.advance();
                let TokenKind::Number(raw) = i_tok.kind else { unreachable!() };
                let index: usize = raw.parse().unwrap_or(usize::MAX);
                let recv_span = self.program.expr(expr_id).span;
                expr_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::TupleIndex {
                        target: expr_id,
                        index,
                        index_span: i_tok.span,
                    },
                    span: recv_span.merge(i_tok.span),
                });
            } else if self.at(TokenKind::Dot)
                && matches!(self.peek(1).kind, TokenKind::Ident(_))
                && self.peek(2).kind != TokenKind::LParen
            {
                self.advance(); // `.`
                let f_tok = self.advance();
                let TokenKind::Ident(field) = f_tok.kind else {
                    unreachable!();
                };
                let recv_span = self.program.expr(expr_id).span;
                expr_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::FieldAccess {
                        target: expr_id,
                        field,
                        field_span: f_tok.span,
                    },
                    span: recv_span.merge(f_tok.span),
                });
            } else if self.at(TokenKind::Dot)
                && token_as_task_name(self.peek(1).kind).is_some()
                && self.peek(2).kind == TokenKind::LParen
            {
                self.advance(); // `.`
                let m_tok = self.current();
                let method_name = token_as_task_name(m_tok.kind).unwrap();
                self.advance();
                let (mut rest_args, mut rest_names, close_span) =
                    self.parse_arg_list_named("method call")?;
                let mut all_args = Vec::with_capacity(1 + rest_args.len());
                all_args.push(expr_id);
                all_args.append(&mut rest_args);
                let mut all_names = Vec::with_capacity(1 + rest_names.len());
                all_names.push(None);
                all_names.append(&mut rest_names);
                let recv_span = self.program.expr(expr_id).span;
                let eid = self.program.alloc_expr(Expr {
                    kind: ExprKind::Call {
                        namespace: None,
                        name: method_name,
                        name_span: m_tok.span,
                        args: all_args,
                    },
                    span: recv_span.merge(close_span),
                });
                if all_names.iter().any(|n| n.is_some()) {
                    self.program.expr_arg_names.insert(eid.0, all_names);
                }
                expr_id = eid;
            } else if self.at(TokenKind::LBracket) {
                self.advance(); // `[`
                let start = if self.at(TokenKind::DotDot) {
                    None
                } else {
                    Some(self.parse_expr(true)?)
                };
                if !self.at(TokenKind::DotDot) {
                    let tok = self.current();
                    self.diags.push(Diagnostic::error(
                        "P054",
                        "Expected `..` in Slice Range",
                        "Slice indexing requires a `..` range (`[start..end]`, `[start..]`, `[..end]`, or `[..]`).",
                        "Use `s[0..5]` for a zero-copy slice or `get [list][idx]` for list indexing.",
                        tok.span,
                    ));
                    return None;
                }
                self.advance(); // `..`
                let end = if self.at(TokenKind::RBracket) {
                    None
                } else {
                    Some(self.parse_expr(true)?)
                };
                if !self.at(TokenKind::RBracket) {
                    let tok = self.current();
                    self.diags.push(Diagnostic::error(
                        "P055",
                        "Expected `]` After Slice Range",
                        "Slice range expression must end with `]`.",
                        "Close the slice range with `]`, e.g. `s[start..end]`.",
                        tok.span,
                    ));
                    return None;
                }
                let close_tok = self.advance();
                let recv_span = self.program.expr(expr_id).span;
                expr_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::SliceRange { target: expr_id, start, end },
                    span: recv_span.merge(close_tok.span),
                });
            } else {
                break;
            }
        }
        Some(expr_id)
    }
}

fn token_as_task_name<'src>(kind: TokenKind<'src>) -> Option<&'src str> {
    match kind {
        TokenKind::Ident(s) => Some(s),
        TokenKind::Add => Some("add"),
        TokenKind::Remove => Some("remove"),
        TokenKind::Find => Some("find"),
        TokenKind::Read => Some("read"),
        TokenKind::Write => Some("write"),
        TokenKind::Run => Some("run"),
        _ => None,
    }
}

fn parse_extract_template<'src>(
    raw: &'src str,
    span: Span,
) -> Result<(Vec<&'src str>, Vec<&'src str>), Diagnostic> {
    let bytes = raw.as_bytes();
    let mut literals = Vec::new();
    let mut keys: Vec<&'src str> = Vec::new();
    let mut i = 0usize;
    let mut lit_start = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'}' {
            return Err(Diagnostic::error(
                "P041",
                "Stray `}` in `extract` Template",
                "Found unmatched `}` inside `extract` pattern template.",
                "Wrap field names cleanly as `{field_name}`.",
                span,
            ));
        }
        if bytes[i] == b'{' {
            let lit = &raw[lit_start..i];
            if !keys.is_empty() && lit.is_empty() {
                return Err(Diagnostic::error(
                    "P041",
                    "Adjacent Placeholders Require Literal Separator",
                    "Two `{placeholder}` fields in `extract` cannot appear back-to-back without a literal delimiter.",
                    "Place a literal separator such as space, `=`, or `:` between `{placeholders}`.",
                    span,
                ));
            }
            literals.push(lit);

            let key_start = i + 1;
            let mut close_pos = None;
            let mut j = key_start;
            while j < bytes.len() {
                if bytes[j] == b'}' {
                    close_pos = Some(j);
                    break;
                }
                if bytes[j] == b'{' {
                    return Err(Diagnostic::error(
                        "P041",
                        "Nested `{` Inside Placeholder",
                        "Placeholders in `extract` cannot contain nested `{` braces.",
                        "Close the first `{placeholder}` before starting another.",
                        span,
                    ));
                }
                j += 1;
            }
            let Some(end) = close_pos else {
                return Err(Diagnostic::error(
                    "P041",
                    "Unclosed Placeholder `{` in `extract` Template",
                    "Found `{` without a matching `}` inside `extract` pattern template.",
                    "Close the placeholder name like `{ip}` or `{status}`.",
                    span,
                ));
            };

            let key = raw[key_start..end].trim();
            let valid_ident = !key.is_empty()
                && key
                    .bytes()
                    .enumerate()
                    .all(|(idx, b)| {
                        if idx == 0 {
                            b.is_ascii_alphabetic() || b == b'_'
                        } else {
                            b.is_ascii_alphanumeric() || b == b'_'
                        }
                    });
            if !valid_ident {
                return Err(Diagnostic::error(
                    "P041",
                    "Invalid Placeholder Name in `extract` Template",
                    format!("Placeholder `{{{key}}}` is not a valid identifier."),
                    "Use an alphanumeric identifier such as `{ip}` or `{status_code}`.",
                    span,
                ));
            }
            if keys.contains(&key) {
                return Err(Diagnostic::error(
                    "P041",
                    "Duplicate Placeholder in `extract` Template",
                    format!("Placeholder `{{{key}}}` appears more than once in `extract` template."),
                    "Give every captured placeholder a unique field name.",
                    span,
                ));
            }

            keys.push(key);
            i = end + 1;
            lit_start = i;
            continue;
        }
        i += 1;
    }

    if keys.is_empty() {
        return Err(Diagnostic::error(
            "P041",
            "No `{placeholder}` Found in `extract` Template",
            "An `extract` pattern must include at least one `{field}` placeholder to capture.",
            "Add a placeholder, e.g. `extract \"IP={ip}\" from [line] into [fields] or skip`.",
            span,
        ));
    }

    literals.push(&raw[lit_start..]);
    Ok((literals, keys))
}

/// Strips one leading newline after `"""` and dedents common leading whitespace using zero-copy slices.
fn dedent_raw_str<'src>(raw: &'src str) -> Vec<InterpPart<'src>> {
    let trimmed = raw
        .strip_prefix("\r\n")
        .or_else(|| raw.strip_prefix('\n'))
        .unwrap_or(raw);
    let mut lines: Vec<&'src str> = trimmed
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if lines.len() > 1
        && lines
            .last()
            .is_some_and(|last| last.bytes().all(|b| b == b' ' || b == b'\t'))
    {
        lines.pop();
    }
    let min_indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.bytes().take_while(|&b| b == b' ' || b == b'\t').count())
        .min()
        .unwrap_or(0);
    let mut parts = Vec::with_capacity(lines.len() * 2);
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            parts.push(InterpPart::Lit("\n"));
        }
        let cut = min_indent.min(line.len());
        let slice = &line[cut..];
        if !slice.is_empty() || lines.len() == 1 {
            parts.push(InterpPart::Lit(slice));
        }
    }
    if parts.is_empty() {
        parts.push(InterpPart::Lit(""));
    }
    parts
}



