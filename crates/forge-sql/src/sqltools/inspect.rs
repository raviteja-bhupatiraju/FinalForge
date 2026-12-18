//! Inspections: what is wrong or doubtful in an SQL script, with a range, a message and quick
//! fixes as text edits.  Syntax errors come from the parser; unknown and ambiguous names, joins
//! without a condition, UPDATE/DELETE without WHERE and the rest from the [`Analysis`].

use std::collections::HashMap;

use ccl::db::schema::TableInfo;

use super::ast::*;
use super::dialect::Dialect;
use super::lexer::{TokenKind, tokenize};
use super::parser::parse_script;
use super::resolve::{
    Analysis, Catalog, ColumnRes, SourceInfo, SourceKind, TableRes, analyze_script,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// A hint that costs nothing to ignore.
    Info,
    Warning,
    Error,
}

/// Replace `span` of the text with `new_text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub span: Span,
    pub new_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuickFix {
    pub title: String,
    pub edits: Vec<TextEdit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub span: Span,
    pub severity: Severity,
    /// A stable id: `syntax`, `unterminated`, `unknown-table`, `unknown-column`, `unknown-qualifier`, `ambiguous-column`,
    /// `duplicate-alias`, `join-without-condition`, `missing-where`, `select-star-in-view`, `unused-cte`, `null-comparison`,
    /// `type-mismatch`, `value-count`.
    pub code: &'static str,
    pub message: String,
    pub fixes: Vec<QuickFix>,
}

/// Applies `edits` (which must not overlap) to `text`.
pub fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let mut sorted: Vec<&TextEdit> = edits.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e.span.start));
    let mut out = text.to_string();
    for e in sorted {
        if e.span.end <= out.len()
            && out.is_char_boundary(e.span.start)
            && out.is_char_boundary(e.span.end)
        {
            out.replace_range(e.span.start..e.span.end, &e.new_text);
        }
    }
    out
}

/// Inspects the whole script.
pub fn inspect(text: &str, cat: &Catalog<'_>) -> Vec<Diagnostic> {
    let dialect = cat.dialect();
    let mut out = Vec::new();
    for t in tokenize(text, dialect) {
        if !t.ok {
            let what = match t.kind {
                TokenKind::String => "string literal",
                TokenKind::QuotedIdent => "quoted name",
                TokenKind::BlockComment => "comment",
                _ => continue,
            };
            out.push(Diagnostic {
                span: Span::new(t.start, (t.start + 1).min(text.len())),
                severity: Severity::Error,
                code: "unterminated",
                message: format!("Unterminated {what}: the closing quote is missing"),
                fixes: vec![],
            });
        }
    }
    let script = parse_script(text, dialect);
    let analyses = analyze_script(cat, &script);
    // With no schema at all every name would be unknown: say nothing about names.
    let names_known = !cat.schema().tables.is_empty();
    for (st, a) in script.statements.iter().zip(&analyses) {
        for e in &st.errors {
            let span = if e.span.is_empty() {
                widen(text, e.span)
            } else {
                e.span
            };
            out.push(Diagnostic {
                span,
                severity: Severity::Error,
                code: "syntax",
                message: e.message.clone(),
                fixes: vec![],
            });
        }
        statement_checks(text, cat, st, a, names_known, &mut out);
    }
    out.sort_by_key(|d| (d.span.start, std::cmp::Reverse(d.severity)));
    out
}

/// An empty span made one character wide (the one before it at the end of the text).
fn widen(text: &str, s: Span) -> Span {
    if s.start < text.len() {
        let mut e = s.start + 1;
        while !text.is_char_boundary(e) {
            e += 1;
        }
        Span::new(s.start, e)
    } else {
        let mut b = text.len().saturating_sub(1);
        while !text.is_char_boundary(b) {
            b -= 1;
        }
        Span::new(b, text.len())
    }
}

