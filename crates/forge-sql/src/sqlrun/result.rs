//! The rows a query returned, as the SQL editor keeps and shows them: text
//! cells with a type class, sortable and filterable in place, comparable
//! with another result.

use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};

/// How a column's values are shown and quoted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColKind {
    Number,
    Text,
    Bool,
    Blob,
    /// Dates, times, GUIDs, decimals: shown as text, quoted as text.
    Other,
}

impl ColKind {
    pub fn is_numeric(self) -> bool {
        self == ColKind::Number
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub kind: ColKind,
}

/// A cell: `NULL` or its text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub null: bool,
}

impl Cell {
    pub fn null() -> Cell {
        Cell {
            text: String::new(),
            null: true,
        }
    }
    pub fn text(t: impl Into<String>) -> Cell {
        Cell {
            text: t.into(),
            null: false,
        }
    }
    /// What a grid shows (`NULL` in brackets so it differs from an empty text).
    pub fn shown(&self) -> &str {
        if self.null { "[NULL]" } else { &self.text }
    }
}

/// One result: its columns and the rows fetched so far.
#[derive(Clone, Debug, Default)]
pub struct ResultSet {
    /// The statement that made it.
    pub sql: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
    /// More rows are there than were fetched ("fetch more").
    pub more: bool,
    /// How many rows came before the first fetched (a fetch more starts here + rows.len()).
    pub offset: usize,
    /// How long the statement took, in milliseconds.
    pub millis: u128,
    /// The single table the rows come from, when they can be edited.
    pub source: Option<Source>,
}

/// The table a result can be edited in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// As the statement names it (quoted as needed).
    pub table: String,
    /// The primary key's columns (names, in the result).
    pub key: Vec<String>,
    /// The table's columns with their declared types.
    pub types: Vec<(String, String)>,
}

impl Source {
    /// The table `info`, written `table` in the statements.
    pub fn new(table: String, info: &ccl::db::schema::TableInfo) -> Source {
        Source {
            table,
            key: info.primary_key.clone(),
            types: info
                .columns
                .iter()
                .map(|c| (c.name.clone(), c.data_type.clone()))
                .collect(),
        }
    }
}

