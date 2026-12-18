//! Finding things in a database: the filter box's wildcard match, *Find in database* (names,
//! column types and definitions across the schema) and the text search across every table's
//! text columns (DBeaver's *Search in data*).

use ccl::db::schema::{Schema, TableKind};

use super::catalog::Catalog;
use crate::designer::dbmodule::DbEngine;

/// Whether `text` matches `pattern`, ignoring case: `*` is any run of characters, `?` one;
/// a pattern without them matches anywhere in the text.
pub fn wild(pattern: &str, text: &str) -> bool {
    let p = pattern.trim().to_lowercase();
    if p.is_empty() {
        return true;
    }
    let t = text.to_lowercase();
    if !p.contains(['*', '?']) {
        return t.contains(&p);
    }
    let (p, t): (Vec<char>, Vec<char>) = (p.chars().collect(), t.chars().collect());
    // Anchored at both ends, as a shell pattern is; surround with `*` to match inside.
    fn go(p: &[char], t: &[char]) -> bool {
        match p.first() {
            None => t.is_empty(),
            Some('*') => (0..=t.len()).any(|k| go(&p[1..], &t[k..])),
            Some('?') => !t.is_empty() && go(&p[1..], &t[1..]),
            Some(c) => t.first() == Some(c) && go(&p[1..], &t[1..]),
        }
    }
    go(&p, &t)
}

/// One thing found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// `Table`, `View`, `Column`, `Index`, `Foreign key`, `Sequence`, `Routine`, `Trigger`.
    pub kind: &'static str,
    pub name: String,
    /// Where it is, or what it is.
    pub detail: String,
    /// The table to select in the explorer (empty: none).
    pub table: String,
}

/// What *Find in database* looks at.
#[derive(Clone, Copy, Debug)]
pub struct Scope {
    pub tables: bool,
    pub columns: bool,
    pub types: bool,
    pub indexes: bool,
    pub others: bool,
}

impl Default for Scope {
    fn default() -> Self {
        Scope {
            tables: true,
            columns: true,
            types: false,
            indexes: true,
            others: true,
        }
    }
}

/// The objects of `schema` and `catalog` whose names (or, with `types`, whose column types)
/// match `pattern`.
pub fn find_objects(schema: &Schema, catalog: &Catalog, pattern: &str, scope: Scope) -> Vec<Hit> {
    let mut out = Vec::new();
    for t in &schema.tables {
        let qn = t.qualified_name();
        if scope.tables && (wild(pattern, &t.name) || wild(pattern, &qn)) {
            out.push(Hit {
                kind: if t.kind == TableKind::View {
                    "View"
                } else {
                    "Table"
                },
                name: qn.clone(),
                detail: format!("{} column(s)", t.columns.len()),
                table: qn.clone(),
            });
        }
        for c in &t.columns {
            let by_name = scope.columns && wild(pattern, &c.name);
            let by_type = scope.types && wild(pattern, &c.data_type);
            if by_name || by_type {
                out.push(Hit {
                    kind: "Column",
                    name: c.name.clone(),
                    detail: format!("{}  in {qn}", c.data_type),
                    table: qn.clone(),
                });
            }
        }
        if scope.indexes {
            for i in &t.indexes {
                if wild(pattern, &i.name) {
                    out.push(Hit {
                        kind: "Index",
                        name: i.name.clone(),
                        detail: format!(
                            "{}on {qn} ({})",
                            if i.unique { "unique " } else { "" },
                            i.columns.join(", ")
                        ),
                        table: qn.clone(),
                    });
                }
            }
            for fk in &t.foreign_keys {
                if !fk.name.is_empty() && wild(pattern, &fk.name) {
                    out.push(Hit {
                        kind: "Foreign key",
                        name: fk.name.clone(),
                        detail: format!(
                            "{qn} ({}) \u{2192} {}",
                            fk.columns.join(", "),
                            fk.ref_table
                        ),
                        table: qn.clone(),
                    });
                }
            }
        }
    }
    if scope.others {
        for s in &catalog.sequences {
            if wild(pattern, s) {
                out.push(Hit {
                    kind: "Sequence",
                    name: s.clone(),
                    detail: String::new(),
                    table: String::new(),
                });
            }
        }
        for (n, k) in &catalog.routines {
            if wild(pattern, n) {
                out.push(Hit {
                    kind: "Routine",
                    name: n.clone(),
                    detail: k.to_lowercase(),
                    table: String::new(),
                });
            }
        }
        for (n, t) in &catalog.triggers {
            if wild(pattern, n) {
                out.push(Hit {
                    kind: "Trigger",
                    name: n.clone(),
                    detail: format!("on {t}"),
                    table: t.clone(),
                });
            }
        }
    }
    out
}

