//! Text storage helpers over a [`ropey::Rope`]: positions and ranges in
//! characters, line access, newline and tab normalization, and the
//! edit-based undo history.

use std::borrow::Cow;

use ropey::Rope;

/// A caret position: line and column, in characters (0-based).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextPos {
    pub line: usize,
    pub col: usize,
}

impl TextPos {
    pub fn new(line: usize, col: usize) -> Self {
        TextPos { line, col }
    }
}

/// A range of text, `start` to `end` (end exclusive), in characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextRange {
    pub start: TextPos,
    pub end: TextPos,
}

impl TextRange {
    pub fn new(start: TextPos, end: TextPos) -> Self {
        TextRange { start, end }
    }
    /// The empty range at `p`.
    pub fn empty(p: TextPos) -> Self {
        TextRange { start: p, end: p }
    }
    /// A range on one line, columns `a..b`.
    pub fn on_line(line: usize, a: usize, b: usize) -> Self {
        TextRange {
            start: TextPos::new(line, a),
            end: TextPos::new(line, b),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
    /// The same range with `start <= end`.
    pub fn ordered(self) -> Self {
        if self.end < self.start {
            TextRange {
                start: self.end,
                end: self.start,
            }
        } else {
            self
        }
    }
    /// `start <= p < end`.
    pub fn contains(&self, p: TextPos) -> bool {
        self.start <= p && p < self.end
    }
    /// `start <= p <= end`.
    pub fn touches(&self, p: TextPos) -> bool {
        self.start <= p && p <= self.end
    }
    pub fn is_single_line(&self) -> bool {
        self.start.line == self.end.line
    }
    /// Whether the two ranges share at least one character.
    pub fn overlaps(&self, o: &TextRange) -> bool {
        self.start < o.end && o.start < self.end
    }
}

/// A character that is a line break to other software but not to the
/// editor: it stays in its line and is drawn as a placeholder.
pub(crate) fn is_foreign_break(c: char) -> bool {
    matches!(c, '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Normalizes line breaks to `\n` (CR LF and lone CR). Form feed, VT, NEL,
/// U+2028 and U+2029 are ordinary characters (the rope counts only `\n`).
pub(crate) fn normalize_newlines(s: &str) -> Cow<'_, str> {
    if !s.contains('\r') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push('\n');
            }
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// A blank in indentation: a space or a tab.
pub(crate) fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// The cells character `c` takes when it starts at visual column `vcol`
/// (a tab goes to the next stop; `width` is the width of any other).
pub(crate) fn cells_at(c: char, vcol: usize, tab_width: usize, width: usize) -> usize {
    if c == '\t' {
        let tw = tab_width.max(1);
        tw - vcol % tw
    } else {
        width
    }
}

/// The visual column (tab stops of `tab_width`, characters one cell) of
/// character column `col` of `text`.
pub(crate) fn visual_col(text: &str, col: usize, tab_width: usize) -> usize {
    visual_col_by(text, col, tab_width, |_| 1)
}

/// [`visual_col`] with the cells of each character other than a tab given by `width`.
pub(crate) fn visual_col_by(
    text: &str,
    col: usize,
    tab_width: usize,
    width: impl Fn(char) -> usize,
) -> usize {
    let mut v = 0;
    for c in text.chars().take(col) {
        v += cells_at(c, v, tab_width, width(c));
    }
    v
}

/// The character column of `text` that visual column `vcol` falls in (the
/// line's length past its end; the next character when inside a tab).
pub(crate) fn col_of_visual(text: &str, vcol: usize, tab_width: usize) -> usize {
    col_of_visual_by(text, vcol, tab_width, |_| 1)
}

/// [`col_of_visual`] with the cells of each character other than a tab given by `width` (a zero-width character
/// is never the target: the column after it).
pub(crate) fn col_of_visual_by(
    text: &str,
    vcol: usize,
    tab_width: usize,
    width: impl Fn(char) -> usize,
) -> usize {
    let mut v = 0;
    for (i, c) in text.chars().enumerate() {
        let n = cells_at(c, v, tab_width, width(c));
        if vcol < v + n {
            // Inside a tab: the nearer side.
            return if c == '\t' && vcol - v > n / 2 {
                i + 1
            } else {
                i
            };
        }
        v += n;
    }
    text.chars().count()
}

/// The visual width of the blanks a line starts with.
pub(crate) fn leading_cols(text: &str, tab_width: usize) -> usize {
    let mut v = 0;
    for c in text.chars() {
        if !is_blank(c) {
            break;
        }
        v += cells_at(c, v, tab_width, 1);
    }
    v
}

/// Expands tabs to spaces at tab stops of `tab_width`, per line.
pub(crate) fn expand_tabs(s: &str, tab_width: usize) -> Cow<'_, str> {
    if !s.contains('\t') {
        return Cow::Borrowed(s);
    }
    let tw = tab_width.max(1);
    let mut out = String::with_capacity(s.len() + 16);
    let mut col = 0;
    for c in s.chars() {
        match c {
            '\t' => {
                let n = tw - col % tw;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\n' => {
                out.push('\n');
                col = 0;
            }
            c => {
                out.push(c);
                col += 1;
            }
        }
    }
    Cow::Owned(out)
}

/// The number of characters of `line`, without its line break.
pub(crate) fn line_len(rope: &Rope, line: usize) -> usize {
    if line >= rope.len_lines() {
        return 0;
    }
    let s = rope.line(line);
    let n = s.len_chars();
    if n > 0 && s.char(n - 1) == '\n' {
        n - 1
    } else {
        n
    }
}

/// `line` as a string, without its line break.
pub(crate) fn line_string(rope: &Rope, line: usize) -> String {
    if line >= rope.len_lines() {
        return String::new();
    }
    let s = rope.line(line);
    let mut t = String::from(s);
    if t.ends_with('\n') {
        t.pop();
    }
    t
}

/// Clamps `p` to an existing position.
pub(crate) fn clamp_pos(rope: &Rope, p: TextPos) -> TextPos {
    let line = p.line.min(rope.len_lines().saturating_sub(1));
    TextPos::new(line, p.col.min(line_len(rope, line)))
}

/// The character index of `p` (clamped).
pub(crate) fn pos_to_char(rope: &Rope, p: TextPos) -> usize {
    let p = clamp_pos(rope, p);
    rope.line_to_char(p.line) + p.col
}

/// The position of character index `i` (clamped).
pub(crate) fn char_to_pos(rope: &Rope, i: usize) -> TextPos {
    let i = i.min(rope.len_chars());
    let line = rope.char_to_line(i);
    TextPos::new(line, i - rope.line_to_char(line))
}

/// Whether `c` is part of an identifier-like word.
pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where `text` ends when inserted at `start`.
pub(crate) fn end_of_insert(start: TextPos, text: &str) -> TextPos {
    match text.rfind('\n') {
        Some(i) => TextPos::new(
            start.line + text.matches('\n').count(),
            text[i + 1..].chars().count(),
        ),
        None => TextPos::new(start.line, start.col + text.chars().count()),
    }
}

/// One caret with its selection anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: TextPos,
    pub caret: TextPos,
    /// The column vertical movement tries to keep.
    pub want_col: Option<usize>,
    /// `want_col` is a pixel x (word-wrap movement), not a visual column (EDITOR-16).
    pub want_px: bool,
}

impl Selection {
    pub fn at(p: TextPos) -> Self {
        Selection {
            anchor: p,
            caret: p,
            want_col: None,
            want_px: false,
        }
    }
    pub fn new(anchor: TextPos, caret: TextPos) -> Self {
        Selection {
            anchor,
            caret,
            want_col: None,
            want_px: false,
        }
    }
    pub fn range(&self) -> TextRange {
        TextRange::new(self.anchor, self.caret).ordered()
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.caret
    }
}

/// What kind of change an undo step is; consecutive typing (or deleting)
/// is merged into one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    Typing,
    Deleting,
    Other,
}

