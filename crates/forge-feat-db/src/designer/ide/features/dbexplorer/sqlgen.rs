//! The SQL the Database Explorer writes for an object (DBeaver's *Generate SQL*): statements
//! for a table or view of a known column list, per dialect.  Pure text, so it is tested without
//! a database; the explorer opens the result in a SQL script, or runs it after a preview.

use ccl::db::schema::{TableInfo, TableKind};

use crate::designer::dbmodule::DbEngine;
use crate::sqltools::ddl::{self, TableDef};
use crate::sqltools::dialect::Dialect;

pub fn dialect(e: DbEngine) -> Dialect {
    match e {
        DbEngine::Sqlite => Dialect::Sqlite,
        DbEngine::Postgres => Dialect::Postgres,
        DbEngine::MySql => Dialect::MySql,
        DbEngine::Odbc => Dialect::Generic,
    }
}

/// What can be generated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Select,
    Insert,
    Update,
    Delete,
    Upsert,
    Ddl,
    Drop,
    Truncate,
}

impl Kind {
    pub const ALL: [(Kind, &'static str); 8] = [
        (Kind::Select, "SELECT"),
        (Kind::Insert, "INSERT"),
        (Kind::Update, "UPDATE"),
        (Kind::Delete, "DELETE"),
        (Kind::Upsert, "INSERT or UPDATE (upsert)"),
        (Kind::Ddl, "DDL (CREATE)"),
        (Kind::Drop, "DROP"),
        (Kind::Truncate, "TRUNCATE (delete all rows)"),
    ];
}

fn is_view(t: &TableInfo) -> bool {
    t.kind == TableKind::View
}

/// The columns a statement writes: not the ones the database fills in.
fn writable(t: &TableInfo) -> Vec<&str> {
    let w: Vec<&str> = t
        .columns
        .iter()
        .filter(|c| !c.auto_increment)
        .map(|c| c.name.as_str())
        .collect();
    if w.is_empty() {
        t.columns.iter().map(|c| c.name.as_str()).collect()
    } else {
        w
    }
}

/// `col = :col` for every key column (every column when there is no key).
fn key_where(e: DbEngine, t: &TableInfo) -> String {
    let key: Vec<&str> = if t.primary_key.is_empty() {
        t.columns.iter().map(|c| c.name.as_str()).collect()
    } else {
        t.primary_key.iter().map(String::as_str).collect()
    };
    key.iter()
        .map(|c| format!("{} = :{}", e.quote(c), param(c)))
        .collect::<Vec<_>>()
        .join("\n  AND ")
}

/// A placeholder name for a column (letters, digits and underscores).
fn param(c: &str) -> String {
    let p: String = c
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if p.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("p_{p}")
    } else {
        p
    }
}

