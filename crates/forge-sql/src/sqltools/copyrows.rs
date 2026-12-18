//! Copying rows between databases as SQL: `INSERT` statements with the values written as literals
//! in the target's dialect, several rows to a statement.  Pure text; the designer reads the rows
//! of the source and runs the statements on the target.

use super::ddl::{IndexDef, TableDef};
use super::dialect::Dialect;

/// How a column's values are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    Text,
    Bool,
    Blob,
    /// Dates, times, GUIDs, decimals: written as text.
    Other,
}

/// A value as a literal of dialect `d`; `None` is `NULL`.
pub fn literal(d: Dialect, kind: Kind, value: Option<&str>) -> String {
    let Some(v) = value else { return "NULL".into() };
    match kind {
        Kind::Number => {
            let t = v.trim();
            if !t.is_empty()
                && t.chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
                && t.parse::<f64>().is_ok()
            {
                t.to_string()
            } else {
                text(d, v)
            }
        }
        Kind::Bool => {
            let on = matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "t" | "true" | "yes" | "y" | "on"
            );
            match d {
                Dialect::Postgres | Dialect::DuckDb => {
                    if on { "TRUE" } else { "FALSE" }.to_string()
                }
                _ => if on { "1" } else { "0" }.to_string(),
            }
        }
        Kind::Blob => match blob_digits(v) {
            Some(hex) => match d {
                Dialect::Postgres => format!("'\\x{hex}'"),
                Dialect::DuckDb if hex.is_empty() => "''::BLOB".to_string(),
                Dialect::DuckDb => format!("'\\x{hex}'::BLOB"),
                _ => format!("X'{hex}'"),
            },
            // The size text a result shows for bytes it does not hold is not data (SQL-01).
            None => crate::dbdata::placeholder_literal(v),
        },
        Kind::Text | Kind::Other => text(d, v),
    }
}

/// The hex digits of a binary value written as `0x..`, `\x..`, `X'..'` (as [`crate::dbdata::blob_hex`])
/// or as bare digits; empty for no bytes.  `None` for any other text.
fn blob_digits(v: &str) -> Option<String> {
    if let Some(h) = crate::dbdata::blob_hex(v) {
        return Some(h);
    }
    let t = v.trim();
    (t.len().is_multiple_of(2) && t.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| t.to_ascii_lowercase())
}

fn text(d: Dialect, v: &str) -> String {
    let mut s = v.replace('\'', "''");
    if d == Dialect::MySql {
        s = s.replace('\\', "\\\\");
    }
    format!("'{s}'")
}

