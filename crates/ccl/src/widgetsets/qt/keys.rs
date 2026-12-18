//! Tables that need no Qt: Qt key codes and modifier bits as CCL's virtual
//! keys and shift states, cursor shapes, shortcut text, color packing.
//! (Qt's `Qt::Key`, `Qt::KeyboardModifier`, `Qt::MouseButton` and
//! `Qt::CursorShape` values are stable across platforms.)

use crate::types::*;

pub const MOD_SHIFT: i32 = 0x0200_0000;
pub const MOD_CTRL: i32 = 0x0400_0000;
pub const MOD_ALT: i32 = 0x0800_0000;
pub const MOD_META: i32 = 0x1000_0000;
pub const MOD_KEYPAD: i32 = 0x2000_0000;

pub const BTN_LEFT: i32 = 1;
pub const BTN_RIGHT: i32 = 2;
pub const BTN_MIDDLE: i32 = 4;

/// Qt modifiers and the buttons held, as CCL's shift state.  (On macOS Qt
/// reports Cmd as Control: shortcuts then work as on the other systems.)
pub fn shift_of(mods: i32, buttons: i64) -> ShiftState {
    let mut s = ShiftState::empty();
    for (mask, key) in [
        (MOD_SHIFT, ShiftKey::Shift),
        (MOD_CTRL, ShiftKey::Ctrl),
        (MOD_ALT, ShiftKey::Alt),
        (MOD_META, ShiftKey::Meta),
    ] {
        if mods & mask != 0 {
            s.include(key);
        }
    }
    for (mask, key) in [
        (BTN_LEFT, ShiftKey::Left),
        (BTN_RIGHT, ShiftKey::Right),
        (BTN_MIDDLE, ShiftKey::Middle),
    ] {
        if buttons & i64::from(mask) != 0 {
            s.include(key);
        }
    }
    s
}

pub fn mouse_button(b: i32) -> MouseButton {
    match b {
        BTN_RIGHT => MouseButton::Right,
        BTN_MIDDLE => MouseButton::Middle,
        _ => MouseButton::Left,
    }
}

/// A Qt key code (and modifiers: the keypad bit) as the virtual key CCL (and
/// Windows) names it.
pub fn virtual_key(key: i32, mods: i32) -> Option<VirtualKey> {
    let keypad = mods & MOD_KEYPAD != 0;
    let vk: i32 = match key {
        0x41..=0x5a => key,
        0x61..=0x7a => key - 0x20,
        0x30..=0x39 if keypad => 0x60 + (key - 0x30),
        0x30..=0x39 => key,
        0x20 => 0x20,
        0x2a if keypad => 0x6A,
        0x2b if keypad => 0x6B,
        0x2d if keypad => 0x6D,
        0x2e if keypad => 0x6E,
        0x2f if keypad => 0x6F,
        0x0100_0030..=0x0100_0047 => 0x70 + (key - 0x0100_0030), // F1..F24
        0x0100_0004 | 0x0100_0005 => 0x0D,
        0x0100_0000 => 0x1B,
        0x0100_0001 | 0x0100_0002 => 0x09,
        0x0100_0003 => 0x08,
        0x0100_0007 => 0x2E,
        0x0100_0006 => 0x2D,
        0x0100_0008 => 0x13,
        0x0100_0009 => 0x2C,
        0x0100_0010 => 0x24,
        0x0100_0011 => 0x23,
        0x0100_0012 => 0x25,
        0x0100_0013 => 0x26,
        0x0100_0014 => 0x27,
        0x0100_0015 => 0x28,
        0x0100_0016 => 0x21,
        0x0100_0017 => 0x22,
        0x0100_0020 => 0x10,
        0x0100_0021 => 0x11,
        0x0100_0022 => 0x5B,
        0x0100_0023 => 0x12,
        0x0100_0024 => 0x14,
        0x0100_0025 => 0x90,
        0x0100_0026 => 0x91,
        0x0100_0055 => 0x5D,
        0x2d | 0x5f => 0xBD,
        0x3d | 0x2b => 0xBB,
        0x2c | 0x3c => 0xBC,
        0x2e | 0x3e => 0xBE,
        0x2f | 0x3f => 0xBF,
        0x3b | 0x3a => 0xBA,
        0x27 | 0x22 => 0xDE,
        0x5b | 0x7b => 0xDB,
        0x5c | 0x7c => 0xDC,
        0x5d | 0x7d => 0xDD,
        0x60 | 0x7e => 0xC0,
        _ => return None,
    };
    Some(VirtualKey(vk as u16))
}