fn statement_checks(
    text: &str,
    cat: &Catalog<'_>,
    st: &ParsedStatement,
    a: &Analysis,
    names_known: bool,
    out: &mut Vec<Diagnostic>,
) {
    let d = cat.dialect();
    let table_names: Vec<String> = cat
        .schema()
        .tables
        .iter()
        .map(|t| t.name.clone())
        .chain(a.script_tables.iter().map(|t| t.name.clone()))
        .collect();

    // Tables.
    if names_known {
        for t in &a.tables {
            if t.res == TableRes::Unknown && !t.is_ddl && !t.name.is_empty() {
                let fixes = suggestions(&t.name, &table_names, 3)
                    .into_iter()
                    .map(|s| QuickFix {
                        title: format!("Change to '{s}'"),
                        edits: vec![TextEdit {
                            span: t.name_span,
                            new_text: d.quote_ident(&s, false),
                        }],
                    })
                    .collect();
                out.push(Diagnostic {
                    span: t.name_span,
                    severity: Severity::Error,
                    code: "unknown-table",
                    message: format!("Unknown table '{}'", t.qualified),
                    fixes,
                });
            }
        }
    }
    // Columns.
    for c in &a.columns {
        if c.name.is_empty() || c.name == "*" && !matches!(c.res, ColumnRes::UnknownQualifier) {
            continue;
        }
        match &c.res {
            ColumnRes::Unknown if names_known => {
                let (message, candidates) = match &c.qualifier {
                    Some(q) => {
                        let cols = column_names_of(a, c.scope, q);
                        (format!("Column '{}' not found in '{q}'", c.name), cols)
                    }
                    None => {
                        let mut v = Vec::new();
                        for s in a.chain(c.scope) {
                            for src in &a.scopes[s].sources {
                                v.extend(src.columns.iter().map(|x| x.name.clone()));
                            }
                        }
                        (format!("Unknown column '{}'", c.name), v)
                    }
                };
                let fixes = suggestions(&c.name, &candidates, 3)
                    .into_iter()
                    .map(|s| QuickFix {
                        title: format!("Change to '{s}'"),
                        edits: vec![TextEdit {
                            span: c.name_span,
                            new_text: d.quote_ident(&s, false),
                        }],
                    })
                    .collect();
                out.push(Diagnostic {
                    span: c.name_span,
                    severity: Severity::Error,
                    code: "unknown-column",
                    message,
                    fixes,
                });
            }
            ColumnRes::UnknownQualifier if names_known => {
                let q = c.qualifier.clone().unwrap_or_default();
                let span = c.qualifier_span.unwrap_or(c.span);
                // The qualifier is the name of a table the query reads under an alias: say so.
                let mut fixes = Vec::new();
                let mut message = format!("Unknown table or alias '{q}'");
                for s in a.chain(c.scope) {
                    for src in &a.scopes[s].sources {
                        if src.name.eq_ignore_ascii_case(&q)
                            && !src.alias.eq_ignore_ascii_case(&q)
                            && !src.alias.is_empty()
                        {
                            message = format!(
                                "'{q}' is aliased as '{}' in this query: use the alias",
                                src.alias
                            );
                            fixes.push(QuickFix {
                                title: format!("Use the alias '{}'", src.alias),
                                edits: vec![TextEdit {
                                    span,
                                    new_text: d.quote_ident(&src.alias, false),
                                }],
                            });
                        }
                    }
                }
                if fixes.is_empty() {
                    let aliases: Vec<String> = a
                        .chain(c.scope)
                        .iter()
                        .flat_map(|s| a.scopes[*s].sources.iter().map(|x| x.alias.clone()))
                        .filter(|x| !x.is_empty())
                        .collect();
                    fixes = suggestions(&q, &aliases, 3)
                        .into_iter()
                        .map(|s| QuickFix {
                            title: format!("Change to '{s}'"),
                            edits: vec![TextEdit {
                                span,
                                new_text: d.quote_ident(&s, false),
                            }],
                        })
                        .collect();
                }
                out.push(Diagnostic {
                    span,
                    severity: Severity::Error,
                    code: "unknown-qualifier",
                    message,
                    fixes,
                });
            }
            ColumnRes::Ambiguous(hits) => {
                let sc = &a.scopes[c.scope.min(a.scopes.len() - 1)];
                // The scope of the hits is the one the column was found in: look it up by the sources' columns.
                let owner = a
                    .chain(c.scope)
                    .into_iter()
                    .find(|s| {
                        hits.iter().all(|h| {
                            *h < a.scopes[*s].sources.len()
                                && a.scopes[*s].sources[*h]
                                    .columns
                                    .iter()
                                    .any(|x| x.name.eq_ignore_ascii_case(&c.name))
                        })
                    })
                    .unwrap_or(c.scope);
                let _ = sc;
                let srcs = &a.scopes[owner].sources;
                let names: Vec<String> = hits.iter().map(|h| srcs[*h].alias.clone()).collect();
                let fixes = hits
                    .iter()
                    .filter(|h| !srcs[**h].alias.is_empty())
                    .map(|h| QuickFix {
                        title: format!("Qualify as {}.{}", srcs[*h].alias, c.name),
                        edits: vec![TextEdit {
                            span: Span::new(c.span.start, c.span.start),
                            new_text: format!("{}.", d.quote_ident(&srcs[*h].alias, false)),
                        }],
                    })
                    .collect();
                out.push(Diagnostic {
                    span: c.name_span,
                    severity: Severity::Error,
                    code: "ambiguous-column",
                    message: format!(
                        "Column '{}' is ambiguous: it is in {}",
                        c.name,
                        names.join(" and ")
                    ),
                    fixes,
                });
            }
            _ => {}
        }
    }
    // Aliases used twice in one FROM.
    for sc in &a.scopes {
        for (i, s) in sc.sources.iter().enumerate() {
            if !s.alias.is_empty()
                && sc.sources[..i]
                    .iter()
                    .any(|o| o.alias.eq_ignore_ascii_case(&s.alias))
            {
                let span = s.alias_span.unwrap_or(s.name_span);
                out.push(Diagnostic {
                    span,
                    severity: Severity::Error,
                    code: "duplicate-alias",
                    message: format!(
                        "'{}' names two tables of the same FROM: give one an alias",
                        s.alias
                    ),
                    fixes: vec![],
                });
            }
        }
        // Joins without a condition.
        for j in &sc.joins {
            if !j.has_condition
                && !matches!(
                    j.kind,
                    JoinKind::Cross | JoinKind::Natural | JoinKind::Comma
                )
            {
                let right = &sc.sources[j.right];
                let mut fixes = Vec::new();
                if let SourceKind::Table(rk) = right.kind {
                    let rt = a.table(cat, rk);
                    for &li in &j.left {
                        let l = &sc.sources[li];
                        let SourceKind::Table(lk) = l.kind else {
                            continue;
                        };
                        let lt = a.table(cat, lk);
                        for (from, to, cols, refs) in
                            fk_pairs(rt, right.alias.as_str(), lt, l.alias.as_str())
                        {
                            let cond: Vec<String> = cols
                                .iter()
                                .zip(&refs)
                                .map(|(c, r)| {
                                    format!(
                                        "{}.{} = {}.{}",
                                        d.quote_ident(&from, false),
                                        d.quote_ident(c, false),
                                        d.quote_ident(&to, false),
                                        d.quote_ident(r, false)
                                    )
                                })
                                .collect();
                            fixes.push(QuickFix {
                                title: format!("Add ON {}", cond.join(" AND ")),
                                edits: vec![TextEdit {
                                    span: Span::new(j.span.end, j.span.end),
                                    new_text: format!(" ON {}", cond.join(" AND ")),
                                }],
                            });
                        }
                    }
                }
                out.push(Diagnostic {
                    span: right.name_span,
                    severity: Severity::Warning,
                    code: "join-without-condition",
                    message: format!(
                        "JOIN of '{}' has no ON or USING: every row is paired with every row",
                        right.alias
                    ),
                    fixes,
                });
            }
        }
    }
    // Comma-separated FROM items nothing connects: an unintended cross product.
    for sc in &a.scopes {
        for &si in &sc.cartesian {
            let src = &sc.sources[si];
            out.push(Diagnostic {
                span: src.name_span,
                severity: Severity::Warning,
                code: "cartesian-product",
                message: format!("'{}' is listed in FROM with no join condition in WHERE: every row is paired with every row of the tables before it", if src.alias.is_empty() { &src.name } else { &src.alias }),
                fixes: vec![],
            });
        }
    }
    // A table of the FROM whose columns the query never uses.
    unused_tables(a, out);
    // UPDATE / DELETE without WHERE.
    for (span, what) in &a.unfiltered {
        let mut fixes = Vec::new();
        let (stmt_end, returning) = match &st.stmt {
            Statement::Update(u) => (u.span.end, !u.returning.is_empty()),
            Statement::Delete(dl) => (dl.span.end, !dl.returning.is_empty()),
            _ => (st.span.end, false),
        };
        if !returning
            && let Some(sc) = a.scopes.iter().find(|s| {
                matches!(
                    s.kind,
                    super::resolve::ScopeKind::Update | super::resolve::ScopeKind::Delete
                )
            })
            && let Some(src) = sc.sources.first()
            && let SourceKind::Table(k) = src.kind
        {
            let t = a.table(cat, k);
            if !t.primary_key.is_empty() {
                let cond: Vec<String> = t
                    .primary_key
                    .iter()
                    .map(|c| format!("{} = ?", d.quote_ident(c, false)))
                    .collect();
                fixes.push(QuickFix {
                    title: format!("Add WHERE {}", cond.join(" AND ")),
                    edits: vec![TextEdit {
                        span: Span::new(stmt_end, stmt_end),
                        new_text: format!(" WHERE {}", cond.join(" AND ")),
                    }],
                });
            }
        }
        out.push(Diagnostic {
            span: *span,
            severity: Severity::Warning,
            code: "missing-where",
            message: format!("{what} without WHERE changes every row of the table"),
            fixes,
        });
    }
    // SELECT * in a view.
    if a.in_view {
        for (span, scope) in &a.wildcards {
            let fixes = expand_wildcard_fix(a, cat, *span, *scope)
                .into_iter()
                .collect();
            out.push(Diagnostic {
                span: *span,
                severity: Severity::Info,
                code: "select-star-in-view",
                message: "SELECT * in a view: columns added to the table later change the view"
                    .into(),
                fixes,
            });
        }
    }
    // Unused CTEs.
    for c in &a.ctes {
        if c.uses == 0 {
            out.push(Diagnostic {
                span: c.name_span,
                severity: Severity::Warning,
                code: "unused-cte",
                message: format!("The common table expression '{}' is never used", c.name),
                fixes: vec![remove_cte_fix(text, c)],
            });
        }
    }
    // Expression checks: `= NULL`, text against numbers, value counts.
    let by_span: HashMap<Span, usize> = a
        .columns
        .iter()
        .enumerate()
        .map(|(i, c)| (c.span, i))
        .collect();
    let mut checker = ExprChecker {
        text,
        a,
        cat,
        by_span,
        out,
    };
    checker.statement(&st.stmt);
}

