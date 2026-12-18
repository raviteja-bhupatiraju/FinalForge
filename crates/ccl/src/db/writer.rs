//! Writing records back with SQL statements, for the SQL engines (SQLite,
//! DuckDB, PostgreSQL, MySQL, ODBC): [`UpdateOptions`] (`UpdateMode`,
//! `KeyFields`, `RefreshMode`, `UpdateTableName`, `CountUpdatedRecords`),
//! an `UpdateSQL`'s own statements, and the unit of work `ApplyUpdates`
//! writes in.
//!
//! Every SQL dataset's storage is wrapped in a [`SqlBackend`].  With the
//! default options the engine writes records itself, as before (by
//! `rowid` or primary key, the database's values read back on insert);
//! otherwise, or for a query with `UpdateTableName` or an `UpdateSQL`,
//! the wrapper writes them with statements on the dataset's connection
//! (`engine::execute`, so it works through the data package too):
//!
//! * the record is found by `KeyFields`, else the persistent fields with
//!   `pfInKey`, else the table's primary key, else SQLite's and DuckDB's
//!   `rowid`;
//! * `upWhereChanged` adds the changed fields' old values to the `WHERE`
//!   of an `UPDATE`, `upWhereAll` every field's with `pfInWhere`
//!   (optimistic locking: someone else's change makes it match nothing,
//!   and `CountUpdatedRecords` says so);
//! * only fields with `pfInUpdate` are written;
//! * `rmAll` reads the record back after each insert and update.
//!
//! `ApplyUpdates` runs in a savepoint (SQLite; PostgreSQL and MySQL inside
//! a transaction) or a transaction of its own (PostgreSQL, MySQL and
//! DuckDB outside one), so the cached changes go in all or none.

use super::engine::{self, Params, param};
use super::updates::{RefreshMode, UpdateMode, UpdateOptions};
use super::{
    Backend, DataSet, Field, FieldKind, FieldValue, ProviderFlag, ProviderFlags, Row, params,
};
use crate::app::App;

/// An `UpdateSQL`'s statements (empty: generated).  Their parameters are
/// `:NEW_field` (the record's new value), `:OLD_field` (its value before
/// the change) and `:field` (the new value).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statements {
    pub insert: String,
    pub modify: String,
    pub delete: String,
    /// Reads one record back (`rmAll`; its `WHERE` with `:OLD_` or plain
    /// parameters of the key).
    pub fetch_row: String,
}

/// What [`Backend::begin_batch`] started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Batch {
    Savepoint,
    Transaction,
}

/// How a record is found.
#[derive(Clone, Debug, PartialEq, Eq)]
enum KeyRef {
    /// By these fields (indices).
    Fields(Vec<usize>),
    /// By the storage's `rowid` (SQLite, DuckDB).
    RowId,
}

/// A SQL dataset's storage, wrapped: see the module docs.
pub struct SqlBackend {
    inner: Box<dyn Backend>,
    engine: String,
    /// The connection's parameters (no dataset ones).
    conn: Params,
    /// The table written to (`UpdateTableName`, else a table dataset's).
    table: String,
    /// The dataset is a query (read-only unless told where to write).
    query: bool,
    options: UpdateOptions,
    /// The persistent fields' `ProviderFlags`, by name.
    flags: Vec<(String, ProviderFlags)>,
    statements: Option<Statements>,
    batch: Option<Batch>,
    names: Vec<String>,
}

/// Wraps `inner`, the storage of dataset `ds` (`engine`; `params` as it
/// was opened with), in a [`SqlBackend`].  An `UpdateSQL` whose
/// `DataSet` is `ds` gives its statements.
pub fn wrap(
    app: &App,
    ds: &dyn DataSet,
    engine: &str,
    params: &[(String, String)],
    inner: Box<dyn Backend>,
) -> Box<dyn Backend> {
    let core = ds.core();
    let options = core.update_options().clone();
    let query = param(params, "kind") != "table";
    let table = match options.update_table_name.trim() {
        "" if query => String::new(),
        "" => param(params, "table").to_string(),
        t => t.to_string(),
    };
    let conn: Params = params
        .iter()
        .filter(|(k, _)| {
            !matches!(k.as_str(), "kind" | "table" | "sql") && !k.starts_with("param:")
        })
        .cloned()
        .collect();
    let flags = ds
        .persistent_fields()
        .iter()
        .map(|f| (f.field_name.clone(), f.ext.provider_flags))
        .collect();
    #[cfg(feature = "db-updatesql")]
    let statements = super::updatesql::statements_for(app, ds.ids().0, ds.ids().1);
    #[cfg(not(feature = "db-updatesql"))]
    let statements = {
        let _ = app;
        None
    };
    Box::new(SqlBackend {
        inner,
        engine: engine.to_string(),
        conn,
        table,
        query,
        options,
        flags,
        statements,
        batch: None,
        names: Vec::new(),
    })
}

