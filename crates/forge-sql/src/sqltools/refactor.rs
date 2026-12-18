//! Refactorings that return text edits: introduce a common table expression from a subquery, and
//! change the case of keywords without reflowing the script.

use super::ast::*;
use super::dialect::{Dialect, is_reserved};
use super::format::Case;
use super::inspect::TextEdit;
use super::lexer::{TokenKind, tokenize};
use super::parser::parse_script;
use super::resolve::{Catalog, ColumnRes, analyze_statement};

// ---- keyword case ------------------------------------------------------------------------

/// Words that are keywords wherever they stand outside a name.
const KEYWORDS: &[&str] = &[
    "AND",
    "OR",
    "NOT",
    "NULL",
    "IS",
    "IN",
    "LIKE",
    "ILIKE",
    "BETWEEN",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "AS",
    "DISTINCT",
    "ASC",
    "DESC",
    "TRUE",
    "FALSE",
    "EXISTS",
    "ALL",
    "ANY",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "LIMIT",
    "OFFSET",
    "BY",
    "INTO",
    "VALUES",
    "SET",
    "DEFAULT",
    "PRIMARY",
    "FOREIGN",
    "REFERENCES",
    "UNIQUE",
    "CHECK",
    "CONSTRAINT",
    "TABLE",
    "INDEX",
    "VIEW",
    "CREATE",
    "ALTER",
    "DROP",
    "ADD",
    "IF",
    "ON",
    "USING",
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "OUTER",
    "CROSS",
    "NATURAL",
    "WITH",
    "RECURSIVE",
    "OVER",
    "PARTITION",
    "ROWS",
    "RANGE",
    "PRECEDING",
    "FOLLOWING",
    "RETURNING",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP",
    "HAVING",
    "ORDER",
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "MATCHED",
    "CONFLICT",
    "DO",
    "NOTHING",
    "WINDOW",
    "FILTER",
    "QUALIFY",
    "ESCAPE",
    "COLLATE",
    "CAST",
];

/// The edits that give every keyword of `text` the case `case`; names, strings, comments and the
/// names of functions are left as they are.
pub fn keyword_case_edits(text: &str, dialect: Dialect, case: Case) -> Vec<TextEdit> {
    if case == Case::Preserve {
        return Vec::new();
    }
    let toks = tokenize(text, dialect);
    let code: Vec<usize> = (0..toks.len()).filter(|i| !toks[*i].is_comment()).collect();
    let mut out = Vec::new();
    for (pos, &i) in code.iter().enumerate() {
        let t = &toks[i];
        if t.kind != TokenKind::Word {
            continue;
        }
        let word = t.text(text);
        let up = word.to_ascii_uppercase();
        if !KEYWORDS.contains(&up.as_str()) && !is_reserved(&up) {
            continue;
        }
        // `t.select` and `select.x` are names.
        let prev_dot = pos > 0 && toks[code[pos - 1]].text(text) == ".";
        let next_dot = code
            .get(pos + 1)
            .is_some_and(|n| toks[*n].text(text) == ".");
        if prev_dot || next_dot {
            continue;
        }
        // `replace(`, `left(`: a call, unless the word opens a list (IN (...), VALUES (...)).
        let next_paren = code
            .get(pos + 1)
            .is_some_and(|n| toks[*n].text(text) == "(");
        if next_paren
            && !matches!(
                up.as_str(),
                "IN" | "EXISTS"
                    | "VALUES"
                    | "USING"
                    | "ON"
                    | "AS"
                    | "ALL"
                    | "ANY"
                    | "SOME"
                    | "SELECT"
                    | "WHERE"
                    | "AND"
                    | "OR"
                    | "NOT"
                    | "WITH"
                    | "OVER"
                    | "FILTER"
                    | "UNION"
                    | "INTERSECT"
                    | "EXCEPT"
                    | "BY"
                    | "HAVING"
                    | "WHEN"
                    | "THEN"
                    | "ELSE"
                    | "CASE"
                    | "CHECK"
                    | "UNIQUE"
                    | "KEY"
                    | "PRIMARY"
                    | "REFERENCES"
                    | "RETURNING"
                    | "SET"
                    | "FROM"
                    | "JOIN"
                    | "PARTITION"
                    | "CAST"
                    | "DISTINCT"
            )
        {
            continue;
        }
        let new = if case == Case::Upper {
            up
        } else {
            word.to_ascii_lowercase()
        };
        if new != word {
            out.push(TextEdit {
                span: Span::new(t.start, t.end),
                new_text: new,
            });
        }
    }
    out
}

