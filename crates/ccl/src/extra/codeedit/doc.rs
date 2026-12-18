//! [`CodeDoc`]: the code editor's document without a control: the text,
//! the cursors of every view with their selections, the edit-based undo
//! history, the language and its highlighting, the folding ranges, the
//! markers a language server sets (diagnostics, semantic tokens, inlay
//! hints, document highlights), the search and the decorations.
//!
//! A document is shared by the views that show it ([`SharedDoc`]). Each
//! view has its own cursors: the document keeps them all, the editing
//! view's in `sels` (it is focused) and the others parked, moved through
//! every edit so they stay valid. Undo restores the cursors of the view
//! that undoes. [`CodeEdit`](super::CodeEdit) drives an edit through the
//! building blocks here (`begin`, `apply_primitive`, `end_step`...),
//! keeping its own view state (scroll, longest line, popups) in step.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use ropey::Rope;
use tree_sitter::QueryCursor;

use super::buffer::*;
use super::decoration_history::Snapshot;
use super::decorations::Decorations;
use super::highlight::{self, Highlighter, Syntax};
use super::search::SearchState;
use super::{CodeLanguage, EditorDiagnostic, FoldRange, HighlightKind, InlayHint, SemanticSpan};

/// A document shared by the views that show it.  Holding a borrow of it
/// while calling a method of one of its views panics (already borrowed).
pub type SharedDoc = Rc<RefCell<CodeDoc>>;

/// Whose cursors: the document's own, or a view's.
pub(super) type ViewId = u32;
/// The document's own cursors (its public editing methods use them; so
/// does the one view a [`CodeEdit`](super::CodeEdit) makes for itself).
pub(super) const OWN_VIEW: ViewId = 0;

/// A replacement planned for one selection: characters `start..end`
/// become the text, and the anchor and caret go to these offsets from the
/// start of the replacement afterwards.
pub(super) type Plan = (usize, usize, String, isize, isize);

/// The open undo step while a command edits.
#[derive(Debug)]
pub(super) struct Pending {
    kind: EditKind,
    before: Vec<Selection>,
    edits: Vec<EditRecord>,
}

/// The cursors of a view that is not the focused one.
#[derive(Debug)]
struct Parked {
    view: ViewId,
    sels: Vec<Selection>,
    primary: usize,
    limit_hit: bool,
}

/// One primitive change: characters `s..e` (`sp..ep`) became `n`
/// characters ending at `ne`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Change {
    pub sp: TextPos,
    pub ep: TextPos,
    pub ne: TextPos,
    pub s: usize,
    pub e: usize,
    pub n: usize,
}

/// A caret motion for [`CodeDoc::move_cursor`]. Vertical motion is not
/// here: it depends on the view (folded lines, word wrap, tab stops), so
/// `CodeEdit` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorMove {
    /// One grapheme cluster left (with a selection and no `extend`: to its start).
    Left,
    /// One grapheme cluster right (with a selection and no `extend`: to its end).
    Right,
    WordLeft,
    WordRight,
    /// Smart Home: the first non-blank of the line, then column 0.
    LineStart,
    LineEnd,
    /// The start of the text; other cursors are dropped.
    DocStart,
    /// The end of the text; other cursors are dropped.
    DocEnd,
}

/// The text (a [`Rope`], line breaks `\n`), the cursors, the undo history
/// and everything else of a code editor's document, without a control.
pub struct CodeDoc {
    pub(super) rope: Rope,
    /// The focused view's cursors with their selections, in document order.
    pub(super) sels: Vec<Selection>,
    /// The index of the primary cursor in `sels`.
    pub(super) primary: usize,
    /// Cursors were dropped to stay within `MAX_CURSORS` (EDITOR-24).
    pub(super) cursor_limit_hit: bool,
    /// Whose cursors `sels` holds.
    focus: ViewId,
    /// The cursors of the other views.
    parked: Vec<Parked>,
    next_view: ViewId,
    /// The view that made the last undo step (another view's typing does
    /// not join it).
    editor: ViewId,
    pub(super) history: History,
    pub(super) pending: Option<Pending>,
    pub(super) version: u64,
    /// Bumped on every change a view shows.
    pub(super) revision: u64,
    pub(super) language: CodeLanguage,
    pub(super) custom_highlighter: Option<Box<dyn Highlighter>>,
    pub(super) syntax: Option<Syntax>,
    pub(super) query_cursor: RefCell<QueryCursor>,
    /// The line-state highlighter's state at the start of each line, valid
    /// for the lines it covers (cut back from the first changed line).
    pub(super) hl_states: RefCell<Vec<u32>>,
    pub(super) semantic: Vec<SemanticSpan>,
    /// Bumped whenever the semantic tokens are replaced.
    pub(super) semantic_rev: u64,
    pub(super) diagnostics: Vec<EditorDiagnostic>,
    pub(super) inlay_hints: Vec<InlayHint>,
    pub(super) highlights: Vec<(TextRange, HighlightKind)>,
    pub(super) folds: Vec<FoldRange>,
    /// The fold ranges came from `set_folding_ranges`.
    pub(super) lsp_folds: bool,
    /// The fold ranges and search matches were only shifted through the
    /// edits since they were computed: recomputed on idle once typing
    /// pauses, or first thing where they are used.
    pub(super) folds_stale: bool,
    pub(super) search_stale: bool,
    /// Merged hidden line intervals (inclusive), sorted.
    pub(super) hidden: Vec<(usize, usize)>,
    /// The tab width indentation folds measure with.
    pub(super) tab_width: usize,
    pub(super) search: Option<SearchState>,
    /// Find in selection: the matches are only those inside.
    pub(super) search_scope: Option<TextRange>,
    /// When the text last changed.
    pub(super) last_change: Instant,
    /// Named layers of decorations (gutter marks, line backgrounds, ghost
    /// text, virtual lines, overview marks).
    pub(super) decorations: Vec<(String, Decorations)>,
    pub(super) tracked_layers: Vec<(String, u64)>,
    /// Virtual lines per line `(line, count)`, sorted.
    pub(super) vrows: Vec<(usize, usize)>,
}