/// One primitive change: at character `at`, `removed` was replaced by
/// `inserted`.
#[derive(Clone, Debug)]
pub(crate) struct EditRecord {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
    pub decorations: Option<Box<super::decoration_history::Change>>,
}

/// One undo step: the primitive changes in the order they were applied,
/// and the selections before and after.
#[derive(Clone, Debug)]
pub(crate) struct UndoGroup {
    pub id: u64,
    pub edits: Vec<EditRecord>,
    pub before: Vec<Selection>,
    pub after: Vec<Selection>,
    pub kind: EditKind,
}

/// The undo and redo stacks plus the save point.
#[derive(Debug)]
pub(crate) struct History {
    pub undo: Vec<UndoGroup>,
    pub redo: Vec<UndoGroup>,
    next_id: u64,
    /// The id of the state that was saved (`0`: the loaded text).
    pub saved: u64,
    /// Whether the next typing step may join the last one.
    pub open: bool,
    /// The most bytes of text the undo steps may hold (the oldest steps go first).
    pub max_bytes: usize,
    /// A macro replay is running: the oldest steps stay until it has merged its own steps into
    /// one (FEATA-29), so one Undo returns to the text before it.
    pub limit_suspended: bool,
}

/// The most cursors kept (Select All Matches and the like stop here; EDITOR-24).
pub(crate) const MAX_CURSORS: usize = 10_000;
/// How many undo steps are kept.
const UNDO_LIMIT: usize = 2000;
/// How many bytes of removed and inserted text the undo steps keep.
const UNDO_BYTES: usize = 64 * 1024 * 1024;

