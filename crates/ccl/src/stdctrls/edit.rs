//! `Edit`: a single-line text box.

use std::cell::Cell;

use super::*;
use crate::lineedit::{EditCharCase, LineChange, LineEditor};

// ---------------------------------------------------------------------------
// Edit
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `EchoMode` (LCL): how the text is shown.
    #[derive(Default)]
    pub enum EchoMode {
        #[default]
        Normal => "emNormal",
        /// Nothing is shown.
        None => "emNone",
        /// `PasswordChar` (or `*`) for each character.
        Password => "emPassword",
    }
}

/// [`Message::User`] id a native widgetset sends an [`Edit`] or [`Memo`]
/// when the user moved the selection: `wparam` is its start, `lparam` its
/// length, in chars.
pub const EDIT_NATIVE_SELECTION: u32 = 0x8000_0201;

/// `Edit`: a single-line text box.
///
/// The text is the control's `Text`; a [`LineEditor`] mirrors it with the
/// selection, the undo history and the typing filters (`CharCase`,
/// `NumbersOnly`).  A native edit keeps its own selection and reports it
/// ([`EDIT_NATIVE_SELECTION`]); a selection set here is pushed to it.
#[derive(Debug)]
pub struct Edit {
    pub ctl: ControlBase,
    pub(crate) read_only: bool,
    pub(crate) max_length: i32,
    pub(crate) password_char: Option<char>,
    pub text_hint: String,
    pub(crate) ed: LineEditor,
    pub(crate) char_case: EditCharCase,
    pub(crate) numbers_only: bool,
    pub(crate) alignment: Alignment,
    pub(crate) auto_select: bool,
    pub(crate) hide_selection: bool,
    pub(crate) echo_mode: EchoMode,
    /// `AutoComplete`: typing completes from `AutoCompleteItems`.
    pub(crate) auto_complete: bool,
    pub(crate) auto_complete_items: Strings,
    /// The selection changed here and must reach the native edit.
    pub(crate) sel_dirty: Cell<bool>,
    /// Where the text started at the last paint (for clicks).
    text_left: Cell<i32>,
    /// The left button is down in the text: moving extends the selection (touch drag, mouse drag).
    selecting: bool,
    /// Where the last press or move was (client x), for the double click's word.
    last_x: i32,
    pub on_change: Event<()>,
    pub on_editing_done: Event<()>,
}

impl Default for Edit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(80, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        Edit {
            ctl,
            read_only: false,
            max_length: 0,
            password_char: None,
            text_hint: String::new(),
            ed: LineEditor::default(),
            char_case: EditCharCase::Normal,
            numbers_only: false,
            alignment: Alignment::LeftJustify,
            auto_select: true,
            hide_selection: true,
            echo_mode: EchoMode::Normal,
            auto_complete: false,
            auto_complete_items: Strings::new(),
            sel_dirty: Cell::new(false),
            text_left: Cell::new(3),
            selecting: false,
            last_x: 0,
            on_change: Event::new(),
            on_editing_done: Event::new(),
        }
    }
}

