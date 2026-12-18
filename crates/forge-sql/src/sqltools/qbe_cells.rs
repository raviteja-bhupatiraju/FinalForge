//! Completion for the cells of the visual query builder's grid (Field, Alias, Order, Criteria,
//! Or, Having) and for the join condition editor.  The names come from the same engine as the
//! script editor ([`super::complete`]): a cell is placed in a small statement made from the
//! query's tables (`SELECT <cell> FROM orders AS o, customers AS c`) and the answer is shifted
//! back to the cell's text.  On top of that come what only a cell needs: the operators of a
//! criterion, the values of the column, the parameters of the query, a subquery, the foreign-key
//! join of two tables, the names an alias can have.
//!
//! Nothing here depends on the UI: [`complete_cell`] takes the text, the caret and a [`CellCtx`].

use super::ast::Span;
use super::complete::{self, Completion, CompletionItem, Context, ItemKind};
use super::dialect::Dialect;
use super::lexer::{TokenKind, tokenize};
use super::resolve::Catalog;
use ccl::db::FieldKind;
use ccl::db::schema::{ColumnInfo, Schema, TableInfo};

/// Which cell is being edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    /// A column or an expression.
    Field,
    Alias,
    /// The order of the sorts (1, 2...).
    Order,
    /// Criteria and the Or rows: a condition on the field.
    Criteria,
    /// A condition on the aggregate.
    Having,
    /// The ON condition of a join.
    Join,
}

/// A box of the query.
#[derive(Clone, Debug, Default)]
pub struct BoxInfo {
    pub alias: String,
    /// The table or view it reads (`schema.name`); `None` for a derived table or a WITH query.
    pub table: Option<String>,
    /// The columns of a box that is no table (name, type).
    pub columns: Vec<(String, String)>,
}

/// The field of the row being edited.
#[derive(Clone, Debug, Default)]
pub struct FieldInfo {
    /// The box (index into [`CellCtx::boxes`]) when the field is a column of one.
    pub box_index: Option<usize>,
    /// The column or the expression, as typed.
    pub column: String,
    /// `COUNT({})`, `SUM({})`... for the Having cell; empty: none.
    pub aggregate: String,
}

/// What is known of the values of a column.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Values {
    /// Not offered (a number, a date, no connection...).
    #[default]
    None,
    /// Being read in the background.
    Loading,
    /// The most frequent values (at most 50), with how many rows have each.
    Ready(Vec<(String, u64)>),
}

pub struct CellCtx<'a> {
    pub schema: &'a Schema,
    pub dialect: Dialect,
    pub boxes: Vec<BoxInfo>,
    pub field: Option<FieldInfo>,
    /// Parameters the query has (`:name`, without the colon).
    pub params: Vec<String>,
    pub values: Values,
    /// The two boxes of the join being edited.
    pub join: Option<(usize, usize)>,
    /// How many fields the grid has (the numbers the Order cell offers).
    pub field_count: usize,
}

impl<'a> CellCtx<'a> {
    pub fn new(schema: &'a Schema, dialect: Dialect) -> CellCtx<'a> {
        CellCtx {
            schema,
            dialect,
            boxes: Vec::new(),
            field: None,
            params: Vec::new(),
            values: Values::None,
            join: None,
            field_count: 0,
        }
    }

    fn table_of(&self, b: usize) -> Option<&'a TableInfo> {
        self.boxes
            .get(b)?
            .table
            .as_deref()
            .and_then(|t| self.schema.table(t))
    }

    /// The column the field stands for, when it is one of a table of the schema.
    pub fn column_of_field(&self) -> Option<(&'a TableInfo, &'a ColumnInfo)> {
        let f = self.field.as_ref()?;
        let t = self.table_of(f.box_index?)?;
        Some((t, t.column(&f.column)?))
    }

    /// `FROM` of the small statement.
    fn sql_from_clause(&self) -> String {
        let parts: Vec<String> = self
            .boxes
            .iter()
            .filter_map(|b| {
                b.table.as_ref().map(|t| {
                    if b.alias.is_empty() || b.alias == *t {
                        t.clone()
                    } else {
                        format!("{t} AS {}", b.alias)
                    }
                })
            })
            .collect();
        if parts.is_empty() {
            String::new()
        } else {
            format!(" FROM {}", parts.join(", "))
        }
    }

