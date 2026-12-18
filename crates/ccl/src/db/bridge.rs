//! The storage engines across a library boundary: the data package (a
//! `cdylib` with every `db-*` feature) serves its engines through a C
//! interface, and Final Forge, built without them, uses them through
//! [`Remote`], an [`Engines`] provider whose backends forward each call.
//!
//! Only plain data crosses: fields, rows and values in a small binary
//! form, so the two sides need not be built alike (only
//! [`ABI`] must match).  One call does everything:
//! `ccl_db_call(op, handle, input, len, &out, &out_len)` returns 0 and
//! the answer, or 1 and why not; `ccl_db_free` gives the answer back.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::engine::{Engines, Native, Params};
use super::schema::{ColumnInfo, ForeignKey, IndexInfo, Schema, TableInfo, TableKind};
use super::{Backend, Field, FieldKind, FieldValue, Row};

/// The interface's version; a library of another version is not loaded.
/// 2: query parameters (`param:NAME`), SQLite connections shared by key,
/// transactions through `Execute`.  3: `Schema` and `List`, `Insert`
/// answers the record as stored.  4: `Reconnected`.  5: typed values: a
/// field kind code 5..=11 (decimal, currency, date, time, date and time,
/// timestamp, GUID) and the value tag 6 (a letter and the value's text); a
/// side built without `db-decimal`/`db-datetime` reads them as text.  6:
/// `RunJob` and `CancelJob` (a statement that can be canceled, run on a
/// thread of the caller's; `db-async`).
pub const ABI: u32 = 6;

pub type CallFn = unsafe extern "C" fn(
    op: u32,
    handle: u64,
    input: *const u8,
    len: usize,
    out: *mut *mut u8,
    out_len: *mut usize,
) -> u32;
pub type FreeFn = unsafe extern "C" fn(p: *mut u8, len: usize);
pub type AbiFn = extern "C" fn() -> u32;

/// What `ccl_db_call` is asked to do.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// The engines: strings.
    Names = 1,
    /// Engine and params: a handle, writable, whole table.
    Open = 2,
    /// Fields, rows, writable (it can change once the storage is read).
    Load = 3,
    WriteAll = 4,
    /// Fields, the old row, the new values.
    Update = 5,
    /// Fields, values: the key, if any, and the record as stored, if read
    /// back.
    Insert = 6,
    /// Fields, the row.
    Delete = 7,
    Close = 8,
    /// Engine, params, SQL: the rows changed.
    Execute = 9,
    /// Engine, connection key.
    Release = 10,
    /// Engine, params: the schema.
    Schema = 11,
    /// Engine, params, what: strings.
    List = 12,
    /// Engine, connection key: whether it was opened again (a `u8`).
    Reconnected = 13,
    /// Job, engine, params, SQL, whether it returns rows (a `u8`): the rows
    /// (`0`, fields, rows) or the rows changed (`1`, a `u64`).  Any thread
    /// of the caller may call it; the connection is the thread's own.
    RunJob = 14,
    /// Job: whether a cancel was sent (a `u8`).
    CancelJob = 15,
}

impl Op {
    fn from_u32(v: u32) -> Option<Op> {
        use Op::*;
        [
            Names,
            Open,
            Load,
            WriteAll,
            Update,
            Insert,
            Delete,
            Close,
            Execute,
            Release,
            Schema,
            List,
            Reconnected,
            RunJob,
            CancelJob,
        ]
        .into_iter()
        .find(|o| *o as u32 == v)
    }
}

// ---------------------------------------------------------------------------
// The binary form
// ---------------------------------------------------------------------------