/// A whole number read back (`NULL`: none).
fn int_of(v: Option<&FieldValue>) -> Option<i64> {
    v.filter(|v| !v.is_null()).map(FieldValue::as_integer)
}

/// An identifier quoted for `engine`.
fn quote(engine: &str, name: &str) -> String {
    match engine {
        "mysql" => format!("`{}`", name.replace('`', "``")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

/// A table name quoted part by part (`schema.table`), unless it is
/// quoted already.
fn quote_table(engine: &str, table: &str) -> String {
    if table.contains(['"', '`', '[']) {
        return table.to_string();
    }
    table
        .split('.')
        .map(|p| quote(engine, p.trim()))
        .collect::<Vec<_>>()
        .join(".")
}

impl SqlBackend {
    /// Whether records are written with statements here (else the engine
    /// writes them).
    fn generated(&self) -> bool {
        self.statements.is_some()
            || self.options.update_mode != UpdateMode::WhereKeyOnly
            || !self.options.key_fields.trim().is_empty()
            || !self.options.update_table_name.trim().is_empty()
    }

    fn flags_of(&self, i: usize) -> ProviderFlags {
        self.flags
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&self.names[i]))
            .map_or_else(super::fields::default_provider_flags, |(_, f)| *f)
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name.trim()))
    }

    /// How the records are found.
    fn key(&self, row: &Row) -> Result<KeyRef, String> {
        let wanted = super::split_names(&self.options.key_fields.replace(',', ";"));
        if !wanted.is_empty() {
            return wanted
                .iter()
                .map(|n| {
                    self.index_of(n)
                        .ok_or_else(|| format!("KeyFields: no field {n}"))
                })
                .collect::<Result<_, _>>()
                .map(KeyRef::Fields);
        }
        let flagged: Vec<usize> = (0..self.names.len())
            .filter(|&i| self.flags_of(i).contains(ProviderFlag::InKey))
            .collect();
        if !flagged.is_empty() {
            return Ok(KeyRef::Fields(flagged));
        }
        let pk: Vec<usize> = self
            .inner
            .key_fields()
            .iter()
            .filter_map(|n| self.index_of(n))
            .collect();
        if !pk.is_empty() {
            return Ok(KeyRef::Fields(pk));
        }
        if matches!(self.engine.as_str(), "sqlite" | "duckdb") && row.key.is_some() && !self.query {
            return Ok(KeyRef::RowId);
        }
        Err(format!(
            "the records of {} cannot be told apart: set KeyFields (or give the key fields pfInKey)",
            if self.table.is_empty() {
                "the query"
            } else {
                &self.table
            }
        ))
    }

    /// `col = :pN` (or `IS NULL`) for each of `cols` with `values`.
    fn conditions(
        &self,
        cols: &[usize],
        values: &[FieldValue],
        args: &mut Vec<FieldValue>,
    ) -> Vec<String> {
        cols.iter()
            .map(|&k| {
                let c = quote(&self.engine, &self.names[k]);
                if values[k].is_null() {
                    format!("{c} IS NULL")
                } else {
                    args.push(values[k].clone());
                    format!("{c} = :p{}", args.len())
                }
            })
            .collect()
    }

    /// The `WHERE` that finds `old` (by its key, and by `UpdateMode`'s
    /// fields; `new` for an update's changed fields).
    fn where_of(
        &self,
        old: &Row,
        new: Option<&[FieldValue]>,
        kinds: &[Field],
        args: &mut Vec<FieldValue>,
    ) -> Result<String, String> {
        let key = self.key(old)?;
        let mut parts = match &key {
            KeyRef::Fields(cols) => self.conditions(cols, &old.values, args),
            KeyRef::RowId => {
                args.push(FieldValue::Integer(old.key.unwrap_or_default()));
                vec![format!("rowid = :p{}", args.len())]
            }
        };
        let in_key = |i: usize| matches!(&key, KeyRef::Fields(c) if c.contains(&i));
        let comparable = |i: usize| {
            kinds.get(i).is_none_or(|f| f.kind != FieldKind::Blob)
                && self.flags_of(i).contains(ProviderFlag::InWhere)
        };
        let extra: Vec<usize> = match (self.options.update_mode, new) {
            (UpdateMode::WhereKeyOnly, _) => Vec::new(),
            (UpdateMode::WhereChanged, Some(new)) => (0..self.names.len())
                .filter(|&i| !in_key(i) && comparable(i) && old.values.get(i) != new.get(i))
                .collect(),
            (UpdateMode::WhereChanged, None) => Vec::new(),
            (UpdateMode::WhereAll, _) => (0..self.names.len())
                .filter(|&i| !in_key(i) && comparable(i))
                .collect(),
        };
        parts.extend(self.conditions(&extra, &old.values, args));
        Ok(parts.join(" AND "))
    }

    /// Runs `sql` with `args` as `:p1`, `:p2`...: the records it changed.
    fn run(&self, sql: &str, args: &[FieldValue]) -> Result<usize, String> {
        let mut p = self.conn.clone();
        p.extend(
            args.iter()
                .enumerate()
                .map(|(i, v)| (format!("param:p{}", i + 1), params::encode(v))),
        );
        engine::execute(&self.engine, &p, sql)
    }

    /// The rows of `sql` with `args`.
    fn select(
        &self,
        sql: &str,
        args: &[(String, FieldValue)],
    ) -> Result<(Vec<Field>, Vec<Row>), String> {
        let mut p = self.conn.clone();
        p.push(("kind".into(), "query".into()));
        p.push(("sql".into(), sql.into()));
        p.extend(
            args.iter()
                .map(|(n, v)| (format!("param:{n}"), params::encode(v))),
        );
        engine::open(&self.engine, &p)?.load()
    }

    /// Values read back, by name, in this dataset's field order.
    fn by_name(&self, fields: &[Field], row: &Row) -> Vec<FieldValue> {
        self.names
            .iter()
            .map(|n| {
                fields
                    .iter()
                    .position(|f| f.name.eq_ignore_ascii_case(n))
                    .and_then(|k| row.values.get(k).cloned())
                    .unwrap_or(FieldValue::Null)
            })
            .collect()
    }

    fn counted(&self, n: usize, what: &str) -> Result<(), String> {
        if self.options.count_updated_records {
            one_row(n as u64, what)
        } else {
            Ok(())
        }
    }

    /// A generated `UPDATE`/`DELETE` of one record (DB-19): when the records it changes are
    /// counted, it runs inside a savepoint (or transaction) of its own, undone when the count is
    /// not one, so a key that matches several records changes none of them.
    fn run_counted(&mut self, sql: &str, args: &[FieldValue], what: &str) -> Result<(), String> {
        let guard = self.options.count_updated_records && self.batch.is_none();
        let opened = guard && self.begin_batch().unwrap_or(false);
        let n = match self.run(sql, args) {
            Ok(n) => n,
            Err(e) => {
                if opened {
                    let _ = self.end_batch(false);
                }
                return Err(e);
            }
        };
        let r = self.counted(n, what);
        if opened {
            let ended = self.end_batch(r.is_ok());
            if r.is_ok() {
                ended?;
            }
        } else if guard && n > 1 {
            return r.map_err(|e| {
                format!("{e} (the statement was not undone: this engine has no savepoint here)")
            });
        }
        r
    }

    /// A custom statement's parameters: `:NEW_x`, `:OLD_x`, `:x`.
    fn custom_args(
        &self,
        sql: &str,
        old: Option<&[FieldValue]>,
        new: Option<&[FieldValue]>,
    ) -> Result<Vec<(String, FieldValue)>, String> {
        params::param_names(sql)
            .into_iter()
            .map(|name| {
                let upper = name.to_ascii_uppercase();
                let (field, source) = if let Some(f) = upper.strip_prefix("OLD_") {
                    (&name[name.len() - f.len()..], old)
                } else if let Some(f) = upper.strip_prefix("NEW_") {
                    (&name[name.len() - f.len()..], new)
                } else {
                    (name.as_str(), new.or(old))
                };
                let k = self
                    .index_of(field)
                    .ok_or_else(|| format!("UpdateSQL: :{name} names no field"))?;
                Ok((
                    name.clone(),
                    source
                        .and_then(|v| v.get(k).cloned())
                        .unwrap_or(FieldValue::Null),
                ))
            })
            .collect()
    }

    fn run_custom(&self, sql: &str, args: &[(String, FieldValue)]) -> Result<usize, String> {
        let mut p = self.conn.clone();
        p.extend(
            args.iter()
                .map(|(n, v)| (format!("param:{n}"), params::encode(v))),
        );
        engine::execute(&self.engine, &p, sql)
    }

    fn table_sql(&self) -> Result<String, String> {
        if self.table.trim().is_empty() {
            return Err(
                "set UpdateTableName (the table to write the query's records to) or an UpdateSQL"
                    .into(),
            );
        }
        Ok(quote_table(&self.engine, &self.table))
    }

    /// The new record as stored, after an insert of `new` (`None` when the
    /// engine cannot say): `(rowid, values)`.
    fn inserted(
        &self,
        sql: &str,
        args: &[FieldValue],
        new: &[FieldValue],
    ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
        let named: Vec<(String, FieldValue)> = args
            .iter()
            .enumerate()
            .map(|(i, v)| (format!("p{}", i + 1), v.clone()))
            .collect();
        match self.engine.as_str() {
            // `RETURNING` (SQLite 3.35, PostgreSQL): the record as stored.
            "sqlite" | "postgres" => {
                let with_rowid = self.engine == "sqlite" && !self.query;
                let ret = if with_rowid {
                    " RETURNING rowid AS ccl_rowid, *"
                } else {
                    " RETURNING *"
                };
                let (f, rows) = self.select(&format!("{sql}{ret}"), &named)?;
                let Some(r) = rows.into_iter().next() else {
                    return Ok((None, None));
                };
                let key = if with_rowid {
                    int_of(r.values.first())
                } else {
                    None
                };
                let skip = usize::from(with_rowid);
                let row = Row {
                    key: None,
                    values: r.values[skip..].to_vec(),
                };
                Ok((key, Some(self.by_name(&f[skip..], &row))))
            }
            "duckdb" => {
                let (f, rows) = self.select(&format!("{sql} RETURNING *"), &named)?;
                let key = if self.query {
                    None
                } else {
                    int_of(
                        self.select(
                            &format!("SELECT max(rowid) FROM {}", self.table_sql()?),
                            &[],
                        )?
                        .1
                        .first()
                        .and_then(|r| r.values.first()),
                    )
                };
                Ok((key, rows.into_iter().next().map(|r| self.by_name(&f, &r))))
            }
            "mysql" => {
                self.run(sql, args)?;
                let id = int_of(
                    self.select("SELECT LAST_INSERT_ID()", &[])?
                        .1
                        .first()
                        .and_then(|r| r.values.first()),
                );
                // The generated key goes into the key field left empty, then
                // the record is read back by it.
                let mut row = Row {
                    key: None,
                    values: new.to_vec(),
                };
                if let (Some(id), Ok(KeyRef::Fields(k))) = (id, self.key(&row))
                    && let [k] = k[..]
                    && row.values[k].is_null()
                {
                    row.values[k] = FieldValue::Integer(id);
                }
                Ok((None, Some(self.fetch(&row)?.unwrap_or(row.values))))
            }
            _ => {
                self.run(sql, args)?;
                Ok((None, None))
            }
        }
    }
    /// The record `row` as stored now, read by its key (`FetchRowSQL`
    /// when an `UpdateSQL` has one); `None` when it cannot be found.
    fn fetch(&self, row: &Row) -> Result<Option<Vec<FieldValue>>, String> {
        if let Some(s) = self
            .statements
            .as_ref()
            .filter(|s| !s.fetch_row.trim().is_empty())
        {
            let sql = s.fetch_row.clone();
            let args = self.custom_args(&sql, Some(&row.values), Some(&row.values))?;
            let (f, rows) = self.select(&sql, &args)?;
            return Ok(rows.first().map(|r| self.by_name(&f, r)));
        }
        let Ok(table) = self.table_sql() else {
            return Ok(None);
        };
        let key = match self.key(row) {
            Ok(k) => k,
            Err(_) => return Ok(None),
        };
        let mut args = Vec::new();
        let w = match &key {
            KeyRef::Fields(cols) => self.conditions(cols, &row.values, &mut args).join(" AND "),
            KeyRef::RowId => {
                args.push(FieldValue::Integer(row.key.unwrap_or_default()));
                "rowid = :p1".to_string()
            }
        };
        let named: Vec<(String, FieldValue)> = args
            .iter()
            .enumerate()
            .map(|(i, v)| (format!("p{}", i + 1), v.clone()))
            .collect();
        let (f, rows) = self.select(&format!("SELECT * FROM {table} WHERE {w}"), &named)?;
        Ok(rows.first().map(|r| self.by_name(&f, r)))
    }
}

