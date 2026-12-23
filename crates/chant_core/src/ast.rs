use std::fmt;

use crate::diagnostics::Diagnostic;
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
            Type::List(_)
            | Type::MapText
            | Type::MapNumber
            | Type::Enum(_)
            | Type::Record(_)
            | Type::Tuple(_)
            | Type::Slice
            | Type::Unit
            | Type::Option(_)
            | Type::Result { .. } => None,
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
    Enum(u16),
    Record(u16),
    Tuple(u16),
    Slice,
    Unit,
    Option(ScalarType),
    Result { ok: ScalarType, err: ScalarType },
}

/// Compact scalar/enum/slice/unit type usable inside `Result<T, E>` while keeping `Type: Copy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScalarType {
    Text,
    Number,
    Flag,
    Slice,
    Enum(u16),
    Record(u16),
    Tuple(u16),
    Unit,
}

impl ScalarType {
    #[inline]
    pub const fn to_type(self) -> Type {
        match self {
            ScalarType::Text => Type::Text,
            ScalarType::Number => Type::Number,
            ScalarType::Flag => Type::Flag,
            ScalarType::Slice => Type::Slice,
            ScalarType::Enum(id) => Type::Enum(id),
            ScalarType::Record(id) => Type::Record(id),
            ScalarType::Tuple(id) => Type::Tuple(id),
            ScalarType::Unit => Type::Unit,
        }
    }

    #[inline]
    pub const fn from_type(ty: Type) -> Option<Self> {
        match ty {
            Type::Text => Some(ScalarType::Text),
            Type::Number => Some(ScalarType::Number),
            Type::Flag => Some(ScalarType::Flag),
            Type::Slice => Some(ScalarType::Slice),
            Type::Enum(id) => Some(ScalarType::Enum(id)),
            Type::Record(id) => Some(ScalarType::Record(id)),
            Type::Tuple(id) => Some(ScalarType::Tuple(id)),
            Type::Unit => Some(ScalarType::Unit),
            Type::List(_) | Type::MapText | Type::MapNumber | Type::Option(_) | Type::Result { .. } => None,
        }
    }
}

/// Scalar type annotation inside `Result<T, E>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarTypeSpec<'src> {
    Known(Type),
    Named(&'src str),
    Namespaced(&'src str, &'src str),
}

impl<'src> fmt::Display for ScalarTypeSpec<'src> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScalarTypeSpec::Known(ty) => fmt::Display::fmt(ty, f),
            ScalarTypeSpec::Named(name) => f.write_str(name),
            ScalarTypeSpec::Namespaced(ns, name) => write!(f, "{ns}.{name}"),
        }
    }
}

/// Source-level type annotation before enum name resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeSpec<'src> {
    Known(Type),
    Named(&'src str),
    Namespaced(&'src str, &'src str),
    Option(ScalarTypeSpec<'src>),
    Result(ScalarTypeSpec<'src>, ScalarTypeSpec<'src>),
    Tuple(u32),
}

impl<'src> fmt::Display for TypeSpec<'src> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TypeSpec::Known(ty) => fmt::Display::fmt(ty, f),
            TypeSpec::Named(name) => f.write_str(name),
            TypeSpec::Namespaced(ns, name) => write!(f, "{ns}.{name}"),
            TypeSpec::Option(inner) => write!(f, "Option<{inner}>"),
            TypeSpec::Result(ok, err) => write!(f, "Result<{ok}, {err}>"),
            TypeSpec::Tuple(id) => write!(f, "Tuple#{id}"),
        }
    }
}

/// Resolved lightweight enum definition carried from checker through IR to C codegen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDef {
    pub name: String,
    pub variants: Vec<String>,
    pub derive: DeriveFlags,
}

/// Resolved field in a nominal `record` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordField {
    pub name: String,
    pub ty: Type,
}

/// Resolved nominal `record` definition carried from checker through IR to C codegen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordDef {
    pub name: String,
    pub fields: Vec<RecordField>,
}