impl Default for CodeDoc {
    fn default() -> Self {
        CodeDoc::new("")
    }
}

impl std::fmt::Debug for CodeDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeDoc")
            .field("lines", &self.rope.len_lines())
            .field("caret", &self.caret())
            .field("version", &self.version)
            .finish()
    }
}

/// The order to apply non-overlapping edits in (apply it back to front)
/// and where each one starts afterwards (in input order).
pub(super) fn edit_order(edits: &[(usize, usize, String)]) -> (Vec<usize>, Vec<usize>) {
    let mut order: Vec<usize> = (0..edits.len()).collect();
    order.sort_by_key(|&i| (edits[i].0, edits[i].1));
    let mut post = vec![0usize; edits.len()];
    let mut delta: isize = 0;
    for &i in &order {
        post[i] = (edits[i].0 as isize + delta) as usize;
        delta += edits[i].2.chars().count() as isize - (edits[i].1 - edits[i].0) as isize;
    }
    (order, post)
}

/// The edits of plans in document order, trimmed where they overlap (two
/// cursors deleting into each other) so each character is replaced once.
pub(super) fn trimmed_edits(plans: &[Plan]) -> Vec<(usize, usize, String)> {
    let mut edits: Vec<(usize, usize, String)> = Vec::with_capacity(plans.len());
    let mut prev_end = 0usize;
    for (i, p) in plans.iter().enumerate() {
        let s = if i > 0 { p.0.max(prev_end) } else { p.0 };
        let e = p.1.max(s);
        edits.push((s, e, p.2.clone()));
        prev_end = e;
    }
    edits
}

/// Maps a character offset through sorted edits `(start, end, new_len)`
/// (`right`: an offset at an insertion point or inside a replaced range
/// goes after the new text, otherwise before it).
fn map_offset(off: usize, edits: &[(usize, usize, usize)], right: bool) -> usize {
    let mut delta: isize = 0;
    for &(s, e, n) in edits {
        if off < s {
            break;
        }
        if s == e && off == s {
            if right {
                delta += n as isize;
                continue;
            }
            break;
        }
        if off < e {
            return (s as isize + delta) as usize + if right { n } else { 0 };
        }
        delta += n as isize - (e - s) as isize;
    }
    (off as isize + delta) as usize
}

/// Where `p` is after `sp..ep` became `sp..ne`: before it unchanged, in it
/// at its start, after it moved along.
#[inline]
pub fn map_pos(p: TextPos, sp: TextPos, ep: TextPos, ne: TextPos) -> TextPos {
    if p < sp {
        p
    } else if p >= ep {
        if p.line == ep.line {
            TextPos::new(ne.line, ne.col + (p.col - ep.col))
        } else {
            TextPos::new(p.line - ep.line + ne.line, p.col)
        }
    } else {
        sp
    }
}

impl CodeDoc {
    /// A document with `text` (line breaks become `\n`; tabs stay), the
    /// caret at the start and no undo steps.
    pub fn new(text: &str) -> CodeDoc {
        let mut d = CodeDoc {
            rope: Rope::from_str(&normalize_newlines(text)),
            sels: vec![Selection::at(TextPos::default())],
            primary: 0,
            cursor_limit_hit: false,
            focus: OWN_VIEW,
            parked: Vec::new(),
            next_view: OWN_VIEW + 1,
            editor: OWN_VIEW,
            history: History::default(),
            pending: None,
            version: 0,
            revision: 0,
            language: CodeLanguage::None,
            custom_highlighter: None,
            syntax: None,
            query_cursor: RefCell::new(QueryCursor::new()),
            hl_states: RefCell::new(Vec::new()),
            semantic: Vec::new(),
            semantic_rev: 0,
            diagnostics: Vec::new(),
            inlay_hints: Vec::new(),
            highlights: Vec::new(),
            folds: Vec::new(),
            lsp_folds: false,
            folds_stale: false,
            search_stale: false,
            hidden: Vec::new(),
            tab_width: 2,
            search: None,
            search_scope: None,
            last_change: Instant::now(),
            decorations: Vec::new(),
            tracked_layers: Vec::new(),
            vrows: Vec::new(),
        };
        d.refresh_default_folds();
        d
    }

    /// The whole text, lines joined with `\n`.
    pub fn text(&self) -> String {
        String::from(&self.rope)
    }

    /// The text buffer.
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// Bumped on every change of the text.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Bumped on every change a view shows: the text, the markers, the
    /// folds, the decorations, the search, another view's cursors. A view
    /// that last saw another revision repaints.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The document's own cursors with their selections, in document order.
    pub fn selections(&self) -> &[Selection] {
        self.view_sels(OWN_VIEW)
    }

