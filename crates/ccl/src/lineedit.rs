//! A single line of editable text, drawn by its control: the caret, the
//! selection, word moves, the clipboard and horizontal scrolling.  The
//! custom-drawn editors (`MaskEdit`, the date and time pickers, the value
//! list's cells) share it, so they edit alike on every widgetset.

use std::cell::Cell;

use crate::app::App;
use crate::controls::EditCommand;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::types::*;

crate::ccl_enum! {
    /// `CharCase` (`TEditCharCase`): what typed and pasted text becomes.
    #[derive(Default)]
    pub enum EditCharCase {
        #[default]
        Normal => "ecNormal",
        UpperCase => "ecUpperCase",
        LowerCase => "ecLowerCase",
    }
}

impl EditCharCase {
    /// `s` in this case.
    pub fn apply(self, s: &str) -> String {
        match self {
            EditCharCase::Normal => s.to_string(),
            EditCharCase::UpperCase => s.to_uppercase(),
            EditCharCase::LowerCase => s.to_lowercase(),
        }
    }
}

/// The text and selection before a change (an undo step).
#[derive(Clone, Debug, Default)]
struct Snapshot {
    text: Vec<char>,
    caret: usize,
    anchor: usize,
}

/// The most undo steps kept.
const UNDO_LIMIT: usize = 100;
/// The most bytes (4 per character) the undo steps may hold.
const UNDO_BYTES: usize = 32 * 1024 * 1024;

/// What a key did to the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineChange {
    /// Not a key the line takes.
    Ignored,
    /// The caret or the selection moved.
    Moved,
    /// The text changed.
    Changed,
}

