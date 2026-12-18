//! `MaskEdit`: an edit whose text follows an `EditMask`, Delphi's mask
//! syntax: `0` a digit, `9` a digit or blank, `#` a digit, sign or blank,
//! `L` a letter, `l` a letter or blank, `A` a letter or digit, `a` the same
//! or blank, `C` any character, `c` any or blank, `>` upper case from here,
//! `<` lower case, `<>` as typed, `\` the next character as it is, other
//! characters literally.  After the mask, `;1` keeps the literals in `Text`
//! (`;0` leaves them out) and `;_` is the blank character:
//! `!99/99/0000;1;_`.

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, Dirty, EditCommand, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::lineedit::{EditCharCase, LineChange, LineEditor};
use crate::messages::*;
use crate::types::*;

/// What a position of the mask takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Literal(char),
    Input {
        kind: char,
        required: bool,
        case: Case,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    AsTyped,
    Upper,
    Lower,
}

/// A parsed `EditMask`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mask {
    slots: Vec<Slot>,
    /// `;1`: `Text` keeps the literals.
    pub save_literals: bool,
    pub blank: char,
}

impl Mask {
    pub fn parse(mask: &str) -> Mask {
        if mask.is_empty() {
            return Mask {
                slots: Vec::new(),
                save_literals: true,
                blank: '_',
            };
        }
        // `body;save;blank`, the separators found from the right.
        let mut parts: Vec<&str> = Vec::new();
        let mut rest = mask;
        for _ in 0..2 {
            match rest.rfind(';').filter(|i| !rest[..*i].ends_with('\\')) {
                Some(i) if rest[i + 1..].chars().count() <= 1 => {
                    parts.push(&rest[i + 1..]);
                    rest = &rest[..i];
                }
                _ => break,
            }
        }
        parts.reverse();
        let (save, blank) = match parts.as_slice() {
            [s, b] => (s.trim() != "0", b.chars().next().unwrap_or('_')),
            [s] => (s.trim() != "0", '_'),
            _ => (true, '_'),
        };
        let mut slots = Vec::new();
        let mut case = Case::AsTyped;
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '!' => {}
                '\\' => {
                    if let Some(n) = chars.next() {
                        slots.push(Slot::Literal(n));
                    }
                }
                '<' if chars.peek() == Some(&'>') => {
                    chars.next();
                    case = Case::AsTyped;
                }
                '>' => case = Case::Upper,
                '<' => case = Case::Lower,
                '0' | 'L' | 'A' | 'C' => slots.push(Slot::Input {
                    kind: c,
                    required: true,
                    case,
                }),
                '9' | '#' | 'l' | 'a' | 'c' => slots.push(Slot::Input {
                    kind: c,
                    required: false,
                    case,
                }),
                c => slots.push(Slot::Literal(c)),
            }
        }
        Mask {
            slots,
            save_literals: save,
            blank,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
    fn fits(kind: char, c: char) -> bool {
        match kind {
            '0' | '9' => c.is_ascii_digit(),
            '#' => c.is_ascii_digit() || c == '+' || c == '-',
            'L' | 'l' => c.is_alphabetic(),
            'A' | 'a' => c.is_alphanumeric(),
            _ => !c.is_control(),
        }
    }
    /// The edit text with nothing typed: literals and blanks.
    pub fn empty_text(&self) -> String {
        self.slots
            .iter()
            .map(|s| match s {
                Slot::Literal(c) => *c,
                Slot::Input { .. } => self.blank,
            })
            .collect()
    }
    /// `value` (with or without literals) put into the mask.
    pub fn apply(&self, value: &str) -> String {
        self.apply_with(value, true)
    }
    /// [`apply`](Self::apply); a source character equal to a literal is
    /// skipped only when `with_literals` (the value holds the literals).
    pub fn apply_with(&self, value: &str, with_literals: bool) -> String {
        let mut out: Vec<char> = self.empty_text().chars().collect();
        let mut src = value.chars().peekable();
        for (i, s) in self.slots.iter().enumerate() {
            match s {
                Slot::Literal(l) => {
                    if with_literals && src.peek() == Some(l) {
                        src.next();
                    }
                }
                Slot::Input { kind, case, .. } => {
                    while let Some(&c) = src.peek() {
                        src.next();
                        // A blank (or the space `Text` shows for one) keeps
                        // the position empty, so later input stays in place.
                        if c == self.blank || c == ' ' {
                            break;
                        }
                        if Self::fits(*kind, c) {
                            out[i] = cased(c, *case);
                            break;
                        }
                    }
                }
            }
        }
        out.into_iter().collect()
    }
    /// `Text`: the edit text, without the literals unless `;1`, blanks as
    /// spaces trimmed.
    pub fn text_of(&self, edit_text: &str) -> String {
        let chars: Vec<char> = edit_text.chars().collect();
        let mut out = String::new();
        for (i, s) in self.slots.iter().enumerate() {
            let c = chars.get(i).copied().unwrap_or(self.blank);
            match s {
                Slot::Literal(l) if self.save_literals => out.push(*l),
                Slot::Literal(_) => {}
                Slot::Input { .. } => out.push(if c == self.blank { ' ' } else { c }),
            }
        }
        out.trim_end().to_string()
    }
    /// Whether every required position is filled.
    pub fn is_complete(&self, edit_text: &str) -> bool {
        let chars: Vec<char> = edit_text.chars().collect();
        self.slots.iter().enumerate().all(|(i, s)| match s {
            Slot::Input { required: true, .. } => chars.get(i).is_some_and(|c| *c != self.blank),
            _ => true,
        })
    }
    fn input_at(&self, i: usize) -> Option<(char, Case)> {
        match self.slots.get(i) {
            Some(Slot::Input { kind, case, .. }) => Some((*kind, *case)),
            _ => None,
        }
    }
    /// The first input position at or after `i`.
    fn next_input(&self, i: usize) -> Option<usize> {
        (i..self.slots.len()).find(|j| self.input_at(*j).is_some())
    }
    fn prev_input(&self, i: usize) -> Option<usize> {
        (0..i).rev().find(|j| self.input_at(*j).is_some())
    }
}