/// Tables of a FROM clause that no column reference reaches (the query reads nothing of them).
fn unused_tables(a: &Analysis, out: &mut Vec<Diagnostic>) {
    for (si, sc) in a.scopes.iter().enumerate() {
        if sc.kind != super::resolve::ScopeKind::Select
            || sc.sources.len() < 2
            || sc.lenient
            || sc.sources.iter().any(SourceInfo::is_opaque)
        {
            continue;
        }
        // A plain `*` reads every source.
        let star_all = a.wildcards.iter().any(|(sp, wsc)| {
            *wsc == si && !a.columns.iter().any(|c| c.name == "*" && c.span == *sp)
        });
        if star_all {
            continue;
        }
        let mut used = vec![false; sc.sources.len()];
        let mut unsure = false;
        for c in a
            .columns
            .iter()
            .filter(|c| c.scope == si || a.chain(c.scope).contains(&si))
        {
            match c.res {
                ColumnRes::Source { scope, source, .. } | ColumnRes::Wildcard { scope, source }
                    if scope == si =>
                {
                    used[source] = true
                }
                ColumnRes::Ambiguous(ref hits) if c.scope == si => {
                    hits.iter().for_each(|h| used[*h] = true)
                }
                ColumnRes::Opaque | ColumnRes::Unknown | ColumnRes::UnknownQualifier
                    if c.scope == si =>
                {
                    unsure = true
                }
                _ => {}
            }
        }
        if unsure {
            continue;
        }
        for (i, src) in sc.sources.iter().enumerate() {
            if !used[i] && matches!(src.kind, SourceKind::Table(_)) && !src.alias.is_empty() {
                out.push(Diagnostic {
                    span: src.name_span,
                    severity: Severity::Info,
                    code: "unused-table",
                    message: format!(
                        "'{}' is in the FROM clause but no column of it is used",
                        src.alias
                    ),
                    fixes: vec![],
                });
            }
        }
    }
}

/// Whether a declared type holds dates or times.
fn is_temporal(ty: &str) -> bool {
    let t = ty.to_ascii_lowercase();
    t.contains("date") || t.contains("time")
}

fn column_names_of(a: &Analysis, scope: usize, qualifier: &str) -> Vec<String> {
    for s in a.chain(scope) {
        if let Some(src) = a.scopes[s]
            .sources
            .iter()
            .find(|x| x.alias.eq_ignore_ascii_case(qualifier))
        {
            return src.columns.iter().map(|c| c.name.clone()).collect();
        }
    }
    Vec::new()
}

/// For the foreign keys between `a` (alias `aa`) and `b` (alias `ba`), in either direction:
/// `(from alias, to alias, from columns, to columns)`.
fn fk_pairs(
    a: &TableInfo,
    aa: &str,
    b: &TableInfo,
    ba: &str,
) -> Vec<(String, String, Vec<String>, Vec<String>)> {
    let mut v = Vec::new();
    for fk in a
        .foreign_keys
        .iter()
        .filter(|f| f.ref_table.eq_ignore_ascii_case(&b.name))
    {
        v.push((
            aa.to_string(),
            ba.to_string(),
            fk.columns.clone(),
            fk.ref_columns.clone(),
        ));
    }
    for fk in b
        .foreign_keys
        .iter()
        .filter(|f| f.ref_table.eq_ignore_ascii_case(&a.name))
    {
        v.push((
            ba.to_string(),
            aa.to_string(),
            fk.columns.clone(),
            fk.ref_columns.clone(),
        ));
    }
    v
}