#[derive(Debug, Default)]
pub struct LineEditor {
    text: Vec<char>,
    /// The caret, as a char index.
    pub caret: usize,
    /// The other end of the selection (`== caret`: none).
    pub anchor: usize,
    /// The most characters (0: no limit).
    pub max_length: usize,
    pub read_only: bool,
    /// Shown instead of each character (`PasswordChar`).
    pub password: Option<char>,
    /// `CharCase`: typed and pasted text is turned into this case.
    pub char_case: EditCharCase,
    /// `NumbersOnly`: only digits can be typed or pasted.
    pub numbers_only: bool,
    /// Line breaks are kept (a memo's model); otherwise they are dropped.
    pub multi_line: bool,
    /// `Modified`: the user changed the text since it was last set.
    pub modified: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Where the last typed character left the caret: the next one joins
    /// its undo step.
    typing_at: Option<usize>,
    /// Pixels scrolled off at the left (kept by `paint`).
    scroll: Cell<i32>,
    /// The caret's rectangle as last painted (for an input method's window).
    caret_rect: Cell<Option<Rect>>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl LineEditor {
    pub fn new(text: &str) -> Self {
        let mut e = LineEditor::default();
        e.set_text(text);
        e
    }
    /// An empty editor that keeps line breaks (a memo's model).
    pub fn multi_line() -> Self {
        LineEditor {
            multi_line: true,
            ..LineEditor::default()
        }
    }
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }
    /// The caret's rectangle as of the last paint, in the painted canvas' coordinates.
    pub fn caret_rect(&self) -> Option<Rect> {
        self.caret_rect.get()
    }
    pub fn chars(&self) -> &[char] {
        &self.text
    }
    pub fn len(&self) -> usize {
        self.text.len()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    /// Replaces the text (as `Text :=`): the caret goes to the end, the
    /// undo history is cleared and `Modified` is reset.
    pub fn set_text(&mut self, s: &str) {
        self.replace_text(s);
        self.caret = self.text.len();
        self.anchor = self.caret;
        self.clear_undo();
        self.modified = false;
    }
    /// Replaces the text keeping the undo history (a control's own edit,
    /// after [`checkpoint`](Self::checkpoint)); the caret is clamped.
    /// `MaxLength` limits typing only, as in the VCL.
    pub fn replace_text(&mut self, s: &str) {
        self.text = if self.multi_line {
            s.replace("\r\n", "\n")
                .chars()
                .filter(|c| *c != '\r')
                .collect()
        } else {
            s.chars().filter(|c| *c != '\n' && *c != '\r').collect()
        };
        self.caret = self.caret.min(self.text.len());
        self.anchor = self.anchor.min(self.text.len());
    }
    /// A text changed outside (by a native edit): an undo step (typing
    /// joins the one before), the caret after the changed part.
    pub fn record_text(&mut self, s: &str) {
        let new: Vec<char> = if self.multi_line {
            s.replace("\r\n", "\n").chars().collect()
        } else {
            s.chars().collect()
        };
        if new == self.text {
            return;
        }
        let pre = self
            .text
            .iter()
            .zip(&new)
            .take_while(|(a, b)| a == b)
            .count();
        let suf = self.text[pre..]
            .iter()
            .rev()
            .zip(new[pre..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let typed = new.len() == self.text.len() + 1
            && self.typing_at == Some(pre)
            && !new[pre].is_whitespace();
        if !typed {
            self.checkpoint();
        }
        let caret = new.len() - suf;
        self.text = new;
        self.caret = caret;
        self.anchor = caret;
        self.typing_at = (caret == pre + 1).then_some(caret);
        self.modified = true;
    }

    // ---- undo -------------------------------------------------------------

    /// Starts an undo step: the text and selection as they are now.
    pub fn checkpoint(&mut self) {
        self.undo.push(Snapshot {
            text: self.text.clone(),
            caret: self.caret,
            anchor: self.anchor,
        });
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        while self.undo.len() > 1 && self.undo_bytes() > UNDO_BYTES {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing_at = None;
    }
    /// The bytes the undo steps hold.
    fn undo_bytes(&self) -> usize {
        self.undo.iter().map(|s| s.text.len() * 4).sum()
    }
    /// `CanUndo`.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// `ClearUndo`.
    pub fn clear_undo(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.typing_at = None;
    }
    fn swap_with(&mut self, snap: Snapshot) -> Snapshot {
        let cur = Snapshot {
            text: std::mem::replace(&mut self.text, snap.text),
            caret: self.caret,
            anchor: self.anchor,
        };
        self.caret = snap.caret.min(self.text.len());
        self.anchor = snap.anchor.min(self.text.len());
        self.typing_at = None;
        self.modified = true;
        cur
    }
    /// `Undo`: back one step; `false` when there is none.
    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo.pop() else {
            return false;
        };
        let cur = self.swap_with(snap);
        self.redo.push(cur);
        true
    }
    /// Redoes the last undone step.
    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo.pop() else {
            return false;
        };
        let cur = self.swap_with(snap);
        self.undo.push(cur);
        true
    }

    // ---- selection and clipboard --------------------------------------------

    /// Selects `len` chars from `start` (`SelStart`/`SelLength`), the caret
    /// at the end.
    pub fn set_selection(&mut self, start: usize, len: usize) {
        let n = self.text.len();
        self.anchor = start.min(n);
        self.caret = start.saturating_add(len).min(n);
        self.typing_at = None;
    }
    /// `SelText := s`: replaces the selection (one undo step).
    pub fn replace_selection(&mut self, s: &str) -> bool {
        if self.read_only {
            return false;
        }
        self.checkpoint();
        self.insert(s)
    }
    /// `ClearSelection`.
    pub fn clear_selection(&mut self) -> bool {
        if self.read_only || !self.has_selection() {
            return false;
        }
        self.checkpoint();
        self.delete_selection();
        self.modified = true;
        true
    }
    /// `CopyToClipboard` (not from a password edit).
    pub fn copy(&self, app: &mut App) -> bool {
        if !self.has_selection() || self.password.is_some() {
            return false;
        }
        app.set_clipboard_text(&self.selected_text());
        true
    }
    /// `CutToClipboard`.
    pub fn cut(&mut self, app: &mut App) -> bool {
        if self.read_only || self.password.is_some() || !self.has_selection() {
            return false;
        }
        app.set_clipboard_text(&self.selected_text());
        self.clear_selection()
    }
    /// `PasteFromClipboard` (a single-line edit takes the first line).
    pub fn paste(&mut self, app: &mut App) -> bool {
        if self.read_only {
            return false;
        }
        let t = app.clipboard_text();
        let t = if self.multi_line {
            t
        } else {
            t.lines().next().unwrap_or_default().to_string()
        };
        if t.is_empty() {
            return false;
        }
        self.replace_selection(&t)
    }
    /// Whether [`command`](Self::command) can run `cmd` now.
    pub fn command_enabled(&self, cmd: EditCommand) -> bool {
        let sel = self.has_selection();
        let secret = self.password.is_some();
        match cmd {
            EditCommand::Copy => sel && !secret,
            EditCommand::Cut => sel && !secret && !self.read_only,
            EditCommand::Delete => sel && !self.read_only,
            EditCommand::Paste => !self.read_only,
            EditCommand::SelectAll => !self.text.is_empty(),
            EditCommand::Undo => self.can_undo() && !self.read_only,
            EditCommand::Redo => self.can_redo() && !self.read_only,
        }
    }
    /// Runs an edit command (the standard edit actions): `Changed` when
    /// the text changed, `Moved` when only the selection did, `Ignored`
    /// when it could not run.
    pub fn command(&mut self, app: &mut App, cmd: EditCommand) -> LineChange {
        if !self.command_enabled(cmd) {
            return LineChange::Ignored;
        }
        let changed = match cmd {
            EditCommand::Copy => {
                return if self.copy(app) {
                    LineChange::Moved
                } else {
                    LineChange::Ignored
                };
            }
            EditCommand::SelectAll => {
                self.select_all();
                return LineChange::Moved;
            }
            EditCommand::Cut => self.cut(app),
            EditCommand::Paste => self.paste(app),
            EditCommand::Delete => self.clear_selection(),
            EditCommand::Undo => self.undo(),
            EditCommand::Redo => self.redo(),
        };
        if changed {
            LineChange::Changed
        } else {
            LineChange::Ignored
        }
    }
    /// What may be inserted of `s`: `CharCase`, `NumbersOnly`, line breaks.
    fn filtered(&self, s: &str) -> Vec<char> {
        let ml = self.multi_line;
        self.char_case
            .apply(s)
            .replace("\r\n", "\n")
            .chars()
            .filter(|c| {
                if *c == '\n' || *c == '\t' {
                    ml
                } else {
                    !c.is_control()
                }
            })
            .filter(|c| !self.numbers_only || c.is_ascii_digit() || (ml && *c == '\n'))
            .collect()
    }
    /// The selection as `start..end`.
    pub fn selection(&self) -> (usize, usize) {
        // `caret` and `anchor` are public: clamp, so a stale value cannot
        // slice past the text.
        let n = self.text.len();
        (
            self.caret.min(self.anchor).min(n),
            self.caret.max(self.anchor).min(n),
        )
    }
    pub fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }
    pub fn selected_text(&self) -> String {
        let (a, b) = self.selection();
        self.text[a..b].iter().collect()
    }
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }
    /// Puts the caret at `pos` (extending the selection when `extend`).
    pub fn move_to(&mut self, pos: usize, extend: bool) {
        self.typing_at = None;
        self.caret = pos.min(self.text.len());
        if !extend {
            self.anchor = self.caret;
        }
    }
    fn delete_selection(&mut self) -> bool {
        let (a, b) = self.selection();
        if a == b {
            return false;
        }
        self.text.drain(a..b);
        self.caret = a;
        self.anchor = a;
        true
    }
    /// Types `s` over the selection (as far as `MaxLength` allows).
    pub fn insert(&mut self, s: &str) -> bool {
        if self.read_only {
            return false;
        }
        self.clamp();
        let had = self.delete_selection();
        if had {
            self.modified = true;
        }
        let mut chars = self.filtered(s);
        if self.max_length > 0 {
            chars.truncate(self.max_length.saturating_sub(self.text.len()));
        }
        if chars.is_empty() {
            return had;
        }
        let n = chars.len();
        self.text.splice(self.caret..self.caret, chars);
        self.caret += n;
        self.anchor = self.caret;
        self.modified = true;
        true
    }
    /// Keeps the public `caret` and `anchor` inside the text, so a stale
    /// value cannot index past it.
    fn clamp(&mut self) {
        let n = self.text.len();
        self.caret = self.caret.min(n);
        self.anchor = self.anchor.min(n);
    }
    fn word_left(&self, from: usize) -> usize {
        if self.password.is_some() {
            return 0;
        }
        let mut i = from;
        while i > 0 && !is_word(self.text[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(self.text[i - 1]) {
            i -= 1;
        }
        i
    }
    fn word_right(&self, from: usize) -> usize {
        if self.password.is_some() {
            return self.text.len();
        }
        let mut i = from;
        while i < self.text.len() && is_word(self.text[i]) {
            i += 1;
        }
        while i < self.text.len() && !is_word(self.text[i]) {
            i += 1;
        }
        i
    }
    /// A key: moves, deletes, the clipboard (Ctrl+C/X/V, Shift+Del,
    /// Shift+Ins, Ctrl+Ins) and Ctrl+A.
    /// The caret column one grapheme cluster back (EDITOR-12).
    fn prev_cluster(&self, at: usize) -> usize {
        crate::graphemes::prev_boundary_by(self.text.len(), |i| self.text[i], at)
    }

    /// The caret column one grapheme cluster forward.
    fn next_cluster(&self, at: usize) -> usize {
        crate::graphemes::next_boundary_by(self.text.len(), |i| self.text[i], at)
    }

    pub fn key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> LineChange {
        let ext = shift.contains(ShiftKey::Shift);
        let ctrl = shift.contains(ShiftKey::Ctrl) && !shift.contains(ShiftKey::Alt);
        let is = |c: char| key == VirtualKey::from_char(c);
        self.clamp();
        match key {
            VirtualKey::LEFT => {
                let to = if ctrl {
                    self.word_left(self.caret)
                } else if self.has_selection() && !ext {
                    self.selection().0
                } else {
                    self.prev_cluster(self.caret)
                };
                self.move_to(to, ext);
                LineChange::Moved
            }
            VirtualKey::RIGHT => {
                let to = if ctrl {
                    self.word_right(self.caret)
                } else if self.has_selection() && !ext {
                    self.selection().1
                } else {
                    self.next_cluster(self.caret)
                };
                self.move_to(to, ext);
                LineChange::Moved
            }
            VirtualKey::HOME => {
                self.move_to(0, ext);
                LineChange::Moved
            }
            VirtualKey::END => {
                self.move_to(self.text.len(), ext);
                LineChange::Moved
            }
            VirtualKey::BACK if !self.read_only => {
                if self.caret == 0 && !self.has_selection() {
                    return LineChange::Moved;
                }
                self.checkpoint();
                self.modified = true;
                if !self.delete_selection() {
                    let from = if ctrl {
                        self.word_left(self.caret)
                    } else {
                        self.prev_cluster(self.caret)
                    };
                    self.text.drain(from..self.caret);
                    self.caret = from;
                    self.anchor = from;
                }
                LineChange::Changed
            }
            VirtualKey::DELETE if ext && !self.read_only => {
                if self.cut(app) {
                    LineChange::Changed
                } else {
                    LineChange::Moved
                }
            }
            VirtualKey::DELETE if !self.read_only => {
                if self.caret >= self.text.len() && !self.has_selection() {
                    return LineChange::Moved;
                }
                self.checkpoint();
                self.modified = true;
                if !self.delete_selection() {
                    let to = if ctrl {
                        self.word_right(self.caret)
                    } else {
                        self.next_cluster(self.caret)
                    };
                    self.text.drain(self.caret..to);
                }
                LineChange::Changed
            }
            VirtualKey::INSERT if ctrl => {
                self.copy(app);
                LineChange::Moved
            }
            VirtualKey::INSERT if ext => {
                if self.paste(app) {
                    LineChange::Changed
                } else {
                    LineChange::Moved
                }
            }
            _ if ctrl && is('a') => {
                self.select_all();
                LineChange::Moved
            }
            _ if ctrl && is('c') => {
                self.copy(app);
                LineChange::Moved
            }
            _ if ctrl && is('x') && !self.read_only => {
                if self.cut(app) {
                    LineChange::Changed
                } else {
                    LineChange::Moved
                }
            }
            _ if ctrl && is('v') && !self.read_only => {
                if self.paste(app) {
                    LineChange::Changed
                } else {
                    LineChange::Moved
                }
            }
            _ if ctrl && is('z') && !self.read_only => {
                let done = if ext { self.redo() } else { self.undo() };
                if done {
                    LineChange::Changed
                } else {
                    LineChange::Moved
                }
            }
            _ if ctrl && is('y') && !self.read_only => {
                if self.redo() {
                    LineChange::Changed
                } else {
                    LineChange::Moved
                }
            }
            _ => LineChange::Ignored,
        }
    }
    /// A typed character.
    pub fn type_char(&mut self, ch: char) -> bool {
        let line_char = self.multi_line && (ch == '\n' || ch == '\t');
        if (ch.is_control() && !line_char)
            || self.read_only
            || self.filtered(&ch.to_string()).is_empty()
        {
            return false;
        }
        let joins =
            self.typing_at == Some(self.caret) && !self.has_selection() && !ch.is_whitespace();
        if !joins {
            self.checkpoint();
        }
        let done = self.insert(&ch.to_string());
        self.typing_at = done.then_some(self.caret);
        done
    }

    /// What is drawn for the text.
    pub fn shown(&self) -> String {
        match self.password {
            Some(p) => std::iter::repeat_n(p, self.text.len()).collect(),
            None => self.text(),
        }
    }
    /// The x of the boundary before char `i`, from the text's start.
    fn x_of(&self, m: &dyn TextMetrics, font: &Font, i: usize) -> i32 {
        let shown: String = self.shown().chars().take(i).collect();
        m.text_width(&shown, font)
    }
    /// The x of the boundary before char `i` in the text area, scrolled as painted last.
    pub fn x_at(&self, m: &dyn TextMetrics, font: &Font, i: usize) -> i32 {
        self.x_of(m, font, i) - self.scroll.get()
    }
    /// The char boundary nearest `x` (relative to the text area's left).
    pub fn index_at(&self, m: &dyn TextMetrics, font: &Font, x: i32) -> usize {
        let x = x + self.scroll.get();
        let shown = self.shown();
        let ends: Vec<usize> = std::iter::once(0)
            .chain(shown.char_indices().map(|(b, c)| b + c.len_utf8()))
            .collect();
        let width = |i: usize| m.text_width(&shown[..ends[i]], font);
        // Widths grow with the prefix: a binary search for the first
        // boundary at or past `x` (a drag measures on every mouse move).
        let (mut lo, mut hi) = (0, ends.len() - 1);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if width(mid) < x {
                lo = mid + 1
            } else {
                hi = mid
            }
        }
        if lo > 0 && (x - width(lo - 1)).abs() <= (width(lo) - x).abs() {
            lo - 1
        } else {
            lo
        }
    }
    /// A click at `x` in the text area (Shift: extend).
    pub fn click(&mut self, m: &dyn TextMetrics, font: &Font, x: i32, extend: bool) {
        let i = self.index_at(m, font, x);
        self.move_to(i, extend);
    }
    /// A double click: the word at `x`.
    pub fn select_word_at(&mut self, m: &dyn TextMetrics, font: &Font, x: i32) {
        let i = self.index_at(m, font, x).min(self.text.len());
        if self.password.is_some() {
            self.anchor = 0;
            self.caret = self.text.len();
            return;
        }
        let mut a = i;
        while a > 0 && is_word(self.text[a - 1]) {
            a -= 1;
        }
        let mut b = i;
        while b < self.text.len() && is_word(self.text[b]) {
            b += 1;
        }
        self.anchor = a;
        self.caret = b;
    }

    /// Draws the line in `area` (scrolled so the caret shows).
    pub fn paint(&self, c: &mut dyn Canvas, area: Rect, font: &Font, color: Color, focused: bool) {
        self.paint_with(c, area, font, color, focused, focused);
    }
    /// [`paint`](Self::paint), the selection shown when `show_selection`
    /// (`HideSelection = False` shows it without the focus).
    pub fn paint_with(
        &self,
        c: &mut dyn Canvas,
        area: Rect,
        font: &Font,
        color: Color,
        focused: bool,
        show_selection: bool,
    ) {
        let caret_x = self.x_of(c, font, self.caret);
        let mut scroll = self.scroll.get();
        let w = area.width().max(1);
        if caret_x - scroll > w - 2 {
            scroll = caret_x - w + 2;
        }
        if caret_x - scroll < 0 {
            scroll = caret_x;
        }
        self.scroll.set(scroll.max(0));
        let scroll = scroll.max(0);
        let old = c.set_clip(Some(area));
        let h = c.text_height(font);
        let y = area.top + (area.height() - h) / 2;
        let caret_at = area.left + caret_x - scroll;
        self.caret_rect
            .set(Some(Rect::new(caret_at, y, caret_at + 1, y + h)));
        if show_selection && self.has_selection() {
            let (a, b) = self.selection();
            let (xa, xb) = (self.x_of(c, font, a), self.x_of(c, font, b));
            c.fill_rect(
                Rect::new(area.left + xa - scroll, y, area.left + xb - scroll, y + h),
                Color::HIGHLIGHT,
            );
        }
        let shown = self.shown();
        c.text_out(Point::new(area.left - scroll, y), &shown, font, color);
        if show_selection && self.has_selection() {
            // The selected part again, in the highlight's text color.
            let (a, b) = self.selection();
            let sel: String = shown.chars().skip(a).take(b - a).collect();
            c.text_out(
                Point::new(area.left + self.x_of(c, font, a) - scroll, y),
                &sel,
                font,
                Color::HIGHLIGHT_TEXT,
            );
        }
        if focused && !self.read_only {
            let x = area.left + caret_x - scroll;
            c.line(
                Point::new(x, y),
                Point::new(x, y + h - 1),
                Color::WINDOW_TEXT,
                PenStyle::Solid,
            );
        }
        c.set_clip(old);
    }
}

// ---------------------------------------------------------------------------
// EditBox: a drawn edit with buttons at its right
// ---------------------------------------------------------------------------

/// The picture on an [`EditBox`] button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxGlyph {
    /// Up over down, in one button (a spin: the top half steps up).
    UpDown,
    Up,
    Down,
    /// A magnifier (search).
    Search,
    /// A cross (clear).
    Clear,
    /// `...`.
    Ellipsis,
    /// A calendar page.
    Calendar,
    /// A clock face.
    Clock,
    /// A calculator.
    Calculator,
}

