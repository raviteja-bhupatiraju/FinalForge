//! `FetchOptions` (feature `db-fetch`): FireDAC's way of reading records as
//! they are needed, not all when the dataset opens.
//!
//! * `Mode`: `fmAll` (the default: every record is read on open, as a
//!   program without `db-fetch` always does), `fmOnDemand` (a rowset at a
//!   time, when the cursor reaches the end of what is read) and
//!   `fmManual` (the first rowset on open; more only through
//!   [`DataSetCore::fetch`] and [`DataSetCore::fetch_all`]).
//! * `RowsetSize`: the records a fetch reads (FireDAC's default, 50).
//! * `Unidirectional`: a forward-only cursor.  It streams like
//!   `fmOnDemand`, drops the records it has passed (the memory stays one
//!   rowset), cannot go back, and is read-only.
//! * `Items`: `fiBlobs` (BLOB columns come with the records; without it
//!   they read as `NULL` until [`DataSetCore::fetch_blob`] fetches one,
//!   where the storage can: SQLite and DuckDB tables), `fiDetails` (a
//!   detail dataset reads everything to follow its master), `fiMeta`
//!   (kept for FireDAC's sake: the fields are always read).
//!
//! `RecordCount` counts the records read so far; `FetchAll` reads the
//! rest.  Moving to the last record (`Last`, `MoveTo`, `MoveBy` past the
//! end), `Locate`, `IndexFieldNames`, a master's detail, cached updates,
//! inserting and deleting read what they need first.  `Eof` stays false
//! while more records may follow.
//!
//! # Storages
//!
//! A [`Backend`] takes part by implementing [`Backend::open_cursor`]: a
//! [`Cursor`] that reads the next records.  [`page_cursor`] makes one
//! from a function that reads a window (the SQLite and DuckDB tables read
//! by `rowid` from the last one seen, the others with `LIMIT` and
//! `OFFSET`).  A storage without a cursor (ODBC, files, memory) reads
//! everything on open whatever the mode.

use std::collections::VecDeque;

use super::*;

crate::ccl_enum! {
    /// `TFDFetchMode`: when records are read.
    #[derive(Default)]
    pub enum FetchMode {
        /// Every record when the dataset opens.
        #[default]
        All => "fmAll",
        /// A rowset at a time, as the cursor reaches the end of those read.
        OnDemand => "fmOnDemand",
        /// The first rowset on open, the rest when the program asks.
        Manual => "fmManual",
    }
}

crate::ccl_enum! {
    /// `TFDFetchItem`: what a fetch reads.
    pub enum FetchItem {
        /// BLOB columns with the records.
        Blobs => "fiBlobs",
        /// A detail dataset reads all its records to follow its master.
        Details => "fiDetails",
        /// The fields' metadata (always read; kept for FireDAC's sake).
        Meta => "fiMeta",
    }
}
/// `FetchOptions.Items`.
pub type FetchItems = crate::types::EnumSet<FetchItem>;

/// `FetchOptions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchOptions {
    pub mode: FetchMode,
    /// `RowsetSize`: the records one fetch reads.
    pub rowset_size: i32,
    pub unidirectional: bool,
    pub items: FetchItems,
}

impl Default for FetchOptions {
    fn default() -> Self {
        FetchOptions {
            mode: FetchMode::All,
            rowset_size: 50,
            unidirectional: false,
            items: FetchItems::of(&[FetchItem::Blobs, FetchItem::Details]),
        }
    }
}

crate::published! {
    impl FetchOptions {
        Mode: Ident (mode);
        RowsetSize: Int (rowset_size);
        Unidirectional: Bool (unidirectional);
        Items: Set (items);
    }
}

/// What a storage is asked for when it opens a cursor.
#[derive(Clone, Copy, Debug)]
pub struct FetchSpec {
    /// The records of the first fetch (the rowset).
    pub size: usize,
    /// BLOB columns with the records (else `NULL` where the storage can
    /// leave them out).
    pub blobs: bool,
}

