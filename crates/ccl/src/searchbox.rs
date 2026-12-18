//! `SearchBox` (VCL `TSearchBox`): an edit with a search button that
//! fires `OnInvokeSearch` (also on Enter), and a clear button while there
//! is text.

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, EditCommand, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::lineedit::{BoxGlyph, EditBox, LineChange};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `SearchIndicator`: the button's picture.
    pub enum SearchIndicator {
        Text => "sbiText",
        Audio => "sbiAudio",
    }
}

const CLEAR: usize = 0;
const SEARCH: usize = 1;

/// `SearchBox`.
#[derive(Debug)]
pub struct SearchBox {
    pub ctl: ControlBase,
    pub(crate) b: EditBox,
    pub(crate) search_indicator: SearchIndicator,
    pub(crate) button_width: i32,
    /// `ShowClearButton`: a cross empties the box (while it has text).
    pub(crate) show_clear_button: bool,
    /// `ShowSearchButton`: the magnifier button (off: a filter box with only the cross).
    pub(crate) show_search_button: bool,
    /// `InvokeOnChange`: every change searches (instant search).
    pub(crate) invoke_on_change: bool,
    pub on_change: Event<()>,
    /// `OnInvokeSearch`: Enter or the search button.
    pub on_invoke_search: Event<()>,
}

impl Default for SearchBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        let mut s = SearchBox {
            ctl,
            b: EditBox::new(&[BoxGlyph::Clear, BoxGlyph::Search]),
            search_indicator: SearchIndicator::Text,
            button_width: 23,
            show_clear_button: true,
            show_search_button: true,
            invoke_on_change: false,
            on_change: Event::new(),
            on_invoke_search: Event::new(),
        };
        s.b.text_hint = "Search".into();
        s.sync_buttons();
        s
    }
}

impl SearchBox {
    /// `Text`.
    pub fn text(&self) -> String {
        self.b.ed.text()
    }
    pub fn set_text(&mut self, s: impl AsRef<str>) {
        self.b.ed.set_text(s.as_ref());
        self.sync_buttons();
        self.ctl.invalidate();
    }
    /// Whether the clear cross is showing (the box has text and `ShowClearButton` is on).
    pub fn clear_button_visible(&self) -> bool {
        self.b.buttons[CLEAR].visible
    }
    /// `SelectAll`.
    pub fn select_all(&mut self) {
        self.b.ed.select_all();
        self.ctl.invalidate();
    }
    /// `SelText`.
    pub fn selected_text(&self) -> String {
        self.b.ed.selected_text()
    }
    /// `TextHint`.
    pub fn text_hint(&self) -> &str {
        &self.b.text_hint
    }
    pub fn set_text_hint(&mut self, s: impl Into<String>) {
        self.b.text_hint = s.into();
        self.ctl.invalidate();
    }
    /// `MaxLength`: the most characters typed (0: no limit).
    pub fn set_max_length(&mut self, n: i64) {
        self.b.ed.max_length = n.max(0) as usize;
    }
    /// `ButtonWidth`.
    pub fn button_width(&self) -> i32 {
        self.button_width
    }
    pub fn set_button_width(&mut self, w: i32) {
        self.button_width = w;
        self.sync_buttons();
    }
    crate::property! {
        /// `SearchIndicator`.
        search_indicator, set_search_indicator: SearchIndicator;
        /// `InvokeOnChange`: search as the text changes.
        invoke_on_change, set_invoke_on_change: bool;
    }
    /// `ShowClearButton`.
    pub fn show_clear_button(&self) -> bool {
        self.show_clear_button
    }
    pub fn set_show_clear_button(&mut self, v: bool) {
        self.show_clear_button = v;
        self.sync_buttons();
    }
    /// `ShowSearchButton`.
    pub fn show_search_button(&self) -> bool {
        self.show_search_button
    }
    pub fn set_show_search_button(&mut self, v: bool) {
        self.show_search_button = v;
        self.sync_buttons();
    }
    fn sync_buttons(&mut self) {
        let w = self.button_width;
        self.b.buttons[CLEAR].visible = self.show_clear_button && !self.b.ed.is_empty();
        self.b.buttons[CLEAR].width = w;
        self.b.buttons[SEARCH].width = w;
        self.b.buttons[SEARCH].visible = self.show_search_button;
        self.ctl.invalidate();
    }
    /// Fires `OnInvokeSearch` (the search button, Enter).
    pub fn invoke_search(&mut self, app: &mut App) {
        crate::fire!(self.on_invoke_search, app, self, &mut ());
    }
    /// Empties the box (the clear button, Escape).
    pub fn clear(&mut self, app: &mut App) {
        if !self.b.ed.is_empty() {
            self.b.ed.checkpoint();
            self.b.ed.replace_text("");
            self.typed(app);
        }
    }
    fn typed(&mut self, app: &mut App) {
        self.sync_buttons();
        crate::fire!(self.on_change, app, self, &mut ());
        if self.invoke_on_change {
            self.invoke_search(app);
        }
    }
}