fn remove_cte_fix(text: &str, c: &super::resolve::CteDef) -> QuickFix {
    let idx = c.siblings.iter().position(|s| *s == c.span).unwrap_or(0);
    let span = if c.siblings.len() == 1 {
        // The only CTE: the whole WITH clause and the blanks after it.
        let mut end = c.with_span.end;
        while end < text.len() && text.as_bytes()[end].is_ascii_whitespace() {
            end += 1;
        }
        Span::new(c.with_span.start, end)
    } else if idx + 1 < c.siblings.len() {
        Span::new(c.span.start, c.siblings[idx + 1].start)
    } else {
        Span::new(c.siblings[idx - 1].end, c.span.end)
    };
    QuickFix {
        title: format!("Remove '{}'", c.name),
        edits: vec![TextEdit {
            span,
            new_text: String::new(),
        }],
    }
}

/// `*` / `t.*` written out as the columns: the quick fix.
fn expand_wildcard_fix(
    a: &Analysis,
    cat: &Catalog<'_>,
    span: Span,
    scope: usize,
) -> Option<QuickFix> {
    let d = cat.dialect();
    let sc = &a.scopes[scope];
    // `t.*` has a use recorded with the source; plain `*` expands every source.
    let q = a.columns.iter().find(|c| c.name == "*" && c.span == span);
    let sources: Vec<usize> = match q.map(|c| &c.res) {
        Some(ColumnRes::Wildcard { source, .. }) => vec![*source],
        _ => (0..sc.sources.len()).collect(),
    };
    if sources.iter().any(|s| sc.sources[*s].is_opaque()) || sources.is_empty() {
        return None;
    }
    let qualify = sc.sources.len() > 1 || q.is_some();
    let mut cols = Vec::new();
    for s in sources {
        let src = &sc.sources[s];
        for c in &src.columns {
            let name = d.quote_ident(&c.name, false);
            cols.push(if qualify && !src.alias.is_empty() {
                format!("{}.{name}", d.quote_ident(&src.alias, false))
            } else {
                name
            });
        }
    }
    if cols.is_empty() {
        return None;
    }
    Some(QuickFix {
        title: "Expand * to the columns".into(),
        edits: vec![TextEdit {
            span,
            new_text: cols.join(", "),
        }],
    })
}

/// The quick fix expanding the `*` the caret is in (the lightbulb of a plain SELECT).
pub fn expand_wildcard(text: &str, offset: usize, cat: &Catalog<'_>) -> Option<QuickFix> {
    let script = parse_script(text, cat.dialect());
    let analyses = analyze_script(cat, &script);
    for (st, a) in script.statements.iter().zip(&analyses) {
        if !st.span.touches(offset) {
            continue;
        }
        for (span, scope) in &a.wildcards {
            if span.touches(offset) {
                return expand_wildcard_fix(a, cat, *span, *scope);
            }
        }
    }
    None
}

// ---- expression checks ---------------------------------------------------------------------

struct ExprChecker<'x, 'c> {
    text: &'x str,
    a: &'x Analysis,
    cat: &'x Catalog<'c>,
    by_span: HashMap<Span, usize>,
    out: &'x mut Vec<Diagnostic>,
}

impl ExprChecker<'_, '_> {
    fn statement(&mut self, s: &Statement) {
        match s {
            Statement::Query(q) => self.query(q),
            Statement::Explain(i) => self.statement(i),
            Statement::Insert(i) => {
                if let InsertSource::Values(rows) = &i.source
                    && !i.columns.is_empty()
                {
                    for r in rows {
                        if r.len() != i.columns.len() && !r.is_empty() {
                            let span = r
                                .first()
                                .map(Expr::span)
                                .unwrap_or_default()
                                .join(r.last().map(Expr::span).unwrap_or_default());
                            self.out.push(Diagnostic {
                                span,
                                severity: Severity::Error,
                                code: "value-count",
                                message: format!(
                                    "{} columns are listed but {} values given",
                                    i.columns.len(),
                                    r.len()
                                ),
                                fixes: vec![],
                            });
                        }
                    }
                    for r in rows {
                        for e in r {
                            self.expr(e);
                        }
                    }
                } else if let InsertSource::Values(rows) = &i.source {
                    for e in rows.iter().flatten() {
                        self.expr(e);
                    }
                }
                if let InsertSource::Query(q) = &i.source {
                    self.query(q);
                }
            }
            Statement::Update(u) => {
                for (_, e) in &u.set {
                    self.expr(e);
                }
                if let Some(w) = &u.where_ {
                    self.expr(w);
                }
            }
            Statement::Delete(d) => {
                if let Some(w) = &d.where_ {
                    self.expr(w);
                }
            }
            Statement::CreateView(v) => {
                if let Some(q) = &v.query {
                    self.query(q);
                }
            }
            _ => {}
        }
    }

    fn query(&mut self, q: &Query) {
        if let Some(w) = &q.with {
            for c in &w.ctes {
                self.query(&c.query);
                if let Some(st) = &c.dml {
                    self.statement(st);
                }
            }
        }
        self.set_expr(&q.body);
    }

