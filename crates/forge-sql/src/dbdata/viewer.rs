//! Browsing a table: the statements for a page of rows with a filter and a sort, the count,
//! the distinct values of a column, the jump along a foreign key, and the figures of a
//! selection of cells.

use crate::sqlrun::result::{Cell, ColKind};
use crate::sqltools::dialect::Dialect;

use super::{hex_expr, literal, quote_name};

/// `sql` as a page of `limit` rows from row `offset`, in the way the dialect cuts one.
pub fn page_sql(d: Dialect, sql: &str, limit: usize, offset: usize) -> String {
    match d {
        // SQL Server refuses an `ORDER BY` inside a derived table: a statement with its own
        // order is paged where it stands (SQL-09).
        Dialect::Generic if split_trailing_order_by(sql, d).1.is_some() => {
            format!("{sql}\nOFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY")
        }
        Dialect::Generic => format!(
            "SELECT * FROM (\n{sql}\n) AS rs_page ORDER BY 1 OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY"
        ),
        // SQL-22: MariaDB ignores an `ORDER BY` inside a derived table that has no `LIMIT`, so a
        // statement with its own order is paged where it stands.
        Dialect::MySql if split_trailing_order_by(sql, d).1.is_some() => {
            format!("{sql}\nLIMIT {limit} OFFSET {offset}")
        }
        _ => format!("SELECT * FROM (\n{sql}\n) AS rs_page LIMIT {limit} OFFSET {offset}"),
    }
}

/// `sql` cut at its last `ORDER BY` outside parentheses: the text before it and the order list
/// after it (`None` without one).
pub fn split_trailing_order_by(sql: &str, d: Dialect) -> (&str, Option<&str>) {
    use crate::sqltools::lexer::{TokenKind, tokenize};
    let toks: Vec<_> = tokenize(sql, d)
        .into_iter()
        .filter(|t| !t.is_comment())
        .collect();
    let mut depth = 0i32;
    let mut found = None;
    for (i, t) in toks.iter().enumerate() {
        if t.is(sql, "(") {
            depth += 1;
        } else if t.is(sql, ")") {
            depth -= 1;
        } else if depth == 0
            && t.kind == TokenKind::Word
            && t.is_word(sql, "order")
            && toks.get(i + 1).is_some_and(|n| n.is_word(sql, "by"))
        {
            found = Some((t.start, toks[i + 1].end));
        }
    }
    match found {
        Some((s, e)) => (&sql[..s], Some(sql[e..].trim())),
        None => (sql, None),
    }
}

/// One column of a sort: its name, and whether it runs down.
pub type SortKey = (String, bool);

/// A table as the data viewer shows it.
#[derive(Clone, Debug)]
pub struct TableView {
    pub dialect: Dialect,
    /// As the explorer names it (`schema.table` or `table`), unquoted.
    pub table: String,
    /// Every column of the table, in the table's order.
    pub columns: Vec<String>,
    /// Columns that are not fetched (the primary key is fetched anyway: editing needs it).
    pub hidden: Vec<String>,
    pub key: Vec<String>,
    /// The `WHERE` expression, without the word.
    pub filter: String,
    pub order: Vec<SortKey>,
    pub page_size: usize,
    pub offset: usize,
    /// The columns whose type is binary: an export reads them as hex where the dialect can
    /// (`export_hex_columns`), since a result holds only their size (SQL-01).
    pub blob_columns: Vec<String>,
}

impl TableView {
    pub fn new(dialect: Dialect, table: &str, columns: Vec<String>, key: Vec<String>) -> TableView {
        TableView {
            dialect,
            table: table.to_string(),
            columns,
            hidden: Vec::new(),
            key,
            filter: String::new(),
            order: Vec::new(),
            page_size: 200,
            offset: 0,
            blob_columns: Vec::new(),
        }
    }

    fn q(&self, name: &str) -> String {
        self.dialect.quote_ident(name, false)
    }

    /// The columns that are fetched.
    pub fn fetched(&self) -> Vec<&String> {
        self.columns
            .iter()
            .filter(|c| {
                !self.hidden.iter().any(|h| h.eq_ignore_ascii_case(c))
                    || self.key.iter().any(|k| k.eq_ignore_ascii_case(c))
            })
            .collect()
    }

