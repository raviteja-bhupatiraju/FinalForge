//! Go to definition, find usages and rename for tables, columns, table aliases and common table
//! expressions.  Aliases and CTEs belong to one statement; tables and columns are found by name
//! in the whole script.

use super::ast::{AlterAction, Script, Span, Statement};
use super::inspect::TextEdit;
use super::parser::parse_script;
use super::resolve::{Analysis, Catalog, ColumnRes, SourceKind, TableRes, analyze_script};

/// What a name in the text stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum Symbol {
    /// A table or view (its own name, lower case).
    Table(String),
    /// A column of a table (both lower case).
    Column { table: String, name: String },
    /// A table alias of one statement: its scope and source.
    Alias { scope: usize, source: usize },
    /// A common table expression of one statement (index into the analysis' CTEs).
    Cte(usize),
}

/// Where a symbol is defined.
#[derive(Clone, Debug, PartialEq)]
pub enum Definition {
    /// In the text (an alias, a CTE).
    InText(Span),
    /// A table of the database.
    Table(String),
    /// A column of a table of the database.
    Column { table: String, name: String },
}

/// The symbol under `offset` in the analyzed statement.
pub fn symbol_at(a: &Analysis, cat: &Catalog<'_>, offset: usize) -> Option<Symbol> {
    for c in &a.columns {
        if c.name.is_empty() {
            continue;
        }
        if c.name_span.touches(offset) && c.name != "*" {
            if let ColumnRes::Source {
                scope,
                source,
                column,
            } = c.res
                && let SourceKind::Table(k) = a.scopes[scope].sources[source].kind
            {
                let t = a.table(cat, k);
                let name = t
                    .columns
                    .get(column)
                    .map_or(c.name.clone(), |x| x.name.clone());
                return Some(Symbol::Column {
                    table: t.name.to_lowercase(),
                    name: name.to_lowercase(),
                });
            }
            return None;
        }
        if let Some(q) = c.qualifier_span
            && q.touches(offset)
        {
            return match c.res {
                ColumnRes::Source { scope, source, .. } | ColumnRes::Wildcard { scope, source } => {
                    qualifier_symbol(a, cat, scope, source)
                }
                _ => None,
            };
        }
    }
    for t in &a.tables {
        if t.name_span.touches(offset) {
            return Some(match t.res {
                TableRes::Cte(i) => Symbol::Cte(i),
                _ => Symbol::Table(t.name.to_lowercase()),
            });
        }
    }
    for (si, sc) in a.scopes.iter().enumerate() {
        for (i, s) in sc.sources.iter().enumerate() {
            if s.alias_span.is_some_and(|sp| sp.touches(offset)) {
                return Some(Symbol::Alias {
                    scope: si,
                    source: i,
                });
            }
        }
    }
    a.ctes
        .iter()
        .position(|c| c.name_span.touches(offset))
        .map(Symbol::Cte)
}

fn qualifier_symbol(
    a: &Analysis,
    cat: &Catalog<'_>,
    scope: usize,
    source: usize,
) -> Option<Symbol> {
    let s = &a.scopes[scope].sources[source];
    if s.alias_span.is_some() {
        return Some(Symbol::Alias { scope, source });
    }
    match s.kind {
        SourceKind::Table(k) => Some(Symbol::Table(a.table(cat, k).name.to_lowercase())),
        SourceKind::Cte(i) => Some(Symbol::Cte(i)),
        _ => None,
    }
}

