//! Data transfer: tables of one database copied to another, whatever the engines.  The target
//! tables are made from the source's definitions with the types written the way the target
//! writes them ([`crate::sqltools::ddl::convert_table`]), in the order their foreign keys ask
//! for; the rows go over page by page into batched `INSERT`s, in one transaction per table,
//! with progress and cancel.  Binary columns go over as hex: read with the source's hex
//! function, written as the target's binary literal ([`super::blob_literal`]).

use super::import::{ImportPlan, Mode, OnError, Table, import_rows};
use super::{CANCELLED, Db, Progress, Report, begin_sql, hex_expr, kind_of_decl, quote_name};
use crate::sqlrun::result::ColKind;
use crate::sqltools::ddl::{self, TableDef};
use crate::sqltools::dialect::Dialect;

/// One table to copy.
#[derive(Clone, Debug)]
pub struct TableMapping {
    /// The table as the source has it (its columns remember their names).
    pub source: TableDef,
    /// The name it gets in the target (as the target names it).
    pub target: String,
}

#[derive(Clone, Debug)]
pub struct TransferPlan {
    pub tables: Vec<TableMapping>,
    /// Create the target tables (else they exist).
    pub create: bool,
    /// `DELETE` the rows of an existing target table first.
    pub truncate: bool,
    /// Create the source's indexes and foreign keys too (the foreign keys between the copied tables).
    pub with_indexes: bool,
    pub with_foreign_keys: bool,
    pub batch: usize,
    pub on_error: OnError,
}

impl TransferPlan {
    /// Every table of `tables` under its own name.
    pub fn same_names(tables: &[TableDef]) -> TransferPlan {
        TransferPlan {
            tables: tables
                .iter()
                .map(|t| TableMapping {
                    source: t.clone(),
                    target: t.qualified(),
                })
                .collect(),
            create: true,
            truncate: false,
            with_indexes: true,
            with_foreign_keys: true,
            batch: 200,
            on_error: OnError::Stop,
        }
    }
}

/// The tables in the order their foreign keys allow: a table after the tables it references
/// (a cycle is cut where it closes).
pub fn dependency_order(tables: &[TableMapping]) -> Vec<usize> {
    let names: Vec<String> = tables
        .iter()
        .map(|t| t.source.name.to_ascii_lowercase())
        .collect();
    let mut order: Vec<usize> = Vec::new();
    let mut visiting: Vec<usize> = Vec::new();
    fn visit(
        i: usize,
        tables: &[TableMapping],
        names: &[String],
        order: &mut Vec<usize>,
        visiting: &mut Vec<usize>,
    ) {
        if order.contains(&i) || visiting.contains(&i) {
            return;
        }
        visiting.push(i);
        for fk in &tables[i].source.foreign_keys {
            if let Some(j) = names
                .iter()
                .position(|n| *n == fk.ref_table.to_ascii_lowercase())
                && j != i
            {
                visit(j, tables, names, order, visiting);
            }
        }
        visiting.pop();
        order.push(i);
    }
    for i in 0..tables.len() {
        visit(i, tables, &names, &mut order, &mut visiting);
    }
    order
}