/// The text columns of every table: what a data search can look into.
pub fn text_columns(schema: &Schema, include_views: bool) -> Vec<(String, Vec<String>)> {
    schema
        .tables
        .iter()
        .filter(|t| include_views || t.kind == TableKind::Table)
        .filter_map(|t| {
            let cols: Vec<String> = t
                .columns
                .iter()
                .filter(|c| {
                    let ty = c.data_type.to_lowercase();
                    c.kind == ccl::db::FieldKind::Text
                        && !ty.contains("blob")
                        && !ty.contains("bytea")
                        && !ty.contains("binary")
                        || ty.contains("char")
                        || ty.contains("text")
                        || ty.contains("clob")
                        || ty.contains("string")
                })
                .map(|c| c.name.clone())
                .collect();
            (!cols.is_empty()).then(|| (t.qualified_name(), cols))
        })
        .collect()
}

/// `col LIKE '%needle%'` for the engine (the needle's quotes doubled, its `%`, `_` and `\` escaped).
pub fn like_predicate(e: DbEngine, column: &str, needle: &str) -> String {
    let escaped = needle
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
        .replace('\'', "''");
    let col = e.quote(column);
    let cast = match e {
        DbEngine::Postgres => format!("CAST({col} AS TEXT)"),
        DbEngine::MySql => format!("CAST({col} AS CHAR)"),
        _ => format!("CAST({col} AS TEXT)"),
    };
    // MySQL reads backslash as the default escape character; the others need ESCAPE spelled out.
    match e {
        DbEngine::MySql => format!("{cast} LIKE '%{}%'", escaped.replace('\\', "\\\\")),
        _ => format!("{cast} LIKE '%{escaped}%' ESCAPE '\\'"),
    }
}

/// `SELECT COUNT(*) FROM table WHERE <any column matches>`.
pub fn count_sql(e: DbEngine, table: &str, columns: &[String], needle: &str) -> String {
    let any = columns
        .iter()
        .map(|c| like_predicate(e, c, needle))
        .collect::<Vec<_>>()
        .join("\n   OR ");
    format!("SELECT COUNT(*) FROM {} WHERE {any}", e.quote_table(table))
}