/// Field declaration inside an AST `record` statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordFieldDecl<'src> {
    pub name: &'src str,
    pub name_span: Span,
    pub ty: TypeSpec<'src>,
    pub ty_span: Span,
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
            Type::Enum(_) => "[ENUM]",
            Type::Record(_) => "[RECORD]",
            Type::Tuple(_) => "[TUPLE]",
            Type::Slice => "[SLICE]",
            Type::Unit => "[UNIT]",
            Type::Option(_) => "[OPTION]",
            Type::Result { .. } => "[RESULT]",
        }
    }

    /// Returns `true` for zero-sized types (`()` / `Unit`) that occupy 0 bytes at runtime.
    #[inline]
    pub const fn is_zst(self) -> bool {
        matches!(self, Type::Unit)
    }

    /// Formats a resolved type, substituting the enum's source name when known.
    pub fn display_name(self, enums: &[EnumDef]) -> String {
        match self {
            Type::Enum(id) => enums
                .get(id as usize)
                .map(|e| e.name.clone())
                .unwrap_or_else(|| format!("ENUM#{id}")),
            Type::Result { ok, err } => format!(
                "Result<{}, {}>",
                ok.to_type().display_name(enums),
                err.to_type().display_name(enums)
            ),
            other => other.to_string(),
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
            Type::Enum(_) => f.write_str("ENUM"),
            Type::Record(_) => f.write_str("RECORD"),
            Type::Tuple(_) => f.write_str("TUPLE"),
            Type::Slice => f.write_str("SLICE"),
            Type::Unit => f.write_str("()"),
            Type::Option(inner) => write!(f, "Option<{}>", inner.to_type()),
            Type::Result { ok, err } => {
                write!(f, "Result<{}, {}>", ok.to_type(), err.to_type())
            }
        }
    }
}

/// Flat arena-backed AST for a Chant program.
#[derive(Debug, Clone)]
pub struct Program<'src> {
    pub exprs: Vec<Expr<'src>>,
    pub stmts: Vec<Stmt<'src>>,
    pub root: Vec<StmtId>,
    pub embed_dirs: Vec<std::path::PathBuf>,
    pub project_root: Option<std::path::PathBuf>,
    pub pipe_calls: std::collections::HashSet<u32>,
    pub expr_arg_names: std::collections::HashMap<u32, Vec<Option<(&'src str, Span)>>>,
    pub stmt_arg_names: std::collections::HashMap<u32, Vec<Option<(&'src str, Span)>>>,
    pub stmt_owner: std::collections::HashMap<u32, usize>,
    pub expr_owner: std::collections::HashMap<u32, usize>,
    pub namespaces: std::collections::HashMap<(usize, String), (usize, String)>,
    pub module_mangle_prefixes: std::collections::HashMap<usize, String>,
    pub module_exports: std::collections::HashMap<usize, std::collections::HashMap<String, bool>>,
    pub tuple_type_specs: Vec<Vec<TypeSpec<'src>>>,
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
            embed_dirs: Vec::new(),
            project_root: None,
            pipe_calls: std::collections::HashSet::new(),
            expr_arg_names: std::collections::HashMap::new(),
            stmt_arg_names: std::collections::HashMap::new(),
            stmt_owner: std::collections::HashMap::new(),
            expr_owner: std::collections::HashMap::new(),
            namespaces: std::collections::HashMap::new(),
            module_mangle_prefixes: std::collections::HashMap::new(),
            module_exports: std::collections::HashMap::new(),
            tuple_type_specs: Vec::new(),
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
    BitNot,
    Trim,
    Lower,
    Upper,
}

/// Binary operator variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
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
    Matches,
}

/// Expression variants.
#[derive(Debug, Clone)]
pub enum FStrPart<'src> {
    Lit(&'src str),
    Expr(ExprId),
}

#[derive(Debug, Clone)]
pub enum ExprKind<'src> {
    Str {
        raw: &'src str,
        parts: Vec<InterpPart<'src>>,
    },
    FStr {
        raw: &'src str,
        parts: Vec<FStrPart<'src>>,
    },
    Num {
        value: f64,
        raw: &'src str,
    },
    Bool(bool),
    Unit,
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
        namespace: Option<&'src str>,
        name: &'src str,
        name_span: Span,
        args: Vec<ExprId>,
    },
    NamespaceConst {
        namespace: &'src str,
        ns_span: Span,
        name: &'src str,
        name_span: Span,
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
    SliceRange {
        target: ExprId,
        start: Option<ExprId>,
        end: Option<ExprId>,
    },
    EmbedAsset {
        path: &'src str,
        is_str: bool,
        dir_idx: Option<u32>,
    },
    EnumVariant {
        namespace: Option<&'src str>,
        enum_name: &'src str,
        enum_span: Span,
        variant_name: &'src str,
        variant_span: Span,
    },
    ResultOk(ExprId),
    ResultErr(ExprId),
    ResultIsOk(ExprId),
    Try(ExprId),
    MapErr {
        expr: ExprId,
        mapper: MapErrTarget<'src>,
        mapper_span: Span,
    },
    RecordInit {
        namespace: Option<&'src str>,
        name: &'src str,
        name_span: Span,
        fields: Vec<(&'src str, Span, ExprId)>,
    },
    FieldAccess {
        target: ExprId,
        field: &'src str,
        field_span: Span,
    },
    MutRef(ExprId),
    Tuple(Vec<ExprId>),
    TupleIndex {
        target: ExprId,
        index: usize,
        index_span: Span,
    },
    OptionSome(ExprId),
    OptionNone,
    OptionUnwrapOr {
        expr: ExprId,
        default: ExprId,
    },
    OrReturn {
        expr: ExprId,
        ret_val: Option<ExprId>,
    },
}

/// Target for `Result.map_err(...)`: either an enum variant (`AppErr.Fs`) or a task name (`wrap_err`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapErrTarget<'src> {
    EnumVariant {
        enum_name: &'src str,
        variant_name: &'src str,
    },
    TaskName(&'src str),
}

/// Closed built-in derive flags for `#[derive(Debug, Eq, Clone)]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeriveFlags {
    pub debug: bool,
    pub eq: bool,
    pub clone: bool,
}

