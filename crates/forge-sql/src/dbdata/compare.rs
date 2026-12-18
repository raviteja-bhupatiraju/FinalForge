//! Data compare: two tables (or queries) by their key, on one database or on two, and the
//! script that makes one like the other.  The columns the two share are compared, values of
//! numbers by value (`1` and `1.0` are the same), booleans by meaning.

use std::collections::HashMap;

use super::{CANCELLED, Db, Progress, Report, literal, quote_name};
use crate::sqlrun::result::{Cell, ColKind, Column};
use crate::sqltools::dialect::Dialect;

/// The most rows of either side that are compared.
pub const MAX_ROWS: usize = 500_000;

#[derive(Clone, Debug)]
pub struct CompareSpec {
    pub left_sql: String,
    pub right_sql: String,
    /// The key columns, by name; required.
    pub key: Vec<String>,
}

/// A row that is on both sides with another value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub left: Vec<Cell>,
    pub right: Vec<Cell>,
    /// Which of the shared columns (indices into [`DataDiff::columns`]) differ.
    pub columns: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataDiff {
    /// The columns both sides have, in the left's order.
    pub columns: Vec<Column>,
    /// The key columns (indices into `columns`).
    pub key: Vec<usize>,
    pub only_left: Vec<Vec<Cell>>,
    pub only_right: Vec<Vec<Cell>>,
    pub changed: Vec<Changed>,
    pub same: usize,
    /// Columns that only one side has (not compared).
    pub columns_only_left: Vec<String>,
    pub columns_only_right: Vec<String>,
    /// Binary columns whose values the rows do not hold (a result shows only their size):
    /// not compared, not in a sync script (SQL-01).
    pub not_compared: Vec<String>,
}

impl DataDiff {
    pub fn is_equal(&self) -> bool {
        self.only_left.is_empty() && self.only_right.is_empty() && self.changed.is_empty()
    }

    pub fn summary(&self) -> String {
        let mut s = if self.is_equal() {
            format!("The data is the same ({} rows).", self.same)
        } else {
            format!(
                "{} only on the left, {} only on the right, {} changed, {} the same.",
                self.only_left.len(),
                self.only_right.len(),
                self.changed.len(),
                self.same
            )
        };
        if !self.not_compared.is_empty() {
            s.push_str(&format!(
                " Not compared (binary): {}.",
                self.not_compared.join(", ")
            ));
        }
        s
    }
}

fn norm(c: &Cell, kind: ColKind) -> String {
    if c.null {
        return "\u{0}NULL".into();
    }
    match kind {
        ColKind::Number => norm_number(&c.text),
        ColKind::Bool => match c.text.trim().to_ascii_lowercase().as_str() {
            "true" | "t" | "1" => "true".into(),
            "false" | "f" | "0" => "false".into(),
            o => o.to_string(),
        },
        _ => c.text.clone(),
    }
}

/// A number as exact decimal text, no floats: `1`, `1.0`, `+01.50` and `1.5` are the same
/// value; a 64-bit key above 2^53 stays exact (SQL-19).  Text with an exponent goes through
/// `f64`; anything else stays as it is.
fn norm_number(text: &str) -> String {
    let t = text.trim();
    let (neg, rest) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (int, frac) = rest.split_once('.').unwrap_or((rest, ""));
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    if !int.is_empty() && digits(int) && digits(frac) && !(rest.contains('.') && frac.is_empty()) {
        let int = int.trim_start_matches('0');
        let int = if int.is_empty() { "0" } else { int };
        let frac = frac.trim_end_matches('0');
        let zero = int == "0" && frac.is_empty();
        return format!(
            "{}{int}{}{frac}",
            if neg && !zero { "-" } else { "" },
            if frac.is_empty() { "" } else { "." }
        );
    }
    if t.contains(['e', 'E'])
        && let Ok(v) = t.parse::<f64>()
        && v.is_finite()
    {
        return format!("{v}");
    }
    text.to_string()
}

/// Whether two cells hold the same value.
pub fn same_value(a: &Cell, b: &Cell, kind: ColKind) -> bool {
    norm(a, kind) == norm(b, kind)
}

struct Side {
    columns: Vec<Column>,
    rows: Vec<Vec<Cell>>,
}

