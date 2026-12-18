//! Completion: what to offer at a caret of an SQL script.  The context comes from the tokens
//! before the caret (which clause, which parenthesis, a `name.` qualifier) and the names from the
//! tolerant tree and the [`Analysis`], so `SELECT u.| FROM users u` knows `u` is `users`.
//!
//! The result does not depend on the UI: [`CompletionItem`]s carry the label, a kind, a detail
//! line, the text to insert, where to put the caret in it and a sort key.

use super::ast::*;
use super::dialect::{self, Dialect};
use super::lexer::{Token, TokenKind, tokenize};
use super::parser::parse_script;
use super::resolve::{Analysis, Catalog, ScopeKind, SourceKind, TableKey, analyze_statement};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Keyword,
    Table,
    View,
    Column,
    /// A table alias (inserted with a dot after it).
    Alias,
    Function,
    Schema,
    Cte,
    /// A join with its ON condition worked out from the foreign keys.
    Join,
    Type,
    Snippet,
    /// A column that is (part of) the table's primary key.
    PrimaryKey,
    /// A column that is (part of) a foreign key.
    ForeignKey,
    /// A parameter marker (`:name`, `?`, `$1`).
    Param,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompletionItem {
    pub label: String,
    pub kind: ItemKind,
    /// A short line after the label: a column's type, a table's kind, a function's signature.
    pub detail: String,
    /// A longer explanation, when there is one.
    pub doc: String,
    pub insert_text: String,
    /// Where to put the caret in `insert_text` (default: at its end).
    pub caret: Option<usize>,
    /// Sort by this, ascending.
    pub sort_key: String,
}

/// What the caret is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// A string, a comment or a quoted name's text: nothing to offer.
    None,
    StatementStart,
    /// A table name is expected (after FROM, JOIN, INTO, UPDATE...).
    TableName,
    /// After a table (and its alias) in FROM: clauses and joins.
    AfterTable,
    /// An expression: the select list, WHERE, ON, SET...
    Expression,
    /// The ON condition of a join.
    JoinCondition,
    /// The column list of an INSERT.
    InsertColumns,
    /// After `name.`: the columns (or tables) of the name.
    Qualified,
    /// A type name.
    TypeName,
    /// After a select list item or another place where only keywords continue.
    Clauses,
}

#[derive(Clone, Debug)]
pub struct Completion {
    /// What the items replace: the word the caret is in (empty at a blank).
    pub replace: Span,
    pub context: Context,
    pub items: Vec<CompletionItem>,
}

/// Scripts longer than this are completed from the statement around the caret alone.
const WINDOW_OVER: usize = 100_000;

/// Completes at `offset` of `text`.
pub fn complete(text: &str, offset: usize, cat: &Catalog<'_>) -> Completion {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    if text.len() > WINDOW_OVER {
        // A big script: the statement around the caret (and the blanks up to the caret) is all
        // that matters for the names; the tables earlier statements create are not looked at.
        let bounds = super::parser::statement_bounds(text, cat.dialect());
        let (mut a, mut b) = (offset, offset);
        if let Some(&(s, e)) = bounds
            .iter()
            .find(|(s, e)| *s <= offset && offset <= *e + 1)
        {
            let prior_end = bounds
                .iter()
                .rev()
                .find(|(_, pe)| *pe < s)
                .map_or(0, |(_, pe)| *pe);
            // A caret after a `;` starts a new statement.
            (a, b) = (
                if offset >= e
                    && text
                        .get(s..e.min(text.len()))
                        .is_some_and(|t| t.ends_with(';'))
                {
                    offset
                } else {
                    s
                },
                e.max(offset),
            );
            let _ = prior_end;
        } else if let Some(&(_, pe)) = bounds.iter().rev().find(|(_, pe)| *pe <= offset) {
            (a, b) = (pe, offset.max(pe));
        }
        while !text.is_char_boundary(a) {
            a -= 1;
        }
        while b < text.len() && !text.is_char_boundary(b) {
            b += 1;
        }
        let mut c = complete_in(&text[a..b], offset - a, cat);
        c.replace = Span::new(c.replace.start + a, c.replace.end + a);
        return c;
    }
    complete_in(text, offset, cat)
}