/// Function optimization/layout attributes attached to a `task`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InlineAttr {
    #[default]
    None,
    Default,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaskAttrs {
    pub inline: InlineAttr,
    pub cold: bool,
    pub must_close: bool,
    pub move_only: bool,
    pub allow_mask: u32,
}

/// Maps a strict-lint code (`W001`..`W030`) to its bit index in `TaskAttrs::allow_mask`.
pub fn parse_allow_warning_bit(code: &str) -> Option<u32> {
    let rest = code.strip_prefix('W')?;
    let num: u32 = rest.parse().ok()?;
    if (1..=30).contains(&num) {
        Some(num)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LayoutAttrs {
    pub align: Option<u32>,
    pub packed: bool,
}

/// Validates that `#[align(N)]` specifies a positive integer power of two.
pub fn validate_align_power_of_two(n: f64, span: Span) -> Result<u32, Diagnostic> {
    if !n.is_finite() || n < 1.0 || n.fract() != 0.0 || n > u32::MAX as f64 {
        return Err(Diagnostic::error(
            "P059",
            "Invalid `#[align(N)]` Alignment",
            format!("Alignment `{n}` must be a positive integer power of two."),
            "Use a power of two such as `#[align(8)]`, `#[align(16)]`, `#[align(32)]`, or `#[align(64)]`.",
            span,
        ));
    }
    let val = n as u32;
    if !val.is_power_of_two() {
        return Err(Diagnostic::error(
            "P059",
            "Invalid `#[align(N)]` Alignment",
            format!("Alignment `{val}` is not a power of two."),
            "Use a power of two such as `#[align(8)]`, `#[align(16)]`, `#[align(32)]`, or `#[align(64)]`.",
            span,
        ));
    }
    Ok(val)
}

/// Field descriptor for compile-time struct layout & padding analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructFieldLayout<'a> {
    pub name: &'a str,
    pub size: usize,
    pub align: usize,
}

/// Result of compile-time struct padding analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructPaddingReport {
    pub actual_size: usize,
    pub optimal_size: usize,
    pub wasted_padding: usize,
    pub recommended_order: Vec<String>,
    pub warning: Option<Diagnostic>,
}

