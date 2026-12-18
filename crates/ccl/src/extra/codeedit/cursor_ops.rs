//! Cursor commands beyond moving: undo and redo of the cursor positions
//! (Ctrl+U), selecting to the bracket (the text of the enclosing pair) and
//! VS Code's "Move Last Selection to Next Find Match" (Ctrl+K Ctrl+D).

use super::*;

/// The positions the cursors were at, for [`CodeEdit::cursor_undo`].
#[derive(Debug, Default)]
pub(crate) struct CursorTrail {
    past: Vec<Vec<(TextPos, TextPos)>>,
    future: Vec<Vec<(TextPos, TextPos)>>,
    last: Vec<(TextPos, TextPos)>,
    /// A undo or redo is moving the cursors: not a step of its own.
    applying: bool,
}

/// The most cursor positions kept.
const TRAIL_LIMIT: usize = 100;

impl CursorTrail {
    /// The cursors moved to `now` (a navigation: it can be undone).
    pub(crate) fn record(&mut self, now: Vec<(TextPos, TextPos)>) {
        // A copy of thousands of cursors per move is not worth an undoable position.
        if self.applying || now.len() > 1000 || now == self.last {
            return;
        }
        if !self.last.is_empty() {
            self.past.push(std::mem::take(&mut self.last));
            if self.past.len() > TRAIL_LIMIT {
                self.past.remove(0);
            }
        }
        self.future.clear();
        self.last = now;
    }

    /// The cursors are at `now` after an edit: the trail starts from here.
    pub(crate) fn sync(&mut self, now: Vec<(TextPos, TextPos)>) {
        self.last = now;
    }
}

impl CodeEdit {
    fn cursor_pairs(&self) -> Vec<(TextPos, TextPos)> {
        self.sels().iter().map(|s| (s.anchor, s.caret)).collect()
    }

    /// Records the cursors for Ctrl+U (called when they moved).
    pub(crate) fn trail_record(&mut self) {
        let now = self.cursor_pairs();
        self.trail.record(now);
    }

    /// After an edit the old cursor positions no longer mean anything.
    pub(crate) fn trail_sync(&mut self) {
        let now = self.cursor_pairs();
        self.trail.sync(now);
    }

    fn restore_cursors(&mut self, pairs: Vec<(TextPos, TextPos)>) {
        {
            let mut d = self.dm();
            d.sels = pairs
                .into_iter()
                .map(|(a, c)| Selection::new(d.clamp(a), d.clamp(c)))
                .collect();
            d.primary = d.sels.len().saturating_sub(1);
        }
        self.trail.applying = true;
        self.cursor_moved();
        self.trail.applying = false;
        self.trail_sync();
        self.reveal_caret();
    }

    /// Ctrl+U: back to where the cursors were before the last move.
    pub fn cursor_undo(&mut self) -> bool {
        let Some(target) = self.trail.past.pop() else {
            return false;
        };
        let here = self.cursor_pairs();
        self.trail.future.push(here);
        self.restore_cursors(target);
        true
    }

    /// Ctrl+Shift+U in VS Code: undoes a cursor undo.
    pub fn cursor_redo(&mut self) -> bool {
        let Some(target) = self.trail.future.pop() else {
            return false;
        };
        let here = self.cursor_pairs();
        self.trail.past.push(here);
        self.restore_cursors(target);
        true
    }

    /// Selects the bracket the caret is at (or the pair around it) and its
    /// partner, with everything between.
    pub fn select_to_bracket(&mut self) -> bool {
        let p = self.caret();
        let at = |q: TextPos| self.bracket_partner(q).map(|t| (q, t));
        let prev = (p.col > 0).then(|| TextPos::new(p.line, p.col - 1));
        let pair = at(p).or_else(|| prev.and_then(at)).or_else(|| {
            let (i, _) = self.enclosing_open(self.to_char(p), 200_000)?;
            let open = self.to_pos(i);
            self.bracket_partner(open).map(|t| (open, t))
        });
        let Some((a, b)) = pair else { return false };
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let end = TextPos::new(end.line, end.col + 1);
        self.dm().sels = vec![Selection::new(start, end)];
        self.dm().primary = 0;
        self.cursor_moved();
        self.reveal_caret();
        true
    }

    /// Ctrl+K Ctrl+D: the last selection moves to the next match of its
    /// text (the others stay).
    pub fn move_last_selection_to_next_match(&mut self) -> bool {
        let n = self.sels().len();
        let old = self.psel();
        if old.is_empty() {
            self.add_next_occurrence();
            return true;
        }
        self.add_next_occurrence();
        if self.sels().len() != n + 1 {
            return false;
        }
        let found = self.sels().iter().position(|s| s.range() == old.range());
        if let Some(i) = found {
            {
                let mut d = self.dm();
                d.sels.remove(i);
                if i < d.primary {
                    d.primary -= 1;
                }
                d.primary = d.primary.min(d.sels.len() - 1);
            }
            self.cursor_moved();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trail_undo_and_redo() {
        let mut t = CursorTrail::default();
        let p = |l, c| vec![(TextPos::new(l, c), TextPos::new(l, c))];
        t.record(p(0, 0));
        t.record(p(5, 2));
        t.record(p(9, 0));
        assert_eq!(t.past.len(), 2);
        // The same place twice is one step; a moving undo is not recorded.
        t.record(p(9, 0));
        assert_eq!(t.past.len(), 2);
        t.applying = true;
        t.record(p(1, 1));
        assert_eq!(t.past.len(), 2);
    }
}
