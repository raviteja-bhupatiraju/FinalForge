//! Database components, Delphi style: datasets (`SQLiteTable`,
//! `DuckDBQuery`, `CSVDataSet`, `ParquetDataSet`, `MemDataSet`, ...), a
//! `DataSource` that data-aware controls point at, `DBGrid` and
//! `DBNavigator`.  A dataset holds its records and a cursor; controls
//! with `DataSource` and `DataField` show the current record's field and
//! write edits back (two-way binding), and moving the cursor posts an
//! edited record, as in Delphi.
//!
//! A dataset fires `Before*`/`After*` events around every operation (a
//! `Before*` handler can abort it), filters (`Filter`, `OnFilterRecord`),
//! sorts (`IndexFieldNames`), follows a master (`MasterSource`), computes
//! calculated and lookup fields, and can keep its changes until
//! `ApplyUpdates` (`CachedUpdates`).
//!
//! The components are the `db` feature's; each storage engine is a
//! feature of its own, so a program links only what its forms use:
//! `db-csv`, `db-sqlite`, `db-parquet`, and the database
//! servers `db-postgres`, `db-mysql`, `db-odbc` (see [`engine`]).
//! Connections read their database's [`schema`]: tables, columns, keys,
//! foreign keys and indexes.

use std::cmp::Ordering;

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};

#[cfg(feature = "db-async")]
pub mod async_exec;
#[cfg(feature = "db-batchmove")]
pub mod batchmove;
pub mod bridge;
pub mod conndefs;
pub mod controls;
#[cfg(any(feature = "db-csv", feature = "db-classes"))]
pub mod csv;
#[cfg(feature = "db-decimal")]
pub mod decimal;
#[cfg(feature = "db-delta")]
pub mod delta;
pub mod engine;
pub mod errors;
#[cfg(feature = "db-events")]
pub mod events;
pub mod export;
#[cfg(all(test, feature = "db-postgres"))]
mod fakepg;
#[cfg(feature = "db-fetch")]
pub mod fetch;
pub mod fields;
pub mod filter;
pub mod grid;
#[cfg(feature = "db-localsql-component")]
pub mod localsql;
pub mod location;
#[cfg(feature = "db-login")]
pub mod login;
pub mod lookup;
pub mod memory;
#[cfg(feature = "db-metainfo")]
pub mod metainfo;
#[cfg(any(feature = "db-mysql", feature = "db-classes"))]
pub mod mysql;
pub mod navigator;
#[cfg(feature = "binding")]
pub mod objectset;
#[cfg(any(feature = "db-odbc", feature = "db-classes"))]
pub mod odbc;
pub mod params;
#[cfg(any(feature = "db-parquet", feature = "db-classes"))]
pub mod parquet;
#[cfg(feature = "db-pool")]
pub mod pool;
#[cfg(any(feature = "db-postgres", feature = "db-classes"))]
pub mod postgres;
pub(crate) mod querycomp;
#[cfg(feature = "db-reconnect")]
pub mod reconnect;
#[cfg(feature = "db-async")]
pub mod runner;
pub mod schema;
pub mod schemaadapter;
#[cfg(any(
    feature = "db-postgres",
    feature = "db-mysql",
    feature = "db-odbc",
    feature = "db-classes"
))]
pub mod server;
#[cfg(any(feature = "db-sqlite", feature = "db-classes"))]
pub mod sqlite;
#[cfg(feature = "db-macros")]
pub mod sqlprep;
#[cfg(feature = "db-storedproc")]
pub mod storedproc;
#[cfg(feature = "db-datetime")]
pub mod temporal;
#[cfg(feature = "db-trace")]
pub mod trace;
pub mod transaction;
pub mod updates;
#[cfg(feature = "db-updatesql")]
pub mod updatesql;
pub mod writer;

pub use conndefs::{ConnectionDef, add_definition, set_design_definitions};
pub use controls::DBRadioGroup;
#[cfg(feature = "db-decimal")]
pub use decimal::Decimal;
pub use errors::{DbError, DbErrorKind, last_error_kind};
pub use export::{DataSetExporter, ExportFormat};
#[cfg(feature = "db-fetch")]
pub use fetch::{
    Cursor, FetchItem, FetchItems, FetchMode, FetchOptions, FetchSpec, PageCursor, Position,
};
pub use fields::{
    Column, ColumnButtonStyle, DataSetFields, FieldOrigin, FieldType, PersistentField,
    ProviderFlag, ProviderFlags,
};
pub use filter::{FilterOption, FilterOptions};
pub use grid::DBGrid;
pub use location::{ActiveStoredUsage, ActiveStoredUse, FileLocation, LocationPrompt};
pub use lookup::{DBLookupComboBox, DBLookupListBox};
pub use memory::{FieldDef, MemDataSet};
pub use navigator::{DBNavigator, NavigateButton};
#[cfg(feature = "binding")]
pub use objectset::ObjectDataSet;
pub use params::{Macro, MacroDataType, Param, ParamType};
pub use schemaadapter::SchemaAdapter;
#[cfg(feature = "db-datetime")]
pub use temporal::{Guid, Timestamp};
pub use transaction::{SQLScript, SQLTransaction};
pub use updates::{
    ReconcileAction, ReconcileErrorArgs, RefreshMode, UpdateAction, UpdateErrorArgs, UpdateKind,
    UpdateMode, UpdateOptions, UpdateRecordArgs, UpdateRecordType, UpdateRecordTypes, UpdateStatus,
    apply_updates_max, commit_updates, reconcile, revert_record, undo_last_change,
};
#[cfg(feature = "db-updatesql")]
pub use updatesql::UpdateSQL;

// ---------------------------------------------------------------------------
// Fields and values
// ---------------------------------------------------------------------------

/// The type of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Integer,
    Float,
    Text,
    Boolean,
    Blob,
    /// An exact decimal (`NUMERIC`, `DECIMAL`).
    #[cfg(feature = "db-decimal")]
    Decimal,
    /// A `Currency`: a decimal of at most four decimals (`MONEY`).
    #[cfg(feature = "db-decimal")]
    Currency,
    #[cfg(feature = "db-datetime")]
    Date,
    #[cfg(feature = "db-datetime")]
    Time,
    #[cfg(feature = "db-datetime")]
    DateTime,
    /// A moment with its time zone (`timestamptz`).
    #[cfg(feature = "db-datetime")]
    Timestamp,
    #[cfg(feature = "db-datetime")]
    Guid,
}

impl FieldKind {
    /// Whether values of this type are numbers (shown right-aligned).
    pub fn is_numeric(self) -> bool {
        match self {
            FieldKind::Integer | FieldKind::Float => true,
            #[cfg(feature = "db-decimal")]
            FieldKind::Decimal | FieldKind::Currency => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum FieldValue {
    #[default]
    Null,
    Integer(i64),
    Float(f64),
    Text(String),
    Boolean(bool),
    Blob(Vec<u8>),
    #[cfg(feature = "db-decimal")]
    Decimal(decimal::Decimal),
    #[cfg(feature = "db-datetime")]
    Date(temporal::Date),
    #[cfg(feature = "db-datetime")]
    Time(temporal::Time),
    #[cfg(feature = "db-datetime")]
    DateTime(temporal::DateTime),
    #[cfg(feature = "db-datetime")]
    Timestamp(temporal::Timestamp),
    #[cfg(feature = "db-datetime")]
    Guid(temporal::Guid),
}

impl FieldValue {
    /// The value as a control shows it (empty for `NULL`).
    pub fn display(&self) -> String {
        match self {
            FieldValue::Null => String::new(),
            FieldValue::Integer(i) => i.to_string(),
            FieldValue::Float(f) => f.to_string(),
            FieldValue::Text(s) => s.clone(),
            FieldValue::Boolean(b) => if *b { "True" } else { "False" }.to_string(),
            FieldValue::Blob(b) => format!("({} bytes)", b.len()),
            #[cfg(feature = "db-decimal")]
            FieldValue::Decimal(d) => d.to_string(),
            #[cfg(feature = "db-datetime")]
            FieldValue::Date(v) => v.to_string(),
            #[cfg(feature = "db-datetime")]
            FieldValue::Time(v) => v.to_string(),
            #[cfg(feature = "db-datetime")]
            FieldValue::DateTime(v) => v.to_string(),
            #[cfg(feature = "db-datetime")]
            FieldValue::Timestamp(v) => v.to_string(),
            #[cfg(feature = "db-datetime")]
            FieldValue::Guid(v) => v.to_string(),
        }
    }

    /// `text` as a value of a field of type `kind`; empty text is `NULL`
    /// for every type but text.
    pub fn parse(kind: FieldKind, text: &str) -> Result<FieldValue, String> {
        let t = text.trim();
        if t.is_empty() && kind != FieldKind::Text {
            return Ok(FieldValue::Null);
        }
        match kind {
            FieldKind::Integer => t
                .parse()
                .map(FieldValue::Integer)
                .map_err(|_| format!("'{text}' is not a whole number")),
            FieldKind::Float => t
                .parse()
                .map(FieldValue::Float)
                .map_err(|_| format!("'{text}' is not a number")),
            FieldKind::Boolean => match t.to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "y" | "t" => Ok(FieldValue::Boolean(true)),
                "false" | "0" | "no" | "n" | "f" => Ok(FieldValue::Boolean(false)),
                _ => Err(format!("'{text}' is not True or False")),
            },
            FieldKind::Text => Ok(FieldValue::Text(text.to_string())),
            FieldKind::Blob => Err("binary fields cannot be edited as text".into()),
            #[cfg(feature = "db-decimal")]
            FieldKind::Decimal => decimal::Decimal::parse(t).map(FieldValue::Decimal),
            #[cfg(feature = "db-decimal")]
            FieldKind::Currency => {
                decimal::Decimal::parse(t).map(|d| FieldValue::Decimal(d.to_currency()))
            }
            #[cfg(feature = "db-datetime")]
            FieldKind::Date => temporal::Date::parse(t).map(FieldValue::Date),
            #[cfg(feature = "db-datetime")]
            FieldKind::Time => temporal::Time::parse(t).map(FieldValue::Time),
            #[cfg(feature = "db-datetime")]
            FieldKind::DateTime => temporal::DateTime::parse(t).map(FieldValue::DateTime),
            #[cfg(feature = "db-datetime")]
            FieldKind::Timestamp => temporal::Timestamp::parse(t).map(FieldValue::Timestamp),
            #[cfg(feature = "db-datetime")]
            FieldKind::Guid => temporal::Guid::parse(t).map(FieldValue::Guid),
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, FieldValue::Null)
    }

    /// A letter naming the type of a decimal, date, time, timestamp or GUID
    /// value (`None` for the plain types): text forms that must carry the
    /// type (parameters for an engine, the data package's bridge, deltas)
    /// write it with the value's [`display`](FieldValue::display) text.
    #[cfg_attr(
        not(any(feature = "db-decimal", feature = "db-datetime")),
        allow(dead_code)
    )]
    pub(crate) fn typed_code(&self) -> Option<char> {
        match self {
            #[cfg(feature = "db-decimal")]
            FieldValue::Decimal(_) => Some('d'),
            #[cfg(feature = "db-datetime")]
            FieldValue::Date(_) => Some('D'),
            #[cfg(feature = "db-datetime")]
            FieldValue::Time(_) => Some('t'),
            #[cfg(feature = "db-datetime")]
            FieldValue::DateTime(_) => Some('T'),
            #[cfg(feature = "db-datetime")]
            FieldValue::Timestamp(_) => Some('z'),
            #[cfg(feature = "db-datetime")]
            FieldValue::Guid(_) => Some('g'),
            _ => None,
        }
    }

    /// What [`typed_code`](FieldValue::typed_code) and the text made.  A
    /// type this build was made without (or text that does not read as
    /// one) is its text.
    pub(crate) fn from_typed(code: char, text: &str) -> FieldValue {
        let typed = match code {
            #[cfg(feature = "db-decimal")]
            'd' => decimal::Decimal::parse(text).ok().map(FieldValue::Decimal),
            #[cfg(feature = "db-datetime")]
            'D' => temporal::Date::parse(text).ok().map(FieldValue::Date),
            #[cfg(feature = "db-datetime")]
            't' => temporal::Time::parse(text).ok().map(FieldValue::Time),
            #[cfg(feature = "db-datetime")]
            'T' => temporal::DateTime::parse(text)
                .ok()
                .map(FieldValue::DateTime),
            #[cfg(feature = "db-datetime")]
            'z' => temporal::Timestamp::parse(text)
                .ok()
                .map(FieldValue::Timestamp),
            #[cfg(feature = "db-datetime")]
            'g' => temporal::Guid::parse(text).ok().map(FieldValue::Guid),
            _ => None,
        };
        typed.unwrap_or_else(|| FieldValue::Text(text.to_string()))
    }
    /// `AsString` (`NULL`: empty).
    pub fn as_string(&self) -> String {
        self.display()
    }
    /// `AsInteger` (`NULL`, or text that is not a number: 0).
    pub fn as_integer(&self) -> i64 {
        match self {
            FieldValue::Integer(i) => *i,
            FieldValue::Float(f) => f.round() as i64,
            FieldValue::Boolean(b) => i64::from(*b),
            FieldValue::Text(t) => t
                .trim()
                .parse::<i64>()
                .or_else(|_| t.trim().parse::<f64>().map(|f| f.round() as i64))
                .unwrap_or(0),
            #[cfg(feature = "db-decimal")]
            FieldValue::Decimal(d) => d.to_i64().unwrap_or(0),
            _ => 0,
        }
    }
    /// `AsFloat` (`NULL`, or text that is not a number: 0).
    pub fn as_float(&self) -> f64 {
        match self {
            FieldValue::Integer(i) => *i as f64,
            FieldValue::Float(f) => *f,
            FieldValue::Boolean(b) => f64::from(u8::from(*b)),
            FieldValue::Text(t) => t.trim().parse().unwrap_or(0.0),
            #[cfg(feature = "db-decimal")]
            FieldValue::Decimal(d) => d.to_f64(),
            _ => 0.0,
        }
    }
    /// `AsBoolean`.
    pub fn as_boolean(&self) -> bool {
        match self {
            FieldValue::Boolean(b) => *b,
            FieldValue::Integer(i) => *i != 0,
            FieldValue::Float(f) => *f != 0.0,
            FieldValue::Text(t) => matches!(
                t.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "y" | "t"
            ),
            #[cfg(feature = "db-decimal")]
            FieldValue::Decimal(d) => !d.is_zero(),
            _ => false,
        }
    }
    /// `AsBytes` of a BLOB (text: its UTF-8).
    pub fn as_bytes(&self) -> Vec<u8> {
        match self {
            FieldValue::Blob(b) => b.clone(),
            FieldValue::Null => Vec::new(),
            v => v.display().into_bytes(),
        }
    }
}

impl From<i64> for FieldValue {
    fn from(v: i64) -> Self {
        FieldValue::Integer(v)
    }
}
impl From<i32> for FieldValue {
    fn from(v: i32) -> Self {
        FieldValue::Integer(v.into())
    }
}
impl From<f64> for FieldValue {
    fn from(v: f64) -> Self {
        FieldValue::Float(v)
    }
}
impl From<bool> for FieldValue {
    fn from(v: bool) -> Self {
        FieldValue::Boolean(v)
    }
}
impl From<&str> for FieldValue {
    fn from(v: &str) -> Self {
        FieldValue::Text(v.into())
    }
}
impl From<String> for FieldValue {
    fn from(v: String) -> Self {
        FieldValue::Text(v)
    }
}
impl From<Vec<u8>> for FieldValue {
    fn from(v: Vec<u8>) -> Self {
        FieldValue::Blob(v)
    }
}
#[cfg(feature = "db-decimal")]
impl From<decimal::Decimal> for FieldValue {
    fn from(v: decimal::Decimal) -> Self {
        FieldValue::Decimal(v)
    }
}
#[cfg(feature = "db-datetime")]
macro_rules! typed_from {
    ($($ty:ident => $variant:ident),*) => {$(
        impl From<temporal::$ty> for FieldValue {
            fn from(v: temporal::$ty) -> Self {
                FieldValue::$variant(v)
            }
        }
    )*};
}
#[cfg(feature = "db-datetime")]
typed_from!(Date => Date, Time => Time, DateTime => DateTime, Timestamp => Timestamp, Guid => Guid);