// ---- introduce a CTE ---------------------------------------------------------------------

/// A subquery of the statement: the parentheses around it, the query inside, and what stands for it
/// once it is a CTE.
struct Sub<'a> {
    open: usize,
    close: usize,
    query: &'a Query,
    /// A derived table (`FROM (SELECT ...) alias`): replaced by the name alone.
    derived: bool,
}

fn parens_of(text: &str, q: &Query) -> Option<(usize, usize)> {
    let open = text.get(..q.span.start)?.rfind('(')?;
    let close = q.span.end + text.get(q.span.end..)?.find(')')? + 1;
    Some((open, close))
}

fn subs_of_query<'a>(text: &str, q: &'a Query, out: &mut Vec<Sub<'a>>) {
    if let Some(w) = &q.with {
        for c in &w.ctes {
            subs_of_query(text, &c.query, out);
        }
    }
    subs_of_set(text, &q.body, out);
    for o in &q.order_by {
        subs_of_expr(text, &o.expr, out);
    }
}

fn subs_of_set<'a>(text: &str, b: &'a SetExpr, out: &mut Vec<Sub<'a>>) {
    match b {
        SetExpr::Select(s) => {
            for i in &s.items {
                if let SelectItem::Expr { expr, .. } = i {
                    subs_of_expr(text, expr, out);
                }
            }
            for t in &s.from {
                subs_of_table(text, t, out);
            }
            for e in s
                .where_
                .iter()
                .chain(&s.group_by)
                .chain(s.having.iter())
                .chain(s.qualify.iter())
            {
                subs_of_expr(text, e, out);
            }
        }
        SetExpr::SetOp { left, right, .. } => {
            subs_of_set(text, left, out);
            subs_of_set(text, right, out);
        }
        SetExpr::Nested(q) => subs_of_query(text, q, out),
        SetExpr::Values(..) => {}
    }
}

fn subs_of_table<'a>(text: &str, t: &'a TableRef, out: &mut Vec<Sub<'a>>) {
    match t {
        TableRef::Subquery { query, .. } => {
            if let Some((open, close)) = parens_of(text, query) {
                out.push(Sub {
                    open,
                    close,
                    query,
                    derived: true,
                });
            }
            subs_of_query(text, query, out);
        }
        TableRef::Join {
            left,
            right,
            constraint,
            ..
        } => {
            subs_of_table(text, left, out);
            subs_of_table(text, right, out);
            if let JoinConstraint::On(e) = constraint {
                subs_of_expr(text, e, out);
            }
        }
        TableRef::Nested(i, _) => subs_of_table(text, i, out),
        _ => {}
    }
}