/// The name of a virtual key in a menu's accelerator column.
pub fn key_name(key: VirtualKey) -> Option<String> {
    let k = key.0;
    Some(match k {
        0x41..=0x5a | 0x30..=0x39 => char::from(k as u8).to_string(),
        0x70..=0x87 => format!("F{}", k - 0x6F),
        0x0D => "Return".into(),
        0x1B => "Esc".into(),
        0x09 => "Tab".into(),
        0x08 => "Backspace".into(),
        0x20 => "Space".into(),
        0x2E => "Del".into(),
        0x2D => "Ins".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDown".into(),
        0xBD => "-".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xBA => ";".into(),
        0xDE => "'".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xC0 => "`".into(),
        _ => return None,
    })
}

/// `Ctrl+Shift+O`: a shortcut as shown beside a menu item.
pub fn shortcut_text(sc: &ShortCut) -> String {
    let Some(key) = sc.key.and_then(key_name) else {
        return String::new();
    };
    let mut out = String::new();
    for (k, name) in [
        (ShiftKey::Ctrl, "Ctrl+"),
        (ShiftKey::Alt, "Alt+"),
        (ShiftKey::Shift, "Shift+"),
    ] {
        if sc.shift.contains(k) {
            out.push_str(name);
        }
    }
    out + &key
}

/// A color as `0xRRGGBB`.
pub fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