/// Typed accessors (`AsBCD`, `AsCurrency`, `AsDateTime`, `AsGuid`...): a
/// value read as another type reads as far as it can (text is parsed, `NULL`
/// is zero or `None`).
#[cfg(feature = "db-decimal")]
impl FieldValue {
    /// `AsBCD`: the exact decimal (an integer, a float by its shortest
    /// text, text parsed; anything else, and `NULL`: zero).
    pub fn as_decimal(&self) -> decimal::Decimal {
        match self {
            FieldValue::Decimal(d) => *d,
            FieldValue::Integer(i) => decimal::Decimal::from_i64(*i),
            FieldValue::Float(f) => {
                decimal::Decimal::from_f64(*f).unwrap_or(decimal::Decimal::ZERO)
            }
            FieldValue::Boolean(b) => decimal::Decimal::from_i64(i64::from(*b)),
            FieldValue::Text(t) => decimal::Decimal::parse(t).unwrap_or(decimal::Decimal::ZERO),
            _ => decimal::Decimal::ZERO,
        }
    }
    /// `AsCurrency`: [`FieldValue::as_decimal`] kept to four decimals.
    pub fn as_currency(&self) -> decimal::Decimal {
        self.as_decimal().to_currency()
    }
}
#[cfg(feature = "db-datetime")]
impl FieldValue {
    /// `AsDateTime` as the CCL's date and time (`None`: `NULL`, or no
    /// date or time).  A timestamp is read by its own clock.
    pub fn as_date_time(&self) -> Option<crate::datetime::DateTime> {
        match self {
            FieldValue::Date(d) => Some(d.midnight().to_ccl()),
            FieldValue::DateTime(d) => Some(d.to_ccl()),
            FieldValue::Timestamp(t) => Some(t.wall().to_ccl()),
            FieldValue::Time(t) => {
                temporal::DateTime::from_parts(temporal::Date(0), *t).map(|d| d.to_ccl())
            }
            FieldValue::Text(t) => temporal::DateTime::parse(t).ok().map(|d| d.to_ccl()),
            _ => None,
        }
    }
    /// `AsGuid` (`None`: `NULL` or not a GUID).
    pub fn as_guid(&self) -> Option<temporal::Guid> {
        match self {
            FieldValue::Guid(g) => Some(*g),
            FieldValue::Text(t) => temporal::Guid::parse(t).ok(),
            FieldValue::Blob(b) => temporal::Guid::from_bytes(b),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub kind: FieldKind,
}

impl Field {
    pub fn new(name: impl Into<String>, kind: FieldKind) -> Self {
        Field {
            name: name.into(),
            kind,
        }
    }
}

/// A record: its values, and the key its storage finds it by (SQLite's
/// and DuckDB's `rowid`).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Option<i64>,
    pub values: Vec<FieldValue>,
}

/// `"a;b"` as names.
pub(crate) fn split_names(names: &str) -> Vec<String> {
    names
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------

/// `"name"`, quoted as an SQL identifier.
#[allow(dead_code)]
pub(crate) fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// A dataset's storage: where its records come from and changes go.
pub trait Backend {
    /// All the records.
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String>;
    /// Whether changes can be written.
    fn writable(&self) -> bool {
        true
    }
    /// Writes the whole table (files: CSV, Parquet) after any change;
    /// `false` writes record by record ([`Backend::update`], ...).
    fn whole_table(&self) -> bool {
        false
    }
    /// Whether `Refresh` reads the records again (`false`: the records
    /// live in the dataset only, as a `MemDataSet`'s).
    fn reloads(&self) -> bool {
        true
    }
    fn write_all(&mut self, _fields: &[Field], _rows: &[Row]) -> Result<(), String> {
        Err("this storage writes record by record".into())
    }
    fn update(&mut self, _fields: &[Field], _old: &Row, _new: &[FieldValue]) -> Result<(), String> {
        Err("this dataset is read-only".into())
    }
    /// Adds a record; its key, if the storage has keys.
    fn insert(&mut self, _fields: &[Field], _new: &[FieldValue]) -> Result<Option<i64>, String> {
        Err("this dataset is read-only".into())
    }
    /// Adds a record: its key, and the record as stored when the storage
    /// reads it back (the values the database filled in: serial keys,
    /// defaults).
    fn insert_returning(
        &mut self,
        fields: &[Field],
        new: &[FieldValue],
    ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
        Ok((self.insert(fields, new)?, None))
    }
    fn delete(&mut self, _fields: &[Field], _row: &Row) -> Result<(), String> {
        Err("this dataset is read-only".into())
    }
    /// Starts the unit of work `ApplyUpdates` writes the cached changes in
    /// (a savepoint or a transaction): `false` when the storage has none
    /// (each change is written as it goes).
    fn begin_batch(&mut self) -> Result<bool, String> {
        Ok(false)
    }
    /// Ends what [`Backend::begin_batch`] started: kept (`commit`) or
    /// rolled back.
    fn end_batch(&mut self, _commit: bool) -> Result<(), String> {
        Ok(())
    }
    /// The record `row` as stored now (`RefreshMode = rmAll`); `None`:
    /// the storage cannot say.
    fn refresh_row(
        &mut self,
        _fields: &[Field],
        _row: &Row,
    ) -> Result<Option<Vec<FieldValue>>, String> {
        Ok(None)
    }
    /// The fields that identify a record (the table's primary key), when
    /// the storage knows them.
    fn key_fields(&self) -> Vec<String> {
        Vec::new()
    }
    /// `FetchOptions` (`db-fetch`): the fields and a [`fetch::Cursor`] that
    /// reads the records a rowset at a time; `None` (the default): the
    /// storage has no cursor, [`Backend::load`] reads everything.
    #[cfg(feature = "db-fetch")]
    fn open_cursor(
        &mut self,
        _spec: &fetch::FetchSpec,
    ) -> Result<Option<fetch::OpenedCursor>, String> {
        Ok(None)
    }
    /// BLOB field `field` of `row`, read on its own (`FetchBlob`; for
    /// records read without their BLOBs).
    #[cfg(feature = "db-fetch")]
    fn fetch_blob(
        &mut self,
        _fields: &[Field],
        _row: &Row,
        _field: usize,
    ) -> Result<FieldValue, String> {
        Err("this storage reads BLOBs with the record".into())
    }
}

// ---------------------------------------------------------------------------
// The dataset
// ---------------------------------------------------------------------------

/// `TDataSetState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DataSetState {
    #[default]
    Inactive,
    Browse,
    Edit,
    Insert,
}

/// What a dataset can be told to do (`DBNavigator`'s buttons, more or
/// less).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataOp {
    First,
    Prior,
    Next,
    Last,
    /// To record `n` (0-based).
    MoveTo(usize),
    /// `MoveBy(n)`: `n` records on (back when negative).
    MoveBy(isize),
    /// A new record (`Insert` in the navigator); it is added at the end.
    Insert,
    /// `Append`: a new record at the end.
    Append,
    Delete,
    Edit,
    Post,
    Cancel,
    Refresh,
}

/// What happened (the result of [`DataSetCore::apply`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataEvent {
    Opened,
    Scrolled,
    Posted,
    Deleted,
}

/// A dataset's events (`BeforePost`, `OnCalcFields`, ...), for
/// [`DataSetHooks`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataSetEvent {
    BeforeOpen,
    AfterOpen,
    BeforeClose,
    AfterClose,
    BeforeInsert,
    AfterInsert,
    BeforeEdit,
    AfterEdit,
    BeforePost,
    AfterPost,
    BeforeCancel,
    AfterCancel,
    BeforeDelete,
    AfterDelete,
    BeforeScroll,
    AfterScroll,
    BeforeRefresh,
    AfterRefresh,
    OnNewRecord,
    OnCalcFields,
    OnFilterRecord,
    OnPostError,
    OnDeleteError,
    OnEditError,
    OnFieldGetText,
    OnFieldSetText,
    OnFieldValidate,
    OnFieldChange,
    OnUpdateRecord,
    OnUpdateError,
    OnReconcileError,
}

/// A position a dataset can come back to (`GetBookmark`), valid while
/// its record exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bookmark(pub u64);

crate::ccl_enum! {
    /// `TLocateOption`.
    pub enum LocateOption {
        CaseInsensitive => "loCaseInsensitive",
        PartialKey => "loPartialKey",
    }
}
pub type LocateOptions = crate::types::EnumSet<LocateOption>;

/// What an aggregate computes over the visible records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aggregate {
    Sum,
    Avg,
    Min,
    Max,
    Count,
}

/// The record the calculation and filter handlers see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    Row(usize),
    Buffer,
}

/// A dataset before a post or delete: its state, edit buffer and current
/// record (index, bookmark, values).
struct WriteSnapshot {
    state: DataSetState,
    buffer: Vec<FieldValue>,
    rec_no: usize,
    changed_field: Option<usize>,
    undo_len: usize,
    had_original: bool,
    record: Option<(usize, u64, Row)>,
}

/// The records of a dataset, its cursor and its edit buffer.  Every
/// change bumps [`DataSetCore::version`], which the bound controls watch.
///
/// The records are stored in load order; the dataset shows a view of
/// them: the ones that pass the filter and the master, in
/// `IndexFieldNames` order.  `RecNo` is a position in that view.
#[derive(Default)]
pub struct DataSetCore {
    fields: Vec<Field>,
    /// How many of `fields` are stored (the rest are calculated or
    /// looked up).
    stored: usize,
    /// The calculated and lookup fields, added after the stored ones.
    virtual_fields: Vec<Field>,
    rows: Vec<Row>,
    /// Each record's bookmark, beside `rows`.
    ids: Vec<u64>,
    next_id: u64,
    /// The records shown, as indices into `rows`.
    view: Vec<usize>,
    rec_no: usize,
    state: DataSetState,
    /// The record being edited or inserted.
    buffer: Vec<FieldValue>,
    version: u64,
    /// `DisableControls`: the version the controls see meanwhile.
    frozen: Option<u64>,
    disabled: u32,
    backend: Option<Box<dyn Backend>>,
    /// `Active` as set (opened or closed on the next idle cycle).
    pub(crate) want_active: bool,
    /// `ReadOnly`.
    pub read_only: bool,
    /// Why the last operation failed.
    pub last_error: Option<String>,
    filter: String,
    filtered: bool,
    filter_options: FilterOptions,
    filter_expr: Option<filter::Expr>,
    index_field_names: String,
    /// The master's record: detail field index and value to match.
    master: Option<Vec<(usize, FieldValue)>>,
    /// There is a master but it has no record: nothing is shown.
    master_none: bool,
    /// The master record last followed (`MasterSource`).
    pub(crate) master_seen: Option<(Option<ComponentId>, Option<Vec<FieldValue>>)>,
    /// The view needs `OnFilterRecord` (on the next idle cycle).
    pub(crate) view_dirty: bool,
    /// The calculated fields need computing (on the next idle cycle).
    pub(crate) calc_dirty: bool,
    /// The versions of the lookup datasets last computed from.
    pub(crate) lookup_seen: Vec<u64>,
    probe: Option<Probe>,
    cached_updates: bool,
    /// The records (stored fields only) as they were before the first
    /// cached change.
    original: Option<Vec<(u64, Row)>>,
    /// The field last set (`OnDataChange`'s argument).
    changed_field: Option<usize>,
    /// `UpdateOptions`.
    update_options: updates::UpdateOptions,
    /// `FilterChanges` (`None`: the default, every record).
    filter_changes: Option<updates::UpdateRecordTypes>,
    /// The cached changes in order (`UndoLastChange`).
    undo_log: Vec<updates::UndoEntry>,
    /// Why records failed to apply (`RowError`), by bookmark.
    row_errors: std::collections::HashMap<u64, String>,
    /// `FetchOptions` and the storage's reading position.
    #[cfg(feature = "db-fetch")]
    fetch: fetch::FetchState,
}

impl std::fmt::Debug for DataSetCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataSetCore")
            .field("fields", &self.fields)
            .field("records", &self.view.len())
            .field("rec_no", &self.rec_no)
            .field("state", &self.state)
            .finish()
    }
}