    /// The field as an expression of the small statement (`o.total`).
    fn field_expr(&self) -> String {
        let Some(f) = &self.field else {
            return "1".into();
        };
        if f.column.trim().is_empty() || f.column.trim() == "*" {
            return "1".into();
        }
        match f.box_index.and_then(|b| self.boxes.get(b)) {
            Some(b) if !b.alias.is_empty() && b.table.is_some() => {
                format!("{}.{}", b.alias, f.column)
            }
            _ => f.column.clone(),
        }
    }
}

/// Which column's values the cell wants read: the table (`schema.name`) and the column, when the
/// field is a text, boolean or enum column of a table and the cell holds a condition.
pub fn wanted_values(kind: CellKind, ctx: &CellCtx) -> Option<(String, String)> {
    if kind != CellKind::Criteria {
        return None;
    }
    let (t, c) = ctx.column_of_field()?;
    values_make_sense(c).then(|| (t.qualified_name(), c.name.clone()))
}

/// Text, boolean and enumerated columns have values worth listing; numbers and dates do not.
pub fn values_make_sense(c: &ColumnInfo) -> bool {
    matches!(c.kind, FieldKind::Text | FieldKind::Boolean)
        || c.data_type.to_ascii_lowercase().contains("enum")
}

fn numeric(c: &ColumnInfo) -> bool {
    !matches!(c.kind, FieldKind::Text) && !values_make_sense(c)
        || matches!(c.kind, FieldKind::Boolean)
}

fn item(
    label: &str,
    kind: ItemKind,
    detail: &str,
    doc: &str,
    insert: &str,
    caret: Option<usize>,
    sort: &str,
) -> CompletionItem {
    CompletionItem {
        label: label.into(),
        kind,
        detail: detail.into(),
        doc: doc.into(),
        insert_text: insert.into(),
        caret,
        sort_key: sort.into(),
    }
}

/// The operators of a criterion: (label, text, caret in the text, explanation).
const OPERATORS: [(&str, &str, Option<usize>, &str); 13] = [
    ("=", "= ", None, "Equal to"),
    ("<>", "<> ", None, "Not equal to"),
    ("<", "< ", None, "Less than"),
    ("<=", "<= ", None, "Less than or equal to"),
    (">", "> ", None, "Greater than"),
    (">=", ">= ", None, "Greater than or equal to"),
    (
        "LIKE",
        "LIKE '%'",
        Some(7),
        "Matches a pattern: % is any text, _ is one character",
    ),
    (
        "NOT LIKE",
        "NOT LIKE '%'",
        Some(11),
        "Does not match the pattern",
    ),
    (
        "IN",
        "IN ()",
        Some(4),
        "Is one of a list of values or the rows of a subquery",
    ),
    ("NOT IN", "NOT IN ()", Some(8), "Is none of the values"),
    (
        "BETWEEN",
        "BETWEEN  AND ",
        Some(8),
        "Lies between two values, both included",
    ),
    ("IS NULL", "IS NULL", None, "Has no value"),
    ("IS NOT NULL", "IS NOT NULL", None, "Has a value"),
];

/// Whether the caret of a criterion is where an operand goes (after an operator or `(`, `,`,
/// `AND`...) and not where an operator goes (the start, or after an operand).
fn operand_expected(text: &str, word_start: usize, dialect: Dialect) -> bool {
    let toks = tokenize(&text[..word_start], dialect);
    let Some(last) = toks
        .iter()
        .rev()
        .find(|t| !matches!(t.kind, TokenKind::LineComment | TokenKind::BlockComment))
    else {
        return false;
    };
    let s = last.text(text);
    match last.kind {
        TokenKind::Operator => true,
        TokenKind::Punct => s == "(" || s == ",",
        TokenKind::Word => matches!(
            s.to_ascii_uppercase().as_str(),
            "LIKE"
                | "ILIKE"
                | "IN"
                | "BETWEEN"
                | "AND"
                | "OR"
                | "NOT"
                | "ANY"
                | "ALL"
                | "SOME"
                | "EXISTS"
                | "WHEN"
                | "THEN"
                | "ELSE"
                | "CASE"
                | "ON"
                | "WHERE"
        ),
        _ => false,
    }
}