fn complete_in(text: &str, offset: usize, cat: &Catalog<'_>) -> Completion {
    let dialect = cat.dialect();
    let toks = tokenize(text, dialect);

    // The word under the caret.
    let mut word = Span::new(offset, offset);
    let mut prefix = String::new();
    let mut word_tok: Option<usize> = None;
    let mut param_word = false;
    for (i, t) in toks.iter().enumerate() {
        if t.start < offset && offset <= t.end || (t.start == offset && offset == t.end) {
            match t.kind {
                TokenKind::Word | TokenKind::Number => {
                    word = Span::new(t.start, t.end);
                    prefix = text[t.start..offset].to_string();
                    word_tok = Some(i);
                }
                TokenKind::QuotedIdent => {
                    word = Span::new(t.start, t.end);
                    prefix = text[t.start + 1..offset.max(t.start + 1)].to_string();
                    word_tok = Some(i);
                }
                TokenKind::String | TokenKind::LineComment | TokenKind::BlockComment
                    if t.end > offset || !t.ok =>
                {
                    return Completion {
                        replace: Span::new(offset, offset),
                        context: Context::None,
                        items: Vec::new(),
                    };
                }
                TokenKind::Param
                    if t.end == offset
                        && t.end > t.start + 1
                        && text[t.start..].starts_with([':', '@', '$']) =>
                {
                    word = Span::new(t.start, t.end);
                    prefix = text[t.start..offset].to_string();
                    param_word = true;
                }
                TokenKind::Param => {
                    return Completion {
                        replace: Span::new(offset, offset),
                        context: Context::None,
                        items: Vec::new(),
                    };
                }
                _ => {}
            }
        } else if t.start < offset
            && offset < t.end
            && matches!(
                t.kind,
                TokenKind::String | TokenKind::LineComment | TokenKind::BlockComment
            )
        {
            return Completion {
                replace: Span::new(offset, offset),
                context: Context::None,
                items: Vec::new(),
            };
        }
    }
    // A word that merely ends where a punctuation starts is still the word before the caret.
    let script = parse_script(text, dialect);
    let stmt_index = statement_index(&script, offset);
    let (stmt_start, stmt_end_tok) = match stmt_index {
        Some(i) => (
            script.statements[i].span.start,
            script.statements[i].span.end,
        ),
        None => (offset, offset),
    };
    // Tokens of the statement before the word.
    let before_limit = word.start;
    let ctoks: Vec<Token> = toks
        .iter()
        .copied()
        .filter(|t| t.start >= stmt_start && t.end <= before_limit && !t.is_comment())
        .collect();
    let _ = stmt_end_tok;
    let ctx = scan(text, &ctoks);

    let analysis: Option<Analysis> = stmt_index.map(|i| analyze_statement(cat, &script, i));

    let mut items: Vec<CompletionItem> = Vec::new();
    if param_word {
        // `:na|`: the parameters the script uses and the columns in reach, as markers.
        param_items(
            &mut items,
            text,
            &toks,
            cat,
            analysis.as_ref(),
            offset,
            true,
        );
        filter_and_sort(&mut items, &prefix, Context::Expression);
        return Completion {
            replace: word,
            context: Context::Expression,
            items,
        };
    }
    let context = decide(text, &ctx, &ctoks);
    match context {
        Context::None => {}
        Context::StatementStart => statement_keywords(&mut items, dialect),
        Context::TableName => table_names(&mut items, cat, analysis.as_ref(), offset, &ctx),
        Context::AfterTable => {
            clause_keywords(&mut items, &ctx);
        }
        Context::Clauses => clause_keywords(&mut items, &ctx),
        Context::TypeName => {
            for t in dialect::type_names(dialect) {
                items.push(item(t, ItemKind::Type, "type", t, "5"));
            }
        }
        Context::Qualified => qualified(&mut items, cat, analysis.as_ref(), offset, &ctx),
        Context::InsertColumns => {
            insert_columns(&mut items, cat, analysis.as_ref(), &ctx, text, &ctoks)
        }
        Context::JoinCondition => {
            join_conditions(&mut items, cat, analysis.as_ref(), offset, dialect);
            expression(&mut items, cat, analysis.as_ref(), offset, &ctx, false);
        }
        Context::Expression => {
            expression(&mut items, cat, analysis.as_ref(), offset, &ctx, true);
            // After `column =` (or another comparison): a parameter marker for that column.
            if let [.., l, op] = ctoks.as_slice()
                && matches!(l.kind, TokenKind::Word | TokenKind::QuotedIdent)
                && (op.kind == TokenKind::Operator
                    && matches!(op.text(text), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=")
                    || op.kind == TokenKind::Word
                        && matches!(
                            op.text(text).to_ascii_uppercase().as_str(),
                            "LIKE" | "ILIKE"
                        ))
            {
                let col = unquote(l.text(text));
                let col = col.rsplit('.').next().unwrap_or(&col).to_string();
                items.push(param_item(&format!(":{col}"), "parameter marker", "0"));
                param_items(
                    &mut items,
                    text,
                    &toks,
                    cat,
                    analysis.as_ref(),
                    offset,
                    false,
                );
                let marker = match dialect {
                    Dialect::MySql | Dialect::Sqlite | Dialect::Generic => "?",
                    _ => "$1",
                };
                items.push(param_item(marker, "positional parameter", "1"));
            }
            if ctx.frame.clause == Clause::Values
                && let (Some(i), Some(a)) = (stmt_index, analysis.as_ref())
            {
                values_hints(
                    &mut items,
                    text,
                    &ctoks,
                    &script.statements[i].stmt,
                    a,
                    dialect,
                );
            }
        }
    }
    match context {
        Context::StatementStart => snippets(&mut items, true),
        Context::AfterTable => snippets(&mut items, false),
        _ => {}
    }
    if context == Context::TableName
        && let Some(a) = &analysis
    {
        join_tables(&mut items, cat, a, offset, &ctx, dialect);
    }
    filter_and_sort(&mut items, &prefix, context);
    let _ = word_tok;
    Completion {
        replace: word,
        context,
        items,
    }
}

/// The index of the statement the caret is in: inside it, at its end, or in the blanks after it
/// up to the next statement or the `;` (a caret after the `;` starts a new one).
fn statement_index(script: &Script, offset: usize) -> Option<usize> {
    for (i, s) in script.statements.iter().enumerate() {
        let end = s.terminator.map_or(usize::MAX, |t| t.start);
        let next_start = script
            .statements
            .get(i + 1)
            .map_or(usize::MAX, |n| n.span.start);
        if s.span.start <= offset && offset <= end.min(next_start) {
            // Blanks after the statement but before its `;` belong to it.
            return Some(i);
        }
    }
    None
}

// ---- context -----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clause {
    None,
    With,
    Select,
    From,
    Join,
    Where,
    GroupBy,
    Having,
    OrderBy,
    Limit,
    On,
    Using,
    Set,
    Values,
    InsertInto,
    InsertColumns,
    Update,
    DeleteFrom,
    Returning,
    Qualify,
    CreateTable,
    CreateIndexOn,
    DropLike,
    AlterTable,
    SetOp,
    Explain,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableState {
    /// A table name is expected.
    Expect,
    /// A table name was written.
    Named,
    /// An alias (or AS) followed it.
    Aliased,
}

#[derive(Clone, Debug)]
struct Frame {
    clause: Clause,
    table_state: TableState,
    /// Opened by `(` followed by SELECT/WITH/VALUES.
    subquery: bool,
    /// Whether an expression item of the select list is complete (`SELECT a |`).
    item_done: bool,
    insert_table: Vec<String>,
    /// Opened by `CAST(`.
    cast: bool,
    /// Opened by a function call's `(`: a FROM inside is that function's (EXTRACT, SUBSTRING).
    call: bool,
}

#[derive(Debug)]
struct Ctx {
    frame: Frame,
    /// The words just before the caret, upper case, last first.
    last: Vec<String>,
    /// The name path before a `.` that ends the tokens before the caret.
    qualifier: Option<Vec<String>>,
    no_tokens: bool,
    after_cast_as: bool,
    after_colons: bool,
    in_create_columns: bool,
    /// The previous token is a column name in a CREATE TABLE list.
    expect_type: bool,
    depth: usize,
}

fn upper(t: &Token, text: &str) -> String {
    t.text(text).to_ascii_uppercase()
}

fn scan(text: &str, toks: &[Token]) -> Ctx {
    let new_frame = |clause| Frame {
        clause,
        table_state: TableState::Expect,
        subquery: false,
        item_done: false,
        insert_table: Vec::new(),
        cast: false,
        call: false,
    };
    let mut stack: Vec<Frame> = vec![new_frame(Clause::None)];
    let mut create_depth: Option<usize> = None;
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        let up = upper(t, text);
        let is_word = t.kind == TokenKind::Word;
        let next_up = toks.get(i + 1).map(|n| upper(n, text)).unwrap_or_default();
        let depth = stack.len() - 1;
        if t.kind == TokenKind::Punct && up == "(" {
            let is_sub = matches!(next_up.as_str(), "SELECT" | "WITH" | "VALUES");
            let top_clause = stack[depth].clause;
            let prev_is_name =
                i > 0 && matches!(toks[i - 1].kind, TokenKind::Word | TokenKind::QuotedIdent);
            let mut f = new_frame(if is_sub { Clause::None } else { Clause::Other });
            f.subquery = is_sub;
            if top_clause == Clause::InsertInto
                && prev_is_name
                && stack[depth].table_state == TableState::Named
            {
                f.clause = Clause::InsertColumns;
                f.insert_table = stack[depth].insert_table.clone();
            } else if top_clause == Clause::CreateTable && prev_is_name && create_depth.is_none() {
                f.clause = Clause::CreateTable;
                create_depth = Some(depth + 1);
            } else if top_clause == Clause::CreateIndexOn && prev_is_name {
                f.clause = Clause::InsertColumns;
                f.insert_table = stack[depth].insert_table.clone();
            } else if !is_sub {
                // Parentheses inside an expression or a FROM list keep the surrounding clause.
                f.clause = if matches!(top_clause, Clause::Values) {
                    Clause::Values
                } else {
                    top_clause
                };
                if matches!(top_clause, Clause::From | Clause::Join) {
                    f.table_state = TableState::Expect;
                }
            }
            if i > 0 && toks[i - 1].is_word(text, "cast") {
                f.cast = true;
            }
            if prev_is_name && !is_sub && f.clause != Clause::InsertColumns {
                let p = upper(&toks[i - 1], text);
                if toks[i - 1].kind == TokenKind::Word
                    && !dialect::is_reserved(&p)
                    && !matches!(
                        p.as_str(),
                        "EXISTS" | "ANY" | "SOME" | "VALUES" | "USING" | "TABLE"
                    )
                {
                    f.call = true;
                }
            }
            stack.push(f);
            i += 1;
            continue;
        }
        if t.kind == TokenKind::Punct && up == ")" {
            if stack.len() > 1 {
                let closed = stack.pop().unwrap();
                if create_depth == Some(stack.len() + 1) {
                    create_depth = None;
                }
                let top = stack.last_mut().unwrap();
                if matches!(top.clause, Clause::From | Clause::Join)
                    && top.table_state == TableState::Expect
                {
                    top.table_state = TableState::Named;
                }
                if closed.subquery || matches!(top.clause, Clause::Select) {
                    top.item_done = true;
                }
            }
            i += 1;
            continue;
        }
        let top = stack.last_mut().unwrap();
        if is_word {
            let set_clause = |top: &mut Frame, c: Clause| {
                top.clause = c;
                top.table_state = TableState::Expect;
                top.item_done = false;
            };
            match up.as_str() {
                "WITH" if top.clause == Clause::None => set_clause(top, Clause::With),
                "SELECT" => set_clause(top, Clause::Select),
                "FROM" if top.clause == Clause::DeleteFrom || top.call => {}
                "FROM" => {
                    if matches!(
                        top.clause,
                        Clause::Select
                            | Clause::None
                            | Clause::Set
                            | Clause::Update
                            | Clause::Returning
                            | Clause::Where
                            | Clause::GroupBy
                            | Clause::Having
                            | Clause::OrderBy
                            | Clause::Join
                            | Clause::From
                            | Clause::On
                            | Clause::Values
                            | Clause::With
                            | Clause::Other
                    ) {
                        set_clause(top, Clause::From);
                    }
                }
                "WHERE" => set_clause(top, Clause::Where),
                "HAVING" => set_clause(top, Clause::Having),
                "QUALIFY" => set_clause(top, Clause::Qualify),
                "LIMIT" | "OFFSET" | "FETCH" => set_clause(top, Clause::Limit),
                "RETURNING" => set_clause(top, Clause::Returning),
                "SET"
                    if matches!(
                        top.clause,
                        Clause::Update | Clause::Join | Clause::From | Clause::Set
                    ) =>
                {
                    set_clause(top, Clause::Set)
                }
                "ON" if matches!(top.clause, Clause::Join | Clause::From) => {
                    set_clause(top, Clause::On)
                }
                "USING" if matches!(top.clause, Clause::Join | Clause::From) => {
                    set_clause(top, Clause::Using)
                }
                "JOIN" => {
                    set_clause(top, Clause::Join);
                }
                "UNION" | "INTERSECT" | "EXCEPT" => set_clause(top, Clause::SetOp),
                "VALUES" => set_clause(top, Clause::Values),
                "INTO"
                    if matches!(
                        toks.get(i.wrapping_sub(1))
                            .map(|t| upper(t, text))
                            .as_deref(),
                        Some("INSERT" | "REPLACE") | Some("OR") | Some("IGNORE")
                    ) || top.clause == Clause::None =>
                {
                    set_clause(top, Clause::InsertInto);
                }
                "UPDATE" if top.clause == Clause::None => set_clause(top, Clause::Update),
                "DELETE" if top.clause == Clause::None => set_clause(top, Clause::DeleteFrom),
                // `TRUNCATE [TABLE] name`.
                "TRUNCATE" if top.clause == Clause::None => set_clause(top, Clause::DropLike),
                "BY" if i > 0 => {
                    let p = upper(&toks[i - 1], text);
                    if p == "GROUP" {
                        set_clause(top, Clause::GroupBy);
                    } else if p == "ORDER" {
                        set_clause(top, Clause::OrderBy);
                    }
                }
                "TABLE"
                    if i > 0
                        && matches!(
                            upper(&toks[i - 1], text).as_str(),
                            "CREATE" | "TEMP" | "TEMPORARY" | "EXISTS"
                        ) =>
                {
                    set_clause(top, Clause::CreateTable)
                }
                "TABLE"
                    if i > 0
                        && matches!(upper(&toks[i - 1], text).as_str(), "DROP" | "TRUNCATE")
                        || (up == "TABLE" && i > 0 && upper(&toks[i - 1], text) == "EXISTS") =>
                {
                    set_clause(top, Clause::DropLike)
                }
                "TABLE" if i > 0 && upper(&toks[i - 1], text) == "ALTER" => {
                    set_clause(top, Clause::AlterTable)
                }
                "VIEW" | "INDEX"
                    if i > 0 && matches!(upper(&toks[i - 1], text).as_str(), "DROP") =>
                {
                    set_clause(top, Clause::DropLike)
                }
                "EXPLAIN" => set_clause(top, Clause::Explain),
                _ => {
                    // A word: a name, an alias, an expression word.
                    match top.clause {
                        Clause::From
                        | Clause::Join
                        | Clause::InsertInto
                        | Clause::Update
                        | Clause::DeleteFrom
                        | Clause::DropLike
                        | Clause::AlterTable
                        | Clause::CreateTable
                        | Clause::CreateIndexOn => {
                            if !matches!(
                                up.as_str(),
                                "AS" | "ONLY"
                                    | "IF"
                                    | "NOT"
                                    | "EXISTS"
                                    | "LATERAL"
                                    | "INNER"
                                    | "LEFT"
                                    | "RIGHT"
                                    | "FULL"
                                    | "CROSS"
                                    | "NATURAL"
                                    | "OUTER"
                                    | "OR"
                                    | "REPLACE"
                                    | "IGNORE"
                                    | "TEMP"
                                    | "TEMPORARY"
                                    | "UNIQUE"
                                    | "CONCURRENTLY"
                            ) {
                                match top.table_state {
                                    TableState::Expect => {
                                        top.table_state = TableState::Named;
                                        if matches!(
                                            top.clause,
                                            Clause::InsertInto | Clause::CreateIndexOn
                                        ) {
                                            top.insert_table = vec![t.text(text).to_string()];
                                        }
                                    }
                                    TableState::Named => top.table_state = TableState::Aliased,
                                    TableState::Aliased => {}
                                }
                            } else if up == "AS" {
                                // The alias follows.
                            }
                        }
                        Clause::Select | Clause::Returning => {
                            top.item_done = !matches!(
                                up.as_str(),
                                "AS" | "DISTINCT"
                                    | "ALL"
                                    | "TOP"
                                    | "AND"
                                    | "OR"
                                    | "NOT"
                                    | "IN"
                                    | "IS"
                                    | "LIKE"
                                    | "BETWEEN"
                                    | "CASE"
                                    | "WHEN"
                                    | "THEN"
                                    | "ELSE"
                                    | "EXISTS"
                            );
                        }
                        _ => {}
                    }
                    if up == "INDEX" && i > 0 && upper(&toks[i - 1], text) != "DROP" {
                        // CREATE [UNIQUE] INDEX name ON table (cols)
                    }
                    if up == "ON" && top.clause == Clause::None {
                        // handled below
                    }
                }
            }
            // CREATE INDEX name ON table: ON after INDEX name.
            if up == "ON"
                && matches!(top.clause, Clause::None | Clause::Other)
                && toks.iter().take(i).any(|x| x.is_word(text, "index"))
            {
                top.clause = Clause::CreateIndexOn;
                top.table_state = TableState::Expect;
            }
            i += 1;
            continue;
        }
        if t.kind == TokenKind::Punct && up == "," {
            match top.clause {
                Clause::From | Clause::Join => top.table_state = TableState::Expect,
                Clause::Select | Clause::Returning => top.item_done = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        if t.kind == TokenKind::QuotedIdent {
            match top.clause {
                Clause::From
                | Clause::Join
                | Clause::InsertInto
                | Clause::Update
                | Clause::DeleteFrom
                | Clause::DropLike
                | Clause::AlterTable => match top.table_state {
                    TableState::Expect => {
                        top.table_state = TableState::Named;
                        if top.clause == Clause::InsertInto {
                            top.insert_table = vec![
                                t.text(text)
                                    .trim_matches(|c| c == '"' || c == '`')
                                    .to_string(),
                            ];
                        }
                    }
                    TableState::Named => top.table_state = TableState::Aliased,
                    TableState::Aliased => {}
                },
                Clause::Select | Clause::Returning => top.item_done = true,
                _ => {}
            }
        }
        if matches!(
            t.kind,
            TokenKind::Number | TokenKind::String | TokenKind::Param
        ) && matches!(top.clause, Clause::Select | Clause::Returning)
        {
            top.item_done = true;
        }
        if t.kind == TokenKind::Operator && matches!(top.clause, Clause::Select | Clause::Returning)
        {
            // `SELECT *` is a whole item; any other operator wants an operand.
            let star_item = up == "*"
                && (i == 0
                    || matches!(
                        upper(&toks[i - 1], text).as_str(),
                        "SELECT" | "," | "DISTINCT" | "ALL"
                    ));
            top.item_done = star_item;
        }
        if t.kind == TokenKind::Punct && up == "." {
            // `schema.table`: the name continues.
            if matches!(
                top.clause,
                Clause::From
                    | Clause::Join
                    | Clause::InsertInto
                    | Clause::Update
                    | Clause::DeleteFrom
            ) && top.table_state == TableState::Named
            {
                top.table_state = TableState::Expect;
            }
        }
        i += 1;
    }
    let frame = stack
        .last()
        .cloned()
        .unwrap_or_else(|| new_frame(Clause::None));
    // The words just before the caret, last first.
    let last: Vec<String> = toks.iter().rev().take(4).map(|t| upper(t, text)).collect();
    // `a.b.|`: the path before the dot.
    let mut qualifier = None;
    if let Some(l) = toks.last()
        && l.kind == TokenKind::Punct
        && l.text(text) == "."
    {
        let mut parts = Vec::new();
        let mut j = toks.len() - 1;
        loop {
            // toks[j] is a '.'; the name before it:
            if j == 0 {
                break;
            }
            let n = &toks[j - 1];
            if !matches!(n.kind, TokenKind::Word | TokenKind::QuotedIdent) {
                break;
            }
            parts.push(unquote(n.text(text)));
            if j >= 3 && toks[j - 2].kind == TokenKind::Punct && toks[j - 2].text(text) == "." {
                j -= 2;
            } else {
                break;
            }
        }
        parts.reverse();
        if !parts.is_empty() {
            qualifier = Some(parts);
        }
    }
    let after_cast_as = last.first().map(String::as_str) == Some("AS") && frame.cast;
    let after_colons = toks
        .last()
        .is_some_and(|t| t.kind == TokenKind::Operator && t.text(text) == "::");
    // CREATE TABLE t (col |
    let in_create_columns =
        create_depth == Some(stack.len() - 1) && frame.clause == Clause::CreateTable;
    let expect_type = in_create_columns
        && toks.len() >= 2
        && matches!(
            toks[toks.len() - 1].kind,
            TokenKind::Word | TokenKind::QuotedIdent
        )
        && {
            let p = &toks[toks.len() - 2];
            p.kind == TokenKind::Punct && matches!(p.text(text), "(" | ",")
        };
    Ctx {
        frame,
        last,
        qualifier,
        no_tokens: toks.is_empty(),
        after_cast_as,
        after_colons,
        in_create_columns,
        expect_type,
        depth: stack.len() - 1,
    }
}

fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'"' | b'`' | b'[') {
        let inner = &s[1..];
        let inner = inner.strip_suffix(['"', '`', ']']).unwrap_or(inner);
        return inner.replace("\"\"", "\"").replace("``", "`");
    }
    s.to_string()
}