fn kind_code(k: FieldKind) -> u8 {
    match k {
        FieldKind::Integer => 0,
        FieldKind::Float => 1,
        FieldKind::Text => 2,
        FieldKind::Boolean => 3,
        FieldKind::Blob => 4,
        #[cfg(feature = "db-decimal")]
        FieldKind::Decimal => 5,
        #[cfg(feature = "db-decimal")]
        FieldKind::Currency => 6,
        #[cfg(feature = "db-datetime")]
        FieldKind::Date => 7,
        #[cfg(feature = "db-datetime")]
        FieldKind::Time => 8,
        #[cfg(feature = "db-datetime")]
        FieldKind::DateTime => 9,
        #[cfg(feature = "db-datetime")]
        FieldKind::Timestamp => 10,
        #[cfg(feature = "db-datetime")]
        FieldKind::Guid => 11,
    }
}

fn code_kind(c: u8) -> FieldKind {
    match c {
        0 => FieldKind::Integer,
        1 => FieldKind::Float,
        3 => FieldKind::Boolean,
        4 => FieldKind::Blob,
        #[cfg(feature = "db-decimal")]
        5 => FieldKind::Decimal,
        #[cfg(feature = "db-decimal")]
        6 => FieldKind::Currency,
        #[cfg(feature = "db-datetime")]
        7 => FieldKind::Date,
        #[cfg(feature = "db-datetime")]
        8 => FieldKind::Time,
        #[cfg(feature = "db-datetime")]
        9 => FieldKind::DateTime,
        #[cfg(feature = "db-datetime")]
        10 => FieldKind::Timestamp,
        #[cfg(feature = "db-datetime")]
        11 => FieldKind::Guid,
        // A type this build has none of: its text.
        _ => FieldKind::Text,
    }
}

/// Writes values in the binary form (little-endian, lengths before
/// contents).
#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn i64(&mut self, v: i64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.u64(v.len() as u64);
        self.0.extend_from_slice(v);
        self
    }
    pub fn str(&mut self, v: &str) -> &mut Self {
        self.bytes(v.as_bytes())
    }
    pub fn strs(&mut self, v: &[String]) -> &mut Self {
        self.u64(v.len() as u64);
        for s in v {
            self.str(s);
        }
        self
    }
    pub fn params(&mut self, p: &[(String, String)]) -> &mut Self {
        self.u64(p.len() as u64);
        for (k, v) in p {
            self.str(k).str(v);
        }
        self
    }
    pub fn fields(&mut self, f: &[Field]) -> &mut Self {
        self.u64(f.len() as u64);
        for f in f {
            self.str(&f.name).u8(kind_code(f.kind));
        }
        self
    }
    pub fn values(&mut self, values: &[FieldValue]) -> &mut Self {
        self.u64(values.len() as u64);
        for v in values {
            match v {
                FieldValue::Null => self.u8(0),
                FieldValue::Integer(i) => self.u8(1).i64(*i),
                FieldValue::Float(f) => self.u8(2).u64(f.to_bits()),
                FieldValue::Text(s) => self.u8(3).str(s),
                FieldValue::Boolean(b) => self.u8(4).u8(u8::from(*b)),
                FieldValue::Blob(b) => self.u8(5).bytes(b),
                #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
                other => self
                    .u8(6)
                    .u8(other.typed_code().map_or(b's', |c| c as u8))
                    .str(&other.display()),
            };
        }
        self
    }
    pub fn key(&mut self, k: Option<i64>) -> &mut Self {
        match k {
            Some(k) => self.u8(1).i64(k),
            None => self.u8(0),
        }
    }
    pub fn row(&mut self, r: &Row) -> &mut Self {
        self.key(r.key).values(&r.values)
    }
    pub fn rows(&mut self, rows: &[Row]) -> &mut Self {
        self.u64(rows.len() as u64);
        for r in rows {
            self.row(r);
        }
        self
    }
    fn opt_str(&mut self, v: &Option<String>) -> &mut Self {
        match v {
            Some(s) => self.u8(1).str(s),
            None => self.u8(0),
        }
    }
    pub fn schema(&mut self, s: &Schema) -> &mut Self {
        self.u64(s.tables.len() as u64);
        for t in &s.tables {
            self.str(&t.schema)
                .str(&t.name)
                .u8(u8::from(t.kind == TableKind::View));
            self.u64(t.columns.len() as u64);
            for c in &t.columns {
                self.str(&c.name)
                    .str(&c.data_type)
                    .u8(kind_code(c.kind))
                    .u8(u8::from(c.nullable))
                    .opt_str(&c.default)
                    .u8(u8::from(c.auto_increment));
            }
            self.strs(&t.primary_key);
            self.u64(t.foreign_keys.len() as u64);
            for f in &t.foreign_keys {
                self.str(&f.name)
                    .strs(&f.columns)
                    .str(&f.ref_schema)
                    .str(&f.ref_table)
                    .strs(&f.ref_columns)
                    .str(&f.on_update)
                    .str(&f.on_delete);
            }
            self.u64(t.indexes.len() as u64);
            for i in &t.indexes {
                self.str(&i.name)
                    .strs(&i.columns)
                    .u8(u8::from(i.unique))
                    .u8(u8::from(i.primary));
            }
        }
        self
    }
}

