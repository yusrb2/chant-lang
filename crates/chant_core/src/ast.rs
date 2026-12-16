use std::fmt;

use crate::lexer::InterpPart;
use crate::span::Span;

/// Compact index into `Program::exprs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExprId(pub u32);

/// Compact index into `Program::stmts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StmtId(pub u32);

/// Element types permitted inside a homogeneous Chant `LIST`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElemType {
    Text,
    Number,
    Flag,
}

impl ElemType {
    /// Converts a scalar element type into its corresponding [`Type`].
    #[inline]
    pub const fn to_type(self) -> Type {
        match self {
            ElemType::Text => Type::Text,
            ElemType::Number => Type::Number,
            ElemType::Flag => Type::Flag,
        }
    }

    /// Converts a [`Type`] into an [`ElemType`], returning `None` for nested lists.
    #[inline]
    pub const fn from_type(ty: Type) -> Option<Self> {
        match ty {
            Type::Text => Some(ElemType::Text),
            Type::Number => Some(ElemType::Number),
            Type::Flag => Some(ElemType::Flag),
            Type::List(_) | Type::MapText | Type::MapNumber => None,
        }
    }
}

/// Value types permitted inside a homogeneous Chant `MAP<TEXT, V>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapValType {
    Text,
    Number,
}

impl MapValType {
    /// Converts a map value type into its corresponding scalar [`Type`].
    #[inline]
    pub const fn to_type(self) -> Type {
        match self {
            MapValType::Text => Type::Text,
            MapValType::Number => Type::Number,
        }
    }
}

/// The strictly locked core types in Chant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Text,
    Number,
    List(Option<ElemType>),
    Flag,
    MapText,
    MapNumber,
}

impl Type {
    /// Returns the visual CLI type badge for this type.
    #[inline]
    pub const fn badge(self) -> &'static str {
        match self {
            Type::Text => "[TEXT]",
            Type::Number => "[NUMBER]",
            Type::List(_) => "[LIST]",
            Type::Flag => "[FLAG]",
            Type::MapText | Type::MapNumber => "[MAP]",
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Text => f.write_str("TEXT"),
            Type::Number => f.write_str("NUMBER"),
            Type::List(None) => f.write_str("LIST"),
            Type::List(Some(ElemType::Text)) => f.write_str("LIST<TEXT>"),
            Type::List(Some(ElemType::Number)) => f.write_str("LIST<NUMBER>"),
            Type::List(Some(ElemType::Flag)) => f.write_str("LIST<FLAG>"),
            Type::Flag => f.write_str("FLAG"),
            Type::MapText => f.write_str("MAP<TEXT, TEXT>"),
            Type::MapNumber => f.write_str("MAP<TEXT, NUMBER>"),
        }
    }
}

/// Flat arena-backed AST for a Chant program.
#[derive(Debug, Clone)]
pub struct Program<'src> {
    pub exprs: Vec<Expr<'src>>,
    pub stmts: Vec<Stmt<'src>>,
    pub root: Vec<StmtId>,
}

impl<'src> Program<'src> {
    /// Creates an empty program arena.
    pub fn new() -> Self {
        Self::with_capacity(0, 0)
    }

    /// Creates an empty program arena pre-sized for expected expression and statement counts.
    pub fn with_capacity(expr_cap: usize, stmt_cap: usize) -> Self {
        Self {
            exprs: Vec::with_capacity(expr_cap),
            stmts: Vec::with_capacity(stmt_cap),
            root: Vec::with_capacity(stmt_cap),
        }
    }

    /// Allocates an expression node and returns its handle.
    #[inline]
    pub fn alloc_expr(&mut self, expr: Expr<'src>) -> ExprId {
        let id = ExprId(self.exprs.len() as u32);
        self.exprs.push(expr);
        id
    }

    /// Allocates a statement node and returns its handle.
    #[inline]
    pub fn alloc_stmt(&mut self, stmt: Stmt<'src>) -> StmtId {
        let id = StmtId(self.stmts.len() as u32);
        self.stmts.push(stmt);
        id
    }

    /// Borrows an expression node by ID.
    #[inline]
    pub fn expr(&self, id: ExprId) -> &Expr<'src> {
        &self.exprs[id.0 as usize]
    }

    /// Borrows a statement node by ID.
    #[inline]
    pub fn stmt(&self, id: StmtId) -> &Stmt<'src> {
        &self.stmts[id.0 as usize]
    }
}

impl<'src> Default for Program<'src> {
    fn default() -> Self {
        Self::new()
    }
}

/// Expression AST node.
#[derive(Debug, Clone)]
pub struct Expr<'src> {
    pub kind: ExprKind<'src>,
    pub span: Span,
}

/// Unary operator variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
    Trim,
}

/// Binary operator variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Is,
    Has,
    Contains,
    StartsWith,
    EndsWith,
}