fn decide(text: &str, ctx: &Ctx, toks: &[Token]) -> Context {
    let _ = (text, toks);
    if ctx.qualifier.is_some() {
        return Context::Qualified;
    }
    if ctx.after_colons || ctx.after_cast_as || ctx.expect_type {
        return Context::TypeName;
    }
    if ctx.no_tokens {
        return Context::StatementStart;
    }
    let last = ctx.last.first().map(String::as_str).unwrap_or("");
    let f = &ctx.frame;
    // `REFERENCES |` (a foreign key, in CREATE or ALTER TABLE): a table name.
    if last == "REFERENCES" {
        return Context::TableName;
    }
    // After a `;`-less new statement keyword set: EXPLAIN / WITH.
    match f.clause {
        Clause::None => {
            if ctx.depth > 0 && f.subquery {
                return Context::StatementStart;
            }
            if last == ")" || last == "AS" {
                return Context::Clauses;
            }
            Context::StatementStart
        }
        Clause::Explain => Context::StatementStart,
        Clause::With => {
            if last == "AS" || last == "(" {
                Context::None
            } else if last == ")" {
                Context::StatementStart
            } else {
                Context::None
            }
        }
        Clause::Select | Clause::Returning => {
            if f.item_done && !matches!(last, "," | "(" | "SELECT" | "DISTINCT") {
                // After an item: operators and FROM... but also further expression words.
                Context::Clauses
            } else {
                Context::Expression
            }
        }
        Clause::From
        | Clause::Join
        | Clause::Update
        | Clause::DeleteFrom
        | Clause::DropLike
        | Clause::AlterTable
        | Clause::InsertInto
        | Clause::CreateIndexOn => match f.table_state {
            TableState::Expect => {
                if f.clause == Clause::InsertInto && last == ")" {
                    Context::Clauses
                } else {
                    Context::TableName
                }
            }
            TableState::Named | TableState::Aliased => {
                if f.clause == Clause::InsertInto {
                    Context::Clauses
                } else {
                    Context::AfterTable
                }
            }
        },
        Clause::On => Context::JoinCondition,
        Clause::Using => Context::None,
        Clause::InsertColumns => Context::InsertColumns,
        Clause::CreateTable => {
            if ctx.in_create_columns {
                if last == "(" || last == "," {
                    Context::None
                } else {
                    Context::Clauses
                }
            } else {
                Context::None
            }
        }
        Clause::Values => Context::Expression,
        Clause::SetOp => Context::StatementStart,
        _ => Context::Expression,
    }
}

// ---- items -------------------------------------------------------------------------------

fn item(label: &str, kind: ItemKind, detail: &str, insert: &str, rank: &str) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        kind,
        detail: detail.to_string(),
        doc: String::new(),
        insert_text: insert.to_string(),
        caret: None,
        sort_key: format!("{rank}{}", label.to_lowercase()),
    }
}

fn keyword(out: &mut Vec<CompletionItem>, kw: &str, rank: &str) {
    out.push(item(kw, ItemKind::Keyword, "keyword", kw, rank));
}

fn statement_keywords(out: &mut Vec<CompletionItem>, d: Dialect) {
    for k in [
        "SELECT",
        "INSERT INTO",
        "UPDATE",
        "DELETE FROM",
        "WITH",
        "CREATE TABLE",
        "CREATE INDEX",
        "CREATE VIEW",
        "DROP TABLE",
        "ALTER TABLE",
        "EXPLAIN",
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
    ] {
        keyword(out, k, "1");
    }
    if d == Dialect::Sqlite {
        keyword(out, "PRAGMA", "2");
        keyword(out, "VACUUM", "2");
    }
    out.push(CompletionItem {
        label: "SELECT * FROM".into(),
        kind: ItemKind::Snippet,
        detail: "snippet".into(),
        doc: "Select every column of a table.".into(),
        insert_text: "SELECT * FROM ".into(),
        caret: None,
        sort_key: "2select * from".into(),
    });
}

fn clause_keywords(out: &mut Vec<CompletionItem>, ctx: &Ctx) {
    let f = &ctx.frame;
    let words: &[&str] = match f.clause {
        Clause::Select | Clause::Returning => &[
            "FROM",
            "AS",
            "AND",
            "OR",
            "NOT",
            "IN",
            "IS NULL",
            "IS NOT NULL",
            "LIKE",
            "BETWEEN",
            "ASC",
            "DESC",
        ],
        Clause::From | Clause::Join => {
            if f.table_state == TableState::Aliased {
                &[
                    "WHERE",
                    "JOIN",
                    "INNER JOIN",
                    "LEFT JOIN",
                    "RIGHT JOIN",
                    "FULL JOIN",
                    "CROSS JOIN",
                    "GROUP BY",
                    "ORDER BY",
                    "HAVING",
                    "LIMIT",
                    "UNION",
                    "UNION ALL",
                    "ON",
                    "USING",
                ]
            } else {
                &[
                    "AS",
                    "WHERE",
                    "JOIN",
                    "INNER JOIN",
                    "LEFT JOIN",
                    "RIGHT JOIN",
                    "FULL JOIN",
                    "CROSS JOIN",
                    "GROUP BY",
                    "ORDER BY",
                    "HAVING",
                    "LIMIT",
                    "UNION",
                    "UNION ALL",
                    "ON",
                    "USING",
                ]
            }
        }
        Clause::Update => &["SET", "AS"],
        Clause::DeleteFrom => &["WHERE", "USING", "RETURNING"],
        Clause::InsertInto => &["VALUES", "SELECT", "DEFAULT VALUES", "WITH"],
        Clause::CreateTable => &[
            "NOT NULL",
            "PRIMARY KEY",
            "UNIQUE",
            "DEFAULT",
            "REFERENCES",
            "CHECK",
            "AUTOINCREMENT",
        ],
        _ => &[
            "AND",
            "OR",
            "NOT",
            "IN",
            "IS NULL",
            "IS NOT NULL",
            "LIKE",
            "BETWEEN",
            "GROUP BY",
            "ORDER BY",
            "HAVING",
            "LIMIT",
            "UNION",
            "ASC",
            "DESC",
        ],
    };
    for (i, w) in words.iter().enumerate() {
        keyword(out, w, &format!("1{:02}", i));
    }
}