/// The start of the word the caret ends (identifier characters, and the `:` of a parameter).
fn word_start(text: &str, caret: usize) -> usize {
    let mut s = caret;
    for (i, ch) in text[..caret].char_indices().rev() {
        if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            s = i;
        } else {
            break;
        }
    }
    if s > 0 && text[..s].ends_with(':') && !text[..s].ends_with("::") {
        s -= 1;
    }
    s
}

/// Inside the text of an unfinished string literal: where its text starts.
fn open_string(text: &str, caret: usize) -> Option<usize> {
    let mut start = None;
    for (i, ch) in text[..caret].char_indices() {
        if ch == '\'' {
            start = if start.is_some() { None } else { Some(i + 1) };
        }
    }
    start
}

fn quote(v: &str) -> String {
    format!("'{}'", v.replace('\'', "''"))
}

const KEEP_KEYWORDS: [&str; 14] = [
    "NULL",
    "TRUE",
    "FALSE",
    "NOT",
    "CASE",
    "EXISTS",
    "CAST",
    "DATE",
    "INTERVAL",
    "CURRENT_DATE",
    "CURRENT_TIMESTAMP",
    "CURRENT_TIME",
    "DISTINCT",
    "SELECT",
];

/// What to offer at byte `caret` of `text`, the content of a cell of kind `kind`.
pub fn complete_cell(kind: CellKind, text: &str, caret: usize, ctx: &CellCtx) -> Completion {
    let mut caret = caret.min(text.len());
    while !text.is_char_boundary(caret) {
        caret -= 1;
    }
    let ws = word_start(text, caret);
    let mut out = Completion {
        replace: Span::new(ws, caret),
        context: Context::Expression,
        items: Vec::new(),
    };
    match kind {
        CellKind::Order => {
            for n in 1..=ctx.field_count.max(1) {
                out.items.push(item(
                    &n.to_string(),
                    ItemKind::Snippet,
                    "sort order",
                    if n == 1 {
                        "The first sort; the next ones break ties"
                    } else {
                        ""
                    },
                    &n.to_string(),
                    None,
                    &format!("{n:03}"),
                ));
            }
            return out;
        }
        CellKind::Alias => {
            alias_items(ctx, &mut out.items);
            return out;
        }
        _ => {}
    }
    // Inside a string literal only the column's values complete.
    if kind == CellKind::Criteria
        && let Some(start) = open_string(text, caret)
    {
        out.replace = Span::new(start, caret);
        out.context = Context::None;
        value_items(ctx, false, &mut out.items);
        return out;
    }
    let operand = match kind {
        CellKind::Criteria | CellKind::Having | CellKind::Join => {
            text[..ws].ends_with('.')
                || (kind == CellKind::Join && text[..ws].trim().is_empty())
                || operand_expected(text, ws, ctx.dialect)
        }
        _ => true,
    };
    // The small statement.
    let from = ctx.sql_from_clause();
    let prefix = match kind {
        CellKind::Field => "SELECT ".to_string(),
        CellKind::Criteria => format!("SELECT 1{from} WHERE {} ", ctx.field_expr()),
        CellKind::Having => {
            let agg = ctx
                .field
                .as_ref()
                .map(|f| f.aggregate.as_str())
                .filter(|a| !a.is_empty());
            let expr = match agg {
                Some(a) => a.replace("{}", &ctx.field_expr()),
                None => "COUNT(*)".into(),
            };
            format!("SELECT 1{from} GROUP BY 1 HAVING {expr} ")
        }
        CellKind::Join => format!("SELECT 1{from} WHERE "),
        _ => String::new(),
    };
    let suffix = if kind == CellKind::Field {
        from
    } else {
        String::new()
    };
    let synth = format!("{prefix}{text}{suffix}");
    let cat = Catalog::new(ctx.schema, ctx.dialect);
    let engine = complete::complete(&synth, prefix.len() + caret, &cat);
    let shift = |n: usize| n.saturating_sub(prefix.len()).min(text.len());
    out.replace = Span::new(shift(engine.replace.start), shift(engine.replace.end));
    out.context = engine.context;
    let mut engine_items = engine.items;
    // Columns of boxes that are no tables (derived tables, WITH queries).
    if matches!(engine.context, Context::Expression | Context::JoinCondition) {
        for b in ctx.boxes.iter().filter(|b| b.table.is_none()) {
            for (c, t) in &b.columns {
                engine_items.push(item(
                    &format!("{}.{c}", b.alias),
                    ItemKind::Column,
                    t,
                    "",
                    &format!("{}.{c}", b.alias),
                    None,
                    "20",
                ));
            }
        }
    }
    let condition = matches!(kind, CellKind::Criteria | CellKind::Having);
    if condition || kind == CellKind::Join {
        engine_items.retain(|i| match i.kind {
            ItemKind::Keyword => {
                operand && KEEP_KEYWORDS.contains(&i.label.to_ascii_uppercase().as_str())
            }
            _ => operand,
        });
    }
    let mut items: Vec<CompletionItem> = Vec::new();
    if condition && !operand {
        for (n, (label, insert, caret, doc)) in OPERATORS.iter().enumerate() {
            items.push(item(
                label,
                ItemKind::Snippet,
                "operator",
                doc,
                insert,
                *caret,
                &format!("0{n:02}"),
            ));
        }
    }
    if (condition || kind == CellKind::Join) && !operand {
        for (n, op) in ["AND", "OR"].iter().enumerate() {
            items.push(item(
                op,
                ItemKind::Keyword,
                "",
                "",
                &format!("{op} "),
                None,
                &format!("1{n:02}"),
            ));
        }
    }
    // The foreign key's whole condition is offered where a condition begins (at the start, after AND).
    let before = text[..ws].trim_end();
    if kind == CellKind::Join
        && (before.is_empty()
            || before.to_ascii_uppercase().ends_with(" AND")
            || before.eq_ignore_ascii_case("and"))
    {
        join_items(ctx, &mut items);
    }
    if condition {
        value_items(ctx, true, &mut items);
        if operand {
            param_items(ctx, &mut items);
            let from_table = ctx
                .boxes
                .iter()
                .find_map(|b| b.table.clone())
                .unwrap_or_default();
            let fillin = if from_table.is_empty() {
                "(SELECT  FROM )".to_string()
            } else {
                format!("(SELECT  FROM {from_table})")
            };
            items.push(item(
                "(SELECT ...)",
                ItemKind::Snippet,
                "subquery",
                "A subquery; the value or the list of values it returns",
                &fillin,
                Some(8),
                "300",
            ));
        }
    }
    for mut e in engine_items {
        e.sort_key = format!("5{}", e.sort_key);
        items.push(e);
    }
    out.items = items;
    out
}