/// What [`Backend::open_cursor`](super::Backend::open_cursor) opens: the fields and the cursor.
pub type OpenedCursor = (Vec<Field>, Box<dyn Cursor>);
/// Fields and a rowset of records.
type FirstRowset = (Vec<Field>, Vec<Row>);

/// A storage's reading position: the records after the last read.
pub trait Cursor {
    /// The next records, at most `n`; fewer (or none) at the end.
    fn fetch(&mut self, n: usize) -> Result<Vec<Row>, String>;
    /// Whether there is nothing more to read.
    fn done(&self) -> bool;
}

/// Where the next window of a [`page_cursor`] starts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Position {
    /// Records read so far.
    pub offset: usize,
    /// The key of the last one (a storage that reads by `rowid` goes on
    /// after it).
    pub after_key: Option<i64>,
}

type PageFn = dyn FnMut(usize, &Position) -> Result<(Vec<Field>, Vec<Row>), String>;

/// A [`Cursor`] over a function that reads a window of `n` records at a
/// [`Position`].
pub struct PageCursor {
    page: Box<PageFn>,
    pos: Position,
    size: usize,
    pending: VecDeque<Row>,
    done: bool,
}

impl PageCursor {
    /// `first` came from a window of `size + 1` records: the one more says
    /// whether the cursor is at its end, so `Eof` is true on the last
    /// record, not one `Next` later.
    fn new(size: usize, first: Vec<Row>, page: Box<PageFn>) -> PageCursor {
        let pos = Position {
            offset: first.len(),
            after_key: first.last().and_then(|r| r.key),
        };
        let done = first.len() < size + 1;
        PageCursor {
            page,
            pos,
            size,
            pending: first.into(),
            done,
        }
    }
}

impl Cursor for PageCursor {
    fn fetch(&mut self, n: usize) -> Result<Vec<Row>, String> {
        while self.pending.len() < n && !self.done {
            // One more than wanted: it stays for the next fetch, and tells
            // whether anything follows.
            let want = (n - self.pending.len()).max(self.size) + 1;
            let (_, rows) = (self.page)(want, &self.pos)?;
            self.done = rows.len() < want;
            self.pos.offset += rows.len();
            if let Some(k) = rows.last().and_then(|r| r.key) {
                self.pos.after_key = Some(k);
            }
            self.pending.extend(rows);
        }
        let take = n.min(self.pending.len());
        Ok(self.pending.drain(..take).collect())
    }
    fn done(&self) -> bool {
        self.done && self.pending.is_empty()
    }
}

/// The fields and a [`Cursor`] that reads `page(n, position)` windows (one
/// record more than a fetch wants, to know where the end is); the first
/// window is read now, for its fields.
pub fn page_cursor(
    size: usize,
    mut page: impl FnMut(usize, &Position) -> Result<(Vec<Field>, Vec<Row>), String> + 'static,
) -> Result<OpenedCursor, String> {
    let (fields, rows) = page(size + 1, &Position::default())?;
    Ok((
        fields,
        Box::new(PageCursor::new(size, rows, Box::new(page))),
    ))
}

/// What a dataset keeps of its fetching.
#[derive(Default)]
pub(crate) struct FetchState {
    pub options: FetchOptions,
    /// The storage's reading position, while records may remain.
    cursor: Option<Box<dyn Cursor>>,
    /// Told after each fetch: the records read so far, and whether that
    /// was all.
    on_progress: Option<Box<dyn FnMut(usize, bool)>>,
}

impl DataSetCore {
    /// `FetchOptions`.
    pub fn fetch_options(&self) -> &FetchOptions {
        &self.fetch.options
    }

    /// Sets `FetchOptions` (taken when the dataset opens).
    pub fn set_fetch_options(&mut self, o: FetchOptions) {
        self.fetch.options = o;
    }

    /// Calls `f(records_read, all_read)` after every fetch.
    pub fn set_on_fetch_progress(&mut self, f: Option<Box<dyn FnMut(usize, bool)>>) {
        self.fetch.on_progress = f;
    }