/// Tables, views and CTEs for a place that expects a table name.
fn table_names(
    out: &mut Vec<CompletionItem>,
    cat: &Catalog<'_>,
    a: Option<&Analysis>,
    offset: usize,
    _ctx: &Ctx,
) {
    let d = cat.dialect();
    // Common table expressions visible here.
    if let Some(a) = a {
        for c in &a.ctes {
            if c.span.start < offset {
                out.push(CompletionItem {
                    label: c.name.clone(),
                    kind: ItemKind::Cte,
                    detail: format!("CTE, {} columns", c.columns.len()),
                    doc: String::new(),
                    insert_text: d.quote_ident(&c.name, false),
                    caret: None,
                    sort_key: format!("0{}", c.name.to_lowercase()),
                });
            }
        }
        for t in a.script_tables.iter() {
            out.push(table_item(t, d, "1"));
        }
    }
    for t in &cat.schema().tables {
        out.push(table_item(t, d, "2"));
    }
    for s in cat.schema_names() {
        out.push(CompletionItem {
            label: s.clone(),
            kind: ItemKind::Schema,
            detail: "schema".into(),
            doc: String::new(),
            insert_text: d.quote_ident(&s, false),
            caret: None,
            sort_key: format!("3{}", s.to_lowercase()),
        });
    }
}

fn table_item(t: &ccl::db::schema::TableInfo, d: Dialect, rank: &str) -> CompletionItem {
    let view = t.kind == ccl::db::schema::TableKind::View;
    let label = t.qualified_name();
    let insert = if t.schema.is_empty() {
        d.quote_ident(&t.name, false)
    } else {
        format!(
            "{}.{}",
            d.quote_ident(&t.schema, false),
            d.quote_ident(&t.name, false)
        )
    };
    CompletionItem {
        label: label.clone(),
        kind: if view {
            ItemKind::View
        } else {
            ItemKind::Table
        },
        detail: format!(
            "{}, {} columns",
            if view { "view" } else { "table" },
            t.columns.len()
        ),
        doc: String::new(),
        insert_text: insert,
        caret: None,
        sort_key: format!("{rank}{}", label.to_lowercase()),
    }
}

fn param_item(label: &str, detail: &str, rank: &str) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        kind: ItemKind::Param,
        detail: detail.to_string(),
        doc: String::new(),
        insert_text: label.to_string(),
        caret: None,
        sort_key: format!("{rank}{}", label.to_lowercase()),
    }
}

/// The parameter markers the script already uses (`:name`, `@name`, `$name`) and, when `columns`,
/// `:column` for every column of the tables in reach.
fn param_items(
    out: &mut Vec<CompletionItem>,
    text: &str,
    toks: &[Token],
    cat: &Catalog<'_>,
    a: Option<&Analysis>,
    offset: usize,
    columns: bool,
) {
    let mut seen: Vec<String> = Vec::new();
    for t in toks
        .iter()
        .filter(|t| t.kind == TokenKind::Param && !(t.start < offset && offset <= t.end))
    {
        let name = t.text(text);
        if name.len() > 1
            && name.starts_with([':', '@', '$'])
            && !name[1..].chars().all(|c| c.is_ascii_digit())
            && !seen.iter().any(|s| s.eq_ignore_ascii_case(name))
        {
            seen.push(name.to_string());
            out.push(param_item(name, "parameter in this script", "0"));
        }
    }
    if columns
        && let Some(a) = a
        && let Some(scope) = a.scope_at(offset)
    {
        for s in a.chain(scope) {
            for src in &a.scopes[s].sources {
                for c in &src.columns {
                    let label = format!(":{}", c.name);
                    if !seen.iter().any(|x| x.eq_ignore_ascii_case(&label)) {
                        seen.push(label.clone());
                        out.push(param_item(&label, "parameter marker", "1"));
                    }
                }
            }
        }
    }
    let _ = cat;
}

/// Marks `it` (a column of `t`) as a key: the primary key or foreign key icon, and what it refers to.
fn decorate(it: &mut CompletionItem, t: &ccl::db::schema::TableInfo, col: &str) {
    let (kind, mark, doc) = if t.primary_key.iter().any(|k| k.eq_ignore_ascii_case(col)) {
        (
            ItemKind::PrimaryKey,
            "PK".to_string(),
            format!("Primary key of {}.", t.name),
        )
    } else if let Some(fk) = t
        .foreign_keys
        .iter()
        .find(|f| f.columns.iter().any(|c| c.eq_ignore_ascii_case(col)))
    {
        let k = fk
            .columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(col))
            .unwrap_or(0);
        let target = format!(
            "{}.{}",
            fk.ref_table,
            fk.ref_columns.get(k).cloned().unwrap_or_default()
        );
        (
            ItemKind::ForeignKey,
            format!("FK -> {target}"),
            format!("Foreign key of {}: refers to {target}.", t.name),
        )
    } else {
        if t.column(col).is_some_and(|c| !c.nullable) {
            let at = it.detail.rfind("  (").unwrap_or(it.detail.len());
            it.detail.insert_str(at, "  NOT NULL");
        }
        return;
    };
    it.kind = kind;
    it.doc = doc;
    let at = it.detail.rfind("  (").unwrap_or(it.detail.len());
    it.detail.insert_str(at, &format!("  {mark}"));
    if it.detail.starts_with("  ") {
        it.detail = it.detail.trim_start().to_string();
    }
}

fn column_item(
    name: &str,
    ty: &str,
    owner: &str,
    insert: String,
    rank: &str,
    d: Dialect,
) -> CompletionItem {
    let _ = d;
    let detail = if owner.is_empty() {
        ty.to_string()
    } else if ty.is_empty() {
        owner.to_string()
    } else {
        format!("{ty}  ({owner})")
    };
    CompletionItem {
        label: name.to_string(),
        kind: ItemKind::Column,
        detail,
        doc: String::new(),
        insert_text: insert,
        caret: None,
        sort_key: format!("{rank}{}", name.to_lowercase()),
    }
}

/// Columns, aliases, functions and keywords for an expression.
fn expression(
    out: &mut Vec<CompletionItem>,
    cat: &Catalog<'_>,
    a: Option<&Analysis>,
    offset: usize,
    ctx: &Ctx,
    with_functions: bool,
) {
    let d = cat.dialect();
    if let Some(a) = a
        && let Some(scope) = a.scope_at(offset)
    {
        let chain = a.chain(scope);
        for (depth, s) in chain.iter().enumerate() {
            let sc = &a.scopes[*s];
            let rank_base = if depth == 0 { "0" } else { "1" };
            for src in &sc.sources {
                if !src.alias.is_empty() {
                    let detail = if src.name.is_empty() || src.name.eq_ignore_ascii_case(&src.alias)
                    {
                        match src.kind {
                            SourceKind::Subquery => "subquery".to_string(),
                            _ => "table".to_string(),
                        }
                    } else {
                        format!("alias of {}", src.name)
                    };
                    out.push(CompletionItem {
                        label: src.alias.clone(),
                        kind: ItemKind::Alias,
                        detail,
                        doc: String::new(),
                        insert_text: d.quote_ident(&src.alias, false),
                        caret: None,
                        sort_key: format!("{rank_base}5{}", src.alias.to_lowercase()),
                    });
                }
            }
            for (si, src) in sc.sources.iter().enumerate() {
                for c in &src.columns {
                    let dup = sc.sources.iter().enumerate().any(|(j, o)| {
                        j != si
                            && o.columns
                                .iter()
                                .any(|x| x.name.eq_ignore_ascii_case(&c.name))
                    });
                    let q = d.quote_ident(&c.name, false);
                    let insert = if dup && !src.alias.is_empty() {
                        format!("{}.{q}", d.quote_ident(&src.alias, false))
                    } else {
                        q
                    };
                    let owner = if src.alias.is_empty() {
                        src.name.clone()
                    } else {
                        src.alias.clone()
                    };
                    let mut it =
                        column_item(&c.name, &c.ty, &owner, insert, &format!("{rank_base}0"), d);
                    if let Some((k, ci)) = c.origin {
                        let t = a.table(cat, k);
                        if let Some(tc) = t.columns.get(ci) {
                            decorate(&mut it, t, &tc.name);
                        }
                    }
                    out.push(it);
                }
            }
            // The names of the select list (ORDER BY / HAVING / GROUP BY use them).
            if depth == 0
                && matches!(
                    ctx.frame.clause,
                    Clause::OrderBy | Clause::GroupBy | Clause::Having | Clause::Qualify
                )
            {
                for o in &sc.outputs {
                    if !o.name.is_empty()
                        && o.name != "?column?"
                        && !sc
                            .sources
                            .iter()
                            .any(|s| s.column_names().any(|n| n.eq_ignore_ascii_case(&o.name)))
                    {
                        out.push(column_item(
                            &o.name,
                            &o.ty,
                            "select list",
                            d.quote_ident(&o.name, false),
                            "02",
                            d,
                        ));
                    }
                }
            }
            if sc.kind == ScopeKind::Insert || sc.kind == ScopeKind::Update {
                // DML: the target's columns are already listed through its source.
            }
        }
    }
    if with_functions {
        for (name, sig, doc) in d.functions() {
            let insert = format!("{}()", name.to_lowercase());
            let caret = Some(insert.len() - 1);
            out.push(CompletionItem {
                label: name.to_lowercase(),
                kind: ItemKind::Function,
                detail: sig.to_string(),
                doc: doc.to_string(),
                insert_text: insert,
                caret,
                sort_key: format!("3{}", name.to_lowercase()),
            });
        }
    }
    for (i, k) in [
        "AND",
        "OR",
        "NOT",
        "IN",
        "IS NULL",
        "IS NOT NULL",
        "LIKE",
        "BETWEEN",
        "CASE",
        "WHEN",
        "THEN",
        "ELSE",
        "END",
        "EXISTS",
        "DISTINCT",
        "NULL",
        "TRUE",
        "FALSE",
        "AS",
        "ASC",
        "DESC",
    ]
    .iter()
    .enumerate()
    {
        keyword(out, k, &format!("4{:02}", i));
    }
    if matches!(ctx.frame.clause, Clause::Select) {
        out.push(item("*", ItemKind::Keyword, "all columns", "*", "00"));
    }
}