fn compute_layout_size(fields: &[&StructFieldLayout<'_>]) -> (usize, usize) {
    let mut offset = 0usize;
    let mut max_align = 1usize;
    let mut padding = 0usize;
    for f in fields {
        let a = f.align.max(1);
        max_align = max_align.max(a);
        let pad = (a - (offset % a)) % a;
        padding += pad;
        offset += pad + f.size;
    }
    let tail_pad = (max_align - (offset % max_align)) % max_align;
    padding += tail_pad;
    (offset + tail_pad, padding)
}

/// Analyzes struct field padding and emits an educational `[W007]` warning if
/// reordering fields by descending alignment saves >= 8 bytes or > 25% of struct size.
pub fn analyze_struct_padding(
    struct_name: &str,
    fields: &[StructFieldLayout<'_>],
    attrs: LayoutAttrs,
    is_repr_c: bool,
    span: Span,
) -> StructPaddingReport {
    let refs: Vec<&StructFieldLayout<'_>> = fields.iter().collect();
    let (actual_size, actual_pad) = compute_layout_size(&refs);
    if attrs.packed || is_repr_c || fields.is_empty() {
        return StructPaddingReport {
            actual_size,
            optimal_size: actual_size,
            wasted_padding: if attrs.packed { 0 } else { actual_pad },
            recommended_order: fields.iter().map(|f| f.name.to_string()).collect(),
            warning: None,
        };
    }
    let mut sorted = refs;
    sorted.sort_by(|a, b| b.align.cmp(&a.align).then_with(|| b.size.cmp(&a.size)));
    let (optimal_size, optimal_pad) = compute_layout_size(&sorted);
    let saved = actual_size.saturating_sub(optimal_size);
    let wasted = actual_pad.saturating_sub(optimal_pad);
    let recommended_order: Vec<String> = sorted.iter().map(|f| f.name.to_string()).collect();
    let warning = if saved >= 8 || (actual_size > 0 && saved * 4 > actual_size) {
        Some(Diagnostic::warning(
            "W007",
            "Suboptimal Struct Memory Layout",
            format!(
                "Struct `{struct_name}` uses {actual_size} bytes ({wasted} bytes of avoidable padding); reordering fields reduces it to {optimal_size} bytes (saves {saved} bytes)."
            ),
            format!("Order fields by descending alignment: {}.", recommended_order.join(", ")),
            span,
        ))
    } else {
        None
    };
    StructPaddingReport {
        actual_size,
        optimal_size,
        wasted_padding: wasted,
        recommended_order,
        warning,
    }
}

/// Typed parameter inside a `task` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskParam<'src> {
    pub name: &'src str,
    pub name_span: Span,
    pub ty: TypeSpec<'src>,
    pub ty_span: Span,
    pub is_mut: bool,
    pub default: Option<ExprId>,
}

/// Generic type parameter on a `task` (e.g. `<T>` or `<R: Reader>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenericParam<'src> {
    pub name: &'src str,
    pub name_span: Span,
    pub contract: Option<(&'src str, Span)>,
}

/// Single arm inside a `match` statement.
#[derive(Debug, Clone)]
pub struct MatchArm<'src> {
    pub pattern: MatchPattern<'src>,
    pub body: Vec<StmtId>,
    pub span: Span,
}

/// Pattern matched against the target of a `match` statement.
#[derive(Debug, Clone)]
pub enum MatchPattern<'src> {
    EnumVariant {
        namespace: Option<&'src str>,
        enum_name: &'src str,
        enum_span: Span,
        variant_name: &'src str,
        variant_span: Span,
    },
    Num {
        value: f64,
        span: Span,
    },
    Text {
        value: &'src str,
        span: Span,
    },
    Wildcard(Span),
    OptionSome {
        bind: &'src str,
        bind_span: Span,
    },
    OptionNone(Span),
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
        explicit_message: bool,
        span: Span,
    },
    Skip {
        span: Span,
    },
    Block {
        body: Vec<StmtId>,
        span: Span,
    },
    Expr {
        value: ExprId,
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
    While(ExprId),
}