/// Reads what a [`Writer`] wrote; running out is an error.
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

const SHORT: &str = "the data package's answer was cut short";

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, at: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(n)
            .filter(|e| *e <= self.data.len())
            .ok_or(SHORT)?;
        let s = &self.data[self.at..end];
        self.at = end;
        Ok(s)
    }
    pub fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    pub fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| SHORT)?,
        ))
    }
    pub fn i64(&mut self) -> Result<i64, String> {
        Ok(self.u64()? as i64)
    }
    /// A count, no larger than what is left could hold.
    fn len(&mut self) -> Result<usize, String> {
        let n = self.u64()?;
        usize::try_from(n)
            .ok()
            .filter(|n| *n <= self.data.len() - self.at)
            .ok_or_else(|| SHORT.to_string())
    }
    pub fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let n = self.len()?;
        Ok(self.take(n)?.to_vec())
    }
    pub fn str(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?).map_err(|e| e.to_string())
    }
    pub fn strs(&mut self) -> Result<Vec<String>, String> {
        (0..self.len()?).map(|_| self.str()).collect()
    }
    pub fn params(&mut self) -> Result<Params, String> {
        (0..self.len()?)
            .map(|_| Ok((self.str()?, self.str()?)))
            .collect()
    }
    pub fn fields(&mut self) -> Result<Vec<Field>, String> {
        (0..self.len()?)
            .map(|_| {
                let name = self.str()?;
                Ok(Field::new(name, code_kind(self.u8()?)))
            })
            .collect()
    }
    pub fn values(&mut self) -> Result<Vec<FieldValue>, String> {
        (0..self.len()?)
            .map(|_| {
                Ok(match self.u8()? {
                    1 => FieldValue::Integer(self.i64()?),
                    2 => FieldValue::Float(f64::from_bits(self.u64()?)),
                    3 => FieldValue::Text(self.str()?),
                    4 => FieldValue::Boolean(self.u8()? != 0),
                    5 => FieldValue::Blob(self.bytes()?),
                    // A typed value: its letter and text (text, where this
                    // build has no such type).
                    6 => {
                        let code = char::from(self.u8()?);
                        FieldValue::from_typed(code, &self.str()?)
                    }
                    _ => FieldValue::Null,
                })
            })
            .collect()
    }
    pub fn key(&mut self) -> Result<Option<i64>, String> {
        Ok(if self.u8()? != 0 {
            Some(self.i64()?)
        } else {
            None
        })
    }
    pub fn row(&mut self) -> Result<Row, String> {
        Ok(Row {
            key: self.key()?,
            values: self.values()?,
        })
    }
    pub fn rows(&mut self) -> Result<Vec<Row>, String> {
        (0..self.len()?).map(|_| self.row()).collect()
    }
    fn opt_str(&mut self) -> Result<Option<String>, String> {
        Ok(if self.u8()? != 0 {
            Some(self.str()?)
        } else {
            None
        })
    }
    pub fn schema(&mut self) -> Result<Schema, String> {
        let mut tables = Vec::new();
        for _ in 0..self.len()? {
            let (schema, name, view) = (self.str()?, self.str()?, self.u8()? != 0);
            let columns = (0..self.len()?)
                .map(|_| {
                    Ok(ColumnInfo {
                        name: self.str()?,
                        data_type: self.str()?,
                        kind: code_kind(self.u8()?),
                        nullable: self.u8()? != 0,
                        default: self.opt_str()?,
                        auto_increment: self.u8()? != 0,
                    })
                })
                .collect::<Result<_, String>>()?;
            let primary_key = self.strs()?;
            let foreign_keys = (0..self.len()?)
                .map(|_| {
                    Ok(ForeignKey {
                        name: self.str()?,
                        columns: self.strs()?,
                        ref_schema: self.str()?,
                        ref_table: self.str()?,
                        ref_columns: self.strs()?,
                        on_update: self.str()?,
                        on_delete: self.str()?,
                    })
                })
                .collect::<Result<_, String>>()?;
            let indexes = (0..self.len()?)
                .map(|_| {
                    Ok(IndexInfo {
                        name: self.str()?,
                        columns: self.strs()?,
                        unique: self.u8()? != 0,
                        primary: self.u8()? != 0,
                    })
                })
                .collect::<Result<_, String>>()?;
            tables.push(TableInfo {
                schema,
                name,
                kind: if view {
                    TableKind::View
                } else {
                    TableKind::Table
                },
                columns,
                primary_key,
                foreign_keys,
                indexes,
            });
        }
        Ok(Schema { tables })
    }
}