/// The definition of the target table for `m`: types converted, renamed, and only the
/// foreign keys and indexes the plan asks for (a key to a table that is not copied, or that
/// is created later, is left out).
pub fn target_def(
    m: &TableMapping,
    from: Dialect,
    to: Dialect,
    plan: &TransferPlan,
    created_before: &[String],
) -> TableDef {
    let mut t = ddl::convert_table(from, to, &m.source);
    let (schema, name) = ccl::db::schema::split_table_name(&m.target);
    t.schema = schema;
    t.name = name;
    for c in &mut t.columns {
        c.original = None;
    }
    if !plan.with_indexes {
        t.indexes.clear();
    }
    let own = m.source.name.clone();
    // DuckDB checks a key against rows of earlier statements only: rows that refer to rows of their own table cannot be copied in batches.
    let self_ok = to != Dialect::DuckDb;
    t.foreign_keys.retain(|fk| {
        plan.with_foreign_keys
            && ((self_ok && fk.ref_table.eq_ignore_ascii_case(&own))
                || created_before
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&fk.ref_table)))
    });
    // Names that were the source's stay unique per database in some engines: let the target choose.
    for fk in &mut t.foreign_keys {
        fk.name.clear();
        // A key follows the table it refers to (itself included) to that table's new name (SQL-25).
        if fk.ref_table.eq_ignore_ascii_case(&own) {
            fk.ref_table = t.name.clone();
            fk.ref_schema = t.schema.clone();
        } else if let Some(other) = plan
            .tables
            .iter()
            .find(|o| o.source.name.eq_ignore_ascii_case(&fk.ref_table))
        {
            let (rs, rn) = ccl::db::schema::split_table_name(&other.target);
            fk.ref_schema = rs;
            fk.ref_table = rn;
        }
    }
    for ix in &mut t.indexes {
        ix.name = ddl::index_name(&t.name, &ix.columns, ix.unique);
    }
    // The comments are the source's.
    t.comment.clear();
    for c in &mut t.columns {
        c.comment.clear();
    }
    t
}

/// What a transfer did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferReport {
    /// `(table, rows copied)`.
    pub tables: Vec<(String, usize)>,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

/// Copies the tables of `plan` from `src` to `dst`.  `Err(CANCELLED)` when `report` said stop
/// (the table being copied is rolled back where the target has transactions).
///
/// With `plan.truncate` (and no `create`) the target tables are emptied first: where the target
/// takes DML in a transaction (all but ODBC) the emptying and the whole copy are one
/// transaction, so a failure leaves the target as it was; on an ODBC target the deletes are
/// permanent and the error says so (SQL-12).
pub fn transfer(
    src: &mut dyn Db,
    dst: &mut dyn Db,
    plan: &TransferPlan,
    report: Report,
) -> Result<TransferReport, String> {
    let dd = dst.dialect();
    let emptying = plan.truncate && !plan.create;
    let single_tx = emptying && dd != Dialect::Generic;
    if single_tx {
        dst.exec(begin_sql(dd))?;
    }
    let r = transfer_tables(src, dst, plan, report, single_tx);
    if single_tx {
        return match r {
            Ok(out) => match dst.exec("COMMIT") {
                Ok(_) => Ok(out),
                Err(e) => {
                    let _ = dst.exec("ROLLBACK");
                    Err(e)
                }
            },
            Err(e) => {
                let _ = dst.exec("ROLLBACK");
                Err(e)
            }
        };
    }
    match r {
        Err(e) if emptying && e != CANCELLED => Err(format!(
            "{e}; the target tables had been emptied before the copy and were not restored"
        )),
        other => other,
    }
}