/// A button drawn at the right of an [`EditBox`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxButton {
    pub glyph: BoxGlyph,
    pub width: i32,
    pub visible: bool,
}

impl BoxButton {
    pub fn new(glyph: BoxGlyph) -> Self {
        BoxButton {
            glyph,
            width: 20,
            visible: true,
        }
    }
}

/// A drawn single-line edit with buttons at its right (the number box,
/// the search box, the date edit): the text, the caret, the selection, a
/// gray `TextHint` and the buttons, laid out and hit-tested alike.
#[derive(Debug, Default)]
pub struct EditBox {
    pub ed: LineEditor,
    pub text_hint: String,
    pub right_aligned: bool,
    pub buttons: Vec<BoxButton>,
    /// The button held down (drawn pressed).
    pub pressed: Option<usize>,
    /// Where the text area started at the last paint (for clicks).
    text_left: Cell<i32>,
    /// The mouse went down in the text: moving it selects until it is released.
    pub dragging: bool,
}

impl EditBox {
    pub fn new(buttons: &[BoxGlyph]) -> Self {
        EditBox {
            buttons: buttons.iter().map(|g| BoxButton::new(*g)).collect(),
            text_left: Cell::new(4),
            ..EditBox::default()
        }
    }
    /// The rectangles of the visible buttons in a `w` x `h` box, by index.
    pub fn button_rects(&self, w: i32, h: i32) -> Vec<(usize, Rect)> {
        let mut x = w - 1;
        let mut out = Vec::new();
        for (i, b) in self.buttons.iter().enumerate().rev() {
            if !b.visible {
                continue;
            }
            let bw = (if crate::visuals::ml::on() {
                b.width.max(40)
            } else {
                b.width
            })
            .min(x - 1)
            .max(0);
            out.push((i, Rect::new(x - bw, 1, x, h - 1)));
            x -= bw;
        }
        out.reverse();
        out
    }
    /// The button at `(x, y)` and whether in its upper half.
    pub fn button_at(&self, w: i32, h: i32, x: i32, y: i32) -> Option<(usize, bool)> {
        self.button_rects(w, h)
            .into_iter()
            .find(|(_, r)| r.contains(Point::new(x, y)))
            .map(|(i, r)| (i, y < r.top + r.height() / 2))
    }
    /// The text area of a `w` x `h` box.
    fn text_area(&self, w: i32, h: i32, cell: bool) -> Rect {
        let right = self.button_rects(w, h).first().map_or(w, |(_, r)| r.left);
        let r = Rect::new(0, 0, right, h);
        if cell {
            r
        } else if crate::visuals::ml::on() {
            Rect::new(12, 2, right, h - 2)
        } else {
            r.inflate(-4, -2)
        }
    }
    /// A click in the text (not on a button): moves the caret.
    pub fn click_text(&mut self, m: &dyn TextMetrics, font: &Font, x: i32, extend: bool) {
        self.ed.click(m, font, x - self.text_left.get(), extend);
        self.dragging = true;
    }
    /// The mouse moved to `x` with the button held after a [`click_text`](Self::click_text): extends the selection to
    /// there (the text scrolls to keep the caret in view); whether the selection changed.
    pub fn drag_text(&mut self, m: &dyn TextMetrics, font: &Font, x: i32) -> bool {
        if !self.dragging {
            return false;
        }
        let before = (self.ed.selection(), self.ed.caret);
        self.ed.click(m, font, x - self.text_left.get(), true);
        before != (self.ed.selection(), self.ed.caret)
    }
    /// Draws the box: frame, text (or hint), caret, selection, buttons.
    pub fn paint(&self, c: &mut dyn Canvas, w: i32, h: i32, info: &crate::controls::PaintInfo) {
        let (font, back, enabled, focused) = (&info.font, info.color, info.enabled, info.focused);
        let cell = c.character_cell().is_some();
        let r = Rect::bounds(0, 0, w, h);
        if crate::visuals::ml::on() && !cell {
            crate::visuals::ml::field(c, r, enabled, focused, false, false, back);
        } else {
            c.fill_rect(r, if enabled { back } else { Color::BTN_FACE });
            if !cell {
                c.frame_rect(
                    r,
                    if focused {
                        Color::HIGHLIGHT
                    } else {
                        crate::graphics::themed_color(
                            Color::Rgb(122, 122, 122),
                            Color::WINDOW,
                            Color::WINDOW_TEXT,
                            0.45,
                        )
                    },
                );
            }
        }
        let mut area = self.text_area(w, h, cell);
        if self.ed.is_empty() && !focused && !self.text_hint.is_empty() {
            c.text_rect(
                area,
                &self.text_hint,
                font,
                Color::GRAY_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        } else {
            if self.right_aligned {
                let mut tw = c.text_width(&self.ed.shown(), font) + 2;
                if let Some(cc) = c.character_cell() {
                    // (The text starts on a cell: its end is on the cell line nearest the buttons.)
                    tw = c.text_width(&self.ed.shown(), font);
                    area.right = (area.right + cc.cx / 2).div_euclid(cc.cx) * cc.cx;
                }
                if tw < area.width() {
                    area.left = area.right - tw;
                }
            }
            self.text_left.set(area.left);
            let fg = if enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            };
            self.ed.paint(c, area, font, fg, focused);
        }
        for (i, br) in self.button_rects(w, h) {
            paint_box_button(
                c,
                br,
                self.buttons[i].glyph,
                self.pressed == Some(i),
                enabled,
                cell,
                font,
            );
        }
    }
}