fn subs_of_expr<'a>(text: &str, e: &'a Expr, out: &mut Vec<Sub<'a>>) {
    match e {
        Expr::Subquery(q, _) | Expr::Exists(q, _) | Expr::InSubquery { query: q, .. } => {
            if let Some((open, close)) = parens_of(text, q) {
                out.push(Sub {
                    open,
                    close,
                    query: q,
                    derived: false,
                });
            }
            subs_of_query(text, q, out);
            if let Expr::InSubquery { expr, .. } = e {
                subs_of_expr(text, expr, out);
            }
        }
        Expr::Unary { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::IsNull { expr, .. }
        | Expr::Nested(expr, _) => subs_of_expr(text, expr, out),
        Expr::Binary { left, right, .. } => {
            subs_of_expr(text, left, out);
            subs_of_expr(text, right, out);
        }
        Expr::Function { args, extra, .. } => {
            for a in args.iter().chain(extra) {
                subs_of_expr(text, a, out);
            }
        }
        Expr::Case {
            operand,
            whens,
            else_,
            ..
        } => {
            for x in operand
                .iter()
                .map(|b| &**b)
                .chain(whens.iter().flat_map(|(c, r)| [c, r]))
                .chain(else_.iter().map(|b| &**b))
            {
                subs_of_expr(text, x, out);
            }
        }
        Expr::InList { expr, list, .. } => {
            subs_of_expr(text, expr, out);
            for x in list {
                subs_of_expr(text, x, out);
            }
        }
        Expr::Between {
            expr, low, high, ..
        } => {
            for x in [expr, low, high] {
                subs_of_expr(text, x, out);
            }
        }
        Expr::Tuple(items, _) => {
            for x in items {
                subs_of_expr(text, x, out);
            }
        }
        _ => {}
    }
}

