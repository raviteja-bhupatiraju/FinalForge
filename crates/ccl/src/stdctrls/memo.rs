//! `Memo`: multi-line text.

use std::cell::Cell;

use super::*;
use crate::lineedit::{LineChange, LineEditor};

// ---------------------------------------------------------------------------
// Memo
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum ScrollStyle {
        None => "ssNone",
        Horizontal => "ssHorizontal",
        Vertical => "ssVertical",
        Both => "ssBoth",
        AutoHorizontal => "ssAutoHorizontal",
        AutoVertical => "ssAutoVertical",
        AutoBoth => "ssAutoBoth",
    }
}

/// `Memo`: multi-line text.  `lines()` is the `TStrings`.
#[derive(Debug)]
pub struct Memo {
    pub ctl: ControlBase,
    lines: Strings,
    pub(crate) read_only: bool,
    /// `MaxLength`: the most characters the user can type (0 = unlimited).
    pub(crate) max_length: i32,
    pub(crate) word_wrap: bool,
    pub(crate) want_tabs: bool,
    pub(crate) want_returns: bool,
    pub(crate) scroll_bars: ScrollStyle,
    pub(crate) alignment: Alignment,
    pub(crate) hide_selection: bool,
    /// `TextHint`: the gray prompt shown while the memo is empty.
    pub text_hint: String,
    /// The text (lines joined by `\n`) with the selection and the undo
    /// history, as for [`Edit`].
    pub(crate) ed: LineEditor,
    /// The selection changed here and must reach the native memo.
    pub(crate) sel_dirty: Cell<bool>,
    /// The first row shown (rows are the wrapped lines), the rows that fit and the rows there are: set by the last paint.
    top: Cell<usize>,
    /// The top row, the rows shown and all rows of the last paint: what a thumb shows.
    scrolled: Cell<(usize, usize, usize)>,
    view_rows: Cell<usize>,
    all_rows: Cell<usize>,
    /// The caret moved: the next paint scrolls it into view.
    follow: Cell<bool>,
    /// The text area of the last paint (client space), for mouse hits.
    inner: Cell<Rect>,
    /// The left button is down in the text: moving extends the selection.
    selecting: bool,
    pub on_change: Event<()>,
}

impl Default for Memo {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 90);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        Memo {
            ctl,
            lines: Strings::new(),
            read_only: false,
            max_length: 0,
            word_wrap: true,
            want_tabs: false,
            want_returns: true,
            scroll_bars: ScrollStyle::None,
            alignment: Alignment::LeftJustify,
            hide_selection: true,
            text_hint: String::new(),
            ed: LineEditor::multi_line(),
            sel_dirty: Cell::new(false),
            top: Cell::new(0),
            scrolled: Cell::new((0, 0, 0)),
            view_rows: Cell::new(0),
            all_rows: Cell::new(0),
            follow: Cell::new(false),
            inner: Cell::new(Rect::default()),
            selecting: false,
            on_change: Event::new(),
        }
    }
}