    /// Whether records remain to be read (`Eof` is false meanwhile).
    pub fn more_to_fetch(&self) -> bool {
        self.fetch.cursor.is_some()
    }

    /// Whether the dataset is forward-only.
    pub(super) fn unidirectional(&self) -> bool {
        self.fetch.options.unidirectional
    }

    fn rowset(&self) -> usize {
        self.fetch.options.rowset_size.max(1) as usize
    }

    /// Opens a cursor on `backend` when the mode asks for one and the
    /// storage has one: the fields and the first rowset.  `None`: read
    /// everything with `load`.
    pub(super) fn fetch_open(
        &mut self,
        backend: &mut dyn Backend,
    ) -> Result<Option<FirstRowset>, String> {
        self.fetch.cursor = None;
        let o = &self.fetch.options;
        if o.mode == FetchMode::All && !o.unidirectional {
            return Ok(None);
        }
        let size = self.rowset();
        let spec = FetchSpec {
            size,
            blobs: o.items.contains(FetchItem::Blobs),
        };
        let Some((fields, mut cursor)) = backend.open_cursor(&spec)? else {
            return Ok(None);
        };
        let rows = cursor.fetch(size)?;
        if !cursor.done() {
            self.fetch.cursor = Some(cursor);
        }
        Ok(Some((fields, rows)))
    }

    /// Forgets the cursor (the dataset closes).
    pub(super) fn fetch_close(&mut self) {
        self.fetch.cursor = None;
    }

    /// Reads up to `n` more records into the dataset; how many came.
    fn fetch_more(&mut self, n: usize) -> Result<usize, String> {
        let Some(c) = self.fetch.cursor.as_mut() else {
            return Ok(0);
        };
        let rows = c.fetch(n)?;
        if c.done() || rows.is_empty() {
            self.fetch.cursor = None;
        }
        let got = rows.len();
        let from = self.rows.len();
        for mut r in rows {
            r.values.resize(self.fields.len(), FieldValue::Null);
            let id = self.new_id();
            self.ids.push(id);
            self.rows.push(r);
        }
        if got > 0 {
            // Calculated and lookup fields of the new records.
            self.calc_dirty = self.fields.len() > self.stored;
            self.extend_view(from);
        }
        let (read, all) = (self.rows.len(), self.fetch.cursor.is_none());
        if let Some(f) = self.fetch.on_progress.as_mut() {
            f(read, all);
        }
        Ok(got)
    }

    /// The records from `from` on that pass the filter and the master are
    /// shown too.
    fn extend_view(&mut self, from: usize) {
        for i in from..self.rows.len() {
            if self.passes(i) {
                self.view.push(i);
            }
        }
        self.view_dirty = true;
        self.bump();
    }

    /// `Fetch` (FireDAC's `FetchNext`): reads up to a rowset more
    /// records; how many came (0: there are no more).
    pub fn fetch(&mut self) -> Result<usize, String> {
        let n = self.rowset();
        self.fetch_more(n)
    }

    /// `FetchAll`: reads the rest of the records; how many came.
    pub fn fetch_all(&mut self) -> Result<usize, String> {
        let (size, mut total) = (self.rowset(), 0);
        while self.fetch.cursor.is_some() {
            total += self.fetch_more(size)?;
        }
        Ok(total)
    }

    /// Reads until the view has more than `n` records (or the storage has
    /// no more).
    fn fetch_to(&mut self, n: usize) -> Result<(), String> {
        let size = self.rowset();
        while self.view.len() <= n && self.fetch.cursor.is_some() {
            self.fetch_more(size)?;
        }
        Ok(())
    }

    /// Unidirectional: the records before the current one are forgotten.
    fn drop_consumed(&mut self) {
        let Some(cur) = self.current_index().filter(|c| *c > 0) else {
            return;
        };
        let gone = self.view.iter().filter(|&&i| i < cur).count();
        self.rows.drain(..cur);
        self.ids.drain(..cur);
        self.view = self
            .view
            .iter()
            .filter(|&&i| i >= cur)
            .map(|&i| i - cur)
            .collect();
        self.rec_no = self.rec_no.saturating_sub(gone);
        self.version += 1;
    }