// ---------------------------------------------------------------------------
// The library's side
// ---------------------------------------------------------------------------

/// The last handle given, and the storages open by handle.
type OpenStorages = (u64, HashMap<u64, Box<dyn Backend>>);

thread_local! {
    /// The storages the library has open.
    static OPEN: RefCell<OpenStorages> = RefCell::new((0, HashMap::new()));
}

fn with_backend<R>(
    handle: u64,
    f: impl FnOnce(&mut dyn Backend) -> Result<R, String>,
) -> Result<R, String> {
    // Out of the table while it works, so a backend can be anything.
    let mut b = OPEN
        .with(|o| o.borrow_mut().1.remove(&handle))
        .ok_or("the dataset's storage is closed")?;
    let r = f(b.as_mut());
    OPEN.with(|o| o.borrow_mut().1.insert(handle, b));
    r
}

/// Does `op` with the engines this library was built with: the answer, in
/// the binary form.
pub fn serve(op: u32, handle: u64, input: &[u8]) -> Result<Vec<u8>, String> {
    let op = Op::from_u32(op).ok_or_else(|| format!("unknown operation {op}"))?;
    let mut r = Reader::new(input);
    let mut w = Writer::default();
    match op {
        Op::Names => {
            w.strs(&Native.names());
        }
        Op::Open => {
            let (engine, params) = (r.str()?, r.params()?);
            let b = Native.open(&engine, &params)?;
            let (writable, whole) = (b.writable(), b.whole_table());
            let h = OPEN.with(|o| {
                let mut o = o.borrow_mut();
                o.0 += 1;
                let h = o.0;
                o.1.insert(h, b);
                h
            });
            w.u64(h).u8(u8::from(writable)).u8(u8::from(whole));
        }
        Op::Load => {
            let (fields, rows, writable) = with_backend(handle, |b| {
                let (f, r) = b.load()?;
                Ok((f, r, b.writable()))
            })?;
            w.fields(&fields).rows(&rows).u8(u8::from(writable));
        }
        Op::WriteAll => {
            let (fields, rows) = (r.fields()?, r.rows()?);
            with_backend(handle, |b| b.write_all(&fields, &rows))?;
        }
        Op::Update => {
            let (fields, old, new) = (r.fields()?, r.row()?, r.values()?);
            with_backend(handle, |b| b.update(&fields, &old, &new))?;
        }
        Op::Insert => {
            let (fields, new) = (r.fields()?, r.values()?);
            let (key, stored) = with_backend(handle, |b| b.insert_returning(&fields, &new))?;
            w.key(key);
            match stored {
                Some(v) => w.u8(1).values(&v),
                None => w.u8(0),
            };
        }
        Op::Delete => {
            let (fields, row) = (r.fields()?, r.row()?);
            with_backend(handle, |b| b.delete(&fields, &row))?;
        }
        Op::Close => {
            OPEN.with(|o| o.borrow_mut().1.remove(&handle));
        }
        Op::Execute => {
            let (engine, params, sql) = (r.str()?, r.params()?, r.str()?);
            w.u64(Native.execute(&engine, &params, &sql)? as u64);
        }
        Op::Release => {
            let (engine, key) = (r.str()?, r.str()?);
            Native.release(&engine, &key);
        }
        Op::Schema => {
            let (engine, params) = (r.str()?, r.params()?);
            w.schema(&Native.schema(&engine, &params)?);
        }
        Op::List => {
            let (engine, params, what) = (r.str()?, r.params()?, r.str()?);
            w.strs(&Native.list(&engine, &params, &what)?);
        }
        Op::Reconnected => {
            let (engine, key) = (r.str()?, r.str()?);
            w.u8(Native.reconnected(&engine, &key) as u8);
        }
        Op::RunJob => {
            let (job, engine, params, sql, query) =
                (r.u64()?, r.str()?, r.params()?, r.str()?, r.u8()? != 0);
            #[cfg(feature = "db-async")]
            match super::engine::native_run_job(job, &engine, &params, &sql, query)? {
                super::engine::JobOutput::Rows(fields, rows) => {
                    w.u8(0).fields(&fields).rows(&rows);
                }
                super::engine::JobOutput::Affected(n) => {
                    w.u8(1).u64(n as u64);
                }
            }
            #[cfg(not(feature = "db-async"))]
            {
                let _ = (job, engine, params, sql, query);
                return Err("the data package was built without db-async".into());
            }
        }
        Op::CancelJob => {
            let job = r.u64()?;
            #[cfg(feature = "db-async")]
            w.u8(super::engine::native_cancel_job(job) as u8);
            #[cfg(not(feature = "db-async"))]
            {
                let _ = job;
                return Err("the data package was built without db-async".into());
            }
        }
    }
    Ok(w.0)
}

