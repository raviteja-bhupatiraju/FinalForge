//! Cached updates and update options, FireDAC's model.
//!
//! With `CachedUpdates` a dataset keeps its changes until `ApplyUpdates`.
//! Each record has an [`UpdateStatus`] (`UpdateStatus`, `FilterChanges`
//! shows only some kinds), the last change can be undone
//! (`UndoLastChange`), a record put back as it was (`RevertRecord`), and
//! `CancelUpdates` drops them all.
//!
//! `ApplyUpdates` writes the changes in one unit of work of the storage
//! (a savepoint or a transaction, [`Backend::begin_batch`]): deletes,
//! then changed records, then new ones.  Each record fires
//! `OnUpdateRecord` (a handler can write it itself), a failure fires
//! `OnUpdateError` (retry, skip, fail or abort).  More failures than
//! `MaxErrors` (`-1`: no limit, `0`: the first one) roll the whole unit
//! back and keep every change pending; otherwise what was written is no
//! longer pending, the failed records stay so (with their error,
//! `RowError`), and a later `ApplyUpdates` writes only those: applying is
//! resumable.  `Reconcile` asks `OnReconcileError` about each failed
//! record; `CommitUpdates` forgets the changes as written.
//!
//! [`UpdateOptions`] say how records are written back (`UpdateMode`,
//! `KeyFields`, `RefreshMode`, `UpdateTableName`, `CheckReadOnly`); the
//! SQL storages read them (see [`super::writer`]).

use std::collections::{HashMap, HashSet};

use super::*;

crate::ccl_enum! {
    /// `TUpdateStatus`: what was done to a record since it was loaded (or
    /// since the changes were last applied).
    pub enum UpdateStatus {
        Unmodified => "usUnmodified",
        Modified => "usModified",
        Inserted => "usInserted",
        Deleted => "usDeleted",
    }
}

crate::ccl_enum! {
    /// `TFDUpdateRecordType`: a kind of record for `FilterChanges`.
    pub enum UpdateRecordType {
        Modified => "rtModified",
        Inserted => "rtInserted",
        Deleted => "rtDeleted",
        Unmodified => "rtUnmodified",
    }
}
/// `FilterChanges`.
pub type UpdateRecordTypes = crate::types::EnumSet<UpdateRecordType>;

/// FireDAC's default `FilterChanges`: every record shown.
pub fn default_filter_changes() -> UpdateRecordTypes {
    UpdateRecordTypes::of(&[
        UpdateRecordType::Modified,
        UpdateRecordType::Inserted,
        UpdateRecordType::Unmodified,
    ])
}

crate::ccl_enum! {
    /// `TUpdateMode`: which columns identify the record an `UPDATE` or
    /// `DELETE` writes (`upWhereChanged` and `upWhereAll` also find that
    /// nobody changed it meanwhile: optimistic locking).
    #[derive(Default)]
    pub enum UpdateMode {
        #[default]
        WhereKeyOnly => "upWhereKeyOnly",
        WhereChanged => "upWhereChanged",
        WhereAll => "upWhereAll",
    }
}

crate::ccl_enum! {
    /// `TFDRefreshMode`: when a written record is read back.
    #[derive(Default)]
    pub enum RefreshMode {
        /// Never (`Refresh` reads everything again).
        Manual => "rmManual",
        /// What the database fills in on insert (keys, defaults), when the
        /// storage returns it.
        #[default]
        OnDemand => "rmOnDemand",
        /// The whole record after every insert and update.
        All => "rmAll",
    }
}

crate::ccl_enum! {
    /// `TFDUpdateRequest`: what writing a record does.
    pub enum UpdateKind {
        Modify => "ukModify",
        Insert => "ukInsert",
        Delete => "ukDelete",
    }
}