    /// What reading needs before `op` (called by `apply`): more records
    /// when the cursor moves to or past the end of those read.
    pub(super) fn fetch_for_op(&mut self, op: DataOp) -> Result<(), String> {
        if self.fetch.options.unidirectional {
            let back = match op {
                DataOp::First => self.rec_no > 0,
                DataOp::Prior => true,
                DataOp::MoveTo(n) => n < self.rec_no,
                DataOp::MoveBy(d) => d < 0,
                _ => false,
            };
            if back {
                return Err(
                    "the dataset is unidirectional: its records cannot be visited again".into(),
                );
            }
        }
        if self.fetch.options.mode != FetchMode::OnDemand && !self.fetch.options.unidirectional
            || self.fetch.cursor.is_none()
        {
            return Ok(());
        }
        let size = self.rowset();
        let uni = self.fetch.options.unidirectional;
        match op {
            DataOp::Next if self.rec_no + 1 >= self.view.len() => {
                if uni {
                    self.drop_consumed();
                }
                self.fetch_to(self.rec_no + 1)
            }
            DataOp::MoveTo(n) => self.fetch_to(n),
            DataOp::MoveBy(d) if d > 0 => {
                self.fetch_to(self.rec_no.saturating_add(d.unsigned_abs()))
            }
            DataOp::Last if uni => {
                // Streams to the end, keeping one rowset.
                while self.fetch.cursor.is_some() {
                    self.fetch_more(size)?;
                    self.rec_no = self.view.len().saturating_sub(1);
                    self.drop_consumed();
                }
                Ok(())
            }
            DataOp::Last => self.fetch_all().map(drop),
            _ => Ok(()),
        }
    }

    /// What building the view needs: every record to sort (or follow a
    /// master with `fiDetails`), else a record that passes the filter.
    pub(super) fn fetch_for_view(&mut self) {
        if self.fetch.cursor.is_none() {
            return;
        }
        let master = self.master.is_some() || self.master_none;
        let r = if !self.index_field_names.trim().is_empty()
            || (master && self.fetch.options.items.contains(FetchItem::Details))
        {
            self.fetch_all().map(drop)
        } else {
            let size = self.rowset();
            let mut r = Ok(());
            while self.fetch.cursor.is_some() && !(0..self.rows.len()).any(|i| self.passes(i)) {
                if let Err(e) = self.fetch_more(size) {
                    r = Err(e);
                    break;
                }
            }
            r
        };
        if let Err(e) = r {
            self.last_error = Some(e);
        }
    }

    /// Reads the rest before something that needs every record (cached
    /// changes, inserting, deleting).
    pub(super) fn fetch_everything(&mut self) {
        if let Err(e) = self.fetch_all() {
            self.last_error = Some(e);
        }
    }

    /// The view position of the first record that matches (`Locate`),
    /// reading more records until one does.
    pub fn locate_fetching(
        &mut self,
        key_fields: &str,
        values: &[FieldValue],
        options: LocateOptions,
    ) -> Result<Option<usize>, String> {
        loop {
            if let Some(at) = self.locate_index(key_fields, values, options) {
                return Ok(Some(at));
            }
            if self.fetch.cursor.is_none() {
                return Ok(None);
            }
            let size = self.rowset();
            self.fetch_more(size)?;
        }
    }

