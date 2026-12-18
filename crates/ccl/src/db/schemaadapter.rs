//! `SchemaAdapter`: the cached updates of several datasets (a master and
//! its details) applied together, in an order the foreign keys accept:
//! deleted records detail first, then changed and new ones master first,
//! in one unit of work: all of it, or none (FireDAC's `FDSchemaAdapter`,
//! centralized cached updates).
//!
//! `DataSets` names them master first (`Orders;OrderLines`).  They share
//! a connection for the whole to be one transaction; without one, each
//! dataset's changes are their own unit of work.

use super::updates::{UndoEntry, UpdateKind, apply_with_events};
use super::{DataSetCore, Row, with_data_set};
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};

/// `SchemaAdapter`.
#[derive(Debug, Default)]
pub struct SchemaAdapter {
    pub(crate) base: ComponentBase,
    /// `DataSets`: the datasets, master first (`;` between names).
    pub data_sets: String,
}

crate::impl_component!(SchemaAdapter, class = "SchemaAdapter", base = base);

impl Component for SchemaAdapter {}

crate::published! {
    impl SchemaAdapter {
        @base base;
        DataSets: Str { get(s) s.data_sets.clone(); set(s, v) s.data_sets = v; }
    }
}

/// A dataset's cached changes, to put back when the whole apply is rolled
/// back.
struct Pending {
    original: Option<Vec<(u64, Row)>>,
    undo_log: Vec<UndoEntry>,
    ids: Vec<u64>,
    rows: Vec<Row>,
    row_errors: std::collections::HashMap<u64, String>,
}

impl DataSetCore {
    fn save_pending(&self) -> Pending {
        Pending {
            original: self.original.clone(),
            undo_log: self.undo_log.clone(),
            ids: self.ids.clone(),
            rows: self.rows.clone(),
            row_errors: self.row_errors.clone(),
        }
    }
    fn restore_pending(&mut self, p: Pending) {
        (
            self.original,
            self.undo_log,
            self.ids,
            self.rows,
            self.row_errors,
        ) = (p.original, p.undo_log, p.ids, p.rows, p.row_errors);
        self.rebuild_view();
    }
}

impl SchemaAdapter {
    /// The datasets, master first.
    pub fn data_set_ids(&self, app: &App) -> Result<Vec<ComponentId>, String> {
        let owner = self.base.owner().ok_or("the SchemaAdapter has no owner")?;
        super::split_names(&self.data_sets)
            .iter()
            .map(|n| {
                app.find_component(owner, n)
                    .filter(|id| super::data_set(app, *id).is_some())
                    .ok_or_else(|| format!("DataSets: {n} is not a dataset"))
            })
            .collect()
    }

    /// `ApplyUpdates`: every dataset's changes, deletes detail first, the
    /// rest master first, all in the first dataset's unit of work.  `Err`:
    /// something failed and nothing was written (every change still
    /// pending).
    pub fn apply_updates(&self, app: &mut App) -> Result<(), String> {
        apply_all(app, &self.data_set_ids(app)?)
    }
}

/// [`SchemaAdapter::apply_updates`] for the datasets `ids`.
pub fn apply_all(app: &mut App, ids: &[ComponentId]) -> Result<(), String> {
    let Some(&first) = ids.first() else {
        return Ok(());
    };
    let saved: Vec<(ComponentId, Pending)> = ids
        .iter()
        .filter_map(|id| super::data_set(app, *id).map(|c| (*id, c.save_pending())))
        .collect();
    // The outer unit of work, on the first dataset's connection (the
    // others' savepoints nest in it).
    let outer = with_data_set(app, first, |_, ds| {
        ds.core_mut()
            .backend
            .as_deref_mut()
            .ok_or_else(|| "the dataset is not open".to_string())?
            .begin_batch()
    })?;
    let run = |app: &mut App| -> Result<(), String> {
        for &id in ids.iter().rev() {
            with_data_set(app, id, |app, ds| {
                match apply_with_events(app, ds, 0, Some(&[UpdateKind::Delete]))? {
                    (0, _) => Ok(()),
                    (_, e) => Err(e.unwrap_or_default()),
                }
            })?;
        }
        for &id in ids {
            with_data_set(app, id, |app, ds| {
                match apply_with_events(
                    app,
                    ds,
                    0,
                    Some(&[UpdateKind::Modify, UpdateKind::Insert]),
                )? {
                    (0, _) => Ok(()),
                    (_, e) => Err(e.unwrap_or_default()),
                }
            })?;
        }
        Ok(())
    };
    let r = run(app);
    let end = |app: &mut App, commit: bool| {
        with_data_set(app, first, |_, ds| {
            ds.core_mut()
                .backend
                .as_deref_mut()
                .map_or(Ok(()), |b| b.end_batch(commit))
        })
    };
    match r {
        Ok(()) if !outer => Ok(()),
        Ok(()) => match end(app, true) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = end(app, false);
                restore(app, saved);
                Err(e)
            }
        },
        // Without a unit of work of its own (no shared connection) what was
        // written stays written: the datasets say what is still pending.
        Err(e) if !outer => Err(e),
        Err(e) => {
            let _ = end(app, false);
            restore(app, saved);
            Err(e)
        }
    }
}

fn restore(app: &mut App, saved: Vec<(ComponentId, Pending)>) {
    for (id, p) in saved {
        let _ = with_data_set(app, id, |_, ds| {
            ds.core_mut().restore_pending(p);
            Ok(())
        });
    }
}