crate::ccl_enum! {
    /// `TFDErrorAction` / `TUpdateAction`: what follows a record's
    /// `OnUpdateRecord` or failure.
    pub enum UpdateAction {
        /// `OnUpdateRecord`: the dataset writes it as usual.
        Default => "uaDefault",
        /// It is written (the handler did it): no longer pending.
        Applied => "uaApplied",
        /// Left as it is: still pending, not an error.
        Skip => "uaSkip",
        /// Tried again.
        Retry => "uaRetry",
        /// Counted as an error (against `MaxErrors`).
        Fail => "uaFail",
        /// The whole `ApplyUpdates` stops and is rolled back.
        Abort => "uaAbort",
    }
}

crate::ccl_enum! {
    /// `TFDDAptReconcileAction`: what `Reconcile` does with a record that
    /// failed to apply.
    pub enum ReconcileAction {
        /// Kept pending, error and all.
        Skip => "raSkip",
        /// `Reconcile` stops here.
        Abort => "raAbort",
        /// The error is forgotten; the change stays pending.
        Merge => "raMerge",
        /// The (corrected) record is applied again now.
        Correct => "raCorrect",
        /// The record goes back as it was before the change.
        Cancel => "raCancel",
        /// Like `Cancel` (the record as it was).
        Refresh => "raRefresh",
    }
}

/// `UpdateOptions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOptions {
    pub update_mode: UpdateMode,
    /// `KeyFields`: the fields that identify a record (`id;line`); empty:
    /// the persistent fields with `pfInKey`, else the table's primary key.
    pub key_fields: String,
    pub refresh_mode: RefreshMode,
    /// `UpdateTableName`: the table a query's records are written to (a
    /// query with one is no longer read-only).
    pub update_table_name: String,
    /// `CheckReadOnly`: a read-only field cannot be set.
    pub check_read_only: bool,
    /// `CountUpdatedRecords`: an `UPDATE` or `DELETE` must change exactly
    /// one record (else someone changed it meanwhile).
    pub count_updated_records: bool,
}

impl Default for UpdateOptions {
    fn default() -> Self {
        UpdateOptions {
            update_mode: UpdateMode::WhereKeyOnly,
            key_fields: String::new(),
            refresh_mode: RefreshMode::OnDemand,
            update_table_name: String::new(),
            check_read_only: true,
            count_updated_records: true,
        }
    }
}

impl UpdateOptions {
    /// Whether the storage's own writing does: nothing asks for generated
    /// SQL.
    pub fn is_default(&self) -> bool {
        self.update_mode == UpdateMode::WhereKeyOnly
            && self.key_fields.trim().is_empty()
            && self.update_table_name.trim().is_empty()
            && self.refresh_mode != RefreshMode::All
    }
}

/// `OnUpdateRecord`: the dataset is on the record (inserted and changed
/// ones; a deleted one's values are `values`).  Set `action` to
/// `uaApplied` after writing it yourself, `uaSkip` to leave it pending,
/// `uaFail` or `uaAbort`; `uaDefault` writes it as usual.
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateRecordArgs {
    pub kind: UpdateKind,
    /// The record's stored fields: `(name, value)`; for a delete, as it
    /// was.
    pub values: Vec<(String, FieldValue)>,
    pub action: UpdateAction,
}

/// `OnUpdateError`: writing a record failed.  `uaRetry` tries again (after
/// correcting the record), `uaSkip` leaves it pending without counting
/// it, `uaApplied` takes it as written, `uaAbort` rolls the whole apply
/// back; `uaFail` (the default) counts it against `MaxErrors`.
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateErrorArgs {
    pub message: String,
    pub kind: UpdateKind,
    pub action: UpdateAction,
}

/// `OnReconcileError`: a record that failed to apply, at `Reconcile`.
#[derive(Clone, Debug, PartialEq)]
pub struct ReconcileErrorArgs {
    pub message: String,
    pub kind: UpdateKind,
    pub action: ReconcileAction,
}

