//! The query dataset every SQL engine's component class shares
//! ([`query_component!`]).  Only the macro lives here: it adds no code of
//! its own, so this module is compiled whatever engine features are on,
//! and each engine's classes (`SQLiteQuery`, `PostgreSQLQuery`...) are
//! compiled only with their engine (see `db-classes` in the `ccl` crate's
//! `Cargo.toml`).
#![cfg_attr(
    not(any(
        feature = "db-classes",
        all(feature = "db-sqlite", feature = "db-csv", feature = "db-parquet", feature = "db-postgres", feature = "db-mysql", feature = "db-odbc")
    )),
    // What only an engine's classes use goes unused in a program without
    // them (the linker drops it): that is the point of gating them.
    allow(dead_code, unused_macros, unused_imports)
)]

/// Declares a query dataset of `engine`: `SQL`, `Params`, `DataSource`
/// (its parameters from a master), `ExecSQL`, `RowsAffected`, `Prepare`;
/// FireDAC's `Macros` (`db-macros`: `&name`/`!name` and escape sequences
/// in `SQL`), `RecsMax`/`RecsSkip` (a page of the rows) and, with
/// `db-array-dml`, `ExecuteArray` (one statement for many rows).
macro_rules! query_component {
    ($(#[$m:meta])* $name:ident, $class:literal, $engine:literal, $params:path) => {
        $crate::db::data_set_component! {
            $(#[$m])*
            $name, $class {
                connection: Option<$crate::component::ComponentId> = None,
                /// `SQL`: the statement's lines.
                sql: Vec<String> = Vec::new(),
                /// `Params`: the `:name` parameters of `SQL`.
                params: $crate::collection::Collection<$crate::db::Param> = $crate::collection::Collection::new(),
                /// `DataSource`: a master whose current record gives the
                /// parameters their values (by name).
                data_source: Option<$crate::component::ComponentId> = None,
                /// `ParamCheck`: `SQL` makes the parameters.
                param_check: bool = true,
                /// `RowsAffected` by the last `ExecSQL`.
                rows_affected: usize = 0,
                /// `Prepared`.
                prepared: bool = false,
                /// The master record's values (from `DataSource`).
                master_values: Vec<(String, $crate::db::FieldValue)> = Vec::new(),
                /// `Macros`: the `&name` and `!name` macros of `SQL`.
                macros: $crate::collection::Collection<$crate::db::Macro> = $crate::collection::Collection::new(),
                /// `MacroCheck`: `SQL` makes the macros (FireDAC's
                /// `MacroCreate`).
                macro_check: bool = true,
                /// `RecsMax`: at most this many rows (0: all).
                recs_max: usize = 0,
                /// `RecsSkip`: the rows skipped first.
                recs_skip: usize = 0,
            }
            published {
                Connection: Ref { get(s) s.connection; set(s, v) s.connection = v; }
                SQL: Strings { get(s) s.sql.clone(); set(s, v) s.set_sql(v); }
                ParamCheck: Bool { get(s) s.param_check; set(s, v) s.param_check = v; }
                Params: Collection (params);
                DataSource: Ref { get(s) s.data_source; set(s, v) s.data_source = v; }
                MacroCheck: Bool { get(s) s.macro_check; set(s, v) s.macro_check = v; }
                Macros: Collection (macros);
                RecsMax: Int { get(s) s.recs_max as i64; set(s, v) { let v: i64 = v; s.recs_max = v.max(0) as usize; }; }
                RecsSkip: Int { get(s) s.recs_skip as i64; set(s, v) { let v: i64 = v; s.recs_skip = v.max(0) as usize; }; }
            }
        }

        impl $name {
            /// `SQL := lines` (with `ParamCheck`, the parameters follow).
            pub fn set_sql(&mut self, lines: Vec<String>) {
                self.sql = lines;
                self.prepared = false;
                if self.param_check {
                    let kept = $crate::db::params::refresh(&self.params.iter().cloned().collect::<Vec<_>>(), &self.sql.join("\n"));
                    self.params.clear();
                    for p in kept {
                        self.params.push(p);
                    }
                }
                if self.macro_check {
                    let kept = $crate::db::params::refresh_macros(&self.macros.iter().cloned().collect::<Vec<_>>(), &self.sql.join("\n"));
                    self.macros.clear();
                    for m in kept {
                        self.macros.push(m);
                    }
                }
            }
            /// `MacroByName`: macro `name` (added when `SQL` has no such
            /// macro yet).
            pub fn macro_by_name(&mut self, name: &str) -> &mut $crate::db::Macro {
                let i = match self.macros.iter().position(|m| m.name.eq_ignore_ascii_case(name)) {
                    Some(i) => i,
                    None => self.macros.push($crate::db::Macro::new(name)),
                };
                self.macros.get_mut(i).unwrap()
            }
            /// `SQL` as the engine runs it: its macros and escape
            /// sequences expanded.
            pub fn expanded_sql(&self) -> Result<String, String> {
                let sql = self.sql.join("\n");
                if sql.trim().is_empty() {
                    return Err("SQL is empty".into());
                }
                $crate::db::params::expand_sql($engine, &sql, &self.macros.iter().cloned().collect::<Vec<_>>())
            }
            /// `RecsMax`/`RecsSkip`: a page of the rows (`max` 0: all).
            pub fn set_page(&mut self, max: usize, skip: usize) {
                (self.recs_max, self.recs_skip) = (max, skip);
            }
            /// `ExecuteArray` (FireDAC's `Execute(ATimes)` with
            /// `Params.ArraySize`): runs `SQL` once per row of `rows`, each
            /// row the parameters' values in `Params` order; the rows
            /// changed.  The engine prepares the statement once
            /// (`db-array-dml`).
            #[cfg(feature = "db-array-dml")]
            pub fn execute_array(&mut self, app: &mut App, rows: &[Vec<$crate::db::FieldValue>]) -> Result<usize, String> {
                let sql = self.expanded_sql()?;
                let names: Vec<String> = self.params.iter().map(|p| p.name.clone()).collect();
                if let Some(r) = rows.iter().find(|r| r.len() != names.len()) {
                    return Err(format!("a row has {} values for {} parameters", r.len(), names.len()));
                }
                let p = $params(app, self.connection, Vec::new())?;
                // SQLite and DuckDB make the rows all-or-none themselves; a server runs them one
                // by one, so they go in a transaction (a savepoint inside the open one): the rows
                // before a failing one do not stay.
                let own = match self.connection {
                    Some(c) if matches!($engine, "postgres" | "mysql" | "odbc") => $crate::db::transaction::start_transaction(app, c).is_ok().then_some(c),
                    _ => None,
                };
                let done = engine::execute_many($engine, &p, &sql, &names, rows);
                if let Some(c) = own {
                    match &done {
                        Ok(_) => $crate::db::transaction::commit(app, c, false)?,
                        Err(_) => {
                            let _ = $crate::db::transaction::rollback(app, c, false);
                        }
                    }
                }
                let n = done?;
                self.rows_affected = n;
                Ok(n)
            }
            /// `ParamByName`: parameter `name` (added when `SQL` has no
            /// such parameter yet).
            pub fn param_by_name(&mut self, name: &str) -> &mut $crate::db::Param {
                let i = match self.params.iter().position(|p| p.name.eq_ignore_ascii_case(name)) {
                    Some(i) => i,
                    None => self.params.push($crate::db::Param::new(name)),
                };
                self.params.get_mut(i).unwrap()
            }
            /// `FindParam`.
            pub fn find_param(&self, name: &str) -> Option<&$crate::db::Param> {
                self.params.iter().find(|p| p.name.eq_ignore_ascii_case(name))
            }
            /// `Prepare` (the engine prepares each statement as it runs;
            /// this checks there is one).
            pub fn prepare(&mut self) -> Result<(), String> {
                if self.sql.join("\n").trim().is_empty() {
                    return Err("SQL is empty".into());
                }
                self.prepared = true;
                Ok(())
            }
            /// `Unprepare`.
            pub fn unprepare(&mut self) {
                self.prepared = false;
            }
            pub fn prepared(&self) -> bool {
                self.prepared
            }
            /// The parameter values for the engine: the master's fields
            /// first (`DataSource`), then those set.
            fn engine_params(&self) -> Vec<(String, String)> {
                let mut v: Vec<$crate::db::Param> = self.params.iter().cloned().collect();
                for p in &mut v {
                    if let Some((_, val)) = self.master_values.iter().find(|(n, _)| n.eq_ignore_ascii_case(&p.name)) {
                        p.value = val.clone();
                    }
                }
                $crate::db::params::to_engine(&v)
            }
            /// `ExecSQL`: runs `SQL` as a statement (`INSERT`, `UPDATE`,
            /// ...); the rows it changed (also `RowsAffected`).
            pub fn exec_sql(&mut self, app: &App) -> Result<usize, String> {
                let sql = self.expanded_sql()?;
                let mut p = $params(app, self.connection, Vec::new())?;
                p.extend(self.engine_params());
                let n = engine::execute($engine, &p, &sql)?;
                self.rows_affected = n;
                Ok(n)
            }
            /// `RowsAffected`.
            pub fn rows_affected(&self) -> usize {
                self.rows_affected
            }
            /// `ExecSQL` following the connection's `CmdExecMode`
            /// (`db-async`): `amAsync` returns at once and the result is the
            /// connection's `AfterExecute` (or `OnExecuteError`); the
            /// waiting modes return with it, the window alive.  With
            /// `amBlocking` it is [`exec_sql`](Self::exec_sql) with the
            /// events.
            #[cfg(feature = "db-async")]
            pub fn exec_sql_async(&mut self, app: &mut App) -> Result<(), String> {
                let id = self.base.id();
                let name = self.base.name().to_string();
                let set = Box::new(move |app: &mut App, n: usize| {
                    if let Some(q) = app.get_mut::<$name>(id) {
                        q.rows_affected = n;
                    }
                });
                if let Some(n) = $crate::db::async_exec::exec_query(app, id, &name, |app: &App| self.exec_sql(app), set)? {
                    self.rows_affected = n;
                }
                Ok(())
            }
            /// `AbortJob`: stops the command this query (or its `Active`)
            /// has running on a worker; whether there was one.
            #[cfg(feature = "db-async")]
            pub fn abort_job(&self, app: &mut App) -> bool {
                $crate::db::async_exec::abort_job(app, self.base.id())
            }
        }

        impl $crate::db::DataSet for $name {
            fn core(&self) -> &$crate::db::DataSetCore {
                &self.core
            }
            fn core_mut(&mut self) -> &mut $crate::db::DataSetCore {
                &mut self.core
            }
            fn make_backend(&self, app: &App) -> Result<Box<dyn Backend>, String> {
                let sql = self.expanded_sql()?;
                // A page of the rows: in the SQL where the engine can say it.
                let paged = $crate::db::params::limit_sql($engine, &sql, self.recs_max, self.recs_skip);
                let mut extra = vec![("kind".to_string(), "query".to_string()), ("sql".to_string(), paged.clone().unwrap_or(sql))];
                extra.extend(self.engine_params());
                let p = $params(app, self.connection, extra)?;
                let backend = engine::open($engine, &p)?;
                let backend: Box<dyn Backend> = match paged {
                    Some(_) => backend,
                    None => Box::new($crate::db::params::Paged { inner: backend, max: self.recs_max, skip: self.recs_skip }),
                };
                // Writable with `UpdateTableName` or an `UpdateSQL`.
                Ok($crate::db::writer::wrap(app, self, $engine, &p, backend))
            }
            fn param_source(&self) -> Option<$crate::component::ComponentId> {
                self.data_source
            }
            fn set_param_values(&mut self, values: &[(String, $crate::db::FieldValue)]) {
                self.master_values = values.to_vec();
            }
        }
    };
}
pub(crate) use query_component;
