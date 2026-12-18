//! `HotKey` (VCL `THotKey`, JVCL `TJvHotKey`): captures a key combination
//! as a `ShortCut`.  A combination in `InvalidKeys` gets `Modifiers`
//! instead; Backspace and Delete alone clear it.

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `InvalidKeys` members (`THKInvalidKey`): modifier combinations not
    /// taken as they are.
    pub enum HotKeyInvalid {
        None => "hcNone",
        Shift => "hcShift",
        Ctrl => "hcCtrl",
        Alt => "hcAlt",
        ShiftCtrl => "hcShiftCtrl",
        ShiftAlt => "hcShiftAlt",
        CtrlAlt => "hcCtrlAlt",
        ShiftCtrlAlt => "hcShiftCtrlAlt",
    }
}

crate::ccl_enum! {
    /// `Modifiers` members (`THKModifier`).
    pub enum HotKeyModifier {
        Shift => "hkShift",
        Ctrl => "hkCtrl",
        Alt => "hkAlt",
        Ext => "hkExt",
    }
}

/// The `InvalidKeys` member a modifier state is.
fn combination(s: ShiftState) -> HotKeyInvalid {
    match (
        s.contains(ShiftKey::Shift),
        s.contains(ShiftKey::Ctrl),
        s.contains(ShiftKey::Alt),
    ) {
        (false, false, false) => HotKeyInvalid::None,
        (true, false, false) => HotKeyInvalid::Shift,
        (false, true, false) => HotKeyInvalid::Ctrl,
        (false, false, true) => HotKeyInvalid::Alt,
        (true, true, false) => HotKeyInvalid::ShiftCtrl,
        (true, false, true) => HotKeyInvalid::ShiftAlt,
        (false, true, true) => HotKeyInvalid::CtrlAlt,
        (true, true, true) => HotKeyInvalid::ShiftCtrlAlt,
    }
}

fn is_modifier_key(k: VirtualKey) -> bool {
    // VK_SHIFT, VK_CONTROL, VK_MENU and their left/right forms, the
    // Windows keys.
    matches!(k.0, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C)
}

/// `HotKey`.
#[derive(Debug)]
pub struct HotKey {
    pub(crate) ctl: ControlBase,
    hot_key: ShortCut,
    pub(crate) invalid_keys: EnumSet<HotKeyInvalid>,
    pub(crate) modifiers: EnumSet<HotKeyModifier>,
    /// The modifiers held while no key is down yet (shown as `Ctrl+`).
    held: ShiftState,
    pub on_change: Event<()>,
}

impl Default for HotKey {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 19);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        HotKey {
            ctl,
            hot_key: ShortCut::parse("Alt+A").unwrap_or_default(),
            invalid_keys: EnumSet::of(&[HotKeyInvalid::None, HotKeyInvalid::Shift]),
            modifiers: EnumSet::of(&[HotKeyModifier::Alt]),
            held: ShiftState::empty(),
            on_change: Event::new(),
        }
    }
}

impl HotKey {
    /// `HotKey`: the combination.
    pub fn hot_key(&self) -> ShortCut {
        self.hot_key
    }
    pub fn set_hot_key(&mut self, s: ShortCut) {
        self.hot_key = s;
        self.ctl.invalidate();
    }
    crate::property! {
        /// `InvalidKeys`.
        invalid_keys, set_invalid_keys: EnumSet<HotKeyInvalid>;
        /// `Modifiers`: put on a combination in `InvalidKeys`.
        modifiers, set_modifiers: EnumSet<HotKeyModifier>;
    }
    /// The combination `key` with `shift` would be, after `InvalidKeys`.
    pub fn resolve(&self, key: VirtualKey, shift: ShiftState) -> ShortCut {
        let mut s = ShiftState::empty();
        for k in [ShiftKey::Shift, ShiftKey::Ctrl, ShiftKey::Alt] {
            if shift.contains(k) {
                s.include(k);
            }
        }
        if self.invalid_keys.contains(combination(s)) {
            s = ShiftState::empty();
            for (m, k) in [
                (HotKeyModifier::Shift, ShiftKey::Shift),
                (HotKeyModifier::Ctrl, ShiftKey::Ctrl),
                (HotKeyModifier::Alt, ShiftKey::Alt),
            ] {
                if self.modifiers.contains(m) {
                    s.include(k);
                }
            }
        }
        ShortCut::new(key, s)
    }
    /// What the control shows.
    pub fn text(&self) -> String {
        if self.held != ShiftState::empty() {
            let mut out = String::new();
            for (k, n) in [
                (ShiftKey::Ctrl, "Ctrl+"),
                (ShiftKey::Shift, "Shift+"),
                (ShiftKey::Alt, "Alt+"),
            ] {
                if self.held.contains(k) {
                    out.push_str(n);
                }
            }
            return out;
        }
        if self.hot_key.key.is_none() {
            "None".into()
        } else {
            self.hot_key.to_string()
        }
    }
    fn change(&mut self, app: &mut App, s: ShortCut) {
        self.held = ShiftState::empty();
        self.ctl.invalidate();
        if s != self.hot_key {
            self.hot_key = s;
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
}

crate::impl_component!(HotKey, class = "HotKey", control = ctl);
impl Component for HotKey {}

impl Control for HotKey {
    fn accepts_children(&self) -> bool {
        false
    }
    /// Every key but Tab (which still moves the focus).
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        key != VirtualKey::TAB || shift.contains(ShiftKey::Ctrl)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 6,
        ))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        args.key = None;
        let plain = !args.shift.contains(ShiftKey::Ctrl)
            && !args.shift.contains(ShiftKey::Alt)
            && !args.shift.contains(ShiftKey::Shift);
        if is_modifier_key(key) {
            self.held = args.shift;
            self.ctl.invalidate();
        } else if plain && matches!(key, VirtualKey::BACK | VirtualKey::DELETE) {
            self.change(app, ShortCut::none());
        } else {
            let s = self.resolve(key, args.shift);
            self.change(app, s);
        }
    }
    fn key_up(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_up, app, self, args);
        if self.held != ShiftState::empty() {
            self.held = ShiftState::empty();
            self.ctl.invalidate();
        }
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        args.ch = None;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let area = crate::maskedit::paint_edit_box(c, self.ctl.width(), self.ctl.height(), info);
        let fg = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let text = self.text();
        c.text_rect(
            area,
            &text,
            &info.font,
            fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        if info.focused {
            let x = area.left + c.text_width(&text, &info.font);
            let th = c.text_height(&info.font);
            let y = area.top + (area.height() - th) / 2;
            c.line(
                Point::new(x, y),
                Point::new(x, y + th - 1),
                Color::WINDOW_TEXT,
                crate::graphics::PenStyle::Solid,
            );
        }
    }
}

crate::published! {
    impl HotKey {
        @base ctl;
        HotKey: ShortCut { get(s) s.hot_key; set(s, v) s.set_hot_key(v); }
        InvalidKeys: Set (invalid_keys, set_invalid_keys);
        Modifiers: Set (modifiers, set_modifiers);
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<HotKey>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_combinations_get_the_modifiers() {
        let h = HotKey::default();
        assert_eq!(
            h.resolve(VirtualKey::from_char('k'), ShiftState::empty())
                .to_string(),
            "Alt+K"
        );
        assert_eq!(
            h.resolve(
                VirtualKey::from_char('k'),
                ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])
            )
            .to_string(),
            "Ctrl+Shift+K"
        );
    }
}