impl Edit {
    pub fn text(&self) -> &str {
        self.ctl.text()
    }
    /// `Text := s`: the undo history is cleared and `Modified` reset.
    pub fn set_text(&mut self, s: impl Into<String>) {
        self.ctl.set_text(s);
        self.ed.set_text(self.ctl.text());
    }
    pub fn clear(&mut self) {
        self.set_text("");
    }
    /// The caret, as a char index (`CaretPos.X`).
    pub fn caret(&self) -> usize {
        self.ed.caret
    }
    /// `CaretPos`: the caret as a point (`y` is always 0).
    pub fn caret_pos(&self) -> Point {
        Point::new(self.ed.caret as i32, 0)
    }
    /// `CaretPos := p`: the caret to char `p.x`, nothing selected.
    pub fn set_caret_pos(&mut self, p: Point) {
        self.sync();
        self.ed.move_to(p.x.max(0) as usize, false);
        self.selection_moved();
    }
    /// `ReadOnly`: the user cannot change the text.
    pub fn read_only(&self) -> bool {
        self.read_only
    }
    /// `MaxLength`: the most characters the user can type; 0 is unlimited.
    pub fn max_length(&self) -> i32 {
        self.max_length
    }
    /// `PasswordChar`: shown in place of every character.
    pub fn password_char(&self) -> Option<char> {
        self.password_char
    }
    crate::property! {
        /// `TextHint`: the gray prompt shown while the edit is empty.
        text_hint, set_text_hint: String => Dirty::PAINT | Dirty::CONTENT;
        /// `AutoSelect`: the text is selected when the edit gets the focus
        /// (off by default, unlike the VCL: typing into a focused edit
        /// appends, as CCL always did).
        auto_select, set_auto_select: bool;
        /// `AutoComplete`: typing completes the text from
        /// `AutoCompleteItems` (the completion selected).
        auto_complete, set_auto_complete: bool;
    }
    /// `ReadOnly := v` at run time (the native edit follows).
    pub fn set_read_only(&mut self, v: bool) {
        if v != self.read_only {
            self.read_only = v;
            self.ed.read_only = v;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    /// `MaxLength := n`; 0 is unlimited.
    pub fn set_max_length(&mut self, n: i32) {
        if n != self.max_length {
            self.max_length = n;
            self.ed.max_length = n.max(0) as usize;
            self.ctl.mark_dirty(Dirty::CONTENT);
        }
    }
    /// `PasswordChar := c`; `None` (or `#0`) shows the text.  Sets
    /// `EchoMode` to match.
    pub fn set_password_char(&mut self, c: Option<char>) {
        let c = c.filter(|c| *c != '\0');
        self.echo_mode = if c.is_some() {
            EchoMode::Password
        } else {
            EchoMode::Normal
        };
        if c != self.password_char {
            self.password_char = c;
            self.ed.password = c;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    /// `EchoMode`.
    pub fn echo_mode(&self) -> EchoMode {
        self.echo_mode
    }
    /// `EchoMode := m`: `emPassword` shows `PasswordChar` (`*` if none),
    /// `emNone` blanks.
    pub fn set_echo_mode(&mut self, m: EchoMode) {
        let pc = match m {
            EchoMode::Normal => None,
            EchoMode::Password => Some(self.password_char.filter(|c| *c != ' ').unwrap_or('*')),
            EchoMode::None => Some(' '),
        };
        self.set_password_char(pc);
        self.echo_mode = m;
    }
    /// `CharCase`.
    pub fn char_case(&self) -> EditCharCase {
        self.char_case
    }
    /// `CharCase := c`: what is typed from now on, and the text now.
    pub fn set_char_case(&mut self, c: EditCharCase) {
        if c != self.char_case {
            self.char_case = c;
            self.ed.char_case = c;
            let t = c.apply(self.ctl.text());
            if t != self.ctl.text() && !self.ctl.base.is_loading() {
                self.ctl.set_text(t);
                self.ed.replace_text(self.ctl.text());
            }
            self.ctl.mark_dirty(Dirty::CONTENT);
        }
    }
    /// `NumbersOnly`: only digits can be typed.
    pub fn numbers_only(&self) -> bool {
        self.numbers_only
    }
    pub fn set_numbers_only(&mut self, v: bool) {
        if v != self.numbers_only {
            self.numbers_only = v;
            self.ed.numbers_only = v;
            self.ctl.mark_dirty(Dirty::CONTENT);
        }
    }
    /// `Alignment`: where the text sits (a native edit is made again).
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
    /// `AutoCompleteItems`: what `AutoComplete` completes from.
    pub fn auto_complete_items(&self) -> &Strings {
        &self.auto_complete_items
    }
    pub fn auto_complete_items_mut(&mut self) -> &mut Strings {
        &mut self.auto_complete_items
    }

    // ---- selection, clipboard, undo -------------------------------------------

    /// Brings the model up to a text set from outside (`ctl.set_text`).
    fn sync(&mut self) {
        if self.ed.chars().iter().copied().ne(self.ctl.text().chars()) {
            self.ed.set_text(self.ctl.text());
        }
    }
    fn selection_moved(&mut self) {
        self.sel_dirty.set(true);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// The model changed the text: the control's text follows.
    fn model_changed(&mut self, app: &mut App) {
        self.ctl.text = self.ed.text();
        self.selection_moved();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    /// The x (client pixels) of the boundary before char `i`, as painted last: where a selection handle goes.
    pub fn char_x(&self, m: &dyn TextMetrics, i: usize) -> i32 {
        self.text_left.get() + self.ed.x_at(m, &self.ctl.font, i)
    }
    /// `SelStart`: where the selection starts (the caret without one).
    pub fn sel_start(&self) -> usize {
        self.ed.selection().0
    }
    /// `SelStart := i`: the caret to `i`, nothing selected.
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
    /// `SelLength := n`: selects `n` chars from `SelStart`.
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
    /// `SelectAll`.
    pub fn select_all(&mut self) {
        self.sync();
        self.ed.select_all();
        self.selection_moved();
    }
    /// `ClearSelection`: deletes the selected text.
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
    /// `Modified`: the user changed the text since it was last set.
    pub fn modified(&self) -> bool {
        self.ed.modified
    }
    pub fn set_modified(&mut self, v: bool) {
        self.ed.modified = v;
    }
    /// The selection model (caret, selection, undo).
    pub fn editor(&self) -> &LineEditor {
        &self.ed
    }

    /// `AutoComplete`: after typing at the end, the first item that starts
    /// with the text fills the rest, selected.
    fn complete(&mut self) {
        if !self.auto_complete
            || self.ed.has_selection()
            || self.ed.caret != self.ed.len()
            || self.ed.is_empty()
        {
            return;
        }
        let typed = self.ed.text();
        let low = typed.to_lowercase();
        let Some(hit) = self.auto_complete_items.iter().find(|s| {
            s.to_lowercase().starts_with(&low) && s.chars().count() > typed.chars().count()
        }) else {
            return;
        };
        let rest: String = hit.chars().skip(typed.chars().count()).collect();
        let n = self.ed.len();
        let mut all = self.ed.chars().to_vec();
        all.extend(rest.chars());
        let s: String = all.into_iter().collect();
        self.ed.replace_text(&s);
        self.ed.set_selection(n, rest.chars().count());
        self.ed.caret = self.ed.len();
        self.ed.anchor = n;
    }

    fn display_text(&self) -> String {
        self.ed.shown()
    }
}

crate::impl_component!(Edit, class = "Edit", control = ctl);

impl Component for Edit {
    fn loaded(&mut self, _app: &mut App) {
        self.ed.set_text(self.ctl.text());
    }
}

impl Control for Edit {
    fn data_value(&self) -> Option<String> {
        Some(self.text().to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_text(value);
    }
    fn native_kind(&self) -> NativeKind {
        NativeKind::Edit
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::DELETE
                | VirtualKey::BACK
        ) || is_text_editing_key(key, shift)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        if !self.ctl.auto_size() {
            return None;
        }
        Some(Size::new(
            self.ctl.width(),
            m.text_height(self.ctl.font()) + 7,
        ))
    }
    fn text_changed(&mut self, app: &mut App) {
        self.sync();
        if self.ctl.base.is_loading() {
            return;
        }
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn native_text_changed(&mut self, app: &mut App, mut text: String) {
        // A native edit without the styles (GTK): the text is put right.
        let fixed = {
            let t = self.char_case.apply(&text);
            if self.numbers_only {
                t.chars().filter(char::is_ascii_digit).collect()
            } else {
                t
            }
        };
        if fixed != text {
            text = fixed;
            self.sel_dirty.set(true);
            self.ctl.mark_dirty(Dirty::CONTENT);
        }
        if self.ctl.text != text {
            self.ed.record_text(&text);
            self.ctl.text = text;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn user_message(&mut self, _app: &mut App, args: &mut UserArgs) {
        if args.id == EDIT_NATIVE_SELECTION {
            self.sync();
            self.ed
                .set_selection(args.wparam.max(0) as usize, args.lparam.max(0) as usize);
        }
    }
    fn do_enter(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_enter, app, self, &mut ());
        // VCL: `AutoSelect` selects everything on entry, but not when a
        // click focused the edit (the click places the caret).
        if self.auto_select && !app.focus_by_mouse() {
            self.select_all();
        }
        self.ctl.invalidate();
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        crate::fire!(self.on_editing_done, app, self, &mut ());
        self.ctl.invalidate();
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        self.sync();
        self.ed.read_only = self.read_only;
        match self.ed.key(app, key, args.shift) {
            LineChange::Ignored => return,
            LineChange::Moved => self.selection_moved(),
            LineChange::Changed => self.model_changed(app),
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if self.read_only || ch.is_control() {
            return;
        }
        self.sync();
        args.ch = None;
        if self.ed.type_char(ch) {
            self.complete();
            self.model_changed(app);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        // Only a drawn edit gets the mouse (a native one keeps it).
        if args.button == MouseButton::Left {
            self.sync();
            let font = self.ctl.font.clone();
            let m = app.metrics();
            self.ed.click(
                m,
                &font,
                args.x - self.text_left.get(),
                args.shift.contains(ShiftKey::Shift),
            );
            self.selecting = true;
            self.last_x = args.x;
            self.selection_moved();
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        self.last_x = args.x;
        if self.selecting {
            let font = self.ctl.font.clone();
            let m = app.metrics();
            self.ed.click(m, &font, args.x - self.text_left.get(), true);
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
        let font = self.ctl.font.clone();
        let m = app.metrics();
        self.ed
            .select_word_at(m, &font, self.last_x - self.text_left.get());
        // The word stays selected: the finger that is still down does not drag a new selection.
        self.selecting = false;
        self.selection_moved();
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        let mut inner;
        if material {
            use crate::visuals::ml;
            if self.ctl.border_style == BorderStyle::None {
                // An edit inside another control (`MdTextField`) that draws the outline and the background itself: no
                // second rounded outline, and nothing painted over the owner's icon; the text sits where its owner's
                // padding puts it.
                inner = r;
            } else {
                ml::field(
                    c,
                    r,
                    info.enabled,
                    info.focused,
                    self.ctl.mouse_over,
                    false,
                    info.color,
                );
                inner = r.inflate(-16, -2);
            }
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
            inner = framed_inner(c, r);
        }
        let color = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if self.ed.is_empty() && !self.text_hint.is_empty() && !info.focused {
            c.text_rect(
                inner,
                &self.text_hint,
                &info.font,
                Color::GRAY_TEXT,
                self.alignment,
                TextLayout::Center,
            );
            return;
        }
        if self.alignment != Alignment::LeftJustify {
            let tw = c.text_width(&self.display_text(), &info.font) + 1;
            let free = inner.width() - tw;
            if free > 0 {
                inner.left += if self.alignment == Alignment::Center {
                    free / 2
                } else {
                    free
                };
            }
        }
        self.text_left.set(inner.left);
        self.ed.paint_with(
            c,
            inner,
            &info.font,
            color,
            info.focused && !self.read_only,
            info.focused || !self.hide_selection,
        );
    }

    fn text_input_rect(&self) -> Option<Rect> {
        self.ed.caret_rect()
    }

    // ---- edit commands ---------------------------------------------------------

    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        let sel = self.ed.has_selection();
        let secret = self.password_char.is_some();
        match cmd {
            EditCommand::Copy => sel && !secret,
            EditCommand::Cut => sel && !secret && !self.read_only,
            EditCommand::Delete => sel && !self.read_only,
            EditCommand::Paste => !self.read_only,
            EditCommand::SelectAll => !self.ctl.text().is_empty(),
            EditCommand::Undo => self.ed.can_undo() && !self.read_only,
            EditCommand::Redo => self.ed.can_redo() && !self.read_only,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        self.sync();
        self.ed.read_only = self.read_only;
        // A native edit does the clipboard itself (its selection is the
        // live one); undo is the model's on every widgetset.
        if !matches!(cmd, EditCommand::Undo | EditCommand::Redo) {
            let id = self.ctl.base.id();
            if let Some(done) = app.with_ws(|app, ws| ws.edit_command(app, id, cmd)) {
                return done;
            }
        }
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
}

crate::published! {
    impl Edit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Text: Str { get(s) s.ctl.text().to_string(); set(s, v) s.set_text(v); }
        ReadOnly: Bool { get(s) s.read_only; set(s, v) s.set_read_only(v); }
        MaxLength: Int { get(s) s.max_length; set(s, v) s.set_max_length(v); }
        PasswordChar: Str { get(s) s.password_char.map(|c| c.to_string()).unwrap_or_default(); set(s, v) s.set_password_char(v.chars().next()); }
        EchoMode: Ident { get(s) s.echo_mode; set(s, v) s.set_echo_mode(v); }
        TextHint: Str (text_hint, set_text_hint);
        CharCase: Ident { get(s) s.char_case; set(s, v) s.set_char_case(v); }
        NumbersOnly: Bool { get(s) s.numbers_only; set(s, v) s.set_numbers_only(v); }
        Alignment: Ident { get(s) s.alignment; set(s, v) s.set_alignment(v); }
        AutoSelect: Bool (auto_select, set_auto_select);
        HideSelection: Bool { get(s) s.hide_selection; set(s, v) s.set_hide_selection(v); }
        AutoComplete: Bool (auto_complete, set_auto_complete);
        AutoCompleteItems: Strings { get(s) s.auto_complete_items.to_vec(); set(s, v) s.auto_complete_items.set_from_vec(v); }
        OnChange: Event (on_change);
        OnEditingDone: Event (on_editing_done);
    }
}