/// `SELECT * FROM table WHERE <column matches>` for the SQL editor (a hit opens it).
pub fn rows_sql(e: DbEngine, table: &str, column: &str, needle: &str) -> String {
    format!(
        "SELECT *\nFROM {}\nWHERE {}\nLIMIT 200;\n",
        e.quote_table(table),
        like_predicate(e, column, needle)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, ForeignKey, IndexInfo, TableInfo};

    fn col(name: &str, ty: &str, kind: FieldKind) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: ty.into(),
            kind,
            nullable: true,
            default: None,
            auto_increment: false,
        }
    }

    fn schema() -> Schema {
        Schema {
            tables: vec![
                TableInfo {
                    name: "customers".into(),
                    columns: vec![
                        col("id", "integer", FieldKind::Integer),
                        col("email", "varchar(80)", FieldKind::Text),
                        col("photo", "blob", FieldKind::Blob),
                    ],
                    indexes: vec![IndexInfo {
                        name: "idx_customers_email".into(),
                        columns: vec!["email".into()],
                        unique: true,
                        primary: false,
                    }],
                    ..Default::default()
                },
                TableInfo {
                    name: "orders".into(),
                    columns: vec![
                        col("id", "integer", FieldKind::Integer),
                        col("customer_id", "integer", FieldKind::Integer),
                        col("note", "text", FieldKind::Text),
                    ],
                    foreign_keys: vec![ForeignKey {
                        name: "fk_orders_customer".into(),
                        columns: vec!["customer_id".into()],
                        ref_table: "customers".into(),
                        ref_columns: vec!["id".into()],
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                TableInfo {
                    name: "order_totals".into(),
                    kind: TableKind::View,
                    columns: vec![col("total", "numeric", FieldKind::Float)],
                    ..Default::default()
                },
            ],
        }
    }

    #[test]
    fn wildcards_anchor_and_plain_text_matches_inside() {
        assert!(wild("cust", "my_customers") && wild("", "x") && wild("CUST", "customers"));
        assert!(
            wild("cust*", "customers") && !wild("cust*", "my_customers"),
            "a wildcard pattern is anchored"
        );
        assert!(
            wild("*mers", "customers")
                && wild("c?stomers", "customers")
                && !wild("c?tomers", "customers")
        );
        assert!(
            wild("*order*", "my_orders_x") && wild("a*b*c", "aXXbYYc") && !wild("a*b*c", "aXXbYY")
        );
    }

    #[test]
    fn find_in_database_looks_at_names_types_and_the_rest() {
        let cat = Catalog {
            sequences: vec!["order_seq".into()],
            routines: vec![("order_total".into(), "FUNCTION".into())],
            triggers: vec![("trg_order_audit".into(), "orders".into())],
            ..Default::default()
        };
        let hits = find_objects(&schema(), &cat, "order", Scope::default());
        let kinds: Vec<(&str, &str)> = hits.iter().map(|h| (h.kind, h.name.as_str())).collect();
        assert!(
            kinds.contains(&("Table", "orders")) && kinds.contains(&("View", "order_totals")),
            "{kinds:?}"
        );
        assert!(
            kinds.contains(&("Foreign key", "fk_orders_customer"))
                && kinds.contains(&("Sequence", "order_seq"))
                && kinds.contains(&("Routine", "order_total"))
                && kinds.contains(&("Trigger", "trg_order_audit")),
            "{kinds:?}"
        );
        let cols = find_objects(&schema(), &cat, "email", Scope::default());
        assert!(
            cols.iter()
                .any(|h| h.kind == "Column" && h.detail.starts_with("varchar(80)  in customers"))
                && cols
                    .iter()
                    .any(|h| h.kind == "Index" && h.detail.starts_with("unique on customers")),
            "{cols:?}"
        );
        let by_type = find_objects(
            &schema(),
            &cat,
            "varchar*",
            Scope {
                types: true,
                columns: false,
                tables: false,
                indexes: false,
                others: false,
            },
        );
        assert_eq!(by_type.len(), 1);
        assert!(find_objects(&schema(), &cat, "zzz", Scope::default()).is_empty());
    }

    #[test]
    fn a_data_search_reads_text_columns_and_escapes_the_needle() {
        let cols = text_columns(&schema(), false);
        assert_eq!(
            cols,
            vec![
                ("customers".to_string(), vec!["email".to_string()]),
                ("orders".to_string(), vec!["note".to_string()])
            ],
            "no blobs, numbers or views"
        );
        let sql = count_sql(
            DbEngine::Sqlite,
            "orders",
            &["note".to_string()],
            "50%_off's",
        );
        assert_eq!(
            sql,
            "SELECT COUNT(*) FROM orders WHERE CAST(note AS TEXT) LIKE '%50\\%\\_off''s%' ESCAPE '\\'"
        );
        let my = like_predicate(DbEngine::MySql, "note", "a_b");
        assert_eq!(my, "CAST(note AS CHAR) LIKE '%a\\\\_b%'", "{my}");
        assert!(
            rows_sql(DbEngine::Postgres, "public.orders", "note", "x")
                .contains("FROM public.orders\nWHERE CAST(note AS TEXT) LIKE '%x%'")
        );
    }
}