impl DataSetCore {
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }
    /// How many of the fields are stored (the others are calculated or
    /// looked up).
    pub fn stored_field_count(&self) -> usize {
        self.stored
    }
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.fields
            .iter()
            .position(|f| f.name.eq_ignore_ascii_case(name))
    }
    pub fn state(&self) -> DataSetState {
        self.state
    }
    pub fn active(&self) -> bool {
        self.state != DataSetState::Inactive
    }
    /// Bumped by every change; frozen while controls are disabled.
    pub fn version(&self) -> u64 {
        self.frozen.unwrap_or(self.version)
    }
    /// `RecordCount`: the records shown (filtered, of the master).
    pub fn record_count(&self) -> usize {
        self.view.len()
    }
    /// `RecNo`, 0-based.
    pub fn rec_no(&self) -> usize {
        self.rec_no
    }
    /// `Bof`: on the first record (or there are none).
    pub fn bof(&self) -> bool {
        self.rec_no == 0
    }
    /// `Eof`: on the last record (or there are none).
    pub fn eof(&self) -> bool {
        // More records may follow: moving on reads them.
        #[cfg(feature = "db-fetch")]
        if self.more_to_fetch() && self.rec_no + 1 >= self.view.len() {
            return false;
        }
        self.rec_no + 1 >= self.view.len()
    }
    /// `IsEmpty`.
    pub fn is_empty(&self) -> bool {
        self.view.is_empty() && self.state != DataSetState::Insert
    }
    /// Every record loaded, in storage order, filtered or not.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    /// Record `n` as shown (0-based).
    pub fn record(&self, n: usize) -> Option<&Row> {
        self.rows.get(*self.view.get(n)?)
    }
    /// The records as shown.
    pub fn records(&self) -> impl Iterator<Item = &Row> + '_ {
        self.view.iter().map(|&i| &self.rows[i])
    }
    /// Whether records can be changed.
    pub fn can_modify(&self) -> bool {
        #[cfg(feature = "db-fetch")]
        if self.unidirectional() {
            return false;
        }
        self.active() && !self.read_only && self.backend.as_ref().is_some_and(|b| b.writable())
    }
    /// Whether the current record has unposted changes.
    pub fn modified(&self) -> bool {
        matches!(self.state, DataSetState::Edit | DataSetState::Insert)
    }
    /// The field changed last (for `OnDataChange`).
    pub fn changed_field(&self) -> Option<&str> {
        self.changed_field
            .and_then(|i| self.fields.get(i))
            .map(|f| f.name.as_str())
    }

    fn current_index(&self) -> Option<usize> {
        self.view.get(self.rec_no).copied()
    }

    /// Field `i` of the current record (the edit buffer while editing).
    pub fn value(&self, i: usize) -> Option<&FieldValue> {
        match self.probe {
            Some(Probe::Row(r)) => return self.rows.get(r)?.values.get(i),
            Some(Probe::Buffer) => return self.buffer.get(i),
            None => {}
        }
        match self.state {
            DataSetState::Edit | DataSetState::Insert => self.buffer.get(i),
            DataSetState::Browse => self.rows.get(self.current_index()?)?.values.get(i),
            DataSetState::Inactive => None,
        }
    }
    /// `FieldByName(name).Value`.
    pub fn field_by_name(&self, name: &str) -> Option<&FieldValue> {
        self.value(self.field_index(name)?)
    }
    /// `FieldByName(name).Value`, `NULL` when there is no such field.
    pub fn get(&self, name: &str) -> FieldValue {
        self.field_by_name(name)
            .cloned()
            .unwrap_or(FieldValue::Null)
    }
    /// The current record's values (the edit buffer while editing).
    pub fn current_values(&self) -> Vec<FieldValue> {
        (0..self.fields.len())
            .map(|i| self.value(i).cloned().unwrap_or(FieldValue::Null))
            .collect()
    }

    fn bump(&mut self) {
        self.version += 1;
    }

    /// The calculated and lookup fields the next open adds.
    pub fn set_virtual_fields(&mut self, fields: Vec<Field>) {
        self.virtual_fields = fields;
    }

    /// Opens the dataset on `backend`.
    pub fn open(&mut self, mut backend: Box<dyn Backend>) -> Result<(), String> {
        let (fields, rows) = self.load_records(&mut *backend)?;
        self.state = DataSetState::Browse;
        self.backend = Some(backend);
        self.take_records(fields, rows);
        self.rec_no = 0;
        self.buffer.clear();
        self.want_active = true;
        self.last_error = None;
        self.original = None;
        self.undo_log.clear();
        self.row_errors.clear();
        self.master_seen = None;
        self.bump();
        Ok(())
    }

    /// The fields and the records `backend` gives on opening: all of them,
    /// or (`FetchOptions`, `db-fetch`) the first rowset.
    fn load_records(
        &mut self,
        backend: &mut dyn Backend,
    ) -> Result<(Vec<Field>, Vec<Row>), String> {
        #[cfg(feature = "db-fetch")]
        if let Some(r) = self.fetch_open(backend)? {
            return Ok(r);
        }
        backend.load()
    }

    /// Takes loaded records: the virtual fields added, bookmarks given,
    /// the filter parsed and the view built.
    fn take_records(&mut self, mut fields: Vec<Field>, mut rows: Vec<Row>) {
        self.stored = fields.len();
        for v in &self.virtual_fields {
            if !fields.iter().any(|f| f.name.eq_ignore_ascii_case(&v.name)) {
                fields.push(v.clone());
            }
        }
        for r in &mut rows {
            r.values.resize(fields.len(), FieldValue::Null);
        }
        self.fields = fields;
        self.ids = (0..rows.len()).map(|_| self.new_id()).collect();
        self.rows = rows;
        self.calc_dirty = self.fields.len() > self.stored;
        self.lookup_seen.clear();
        self.parse_filter();
        self.rebuild_view();
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn close(&mut self) {
        self.fields.clear();
        self.rows.clear();
        self.ids.clear();
        self.view.clear();
        self.rec_no = 0;
        self.buffer.clear();
        self.state = DataSetState::Inactive;
        self.backend = None;
        self.want_active = false;
        self.original = None;
        self.undo_log.clear();
        self.row_errors.clear();
        self.filter_expr = None;
        self.master_seen = None;
        #[cfg(feature = "db-fetch")]
        self.fetch_close();
        self.bump();
    }

    /// Sets field `i` of the current record, starting an edit (or an
    /// insert into an empty dataset) when browsing.
    pub fn set_value(&mut self, i: usize, value: FieldValue) -> Result<(), String> {
        if let Some(p) = self.probe {
            // A calculation (`OnCalcFields`) writes the record it is shown.
            let slot = match p {
                Probe::Row(r) => self.rows.get_mut(r).and_then(|r| r.values.get_mut(i)),
                Probe::Buffer => self.buffer.get_mut(i),
            };
            *slot.ok_or_else(|| format!("no field {i}"))? = value;
            return Ok(());
        }
        if !self.can_modify() {
            return Err("the dataset is read-only".into());
        }
        if self.state == DataSetState::Browse {
            if self.view.is_empty() {
                self.apply(DataOp::Insert)?;
            } else {
                self.apply(DataOp::Edit)?;
            }
        }
        let slot = self
            .buffer
            .get_mut(i)
            .ok_or_else(|| format!("no field {i}"))?;
        if *slot != value {
            *slot = value;
            self.changed_field = Some(i);
            self.bump();
        }
        Ok(())
    }

    /// Sets field `name` from text, converted to the field's type.
    pub fn set_text(&mut self, name: &str, text: &str) -> Result<(), String> {
        let i = self
            .field_index(name)
            .ok_or_else(|| format!("no field {name}"))?;
        let v = FieldValue::parse(self.fields[i].kind, text)?;
        self.set_value(i, v)
    }

    /// `ClearFields`: every field of the record being edited `NULL`.
    pub fn clear_fields(&mut self) -> Result<(), String> {
        if !self.modified() {
            return Err("the dataset is not in edit or insert mode".into());
        }
        self.buffer.iter_mut().for_each(|v| *v = FieldValue::Null);
        self.bump();
        Ok(())
    }

    /// The view position `op` moves to.
    fn target(&self, op: DataOp) -> Option<usize> {
        let last = self.view.len().saturating_sub(1);
        Some(match op {
            DataOp::First => 0,
            DataOp::Prior => self.rec_no.saturating_sub(1),
            DataOp::Next => (self.rec_no + 1).min(last),
            DataOp::Last => last,
            DataOp::MoveTo(n) => n.min(last),
            DataOp::MoveBy(n) => (self.rec_no as isize)
                .saturating_add(n)
                .clamp(0, last as isize) as usize,
            _ => return None,
        })
    }

    /// Does `op` (no events: see [`apply`]); what happened.
    pub fn apply(&mut self, op: DataOp) -> Result<Option<DataEvent>, String> {
        if !self.active() {
            return Err("the dataset is not open".into());
        }
        let r = self.apply_open(op);
        self.last_error = r.as_ref().err().cloned();
        r
    }

    fn apply_open(&mut self, op: DataOp) -> Result<Option<DataEvent>, String> {
        // Moving to the end of the records read reads more.
        #[cfg(feature = "db-fetch")]
        self.fetch_for_op(op)?;
        if let Some(t) = self.target(op) {
            // Leaving a changed record posts it, as in Delphi.
            if self.modified() && (t != self.rec_no || self.state == DataSetState::Insert) {
                self.post()?;
            }
            let t = self.target(op).unwrap_or(0);
            if t == self.rec_no {
                return Ok(None);
            }
            self.rec_no = t;
            self.bump();
            return Ok(Some(DataEvent::Scrolled));
        }
        match op {
            DataOp::Edit => {
                if self.state == DataSetState::Browse {
                    if !self.can_modify() {
                        return Err("the dataset is read-only".into());
                    }
                    let i = self.current_index().ok_or("there is no record to edit")?;
                    self.buffer = self.rows[i].values.clone();
                    self.state = DataSetState::Edit;
                    self.bump();
                }
                Ok(None)
            }
            DataOp::Insert | DataOp::Append => {
                if !self.can_modify() {
                    return Err("the dataset is read-only".into());
                }
                // The new record joins the others: the rest is read first.
                #[cfg(feature = "db-fetch")]
                self.fetch_everything();
                if self.modified() {
                    self.post()?;
                }
                self.buffer = vec![FieldValue::Null; self.fields.len()];
                self.state = DataSetState::Insert;
                self.bump();
                Ok(None)
            }
            DataOp::Post => self
                .post()
                .map(|posted| posted.then_some(DataEvent::Posted)),
            DataOp::Cancel => {
                if self.modified() {
                    self.state = DataSetState::Browse;
                    self.buffer.clear();
                    self.bump();
                }
                Ok(None)
            }
            DataOp::Delete => {
                if self.state == DataSetState::Insert {
                    return self.apply_open(DataOp::Cancel);
                }
                if !self.can_modify() {
                    return Err("the dataset is read-only".into());
                }
                #[cfg(feature = "db-fetch")]
                self.fetch_everything();
                let Some(i) = self.current_index() else {
                    return Ok(None);
                };
                if self.cached_updates {
                    self.snapshot();
                    let (id, row) = (self.ids[i], self.rows[i].clone());
                    self.log_change(updates::UndoEntry::Delete { id, row, at: i });
                } else {
                    let backend = self
                        .backend
                        .as_deref_mut()
                        .ok_or("the dataset is not open")?;
                    if backend.whole_table() {
                        let rows: Vec<Row> = self
                            .rows
                            .iter()
                            .enumerate()
                            .filter(|(k, _)| *k != i)
                            .map(|(_, r)| stored_row(r, self.stored))
                            .collect();
                        backend.write_all(&self.fields[..self.stored], &rows)?;
                    } else {
                        // Record by record: only the removed one is written.
                        backend.delete(&self.fields[..self.stored], &self.rows[i])?;
                    }
                }
                self.rows.remove(i);
                self.ids.remove(i);
                self.view.remove(self.rec_no);
                self.view
                    .iter_mut()
                    .filter(|k| **k > i)
                    .for_each(|k| *k -= 1);
                // Deleting while editing drops the edit (as `Cancel` would).
                self.state = DataSetState::Browse;
                self.buffer.clear();
                self.rec_no = self.rec_no.min(self.view.len().saturating_sub(1));
                self.bump();
                Ok(Some(DataEvent::Deleted))
            }
            DataOp::Refresh => {
                if self.modified() {
                    self.post()?;
                }
                if self.original.is_some() {
                    return Err("the dataset has updates that are not applied".into());
                }
                let mut backend = self.backend.take().ok_or("the dataset is not open")?;
                let loaded = if backend.reloads() {
                    Some(self.load_records(&mut *backend))
                } else {
                    None
                };
                self.backend = Some(backend);
                if let Some(loaded) = loaded {
                    let (fields, rows) = loaded?;
                    let current = self
                        .current_index()
                        .and_then(|i| self.rows.get(i))
                        .and_then(|r| r.key);
                    let at = self.rec_no;
                    self.take_records(fields, rows);
                    // Back to the same record (by key), else the same position.
                    self.rec_no = current
                        .and_then(|k| self.view.iter().position(|&i| self.rows[i].key == Some(k)))
                        .unwrap_or(at.min(self.view.len().saturating_sub(1)));
                }
                self.bump();
                Ok(Some(DataEvent::Scrolled))
            }
            _ => Ok(None),
        }
    }

    /// Keeps the records as they are before the first cached change.
    fn snapshot(&mut self) {
        // The changes are told from the records as they were: all of them.
        #[cfg(feature = "db-fetch")]
        if self.original.is_none() {
            self.fetch_everything();
        }
        if self.original.is_none() {
            self.original = Some(
                self.ids
                    .iter()
                    .zip(&self.rows)
                    .map(|(id, r)| (*id, stored_row(r, self.stored)))
                    .collect(),
            );
        }
    }

    /// Posts the edited or inserted record; `false` when there was none.
    fn post(&mut self) -> Result<bool, String> {
        let stored = self.stored;
        match self.state {
            // Only storage written as a whole needs a copy of the table as
            // it will be; record by record, the rows change after success.
            DataSetState::Edit => {
                let i = self.current_index().ok_or("there is no record to post")?;
                if self.cached_updates {
                    self.snapshot();
                    let (id, before) = (self.ids[i], self.rows[i].values.clone());
                    self.log_change(updates::UndoEntry::Edit { id, before });
                } else {
                    let backend = self
                        .backend
                        .as_deref_mut()
                        .ok_or("the dataset is not open")?;
                    if backend.whole_table() {
                        let rows: Vec<Row> = self
                            .rows
                            .iter()
                            .enumerate()
                            .map(|(k, r)| {
                                if k == i {
                                    Row {
                                        key: r.key,
                                        values: self.buffer[..stored].to_vec(),
                                    }
                                } else {
                                    stored_row(r, stored)
                                }
                            })
                            .collect();
                        backend.write_all(&self.fields[..stored], &rows)?;
                    } else {
                        backend.update(
                            &self.fields[..stored],
                            &self.rows[i],
                            &self.buffer[..stored],
                        )?;
                        // `RefreshMode = rmAll`: the record as the database has it now.
                        if self.update_options.refresh_mode == updates::RefreshMode::All
                            && let Some(v) = backend.refresh_row(
                                &self.fields[..stored],
                                &Row {
                                    key: self.rows[i].key,
                                    values: self.buffer[..stored].to_vec(),
                                },
                            )?
                        {
                            self.buffer.splice(..stored, v.into_iter().take(stored));
                        }
                    }
                }
                self.rows[i].values = std::mem::take(&mut self.buffer);
            }
            DataSetState::Insert => {
                let key = if self.cached_updates {
                    self.snapshot();
                    None
                } else {
                    let backend = self
                        .backend
                        .as_deref_mut()
                        .ok_or("the dataset is not open")?;
                    if backend.whole_table() {
                        let mut rows: Vec<Row> =
                            self.rows.iter().map(|r| stored_row(r, stored)).collect();
                        rows.push(Row {
                            key: None,
                            values: self.buffer[..stored].to_vec(),
                        });
                        backend.write_all(&self.fields[..stored], &rows)?;
                        None
                    } else {
                        let (key, stored_values) = backend
                            .insert_returning(&self.fields[..stored], &self.buffer[..stored])?;
                        if let Some(v) = stored_values {
                            for (slot, v) in self.buffer.iter_mut().zip(v.into_iter().take(stored))
                            {
                                *slot = v;
                            }
                        }
                        if self.update_options.refresh_mode == updates::RefreshMode::All
                            && let Some(v) = backend.refresh_row(
                                &self.fields[..stored],
                                &Row {
                                    key,
                                    values: self.buffer[..stored].to_vec(),
                                },
                            )?
                        {
                            self.buffer.splice(..stored, v.into_iter().take(stored));
                        }
                        key
                    }
                };
                self.rows.push(Row {
                    key,
                    values: std::mem::take(&mut self.buffer),
                });
                let id = self.new_id();
                self.ids.push(id);
                self.log_change(updates::UndoEntry::Insert { id });
                self.view.push(self.rows.len() - 1);
                self.rec_no = self.view.len() - 1;
            }
            _ => return Ok(false),
        }
        self.buffer.clear();
        self.state = DataSetState::Browse;
        self.bump();
        Ok(true)
    }

    /// What a post or delete changes, for [`DataSetCore::undo_write`].
    fn write_snapshot(&self) -> WriteSnapshot {
        WriteSnapshot {
            state: self.state,
            buffer: self.buffer.clone(),
            rec_no: self.rec_no,
            changed_field: self.changed_field,
            undo_len: self.undo_log.len(),
            had_original: self.original.is_some(),
            record: self
                .current_index()
                .map(|i| (i, self.ids[i], self.rows[i].clone())),
        }
    }

    /// Takes back a post or delete (`done`: what it did) whose transaction
    /// failed to commit: the records, the state and the edit buffer as
    /// they were before.
    fn undo_write(&mut self, s: WriteSnapshot, done: Option<DataEvent>) {
        match (done, s.state) {
            (Some(DataEvent::Posted), DataSetState::Edit) => {
                if let Some((i, _, row)) = s.record {
                    self.rows[i] = row;
                }
            }
            (Some(DataEvent::Posted), DataSetState::Insert) => {
                if let Some(k) = self.rows.len().checked_sub(1) {
                    self.rows.pop();
                    self.ids.pop();
                    self.view.retain(|&v| v != k);
                }
            }
            (Some(DataEvent::Deleted), _) => {
                if let Some((i, id, row)) = s.record {
                    self.rows.insert(i, row);
                    self.ids.insert(i, id);
                    self.view
                        .iter_mut()
                        .filter(|k| **k >= i)
                        .for_each(|k| *k += 1);
                    self.view.insert(s.rec_no.min(self.view.len()), i);
                }
            }
            _ => {}
        }
        self.state = s.state;
        self.buffer = s.buffer;
        self.rec_no = s.rec_no;
        self.changed_field = s.changed_field;
        self.undo_log.truncate(s.undo_len);
        if !s.had_original {
            self.original = None;
        }
        self.bump();
    }

    // ---- the view: filter, master, order ---------------------------------

    /// `Filter`.
    pub fn filter(&self) -> &str {
        &self.filter
    }
    /// `Filter := text`; an expression that does not parse filters
    /// nothing out (the reason is in [`DataSetCore::last_error`]).
    pub fn set_filter(&mut self, text: impl Into<String>) {
        self.filter = text.into();
        self.parse_filter();
        self.view_changed();
    }
    /// `Filtered`.
    pub fn filtered(&self) -> bool {
        self.filtered
    }
    pub fn set_filtered(&mut self, v: bool) {
        if self.filtered != v {
            self.filtered = v;
            self.view_changed();
        }
    }
    /// `FilterOptions`.
    pub fn filter_options(&self) -> FilterOptions {
        self.filter_options
    }
    pub fn set_filter_options(&mut self, v: FilterOptions) {
        self.filter_options = v;
        self.view_changed();
    }
    /// `IndexFieldNames`: the order the records are shown in (`name;age`,
    /// `age:D` descending).
    pub fn index_field_names(&self) -> &str {
        &self.index_field_names
    }
    pub fn set_index_field_names(&mut self, v: impl Into<String>) {
        self.index_field_names = v.into();
        self.view_changed();
    }

    fn parse_filter(&mut self) {
        self.filter_expr = None;
        if self.filter.trim().is_empty() || self.fields.is_empty() {
            return;
        }
        match filter::parse(&self.filter, &self.fields) {
            Ok(e) => self.filter_expr = Some(e),
            Err(e) => self.last_error = Some(format!("Filter: {e}")),
        }
    }

    fn view_changed(&mut self) {
        if self.active() {
            self.rebuild_view();
            self.view_dirty = true;
        }
    }

    /// Whether stored record `i` passes the master and the filter
    /// expression (not `OnFilterRecord`).
    fn passes(&self, i: usize) -> bool {
        if self.master_none {
            return false;
        }
        let row = &self.rows[i];
        if let Some(m) = &self.master
            && m.iter().any(|(f, v)| {
                row.values
                    .get(*f)
                    .is_none_or(|x| x.is_null() || filter::compare(x, v, false) != Ordering::Equal)
            })
        {
            return false;
        }
        match (&self.filter_expr, self.filtered) {
            (Some(e), true) => e.accepts(
                &|k| row.values.get(k).cloned().unwrap_or(FieldValue::Null),
                self.filter_options,
            ),
            _ => true,
        }
    }

    /// Builds the view again from the master and the filter expression.
    pub fn rebuild_view(&mut self) {
        // A sort or a master needs every record; a filter at least one.
        #[cfg(feature = "db-fetch")]
        self.fetch_for_view();
        // `FilterChanges`: only records of some update statuses.
        let changes = self.change_filter();
        let keep = (0..self.rows.len())
            .filter(|&i| self.passes(i) && changes.as_ref().is_none_or(|c| c[i]))
            .collect();
        self.set_view(keep);
    }

    /// Shows the records `keep` (indices into the stored records), sorted
    /// by `IndexFieldNames`, staying on the current record if it is there.
    fn set_view(&mut self, mut keep: Vec<usize>) {
        let keys: Vec<(usize, bool)> = split_names(&self.index_field_names)
            .iter()
            .filter_map(|n| {
                let (name, desc) = match n.rsplit_once(':') {
                    Some((name, d)) => (name.trim(), d.trim().eq_ignore_ascii_case("D")),
                    None => match n.rsplit_once(' ') {
                        Some((name, d)) if d.eq_ignore_ascii_case("desc") => (name.trim(), true),
                        _ => (n.as_str(), false),
                    },
                };
                self.field_index(name).map(|i| (i, desc))
            })
            .collect();
        if !keys.is_empty() {
            let rows = &self.rows;
            // Stable and identical to the serial sort; big sets use several threads.
            crate::par::par_sort_by(&mut keep, |&a, &b| {
                for &(k, desc) in &keys {
                    let o = filter::sort_compare(&rows[a].values[k], &rows[b].values[k], true);
                    if o != Ordering::Equal {
                        return if desc { o.reverse() } else { o };
                    }
                }
                Ordering::Equal
            });
        }
        let current = self.current_index();
        self.view = keep;
        self.rec_no = current
            .and_then(|c| self.view.iter().position(|&i| i == c))
            .unwrap_or(0);
        self.bump();
    }

    /// Follows a master record: only the records whose fields match
    /// `values` are shown (`None`: no master; `Some(None)`: the master has
    /// no record, nothing is shown).
    pub fn set_master(&mut self, values: Option<Option<Vec<(usize, FieldValue)>>>) {
        match values {
            None => {
                self.master = None;
                self.master_none = false;
            }
            Some(None) => {
                self.master = None;
                self.master_none = true;
            }
            Some(Some(v)) => {
                self.master = Some(v);
                self.master_none = false;
            }
        }
        self.rebuild_view();
        self.rec_no = 0;
    }

    // ---- searching ---------------------------------------------------------

    /// The view position of the first record whose `key_fields` (`a;b`)
    /// match `values`.
    pub fn locate_index(
        &self,
        key_fields: &str,
        values: &[FieldValue],
        options: LocateOptions,
    ) -> Option<usize> {
        let keys: Vec<usize> = split_names(key_fields)
            .iter()
            .map(|n| self.field_index(n))
            .collect::<Option<_>>()?;
        if keys.is_empty() || keys.len() != values.len() {
            return None;
        }
        let ci = options.contains(LocateOption::CaseInsensitive);
        let partial = options.contains(LocateOption::PartialKey);
        self.view.iter().position(|&r| {
            keys.iter().zip(values).all(|(&k, want)| {
                let have = &self.rows[r].values[k];
                match (have, want) {
                    (FieldValue::Text(h), FieldValue::Text(w)) if partial => {
                        if ci {
                            h.to_lowercase().starts_with(&w.to_lowercase())
                        } else {
                            h.starts_with(w.as_str())
                        }
                    }
                    _ => {
                        !have.is_null() && filter::compare(have, want, ci) == Ordering::Equal
                            || (have.is_null() && want.is_null())
                    }
                }
            })
        })
    }

    /// `Lookup`: the `result_fields` of the record whose `key_fields`
    /// match `values` (the cursor does not move).
    pub fn lookup(
        &self,
        key_fields: &str,
        values: &[FieldValue],
        result_fields: &str,
    ) -> Option<Vec<FieldValue>> {
        let at = self.locate_index(key_fields, values, LocateOptions::empty())?;
        let row = self.record(at)?;
        split_names(result_fields)
            .iter()
            .map(|n| self.field_index(n).map(|i| row.values[i].clone()))
            .collect()
    }

    /// The view positions of the records `expr` (a filter expression)
    /// accepts.
    pub fn matching(&self, expr: &str) -> Result<Vec<usize>, String> {
        let e = filter::parse(expr, &self.fields)?;
        Ok((0..self.view.len())
            .filter(|&p| {
                e.accepts(
                    &|k| {
                        self.rows[self.view[p]]
                            .values
                            .get(k)
                            .cloned()
                            .unwrap_or(FieldValue::Null)
                    },
                    self.filter_options,
                )
            })
            .collect())
    }

    // ---- bookmarks ---------------------------------------------------------

    /// `GetBookmark`: the current record's.
    pub fn bookmark(&self) -> Option<Bookmark> {
        self.current_index().map(|i| Bookmark(self.ids[i]))
    }
    /// The view position of bookmark `b`, if its record is shown.
    pub fn bookmark_position(&self, b: Bookmark) -> Option<usize> {
        self.view.iter().position(|&i| self.ids[i] == b.0)
    }
    /// `BookmarkValid`.
    pub fn bookmark_valid(&self, b: Bookmark) -> bool {
        self.bookmark_position(b).is_some()
    }
    /// The bookmark of the record shown at `n`.
    pub fn bookmark_at(&self, n: usize) -> Option<Bookmark> {
        self.view.get(n).map(|&i| Bookmark(self.ids[i]))
    }

    // ---- controls ----------------------------------------------------------

    /// `DisableControls`: bound controls do not follow until the matching
    /// `EnableControls`.
    pub fn disable_controls(&mut self) {
        if self.disabled == 0 {
            self.frozen = Some(self.version);
        }
        self.disabled += 1;
    }
    /// `EnableControls`.
    pub fn enable_controls(&mut self) {
        if self.disabled > 0 {
            self.disabled -= 1;
            if self.disabled == 0 {
                self.frozen = None;
                self.bump();
            }
        }
    }
    /// `ControlsDisabled`.
    pub fn controls_disabled(&self) -> bool {
        self.disabled > 0
    }

    // ---- cached updates ----------------------------------------------------

    /// `CachedUpdates`: changes stay in the dataset until
    /// [`DataSetCore::apply_updates`].
    pub fn cached_updates(&self) -> bool {
        self.cached_updates
    }
    pub fn set_cached_updates(&mut self, v: bool) {
        self.cached_updates = v;
    }
    /// `UpdatesPending`.
    pub fn updates_pending(&self) -> bool {
        self.original.is_some() && self.change_count() > 0
    }
    // ---- aggregates --------------------------------------------------------

    /// `field`'s aggregate over the records shown (`NULL` values left
    /// out; `NULL` when there are none, `Count` aside).
    pub fn aggregate(&self, field: &str, kind: Aggregate) -> FieldValue {
        let Some(i) = self.field_index(field) else {
            return FieldValue::Null;
        };
        let values: Vec<&FieldValue> = self
            .records()
            .map(|r| &r.values[i])
            .filter(|v| !v.is_null())
            .collect();
        // Decimals (and whole numbers among them) add up exactly: the sum
        // has the decimals of the most precise value, an average four more.
        #[cfg(feature = "db-decimal")]
        if matches!(kind, Aggregate::Sum | Aggregate::Avg)
            && values.iter().any(|v| matches!(v, FieldValue::Decimal(_)))
            && values
                .iter()
                .all(|v| matches!(v, FieldValue::Decimal(_) | FieldValue::Integer(_)))
        {
            let decimals: Vec<decimal::Decimal> = values.iter().map(|v| v.as_decimal()).collect();
            let scale = decimals.iter().map(|d| d.scale()).max().unwrap_or(0);
            let exact =
                decimal::Decimal::sum(decimals.iter().copied()).and_then(|sum| match kind {
                    Aggregate::Sum => Some(sum),
                    _ => sum
                        .checked_div(
                            decimal::Decimal::from_i64(decimals.len() as i64),
                            (scale + 4).min(decimal::MAX_SCALE),
                        )
                        .map(|a| a.trim_to(scale)),
                });
            if let Some(v) = exact {
                return FieldValue::Decimal(v);
            }
        }
        // Whole numbers stay whole unless their sum overflows.
        let int_sum = || {
            values.iter().try_fold(0i64, |acc, v| {
                if let FieldValue::Integer(i) = v {
                    acc.checked_add(*i)
                } else {
                    None
                }
            })
        };
        match kind {
            Aggregate::Count => FieldValue::Integer(values.len() as i64),
            _ if values.is_empty() => FieldValue::Null,
            Aggregate::Sum => match int_sum() {
                Some(sum) => FieldValue::Integer(sum),
                None => FieldValue::Float(values.iter().map(|v| v.as_float()).sum()),
            },
            Aggregate::Avg => FieldValue::Float(
                values.iter().map(|v| v.as_float()).sum::<f64>() / values.len() as f64,
            ),
            Aggregate::Min => values
                .iter()
                .min_by(|a, b| filter::compare(a, b, true))
                .map(|v| (*v).clone())
                .unwrap_or(FieldValue::Null),
            Aggregate::Max => values
                .iter()
                .max_by(|a, b| filter::compare(a, b, true))
                .map(|v| (*v).clone())
                .unwrap_or(FieldValue::Null),
        }
    }

    /// Bumps the version (records changed outside an operation).
    pub fn touch(&mut self) {
        self.bump();
    }
}