fn value_items(ctx: &CellCtx, quoted: bool, items: &mut Vec<CompletionItem>) {
    let numeric = ctx.column_of_field().is_some_and(|(_, c)| numeric(c));
    match &ctx.values {
        Values::None => {}
        Values::Loading => items.push(item(
            "loading...",
            ItemKind::Param,
            "values of the column",
            "The most frequent values of this column are being read.",
            "",
            None,
            "100",
        )),
        Values::Ready(v) => {
            for (n, (val, count)) in v.iter().enumerate() {
                let insert = if quoted && !numeric {
                    quote(val)
                } else if quoted {
                    val.clone()
                } else {
                    val.replace('\'', "''")
                };
                items.push(item(
                    val,
                    ItemKind::Param,
                    &format!("{count} row(s)"),
                    "",
                    &insert,
                    None,
                    &format!("1{n:03}"),
                ));
            }
        }
    }
}

fn param_items(ctx: &CellCtx, items: &mut Vec<CompletionItem>) {
    for p in &ctx.params {
        items.push(item(
            &format!(":{p}"),
            ItemKind::Param,
            "parameter",
            "A parameter of the query; Run asks for its value",
            &format!(":{p}"),
            None,
            "200",
        ));
    }
    if let Some(f) = ctx.field.as_ref().filter(|f| {
        !f.column.is_empty()
            && f.column != "*"
            && f.column.chars().all(|c| c.is_alphanumeric() || c == '_')
    }) {
        let name = f.column.to_ascii_lowercase();
        if !ctx.params.contains(&name) {
            items.push(item(
                &format!(":{name}"),
                ItemKind::Param,
                "new parameter",
                "A new parameter named after the column",
                &format!(":{name}"),
                None,
                "210",
            ));
        }
    }
}

