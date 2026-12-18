//! The undo and redo steps of a builder.

use super::*;

impl QbeFeature {
    // ---- undo --------------------------------------------------------------------------

    pub(super) fn push_undo(&mut self, i: usize) {
        self.push_undo_silently(i);
    }

    pub(super) fn push_undo_silently(&mut self, i: usize) {
        let b = &mut self.builders[i];
        b.undo.push(b.query.clone());
        if b.undo.len() > 200 {
            b.undo.remove(0);
        }
        b.redo.clear();
    }

    pub fn undo(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let b = &mut self.builders[i];
        if let Some(q) = b.undo.pop() {
            b.redo.push(std::mem::replace(&mut b.query, q));
            self.refresh(ide, app, i, true);
        }
    }

    pub fn redo(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let b = &mut self.builders[i];
        if let Some(q) = b.redo.pop() {
            b.undo.push(std::mem::replace(&mut b.query, q));
            self.refresh(ide, app, i, true);
        }
    }
}