fn cased(c: char, case: Case) -> char {
    match case {
        Case::Upper => c.to_uppercase().next().unwrap_or(c),
        Case::Lower => c.to_lowercase().next().unwrap_or(c),
        Case::AsTyped => c,
    }
}

/// Draws an edit's box: the window color, a frame (blue when focused).
pub fn paint_edit_box(c: &mut dyn Canvas, w: i32, h: i32, info: &PaintInfo) -> Rect {
    let r = Rect::bounds(0, 0, w, h);
    let back = if info.enabled {
        info.color
    } else {
        Color::BTN_FACE
    };
    if crate::visuals::ml::on() && c.character_cell().is_none() {
        crate::visuals::ml::field(c, r, info.enabled, info.focused, false, false, info.color);
        return Rect::new(12, 2, w - 12, h - 2);
    }
    c.fill_rect(r, back);
    if c.character_cell().is_none() {
        c.frame_rect(
            r,
            if info.focused {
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
        r.inflate(-4, -2)
    } else {
        r
    }
}

/// `MaskEdit`.
#[derive(Debug)]
pub struct MaskEdit {
    pub(crate) ctl: ControlBase,
    edit: LineEditor,
    mask_text: String,
    mask: Mask,
    /// `SpaceChar`: the blank, over the mask's own (`;_`).
    space_char: Option<char>,
    /// `TextHint`: shown gray while there is no text and no focus.
    pub text_hint: String,
    max_length: i32,
    /// `OnChange`: the text changed.
    pub on_change: Event<()>,
    /// `OnValidateError`: focus left with a required position empty.
    pub on_validate_error: Event<()>,
}

impl Default for MaskEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(120, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        MaskEdit {
            ctl,
            edit: LineEditor::default(),
            mask_text: String::new(),
            mask: Mask::parse(""),
            space_char: None,
            text_hint: String::new(),
            max_length: 0,
            on_change: Event::new(),
            on_validate_error: Event::new(),
        }
    }
}

impl MaskEdit {
    /// `EditMask`.
    pub fn edit_mask(&self) -> &str {
        &self.mask_text
    }
    pub fn set_edit_mask(&mut self, m: impl Into<String>) {
        let text = self.text();
        self.mask_text = m.into();
        self.mask = Mask::parse(&self.mask_text);
        if let Some(c) = self.space_char {
            self.mask.blank = c;
        }
        self.set_text(&text);
    }
    /// `SpaceChar`: the character shown in an empty position.
    pub fn space_char(&self) -> char {
        self.mask.blank
    }
    pub fn set_space_char(&mut self, c: char) {
        let text = self.text();
        self.space_char = Some(c);
        self.mask.blank = c;
        self.set_text(&text);
    }
    /// `MaxLength` (without a mask: the most characters typed).
    pub fn max_length(&self) -> i32 {
        self.max_length
    }
    pub fn set_max_length(&mut self, n: i32) {
        self.max_length = n;
        self.edit.max_length = n.max(0) as usize;
    }
    crate::property! {
        /// `TextHint`: the gray prompt shown while empty.
        text_hint, set_text_hint: String => Dirty::PAINT;
    }
    /// `CharCase` (without a mask; a mask has `>` and `<`).
    pub fn char_case(&self) -> EditCharCase {
        self.edit.char_case
    }
    pub fn set_char_case(&mut self, c: EditCharCase) {
        self.edit.char_case = c;
    }
    /// `EditText := s`: the text as shown, literals and blanks included.
    pub fn set_edit_text(&mut self, s: &str) {
        if self.mask.is_empty() {
            self.set_text(s);
        } else {
            self.set_text(&self.mask.text_of(s));
        }
    }
    /// `ValidateEdit`: `OnValidationError` when a required position is
    /// empty; whether the text is complete.
    pub fn validate_edit(&mut self, app: &mut App) -> bool {
        if self.is_complete() {
            return true;
        }
        crate::fire!(self.on_validate_error, app, self, &mut ());
        false
    }
    /// `SelStart`.
    pub fn sel_start(&self) -> usize {
        self.edit.selection().0
    }
    /// `SelLength`.
    pub fn sel_length(&self) -> usize {
        let (a, b) = self.edit.selection();
        b - a
    }
    /// Selects `len` chars from `start`.
    pub fn select(&mut self, start: usize, len: usize) {
        self.edit.set_selection(start, len);
        self.ctl.invalidate();
    }
    /// `SelText`.
    pub fn sel_text(&self) -> String {
        self.edit.selected_text()
    }
    /// `SelectAll`.
    pub fn select_all(&mut self) {
        self.edit.select_all();
        self.ctl.invalidate();
    }
    /// `Modified`.
    pub fn modified(&self) -> bool {
        self.edit.modified
    }
    pub fn set_modified(&mut self, v: bool) {
        self.edit.modified = v;
    }
    /// `Text`: what was typed (see the mask's `;1`).
    pub fn text(&self) -> String {
        if self.mask.is_empty() {
            self.edit.text()
        } else {
            self.mask.text_of(&self.edit.text())
        }
    }
    pub fn set_text(&mut self, t: &str) {
        let shown = if self.mask.is_empty() {
            t.to_string()
        } else {
            self.mask.apply_with(t, self.mask.save_literals)
        };
        self.edit.set_text(&shown);
        self.edit
            .move_to(self.mask.next_input(0).unwrap_or(0), false);
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// `EditText`: the text with the literals and blanks, as shown.
    pub fn edit_text(&self) -> String {
        self.edit.text()
    }
    /// `IsMasked`.
    pub fn is_masked(&self) -> bool {
        !self.mask.is_empty()
    }
    /// Whether every required position is filled (`ValidateEdit`).
    pub fn is_complete(&self) -> bool {
        self.mask.is_empty() || self.mask.is_complete(&self.edit.text())
    }
    /// `EditText` with nothing typed: the literals and blanks only.
    pub fn empty_edit_text(&self) -> String {
        self.mask.empty_text()
    }
    pub fn read_only(&self) -> bool {
        self.edit.read_only
    }
    pub fn set_read_only(&mut self, v: bool) {
        self.edit.read_only = v;
    }
    /// Types `ch` into the mask at the caret: over the next input
    /// position, if it fits.
    fn type_masked(&mut self, ch: char) -> bool {
        let Some(at) = self.mask.next_input(self.edit.caret) else {
            return false;
        };
        let (kind, case) = self.mask.input_at(at).unwrap();
        if !Mask::fits(kind, ch) {
            return false;
        }
        let mut chars: Vec<char> = self.edit.chars().to_vec();
        let Some(slot) = chars.get_mut(at) else {
            return false;
        };
        *slot = cased(ch, case);
        let s: String = chars.into_iter().collect();
        self.edit.checkpoint();
        self.edit.replace_text(&s);
        self.edit.modified = true;
        let next = self.mask.next_input(at + 1).unwrap_or(at + 1);
        self.edit.move_to(next, false);
        true
    }
    fn changed(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
    }
}

crate::impl_component!(MaskEdit, class = "MaskEdit", control = ctl);
impl Component for MaskEdit {}

impl Control for MaskEdit {
    fn text_input_rect(&self) -> Option<Rect> {
        self.edit.caret_rect()
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::BACK
                | VirtualKey::DELETE
        )
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn data_value(&self) -> Option<String> {
        Some(self.text())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_text(value);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        self.edit.command_enabled(cmd)
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        match self.edit.command(app, cmd) {
            LineChange::Ignored => false,
            LineChange::Moved => {
                self.ctl.invalidate();
                true
            }
            LineChange::Changed => {
                // A paste or undo: the text through the mask again.
                if !self.mask.is_empty()
                    && matches!(
                        cmd,
                        EditCommand::Paste | EditCommand::Cut | EditCommand::Delete
                    )
                {
                    let t = self.edit.text();
                    let caret = self.edit.caret;
                    self.edit.replace_text(
                        &self
                            .mask
                            .apply_with(&self.mask.text_of(&t), self.mask.save_literals),
                    );
                    self.edit.move_to(caret, false);
                }
                self.changed(app);
                true
            }
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if self.mask.is_empty() {
            match self.edit.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.ctl.invalidate(),
                LineChange::Changed => self.changed(app),
            }
            args.key = None;
            return;
        }
        // In a mask, deleting blanks a position; the literals stay.
        let blank_at = |me: &mut Self, at: usize| {
            let mut chars: Vec<char> = me.edit.chars().to_vec();
            if let Some(c) = chars.get_mut(at) {
                *c = me.mask.blank;
            }
            let s: String = chars.into_iter().collect();
            me.edit.checkpoint();
            me.edit.replace_text(&s);
            me.edit.modified = true;
        };
        match key {
            VirtualKey::BACK if !self.edit.read_only => {
                if let Some(at) = self.mask.prev_input(self.edit.caret) {
                    blank_at(self, at);
                    self.edit.move_to(at, false);
                    self.changed(app);
                }
            }
            VirtualKey::DELETE if !self.edit.read_only => {
                if let Some(at) = self.mask.next_input(self.edit.caret) {
                    blank_at(self, at);
                    self.edit.move_to(at, false);
                    self.changed(app);
                }
            }
            _ => match self.edit.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.ctl.invalidate(),
                // A paste: the text through the mask again.
                LineChange::Changed => {
                    let t = self.edit.text();
                    let caret = self.edit.caret;
                    let shown = self
                        .mask
                        .apply_with(&self.mask.text_of(&t), self.mask.save_literals);
                    self.edit.replace_text(&shown);
                    self.edit.move_to(caret, false);
                    self.changed(app);
                }
            },
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if self.edit.read_only || ch.is_control() {
            return;
        }
        let changed = if self.mask.is_empty() {
            self.edit.type_char(ch)
        } else {
            self.type_masked(ch)
        };
        args.ch = None;
        if changed {
            self.changed(app);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            let font = self.ctl.font.clone();
            app.set_focus(self.ctl.base.id());
            let m = app.metrics();
            self.edit
                .click(m, &font, args.x - 4, args.shift.contains(ShiftKey::Shift));
            self.ctl.invalidate();
        }
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        let typed = self.edit.text() != self.mask.empty_text();
        if typed && !self.is_complete() {
            crate::fire!(self.on_validate_error, app, self, &mut ());
        }
        self.ctl.invalidate();
    }
    fn do_enter(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_enter, app, self, &mut ());
        self.ctl.invalidate();
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let area = paint_edit_box(c, self.ctl.width(), self.ctl.height(), info);
        let fg = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if !info.focused
            && !self.text_hint.is_empty()
            && (self.edit.is_empty() || self.edit.text() == self.mask.empty_text())
        {
            c.text_rect(
                area,
                &self.text_hint,
                &info.font,
                Color::GRAY_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            return;
        }
        self.edit.paint(c, area, &info.font, fg, info.focused);
    }
}

crate::published! {
    impl MaskEdit {
        @base ctl;
        EditMask: Str { get(s) s.mask_text.clone(); set(s, v) s.set_edit_mask(v); }
        Text: Str { get(s) s.text(); set(s, v) s.set_text(&v); }
        ReadOnly: Bool { get(s) s.edit.read_only; set(s, v) s.set_read_only(v); }
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        MaxLength: Int { get(s) s.max_length; set(s, v) s.set_max_length(v); }
        TextHint: Str (text_hint, set_text_hint);
        SpaceChar: Str { get(s) s.mask.blank.to_string(); set(s, v) s.set_space_char(v.chars().next().unwrap_or('_')); }
        CharCase: Ident { get(s) s.edit.char_case; set(s, v) s.set_char_case(v); }
        OnChange: Event (on_change);
        OnValidateError: Event (on_validate_error);
        #[nostore] OnValidationError: Event (on_validate_error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_mask_takes_digits_only_and_keeps_its_literals() {
        let m = Mask::parse("!99/99/0000;1;_");
        assert_eq!(m.empty_text(), "__/__/____");
        assert_eq!(m.apply("21102026"), "21/10/2026");
        assert_eq!(m.text_of("21/10/2026"), "21/10/2026");
        assert!(!m.is_complete("21/10/20__"));
        let phone = Mask::parse("(000) 000-0000;0;_");
        assert_eq!(phone.text_of(&phone.apply("5551234567")), "5551234567");
        let code = Mask::parse(">LL-0000");
        assert_eq!(code.apply("ab-1234"), "AB-1234");
        // An empty position survives the round trip through `Text`.
        let time = Mask::parse("99:99;1;_");
        assert_eq!(time.apply(&time.text_of("1_:34")), "1_:34");
        assert_eq!(time.apply("1_:34"), "1_:34");
        let unsaved = Mask::parse("99:99;0;_");
        assert_eq!(unsaved.apply(&unsaved.text_of("1_:34")), "1_:34");
        // A blank character outside ASCII.
        assert_eq!(Mask::parse("00;1;\u{2022}").blank, '\u{2022}');
    }

    // Ticket EDITOR-22.
    #[test]
    fn a_value_character_equal_to_a_literal_is_kept() {
        let m = Mask::parse("\\1-000;0;_");
        assert_eq!(m.text_of(&m.apply_with("123", false)), "123");
        let d = Mask::parse("00/00/0000;1;_");
        assert_eq!(d.apply_with("12/31/2026", true), "12/31/2026");
    }

    #[test]
    fn typing_skips_literals_and_backspace_blanks() {
        let mut app = App::headless();
        let e = app.create::<MaskEdit>(None);
        app[e].set_edit_mask("99:99;1;_");
        for ch in "1x23".chars() {
            app.with_taken_as::<MaskEdit, _>(e, |app, m| {
                m.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
            });
        }
        assert_eq!(app[e].edit_text(), "12:3_");
        app.with_taken_as::<MaskEdit, _>(e, |app, m| {
            m.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::BACK),
                    shift: ShiftState::empty(),
                },
            )
        });
        assert_eq!(app[e].edit_text(), "12:__");
        assert_eq!(app[e].text(), "12:");
    }
}