fn read_side(db: &mut dyn Db, sql: &str, label: &str, report: Report) -> Result<Side, String> {
    let mut side = Side {
        columns: Vec::new(),
        rows: Vec::new(),
    };
    let mut over = false;
    let mut cancelled = false;
    db.for_each_page_consistent(sql, 5000, &mut |rs| {
        if side.columns.is_empty() {
            side.columns = rs.columns.clone();
        }
        side.rows.extend(rs.rows.iter().cloned());
        if side.rows.len() > MAX_ROWS {
            over = true;
            return false;
        }
        if !report(&Progress {
            done: side.rows.len() as u64,
            total: None,
            note: format!("reading {label}: {} rows", side.rows.len()),
        }) {
            cancelled = true;
            return false;
        }
        true
    })?;
    if cancelled {
        return Err(CANCELLED.into());
    }
    if over {
        return Err(format!(
            "the {label} side has more than {MAX_ROWS} rows: compare a narrower query"
        ));
    }
    Ok(side)
}

/// Compares the rows of `spec.left_sql` on `left` with those of `spec.right_sql` on `right`.
pub fn compare_queries(
    left: &mut dyn Db,
    right: &mut dyn Db,
    spec: &CompareSpec,
    report: Report,
) -> Result<DataDiff, String> {
    if spec.key.is_empty() {
        return Err("choose the key columns the rows are matched by".into());
    }
    let l = read_side(left, &spec.left_sql, "left", report)?;
    let r = read_side(right, &spec.right_sql, "right", report)?;
    compare_rows(&l.columns, &l.rows, &r.columns, &r.rows, &spec.key)
}

/// Compares two sets of rows already in memory.
pub fn compare_rows(
    lc: &[Column],
    lrows: &[Vec<Cell>],
    rc: &[Column],
    rrows: &[Vec<Cell>],
    key: &[String],
) -> Result<DataDiff, String> {
    let mut d = DataDiff::default();
    let mut map: Vec<(usize, usize)> = Vec::new();
    for (i, c) in lc.iter().enumerate() {
        match rc.iter().position(|x| x.name.eq_ignore_ascii_case(&c.name)) {
            Some(j) => {
                map.push((i, j));
                d.columns.push(c.clone());
            }
            None => d.columns_only_left.push(c.name.clone()),
        }
    }
    // Binary columns hold only their size here: not data to compare (SQL-01).
    let mut k = 0;
    while k < map.len() {
        let (i, j) = map[k];
        let placeholder = d.columns[k].kind == ColKind::Blob
            && lrows
                .iter()
                .filter_map(|r| r.get(i))
                .chain(rrows.iter().filter_map(|r| r.get(j)))
                .any(|c| crate::dbdata::is_blob_placeholder(c, ColKind::Blob));
        if placeholder {
            d.not_compared.push(d.columns[k].name.clone());
            d.columns.remove(k);
            map.remove(k);
        } else {
            k += 1;
        }
    }
    d.columns_only_right = rc
        .iter()
        .filter(|c| !lc.iter().any(|x| x.name.eq_ignore_ascii_case(&c.name)))
        .map(|c| c.name.clone())
        .collect();
    for k in key {
        match d
            .columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(k))
        {
            Some(i) => d.key.push(i),
            None if d.not_compared.iter().any(|n| n.eq_ignore_ascii_case(k)) => {
                return Err(format!(
                    "the key column {k} is binary and its values are not known here: choose other key columns"
                ));
            }
            None => return Err(format!("the key column {k} is not in both sides")),
        }
    }
    let key_text = |row: &[Cell], side_left: bool| -> String {
        d.key
            .iter()
            .map(|&n| {
                let (li, ri) = map[n];
                let c = &row[if side_left { li } else { ri }];
                norm(c, d.columns[n].kind)
            })
            .collect::<Vec<_>>()
            .join("\u{1}")
    };
    let not_unique = |side: &str, row: &[Cell], left: bool| {
        format!(
            "the key ({}) is not unique on the {side} side (first repeated value: {}): choose key columns that identify a row",
            key.join(", "),
            d.key
                .iter()
                .map(|&n| {
                    let (li, ri) = map[n];
                    row[if left { li } else { ri }].shown().to_string()
                })
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut index: HashMap<String, usize> = HashMap::with_capacity(rrows.len());
    for (j, row) in rrows.iter().enumerate() {
        if index.insert(key_text(row, false), j).is_some() {
            return Err(not_unique("right", row, false));
        }
    }
    let mut seen: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(lrows.len());
    for row in lrows {
        if !seen.insert(key_text(row, true)) {
            return Err(not_unique("left", row, true));
        }
    }
    let mut used = vec![false; rrows.len()];
    let mut only_left = Vec::new();
    let mut changed = Vec::new();
    let mut same = 0usize;
    for row in lrows {
        let k = key_text(row, true);
        match index.get(&k) {
            Some(&j) if !used[j] => {
                used[j] = true;
                let rrow = &rrows[j];
                let lv: Vec<Cell> = map.iter().map(|(i, _)| row[*i].clone()).collect();
                let rv: Vec<Cell> = map.iter().map(|(_, j)| rrow[*j].clone()).collect();
                let diff: Vec<usize> = (0..map.len())
                    .filter(|&n| !same_value(&lv[n], &rv[n], d.columns[n].kind))
                    .collect();
                if diff.is_empty() {
                    same += 1;
                } else {
                    changed.push(Changed {
                        left: lv,
                        right: rv,
                        columns: diff,
                    });
                }
            }
            _ => only_left.push(map.iter().map(|(i, _)| row[*i].clone()).collect()),
        }
    }
    let only_right: Vec<Vec<Cell>> = rrows
        .iter()
        .enumerate()
        .filter(|(j, _)| !used[*j])
        .map(|(_, row)| map.iter().map(|(_, j)| row[*j].clone()).collect())
        .collect();
    d.only_left = only_left;
    d.only_right = only_right;
    d.changed = changed;
    d.same = same;
    Ok(d)
}

/// Which side the script changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// The right becomes like the left.
    RightLikeLeft,
    /// The left becomes like the right.
    LeftLikeRight,
}