/// `name.|`: the columns of an alias or table, or the tables of a schema.
fn qualified(
    out: &mut Vec<CompletionItem>,
    cat: &Catalog<'_>,
    a: Option<&Analysis>,
    offset: usize,
    ctx: &Ctx,
) {
    let d = cat.dialect();
    let Some(q) = &ctx.qualifier else { return };
    let last = q.last().unwrap();
    // An alias or table of the query.
    if q.len() == 1
        && let Some(a) = a
        && let Some(scope) = a.scope_at(offset)
    {
        for s in a.chain(scope) {
            if let Some(src) = a.scopes[s]
                .sources
                .iter()
                .find(|x| x.alias.eq_ignore_ascii_case(last) && !x.columns.is_empty())
            {
                for c in &src.columns {
                    let mut it = column_item(
                        &c.name,
                        &c.ty,
                        &src.name,
                        d.quote_ident(&c.name, false),
                        "0",
                        d,
                    );
                    if let Some((k, ci)) = c.origin {
                        let t = a.table(cat, k);
                        if let Some(tc) = t.columns.get(ci) {
                            decorate(&mut it, t, &tc.name);
                        }
                    }
                    out.push(it);
                }
                out.push(item("*", ItemKind::Keyword, "all columns", "*", "00"));
                return;
            }
        }
    }
    // A table by its own name (INSERT ... , a qualified reference in a DML statement).
    let table = if q.len() == 1 {
        cat.find(last)
    } else {
        cat.find(&q.join("."))
    };
    let script_table = a.and_then(|a| {
        a.script_tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(last))
    });
    if q.len() == 1
        && let Some(t) = script_table.or(table.map(|i| &cat.schema().tables[i]))
    {
        // Only when no query alias hides it (aliased tables must use the alias, but offering the columns helps).
        for c in &t.columns {
            let mut it = column_item(
                &c.name,
                &c.data_type,
                &t.name,
                d.quote_ident(&c.name, false),
                "1",
                d,
            );
            decorate(&mut it, t, &c.name);
            out.push(it);
        }
        if !out.is_empty() {
            return;
        }
    }
    // A schema: its tables.
    let schema_name = if q.len() == 1 {
        last.clone()
    } else {
        q[q.len() - 1].clone()
    };
    for t in cat
        .schema()
        .tables
        .iter()
        .filter(|t| t.schema.eq_ignore_ascii_case(&schema_name))
    {
        out.push(CompletionItem {
            label: t.name.clone(),
            kind: if t.kind == ccl::db::schema::TableKind::View {
                ItemKind::View
            } else {
                ItemKind::Table
            },
            detail: format!("{} columns", t.columns.len()),
            doc: String::new(),
            insert_text: d.quote_ident(&t.name, false),
            caret: None,
            sort_key: format!("0{}", t.name.to_lowercase()),
        });
    }
    if q.len() == 2 {
        // schema.table.|
        if let Some(t) = cat.find(&q.join(".")).map(|i| &cat.schema().tables[i]) {
            for c in &t.columns {
                let mut it = column_item(
                    &c.name,
                    &c.data_type,
                    &t.name,
                    d.quote_ident(&c.name, false),
                    "0",
                    d,
                );
                decorate(&mut it, t, &c.name);
                out.push(it);
            }
        }
    }
}

fn insert_columns(
    out: &mut Vec<CompletionItem>,
    cat: &Catalog<'_>,
    a: Option<&Analysis>,
    ctx: &Ctx,
    text: &str,
    toks: &[Token],
) {
    let d = cat.dialect();
    let name = ctx.frame.insert_table.first().cloned().unwrap_or_default();
    let table = a
        .and_then(|a| {
            a.script_tables
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(&name))
        })
        .or_else(|| cat.find(&name).map(|i| &cat.schema().tables[i]));
    let Some(t) = table else { return };
    // Columns already in the list (words since the innermost open parenthesis).
    let mut written: Vec<String> = Vec::new();
    let mut start = 0;
    for (i, tk) in toks.iter().enumerate() {
        if tk.kind == TokenKind::Punct && tk.text(text) == "(" {
            start = i + 1;
        }
    }
    for tk in &toks[start.min(toks.len())..] {
        if matches!(tk.kind, TokenKind::Word | TokenKind::QuotedIdent) {
            written.push(unquote(tk.text(text)).to_lowercase());
        }
    }
    for c in &t.columns {
        if written.contains(&c.name.to_lowercase()) {
            continue;
        }
        // Columns the database fills in come last.
        let rank = if c.auto_increment
            || t.primary_key.len() == 1
                && t.primary_key[0].eq_ignore_ascii_case(&c.name)
                && c.data_type.to_lowercase().contains("int")
        {
            "1"
        } else {
            "0"
        };
        let mut it = column_item(
            &c.name,
            &c.data_type,
            "",
            d.quote_ident(&c.name, false),
            rank,
            d,
        );
        decorate(&mut it, t, &c.name);
        out.push(it);
    }
    if t.columns.len() > 1 {
        let all: Vec<String> = t
            .columns
            .iter()
            .filter(|c| !c.auto_increment)
            .map(|c| d.quote_ident(&c.name, false))
            .collect();
        if written.is_empty() {
            out.push(CompletionItem {
                label: "all columns".into(),
                kind: ItemKind::Snippet,
                detail: format!("{} columns", all.len()),
                doc: "Every column, in table order.".into(),
                insert_text: all.join(", "),
                caret: None,
                sort_key: "00all columns".into(),
            });
        }
    }
}

/// The joins the foreign keys suggest for the ON condition being written.
fn join_conditions(
    out: &mut Vec<CompletionItem>,
    cat: &Catalog<'_>,
    a: Option<&Analysis>,
    offset: usize,
    d: Dialect,
) {
    let Some(a) = a else { return };
    let Some(scope) = a.scope_at(offset) else {
        return;
    };
    let sc = &a.scopes[scope];
    // The join whose ON is being written: the last one that starts before the caret.
    let Some(j) = sc
        .joins
        .iter()
        .rev()
        .find(|j| j.span.start < offset)
        .or_else(|| sc.joins.last())
    else {
        return;
    };
    let right = &sc.sources[j.right];
    for (cond, other) in fk_conditions(cat, a, sc, right, &j.left, d) {
        out.push(CompletionItem {
            label: cond.clone(),
            kind: ItemKind::Join,
            detail: format!("foreign key to {other}"),
            doc: "The condition the foreign key between the tables gives.".into(),
            insert_text: cond,
            caret: None,
            sort_key: "00".into(),
        });
    }
}

/// `right.fk = left.pk` conditions for the foreign keys between `right` and the `left` sources.
fn fk_conditions(
    cat: &Catalog<'_>,
    a: &Analysis,
    sc: &super::resolve::ScopeInfo,
    right: &super::resolve::SourceInfo,
    left: &[usize],
    d: Dialect,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let SourceKind::Table(rkey) = right.kind else {
        return out;
    };
    let rt = a.table(cat, rkey);
    let q = |alias: &str, col: &str| {
        format!(
            "{}.{}",
            d.quote_ident(alias, false),
            d.quote_ident(col, false)
        )
    };
    for &li in left {
        let l = &sc.sources[li];
        let SourceKind::Table(lkey) = l.kind else {
            continue;
        };
        let lt = a.table(cat, lkey);
        // right refers to left
        for fk in rt
            .foreign_keys
            .iter()
            .filter(|f| f.ref_table.eq_ignore_ascii_case(&lt.name))
        {
            let parts: Vec<String> = fk
                .columns
                .iter()
                .zip(&fk.ref_columns)
                .map(|(c, rc)| format!("{} = {}", q(&right.alias, c), q(&l.alias, rc)))
                .collect();
            if !parts.is_empty() {
                out.push((parts.join(" AND "), lt.name.clone()));
            }
        }
        // left refers to right
        for fk in lt
            .foreign_keys
            .iter()
            .filter(|f| f.ref_table.eq_ignore_ascii_case(&rt.name))
        {
            let parts: Vec<String> = fk
                .columns
                .iter()
                .zip(&fk.ref_columns)
                .map(|(c, rc)| format!("{} = {}", q(&l.alias, c), q(&right.alias, rc)))
                .collect();
            if !parts.is_empty() {
                out.push((parts.join(" AND "), lt.name.clone()));
            }
        }
    }
    out
}

/// After JOIN: the tables the existing ones refer to or are referred by, with the ON clause.
fn join_tables(
    out: &mut Vec<CompletionItem>,
    cat: &Catalog<'_>,
    a: &Analysis,
    offset: usize,
    ctx: &Ctx,
    d: Dialect,
) {
    if ctx.frame.clause != Clause::Join {
        return;
    }
    let Some(scope) = a.scope_at(offset) else {
        return;
    };
    let sc = &a.scopes[scope];
    let taken: Vec<String> = sc.sources.iter().map(|s| s.alias.to_lowercase()).collect();
    let existing: Vec<usize> = (0..sc.sources.len())
        .filter(|i| matches!(sc.sources[*i].kind, SourceKind::Table(_)))
        .collect();
    for table in &cat.schema().tables {
        // A stand-in source for the candidate.
        let alias = pick_alias(&table.name, &taken);
        let cand = super::resolve::SourceInfo {
            alias: alias.clone(),
            name: table.name.clone(),
            kind: SourceKind::Table(TableKey::Catalog(
                cat.find(&table.qualified_name()).unwrap_or(0),
            )),
            columns: Vec::new(),
            span: Span::default(),
            alias_span: None,
            name_span: Span::default(),
        };
        let conds = fk_conditions(cat, a, sc, &cand, &existing, d);
        if let Some((cond, other)) = conds.first() {
            let name = if table.schema.is_empty() {
                d.quote_ident(&table.name, false)
            } else {
                format!(
                    "{}.{}",
                    d.quote_ident(&table.schema, false),
                    d.quote_ident(&table.name, false)
                )
            };
            let insert = format!("{name} {alias} ON {cond}");
            out.push(CompletionItem {
                label: format!("{} {alias} ON {cond}", table.name),
                kind: ItemKind::Join,
                detail: format!("joins {other}"),
                doc: "Joins the table with the condition its foreign key gives.".into(),
                insert_text: insert,
                caret: None,
                sort_key: format!("00{}", table.name.to_lowercase()),
            });
            // The plain name ranks high as well.
            if let Some(it) = out
                .iter_mut()
                .find(|i| i.kind == ItemKind::Table && i.label == table.qualified_name())
            {
                it.sort_key = format!("01{}", table.name.to_lowercase());
            }
        }
    }
}

fn pick_alias(table: &str, taken: &[String]) -> String {
    let mut base: String = table
        .split(['_', ' '])
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.chars().next())
        .collect::<String>()
        .to_lowercase();
    if base.is_empty() {
        base = "t".to_string();
    }
    // An alias that is a keyword would need quotes.
    if dialect::is_keyword(&base) {
        base.push('1');
    }
    if !taken.contains(&base) {
        return base;
    }
    for n in 2.. {
        let c = format!("{base}{n}");
        if !taken.contains(&c) {
            return c;
        }
    }
    base
}

// ---- filtering ---------------------------------------------------------------------------

/// 0: prefix, 1: a word start (after `_` or a case change, or a dot), 2: the letters in order; None: no match.
fn match_rank(prefix: &str, label: &str) -> Option<u8> {
    if prefix.is_empty() {
        return Some(0);
    }
    let p: Vec<char> = prefix.to_lowercase().chars().collect();
    let l: Vec<char> = label.chars().collect();
    let ll: Vec<char> = label.to_lowercase().chars().collect();
    if ll.len() >= p.len() && ll[..p.len()] == p[..] {
        return Some(0);
    }
    // Word starts: the initials of the parts (`ci` -> `customer_id`, `oi` -> `order_items`).
    let mut starts = Vec::new();
    for (i, c) in l.iter().enumerate() {
        if i == 0
            || l[i - 1] == '_'
            || l[i - 1] == '.'
            || l[i - 1] == ' '
            || (c.is_uppercase() && l[i - 1].is_lowercase())
        {
            starts.push(i);
        }
    }
    for &s in &starts {
        if s > 0 && ll[s..].starts_with(&p[..]) {
            return Some(1);
        }
    }
    let initials: Vec<char> = starts.iter().map(|i| ll[*i]).collect();
    if initials.len() >= p.len() && initials[..p.len()] == p[..] {
        return Some(1);
    }
    // A subsequence.
    let mut it = ll.iter();
    if p.iter().all(|pc| it.any(|c| c == pc)) {
        return Some(2);
    }
    None
}