/// `ccl_db_call` for [`data_engines_package!`](crate::data_engines_package):
/// [`serve`], panics caught, the answer handed over.
///
/// # Safety
/// `input` points at `len` bytes; `out` and `out_len` are writable.
pub unsafe fn call(
    op: u32,
    handle: u64,
    input: *const u8,
    len: usize,
    out: *mut *mut u8,
    out_len: *mut usize,
) -> u32 {
    let input = if input.is_null() || len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(input, len) }
    };
    let result = std::panic::catch_unwind(|| serve(op, handle, input)).unwrap_or_else(|p| {
        let why = p
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown".into());
        Err(format!("the data package panicked: {why}"))
    });
    let (code, data) = match result {
        Ok(d) => (0, d),
        Err(e) => (1, e.into_bytes()),
    };
    let data = data.into_boxed_slice();
    unsafe {
        *out_len = data.len();
        *out = Box::into_raw(data) as *mut u8;
    }
    code
}

/// `ccl_db_free`: an answer of [`call`] back.
///
/// # Safety
/// `p` and `len` are what [`call`] handed over, once.
pub unsafe fn free(p: *mut u8, len: usize) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, len)) });
    }
}

/// Makes a `cdylib` crate the data package: exports the engines of the
/// CCL it is built with (`features = ["db-all"]`) for Final Forge.
#[macro_export]
macro_rules! data_engines_package {
    () => {
        #[unsafe(no_mangle)]
        pub extern "C" fn ccl_db_abi() -> u32 {
            $crate::db::bridge::ABI
        }
        /// # Safety
        /// See `ccl::db::bridge::call`.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn ccl_db_call(
            op: u32,
            handle: u64,
            input: *const u8,
            len: usize,
            out: *mut *mut u8,
            out_len: *mut usize,
        ) -> u32 {
            unsafe { $crate::db::bridge::call(op, handle, input, len, out, out_len) }
        }
        /// # Safety
        /// See `ccl::db::bridge::free`.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn ccl_db_free(p: *mut u8, len: usize) {
            unsafe { $crate::db::bridge::free(p, len) }
        }
    };
}