    /// GROUP BY consistency, aggregates in WHERE and repeated output names of one SELECT.
    fn select_checks(&mut self, s: &Select) {
        let dialect = self.cat.dialect();
        if let Some(w) = &s.where_
            && let Some(span) = first_aggregate(w)
        {
            self.out.push(Diagnostic {
                span,
                severity: Severity::Error,
                code: "aggregate-in-where",
                message:
                    "Aggregate functions are not allowed in WHERE: filter the groups in HAVING"
                        .into(),
                fixes: vec![],
            });
        }
        // Output names written twice.
        let mut names: Vec<(String, Span)> = Vec::new();
        for i in &s.items {
            if let SelectItem::Expr { alias: Some(a), .. } = i {
                if names.iter().any(|(n, _)| n.eq_ignore_ascii_case(&a.name)) {
                    self.out.push(Diagnostic {
                        span: a.span,
                        severity: Severity::Warning,
                        code: "duplicate-output-name",
                        message: format!(
                            "The column name '{}' is used twice in the select list",
                            a.name
                        ),
                        fixes: vec![],
                    });
                }
                names.push((a.name.clone(), a.span));
            }
        }
        // SQLite lets bare columns ride along with an aggregate; the others do not.
        if matches!(dialect, Dialect::Sqlite) {
            return;
        }
        let aggregates = s
            .items
            .iter()
            .any(|i| matches!(i, SelectItem::Expr { expr, .. } if first_aggregate(expr).is_some()));
        if s.group_by.is_empty() && !aggregates {
            return;
        }
        let text = self.text;
        let norm = |sp: Span| -> String {
            sp.text(text)
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_lowercase()
        };
        let last_name = |e: &Expr| -> Option<String> {
            match e {
                Expr::Column(n) => n.last().map(|l| l.name.to_lowercase()),
                _ => None,
            }
        };
        // What the GROUP BY lists: expression texts, plain column names, ordinals and aliases resolved.
        let mut group_texts: Vec<String> = Vec::new();
        let mut group_cols: std::collections::HashSet<String> = std::collections::HashSet::new();
        for g in &s.group_by {
            let mut g = g;
            if let Expr::Literal(Literal::Number(n), _) = g
                && let Ok(k) = n.parse::<usize>()
                && let Some(SelectItem::Expr { expr, .. }) = s.items.get(k.wrapping_sub(1))
            {
                g = expr;
            } else if let Expr::Column(n) = g
                && n.parts.len() == 1 && let Some(SelectItem::Expr {
                expr,
                ..
            }) = s.items.iter().find(
                |i| matches!(i, SelectItem::Expr { alias: Some(a), .. } if a.is(&n.parts[0].name)),
            ) {
                g = expr;
            }
            group_texts.push(norm(g.span()));
            if let Some(c) = last_name(g) {
                group_cols.insert(c);
            }
        }
        for item in &s.items {
            let SelectItem::Expr { expr, .. } = item else {
                continue;
            };
            let mut bare = Vec::new();
            bare_columns(expr, &mut bare);
            // The whole expression being grouped is fine (`GROUP BY lower(name)`).
            if group_texts.contains(&norm(expr.span())) {
                continue;
            }
            for col in bare {
                let Some(l) = col.last() else { continue };
                let key = l.name.to_lowercase();
                if group_cols.contains(&key)
                    || group_texts.contains(&norm(col.span))
                    || self.grouped_by_primary_key(col, &group_cols)
                {
                    continue;
                }
                let fixes = match (s.group_by.last(),) {
                    (Some(g),) => vec![QuickFix {
                        title: format!("Add {} to GROUP BY", col.text()),
                        edits: vec![TextEdit {
                            span: Span::new(g.span().end, g.span().end),
                            new_text: format!(", {}", col.span.text(text)),
                        }],
                    }],
                    _ => vec![],
                };
                self.out.push(Diagnostic {
                    span: col.span,
                    severity: Severity::Warning,
                    code: "group-by-missing",
                    message: format!(
                        "'{}' is neither in GROUP BY nor inside an aggregate function",
                        col.text()
                    ),
                    fixes,
                });
            }
        }
    }

    /// A column functionally dependent on the grouped primary key of its table (PostgreSQL accepts it).
    fn grouped_by_primary_key(
        &self,
        col: &ObjectName,
        group_cols: &std::collections::HashSet<String>,
    ) -> bool {
        let Some(ci) = self.by_span.get(&col.span) else {
            return false;
        };
        let ColumnRes::Source { scope, source, .. } = self.a.columns[*ci].res else {
            return false;
        };
        let SourceKind::Table(key) = self.a.scopes[scope].sources[source].kind else {
            return false;
        };
        let t = self.a.table(self.cat, key);
        !t.primary_key.is_empty()
            && t.primary_key
                .iter()
                .all(|p| group_cols.contains(&p.to_lowercase()))
    }

    fn set_expr(&mut self, b: &SetExpr) {
        match b {
            SetExpr::Select(s) => {
                self.select_checks(s);
                for i in &s.items {
                    if let SelectItem::Expr { expr, .. } = i {
                        self.expr(expr);
                    }
                }
                for t in &s.from {
                    self.table(t);
                }
                for e in s.where_.iter().chain(s.having.iter()) {
                    self.expr(e);
                }
            }
            SetExpr::SetOp { left, right, .. } => {
                self.set_expr(left);
                self.set_expr(right);
            }
            SetExpr::Nested(q) => self.query(q),
            SetExpr::Values(..) => {}
        }
    }

    fn table(&mut self, t: &TableRef) {
        match t {
            TableRef::Join {
                left,
                right,
                constraint,
                ..
            } => {
                self.table(left);
                self.table(right);
                if let JoinConstraint::On(e) = constraint {
                    self.expr(e);
                }
            }
            TableRef::Subquery { query, .. } => self.query(query),
            TableRef::Nested(i, _) => self.table(i),
            _ => {}
        }
    }