impl Default for History {
    fn default() -> Self {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
            next_id: 1,
            saved: 0,
            open: false,
            max_bytes: UNDO_BYTES,
            limit_suspended: false,
        }
    }
}

impl History {
    /// The id of the current state.
    pub fn current(&self) -> u64 {
        self.undo.last().map_or(0, |g| g.id)
    }
    pub fn modified(&self) -> bool {
        self.current() != self.saved
    }
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.saved = 0;
        self.open = false;
    }
    /// Records a step, merging consecutive typing.
    pub fn push(
        &mut self,
        edits: Vec<EditRecord>,
        before: Vec<Selection>,
        after: Vec<Selection>,
        kind: EditKind,
    ) {
        if edits.is_empty() {
            return;
        }
        self.redo.clear();
        let saved = self.saved;
        if kind != EditKind::Other
            && self.open
            && let Some(last) = self.undo.last_mut()
            && last.kind == kind
            && last.id != saved
        {
            last.edits.extend(edits);
            last.after = after;
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.undo.push(UndoGroup {
            id,
            edits,
            before,
            after,
            kind,
        });
        if !self.limit_suspended {
            self.trim();
        }
        self.open = kind != EditKind::Other;
    }

    /// Drops the oldest steps beyond the step limit and the byte budget.
    pub fn trim(&mut self) {
        while self.undo.len() > UNDO_LIMIT {
            self.drop_oldest();
        }
        // Whole-file replacements and big pastes: keep the newest steps within a byte budget.
        if self.undo.len() > 1 {
            let mut total = self.undo_bytes();
            while self.undo.len() > 1 && total > self.max_bytes {
                total -= group_bytes(&self.undo[0]);
                self.drop_oldest();
            }
        }
    }

    /// The bytes of text the undo steps hold.
    pub fn undo_bytes(&self) -> usize {
        self.undo.iter().map(group_bytes).sum()
    }

    /// Drops the oldest undo step. The oldest state reachable by undo (id 0) is now the one
    /// after the dropped step: the save point moves with it, or becomes unreachable when it
    /// was the state before.
    fn drop_oldest(&mut self) {
        let dropped = self.undo.remove(0);
        if self.saved == dropped.id {
            self.saved = 0;
        } else if self.saved == 0 {
            self.saved = u64::MAX;
        }
    }
}

fn group_bytes(g: &UndoGroup) -> usize {
    g.edits
        .iter()
        .map(|e| e.removed.len() + e.inserted.len() + 48)
        .sum::<usize>()
        + 64
}

#[cfg(test)]
mod tests {

