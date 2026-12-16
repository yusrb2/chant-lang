use crate::ast::{
    AssignOp, BinOp, ElemType, Expr, ExprId, ExprKind, Guard, MapValType, Program, ReadMode,
    RepeatKind, SleepUnit, Stmt, StmtId, StmtKind, TaskParam, Type, UnaryOp,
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
            let (msg, msg_span) = if self.at(TokenKind::Newline)
                || self.at(TokenKind::Dedent)
                || self.at(TokenKind::Eof)
            {
                let msg_id = self.program.alloc_expr(Expr {
                    kind: ExprKind::Str {
                        raw: "Operation failed",
                        parts: vec![InterpPart::Lit("Operation failed")],
                    },
                    span: stop_tok.span,
                });
                (msg_id, stop_tok.span)
            } else {
                let msg_id = self.parse_expr(true)?;
                let span = self.program.expr(msg_id).span;
                (msg_id, span)
            };
            return Some(Ok(Some(Guard::Stop {
                message: msg,
                span: or_tok.span.merge(msg_span),
            })));
        }
        if self.at(TokenKind::Skip) {
            let skip_tok = self.advance();
            return Some(Ok(Some(Guard::Skip {
                span: or_tok.span.merge(skip_tok.span),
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

        let tok = self.current();
        self.diags.push(Diagnostic::error(
            "P008",
            "Invalid `or` Guard Clause",
            "Expected `stop \"...\"`, `skip`, or `:` after `or`.",
            "Write `or stop \"Error message\"`, `or skip`, or an `or:` fallback block.",
            tok.span,
        ));
        None
    }

    fn parse_stmt(&mut self) -> Option<StmtId> {
        let tok = self.current();
        match tok.kind {
            TokenKind::Mut => self.parse_mut_decl(),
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
            TokenKind::Ident("task")
                if !matches!(
                    self.peek(1).kind,
                    TokenKind::Colon | TokenKind::Eq | TokenKind::PlusEq | TokenKind::PlusPlus
                ) =>
            {
                self.parse_task()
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
                self.parse_repeat()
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
            TokenKind::Each => self.parse_each(),
            TokenKind::Skip => {
                let t = self.advance();
                if !self.expect_line_end("`skip`") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Skip,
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
            _ => {
                self.advance();
                self.diags.push(Diagnostic::error(
                    "P010",
                    "Unexpected Statement Start",
                    "Cannot start a statement with this token.",
                    "Start statements with a variable declaration (`name: ...`), `ask`, `to number`, `calc`, `show`, `if`, `run`, or `stop`.",
                    tok.span,
                ));
                None
            }
        }
    }

    fn parse_mut_decl(&mut self) -> Option<StmtId> {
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
                    "Expected Variable Name After `mut`",
                    "Expected an identifier after `mut`.",
                    "Write `mut counter: 0`.",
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
                format!("Write `mut {name}: <value>`."),
                t.span,
            ));
            return None;
        }
        self.advance();

        let value = self.parse_expr(true)?;
        let end_span = self.program.expr(value).span;
        if !self.expect_line_end("mutable declaration") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Decl {
                mutable: true,
                name,
                name_span: name_tok.span,
                value,
            },
            span: mut_tok.span.merge(end_span),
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
                let value = self.parse_expr(true)?;
                let end_span = self.program.expr(value).span;
                if !self.expect_line_end("declaration") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Decl {
                        mutable: false,
                        name,
                        name_span: name_tok.span,
                        value,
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
            TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof => {
                if !self.expect_line_end("task invocation") {
                    return None;
                }
                Some(self.program.alloc_stmt(Stmt {
                    kind: StmtKind::Do {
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
            | Some(Guard::Block { span, .. }) => *span,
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
        if !self.at(TokenKind::NumberKw) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P014",
                "Expected `number` After `to`",
                "Conversion syntax is `to number [<source>] -> [<target>] or ...`.",
                "Write `to number [raw] -> [num] or stop \"Must be a number\"`.",
                t.span,
            ));
            return None;
        }
        self.advance();

        let (source, source_span) = self.expect_bracketed_ident("`to number` source")?;
        if !self.expect_arrow("`to number` conversion") {
            return None;
        }
        let (target, target_span) = self.expect_bracketed_ident("`to number` target")?;
        let guard = match self.parse_optional_guard()? {
            Ok(g) => g,
            Err(()) => return None,
        };
        let end_span = match &guard {
            Some(Guard::Stop { span, .. })
            | Some(Guard::Skip { span })
            | Some(Guard::Block { span, .. }) => *span,
            None => target_span,
        };
        if !matches!(guard, Some(Guard::Block { .. }))
            && !self.expect_line_end("`to number` statement")
        {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::ToNumber {
                source,
                source_span,
                target,
                target_span,
                guard,
            },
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
                kind: StmtKind::Break,
                span: stop_tok.span,
            }));
        }
        let message = self.parse_expr(true)?;
        let end_span = self.program.expr(message).span;
        if !self.expect_line_end("`stop` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Stop { message },
            span: stop_tok.span.merge(end_span),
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

    fn parse_each(&mut self) -> Option<StmtId> {
        let each_tok = self.advance();
        let item_tok = self.current();
        let item = match item_tok.kind {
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
                    item_tok.span,
                ));
                return None;
            }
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

        let (list, list_span) = self.expect_var_target("`each` list")?;
        let body = self.parse_block("`each` loop")?;
        let end_span = body
            .last()
            .map(|id| self.program.stmt(*id).span)
            .unwrap_or(list_span);

        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Each {
                item,
                item_span: item_tok.span,
                list,
                list_span,
                body,
            },
            span: each_tok.span.merge(end_span),
        }))
    }

    fn parse_repeat(&mut self) -> Option<StmtId> {
        let rep_tok = self.advance();
        let (kind, header_end) = if matches!(self.current().kind, TokenKind::Ident("forever")) {
            let f_tok = self.advance();
            (RepeatKind::Forever, f_tok.span)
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
                    "Expected `forever` or `<count> times` After `repeat`",
                    "A `repeat` loop must specify either `repeat forever:` or `repeat <number> times:`.",
                    "Write `repeat forever:` for a continuous loop or `repeat 10 times:` for a counted loop.",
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
            kind: StmtKind::Repeat { kind, body },
            span: rep_tok.span.merge(end_span),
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
                Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. },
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
        if let Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) =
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
        if !matches!(self.current().kind, TokenKind::Ident("into")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P035",
                "Expected `into` in `env` Statement",
                "Environment variable syntax is `env <name> into [target] or ...`.",
                "Write `env \"HOME\" into [home_dir] or stop \"HOME is unset\"`.",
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
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) => {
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
        if !matches!(self.current().kind, TokenKind::Ident("into")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P028",
                "Expected `into` in `read` Statement",
                "File read syntax is `read text|lines from <path> into [target] or ...`.",
                "Add `into [variable]` after the file path.",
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
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) => {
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
        if let Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) =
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
        if !matches!(self.current().kind, TokenKind::Ident("into")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P031",
                "Expected `into` in `capture` Statement",
                "Capture syntax is `capture text|lines from <cmd> into [target] or ...`.",
                "Add `into [variable]` after the command.",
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
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) => {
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
        if !matches!(self.current().kind, TokenKind::Ident("into")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P032",
                "Expected `into` in `arg` Statement",
                "CLI argument syntax is `arg <index> into [target] or ...`.",
                "Write `arg 1 into [input] or stop \"Usage: ...\"`.",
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
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) => {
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
        let (map, map_span) = self.expect_var_target("`get` source map")?;
        if !self.at(TokenKind::LBracket) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P037",
                "Expected `[key]` After Map Name",
                "Map lookup syntax is `get <map>[\"key\"] or <default> into [target]` or `get <map>[\"key\"] into [target] or <guard>`.",
                format!("Write `get {map}[\"key\"] or 0 into [val]`."),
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

        if self.at(TokenKind::Or) {
            self.advance();
            let default_val = self.parse_expr(false)?;
            if !matches!(self.current().kind, TokenKind::Ident("into")) {
                let t = self.current();
                self.diags.push(Diagnostic::error(
                    "P039",
                    "Expected `into` After Default Value in `get`",
                    "Map default lookup syntax is `get <map>[<key>] or <default> into [target]`.",
                    "Add `into [variable]` after the default value.",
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

        if !matches!(self.current().kind, TokenKind::Ident("into")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P039",
                "Expected `or <default>` or `into [target]` in `get`",
                "Map lookup syntax is `get <map>[<key>] or <default> into [target]` or `get <map>[<key>] into [target] or <guard>`.",
                "Provide a default fallback or an `into [target] or stop/skip` clause.",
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
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) => {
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
        if !matches!(self.current().kind, TokenKind::Ident("into")) {
            let t = self.current();
            self.diags.push(Diagnostic::error(
                "P043",
                "Expected `into` in `extract` Statement",
                "Extract syntax is `extract \"<template>\" from <text> into [map] or ...`.",
                "Add `into [fields]` after the source text expression.",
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
            Some(Guard::Stop { span, .. } | Guard::Skip { span } | Guard::Block { span, .. }) => {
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

    fn parse_type_annotation(&mut self) -> Option<(Type, Span)> {
        let tok = self.current();
        match tok.kind {
            TokenKind::NumberKw => {
                self.advance();
                Some((Type::Number, tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("NUMBER") => {
                self.advance();
                Some((Type::Number, tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("TEXT") => {
                self.advance();
                Some((Type::Text, tok.span))
            }
            TokenKind::Ident(s) if s.eq_ignore_ascii_case("FLAG") => {
                self.advance();
                Some((Type::Flag, tok.span))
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
                    Some((Type::List(Some(elem)), tok.span.merge(close_tok.span)))
                } else {
                    Some((Type::List(None), tok.span))
                }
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
                Some((map_ty, tok.span.merge(close_tok.span)))
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "P042",
                    "Expected Chant Type Annotation",
                    "Expected a valid Chant type (`TEXT`, `NUMBER`, `FLAG`, `LIST<...>`, or `MAP<TEXT, ...>`).",
                    "Use `TEXT`, `NUMBER`, `FLAG`, `LIST<TEXT>`, or `MAP<TEXT, NUMBER>`.",
                    tok.span,
                ));
                None
            }
        }
    }

    fn parse_arg_list(&mut self, context: &str) -> Option<(Vec<ExprId>, Span)> {
        self.advance(); // consume `(`
        let mut args = Vec::new();
        if !self.at(TokenKind::RParen) {
            loop {
                let expr = self.parse_expr(true)?;
                args.push(expr);
                if self.at(TokenKind::Comma) {
                    self.advance();
                    if self.at(TokenKind::RParen) {
                        break;
                    }
                } else {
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
        Some((args, close.span))
    }

    fn parse_task(&mut self) -> Option<StmtId> {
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

        let mut params = Vec::new();
        if self.at(TokenKind::LParen) {
            self.advance();
            if !self.at(TokenKind::RParen) {
                loop {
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
                    params.push(TaskParam {
                        name: p_name,
                        name_span: p_tok.span,
                        ty,
                        ty_span,
                    });
                    if self.at(TokenKind::Comma) {
                        self.advance();
                        if self.at(TokenKind::RParen) {
                            break;
                        }
                    } else {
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
                name,
                name_span: name_tok.span,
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
        let name_tok = self.current();
        let Some(name) = token_as_task_name(name_tok.kind) else {
            self.diags.push(Diagnostic::error(
                "P034",
                "Expected Task Name After `do`",
                "Task invocation syntax is `do <task_name>` or `do <task_name>(...)`.",
                "Write `do greet`.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();
        if self.at(TokenKind::LParen) {
            let (args, end_span) = self.parse_arg_list("`do` statement")?;
            if !self.expect_line_end("`do` statement") {
                return None;
            }
            return Some(self.program.alloc_stmt(Stmt {
                kind: StmtKind::Call {
                    name,
                    name_span: name_tok.span,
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
                name,
                name_span: name_tok.span,
            },
            span: do_tok.span.merge(name_tok.span),
        }))
    }

    fn parse_call_stmt(&mut self) -> Option<StmtId> {
        let call_tok = self.advance();
        let name_tok = self.current();
        let Some(name) = token_as_task_name(name_tok.kind) else {
            self.diags.push(Diagnostic::error(
                "P034",
                "Expected Task Name After `call`",
                "Task call syntax is `call <task_name>(...)`.",
                "Write `call log_msg(\"INFO\", \"Ready\")`.",
                name_tok.span,
            ));
            return None;
        };
        self.advance();
        let (args, end_span) = if self.at(TokenKind::LParen) {
            self.parse_arg_list("`call` statement")?
        } else {
            (Vec::new(), name_tok.span)
        };
        if !self.expect_line_end("`call` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Call {
                name,
                name_span: name_tok.span,
                args,
            },
            span: call_tok.span.merge(end_span),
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
        if !self.expect_line_end("`import` statement") {
            return None;
        }
        Some(self.program.alloc_stmt(Stmt {
            kind: StmtKind::Import {
                path,
                path_span: path_tok.span,
            },
            span: imp_tok.span.merge(path_tok.span),
        }))
    }

    fn parse_if(&mut self) -> Option<StmtId> {
        let if_tok = self.advance();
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
                            kind: StmtKind::Break,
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
                        kind: StmtKind::Skip,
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
        let mut lhs = self.parse_additive()?;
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
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.current().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_unary()?;
            let span = self.program.expr(lhs).span.merge(self.program.expr(rhs).span);
            lhs = self.program.alloc_expr(Expr {
                kind: ExprKind::Binary { op, lhs, rhs },
                span,
            });
        }
        Some(lhs)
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
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<ExprId> {
        let tok = self.current();
        match tok.kind {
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
                self.advance();
                let inner = self.parse_expr(true)?;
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
                Some(inner)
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
            TokenKind::Ident("do") if token_as_task_name(self.peek(1).kind).is_some() => {
                let do_tok = self.advance();
                let name = token_as_task_name(self.current().kind).unwrap();
                let name_tok = self.advance();
                let (args, end_span) = if self.at(TokenKind::LParen) {
                    self.parse_arg_list("`do` call")?
                } else {
                    (Vec::new(), name_tok.span)
                };
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Call {
                        name,
                        name_span: name_tok.span,
                        args,
                    },
                    span: do_tok.span.merge(end_span),
                }))
            }
            kind if token_as_task_name(kind).is_some()
                && self.peek(1).kind == TokenKind::LParen =>
            {
                let name = token_as_task_name(kind).unwrap();
                let name_tok = self.advance();
                let (args, close_span) = self.parse_arg_list("task call")?;
                Some(self.program.alloc_expr(Expr {
                    kind: ExprKind::Call {
                        name,
                        name_span: name_tok.span,
                        args,
                    },
                    span: name_tok.span.merge(close_span),
                }))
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
        }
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