    fn select_list(&self) -> String {
        let cols = self.fetched();
        if self.hidden.is_empty() || self.columns.is_empty() || cols.is_empty() {
            return "*".into();
        }
        cols.iter()
            .map(|c| self.q(c))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn where_clause(&self) -> String {
        let f = self.filter.trim();
        if f.is_empty() {
            String::new()
        } else {
            format!("\nWHERE {f}")
        }
    }

    /// The statement for the page at `offset` (one row more than the page, to know whether
    /// there is a next one).
    pub fn select_sql(&self) -> String {
        let base = format!(
            "SELECT {} FROM {}{}{}",
            self.select_list(),
            quote_name(self.dialect, &self.table),
            self.where_clause(),
            self.order_clause()
        );
        match self.dialect {
            // A server pages with an order only.
            Dialect::Generic => {
                let order = if self.order.is_empty() && self.key.is_empty() {
                    "\nORDER BY 1"
                } else {
                    ""
                };
                format!(
                    "{base}{order}\nOFFSET {} ROWS FETCH NEXT {} ROWS ONLY",
                    self.offset,
                    self.page_size + 1
                )
            }
            _ => format!(
                "{base}\nLIMIT {} OFFSET {}",
                self.page_size + 1,
                self.offset
            ),
        }
    }

    /// The binary columns an export reads as hex digits (the cells then get a `0x` in front):
    /// pass them as `ExportOptions::hex_columns`.
    pub fn export_hex_columns(&self) -> Vec<String> {
        if hex_expr(self.dialect, "x").is_none() {
            return Vec::new();
        }
        self.fetched()
            .into_iter()
            .filter(|c| self.blob_columns.iter().any(|b| b.eq_ignore_ascii_case(c)))
            .cloned()
            .collect()
    }

    fn export_select_list(&self) -> String {
        let hex = self.export_hex_columns();
        if hex.is_empty() {
            return self.select_list();
        }
        self.fetched()
            .iter()
            .map(|c| {
                let q = self.q(c);
                if hex.iter().any(|h| h.eq_ignore_ascii_case(c)) {
                    match hex_expr(self.dialect, &q) {
                        Some(e) => format!("{e} AS {q}"),
                        None => q,
                    }
                } else {
                    q
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// SQL-10: what an export needs to page by keyset: the export statement without its
    /// `ORDER BY`, and the key column names.  Only for a table with a key whose columns `def`
    /// types as plain whole numbers, uuids or text, when no sort was asked for and the engine has
    /// row values.
    pub fn export_keyset(
        &self,
        def: &crate::sqltools::ddl::TableDef,
    ) -> Option<(String, Vec<String>)> {
        if self.key.is_empty()
            || !self.order.is_empty()
            || !matches!(
                self.dialect,
                Dialect::Postgres | Dialect::MySql | Dialect::Sqlite | Dialect::DuckDb
            )
        {
            return None;
        }
        let mut key = Vec::new();
        for k in &self.key {
            let c = def
                .columns
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(k))?;
            if !super::keyset_type(&c.data_type) {
                return None;
            }
            key.push(c.name.clone());
        }
        let base = format!(
            "SELECT {} FROM {}{}",
            self.export_select_list(),
            quote_name(self.dialect, &self.table),
            self.where_clause()
        );
        Some((base, key))
    }

    /// The `ORDER BY` of a page or an export: the sort, then the key columns the sort lacks, so
    /// that the rows come in one order however the pages are cut (SQL-10).
    fn order_clause(&self) -> String {
        let mut parts: Vec<String> = self
            .order
            .iter()
            .map(|(c, desc)| format!("{}{}", self.q(c), if *desc { " DESC" } else { "" }))
            .collect();
        for k in &self.key {
            if !self.order.iter().any(|(c, _)| c.eq_ignore_ascii_case(k)) {
                parts.push(self.q(k));
            }
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("\nORDER BY {}", parts.join(", "))
        }
    }

    /// The statement that reads every row the filter lets through, in the sort (for an export),
    /// ending in the key so that pages do not overlap.
    pub fn export_sql(&self) -> String {
        format!(
            "SELECT {} FROM {}{}{}",
            self.export_select_list(),
            quote_name(self.dialect, &self.table),
            self.where_clause(),
            self.order_clause()
        )
    }

    /// The statement that counts the rows the filter lets through.
    pub fn count_sql(&self) -> String {
        format!(
            "SELECT count(*) FROM {}{}",
            quote_name(self.dialect, &self.table),
            self.where_clause()
        )
    }

    /// The statement for the distinct values of `column` (with the filter on the other
    /// columns not applied: the point is to choose a value), at most `limit`.
    pub fn distinct_sql(&self, column: &str, limit: usize) -> String {
        let q = self.q(column);
        let t = quote_name(self.dialect, &self.table);
        match self.dialect {
            Dialect::Generic => format!(
                "SELECT DISTINCT {q} FROM {t} ORDER BY 1 OFFSET 0 ROWS FETCH NEXT {limit} ROWS ONLY"
            ),
            _ => format!("SELECT DISTINCT {q} FROM {t} ORDER BY {q} LIMIT {limit}"),
        }
    }

    /// Adds `condition` to the filter (`AND`).
    pub fn add_condition(&mut self, condition: &str) {
        let c = condition.trim();
        if c.is_empty() {
            return;
        }
        if self.filter.trim().is_empty() {
            self.filter = c.to_string();
        } else {
            self.filter = format!("({}) AND ({c})", self.filter.trim());
        }
        self.offset = 0;
    }

    /// Sorts by `column` (a click on its header): none, then up, then down, then none again;
    /// `extend` (shift) adds the column to the sort instead of replacing it.
    pub fn toggle_sort(&mut self, column: &str, extend: bool) {
        let at = self
            .order
            .iter()
            .position(|(c, _)| c.eq_ignore_ascii_case(column));
        match at {
            None => {
                if !extend {
                    self.order.clear();
                }
                self.order.push((column.to_string(), false));
            }
            Some(i) if !self.order[i].1 => self.order[i].1 = true,
            Some(i) => {
                self.order.remove(i);
                if !extend {
                    self.order.clear();
                }
            }
        }
        self.offset = 0;
    }

    /// The first row of the page after this (`Some` when the fetched rows said there are more).
    pub fn next_offset(&self) -> usize {
        self.offset + self.page_size
    }

    pub fn previous_offset(&self) -> usize {
        self.offset.saturating_sub(self.page_size)
    }

    /// The offset of the last page of `total` rows.
    pub fn last_offset(&self, total: u64) -> usize {
        if total == 0 || self.page_size == 0 {
            return 0;
        }
        ((total as usize - 1) / self.page_size) * self.page_size
    }
}

/// `col = value AND ...`, the condition that finds the row(s) holding `values` in `cols`
/// (a `NULL` is `IS NULL`).
pub fn condition_for(d: Dialect, cols: &[String], values: &[Cell], kinds: &[ColKind]) -> String {
    cols.iter()
        .enumerate()
        .map(|(i, c)| {
            let q = d.quote_ident(c, false);
            let v = values.get(i).cloned().unwrap_or_else(Cell::null);
            if v.null {
                format!("{q} IS NULL")
            } else {
                format!(
                    "{q} = {}",
                    literal(d, &v, kinds.get(i).copied().unwrap_or(ColKind::Text))
                )
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// A quick filter on one column: "equal to", "not equal", "contains" and the like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickFilter {
    Equals,
    NotEquals,
    Contains,
    StartsWith,
    Greater,
    Less,
    IsNull,
    NotNull,
}

impl QuickFilter {
    pub const ALL: [QuickFilter; 8] = [
        QuickFilter::Equals,
        QuickFilter::NotEquals,
        QuickFilter::Contains,
        QuickFilter::StartsWith,
        QuickFilter::Greater,
        QuickFilter::Less,
        QuickFilter::IsNull,
        QuickFilter::NotNull,
    ];

    pub fn caption(self) -> &'static str {
        match self {
            QuickFilter::Equals => "= this value",
            QuickFilter::NotEquals => "<> this value",
            QuickFilter::Contains => "contains this text",
            QuickFilter::StartsWith => "starts with this text",
            QuickFilter::Greater => "> this value",
            QuickFilter::Less => "< this value",
            QuickFilter::IsNull => "is NULL",
            QuickFilter::NotNull => "is not NULL",
        }
    }

    /// The condition on `column` for `value`.
    pub fn condition(self, d: Dialect, column: &str, value: &Cell, kind: ColKind) -> String {
        let q = d.quote_ident(column, false);
        // `\` escapes the wildcards (and itself).  MySQL takes it as the escape character
        // without being told, and would read `'\'` as an unterminated string.
        let like = |pattern: String| {
            let l = format!("{q} LIKE {}", super::text_literal(d, &pattern));
            if d.backslash_escapes() {
                l
            } else {
                format!("{l} ESCAPE '\\'")
            }
        };
        let esc = |t: &str| {
            t.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        };
        match self {
            QuickFilter::IsNull => format!("{q} IS NULL"),
            QuickFilter::NotNull => format!("{q} IS NOT NULL"),
            _ if value.null => format!("{q} IS NULL"),
            QuickFilter::Equals => format!("{q} = {}", literal(d, value, kind)),
            QuickFilter::NotEquals => format!("{q} <> {}", literal(d, value, kind)),
            QuickFilter::Greater => format!("{q} > {}", literal(d, value, kind)),
            QuickFilter::Less => format!("{q} < {}", literal(d, value, kind)),
            QuickFilter::Contains => like(format!("%{}%", esc(&value.text))),
            QuickFilter::StartsWith => like(format!("{}%", esc(&value.text))),
        }
    }
}

/// The figures of a selection of cells: how many, how many are `NULL`, and for numbers the
/// sum, mean, smallest and largest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub count: usize,
    pub nulls: usize,
    pub numbers: usize,
    pub sum: f64,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Stats {
    pub fn of<'a>(cells: impl IntoIterator<Item = &'a Cell>) -> Stats {
        let mut s = Stats::default();
        for c in cells {
            s.count += 1;
            if c.null {
                s.nulls += 1;
                continue;
            }
            if let Some(v) = c.text.trim().parse::<f64>().ok().filter(|v| v.is_finite()) {
                s.numbers += 1;
                s.sum += v;
                s.min = Some(s.min.map_or(v, |m| m.min(v)));
                s.max = Some(s.max.map_or(v, |m| m.max(v)));
            }
        }
        s
    }

    pub fn mean(&self) -> Option<f64> {
        (self.numbers > 0).then(|| self.sum / self.numbers as f64)
    }

    /// For the status bar.
    pub fn text(&self) -> String {
        let mut t = format!(
            "{} cell{}",
            self.count,
            if self.count == 1 { "" } else { "s" }
        );
        if self.nulls > 0 {
            t.push_str(&format!(", {} NULL", self.nulls));
        }
        if self.numbers > 1 {
            let f = |v: f64| {
                if v.fract() == 0.0 && v.abs() < 1e15 {
                    format!("{v:.0}")
                } else {
                    format!("{v:.4}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string()
                }
            };
            t.push_str(&format!(
                ", sum {}, mean {}, min {}, max {}",
                f(self.sum),
                f(self.mean().unwrap_or(0.0)),
                f(self.min.unwrap_or(0.0)),
                f(self.max.unwrap_or(0.0))
            ));
        }
        t
    }
}

/// A foreign key, as the viewer follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub columns: Vec<String>,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
}

/// The filter that shows the row a foreign key points to.
pub fn jump_condition(
    d: Dialect,
    link: &Link,
    row: &[Cell],
    column_of: &dyn Fn(&str) -> Option<usize>,
    kinds: &dyn Fn(&str) -> ColKind,
) -> Option<String> {
    let mut values = Vec::new();
    let mut ks = Vec::new();
    for c in &link.columns {
        let i = column_of(c)?;
        values.push(row.get(i)?.clone());
        ks.push(kinds(c));
    }
    if values.iter().any(|v| v.null) {
        return None;
    }
    Some(condition_for(d, &link.ref_columns, &values, &ks))
}

/// The filter that shows the rows of a child table that point at `row` of this one.
pub fn referencing_condition(
    d: Dialect,
    child_columns: &[String],
    parent_columns: &[String],
    row: &[Cell],
    column_of: &dyn Fn(&str) -> Option<usize>,
    kinds: &dyn Fn(&str) -> ColKind,
) -> Option<String> {
    let mut values = Vec::new();
    let mut ks = Vec::new();
    for p in parent_columns {
        let i = column_of(p)?;
        values.push(row.get(i)?.clone());
        ks.push(kinds(p));
    }
    if values.iter().any(|v| v.null) {
        return None;
    }
    Some(condition_for(d, child_columns, &values, &ks))
}

/// Runs `statements` as one unit on `db`: all or none (a failure rolls the unit back).  The
/// rows they changed, or the index of the statement that failed and why.
pub fn apply_changes(
    db: &mut dyn super::Db,
    statements: &[String],
) -> Result<usize, (usize, String)> {
    apply_changes_checked(db, statements, &[])
}

/// Why a grid edit that changed `n` rows and not one was refused.
pub fn not_one_row_text(n: usize) -> String {
    if n == 0 {
        "conflict: this row was changed or removed by someone else after it was read; read the rows again and repeat the edit (expected to change 1 row, the database changed 0)".into()
    } else {
        format!(
            "the key of this row is not unique (expected to change 1 row, the database changed {n})"
        )
    }
}

/// Runs one statement of a grid edit; with `expect_one` it fails when it did not change exactly
/// one row (SQL-04).  Not checked on an ODBC source (`Dialect::Generic`): a driver may report 0
/// or -1.
pub fn exec_checked(db: &mut dyn super::Db, sql: &str, expect_one: bool) -> Result<usize, String> {
    let n = db.exec(sql)?;
    if expect_one && n != 1 && db.dialect() != Dialect::Generic {
        return Err(not_one_row_text(n));
    }
    Ok(n)
}

/// [`apply_changes`] where the statements with `expect_one[i]` (the `UPDATE`s and `DELETE`s of a
/// grid edit) must each change exactly one row, else the unit is rolled back (SQL-04).
pub fn apply_changes_checked(
    db: &mut dyn super::Db,
    statements: &[String],
    expect_one: &[bool],
) -> Result<usize, (usize, String)> {
    let begin = if db.dialect() == Dialect::MySql {
        "START TRANSACTION"
    } else {
        "BEGIN"
    };
    db.exec(begin).map_err(|e| (0, e))?;
    let mut total = 0;
    for (i, s) in statements.iter().enumerate() {
        match exec_checked(db, s, expect_one.get(i).copied().unwrap_or(false)) {
            Ok(n) => total += n,
            Err(e) => {
                let _ = db.exec("ROLLBACK");
                return Err((i, e));
            }
        }
    }
    super::commit_or_roll_back(db).map_err(|e| (statements.len().saturating_sub(1), e))?;
    Ok(total)
}

/// Rows from the clipboard's text (tab separated, a line a row): `NULL`, `\N` and `[NULL]`
/// are `NULL`.  Blank lines are left out.
pub fn rows_from_clipboard(text: &str) -> Vec<Vec<Cell>> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            l.split('\t')
                .map(|f| {
                    if matches!(f, "NULL" | "\\N" | "[NULL]") {
                        Cell::null()
                    } else {
                        Cell::text(f)
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_keyset_needs_a_plain_typed_key_and_no_sort() {
        // SQL-10 step 4
        use crate::sqltools::ddl::{ColumnDef, TableDef};
        let mut def = TableDef::new("t");
        def.columns = vec![ColumnDef::new("id", "integer"), ColumnDef::new("n", "text")];
        let mut v = TableView::new(
            Dialect::Postgres,
            "t",
            vec!["id".into(), "n".into()],
            vec!["id".into()],
        );
        let (base, key) = v.export_keyset(&def).unwrap();
        assert_eq!(key, ["id"]);
        assert!(!base.contains("ORDER BY"), "{base}");
        v.toggle_sort("n", false);
        assert!(v.export_keyset(&def).is_none());
        def.columns[0] = ColumnDef::new("id", "timestamp");
        v.toggle_sort("n", false);
        v.toggle_sort("n", false);
        assert!(
            v.export_keyset(&def).is_none(),
            "a timestamp key is paged by offset"
        );
    }

    #[test]
    fn a_plain_select_is_paged_by_appending_limit() {
        // SQL-22: MariaDB ignores an ORDER BY inside a derived table without LIMIT.
        let p = page_sql(Dialect::MySql, "SELECT a FROM t ORDER BY a DESC", 11, 20);
        assert!(!p.contains("rs_page"), "{p}");
        assert!(p.ends_with("ORDER BY a DESC\nLIMIT 11 OFFSET 20"), "{p}");
        let plain = page_sql(Dialect::MySql, "SELECT a FROM t", 11, 0);
        assert!(plain.contains("rs_page"), "{plain}");
    }

    #[test]
    fn generic_paging_keeps_the_statements_own_order() {
        // SQL-09
        let p = page_sql(Dialect::Generic, "SELECT a FROM t ORDER BY a", 10, 0);
        assert!(!p.contains("rs_page"), "{p}");
        assert!(p.ends_with("OFFSET 0 ROWS FETCH NEXT 10 ROWS ONLY"), "{p}");
        let sub = page_sql(
            Dialect::Generic,
            "SELECT a FROM (SELECT a FROM t ORDER BY a) x",
            10,
            20,
        );
        assert!(
            sub.contains("rs_page"),
            "an ORDER BY inside parentheses is not the statement's"
        );
    }

    #[test]
    fn generic_paging_wraps_an_unordered_statement() {
        let p = page_sql(Dialect::Generic, "SELECT a FROM t", 5, 10);
        assert!(
            p.contains("AS rs_page ORDER BY 1 OFFSET 10 ROWS FETCH NEXT 5 ROWS ONLY"),
            "{p}"
        );
    }

    #[test]
    fn export_sql_orders_by_the_key() {
        // SQL-10
        let mut v = TableView::new(
            Dialect::Sqlite,
            "t",
            vec!["id".into(), "name".into()],
            vec!["id".into()],
        );
        assert!(
            v.export_sql().ends_with("ORDER BY id"),
            "{}",
            v.export_sql()
        );
        v.order = vec![("name".into(), false)];
        assert!(
            v.export_sql().ends_with("ORDER BY name, id"),
            "{}",
            v.export_sql()
        );
        v.order = vec![("id".into(), true)];
        assert!(
            v.export_sql().ends_with("ORDER BY id DESC"),
            "{}",
            v.export_sql()
        );
    }

    #[test]
    fn pages_end_their_order_in_the_key() {
        let mut v = TableView::new(
            Dialect::Postgres,
            "t",
            vec!["id".into(), "name".into()],
            vec!["id".into()],
        );
        assert!(
            v.select_sql().contains("ORDER BY id\nLIMIT"),
            "{}",
            v.select_sql()
        );
        v.order = vec![("name".into(), true)];
        for d in [
            Dialect::Postgres,
            Dialect::MySql,
            Dialect::Sqlite,
            Dialect::Generic,
        ] {
            v.dialect = d;
            assert!(
                v.select_sql().contains("ORDER BY name DESC, id\n"),
                "{}",
                v.select_sql()
            );
        }
        v.order = vec![("ID".into(), true)];
        assert!(
            v.select_sql().contains("ORDER BY ID DESC\nOFFSET"),
            "{}",
            v.select_sql()
        );
        // Without a key only what was asked for; a server still needs some order to page by.
        v.key.clear();
        v.order.clear();
        assert!(v.select_sql().contains("ORDER BY 1\nOFFSET"));
        v.dialect = Dialect::Postgres;
        assert!(!v.select_sql().contains("ORDER BY"));
    }

    #[test]
    fn an_export_reads_binary_columns_as_hex() {
        // SQL-01
        let mut v = TableView::new(
            Dialect::Sqlite,
            "t",
            vec!["id".into(), "pic".into()],
            vec!["id".into()],
        );
        v.blob_columns = vec!["pic".into()];
        let sql = v.export_sql();
        assert!(sql.contains("hex(pic) END AS pic"), "{sql}");
        assert_eq!(v.export_hex_columns(), ["pic"]);
        v.dialect = Dialect::Generic;
        assert!(v.export_hex_columns().is_empty());
    }

    #[test]
    fn changes_whose_commit_fails_are_rolled_back() {
        use crate::dbdata::testdb::Rec;
        let mut db = Rec::new(Dialect::Postgres);
        db.fail_on = Some("COMMIT");
        let e = apply_changes(&mut db, &["UPDATE t SET a = 1".to_string()]).unwrap_err();
        assert_eq!(e.0, 0);
        assert_eq!(db.log.last().unwrap(), "ROLLBACK");
    }

    #[test]
    fn like_filters_escape_backslashes_and_suit_mysql() {
        let c = QuickFilter::Contains.condition(
            Dialect::Postgres,
            "p",
            &Cell::text("a\\b_"),
            ColKind::Text,
        );
        assert_eq!(c, "p LIKE '%a\\\\b\\_%' ESCAPE '\\'");
        // MySQL: `\` is the default escape; the string doubles it once more.
        let m = QuickFilter::StartsWith.condition(
            Dialect::MySql,
            "p",
            &Cell::text("1%"),
            ColKind::Text,
        );
        assert_eq!(m, "p LIKE '1\\\\%%'");
    }
}
