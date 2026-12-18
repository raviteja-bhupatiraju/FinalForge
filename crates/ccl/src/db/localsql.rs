//! `LocalSQL` (FireDAC's `TFDLocalSQL`): SQL over the program's own
//! datasets.  `DataSets` names them (`Orders`, or `o=OrdersTable` for an
//! alias); a query copies the records each one shows (all of a closed
//! one) into tables of an in-memory SQLite database and runs there, so
//! `SELECT c.name, sum(o.total) FROM o JOIN Customers c ON ... GROUP BY 1`
//! works over a `MemDataSet`, an `ObjectDataSet`, a CSV file and a server
//! table alike.
//!
//! * `LocalSQLQuery` is a dataset of the result (`LocalSQL`, `SQL`): bind
//!   it to a grid like any query.  Its records are a copy: edits stay in
//!   it.
//! * [`query`] gives the result as fields and rows; [`query_into`] puts it
//!   in a `MemDataSet`.
//!
//! The components are the `db-localsql-component` feature's; they run on
//! the `sqlite` engine (`db-localsql` adds `db-sqlite` to a program;
//! Final Forge's data package has it).

use super::memory::MemBackend;
use super::{Backend, Field, FieldKind, Row, engine, params};
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};

/// `LocalSQL`: see the module docs.
#[derive(Debug, Default)]
pub struct LocalSQL {
    pub(crate) base: ComponentBase,
    /// `DataSets`: the datasets queries see, one a line: `Name`, or
    /// `alias=Name`.
    pub data_sets: Vec<String>,
}

crate::impl_component!(LocalSQL, class = "LocalSQL", base = base);

impl Component for LocalSQL {}

crate::published! {
    impl LocalSQL {
        @base base;
        DataSets: Strings { get(s) s.data_sets.clone(); set(s, v) s.data_sets = v; }
    }
}

/// The SQLite type of a field kind.
fn sql_type(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Integer | FieldKind::Boolean => "INTEGER",
        FieldKind::Float => "REAL",
        FieldKind::Text => "TEXT",
        FieldKind::Blob => "BLOB",
        // Declared types SQLite's engine reads back as the typed values.
        #[cfg(feature = "db-decimal")]
        FieldKind::Decimal | FieldKind::Currency => "DECIMAL",
        #[cfg(feature = "db-datetime")]
        FieldKind::Date => "DATE",
        #[cfg(feature = "db-datetime")]
        FieldKind::Time => "TIME",
        #[cfg(feature = "db-datetime")]
        FieldKind::DateTime => "DATETIME",
        #[cfg(feature = "db-datetime")]
        FieldKind::Timestamp => "TIMESTAMPTZ",
        #[cfg(feature = "db-datetime")]
        FieldKind::Guid => "GUID",
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The `(alias, dataset)` pairs of `LocalSQL` `id`: names resolved among
/// the components of its owner (then the whole program).
pub fn data_sets(app: &App, id: ComponentId) -> Result<Vec<(String, ComponentId)>, String> {
    let l = app.get::<LocalSQL>(id).ok_or("not a LocalSQL")?;
    let owner = app.get_dyn(id).and_then(|c| c.base().owner());
    l.data_sets
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (alias, name) = line
                .split_once('=')
                .map_or((line, line), |(a, n)| (a.trim(), n.trim()));
            let found = owner
                .and_then(|o| app.find_component(o, name))
                .filter(|c| app.get_dyn(*c).is_some_and(|c| c.as_data_set().is_some()));
            found
                .map(|c| (alias.to_string(), c))
                .ok_or_else(|| format!("DataSets: there is no dataset {name}"))
        })
        .collect()
}

/// The stored fields and the records dataset `id` shows (all of them
/// when it is closed).
fn records_of(
    app: &App,
    id: ComponentId,
) -> Result<(Vec<Field>, Vec<Vec<super::FieldValue>>), String> {
    let ds = app
        .get_dyn(id)
        .and_then(|c| c.as_data_set())
        .ok_or("not a dataset")?;
    let core = ds.core();
    if core.active() {
        let n = core.stored_field_count();
        return Ok((
            core.fields()[..n].to_vec(),
            core.records().map(|r| r.values[..n].to_vec()).collect(),
        ));
    }
    let (fields, rows) = ds.make_backend(app)?.load()?;
    Ok((fields, rows.into_iter().map(|r| r.values).collect()))
}