/// The edits turning the innermost subquery around `selection` (a caret or a selected range) into
/// a common table expression called `name`: a `WITH` entry for the query and the subquery replaced
/// by a reference.  An `Err` says why it cannot be done.
pub fn extract_cte(
    text: &str,
    selection: Span,
    name: &str,
    cat: &Catalog<'_>,
) -> Result<Vec<TextEdit>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("The name is empty".into());
    }
    let dialect = cat.dialect();
    let script = parse_script(text, dialect);
    let index = script
        .statements
        .iter()
        .position(|s| s.span.touches(selection.start))
        .ok_or("There is no statement here")?;
    let stmt = &script.statements[index];
    let top: &Query = match &stmt.stmt {
        Statement::Query(q) => q,
        Statement::Insert(i) => match &i.source {
            InsertSource::Query(q) => q,
            _ => return Err("This statement has no query to take a subquery from".into()),
        },
        Statement::CreateView(v) => v.query.as_deref().ok_or("This view has no query")?,
        _ => return Err("A common table expression is taken from a query".into()),
    };
    let mut subs = Vec::new();
    subs_of_query(text, top, &mut subs);
    let sub = subs
        .iter()
        .filter(|s| s.open <= selection.start && selection.end <= s.close)
        .min_by_key(|s| s.close - s.open)
        .ok_or("Put the caret inside the subquery to take out")?;
    // The name must be free.
    let a = analyze_statement(cat, &script, index);
    if a.ctes.iter().any(|c| c.name.eq_ignore_ascii_case(name))
        || a.scopes
            .iter()
            .flat_map(|s| s.sources.iter())
            .any(|s| s.alias.eq_ignore_ascii_case(name))
        || cat.find(name).is_some()
    {
        return Err(format!(
            "'{name}' is already used in this statement or the database"
        ));
    }
    // A subquery that reads columns of the query around it cannot be moved out of it.
    let inside = |sp: Span| sp.start >= sub.open && sp.end <= sub.close;
    for c in &a.columns {
        if !inside(c.span) {
            continue;
        }
        if let ColumnRes::Source { scope, .. } = c.res
            && !inside(a.scopes[scope].span)
        {
            return Err("The subquery uses columns of the query around it: it cannot be a common table expression".into());
        }
    }
    let body = text[sub.query.span.start..sub.query.span.end].trim();
    let quoted = dialect.quote_ident(name, false);
    let indent = |s: &str| {
        s.lines()
            .map(|l| format!("    {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let definition = format!("{quoted} AS (\n{}\n)", indent(body));
    let mut edits = Vec::new();
    match &top.with {
        Some(w) => {
            let at = w.ctes.last().map_or(w.span.end, |c| c.span.end);
            edits.push(TextEdit {
                span: Span::new(at, at),
                new_text: format!(",\n{definition}"),
            });
        }
        None => edits.push(TextEdit {
            span: Span::new(top.span.start, top.span.start),
            new_text: format!("WITH {definition}\n"),
        }),
    }
    let reference = if sub.derived {
        quoted
    } else {
        format!("(SELECT * FROM {quoted})")
    };
    edits.push(TextEdit {
        span: Span::new(sub.open, sub.close),
        new_text: reference,
    });
    edits.sort_by_key(|e| e.span.start);
    // The replaced subquery must not contain the place the WITH goes (a subquery of a CTE itself).
    if edits[0].span.end > edits[1].span.start {
        return Err("This subquery is inside the WITH clause already".into());
    }
    Ok(edits)
}

#[cfg(test)]
mod tests {
    use super::super::inspect::apply_edits;
    use super::super::resolve::testing::shop;
    use super::*;

    fn extract(sql: &str, name: &str) -> Result<String, String> {
        let schema = shop();
        let cat = Catalog::new(&schema, Dialect::Generic);
        let off = sql.find('|').unwrap();
        let text = sql.replacen('|', "", 1);
        extract_cte(&text, Span::new(off, off), name, &cat).map(|e| apply_edits(&text, &e))
    }

    #[test]
    fn a_derived_table_becomes_a_cte() {
        let out = extract(
            "SELECT t.n FROM (SELECT count(*) AS n FROM |orders) t",
            "counts",
        )
        .unwrap();
        assert_eq!(
            out,
            "WITH counts AS (\n    SELECT count(*) AS n FROM orders\n)\nSELECT t.n FROM counts t"
        );
    }

    #[test]
    fn a_scalar_subquery_becomes_a_reference_and_joins_an_existing_with() {
        let out = extract(
            "WITH a AS (SELECT 1 AS x) SELECT x FROM a WHERE x > (SELECT max(total|) FROM orders)",
            "m",
        )
        .unwrap();
        assert_eq!(
            out,
            "WITH a AS (SELECT 1 AS x),\nm AS (\n    SELECT max(total) FROM orders\n) SELECT x FROM a WHERE x > (SELECT * FROM m)"
        );
    }

    #[test]
    fn correlated_subqueries_and_clashing_names_are_refused() {
        let e = extract("SELECT c.name FROM customers c WHERE EXISTS (SELECT 1 FROM orders o WHERE o.customer_id = c.id|)", "x").unwrap_err();
        assert!(e.contains("columns of the query around it"), "{e}");
        assert!(extract("SELECT * FROM (SELECT 1|) t", "orders").is_err());
        assert!(extract("SELECT 1|", "x").is_err());
        assert!(extract("SELECT * FROM (SELECT 1|) t", " ").is_err());
    }

    #[test]
    fn the_innermost_subquery_is_taken() {
        let out = extract(
            "SELECT * FROM (SELECT * FROM (SELECT 1 AS a|) i) o",
            "inner_q",
        )
        .unwrap();
        assert!(
            out.starts_with("WITH inner_q AS (\n    SELECT 1 AS a\n)\n"),
            "{out}"
        );
        assert!(out.ends_with("FROM (SELECT * FROM inner_q i) o"), "{out}");
    }

    fn cased(sql: &str, case: Case) -> String {
        apply_edits(sql, &keyword_case_edits(sql, Dialect::Generic, case))
    }

    #[test]
    fn keywords_change_case_and_names_do_not() {
        assert_eq!(
            cased(
                "select a, count(*) from t where x in (1) and y is not null order by a",
                Case::Upper
            ),
            "SELECT a, count(*) FROM t WHERE x IN (1) AND y IS NOT NULL ORDER BY a"
        );
        assert_eq!(
            cased("SELECT A FROM T WHERE X = 'select from'", Case::Lower),
            "select A from T where X = 'select from'"
        );
        // Qualified names, quoted names and function names stay.
        assert_eq!(
            cased(
                "select t.select, \"from\", replace(a, 'x', 'y') from t -- select",
                Case::Upper
            ),
            "SELECT t.select, \"from\", replace(a, 'x', 'y') FROM t -- select"
        );
        assert!(keyword_case_edits("select 1", Dialect::Generic, Case::Preserve).is_empty());
        // Idempotent.
        let once = cased("select a from t", Case::Upper);
        assert_eq!(cased(&once, Case::Upper), once);
    }
}