/// Every place `sym` is written in the analyzed statement (the definition included).
pub fn occurrences(a: &Analysis, cat: &Catalog<'_>, sym: &Symbol) -> Vec<Span> {
    let mut out = Vec::new();
    match sym {
        Symbol::Table(name) => {
            for t in &a.tables {
                if t.name.to_lowercase() == *name && !matches!(t.res, TableRes::Cte(_)) {
                    out.push(t.name_span);
                }
            }
            // `customers.name` where the table has no alias.
            for c in &a.columns {
                if let (Some(q), Some(qs)) = (&c.qualifier, c.qualifier_span)
                    && q.to_lowercase() == *name
                    && let ColumnRes::Source { scope, source, .. }
                    | ColumnRes::Wildcard { scope, source } = c.res
                {
                    let s = &a.scopes[scope].sources[source];
                    if s.alias_span.is_none() && matches!(s.kind, SourceKind::Table(_)) {
                        out.push(qs);
                    }
                }
            }
        }
        Symbol::Column { table, name } => {
            for c in &a.columns {
                if c.name == "*" || c.name.is_empty() {
                    continue;
                }
                if let ColumnRes::Source { scope, source, .. } = c.res
                    && let SourceKind::Table(k) = a.scopes[scope].sources[source].kind
                    && a.table(cat, k).name.to_lowercase() == *table
                    && c.name.to_lowercase() == *name
                {
                    out.push(c.name_span);
                }
            }
        }
        Symbol::Alias { scope, source } => {
            if let Some(sc) = a.scopes.get(*scope)
                && let Some(s) = sc.sources.get(*source)
                && let Some(sp) = s.alias_span
            {
                out.push(sp);
            }
            for c in &a.columns {
                if let Some(q) = c.qualifier_span
                    && let ColumnRes::Source {
                        scope: s,
                        source: i,
                        ..
                    }
                    | ColumnRes::Wildcard {
                        scope: s,
                        source: i,
                    } = c.res
                    && s == *scope
                    && i == *source
                {
                    out.push(q);
                }
            }
        }
        Symbol::Cte(i) => {
            if let Some(c) = a.ctes.get(*i) {
                out.push(c.name_span);
            }
            for t in &a.tables {
                if t.res == TableRes::Cte(*i) {
                    out.push(t.name_span);
                }
            }
            for c in &a.columns {
                if let (
                    Some(qs),
                    ColumnRes::Source { scope, source, .. } | ColumnRes::Wildcard { scope, source },
                ) = (c.qualifier_span, &c.res)
                    && let SourceKind::Cte(ci) = a.scopes[*scope].sources[*source].kind
                    && ci == *i
                    && a.scopes[*scope].sources[*source].alias_span.is_none()
                {
                    out.push(qs);
                }
            }
        }
    }
    out.sort_by_key(|s| s.start);
    out.dedup();
    out
}

/// Where `sym` is defined.
pub fn definition(a: &Analysis, sym: &Symbol) -> Option<Definition> {
    match sym {
        Symbol::Table(n) => Some(Definition::Table(n.clone())),
        Symbol::Column { table, name } => Some(Definition::Column {
            table: table.clone(),
            name: name.clone(),
        }),
        Symbol::Alias { scope, source } => a
            .scopes
            .get(*scope)?
            .sources
            .get(*source)?
            .alias_span
            .map(Definition::InText),
        Symbol::Cte(i) => a.ctes.get(*i).map(|c| Definition::InText(c.name_span)),
    }
}

/// The symbol at `offset` of a script, its definition and every occurrence in the script.
#[derive(Clone, Debug, PartialEq)]
pub struct Usages {
    pub symbol: Symbol,
    /// The name as written at the caret.
    pub name: String,
    pub definition: Option<Definition>,
    pub occurrences: Vec<Span>,
}

pub fn find_usages(text: &str, cat: &Catalog<'_>, offset: usize) -> Option<Usages> {
    let script = parse_script(text, cat.dialect());
    let analyses = analyze_script(cat, &script);
    let idx = script
        .statements
        .iter()
        .position(|s| s.span.touches(offset))?;
    let a = &analyses[idx];
    let symbol = symbol_at(a, cat, offset).or_else(|| ddl_symbol_at(&script, offset))?;
    let name = word_at(text, offset);
    let occurrences = match &symbol {
        Symbol::Table(_) | Symbol::Column { .. } => {
            let mut v: Vec<Span> = analyses
                .iter()
                .flat_map(|a| self::occurrences(a, cat, &symbol))
                .collect();
            // The column's own definition in a CREATE TABLE / ALTER TABLE ... ADD COLUMN of the script.
            if let Symbol::Column { table, name } = &symbol {
                v.extend(ddl_column_names(&script, table, name));
            }
            v.sort_by_key(|s| s.start);
            v.dedup();
            v
        }
        _ => occurrences(a, cat, &symbol),
    };
    Some(Usages {
        definition: definition(a, &symbol),
        symbol,
        name,
        occurrences,
    })
}