/// The statement(s) of `kind` for table `t` of an `e` database, as SQL text.
pub fn generate(kind: Kind, e: DbEngine, t: &TableInfo) -> String {
    let name = e.quote_table(&t.qualified_name());
    let cols = |names: &[&str]| {
        names
            .iter()
            .map(|c| e.quote(c))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let all: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
    match kind {
        Kind::Select => format!(
            "SELECT {}\nFROM {name};\n",
            if all.is_empty() {
                "*".to_string()
            } else {
                cols(&all).replace(", ", ",\n       ")
            }
        ),
        Kind::Insert => {
            let w = writable(t);
            format!(
                "INSERT INTO {name} ({})\nVALUES ({});\n",
                cols(&w),
                w.iter()
                    .map(|c| format!(":{}", param(c)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Kind::Update => {
            let w: Vec<&str> = writable(t)
                .into_iter()
                .filter(|c| !t.primary_key.iter().any(|k| k.eq_ignore_ascii_case(c)))
                .collect();
            let w = if w.is_empty() { writable(t) } else { w };
            format!(
                "UPDATE {name}\nSET {}\nWHERE {};\n",
                w.iter()
                    .map(|c| format!("{} = :{}", e.quote(c), param(c)))
                    .collect::<Vec<_>>()
                    .join(",\n    "),
                key_where(e, t)
            )
        }
        Kind::Delete => format!("DELETE FROM {name}\nWHERE {};\n", key_where(e, t)),
        Kind::Upsert => {
            let w = writable(t);
            let insert = format!(
                "INSERT INTO {name} ({})\nVALUES ({})",
                cols(&w),
                w.iter()
                    .map(|c| format!(":{}", param(c)))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            let others: Vec<&str> = w
                .iter()
                .copied()
                .filter(|c| !t.primary_key.iter().any(|k| k.eq_ignore_ascii_case(c)))
                .collect();
            if t.primary_key.is_empty() || others.is_empty() {
                return format!(
                    "{insert};\n-- an upsert needs a primary key and a column to update\n"
                );
            }
            match e {
                DbEngine::MySql => format!(
                    "{insert}\nON DUPLICATE KEY UPDATE {};\n",
                    others
                        .iter()
                        .map(|c| format!("{0} = VALUES({0})", e.quote(c)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                DbEngine::Odbc => {
                    let src = w
                        .iter()
                        .map(|c| format!(":{} AS {}", param(c), e.quote(c)))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let on = t
                        .primary_key
                        .iter()
                        .map(|k| format!("t.{0} = s.{0}", e.quote(k)))
                        .collect::<Vec<_>>()
                        .join(" AND ");
                    format!(
                        "MERGE INTO {name} AS t\nUSING (SELECT {src}) AS s\nON {on}\nWHEN MATCHED THEN UPDATE SET {}\nWHEN NOT MATCHED THEN INSERT ({}) VALUES ({});\n",
                        others
                            .iter()
                            .map(|c| format!("{0} = s.{0}", e.quote(c)))
                            .collect::<Vec<_>>()
                            .join(", "),
                        cols(&w),
                        w.iter()
                            .map(|c| format!("s.{}", e.quote(c)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
                _ => format!(
                    "{insert}\nON CONFLICT ({}) DO UPDATE SET {};\n",
                    cols(&t.primary_key.iter().map(String::as_str).collect::<Vec<_>>()),
                    others
                        .iter()
                        .map(|c| format!("{0} = excluded.{0}", e.quote(c)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            }
        }
        Kind::Ddl => {
            if is_view(t) {
                return format!(
                    "-- the definition of the view {name} is read from the database (Properties > DDL)\n"
                );
            }
            let mut s = ddl::create_table(dialect(e), &TableDef::from_info(t)).join(";\n");
            s.push_str(";\n");
            s
        }
        Kind::Drop => format!(
            "DROP {} {name};\n",
            if is_view(t) { "VIEW" } else { "TABLE" }
        ),
        Kind::Truncate => truncate(e, &name),
    }
}

/// Deleting every row of a table: `TRUNCATE` where the engine has it, else `DELETE`.
pub fn truncate(e: DbEngine, quoted_table: &str) -> String {
    match e {
        DbEngine::Sqlite => format!("DELETE FROM {quoted_table};\n"),
        _ => format!("TRUNCATE TABLE {quoted_table};\n"),
    }
}

/// Renaming a table (`new` is a bare name).
pub fn rename_table(e: DbEngine, t: &TableInfo, new: &str) -> String {
    let (old, new_q) = (e.quote_table(&t.qualified_name()), e.quote(new));
    match e {
        DbEngine::MySql => format!("RENAME TABLE {old} TO {new_q}"),
        _ if is_view(t) && e == DbEngine::Postgres => format!("ALTER VIEW {old} RENAME TO {new_q}"),
        _ => format!("ALTER TABLE {old} RENAME TO {new_q}"),
    }
}

/// Copying a table with its rows under another name: the structure first, then the rows.
pub fn duplicate_table(e: DbEngine, t: &TableInfo, new: &str) -> Vec<String> {
    let mut def = TableDef::from_info(t);
    def.name = new.to_string();
    // The copy's own constraint names: the designer derives them from the table's name.
    for fk in &mut def.foreign_keys {
        fk.name = String::new();
    }
    for i in &mut def.indexes {
        i.name = String::new();
    }
    let mut out = ddl::create_table(dialect(e), &def);
    let cols = t
        .columns
        .iter()
        .map(|c| e.quote(&c.name))
        .collect::<Vec<_>>()
        .join(", ");
    out.push(format!(
        "INSERT INTO {} ({cols}) SELECT {cols} FROM {}",
        e.quote_table(&def.qualified()),
        e.quote_table(&t.qualified_name())
    ));
    out
}

/// The maintenance commands the engine has for `table` (or the whole database): `(caption, statement)`.
pub fn maintenance(e: DbEngine, table: Option<&str>) -> Vec<(&'static str, String)> {
    let q = table.map(|t| e.quote_table(t));
    let on = |sql: &str| match &q {
        Some(t) => format!("{sql} {t}"),
        None => sql.to_string(),
    };
    match e {
        DbEngine::Sqlite => vec![
            ("Analyze", on("ANALYZE")),
            ("Reindex", on("REINDEX")),
            ("Vacuum (the whole database)", "VACUUM".into()),
            ("Integrity check", "PRAGMA integrity_check".into()),
            ("Optimize", "PRAGMA optimize".into()),
        ],
        DbEngine::Postgres => vec![
            ("Vacuum", on("VACUUM")),
            ("Vacuum analyze", on("VACUUM ANALYZE")),
            ("Analyze", on("ANALYZE")),
            (
                "Reindex",
                match &q {
                    Some(t) => format!("REINDEX TABLE {t}"),
                    None => "REINDEX DATABASE CURRENT_DATABASE".into(),
                },
            ),
        ],
        DbEngine::MySql => match &q {
            Some(t) => vec![
                ("Analyze", format!("ANALYZE TABLE {t}")),
                ("Optimize", format!("OPTIMIZE TABLE {t}")),
                ("Check", format!("CHECK TABLE {t}")),
                ("Checksum", format!("CHECKSUM TABLE {t}")),
            ],
            None => Vec::new(),
        },
        DbEngine::Odbc => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, ForeignKey};

    fn col(name: &str, ty: &str, auto: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: ty.into(),
            kind: FieldKind::Text,
            nullable: true,
            default: None,
            auto_increment: auto,
        }
    }

    fn orders() -> TableInfo {
        TableInfo {
            name: "orders".into(),
            columns: vec![
                col("id", "integer", true),
                col("customer_id", "integer", false),
                col("total", "numeric(10,2)", false),
                col("order date", "date", false),
            ],
            primary_key: vec!["id".into()],
            foreign_keys: vec![ForeignKey {
                columns: vec!["customer_id".into()],
                ref_table: "customers".into(),
                ref_columns: vec!["id".into()],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn statements_use_the_key_the_placeholders_and_the_dialect() {
        let t = orders();
        let sel = generate(Kind::Select, DbEngine::Postgres, &t);
        assert!(
            sel.starts_with("SELECT id,\n       customer_id,")
                && sel.contains("\"order date\"")
                && sel.trim_end().ends_with("FROM orders;"),
            "{sel}"
        );
        let ins = generate(Kind::Insert, DbEngine::Sqlite, &t);
        assert!(
            ins.contains("(customer_id, total, \"order date\")")
                && ins.contains(":customer_id, :total, :order_date")
                && !ins.contains(":id"),
            "the generated key is left to the database: {ins}"
        );
        let upd = generate(Kind::Update, DbEngine::MySql, &t);
        assert!(upd.contains("SET customer_id = :customer_id,\n    total = :total,\n    `order date` = :order_date\nWHERE id = :id;"), "{upd}");
        assert_eq!(
            generate(Kind::Delete, DbEngine::Sqlite, &t),
            "DELETE FROM orders\nWHERE id = :id;\n"
        );
        let up_pg = generate(Kind::Upsert, DbEngine::Postgres, &t);
        assert!(
            up_pg.contains("ON CONFLICT (id) DO UPDATE SET customer_id = excluded.customer_id"),
            "{up_pg}"
        );
        let up_my = generate(Kind::Upsert, DbEngine::MySql, &t);
        assert!(
            up_my.contains("ON DUPLICATE KEY UPDATE customer_id = VALUES(customer_id)"),
            "{up_my}"
        );
        let up_odbc = generate(Kind::Upsert, DbEngine::Odbc, &t);
        assert!(
            up_odbc.starts_with("MERGE INTO orders AS t\nUSING (SELECT")
                && up_odbc.contains("WHEN MATCHED THEN UPDATE SET"),
            "{up_odbc}"
        );
        assert_eq!(
            generate(Kind::Drop, DbEngine::Sqlite, &t),
            "DROP TABLE orders;\n"
        );
        assert_eq!(
            generate(Kind::Truncate, DbEngine::Sqlite, &t),
            "DELETE FROM orders;\n"
        );
        assert_eq!(
            generate(Kind::Truncate, DbEngine::Postgres, &t),
            "TRUNCATE TABLE orders;\n"
        );
        let nokey = TableInfo {
            name: "log".into(),
            columns: vec![col("at", "text", false), col("msg", "text", false)],
            ..Default::default()
        };
        assert_eq!(
            generate(Kind::Delete, DbEngine::Sqlite, &nokey),
            "DELETE FROM log\nWHERE at = :at\n  AND msg = :msg;\n",
            "no key: every column"
        );
        assert!(generate(Kind::Upsert, DbEngine::Sqlite, &nokey).contains("needs a primary key"));
    }

    #[test]
    fn ddl_rename_duplicate_and_maintenance_are_the_dialects() {
        let t = orders();
        let ddl = generate(Kind::Ddl, DbEngine::Sqlite, &t);
        assert!(
            ddl.contains("CREATE TABLE orders") && ddl.contains("FOREIGN KEY")
                || ddl.contains("REFERENCES"),
            "{ddl}"
        );
        assert_eq!(
            rename_table(DbEngine::Sqlite, &t, "orders_old"),
            "ALTER TABLE orders RENAME TO orders_old"
        );
        assert_eq!(
            rename_table(DbEngine::MySql, &t, "orders_old"),
            "RENAME TABLE orders TO orders_old"
        );
        let copy = duplicate_table(DbEngine::Sqlite, &t, "orders_copy");
        assert!(copy[0].contains("CREATE TABLE orders_copy"), "{copy:?}");
        assert_eq!(
            copy.last().unwrap(),
            "INSERT INTO orders_copy (id, customer_id, total, \"order date\") SELECT id, customer_id, total, \"order date\" FROM orders"
        );
        let m = maintenance(DbEngine::Postgres, Some("public.orders"));
        assert!(
            m.iter().any(|(_, s)| s == "VACUUM public.orders")
                && m.iter().any(|(_, s)| s == "REINDEX TABLE public.orders"),
            "{m:?}"
        );
        assert!(maintenance(DbEngine::MySql, None).is_empty());
        assert!(
            maintenance(DbEngine::MySql, Some("orders"))
                .iter()
                .any(|(_, s)| s == "OPTIMIZE TABLE orders")
        );
        let view = TableInfo {
            name: "v".into(),
            kind: TableKind::View,
            columns: vec![col("a", "text", false)],
            ..Default::default()
        };
        assert_eq!(
            generate(Kind::Drop, DbEngine::Sqlite, &view),
            "DROP VIEW v;\n"
        );
        assert_eq!(
            rename_table(DbEngine::Postgres, &view, "w"),
            "ALTER VIEW v RENAME TO w"
        );
    }
}