    /// The document's own primary caret.
    pub fn caret(&self) -> TextPos {
        self.view_sels(OWN_VIEW)[self.view_primary(OWN_VIEW)].caret
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    /// Line `i` without its line break (empty past the end).
    pub fn line_text(&self, i: usize) -> String {
        line_string(&self.rope, i)
    }

    /// The length of line `i` in characters.
    pub fn line_len(&self, i: usize) -> usize {
        line_len(&self.rope, i)
    }

    /// The text of `range` (clamped).
    pub fn text_in(&self, range: TextRange) -> String {
        let r = range.ordered();
        let a = pos_to_char(&self.rope, r.start);
        let b = pos_to_char(&self.rope, r.end);
        String::from(self.rope.slice(a..b))
    }

    /// Whether the text differs from the last save point (undoing back to
    /// it clears the flag).
    pub fn modified(&self) -> bool {
        self.history.modified()
    }

    /// `false`: the current text is the saved one; `true`: mark it changed.
    pub fn set_modified(&mut self, v: bool) {
        if v {
            self.history.saved = u64::MAX;
        } else {
            self.history.saved = self.history.current();
            self.history.open = false;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// The identifier-like word at (or just before) `p`.
    pub fn word_range_at(&self, p: TextPos) -> Option<TextRange> {
        let p = self.clamp(p);
        let line = self.line_text(p.line);
        let chars: Vec<char> = line.chars().collect();
        let mut a = p.col.min(chars.len());
        if (a == chars.len() || !is_word(chars[a])) && a > 0 && is_word(chars[a - 1]) {
            a -= 1;
        }
        if a >= chars.len() || !is_word(chars[a]) {
            return None;
        }
        let mut b = a;
        while a > 0 && is_word(chars[a - 1]) {
            a -= 1;
        }
        while b < chars.len() && is_word(chars[b]) {
            b += 1;
        }
        Some(TextRange::on_line(p.line, a, b))
    }

    // ---- editing --------------------------------------------------------

    /// Types `text` at every cursor, replacing the selections. Text without
    /// a line break is typing (consecutive typing is one undo step); with
    /// one it is a step of its own, like Enter.
    pub fn insert(&mut self, text: &str) {
        self.own_edit();
        let text = normalize_newlines(text);
        let kind = if text.contains('\n') {
            self.history.open = false;
            EditKind::Other
        } else {
            EditKind::Typing
        };
        let n = text.chars().count() as isize;
        self.edit_selections(kind, |me, s| {
            let r = s.range();
            (
                me.to_char(r.start),
                me.to_char(r.end),
                text.to_string(),
                n,
                n,
            )
        });
    }

    /// Backspace at every cursor: the selection, or the grapheme cluster
    /// (or line break) before the caret. Consecutive deleting is one undo
    /// step.
    pub fn delete_backward(&mut self) {
        self.own_edit();
        self.edit_selections(EditKind::Deleting, |me, s| {
            let r = s.range();
            let (a, b) = (me.to_char(r.start), me.to_char(r.end));
            if !s.is_empty() {
                return (a, b, String::new(), 0, 0);
            }
            let start = match me.grapheme_left_in_line(s.caret) {
                Some(p) => a - (s.caret.col - p.col),
                None => a.saturating_sub(1),
            };
            (start, a, String::new(), 0, 0)
        });
    }

    /// Undoes the last step (decorations of tracked layers back exactly as
    /// they were); `false` when there is none.
    pub fn undo(&mut self) -> bool {
        self.own_edit();
        let Some(g) = self.take_undo() else {
            return false;
        };
        for r in g.edits.iter().rev() {
            let e = r.at + r.inserted.chars().count();
            let restore = r.decorations.as_ref().map(|d| &d.0);
            self.apply_restoring(r.at, e, &r.removed, restore);
        }
        self.finish_undo(g);
        self.text_changed();
        true
    }

    /// Redoes the last undone step; `false` when there is none.
    pub fn redo(&mut self) -> bool {
        self.own_edit();
        let Some(g) = self.take_redo() else {
            return false;
        };
        for r in &g.edits {
            let e = r.at + r.removed.chars().count();
            let restore = r.decorations.as_ref().map(|d| &d.1);
            self.apply_restoring(r.at, e, &r.inserted, restore);
        }
        self.finish_redo(g);
        self.text_changed();
        true
    }

    // ---- cursors --------------------------------------------------------

    /// Moves every caret (`extend`: the anchors stay, selecting).
    pub fn move_cursor(&mut self, to: CursorMove, extend: bool) {
        self.own_edit();
        self.move_focused(to, extend);
    }

    /// [`move_cursor`](Self::move_cursor) for the focused view's cursors.
    pub(super) fn move_focused(&mut self, to: CursorMove, extend: bool) {
        if matches!(to, CursorMove::DocStart | CursorMove::DocEnd) {
            let target = self.target(to, self.focused_caret());
            let anchor = if extend {
                self.primary_selection().anchor
            } else {
                target
            };
            self.select(anchor, target);
        } else {
            let collapse = !extend
                && matches!(to, CursorMove::Left | CursorMove::Right)
                && self.sels.iter().any(|s| !s.is_empty());
            self.sels = self
                .sels
                .iter()
                .map(|s| {
                    let p = match to {
                        CursorMove::Left if collapse => s.range().start,
                        CursorMove::Right if collapse => s.range().end,
                        _ => self.target(to, s.caret),
                    };
                    Selection::new(if extend { s.anchor } else { p }, p)
                })
                .collect();
        }
        self.cursors_moved();
    }

    /// Adds a cursor at `at` (clamped), which becomes the primary one; a
    /// cursor on another merges with it.
    pub fn add_cursor(&mut self, at: TextPos) {
        self.own_edit();
        let p = self.clamp(at);
        self.sels.push(Selection::at(p));
        self.normalize_sels();
        self.primary = self
            .sels
            .iter()
            .position(|s| s.range().touches(p))
            .unwrap_or(0);
        self.history.open = false;
    }

    /// Where a horizontal motion takes a caret at `p`.
    fn target(&self, to: CursorMove, p: TextPos) -> TextPos {
        match to {
            CursorMove::Left => self.step_left(p),
            CursorMove::Right => self.step_right(p),
            CursorMove::WordLeft => self
                .word_left_in_line(p)
                .unwrap_or_else(|| self.step_left(p)),
            CursorMove::WordRight => self
                .word_right_in_line(p)
                .unwrap_or_else(|| self.step_right(p)),
            CursorMove::LineStart => {
                let first = self
                    .line_text(p.line)
                    .chars()
                    .take_while(|c| is_blank(*c))
                    .count();
                TextPos::new(p.line, if p.col == first { 0 } else { first })
            }
            CursorMove::LineEnd => TextPos::new(p.line, self.line_len(p.line)),
            CursorMove::DocStart => TextPos::default(),
            CursorMove::DocEnd => self.to_pos(self.rope.len_chars()),
        }
    }

    fn step_left(&self, p: TextPos) -> TextPos {
        self.grapheme_left_in_line(p).unwrap_or_else(|| {
            p.line
                .checked_sub(1)
                .map_or(p, |l| TextPos::new(l, self.line_len(l)))
        })
    }

    fn step_right(&self, p: TextPos) -> TextPos {
        self.grapheme_right_in_line(p).unwrap_or_else(|| {
            let l = p.line + 1;
            if l < self.line_count() {
                TextPos::new(l, 0)
            } else {
                p
            }
        })
    }

    // ---- views ------------------------------------------------------------

    /// The document's own methods edit with its own cursors, and a view
    /// that last saw an earlier revision repaints.
    fn own_edit(&mut self) {
        self.focus_view(OWN_VIEW);
        self.touch();
    }

    /// Something the views paint changed (not one view's cursors): the
    /// other views repaint.
    #[inline]
    pub(super) fn touch(&mut self) {
        self.revision += 1;
    }

    /// A new view's cursors (a copy of the document's own); its id.
    pub(super) fn attach(&mut self) -> ViewId {
        let view = self.next_view;
        self.next_view += 1;
        let sels = self.view_sels(OWN_VIEW).to_vec();
        let primary = self.view_primary(OWN_VIEW);
        self.parked.push(Parked {
            view,
            sels,
            primary,
            limit_hit: false,
        });
        view
    }

    /// Drops the cursors of a view that is gone.
    pub(super) fn detach(&mut self, view: ViewId) {
        if view == OWN_VIEW {
            return;
        }
        self.focus_view(OWN_VIEW);
        self.parked.retain(|p| p.view != view);
    }

    /// Makes `view`'s cursors the ones edits and cursor commands use.
    #[inline]
    pub(super) fn focus_view(&mut self, view: ViewId) {
        if view != self.focus {
            self.swap_focus(view);
        }
    }

    fn swap_focus(&mut self, view: ViewId) {
        let Some(p) = self.parked.iter_mut().find(|p| p.view == view) else {
            return;
        };
        std::mem::swap(&mut self.sels, &mut p.sels);
        std::mem::swap(&mut self.primary, &mut p.primary);
        std::mem::swap(&mut self.cursor_limit_hit, &mut p.limit_hit);
        p.view = self.focus;
        self.focus = view;
    }

    /// `view`'s cursors.
    #[inline]
    pub(super) fn view_sels(&self, view: ViewId) -> &[Selection] {
        if view == self.focus {
            return &self.sels;
        }
        self.parked
            .iter()
            .find(|p| p.view == view)
            .map_or(&self.sels, |p| &p.sels)
    }

    /// The index of `view`'s primary cursor.
    #[inline]
    pub(super) fn view_primary(&self, view: ViewId) -> usize {
        if view == self.focus {
            return self.primary;
        }
        self.parked
            .iter()
            .find(|p| p.view == view)
            .map_or(self.primary, |p| p.primary)
    }

    /// Whether `view`'s last multi-cursor command stopped at the limit.
    pub(super) fn view_limit_hit(&self, view: ViewId) -> bool {
        if view == self.focus {
            return self.cursor_limit_hit;
        }
        self.parked
            .iter()
            .find(|p| p.view == view)
            .is_some_and(|p| p.limit_hit)
    }

    /// The other views' cursors follow the replacement of `sp..ep` by text
    /// ending at `ne`: never past the end, never inside what was removed.
    /// A caret the edit moved forgets its wanted column (the next Up or
    /// Down starts from where it is now).
    fn map_parked(&mut self, sp: TextPos, ep: TextPos, ne: TextPos) {
        for p in &mut self.parked {
            for s in &mut p.sels {
                s.anchor = map_pos(s.anchor, sp, ep, ne);
                let caret = map_pos(s.caret, sp, ep, ne);
                if caret != s.caret {
                    s.caret = caret;
                    s.want_col = None;
                    s.want_px = false;
                }
            }
        }
    }

    // ---- building blocks (for `CodeEdit` too) ---------------------------

    #[inline]
    pub(super) fn clamp(&self, p: TextPos) -> TextPos {
        clamp_pos(&self.rope, p)
    }

    #[inline]
    pub(super) fn to_char(&self, p: TextPos) -> usize {
        pos_to_char(&self.rope, p)
    }

    #[inline]
    pub(super) fn to_pos(&self, i: usize) -> TextPos {
        char_to_pos(&self.rope, i)
    }

    /// The character at `p`, if any (`'\n'` at the end of a line).
    #[inline]
    pub(super) fn char_at(&self, p: TextPos) -> Option<char> {
        let i = self.to_char(p);
        (i < self.rope.len_chars()).then(|| self.rope.char(i))
    }

    /// The character before `p` on its line.
    #[inline]
    pub(super) fn char_before(&self, p: TextPos) -> Option<char> {
        let p = self.clamp(p);
        (p.col > 0).then(|| self.rope.char(self.to_char(p) - 1))
    }

    /// The focused view's primary caret.
    #[inline]
    fn focused_caret(&self) -> TextPos {
        self.sels[self.primary].caret
    }

    /// The focused view's primary selection.
    #[inline]
    pub(super) fn primary_selection(&self) -> Selection {
        self.sels[self.primary]
    }

    /// How many characters `sels` cover (no copy of the text).
    pub(super) fn selected_char_count(&self, sels: &[Selection]) -> usize {
        sels.iter()
            .map(|s| {
                self.to_char(s.range().end)
                    .saturating_sub(self.to_char(s.range().start))
            })
            .sum()
    }

    /// One grapheme cluster left of `p` on its line; `None` at column 0.
    pub(super) fn grapheme_left_in_line(&self, p: TextPos) -> Option<TextPos> {
        if p.col == 0 {
            return None;
        }
        // Plain ASCII neighbors: one character.
        let len = self.line_len(p.line);
        let col = p.col.min(len);
        let ch = |c: usize| self.rope.char(self.to_char(TextPos::new(p.line, c)));
        let to = if col == 0 {
            0
        } else if ch(col - 1).is_ascii() && (col < 2 || ch(col - 2).is_ascii()) {
            col - 1
        } else {
            crate::graphemes::prev_boundary(&self.line_text(p.line), col)
        };
        Some(TextPos::new(p.line, to))
    }

    /// One grapheme cluster right of `p` on its line; `None` at its end.
    pub(super) fn grapheme_right_in_line(&self, p: TextPos) -> Option<TextPos> {
        let len = self.line_len(p.line);
        if p.col >= len {
            return None;
        }
        let ch = |c: usize| self.rope.char(self.to_char(TextPos::new(p.line, c)));
        let to = if ch(p.col).is_ascii() && (p.col + 1 >= len || ch(p.col + 1).is_ascii()) {
            p.col + 1
        } else {
            crate::graphemes::next_boundary(&self.line_text(p.line), p.col)
        };
        Some(TextPos::new(p.line, to))
    }

    /// The start of the word (or run of punctuation) before `p` on its
    /// line, blanks skipped; `None` at column 0.
    pub(super) fn word_left_in_line(&self, p: TextPos) -> Option<TextPos> {
        if p.col == 0 {
            return None;
        }
        let chars: Vec<char> = self.line_text(p.line).chars().collect();
        let mut c = p.col.min(chars.len());
        while c > 0 && is_blank(chars[c - 1]) {
            c -= 1;
        }
        if c > 0 && is_word(chars[c - 1]) {
            while c > 0 && is_word(chars[c - 1]) {
                c -= 1;
            }
        } else {
            while c > 0 && !is_word(chars[c - 1]) && !is_blank(chars[c - 1]) {
                c -= 1;
            }
        }
        Some(TextPos::new(p.line, c))
    }

    /// The end of the word (or run of punctuation) after `p` on its line,
    /// blanks skipped; `None` at the end of the line.
    pub(super) fn word_right_in_line(&self, p: TextPos) -> Option<TextPos> {
        let chars: Vec<char> = self.line_text(p.line).chars().collect();
        if p.col >= chars.len() {
            return None;
        }
        let mut c = p.col;
        while c < chars.len() && is_blank(chars[c]) {
            c += 1;
        }
        if c < chars.len() && is_word(chars[c]) {
            while c < chars.len() && is_word(chars[c]) {
                c += 1;
            }
        } else {
            while c < chars.len() && !is_word(chars[c]) && !is_blank(chars[c]) {
                c += 1;
            }
        }
        Some(TextPos::new(p.line, c))
    }

    /// Replaces the text (already normalized), clearing the undo history
    /// and the markers; each view keeps one caret where it was, clamped.
    /// The decorations stay (a reloaded file keeps its breakpoints).
    pub(super) fn reset(&mut self, text: &str) {
        self.touch();
        self.rope = Rope::from_str(text);
        self.history.clear();
        self.pending = None;
        self.version += 1;
        let p = self.clamp(self.focused_caret());
        self.sels = vec![Selection::at(p)];
        self.primary = 0;
        for v in &mut self.parked {
            let p = clamp_pos(&self.rope, v.sels[v.primary.min(v.sels.len() - 1)].caret);
            v.sels = vec![Selection::at(p)];
            v.primary = 0;
        }
        self.diagnostics.clear();
        self.semantic.clear();
        self.inlay_hints.clear();
        self.highlights.clear();
        // Positions of the old text (EDITOR-18).
        self.search_scope = None;
        if let Some(s) = &mut self.syntax {
            s.parse_full(&self.rope);
        }
        self.hl_states.get_mut().clear();
        self.folds.clear();
        self.lsp_folds = false;
        self.refresh_default_folds();
        self.refresh_search();
        self.refresh_virtual_rows();
    }

    /// Replaces the focused view's cursors: `(anchor, caret)` pairs,
    /// clamped; the first is primary. `false` (nothing changed) for none.
    pub(super) fn set_selections(&mut self, sels: &[(TextPos, TextPos)]) -> bool {
        let Some(first) = sels.first() else {
            return false;
        };
        let first = self.clamp(first.1);
        self.sels = sels
            .iter()
            .map(|(a, c)| Selection::new(self.clamp(*a), self.clamp(*c)))
            .collect();
        self.normalize_sels();
        self.primary = self.sels.iter().position(|s| s.caret == first).unwrap_or(0);
        true
    }

    /// One caret at `p` (clamped), extending the primary selection when
    /// `extend`; other cursors are dropped.
    pub(super) fn set_caret(&mut self, p: TextPos, extend: bool) {
        let p = self.clamp(p);
        let anchor = if extend {
            self.sels[self.primary].anchor
        } else {
            p
        };
        self.sels = vec![Selection::new(anchor, p)];
        self.primary = 0;
    }

    /// Selects `from..to` (clamped, the caret at `to`); other cursors are
    /// dropped.
    pub(super) fn select(&mut self, from: TextPos, to: TextPos) {
        self.sels = vec![Selection::new(self.clamp(from), self.clamp(to))];
        self.primary = 0;
    }

    pub(super) fn select_all(&mut self) {
        let end = self.to_pos(self.rope.len_chars());
        self.select(TextPos::default(), end);
    }

    /// Sorts the cursors, merges overlapping ones and keeps the primary.
    pub(super) fn normalize_sels(&mut self) {
        let primary_caret = self.sels.get(self.primary).map(|s| s.caret);
        for s in &mut self.sels {
            s.anchor = clamp_pos(&self.rope, s.anchor);
            s.caret = clamp_pos(&self.rope, s.caret);
        }
        if self.sels.len() > 1 {
            let mut v = std::mem::take(&mut self.sels);
            v.sort_by_key(|s| s.range().start);
            let mut out: Vec<Selection> = Vec::with_capacity(v.len());
            for s in v {
                if let Some(last) = out.last_mut() {
                    let (lr, sr) = (last.range(), s.range());
                    if sr.start < lr.end
                        || sr.start == lr.start
                        || (sr.start == lr.end && (s.is_empty() || last.is_empty()))
                    {
                        let start = lr.start.min(sr.start);
                        let end = lr.end.max(sr.end);
                        let forward = last.caret >= last.anchor;
                        *last = if forward {
                            Selection::new(start, end)
                        } else {
                            Selection::new(end, start)
                        };
                        continue;
                    }
                }
                out.push(s);
            }
            self.sels = out;
        }
        if self.sels.len() > MAX_CURSORS {
            // Keep the window of cursors around the primary one.
            let p = primary_caret
                .and_then(|c| self.sels.iter().position(|s| s.range().touches(c)))
                .unwrap_or(0);
            let start = p
                .saturating_sub(MAX_CURSORS / 2)
                .min(self.sels.len() - MAX_CURSORS);
            self.sels.drain(..start);
            self.sels.truncate(MAX_CURSORS);
            self.cursor_limit_hit = true;
        } else if self.sels.len() < MAX_CURSORS {
            self.cursor_limit_hit = false;
        }
        if self.sels.is_empty() {
            self.sels.push(Selection::at(TextPos::default()));
        }
        self.primary = primary_caret
            .and_then(|c| self.sels.iter().position(|s| s.range().touches(c)))
            .unwrap_or(self.sels.len() - 1)
            .min(self.sels.len() - 1);
    }

    /// The cursors moved without an edit: merged, and the typing step ends.
    pub(super) fn cursors_moved(&mut self) {
        self.normalize_sels();
        self.history.open = false;
    }

    /// Starts an undo step (unless one is open). Another view's typing
    /// does not join the last step.
    pub(super) fn begin(&mut self, kind: EditKind) {
        if self.pending.is_none() {
            if self.editor != self.focus {
                self.editor = self.focus;
                self.history.open = false;
            }
            self.pending = Some(Pending {
                kind,
                before: self.sels.clone(),
                edits: Vec::new(),
            });
        }
    }

    /// Starts the step of an edit at every selection: typing over a
    /// selection does not join the previous typing.
    pub(super) fn begin_selection_edit(&mut self, kind: EditKind) {
        if kind != EditKind::Other && self.sels.iter().any(|s| !s.is_empty()) {
            self.history.open = false;
        }
        self.begin(kind);
    }

    /// Replaces characters `s..e` of the rope by `text`; the text removed.
    #[inline]
    fn splice(&mut self, s: usize, e: usize, text: &str) -> String {
        let removed = String::from(self.rope.slice(s..e));
        if e > s {
            self.rope.remove(s..e);
        }
        if !text.is_empty() {
            self.rope.insert(s, text);
        }
        removed
    }

    /// Applies one primitive replacement of characters `s..e` by `text`:
    /// the syntax tree, the markers, the folds, the other views' cursors
    /// and the decorations follow, and the open undo step records it.
    /// `None` for a change that changes nothing.
    pub(super) fn apply_primitive(&mut self, s: usize, e: usize, text: &str) -> Option<Change> {
        if s == e && text.is_empty() {
            return None;
        }
        self.touch();
        let sp = self.to_pos(s);
        let ep = self.to_pos(e);
        if let Some(syn) = &mut self.syntax {
            let sb = self.rope.char_to_byte(s);
            let eb = self.rope.char_to_byte(e);
            let p0 = tree_sitter::Point {
                row: sp.line,
                column: sb - self.rope.line_to_byte(sp.line),
            };
            let p1 = tree_sitter::Point {
                row: ep.line,
                column: eb - self.rope.line_to_byte(ep.line),
            };
            syn.edit(&highlight::input_edit(sb, eb, p0, p1, text));
        }
        self.hl_states.get_mut().truncate(sp.line + 1);
        let removed = self.splice(s, e, text);
        let ne = end_of_insert(sp, text);
        let n = text.chars().count();
        let change = Change {
            sp,
            ep,
            ne,
            s,
            e,
            n,
        };
        self.shift_markers(&change);
        if !self.parked.is_empty() {
            self.map_parked(sp, ep, ne);
        }
        let track = self.pending.is_some() && (sp.line != ep.line || sp.line != ne.line);
        let decorations_before = if track {
            self.snapshot_decorations()
        } else {
            Vec::new()
        };
        self.shift_decorations(sp, ep, ne);
        if self.pending.is_some() {
            let decorations = if decorations_before.is_empty() {
                None
            } else {
                Some(Box::new((decorations_before, self.snapshot_decorations())))
            };
            self.record(EditRecord {
                at: s,
                removed,
                inserted: text.to_string(),
                decorations,
            });
        }
        Some(change)
    }

    /// A primitive change of undo or redo: applied, then the tracked
    /// decoration layers as the step recorded them.
    pub(super) fn apply_restoring(
        &mut self,
        s: usize,
        e: usize,
        text: &str,
        restore: Option<&Snapshot>,
    ) -> Option<Change> {
        let change = self.apply_primitive(s, e, text);
        if let Some(snapshot) = restore {
            self.restore_decorations(snapshot);
        }
        change
    }

    /// Moves the document's markers through a primitive change.
    fn shift_markers(&mut self, c: &Change) {
        let Change {
            sp,
            ep,
            ne,
            s,
            e,
            n,
        } = *c;
        let map = |p: TextPos| map_pos(p, sp, ep, ne);
        for d in &mut self.diagnostics {
            d.range = TextRange::new(map(d.range.start), map(d.range.end));
            for r in d.related.iter_mut().filter(|r| r.file.is_none()) {
                r.range = TextRange::new(map(r.range.start), map(r.range.end));
            }
        }
        self.shift_range_marks(sp, ep, ne);
        self.inlay_hints.retain(|h| !(h.pos > sp && h.pos < ep));
        for h in &mut self.inlay_hints {
            h.pos = map(h.pos);
        }
        for (r, _) in &mut self.highlights {
            *r = TextRange::new(map(r.start), map(r.end));
        }
        if let Some(r) = &mut self.search_scope {
            *r = TextRange::new(map(r.start), map(r.end));
        }
        // Search matches: ones the edit touches are dropped until the next
        // refresh, later ones shift.
        if let Some(st) = &mut self.search {
            let lo = st.spans.partition_point(|m| m.1 <= s);
            let hi = st.spans.partition_point(|m| m.0 < e);
            let d = n as isize - (e - s) as isize;
            st.spans.drain(lo..hi);
            st.matches.drain(lo..hi);
            for (m, r) in st.spans[lo..].iter_mut().zip(&mut st.matches[lo..]) {
                *m = ((m.0 as isize + d) as usize, (m.1 as isize + d) as usize);
                *r = TextRange::new(map(r.start), map(r.end));
            }
            let len = st.spans.len();
            st.current = st.current.and_then(|c| match c {
                c if c < lo => Some(c),
                c if c >= hi => Some(c - (hi - lo)),
                _ => (len > 0).then(|| lo.min(len - 1)),
            });
        }
        // Semantic tokens: spans before the edit stay, spans after it on
        // its last line follow it, spans it touches are dropped until the
        // next set, lines below shift.
        let line_delta = ne.line as isize - ep.line as isize;
        let lo = self.semantic.partition_point(|t| t.line < sp.line);
        let hi = self.semantic.partition_point(|t| t.line <= ep.line);
        let mut keep = Vec::with_capacity(hi - lo);
        for t in &self.semantic[lo..hi] {
            if t.line == sp.line && t.start + t.len <= sp.col {
                keep.push(*t);
            } else if t.line == ep.line && t.start >= ep.col {
                keep.push(SemanticSpan {
                    line: ne.line,
                    start: ne.col + (t.start - ep.col),
                    ..*t
                });
            }
        }
        let kept = keep.len();
        self.semantic.splice(lo..hi, keep);
        if line_delta != 0 {
            for t in &mut self.semantic[lo + kept..] {
                t.line = (t.line as isize + line_delta) as usize;
            }
        }
        if line_delta != 0 || sp.line != ep.line {
            self.shift_folds(sp, ep, line_delta);
        }
    }

    /// After the text changed: the version, the syntax tree, and what
    /// waits for a pause in typing.
    pub(super) fn text_changed(&mut self) {
        self.touch();
        self.version += 1;
        if let Some(s) = &mut self.syntax {
            s.reparse(&self.rope);
        }
        // Folds and matches were shifted through the edit; the whole-text
        // recomputation waits for a pause in typing.
        self.folds_stale = true;
        self.search_stale = self.search.is_some();
        self.last_change = Instant::now();
    }

    /// Records a primitive change in the open undo step, if any.
    #[inline]
    fn record(&mut self, rec: EditRecord) {
        if let Some(p) = &mut self.pending {
            p.edits.push(rec);
        }
    }

    /// Ends the open undo step: `None` without one, else whether it changed
    /// the text (then it is in the history). The cursors are merged.
    pub(super) fn end_step(&mut self) -> Option<bool> {
        let p = self.pending.take()?;
        self.normalize_sels();
        if p.edits.is_empty() {
            return Some(false);
        }
        self.history
            .push(p.edits, p.before, self.sels.clone(), p.kind);
        Some(true)
    }

    /// The cursors after the plans were applied (`post`: where each
    /// replacement starts now).
    pub(super) fn place_after_edit(&mut self, plans: &[Plan], post: Vec<usize>) {
        let total = self.rope.len_chars() as isize;
        self.sels = plans
            .iter()
            .zip(post)
            .map(|(p, start)| {
                let a = (start as isize + p.3).clamp(0, total) as usize;
                let c = (start as isize + p.4).clamp(0, total) as usize;
                Selection::new(char_to_pos(&self.rope, a), char_to_pos(&self.rope, c))
            })
            .collect();
        self.primary = self.primary.min(self.sels.len() - 1);
    }

    /// The anchor and caret of every cursor of `sels` as character offsets.
    pub(super) fn cursor_offsets(&self, sels: &[Selection]) -> Vec<(usize, usize)> {
        sels.iter()
            .map(|s| (self.to_char(s.anchor), self.to_char(s.caret)))
            .collect()
    }

    /// Moves the focused cursors (`offs`, taken before the edits) through
    /// sorted edits `(start, end, new_len)`; `right`: a cursor at an
    /// insertion point moves past it.
    pub(super) fn map_cursors(
        &mut self,
        offs: Vec<(usize, usize)>,
        sorted: &[(usize, usize, usize)],
        right: bool,
    ) {
        for (sel, (a, c)) in self.sels.iter_mut().zip(offs) {
            let na = map_offset(a, sorted, right);
            let nc = if a == c {
                na
            } else {
                map_offset(c, sorted, right)
            };
            *sel = Selection::new(char_to_pos(&self.rope, na), char_to_pos(&self.rope, nc));
        }
    }

    /// Takes the last undo step (dropping any open one).
    pub(super) fn take_undo(&mut self) -> Option<UndoGroup> {
        let g = self.history.undo.pop()?;
        self.pending = None;
        Some(g)
    }

    /// After undoing `g`: its cursors back, and it can be redone.
    pub(super) fn finish_undo(&mut self, g: UndoGroup) {
        self.sels = g.before.clone();
        self.history.redo.push(g);
        self.history.open = false;
        self.normalize_sels();
    }

    /// Takes the last undone step (dropping any open one).
    pub(super) fn take_redo(&mut self) -> Option<UndoGroup> {
        let g = self.history.redo.pop()?;
        self.pending = None;
        Some(g)
    }

    /// After redoing `g`: its cursors back, and it can be undone.
    pub(super) fn finish_redo(&mut self, g: UndoGroup) {
        self.sels = g.after.clone();
        self.history.undo.push(g);
        self.history.open = false;
        self.normalize_sels();
    }

    /// The document's own `CodeEdit::edit_selections`: one step editing
    /// every selection by its plan.
    fn edit_selections(&mut self, kind: EditKind, f: impl Fn(&Self, Selection) -> Plan) {
        self.normalize_sels();
        let plans: Vec<Plan> = self.sels.iter().map(|s| f(self, *s)).collect();
        let edits = trimmed_edits(&plans);
        self.begin_selection_edit(kind);
        let (order, post) = edit_order(&edits);
        for &i in order.iter().rev() {
            let (s, e, t) = &edits[i];
            self.apply_primitive(*s, *e, t);
        }
        self.place_after_edit(&plans, post);
        if self.end_step() == Some(true) {
            self.text_changed();
        }
    }

    // ---- language and markers --------------------------------------------

    pub fn language(&self) -> CodeLanguage {
        self.language
    }

    /// Highlights (and folds) the text as `l`.
    pub fn set_language(&mut self, l: CodeLanguage) {
        if l == self.language {
            return;
        }
        self.touch();
        self.language = l;
        self.syntax = l.def().map(|def| {
            let mut s = Syntax::new(def);
            s.parse_full(&self.rope);
            s
        });
        self.hl_states.get_mut().clear();
        if !self.lsp_folds {
            self.folds.clear();
            self.refresh_default_folds();
        }
    }

    /// Uses `h` instead of the built-in highlighter of the language.
    pub(super) fn set_highlighter(&mut self, h: Option<Box<dyn Highlighter>>) {
        self.touch();
        self.custom_highlighter = h;
        self.hl_states.get_mut().clear();
    }

    /// Whether the language has a grammar but the text is shown uncolored.
    pub(super) fn highlighting_suspended(&self) -> bool {
        self.custom_highlighter.is_none() && self.syntax.as_ref().is_some_and(|s| s.is_suspended())
    }

    /// Shows diagnostics; they follow the edits.
    pub fn set_diagnostics(&mut self, mut d: Vec<EditorDiagnostic>) {
        for x in &mut d {
            x.range = x.range.ordered();
        }
        d.sort_by_key(|x| (x.range.start, x.severity as u8));
        self.diagnostics = d;
        self.touch();
    }

    pub fn diagnostics(&self) -> &[EditorDiagnostic] {
        &self.diagnostics
    }

    /// The diagnostics whose range contains (or, when empty, touches) `p`.
    pub(super) fn diagnostics_at(&self, p: TextPos) -> impl Iterator<Item = &EditorDiagnostic> {
        self.diagnostics.iter().filter(move |d| {
            d.range.contains(p) || (d.range.touches(p) && (d.range.is_empty() || d.range.end == p))
        })
    }

    /// Semantic tokens for text `version`; ignored (`false`) when the text
    /// has changed since.
    pub(super) fn set_semantic_tokens(
        &mut self,
        version: u64,
        mut tokens: Vec<SemanticSpan>,
    ) -> bool {
        if version != self.version {
            return false;
        }
        tokens.sort_by_key(|t| (t.line, t.start));
        self.semantic = tokens;
        self.semantic_rev += 1;
        self.touch();
        true
    }

    /// Inlay hints for text `version`; ignored (`false`) when stale.
    pub(super) fn set_inlay_hints(&mut self, version: u64, mut hints: Vec<InlayHint>) -> bool {
        if version != self.version {
            return false;
        }
        hints.sort_by_key(|h| h.pos);
        self.inlay_hints = hints;
        self.touch();
        true
    }

    /// Document highlights (references of the symbol at a caret).
    pub(super) fn set_highlights(&mut self, h: Vec<(TextRange, HighlightKind)>) {
        self.highlights = h;
        self.touch();
    }

    /// The inlay hints on `line`.
    pub(super) fn hints_on_line(&self, line: usize) -> &[InlayHint] {
        let lo = self.inlay_hints.partition_point(|h| h.pos.line < line);
        let hi = self.inlay_hints.partition_point(|h| h.pos.line <= line);
        &self.inlay_hints[lo..hi]
    }
}