fn transfer_tables(
    src: &mut dyn Db,
    dst: &mut dyn Db,
    plan: &TransferPlan,
    report: Report,
    single_tx: bool,
) -> Result<TransferReport, String> {
    let (sd, dd) = (src.dialect(), dst.dialect());
    let order = dependency_order(&plan.tables);
    let mut out = TransferReport::default();
    let mut created: Vec<String> = Vec::new();
    let mut done_rows = 0u64;
    // Counting is cheap and tells the progress bar its end.
    let mut total = 0u64;
    for m in &plan.tables {
        let sql = format!(
            "SELECT count(*) FROM {}",
            quote_name(sd, &m.source.qualified())
        );
        if let Ok(r) = src.query(&sql) {
            total += r
                .rows
                .first()
                .and_then(|r| r.first())
                .and_then(|c| c.text.trim().parse::<u64>().ok())
                .unwrap_or(0);
        }
    }
    // Truncating goes from the children to the parents.  (A cancel arrives as the error
    // `CANCELLED`, which callers compare: it is kept as it is.)
    if plan.truncate && !plan.create {
        for &i in order.iter().rev() {
            let m = &plan.tables[i];
            dst.exec(&format!("DELETE FROM {}", quote_name(dd, &m.target)))?;
        }
    }
    for &i in &order {
        let m = &plan.tables[i];
        let def = target_def(m, sd, dd, plan, &created);
        // SQL-25: say which foreign keys of the source are not in the copy, and why.
        if plan.with_foreign_keys && plan.create {
            let own_ok = dd != Dialect::DuckDb;
            for fk in &m.source.foreign_keys {
                let to_self = fk.ref_table.eq_ignore_ascii_case(&m.source.name);
                let earlier = created
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&fk.ref_table));
                if (to_self && own_ok) || earlier {
                    continue;
                }
                let copied = to_self
                    || plan
                        .tables
                        .iter()
                        .any(|o| o.source.name.eq_ignore_ascii_case(&fk.ref_table));
                out.warnings.push(if copied {
                    format!(
                        "{}: the foreign key to {} could not be created (tables refer to each other)",
                        m.source.name, fk.ref_table
                    )
                } else {
                    format!(
                        "{}: the foreign key to {} was left out: that table is not part of the transfer",
                        m.source.name, fk.ref_table
                    )
                });
            }
        }
        let mut table_rows = 0usize;
        // MySQL ends the open transaction at a `CREATE TABLE`: the table is made before it
        // begins, and removed again when the copy fails (SQL-11).
        let ddl_first = plan.create && !ddl::transactional_ddl(dd);
        if ddl_first {
            for stmt in ddl::create_table(dd, &def) {
                dst.exec(&stmt)?;
            }
        }
        if !single_tx {
            dst.exec(begin_sql(dd))?;
        }
        let r = (|| -> Result<(), String> {
            if plan.create && !ddl_first {
                for stmt in ddl::create_table(dd, &def) {
                    dst.exec(&stmt)?;
                }
            }
            let cols: Vec<&crate::sqltools::ddl::ColumnDef> = def.columns.iter().collect();
            // Binary columns are read as hex where the source has a hex function.
            let blob_cols: Vec<usize> = m
                .source
                .columns
                .iter()
                .enumerate()
                .filter(|(_, c)| kind_of_decl(&c.data_type) == ColKind::Blob)
                .map(|(n, _)| n)
                .collect();
            let unreadable: Vec<usize> = if hex_expr(sd, "x").is_some() {
                Vec::new()
            } else {
                blob_cols.clone()
            };
            if !unreadable.is_empty() {
                out.warnings.push(format!("{}: binary columns ({}) are copied as NULL ({} has no hex function the copy knows)", m.source.name, unreadable.iter().map(|&n| cols[n].name.clone()).collect::<Vec<_>>().join(", "), sd.name()));
            }
            let read_col = |n: usize, c: &crate::sqltools::ddl::ColumnDef| {
                let q = sd.quote_ident(&c.name, false);
                match hex_expr(sd, &q).filter(|_| blob_cols.contains(&n)) {
                    Some(e) => format!("{e} AS {q}"),
                    None => q,
                }
            };
            let base_select = format!(
                "SELECT {} FROM {}",
                m.source
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(n, c)| read_col(n, c))
                    .collect::<Vec<_>>()
                    .join(", "),
                quote_name(sd, &m.source.qualified()),
            );
            let order_by: String = {
                if m.source.primary_key.is_empty() {
                    // No key: the columns that can be ordered, by position, so that the pages are
                    // at least deterministic (SQL-10).  Not on an ODBC source (SQL Server cannot
                    // order text/image/xml), nor by types no engine orders.
                    let orderable: Vec<String> = m
                        .source
                        .columns
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| {
                            let t = c.data_type.to_ascii_lowercase();
                            ![
                                "json",
                                "xml",
                                "blob",
                                "bytea",
                                "geometry",
                                "geography",
                                "image",
                            ]
                            .iter()
                            .any(|w| t.contains(w))
                        })
                        .map(|(n, _)| (n + 1).to_string())
                        .collect();
                    if orderable.is_empty() || sd == Dialect::Generic {
                        String::new()
                    } else {
                        out.warnings.push(format!(
                            "{}: no primary key: rows are copied in column order; do not change the table during the copy",
                            m.source.name
                        ));
                        format!(" ORDER BY {}", orderable.join(", "))
                    }
                } else {
                    format!(
                        " ORDER BY {}",
                        m.source
                            .primary_key
                            .iter()
                            .map(|c| sd.quote_ident(c, false))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            };
            let select = format!("{base_select}{order_by}");
            // SQL-10: a table with a primary key of plain types is read by keyset paging.
            let keyed: Option<Vec<String>> = (!m.source.primary_key.is_empty()
                && matches!(
                    sd,
                    Dialect::Postgres | Dialect::MySql | Dialect::Sqlite | Dialect::DuckDb
                ))
            .then(|| {
                m.source
                    .primary_key
                    .iter()
                    .map(|k| {
                        let c = m
                            .source
                            .columns
                            .iter()
                            .find(|c| c.name.eq_ignore_ascii_case(k))?;
                        super::keyset_type(&c.data_type).then(|| c.name.clone())
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .flatten();
            let mut failure: Option<String> = None;
            let mut cancelled = false;
            let mut skipped = 0usize;
            let mut errors: Vec<String> = Vec::new();
            let mut on_page = |rs: &crate::sqlrun::result::ResultSet| -> bool {
                let mut t = Table {
                    columns: def.columns.iter().map(|c| c.name.clone()).collect(),
                    rows: Vec::new(),
                    ..Table::default()
                };
                for r in &rs.rows {
                    // Hex read from a binary column goes in as bytes (`0x` makes it a binary literal).
                    t.rows.push(
                        r.iter()
                            .enumerate()
                            .map(|(n, c)| {
                                if c.null || unreadable.contains(&n) {
                                    None
                                } else if blob_cols.contains(&n) {
                                    Some(format!("0x{}", c.text.trim()))
                                } else {
                                    Some(c.text.clone())
                                }
                            })
                            .collect(),
                    );
                }
                let mut p = ImportPlan::new(
                    &m.target,
                    (0..def.columns.len())
                        .map(|n| (n, def.columns[n].name.clone()))
                        .collect(),
                );
                p.target_types = def.columns.iter().map(|c| c.data_type.clone()).collect();
                p.mode = Mode::Insert;
                p.batch = plan.batch;
                p.on_error = plan.on_error;
                p.atomic = false;
                let mut quiet = |_: &Progress| true;
                // Inside the table's transaction (savepoints let a skipped row not abort it).
                match import_rows(dst, &t, &p, &mut quiet, true) {
                    Ok(im) => {
                        table_rows += im.written;
                        skipped += im.skipped;
                        errors.extend(im.errors);
                    }
                    Err(e) => {
                        failure = Some(e);
                        return false;
                    }
                }
                done_rows += rs.rows.len() as u64;
                if !report(&Progress {
                    done: done_rows,
                    total: Some(total),
                    note: format!("{}: {table_rows} rows", m.source.name),
                }) {
                    cancelled = true;
                    return false;
                }
                true
            };
            match &keyed {
                Some(k) => src.for_each_page_keyed(&base_select, k, 2000, &mut on_page)?,
                None => src.for_each_page_consistent(&select, 2000, &mut on_page)?,
            }
            out.skipped += skipped;
            out.warnings.extend(
                errors
                    .into_iter()
                    .take(20)
                    .map(|e| format!("{}: {e}", m.source.name)),
            );
            if let Some(e) = failure {
                return Err(format!("{}: {e}", m.source.name));
            }
            if cancelled {
                return Err(CANCELLED.into());
            }
            Ok(())
        })();
        match r {
            Ok(()) => {
                if !single_tx && let Err(e) = dst.exec("COMMIT") {
                    let _ = dst.exec("ROLLBACK");
                    return Err(format!("{}: {e}", m.source.name));
                }
            }
            Err(mut e) => {
                if !single_tx {
                    let _ = dst.exec("ROLLBACK");
                    if ddl_first {
                        match dst.exec(&ddl::drop_table(dd, &def.qualified())) {
                            Ok(_) => {
                                if e != CANCELLED {
                                    e.push_str(" (the new table was removed)")
                                }
                            }
                            Err(_) if e != CANCELLED => e.push_str(&format!(
                                " (the new, partly filled table {} was left behind)",
                                def.qualified()
                            )),
                            Err(_) => {}
                        }
                    }
                }
                return Err(e);
            }
        }
        // A serial column continues after the rows copied into it (at 1 when none were).  The
        // table goes quoted: `pg_get_serial_sequence` folds an unquoted name to lower case.
        if dd == Dialect::Postgres {
            for c in def.columns.iter().filter(|c| c.auto_increment) {
                let t = quote_name(dd, &def.qualified());
                let col = dd.quote_ident(&c.name, false);
                let _ = dst.query(&format!("SELECT setval(pg_get_serial_sequence('{}', '{}'), COALESCE(MAX({col}), 0) + 1, false) FROM {t}", t.replace('\'', "''"), c.name.replace('\'', "''")));
            }
        }
        created.push(m.source.name.clone());
        out.tables.push((m.target.clone(), table_rows));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbdata::{RunnerDb, no_report};
    use crate::sqltools::ddl::ColumnDef;

    fn open(path: &std::path::Path) -> RunnerDb {
        RunnerDb::open(
            "sqlite",
            &[("database".to_string(), path.display().to_string())],
        )
        .expect("the SQLite engine")
    }

    #[test]
    fn foreign_keys_follow_renamed_targets() {
        // SQL-25
        let mut customers = TableDef::new("customers");
        customers.columns = vec![ColumnDef::new("id", "integer")];
        let mut orders = TableDef::new("orders");
        orders.columns = vec![
            ColumnDef::new("id", "integer"),
            ColumnDef::new("customer_id", "integer"),
        ];
        orders.foreign_keys = vec![crate::sqltools::ddl::ForeignKeyDef {
            columns: vec!["customer_id".into()],
            ref_table: "customers".into(),
            ref_columns: vec!["id".into()],
            ..Default::default()
        }];
        let mut plan = TransferPlan::same_names(&[customers.clone(), orders.clone()]);
        plan.tables[0].target = "crm_customers".into();
        let def = target_def(
            &plan.tables[1],
            Dialect::Sqlite,
            Dialect::Postgres,
            &plan,
            &["customers".to_string()],
        );
        assert_eq!(def.foreign_keys.len(), 1);
        assert_eq!(def.foreign_keys[0].ref_table, "crm_customers");
    }

    #[test]
    fn binary_columns_are_copied_byte_for_byte() {
        let dir = std::env::temp_dir().join(format!("forge_sql_transfer_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut src = open(&dir.join("src.db"));
        src.exec("CREATE TABLE files (id integer PRIMARY KEY, name text, data blob)")
            .unwrap();
        // A quote, a backslash and a NUL among the bytes; an empty blob is not NULL.
        src.exec("INSERT INTO files VALUES (1, 'a', X'00FF27225C0A'), (2, 'empty', X''), (3, 'none', NULL)").unwrap();
        let mut t = TableDef::new("files");
        t.columns = vec![
            ColumnDef::new("id", "integer"),
            ColumnDef::new("name", "text"),
            ColumnDef::new("data", "blob"),
        ];
        t.primary_key = vec!["id".into()];
        let mut dst = open(&dir.join("dst.db"));
        let r = transfer(
            &mut src,
            &mut dst,
            &TransferPlan::same_names(&[t]),
            &mut no_report(),
        )
        .unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(r.tables, [("files".to_string(), 3)]);
        let rs = dst
            .query("SELECT id, typeof(data), hex(data) FROM files ORDER BY id")
            .unwrap();
        let got: Vec<Vec<String>> = rs
            .rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|c| {
                        if c.null {
                            "NULL".to_string()
                        } else {
                            c.text.clone()
                        }
                    })
                    .collect()
            })
            .collect();
        assert_eq!(
            got,
            [
                ["1", "blob", "00FF27225C0A"],
                ["2", "blob", ""],
                ["3", "null", ""]
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_postgres_column_named_user_is_read_as_a_column() {
        use crate::dbdata::testdb::Rec;
        let mut t = TableDef::new("logins");
        t.columns = vec![
            ColumnDef::new("id", "integer"),
            ColumnDef::new("user", "text"),
        ];
        t.primary_key = vec!["id".into()];
        let (mut src, mut dst) = (Rec::new(Dialect::Postgres), Rec::new(Dialect::Postgres));
        transfer(
            &mut src,
            &mut dst,
            &TransferPlan::same_names(&[t]),
            &mut no_report(),
        )
        .unwrap();
        // Bare, `user` is the name of the login.
        assert!(
            src.log
                .iter()
                .any(|s| s.starts_with("SELECT id, \"user\" FROM logins")),
            "{:?}",
            src.log
        );
        assert!(
            dst.log.iter().any(|s| s.contains("\"user\" text")),
            "{:?}",
            dst.log
        );
    }

    #[test]
    fn hex_is_read_and_written_the_way_each_dialect_does() {
        assert_eq!(crate::dbdata::blob_hex("0x4A0b"), Some("4a0b".into()));
        assert_eq!(crate::dbdata::blob_hex(r"\x00"), Some("00".into()));
        assert_eq!(crate::dbdata::blob_hex("X'ff'"), Some("ff".into()));
        assert_eq!(crate::dbdata::blob_hex("0x"), Some(String::new()));
        assert_eq!(crate::dbdata::blob_hex("(12 bytes)"), None);
        assert_eq!(crate::dbdata::blob_hex("0x123"), None);
        assert!(hex_expr(Dialect::Sqlite, "b").unwrap().contains("IS NULL"));
        assert_eq!(
            hex_expr(Dialect::Postgres, "b").as_deref(),
            Some("encode(b, 'hex')")
        );
        assert_eq!(hex_expr(Dialect::Generic, "b"), None);
    }

    #[test]
    fn a_failed_truncating_transfer_leaves_the_target_rows() {
        // SQL-12
        let dir =
            std::env::temp_dir().join(format!("forge_sql_transfer_trunc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut src = open(&dir.join("src.db"));
        src.exec("CREATE TABLE t (id integer PRIMARY KEY, n integer)")
            .unwrap();
        src.exec("INSERT INTO t VALUES (1, NULL)").unwrap();
        let mut dst = open(&dir.join("dst.db"));
        dst.exec("CREATE TABLE t (id integer PRIMARY KEY, n integer NOT NULL)")
            .unwrap();
        dst.exec("INSERT INTO t VALUES (7, 7), (8, 8)").unwrap();
        let mut def = TableDef::new("t");
        def.columns = vec![
            ColumnDef::new("id", "integer"),
            ColumnDef::new("n", "integer"),
        ];
        def.primary_key = vec!["id".into()];
        let mut plan = TransferPlan::same_names(&[def]);
        plan.create = false;
        plan.truncate = true;
        let r = transfer(&mut src, &mut dst, &plan, &mut no_report());
        assert!(r.is_err(), "the NULL violates NOT NULL");
        let n = dst.query("SELECT count(*) FROM t").unwrap();
        assert_eq!(n.rows[0][0].text, "2", "the target rows are still there");
        let _ = std::fs::remove_dir_all(dir);
    }
}