/// `r` with its stored fields only.
fn stored_row(r: &Row, stored: usize) -> Row {
    Row {
        key: r.key,
        values: r.values[..stored.min(r.values.len())].to_vec(),
    }
}

// ---------------------------------------------------------------------------
// Event arguments
// ---------------------------------------------------------------------------

/// The argument of the `Before*` events: set `abort` to stop the
/// operation (Delphi's `Abort`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AbortArgs {
    pub abort: bool,
}

/// `OnFilterRecord`: the record is the dataset's current one while the
/// handler runs; clear `accept` to hide it.
#[derive(Clone, Debug, PartialEq)]
pub struct FilterRecordArgs {
    pub accept: bool,
}

crate::ccl_enum! {
    /// `TDataAction`: what follows a failed post, edit or delete.
    pub enum DataAction {
        Fail => "daFail",
        Abort => "daAbort",
        Retry => "daRetry",
    }
}

/// `OnPostError`, `OnDeleteError`, `OnEditError`.
#[derive(Clone, Debug, PartialEq)]
pub struct DataSetErrorArgs {
    pub message: String,
    /// What kind of error it is (see [`errors::classify`]).
    pub kind: DbErrorKind,
    pub action: DataAction,
}

/// `OnFieldGetText` (`text` is what is shown: change it) and
/// `OnFieldSetText` (`text` was typed: set `value` and `handled`).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldTextArgs {
    pub field: String,
    pub value: FieldValue,
    pub text: String,
    /// `DisplayText`: shown in a grid or label (not an editor).
    pub display_text: bool,
    pub handled: bool,
}

/// `OnFieldValidate`: set `error` to refuse `value`.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldValidateArgs {
    pub field: String,
    pub value: FieldValue,
    pub error: Option<String>,
}

/// What a `Before*` handler's abort reports.
pub const ABORTED: &str = "Operation aborted";

/// The dataset events a dataset component has (generated with it).
pub trait DataSetHooks {
    /// Fires a `Before*` event: whether to go on.
    fn fire_before(&mut self, app: &mut App, ev: DataSetEvent) -> bool;
    /// Fires an `After*` event, `OnNewRecord` or `OnCalcFields`.
    fn fire_after(&mut self, app: &mut App, ev: DataSetEvent);
    /// `OnFilterRecord` for the probed record: whether it is shown.
    fn fire_filter_record(&mut self, app: &mut App) -> bool;
    /// `OnPostError` / `OnDeleteError` / `OnEditError`.
    fn fire_error(&mut self, app: &mut App, ev: DataSetEvent, message: &str) -> DataAction;
    fn fire_field_text(&mut self, app: &mut App, ev: DataSetEvent, args: &mut FieldTextArgs);
    fn fire_field_validate(&mut self, app: &mut App, args: &mut FieldValidateArgs);
    fn fire_field_change(&mut self, app: &mut App, field: &str);
    /// `OnUpdateRecord` (`ApplyUpdates`).
    fn fire_update_record(&mut self, _app: &mut App, _args: &mut UpdateRecordArgs) {}
    /// `OnUpdateError`.
    fn fire_update_error(&mut self, _app: &mut App, _args: &mut UpdateErrorArgs) {}
    /// `OnReconcileError` (`Reconcile`).
    fn fire_reconcile_error(&mut self, _app: &mut App, _args: &mut ReconcileErrorArgs) {}
    /// Whether a handler is bound to `ev`.
    fn assigned(&self, ev: DataSetEvent) -> bool;
    /// `MasterSource` and `MasterFields`.
    fn master_link(&self) -> (Option<ComponentId>, String);
    /// The component's id and owner.
    fn ids(&self) -> (ComponentId, Option<ComponentId>);
    /// Whether it is being designed (`csDesigning`): it opens only while
    /// the designer shows live data ([`crate::livedata`]).
    fn designing(&self) -> bool {
        false
    }
    /// `FetchOptions` (`db-fetch`), as set on the component.
    #[cfg(feature = "db-fetch")]
    fn fetch_options(&self) -> fetch::FetchOptions {
        fetch::FetchOptions::default()
    }
}

/// A dataset component: its records, and how it opens its storage.
pub trait DataSet: DataSetFields + DataSetHooks {
    fn core(&self) -> &DataSetCore;
    fn core_mut(&mut self) -> &mut DataSetCore;
    /// The storage for opening (the connection is looked up in `app`).
    fn make_backend(&self, app: &App) -> Result<Box<dyn Backend>, String>;
    /// `UpdateTransaction`: the `SQLTransaction` its writes go in (see
    /// [`transaction::begin_write`]).
    fn update_transaction(&self) -> Option<ComponentId> {
        None
    }
    /// A query's `DataSource`: the master whose record fills its
    /// parameters (the query runs again on each master record).
    fn param_source(&self) -> Option<ComponentId> {
        None
    }
    /// The master record's fields, for the parameters.
    fn set_param_values(&mut self, _values: &[(String, FieldValue)]) {}
    /// Fields that must have a value (beside the persistent fields'
    /// `Required`): a `MemDataSet`'s required field definitions.
    fn required_fields(&self) -> Vec<String> {
        Vec::new()
    }
    /// Whether the records follow something outside on idle cycles (an
    /// `ObjectDataSet` its list).
    fn follows_source(&self) -> bool {
        false
    }
    /// Follows that source: reopens, refreshes or moves (before the
    /// dataset's own idle work).
    fn follow_source(&mut self, _app: &mut App) {}
    /// Before opening at run time: a file dataset's `LocationPrompt` asks
    /// for the file (see [`location`]).
    fn prepare_open(&mut self, _app: &mut App) {}
}

/// The dataset component `id`, if it is one.
pub fn data_set(app: &App, id: ComponentId) -> Option<&DataSetCore> {
    app.get_dyn(id)?.as_data_set().map(DataSet::core)
}

/// Runs `f` on dataset `id` taken out of `app`.
pub fn with_data_set<R>(
    app: &mut App,
    id: ComponentId,
    f: impl FnOnce(&mut App, &mut dyn DataSet) -> Result<R, String>,
) -> Result<R, String> {
    app.with_taken(id, |app, c| match c.as_data_set_mut() {
        Some(ds) => f(app, ds),
        None => Err("not a dataset".to_string()),
    })
    .unwrap_or_else(|| Err("the dataset is busy".into()))
}

/// The calculated and lookup fields of `ds`'s persistent fields.
fn virtual_fields(ds: &dyn DataSet) -> Vec<Field> {
    ds.persistent_fields()
        .iter()
        .filter(|p| p.is_virtual())
        .map(PersistentField::virtual_field)
        .collect()
}

/// Whether `ds` is to be open: `Active`, and, while designed, live data
/// shown ([`crate::livedata`]; a designed dataset with `Active = True`
/// closes when it is turned off, keeping `Active`).
fn wanted(ds: &dyn DataSet) -> bool {
    ds.core().want_active && (!ds.designing() || crate::livedata::enabled())
}

/// Opens or closes dataset `ds` to match its `Active` property.
pub fn sync_active(app: &mut App, ds: &mut dyn DataSet) {
    // Its records are being read on a worker (`db-async`): it opens when
    // they arrive.
    #[cfg(feature = "db-async")]
    if async_exec::busy(ds.ids().0) {
        return;
    }
    let want = wanted(ds);
    if want == ds.core().active() {
        return;
    }
    if !want {
        if !ds.fire_before(app, DataSetEvent::BeforeClose) {
            ds.core_mut().want_active = true;
            return;
        }
        // Closed because live data went off: still `Active` in the design.
        let keep = ds.core().want_active;
        ds.core_mut().close();
        ds.core_mut().want_active = keep;
        ds.fire_after(app, DataSetEvent::AfterClose);
        return;
    }
    if !ds.fire_before(app, DataSetEvent::BeforeOpen) {
        let core = ds.core_mut();
        core.want_active = false;
        core.last_error = Some(ABORTED.into());
        return;
    }
    let virt = virtual_fields(ds);
    ds.core_mut().set_virtual_fields(virt);
    // A query's parameters from its master first.
    if ds.param_source().is_some() {
        sync_master(app, ds);
    }
    // Location prompts: the connections' waiting to ask, the dataset's own.
    location::run_pending(app);
    ds.prepare_open(app);
    #[cfg(feature = "db-fetch")]
    {
        let o = ds.fetch_options();
        ds.core_mut().set_fetch_options(o);
    }
    // An asynchronous `CmdExecMode` of its connection: a worker reads the
    // records (`AfterOpen` fires when they are in).
    #[cfg(feature = "db-async")]
    if async_exec::open_dataset(app, ds) {
        return;
    }
    match ds.make_backend(app).and_then(|b| ds.core_mut().open(b)) {
        Ok(()) => {
            sync_master(app, ds);
            settle(app, ds);
            ds.fire_after(app, DataSetEvent::AfterOpen);
        }
        Err(e) => {
            let core = ds.core_mut();
            core.want_active = false;
            core.last_error = Some(e.clone());
            app.handle_exception(format!("could not open the dataset: {e}"));
        }
    }
}

/// What a dataset component does on idle: opens or closes, follows its
/// master, computes calculated fields and filters.
pub fn idle_data_set(app: &mut App, ds: &mut dyn DataSet) {
    if ds.follows_source() {
        ds.follow_source(app);
    }
    sync_active(app, ds);
    if ds.core().active() {
        sync_master(app, ds);
        check_lookups(app, ds);
        settle(app, ds);
    }
}