    /// The declared type of a column expression, when it resolved.
    fn type_of(&self, e: &Expr) -> Option<(String, String)> {
        let Expr::Column(n) = e else { return None };
        let ci = *self.by_span.get(&n.span)?;
        match self.a.columns[ci].res {
            ColumnRes::Source {
                scope,
                source,
                column,
            } => {
                let c = self.a.scopes[scope].sources[source].columns.get(column)?;
                if c.ty.is_empty() {
                    None
                } else {
                    Some((c.name.clone(), c.ty.clone()))
                }
            }
            _ => None,
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Binary {
                left,
                op,
                right,
                span,
            } => {
                // `x = NULL` is never true.
                if matches!(op.as_str(), "=" | "==" | "<>" | "!=")
                    && (matches!(**right, Expr::Literal(Literal::Null, _))
                        || matches!(**left, Expr::Literal(Literal::Null, _)))
                {
                    let (null_side, other) = if matches!(**right, Expr::Literal(Literal::Null, _)) {
                        (right, left)
                    } else {
                        (left, right)
                    };
                    let negated = op != "=" && op != "==";
                    let fix_span = if std::ptr::eq(&**null_side, &**right) {
                        Span::new(other.span().end, null_side.span().end)
                    } else {
                        Span::new(null_side.span().start, other.span().start)
                    };
                    let new_text = if std::ptr::eq(&**null_side, &**right) {
                        if negated { " IS NOT NULL" } else { " IS NULL" }.to_string()
                    } else {
                        let o = other.span().text(self.text);
                        let _ = o;
                        String::new()
                    };
                    let fixes = if std::ptr::eq(&**null_side, &**right) {
                        vec![QuickFix {
                            title: format!("Change to {}", new_text.trim()),
                            edits: vec![TextEdit {
                                span: fix_span,
                                new_text,
                            }],
                        }]
                    } else {
                        vec![]
                    };
                    self.out.push(Diagnostic {
                        span: *span,
                        severity: Severity::Warning,
                        code: "null-comparison",
                        message: format!(
                            "A comparison with NULL is never true: use {}",
                            if negated { "IS NOT NULL" } else { "IS NULL" }
                        ),
                        fixes,
                    });
                }
                // A number against a text column, text against a number column.
                if matches!(op.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=")
                    && let Some((name, ty)) = self.type_of(left)
                {
                    let kind = ccl::db::schema::kind_of_type(&ty);
                    match &**right {
                        Expr::Literal(Literal::String(s), lspan)
                            if kind.is_numeric()
                                && s.trim().parse::<f64>().is_err()
                                && !s.is_empty() =>
                        {
                            self.out.push(Diagnostic {
                                span: *lspan,
                                severity: Severity::Info,
                                code: "type-mismatch",
                                message: format!("'{name}' is {ty}, compared with the text '{s}'"),
                                fixes: vec![],
                            });
                        }
                        Expr::Literal(Literal::Number(n), lspan)
                            if kind == ccl::db::FieldKind::Text =>
                        {
                            self.out.push(Diagnostic {
                                span: *lspan,
                                severity: Severity::Info,
                                code: "type-mismatch",
                                message: format!("'{name}' is {ty}, compared with the number {n}"),
                                fixes: vec![QuickFix {
                                    title: format!("Quote as '{n}'"),
                                    edits: vec![TextEdit {
                                        span: *lspan,
                                        new_text: format!("'{n}'"),
                                    }],
                                }],
                            });
                        }
                        _ => {}
                    }
                }
                // Two columns of unlike types: one side is converted (and an index on it may not be used).
                if matches!(op.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=")
                    && let (Some((ln, lt)), Some((rn, rt))) =
                        (self.type_of(left), self.type_of(right))
                {
                    let (lk, rk) = (
                        ccl::db::schema::kind_of_type(&lt),
                        ccl::db::schema::kind_of_type(&rt),
                    );
                    let (lt_t, rt_t) = (is_temporal(&lt), is_temporal(&rt));
                    if (lk.is_numeric() && rk == ccl::db::FieldKind::Text && !rt_t)
                        || (rk.is_numeric() && lk == ccl::db::FieldKind::Text && !lt_t)
                        || (lt_t != rt_t && (lk.is_numeric() || rk.is_numeric()))
                    {
                        self.out.push(Diagnostic { span: *span, severity: Severity::Info, code: "implicit-conversion", message: format!("'{ln}' ({lt}) is compared with '{rn}' ({rt}): one side is converted, and an index on it may not be used"), fixes: vec![] });
                    }
                }
                // A date or time column against a number.
                if matches!(op.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=")
                    && let Some((name, ty)) = self.type_of(left)
                    && is_temporal(&ty)
                    && let Expr::Literal(Literal::Number(n), lspan) = &**right
                {
                    self.out.push(Diagnostic { span: *lspan, severity: Severity::Info, code: "implicit-conversion", message: format!("'{name}' is {ty}, compared with the number {n}: the number is converted"), fixes: vec![] });
                }
                self.expr(left);
                self.expr(right);
            }
            Expr::Unary { expr, .. }
            | Expr::Cast { expr, .. }
            | Expr::IsNull { expr, .. }
            | Expr::Nested(expr, _) => self.expr(expr),
            Expr::Function { args, extra, .. } => {
                for a in args.iter().chain(extra) {
                    self.expr(a);
                }
            }
            Expr::Case {
                operand,
                whens,
                else_,
                ..
            } => {
                if let Some(o) = operand {
                    self.expr(o);
                }
                for (c, r) in whens {
                    self.expr(c);
                    self.expr(r);
                }
                if let Some(x) = else_ {
                    self.expr(x);
                }
            }
            Expr::Subquery(q, _) | Expr::Exists(q, _) => self.query(q),
            Expr::InList { expr, list, .. } => {
                self.expr(expr);
                for x in list {
                    self.expr(x);
                }
            }
            Expr::InSubquery { expr, query, .. } => {
                self.expr(expr);
                self.query(query);
            }
            Expr::Between {
                expr, low, high, ..
            } => {
                self.expr(expr);
                self.expr(low);
                self.expr(high);
            }
            Expr::Tuple(items, _) => {
                for x in items {
                    self.expr(x);
                }
            }
            _ => {
                let _ = self.cat;
            }
        }
    }
}

// ---- aggregates --------------------------------------------------------------------------

fn is_aggregate_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "count"
            | "sum"
            | "avg"
            | "min"
            | "max"
            | "total"
            | "group_concat"
            | "string_agg"
            | "array_agg"
            | "json_agg"
            | "jsonb_agg"
            | "json_group_array"
            | "json_group_object"
            | "listagg"
            | "every"
            | "bool_and"
            | "bool_or"
            | "bit_and"
            | "bit_or"
            | "stddev"
            | "stddev_pop"
            | "stddev_samp"
            | "variance"
            | "var_pop"
            | "var_samp"
            | "median"
            | "mode"
            | "any_value"
            | "approx_count_distinct"
            | "corr"
            | "covar_pop"
            | "covar_samp"
            | "first"
            | "last"
            | "list"
            | "arg_min"
            | "arg_max"
    )
}

/// The span of the first aggregate call in `e` (windowed calls and subqueries are not looked into).
fn first_aggregate(e: &Expr) -> Option<Span> {
    match e {
        Expr::Function {
            name,
            args,
            extra,
            over,
            span,
            ..
        } => {
            if !over && name.last().is_some_and(|n| is_aggregate_name(&n.name)) {
                return Some(*span);
            }
            if *over {
                return None;
            }
            args.iter().chain(extra).find_map(first_aggregate)
        }
        Expr::Unary { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::IsNull { expr, .. }
        | Expr::Nested(expr, _) => first_aggregate(expr),
        Expr::Binary { left, right, .. } => {
            first_aggregate(left).or_else(|| first_aggregate(right))
        }
        Expr::Case {
            operand,
            whens,
            else_,
            ..
        } => operand
            .iter()
            .map(|b| &**b)
            .chain(whens.iter().flat_map(|(c, r)| [c, r]))
            .chain(else_.iter().map(|b| &**b))
            .find_map(first_aggregate),
        Expr::InList { expr, list, .. } => {
            first_aggregate(expr).or_else(|| list.iter().find_map(first_aggregate))
        }
        Expr::Between {
            expr, low, high, ..
        } => first_aggregate(expr)
            .or_else(|| first_aggregate(low))
            .or_else(|| first_aggregate(high)),
        Expr::Tuple(items, _) => items.iter().find_map(first_aggregate),
        _ => None,
    }
}

/// The column references of `e` outside aggregate calls, windowed calls and subqueries.
fn bare_columns<'e>(e: &'e Expr, out: &mut Vec<&'e ObjectName>) {
    match e {
        Expr::Column(n) => out.push(n),
        Expr::Function {
            name,
            args,
            extra,
            over,
            ..
        } => {
            if *over || name.last().is_some_and(|n| is_aggregate_name(&n.name)) {
                return;
            }
            for a in args.iter().chain(extra) {
                bare_columns(a, out);
            }
        }
        Expr::Unary { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::IsNull { expr, .. }
        | Expr::Nested(expr, _) => bare_columns(expr, out),
        Expr::Binary { left, right, .. } => {
            bare_columns(left, out);
            bare_columns(right, out);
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
                bare_columns(x, out);
            }
        }
        Expr::InList { expr, list, .. } => {
            bare_columns(expr, out);
            for x in list {
                bare_columns(x, out);
            }
        }
        Expr::Between {
            expr, low, high, ..
        } => {
            bare_columns(expr, out);
            bare_columns(low, out);
            bare_columns(high, out);
        }
        Expr::Tuple(items, _) => {
            for x in items {
                bare_columns(x, out);
            }
        }
        _ => {}
    }
}

// ---- suggestions -------------------------------------------------------------------------

/// Up to `n` of `candidates` close to `name`: a small edit distance, or one holding the other.
fn suggestions(name: &str, candidates: &[String], n: usize) -> Vec<String> {
    let l = name.to_lowercase();
    let max = (l.chars().count() / 3).clamp(1, 3);
    let mut scored: Vec<(usize, &String)> = candidates
        .iter()
        .filter(|c| !c.eq_ignore_ascii_case(name))
        .filter_map(|c| {
            let cl = c.to_lowercase();
            let d = distance(&l, &cl);
            let near = d <= max || (l.len() >= 3 && (cl.starts_with(&l) || l.starts_with(&cl)));
            near.then_some((if d <= max { d } else { max + 1 }, c))
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)));
    scored.dedup_by(|a, b| a.1 == b.1);
    scored.into_iter().take(n).map(|(_, c)| c.clone()).collect()
}