/// The display group of an item: 0 special (join suggestions, `*`, "all columns"), then fields,
/// then tables and the like, then functions, then keywords, then snippets.  After FROM/JOIN the tables lead.
fn group_of(it: &CompletionItem, ctx: Context) -> u8 {
    let special = it.sort_key.starts_with("00")
        && matches!(it.kind, ItemKind::Join | ItemKind::Snippet)
        || it.kind == ItemKind::Keyword && it.label == "*";
    if special {
        return 0;
    }
    let tables_first = ctx == Context::TableName;
    match it.kind {
        ItemKind::Column | ItemKind::PrimaryKey | ItemKind::ForeignKey => {
            if tables_first {
                2
            } else {
                1
            }
        }
        ItemKind::Table
        | ItemKind::View
        | ItemKind::Cte
        | ItemKind::Schema
        | ItemKind::Alias
        | ItemKind::Param
        | ItemKind::Join => {
            if tables_first {
                1
            } else {
                2
            }
        }
        ItemKind::Function => 3,
        ItemKind::Keyword | ItemKind::Type => 4,
        ItemKind::Snippet => 5,
    }
}

/// Filters by `prefix` and sorts: group, then prefix before fuzzy matches, then (columns: the
/// tables in reach first) alphabetically, case-insensitively.  The result is deterministic.
/// The new `sort_key` is `<group><match rank><name>`.
fn filter_and_sort(items: &mut Vec<CompletionItem>, prefix: &str, ctx: Context) {
    let prefix = prefix.trim_start_matches(['"', '`', '[']);
    let mut keep: Vec<((u8, u8, String), CompletionItem)> = Vec::new();
    for it in items.drain(..) {
        let m = match_rank(prefix, &it.label).or_else(|| {
            if it.kind == ItemKind::Join {
                match_rank(prefix, it.label.split_whitespace().next().unwrap_or(""))
            } else {
                None
            }
        });
        if let Some(r) = m {
            let g = group_of(&it, ctx);
            let sub = match it.kind {
                ItemKind::Keyword | ItemKind::Snippet | ItemKind::Type | ItemKind::Function => {
                    it.label.to_lowercase()
                }
                _ => it.sort_key.clone(),
            };
            keep.push(((g, r, sub), it));
        }
    }
    keep.sort_by(|a, b| {
        (&a.0, &a.1.label, &a.1.insert_text).cmp(&(&b.0, &b.1.label, &b.1.insert_text))
    });
    // Remove duplicates (the same label and kind).
    keep.dedup_by(|a, b| {
        a.1.label == b.1.label && a.1.kind == b.1.kind && a.1.insert_text == b.1.insert_text
    });
    *items = keep
        .into_iter()
        .map(|((g, r, sub), mut it)| {
            it.sort_key = format!("{g}{r}{sub}");
            it
        })
        .collect();
}

impl super::resolve::SourceInfo {
    fn column_names(&self) -> impl Iterator<Item = &str> {
        self.columns.iter().map(|c| c.name.as_str())
    }
}

// ---- snippets ----------------------------------------------------------------------------

/// A snippet: `template` holds a `|` where the caret goes.
fn snippet(out: &mut Vec<CompletionItem>, label: &str, doc: &str, template: &str) {
    let caret = template.find('|');
    let insert = template.replacen('|', "", 1);
    out.push(CompletionItem {
        label: label.to_string(),
        kind: ItemKind::Snippet,
        detail: "snippet".into(),
        doc: doc.to_string(),
        insert_text: insert,
        caret,
        sort_key: format!("2{}", label.to_lowercase()),
    });
}

/// Snippets for the start of a statement (`statement`) or after a table of the FROM clause.
fn snippets(out: &mut Vec<CompletionItem>, statement: bool) {
    if statement {
        snippet(out, "sel", "SELECT * FROM a table.", "SELECT * FROM |");
        snippet(
            out,
            "selw",
            "SELECT with a WHERE.",
            "SELECT *\nFROM |\nWHERE ",
        );
        snippet(
            out,
            "selc",
            "Count the rows of a table.",
            "SELECT count(*) FROM |",
        );
        snippet(
            out,
            "selg",
            "SELECT with GROUP BY.",
            "SELECT |, count(*)\nFROM \nGROUP BY ",
        );
        snippet(
            out,
            "selj",
            "SELECT with a JOIN.",
            "SELECT *\nFROM |\nJOIN  ON ",
        );
        snippet(
            out,
            "ins",
            "INSERT with a column list.",
            "INSERT INTO | () VALUES ()",
        );
        snippet(out, "upd", "UPDATE with a WHERE.", "UPDATE |\nSET \nWHERE ");
        snippet(out, "del", "DELETE with a WHERE.", "DELETE FROM |\nWHERE ");
        snippet(
            out,
            "cte",
            "A common table expression.",
            "WITH | AS (\n    SELECT \n)\nSELECT * FROM ",
        );
        snippet(
            out,
            "crt",
            "CREATE TABLE with a key.",
            "CREATE TABLE | (\n    id INTEGER PRIMARY KEY,\n    name TEXT NOT NULL\n)",
        );
    } else {
        snippet(out, "JOIN ... ON", "Inner join.", "JOIN | ON ");
        snippet(
            out,
            "LEFT JOIN ... ON",
            "Left outer join.",
            "LEFT JOIN | ON ",
        );
        snippet(out, "INNER JOIN ... ON", "Inner join.", "INNER JOIN | ON ");
    }
}

// ---- values by column type ---------------------------------------------------------------

/// Inside `VALUES (a, b, |)`: suggestions that fit the column the caret is at.
fn values_hints(
    out: &mut Vec<CompletionItem>,
    text: &str,
    toks: &[Token],
    stmt: &Statement,
    a: &Analysis,
    d: Dialect,
) {
    let Statement::Insert(ins) = stmt else { return };
    // The position of the value in its row: commas at depth 0 since the row's `(`.
    let mut depth = 0usize;
    let mut k = 0usize;
    for t in toks.iter().rev() {
        if t.kind == TokenKind::Punct {
            match t.text(text) {
                ")" => depth += 1,
                "(" if depth == 0 => break,
                "(" => depth -= 1,
                "," if depth == 0 => k += 1,
                _ => {}
            }
        }
    }
    let Some(sc) = a.scopes.iter().find(|s| s.kind == ScopeKind::Insert) else {
        return;
    };
    let Some(src) = sc.sources.first() else {
        return;
    };
    let column = if ins.columns.is_empty() {
        src.columns.get(k)
    } else {
        ins.columns.get(k).and_then(|c| {
            src.columns
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case(&c.name))
        })
    };
    let Some(col) = column else { return };
    let ty = col.ty.to_ascii_lowercase();
    let detail = if col.ty.is_empty() {
        format!("value for {}", col.name)
    } else {
        format!("{} ({})", col.name, col.ty)
    };
    let mut add = |label: &str, insert: &str, caret: Option<usize>| {
        out.push(CompletionItem {
            label: label.to_string(),
            kind: ItemKind::Snippet,
            detail: detail.clone(),
            doc: String::new(),
            insert_text: insert.to_string(),
            caret,
            sort_key: "00".to_string(),
        });
    };
    let temporal_only_date = ty.contains("date") && !ty.contains("time");
    if ty.contains("uuid") || ty.contains("guid") || ty.contains("uniqueidentifier") {
        match d {
            Dialect::Postgres => add("gen_random_uuid()", "gen_random_uuid()", None),
            Dialect::DuckDb => add("uuid()", "uuid()", None),
            Dialect::MySql => add("UUID()", "UUID()", None),
            _ => add(
                "lower(hex(randomblob(16)))",
                "lower(hex(randomblob(16)))",
                None,
            ),
        }
    } else if temporal_only_date {
        add("CURRENT_DATE", "CURRENT_DATE", None);
        add("'YYYY-MM-DD'", "'2024-01-01'", Some(1));
    } else if ty.contains("timestamp") || ty.contains("datetime") || ty.contains("date") {
        let now = match d {
            Dialect::MySql => "NOW()",
            Dialect::Sqlite => "datetime('now')",
            Dialect::Postgres | Dialect::DuckDb => "now()",
            Dialect::Generic => "CURRENT_TIMESTAMP",
        };
        add(now, now, None);
        if now != "CURRENT_TIMESTAMP" {
            add("CURRENT_TIMESTAMP", "CURRENT_TIMESTAMP", None);
        }
        add("'YYYY-MM-DD HH:MM:SS'", "'2024-01-01 00:00:00'", Some(1));
    } else if ty.contains("time") {
        add("CURRENT_TIME", "CURRENT_TIME", None);
        add("'HH:MM:SS'", "'00:00:00'", Some(1));
    } else if ty.contains("bool") || ty == "bit" || ty == "tinyint(1)" {
        if d == Dialect::Sqlite || d == Dialect::MySql {
            add("1", "1", None);
            add("0", "0", None);
        }
        add("TRUE", "TRUE", None);
        add("FALSE", "FALSE", None);
    } else if ty.contains("blob") || ty.contains("bytea") || ty.contains("binary") {
        add("X''", "X''", Some(2));
    } else if ty.contains("json") {
        add("'{}'", "'{}'", Some(2));
        add("'[]'", "'[]'", Some(2));
    } else {
        use ccl::db::FieldKind;
        match ccl::db::schema::kind_of_type(&col.ty) {
            k if k.is_numeric() && k != FieldKind::Integer => add("0.0", "0.0", None),
            FieldKind::Integer => add("0", "0", None),
            _ => add("''", "''", Some(1)),
        }
    }
    add("NULL", "NULL", None);
    add("DEFAULT", "DEFAULT", None);
}

// ---- signature help ----------------------------------------------------------------------

/// The call the caret is inside: which function, its signature and the parameter being written.
#[derive(Clone, Debug, PartialEq)]
pub struct SignatureHelp {
    pub name: String,
    /// The signature as the dialect documents it (`SUBSTR(s, start [, length])`).
    pub signature: String,
    pub doc: String,
    /// The parameter names in order (the optional ones included).
    pub params: Vec<String>,
    /// Index into `params` of the argument the caret is at (past the end for a variadic tail).
    pub active: usize,
    /// The function name in the text.
    pub name_span: Span,
}