/// Whether a dataset component wants idle cycles.
pub fn data_set_wants_idle(ds: &dyn DataSet) -> bool {
    // Waiting for a worker's records is not work for the idle cycles.
    #[cfg(feature = "db-async")]
    if async_exec::busy(ds.ids().0) {
        return false;
    }
    let c = ds.core();
    ds.follows_source()
        || wanted(ds) != c.active()
        || c.view_dirty
        || c.calc_dirty
        || ds.master_link().0.is_some()
        || ds.param_source().is_some()
        || (c.active()
            && ds
                .persistent_fields()
                .iter()
                .any(|p| p.ext.field_kind == FieldOrigin::Lookup))
}

/// Computes what is due: calculated fields of every record, then the
/// view with `OnFilterRecord`.
fn settle(app: &mut App, ds: &mut dyn DataSet) {
    if ds.core().calc_dirty {
        ds.core_mut().calc_dirty = false;
        calc_fields(app, ds, true);
        ds.core_mut().rebuild_view();
    }
    if ds.core().view_dirty {
        ds.core_mut().view_dirty = false;
        if ds.core().filtered && ds.assigned(DataSetEvent::OnFilterRecord) {
            refilter(app, ds);
        }
    }
}

/// Builds the view again, asking `OnFilterRecord` about each record.
fn refilter(app: &mut App, ds: &mut dyn DataSet) {
    let n = ds.core().rows.len();
    let handler = ds.core().filtered && ds.assigned(DataSetEvent::OnFilterRecord);
    let mut keep = Vec::with_capacity(n);
    for i in 0..n {
        if !ds.core().passes(i) {
            continue;
        }
        if handler {
            ds.core_mut().probe = Some(Probe::Row(i));
            let ok = ds.fire_filter_record(app);
            ds.core_mut().probe = None;
            if !ok {
                continue;
            }
        }
        keep.push(i);
    }
    ds.core_mut().set_view(keep);
}

/// The component named `name` (on `owner`, else anywhere).
fn component_named(app: &App, owner: Option<ComponentId>, name: &str) -> Option<ComponentId> {
    if name.trim().is_empty() {
        return None;
    }
    owner.and_then(|o| app.find_component(o, name)).or_else(|| {
        app.registry
            .iter()
            .find(|(_, c)| c.name().eq_ignore_ascii_case(name))
            .map(|(id, _)| id)
    })
}

/// The lookup datasets of `ds`'s lookup fields.
fn lookup_sources(app: &App, ds: &dyn DataSet) -> Vec<Option<ComponentId>> {
    let owner = ds.ids().1;
    ds.persistent_fields()
        .iter()
        .filter(|p| p.ext.field_kind == FieldOrigin::Lookup)
        .map(|p| component_named(app, owner, &p.ext.lookup_data_set))
        .collect()
}

/// Lookup fields are computed again when a lookup dataset changed.
fn check_lookups(app: &mut App, ds: &mut dyn DataSet) {
    let sources = lookup_sources(app, ds);
    if sources.is_empty() {
        return;
    }
    if lookup_versions(app, &sources) != ds.core().lookup_seen {
        ds.core_mut().calc_dirty = true;
    }
}

/// What the lookup datasets `sources` look like now (a version and the
/// record count each), to tell when lookup fields need computing again.
fn lookup_versions(app: &App, sources: &[Option<ComponentId>]) -> Vec<u64> {
    sources
        .iter()
        .map(|s| {
            s.and_then(|s| data_set(app, s))
                .map_or(0, |c| c.version() ^ (c.record_count() as u64) << 48)
        })
        .collect()
}

/// Computes the calculated and lookup fields: of every record (`all`), or
/// of the current one.
fn calc_fields(app: &mut App, ds: &mut dyn DataSet, all: bool) {
    let core = ds.core();
    if core.fields.len() == core.stored {
        return;
    }
    let owner = ds.ids().1;
    // Each lookup field: its index, its key fields here, and the lookup
    // dataset's records by key.
    let mut lookups: Vec<(
        usize,
        Vec<usize>,
        std::collections::HashMap<String, FieldValue>,
    )> = Vec::new();
    let mut calculated = Vec::new();
    for p in ds.persistent_fields().iter().filter(|p| p.is_virtual()) {
        let Some(i) = core
            .field_index(&p.field_name)
            .filter(|i| *i >= core.stored)
        else {
            continue;
        };
        if p.ext.field_kind == FieldOrigin::Calculated {
            calculated.push(i);
            continue;
        }
        let src = component_named(app, owner, &p.ext.lookup_data_set);
        if let Some(s) = src
            && data_set(app, s).is_some_and(|c| !c.active())
            && app
                .get_dyn(s)
                .and_then(|c| c.as_data_set())
                .is_some_and(|d| d.core().want_active)
        {
            let _ = app.open_data_set(s);
        }
        // Every key of a lookup dataset must be there.
        #[cfg(feature = "db-fetch")]
        if let Some(s) = src {
            fetch::fetch_all_of(app, s);
        }
        let lc = src.and_then(|s| data_set(app, s));
        let core = ds.core();
        let keys: Vec<usize> = split_names(&p.ext.key_fields)
            .iter()
            .filter_map(|n| core.field_index(n))
            .collect();
        let mut map = std::collections::HashMap::new();
        if let Some(lc) = lc {
            let lkeys: Vec<usize> = split_names(&p.ext.lookup_key_fields)
                .iter()
                .filter_map(|n| lc.field_index(n))
                .collect();
            if let Some(res) = lc.field_index(&p.ext.lookup_result_field) {
                for r in lc.records() {
                    map.entry(key_text(lkeys.iter().map(|&k| &r.values[k])))
                        .or_insert_with(|| r.values[res].clone());
                }
            }
        }
        lookups.push((i, keys, map));
    }
    let core = ds.core();
    let targets: Vec<Probe> = if all {
        (0..core.rows.len()).map(Probe::Row).collect()
    } else if core.modified() {
        vec![Probe::Buffer]
    } else {
        core.current_index().map(Probe::Row).into_iter().collect()
    };
    let handler = ds.assigned(DataSetEvent::OnCalcFields);
    for p in targets {
        let core = ds.core_mut();
        core.probe = Some(p);
        for &i in &calculated {
            let _ = core.set_value(i, FieldValue::Null);
        }
        for (i, keys, map) in &lookups {
            let key = key_text(
                keys.iter()
                    .map(|&k| core.value(k).unwrap_or(&FieldValue::Null)),
            );
            let v = map.get(&key).cloned().unwrap_or(FieldValue::Null);
            let _ = core.set_value(*i, v);
        }
        if handler {
            ds.fire_after(app, DataSetEvent::OnCalcFields);
        }
        ds.core_mut().probe = None;
    }
    // Every lookup field's source, in `check_lookups`' order: one whose
    // field was skipped above must not make the lists differ forever (a
    // full recalculation on every idle cycle).
    if all {
        let seen = lookup_versions(app, &lookup_sources(app, ds));
        ds.core_mut().lookup_seen = seen;
    }
    ds.core_mut().bump();
}

/// Key values as one text (for matching lookup keys).
fn key_text<'a>(values: impl Iterator<Item = &'a FieldValue>) -> String {
    values
        .map(|v| {
            if v.is_null() {
                "\u{0}".to_string()
            } else {
                v.display()
            }
        })
        .collect::<Vec<_>>()
        .join("\u{1}")
}

/// Follows dataset `ds`'s master (`MasterSource`/`MasterFields`) and a
/// query's parameter source (`DataSource`).
fn sync_master(app: &mut App, ds: &mut dyn DataSet) {
    let (source, spec) = ds.master_link();
    let params = ds.param_source();
    let src = source.or(params);
    let Some(src) = src else {
        if ds.core().master_seen.is_some() {
            ds.core_mut().master_seen = None;
            ds.core_mut().set_master(None);
        }
        return;
    };
    let mds = source_data_set(app, src);
    let mcore = mds
        .and_then(|d| data_set(app, d))
        .filter(|c| c.active() && (c.record_count() > 0 || c.state() == DataSetState::Insert));
    // `detail=master` pairs, or the same names (the detail's
    // `IndexFieldNames` naming its side, as in Delphi's TTable).
    let pairs: Vec<(String, String)> = if source.is_some() {
        let index = split_names(ds.core().index_field_names());
        split_names(&spec)
            .into_iter()
            .enumerate()
            .map(|(k, m)| match m.split_once('=') {
                Some((d, m)) => (d.trim().to_string(), m.trim().to_string()),
                None => (
                    index
                        .get(k)
                        .map(|s| s.split(':').next().unwrap_or(s).trim().to_string())
                        .unwrap_or_else(|| m.clone()),
                    m,
                ),
            })
            .collect()
    } else {
        Vec::new()
    };
    let values: Option<Vec<FieldValue>> = mcore.map(|c| {
        if params.is_some() {
            c.current_values()
        } else {
            pairs.iter().map(|(_, m)| c.get(m)).collect()
        }
    });
    let names: Vec<String> = mcore
        .map(|c| c.fields().iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    let key = (mds, values.clone());
    if ds.core().master_seen.as_ref() == Some(&key) {
        return;
    }
    let first = ds.core().master_seen.is_none();
    ds.core_mut().master_seen = Some(key);
    if params.is_some() {
        let named: Vec<(String, FieldValue)> =
            names.into_iter().zip(values.unwrap_or_default()).collect();
        ds.set_param_values(&named);
        // The query runs again with the master's values.
        if ds.core().active() && !first {
            let _ = run(app, ds, DataOp::Refresh);
        }
        return;
    }
    let core = ds.core_mut();
    let master = match values {
        None => Some(None),
        Some(v) => Some(Some(
            pairs
                .iter()
                .zip(v)
                .filter_map(|((d, _), v)| core.field_index(d).map(|i| (i, v)))
                .collect(),
        )),
    };
    if core.active() {
        core.set_master(master);
        if !first {
            ds.fire_after(app, DataSetEvent::AfterScroll);
        }
    }
}

/// Does `op` on dataset `id` (navigator buttons, the grid, code), with
/// its events.  A `Before*` handler's abort is `Err(ABORTED)`.
pub fn apply(app: &mut App, id: ComponentId, op: DataOp) -> Result<(), String> {
    with_data_set(app, id, |app, ds| run(app, ds, op))
}

/// Does `op` on `ds` with its events.
pub fn run(app: &mut App, ds: &mut dyn DataSet, op: DataOp) -> Result<(), String> {
    if !ds.core().active() {
        return Err("the dataset is not open".into());
    }
    let r = run_open(app, ds, op);
    ds.core_mut().last_error = r.as_ref().err().cloned();
    r
}

fn before(app: &mut App, ds: &mut dyn DataSet, ev: DataSetEvent) -> Result<(), String> {
    if ds.fire_before(app, ev) {
        Ok(())
    } else {
        Err(ABORTED.into())
    }
}

fn run_open(app: &mut App, ds: &mut dyn DataSet, op: DataOp) -> Result<(), String> {
    // Moving to the end of the records read reads more (`FetchOptions`): before
    // the target is worked out, which would stop at the last record read.
    #[cfg(feature = "db-fetch")]
    ds.core_mut().fetch_for_op(op)?;
    if let Some(t) = ds.core().target(op) {
        let core = ds.core();
        if core.modified() && (t != core.rec_no || core.state == DataSetState::Insert) {
            post(app, ds)?;
        }
        let t = ds.core().target(op).unwrap_or(0);
        if t == ds.core().rec_no {
            return Ok(());
        }
        before(app, ds, DataSetEvent::BeforeScroll)?;
        ds.core_mut().apply(DataOp::MoveTo(t))?;
        ds.fire_after(app, DataSetEvent::AfterScroll);
        return Ok(());
    }
    match op {
        DataOp::Insert | DataOp::Append => {
            if ds.core().modified() {
                post(app, ds)?;
            }
            before(app, ds, DataSetEvent::BeforeInsert)?;
            ds.core_mut().apply(op)?;
            // Default values, then the master's key fields.
            let defaults: Vec<(usize, FieldValue)> = {
                let core = ds.core();
                ds.persistent_fields()
                    .iter()
                    .filter_map(|p| {
                        core.field_index(&p.field_name)
                            .map(|i| (i, p.default_value(core.fields[i].kind)))
                    })
                    .filter(|(_, v)| !v.is_null())
                    .collect()
            };
            let core = ds.core_mut();
            for (i, v) in defaults {
                core.buffer[i] = v;
            }
            if let Some(m) = core.master.clone() {
                for (i, v) in m {
                    core.buffer[i] = v;
                }
            }
            ds.fire_after(app, DataSetEvent::OnNewRecord);
            calc_fields(app, ds, false);
            ds.fire_after(app, DataSetEvent::AfterInsert);
            Ok(())
        }
        DataOp::Edit => {
            if ds.core().state != DataSetState::Browse {
                return Ok(());
            }
            before(app, ds, DataSetEvent::BeforeEdit)?;
            retry(app, ds, DataSetEvent::OnEditError, DataOp::Edit)?;
            ds.fire_after(app, DataSetEvent::AfterEdit);
            Ok(())
        }
        DataOp::Post => post(app, ds),
        DataOp::Cancel => {
            if !ds.core().modified() {
                return Ok(());
            }
            before(app, ds, DataSetEvent::BeforeCancel)?;
            ds.core_mut().apply(DataOp::Cancel)?;
            ds.fire_after(app, DataSetEvent::AfterCancel);
            Ok(())
        }
        DataOp::Delete => {
            if ds.core().state == DataSetState::Insert {
                return run_open(app, ds, DataOp::Cancel);
            }
            if ds.core().view.is_empty() {
                return Ok(());
            }
            before(app, ds, DataSetEvent::BeforeDelete)?;
            retry(app, ds, DataSetEvent::OnDeleteError, DataOp::Delete)?;
            ds.fire_after(app, DataSetEvent::AfterDelete);
            Ok(())
        }
        DataOp::Refresh => {
            if ds.core().modified() {
                post(app, ds)?;
            }
            before(app, ds, DataSetEvent::BeforeRefresh)?;
            // A new storage: a query runs again with its parameters as they are now.
            if ds.core().backend.as_ref().is_some_and(|b| b.reloads())
                && !ds.core().updates_pending()
            {
                let b = ds.make_backend(app)?;
                ds.core_mut().backend = Some(b);
            }
            ds.core_mut().apply(DataOp::Refresh)?;
            settle(app, ds);
            ds.fire_after(app, DataSetEvent::AfterRefresh);
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Applies `op`; a write to the database (a post or delete, not cached)
/// goes in the dataset's `UpdateTransaction`, started and committed (or
/// rolled back) around it unless it was active.
fn write_op(app: &mut App, ds: &mut dyn DataSet, op: DataOp) -> Result<Option<DataEvent>, String> {
    let tx = if matches!(op, DataOp::Post | DataOp::Delete) && !ds.core().cached_updates() {
        ds.update_transaction()
    } else {
        None
    };
    if tx.is_none() {
        return ds.core_mut().apply(op);
    }
    let started = transaction::begin_write(app, tx)?;
    let before = ds.core().write_snapshot();
    let r = ds.core_mut().apply(op);
    if let Err(e) = transaction::end_write(app, started, r.is_ok()) {
        // The database rolled back: so does the record, to fix and retry.
        if let Ok(done) = r {
            let core = ds.core_mut();
            core.undo_write(before, done);
            core.last_error = Some(e.clone());
        }
        return Err(e);
    }
    r
}

/// Runs `op`; on failure asks `ev`'s handler whether to retry.
fn retry(app: &mut App, ds: &mut dyn DataSet, ev: DataSetEvent, op: DataOp) -> Result<(), String> {
    for _ in 0..100 {
        match write_op(app, ds, op) {
            Ok(_) => return Ok(()),
            Err(e) => match ds.fire_error(app, ev, &e) {
                DataAction::Retry => continue,
                DataAction::Abort => return Err(ABORTED.into()),
                DataAction::Fail => return Err(e),
            },
        }
    }
    Err("gave up retrying".into())
}

/// Posts `ds`'s edited or inserted record with its checks and events.
fn post(app: &mut App, ds: &mut dyn DataSet) -> Result<(), String> {
    if !ds.core().modified() {
        return Ok(());
    }
    update_data(app, ds.ids().0);
    before(app, ds, DataSetEvent::BeforePost)?;
    calc_fields(app, ds, false);
    // The checks are part of the post: a failure asks `OnPostError` too.
    for _ in 0..100 {
        match check_record(ds).and_then(|()| write_op(app, ds, DataOp::Post)) {
            Ok(_) => {
                ds.fire_after(app, DataSetEvent::AfterPost);
                return Ok(());
            }
            Err(e) => match ds.fire_error(app, DataSetEvent::OnPostError, &e) {
                DataAction::Retry => continue,
                DataAction::Abort => return Err(ABORTED.into()),
                DataAction::Fail => return Err(e),
            },
        }
    }
    Err("gave up retrying".into())
}

/// `Required`, `MinValue`/`MaxValue` and `CustomConstraint` of the record
/// being posted.
fn check_record(ds: &dyn DataSet) -> Result<(), String> {
    let core = ds.core();
    let value = |name: &str| {
        core.field_index(name)
            .and_then(|i| core.value(i))
            .cloned()
            .unwrap_or(FieldValue::Null)
    };
    for name in ds.required_fields() {
        if core.field_index(&name).is_some() && value(&name).is_null() {
            return Err(format!("Field '{name}' must have a value"));
        }
    }
    for p in ds.persistent_fields().iter().filter(|p| !p.is_virtual()) {
        let Some(i) = core.field_index(&p.field_name) else {
            continue;
        };
        let v = core.value(i).cloned().unwrap_or(FieldValue::Null);
        if p.ext.required && v.is_null() {
            return Err(format!("Field '{}' must have a value", p.caption()));
        }
        p.check_range(&v)?;
        if !p.ext.custom_constraint.trim().is_empty() {
            let e = filter::parse(&p.ext.custom_constraint, &core.fields)
                .map_err(|e| format!("CustomConstraint of {}: {e}", p.field_name))?;
            // A constraint passes unless it is false (`NULL` passes, as in SQL).
            if e.eval(
                &|k| core.value(k).cloned().unwrap_or(FieldValue::Null),
                FilterOptions::empty(),
            ) == FieldValue::Boolean(false)
            {
                let msg = &p.ext.constraint_error_message;
                return Err(if msg.is_empty() {
                    format!(
                        "Record or field constraint failed: {}",
                        p.ext.custom_constraint
                    )
                } else {
                    msg.clone()
                });
            }
        }
    }
    Ok(())
}

/// Fires `OnUpdateData` of the data sources of dataset `ds`.
fn update_data(app: &mut App, ds: ComponentId) {
    let sources: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| {
            c.downcast_ref::<DataSource>()
                .is_some_and(|s| s.data_set == Some(ds) && s.on_update_data.is_assigned())
        })
        .map(|(id, _)| id)
        .collect();
    for s in sources {
        app.with_taken_as::<DataSource, _>(s, |app, s| {
            crate::fire!(s.on_update_data, app, s, &mut ())
        });
    }
}

/// The persistent field `name` of `ds`, if it has one.
fn persistent(ds: &dyn DataSet, name: &str) -> Option<PersistentField> {
    ds.persistent_fields()
        .iter()
        .find(|f| f.field_name.eq_ignore_ascii_case(name))
        .cloned()
}

/// Sets field `name` of dataset `id`'s current record from text (with
/// `OnFieldSetText`, the field's checks and `OnFieldValidate`).
pub fn set_text(app: &mut App, id: ComponentId, name: &str, text: &str) -> Result<(), String> {
    with_data_set(app, id, |app, ds| set_field_text(app, ds, name, text))
}

/// Sets field `name` of dataset `id`'s current record.
pub fn set_value(
    app: &mut App,
    id: ComponentId,
    name: &str,
    value: FieldValue,
) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        let i = ds
            .core()
            .field_index(name)
            .ok_or_else(|| format!("no field {name}"))?;
        set_field_value(app, ds, i, value)
    })
}

