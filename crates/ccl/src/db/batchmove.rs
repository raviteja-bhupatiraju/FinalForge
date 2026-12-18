//! `BatchMove` (FireDAC's `TFDBatchMove`): moves records from a reader
//! to a writer, in one call.
//!
//! * Readers (`ReaderKind`): a dataset (`SourceDataSet`: the records it
//!   shows, or all of a closed one), delimited text (`SourceFileName`,
//!   `TextDelimiter`, `TextHeader`; column types inferred), JSON
//!   (`SourceFileName`: an array of objects, or a `MemDataSet` file), or
//!   SQL (`SourceConnection` and `SourceSQL`).
//! * Writers (`WriterKind`): a dataset (`DestDataSet`, opened if closed),
//!   delimited text or JSON (`DestFileName`), or a database table
//!   (`DestConnection` and `DestTableName`, by parameterized statements).
//! * `Mode`: `bmAppend` adds every record; `bmUpdate` changes the records
//!   whose `KeyFields` match; `bmAppendUpdate` changes those and adds the
//!   rest; `bmDelete` removes the matching ones; `bmEmptyAppend` empties
//!   the destination first.  Text and JSON writers only append (a file is
//!   written whole: `bmEmptyAppend` and `bmAppend` both replace it).
//! * `Mappings`: `dest=source` lines; without them fields are matched by
//!   name (case-insensitively), and unmatched ones are left out.
//! * `CommitCount`: a table writer commits every this many records (0:
//!   one transaction for the whole move); a dataset writer with
//!   `CachedUpdates` applies its updates as often.
//! * Errors: `MaxErrors` records may fail (0: the first failure stops the
//!   move; -1: no limit); `OnError` sees each failure and can stop the
//!   move or skip the record.  `OnProgress` fires every `ProgressEvery`
//!   records and at the end.
//!
//! The component is the `db-batchmove` feature's; it adds no engine (a
//! SQL reader or writer uses the engine of its connection).

use super::{Field, FieldKind, FieldValue, LocateOptions, engine, params, transaction};
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};
use crate::types::EnumValue;

crate::ccl_enum! {
    /// Where a [`BatchMove`] reads.
    pub enum ReaderKind {
        DataSet => "bmrDataSet",
        Text => "bmrText",
        Json => "bmrJSON",
        Sql => "bmrSQL",
    }
}

crate::ccl_enum! {
    /// Where a [`BatchMove`] writes.
    pub enum WriterKind {
        DataSet => "bmwDataSet",
        Text => "bmwText",
        Json => "bmwJSON",
        Sql => "bmwSQL",
    }
}

crate::ccl_enum! {
    /// `TFDBatchMoveMode`.
    pub enum BatchMoveMode {
        Append => "bmAppend",
        Update => "bmUpdate",
        AppendUpdate => "bmAppendUpdate",
        Delete => "bmDelete",
        EmptyAppend => "bmEmptyAppend",
    }
}

/// `OnProgress`: how far the move is; set `abort` to stop it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchMoveProgressArgs {
    /// Records read so far.
    pub read: usize,
    /// Records written (added, changed or deleted) so far.
    pub written: usize,
    pub errors: usize,
    /// The source's record count.
    pub total: usize,
    pub abort: bool,
}

/// `OnError`: record `record` (0-based, in the source) failed; `skip`
/// (the default while `MaxErrors` allows) goes on, clearing it stops the
/// move.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchMoveErrorArgs {
    pub record: usize,
    pub message: String,
    pub skip: bool,
}

/// What a move did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatchMoveCounts {
    pub read: usize,
    pub inserted: usize,
    pub updated: usize,
    pub deleted: usize,
    pub errors: usize,
}

impl BatchMoveCounts {
    pub fn written(&self) -> usize {
        self.inserted + self.updated + self.deleted
    }
}

/// Records read: fields and rows (values in field order).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Records {
    pub fields: Vec<Field>,
    pub rows: Vec<Vec<FieldValue>>,
}

// ---------------------------------------------------------------------------
// Text and JSON
// ---------------------------------------------------------------------------

/// The rows of delimited `text` (quotes: `"a ""b"" c"`; a quoted value may
/// span lines).
pub fn split_delimited(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut cur) = (Vec::new(), String::new());
    let (mut quoted, mut any) = (false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cur.push(c);
            }
            continue;
        }
        match c {
            '"' if cur.is_empty() => {
                quoted = true;
                any = true;
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cur));
                rows.push(std::mem::take(&mut row));
                any = false;
            }
            c if c == delim => {
                row.push(std::mem::take(&mut cur));
                any = true;
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any || !cur.is_empty() || !row.is_empty() {
        row.push(cur);
        rows.push(row);
    }
    rows
}

/// The kind the text values of a column fit (empty ones aside): whole
/// numbers, numbers, True/False, else text.
fn infer_kind<'a>(values: impl Iterator<Item = &'a str> + Clone) -> FieldKind {
    let filled = values.filter(|v| !v.trim().is_empty());
    if filled.clone().next().is_none() {
        return FieldKind::Text;
    }
    if filled.clone().all(|v| v.trim().parse::<i64>().is_ok()) {
        FieldKind::Integer
    } else if filled.clone().all(|v| v.trim().parse::<f64>().is_ok()) {
        FieldKind::Float
    } else if filled
        .clone()
        .all(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "false"))
    {
        FieldKind::Boolean
    } else {
        FieldKind::Text
    }
}

/// Delimited text as records: the header row names the fields (else
/// `Field1`, `Field2`, ...); types are inferred.
pub fn read_text(text: &str, delim: char, header: bool) -> Records {
    let mut rows = split_delimited(text, delim);
    let names: Vec<String> = if header && !rows.is_empty() {
        rows.remove(0)
    } else {
        Vec::new()
    };
    let width = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .max(names.len());
    let fields: Vec<Field> = (0..width)
        .map(|i| {
            let name = names
                .get(i)
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("Field{}", i + 1));
            Field::new(
                name,
                infer_kind(
                    rows.iter()
                        .map(move |r| r.get(i).map_or("", String::as_str)),
                ),
            )
        })
        .collect();
    let rows = rows
        .iter()
        .map(|r| {
            fields
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    FieldValue::parse(f.kind, r.get(i).map_or("", String::as_str))
                        .unwrap_or_else(|_| FieldValue::Text(r.get(i).cloned().unwrap_or_default()))
                })
                .collect()
        })
        .collect();
    Records { fields, rows }
}