fn alias_items(ctx: &CellCtx, items: &mut Vec<CompletionItem>) {
    let Some(f) = ctx
        .field
        .as_ref()
        .filter(|f| !f.column.trim().is_empty() && f.column != "*")
    else {
        return;
    };
    let base: String = f
        .column
        .rsplit('.')
        .next()
        .unwrap_or(&f.column)
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if base.is_empty() || base != f.column.rsplit('.').next().unwrap_or("") {
        return;
    }
    let title = {
        let mut c = base.chars();
        c.next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    };
    let mut names: Vec<String> = Vec::new();
    if !f.aggregate.is_empty() {
        let func = f
            .aggregate
            .split('(')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let func = if func == "avg" {
            "average".to_string()
        } else {
            func
        };
        names.push(format!("{func}_{base}"));
        names.push(format!("{}{title}", func));
        names.push(format!("Total{title}"));
    }
    names.push(title);
    names.push(base.to_ascii_lowercase());
    names.dedup();
    for (n, a) in names.iter().enumerate() {
        items.push(item(
            a,
            ItemKind::Snippet,
            "alias",
            "The name the column has in the result",
            a,
            None,
            &format!("{n:02}"),
        ));
    }
}

/// The foreign-key conditions between the two boxes of the join, the nearest first.
fn join_items(ctx: &CellCtx, items: &mut Vec<CompletionItem>) {
    let Some((l, r)) = ctx.join else { return };
    let (Some(lt), Some(rt)) = (ctx.table_of(l), ctx.table_of(r)) else {
        return;
    };
    let (la, ra) = (&ctx.boxes[l].alias, &ctx.boxes[r].alias);
    let mut n = 0;
    for (from, from_alias, to, to_alias) in [(lt, la, rt, ra), (rt, ra, lt, la)] {
        for fk in &from.foreign_keys {
            if !fk.ref_table.eq_ignore_ascii_case(&to.name) {
                continue;
            }
            let cond: Vec<String> = fk
                .columns
                .iter()
                .zip(&fk.ref_columns)
                .map(|(a, b)| format!("{from_alias}.{a} = {to_alias}.{b}"))
                .collect();
            let text = cond.join(" AND ");
            let detail = format!(
                "foreign key {}.{} -> {}.{}",
                from.name,
                fk.columns.join(", "),
                to.name,
                fk.ref_columns.join(", ")
            );
            items.push(item(
                &text,
                ItemKind::Join,
                &detail,
                "The join the foreign key stands for",
                &text,
                None,
                &format!("00{n}"),
            ));
            n += 1;
        }
    }
}