/// What a sync script may do.
#[derive(Clone, Copy, Debug)]
pub struct SyncOptions {
    pub direction: Direction,
    pub insert: bool,
    pub update: bool,
    pub delete: bool,
}

impl Default for SyncOptions {
    fn default() -> Self {
        SyncOptions {
            direction: Direction::RightLikeLeft,
            insert: true,
            update: true,
            delete: false,
        }
    }
}

/// The statements that make the changed side of `diff` like the other: `DELETE`s of the rows it
/// has too many (off by default), `UPDATE`s of the columns that differ, `INSERT`s for the rows
/// it lacks, in that order so that a unique value that moves does not collide (SQL-36).  `table` is the changed side's table; `dialect` its dialect.
pub fn sync_script(
    diff: &DataDiff,
    table: &str,
    dialect: Dialect,
    opts: &SyncOptions,
) -> Vec<String> {
    let t = quote_name(dialect, table);
    let q = |n: usize| dialect.quote_ident(&diff.columns[n].name, false);
    let lit = |c: &Cell, n: usize| literal(dialect, c, diff.columns[n].kind);
    let (missing, extra, take_left) = match opts.direction {
        Direction::RightLikeLeft => (&diff.only_left, &diff.only_right, true),
        Direction::LeftLikeRight => (&diff.only_right, &diff.only_left, false),
    };
    let cond = |row: &[Cell]| {
        diff.key
            .iter()
            .map(|&n| {
                if row[n].null {
                    format!("{} IS NULL", q(n))
                } else {
                    format!("{} = {}", q(n), lit(&row[n], n))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    let mut out = Vec::new();
    if opts.delete {
        for row in extra {
            out.push(format!("DELETE FROM {t} WHERE {}", cond(row)));
        }
    }
    if opts.update {
        for ch in &diff.changed {
            let (from, on) = if take_left {
                (&ch.left, &ch.right)
            } else {
                (&ch.right, &ch.left)
            };
            let sets = ch
                .columns
                .iter()
                .filter(|n| !diff.key.contains(n))
                .map(|&n| format!("{} = {}", q(n), lit(&from[n], n)))
                .collect::<Vec<_>>();
            if sets.is_empty() {
                continue;
            }
            out.push(format!(
                "UPDATE {t} SET {} WHERE {}",
                sets.join(", "),
                cond(on)
            ));
        }
    }
    if opts.insert {
        let cols = (0..diff.columns.len())
            .map(q)
            .collect::<Vec<_>>()
            .join(", ");
        for row in missing {
            out.push(format!(
                "INSERT INTO {t} ({cols}) VALUES ({})",
                row.iter()
                    .enumerate()
                    .map(|(n, c)| lit(c, n))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    out
}

/// [`sync_script`] as text in one transaction (SQL-36).
pub fn sync_script_text(
    diff: &DataDiff,
    table: &str,
    dialect: Dialect,
    opts: &SyncOptions,
) -> String {
    let stmts = sync_script(diff, table, dialect, opts);
    if stmts.is_empty() {
        return String::new();
    }
    let mut out = format!("{};\n", super::begin_sql(dialect));
    for s in &stmts {
        out.push_str(s);
        out.push_str(";\n");
    }
    out.push_str("COMMIT;\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str, kind: ColKind) -> Column {
        Column {
            name: name.into(),
            kind,
        }
    }

    fn rows(cells: &[&[&str]]) -> Vec<Vec<Cell>> {
        cells
            .iter()
            .map(|r| r.iter().map(|c| Cell::text(*c)).collect())
            .collect()
    }

    #[test]
    fn blob_placeholders_are_not_compared() {
        // SQL-01
        let cols = [col("id", ColKind::Number), col("pic", ColKind::Blob)];
        let l = rows(&[&["1", "(12 bytes)"], &["2", "(3 bytes)"]]);
        let r = rows(&[&["1", "(12 bytes)"], &["3", "(3 bytes)"]]);
        let d = compare_rows(&cols, &l, &cols, &r, &["id".into()]).unwrap();
        assert_eq!(d.not_compared, ["pic"]);
        assert_eq!(d.columns.len(), 1);
        assert_eq!(
            d.same, 1,
            "equal sizes do not make two blobs equal or different"
        );
        assert!(
            d.summary().contains("Not compared (binary): pic"),
            "{}",
            d.summary()
        );
        let script = sync_script(&d, "t", Dialect::Sqlite, &SyncOptions::default());
        assert!(
            script
                .iter()
                .all(|s| !s.contains("bytes") && !s.contains("pic")),
            "{script:?}"
        );
    }

    #[test]
    fn big_integers_are_compared_exactly() {
        // SQL-19
        let cols = [col("id", ColKind::Number), col("n", ColKind::Number)];
        let l = rows(&[&["9007199254740993", "1"]]);
        let r = rows(&[&["9007199254740992", "1"]]);
        let d = compare_rows(&cols, &l, &cols, &r, &["id".into()]).unwrap();
        assert_eq!(
            (d.only_left.len(), d.only_right.len()),
            (1, 1),
            "two different keys"
        );
        let l = rows(&[&["1", "9007199254740993"]]);
        let r = rows(&[&["1", "9007199254740992"]]);
        let d = compare_rows(&cols, &l, &cols, &r, &["id".into()]).unwrap();
        assert_eq!(d.changed.len(), 1);
    }

    #[test]
    fn decimals_with_trailing_zeros_are_the_same() {
        // SQL-19
        for (a, b) in [
            ("1", "1.0"),
            ("1.50", "1.5"),
            ("+01.5", "1.5"),
            ("-0", "0"),
            ("1e3", "1000"),
        ] {
            let x = Cell::text(a);
            let y = Cell::text(b);
            assert!(same_value(&x, &y, ColKind::Number), "{a} {b}");
        }
        assert!(!same_value(
            &Cell::text("1.5"),
            &Cell::text("1.50001"),
            ColKind::Number
        ));
        assert!(!same_value(
            &Cell::text("12345678901234567.1"),
            &Cell::text("12345678901234567.2"),
            ColKind::Number
        ));
    }

    #[test]
    fn a_repeated_key_is_an_error() {
        // SQL-19
        let cols = [col("id", ColKind::Number)];
        let l = rows(&[&["1"], &["1.0"]]);
        let r = rows(&[&["1"]]);
        let e = compare_rows(&cols, &l, &cols, &r, &["id".into()]).unwrap_err();
        assert!(e.contains("not unique on the left side"), "{e}");
        let e = compare_rows(&cols, &r, &cols, &l, &["id".into()]).unwrap_err();
        assert!(e.contains("not unique on the right side"), "{e}");
    }

    #[test]
    fn a_sync_script_deletes_updates_then_inserts_in_one_transaction() {
        // SQL-36
        let cols = [col("id", ColKind::Number), col("v", ColKind::Text)];
        let l = rows(&[&["1", "x"], &["3", "new"]]);
        let r = rows(&[&["1", "y"], &["2", "old"]]);
        let d = compare_rows(&cols, &l, &cols, &r, &["id".into()]).unwrap();
        let opts = SyncOptions {
            delete: true,
            ..Default::default()
        };
        let s = sync_script(&d, "t", Dialect::Sqlite, &opts);
        assert!(
            s[0].starts_with("DELETE") && s[1].starts_with("UPDATE") && s[2].starts_with("INSERT"),
            "{s:?}"
        );
        let text = sync_script_text(&d, "t", Dialect::Sqlite, &opts);
        assert!(
            text.starts_with("BEGIN;\n") && text.ends_with("COMMIT;\n"),
            "{text}"
        );
        assert!(sync_script_text(&d, "t", Dialect::MySql, &opts).starts_with("START TRANSACTION;"));
    }
}