    #[test]
    fn visual_columns_follow_tab_stops() {
        assert_eq!(visual_col("\tx", 1, 4), 4);
        assert_eq!(visual_col("ab\tc", 3, 4), 4);
        assert_eq!(visual_col("ab\tc", 4, 4), 5);
        assert_eq!(col_of_visual("\tx", 6, 8), 1, "past the middle of the tab");
        assert_eq!(col_of_visual("\tx", 2, 8), 0, "before it");
        assert_eq!(col_of_visual("ab\tc", 2, 4), 2);
        assert_eq!(col_of_visual("ab\tc", 99, 4), 4);
        assert_eq!(leading_cols("\t  x", 4), 6);
        assert_eq!(leading_cols("x", 4), 0);
        assert!(is_blank('\t') && is_blank(' ') && !is_blank('x'));
    }
    use super::*;

    #[test]
    fn positions_and_lines() {
        let r = Rope::from_str("ab\ncde\n");
        assert_eq!(r.len_lines(), 3);
        assert_eq!(
            (line_len(&r, 0), line_len(&r, 1), line_len(&r, 2)),
            (2, 3, 0)
        );
        assert_eq!(pos_to_char(&r, TextPos::new(1, 2)), 5);
        assert_eq!(pos_to_char(&r, TextPos::new(1, 99)), 6);
        assert_eq!(char_to_pos(&r, 6), TextPos::new(1, 3));
        assert_eq!(char_to_pos(&r, 7), TextPos::new(2, 0));
        assert_eq!(line_string(&r, 1), "cde");
        assert_eq!(normalize_newlines("a\r\nb\rc"), "a\nb\nc");
        assert_eq!(normalize_newlines("a\u{0C}b\u{2028}c"), "a\u{0C}b\u{2028}c");
        assert_eq!(expand_tabs("\tx\n a\tb", 4), "    x\n a  b");
        assert_eq!(
            end_of_insert(TextPos::new(2, 3), "ab\ncd"),
            TextPos::new(3, 2)
        );
        assert_eq!(end_of_insert(TextPos::new(2, 3), "ab"), TextPos::new(2, 5));
    }

    // Ticket EDITOR-20.
    #[test]
    fn undo_steps_stay_within_a_byte_budget() {
        let mut h = History {
            max_bytes: 1_000_000,
            ..History::default()
        };
        for _ in 0..10 {
            h.push(
                vec![EditRecord {
                    at: 0,
                    removed: String::new(),
                    inserted: "x".repeat(400_000),
                    decorations: None,
                }],
                vec![],
                vec![],
                EditKind::Other,
            );
        }
        assert!(h.undo_bytes() <= 1_000_000, "{}", h.undo_bytes());
        assert!(!h.undo.is_empty());
        assert!(h.modified(), "the loaded text is no longer reachable");
    }

    #[test]
    fn history_tracks_the_save_point() {
        let mut h = History::default();
        assert!(!h.modified());
        let rec = || {
            vec![EditRecord {
                at: 0,
                removed: String::new(),
                inserted: "a".into(),
                decorations: None,
            }]
        };
        h.push(rec(), vec![], vec![], EditKind::Typing);
        h.push(rec(), vec![], vec![], EditKind::Typing);
        assert_eq!(h.undo.len(), 1, "typing coalesces");
        assert!(h.modified());
        h.saved = h.current();
        h.push(rec(), vec![], vec![], EditKind::Typing);
        assert_eq!(h.undo.len(), 2, "a saved step is never extended");
    }

    #[test]
    fn dropping_old_steps_keeps_the_save_point_honest() {
        let mut h = History::default();
        let rec = || {
            vec![EditRecord {
                at: 0,
                removed: String::new(),
                inserted: "a".into(),
                decorations: None,
            }]
        };
        for _ in 0..=UNDO_LIMIT {
            h.push(rec(), vec![], vec![], EditKind::Other);
        }
        assert_eq!(h.undo.len(), UNDO_LIMIT);
        // Undoing everything no longer reaches the loaded text.
        h.undo.clear();
        assert!(h.modified());
    }
}