/// A column name at its definition (`CREATE TABLE t (name ...)`, `ADD COLUMN name`).
fn ddl_symbol_at(script: &Script, offset: usize) -> Option<Symbol> {
    for st in &script.statements {
        match &st.stmt {
            Statement::CreateTable(ct) => {
                if let Some(c) = ct.columns.iter().find(|c| c.name.span.touches(offset)) {
                    return Some(Symbol::Column {
                        table: ct.name.last()?.name.to_lowercase(),
                        name: c.name.name.to_lowercase(),
                    });
                }
            }
            Statement::AlterTable(at) => {
                for a in &at.actions {
                    if let AlterAction::AddColumn(def) | AlterAction::ChangeColumn { def, .. } = a
                        && def.name.span.touches(offset)
                    {
                        return Some(Symbol::Column {
                            table: at.name.last()?.name.to_lowercase(),
                            name: def.name.name.to_lowercase(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The names of column `name` of `table` where the script defines it: `CREATE TABLE t (name ...)`
/// and `ALTER TABLE t ADD COLUMN name ...`.
fn ddl_column_names(script: &Script, table: &str, name: &str) -> Vec<Span> {
    let mut out = Vec::new();
    for st in &script.statements {
        match &st.stmt {
            Statement::CreateTable(ct)
                if ct
                    .name
                    .last()
                    .is_some_and(|n| n.name.eq_ignore_ascii_case(table)) =>
            {
                out.extend(
                    ct.columns
                        .iter()
                        .filter(|c| c.name.name.eq_ignore_ascii_case(name))
                        .map(|c| c.name.span),
                );
            }
            Statement::AlterTable(at)
                if at
                    .name
                    .last()
                    .is_some_and(|n| n.name.eq_ignore_ascii_case(table)) =>
            {
                for a in &at.actions {
                    match a {
                        AlterAction::AddColumn(def) if def.name.name.eq_ignore_ascii_case(name) => {
                            out.push(def.name.span)
                        }
                        AlterAction::ChangeColumn { def, .. }
                            if def.name.name.eq_ignore_ascii_case(name) =>
                        {
                            out.push(def.name.span)
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn word_at(text: &str, offset: usize) -> String {
    let b = text.as_bytes();
    let is = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    let mut s = offset.min(b.len());
    let mut e = s;
    while s > 0 && is(b[s - 1]) {
        s -= 1;
    }
    while e < b.len() && is(b[e]) {
        e += 1;
    }
    text.get(s..e).unwrap_or("").to_string()
}

/// The span and current name of the symbol at `offset`, when it can be renamed.
pub fn prepare_rename(text: &str, cat: &Catalog<'_>, offset: usize) -> Option<(Span, String)> {
    let u = find_usages(text, cat, offset)?;
    let sp = u.occurrences.iter().find(|s| s.touches(offset))?;
    Some((
        *sp,
        sp.text(text)
            .trim_matches(|c| c == '"' || c == '`' || c == '[' || c == ']')
            .to_string(),
    ))
}

/// The edits renaming the symbol at `offset` to `new_name`.  Renaming a table or column renames its
/// writings in this script only (the database is not changed).
pub fn rename(
    text: &str,
    cat: &Catalog<'_>,
    offset: usize,
    new_name: &str,
) -> Result<Vec<TextEdit>, String> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err("The new name is empty".into());
    }
    let u = find_usages(text, cat, offset).ok_or_else(|| "Nothing to rename here".to_string())?;
    if matches!(u.symbol, Symbol::Alias { .. } | Symbol::Cte(_)) {
        // The new name must not clash with another alias or CTE of the statement.
        let script = parse_script(text, cat.dialect());
        let analyses = analyze_script(cat, &script);
        if let Some(idx) = script
            .statements
            .iter()
            .position(|s| s.span.touches(offset))
        {
            let a = &analyses[idx];
            let clash = a
                .scopes
                .iter()
                .flat_map(|s| s.sources.iter())
                .any(|s| s.alias.eq_ignore_ascii_case(new_name))
                || a.ctes.iter().any(|c| c.name.eq_ignore_ascii_case(new_name));
            if clash {
                return Err(format!("'{new_name}' is already used in this statement"));
            }
        }
    }
    let written = cat.dialect().quote_ident(new_name, false);
    Ok(u.occurrences
        .iter()
        .map(|sp| TextEdit {
            span: *sp,
            new_text: written.clone(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::super::dialect::Dialect;
    use super::super::inspect::apply_edits;
    use super::super::resolve::testing::shop;
    use super::*;

    fn cat_run<R>(f: impl FnOnce(&Catalog<'_>) -> R) -> R {
        let schema = shop();
        let cat = Catalog::new(&schema, Dialect::Generic);
        f(&cat)
    }

    fn texts(text: &str, spans: &[Span]) -> Vec<String> {
        spans
            .iter()
            .map(|s| format!("{}@{}", s.text(text), s.start))
            .collect()
    }

    #[test]
    fn an_alias_is_found_everywhere_in_its_statement() {
        let sql = "SELECT o.total, o.* FROM orders o JOIN customers c ON c.id = o.customer_id WHERE o.total > 1;\nSELECT o.id FROM orders o";
        cat_run(|cat| {
            let at = sql.find("o.total").unwrap();
            let u = find_usages(sql, cat, at).unwrap();
            assert!(matches!(u.symbol, Symbol::Alias { .. }));
            assert_eq!(u.occurrences.len(), 5, "{:?}", texts(sql, &u.occurrences));
            assert!(
                u.occurrences
                    .iter()
                    .all(|s| s.text(sql) == "o" && s.end < sql.find(';').unwrap())
            );
            let def = u.definition.unwrap();
            assert!(
                matches!(def, Definition::InText(s) if s.text(sql) == "o" && s.start == sql.find("orders o").unwrap() + 7)
            );
            // From the definition too.
            let at_def = sql.find("orders o").unwrap() + 7;
            assert_eq!(find_usages(sql, cat, at_def).unwrap().occurrences.len(), 5);
        });
    }

    #[test]
    fn rename_an_alias() {
        let sql = "SELECT o.total FROM orders o WHERE o.id = 1";
        cat_run(|cat| {
            let edits = rename(sql, cat, sql.find("o.total").unwrap(), "ord").unwrap();
            assert_eq!(
                apply_edits(sql, &edits),
                "SELECT ord.total FROM orders ord WHERE ord.id = 1"
            );
            assert!(rename(sql, cat, 7, "").is_err());
            let sql2 = "SELECT o.total FROM orders o JOIN customers c ON true";
            assert!(
                rename(sql2, cat, 7, "c")
                    .unwrap_err()
                    .contains("already used")
            );
        });
    }

    #[test]
    fn a_column_is_found_across_statements_and_through_aliases() {
        let sql = "SELECT total FROM orders;\nSELECT o.total FROM orders o WHERE o.total > 1;\nUPDATE orders SET total = 0 WHERE id = 1;\nINSERT INTO orders (total) VALUES (1);\nSELECT total FROM big_orders";
        cat_run(|cat| {
            let u = find_usages(sql, cat, 7).unwrap();
            assert_eq!(
                u.symbol,
                Symbol::Column {
                    table: "orders".into(),
                    name: "total".into()
                }
            );
            // big_orders has a column of the same name: another table's column.
            assert_eq!(u.occurrences.len(), 5, "{:?}", texts(sql, &u.occurrences));
            let edits = rename(sql, cat, 7, "amount").unwrap();
            let out = apply_edits(sql, &edits);
            assert!(
                out.contains("SELECT amount FROM orders;")
                    && out.contains("INSERT INTO orders (amount)")
                    && out.ends_with("SELECT total FROM big_orders")
            );
        });
    }

    #[test]
    fn a_table_is_found_by_name_and_by_unaliased_qualifier() {
        let sql = "SELECT customers.name FROM customers;\nDELETE FROM customers WHERE id = 1;\nSELECT 1 FROM orders";
        cat_run(|cat| {
            let u = find_usages(sql, cat, sql.find("FROM customers").unwrap() + 6).unwrap();
            assert_eq!(u.symbol, Symbol::Table("customers".into()));
            assert_eq!(u.occurrences.len(), 3, "{:?}", texts(sql, &u.occurrences));
            let edits =
                rename(sql, cat, sql.find("FROM customers").unwrap() + 6, "clients").unwrap();
            assert_eq!(
                apply_edits(sql, &edits),
                "SELECT clients.name FROM clients;\nDELETE FROM clients WHERE id = 1;\nSELECT 1 FROM orders"
            );
        });
    }

    #[test]
    fn ctes_are_found_and_renamed() {
        let sql = "WITH big AS (SELECT * FROM orders) SELECT big.id FROM big JOIN big b2 ON b2.id = big.id";
        cat_run(|cat| {
            let u = find_usages(sql, cat, 6).unwrap();
            assert_eq!(u.symbol, Symbol::Cte(0));
            assert_eq!(u.occurrences.len(), 5, "{:?}", texts(sql, &u.occurrences));
            let edits = rename(sql, cat, 6, "large").unwrap();
            assert_eq!(
                apply_edits(sql, &edits),
                "WITH large AS (SELECT * FROM orders) SELECT large.id FROM large JOIN large b2 ON b2.id = large.id"
            );
        });
    }

    #[test]
    fn new_names_are_quoted_when_they_need_it() {
        let sql = "SELECT o.id FROM orders o";
        cat_run(|cat| {
            let edits = rename(sql, cat, 7, "my orders").unwrap();
            assert_eq!(
                apply_edits(sql, &edits),
                "SELECT \"my orders\".id FROM orders \"my orders\""
            );
        });
    }

    #[test]
    fn a_column_rename_reaches_the_definitions_of_the_script() {
        cat_run(|cat| {
            let sql = "CREATE TABLE notes (id integer, body text);\nALTER TABLE notes ADD COLUMN tag text;\nSELECT body, tag FROM notes WHERE body <> '';\nCREATE INDEX nb ON notes (body)";
            let off = sql.find("body, tag").unwrap();
            let edits = rename(sql, cat, off, "content").unwrap();
            let out = apply_edits(sql, &edits);
            assert_eq!(
                out,
                "CREATE TABLE notes (id integer, content text);\nALTER TABLE notes ADD COLUMN tag text;\nSELECT content, tag FROM notes WHERE content <> '';\nCREATE INDEX nb ON notes (content)"
            );
            let off = sql.find("tag text").unwrap();
            let out = apply_edits(sql, &rename(sql, cat, off, "label").unwrap());
            assert!(
                out.contains("ADD COLUMN label text") && out.contains("SELECT body, label FROM"),
                "{out}"
            );
        });
    }

    #[test]
    fn prepare_rename_gives_the_word_to_replace() {
        let sql = "SELECT \"total\" FROM orders";
        cat_run(|cat| {
            let (sp, name) = prepare_rename(sql, cat, 10).unwrap();
            assert_eq!((sp.text(sql), name.as_str()), ("\"total\"", "total"));
            assert!(prepare_rename(sql, cat, 0).is_none());
        });
    }
}