pub fn unpack_rgb(c: u32) -> (u8, u8, u8) {
    ((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// `Qt::CursorShape` of a CCL cursor; `None`: the control's default (the
/// parent's), and shapes >= 100 are custom images (`set_cursor_image`).
pub fn cursor_shape(c: Cursor) -> Option<i32> {
    Some(match c {
        Cursor::Default => return None,
        Cursor::Arrow | Cursor::UpArrow => 0,
        Cursor::Cross => 2,
        Cursor::IBeam => 4,
        Cursor::HourGlass | Cursor::SqlWait => 3,
        Cursor::AppStart => 16,
        Cursor::HandPoint => 13,
        Cursor::No | Cursor::NoDrop => 14,
        Cursor::SizeAll => 9,
        Cursor::SizeNESW => 7,
        Cursor::SizeNS => 5,
        Cursor::SizeNWSE => 8,
        Cursor::SizeWE => 6,
        Cursor::VSplit => 11,
        Cursor::HSplit => 12,
        Cursor::Drag => 18,
        Cursor::MultiDrag => 19,
        Cursor::Help => 15,
        Cursor::Custom1 => 100,
        Cursor::Custom2 => 101,
        Cursor::Custom3 => 102,
        Cursor::Custom4 => 103,
    })
}

/// The `QPalette::ColorRole` numbers used to map CCL's system colors.
pub mod role {
    pub const WINDOW_TEXT: i32 = 0;
    pub const BUTTON: i32 = 1;
    pub const LIGHT: i32 = 2;
    pub const MIDLIGHT: i32 = 3;
    pub const DARK: i32 = 4;
    pub const MID: i32 = 5;
    pub const TEXT: i32 = 6;
    pub const BRIGHT_TEXT: i32 = 7;
    pub const BUTTON_TEXT: i32 = 8;
    pub const BASE: i32 = 9;
    pub const WINDOW: i32 = 10;
    pub const SHADOW: i32 = 11;
    pub const HIGHLIGHT: i32 = 12;
    pub const HIGHLIGHTED_TEXT: i32 = 13;
    pub const TOOLTIP_BASE: i32 = 18;
    pub const TOOLTIP_TEXT: i32 = 19;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_function_keys() {
        assert_eq!(virtual_key(0x41, 0), Some(VirtualKey(0x41)));
        assert_eq!(virtual_key(0x7a, 0), Some(VirtualKey(0x5a)));
        assert_eq!(virtual_key(0x35, 0), Some(VirtualKey(0x35)));
        assert_eq!(virtual_key(0x0100_0030, 0), Some(VirtualKey::F1));
        assert_eq!(virtual_key(0x0100_0037, 0), Some(VirtualKey(0x77))); // F8
    }

    #[test]
    fn navigation_and_editing_keys() {
        assert_eq!(virtual_key(0x0100_0000, 0), Some(VirtualKey::ESCAPE));
        assert_eq!(virtual_key(0x0100_0001, 0), Some(VirtualKey::TAB));
        assert_eq!(virtual_key(0x0100_0002, MOD_SHIFT), Some(VirtualKey::TAB));
        assert_eq!(virtual_key(0x0100_0004, 0), Some(VirtualKey::RETURN));
        assert_eq!(
            virtual_key(0x0100_0005, MOD_KEYPAD),
            Some(VirtualKey::RETURN)
        );
        assert_eq!(virtual_key(0x0100_0012, 0), Some(VirtualKey::LEFT));
        assert_eq!(virtual_key(0x0100_0016, 0), Some(VirtualKey::PRIOR));
        assert_eq!(virtual_key(0x0100_0007, 0), Some(VirtualKey::DELETE));
        assert_eq!(virtual_key(0x0100_0003, 0), Some(VirtualKey::BACK));
    }

    #[test]
    fn the_keypad_has_its_own_codes() {
        assert_eq!(virtual_key(0x30, MOD_KEYPAD), Some(VirtualKey(0x60)));
        assert_eq!(virtual_key(0x39, MOD_KEYPAD), Some(VirtualKey(0x69)));
        assert_eq!(virtual_key(0x2b, MOD_KEYPAD), Some(VirtualKey(0x6B)));
        assert_eq!(virtual_key(0x2b, 0), Some(VirtualKey::OEM_PLUS));
        assert_eq!(virtual_key(0x2f, MOD_KEYPAD), Some(VirtualKey(0x6F)));
    }

    #[test]
    fn punctuation_maps_to_oem_codes() {
        assert_eq!(virtual_key(0x2d, 0), Some(VirtualKey::OEM_MINUS));
        assert_eq!(virtual_key(0x5f, MOD_SHIFT), Some(VirtualKey::OEM_MINUS));
        assert_eq!(virtual_key(0x3b, 0), Some(VirtualKey::OEM_1));
        assert_eq!(virtual_key(0x5b, 0), Some(VirtualKey::OEM_4));
        assert_eq!(virtual_key(0x5d, 0), Some(VirtualKey::OEM_6));
        assert_eq!(virtual_key(0x60, 0), Some(VirtualKey::OEM_3));
    }

    #[test]
    fn unknown_keys_have_no_virtual_key() {
        assert_eq!(virtual_key(0x0100_0099, 0), None);
        assert_eq!(virtual_key(0xe9, 0), None); // é: a character, not a key
    }

    #[test]
    fn modifiers_and_buttons_make_a_shift_state() {
        let s = shift_of(MOD_CTRL | MOD_SHIFT, i64::from(BTN_LEFT));
        assert!(
            s.contains(ShiftKey::Ctrl) && s.contains(ShiftKey::Shift) && s.contains(ShiftKey::Left)
        );
        assert!(!s.contains(ShiftKey::Alt) && !s.contains(ShiftKey::Right));
        assert_eq!(shift_of(0, 0), ShiftState::empty());
        assert!(shift_of(MOD_META, 0).contains(ShiftKey::Meta));
        assert_eq!(mouse_button(2), MouseButton::Right);
        assert_eq!(mouse_button(4), MouseButton::Middle);
        assert_eq!(mouse_button(1), MouseButton::Left);
    }

    #[test]
    fn shortcuts_are_spelled_for_the_accelerator_column() {
        let mut shift = ShiftState::empty();
        shift.include(ShiftKey::Ctrl);
        shift.include(ShiftKey::Shift);
        assert_eq!(
            shortcut_text(&ShortCut {
                key: Some(VirtualKey(0x4F)),
                shift,
                then: None
            }),
            "Ctrl+Shift+O"
        );
        assert_eq!(
            shortcut_text(&ShortCut {
                key: Some(VirtualKey::F1),
                shift: ShiftState::empty(),
                then: None
            }),
            "F1"
        );
        assert_eq!(
            shortcut_text(&ShortCut {
                key: None,
                shift: ShiftState::empty(),
                then: None
            }),
            ""
        );
    }

    #[test]
    fn colours_pack_and_unpack() {
        assert_eq!(pack_rgb(0x12, 0x34, 0x56), 0x123456);
        assert_eq!(unpack_rgb(0xAABBCC), (0xAA, 0xBB, 0xCC));
    }

    #[test]
    fn cursors_map_to_qt_shapes() {
        assert_eq!(cursor_shape(Cursor::Default), None);
        assert_eq!(cursor_shape(Cursor::IBeam), Some(4));
        assert_eq!(cursor_shape(Cursor::SizeWE), Some(6));
        assert_eq!(cursor_shape(Cursor::Custom2), Some(101));
    }
}