/// One cached change, for `UndoLastChange`.
#[derive(Clone, Debug)]
pub(crate) enum UndoEntry {
    /// Record `id` had `before` (all fields).
    Edit { id: u64, before: Vec<FieldValue> },
    /// Record `id` was added.
    Insert { id: u64 },
    /// Record `id` (`row`) was removed from position `at` of the records.
    Delete { id: u64, row: Row, at: usize },
}

/// A pending change, as `ApplyUpdates` writes it.
#[derive(Clone, Debug)]
pub(crate) struct Planned {
    pub kind: UpdateKind,
    pub id: u64,
    /// The record before the change (deletes and changes).
    pub old: Option<Row>,
}

impl DataSetCore {
    // ---- options -------------------------------------------------------------

    /// `UpdateOptions`.
    pub fn update_options(&self) -> &UpdateOptions {
        &self.update_options
    }
    pub fn update_options_mut(&mut self) -> &mut UpdateOptions {
        &mut self.update_options
    }

    /// `FilterChanges`.
    pub fn filter_changes(&self) -> UpdateRecordTypes {
        self.filter_changes.unwrap_or_else(default_filter_changes)
    }
    pub fn set_filter_changes(&mut self, v: UpdateRecordTypes) {
        self.filter_changes = (v != default_filter_changes()).then_some(v);
        self.rebuild_view();
    }

    // ---- the change log ------------------------------------------------------

    pub(crate) fn log_change(&mut self, e: UndoEntry) {
        if self.cached_updates {
            self.undo_log.push(e);
        }
    }

    fn originals(&self) -> Option<HashMap<u64, &Row>> {
        self.original
            .as_ref()
            .map(|o| o.iter().map(|(id, r)| (*id, r)).collect())
    }

    fn status_with(&self, k: usize, originals: &Option<HashMap<u64, &Row>>) -> UpdateStatus {
        let Some(o) = originals else {
            return UpdateStatus::Unmodified;
        };
        match o.get(&self.ids[k]) {
            None => UpdateStatus::Inserted,
            Some(old)
                if old.values[..]
                    != self.rows[k].values[..self.stored.min(self.rows[k].values.len())] =>
            {
                UpdateStatus::Modified
            }
            Some(_) => UpdateStatus::Unmodified,
        }
    }

    /// Each stored record's status (indices into the records), when
    /// `FilterChanges` is not the default (for the view).
    pub(crate) fn change_filter(&self) -> Option<Vec<bool>> {
        let wanted = self.filter_changes?;
        let originals = self.originals();
        Some(
            (0..self.rows.len())
                .map(|k| {
                    let t = match self.status_with(k, &originals) {
                        UpdateStatus::Modified => UpdateRecordType::Modified,
                        UpdateStatus::Inserted => UpdateRecordType::Inserted,
                        _ => UpdateRecordType::Unmodified,
                    };
                    wanted.contains(t)
                })
                .collect(),
        )
    }

    /// `UpdateStatus` of the current record.
    pub fn update_status(&self) -> UpdateStatus {
        match self.current_index() {
            Some(k) => self.status_with(k, &self.originals()),
            None => UpdateStatus::Unmodified,
        }
    }

    /// The records deleted since the changes were last applied (as they
    /// were), which no view shows.
    pub fn deleted_records(&self) -> Vec<Row> {
        let Some(o) = &self.original else {
            return Vec::new();
        };
        let live: HashSet<u64> = self.ids.iter().copied().collect();
        o.iter()
            .filter(|(id, _)| !live.contains(id))
            .map(|(_, r)| r.clone())
            .collect()
    }

    /// `ChangeCount`: the records inserted, changed or deleted and not
    /// applied yet.
    pub fn change_count(&self) -> usize {
        self.planned_changes().len()
    }

    /// `RowError`: why the current record failed to apply (`None`: it
    /// did not, or it was not tried).
    pub fn row_error(&self) -> Option<&str> {
        let id = self.ids.get(self.current_index()?)?;
        self.row_errors.get(id).map(String::as_str)
    }