/// The ON condition typed for a join of the boxes `left` and `right` (their aliases): the column
/// pairs (left column, right column) and the comparison.  Every part is `a.x <op> b.y` (either
/// order) joined by `AND`, all with the same comparison; anything else is said not to fit.
pub fn parse_join_condition(
    text: &str,
    left: &str,
    right: &str,
) -> Result<(Vec<(String, String)>, String), String> {
    let mut pairs = Vec::new();
    let mut op = String::new();
    let normalized = text.replace('\n', " ");
    // Split at AND outside quotes (conditions of a join have none worth keeping; be strict).
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let words: Vec<&str> = normalized.split_whitespace().collect();
    for w in words {
        if w.eq_ignore_ascii_case("and") {
            parts.push(std::mem::take(&mut cur));
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
        }
    }
    parts.push(cur);
    for part in parts {
        let part = part.trim();
        if part.is_empty() {
            return Err("an empty part: write `a.column = b.column`, joined by AND".into());
        }
        let Some((l, o, r)) = ["<>", "!=", "<=", ">=", "=", "<", ">"]
            .iter()
            .find_map(|o| {
                part.find(o)
                    .map(|i| (part[..i].trim(), *o, part[i + o.len()..].trim()))
            })
        else {
            return Err(format!(
                "`{part}` is not `a.column = b.column` (the comparison is =, <>, <, >, <= or >=)"
            ));
        };
        let ident = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_');
        let split = |s: &str| {
            s.split_once('.')
                .map(|(a, c)| (a.trim().to_string(), c.trim().to_string()))
                .filter(|(a, c)| ident(a) && ident(c))
        };
        let (Some((la, lc)), Some((ra, rc))) = (split(l), split(r)) else {
            return Err(format!(
                "`{part}`: each side is a column written `alias.column`"
            ));
        };
        let pair = if la.eq_ignore_ascii_case(left) && ra.eq_ignore_ascii_case(right) {
            (lc, rc)
        } else if la.eq_ignore_ascii_case(right) && ra.eq_ignore_ascii_case(left) {
            (rc, lc)
        } else {
            return Err(format!(
                "`{part}` must compare a column of {left} with a column of {right}"
            ));
        };
        let o = if o == "!=" { "<>" } else { o };
        let o = if la.eq_ignore_ascii_case(right) && !la.eq_ignore_ascii_case(left) {
            // Sides were swapped: `b.x < a.y` is `a.y > b.x`.
            match o {
                "<" => ">",
                ">" => "<",
                "<=" => ">=",
                ">=" => "<=",
                o => o,
            }
        } else {
            o
        };
        if op.is_empty() {
            op = o.to_string();
        } else if op != o {
            return Err("every part of a join compares with the same operator".into());
        }
        pairs.push(pair);
    }
    Ok((pairs, op))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::resolve::testing::shop;

    /// The boxes: orders as o, customers as c (and what the field is).
    fn ctx<'a>(schema: &'a Schema, field: Option<(usize, &str)>) -> CellCtx<'a> {
        let mut c = CellCtx::new(schema, Dialect::Generic);
        c.boxes = vec![
            BoxInfo {
                alias: "o".into(),
                table: Some("orders".into()),
                columns: vec![],
            },
            BoxInfo {
                alias: "c".into(),
                table: Some("customers".into()),
                columns: vec![],
            },
        ];
        c.field = field.map(|(b, col)| FieldInfo {
            box_index: Some(b),
            column: col.into(),
            aggregate: String::new(),
        });
        c.field_count = 3;
        c.params = vec!["minimum".into()];
        c
    }

    /// Completes at the `|` of `text`.
    fn at(kind: CellKind, text: &str, c: &CellCtx) -> Completion {
        let caret = text.find('|').expect("a caret");
        complete_cell(kind, &text.replacen('|', "", 1), caret, c)
    }

    fn labels(c: &Completion) -> Vec<String> {
        let mut items = c.items.clone();
        items.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
        items.into_iter().map(|i| i.label).collect()
    }

    fn has(c: &Completion, l: &str) -> bool {
        c.items.iter().any(|i| {
            i.label.eq_ignore_ascii_case(l) && (i.kind != ItemKind::Keyword || i.label == l)
        })
    }

    #[test]
    fn the_field_cell_offers_columns_functions_and_keywords() {
        let s = shop();
        let c = ctx(&s, None);
        let r = at(CellKind::Field, "|", &c);
        for l in [
            "name",
            "total",
            "customer_id",
            "o",
            "c",
            "COUNT",
            "DISTINCT",
        ] {
            assert!(
                has(&r, l) || has(&r, &l.to_ascii_lowercase()),
                "{l} in {:?}",
                labels(&r)
            );
        }
        // After a qualifier: the columns of that box.
        let r = at(CellKind::Field, "o.|", &c);
        assert!(
            has(&r, "total") && has(&r, "customer_id") && !has(&r, "email"),
            "{:?}",
            labels(&r)
        );
        // An expression: a function, a column inside it, arithmetic goes on.
        let r = at(CellKind::Field, "upper(c.na|", &c);
        assert!(has(&r, "name"), "{:?}", labels(&r));
        assert_eq!(r.replace, Span::new(8, 10));
        let r = at(CellKind::Field, "o.total * |", &c);
        assert!(has(&r, "total") && !has(&r, "qty"), "{:?}", labels(&r));
        let r = at(CellKind::Field, "sum(o.t|", &c);
        assert!(has(&r, "total"));
        // Replace spans are of the cell's text.
        let r = at(CellKind::Field, "o.to|", &c);
        assert_eq!(r.replace, Span::new(2, 4));
    }

    #[test]
    fn the_field_cell_without_tables_still_offers_functions() {
        let s = shop();
        let c = CellCtx::new(&s, Dialect::Generic);
        let r = at(CellKind::Field, "cou|", &c);
        assert!(has(&r, "count"), "{:?}", labels(&r));
    }

    #[test]
    fn an_empty_criteria_cell_starts_with_the_operators() {
        let s = shop();
        let c = ctx(&s, Some((0, "total")));
        let r = at(CellKind::Criteria, "|", &c);
        let l = labels(&r);
        assert_eq!(&l[..6], ["=", "<>", "<", "<=", ">", ">="], "{l:?}");
        for op in ["LIKE", "IN", "BETWEEN", "IS NULL", "IS NOT NULL"] {
            assert!(has(&r, op), "{op}");
        }
        // The operators come before the clause keywords of the engine, which are left out.
        assert!(!has(&r, "GROUP BY") && !has(&r, "ORDER BY"), "{l:?}");
    }

    #[test]
    fn a_criteria_operand_offers_columns_parameters_and_a_subquery() {
        let s = shop();
        let c = ctx(&s, Some((0, "total")));
        let r = at(CellKind::Criteria, "> |", &c);
        assert!(
            has(&r, ":minimum") && has(&r, ":total") && has(&r, "(SELECT ...)"),
            "{:?}",
            labels(&r)
        );
        assert!(
            has(&r, "total") && has(&r, "COUNT") || has(&r, "count"),
            "{:?}",
            labels(&r)
        );
        assert!(!has(&r, "IS NULL"), "no operators where an operand goes");
        // A parameter by its colon.
        let r = at(CellKind::Criteria, "> :mi|", &c);
        assert!(has(&r, ":minimum"));
        assert_eq!(r.replace, Span::new(2, 5));
        // After an operand: AND / OR, not columns.
        let r = at(CellKind::Criteria, "> 5 |", &c);
        assert!(
            has(&r, "AND") && has(&r, "OR") && !has(&r, "total"),
            "{:?}",
            labels(&r)
        );
        // Between ... and.
        let r = at(CellKind::Criteria, "BETWEEN 1 AND |", &c);
        assert!(has(&r, "total"));
        let r = at(CellKind::Criteria, "IN (|", &c);
        assert!(has(&r, "(SELECT ...)") && has(&r, "total"));
    }

    #[test]
    fn typing_an_operator_filters_the_operators() {
        let s = shop();
        let c = ctx(&s, Some((0, "total")));
        let r = at(CellKind::Criteria, "li|", &c);
        assert_eq!(r.replace, Span::new(0, 2));
        assert!(has(&r, "LIKE") && has(&r, "NOT LIKE"));
    }

    #[test]
    fn criteria_values_are_quoted_by_the_column_type() {
        let s = shop();
        let mut c = ctx(&s, Some((1, "name")));
        c.values = Values::Loading;
        let r = at(CellKind::Criteria, "|", &c);
        assert!(has(&r, "loading..."));
        c.values = Values::Ready(vec![("Ann".into(), 4), ("O'Neil".into(), 2)]);
        let r = at(CellKind::Criteria, "= |", &c);
        let ann = r.items.iter().find(|i| i.label == "Ann").unwrap();
        assert_eq!(ann.insert_text, "'Ann'");
        assert_eq!(ann.detail, "4 row(s)");
        assert_eq!(
            r.items
                .iter()
                .find(|i| i.label == "O'Neil")
                .unwrap()
                .insert_text,
            "'O''Neil'"
        );
        // Inside an open string only the values, unquoted, replacing what was typed after the quote.
        let r = at(CellKind::Criteria, "= 'An|", &c);
        assert_eq!(r.replace, Span::new(3, 5));
        assert!(has(&r, "Ann") && r.items.iter().all(|i| matches!(i.kind, ItemKind::Param)));
        assert_eq!(
            r.items
                .iter()
                .find(|i| i.label == "O'Neil")
                .unwrap()
                .insert_text,
            "O''Neil"
        );
        // Numbers are not quoted.
        let mut c = ctx(&s, Some((0, "total")));
        c.values = Values::Ready(vec![("10".into(), 1)]);
        let r = at(CellKind::Criteria, "|", &c);
        assert_eq!(
            r.items
                .iter()
                .find(|i| i.label == "10")
                .unwrap()
                .insert_text,
            "10"
        );
    }

    #[test]
    fn values_are_wanted_for_text_columns_only() {
        let s = shop();
        assert_eq!(
            wanted_values(CellKind::Criteria, &ctx(&s, Some((1, "name")))),
            Some(("customers".into(), "name".into()))
        );
        assert_eq!(
            wanted_values(CellKind::Criteria, &ctx(&s, Some((0, "total")))),
            None
        );
        assert_eq!(
            wanted_values(CellKind::Criteria, &ctx(&s, Some((0, "created")))),
            None
        );
        assert_eq!(
            wanted_values(CellKind::Field, &ctx(&s, Some((1, "name")))),
            None
        );
        assert_eq!(wanted_values(CellKind::Criteria, &ctx(&s, None)), None);
    }

    #[test]
    fn having_completes_like_a_criterion_on_the_aggregate() {
        let s = shop();
        let mut c = ctx(&s, Some((0, "total")));
        c.field.as_mut().unwrap().aggregate = "SUM({})".into();
        let r = at(CellKind::Having, "|", &c);
        assert_eq!(labels(&r)[0], "=");
        let r = at(CellKind::Having, "> |", &c);
        assert!(
            has(&r, ":minimum") && has(&r, "COUNT") && has(&r, "total"),
            "{:?}",
            labels(&r)
        );
    }

    #[test]
    fn order_alias_and_join_cells() {
        let s = shop();
        let c = ctx(&s, Some((0, "total")));
        assert_eq!(labels(&at(CellKind::Order, "|", &c)), ["1", "2", "3"]);
        let mut f = ctx(&s, Some((0, "total")));
        f.field.as_mut().unwrap().aggregate = "SUM({})".into();
        let r = at(CellKind::Alias, "|", &f);
        assert_eq!(labels(&r)[0], "sum_total", "{:?}", labels(&r));
        assert!(has(&r, "Total"));
        // The join: the foreign key first, then columns of both boxes.
        let mut j = ctx(&s, None);
        j.join = Some((0, 1));
        let r = at(CellKind::Join, "|", &j);
        assert_eq!(labels(&r)[0], "o.customer_id = c.id", "{:?}", labels(&r));
        assert_eq!(
            r.items
                .iter()
                .find(|i| i.kind == ItemKind::Join)
                .unwrap()
                .detail,
            "foreign key orders.customer_id -> customers.id"
        );
        let r = at(CellKind::Join, "o.customer_id = c.|", &j);
        assert!(
            has(&r, "id") && has(&r, "email") && !has(&r, "total"),
            "{:?}",
            labels(&r)
        );
        // Inside a condition the foreign key's whole text is not offered again; after AND it is.
        assert!(!r.items.iter().any(|i| i.kind == ItemKind::Join));
        let r = at(CellKind::Join, "o.customer_id = c.id AND |", &j);
        assert!(r.items.iter().any(|i| i.kind == ItemKind::Join));
        let r = at(CellKind::Join, "o.customer_id = c.id |", &j);
        assert!(has(&r, "AND") && has(&r, "OR"));
        // The other way round names the same key.
        j.join = Some((1, 0));
        let r = at(CellKind::Join, "|", &j);
        assert_eq!(labels(&r)[0], "o.customer_id = c.id");
    }

    #[test]
    fn a_typed_join_condition_is_read_back_as_pairs() {
        let r = parse_join_condition("orders.customer_id = customers.id", "orders", "customers")
            .unwrap();
        assert_eq!(
            r,
            (
                vec![("customer_id".to_string(), "id".to_string())],
                "=".to_string()
            )
        );
        // Either order, several parts.
        let r = parse_join_condition("c.id = o.customer_id AND c.x = o.y", "o", "c").unwrap();
        assert_eq!(
            r.0,
            vec![
                ("customer_id".to_string(), "id".to_string()),
                ("y".to_string(), "x".to_string())
            ]
        );
        // The swapped side turns the comparison round.
        assert_eq!(
            parse_join_condition("b.x < a.y", "a", "b").unwrap(),
            (vec![("y".to_string(), "x".to_string())], ">".to_string())
        );
        for bad in [
            "",
            "a.x",
            "a.x = 5",
            "a.x = c.y",
            "a.x = b.y OR a.z = b.w",
            "a.x = b.y AND a.z < b.w",
        ] {
            assert!(parse_join_condition(bad, "a", "b").is_err(), "{bad}");
        }
    }

    #[test]
    fn boxes_that_are_not_tables_offer_their_columns() {
        let s = shop();
        let mut c = CellCtx::new(&s, Dialect::Generic);
        c.boxes = vec![BoxInfo {
            alias: "big".into(),
            table: None,
            columns: vec![("s".into(), "numeric".into())],
        }];
        let r = at(CellKind::Field, "|", &c);
        assert!(has(&r, "big.s"), "{:?}", labels(&r));
    }
}