/// Draws one [`EditBox`] button.
fn paint_box_button(
    c: &mut dyn Canvas,
    r: Rect,
    glyph: BoxGlyph,
    down: bool,
    enabled: bool,
    cell: bool,
    font: &Font,
) {
    let material = crate::visuals::ml::on() && !cell;
    let fg = if material {
        if enabled {
            crate::visuals::ml::on_variant()
        } else {
            crate::visuals::ml::disabled(crate::visuals::ml::on_surface(), Color::WINDOW)
        }
    } else if enabled {
        Color::BTN_TEXT
    } else {
        Color::GRAY_TEXT
    };
    let hole = if material {
        Color::WINDOW
    } else {
        Color::BTN_FACE
    };
    if cell {
        let s = match glyph {
            BoxGlyph::UpDown => "↕",
            BoxGlyph::Up => "▴",
            BoxGlyph::Down => "▾",
            BoxGlyph::Search => "⌕",
            BoxGlyph::Clear => "×",
            BoxGlyph::Ellipsis => "⋯",
            BoxGlyph::Calendar => "▦",
            BoxGlyph::Clock => "◷",
            BoxGlyph::Calculator => "≡",
        };
        // A key cap on the box (the clear cross sits on the box itself).
        if glyph != BoxGlyph::Clear {
            c.fill_rect(
                r,
                if down {
                    crate::comctrls::down_fill()
                } else {
                    Color::BTN_FACE
                },
            );
        }
        c.text_rect(r, s, font, fg, Alignment::Center, TextLayout::Center);
        return;
    }
    // The clear cross sits on the box itself (no raised button) until it is pressed.
    let rest = if glyph == BoxGlyph::Clear {
        Color::WINDOW
    } else {
        Color::BTN_FACE
    };
    let (cx, cy) = (r.left + r.width() / 2, r.top + r.height() / 2);
    if material {
        if down {
            crate::visuals::ml::fill_circle(
                c,
                Rect::bounds(cx - 18, cy - 18, 36, 36),
                crate::visuals::mix(Color::WINDOW, crate::visuals::ml::on_surface(), 0.12),
            );
        }
    } else {
        c.fill_rect(
            r,
            if down {
                crate::comctrls::down_fill()
            } else {
                rest
            },
        );
    }
    let tri = |c: &mut dyn Canvas, cy: i32, up: bool| {
        if material {
            crate::visuals::ml::chevron(c, cx, cy, 8, up, 2, fg);
            return;
        }
        let d = if up { -1 } else { 1 };
        c.fill_polygon(
            &[
                Point::new(cx - 4, cy - 2 * d),
                Point::new(cx + 4, cy - 2 * d),
                Point::new(cx, cy + 2 * d),
            ],
            fg,
        );
    };
    match glyph {
        BoxGlyph::UpDown => {
            if !material {
                c.line(
                    Point::new(r.left + 2, cy),
                    Point::new(r.right - 2, cy),
                    Color::GRAY_TEXT,
                    PenStyle::Solid,
                );
            }
            let off = if material { 6 } else { r.height() / 4 - 1 };
            tri(c, cy - off, true);
            tri(c, cy + off, false);
        }
        BoxGlyph::Up => tri(c, cy, true),
        BoxGlyph::Down => tri(c, cy, false),
        BoxGlyph::Search => {
            c.fill_ellipse(Rect::new(cx - 5, cy - 5, cx + 3, cy + 3), fg);
            c.fill_ellipse(Rect::new(cx - 3, cy - 3, cx + 1, cy + 1), hole);
            c.line(
                Point::new(cx + 2, cy + 2),
                Point::new(cx + 5, cy + 5),
                fg,
                PenStyle::Solid,
            );
            c.line(
                Point::new(cx + 1, cy + 2),
                Point::new(cx + 4, cy + 5),
                fg,
                PenStyle::Solid,
            );
        }
        BoxGlyph::Clear => {
            c.line(
                Point::new(cx - 3, cy - 3),
                Point::new(cx + 4, cy + 4),
                fg,
                PenStyle::Solid,
            );
            c.line(
                Point::new(cx + 3, cy - 3),
                Point::new(cx - 4, cy + 4),
                fg,
                PenStyle::Solid,
            );
        }
        BoxGlyph::Ellipsis => {
            for dx in [-4, 0, 4] {
                c.fill_rect(Rect::new(cx + dx - 1, cy + 2, cx + dx + 1, cy + 4), fg);
            }
        }
        BoxGlyph::Calendar => {
            c.frame_rect(Rect::new(cx - 6, cy - 5, cx + 6, cy + 6), fg);
            c.fill_rect(Rect::new(cx - 6, cy - 5, cx + 6, cy - 2), fg);
            for (dx, dy) in [(-3, 0), (0, 0), (3, 0), (-3, 3), (0, 3)] {
                c.fill_rect(
                    Rect::new(cx + dx - 1, cy + dy, cx + dx + 1, cy + dy + 2),
                    fg,
                );
            }
        }
        BoxGlyph::Clock => {
            c.fill_ellipse(Rect::new(cx - 6, cy - 6, cx + 6, cy + 6), fg);
            c.fill_ellipse(Rect::new(cx - 5, cy - 5, cx + 5, cy + 5), hole);
            c.line(
                Point::new(cx, cy),
                Point::new(cx, cy - 4),
                fg,
                PenStyle::Solid,
            );
            c.line(
                Point::new(cx, cy),
                Point::new(cx + 3, cy),
                fg,
                PenStyle::Solid,
            );
        }
        BoxGlyph::Calculator => {
            c.frame_rect(Rect::new(cx - 5, cy - 6, cx + 5, cy + 6), fg);
            c.fill_rect(Rect::new(cx - 3, cy - 4, cx + 3, cy - 2), fg);
            for (dx, dy) in [(-3, 0), (0, 0), (3, 0), (-3, 3), (0, 3), (3, 3)] {
                c.fill_rect(Rect::new(cx + dx - 1, cy + dy, cx + dx, cy + dy + 1), fg);
            }
        }
    }
}