    /// The pending changes in the order they are written: deletes,
    /// changed records, then new ones.
    pub(crate) fn planned_changes(&self) -> Vec<Planned> {
        let Some(original) = &self.original else {
            return Vec::new();
        };
        let stored = self.stored;
        // Hashed: a scan of the records per original one is quadratic, and
        // this runs for `ChangeCount` and after every change.
        let live: HashSet<u64> = self.ids.iter().copied().collect();
        let mut out: Vec<Planned> = original
            .iter()
            .filter(|(id, _)| !live.contains(id))
            .map(|(id, r)| Planned {
                kind: UpdateKind::Delete,
                id: *id,
                old: Some(r.clone()),
            })
            .collect();
        let map: HashMap<u64, &Row> = original.iter().map(|(id, r)| (*id, r)).collect();
        let mut inserts = Vec::new();
        for (k, id) in self.ids.iter().enumerate() {
            match map.get(id) {
                None => inserts.push(Planned {
                    kind: UpdateKind::Insert,
                    id: *id,
                    old: None,
                }),
                Some(old)
                    if old.values[..]
                        != self.rows[k].values[..stored.min(self.rows[k].values.len())] =>
                {
                    out.push(Planned {
                        kind: UpdateKind::Modify,
                        id: *id,
                        old: Some((*old).clone()),
                    })
                }
                _ => {}
            }
        }
        out.extend(inserts);
        out
    }

    /// `UndoLastChange`: the last cached change undone; `false` when there
    /// was none.
    pub fn undo_last_change(&mut self) -> bool {
        if self.modified() {
            self.state = DataSetState::Browse;
            self.buffer.clear();
        }
        let Some(e) = self.undo_log.pop() else {
            return false;
        };
        match e {
            UndoEntry::Edit { id, before } => {
                if let Some(k) = self.ids.iter().position(|x| *x == id) {
                    self.rows[k].values = before;
                }
            }
            UndoEntry::Insert { id } => {
                if let Some(k) = self.ids.iter().position(|x| *x == id) {
                    self.rows.remove(k);
                    self.ids.remove(k);
                }
            }
            UndoEntry::Delete { id, row, at } => {
                let at = at.min(self.rows.len());
                self.rows.insert(at, row);
                self.ids.insert(at, id);
            }
        }
        self.after_change_log();
        true
    }

    /// `RevertRecord`: the current record as it was before its changes
    /// (a new record goes).
    pub fn revert_record(&mut self) -> Result<(), String> {
        if self.modified() {
            self.state = DataSetState::Browse;
            self.buffer.clear();
        }
        let k = self.current_index().ok_or("there is no record to revert")?;
        let id = self.ids[k];
        let Some(original) = &self.original else {
            return Ok(());
        };
        match original
            .iter()
            .find(|(o, _)| *o == id)
            .map(|(_, r)| r.clone())
        {
            Some(old) => {
                let width = self.fields.len();
                let mut values = old.values;
                values.resize(width, FieldValue::Null);
                self.rows[k].values = values;
            }
            None => {
                self.rows.remove(k);
                self.ids.remove(k);
            }
        }
        self.undo_log.retain(|e| !matches!(e, UndoEntry::Edit { id: x, .. } | UndoEntry::Insert { id: x } if *x == id));
        self.row_errors.remove(&id);
        self.after_change_log();
        Ok(())
    }

    /// Records changed outside the cursor's moves: the view and the
    /// calculated fields again.
    fn after_change_log(&mut self) {
        self.calc_dirty = self.fields.len() > self.stored;
        self.rebuild_view();
        if self.planned_changes().is_empty() {
            self.original = None;
            self.undo_log.clear();
        }
    }

    /// `CommitUpdates`: the records as they are now are no longer changes
    /// (after writing them some other way, or to drop the errors).
    pub fn commit_updates(&mut self) {
        self.original = None;
        self.undo_log.clear();
        self.row_errors.clear();
        self.bump();
    }