/// Parameter hints for the function call around `offset`; `None` outside a call or for a function
/// the dialect does not document.
pub fn signature_help(text: &str, offset: usize, cat: &Catalog<'_>) -> Option<SignatureHelp> {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let d = cat.dialect();
    let toks: Vec<Token> = tokenize(text, d)
        .into_iter()
        .filter(|t| !t.is_comment())
        .collect();
    // Inside a string or a comment: nothing.
    if tokenize(text, d).iter().any(|t| {
        matches!(
            t.kind,
            TokenKind::String | TokenKind::LineComment | TokenKind::BlockComment
        ) && t.start < offset
            && offset < t.end
    }) {
        return None;
    }
    let before: Vec<&Token> = toks.iter().filter(|t| t.end <= offset).collect();
    let mut depth = 0usize;
    let mut commas = 0usize;
    let mut open = None;
    for (i, t) in before.iter().enumerate().rev() {
        if t.kind != TokenKind::Punct {
            continue;
        }
        match t.text(text) {
            ")" => depth += 1,
            "(" if depth == 0 => {
                open = Some(i);
                break;
            }
            "(" => depth -= 1,
            "," if depth == 0 => commas += 1,
            ";" => return None,
            _ => {}
        }
    }
    let open = open?;
    let name_tok = before.get(open.checked_sub(1)?)?;
    if name_tok.kind != TokenKind::Word {
        return None;
    }
    let name = name_tok.text(text).to_string();
    let (fname, sig, doc) = d
        .functions()
        .into_iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(&name))?;
    // The parameters: the first parenthesised group of the signature, `[` `]` removed.
    let inner = {
        let start = sig.find('(')?;
        let mut depth = 0usize;
        let mut end = sig.len();
        for (i, c) in sig[start..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = start + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        sig[start + 1..end].to_string()
    };
    let params: Vec<String> = inner
        .replace(['[', ']'], "")
        .split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    let active = if params.is_empty() {
        0
    } else {
        commas
            .min(params.len() - 1)
            .max(if params.last().is_some_and(|p| p == "...") {
                commas.min(params.len() - 1)
            } else {
                0
            })
    };
    let _ = fname;
    Some(SignatureHelp {
        name: name.to_ascii_uppercase(),
        signature: sig.to_string(),
        doc: doc.to_string(),
        params,
        active,
        name_span: Span::new(name_tok.start, name_tok.end),
    })
}

#[cfg(test)]
mod tests {
    use super::super::resolve::testing::shop;
    use super::*;

    /// Completes at the `|` in `sql`.
    fn at(sql: &str) -> Completion {
        at_d(sql, Dialect::Generic)
    }

    fn at_d(sql: &str, d: Dialect) -> Completion {
        let schema = shop();
        let cat = Catalog::new(&schema, d);
        let offset = sql.find('|').expect("a caret");
        let text = sql.replacen('|', "", 1);
        complete(&text, offset, &cat)
    }

    fn labels(c: &Completion) -> Vec<&str> {
        c.items.iter().map(|i| i.label.as_str()).collect()
    }

    fn has(c: &Completion, label: &str) -> bool {
        c.items.iter().any(|i| i.label == label)
    }

    #[test]
    fn a_statement_starts_with_keywords() {
        let c = at("|");
        assert_eq!(c.context, Context::StatementStart);
        assert!(has(&c, "SELECT") && has(&c, "INSERT INTO") && !has(&c, "customers"));
        let c = at("SELECT 1; SEL|");
        assert_eq!(labels(&c)[0], "SELECT");
        assert_eq!(c.replace, Span::new(10, 13));
        // After a semicolon a new statement starts.
        let c = at("SELECT 1;\n|");
        assert_eq!(c.context, Context::StatementStart);
    }

    #[test]
    fn from_offers_tables_and_views() {
        let c = at("SELECT * FROM |");
        assert_eq!(c.context, Context::TableName);
        assert!(
            matches!(
                c.items[0].kind,
                ItemKind::Table | ItemKind::View | ItemKind::Join
            ),
            "tables come first: {:?}",
            labels(&c)
        );
        for t in [
            "customers",
            "orders",
            "order_items",
            "products",
            "big_orders",
        ] {
            assert!(has(&c, t), "{t}");
        }
        assert!(
            c.items
                .iter()
                .find(|i| i.label == "big_orders")
                .unwrap()
                .kind
                == ItemKind::View
        );
        let c = at("SELECT * FROM ord|");
        let first_two = &labels(&c)[..2];
        assert!(
            first_two.contains(&"orders") && first_two.contains(&"order_items"),
            "{first_two:?}"
        );
        // The partial word is replaced whole.
        let c = at("SELECT * FROM or|ders");
        assert_eq!(c.replace, Span::new(14, 20));
    }

    #[test]
    fn word_start_matching_finds_underscored_names() {
        let c = at("SELECT * FROM oi|");
        assert!(has(&c, "order_items"), "{:?}", labels(&c));
        let c = at("SELECT * FROM o_i|");
        assert!(has(&c, "order_items"));
    }

    #[test]
    fn fields_then_functions_then_keywords() {
        let c = at("SELECT | FROM customers");
        let pos = |k: ItemKind| c.items.iter().position(|i| i.kind == k);
        let last = |k: ItemKind| c.items.iter().rposition(|i| i.kind == k);
        let fields = |i: &CompletionItem| {
            matches!(
                i.kind,
                ItemKind::Column | ItemKind::PrimaryKey | ItemKind::ForeignKey
            )
        };
        let last_field = c.items.iter().rposition(fields).expect("fields");
        let first_fn = pos(ItemKind::Function).expect("functions");
        let last_fn = last(ItemKind::Function).unwrap();
        let first_kw = c
            .items
            .iter()
            .position(|i| i.kind == ItemKind::Keyword && i.label != "*")
            .expect("keywords");
        assert!(
            last_field < first_fn && last_fn < first_kw,
            "{:?}",
            labels(&c)
        );
        // Fields alphabetical, case-insensitively.
        let names: Vec<String> = c
            .items
            .iter()
            .filter(|i| fields(i))
            .map(|i| i.label.to_lowercase())
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        // Functions and keywords alphabetical.
        let fns: Vec<&str> = c
            .items
            .iter()
            .filter(|i| i.kind == ItemKind::Function)
            .map(|i| i.label.as_str())
            .collect();
        assert!(fns.windows(2).all(|w| w[0] <= w[1]), "{fns:?}");
        let kws: Vec<String> = c
            .items
            .iter()
            .filter(|i| i.kind == ItemKind::Keyword && i.label != "*")
            .map(|i| i.label.to_lowercase())
            .collect();
        assert!(kws.windows(2).all(|w| w[0] <= w[1]), "{kws:?}");
        // The sort keys agree with the order and the result is the same every time.
        assert!(c.items.windows(2).all(|w| w[0].sort_key <= w[1].sort_key));
        assert_eq!(labels(&c), labels(&at("SELECT | FROM customers")));
    }