impl ResultSet {
    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// Sorts the rows by column `col` (numbers by value, `NULL` first).
    pub fn sort_by(&mut self, col: usize, descending: bool) {
        let numeric = self.columns.get(col).is_some_and(|c| c.kind.is_numeric());
        self.rows.sort_by(|a, b| {
            let (x, y) = (&a[col], &b[col]);
            let o = match (x.null, y.null) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ if numeric => x
                    .text
                    .parse::<f64>()
                    .unwrap_or(f64::NAN)
                    .total_cmp(&y.text.parse::<f64>().unwrap_or(f64::NAN)),
                _ => x
                    .text
                    .to_lowercase()
                    .cmp(&y.text.to_lowercase())
                    .then_with(|| x.text.cmp(&y.text)),
            };
            if descending { o.reverse() } else { o }
        });
    }

    /// The indices of the rows that contain `needle` (any column, case
    /// insensitive); or, as `column:text`, those whose column contains text.
    pub fn filter(&self, needle: &str) -> Vec<usize> {
        let needle = needle.trim();
        if needle.is_empty() {
            return (0..self.rows.len()).collect();
        }
        let (col, text) = match needle.split_once(':') {
            Some((c, t)) if self.column_index(c.trim()).is_some() => {
                (self.column_index(c.trim()), t.trim().to_lowercase())
            }
            _ => (None, needle.to_lowercase()),
        };
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| match col {
                Some(c) => row[c].shown().to_lowercase().contains(&text),
                None => row
                    .iter()
                    .any(|cell| cell.shown().to_lowercase().contains(&text)),
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// How two results differ (compared by a key, else by position).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// Rows only in the left / right result (their row numbers).
    pub only_left: Vec<usize>,
    pub only_right: Vec<usize>,
    /// Rows in both with another value: `(left row, right row, columns that differ)`.
    pub changed: Vec<(usize, usize, Vec<String>)>,
    /// Columns only one side has.
    pub columns_only_left: Vec<String>,
    pub columns_only_right: Vec<String>,
    pub same: usize,
}

impl Diff {
    pub fn is_equal(&self) -> bool {
        self.only_left.is_empty()
            && self.only_right.is_empty()
            && self.changed.is_empty()
            && self.columns_only_left.is_empty()
            && self.columns_only_right.is_empty()
    }

    pub fn summary(&self) -> String {
        if self.is_equal() {
            return format!("The results are the same ({} rows).", self.same);
        }
        format!(
            "{} rows only on the left, {} only on the right, {} changed, {} the same{}.",
            self.only_left.len(),
            self.only_right.len(),
            self.changed.len(),
            self.same,
            if self.columns_only_left.is_empty() && self.columns_only_right.is_empty() {
                String::new()
            } else {
                format!(
                    "; columns only left: [{}], only right: [{}]",
                    self.columns_only_left.join(", "),
                    self.columns_only_right.join(", ")
                )
            }
        )
    }
}

/// Compares `left` with `right` by the columns `key`; with no key, row by row.
pub fn compare<'a>(left: &'a ResultSet, right: &'a ResultSet, key: &[String]) -> Diff {
    let mut d = Diff::default();
    let common: Vec<(usize, usize, String)> = left
        .columns
        .iter()
        .enumerate()
        .filter_map(|(i, c)| right.column_index(&c.name).map(|j| (i, j, c.name.clone())))
        .collect();
    d.columns_only_left = left
        .columns
        .iter()
        .filter(|c| right.column_index(&c.name).is_none())
        .map(|c| c.name.clone())
        .collect();
    d.columns_only_right = right
        .columns
        .iter()
        .filter(|c| left.column_index(&c.name).is_none())
        .map(|c| c.name.clone())
        .collect();
    let key_cols: Vec<(usize, usize)> = key
        .iter()
        .filter_map(|k| {
            common
                .iter()
                .find(|(_, _, n)| n.eq_ignore_ascii_case(k))
                .map(|(i, j, _)| (*i, *j))
        })
        .collect();
    let differing = |l: &[Cell], r: &[Cell]| -> Vec<String> {
        common
            .iter()
            .filter(|(i, j, _)| l[*i] != r[*j])
            .map(|(_, _, n)| n.clone())
            .collect()
    };
    if key_cols.is_empty() {
        // Row by row.
        let n = left.rows.len().max(right.rows.len());
        for i in 0..n {
            match (left.rows.get(i), right.rows.get(i)) {
                (Some(l), Some(r)) => {
                    let diff = differing(l, r);
                    if diff.is_empty() {
                        d.same += 1
                    } else {
                        d.changed.push((i, i, diff))
                    }
                }
                (Some(_), None) => d.only_left.push(i),
                (None, Some(_)) => d.only_right.push(i),
                (None, None) => {}
            }
        }
        return d;
    }
    // `None`: a `NULL`, which is no text, not even the one it is shown as.
    let value = |c: &'a Cell| (!c.null).then_some(c.text.as_str());
    let mut right_of: HashMap<Vec<Option<&str>>, VecDeque<usize>> = HashMap::new();
    for (j, r) in right.rows.iter().enumerate() {
        let k = key_cols.iter().map(|(_, c)| value(&r[*c])).collect();
        right_of.entry(k).or_default().push_back(j);
    }
    let mut right_used = vec![false; right.rows.len()];
    for (i, l) in left.rows.iter().enumerate() {
        let k: Vec<_> = key_cols.iter().map(|(c, _)| value(&l[*c])).collect();
        match right_of.get_mut(&k).and_then(VecDeque::pop_front) {
            Some(j) => {
                right_used[j] = true;
                let diff = differing(l, &right.rows[j]);
                if diff.is_empty() {
                    d.same += 1
                } else {
                    d.changed.push((i, j, diff))
                }
            }
            None => d.only_left.push(i),
        }
    }
    d.only_right = right_used
        .iter()
        .enumerate()
        .filter(|(_, used)| !**used)
        .map(|(j, _)| j)
        .collect();
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(cols: &[(&str, ColKind)], rows: &[&[&str]]) -> ResultSet {
        ResultSet {
            columns: cols
                .iter()
                .map(|(n, k)| Column {
                    name: n.to_string(),
                    kind: *k,
                })
                .collect(),
            rows: rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|t| {
                            if *t == "NULL" {
                                Cell::null()
                            } else {
                                Cell::text(*t)
                            }
                        })
                        .collect()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn sorting_puts_numbers_by_value_and_null_first() {
        let mut r = result(
            &[("n", ColKind::Number), ("s", ColKind::Text)],
            &[&["10", "b"], &["9", "A"], &["NULL", "c"], &["100", "a"]],
        );
        r.sort_by(0, false);
        assert_eq!(
            r.rows
                .iter()
                .map(|x| x[0].shown().to_string())
                .collect::<Vec<_>>(),
            ["[NULL]", "9", "10", "100"]
        );
        r.sort_by(0, true);
        assert_eq!(r.rows[0][0].text, "100");
        r.sort_by(1, false);
        assert_eq!(
            r.rows.iter().map(|x| x[1].text.clone()).collect::<Vec<_>>(),
            ["A", "a", "b", "c"]
        );
    }

    #[test]
    fn numeric_sort_keeps_nan_and_invalid_values_after_numbers() {
        let mut r = result(
            &[("n", ColKind::Number)],
            &[&["NaN"], &["10"], &["invalid"], &["-2"], &["NULL"], &["1"]],
        );
        r.sort_by(0, false);
        assert_eq!(
            r.rows.iter().map(|row| row[0].shown()).collect::<Vec<_>>(),
            ["[NULL]", "-2", "1", "10", "NaN", "invalid"]
        );
    }

    #[test]
    fn the_filter_matches_any_column_or_a_named_one() {
        let r = result(
            &[("id", ColKind::Number), ("name", ColKind::Text)],
            &[&["1", "Ada"], &["2", "Alan"], &["3", "Grace"]],
        );
        assert_eq!(r.filter(""), [0, 1, 2]);
        assert_eq!(r.filter("al"), [1]);
        assert_eq!(r.filter("name:a"), [0, 1, 2]);
        assert_eq!(r.filter("id:2"), [1]);
        assert_eq!(
            r.filter("nobody:2"),
            Vec::<usize>::new(),
            "an unknown column name is plain text"
        );
    }

    #[test]
    fn a_null_key_is_not_the_text_it_is_shown_as() {
        let cols = [("id", ColKind::Text), ("v", ColKind::Text)];
        let a = result(&cols, &[&["NULL", "x"], &["b", "y"]]);
        let b = result(&cols, &[&["[NULL]", "x"], &["b", "y"]]);
        let d = compare(&a, &b, &["id".to_string()]);
        assert_eq!((d.only_left, d.only_right, d.same), (vec![0], vec![0], 1));
        assert!(compare(&a, &a, &["id".to_string()]).is_equal());
    }

    #[test]
    fn repeated_keys_are_paired_in_order() {
        let cols = [("id", ColKind::Number), ("v", ColKind::Text)];
        let a = result(&cols, &[&["1", "x"], &["1", "y"], &["1", "z"]]);
        let b = result(&cols, &[&["1", "x"], &["2", "q"], &["1", "w"]]);
        let d = compare(&a, &b, &["id".to_string()]);
        assert_eq!(d.same, 1);
        assert_eq!(d.changed, [(1, 2, vec!["v".to_string()])]);
        assert_eq!((d.only_left, d.only_right), (vec![2], vec![1]));
    }

    #[test]
    fn results_are_compared_by_key_or_by_position() {
        let a = result(
            &[("id", ColKind::Number), ("v", ColKind::Text)],
            &[&["1", "x"], &["2", "y"], &["3", "z"]],
        );
        let b = result(
            &[
                ("id", ColKind::Number),
                ("v", ColKind::Text),
                ("extra", ColKind::Text),
            ],
            &[&["3", "z", ""], &["2", "Y", ""], &["4", "w", ""]],
        );
        let d = compare(&a, &b, &["id".to_string()]);
        assert_eq!(d.only_left, [0]);
        assert_eq!(d.only_right, [2]);
        assert_eq!(d.changed, [(1, 1, vec!["v".to_string()])]);
        assert_eq!(d.same, 1);
        assert_eq!(d.columns_only_right, ["extra"]);
        assert!(!d.is_equal());
        let same = compare(&a, &a, &[]);
        assert!(same.is_equal());
        assert!(same.summary().contains("3 rows"));
        let by_position = compare(&a, &b, &[]);
        assert_eq!(by_position.changed.len(), 3);
    }
}