impl Backend for SqlBackend {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        let (fields, rows) = self.inner.load()?;
        self.names = fields.iter().map(|f| f.name.clone()).collect();
        Ok((fields, rows))
    }
    fn writable(&self) -> bool {
        if self.query {
            self.statements.is_some() || !self.table.trim().is_empty()
        } else {
            self.inner.writable() || self.generated()
        }
    }
    fn whole_table(&self) -> bool {
        self.inner.whole_table()
    }
    fn reloads(&self) -> bool {
        self.inner.reloads()
    }
    fn write_all(&mut self, fields: &[Field], rows: &[Row]) -> Result<(), String> {
        self.inner.write_all(fields, rows)
    }
    fn key_fields(&self) -> Vec<String> {
        self.inner.key_fields()
    }
    #[cfg(feature = "db-fetch")]
    fn open_cursor(
        &mut self,
        spec: &super::fetch::FetchSpec,
    ) -> Result<Option<super::fetch::OpenedCursor>, String> {
        let r = self.inner.open_cursor(spec)?;
        if let Some((fields, _)) = &r {
            self.names = fields.iter().map(|f| f.name.clone()).collect();
        }
        Ok(r)
    }
    #[cfg(feature = "db-fetch")]
    fn fetch_blob(
        &mut self,
        fields: &[Field],
        row: &Row,
        field: usize,
    ) -> Result<FieldValue, String> {
        self.inner.fetch_blob(fields, row, field)
    }

    fn update(&mut self, fields: &[Field], old: &Row, new: &[FieldValue]) -> Result<(), String> {
        if let Some(s) = self
            .statements
            .as_ref()
            .filter(|s| !s.modify.trim().is_empty())
        {
            let args = self.custom_args(&s.modify, Some(&old.values), Some(new))?;
            let n = self.run_custom(&s.modify.clone(), &args)?;
            return self.counted(n, "update");
        }
        if !self.generated() {
            return self.inner.update(fields, old, new);
        }
        let table = self.table_sql()?;
        let mut args = Vec::new();
        let set: Vec<String> = (0..self.names.len())
            .filter(|&i| {
                old.values.get(i) != new.get(i) && self.flags_of(i).contains(ProviderFlag::InUpdate)
            })
            .map(|i| {
                args.push(new[i].clone());
                format!("{} = :p{}", quote(&self.engine, &self.names[i]), args.len())
            })
            .collect();
        if set.is_empty() {
            return Ok(());
        }
        let w = self.where_of(old, Some(new), fields, &mut args)?;
        self.run_counted(
            &format!("UPDATE {table} SET {} WHERE {w}", set.join(", ")),
            &args,
            "update",
        )
    }

    fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
        self.insert_returning(fields, new).map(|(k, _)| k)
    }

    fn insert_returning(
        &mut self,
        fields: &[Field],
        new: &[FieldValue],
    ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
        if let Some(s) = self
            .statements
            .as_ref()
            .filter(|s| !s.insert.trim().is_empty())
        {
            let args = self.custom_args(&s.insert, None, Some(new))?;
            self.run_custom(&s.insert.clone(), &args)?;
            return Ok((None, None));
        }
        if !self.generated() {
            return self.inner.insert_returning(fields, new);
        }
        let table = self.table_sql()?;
        let given: Vec<usize> = (0..self.names.len())
            .filter(|&i| !new[i].is_null() && self.flags_of(i).contains(ProviderFlag::InUpdate))
            .collect();
        let args: Vec<FieldValue> = given.iter().map(|&i| new[i].clone()).collect();
        let sql = if given.is_empty() {
            format!("INSERT INTO {table} DEFAULT VALUES")
        } else {
            let cols = given
                .iter()
                .map(|&i| quote(&self.engine, &self.names[i]))
                .collect::<Vec<_>>()
                .join(", ");
            let marks = (1..=given.len())
                .map(|n| format!(":p{n}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("INSERT INTO {table} ({cols}) VALUES ({marks})")
        };
        if self.options.refresh_mode == RefreshMode::Manual {
            self.run(&sql, &args)?;
            return Ok((None, None));
        }
        self.inserted(&sql, &args, new)
    }

    fn delete(&mut self, fields: &[Field], row: &Row) -> Result<(), String> {
        if let Some(s) = self
            .statements
            .as_ref()
            .filter(|s| !s.delete.trim().is_empty())
        {
            let args = self.custom_args(&s.delete, Some(&row.values), None)?;
            let n = self.run_custom(&s.delete.clone(), &args)?;
            return self.counted(n, "delete");
        }
        if !self.generated() {
            return self.inner.delete(fields, row);
        }
        let table = self.table_sql()?;
        let mut args = Vec::new();
        let w = self.where_of(row, None, fields, &mut args)?;
        self.run_counted(&format!("DELETE FROM {table} WHERE {w}"), &args, "delete")
    }

    fn refresh_row(
        &mut self,
        _fields: &[Field],
        row: &Row,
    ) -> Result<Option<Vec<FieldValue>>, String> {
        self.fetch(row)
    }

    fn begin_batch(&mut self) -> Result<bool, String> {
        // The statements must reach the dataset's own connection: a shared
        // one (its key).
        if param(&self.conn, "connection").is_empty() || self.batch.is_some() {
            return Ok(false);
        }
        let sp = "SAVEPOINT ccl_apply";
        self.batch = match self.engine.as_str() {
            "sqlite" => self.run(sp, &[]).ok().map(|_| Batch::Savepoint),
            // A savepoint inside the program's transaction, else one of its own.
            "postgres" => match self.run(sp, &[]) {
                Ok(_) => Some(Batch::Savepoint),
                Err(_) => self.run("BEGIN", &[]).ok().map(|_| Batch::Transaction),
            },
            "mysql" => {
                let inside = int_of(
                    self.select("SELECT @@in_transaction", &[])?
                        .1
                        .first()
                        .and_then(|r| r.values.first()),
                )
                .unwrap_or(0)
                    != 0;
                if inside {
                    self.run(sp, &[]).ok().map(|_| Batch::Savepoint)
                } else {
                    self.run("START TRANSACTION", &[])
                        .ok()
                        .map(|_| Batch::Transaction)
                }
            }
            // No savepoints: a transaction unless one is open already.
            "duckdb" => self
                .run("BEGIN TRANSACTION", &[])
                .ok()
                .map(|_| Batch::Transaction),
            _ => None,
        };
        Ok(self.batch.is_some())
    }

    fn end_batch(&mut self, commit: bool) -> Result<(), String> {
        let Some(b) = self.batch.take() else {
            return Ok(());
        };
        match (b, commit) {
            (Batch::Savepoint, true) => self.run("RELEASE SAVEPOINT ccl_apply", &[]).map(|_| ()),
            (Batch::Savepoint, false) => {
                let r = self.run("ROLLBACK TO SAVEPOINT ccl_apply", &[]);
                let _ = self.run("RELEASE SAVEPOINT ccl_apply", &[]);
                r.map(|_| ())
            }
            (Batch::Transaction, true) => self.run("COMMIT", &[]).map(|_| ()),
            (Batch::Transaction, false) => self.run("ROLLBACK", &[]).map(|_| ()),
        }
    }
}

/// A statement changed `n` records where one was meant: the error.
#[allow(dead_code)]
pub(crate) fn one_row(n: u64, what: &str) -> Result<(), String> {
    match n {
        1 => Ok(()),
        0 => Err(format!(
            "the record to {what} was not found: another user changed or deleted it"
        )),
        n => Err(format!(
            "{n} records matched the key of the record to {what}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_quoted_per_engine() {
        assert_eq!(quote("sqlite", "a\"b"), "\"a\"\"b\"");
        assert_eq!(quote("mysql", "a`b"), "`a``b`");
        assert_eq!(
            quote_table("postgres", "sales.orders"),
            "\"sales\".\"orders\""
        );
        assert_eq!(quote_table("postgres", "\"Odd.Name\""), "\"Odd.Name\"");
    }
}