/// Expression variants.
#[derive(Debug, Clone)]
pub enum ExprKind<'src> {
    Str {
        raw: &'src str,
        parts: Vec<InterpPart<'src>>,
    },
    Num {
        value: f64,
        raw: &'src str,
    },
    Bool(bool),
    List(Vec<ExprId>),
    MapInit(MapValType),
    Var(&'src str),
    Args,
    Unary {
        op: UnaryOp,
        expr: ExprId,
    },
    Binary {
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
    },
    IsEmpty(ExprId),
    IsNotEmpty(ExprId),
    CountOf(ExprId),
    Exists(ExprId),
    NotExists(ExprId),
    Call {
        name: &'src str,
        name_span: Span,
        args: Vec<ExprId>,
    },
    Now,
    Timestamp,
    Os,
    Arch,
    Split {
        text: ExprId,
        sep: ExprId,
    },
    Join {
        list: ExprId,
        sep: ExprId,
    },
    Replace {
        old: ExprId,
        new: ExprId,
        text: ExprId,
    },
    FilesIn(ExprId),
    ListAt {
        list: ExprId,
        index: ExprId,
        default: Option<ExprId>,
    },
}

/// Typed parameter inside a `task` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskParam<'src> {
    pub name: &'src str,
    pub name_span: Span,
    pub ty: Type,
    pub ty_span: Span,
}

/// Statement AST node.
#[derive(Debug, Clone)]
pub struct Stmt<'src> {
    pub kind: StmtKind<'src>,
    pub span: Span,
}

/// Assignment operator variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    AddAssign,
    Inc,
}

/// Mandatory failure guard attached to risky operations.
#[derive(Debug, Clone)]
pub enum Guard {
    Stop {
        message: ExprId,
        span: Span,
    },
    Skip {
        span: Span,
    },
    Block {
        body: Vec<StmtId>,
        span: Span,
    },
}

/// Read/capture granularity mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMode {
    Text,
    Lines,
}

/// Time unit for `sleep <expr> ms|s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepUnit {
    Ms,
    Sec,
}

/// Loop bound mode for `repeat forever:` or `repeat <expr> times:`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatKind {
    Forever,
    Times(ExprId),
}

/// Statement variants.
#[derive(Debug, Clone)]
pub enum StmtKind<'src> {
    Decl {
        mutable: bool,
        name: &'src str,
        name_span: Span,
        value: ExprId,
    },
    Assign {
        name: &'src str,
        name_span: Span,
        op: AssignOp,
        value: Option<ExprId>,
    },
    Ask {
        prompt: ExprId,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
    ToNumber {
        source: &'src str,
        source_span: Span,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
    Show {
        value: ExprId,
    },
    Calc {
        expr: ExprId,
        target: &'src str,
        target_span: Span,
        allow_any_type: bool,
    },
    If {
        cond: ExprId,
        then_body: Vec<StmtId>,
        else_body: Option<Vec<StmtId>>,
        inline: bool,
    },
    Stop {
        message: ExprId,
    },
    Exit {
        code: ExprId,
    },
    Sleep {
        duration: ExprId,
        unit: SleepUnit,
    },
    Break,
    Skip,
    Add {
        value: ExprId,
        list: &'src str,
        list_span: Span,
    },
    Remove {
        value: ExprId,
        list: &'src str,
        list_span: Span,
    },
    Each {
        item: &'src str,
        item_span: Span,
        list: &'src str,
        list_span: Span,
        body: Vec<StmtId>,
    },
    Repeat {
        kind: RepeatKind,
        body: Vec<StmtId>,
    },
    Run {
        command: ExprId,
        target: Option<(&'src str, Span)>,
        guard: Option<Guard>,
    },
    RunExec {
        args: ExprId,
        guard: Option<Guard>,
    },
    Env {
        name: ExprId,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
    Read {
        mode: ReadMode,
        path: ExprId,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
    Write {
        content: ExprId,
        path: ExprId,
        append: bool,
        guard: Option<Guard>,
    },
    Capture {
        mode: ReadMode,
        command: ExprId,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
    Arg {
        index: ExprId,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
    Task {
        name: &'src str,
        name_span: Span,
        params: Vec<TaskParam<'src>>,
        return_ty: Option<Type>,
        return_span: Option<Span>,
        body: Vec<StmtId>,
    },
    Do {
        name: &'src str,
        name_span: Span,
    },
    Call {
        name: &'src str,
        name_span: Span,
        args: Vec<ExprId>,
    },
    Return {
        value: Option<ExprId>,
    },
    Import {
        path: &'src str,
        path_span: Span,
    },
    MapSet {
        map: &'src str,
        map_span: Span,
        key: ExprId,
        value: ExprId,
    },
    MapRemove {
        map: &'src str,
        map_span: Span,
        key: ExprId,
    },
    MapGet {
        map: &'src str,
        map_span: Span,
        key: ExprId,
        target: &'src str,
        target_span: Span,
        default_val: Option<ExprId>,
        guard: Option<Guard>,
    },
    Extract {
        template: &'src str,
        template_span: Span,
        literals: Vec<&'src str>,
        keys: Vec<&'src str>,
        source: ExprId,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
}