/// Statement variants.
#[derive(Debug, Clone)]
pub enum StmtKind<'src> {
    Decl {
        mutable: bool,
        is_const: bool,
        is_pub: bool,
        name: &'src str,
        name_span: Span,
        declared_ty: Option<(TypeSpec<'src>, Span)>,
        value: Option<ExprId>,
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
    ToText {
        source: &'src str,
        source_span: Span,
        target: &'src str,
        target_span: Span,
    },
    ToFlag {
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
    Break {
        label: Option<&'src str>,
    },
    Skip {
        label: Option<&'src str>,
    },
    Record {
        is_pub: bool,
        name: &'src str,
        name_span: Span,
        fields: Vec<RecordFieldDecl<'src>>,
    },
    FieldAssign {
        target: &'src str,
        target_span: Span,
        field: &'src str,
        field_span: Span,
        op: AssignOp,
        value: Option<ExprId>,
    },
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
        label: Option<&'src str>,
        idx_var: Option<(&'src str, Span)>,
        item: &'src str,
        item_span: Span,
        list: &'src str,
        list_span: Span,
        list_expr: Option<ExprId>,
        body: Vec<StmtId>,
    },
    EachRange {
        label: Option<&'src str>,
        var: &'src str,
        var_span: Span,
        start: ExprId,
        end: ExprId,
        inclusive: bool,
        body: Vec<StmtId>,
    },
    EachFileLine {
        label: Option<&'src str>,
        item: &'src str,
        item_span: Span,
        path: ExprId,
        guard: Option<Guard>,
        body: Vec<StmtId>,
    },
    EachStdinLine {
        label: Option<&'src str>,
        item: &'src str,
        item_span: Span,
        body: Vec<StmtId>,
    },
    Repeat {
        label: Option<&'src str>,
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
        default_val: Option<ExprId>,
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
    CaptureExec {
        args: ExprId,
        target: &'src str,
        target_span: Span,
        guard: Option<Guard>,
    },
    Arg {
        index: ExprId,
        target: &'src str,
        target_span: Span,
        default_val: Option<ExprId>,
        guard: Option<Guard>,
    },
    Task {
        attrs: TaskAttrs,
        is_pub: bool,
        name: &'src str,
        name_span: Span,
        generics: Vec<GenericParam<'src>>,
        params: Vec<TaskParam<'src>>,
        return_ty: Option<TypeSpec<'src>>,
        return_span: Option<Span>,
        body: Vec<StmtId>,
    },
    Contract {
        name: &'src str,
        name_span: Span,
        methods: Vec<(&'src str, Span)>,
    },
    Enum {
        is_pub: bool,
        name: &'src str,
        name_span: Span,
        variants: Vec<(&'src str, Span)>,
        derive: DeriveFlags,
    },
    Match {
        target: ExprId,
        arms: Vec<MatchArm<'src>>,
    },
    LetElse {
        pattern: MatchPattern<'src>,
        expr: ExprId,
        else_body: Vec<StmtId>,
    },
    Do {
        namespace: Option<&'src str>,
        name: &'src str,
        name_span: Span,
    },
    Call {
        namespace: Option<&'src str>,
        name: &'src str,
        name_span: Span,
        args: Vec<ExprId>,
    },
    Return {
        value: Option<ExprId>,
    },
    Defer {
        body: Vec<StmtId>,
    },
    ErrDefer {
        body: Vec<StmtId>,
    },
    StaticAssert {
        cond: ExprId,
        msg: &'src str,
        msg_span: Span,
    },
    Import {
        path: &'src str,
        path_span: Span,
        alias: Option<&'src str>,
        alias_span: Option<Span>,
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
    SplitDestruct {
        text: ExprId,
        sep: ExprId,
        targets: Vec<(&'src str, Span)>,
        guard: Option<Guard>,
    },
    Test {
        name: &'src str,
        name_span: Span,
        body: Vec<StmtId>,
    },
    Bench {
        name: &'src str,
        name_span: Span,
        body: Vec<StmtId>,
    },
    Assert {
        cond: ExprId,
        line: u32,
    },
    AssertEq {
        actual: ExprId,
        expected: ExprId,
        line: u32,
    },
    TupleDestruct {
        targets: Vec<(&'src str, Span)>,
        value: ExprId,
    },
}

/// Splits a literal shell command into `argv` tokens when it contains no shell metacharacters
/// and does not invoke a POSIX shell builtin, allowing safe shell-free `execvp` lowering.
pub fn split_shell_free_literal(cmd: &str) -> Option<Vec<&str>> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.bytes().any(|b| {
        matches!(
            b,
            b'|' | b'&'
                | b';'
                | b'>'
                | b'<'
                | b'$'
                | b'`'
                | b'*'
                | b'?'
                | b'\''
                | b'"'
                | b'('
                | b')'
                | b'{'
                | b'}'
                | b'['
                | b']'
                | b'\\'
                | b'~'
                | b'='
                | b'#'
                | b'\n'
                | b'\r'
                | b'\t'
                | b'!'
        )
    }) {
        return None;
    }
    let parts: Vec<&str> = trimmed.split_ascii_whitespace().collect();
    let prog = *parts.first()?;
    if matches!(
        prog,
        "cd" | "export"
            | "unset"
            | "readonly"
            | "alias"
            | "unalias"
            | "eval"
            | "exec"
            | "exit"
            | "return"
            | "set"
            | "shift"
            | "source"
            | "."
            | ":"
            | "trap"
            | "umask"
            | "wait"
            | "read"
            | "command"
            | "builtin"
            | "type"
            | "ulimit"
            | "times"
            | "bg"
            | "fg"
            | "jobs"
            | "kill"
            | "hash"
    ) {
        return None;
    }
    Some(parts)
}

/// Filters out zero-sized fields (`size == 0`) from a non-`#[repr(C)]` struct layout.
pub fn eliminate_zst_fields<'a>(fields: &[StructFieldLayout<'a>]) -> Vec<StructFieldLayout<'a>> {
    fields.iter().cloned().filter(|f| f.size > 0).collect()
}