impl Memo {
    /// The top row, the rows shown and all rows (wrapped) as of the last paint.
    pub fn scroll_state(&self) -> (usize, usize, usize) {
        self.scrolled.get()
    }
    pub fn lines(&self) -> &Strings {
        &self.lines
    }
    /// Mutable access; the memo is marked changed.
    pub fn lines_mut(&mut self) -> &mut Strings {
        self.ctl
            .mark_dirty(Dirty::TEXT | Dirty::CONTENT | Dirty::PAINT);
        &mut self.lines
    }
    pub fn text(&self) -> String {
        self.lines.text()
    }
    pub fn set_text(&mut self, s: &str) {
        self.lines_mut().set_text(s);
    }
    pub fn append(&mut self, line: impl Into<String>) {
        self.lines_mut().add(line);
    }
    pub fn clear(&mut self) {
        self.lines_mut().clear();
    }
    /// `ReadOnly`: the user cannot change the text.
    pub fn read_only(&self) -> bool {
        self.read_only
    }
    /// `MaxLength`: the most characters the user can type; 0 is unlimited.
    pub fn max_length(&self) -> i32 {
        self.max_length
    }
    crate::property! {
        /// `WordWrap`: wrap long lines at the memo's width.
        word_wrap, set_word_wrap: bool => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `WantTabs`: Tab inserts a tab instead of moving the focus.
        want_tabs, set_want_tabs: bool;
        /// `WantReturns`: Enter inserts a line break instead of clicking
        /// the default button.
        want_returns, set_want_returns: bool => Dirty::CONTENT;
        /// `ScrollBars`: which scroll bars the memo shows.
        scroll_bars, set_scroll_bars: ScrollStyle => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
    }
    crate::property! {
        /// `TextHint`: the gray prompt shown while the memo is empty.
        text_hint, set_text_hint: String => Dirty::PAINT;
    }
    /// `Alignment`: where the lines sit (a native memo is made again).
    pub fn alignment(&self) -> Alignment {
        self.alignment
    }
    pub fn set_alignment(&mut self, a: Alignment) {
        if a != self.alignment {
            self.alignment = a;
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::RECREATE);
        }
    }
    /// `HideSelection`: the selection shows only while focused.
    pub fn hide_selection(&self) -> bool {
        self.hide_selection
    }
    pub fn set_hide_selection(&mut self, v: bool) {
        if v != self.hide_selection {
            self.hide_selection = v;
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::RECREATE);
        }
    }

    // ---- selection, clipboard, undo -------------------------------------------

    /// The text as the model holds it: the lines joined by `\n`.
    fn joined(&self) -> String {
        self.lines.as_slice().join("\n")
    }
    /// Brings the model up to lines changed from outside.
    fn sync(&mut self) {
        let t = self.joined();
        if self.ed.text() != t {
            self.ed.set_text(&t);
        }
        self.ed.read_only = self.read_only;
        self.ed.max_length = self.max_length.max(0) as usize;
    }
    fn selection_moved(&mut self) {
        self.sel_dirty.set(true);
        self.follow.set(true);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    fn model_changed(&mut self, app: &mut App) {
        let t = self.ed.text();
        self.lines
            .set_from_vec(t.split('\n').map(str::to_string).collect());
        self.selection_moved();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    /// `SelStart`, in chars (a line break counts one).
    pub fn sel_start(&self) -> usize {
        self.ed.selection().0
    }
    pub fn set_sel_start(&mut self, i: usize) {
        self.sync();
        self.ed.set_selection(i, 0);
        self.selection_moved();
    }
    /// `SelLength`.
    pub fn sel_length(&self) -> usize {
        let (a, b) = self.ed.selection();
        b - a
    }
    pub fn set_sel_length(&mut self, n: usize) {
        self.sync();
        let start = self.sel_start();
        self.ed.set_selection(start, n);
        self.selection_moved();
    }
    /// Selects `len` chars from `start`.
    pub fn select(&mut self, start: usize, len: usize) {
        self.sync();
        self.ed.set_selection(start, len);
        self.selection_moved();
    }
    /// `SelText`.
    pub fn sel_text(&self) -> String {
        self.ed.selected_text()
    }
    /// `SelText := s`: replaces the selection (one undo step).
    pub fn set_sel_text(&mut self, app: &mut App, s: &str) {
        self.sync();
        if self.ed.replace_selection(s) {
            self.model_changed(app);
        }
    }
    /// The painted rows: (line, first char of the row in the line, row text), wrapped to `width` when `WordWrap`.
    fn rows(&self, m: &dyn TextMetrics, width: i32) -> Vec<(usize, usize, String)> {
        let mut out = Vec::new();
        for (li, l) in self.lines.iter().enumerate() {
            if !self.word_wrap {
                out.push((li, 0, l.to_string()));
                continue;
            }
            let chars: Vec<char> = l.chars().collect();
            let mut pos = 0;
            for row in wrap_text(l, width, m, &self.ctl.font) {
                let rc: Vec<char> = row.chars().collect();
                // The wrap drops the space it broke at.
                while pos < chars.len() && !chars[pos..].starts_with(&rc) && chars[pos] == ' ' {
                    pos += 1;
                }
                out.push((li, pos, row));
                pos += rc.len();
            }
        }
        out
    }
    /// The char index of (`line`, `col`).
    fn index_of(&self, line: usize, col: usize) -> usize {
        let mut at = 0;
        for (i, l) in self.lines.iter().enumerate() {
            let n = l.chars().count();
            if i == line {
                return at + col.min(n);
            }
            at += n + 1;
        }
        at.saturating_sub(1)
    }
    /// The char index under the point (client space).
    fn index_at(&self, app: &App, x: i32, y: i32) -> usize {
        let inner = self.inner.get();
        let m = app.metrics();
        let font = &self.ctl.font;
        let lh = m.text_height(font).max(1);
        let rows = self.rows(m, inner.width());
        if rows.is_empty() {
            return 0;
        }
        let r = (((y - inner.top) / lh).max(0) as usize + self.top.get()).min(rows.len() - 1);
        let (li, start, text) = &rows[r];
        let mut best = (0usize, i32::MAX);
        let mut prefix = String::new();
        for (i, ch) in std::iter::once(None)
            .chain(text.chars().map(Some))
            .enumerate()
        {
            if let Some(c) = ch {
                prefix.push(c);
            }
            let d = (inner.left + m.text_width(&prefix, font) - x).abs();
            if d < best.1 {
                best = (i, d);
            }
        }
        self.index_of(*li, start + best.0)
    }
    /// `SelectAll`.
    pub fn select_all(&mut self) {
        self.sync();
        self.ed.select_all();
        self.selection_moved();
    }
    /// `CaretPos`: the caret's column (`x`) and line (`y`).
    pub fn caret_pos(&self) -> Point {
        let before = &self.ed.chars()[..self.ed.caret.min(self.ed.len())];
        let line = before.iter().filter(|c| **c == '\n').count();
        let col = before.iter().rev().take_while(|c| **c != '\n').count();
        Point::new(col as i32, line as i32)
    }
    /// `CaretPos := p`.
    pub fn set_caret_pos(&mut self, p: Point) {
        self.sync();
        let mut at = 0;
        for (i, l) in self.lines.iter().enumerate() {
            if i as i32 == p.y {
                at += (p.x.max(0) as usize).min(l.chars().count());
                break;
            }
            at += l.chars().count() + 1;
        }
        self.ed.set_selection(at, 0);
        self.selection_moved();
    }
    /// `ClearSelection`.
    pub fn clear_selection(&mut self, app: &mut App) {
        self.edit_command(app, EditCommand::Delete);
    }
    /// `CopyToClipboard`.
    pub fn copy_to_clipboard(&mut self, app: &mut App) {
        self.edit_command(app, EditCommand::Copy);
    }
    /// `CutToClipboard`.
    pub fn cut_to_clipboard(&mut self, app: &mut App) {
        self.edit_command(app, EditCommand::Cut);
    }
    /// `PasteFromClipboard`.
    pub fn paste_from_clipboard(&mut self, app: &mut App) {
        self.edit_command(app, EditCommand::Paste);
    }
    /// `Undo`.
    pub fn undo(&mut self, app: &mut App) {
        self.edit_command(app, EditCommand::Undo);
    }
    /// `CanUndo`.
    pub fn can_undo(&self) -> bool {
        self.ed.can_undo()
    }
    /// `ClearUndo`.
    pub fn clear_undo(&mut self) {
        self.ed.clear_undo();
    }
    /// `Modified`.
    pub fn modified(&self) -> bool {
        self.ed.modified
    }
    pub fn set_modified(&mut self, v: bool) {
        self.ed.modified = v;
    }
    /// Runs an edit command on the model (no native edit to do it).
    fn model_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        let changed = match cmd {
            EditCommand::Copy => return self.ed.copy(app),
            EditCommand::SelectAll => {
                self.ed.select_all();
                self.selection_moved();
                return true;
            }
            EditCommand::Cut => self.ed.cut(app),
            EditCommand::Paste => self.ed.paste(app),
            EditCommand::Delete => self.ed.clear_selection(),
            EditCommand::Undo => self.ed.undo(),
            EditCommand::Redo => self.ed.redo(),
        };
        if changed {
            self.model_changed(app);
        }
        changed
    }

    /// `ReadOnly := v` at run time (the native edit follows).
    pub fn set_read_only(&mut self, v: bool) {
        if v != self.read_only {
            self.read_only = v;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    /// `MaxLength := n`; 0 is unlimited.
    pub fn set_max_length(&mut self, n: i32) {
        if n != self.max_length {
            self.max_length = n;
            self.ctl.mark_dirty(Dirty::CONTENT);
        }
    }
}

crate::impl_component!(Memo, class = "Memo", control = ctl);

impl Component for Memo {}

impl Control for Memo {
    fn data_value(&self) -> Option<String> {
        Some(self.text())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_text(value);
    }
    fn native_kind(&self) -> NativeKind {
        NativeKind::Memo
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        let sel = self.ed.has_selection();
        match cmd {
            EditCommand::Copy => sel,
            EditCommand::Cut | EditCommand::Delete => sel && !self.read_only,
            EditCommand::Paste => !self.read_only,
            EditCommand::SelectAll => self.lines.iter().any(|l| !l.is_empty()),
            EditCommand::Undo => self.ed.can_undo() && !self.read_only,
            EditCommand::Redo => self.ed.can_redo() && !self.read_only,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        self.sync();
        if !matches!(cmd, EditCommand::Undo | EditCommand::Redo) {
            let id = self.ctl.base.id();
            if let Some(done) = app.with_ws(|app, ws| ws.edit_command(app, id, cmd)) {
                return done;
            }
        }
        self.model_command(app, cmd)
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        match key {
            VirtualKey::TAB => self.want_tabs,
            VirtualKey::RETURN => self.want_returns,
            VirtualKey::ESCAPE => false,
            _ => true,
        }
    }
    fn text_changed(&mut self, app: &mut App) {
        if self.ctl.base.is_loading() {
            return;
        }
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn native_text_changed(&mut self, app: &mut App, text: String) {
        self.sync();
        self.lines.set_text(&text);
        let t = self.joined();
        self.ed.record_text(&t);
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn user_message(&mut self, _app: &mut App, args: &mut UserArgs) {
        if args.id == EDIT_NATIVE_SELECTION {
            self.sync();
            self.ed
                .set_selection(args.wparam.max(0) as usize, args.lparam.max(0) as usize);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        let lines = ((args.delta.unsigned_abs() * 3 / 120).max(1)) as usize;
        let max = self
            .all_rows
            .get()
            .saturating_sub(self.view_rows.get().max(1));
        let t = self.top.get();
        self.top.set(if args.delta > 0 {
            t.saturating_sub(lines)
        } else {
            (t + lines).min(max)
        });
        self.follow.set(false);
        self.ctl.invalidate();
        args.handled = true;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.sync();
            let i = self.index_at(app, args.x, args.y);
            self.ed.move_to(i, args.shift.contains(ShiftKey::Shift));
            self.selecting = true;
            self.selection_moved();
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if self.selecting {
            let i = self.index_at(app, args.x, args.y);
            self.ed.move_to(i, true);
            self.selection_moved();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.selecting = false;
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.sync();
        // The word under the caret.
        let n = self.ed.len();
        let c = self.ed.caret.min(n);
        let chars = self.ed.chars().to_vec();
        let word = |ch: char| ch.is_alphanumeric() || ch == '_';
        let (mut a, mut b) = (c, c);
        while a > 0 && word(chars[a - 1]) {
            a -= 1;
        }
        while b < n && word(chars[b]) {
            b += 1;
        }
        self.ed.anchor = a;
        self.ed.caret = b;
        self.selecting = false;
        self.selection_moved();
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        self.sync();
        match key {
            VirtualKey::UP | VirtualKey::DOWN => {
                // The same column on the line above / below.
                let p = self.caret_pos();
                let y = if key == VirtualKey::UP {
                    p.y - 1
                } else {
                    p.y + 1
                };
                if y >= 0 && (y as usize) < self.lines.count() {
                    let anchor = self.ed.anchor;
                    self.set_caret_pos(Point::new(p.x, y));
                    if args.shift.contains(ShiftKey::Shift) {
                        self.ed.anchor = anchor;
                    }
                }
            }
            _ => match self.ed.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.selection_moved(),
                LineChange::Changed => self.model_changed(app),
            },
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if self.read_only {
            return;
        }
        let ch = match ch {
            '\n' | '\r' if self.want_returns => '\n',
            '\t' if self.want_tabs => '\t',
            c if !c.is_control() => c,
            _ => return,
        };
        self.sync();
        args.ch = None;
        if self.ed.type_char(ch) {
            self.model_changed(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let inner = if crate::visuals::ml::on() && c.character_cell().is_none() {
            crate::visuals::ml::field(
                c,
                r,
                info.enabled,
                info.focused,
                self.ctl.mouse_over,
                false,
                info.color,
            );
            r.inflate(-16, -12)
        } else {
            c.fill_rect(
                r,
                if info.enabled {
                    info.color
                } else {
                    Color::BTN_FACE
                },
            );
            bevel(c, r, false);
            framed_inner(c, r)
        };
        let lh = c.text_height(&info.font).max(1);
        self.inner.set(inner);
        let color = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if self.lines.iter().all(|l| l.is_empty()) && !self.text_hint.is_empty() && !info.focused {
            c.text_out(
                Point::new(inner.left, inner.top),
                &self.text_hint,
                &info.font,
                Color::GRAY_TEXT,
            );
            return;
        }
        let rows = self.rows(c, inner.width());
        let view = ((inner.height() / lh).max(1)) as usize;
        self.view_rows.set(view);
        self.all_rows.set(rows.len());
        // Where the caret and the selection are, in rows.
        let (sa, sb) = self.ed.selection();
        let caret = self.ed.caret;
        let mut caret_row = 0;
        let mut spans: Vec<(usize, usize, usize)> = Vec::new();
        // The char index where each line starts, once (`index_of` per line
        // would make a paint quadratic in the lines).
        let line_starts: Vec<usize> = self
            .lines
            .iter()
            .scan(0, |at, l| {
                let s = *at;
                *at += l.chars().count() + 1;
                Some(s)
            })
            .collect();
        for (r, (li, start, text)) in rows.iter().enumerate() {
            let at = line_starts[*li];
            let (from, to) = (at + start, at + start + text.chars().count());
            if caret >= from && caret <= to {
                caret_row = r;
            }
            if sb > sa && sa < to.max(from + 1) && sb > from {
                spans.push((r, sa.max(from) - from, sb.min(to).saturating_sub(from)));
            }
        }
        let max_top = rows.len().saturating_sub(view);
        if self.follow.replace(false) {
            let t = self.top.get();
            if caret_row < t {
                self.top.set(caret_row);
            } else if caret_row >= t + view {
                self.top.set(caret_row + 1 - view);
            }
        }
        let top = self.top.get().min(max_top);
        self.top.set(top);
        self.scrolled.set((top, view, rows.len()));
        for (n, (_, _, text)) in rows.iter().enumerate().skip(top).take(view) {
            let y = inner.top + (n - top) as i32 * lh;
            // At most one span per row, in row order.
            let span = spans
                .binary_search_by_key(&n, |s| s.0)
                .ok()
                .map(|i| spans[i]);
            if let Some((_, a, b)) = span
                && (info.focused || !self.hide_selection)
            {
                let pa: String = text.chars().take(a).collect();
                let pb: String = text.chars().take(b).collect();
                let (xa, xb) = (
                    inner.left + c.text_width(&pa, &info.font),
                    inner.left + c.text_width(&pb, &info.font),
                );
                c.fill_rect(
                    Rect::new(xa, y, xb.max(xa + 3), y + lh),
                    Color::Rgb(0xB3, 0xD4, 0xFC),
                );
            }
            c.text_out(Point::new(inner.left, y), text, &info.font, color);
        }
        if info.focused
            && !self.read_only
            && !rows.is_empty()
            && caret_row >= top
            && caret_row < top + view
        {
            let (li, start, text) = &rows[caret_row];
            let col = caret
                .saturating_sub(line_starts[*li] + start)
                .min(text.chars().count());
            let prefix: String = text.chars().take(col).collect();
            let x = inner.left + c.text_width(&prefix, &info.font);
            let y = inner.top + (caret_row - top) as i32 * lh;
            c.line(
                Point::new(x, y),
                Point::new(x, y + lh - 1),
                Color::WINDOW_TEXT,
                PenStyle::Solid,
            );
        }
    }
}

crate::published! {
    impl Memo {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Lines: Strings { get(s) s.lines.to_vec(); set(s, v) s.lines_mut().set_from_vec(v); }
        ReadOnly: Bool { get(s) s.read_only; set(s, v) s.set_read_only(v); }
        MaxLength: Int { get(s) s.max_length; set(s, v) s.set_max_length(v); }
        WordWrap: Bool (word_wrap, set_word_wrap);
        WantTabs: Bool (want_tabs, set_want_tabs);
        WantReturns: Bool (want_returns, set_want_returns);
        ScrollBars: Ident (scroll_bars, set_scroll_bars);
        Alignment: Ident { get(s) s.alignment; set(s, v) s.set_alignment(v); }
        HideSelection: Bool { get(s) s.hide_selection; set(s, v) s.set_hide_selection(v); }
        TextHint: Str (text_hint, set_text_hint);
        OnChange: Event (on_change);
    }
}