/// [`set_text`] on a dataset already taken.
pub fn set_field_text(
    app: &mut App,
    ds: &mut dyn DataSet,
    name: &str,
    text: &str,
) -> Result<(), String> {
    let i = ds
        .core()
        .field_index(name)
        .ok_or_else(|| format!("no field {name}"))?;
    let pf = persistent(ds, name);
    let kind = ds.core().fields[i].kind;
    let value = if ds.assigned(DataSetEvent::OnFieldSetText) {
        let mut a = FieldTextArgs {
            field: ds.core().fields[i].name.clone(),
            value: FieldValue::Null,
            text: text.to_string(),
            display_text: false,
            handled: false,
        };
        ds.fire_field_text(app, DataSetEvent::OnFieldSetText, &mut a);
        if a.handled {
            a.value
        } else {
            pf.as_ref()
                .map_or_else(|| FieldValue::parse(kind, text), |p| p.parse(kind, text))?
        }
    } else {
        pf.as_ref()
            .map_or_else(|| FieldValue::parse(kind, text), |p| p.parse(kind, text))?
    };
    set_field_value(app, ds, i, value)
}

/// Sets field `i` of the current record of `ds` (taken), starting an edit
/// or insert with its events.
pub fn set_field_value(
    app: &mut App,
    ds: &mut dyn DataSet,
    i: usize,
    value: FieldValue,
) -> Result<(), String> {
    let name = ds
        .core()
        .fields
        .get(i)
        .map(|f| f.name.clone())
        .ok_or_else(|| format!("no field {i}"))?;
    let pf = persistent(ds, &name);
    if pf.as_ref().is_some_and(|p| p.read_only) && ds.core().update_options().check_read_only {
        return Err(format!("field {name} is read-only"));
    }
    if i >= ds.core().stored {
        return Err(format!("field {name} is calculated"));
    }
    if !ds.core().can_modify() {
        return Err("the dataset is read-only".into());
    }
    if let Some(p) = &pf {
        p.check_range(&value)?;
    }
    if ds.assigned(DataSetEvent::OnFieldValidate) {
        let mut a = FieldValidateArgs {
            field: name.clone(),
            value: value.clone(),
            error: None,
        };
        ds.fire_field_validate(app, &mut a);
        if let Some(e) = a.error {
            return Err(e);
        }
    }
    if ds.core().state == DataSetState::Browse {
        let op = if ds.core().view.is_empty() {
            DataOp::Insert
        } else {
            DataOp::Edit
        };
        run(app, ds, op)?;
    }
    let before = ds.core().value(i).cloned();
    ds.core_mut().set_value(i, value)?;
    if before.as_ref() != ds.core().value(i) {
        ds.fire_field_change(app, &name);
        calc_fields(app, ds, false);
    }
    Ok(())
}

/// `field` of the current record of dataset `id` as shown (its
/// `DisplayFormat`, then `OnFieldGetText`).
pub fn display_text(app: &mut App, id: ComponentId, field: &str) -> String {
    with_data_set(app, id, |app, ds| {
        let v = ds.core().get(field);
        let text = persistent(ds, field).map_or_else(|| v.display(), |p| p.display(&v));
        if !ds.assigned(DataSetEvent::OnFieldGetText) {
            return Ok(text);
        }
        let mut a = FieldTextArgs {
            field: field.to_string(),
            value: v,
            text,
            display_text: true,
            handled: false,
        };
        ds.fire_field_text(app, DataSetEvent::OnFieldGetText, &mut a);
        Ok(a.text)
    })
    .unwrap_or_default()
}

/// `OnFieldGetText` for the records `rows` (indices of shown records)
/// and fields `fields`, on texts already worked out (`texts[r][f]`).
pub(crate) fn get_texts(
    app: &mut App,
    id: ComponentId,
    rows: &[usize],
    fields: &[Option<usize>],
    texts: &mut [Vec<String>],
    display: bool,
) {
    let _ = with_data_set(app, id, |app, ds| {
        if !ds.assigned(DataSetEvent::OnFieldGetText) {
            return Ok(());
        }
        for (r, &rec) in rows.iter().enumerate() {
            let Some(&stored) = ds.core().view.get(rec) else {
                continue;
            };
            for (c, f) in fields.iter().enumerate() {
                let Some(f) = *f else { continue };
                let core = ds.core_mut();
                core.probe = Some(Probe::Row(stored));
                let mut a = FieldTextArgs {
                    field: core.fields[f].name.clone(),
                    value: core.rows[stored].values[f].clone(),
                    text: texts[r][c].clone(),
                    display_text: display,
                    handled: false,
                };
                ds.fire_field_text(app, DataSetEvent::OnFieldGetText, &mut a);
                ds.core_mut().probe = None;
                texts[r][c] = a.text;
            }
        }
        Ok(())
    });
}

/// `Locate`: moves to the first record whose `key_fields` match
/// `values`; whether there is one.
pub fn locate(
    app: &mut App,
    id: ComponentId,
    key_fields: &str,
    values: &[FieldValue],
    options: LocateOptions,
) -> bool {
    // With `db-fetch`, more records are read while none matches.
    #[cfg(feature = "db-fetch")]
    let at = fetch::locate_position(app, id, key_fields, values, options);
    #[cfg(not(feature = "db-fetch"))]
    let at = data_set(app, id).and_then(|c| c.locate_index(key_fields, values, options));
    let Some(at) = at else { return false };
    apply(app, id, DataOp::MoveTo(at)).is_ok()
}

/// `Lookup` (the cursor does not move).
pub fn lookup(
    app: &App,
    id: ComponentId,
    key_fields: &str,
    values: &[FieldValue],
    result_fields: &str,
) -> Option<Vec<FieldValue>> {
    data_set(app, id)?.lookup(key_fields, values, result_fields)
}

/// Which record `FindFirst` and friends move to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Find {
    First,
    Next,
    Prior,
    Last,
}

/// `FindFirst`/`FindNext`/`FindPrior`/`FindLast`: moves to a record that
/// passes the `Filter` expression (whether it is applied or not), or
/// `OnFilterRecord`; whether there was one.
pub fn find(app: &mut App, id: ComponentId, which: Find) -> bool {
    let Some(core) = data_set(app, id) else {
        return false;
    };
    let hits = if core.filter.trim().is_empty() {
        (0..core.record_count()).collect()
    } else {
        core.matching(&core.filter.clone()).unwrap_or_default()
    };
    let at = core.rec_no;
    let target = match which {
        Find::First => hits.first().copied(),
        Find::Last => hits.last().copied(),
        Find::Next => hits.iter().copied().find(|&p| p > at),
        Find::Prior => hits.iter().rev().copied().find(|&p| p < at),
    };
    target.is_some_and(|t| apply(app, id, DataOp::MoveTo(t)).is_ok())
}

/// `GotoBookmark`.
pub fn goto_bookmark(app: &mut App, id: ComponentId, b: Bookmark) -> Result<(), String> {
    let at = data_set(app, id)
        .and_then(|c| c.bookmark_position(b))
        .ok_or("the bookmark is not valid")?;
    apply(app, id, DataOp::MoveTo(at))
}

/// `SetFields`: the current record's fields, in order (`None` leaves a
/// field as it is), starting an edit.
pub fn set_fields(
    app: &mut App,
    id: ComponentId,
    values: &[Option<FieldValue>],
) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        for (i, v) in values.iter().enumerate() {
            if let Some(v) = v {
                set_field_value(app, ds, i, v.clone())?;
            }
        }
        Ok(())
    })
}

/// `AppendRecord` / `InsertRecord`: adds and posts a record of `values`.
pub fn append_record(
    app: &mut App,
    id: ComponentId,
    values: &[Option<FieldValue>],
) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        run(app, ds, DataOp::Append)?;
        let r = (|| {
            for (i, v) in values.iter().enumerate() {
                if let Some(v) = v {
                    set_field_value(app, ds, i, v.clone())?;
                }
            }
            run(app, ds, DataOp::Post)
        })();
        if r.is_err() {
            let _ = run(app, ds, DataOp::Cancel);
        }
        r
    })
}

/// `ClearFields`.
pub fn clear_fields(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        if ds.core().state == DataSetState::Browse {
            run(app, ds, DataOp::Edit)?;
        }
        ds.core_mut().clear_fields()?;
        calc_fields(app, ds, false);
        Ok(())
    })
}

/// `ApplyUpdates` (stopping at the first record that fails, which stays
/// pending with what was not written; see [`apply_updates_max`]).
pub fn apply_updates(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        match updates::apply_with_events(app, ds, 0, None)? {
            (0, _) => Ok(()),
            (_, first) => Err(first.unwrap_or_else(|| "the updates were not applied".into())),
        }
    })
}

/// `CancelUpdates`.
pub fn cancel_updates(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        ds.core_mut().cancel_updates();
        settle(app, ds);
        Ok(())
    })
}

/// `DisableControls` / `EnableControls`.
pub fn disable_controls(app: &mut App, id: ComponentId) {
    if let Some(ds) = app.get_dyn_mut(id).and_then(|c| c.as_data_set_mut()) {
        ds.core_mut().disable_controls();
    }
}
pub fn enable_controls(app: &mut App, id: ComponentId) {
    if let Some(ds) = app.get_dyn_mut(id).and_then(|c| c.as_data_set_mut()) {
        ds.core_mut().enable_controls();
    }
}

/// The fields of dataset `id`: its open ones, or read once from its
/// storage when it is closed (the designer's Fields Editor).
pub fn data_set_fields(app: &App, id: ComponentId) -> Result<Vec<Field>, String> {
    let ds = app
        .get_dyn(id)
        .and_then(|c| c.as_data_set())
        .ok_or("not a dataset")?;
    if ds.core().active() {
        return Ok(ds.core().fields()[..ds.core().stored].to_vec());
    }
    ds.make_backend(app)
        .and_then(|mut b| b.load())
        .map(|(fields, _)| fields)
}

// ---------------------------------------------------------------------------
// DataSource
// ---------------------------------------------------------------------------

/// `DataSource`: what data-aware controls point at; it points at a
/// dataset.
#[derive(Debug)]
pub struct DataSource {
    pub(crate) base: ComponentBase,
    data_set: Option<ComponentId>,
    /// `AutoEdit`: typing into a bound control starts editing the record.
    pub auto_edit: bool,
    pub enabled: bool,
    /// `OnDataChange`: the record changed (another record, a field: its
    /// name, empty for the whole record).
    pub on_data_change: crate::event::Event<String>,
    /// `OnStateChange`: the dataset's `State` changed.
    pub on_state_change: crate::event::Event<()>,
    /// `OnUpdateData`: the record is about to be posted.
    pub on_update_data: crate::event::Event<()>,
    /// The dataset, its version and state last reported.
    seen: (Option<ComponentId>, u64, DataSetState),
}

impl Default for DataSource {
    fn default() -> Self {
        DataSource {
            base: ComponentBase::default(),
            data_set: None,
            auto_edit: true,
            enabled: true,
            on_data_change: crate::event::Event::new(),
            on_state_change: crate::event::Event::new(),
            on_update_data: crate::event::Event::new(),
            seen: (None, 0, DataSetState::Inactive),
        }
    }
}

impl DataSource {
    pub fn data_set(&self) -> Option<ComponentId> {
        self.data_set
    }
    pub fn set_data_set(&mut self, ds: Option<ComponentId>) {
        self.data_set = ds;
    }
    /// `State`: the dataset's (`Inactive` without one).
    pub fn state(&self, app: &App) -> DataSetState {
        self.data_set
            .and_then(|d| data_set(app, d))
            .map_or(DataSetState::Inactive, DataSetCore::state)
    }
}

crate::impl_component!(DataSource, class = "DataSource", base = base);

impl Component for DataSource {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.data_set == Some(component) {
            self.data_set = None;
        }
    }
    fn wants_idle(&self) -> bool {
        self.on_data_change.is_assigned() || self.on_state_change.is_assigned()
    }
    fn idle(&mut self, app: &mut App) {
        let core = self.data_set.and_then(|d| data_set(app, d));
        let (version, state) =
            core.map_or((0, DataSetState::Inactive), |c| (c.version(), c.state()));
        let field = core
            .and_then(DataSetCore::changed_field)
            .unwrap_or_default()
            .to_string();
        let (ds, seen_version, seen_state) = self.seen;
        self.seen = (self.data_set, version, state);
        if state != seen_state || ds != self.data_set {
            crate::fire!(self.on_state_change, app, self, &mut ());
        }
        if version != seen_version || ds != self.data_set {
            // A change of a field while editing names it.
            let mut f = if state == seen_state
                && matches!(state, DataSetState::Edit | DataSetState::Insert)
            {
                field
            } else {
                String::new()
            };
            crate::fire!(self.on_data_change, app, self, &mut f);
        }
    }
}

crate::published! {
    impl DataSource {
        @base base;
        DataSet: Ref { get(s) s.data_set; set(s, v) s.set_data_set(v); }
        AutoEdit: Bool { get(s) s.auto_edit; set(s, v) s.auto_edit = v; }
        Enabled: Bool { get(s) s.enabled; set(s, v) s.enabled = v; }
        OnDataChange: Event (on_data_change);
        OnStateChange: Event (on_state_change);
        OnUpdateData: Event (on_update_data);
    }
}

/// The dataset behind data source `source`, when it is enabled.
pub fn source_data_set(app: &App, source: ComponentId) -> Option<ComponentId> {
    app.get::<DataSource>(source)
        .filter(|s| s.enabled)
        .and_then(|s| s.data_set)
}

/// The names of the fields a control bound to `source` can show, when
/// its dataset is open.
pub fn field_names(app: &App, source: ComponentId) -> Vec<String> {
    source_data_set(app, source)
        .and_then(|ds| data_set(app, ds))
        .map(|c| c.fields().iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default()
}

/// The field names of `source`'s dataset, opened or not (the designer's
/// `DataField` drop-down: a closed dataset is read once for them).
pub fn schema(app: &App, source: ComponentId) -> Vec<String> {
    let open = field_names(app, source);
    if !open.is_empty() {
        return open;
    }
    let Some(ds) = source_data_set(app, source)
        .and_then(|d| app.get_dyn(d))
        .and_then(|c| c.as_data_set())
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = ds
        .make_backend(app)
        .and_then(|mut b| b.load())
        .map(|(fields, _)| fields.into_iter().map(|f| f.name).collect())
        .unwrap_or_default();
    names.extend(
        virtual_fields(ds)
            .into_iter()
            .map(|f| f.name)
            .filter(|n| !names.iter().any(|m| m.eq_ignore_ascii_case(n)))
            .collect::<Vec<_>>(),
    );
    names
}

// ---------------------------------------------------------------------------
// The binding pass
// ---------------------------------------------------------------------------

/// Keeps every bound control and its field in step (on idle): a record
/// that changed (another record, an edit through another control, a
/// refresh) is shown; a control the user changed writes its field.
/// Controls being designed only ever show, never write.
pub fn sync_bindings(app: &mut App) {
    let bound: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| {
            c.as_control()
                .is_some_and(|c| c.ctl().data_link().is_some())
        })
        .map(|(id, _)| id)
        .collect();
    for id in bound {
        sync_control(app, id);
    }
}

