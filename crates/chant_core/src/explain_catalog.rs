/// Category grouping for `chant explain --list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplainCategory {
    Lexer,
    Parser,
    Error,
    Warning,
    Topic,
}

/// Documentation entry for a diagnostic code or language topic.
#[derive(Debug, Clone, Copy)]
pub struct ExplainEntry {
    pub code: &'static str,
    pub category: ExplainCategory,
    pub title: &'static str,
    pub doc: &'static str,
}

/// Looks up a diagnostic code or topic (case-insensitive, optional `[...]`).
pub fn lookup_explain(raw: &str) -> Option<&'static ExplainEntry> {
    let norm = raw
        .trim()
        .strip_prefix('[')
        .unwrap_or(raw.trim())
        .strip_suffix(']')
        .unwrap_or_else(|| raw.trim().strip_prefix('[').unwrap_or(raw.trim()))
        .to_ascii_uppercase();
    EXPLAIN_ENTRIES.iter().find(|e| e.code == norm)
}

/// Returns all diagnostic documentation entries in display order.
pub fn all_explain_entries() -> &'static [ExplainEntry] {
    EXPLAIN_ENTRIES
}

pub const EXPLAIN_ENTRIES: &[ExplainEntry] = &[
    // -------------------------------------------------------------------------
    // Lexer Diagnostics (L)
    // -------------------------------------------------------------------------
    ExplainEntry {
        code: "L001",
        category: ExplainCategory::Lexer,
        title: "Tab Indentation Not Allowed",
        doc: "\
[L001] Tab Indentation Not Allowed
Why: Chant uses spaces for block indentation; mixing tabs and spaces causes ambiguous nesting.
Wrong:
\tshow \"indented with tab\"
Right:
    show \"indented with 4 spaces\"",
    },
    ExplainEntry {
        code: "L002",
        category: ExplainCategory::Lexer,
        title: "Inconsistent Indentation",
        doc: "\
[L002] Inconsistent Indentation
Why: Dedented lines must align exactly with an enclosing block's indentation column.
Wrong:
if [ok] is true:
    show \"a\"
  show \"misaligned\"
Right:
if [ok] is true:
    show \"a\"
    show \"aligned\"",
    },
    ExplainEntry {
        code: "L005",
        category: ExplainCategory::Lexer,
        title: "Unterminated String Literal",
        doc: "\
[L005] Unterminated String Literal
Why: A single-line string `\"...\"` reached end-of-line without `\"`, or a multi-line `\"\"\"...\"\"\"` reached EOF without `\"\"\"`.
Wrong:
msg: \"hello
Right:
msg: \"hello\"",
    },
    ExplainEntry {
        code: "L006",
        category: ExplainCategory::Lexer,
        title: "Unexpected Character",
        doc: "\
[L006] Unexpected Character
Why: The lexer encountered a character that is not part of Chant's token grammar.
Wrong:
x: 10;
Right:
x: 10",
    },
    ExplainEntry {
        code: "L007",
        category: ExplainCategory::Lexer,
        title: "Invalid f-string Interpolation",
        doc: "\
[L007] Invalid f-string Interpolation
Why: An `f\"...\"` string contains an empty `{}`, unclosed `{`, or unmatched `}`.
Wrong:
msg: f\"val={}\"
Right:
msg: f\"val={x}\"",
    },

    // -------------------------------------------------------------------------
    // Parser Diagnostics (P)
    // -------------------------------------------------------------------------
    ExplainEntry {
        code: "P001",
        category: ExplainCategory::Parser,
        title: "Unexpected Trailing Token",
        doc: "\
[P001] Unexpected Trailing Token
Why: Extra tokens remain on a line after a complete statement or expression.
Wrong:
show \"hi\" extra
Right:
show \"hi\"",
    },
    ExplainEntry {
        code: "P002",
        category: ExplainCategory::Parser,
        title: "Expected Variable Name",
        doc: "\
[P002] Expected Variable Name
Why: A statement expected an identifier or `[variable]` target.
Wrong:
arg 1 -> 123 or stop \"missing\"
Right:
arg 1 -> [input] or stop \"missing\"",
    },
    ExplainEntry {
        code: "P003",
        category: ExplainCategory::Parser,
        title: "Expected Variable Name Inside Brackets",
        doc: "\
[P003] Expected Variable Name Inside Brackets
Why: Bracketed targets `[name]` and `split` target lists require a valid identifier inside `[...]`.
Wrong:
arg 1 -> [] or stop \"missing\"
Right:
arg 1 -> [name] or stop \"missing\"",
    },
    ExplainEntry {
        code: "P004",
        category: ExplainCategory::Parser,
        title: "Unclosed Variable or Key Bracket",
        doc: "\
[P004] Unclosed Variable or Key Bracket
Why: A `[var]` reference, `[key]` lookup, or `split` target list is missing its closing `]`.
Wrong:
show \"[name\"
Right:
show \"[name]\"",
    },
    ExplainEntry {
        code: "P005",
        category: ExplainCategory::Parser,
        title: "Expected Flow Arrow `->`",
        doc: "\
[P005] Expected Flow Arrow `->`
Why: Data-producing statements (`ask`, `to number`, `calc`, `get`) use `-> [target]` to bind output.
Wrong:
to number [raw] [num] or stop \"bad\"
Right:
to number [raw] -> [num] or stop \"bad\"",
    },
    ExplainEntry {
        code: "P006",
        category: ExplainCategory::Parser,
        title: "Expected `:` Before Block",
        doc: "\
[P006] Expected `:` Before Block
Why: Block headers (`if`, `else`, `task`, `each`, `repeat`, `match`, `test`, `bench`) must end with `:`.
Wrong:
if [x] > 0
    show \"pos\"
Right:
if [x] > 0:
    show \"pos\"",
    },
    ExplainEntry {
        code: "P007",
        category: ExplainCategory::Parser,
        title: "Expected Indented Block",
        doc: "\
[P007] Expected Indented Block
Why: A `:` block header must be followed by at least one indented statement.
Wrong:
if [x] > 0:
show \"not indented\"
Right:
if [x] > 0:
    show \"indented\"",
    },
    ExplainEntry {
        code: "P008",
        category: ExplainCategory::Parser,
        title: "Invalid `or` Guard Clause",
        doc: "\
[P008] Invalid `or` Guard Clause
Why: After `or` on a fallible operation, Chant expects `stop \"...\"`, `skip`, `return`, `<expr>`, or `:` for a fallback block.
Wrong:
arg 1 -> [x] or
Right:
arg 1 -> [x] or \"default\"",
    },
    ExplainEntry {
        code: "P009",
        category: ExplainCategory::Parser,
        title: "Unexpected `else` Without Matching `if`",
        doc: "\
[P009] Unexpected `else` Without Matching `if`
Why: An `else:` or `else if` branch appeared without an immediately preceding `if` block at the same indentation.
Wrong:
else:
    show \"orphan\"
Right:
if [ok]:
    show \"yes\"
else:
    show \"no\"",
    },
    ExplainEntry {
        code: "P010",
        category: ExplainCategory::Parser,
        title: "Unexpected Statement Start",
        doc: "\
[P010] Unexpected Statement Start
Why: A line began with a token that cannot start a valid Chant statement, or used bare `list[i]` without `get`.
Wrong:
[xs][0]
Right:
get [xs][0] -> [v] or stop \"missing\"",
    },
    ExplainEntry {
        code: "P011",
        category: ExplainCategory::Parser,
        title: "Expected Variable Name After `mut` or `const`",
        doc: "\
[P011] Expected Variable Name After `mut` or `const`
Why: `mut` and `const` declarations require an identifier name immediately after the keyword.
Wrong:
mut 123: 0
Right:
mut counter: 0",
    },
    ExplainEntry {
        code: "P012",
        category: ExplainCategory::Parser,
        title: "Expected `:` in Variable Declaration",
        doc: "\
[P012] Expected `:` in Variable Declaration
Why: `mut` and `const` declarations use `mut name: value` or `const NAME: value`.
Wrong:
mut count 0
Right:
mut count: 0",
    },
    ExplainEntry {
        code: "P013",
        category: ExplainCategory::Parser,
        title: "Expected `:`, `=`, `+=`, or `++` After Identifier",
        doc: "\
[P013] Expected `:`, `=`, `+=`, or `++` After Identifier
Why: Statements starting with an identifier must declare (`name: val`), assign (`name = val`, `+=`, `++`), invoke a method (`obj.m()`), or use `call fn()`.
Wrong:
foo(1, 2)
Right:
call foo(1, 2)",
    },
    ExplainEntry {
        code: "P014",
        category: ExplainCategory::Parser,
        title: "Expected `number` After `to`",
        doc: "\
[P014] Expected `number` After `to`
Why: Explicit numeric conversion uses `to number [<source>] -> [<target>] or ...`.
Wrong:
to int [raw] -> [n] or stop \"bad\"
Right:
to number [raw] -> [n] or stop \"bad\"",
    },
    ExplainEntry {
        code: "P015",
        category: ExplainCategory::Parser,
        title: "Invalid Inline Guard Action",
        doc: "\
[P015] Invalid Inline Guard Action
Why: Inline `if <cond> -> <action>` supports `stop \"...\"`, `break`, or `skip`.
Wrong:
if [x] == 0 -> show \"zero\"
Right:
if [x] == 0:
    show \"zero\"",
    },
    ExplainEntry {
        code: "P016",
        category: ExplainCategory::Parser,
        title: "Invalid Number Literal",
        doc: "\
[P016] Invalid Number Literal
Why: The numeric literal could not be parsed as a valid finite number.
Wrong:
x: 12.34.56
Right:
x: 12.34",
    },
    ExplainEntry {
        code: "P017",
        category: ExplainCategory::Parser,
        title: "Expected Closing `)`",
        doc: "\
[P017] Expected Closing `)`
Why: A parenthesized expression `( ... )` is missing its closing `)`.
Wrong:
x: (1 + 2
Right:
x: (1 + 2)",
    },
    ExplainEntry {
        code: "P018",
        category: ExplainCategory::Parser,
        title: "Unclosed List Literal",
        doc: "\
[P018] Unclosed List Literal
Why: A list literal `[a, b]` is missing its closing `]`.
Wrong:
xs: [1, 2
Right:
xs: [1, 2]",
    },
    ExplainEntry {
        code: "P020",
        category: ExplainCategory::Parser,
        title: "Expected Expression or Delimiter",
        doc: "\
[P020] Expected Expression or Delimiter
Why: An expression, `,`, `)`, or string literal was expected in an expression, `Ok(...)`/`Err(...)`, `map_err(...)`, or `static_assert`.
Wrong:
x: 1 +
Right:
x: 1 + 2",
    },
    ExplainEntry {
        code: "P021",
        category: ExplainCategory::Parser,
        title: "Expected `to` in `add` Statement",
        doc: "\
[P021] Expected `to` in `add` Statement
Why: List append syntax is `add <expr> to [<list>]`.
Wrong:
add 5 [scores]
Right:
add 5 to [scores]",
    },
    ExplainEntry {
        code: "P022",
        category: ExplainCategory::Parser,
        title: "Expected `from` in `remove` Statement",
        doc: "\
[P022] Expected `from` in `remove` Statement
Why: List removal syntax is `remove <expr> from [<list>]`.
Wrong:
remove \"a\" [tasks]
Right:
remove \"a\" from [tasks]",
    },
    ExplainEntry {
        code: "P023",
        category: ExplainCategory::Parser,
        title: "Expected Loop Variable Name After `each`",
        doc: "\
[P023] Expected Loop Variable Name After `each`
Why: `each` loops require an identifier (or `idx, item`) before `in`.
Wrong:
each 123 in [tasks]:
    show \"x\"
Right:
each item in [tasks]:
    show \"[item]\"",
    },
    ExplainEntry {
        code: "P024",
        category: ExplainCategory::Parser,
        title: "Expected `in` After Loop Variable",
        doc: "\
[P024] Expected `in` After Loop Variable
Why: `each` requires `in` between the loop variable(s) and the collection or range.
Wrong:
each item [tasks]:
    show \"[item]\"
Right:
each item in [tasks]:
    show \"[item]\"",
    },
    ExplainEntry {
        code: "P025",
        category: ExplainCategory::Parser,
        title: "Expected List After `count of`",
        doc: "\
[P025] Expected List After `count of`
Why: `count of` expects an expression (e.g. `[list]` or `[slice]`).
Wrong:
n: count of
Right:
n: count of [items]",
    },
    ExplainEntry {
        code: "P026",
        category: ExplainCategory::Parser,
        title: "Invalid `write` Statement Syntax",
        doc: "\
[P026] Invalid `write` Statement Syntax
Why: File write syntax is `write <expr> to <path_expr> or ...`.
Wrong:
write \"hi\" \"out.txt\" or stop \"err\"
Right:
write \"hi\" to \"out.txt\" or stop \"err\"",
    },
    ExplainEntry {
        code: "P027",
        category: ExplainCategory::Parser,
        title: "Expected `from` in `read` Statement",
        doc: "\
[P027] Expected `from` in `read` Statement
Why: File read syntax is `read text|lines from <path> into [<target>] or ...`.
Wrong:
read text \"in.txt\" into [data] or stop \"err\"
Right:
read text from \"in.txt\" into [data] or stop \"err\"",
    },
    ExplainEntry {
        code: "P028",
        category: ExplainCategory::Parser,
        title: "Expected `into` or `->` in `read` Statement",
        doc: "\
[P028] Expected `into` or `->` in `read` Statement
Why: `read` must bind its result with `into [target]` or `-> [target]`.
Wrong:
read text from \"in.txt\" [data] or stop \"err\"
Right:
read text from \"in.txt\" into [data] or stop \"err\"",
    },
    ExplainEntry {
        code: "P029",
        category: ExplainCategory::Parser,
        title: "Invalid `capture` Statement Syntax",
        doc: "\
[P029] Invalid `capture` Statement Syntax
Why: `capture` expects `text|lines from <cmd>` or `exec <argv_list> into [<target>]`.
Wrong:
capture \"ls\" into [out] or stop \"err\"
Right:
capture text from \"ls\" into [out] or stop \"err\"",
    },
    ExplainEntry {
        code: "P030",
        category: ExplainCategory::Parser,
        title: "Expected `from` in `capture` Statement",
        doc: "\
[P030] Expected `from` in `capture` Statement
Why: `capture text|lines` requires `from` before the command string.
Wrong:
capture text \"ls\" into [out] or stop \"err\"
Right:
capture text from \"ls\" into [out] or stop \"err\"",
    },
    ExplainEntry {
        code: "P031",
        category: ExplainCategory::Parser,
        title: "Expected `into` or `->` in `capture` Statement",
        doc: "\
[P031] Expected `into` or `->` in `capture` Statement
Why: `capture` and `capture exec` require `into [target]` or `-> [target]`.
Wrong:
capture exec [\"ls\"] [out] or stop \"err\"
Right:
capture exec [\"ls\"] into [out] or stop \"err\"",
    },
    ExplainEntry {
        code: "P032",
        category: ExplainCategory::Parser,
        title: "Expected `into` or `->` in `arg` Statement",
        doc: "\
[P032] Expected `into` or `->` in `arg` Statement
Why: `arg` requires `-> [target]` or `into [target]` (with optional `or` fallback).
Wrong:
arg 1 [mode] or \"dev\"
Right:
arg 1 -> [mode] or \"dev\"",
    },
    ExplainEntry {
        code: "P033",
        category: ExplainCategory::Parser,
        title: "Invalid `task` Signature or `split` Syntax",
        doc: "\
[P033] Invalid `task` Signature or `split` Syntax
Why: `task` headers require valid task/generic/parameter names and types (`name: TYPE` or `name is TYPE`), and `split` requires `by`.
Wrong:
task f(a) -> NUMBER:
    return 1
Right:
task f(a: NUMBER) -> NUMBER:
    return [a]",
    },
    ExplainEntry {
        code: "P034",
        category: ExplainCategory::Parser,
        title: "Expected Task Name After `call`/`do` or `with` in `join`",
        doc: "\
[P034] Expected Task Name After `call`/`do` or `with` in `join`
Why: `call <task>(...)` and `do <task>` require a task identifier; `join <list> with <sep>` requires `with`.
Wrong:
call 123()
Right:
call my_task()",
    },
    ExplainEntry {
        code: "P035",
        category: ExplainCategory::Parser,
        title: "Expected Closing `)` or `into`/`->` in `env` / `replace`",
        doc: "\
[P035] Expected Closing `)` or `into`/`->` in `env` / `replace`
Why: Argument lists must close with `)`, `env` requires `into`/`->`, and `replace` requires `with`.
Wrong:
env \"PORT\" [p] or \"8080\"
Right:
env \"PORT\" -> [p] or \"8080\"",
    },
    ExplainEntry {
        code: "P036",
        category: ExplainCategory::Parser,
        title: "Invalid Map Value Type or Missing `in` in `replace`",
        doc: "\
[P036] Invalid Map Value Type or Missing `in` in `replace`
Why: `map of <TYPE>` only supports `TEXT` or `NUMBER`; `replace <a> with <b> in <text>` requires `in`.
Wrong:
mut m = map of FLAG
Right:
mut m = map of TEXT",
    },
    ExplainEntry {
        code: "P037",
        category: ExplainCategory::Parser,
        title: "Expected `[key]` or `[index]` in `get` / `set`",
        doc: "\
[P037] Expected `[key]` or `[index]` in `get` / `set`
Why: `get` and `set` require a container variable followed by `[key]` or `[index]`.
Wrong:
get [m] -> [v] or \"\"
Right:
get [m][\"k\"] -> [v] or \"\"",
    },
    ExplainEntry {
        code: "P038",
        category: ExplainCategory::Parser,
        title: "Expected `=` in `set` Statement",
        doc: "\
[P038] Expected `=` in `set` Statement
Why: Map mutation syntax is `set [<map>][<key>] = <value>`.
Wrong:
set [m][\"k\"] \"v\"
Right:
set [m][\"k\"] = \"v\"",
    },
    ExplainEntry {
        code: "P039",
        category: ExplainCategory::Parser,
        title: "Expected `->` or `into` in `get` Statement",
        doc: "\
[P039] Expected `->` or `into` in `get` Statement
Why: `get [<container>][<key>]` must bind to a target with `-> [target]` or `into [target]`.
Wrong:
get [m][\"k\"] or \"default\"
Right:
get [m][\"k\"] -> [v] or \"default\"",
    },
    ExplainEntry {
        code: "P040",
        category: ExplainCategory::Parser,
        title: "Expected Template String After `extract`",
        doc: "\
[P040] Expected Template String After `extract`
Why: `extract` expects a quoted template string containing `{field}` placeholders.
Wrong:
extract [tmpl] from [line] into [fields] or skip
Right:
extract \"id={id}\" from [line] into [fields] or skip",
    },
    ExplainEntry {
        code: "P041",
        category: ExplainCategory::Parser,
        title: "Invalid `extract` Template Pattern",
        doc: "\
[P041] Invalid `extract` Template Pattern
Why: `extract` templates require non-empty unique `{name}` placeholders separated by literal delimiters.
Wrong:
extract \"{a}{b}\" from [line] into [out] or skip
Right:
extract \"{a},{b}\" from [line] into [out] or skip",
    },
    ExplainEntry {
        code: "P042",
        category: ExplainCategory::Parser,
        title: "Invalid Type Annotation or `extract` Clause",
        doc: "\
[P042] Invalid Type Annotation or `extract` Clause
Why: Type annotations must be valid Chant types (`NUMBER`, `TEXT`, `FLAG`, `SLICE`, `LIST<T>`, `MAP<TEXT, V>`, `Result<T, E>`, or an enum name).
Wrong:
xs: LIST<NUMBER
Right:
xs: LIST<NUMBER> = []",
    },
    ExplainEntry {
        code: "P043",
        category: ExplainCategory::Parser,
        title: "Invalid `import` Path or `extract` Target",
        doc: "\
[P043] Invalid `import` Path or `extract` Target
Why: `import` requires a static string literal path (`import \"./lib.chs\"`), and `extract` requires `into [map]`.
Wrong:
import [path]
Right:
import \"./lib.chs\"",
    },
    ExplainEntry {
        code: "P044",
        category: ExplainCategory::Parser,
        title: "Expected Time Unit (`ms` or `s`) After `sleep`",
        doc: "\
[P044] Expected Time Unit (`ms` or `s`) After `sleep`
Why: `sleep` requires an explicit unit (`ms` for milliseconds or `s` for seconds).
Wrong:
sleep 500
Right:
sleep 500 ms",
    },
    ExplainEntry {
        code: "P045",
        category: ExplainCategory::Parser,
        title: "Expected `forever`, `while <cond>`, or `<count> times` After `repeat`",
        doc: "\
[P045] Expected `forever`, `while <cond>`, or `<count> times` After `repeat`
Why: A `repeat` loop must specify `forever:`, `while <cond>:`, or `<number> times:`.
Wrong:
repeat 5:
    show \"hi\"
Right:
repeat 5 times:
    show \"hi\"",
    },
    ExplainEntry {
        code: "P046",
        category: ExplainCategory::Parser,
        title: "Expected `in` in `at` Index Expression",
        doc: "\
[P046] Expected `in` in `at` Index Expression
Why: `at` indexing syntax is `at <index> in <list> [or <default>]`.
Wrong:
x: at 0 [xs]
Right:
x: at 0 in [xs]",
    },
    ExplainEntry {
        code: "P047",
        category: ExplainCategory::Parser,
        title: "Expected Target List in `split` Statement",
        doc: "\
[P047] Expected Target List in `split` Statement
Why: `split` destructuring syntax is `split <text> by <sep> into [a, b] or ...`.
Wrong:
split [line] by \",\" [a, b] or skip
Right:
split [line] by \",\" into [a, b] or skip",
    },
    ExplainEntry {
        code: "P048",
        category: ExplainCategory::Parser,
        title: "Invalid Pipe Transform",
        doc: "\
[P048] Invalid Pipe Transform
Why: `|>` only accepts built-in text transforms (`trim`, `lower`, `upper`) or `[pure]` task calls (`task_name` or `task_name(args)`).
Wrong:
x: \"hi\" |> 123
Right:
x: \"hi\" |> trim |> upper",
    },
    ExplainEntry {
        code: "P049",
        category: ExplainCategory::Parser,
        title: "Expected Test Name String After `test`",
        doc: "\
[P049] Expected Test Name String After `test`
Why: `test` blocks require a quoted description string before `:`.
Wrong:
test my_test:
    assert true
Right:
test \"my_test\":
    assert true",
    },
    ExplainEntry {
        code: "P050",
        category: ExplainCategory::Parser,
        title: "Invalid `enum` Definition or Variant Access",
        doc: "\
[P050] Invalid `enum` Definition or Variant Access
Why: `enum Name:` requires at least one indented PascalCase/UPPER_SNAKE variant, and `Enum.Variant` requires a variant name.
Wrong:
enum Status:
Right:
enum Status:
    Ok
    Err",
    },
    ExplainEntry {
        code: "P051",
        category: ExplainCategory::Parser,
        title: "Invalid `match` Syntax or Pattern",
        doc: "\
[P051] Invalid `match` Syntax or Pattern
Why: `match <expr>:` requires non-empty indented arms of the form `Enum.Variant -> ...`, literal `-> ...`, or `_ -> ...`.
Wrong:
match [s]:
    case Status.Ok:
        show \"ok\"
Right:
match [s]:
    Status.Ok -> show \"ok\"
    _ -> show \"other\"",
    },
    ExplainEntry {
        code: "P054",
        category: ExplainCategory::Parser,
        title: "Expected `bench` Name or `..` in Slice Range",
        doc: "\
[P054] Expected `bench` Name or `..` in Slice Range
Why: `bench \"name\":` requires a quoted name, and zero-copy slice indexing requires `..` (`[start..end]`).
Wrong:
sub: [s][0]
Right:
sub: [s][0..1]",
    },
    ExplainEntry {
        code: "P055",
        category: ExplainCategory::Parser,
        title: "Invalid `assert_eq` or Slice Range Syntax",
        doc: "\
[P055] Invalid `assert_eq` or Slice Range Syntax
Why: `assert_eq(a, b)` requires `,` and `)`, and slice ranges `[start..end]` must close with `]`.
Wrong:
assert_eq(1 1)
Right:
assert_eq(1, 1)",
    },
    ExplainEntry {
        code: "P056",
        category: ExplainCategory::Parser,
        title: "Invalid `contract` or `if let` Syntax",
        doc: "\
[P056] Invalid `contract` or `if let` Syntax
Why: `contract Name:` requires indented method names, and `if let <Pattern> = <expr>:` requires `=`.
Wrong:
contract Hash
Right:
contract Hash:
    hash",
    },
    ExplainEntry {
        code: "P057",
        category: ExplainCategory::Parser,
        title: "Invalid `let ... else` Syntax",
        doc: "\
[P057] Invalid `let ... else` Syntax
Why: Guard pattern matching requires `let <Pattern> = <expr> else: <diverging_block>`.
Wrong:
let Ok(v) [res] else:
    return 0
Right:
let Ok(v) = [res] else:
    return 0",
    },
    ExplainEntry {
        code: "P058",
        category: ExplainCategory::Parser,
        title: "Invalid `@embed` Compile-Time Directive",
        doc: "\
[P058] Invalid `@embed` Compile-Time Directive
Why: Compile-time embedding requires `@embed_str(\"path\")` or `@embed_bytes(\"path\")` with a string literal path.
Wrong:
data: @embed_str(path)
Right:
data: @embed_str(\"assets/hello.txt\")",
    },
    ExplainEntry {
        code: "P059",
        category: ExplainCategory::Parser,
        title: "Invalid `#[...]` Attribute Syntax",
        doc: "\
[P059] Invalid `#[...]` Attribute Syntax
Why: Supported attributes are `#[inline]`, `#[inline(always|never)]`, `#[cold]`, `#[must_close]`, `#[derive(Debug, Eq, Clone)]` (on `enum`), and `#[allow(W...)]`.
Wrong:
#[derive(Serialize)]
enum E:
    A
Right:
#[derive(Debug, Eq, Clone)]
enum E:
    A",
    },
    ExplainEntry {
        code: "P060",
        category: ExplainCategory::Parser,
        title: "Invalid `#[allow(...)]` Lint Attribute",
        doc: "\
[P060] Invalid `#[allow(...)]` Lint Attribute
Why: `#[allow(W001)]` only accepts specific `Wxxx` warning codes; `all` and `Exxx` hard errors cannot be suppressed.
Wrong:
#[allow(all)]
task f():
    x: 1
Right:
#[allow(W001)]
task f():
    x: 1",
    },
    ExplainEntry {
        code: "P061",
        category: ExplainCategory::Parser,
        title: "Unsupported Foreign Operator or `class` Keyword",
        doc: "\
[P061] Unsupported Foreign Operator or `class` Keyword
Why: Chant does not use `--`, `===`, or `class`. Use `x = [x] - 1`, `is`/`==`, and `enum` + `task` + `contract`.
Wrong:
class User:
    name: TEXT
Right:
contract Printable:
    fmt_user",
    },
    ExplainEntry {
        code: "P062",
        category: ExplainCategory::Parser,
        title: "Invalid `record` Definition or Literal Syntax",
        doc: "\
[P062] Invalid `record` Definition or Literal Syntax
Why: Records require `record Name:` with indented `field: TYPE` lines, and record literals use `Name(field: value)`.
Wrong:
record Item
    stock NUMBER
Right:
record Item:
    stock: NUMBER",
    },
    ExplainEntry {
        code: "P063",
        category: ExplainCategory::Parser,
        title: "Invalid Tuple Type, Literal, or Destructuring Syntax",
        doc: "\
[P063] Invalid Tuple Type, Literal, or Destructuring Syntax
Why: Tuples require 2 or more elements, e.g. `(TEXT, NUMBER)` for types, `(\"a\", 1)` for literals, and `(a, b): expr` for destructuring.
Wrong:
(only_one): call f()
Right:
(a, _): call f()",
    },

    // -------------------------------------------------------------------------
    // Semantic / Guardrail Errors (E)
    // -------------------------------------------------------------------------
    ExplainEntry {
        code: "E001",
        category: ExplainCategory::Error,
        title: "Strict Type Lock Violation",
        doc: "\
[E001] Strict Type Lock Violation
Why: Variable types are locked at declaration without implicit magic coercion (e.g. \"5\" + 3 is disallowed).
Wrong:
    port: \"8080\"
    calc [port] + 1 -> [next]
Right:
    arg 1 -> [raw] or stop \"missing\"
    to number [raw] -> [port] or stop \"bad port\"
    calc [port] + 1 -> [next]
Equivalent: Rust strong static typing / Python explicit `int(...)` / TypeScript strict checks.",
    },
    ExplainEntry {
        code: "E002",
        category: ExplainCategory::Error,
        title: "Immutability Violation",
        doc: "\
[E002] Immutability Violation
Why: Variables in Chant are immutable by default to prevent accidental state changes later in a script.
Wrong:
    count: 0
    count += 1
Right:
    mut count: 0
    count += 1
Equivalent: Rust `let` (immutable) vs `let mut` (mutable), JavaScript `const` vs `let`, Swift `let` vs `var`.",
    },
    ExplainEntry {
        code: "E003",
        category: ExplainCategory::Error,
        title: "Boolean Condition Required",
        doc: "\
[E003] Boolean Condition Required
Why: `if` and loop guards only accept explicit FLAG (boolean) comparisons, preventing truthiness bugs (`0` vs `\"0\"` vs `[]`).
Wrong:
    if [count]:
        show \"ok\"
Right:
    if [count] > 0:
        show \"ok\"
Equivalent: Rust `if cond` (strict `bool`), Go `if cond` (strict `bool`).",
    },
    ExplainEntry {
        code: "E004",
        category: ExplainCategory::Error,
        title: "Missing Mandatory `or` Guard",
        doc: "\
[E004] Missing Mandatory `or` Guard
Why: Fallible I/O, input, and OS calls must handle failure explicitly right at the call site instead of failing silently.
Wrong:
    arg 1 -> [input]
Right:
    arg 1 -> [input] or stop \"Missing input argument\"
Equivalent: Rust `Result` / `?` handling, Go explicit `if err != nil` checking.",
    },
    ExplainEntry {
        code: "E005",
        category: ExplainCategory::Error,
        title: "Complexity Depth Limit Exceeded (Max Depth 3)",
        doc: "\
[E005] Complexity Depth Limit Exceeded (Max Depth 3)
Why: Deeply nested blocks make control flow hard to follow and hide edge cases. Chant enforces max depth 3.
Wrong:
    if [ok] is true:
        each line in file \"a.txt\":
            if [line] is not empty:
                if [line] starts with \"ERR\":
                    show [line]
Right:
    each line in file \"a.txt\":
        skip if [line] is empty
        skip if [line] does not start with \"ERR\"
        show [line]
Equivalent: Early returns / guard clauses and helper function decomposition in Rust, Go, and C.",
    },
    ExplainEntry {
        code: "E006",
        category: ExplainCategory::Error,
        title: "Command Injection Shield (Tainted Shell Input)",
        doc: "\
[E006] Command Injection Shield (Tainted Shell Input)
Why: External input (`arg`, `env`, `ask`, `read`, `capture`) is marked [TAINTED]. Interpolating it into `/bin/sh` (`run \"...\"` / `capture text from \"...\"`) risks CWE-78 command injection.
Sanitizing (CLEAN vs [TAINTED]):
    - Raw TEXT from `arg`/`env`/`read`/`capture` remains [TAINTED] and must go via shell-free `capture exec [...]` or `run exec [...]`.
    - `to number [raw] -> [num] or stop \"bad number\"` validates and converts input into a CLEAN `NUMBER`, which cannot carry shell metacharacters.
Wrong:
    arg 1 -> [pat] or stop \"missing\"
    capture text from \"grep [pat] app.log\" into [out] or stop \"err\"
Right:
    arg 1 -> [pat] or stop \"missing\"
    capture exec [\"grep\", [pat], \"app.log\"] into [out] or stop \"err\"
Equivalent: Python `subprocess.run([...], shell=False)`, Rust `std::process::Command`, Go `exec.Command`.",
    },
    ExplainEntry {
        code: "E007",
        category: ExplainCategory::Error,
        title: "Undefined Symbol",
        doc: "\
[E007] Undefined Symbol
Why: A variable, enum, contract, or task was referenced before being declared or imported.
Wrong:
    show \"[total]\"
Right:
    total: 42
    show \"[total]\"",
    },
    ExplainEntry {
        code: "E008",
        category: ExplainCategory::Error,
        title: "Duplicate Definition",
        doc: "\
[E008] Duplicate Definition
Why: A variable, parameter, task, enum, variant, or contract was defined more than once in the same scope.
Wrong:
    x: 1
    x: 2
Right:
    mut x: 1
    x = 2",
    },
    ExplainEntry {
        code: "E009",
        category: ExplainCategory::Error,
        title: "Invalid Loop Control or Label",
        doc: "\
[E009] Invalid Loop Control or Label
Why: `break`/`skip` appeared outside a loop, or referenced a loop label that does not enclose the statement.
Wrong:
    break outer
Right:
    outer: repeat while true:
        break outer",
    },
    ExplainEntry {
        code: "E010",
        category: ExplainCategory::Error,
        title: "Declaration Must Be Top-Level",
        doc: "\
[E010] Declaration Must Be Top-Level
Why: `task`, `enum`, `contract`, `test`, and `bench` declarations cannot be nested inside functions or blocks.
Wrong:
    task outer():
        task inner():
            show \"hi\"
Right:
    task inner():
        show \"hi\"
    task outer():
        call inner()",
    },
    ExplainEntry {
        code: "E011",
        category: ExplainCategory::Error,
        title: "Module Import or Resolution Error",
        doc: "\
[E011] Module Import or Resolution Error
Why: An `import` path was not found, formed an import cycle, failed package resolution, or an imported module contained top-level imperative statements.
Wrong:
    import \"./missing.chs\"
Right:
    import \"./existing_lib.chs\"",
    },
    ExplainEntry {
        code: "E012",
        category: ExplainCategory::Error,
        title: "Non-Exhaustive `match` Statement",
        doc: "\
[E012] Non-Exhaustive `match` Statement
Why: Matching on an `enum` without a wildcard `_` arm must explicitly handle every variant so newly added states cannot be silently ignored.
Wrong:
    enum Status:
        Ok
        Err
    s: Status.Ok
    match [s]:
        Status.Ok -> show \"ok\"
Right:
    match [s]:
        Status.Ok -> show \"ok\"
        Status.Err -> show \"err\"
Equivalent: Rust exhaustive `match`, Swift exhaustive `switch`.",
    },
    ExplainEntry {
        code: "E013",
        category: ExplainCategory::Error,
        title: "Unresolved `Result<T, E>` Value",
        doc: "\
[E013] Unresolved `Result<T, E>` Value
Why: Errors in Chant are explicit values (`Result<T, E>`). Ignoring a returned `Result` can hide failures.
Wrong:
    call try_save(\"a.txt\")
Right:
    res: call try_save(\"a.txt\")
    let Ok(_) = [res] else:
        stop \"save failed\"
Equivalent: Rust `#[must_use]` on `Result`.",
    },
    ExplainEntry {
        code: "E014",
        category: ExplainCategory::Error,
        title: "Purity Violation in `# @pure` or `|>` Pipe",
        doc: "\
[E014] Purity Violation in `# @pure` or `|>` Pipe
Why: Tasks marked `# @pure` or called via `|>` cannot perform I/O (`show`, `read`, `write`, `run`), access CLI/env, or mutate outer state.
Wrong:
    # @pure
    task log_and_add(a: NUMBER, b: NUMBER) -> NUMBER:
        show \"[a]\"
        return [a] + [b]
Right:
    # @pure
    task add(a: NUMBER, b: NUMBER) -> NUMBER:
        return [a] + [b]",
    },
    ExplainEntry {
        code: "E015",
        category: ExplainCategory::Error,
        title: "Resource Leak (`#[must_close]` Handle Not Closed)",
        doc: "\
[E015] Resource Leak (`#[must_close]` Handle Not Closed)
Why: Handles returned by `#[must_close]` tasks must be closed along all execution paths (ideally with `defer` or `errdefer`).
Wrong:
    task use_writer():
        w: call io_stdout_writer()
Right:
    task use_writer():
        w: call io_stdout_writer()
        defer call io_close([w])",
    },
    ExplainEntry {
        code: "E016",
        category: ExplainCategory::Error,
        title: "Compile-Time `const` or `static_assert` Error",
        doc: "\
[E016] Compile-Time `const` or `static_assert` Error
Why: `const` and `static_assert` only accept compile-time constants without cycles, and `static_assert` must evaluate to `true`.
Wrong:
    const BAD: 0
    static_assert [BAD] > 0, \"BAD must be > 0\"
Right:
    const GOOD: 4
    static_assert [GOOD] > 0, \"GOOD must be > 0\"",
    },
    ExplainEntry {
        code: "E017",
        category: ExplainCategory::Error,
        title: "Dangling Escape / Stack Lifetime Error",
        doc: "\
[E017] Dangling Escape / Stack Lifetime Error
Why: Returning a `SLICE` view pointing into a local or interpolated buffer would dangle after the task returns.
Wrong:
    task bad() -> SLICE:
        s: \"x=[1]\"
        return [s][0..1]
Right:
    task good() -> TEXT:
        return \"x=[1]\"",
    },
    ExplainEntry {
        code: "E018",
        category: ExplainCategory::Error,
        title: "Use After Move",
        doc: "\
[E018] Use After Move
Why: Heap-owning collections (`LIST`, `MAP`) are moved by default on assignment or call. Reuse requires `.clone()`.
Wrong:
    xs: [1, 2]
    ys: [xs]
    show \"[xs]\"
Right:
    xs: [1, 2]
    ys: [xs].clone()
    show \"[xs]\"",
    },
    ExplainEntry {
        code: "E019",
        category: ExplainCategory::Error,
        title: "Definite Assignment or Cleanup Control-Flow Error",
        doc: "\
[E019] Definite Assignment or Cleanup Control-Flow Error
Why: An uninitialized variable was read before assignment on all paths, or `return`/`break`/`skip` appeared inside `defer`/`errdefer`.
Wrong:
    x: NUMBER
    show \"[x]\"
Right:
    x: NUMBER
    x = 10
    show \"[x]\"",
    },
    ExplainEntry {
        code: "E020",
        category: ExplainCategory::Error,
        title: "Infinite Generic Instantiation",
        doc: "\
[E020] Infinite Generic Instantiation
Why: Recursive generic monomorphization exceeded the compiler's instantiation depth limit.
Wrong:
    task rec<T>(x: T) -> NUMBER:
        return call rec([x])
Right:
    task base(x: NUMBER) -> NUMBER:
        return [x]",
    },
    ExplainEntry {
        code: "E026",
        category: ExplainCategory::Error,
        title: "Unthrottled `repeat forever` Loop",
        doc: "\
[E026] Unthrottled `repeat forever` Loop
Why: `repeat forever:` without `sleep`, `stop`, `exit`, or `return` would spin at 100% CPU forever.
Wrong:
    repeat forever:
        show \"tick\"
Right:
    repeat forever:
        show \"tick\"
        sleep 1 s",
    },

    // -------------------------------------------------------------------------
    // Strict Lint Warnings (W)
    // -------------------------------------------------------------------------
    ExplainEntry {
        code: "W001",
        category: ExplainCategory::Warning,
        title: "Unused Variable or Dead `mut` Binding",
        doc: "\
[W001] Unused Variable or Dead `mut` Binding
Why: Unused variables or `mut` bindings that are never mutated obscure intent and cause dead writes.
Wrong:
    mut x: 10
    show \"[x]\"
Right:
    x: 10
    show \"[x]\"
Suppress locally (if intentional): prefix with `_` (`_x: 10`) or use `#[allow(W001)]`.",
    },
    ExplainEntry {
        code: "W002",
        category: ExplainCategory::Warning,
        title: "Unused Task / Unreachable Code",
        doc: "\
[W002] Unused Task / Unreachable Code
Why: Dead tasks or statements after `stop`/`return`/`exit` clutter the module and never run.
Wrong:
    task helper() -> NUMBER:
        return 1
    show \"hi\"
Right:
    task helper() -> NUMBER:
        return 1
    v: call helper()
    show \"[v]\"",
    },
    ExplainEntry {
        code: "W003",
        category: ExplainCategory::Warning,
        title: "Redundant Self-Assignment",
        doc: "\
[W003] Redundant Self-Assignment
Why: Assigning `[x]` back to `x` (`x = [x]`) is a no-op and usually indicates a typo.
Wrong:
    mut x: 1
    x = [x]
Right:
    mut x: 1
    x += 1",
    },
    ExplainEntry {
        code: "W004",
        category: ExplainCategory::Warning,
        title: "Variable Shadowing in Same Scope",
        doc: "\
[W004] Variable Shadowing in Same Scope
Why: Re-declaring a name in the same block makes it easy to read the wrong value.
Wrong:
    task f():
        val: 1
        if true:
            val: 2
Right:
    task f():
        val: 1
        if true:
            next_val: 2",
    },
    ExplainEntry {
        code: "W005",
        category: ExplainCategory::Warning,
        title: "Unbounded Recursion Without Clear Base Case",
        doc: "\
[W005] Unbounded Recursion Without Clear Base Case
Why: Recursive tasks without an explicit early `return` risk stack overflow at runtime.
Wrong:
    task spin(n: NUMBER) -> NUMBER:
        return call spin([n] - 1)
Right:
    task count_down(n: NUMBER) -> NUMBER:
        if [n] <= 0:
            return 0
        return call count_down([n] - 1)",
    },
    ExplainEntry {
        code: "W006",
        category: ExplainCategory::Warning,
        title: "Potential Dangling Slice View",
        doc: "\
[W006] Potential Dangling Slice View
Why: Returning a `SLICE` backed by a local interpolated string may outlive scratch memory.
Wrong:
    task bad(n: NUMBER) -> SLICE:
        s: \"n=[n]\"
        return [s][0..1]
Right:
    task good(n: NUMBER) -> TEXT:
        return \"n=[n]\"",
    },
    ExplainEntry {
        code: "W007",
        category: ExplainCategory::Warning,
        title: "Suboptimal Struct Memory Layout",
        doc: "\
[W007] Suboptimal Struct Memory Layout
Why: Ordering smaller fields before larger ones inserts alignment padding bytes; packing largest-to-smallest saves RAM.",
    },
    ExplainEntry {
        code: "W008",
        category: ExplainCategory::Warning,
        title: "Loop-Invariant Allocation",
        doc: "\
[W008] Loop-Invariant Allocation
Why: Calling `arena_create` inside a loop allocates a fresh arena per iteration instead of hoisting and resetting it.
Wrong:
    repeat 10 times:
        a: call arena_create(4096)
Right:
    a: call arena_create(4096)
    repeat 10 times:
        call arena_trim()",
    },
    ExplainEntry {
        code: "W009",
        category: ExplainCategory::Warning,
        title: "Dead Store",
        doc: "\
[W009] Dead Store
Why: A variable was written and overwritten before ever being read.",
    },
    ExplainEntry {
        code: "W010",
        category: ExplainCategory::Warning,
        title: "Dead `[pure]` Call",
        doc: "\
[W010] Dead `[pure]` Call
Why: Calling a `[pure]` task and discarding its return value accomplishes no work.",
    },
    ExplainEntry {
        code: "W011",
        category: ExplainCategory::Warning,
        title: "Large Stack Buffer Allocation",
        doc: "\
[W011] Large Stack Buffer Allocation
Why: Very large local buffers on the stack risk stack overflow; prefer `Arena` or streaming I/O.",
    },
    ExplainEntry {
        code: "W012",
        category: ExplainCategory::Warning,
        title: "Suspicious Empty Statement / Branch",
        doc: "\
[W012] Suspicious Empty Statement / Branch
Why: A control-flow branch has no observable effect and may indicate unfinished logic.",
    },
    ExplainEntry {
        code: "W013",
        category: ExplainCategory::Warning,
        title: "Constant Condition",
        doc: "\
[W013] Constant Condition
Why: An `if` condition always evaluates to `true` or `false`, making the other branch dead code.",
    },
    ExplainEntry {
        code: "W014",
        category: ExplainCategory::Warning,
        title: "Direct Float Equality Comparison",
        doc: "\
[W014] Direct Float Equality Comparison
Why: `NUMBER` is IEEE-754 double; direct `==`/`!=` on computed floats can fail from rounding. Use a tolerance check or `#[allow(W014)]` for exact integers.
Wrong:
    assert (0.1 + 0.2) == 0.3
Right:
    diff: (0.1 + 0.2) - 0.3
    assert [diff] < 0.000001 and [diff] > -0.000001",
    },

    // -------------------------------------------------------------------------
    // Topic Guides
    // -------------------------------------------------------------------------
    ExplainEntry {
        code: "RETURN",
        category: ExplainCategory::Topic,
        title: "Task Return Types & Explicit Propagation",
        doc: "\
[RETURN] Task Return Types & Explicit Propagation
Why: Tasks declare return types with `-> TYPE` (or `-> Result<T, E>`). Values are returned explicitly with `return <expr>`.
Example:
    task double_it(x: NUMBER) -> NUMBER:
        return [x] * 2",
    },
    ExplainEntry {
        code: "TEST",
        category: ExplainCategory::Topic,
        title: "Inline Unit Tests (`test \"...\":`)",
        doc: "\
[TEST] Inline Unit Tests (`test \"...\":`)
Why: `test \"description\":` blocks run with `chant test` and are stripped from production `--release` binaries.
Example:
    test \"addition\":
        assert_eq(2 + 2, 4)",
    },
    ExplainEntry {
        code: "ASSERT",
        category: ExplainCategory::Topic,
        title: "Assertions (`assert` & `assert_eq`)",
        doc: "\
[ASSERT] Assertions (`assert` & `assert_eq`)
Why: `assert <cond>` and `assert_eq(actual, expected)` verify invariants inside `test` blocks.
Example:
    test \"checks\":
        assert 3 > 2
        assert_eq(3 * 3, 9)",
    },
];
