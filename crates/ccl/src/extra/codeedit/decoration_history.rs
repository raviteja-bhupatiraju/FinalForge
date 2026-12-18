//! Exact undo of decorations: a tracked layer's marks before and after a
//! multi-line edit go into the undo step, and undo and redo put them back
//! as they were (from any view of the document, or the document itself).

use super::*;

pub(super) type Snapshot = Vec<(String, u64, Decorations)>;
pub(super) type Change = (Snapshot, Snapshot);

impl CodeDoc {
    /// Opts a layer into exact undo/redo positioning; replacing that layer invalidates its older snapshots.
    pub fn track_decoration_history(&mut self, layer: &str) {
        if !self.tracked_layers.iter().any(|(name, _)| name == layer) {
            self.tracked_layers.push((layer.to_owned(), 0));
        }
    }

    pub(super) fn snapshot_decorations(&self) -> Snapshot {
        self.tracked_layers
            .iter()
            .filter_map(|(name, generation)| {
                self.decorations(name)
                    .map(|d| (name.clone(), *generation, d.clone()))
            })
            .collect()
    }

    pub(super) fn restore_decorations(&mut self, snapshot: &Snapshot) {
        for (name, generation, d) in snapshot {
            if self
                .tracked_layers
                .iter()
                .any(|(n, g)| n == name && g == generation)
                && let Some((_, current)) = self.decorations.iter_mut().find(|(n, _)| n == name)
            {
                *current = d.clone();
            }
        }
        self.touch();
        self.refresh_virtual_rows();
    }
}

impl CodeEdit {
    /// Opts a layer into exact undo/redo positioning; replacing that layer invalidates its older snapshots.
    pub fn track_decoration_history(&mut self, layer: &str) {
        self.dm().track_decoration_history(layer);
    }

    /// Copies tracked layers from a sibling view after its text edit has been synchronized.
    pub fn sync_tracked_decorations(&mut self, source: &CodeEdit) {
        if Rc::ptr_eq(&self.doc, &source.doc) {
            // One document: the layers are already the same.
            return;
        }
        let layers: Vec<(String, Decorations)> = {
            let src = source.d();
            src.tracked_layers
                .iter()
                .map(|(name, _)| {
                    (
                        name.clone(),
                        src.decorations(name).cloned().unwrap_or_default(),
                    )
                })
                .collect()
        };
        for (name, d) in layers {
            self.track_decoration_history(&name);
            let same = match self.d().decorations(&name) {
                Some(cur) => *cur == d,
                None => d.is_empty(),
            };
            if !same {
                self.set_decorations(&name, d);
            }
        }
    }
}