fn sync_control(app: &mut App, id: ComponentId) {
    let Some(c) = app.control(id) else { return };
    let Some(link) = c.ctl().data_link().cloned() else {
        return;
    };
    if c.ctl().base.is_designing() {
        show_designing(app, id, &link);
        return;
    }
    let shown = c.data_value();
    let source = link.source.and_then(|s| app.get::<DataSource>(s));
    let auto_edit = source.is_some_and(|s| s.auto_edit);
    let ds_id = link.source.and_then(|s| source_data_set(app, s));
    let core = ds_id.and_then(|d| data_set(app, d));
    let version = core.map_or(0, DataSetCore::version);
    let field = core
        .and_then(|c| c.field_by_name(&link.field))
        .map(FieldValue::display);
    let changed_set = ds_id != link.data_set;
    let get_text = ds_id
        .and_then(|d| app.get_dyn(d))
        .and_then(|c| c.as_data_set())
        .is_some_and(|d| d.assigned(DataSetEvent::OnFieldGetText));
    if version != link.seen || changed_set {
        // The record changed: show it.
        let mut text = field.clone().unwrap_or_default();
        if get_text && let Some(d) = ds_id {
            let mut texts = vec![vec![text]];
            if let Some(n) = data_set(app, d)
                .filter(|c| !c.modified())
                .map(DataSetCore::rec_no)
            {
                let f = data_set(app, d).and_then(|c| c.field_index(&link.field));
                get_texts(app, d, &[n], &[f], &mut texts, false);
            }
            text = texts.remove(0).remove(0);
        }
        if let Some(c) = app.control_mut(id) {
            if shown.as_deref() != Some(text.as_str()) {
                c.set_data_value(&text);
            }
            let now = c.data_value();
            if let Some(l) = c.ctl_mut().data_link_mut() {
                (l.last, l.seen, l.data_set) = (now, version, ds_id);
            }
        }
        return;
    }
    // The user changed the control: write the field.
    if shown == link.last {
        return;
    }
    let Some(ds) = ds_id else { return };
    let writable = data_set(app, ds).is_some_and(|c| c.can_modify() && (auto_edit || c.modified()));
    let result = if writable {
        set_text(app, ds, &link.field, shown.as_deref().unwrap_or_default())
    } else {
        Err("read-only".into())
    };
    let version = data_set(app, ds).map_or(0, DataSetCore::version);
    if let Some(c) = app.control_mut(id) {
        if result.is_err() {
            // Not writable, or not a value of the field's type: back to the record's.
            c.set_data_value(&field.unwrap_or_default());
        }
        let now = c.data_value();
        if let Some(l) = c.ctl_mut().data_link_mut() {
            (l.last, l.seen) = (now, version);
        }
    }
}

/// A designed control's field, shown while the designer shows live data
/// ([`crate::livedata`]): the current record's value when its dataset is
/// open, the designed value again when it is not.  Never written back.
fn show_designing(app: &mut App, id: ComponentId, link: &crate::datalink::DataLink) {
    if !crate::livedata::enabled() {
        return;
    }
    let ds = link.source.and_then(|s| source_data_set(app, s));
    let Some(core) = ds.and_then(|d| data_set(app, d)).filter(|c| c.active()) else {
        if crate::livedata::is_shadowed(id) {
            crate::livedata::restore(app, id);
        }
        return;
    };
    let version = core.version();
    if version == link.seen && ds == link.data_set {
        return;
    }
    let text = core
        .field_by_name(&link.field)
        .map(FieldValue::display)
        .unwrap_or_default();
    crate::livedata::show(app, Some(id), |app| {
        if let Some(c) = app.control_mut(id)
            && c.data_value().as_deref() != Some(text.as_str())
        {
            c.set_data_value(&text);
        }
    });
    if let Some(c) = app.control_mut(id) {
        let now = c.data_value();
        if let Some(l) = c.ctl_mut().data_link_mut() {
            (l.last, l.seen, l.data_set) = (now, version, ds);
        }
    }
}

// ---------------------------------------------------------------------------
// Dataset components
// ---------------------------------------------------------------------------

/// The published properties every dataset class has, after its own
/// (`props`) and `extra` ones (see `data_set_component!`).
macro_rules! data_set_published {
    ($name:ident, [$($extra:tt)*], { $($props:tt)* }, { $($evname:ident : $ev:ident),* }) => {
        $crate::published! {
            impl $name {
                @base base;
                $($props)*
                $($extra)*
                Active: Bool { get(s) s.core.want_active; set(s, v) s.set_active(v); }
                ReadOnly: Bool { get(s) s.core.read_only; set(s, v) s.core.read_only = v; }
                Filter: Str { get(s) s.core.filter().to_string(); set(s, v) s.core.set_filter(v); }
                Filtered: Bool { get(s) s.core.filtered(); set(s, v) s.core.set_filtered(v); }
                FilterOptions: Set { get(s) s.core.filter_options(); set(s, v) s.core.set_filter_options(v); }
                IndexFieldNames: Str { get(s) s.core.index_field_names().to_string(); set(s, v) s.core.set_index_field_names(v); }
                MasterSource: Ref { get(s) s.master_source; set(s, v) s.master_source = v; }
                MasterFields: Str { get(s) s.master_fields.clone(); set(s, v) s.master_fields = v; }
                CachedUpdates: Bool { get(s) s.core.cached_updates(); set(s, v) s.core.set_cached_updates(v); }
                FilterChanges: Set { get(s) s.core.filter_changes(); set(s, v) s.core.set_filter_changes(v); }
                UpdateMode: Ident { get(s) s.core.update_options().update_mode; set(s, v) s.core.update_options_mut().update_mode = v; }
                KeyFields: Str { get(s) s.core.update_options().key_fields.clone(); set(s, v) s.core.update_options_mut().key_fields = v; }
                RefreshMode: Ident { get(s) s.core.update_options().refresh_mode; set(s, v) s.core.update_options_mut().refresh_mode = v; }
                UpdateTableName: Str { get(s) s.core.update_options().update_table_name.clone(); set(s, v) s.core.update_options_mut().update_table_name = v; }
                CheckReadOnly: Bool { get(s) s.core.update_options().check_read_only; set(s, v) s.core.update_options_mut().check_read_only = v; }
                CountUpdatedRecords: Bool { get(s) s.core.update_options().count_updated_records; set(s, v) s.core.update_options_mut().count_updated_records = v; }
                Fields: Collection (persistent_fields);
                $($evname: Event ($ev);)*
            }
        }
    };
}
pub(crate) use data_set_published;