/// Evaluates `+ - * /`, parentheses and unary signs over decimal numbers
/// (`.` or `,` as the decimal point): `2+3*(4-1)`.  `None` if malformed.
/// Here, not in `numberbox`, because `CalcEdit` (its own feature) uses it.
pub fn eval_expression(s: &str) -> Option<f64> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        /// Nested parentheses and signs: pasted text must not overflow the stack.
        depth: u32,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
                self.i += 1;
            }
        }
        fn peek(&mut self) -> Option<u8> {
            self.ws();
            self.s.get(self.i).copied()
        }
        fn expr(&mut self) -> Option<f64> {
            let mut v = self.term()?;
            while let Some(op @ (b'+' | b'-')) = self.peek() {
                self.i += 1;
                let r = self.term()?;
                v = if op == b'+' { v + r } else { v - r };
            }
            Some(v)
        }
        fn term(&mut self) -> Option<f64> {
            let mut v = self.factor()?;
            while let Some(op @ (b'*' | b'/')) = self.peek() {
                self.i += 1;
                let r = self.factor()?;
                v = if op == b'*' { v * r } else { v / r };
            }
            Some(v)
        }
        fn factor(&mut self) -> Option<f64> {
            self.depth += 1;
            let v = if self.depth > 200 {
                None
            } else {
                self.factor_inner()
            };
            self.depth -= 1;
            v
        }
        fn factor_inner(&mut self) -> Option<f64> {
            match self.peek()? {
                b'-' => {
                    self.i += 1;
                    Some(-self.factor()?)
                }
                b'+' => {
                    self.i += 1;
                    self.factor()
                }
                b'(' => {
                    self.i += 1;
                    let v = self.expr()?;
                    (self.peek() == Some(b')')).then(|| self.i += 1)?;
                    Some(v)
                }
                _ => {
                    let start = self.i;
                    while self
                        .s
                        .get(self.i)
                        .is_some_and(|c| c.is_ascii_digit() || *c == b'.' || *c == b',')
                    {
                        self.i += 1;
                    }
                    std::str::from_utf8(&self.s[start..self.i])
                        .ok()?
                        .replace(',', ".")
                        .parse()
                        .ok()
                }
            }
        }
    }
    let mut p = P {
        s: s.as_bytes(),
        i: 0,
        depth: 0,
    };
    let v = p.expr()?;
    (p.peek().is_none() && v.is_finite()).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_moving_and_deleting() {
        let mut app = App::headless();
        let mut e = LineEditor::new("hello world");
        e.key(&mut app, VirtualKey::HOME, ShiftState::empty());
        e.key(
            &mut app,
            VirtualKey::RIGHT,
            ShiftState::of(&[ShiftKey::Ctrl]),
        );
        assert_eq!(e.caret, 6);
        e.key(
            &mut app,
            VirtualKey::END,
            ShiftState::of(&[ShiftKey::Shift]),
        );
        assert_eq!(e.selected_text(), "world");
        e.type_char('R');
        assert_eq!(e.text(), "hello R");
        e.key(
            &mut app,
            VirtualKey::BACK,
            ShiftState::of(&[ShiftKey::Ctrl]),
        );
        assert_eq!(e.text(), "hello ");
        e.max_length = 8;
        e.insert("abcdef");
        assert_eq!(e.text(), "hello ab");
        // A stale public caret is clamped, not a panic.
        e.caret = 99;
        e.anchor = 99;
        e.key(&mut app, VirtualKey::BACK, ShiftState::empty());
        assert_eq!(e.text(), "hello a");
    }

    #[test]
    fn expression_depth_is_bounded() {
        assert_eq!(eval_expression("2+3*(4-1)"), Some(11.0));
        assert_eq!(eval_expression("--2"), Some(2.0));
        assert_eq!(eval_expression(&"(".repeat(100_000)), None);
        assert_eq!(eval_expression(&"-".repeat(100_000)), None);
    }

    // Ticket EDITOR-12.
    #[test]
    fn arrows_and_deletion_work_per_grapheme_cluster() {
        let mut app = App::headless();
        let mut e = LineEditor::new("\u{1F1E9}\u{1F1EA}x");
        e.key(&mut app, VirtualKey::HOME, ShiftState::empty());
        e.key(&mut app, VirtualKey::RIGHT, ShiftState::empty());
        assert_eq!(e.caret, 2, "a flag is one step");
        e.key(&mut app, VirtualKey::LEFT, ShiftState::empty());
        e.key(&mut app, VirtualKey::DELETE, ShiftState::empty());
        assert_eq!(e.text(), "x");
        let mut e = LineEditor::new("e\u{301}");
        e.key(&mut app, VirtualKey::END, ShiftState::empty());
        e.key(&mut app, VirtualKey::BACK, ShiftState::empty());
        assert_eq!(e.text(), "");
    }

    // Ticket EDITOR-20.
    #[test]
    fn undo_history_has_a_byte_budget() {
        let mut e = LineEditor::multi_line();
        e.set_text(&"x".repeat(3_000_000));
        for _ in 0..12 {
            e.checkpoint();
        }
        assert!(e.undo_bytes() <= UNDO_BYTES, "{}", e.undo_bytes());
        assert!(e.can_undo());
    }

    // Ticket EDITOR-31.
    #[test]
    fn ctrl_left_in_a_password_edit_jumps_to_the_start() {
        let mut app = App::headless();
        let mut e = LineEditor::new("ab cd");
        e.password = Some('*');
        e.key(
            &mut app,
            VirtualKey::LEFT,
            ShiftState::of(&[ShiftKey::Ctrl]),
        );
        assert_eq!(e.caret, 0);
    }
}