// ---------------------------------------------------------------------------
// Final Forge's side
// ---------------------------------------------------------------------------

struct Inner {
    call: CallFn,
    free: FreeFn,
    names: Vec<String>,
    /// The loaded library, kept loaded while anything of it is in use.
    _keep: Box<dyn Any>,
}

/// Calls `call` (a data package's `ccl_db_call`), the answer freed with `free`.
fn raw_call(
    call: CallFn,
    free: FreeFn,
    op: Op,
    handle: u64,
    input: &[u8],
) -> Result<Vec<u8>, String> {
    let (mut out, mut len) = (std::ptr::null_mut(), 0usize);
    // SAFETY: the library's `ccl_db_call` / `ccl_db_free`, of interface `ABI`.
    unsafe {
        let code = call(
            op as u32,
            handle,
            input.as_ptr(),
            input.len(),
            &mut out,
            &mut len,
        );
        let data = if out.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(out, len).to_vec()
        };
        free(out, len);
        if code == 0 {
            Ok(data)
        } else {
            Err(String::from_utf8_lossy(&data).into_owned())
        }
    }
}

impl Inner {
    fn call(&self, op: Op, handle: u64, input: &[u8]) -> Result<Vec<u8>, String> {
        raw_call(self.call, self.free, op, handle, input)
    }
}

/// The data package's calls that any thread may make (a statement run on a
/// worker, and the cancel of it from the UI thread).  The package is loaded
/// for the life of the program.
#[derive(Clone, Copy)]
pub struct RemoteLink {
    call: CallFn,
    free: FreeFn,
}

impl RemoteLink {
    /// A link to this very program's own engines through the binary form (what a
    /// data package of this build would give): for tests of the bridge.
    #[cfg(test)]
    pub(crate) fn in_process() -> RemoteLink {
        unsafe extern "C" fn call_here(
            op: u32,
            handle: u64,
            input: *const u8,
            len: usize,
            out: *mut *mut u8,
            out_len: *mut usize,
        ) -> u32 {
            unsafe { call(op, handle, input, len, out, out_len) }
        }
        unsafe extern "C" fn free_here(p: *mut u8, len: usize) {
            unsafe { free(p, len) }
        }
        RemoteLink {
            call: call_here,
            free: free_here,
        }
    }

    /// Runs `sql` as job `job` on the calling thread's connection `params` name:
    /// the rows (`query`) or the rows changed.
    #[cfg(feature = "db-async")]
    pub fn run_job(
        &self,
        job: u64,
        engine: &str,
        params: &[(String, String)],
        sql: &str,
        query: bool,
    ) -> Result<super::engine::JobOutput, String> {
        let out = raw_call(
            self.call,
            self.free,
            Op::RunJob,
            0,
            &Writer::default()
                .u64(job)
                .str(engine)
                .params(params)
                .str(sql)
                .u8(u8::from(query))
                .0,
        )?;
        let mut r = Reader::new(&out);
        Ok(match r.u8()? {
            0 => {
                let (fields, rows) = (r.fields()?, r.rows()?);
                super::engine::JobOutput::Rows(fields, rows)
            }
            _ => super::engine::JobOutput::Affected(r.u64()? as usize),
        })
    }

    /// Whether the package can run jobs (it was built with `db-async`).
    pub fn supports_jobs(&self) -> bool {
        raw_call(
            self.call,
            self.free,
            Op::CancelJob,
            0,
            &Writer::default().u64(0).0,
        )
        .is_ok()
    }

    /// Cancels job `job` (whether the engine was told).
    pub fn cancel_job(&self, job: u64) -> bool {
        raw_call(
            self.call,
            self.free,
            Op::CancelJob,
            0,
            &Writer::default().u64(job).0,
        )
        .ok()
        .and_then(|o| Reader::new(&o).u8().ok())
        .is_some_and(|b| b != 0)
    }