    /// Every place a table name is valid offers the tables (and views).
    #[test]
    fn table_names_complete_in_every_table_position() {
        let cases = [
            "SELECT * FROM |",
            "SELECT * FROM |  ",
            "select * from |",
            "SELECT * FROM cu|",
            "SELECT * FROM customers c JOIN |",
            "SELECT * FROM customers c INNER JOIN |",
            "SELECT * FROM customers c LEFT JOIN |",
            "SELECT * FROM customers c LEFT OUTER JOIN |",
            "SELECT * FROM customers c, |",
            "SELECT * FROM customers,|",
            "UPDATE |",
            "INSERT INTO |",
            "DELETE FROM |",
            "TRUNCATE TABLE |",
            "TRUNCATE |",
            "DROP TABLE |",
            "DROP TABLE IF EXISTS |",
            "ALTER TABLE |",
            "CREATE INDEX ix ON |",
            "CREATE TABLE t (a int REFERENCES |",
            "SELECT * FROM (SELECT * FROM |",
            "SELECT * FROM customers WHERE id IN (SELECT customer_id FROM |",
            "WITH x AS (SELECT * FROM |",
            "WITH x AS (SELECT 1) SELECT * FROM |",
            "SELECT 1; SELECT * FROM |",
            "SELECT\n  *\nFROM\n  |",
            "SELECT * FROM customers WHERE EXISTS (SELECT 1 FROM |",
        ];
        let mut failures = Vec::new();
        for sql in cases {
            let c = at(sql);
            let tables = c
                .items
                .iter()
                .filter(|i| matches!(i.kind, ItemKind::Table | ItemKind::View))
                .count();
            if tables == 0 || (!sql.contains("cu|") && !has(&c, "customers")) {
                failures.push(format!("{sql:?}: {:?}", c.context));
            }
        }
        assert!(
            failures.is_empty(),
            "no tables offered for:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn an_empty_schema_offers_no_tables_but_still_keywords() {
        // The schema is not read yet: nothing to offer but nothing breaks.
        let schema = ccl::db::schema::Schema::default();
        let cat = Catalog::new(&schema, Dialect::Generic);
        let text = "SELECT * FROM ";
        let c = complete(text, text.len(), &cat);
        assert!(
            c.items
                .iter()
                .all(|i| !matches!(i.kind, ItemKind::Table | ItemKind::View))
        );
        let text = "SEL";
        let c = complete(text, text.len(), &cat);
        assert!(c.items.iter().any(|i| i.kind == ItemKind::Keyword));
    }

    #[test]
    fn a_quoted_prefix_offers_the_matching_table_and_replaces_the_whole_quoted_span() {
        let c = at("SELECT * FROM \"cust|");
        assert_eq!(c.context, Context::TableName);
        assert!(has(&c, "customers"), "{:?}", labels(&c));
        assert_eq!(
            c.replace,
            Span::new(14, 19),
            "the opening quote is replaced too"
        );
    }

    #[test]
    fn prefix_matches_come_before_fuzzy_ones_within_a_group() {
        let c = at("SELECT * FROM order_items WHERE o|");
        let rank = |l: &str| {
            c.items
                .iter()
                .position(|i| i.label == l)
                .unwrap_or_else(|| panic!("{l} missing: {:?}", labels(&c)))
        };
        // order_id starts with the typed "o"; product_id only contains it.
        assert!(rank("order_id") < rank("product_id"), "{:?}", labels(&c));
        // A fuzzy field still stays above a prefix-matching keyword.
        assert!(rank("product_id") < rank("OR"), "{:?}", labels(&c));
        let c = at("SELECT cid| FROM orders");
        assert_eq!(labels(&c)[0], "customer_id");
    }

    #[test]
    fn columns_come_from_the_tables_below_the_caret() {
        let c = at("SELECT | FROM customers");
        assert_eq!(c.context, Context::Expression);
        assert_eq!(labels(&c)[..4], ["*", "email", "id", "name"]);
        let id = c.items.iter().find(|i| i.label == "id").unwrap();
        assert_eq!(id.kind, ItemKind::PrimaryKey);
        assert!(
            id.detail.contains("integer") && id.detail.contains("customers"),
            "{}",
            id.detail
        );
        assert!(has(&c, "count") && has(&c, "*"));
    }

    #[test]
    fn qualified_names_offer_the_columns_of_the_alias() {
        let c = at("SELECT c.| FROM customers c");
        assert_eq!(c.context, Context::Qualified);
        assert_eq!(
            labels(&c)
                .into_iter()
                .filter(|l| *l != "*")
                .collect::<Vec<_>>(),
            ["email", "id", "name"]
        );
        let c = at("SELECT c.na| FROM customers c JOIN orders o ON o.customer_id = c.id");
        assert_eq!(labels(&c), ["name"]);
        // The alias, not the table.
        let c = at("SELECT o.| FROM customers c JOIN orders o ON o.customer_id = c.id");
        assert!(has(&c, "total") && !has(&c, "email"));
    }

    #[test]
    fn ambiguous_columns_are_inserted_with_their_alias() {
        let c = at("SELECT | FROM customers c JOIN orders o ON o.customer_id = c.id");
        let ids: Vec<_> = c
            .items
            .iter()
            .filter(|i| i.label == "id")
            .map(|i| i.insert_text.as_str())
            .collect();
        assert!(ids.contains(&"c.id") && ids.contains(&"o.id"), "{ids:?}");
        let n = c.items.iter().find(|i| i.label == "name").unwrap();
        assert_eq!(n.insert_text, "name");
        assert!(has(&c, "c") && has(&c, "o"), "aliases are offered");
    }

    #[test]
    fn subqueries_see_their_own_tables_first_and_the_outer_ones() {
        let c = at("SELECT * FROM customers c WHERE EXISTS (SELECT 1 FROM orders o WHERE o.| )");
        assert!(has(&c, "total") && !has(&c, "email"));
        let c = at("SELECT * FROM customers c WHERE EXISTS (SELECT 1 FROM orders o WHERE |)");
        let first_o = c.items.iter().position(|i| i.label == "total").unwrap();
        let outer = c.items.iter().position(|i| i.label == "email").unwrap();
        assert!(first_o < outer, "the inner table's columns rank first");
    }

    #[test]
    fn join_offers_related_tables_with_the_condition() {
        let c = at("SELECT * FROM customers c JOIN |");
        assert_eq!(c.context, Context::TableName);
        let j = c
            .items
            .iter()
            .find(|i| i.kind == ItemKind::Join && i.label.starts_with("orders"))
            .expect("orders joins customers");
        assert_eq!(j.insert_text, "orders o ON o.customer_id = c.id");
        // Unrelated tables are not offered with a condition.
        assert!(
            !c.items
                .iter()
                .any(|i| i.kind == ItemKind::Join && i.label.starts_with("products"))
        );
        assert!(has(&c, "products"));
        // Related first.
        assert_eq!(c.items[0].kind, ItemKind::Join);
    }

    #[test]
    fn columns_carry_key_icons_and_detail() {
        let c = at("SELECT o.| FROM orders o");
        let id = c.items.iter().find(|i| i.label == "id").unwrap();
        assert_eq!(id.kind, ItemKind::PrimaryKey);
        assert!(id.detail.contains("PK"), "{}", id.detail);
        let fk = c.items.iter().find(|i| i.label == "customer_id").unwrap();
        assert_eq!(fk.kind, ItemKind::ForeignKey);
        assert!(fk.detail.contains("FK -> customers.id"), "{}", fk.detail);
        let c = at("SELECT | FROM orders o");
        assert!(
            c.items
                .iter()
                .any(|i| i.label == "customer_id" && i.kind == ItemKind::ForeignKey)
        );
    }

    #[test]
    fn a_comparison_offers_parameter_markers() {
        let c = at("SELECT * FROM customers WHERE id = |");
        assert!(
            c.items
                .iter()
                .any(|i| i.kind == ItemKind::Param && i.label == ":id"),
            "{:?}",
            labels(&c)
        );
        let c = at("SELECT * FROM customers WHERE id = :wanted OR name = :na|");
        assert!(has(&c, ":wanted") || has(&c, ":name"), "{:?}", labels(&c));
        assert!(c.items.iter().all(|i| i.kind == ItemKind::Param));
    }

    #[test]
    fn on_offers_the_foreign_key_condition() {
        let c = at("SELECT * FROM customers c JOIN orders o ON |");
        assert_eq!(c.context, Context::JoinCondition);
        assert_eq!(c.items[0].kind, ItemKind::Join);
        assert_eq!(c.items[0].insert_text, "o.customer_id = c.id");
        let c = at("SELECT * FROM order_items i JOIN products p ON |");
        assert_eq!(c.items[0].insert_text, "i.product_id = p.id");
    }

    #[test]
    fn insert_column_lists_skip_the_columns_already_written() {
        let c = at("INSERT INTO orders (customer_id, |");
        assert_eq!(c.context, Context::InsertColumns);
        assert!(has(&c, "total") && has(&c, "created") && !has(&c, "customer_id"));
        // The key the database fills comes after the others.
        let ids: Vec<_> = labels(&c)
            .into_iter()
            .filter(|l| *l != "all columns")
            .collect();
        assert_eq!(*ids.last().unwrap(), "id");
        let c = at("INSERT INTO orders (|)");
        assert!(has(&c, "all columns"));
    }

    #[test]
    fn schema_qualified_names_offer_the_schemas_tables() {
        let mut schema = shop();
        for t in &mut schema.tables {
            t.schema = "shop".into();
        }
        schema.tables.push(ccl::db::schema::TableInfo {
            name: "audit".into(),
            schema: "log".into(),
            ..Default::default()
        });
        let cat = Catalog::new(&schema, Dialect::Postgres);
        let c = complete("SELECT * FROM shop.", 19, &cat);
        assert!(has(&c, "orders") && !has(&c, "audit"), "{:?}", labels(&c));
        let c = complete("SELECT * FROM ", 14, &cat);
        assert!(has(&c, "shop") && has(&c, "log") && has(&c, "shop.orders"));
    }

    #[test]
    fn ctes_and_script_tables_are_offered() {
        let c = at("WITH recent AS (SELECT * FROM orders) SELECT * FROM |");
        assert!(
            has(&c, "recent")
                && c.items.iter().find(|i| i.label == "recent").unwrap().kind == ItemKind::Cte
        );
        assert!(has(&c, "customers"));
        let c = at("CREATE TABLE temp_x (a int, b text); SELECT | FROM temp_x");
        assert!(has(&c, "a") && has(&c, "b"));
        let c = at("CREATE TABLE temp_x (a int); SELECT * FROM te|");
        assert!(has(&c, "temp_x"));
    }

    #[test]
    fn after_a_table_the_clauses_follow() {
        let c = at("SELECT * FROM customers |");
        assert_eq!(c.context, Context::AfterTable);
        for k in [
            "WHERE",
            "JOIN",
            "LEFT JOIN",
            "GROUP BY",
            "ORDER BY",
            "LIMIT",
        ] {
            assert!(has(&c, k), "{k}");
        }
        let c = at("SELECT * FROM customers c wh|");
        assert_eq!(labels(&c), ["WHERE"]);
        let c = at("SELECT id | FROM customers");
        assert!(has(&c, "AS"));
    }

    #[test]
    fn update_set_and_delete_where_offer_the_target_tables_columns() {
        let c = at("UPDATE |");
        assert_eq!(c.context, Context::TableName);
        let c = at("UPDATE orders SET |");
        assert!(
            has(&c, "total") && has(&c, "customer_id"),
            "{:?}",
            labels(&c)
        );
        let c = at("DELETE FROM orders WHERE |");
        assert!(has(&c, "created"));
        let c = at("DELETE FROM |");
        assert!(has(&c, "orders"));
    }

    #[test]
    fn order_by_offers_the_select_list_names() {
        let c = at("SELECT count(*) AS n, name FROM customers GROUP BY name ORDER BY |");
        assert!(has(&c, "n") && has(&c, "email"));
    }

    #[test]
    fn nothing_inside_strings_and_comments() {
        assert!(at("SELECT 'ab|c' FROM customers").items.is_empty());
        assert!(at("SELECT 1 -- hel|lo").items.is_empty());
        assert!(at("SELECT /* x| */ 1").items.is_empty());
        // At the very start of a string is still outside it.
        assert!(!at("SELECT | 'abc'").items.is_empty());
    }

    #[test]
    fn types_after_cast_and_double_colon() {
        let c = at_d("SELECT id::| FROM customers", Dialect::Postgres);
        assert_eq!(c.context, Context::TypeName);
        assert!(has(&c, "INTEGER") && has(&c, "UUID"));
        let c = at("SELECT CAST(id AS |) FROM customers");
        assert_eq!(c.context, Context::TypeName);
        let c = at("CREATE TABLE t (id |");
        assert_eq!(c.context, Context::TypeName);
    }

    #[test]
    fn quoted_names_complete_inside_the_quotes() {
        let c = at("SELECT \"na|\" FROM customers");
        assert!(has(&c, "name"), "{:?}", labels(&c));
        assert_eq!(c.replace, Span::new(7, 11));
    }

    #[test]
    fn dialects_change_functions_and_quoting() {
        let c = at_d("SELECT | FROM customers", Dialect::MySql);
        assert!(has(&c, "concat") && !has(&c, "strftime"));
        let c = at_d("SELECT | FROM customers", Dialect::Sqlite);
        assert!(has(&c, "strftime"));
        let mut schema = shop();
        schema.tables[0].columns[1].name = "Full Name".into();
        let cat = Catalog::new(&schema, Dialect::MySql);
        let c = complete("SELECT  FROM customers", 7, &cat);
        assert_eq!(
            c.items
                .iter()
                .find(|i| i.label == "Full Name")
                .unwrap()
                .insert_text,
            "`Full Name`"
        );
    }

    #[test]
    fn functions_insert_their_parentheses() {
        let c = at("SELECT cou| FROM customers");
        let f = c.items.iter().find(|i| i.label == "count").unwrap();
        assert_eq!((f.insert_text.as_str(), f.caret), ("count()", Some(6)));
        assert!(f.detail.contains("COUNT("));
    }

    #[test]
    fn a_big_script_completes_fast() {
        // SQL-40: the time for 4N statements stays near 4x the time for N (no machine speed).
        let schema = {
            let mut s = shop();
            for i in 0..2000 {
                s.tables.push(ccl::db::schema::TableInfo {
                    name: format!("t{i}"),
                    columns: (0..10)
                        .map(|c| ccl::db::schema::ColumnInfo {
                            name: format!("c{c}"),
                            data_type: "integer".into(),
                            kind: ccl::db::schema::kind_of_type("integer"),
                            nullable: true,
                            default: None,
                            auto_increment: false,
                        })
                        .collect(),
                    ..Default::default()
                });
            }
            s
        };
        let cat = Catalog::new(&schema, Dialect::Generic);
        let run = |n: usize| {
            let mut sql = String::new();
            for i in 0..n {
                sql.push_str(&format!("SELECT a{i}, b FROM customers WHERE id = {i};\n"));
            }
            sql.push_str("SELECT c.| FROM customers c");
            let offset = sql.find('|').unwrap();
            let text = sql.replacen('|', "", 1);
            let t = std::time::Instant::now();
            let c = complete(&text, offset, &cat);
            let elapsed = t.elapsed();
            assert!(has(&c, "email"));
            elapsed
        };
        crate::sqltools::support_sql::assert_scales_linearly(run);
    }
}