crate::impl_component!(SearchBox, class = "SearchBox", control = ctl);
impl Component for SearchBox {}

impl Control for SearchBox {
    fn data_value(&self) -> Option<String> {
        Some(self.text())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_text(value);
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
                | VirtualKey::BACK
                | VirtualKey::DELETE
                | VirtualKey::RETURN
        ) || (key == VirtualKey::ESCAPE && !self.b.ed.is_empty())
            || crate::stdctrls::is_text_editing_key(key, shift)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        match key {
            VirtualKey::RETURN => self.invoke_search(app),
            VirtualKey::ESCAPE if !self.b.ed.is_empty() => self.clear(app),
            _ => match self.b.ed.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.ctl.invalidate(),
                LineChange::Changed => self.typed(app),
            },
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        args.ch = None;
        if self.b.ed.type_char(ch) {
            self.typed(app);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        match self
            .b
            .button_at(self.ctl.width(), self.ctl.height(), args.x, args.y)
        {
            Some((CLEAR, _)) => self.clear(app),
            Some(_) => self.invoke_search(app),
            None => {
                let font = self.ctl.font.clone();
                self.b.click_text(
                    app.metrics(),
                    &font,
                    args.x,
                    args.shift.contains(ShiftKey::Shift),
                );
                self.ctl.invalidate();
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let font = self.ctl.font.clone();
        if self.b.drag_text(app.metrics(), &font, args.x) {
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.b.dragging = false;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.b.paint(c, self.ctl.width(), self.ctl.height(), info);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        self.b.ed.command_enabled(cmd)
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        match self.b.ed.command(app, cmd) {
            LineChange::Ignored => false,
            LineChange::Moved => {
                self.ctl.invalidate();
                true
            }
            LineChange::Changed => {
                self.typed(app);
                true
            }
        }
    }
}

crate::published! {
    impl SearchBox {
        @base ctl;
        Text: Str { get(s) s.text(); set(s, v) s.set_text(&v); }
        TextHint: Str { get(s) s.b.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        SearchIndicator: Ident (search_indicator, set_search_indicator);
        ButtonWidth: Int { get(s) s.button_width; set(s, v) s.set_button_width(v); }
        ShowClearButton: Bool { get(s) s.show_clear_button; set(s, v) s.set_show_clear_button(v); }
        ShowSearchButton: Bool { get(s) s.show_search_button; set(s, v) s.set_show_search_button(v); }
        InvokeOnChange: Bool (invoke_on_change, set_invoke_on_change);
        ReadOnly: Bool { get(s) s.b.ed.read_only; set(s, v) s.b.ed.read_only = v; }
        CharCase: Ident { get(s) s.b.ed.char_case; set(s, v) s.b.ed.char_case = v; }
        MaxLength: Int { get(s) s.b.ed.max_length as i64; set(s, v) s.set_max_length(v); }
        OnChange: Event (on_change);
        OnInvokeSearch: Event (on_invoke_search);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<SearchBox>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{Message, MouseArgs, MouseMoveArgs};

    #[test]
    fn dragging_in_the_text_selects_it_and_releasing_stops() {
        let mut app = App::headless();
        let form = app.create_form::<crate::forms::Form>();
        let sb = app.create::<SearchBox>(Some(form.id()));
        app.set_parent(sb.id(), Some(form.id()));
        app.get_mut::<SearchBox>(sb)
            .unwrap()
            .set_text("hello world");
        app.control_mut(sb)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 300, 24);
        app.sync();
        // The first paint tells the box where its text starts; headless metrics are one cell per character.
        let down = |x| {
            Message::MouseDown(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y: 10,
            })
        };
        let mv = |x| {
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x,
                y: 10,
            })
        };
        let cell = app.metrics().text_width("a", &Font::default()).max(1);
        app.dispatch(sb.id(), down(4));
        app.dispatch(sb.id(), mv(4 + cell * 5));
        assert_eq!(
            app.get::<SearchBox>(sb).unwrap().selected_text(),
            "hello",
            "dragging to the right selects"
        );
        app.dispatch(sb.id(), mv(4 + cell * 8));
        assert_eq!(
            app.get::<SearchBox>(sb).unwrap().selected_text(),
            "hello wo",
            "and keeps extending"
        );
        app.dispatch(sb.id(), mv(4));
        assert_eq!(
            app.get::<SearchBox>(sb).unwrap().selected_text(),
            "",
            "back to where it started"
        );
        app.dispatch(
            sb.id(),
            Message::MouseUp(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x: 4,
                y: 10,
            }),
        );
        app.dispatch(sb.id(), mv(4 + cell * 5));
        assert_eq!(
            app.get::<SearchBox>(sb).unwrap().selected_text(),
            "",
            "moving without the button selects nothing"
        );
    }
}