fn delimited_field(s: &str, delim: char) -> String {
    if s.contains([delim, '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Records as delimited text (a header row with `header`).
pub fn write_text(r: &Records, delim: char, header: bool) -> String {
    let mut out = String::new();
    let line = |vals: Vec<String>| {
        vals.iter()
            .map(|v| delimited_field(v, delim))
            .collect::<Vec<_>>()
            .join(&delim.to_string())
    };
    if header {
        out.push_str(&line(r.fields.iter().map(|f| f.name.clone()).collect()));
        out.push_str("\r\n");
    }
    for row in &r.rows {
        out.push_str(&line(row.iter().map(FieldValue::display).collect()));
        out.push_str("\r\n");
    }
    out
}

/// JSON (an array of objects, or a `MemDataSet` file) as records.
pub fn read_json(text: &str) -> Result<Records, String> {
    let (fields, rows, _) = super::memory::parse_records(text)?;
    Ok(Records {
        fields,
        rows: rows.into_iter().map(|r| r.values).collect(),
    })
}

/// Records as a JSON array of objects.
pub fn write_json(r: &Records) -> String {
    let mut out = String::from("[");
    for (i, row) in r.rows.iter().enumerate() {
        out.push_str(if i == 0 { "\n  {" } else { ",\n  {" });
        for (k, (f, v)) in r.fields.iter().zip(row).enumerate() {
            if k > 0 {
                out.push(',');
            }
            out.push_str(&super::memory::json_string(&f.name));
            out.push(':');
            out.push_str(&super::memory::json_value(v));
        }
        out.push('}');
    }
    out.push_str(if r.rows.is_empty() { "]\n" } else { "\n]\n" });
    out
}

// ---------------------------------------------------------------------------
// Mappings
// ---------------------------------------------------------------------------

/// For each destination field that gets a value, `(destination index,
/// source index)`: the `dest=source` lines of `mappings` (a line without
/// `=` names both), else every destination field with a source field of
/// the same name (case-insensitively).
pub fn mapping(
    source: &[Field],
    dest: &[Field],
    mappings: &[String],
) -> Result<Vec<(usize, usize)>, String> {
    let find = |fields: &[Field], name: &str| {
        fields
            .iter()
            .position(|f| f.name.eq_ignore_ascii_case(name.trim()))
    };
    let lines: Vec<&String> = mappings.iter().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        let m: Vec<(usize, usize)> = dest
            .iter()
            .enumerate()
            .filter_map(|(d, f)| find(source, &f.name).map(|s| (d, s)))
            .collect();
        if m.is_empty() {
            return Err(
                "no destination field has a source field of the same name (set Mappings)".into(),
            );
        }
        return Ok(m);
    }
    lines
        .into_iter()
        .map(|l| {
            let (d, s) = l.split_once('=').unwrap_or((l.as_str(), l.as_str()));
            let di = find(dest, d)
                .ok_or_else(|| format!("Mappings: the destination has no field {}", d.trim()))?;
            let si = find(source, s)
                .ok_or_else(|| format!("Mappings: the source has no field {}", s.trim()))?;
            Ok((di, si))
        })
        .collect()
}

/// The source rows as destination rows (unmapped fields `None`).
fn map_row(row: &[FieldValue], dest_len: usize, map: &[(usize, usize)]) -> Vec<Option<FieldValue>> {
    let mut out = vec![None; dest_len];
    for (d, s) in map {
        out[*d] = Some(row.get(*s).cloned().unwrap_or_default());
    }
    out
}

/// A value of the kind of a destination field, where it converts (text
/// to a number, ...); else as it is.
fn convert(v: FieldValue, kind: FieldKind) -> FieldValue {
    match (&v, kind) {
        (FieldValue::Null, _) => v,
        (FieldValue::Text(t), FieldKind::Integer | FieldKind::Float | FieldKind::Boolean) => {
            FieldValue::parse(kind, t).unwrap_or(v)
        }
        (FieldValue::Integer(i), FieldKind::Float) => FieldValue::Float(*i as f64),
        (FieldValue::Integer(i), FieldKind::Boolean) => FieldValue::Boolean(*i != 0),
        (FieldValue::Float(f), FieldKind::Integer) if f.fract() == 0.0 => {
            FieldValue::Integer(*f as i64)
        }
        (FieldValue::Boolean(b), FieldKind::Integer) => FieldValue::Integer(i64::from(*b)),
        (_, FieldKind::Text) if !matches!(v, FieldValue::Text(_) | FieldValue::Blob(_)) => {
            FieldValue::Text(v.display())
        }
        _ => v,
    }
}

// ---------------------------------------------------------------------------
// The component
// ---------------------------------------------------------------------------

/// `BatchMove`: see the module docs.
#[derive(Debug)]
pub struct BatchMove {
    pub(crate) base: ComponentBase,
    pub reader: ReaderKind,
    pub writer: WriterKind,
    pub mode: BatchMoveMode,
    /// `SourceDataSet`.
    pub source_data_set: Option<ComponentId>,
    /// `SourceFileName`: the text or JSON file read.
    pub source_file_name: String,
    /// `SourceConnection` and `SourceSQL`: what the SQL reader runs.
    pub source_connection: Option<ComponentId>,
    pub source_sql: Vec<String>,
    /// `DestDataSet`.
    pub dest_data_set: Option<ComponentId>,
    /// `DestFileName`: the text or JSON file written.
    pub dest_file_name: String,
    /// `DestConnection` and `DestTableName`: the table the SQL writer
    /// writes.
    pub dest_connection: Option<ComponentId>,
    pub dest_table_name: String,
    /// `TextDelimiter` (one character; `\t` for a tab).
    pub text_delimiter: String,
    /// `TextHeader`: the first line names the fields.
    pub text_header: bool,
    /// `KeyFields`: `a;b`, how `bmUpdate`, `bmAppendUpdate` and `bmDelete`
    /// find a record.
    pub key_fields: String,
    /// `Mappings`: `dest=source` lines.
    pub mappings: Vec<String>,
    /// `CommitCount` (0: one transaction).
    pub commit_count: i32,
    /// `MaxErrors` (0: stop at the first; -1: no limit).
    pub max_errors: i32,
    /// `ProgressEvery`: `OnProgress` every this many records (0: only at
    /// the end).
    pub progress_every: i32,
    pub on_progress: crate::event::Event<BatchMoveProgressArgs>,
    pub on_error: crate::event::Event<BatchMoveErrorArgs>,
    /// What the last `Execute` did.
    pub counts: BatchMoveCounts,
    /// The failures of the last `Execute`: (source record, message).
    pub errors: Vec<(usize, String)>,
}

impl Default for BatchMove {
    fn default() -> Self {
        BatchMove {
            base: ComponentBase::default(),
            reader: ReaderKind::DataSet,
            writer: WriterKind::DataSet,
            mode: BatchMoveMode::Append,
            source_data_set: None,
            source_file_name: String::new(),
            source_connection: None,
            source_sql: Vec::new(),
            dest_data_set: None,
            dest_file_name: String::new(),
            dest_connection: None,
            dest_table_name: String::new(),
            text_delimiter: ",".into(),
            text_header: true,
            key_fields: String::new(),
            mappings: Vec::new(),
            commit_count: 0,
            max_errors: 0,
            progress_every: 100,
            on_progress: crate::event::Event::new(),
            on_error: crate::event::Event::new(),
            counts: BatchMoveCounts::default(),
            errors: Vec::new(),
        }
    }
}

fn delimiter_of(s: &str) -> char {
    match s {
        "\\t" | "tab" | "Tab" => '\t',
        _ => s.chars().next().unwrap_or(','),
    }
}

/// The records dataset `id` shows (all of them when it is closed).
pub fn read_data_set(app: &App, id: ComponentId) -> Result<Records, String> {
    let ds = app
        .get_dyn(id)
        .and_then(|c| c.as_data_set())
        .ok_or("not a dataset")?;
    let core = ds.core();
    if core.active() {
        let n = core.stored_field_count();
        return Ok(Records {
            fields: core.fields()[..n].to_vec(),
            rows: core.records().map(|r| r.values[..n].to_vec()).collect(),
        });
    }
    let (fields, rows) = ds.make_backend(app)?.load()?;
    Ok(Records {
        fields,
        rows: rows.into_iter().map(|r| r.values).collect(),
    })
}

/// What `sql` returns on connection `id`.
pub fn read_sql(app: &mut App, id: ComponentId, sql: &str) -> Result<Records, String> {
    if sql.trim().is_empty() {
        return Err("SourceSQL is empty".into());
    }
    transaction::connect(app, id)?;
    let c = transaction::connection(app, id).ok_or("SourceConnection is not a connection")?;
    let mut p = c.engine_params()?;
    p.push(("kind".into(), "query".into()));
    p.push(("sql".into(), sql.to_string()));
    let (fields, rows) = engine::open(c.engine(), &p)?.load()?;
    Ok(Records {
        fields,
        rows: rows.into_iter().map(|r| r.values).collect(),
    })
}

/// `name` quoted for `engine` (MySQL: backticks).
fn quote(engine: &str, name: &str) -> String {
    if engine == "mysql" {
        format!("`{}`", name.replace('`', "``"))
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

/// Table `name` (`schema.table`) quoted part by part.
fn quote_table(engine: &str, name: &str) -> String {
    super::schema::table_name_parts(name)
        .iter()
        .map(|p| quote(engine, p))
        .collect::<Vec<_>>()
        .join(".")
}

/// The most records, and values, one `INSERT` appends.
const BATCH_RECORDS: usize = 100;
const BATCH_VALUES: usize = 400;

/// `v` as an SQL literal.
pub fn sql_literal(v: &FieldValue) -> String {
    match v {
        FieldValue::Null => "NULL".into(),
        FieldValue::Integer(i) => i.to_string(),
        FieldValue::Float(f) if f.is_finite() => format!("{f:?}"),
        FieldValue::Float(_) => "NULL".into(),
        FieldValue::Boolean(b) => if *b { "1" } else { "0" }.into(),
        FieldValue::Text(t) => format!("'{}'", t.replace('\'', "''")),
        FieldValue::Blob(b) => format!(
            "X'{}'",
            b.iter().map(|x| format!("{x:02X}")).collect::<String>()
        ),
        #[cfg(feature = "db-decimal")]
        FieldValue::Decimal(d) => d.to_string(),
        #[cfg(feature = "db-datetime")]
        other @ (FieldValue::Date(_)
        | FieldValue::Time(_)
        | FieldValue::DateTime(_)
        | FieldValue::Timestamp(_)
        | FieldValue::Guid(_)) => format!("'{}'", other.display()),
    }
}

/// A destination table on a connection: the statements the SQL writer
/// runs.
struct SqlTable {
    connection: ComponentId,
    engine: &'static str,
    table: String,
    fields: Vec<Field>,
}

impl SqlTable {
    /// Runs `sql` with `values` as `:p0`, `:p1`, ...
    fn run(&self, app: &mut App, sql: &str, values: &[FieldValue]) -> Result<usize, String> {
        let c = transaction::connection(app, self.connection)
            .ok_or("DestConnection is not a connection")?;
        let mut p = c.engine_params()?;
        let mut sql = sql.to_string();
        if self.engine == "odbc" {
            // ODBC sends a NULL with a type, and text is not taken for every column (a binary
            // one of SQL Server).
            sql = params::scan(&sql, |name| {
                name.strip_prefix('p')
                    .and_then(|n| values.get(n.parse::<usize>().ok()?))
                    .filter(|v| v.is_null())
                    .map(|_| "NULL".into())
            });
        }
        p.extend(
            values
                .iter()
                .enumerate()
                .map(|(i, v)| (format!("param:p{i}"), params::encode(v))),
        );
        engine::execute(c.engine(), &p, &sql)
    }
    /// Runs `f`; when it fails and `on`, what it did is undone and the transaction goes on (it
    /// would be over for PostgreSQL).  The outer error: the savepoint itself failed.
    fn in_savepoint<R>(
        &self,
        app: &mut App,
        on: bool,
        f: impl FnOnce(&mut App) -> Result<R, String>,
    ) -> Result<Result<R, String>, String> {
        if !on {
            return Ok(f(app));
        }
        self.run(app, "SAVEPOINT ccl_move", &[])?;
        let r = f(app);
        if r.is_err() {
            self.run(app, "ROLLBACK TO SAVEPOINT ccl_move", &[])?;
        }
        self.run(app, "RELEASE SAVEPOINT ccl_move", &[])?;
        Ok(r)
    }
    fn col(&self, i: usize) -> String {
        quote(self.engine, &self.fields[i].name)
    }
    /// Appends `rows` (all with the same columns set) with one statement.
    fn insert(&self, app: &mut App, rows: &[Vec<Option<FieldValue>>]) -> Result<(), String> {
        let set = columns_set(&rows[0]);
        let cols: Vec<String> = set.iter().map(|i| self.col(*i)).collect();
        let records: Vec<String> = (0..rows.len())
            .map(|r| {
                let marks: Vec<String> = (0..set.len())
                    .map(|k| format!(":p{}", r * set.len() + k))
                    .collect();
                format!("({})", marks.join(", "))
            })
            .collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES {}",
            quote_table(self.engine, &self.table),
            cols.join(", "),
            records.join(", ")
        );
        let vals: Vec<FieldValue> = rows
            .iter()
            .flat_map(|row| set.iter().map(|i| row[*i].clone().unwrap_or_default()))
            .collect();
        self.run(app, &sql, &vals).map(|_| ())
    }
    /// `UPDATE` by the key; the rows it changed.
    fn update(
        &self,
        app: &mut App,
        row: &[Option<FieldValue>],
        keys: &[usize],
    ) -> Result<usize, String> {
        let set: Vec<usize> = (0..row.len())
            .filter(|i| row[*i].is_some() && !keys.contains(i))
            .collect();
        if set.is_empty() {
            return Ok(1);
        }
        let mut vals = Vec::new();
        let mut assign = Vec::new();
        for i in &set {
            assign.push(format!("{} = :p{}", self.col(*i), vals.len()));
            vals.push(row[*i].clone().unwrap_or_default());
        }
        let wh = self.where_key(row, keys, &mut vals);
        let sql = format!(
            "UPDATE {} SET {} WHERE {wh}",
            quote_table(self.engine, &self.table),
            assign.join(", ")
        );
        self.run(app, &sql, &vals)
    }
    fn delete(
        &self,
        app: &mut App,
        row: &[Option<FieldValue>],
        keys: &[usize],
    ) -> Result<usize, String> {
        let mut vals = Vec::new();
        let wh = self.where_key(row, keys, &mut vals);
        self.run(
            app,
            &format!(
                "DELETE FROM {} WHERE {wh}",
                quote_table(self.engine, &self.table)
            ),
            &vals,
        )
    }
    fn where_key(
        &self,
        row: &[Option<FieldValue>],
        keys: &[usize],
        vals: &mut Vec<FieldValue>,
    ) -> String {
        keys.iter()
            .map(|k| match row[*k].clone().unwrap_or_default() {
                FieldValue::Null => format!("{} IS NULL", self.col(*k)),
                v => {
                    let s = format!("{} = :p{}", self.col(*k), vals.len());
                    vals.push(v);
                    s
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    }
}

/// The columns `row` has a value for.
fn columns_set(row: &[Option<FieldValue>]) -> Vec<usize> {
    (0..row.len()).filter(|i| row[*i].is_some()).collect()
}

/// Where the records go.
enum Target {
    DataSet(ComponentId),
    Sql(SqlTable),
    File { json: bool, path: String },
}

impl BatchMove {
    /// The source's records.
    pub fn read(&self, app: &mut App) -> Result<Records, String> {
        match self.reader {
            ReaderKind::DataSet => {
                let id = self.source_data_set.ok_or("SourceDataSet is not set")?;
                // A dataset read as needed (`FetchOptions`): all of it moves.
                #[cfg(feature = "db-fetch")]
                super::fetch::fetch_all_of(app, id);
                read_data_set(app, id)
            }
            ReaderKind::Text => {
                let text = std::fs::read_to_string(&self.source_file_name)
                    .map_err(|e| format!("{}: {e}", self.source_file_name))?;
                Ok(read_text(
                    &text,
                    delimiter_of(&self.text_delimiter),
                    self.text_header,
                ))
            }
            ReaderKind::Json => {
                let text = std::fs::read_to_string(&self.source_file_name)
                    .map_err(|e| format!("{}: {e}", self.source_file_name))?;
                read_json(&text)
            }
            ReaderKind::Sql => read_sql(
                app,
                self.source_connection
                    .ok_or("SourceConnection is not set")?,
                &self.source_sql.join("\n"),
            ),
        }
    }

    /// The destination's fields (its own; a file's are the source's).
    fn target(&self, app: &mut App, source: &[Field]) -> Result<(Target, Vec<Field>), String> {
        Ok(match self.writer {
            WriterKind::DataSet => {
                let id = self.dest_data_set.ok_or("DestDataSet is not set")?;
                if !super::data_set(app, id)
                    .ok_or("DestDataSet is not a dataset")?
                    .active()
                {
                    app.open_data_set(id)?;
                }
                (Target::DataSet(id), super::data_set_fields(app, id)?)
            }
            WriterKind::Sql => {
                let id = self.dest_connection.ok_or("DestConnection is not set")?;
                let table = self.dest_table_name.trim().to_string();
                if table.is_empty() {
                    return Err("DestTableName is empty".into());
                }
                transaction::connect(app, id)?;
                let c =
                    transaction::connection(app, id).ok_or("DestConnection is not a connection")?;
                let engine = c.engine();
                let mut p = c.engine_params()?;
                p.push(("kind".into(), "query".into()));
                p.push((
                    "sql".into(),
                    format!("SELECT * FROM {} WHERE 1 = 0", quote_table(engine, &table)),
                ));
                let fields = engine::open(engine, &p)?.load()?.0;
                (
                    Target::Sql(SqlTable {
                        connection: id,
                        engine,
                        table,
                        fields: fields.clone(),
                    }),
                    fields,
                )
            }
            WriterKind::Text | WriterKind::Json => {
                if self.dest_file_name.trim().is_empty() {
                    return Err("DestFileName is empty".into());
                }
                let fields = if self.mappings.iter().any(|l| !l.trim().is_empty()) {
                    // The mapped names, in order.
                    self.mappings
                        .iter()
                        .filter(|l| !l.trim().is_empty())
                        .map(|l| {
                            let (d, s) = l.split_once('=').unwrap_or((l.as_str(), l.as_str()));
                            let kind = source
                                .iter()
                                .find(|f| f.name.eq_ignore_ascii_case(s.trim()))
                                .map_or(FieldKind::Text, |f| f.kind);
                            Field::new(d.trim(), kind)
                        })
                        .collect()
                } else {
                    source.to_vec()
                };
                (
                    Target::File {
                        json: self.writer == WriterKind::Json,
                        path: self.dest_file_name.clone(),
                    },
                    fields,
                )
            }
        })
    }

    fn progress(&mut self, app: &mut App, total: usize) -> bool {
        let mut a = BatchMoveProgressArgs {
            read: self.counts.read,
            written: self.counts.written(),
            errors: self.counts.errors,
            total,
            abort: false,
        };
        crate::fire!(self.on_progress, app, self, &mut a);
        !a.abort
    }

    /// A record failed: whether the move goes on.
    fn failed(&mut self, app: &mut App, record: usize, message: String) -> bool {
        self.counts.errors += 1;
        let allowed = self.max_errors < 0 || self.counts.errors as i64 <= self.max_errors as i64;
        let mut a = BatchMoveErrorArgs {
            record,
            message: message.clone(),
            skip: allowed,
        };
        crate::fire!(self.on_error, app, self, &mut a);
        self.errors.push((record, message));
        a.skip
    }

    /// `Execute`: moves the records; what it did.  `Err` when the move
    /// could not start or was stopped (the counts say how far it came: what was rolled back is
    /// not counted as written).
    pub fn execute(&mut self, app: &mut App) -> Result<BatchMoveCounts, String> {
        self.counts = BatchMoveCounts::default();
        self.errors.clear();
        let source = self.read(app)?;
        let (target, dest_fields) = self.target(app, &source.fields)?;
        let map = mapping(&source.fields, &dest_fields, &self.mappings)?;
        let total = source.rows.len();
        let keys: Vec<usize> = super::split_names(&self.key_fields)
            .iter()
            .map(|k| {
                dest_fields
                    .iter()
                    .position(|f| f.name.eq_ignore_ascii_case(k))
                    .ok_or_else(|| format!("KeyFields: the destination has no field {k}"))
            })
            .collect::<Result<_, _>>()?;
        let keyed = matches!(
            self.mode,
            BatchMoveMode::Update | BatchMoveMode::AppendUpdate | BatchMoveMode::Delete
        );
        if keyed && keys.is_empty() && !matches!(target, Target::File { .. }) {
            return Err(format!("{} needs KeyFields", self.mode.ident()));
        }
        let rows: Vec<Vec<Option<FieldValue>>> = source
            .rows
            .iter()
            .map(|r| {
                map_row(r, dest_fields.len(), &map)
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| v.map(|v| convert(v, dest_fields[i].kind)))
                    .collect()
            })
            .collect();
        match target {
            Target::File { json, path } => {
                if keyed {
                    return Err(format!(
                        "{} writers only append: {} needs a dataset or table writer",
                        if json { "JSON" } else { "Text" },
                        self.mode.ident()
                    ));
                }
                let recs = Records {
                    fields: dest_fields,
                    rows: rows
                        .iter()
                        .map(|r| r.iter().map(|v| v.clone().unwrap_or_default()).collect())
                        .collect(),
                };
                let text = if json {
                    write_json(&recs)
                } else {
                    write_text(&recs, delimiter_of(&self.text_delimiter), self.text_header)
                };
                std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))?;
                self.counts.read = total;
                self.counts.inserted = total;
                self.progress(app, total);
                Ok(self.counts)
            }
            Target::DataSet(id) => self.write_data_set(app, id, &rows, &keys, total),
            Target::Sql(t) => self.write_sql(app, &t, &rows, &keys, total),
        }
    }

    fn step_done(&mut self, app: &mut App, total: usize) -> bool {
        let every = self.progress_every.max(0) as usize;
        if every > 0 && self.counts.read.is_multiple_of(every) {
            self.progress(app, total)
        } else {
            true
        }
    }

    fn write_data_set(
        &mut self,
        app: &mut App,
        id: ComponentId,
        rows: &[Vec<Option<FieldValue>>],
        keys: &[usize],
        total: usize,
    ) -> Result<BatchMoveCounts, String> {
        let key_names = keys
            .iter()
            .map(|k| super::data_set_fields(app, id).map(|f| f[*k].name.clone()))
            .collect::<Result<Vec<_>, _>>()?
            .join(";");
        let cached = super::data_set(app, id).is_some_and(|c| c.cached_updates());
        super::disable_controls(app, id);
        let r = (|| {
            if self.mode == BatchMoveMode::EmptyAppend {
                while super::data_set(app, id).is_some_and(|c| c.record_count() > 0) {
                    super::apply(app, id, super::DataOp::First)?;
                    super::apply(app, id, super::DataOp::Delete)?;
                    self.counts.deleted += 1;
                }
            }
            for (n, row) in rows.iter().enumerate() {
                self.counts.read += 1;
                let found = || -> Vec<FieldValue> {
                    keys.iter()
                        .map(|k| row[*k].clone().unwrap_or_default())
                        .collect()
                };
                let r: Result<(), String> = match self.mode {
                    BatchMoveMode::Append | BatchMoveMode::EmptyAppend => {
                        super::append_record(app, id, row).map(|_| self.counts.inserted += 1)
                    }
                    BatchMoveMode::Update | BatchMoveMode::AppendUpdate | BatchMoveMode::Delete => {
                        if super::locate(app, id, &key_names, &found(), LocateOptions::empty()) {
                            if self.mode == BatchMoveMode::Delete {
                                super::apply(app, id, super::DataOp::Delete)
                                    .map(|_| self.counts.deleted += 1)
                            } else {
                                super::set_fields(app, id, row)
                                    .and_then(|_| super::apply(app, id, super::DataOp::Post))
                                    .map(|_| self.counts.updated += 1)
                            }
                        } else if self.mode == BatchMoveMode::AppendUpdate {
                            super::append_record(app, id, row).map(|_| self.counts.inserted += 1)
                        } else {
                            Ok(())
                        }
                    }
                };
                if let Err(e) = r {
                    let _ = super::apply(app, id, super::DataOp::Cancel);
                    if !self.failed(app, n, e.clone()) {
                        return Err(format!("record {}: {e}", n + 1));
                    }
                }
                if cached
                    && self.commit_count > 0
                    && self.counts.read.is_multiple_of(self.commit_count as usize)
                {
                    super::apply_updates(app, id)?;
                }
                if !self.step_done(app, total) {
                    return Err("the move was stopped (OnProgress)".into());
                }
            }
            if cached {
                super::apply_updates(app, id)?;
            }
            Ok(())
        })();
        super::enable_controls(app, id);
        if r.is_ok() && !self.progress(app, total) {
            return Err("the move was stopped (OnProgress)".into());
        }
        r.map(|_| self.counts)
    }

    /// After records went to the table: the commit (`CommitCount`) and `OnProgress` when due.
    fn sql_step(
        &mut self,
        app: &mut App,
        t: &SqlTable,
        own: bool,
        committed: &mut BatchMoveCounts,
        total: usize,
    ) -> Result<(), String> {
        if own
            && self.commit_count > 0
            && self.counts.read.is_multiple_of(self.commit_count as usize)
        {
            transaction::commit(app, t.connection, false)?;
            *committed = self.counts;
            transaction::start_transaction(app, t.connection)?;
        }
        if !self.step_done(app, total) {
            return Err("the move was stopped (OnProgress)".into());
        }
        Ok(())
    }

    /// How many of the records left one statement appends: PostgreSQL and SQLite undo all of it
    /// when one fails (MySQL's tables may have no transactions).  Never past the next commit or
    /// progress event.
    fn batch(&self, t: &SqlTable, left: &[Vec<Option<FieldValue>>]) -> usize {
        if !matches!(
            self.mode,
            BatchMoveMode::Append | BatchMoveMode::EmptyAppend
        ) || !matches!(t.engine, "postgres" | "sqlite")
        {
            return 1;
        }
        let until = |every: i32| match every {
            ..=0 => usize::MAX,
            n => n as usize - self.counts.read % n as usize,
        };
        let set = columns_set(&left[0]);
        let most = BATCH_RECORDS
            .min(BATCH_VALUES / set.len().max(1))
            .min(until(self.commit_count))
            .min(until(self.progress_every));
        left.iter()
            .take(most)
            .take_while(|r| columns_set(r) == set)
            .count()
            .max(1)
    }

    fn write_sql(
        &mut self,
        app: &mut App,
        t: &SqlTable,
        rows: &[Vec<Option<FieldValue>>],
        keys: &[usize],
        total: usize,
    ) -> Result<BatchMoveCounts, String> {
        let own = !transaction::connection(app, t.connection)
            .is_some_and(|c| c.connection().in_transaction());
        if own {
            transaction::start_transaction(app, t.connection)?;
        }
        // A failed statement ends a transaction of PostgreSQL: one that may be skipped is undone.
        let savepoints =
            t.engine == "postgres" && (self.max_errors != 0 || self.on_error.is_assigned());
        let mut committed = self.counts;
        let mut r = (|| {
            if self.mode == BatchMoveMode::EmptyAppend {
                self.counts.deleted += t.run(
                    app,
                    &format!("DELETE FROM {}", quote_table(t.engine, &t.table)),
                    &[],
                )?;
            }
            // The records of a batch that failed are written one by one, to find the one.
            let mut single_until = 0;
            while self.counts.read < rows.len() {
                let n = self.counts.read;
                let batch = if n < single_until {
                    1
                } else {
                    self.batch(t, &rows[n..])
                };
                if batch > 1
                    && t.in_savepoint(app, true, |app| t.insert(app, &rows[n..n + batch]))?
                        .is_err()
                {
                    single_until = n + batch;
                    continue;
                }
                if batch > 1 {
                    self.counts.read += batch;
                    self.counts.inserted += batch;
                    self.sql_step(app, t, own, &mut committed, total)?;
                    continue;
                }
                let row = &rows[n];
                self.counts.read += 1;
                let r = t.in_savepoint(app, savepoints, |app| match self.mode {
                    BatchMoveMode::Append | BatchMoveMode::EmptyAppend => t
                        .insert(app, &rows[n..=n])
                        .map(|_| self.counts.inserted += 1),
                    BatchMoveMode::Update => t.update(app, row, keys).map(|k| {
                        if k > 0 {
                            self.counts.updated += 1
                        }
                    }),
                    BatchMoveMode::AppendUpdate => match t.update(app, row, keys) {
                        Ok(0) => t
                            .insert(app, &rows[n..=n])
                            .map(|_| self.counts.inserted += 1),
                        Ok(_) => {
                            self.counts.updated += 1;
                            Ok(())
                        }
                        Err(e) => Err(e),
                    },
                    BatchMoveMode::Delete => {
                        t.delete(app, row, keys).map(|k| self.counts.deleted += k)
                    }
                })?;
                if let Err(e) = r
                    && !self.failed(app, n, e.clone())
                {
                    return Err(format!("record {}: {e}", n + 1));
                }
                self.sql_step(app, t, own, &mut committed, total)?;
            }
            Ok(())
        })();
        if own {
            r = r.and_then(|_| transaction::commit(app, t.connection, false));
            if r.is_err() {
                let _ = transaction::rollback(app, t.connection, false);
                self.counts = BatchMoveCounts {
                    read: self.counts.read,
                    errors: self.counts.errors,
                    ..committed
                };
            }
        }
        if r.is_ok() && !self.progress(app, total) {
            return Err("the move was stopped (OnProgress)".into());
        }
        r.map(|_| self.counts)
    }

    /// `ReadCount`, `InsertCount`, `UpdateCount`, `DeleteCount`,
    /// `ErrorCount` of the last `Execute`.
    pub fn counts(&self) -> BatchMoveCounts {
        self.counts
    }
}

/// `Execute` on `BatchMove` component `id`.
pub fn execute(app: &mut App, id: ComponentId) -> Result<BatchMoveCounts, String> {
    app.with_taken_as::<BatchMove, _>(id, |app, b| b.execute(app))
        .ok_or("not a BatchMove")?
}

crate::impl_component!(BatchMove, class = "BatchMove", base = base);

impl Component for BatchMove {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            for r in [
                &mut self.source_data_set,
                &mut self.source_connection,
                &mut self.dest_data_set,
                &mut self.dest_connection,
            ] {
                if *r == Some(component) {
                    *r = None;
                }
            }
        }
    }
}

crate::published! {
    impl BatchMove {
        @base base;
        Reader: Ident (reader);
        Writer: Ident (writer);
        Mode: Ident (mode);
        SourceDataSet: Ref { get(s) s.source_data_set; set(s, v) s.source_data_set = v; }
        #[meta(editor = "file", filter = "Text and JSON files (*.csv;*.tsv;*.txt;*.json)|*.csv;*.tsv;*.txt;*.json|All files (*.*)|*.*")] SourceFileName: Str (source_file_name);
        SourceConnection: Ref { get(s) s.source_connection; set(s, v) s.source_connection = v; }
        SourceSQL: Strings { get(s) s.source_sql.clone(); set(s, v) s.source_sql = v; }
        DestDataSet: Ref { get(s) s.dest_data_set; set(s, v) s.dest_data_set = v; }
        #[meta(editor = "file", filter = "Text and JSON files (*.csv;*.tsv;*.txt;*.json)|*.csv;*.tsv;*.txt;*.json|All files (*.*)|*.*")] DestFileName: Str (dest_file_name);
        DestConnection: Ref { get(s) s.dest_connection; set(s, v) s.dest_connection = v; }
        DestTableName: Str (dest_table_name);
        TextDelimiter: Str (text_delimiter);
        TextHeader: Bool (text_header);
        KeyFields: Str (key_fields);
        Mappings: Strings { get(s) s.mappings.clone(); set(s, v) s.mappings = v; }
        CommitCount: Int (commit_count);
        MaxErrors: Int (max_errors);
        ProgressEvery: Int (progress_every);
        OnProgress: Event (on_progress);
        OnError: Event (on_error);
    }
}

#[cfg(test)]
mod tests {
    use super::super::fields::FieldType;
    use super::*;

    #[test]
    fn delimited_text_reads_and_writes() {
        let r = read_text(
            "id,name,price,ok\r\n1,\"Ada, Countess\",2.5,true\n2,\"say \"\"hi\"\"\",,false\n",
            ',',
            true,
        );
        assert_eq!(
            r.fields
                .iter()
                .map(|f| (f.name.as_str(), f.kind))
                .collect::<Vec<_>>(),
            [
                ("id", FieldKind::Integer),
                ("name", FieldKind::Text),
                ("price", FieldKind::Float),
                ("ok", FieldKind::Boolean)
            ]
        );
        assert_eq!(
            r.rows[0],
            [
                FieldValue::Integer(1),
                "Ada, Countess".into(),
                FieldValue::Float(2.5),
                FieldValue::Boolean(true)
            ]
        );
        assert_eq!(
            r.rows[1],
            [
                FieldValue::Integer(2),
                "say \"hi\"".into(),
                FieldValue::Null,
                FieldValue::Boolean(false)
            ]
        );
        let back = read_text(&write_text(&r, ';', true), ';', true);
        assert_eq!(back, r);
        let tabs = read_text("a\tb\nx\ty\n", '\t', false);
        assert_eq!(
            (tabs.fields[0].name.as_str(), tabs.rows.len()),
            ("Field1", 2)
        );
        assert_eq!(
            split_delimited("\"two\nlines\",z\n", ','),
            [vec!["two\nlines".to_string(), "z".to_string()]]
        );
    }

    #[test]
    fn json_round_trips_and_mappings_match_fields() {
        let r = Records {
            fields: vec![
                Field::new("id", FieldKind::Integer),
                Field::new("name", FieldKind::Text),
            ],
            rows: vec![vec![FieldValue::Integer(7), "Bo".into()]],
        };
        let back = read_json(&write_json(&r)).unwrap();
        assert_eq!(back.rows, r.rows);
        let dest = [
            Field::new("Name", FieldKind::Text),
            Field::new("code", FieldKind::Integer),
            Field::new("extra", FieldKind::Text),
        ];
        assert_eq!(mapping(&r.fields, &dest, &[]).unwrap(), [(0, 1)]);
        assert_eq!(
            mapping(&r.fields, &dest, &["code=id".into(), "name".into()]).unwrap(),
            [(1, 0), (0, 1)]
        );
        assert!(
            mapping(&r.fields, &dest, &["nope=id".into()])
                .unwrap_err()
                .contains("nope")
        );
        assert_eq!(
            convert("42".into(), FieldKind::Integer),
            FieldValue::Integer(42)
        );
        assert_eq!(
            convert(FieldValue::Integer(3), FieldKind::Text),
            FieldValue::Text("3".into())
        );
        assert_eq!(sql_literal(&"O'Hara".into()), "'O''Hara'");
    }

    fn mem(
        app: &mut App,
        owner: ComponentId,
        name: &str,
        fields: &[(&str, FieldType)],
        rows: &[Vec<FieldValue>],
    ) -> ComponentId {
        let id = app.create::<super::super::MemDataSet>(Some(owner)).id();
        app.with_taken_as::<super::super::MemDataSet, _>(id, |_, m| {
            m.base.set_name(name);
            for (n, t) in fields {
                m.field_defs.push(super::super::FieldDef::new(n, *t));
            }
            m.create_data_set().unwrap();
        });
        for r in rows {
            super::super::append_record(app, id, &r.iter().cloned().map(Some).collect::<Vec<_>>())
                .unwrap();
        }
        id
    }

    #[test]
    fn datasets_append_update_delete_and_count_errors() {
        let mut app = App::headless();
        let owner = app.create_form::<crate::forms::Form>().id();
        let src = mem(
            &mut app,
            owner,
            "Src",
            &[("id", FieldType::Integer), ("name", FieldType::String)],
            &[
                vec![1.into(), "a".into()],
                vec![2.into(), "b".into()],
                vec![3.into(), "c".into()],
            ],
        );
        let dst = mem(
            &mut app,
            owner,
            "Dst",
            &[("id", FieldType::Integer), ("name", FieldType::String)],
            &[vec![2.into(), "old".into()]],
        );
        let bm = app.create::<BatchMove>(Some(owner)).id();
        let set = |app: &mut App, mode: BatchMoveMode| {
            app.with_taken_as::<BatchMove, _>(bm, |_, b| {
                b.source_data_set = Some(src);
                b.dest_data_set = Some(dst);
                b.key_fields = "id".into();
                b.mode = mode;
            });
        };
        set(&mut app, BatchMoveMode::AppendUpdate);
        let c = execute(&mut app, bm).unwrap();
        assert_eq!((c.read, c.inserted, c.updated, c.errors), (3, 2, 1, 0));
        let names: Vec<String> = super::super::data_set(&app, dst)
            .unwrap()
            .records()
            .map(|r| r.values[1].display())
            .collect();
        assert_eq!(names, ["b", "a", "c"]);
        set(&mut app, BatchMoveMode::Delete);
        assert_eq!(execute(&mut app, bm).unwrap().deleted, 3);
        set(&mut app, BatchMoveMode::EmptyAppend);
        assert_eq!(execute(&mut app, bm).unwrap().inserted, 3);
        assert_eq!(super::super::data_set(&app, dst).unwrap().record_count(), 3);
        // A text file and back, in a folder of its own: the temporary folder need not exist yet
        // (a fresh TMPDIR is made by whichever test needs it first).
        let dir = std::env::temp_dir().join(format!("ccl-batchmove-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moved.csv");
        app.with_taken_as::<BatchMove, _>(bm, |_, b| {
            b.writer = WriterKind::Text;
            b.mode = BatchMoveMode::Append;
            b.dest_file_name = path.to_string_lossy().to_string();
        });
        execute(&mut app, bm).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("id,name\r\n1,a\r\n"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A move of `rows` (id, name) into table `t` of a PostgreSQL server.
    #[cfg(feature = "db-postgres")]
    fn move_to(app: &mut App, port: u16, rows: &[(i64, &str)]) -> ComponentId {
        let owner = app.create_form::<crate::forms::Form>().id();
        let rows: Vec<Vec<FieldValue>> = rows
            .iter()
            .map(|(id, name)| vec![(*id).into(), (*name).into()])
            .collect();
        let fields = [("id", FieldType::Integer), ("name", FieldType::String)];
        let src = mem(app, owner, "Src", &fields, &rows);
        let c = app.create::<super::super::postgres::PostgreSQLConnection>(Some(owner));
        app[c].set_host_name("127.0.0.1");
        app[c].set_port(port);
        app[c].set_ssl_mode(super::super::server::SslMode::Disable);
        let bm = app.create::<BatchMove>(Some(owner));
        app[bm].source_data_set = Some(src);
        app[bm].writer = WriterKind::Sql;
        app[bm].dest_connection = Some(c.id());
        app[bm].dest_table_name = "t".into();
        bm.id()
    }

    #[cfg(feature = "db-postgres")]
    const WITH_A_BAD_ONE: [(i64, &str); 5] = [(1, "a"), (2, "b"), (3, "bad"), (4, "d"), (5, "e")];

    #[cfg(feature = "db-postgres")]
    #[test]
    fn a_skipped_record_leaves_the_others_on_postgresql() {
        let server = super::super::fakepg::FakePg::start();
        for by_event in [false, true] {
            let mut app = App::headless();
            let bm = move_to(&mut app, server.port, &WITH_A_BAD_ONE);
            let b = app.get_mut::<BatchMove>(bm).unwrap();
            b.mode = BatchMoveMode::EmptyAppend;
            if by_event {
                b.on_error.set(|_, _, a| a.skip = true);
            } else {
                b.max_errors = 1;
            }
            let c = execute(&mut app, bm).unwrap();
            assert_eq!((c.read, c.inserted, c.errors), (5, 4, 1));
            assert_eq!(server.rows(), ["1,a", "2,b", "4,d", "5,e"]);
            let errors = &app.get::<BatchMove>(bm).unwrap().errors;
            assert_eq!(errors[0].0, 2);
            assert!(errors[0].1.contains("invalid input"), "{errors:?}");
        }
    }

    #[cfg(feature = "db-postgres")]
    #[test]
    fn a_stopped_move_counts_what_was_committed() {
        let server = super::super::fakepg::FakePg::start();
        let mut app = App::headless();
        let bm = move_to(&mut app, server.port, &WITH_A_BAD_ONE);
        execute(&mut app, bm).unwrap_err();
        let counts = |app: &App| {
            let c = app.get::<BatchMove>(bm).unwrap().counts;
            (c.read, c.inserted, c.errors)
        };
        assert_eq!(counts(&app), (3, 0, 1));
        assert!(server.rows().is_empty());
        app.get_mut::<BatchMove>(bm).unwrap().commit_count = 1;
        execute(&mut app, bm).unwrap_err();
        assert_eq!(counts(&app), (3, 2, 1));
        assert_eq!(server.rows(), ["1,a", "2,b"]);
    }

    #[cfg(feature = "db-postgres")]
    #[test]
    fn records_are_appended_together_into_a_qualified_table() {
        let server = super::super::fakepg::FakePg::start();
        let mut app = App::headless();
        let names: Vec<String> = (1..=250).map(|n| format!("n{n}")).collect();
        let mut rows: Vec<(i64, &str)> = (1..).zip(names.iter().map(String::as_str)).collect();
        let inserts = || {
            let log = server.take_log();
            log.iter()
                .filter(|s| s.contains("INSERT"))
                .cloned()
                .collect::<Vec<_>>()
        };
        let bm = move_to(&mut app, server.port, &rows);
        let b = app.get_mut::<BatchMove>(bm).unwrap();
        b.dest_table_name = "shop.\"t.x\"".into();
        b.commit_count = 60;
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let s = seen.clone();
        b.on_progress
            .set(move |_, _, a| s.borrow_mut().push(a.read));
        assert_eq!(execute(&mut app, bm).unwrap().inserted, 250);
        assert_eq!(*seen.borrow(), [100, 200, 250]);
        assert_eq!(server.rows().len(), 250);
        let sent = inserts();
        // Up to every commit (60) and progress event (100).
        assert_eq!(sent.len(), 7);
        assert!(
            sent[0].contains(
                "INSERT INTO \"shop\".\"t.x\" (\"id\", \"name\") VALUES ($1, $2), ($3, $4)"
            ),
            "{}",
            sent[0]
        );
        // One that fails is found, and only that one is left out.
        rows[130].1 = "bad";
        let bm = move_to(&mut app, server.port, &rows);
        let b = app.get_mut::<BatchMove>(bm).unwrap();
        b.mode = BatchMoveMode::EmptyAppend;
        b.max_errors = 1;
        let c = execute(&mut app, bm).unwrap();
        assert_eq!((c.read, c.inserted, c.errors), (250, 249, 1));
        assert_eq!(app.get::<BatchMove>(bm).unwrap().errors[0].0, 130);
        assert_eq!(server.rows().len(), 249);
        assert!(inserts().len() < 110);
    }
}