/// Declares a dataset component: a `ComponentBase`, a [`DataSetCore`],
/// the dataset events and its own fields; `Active`, `ReadOnly`, the
/// filter, the master, `Fields` and the events published after its own
/// properties.
macro_rules! data_set_component {
    (
        $(#[$m:meta])* $name:ident, $class:literal {
            $($(#[$fm:meta])* $field:ident : $fty:ty = $default:expr),* $(,)?
        }
        published { $($props:tt)* }
    ) => {
        $crate::db::data_set_component!(@struct $(#[$m])* $name, $class { $($(#[$fm])* $field : $fty = $default),* }
            published { $($props)* }
            events {
                before_open BeforeOpen: AbortArgs, after_open AfterOpen: (), before_close BeforeClose: AbortArgs, after_close AfterClose: (),
                before_insert BeforeInsert: AbortArgs, after_insert AfterInsert: (), before_edit BeforeEdit: AbortArgs, after_edit AfterEdit: (),
                before_post BeforePost: AbortArgs, after_post AfterPost: (), before_cancel BeforeCancel: AbortArgs, after_cancel AfterCancel: (),
                before_delete BeforeDelete: AbortArgs, after_delete AfterDelete: (), before_scroll BeforeScroll: AbortArgs, after_scroll AfterScroll: (),
                before_refresh BeforeRefresh: AbortArgs, after_refresh AfterRefresh: (), on_new_record OnNewRecord: (), on_calc_fields OnCalcFields: (),
                on_filter_record OnFilterRecord: FilterRecordArgs, on_post_error OnPostError: DataSetErrorArgs, on_delete_error OnDeleteError: DataSetErrorArgs,
                on_edit_error OnEditError: DataSetErrorArgs, on_field_get_text OnFieldGetText: FieldTextArgs, on_field_set_text OnFieldSetText: FieldTextArgs,
                on_field_validate OnFieldValidate: FieldValidateArgs, on_field_change OnFieldChange: String,
                on_update_record OnUpdateRecord: UpdateRecordArgs, on_update_error OnUpdateError: UpdateErrorArgs, on_reconcile_error OnReconcileError: ReconcileErrorArgs
            });
    };
    (@struct
        $(#[$m:meta])* $name:ident, $class:literal {
            $($(#[$fm:meta])* $field:ident : $fty:ty = $default:expr),*
        }
        published { $($props:tt)* }
        events { $($ev:ident $evname:ident : $evty:tt),* }
    ) => {
        $(#[$m])*
        #[derive(Debug)]
        pub struct $name {
            pub(crate) base: $crate::component::ComponentBase,
            pub(crate) core: $crate::db::DataSetCore,
            $($(#[$fm])* pub $field: $fty,)*
            /// `Fields`: the persistent fields.
            pub persistent_fields: $crate::collection::Collection<$crate::db::PersistentField>,
            /// `MasterSource`: the data source of the master dataset.
            pub master_source: Option<$crate::component::ComponentId>,
            /// `MasterFields`: the master's fields to match (`id`, or
            /// `detail_field=master_field;...`).
            pub master_fields: String,
            /// `FetchOptions` (`db-fetch`).
            #[cfg(feature = "db-fetch")]
            pub fetch_options: $crate::db::fetch::FetchOptions,
            $(pub $ev: $crate::event::Event<$crate::db::data_set_component!(@ty $evty)>,)*
        }

        impl Default for $name {
            fn default() -> Self {
                $name {
                    base: Default::default(),
                    core: Default::default(),
                    $($field: $default,)*
                    persistent_fields: $crate::collection::Collection::new(),
                    master_source: None,
                    master_fields: String::new(),
                    #[cfg(feature = "db-fetch")]
                    fetch_options: Default::default(),
                    $($ev: $crate::event::Event::new(),)*
                }
            }
        }

        $crate::impl_component!($name, class = $class, base = base); $crate::reflect_methods! { impl $name : $crate::methods::DATASET {} }

        impl $crate::component::Component for $name {
            fn wants_idle(&self) -> bool {
                $crate::db::data_set_wants_idle(self)
            }
            fn idle(&mut self, app: &mut $crate::app::App) {
                $crate::db::idle_data_set(app, self);
            }
            fn notification(&mut self, _app: &mut $crate::app::App, component: $crate::component::ComponentId, op: $crate::component::Operation) {
                if op == $crate::component::Operation::Remove && self.master_source == Some(component) {
                    self.master_source = None;
                }
            }
            fn as_data_set(&self) -> Option<&dyn $crate::db::DataSet> {
                Some(self)
            }
            fn as_data_set_mut(&mut self) -> Option<&mut dyn $crate::db::DataSet> {
                Some(self)
            }
        }

        impl $crate::db::DataSetFields for $name {
            fn persistent_fields(&self) -> &$crate::collection::Collection<$crate::db::PersistentField> {
                &self.persistent_fields
            }
        }

        impl $crate::db::DataSetHooks for $name {
            fn fire_before(&mut self, app: &mut $crate::app::App, ev: $crate::db::DataSetEvent) -> bool {
                let mut a = $crate::db::AbortArgs::default();
                match ev {
                    $($crate::db::DataSetEvent::$evname => $crate::db::data_set_component!(@before self, app, $ev, a, $evty),)*
                }
                !a.abort
            }
            fn fire_after(&mut self, app: &mut $crate::app::App, ev: $crate::db::DataSetEvent) {
                match ev {
                    $($crate::db::DataSetEvent::$evname => $crate::db::data_set_component!(@after self, app, $ev, $evty),)*
                }
            }
            fn fire_filter_record(&mut self, app: &mut $crate::app::App) -> bool {
                let mut a = $crate::db::FilterRecordArgs { accept: true };
                $crate::fire!(self.on_filter_record, app, self, &mut a);
                a.accept
            }
            fn fire_error(&mut self, app: &mut $crate::app::App, ev: $crate::db::DataSetEvent, message: &str) -> $crate::db::DataAction {
                let kind = $crate::db::errors::note(message);
                let mut a = $crate::db::DataSetErrorArgs { message: message.to_string(), kind, action: $crate::db::DataAction::Fail };
                match ev {
                    $crate::db::DataSetEvent::OnPostError => $crate::fire!(self.on_post_error, app, self, &mut a),
                    $crate::db::DataSetEvent::OnDeleteError => $crate::fire!(self.on_delete_error, app, self, &mut a),
                    $crate::db::DataSetEvent::OnEditError => $crate::fire!(self.on_edit_error, app, self, &mut a),
                    _ => {}
                }
                a.action
            }
            fn fire_field_text(&mut self, app: &mut $crate::app::App, ev: $crate::db::DataSetEvent, args: &mut $crate::db::FieldTextArgs) {
                match ev {
                    $crate::db::DataSetEvent::OnFieldSetText => $crate::fire!(self.on_field_set_text, app, self, args),
                    _ => $crate::fire!(self.on_field_get_text, app, self, args),
                }
            }
            fn fire_field_validate(&mut self, app: &mut $crate::app::App, args: &mut $crate::db::FieldValidateArgs) {
                $crate::fire!(self.on_field_validate, app, self, args);
            }
            fn fire_field_change(&mut self, app: &mut $crate::app::App, field: &str) {
                let mut f = field.to_string();
                $crate::fire!(self.on_field_change, app, self, &mut f);
            }
            fn fire_update_record(&mut self, app: &mut $crate::app::App, args: &mut $crate::db::UpdateRecordArgs) {
                $crate::fire!(self.on_update_record, app, self, args);
            }
            fn fire_update_error(&mut self, app: &mut $crate::app::App, args: &mut $crate::db::UpdateErrorArgs) {
                $crate::fire!(self.on_update_error, app, self, args);
            }
            fn fire_reconcile_error(&mut self, app: &mut $crate::app::App, args: &mut $crate::db::ReconcileErrorArgs) {
                $crate::fire!(self.on_reconcile_error, app, self, args);
            }
            fn assigned(&self, ev: $crate::db::DataSetEvent) -> bool {
                match ev {
                    $($crate::db::DataSetEvent::$evname => self.$ev.is_assigned(),)*
                }
            }
            fn master_link(&self) -> (Option<$crate::component::ComponentId>, String) {
                (self.master_source, self.master_fields.clone())
            }
            fn ids(&self) -> ($crate::component::ComponentId, Option<$crate::component::ComponentId>) {
                (self.base.id(), self.base.owner())
            }
            fn designing(&self) -> bool {
                self.base.is_designing()
            }
            #[cfg(feature = "db-fetch")]
            fn fetch_options(&self) -> $crate::db::fetch::FetchOptions {
                self.fetch_options.clone()
            }
        }

        impl $name {
            /// The records and the cursor.
            pub fn data(&self) -> &$crate::db::DataSetCore {
                &self.core
            }
            pub fn data_mut(&mut self) -> &mut $crate::db::DataSetCore {
                &mut self.core
            }
            /// `Active`.
            pub fn active(&self) -> bool {
                self.core.want_active
            }
            /// `Active := v`: the dataset opens (or closes) on the next idle
            /// cycle; [`App::open_data_set`]($crate::app::App) opens it now.
            pub fn set_active(&mut self, v: bool) {
                self.core.want_active = v;
            }
        }

        // The same list, with `FetchOptions` when `db-fetch` is on (a
        // program without it compiles none of that property's code).
        #[cfg(not(feature = "db-fetch"))]
        $crate::db::data_set_published!($name, [], { $($props)* }, { $($evname : $ev),* });
        #[cfg(feature = "db-fetch")]
        $crate::db::data_set_published!($name, [FetchOptions: Object (fetch_options);], { $($props)* }, { $($evname : $ev),* });
    };
    (@ty ()) => { () };
    (@ty String) => { String };
    (@ty $t:tt) => { $crate::db::$t };
    (@before $s:ident, $app:ident, $ev:ident, $a:ident, AbortArgs) => { $crate::fire!($s.$ev, $app, $s, &mut $a) };
    (@before $s:ident, $app:ident, $ev:ident, $a:ident, $t:tt) => { {} };
    (@after $s:ident, $app:ident, $ev:ident, ()) => { $crate::fire!($s.$ev, $app, $s, &mut ()) };
    (@after $s:ident, $app:ident, $ev:ident, $t:tt) => { {} };
}
pub(crate) use data_set_component;

impl App {
    /// Opens dataset `id` now (`Active := True` waits for the next idle
    /// cycle); `Err` says why it could not.
    pub fn open_data_set(&mut self, id: impl Into<ComponentId>) -> Result<(), String> {
        let id = id.into();
        with_data_set(self, id, |app, ds| {
            ds.core_mut().want_active = true;
            sync_active(app, ds);
            match &ds.core().last_error {
                Some(e) if !ds.core().active() => Err(e.clone()),
                _ => Ok(()),
            }
        })
    }
}

/// Registers every database class (opening a dataset needs its engine,
/// see [`engine`]).
pub fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<DataSource>();
    classes.register::<DBGrid>();
    classes.register::<DBNavigator>();
    // Each engine's classes come with its engine feature, or with
    // `db-classes` (the IDE designs programs for every engine).
    #[cfg(any(feature = "db-csv", feature = "db-classes"))]
    classes.register::<csv::CSVDataSet>();
    #[cfg(any(feature = "db-parquet", feature = "db-classes"))]
    classes.register::<parquet::ParquetDataSet>();
    #[cfg(any(feature = "db-sqlite", feature = "db-classes"))]
    {
        classes.register::<sqlite::SQLiteConnection>();
        classes.register::<sqlite::SQLiteTable>();
        classes.register::<sqlite::SQLiteQuery>();
    }
    #[cfg(any(feature = "db-postgres", feature = "db-classes"))]
    {
        classes.register::<postgres::PostgreSQLConnection>();
        classes.register::<postgres::PostgreSQLTable>();
        classes.register::<postgres::PostgreSQLQuery>();
    }
    #[cfg(any(feature = "db-mysql", feature = "db-classes"))]
    {
        classes.register::<mysql::MySQLConnection>();
        classes.register::<mysql::MySQLTable>();
        classes.register::<mysql::MySQLQuery>();
    }
    #[cfg(any(feature = "db-odbc", feature = "db-classes"))]
    {
        classes.register::<odbc::ODBCConnection>();
        classes.register::<odbc::ODBCTable>();
        classes.register::<odbc::ODBCQuery>();
    }
    classes.register::<MemDataSet>();
    classes.register::<SQLTransaction>();
    classes.register::<SQLScript>();
    classes.register::<DBLookupComboBox>();
    classes.register::<DBLookupListBox>();
    classes.register::<DBRadioGroup>();
    classes.register::<DataSetExporter>();
    classes.register::<SchemaAdapter>();
    #[cfg(feature = "db-updatesql")]
    classes.register::<UpdateSQL>();
    #[cfg(feature = "db-batchmove")]
    {
        classes.register::<batchmove::BatchMove>();
        crate::event::register_args_type::<batchmove::BatchMoveProgressArgs>(
            "ccl::db::batchmove::BatchMoveProgressArgs",
        );
        crate::event::register_args_type::<batchmove::BatchMoveErrorArgs>(
            "ccl::db::batchmove::BatchMoveErrorArgs",
        );
    }
    #[cfg(feature = "db-localsql-component")]
    {
        classes.register::<localsql::LocalSQL>();
        classes.register::<localsql::LocalSQLQuery>();
    }
    #[cfg(feature = "db-storedproc")]
    classes.register::<storedproc::StoredProc>();
    #[cfg(feature = "db-metainfo")]
    classes.register::<metainfo::MetaInfoQuery>();
    #[cfg(feature = "db-events")]
    {
        classes.register::<events::EventAlerter>();
        crate::event::register_args_type::<events::EventAlertArgs>(
            "ccl::db::events::EventAlertArgs",
        );
    }
    #[cfg(feature = "db-trace")]
    classes.register::<trace::TraceFile>();
    #[cfg(feature = "db-login")]
    crate::event::register_args_type::<login::LoginArgs>("ccl::db::login::LoginArgs");
    #[cfg(feature = "db-reconnect")]
    crate::event::register_args_type::<reconnect::RecoverArgs>("ccl::db::reconnect::RecoverArgs");
    #[cfg(feature = "db-async")]
    {
        crate::event::register_args_type::<async_exec::ExecuteArgs>(
            "ccl::db::async_exec::ExecuteArgs",
        );
        crate::event::register_args_type::<async_exec::ExecuteErrorArgs>(
            "ccl::db::async_exec::ExecuteErrorArgs",
        );
    }
    use crate::event::{register_args_type, register_paint_args_type};
    register_args_type::<AbortArgs>("ccl::db::AbortArgs");
    register_args_type::<FilterRecordArgs>("ccl::db::FilterRecordArgs");
    register_args_type::<DataSetErrorArgs>("ccl::db::DataSetErrorArgs");
    register_args_type::<UpdateRecordArgs>("ccl::db::UpdateRecordArgs");
    register_args_type::<UpdateErrorArgs>("ccl::db::UpdateErrorArgs");
    register_args_type::<ReconcileErrorArgs>("ccl::db::ReconcileErrorArgs");
    register_args_type::<FieldTextArgs>("ccl::db::FieldTextArgs");
    register_args_type::<FieldValidateArgs>("ccl::db::FieldValidateArgs");
    register_args_type::<grid::ColumnArgs>("ccl::db::grid::ColumnArgs");
    register_args_type::<navigator::NavigateClickArgs>("ccl::db::navigator::NavigateClickArgs");
    register_paint_args_type::<grid::DrawColumnCellArgs>("ccl::db::grid::DrawColumnCellArgs");
}

/// The engine each dataset class needs (the palette shows a class when
/// its engine is there).
pub fn engine_of(class: &str) -> Option<&'static str> {
    let c = crate::component::modern_class_name(class).to_ascii_lowercase();
    [
        ("sqlite", "sqlite"),
        ("localsql", "sqlite"),
        ("csvdataset", "csv"),
        ("parquetdataset", "parquet"),
        ("postgresql", "postgres"),
        ("mysql", "mysql"),
        ("odbc", "odbc"),
    ]
    .into_iter()
    .find(|(prefix, _)| c.starts_with(prefix))
    .map(|(_, e)| e)
}

/// The Cargo feature of `ccl` a database class needs (`db-postgres` for
/// `PostgreSQLTable`, `db-batchmove` for `BatchMove`), when it is one of
/// the optional ones: what a program's `Cargo.toml` turns on.  (Not
/// `db-classes`, which is for tools that design programs.)
pub fn feature_of(class: &str) -> Option<&'static str> {
    let c = crate::component::modern_class_name(class).to_ascii_lowercase();
    [
        ("sqlite", "db-sqlite"),
        ("localsql", "db-localsql"),
        ("csvdataset", "db-csv"),
        ("parquetdataset", "db-parquet"),
        ("postgresql", "db-postgres"),
        ("mysql", "db-mysql"),
        ("odbc", "db-odbc"),
        ("batchmove", "db-batchmove"),
        ("storedproc", "db-storedproc"),
        ("metainfoquery", "db-metainfo"),
        ("eventalerter", "db-events"),
        ("tracefile", "db-trace"),
        ("updatesql", "db-updatesql"),
    ]
    .into_iter()
    .find(|(prefix, _)| c.starts_with(prefix))
    .map(|(_, f)| f)
}

#[cfg(test)]
mod gating_tests {
    use super::*;

    /// Each engine's classes are registered with its engine feature (or
    /// with `db-classes`) and not otherwise: run it with
    /// `--no-default-features --features db,db-sqlite` (and the others) to
    /// see a program without the other engines' classes.
    #[test]
    fn classes_come_with_their_engine_features() {
        let app = App::headless();
        let has = |c: &str| app.classes.construct(c).is_some();
        let on = |engine: &str| {
            cfg!(feature = "db-classes")
                || (engine == "sqlite" && cfg!(feature = "db-sqlite"))
                || (engine == "csv" && cfg!(feature = "db-csv"))
                || (engine == "parquet" && cfg!(feature = "db-parquet"))
                || (engine == "postgres" && cfg!(feature = "db-postgres"))
                || (engine == "mysql" && cfg!(feature = "db-mysql"))
                || (engine == "odbc" && cfg!(feature = "db-odbc"))
        };
        for (class, engine) in [
            ("SQLiteConnection", "sqlite"),
            ("SQLiteTable", "sqlite"),
            ("SQLiteQuery", "sqlite"),
            ("CSVDataSet", "csv"),
            ("ParquetDataSet", "parquet"),
            ("PostgreSQLConnection", "postgres"),
            ("PostgreSQLTable", "postgres"),
            ("PostgreSQLQuery", "postgres"),
            ("MySQLConnection", "mysql"),
            ("MySQLTable", "mysql"),
            ("MySQLQuery", "mysql"),
            ("ODBCConnection", "odbc"),
            ("ODBCTable", "odbc"),
            ("ODBCQuery", "odbc"),
        ] {
            assert_eq!(has(class), on(engine), "{class} (engine {engine})");
        }
        // What every `db` program has.
        for class in [
            "DataSource",
            "DBGrid",
            "DBNavigator",
            "MemDataSet",
            "SQLTransaction",
            "SQLScript",
            "DBLookupComboBox",
            "DataSetExporter",
        ] {
            assert!(has(class), "{class}");
        }
    }

    /// A connection component is found as a connection exactly when its
    /// class is compiled in.
    #[test]
    fn connections_are_found_by_their_compiled_in_classes() {
        let mut app = App::headless();
        let mem = app.create::<MemDataSet>(None).id();
        assert!(
            transaction::connection(&app, mem).is_none(),
            "a dataset is not a connection"
        );
        #[cfg(any(feature = "db-sqlite", feature = "db-classes"))]
        {
            let c = app.create::<sqlite::SQLiteConnection>(None).id();
            assert_eq!(
                transaction::connection(&app, c).map(|c| c.engine()),
                Some("sqlite")
            );
        }
        #[cfg(any(feature = "db-postgres", feature = "db-classes"))]
        {
            let c = app.create::<postgres::PostgreSQLConnection>(None).id();
            assert_eq!(
                transaction::connection(&app, c).map(|c| c.engine()),
                Some("postgres")
            );
        }
    }

    #[test]
    fn a_class_without_its_feature_says_which_feature_it_needs() {
        assert_eq!(feature_of("PostgreSQLTable"), Some("db-postgres"));
        assert_eq!(feature_of("TMySQLQuery"), Some("db-mysql"));
        assert_eq!(feature_of("ODBCConnection"), Some("db-odbc"));
        assert_eq!(feature_of("CSVDataSet"), Some("db-csv"));
        assert_eq!(feature_of("LocalSQLQuery"), Some("db-localsql"));
        assert_eq!(feature_of("BatchMove"), Some("db-batchmove"));
        assert_eq!(feature_of("Button"), None);
        assert_eq!(feature_of("MemDataSet"), None);
        assert_eq!(engine_of("PostgreSQLTable"), Some("postgres"));
        let e = crate::rfm::RfmError::UnknownClass {
            line: 4,
            class: "PostgreSQLTable".into(),
        }
        .to_string();
        assert!(
            e.starts_with("line 4: class 'PostgreSQLTable' is not registered")
                && e.contains("`db-postgres`")
                && e.contains("Cargo.toml"),
            "{e}"
        );
        let plain = crate::rfm::RfmError::UnknownClass {
            line: 4,
            class: "Button9".into(),
        }
        .to_string();
        assert_eq!(plain, "line 4: class 'Button9' is not registered");
    }
}

#[cfg(test)]
mod core_tests {
    use super::*;

    fn open(rows: Vec<Vec<FieldValue>>) -> DataSetCore {
        let fields = vec![Field::new("n", FieldKind::Integer)];
        let rows = rows
            .into_iter()
            .map(|values| Row { key: None, values })
            .collect();
        let mut core = DataSetCore::default();
        core.open(Box::new(memory::MemBackend::new(fields, rows)))
            .unwrap();
        core
    }

    #[test]
    fn a_sum_that_overflows_is_a_float_not_a_panic() {
        let core = open(vec![
            vec![FieldValue::Integer(i64::MAX)],
            vec![FieldValue::Integer(1)],
        ]);
        assert!(matches!(core.aggregate("n", Aggregate::Sum), FieldValue::Float(f) if f > 9.2e18));
        let core = open(vec![
            vec![FieldValue::Integer(2)],
            vec![FieldValue::Integer(3)],
        ]);
        assert_eq!(core.aggregate("n", Aggregate::Sum), FieldValue::Integer(5));
    }

    #[test]
    fn moving_far_stops_at_the_ends_and_delete_drops_the_edit() {
        let mut core = open((0..3).map(|i| vec![FieldValue::Integer(i)]).collect());
        core.apply(DataOp::MoveBy(isize::MAX)).unwrap();
        assert_eq!(core.rec_no(), 2);
        core.apply(DataOp::MoveBy(isize::MIN)).unwrap();
        assert_eq!(core.rec_no(), 0);
        core.set_value(0, FieldValue::Integer(9)).unwrap();
        assert_eq!(core.state(), DataSetState::Edit);
        core.apply(DataOp::Delete).unwrap();
        assert_eq!(
            (core.state(), core.record_count()),
            (DataSetState::Browse, 2)
        );
        assert_eq!(
            core.value(0),
            Some(&FieldValue::Integer(1)),
            "the record after, not the dropped edit"
        );
    }

    #[test]
    fn a_column_of_mixed_types_sorts() {
        let mixed = [
            FieldValue::Text("1a".into()),
            FieldValue::Integer(2),
            FieldValue::Text("10".into()),
            FieldValue::Null,
            FieldValue::Float(0.5),
        ];
        let mut core = open(
            mixed
                .iter()
                .cycle()
                .take(60)
                .map(|v| vec![v.clone()])
                .collect(),
        );
        core.set_index_field_names("n");
        let shown: Vec<FieldValue> = core.records().map(|r| r.values[0].clone()).collect();
        assert_eq!(shown[0], FieldValue::Null);
        assert_eq!(shown[59], FieldValue::Text("1a".into()));
    }
}

#[cfg(all(test, feature = "db-sqlite"))]
mod write_tests {
    use super::*;
    use crate::forms::Form;

    /// A post whose commit fails (a deferred foreign key) leaves the
    /// record unposted, as the database has it, to fix and post again.
    #[test]
    fn a_post_whose_commit_fails_is_taken_back() {
        let mut app = App::headless();
        let app = &mut app;
        let dir = std::env::temp_dir().join(format!("ccl_commitfail_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.db").to_string_lossy().into_owned();
        let f = app.create_form::<Form>();
        let rfm = "object Form1: Form\n  object Db: SQLiteConnection\n    Params.Strings = (\n      'foreign_keys=ON'\n    )\n  end\n  object Tx: SQLTransaction\n    DataBase = Db\n  end\n  object T: SQLiteTable\n    Connection = Db\n    TableName = 'child'\n    UpdateTransaction = Tx\n  end\nend\n";
        crate::rfm::load_into(app, f, rfm).unwrap();
        let conn = app.find::<sqlite::SQLiteConnection>(f.id(), "Db").unwrap();
        app[conn].set_database_name(&file);
        app[conn]
            .execute("create table parent (id integer primary key)")
            .unwrap();
        app[conn].execute("insert into parent values (1)").unwrap();
        app[conn].execute("create table child (id integer primary key, parent integer references parent(id) deferrable initially deferred)").unwrap();
        let t = app.find_component(f.id(), "T").unwrap();
        app.open_data_set(t).unwrap();
        apply(app, t, DataOp::Insert).unwrap();
        set_text(app, t, "id", "1").unwrap();
        set_text(app, t, "parent", "9").unwrap();
        let e = apply(app, t, DataOp::Post).unwrap_err();
        assert!(e.to_lowercase().contains("foreign key"), "{e}");
        assert!(
            !transaction::connection(app, conn.id())
                .unwrap()
                .connection()
                .in_transaction(),
            "rolled back"
        );
        let core = data_set(app, t).unwrap();
        assert_eq!(
            (core.state(), core.record_count()),
            (DataSetState::Insert, 0)
        );
        assert_eq!(core.get("parent"), FieldValue::Integer(9));
        // Fixed, it posts.
        set_text(app, t, "parent", "1").unwrap();
        apply(app, t, DataOp::Post).unwrap();
        let core = data_set(app, t).unwrap();
        assert_eq!(
            (core.state(), core.record_count()),
            (DataSetState::Browse, 1)
        );
        // An edit whose commit fails keeps the edit and the old record.
        apply(app, t, DataOp::Edit).unwrap();
        set_text(app, t, "parent", "7").unwrap();
        assert!(apply(app, t, DataOp::Post).is_err());
        let core = data_set(app, t).unwrap();
        assert_eq!(
            (core.state(), core.get("parent")),
            (DataSetState::Edit, FieldValue::Integer(7))
        );
        assert_eq!(core.rows()[0].values[1], FieldValue::Integer(1));
        apply(app, t, DataOp::Cancel).unwrap();
        assert_eq!(
            data_set(app, t).unwrap().get("parent"),
            FieldValue::Integer(1)
        );
    }
}