/// The Levenshtein distance (a transposition counts as one edit).
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev2: Vec<usize> = Vec::new();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cur[j] = cur[j].min(prev2[j - 2] + 1);
            }
        }
        prev2 = prev;
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::super::dialect::Dialect;
    use super::super::resolve::testing::shop;
    use super::*;

    fn run(sql: &str) -> Vec<Diagnostic> {
        let schema = shop();
        let cat = Catalog::new(&schema, Dialect::Generic);
        inspect(sql, &cat)
    }

    fn codes(d: &[Diagnostic]) -> Vec<&'static str> {
        d.iter().map(|d| d.code).collect()
    }

    /// Applies the first fix of the diagnostic with `code`.
    fn fixed(sql: &str, code: &str) -> String {
        let d = run(sql);
        let diag = d
            .iter()
            .find(|d| d.code == code)
            .unwrap_or_else(|| panic!("no {code} in {:?}", codes(&d)));
        apply_edits(sql, &diag.fixes[0].edits)
    }

    #[test]
    fn a_correct_script_has_no_findings() {
        let d = run(
            "SELECT c.name, count(o.id) AS n FROM customers c LEFT JOIN orders o ON o.customer_id = c.id WHERE c.email LIKE '%@x.com' GROUP BY c.name ORDER BY n DESC;\nINSERT INTO products (id, title, price) VALUES (1, 'a', 2.5);\nUPDATE orders SET total = 0 WHERE id = 1;\nDELETE FROM orders WHERE id = 2",
        );
        assert!(d.is_empty(), "{d:?}");
    }

    #[test]
    fn syntax_errors_are_errors_with_a_range() {
        let d = run("SELECT * FROM customers WHERE");
        assert_eq!(codes(&d), ["syntax"]);
        assert!(d[0].message.starts_with("Expected an expression"));
        assert!(d[0].span.end <= "SELECT * FROM customers WHERE".len() && !d[0].span.is_empty());
        let d = run("SELECT 'oops FROM customers");
        assert!(codes(&d).contains(&"unterminated"));
    }

    #[test]
    fn unknown_tables_get_suggestions() {
        let sql = "SELECT * FROM custmers";
        let d = run(sql);
        assert_eq!(codes(&d), ["unknown-table"]);
        assert_eq!(d[0].span.text(sql), "custmers");
        assert_eq!(fixed(sql, "unknown-table"), "SELECT * FROM customers");
        // A table of the script is known after its CREATE.
        assert!(run("CREATE TABLE t (a int); SELECT a FROM t").is_empty());
        // No schema, no complaints about names.
        let empty = Schema::default();
        let cat = Catalog::new(&empty, Dialect::Generic);
        assert!(inspect("SELECT x FROM nowhere", &cat).is_empty());
    }

    use ccl::db::schema::Schema;

    #[test]
    fn unknown_columns_and_qualifiers() {
        let sql = "SELECT c.nme FROM customers c";
        let d = run(sql);
        assert_eq!(codes(&d), ["unknown-column"]);
        assert_eq!(d[0].message, "Column 'nme' not found in 'c'");
        assert_eq!(
            fixed(sql, "unknown-column"),
            "SELECT c.name FROM customers c"
        );
        let sql = "SELECT customers.name FROM customers c";
        let d = run(sql);
        assert_eq!(codes(&d), ["unknown-qualifier"]);
        assert!(d[0].message.contains("aliased as 'c'"));
        assert_eq!(
            fixed(sql, "unknown-qualifier"),
            "SELECT c.name FROM customers c"
        );
        let d = run("SELECT zzz FROM customers");
        assert_eq!(d[0].message, "Unknown column 'zzz'");
    }

    #[test]
    fn ambiguous_columns_offer_each_alias() {
        let sql = "SELECT id FROM customers c JOIN orders o ON o.customer_id = c.id";
        let d = run(sql);
        assert_eq!(codes(&d), ["ambiguous-column"]);
        assert_eq!(d[0].fixes.len(), 2);
        assert_eq!(
            apply_edits(sql, &d[0].fixes[0].edits),
            "SELECT c.id FROM customers c JOIN orders o ON o.customer_id = c.id"
        );
        // A USING join merges the column.
        assert!(
            run("SELECT customer_id FROM orders o JOIN order_items i USING (customer_id)")
                .iter()
                .all(|d| d.code != "ambiguous-column")
        );
    }

    #[test]
    fn a_join_without_a_condition_is_found_and_fixed_from_the_foreign_key() {
        let sql = "SELECT * FROM customers c JOIN orders o";
        let d = run(sql);
        assert_eq!(codes(&d), ["join-without-condition"]);
        assert_eq!(
            fixed(sql, "join-without-condition"),
            "SELECT * FROM customers c JOIN orders o ON o.customer_id = c.id"
        );
        assert!(run("SELECT * FROM customers CROSS JOIN orders").is_empty());
    }

    #[test]
    fn update_and_delete_without_where() {
        let d = run("UPDATE orders SET total = 0");
        assert_eq!(codes(&d), ["missing-where"]);
        assert_eq!(
            fixed("UPDATE orders SET total = 0", "missing-where"),
            "UPDATE orders SET total = 0 WHERE id = ?"
        );
        assert_eq!(codes(&run("DELETE FROM orders")), ["missing-where"]);
        assert!(run("DELETE FROM orders WHERE id = 1").is_empty());
    }

    #[test]
    fn select_star_in_a_view_is_a_hint_with_an_expansion() {
        let sql = "CREATE VIEW v AS SELECT * FROM customers";
        let d = run(sql);
        assert_eq!(codes(&d), ["select-star-in-view"]);
        assert_eq!(d[0].severity, Severity::Info);
        assert_eq!(
            fixed(sql, "select-star-in-view"),
            "CREATE VIEW v AS SELECT id, name, email FROM customers"
        );
        assert!(run("SELECT * FROM customers").is_empty());
    }

    #[test]
    fn wildcards_expand_on_request() {
        let schema = shop();
        let cat = Catalog::new(&schema, Dialect::Generic);
        let sql = "SELECT * FROM customers c JOIN orders o ON o.customer_id = c.id";
        let f = expand_wildcard(sql, 8, &cat).unwrap();
        assert_eq!(
            apply_edits(sql, &f.edits),
            "SELECT c.id, c.name, c.email, o.id, o.customer_id, o.total, o.created FROM customers c JOIN orders o ON o.customer_id = c.id"
        );
        let sql = "SELECT o.* FROM customers c JOIN orders o ON o.customer_id = c.id";
        let f = expand_wildcard(sql, 10, &cat).unwrap();
        assert!(
            apply_edits(sql, &f.edits)
                .starts_with("SELECT o.id, o.customer_id, o.total, o.created FROM")
        );
        assert!(expand_wildcard("SELECT * FROM read_csv('x') t", 8, &cat).is_none());
    }

    #[test]
    fn unused_ctes_can_be_removed() {
        let sql = "WITH a AS (SELECT 1), b AS (SELECT 2) SELECT * FROM a";
        let d = run(sql);
        assert_eq!(codes(&d), ["unused-cte"]);
        assert_eq!(
            fixed(sql, "unused-cte"),
            "WITH a AS (SELECT 1) SELECT * FROM a"
        );
        let sql = "WITH a AS (SELECT 1), b AS (SELECT 2) SELECT * FROM b";
        assert_eq!(
            fixed(sql, "unused-cte"),
            "WITH b AS (SELECT 2) SELECT * FROM b"
        );
        let sql = "WITH a AS (SELECT 1) SELECT 2";
        assert_eq!(fixed(sql, "unused-cte"), "SELECT 2");
    }

    #[test]
    fn null_comparisons_and_type_mismatches() {
        let sql = "SELECT * FROM customers WHERE email = NULL";
        let d = run(sql);
        assert_eq!(codes(&d), ["null-comparison"]);
        assert_eq!(
            fixed(sql, "null-comparison"),
            "SELECT * FROM customers WHERE email IS NULL"
        );
        assert_eq!(
            fixed(
                "SELECT * FROM customers WHERE email <> NULL",
                "null-comparison"
            ),
            "SELECT * FROM customers WHERE email IS NOT NULL"
        );
        let d = run("SELECT * FROM orders WHERE total = 'abc'");
        assert_eq!(codes(&d), ["type-mismatch"]);
        assert_eq!(d[0].severity, Severity::Info);
        assert_eq!(
            fixed("SELECT * FROM customers WHERE name = 5", "type-mismatch"),
            "SELECT * FROM customers WHERE name = '5'"
        );
        // A numeric string against a numeric column is fine.
        assert!(run("SELECT * FROM orders WHERE total = '5'").is_empty());
    }

    #[test]
    fn insert_value_counts_and_duplicate_aliases() {
        let d = run("INSERT INTO orders (customer_id, total) VALUES (1, 2, 3)");
        assert_eq!(codes(&d), ["value-count"]);
        let d = run("SELECT * FROM customers c JOIN orders c ON true");
        assert!(codes(&d).contains(&"duplicate-alias"));
    }

    #[test]
    fn suggestions_rank_by_distance() {
        let c: Vec<String> = ["customers", "orders", "order_items", "products"]
            .map(String::from)
            .to_vec();
        assert_eq!(suggestions("custmers", &c, 3), ["customers"]);
        assert_eq!(suggestions("ordrs", &c, 3)[0], "orders");
        assert!(suggestions("zebra", &c, 3).is_empty());
        assert_eq!(distance("ab", "ba"), 1);
    }

    #[test]
    fn a_big_script_inspects_fast() {
        // SQL-40: the time for 4N statements stays near 4x the time for N (no machine speed).
        let schema = shop();
        let cat = Catalog::new(&schema, Dialect::Generic);
        let run = |n: usize| {
            let mut sql = String::new();
            for i in 0..n {
                sql.push_str(&format!("SELECT c.name, o.total FROM customers c JOIN orders o ON o.customer_id = c.id WHERE o.id = {i};\n"));
            }
            let t = std::time::Instant::now();
            let d = inspect(&sql, &cat);
            assert!(d.is_empty(), "{:?}", &d[..d.len().min(3)]);
            t.elapsed()
        };
        crate::sqltools::support_sql::assert_scales_linearly(run);
    }
}