    /// `CancelUpdates`: the records as they were before the cached
    /// changes.
    pub fn cancel_updates(&mut self) {
        if self.modified() {
            self.state = DataSetState::Browse;
            self.buffer.clear();
        }
        self.undo_log.clear();
        self.row_errors.clear();
        let Some(original) = self.original.take() else {
            return;
        };
        let width = self.fields.len();
        let (ids, rows): (Vec<u64>, Vec<Row>) = original
            .into_iter()
            .map(|(id, mut r)| {
                r.values.resize(width, FieldValue::Null);
                (id, r)
            })
            .unzip();
        self.ids = ids;
        self.rows = rows;
        self.calc_dirty = width > self.stored;
        self.rebuild_view();
    }

    // ---- applying ------------------------------------------------------------

    /// The stored values of record `id`, by field name.
    fn named_values(&self, values: &[FieldValue]) -> Vec<(String, FieldValue)> {
        self.fields[..self.stored]
            .iter()
            .zip(values)
            .map(|(f, v)| (f.name.clone(), v.clone()))
            .collect()
    }

    /// Writes one planned change to the storage (`RefreshMode` reading it
    /// back).
    pub(crate) fn write_planned(&mut self, p: &Planned) -> Result<(), String> {
        let stored = self.stored;
        let refresh_all = self.update_options.refresh_mode == RefreshMode::All;
        let fields: Vec<Field> = self.fields[..stored].to_vec();
        let backend = self
            .backend
            .as_deref_mut()
            .ok_or("the dataset is not open")?;
        match p.kind {
            UpdateKind::Delete => backend.delete(&fields, p.old.as_ref().ok_or("no record")?),
            UpdateKind::Modify => {
                let k = self
                    .ids
                    .iter()
                    .position(|x| *x == p.id)
                    .ok_or("the record is gone")?;
                let new = self.rows[k].values[..stored].to_vec();
                backend.update(&fields, p.old.as_ref().ok_or("no record")?, &new)?;
                if refresh_all
                    && let Some(v) = backend.refresh_row(
                        &fields,
                        &Row {
                            key: self.rows[k].key,
                            values: new,
                        },
                    )?
                {
                    self.rows[k]
                        .values
                        .splice(..stored, v.into_iter().take(stored));
                }
                Ok(())
            }
            UpdateKind::Insert => {
                let k = self
                    .ids
                    .iter()
                    .position(|x| *x == p.id)
                    .ok_or("the record is gone")?;
                let new = self.rows[k].values[..stored].to_vec();
                let (key, back) = backend.insert_returning(&fields, &new)?;
                self.rows[k].key = key;
                if let Some(v) = back {
                    self.rows[k]
                        .values
                        .splice(..stored, v.into_iter().take(stored));
                }
                if refresh_all
                    && let Some(v) = backend.refresh_row(&fields, &self.rows[k].clone())?
                {
                    self.rows[k]
                        .values
                        .splice(..stored, v.into_iter().take(stored));
                }
                Ok(())
            }
        }
    }

    /// The changes `done` were written: no longer pending.
    pub(crate) fn mark_applied(&mut self, done: &[Planned]) {
        let stored = self.stored;
        if let Some(original) = &mut self.original {
            for p in done {
                match p.kind {
                    UpdateKind::Delete => original.retain(|(id, _)| *id != p.id),
                    UpdateKind::Modify | UpdateKind::Insert => {
                        if let Some(k) = self.ids.iter().position(|x| *x == p.id) {
                            let now = stored_row(&self.rows[k], stored);
                            match original.iter_mut().find(|(id, _)| *id == p.id) {
                                Some(slot) => slot.1 = now,
                                None => original.push((p.id, now)),
                            }
                        }
                    }
                }
            }
        }
        for p in done {
            self.row_errors.remove(&p.id);
            self.undo_log.retain(|e| match e {
                UndoEntry::Edit { id, .. }
                | UndoEntry::Insert { id }
                | UndoEntry::Delete { id, .. } => *id != p.id,
            });
        }
        if self.planned_changes().is_empty() {
            self.original = None;
            self.undo_log.clear();
        }
        self.bump();
    }