    /// Closes connection `key` of the calling thread.
    pub fn release(&self, engine: &str, key: &str) {
        let _ = raw_call(
            self.call,
            self.free,
            Op::Release,
            0,
            &Writer::default().str(engine).str(key).0,
        );
    }
}

/// The engines of a loaded data package.
#[derive(Clone)]
pub struct Remote {
    inner: Rc<Inner>,
}

impl Remote {
    /// The engines behind `call` and `free`; `keep` (the library) stays
    /// alive as long as they are used.
    ///
    /// # Safety
    /// `call` and `free` are a data package's `ccl_db_call` and
    /// `ccl_db_free`, of interface [`ABI`], valid while `keep` lives.
    pub unsafe fn new(call: CallFn, free: FreeFn, keep: Box<dyn Any>) -> Result<Remote, String> {
        let mut inner = Inner {
            call,
            free,
            names: Vec::new(),
            _keep: keep,
        };
        inner.names = Reader::new(&inner.call(Op::Names, 0, &[])?).strs()?;
        Ok(Remote {
            inner: Rc::new(inner),
        })
    }
}

impl Engines for Remote {
    fn names(&self) -> Vec<String> {
        self.inner.names.clone()
    }
    fn open(&self, engine: &str, params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        let out = self
            .inner
            .call(Op::Open, 0, &Writer::default().str(engine).params(params).0)?;
        let mut r = Reader::new(&out);
        Ok(Box::new(RemoteBackend {
            inner: self.inner.clone(),
            handle: r.u64()?,
            writable: r.u8()? != 0,
            whole: r.u8()? != 0,
        }))
    }
    fn execute(
        &self,
        engine: &str,
        params: &[(String, String)],
        sql: &str,
    ) -> Result<usize, String> {
        let out = self.inner.call(
            Op::Execute,
            0,
            &Writer::default().str(engine).params(params).str(sql).0,
        )?;
        Ok(Reader::new(&out).u64()? as usize)
    }
    fn release(&self, engine: &str, key: &str) {
        let _ = self
            .inner
            .call(Op::Release, 0, &Writer::default().str(engine).str(key).0);
    }
    fn schema(&self, engine: &str, params: &[(String, String)]) -> Result<Schema, String> {
        let out = self.inner.call(
            Op::Schema,
            0,
            &Writer::default().str(engine).params(params).0,
        )?;
        Reader::new(&out).schema()
    }
    fn list(
        &self,
        engine: &str,
        params: &[(String, String)],
        what: &str,
    ) -> Result<Vec<String>, String> {
        let out = self.inner.call(
            Op::List,
            0,
            &Writer::default().str(engine).params(params).str(what).0,
        )?;
        Reader::new(&out).strs()
    }
    #[cfg(feature = "db-async")]
    fn job_link(&self) -> Option<RemoteLink> {
        Some(RemoteLink {
            call: self.inner.call,
            free: self.inner.free,
        })
    }
    fn reconnected(&self, engine: &str, key: &str) -> bool {
        self.inner
            .call(
                Op::Reconnected,
                0,
                &Writer::default().str(engine).str(key).0,
            )
            .ok()
            .and_then(|out| Reader::new(&out).u8().ok())
            .is_some_and(|b| b != 0)
    }
}

/// A storage open in the library.
struct RemoteBackend {
    inner: Rc<Inner>,
    handle: u64,
    writable: bool,
    whole: bool,
}

impl Drop for RemoteBackend {
    fn drop(&mut self) {
        let _ = self.inner.call(Op::Close, self.handle, &[]);
    }
}