    /// `FetchBlob`: BLOB field `field` of the current record, read when it
    /// was left out (`Items` without `fiBlobs`) and kept in the record.
    pub fn fetch_blob(&mut self, field: &str) -> Result<FieldValue, String> {
        let f = self
            .field_index(field)
            .ok_or_else(|| format!("no field {field}"))?;
        if f >= self.stored {
            return Err(format!("{field} is not a stored field"));
        }
        let i = self.current_index().ok_or("there is no record")?;
        if !self.rows[i].values[f].is_null() {
            return Ok(self.rows[i].values[f].clone());
        }
        let row = self.rows[i].clone();
        let backend = self
            .backend
            .as_deref_mut()
            .ok_or("the dataset is not open")?;
        let v = backend.fetch_blob(&self.fields[..self.stored], &row, f)?;
        self.rows[i].values[f] = v.clone();
        self.bump();
        Ok(v)
    }
}

/// `Locate`'s position: reads more records while none matches.
pub(super) fn locate_position(
    app: &mut App,
    id: ComponentId,
    key_fields: &str,
    values: &[FieldValue],
    options: LocateOptions,
) -> Option<usize> {
    with_data_set(app, id, |_, ds| {
        ds.core_mut().locate_fetching(key_fields, values, options)
    })
    .ok()
    .flatten()
}

/// Reads the rest of dataset `id` (a lookup source: every key must be
/// there).
pub(super) fn fetch_all_of(app: &mut App, id: ComponentId) {
    if data_set(app, id).is_some_and(DataSetCore::more_to_fetch) {
        let _ = with_data_set(app, id, |_, ds| ds.core_mut().fetch_all().map(drop));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cursor over 0..total keyed rows, one window at a time.
    fn numbers(total: usize, windows: std::rc::Rc<std::cell::Cell<usize>>) -> Box<PageFn> {
        Box::new(move |n, pos| {
            windows.set(windows.get() + 1);
            let rows: Vec<Row> = (pos.offset..(pos.offset + n).min(total))
                .map(|i| Row {
                    key: Some(i as i64 + 1),
                    values: vec![FieldValue::Integer(i as i64)],
                })
                .collect();
            Ok((vec![Field::new("n", FieldKind::Integer)], rows))
        })
    }

    #[test]
    fn a_page_cursor_reads_windows_as_asked() {
        let windows = std::rc::Rc::new(std::cell::Cell::new(0));
        let (fields, mut c) = page_cursor(10, numbers(25, windows.clone())).unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(windows.get(), 1, "the first window comes with the fields");
        let first = c.fetch(10).unwrap();
        assert_eq!(
            (first.len(), first[0].key, first[9].key, c.done()),
            (10, Some(1), Some(10), false)
        );
        assert_eq!(windows.get(), 1, "the first rowset was read already");
        assert_eq!(c.fetch(10).unwrap().len(), 10);
        assert_eq!(windows.get(), 2);
        // The last rowset is short: the cursor knows it is done.
        let rest = c.fetch(10).unwrap();
        assert_eq!((rest.len(), c.done()), (5, true));
        assert!(c.fetch(10).unwrap().is_empty());
        // A table of exactly a rowset: the extra record said there is no more.
        let (_, mut c) =
            page_cursor(10, numbers(10, std::rc::Rc::new(std::cell::Cell::new(0)))).unwrap();
        assert_eq!(c.fetch(10).unwrap().len(), 10);
        assert!(c.done(), "no record follows the last rowset");
        // A small ask reads a whole rowset and hands it out in pieces.
        let windows = std::rc::Rc::new(std::cell::Cell::new(0));
        let (_, mut c) = page_cursor(10, numbers(25, windows.clone())).unwrap();
        assert_eq!(c.fetch(3).unwrap().len(), 3);
        assert_eq!(c.fetch(3).unwrap().len(), 3);
        assert_eq!(windows.get(), 1);
        assert_eq!(c.fetch(100).unwrap().len(), 19);
        assert!(c.done());
    }

    #[test]
    fn options_default_to_firedacs() {
        let o = FetchOptions::default();
        assert_eq!(
            (o.mode, o.rowset_size, o.unidirectional),
            (FetchMode::All, 50, false)
        );
        assert!(
            o.items.contains(FetchItem::Blobs)
                && o.items.contains(FetchItem::Details)
                && !o.items.contains(FetchItem::Meta)
        );
    }
}