    /// The records (stored and keys) of `ids`, to restore after a rolled
    /// back apply (inserts fill keys and values in).
    fn backup(&self, plan: &[Planned]) -> Vec<(u64, Row)> {
        plan.iter()
            .filter_map(|p| {
                self.ids
                    .iter()
                    .position(|x| *x == p.id)
                    .map(|k| (p.id, self.rows[k].clone()))
            })
            .collect()
    }

    fn restore(&mut self, backup: Vec<(u64, Row)>) {
        for (id, row) in backup {
            if let Some(k) = self.ids.iter().position(|x| *x == id) {
                self.rows[k] = row;
            }
        }
        self.bump();
    }

    /// Positions the cursor on record `id` for its events; the position
    /// before.
    fn visit(&mut self, id: u64) -> usize {
        let at = self.rec_no;
        if let Some(k) = self.ids.iter().position(|x| *x == id)
            && let Some(v) = self.view.iter().position(|&i| i == k)
        {
            self.rec_no = v;
        }
        at
    }

    /// `ApplyUpdates` without events (see [`apply_updates_max`]).
    pub fn apply_updates(&mut self) -> Result<(), String> {
        let (errors, first) = self.apply_pending(
            0,
            None,
            &mut |_, _| UpdateAction::Default,
            &mut |_, _, _| UpdateAction::Fail,
        )?;
        match errors {
            0 => Ok(()),
            _ => Err(first.unwrap_or_else(|| "the updates were not applied".into())),
        }
    }

    /// Writes the pending changes of the kinds `only` (all when `None`):
    /// the number of records that failed and the first failure.  `Err`:
    /// nothing was written (rolled back: more failures than `max_errors`,
    /// an abort, or the storage's unit of work failed).
    pub(crate) fn apply_pending(
        &mut self,
        max_errors: i32,
        only: Option<&[UpdateKind]>,
        on_record: &mut dyn FnMut(&mut DataSetCore, &UpdateRecordArgs) -> UpdateAction,
        on_error: &mut dyn FnMut(&mut DataSetCore, &str, UpdateKind) -> UpdateAction,
    ) -> Result<(usize, Option<String>), String> {
        if self.modified() {
            self.post()?;
        }
        let plan: Vec<Planned> = self
            .planned_changes()
            .into_iter()
            .filter(|p| only.is_none_or(|o| o.contains(&p.kind)))
            .collect();
        if plan.is_empty() {
            if only.is_none() {
                self.original = None;
                self.undo_log.clear();
            }
            return Ok((0, None));
        }
        let stored = self.stored;
        let backend = self
            .backend
            .as_deref_mut()
            .ok_or("the dataset is not open")?;
        if backend.whole_table() {
            // A file is written as a whole: all of it, or nothing.
            let rows: Vec<Row> = self.rows.iter().map(|r| stored_row(r, stored)).collect();
            backend.write_all(&self.fields[..stored], &rows)?;
            self.commit_updates();
            return Ok((0, None));
        }
        let batch = backend.begin_batch()?;
        let backup = self.backup(&plan);
        let (mut errors, mut first, mut done, mut aborted) =
            (0usize, None::<String>, Vec::new(), None::<String>);
        'plan: for p in &plan {
            for _ in 0..100 {
                let values = match p.kind {
                    UpdateKind::Delete => self.named_values(
                        &p.old.as_ref().map(|r| r.values.clone()).unwrap_or_default(),
                    ),
                    _ => self
                        .ids
                        .iter()
                        .position(|x| *x == p.id)
                        .map(|k| self.named_values(&self.rows[k].values[..stored]))
                        .unwrap_or_default(),
                };
                let at = self.visit(p.id);
                let action = on_record(
                    self,
                    &UpdateRecordArgs {
                        kind: p.kind,
                        values,
                        action: UpdateAction::Default,
                    },
                );
                let r = match action {
                    UpdateAction::Default | UpdateAction::Retry => self.write_planned(p),
                    UpdateAction::Applied => Ok(()),
                    UpdateAction::Skip => {
                        self.rec_no = at;
                        continue 'plan;
                    }
                    UpdateAction::Fail => Err("OnUpdateRecord failed the record".to_string()),
                    UpdateAction::Abort => {
                        aborted = Some("ApplyUpdates was aborted (OnUpdateRecord)".into());
                        self.rec_no = at;
                        break 'plan;
                    }
                };
                match r {
                    Ok(()) => {
                        self.row_errors.remove(&p.id);
                        done.push(p.clone());
                        self.rec_no = at;
                        continue 'plan;
                    }
                    Err(e) => {
                        self.row_errors.insert(p.id, e.clone());
                        let action = on_error(self, &e, p.kind);
                        self.rec_no = at;
                        match action {
                            UpdateAction::Retry => continue,
                            UpdateAction::Skip => continue 'plan,
                            UpdateAction::Applied => {
                                self.row_errors.remove(&p.id);
                                done.push(p.clone());
                                continue 'plan;
                            }
                            UpdateAction::Abort => {
                                aborted = Some(e);
                                break 'plan;
                            }
                            UpdateAction::Fail | UpdateAction::Default => {
                                errors += 1;
                                first.get_or_insert(e.clone());
                                if max_errors >= 0 && errors as i64 > i64::from(max_errors) {
                                    aborted = Some(e);
                                    break 'plan;
                                }
                                continue 'plan;
                            }
                        }
                    }
                }
            }
            errors += 1;
            first.get_or_insert("gave up retrying".into());
        }
        let backend = self
            .backend
            .as_deref_mut()
            .ok_or("the dataset is not open")?;
        if let Some(e) = aborted {
            if batch {
                let _ = backend.end_batch(false);
            }
            self.restore(backup);
            return Err(e);
        }
        if batch && let Err(e) = backend.end_batch(true) {
            let _ = backend.end_batch(false);
            self.restore(backup);
            return Err(e);
        }
        self.mark_applied(&done);
        Ok((errors, first))
    }
}