impl Backend for RemoteBackend {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        let out = self.inner.call(Op::Load, self.handle, &[])?;
        let mut r = Reader::new(&out);
        let (fields, rows) = (r.fields()?, r.rows()?);
        self.writable = r.u8()? != 0;
        Ok((fields, rows))
    }
    fn writable(&self) -> bool {
        self.writable
    }
    fn whole_table(&self) -> bool {
        self.whole
    }
    fn write_all(&mut self, fields: &[Field], rows: &[Row]) -> Result<(), String> {
        self.inner
            .call(
                Op::WriteAll,
                self.handle,
                &Writer::default().fields(fields).rows(rows).0,
            )
            .map(drop)
    }
    fn update(&mut self, fields: &[Field], old: &Row, new: &[FieldValue]) -> Result<(), String> {
        self.inner
            .call(
                Op::Update,
                self.handle,
                &Writer::default().fields(fields).row(old).values(new).0,
            )
            .map(drop)
    }
    fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
        self.insert_returning(fields, new).map(|(k, _)| k)
    }
    fn insert_returning(
        &mut self,
        fields: &[Field],
        new: &[FieldValue],
    ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
        let out = self.inner.call(
            Op::Insert,
            self.handle,
            &Writer::default().fields(fields).values(new).0,
        )?;
        let mut r = Reader::new(&out);
        let key = r.key()?;
        let stored = if r.u8()? != 0 {
            Some(r.values()?)
        } else {
            None
        };
        Ok((key, stored))
    }
    fn delete(&mut self, fields: &[Field], row: &Row) -> Result<(), String> {
        self.inner
            .call(
                Op::Delete,
                self.handle,
                &Writer::default().fields(fields).row(row).0,
            )
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive_the_binary_form() {
        let fields = vec![
            Field::new("id", FieldKind::Integer),
            Field::new("name", FieldKind::Text),
            Field::new("ok", FieldKind::Boolean),
            Field::new("x", FieldKind::Float),
            Field::new("b", FieldKind::Blob),
        ];
        let rows = vec![
            Row {
                key: Some(7),
                values: vec![
                    FieldValue::Integer(-3),
                    FieldValue::Text("tab\there é".into()),
                    FieldValue::Boolean(true),
                    FieldValue::Float(1.5),
                    FieldValue::Blob(vec![0, 255]),
                ],
            },
            Row {
                key: None,
                values: vec![FieldValue::Null; 5],
            },
        ];
        let params = vec![("kind".to_string(), "table".to_string())];
        let mut w = Writer::default();
        w.fields(&fields).rows(&rows).params(&params).str("end");
        let data = w.0;
        let mut r = Reader::new(&data);
        assert_eq!(r.fields().unwrap(), fields);
        assert_eq!(r.rows().unwrap(), rows);
        assert_eq!(r.params().unwrap(), params);
        assert_eq!(r.str().unwrap(), "end");
        assert!(r.u8().is_err(), "nothing is left");
        // A count larger than the data is refused, not allocated.
        assert!(
            Reader::new(&Writer::default().u64(u64::MAX).0)
                .strs()
                .is_err()
        );
    }

    #[test]
    fn schemas_survive_the_binary_form() {
        let s = Schema {
            tables: vec![TableInfo {
                schema: "public".into(),
                name: "orders".into(),
                kind: TableKind::Table,
                columns: vec![ColumnInfo {
                    name: "id".into(),
                    data_type: "integer".into(),
                    kind: FieldKind::Integer,
                    nullable: false,
                    default: Some("nextval('s')".into()),
                    auto_increment: true,
                }],
                primary_key: vec!["id".into()],
                foreign_keys: vec![ForeignKey {
                    name: "fk".into(),
                    columns: vec!["c".into()],
                    ref_schema: "public".into(),
                    ref_table: "customers".into(),
                    ref_columns: vec!["id".into()],
                    on_update: "NO ACTION".into(),
                    on_delete: "CASCADE".into(),
                }],
                indexes: vec![IndexInfo {
                    name: "orders_pkey".into(),
                    columns: vec!["id".into()],
                    unique: true,
                    primary: true,
                }],
            }],
        };
        let data = Writer::default().schema(&s).0.clone();
        assert_eq!(Reader::new(&data).schema().unwrap(), s);
    }
}