/// `INSERT` statements for `rows` of table `table` (already quoted as it should be written), `batch`
/// rows to a statement (one for dialects that may not take several).
pub fn insert_statements(
    d: Dialect,
    table: &str,
    columns: &[String],
    kinds: &[Kind],
    rows: &[Vec<Option<String>>],
    batch: usize,
) -> Vec<String> {
    let batch = if d == Dialect::Generic {
        1
    } else {
        batch.max(1)
    };
    let head = format!(
        "INSERT INTO {table} ({}) VALUES ",
        columns
            .iter()
            .map(|c| d.quote_ident(c, false))
            .collect::<Vec<_>>()
            .join(", ")
    );
    rows.chunks(batch)
        .map(|chunk| {
            let values: Vec<String> = chunk
                .iter()
                .map(|r| {
                    format!(
                        "({})",
                        columns
                            .iter()
                            .enumerate()
                            .map(|(i, _)| literal(
                                d,
                                kinds.get(i).copied().unwrap_or(Kind::Text),
                                r.get(i).and_then(|c| c.as_deref())
                            ))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })
                .collect();
            format!("{head}{}", values.join(", "))
        })
        .collect()
}

/// A copy of `source` (of a database of dialect `from`) under the name `new_name` for a database of
/// dialect `to`: the columns, the primary key and the indexes (renamed after the table, since index
/// names are per database), without the foreign keys (the tables they refer to are not copied).
pub fn copied_table(from: Dialect, to: Dialect, source: &TableDef, new_name: &str) -> TableDef {
    let mut t = super::ddl::convert_table(from, to, source).settled();
    let old = t.name.clone();
    t.schema = String::new();
    t.name = new_name.to_string();
    t.foreign_keys.clear();
    t.indexes = t
        .indexes
        .iter()
        .map(|i: &IndexDef| {
            let mut i = i.clone();
            i.name = if i.name.is_empty() {
                String::new()
            } else {
                format!(
                    "{new_name}_{}",
                    i.name.trim_start_matches(&format!("{old}_"))
                )
            };
            i
        })
        .collect();
    // Comments on columns and the table come along; nothing else refers to the old table.
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::ddl::ColumnDef;

    #[test]
    fn values_are_literals_of_the_target() {
        assert_eq!(
            literal(Dialect::Sqlite, Kind::Text, Some("it's")),
            "'it''s'"
        );
        assert_eq!(
            literal(Dialect::MySql, Kind::Text, Some("a\\b")),
            "'a\\\\b'"
        );
        assert_eq!(
            literal(Dialect::Postgres, Kind::Number, Some("12.50")),
            "12.50"
        );
        assert_eq!(
            literal(Dialect::Postgres, Kind::Number, Some("1; DROP TABLE x")),
            "'1; DROP TABLE x'"
        );
        assert_eq!(literal(Dialect::Postgres, Kind::Bool, Some("t")), "TRUE");
        assert_eq!(literal(Dialect::Sqlite, Kind::Bool, Some("false")), "0");
        assert_eq!(
            literal(Dialect::Postgres, Kind::Blob, Some("0aff")),
            "'\\x0aff'"
        );
        assert_eq!(
            literal(Dialect::Sqlite, Kind::Blob, Some("0aff")),
            "X'0aff'"
        );
        assert_eq!(literal(Dialect::Sqlite, Kind::Other, None), "NULL");
    }

    #[test]
    fn a_blob_placeholder_is_null_not_text() {
        // SQL-01
        let l = literal(Dialect::Sqlite, Kind::Blob, Some("(12 bytes)"));
        assert_eq!(l, "NULL /* (12 bytes) */");
        assert_eq!(
            literal(Dialect::Sqlite, Kind::Blob, Some("0x0aff")),
            "X'0aff'"
        );
        assert_eq!(
            literal(Dialect::Postgres, Kind::Blob, Some("\\x0aff")),
            "'\\x0aff'"
        );
        // No bytes is an empty blob, not text.
        assert_eq!(literal(Dialect::Sqlite, Kind::Blob, Some("0x")), "X''");
        assert_eq!(literal(Dialect::Postgres, Kind::Blob, Some("0x")), "'\\x'");
    }

    #[test]
    fn rows_are_batched() {
        let rows: Vec<Vec<Option<String>>> = (1..=5)
            .map(|i| {
                vec![
                    Some(i.to_string()),
                    if i == 3 { None } else { Some(format!("n{i}")) },
                ]
            })
            .collect();
        let cols = vec!["id".to_string(), "name".to_string()];
        let s = insert_statements(
            Dialect::Postgres,
            "people",
            &cols,
            &[Kind::Number, Kind::Text],
            &rows,
            2,
        );
        assert_eq!(s.len(), 3);
        assert_eq!(
            s[0],
            "INSERT INTO people (id, name) VALUES (1, 'n1'), (2, 'n2')"
        );
        assert_eq!(
            s[1],
            "INSERT INTO people (id, name) VALUES (3, NULL), (4, 'n4')"
        );
        assert_eq!(s[2], "INSERT INTO people (id, name) VALUES (5, 'n5')");
        assert_eq!(
            insert_statements(Dialect::Generic, "p", &cols, &[], &rows, 100).len(),
            5,
            "one row per statement for an unknown SQL dialect"
        );
    }

    #[test]
    fn a_copy_has_a_new_name_its_own_index_names_and_no_foreign_keys() {
        let mut t = TableDef::new("people");
        t.columns.push(ColumnDef::new("id", "integer"));
        t.primary_key = vec!["id".into()];
        t.indexes.push(IndexDef {
            name: "people_name".into(),
            columns: vec!["id".into()],
            ..Default::default()
        });
        t.foreign_keys.push(super::super::ddl::ForeignKeyDef {
            columns: vec!["id".into()],
            ref_table: "other".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        });
        let c = copied_table(Dialect::Sqlite, Dialect::Postgres, &t, "people_copy");
        assert_eq!(c.name, "people_copy");
        assert!(c.foreign_keys.is_empty());
        assert_eq!(c.indexes[0].name, "people_copy_name");
    }
}