// ---------------------------------------------------------------------------
// With the dataset's events
// ---------------------------------------------------------------------------

/// `ApplyUpdates(MaxErrors)` with `OnUpdateRecord` and `OnUpdateError`:
/// the number of records that failed (they stay pending; `RowError` says
/// why).  `Err`: more failures than `max_errors` (`-1`: no limit), or an
/// abort: nothing was written.
pub fn apply_updates_max(app: &mut App, id: ComponentId, max_errors: i32) -> Result<usize, String> {
    with_data_set(app, id, |app, ds| {
        apply_with_events(app, ds, max_errors, None).map(|(n, _)| n)
    })
}

/// [`apply_updates_max`] on a dataset already taken, for the kinds `only`.
pub(crate) fn apply_with_events(
    app: &mut App,
    ds: &mut dyn DataSet,
    max_errors: i32,
    only: Option<&[UpdateKind]>,
) -> Result<(usize, Option<String>), String> {
    post(app, ds)?;
    let has_record = ds.assigned(DataSetEvent::OnUpdateRecord);
    let has_error = ds.assigned(DataSetEvent::OnUpdateError);
    // The events need the component while its core applies: the core is
    // taken out for the run, and put back for each event.
    let mut core = std::mem::take(ds.core_mut());
    let ds_cell = std::cell::RefCell::new(&mut *ds);
    let app_cell = std::cell::RefCell::new(&mut *app);
    let r = core.apply_pending(
        max_errors,
        only,
        &mut |core, args| {
            if !has_record {
                return UpdateAction::Default;
            }
            let mut a = args.clone();
            let (mut ds, mut app) = (ds_cell.borrow_mut(), app_cell.borrow_mut());
            std::mem::swap(ds.core_mut(), core);
            ds.fire_update_record(&mut app, &mut a);
            std::mem::swap(ds.core_mut(), core);
            a.action
        },
        &mut |core, message, kind| {
            if !has_error {
                return UpdateAction::Fail;
            }
            let mut a = UpdateErrorArgs {
                message: message.to_string(),
                kind,
                action: UpdateAction::Fail,
            };
            let (mut ds, mut app) = (ds_cell.borrow_mut(), app_cell.borrow_mut());
            std::mem::swap(ds.core_mut(), core);
            ds.fire_update_error(&mut app, &mut a);
            std::mem::swap(ds.core_mut(), core);
            a.action
        },
    );
    *ds.core_mut() = core;
    settle(app, ds);
    r
}