/// The engine parameters of `LocalSQL` `id`'s in-memory database.
fn memory_db(id: ComponentId) -> Vec<(String, String)> {
    vec![
        ("database".into(), ":memory:".into()),
        ("connection".into(), format!("ccl-localsql-{}", id.index())),
    ]
}

/// Copies the datasets of `LocalSQL` `id` into a fresh in-memory
/// database; its engine parameters.
fn load(app: &App, id: ComponentId) -> Result<Vec<(String, String)>, String> {
    if !engine::available("sqlite") {
        return Err("LocalSQL needs the sqlite engine: build the program with CCL's db-localsql (or db-sqlite) feature".into());
    }
    let db = memory_db(id);
    // Each query starts from the datasets as they are now.
    engine::release("sqlite", &db[1].1);
    let sets = data_sets(app, id)?;
    engine::execute("sqlite", &db, "BEGIN")?;
    for (alias, ds) in &sets {
        let (fields, rows) = records_of(app, *ds)?;
        let cols: Vec<String> = fields
            .iter()
            .map(|f| format!("{} {}", quote(&f.name), sql_type(f.kind)))
            .collect();
        engine::execute(
            "sqlite",
            &db,
            &format!("CREATE TABLE {} ({})", quote(alias), cols.join(", ")),
        )?;
        let marks: Vec<String> = (0..fields.len()).map(|k| format!(":p{k}")).collect();
        let insert = format!("INSERT INTO {} VALUES ({})", quote(alias), marks.join(", "));
        for row in &rows {
            let mut p = db.clone();
            p.extend(
                row.iter()
                    .enumerate()
                    .map(|(k, v)| (format!("param:p{k}"), params::encode(v))),
            );
            engine::execute("sqlite", &p, &insert)?;
        }
    }
    engine::execute("sqlite", &db, "COMMIT")?;
    Ok(db)
}

/// Runs `sql` over the datasets of `LocalSQL` `id`: the result's fields
/// and rows.
pub fn query(app: &App, id: ComponentId, sql: &str) -> Result<(Vec<Field>, Vec<Row>), String> {
    if sql.trim().is_empty() {
        return Err("SQL is empty".into());
    }
    let mut p = load(app, id)?;
    p.push(("kind".into(), "query".into()));
    p.push(("sql".into(), sql.to_string()));
    let r = engine::open("sqlite", &p).and_then(|mut b| b.load());
    engine::release("sqlite", &memory_db(id)[1].1);
    let (fields, rows) = r?;
    Ok((
        fields,
        rows.into_iter()
            .map(|r| Row {
                key: None,
                values: r.values,
            })
            .collect(),
    ))
}

/// Runs `sql` over `LocalSQL` `id`'s datasets into `MemDataSet` `mem`
/// (its fields become the result's).
pub fn query_into(
    app: &mut App,
    id: ComponentId,
    sql: &str,
    mem: ComponentId,
) -> Result<(), String> {
    let (fields, rows) = query(app, id, sql)?;
    let ds = app
        .get_mut::<super::MemDataSet>(mem)
        .ok_or("not a MemDataSet")?;
    ds.load_records(fields, rows)
}

super::data_set_component! {
    /// `LocalSQLQuery`: the result of `SQL` over a `LocalSQL`'s datasets.
    LocalSQLQuery, "LocalSQLQuery" {
        /// `LocalSQL`: whose datasets the SQL sees.
        local_sql: Option<ComponentId> = None,
        /// `SQL`: the statement's lines.
        sql: Vec<String> = Vec::new(),
    }
    published {
        LocalSQL: Ref { get(s) s.local_sql; set(s, v) s.local_sql = v; }
        SQL: Strings { get(s) s.sql.clone(); set(s, v) s.sql = v; }
    }
}

impl super::DataSet for LocalSQLQuery {
    fn core(&self) -> &super::DataSetCore {
        &self.core
    }
    fn core_mut(&mut self) -> &mut super::DataSetCore {
        &mut self.core
    }
    fn make_backend(&self, app: &App) -> Result<Box<dyn Backend>, String> {
        // Asked what it would open (`db-async`): its work is not a command
        // of a connection; it is done once, when it opens.
        #[cfg(feature = "db-async")]
        if super::async_exec::capturing() {
            return Err("LocalSQL runs on the UI thread".into());
        }
        let l = self.local_sql.ok_or("LocalSQL is not set")?;
        let (fields, rows) = query(app, l, &self.sql.join("\n"))?;
        Ok(Box::new(MemBackend::new(fields, rows)))
    }
}