/// `CommitUpdates`.
pub fn commit_updates(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        ds.core_mut().commit_updates();
        settle(app, ds);
        Ok(())
    })
}

/// `UndoLastChange`: whether there was a change to undo.
pub fn undo_last_change(app: &mut App, id: ComponentId) -> Result<bool, String> {
    with_data_set(app, id, |app, ds| {
        let r = ds.core_mut().undo_last_change();
        settle(app, ds);
        Ok(r)
    })
}

/// `RevertRecord`.
pub fn revert_record(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_data_set(app, id, |app, ds| {
        ds.core_mut().revert_record()?;
        settle(app, ds);
        Ok(())
    })
}

/// `Reconcile`: `OnReconcileError` for each record that failed to apply
/// (`raCorrect` applies it again now, `raCancel`/`raRefresh` put it back
/// as it was, `raMerge` forgets the error, `raSkip` keeps it, `raAbort`
/// stops).  The records still failing.
pub fn reconcile(app: &mut App, id: ComponentId) -> Result<usize, String> {
    with_data_set(app, id, |app, ds| {
        let failed: Vec<(u64, String)> = ds
            .core()
            .row_errors
            .iter()
            .map(|(id, e)| (*id, e.clone()))
            .collect();
        for (rid, message) in failed {
            let plan = ds.core().planned_changes();
            let Some(p) = plan.into_iter().find(|p| p.id == rid) else {
                ds.core_mut().row_errors.remove(&rid);
                continue;
            };
            let at = ds.core_mut().visit(rid);
            let mut a = ReconcileErrorArgs {
                message,
                kind: p.kind,
                action: ReconcileAction::Skip,
            };
            ds.fire_reconcile_error(app, &mut a);
            match a.action {
                ReconcileAction::Skip => {}
                ReconcileAction::Abort => {
                    ds.core_mut().rec_no = at;
                    break;
                }
                ReconcileAction::Merge => {
                    ds.core_mut().row_errors.remove(&rid);
                }
                ReconcileAction::Correct => {
                    let core = ds.core_mut();
                    let batch = core
                        .backend
                        .as_deref_mut()
                        .ok_or("the dataset is not open")?
                        .begin_batch()?;
                    let r = core.write_planned(&p);
                    if batch {
                        let _ = core.backend.as_deref_mut().map(|b| b.end_batch(r.is_ok()));
                    }
                    match r {
                        Ok(()) => core.mark_applied(std::slice::from_ref(&p)),
                        Err(e) => {
                            core.row_errors.insert(rid, e);
                        }
                    }
                }
                ReconcileAction::Cancel | ReconcileAction::Refresh => match p.kind {
                    UpdateKind::Delete => {
                        // Back in the records as it was.
                        let core = ds.core_mut();
                        if let Some(old) = p.old {
                            let width = core.fields.len();
                            let mut row = old;
                            row.values.resize(width, FieldValue::Null);
                            core.rows.push(row);
                            core.ids.push(rid);
                        }
                        core.row_errors.remove(&rid);
                        core.after_change_log();
                    }
                    _ => ds.core_mut().revert_record()?,
                },
            }
            ds.core_mut().rec_no = at.min(ds.core().view.len().saturating_sub(1));
        }
        settle(app, ds);
        Ok(ds.core().row_errors.len())
    })
}
