//! Keys a terminal cannot send, and the ones it sends instead.
//!
//! Ctrl+Shift+letter is Ctrl+letter on a plain terminal (no kitty keyboard protocol), and Windows Terminal keeps
//! Ctrl+Shift+P/F/C/V/T/N/W/D/digits/Home/End/PageUp/PageDown and Ctrl+Tab for itself.  Alt+Shift+key would stand
//! in, but the IDE binds Shift+Alt+letter itself, so a leader does it: Alt+K, then the key, is Ctrl+Shift+key
//! (any key but Esc, which cancels; Ctrl+Tab itself is Alt+PageDown); Alt+PageDown / Alt+PageUp are Ctrl+Tab / Ctrl+Shift+Tab
//! at once.  [`fold`] turns what arrives into the key the program binds; [`shown`] writes a shortcut the way the
//! user has to press it.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::types::{ShiftKey, ShiftState, VirtualKey};

/// Which Ctrl+Shift+key the terminal does not deliver (set by the terminal host; menus then show the stand-ins).
const NONE: u8 = 0;
/// All of them: no kitty keyboard protocol.
const ALL: u8 = 1;
/// Those Windows Terminal keeps for itself (the console API reports the rest).
const WINDOWS_TERMINAL: u8 = 2;
static LACKING: AtomicU8 = AtomicU8::new(NONE);

pub fn set_lacking(enhanced: bool, windows: bool) {
    let v = match (enhanced, windows) {
        (true, _) => NONE,
        (false, true) => WINDOWS_TERMINAL,
        (false, false) => ALL,
    };
    LACKING.store(v, Ordering::Relaxed);
}

/// The keys Windows Terminal binds with Ctrl+Shift (new tab, split, find, palette, copy, paste, scroll...).
fn windows_terminal_keeps(key: &str) -> bool {
    matches!(
        key,
        "P" | "F"
            | "C"
            | "V"
            | "T"
            | "N"
            | "W"
            | "D"
            | "Space"
            | "Home"
            | "End"
            | "PgUp"
            | "PgDn"
            | "PageUp"
            | "PageDown"
            | "Up"
            | "Down"
            | "Tab"
            | ","
    ) || (key.len() == 1 && key.as_bytes()[0].is_ascii_digit())
}

/// What a key means to the leader.
#[derive(Debug, PartialEq, Eq)]
pub enum Keyed {
    /// An ordinary key.
    Pass(VirtualKey, ShiftState),
    /// The leader itself: wait for the next key.
    Leader,
    /// The key after the leader, as the key it stands for.
    Stands(VirtualKey, ShiftState),
    /// The key after the leader that stands for nothing: the leader is dropped, the key is dropped too (Esc) or passes.
    Cancel(bool),
}

/// The key the program binds for what the terminal sent; `leading`: the leader was pressed just before.
pub fn fold(key: VirtualKey, shift: ShiftState, leading: bool) -> Keyed {
    let (alt, ctrl, sh) = (
        shift.contains(ShiftKey::Alt),
        shift.contains(ShiftKey::Ctrl),
        shift.contains(ShiftKey::Shift),
    );
    let bare = !alt && !ctrl;
    if leading {
        return match key {
            VirtualKey::ESCAPE => Keyed::Cancel(true),
            VirtualKey(0) => Keyed::Cancel(false),
            k if bare => Keyed::Stands(k, ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])),
            _ => Keyed::Cancel(false),
        };
    }
    if alt && !ctrl && !sh {
        match key {
            k if k == VirtualKey::from_char('K') => return Keyed::Leader,
            VirtualKey::NEXT => {
                return Keyed::Pass(VirtualKey::TAB, ShiftState::of(&[ShiftKey::Ctrl]));
            }
            VirtualKey::PRIOR => {
                return Keyed::Pass(
                    VirtualKey::TAB,
                    ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
                );
            }
            _ => {}
        }
    }
    Keyed::Pass(key, shift)
}

/// `shortcut` as the user presses it on this terminal.
pub fn shown(shortcut: &str) -> String {
    shown_on(LACKING.load(Ordering::Relaxed), shortcut)
}

fn shown_on(lacking: u8, shortcut: &str) -> String {
    if lacking == NONE {
        return shortcut.to_string();
    }
    shortcut
        .split(' ')
        .map(|s| stroke(lacking, s))
        .collect::<Vec<_>>()
        .join(" ")
}

fn stroke(lacking: u8, s: &str) -> String {
    let mut parts: Vec<&str> = s.split('+').collect();
    let Some(key) = parts.pop() else {
        return s.to_string();
    };
    let has = |m: &str| parts.contains(&m);
    if has("Alt") || !has("Ctrl") {
        return s.to_string();
    }
    let rest = |extra: Option<&'static str>| {
        parts
            .iter()
            .copied()
            .filter(|p| !matches!(*p, "Ctrl" | "Shift"))
            .chain(extra)
            .collect::<Vec<_>>()
            .join("+")
    };
    if lacking == WINDOWS_TERMINAL && !windows_terminal_keeps(key) {
        return s.to_string();
    }
    if key == "Tab" {
        return rest(Some(if has("Shift") { "Alt+PgUp" } else { "Alt+PgDn" }));
    }
    if has("Shift") {
        return format!("Alt+K {key}");
    }
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(c: char) -> VirtualKey {
        VirtualKey::from_char(c)
    }
    fn mods(m: &[ShiftKey]) -> ShiftState {
        ShiftState::of(m)
    }
    const CS: [ShiftKey; 2] = [ShiftKey::Ctrl, ShiftKey::Shift];

    #[test]
    fn alt_k_then_a_key_is_ctrl_shift_key() {
        assert_eq!(fold(k('K'), mods(&[ShiftKey::Alt]), false), Keyed::Leader);
        assert_eq!(
            fold(k('P'), mods(&[ShiftKey::Shift]), true),
            Keyed::Stands(k('P'), mods(&CS))
        );
        assert_eq!(
            fold(VirtualKey::HOME, ShiftState::empty(), true),
            Keyed::Stands(VirtualKey::HOME, mods(&CS))
        );
        assert_eq!(
            fold(VirtualKey::UP, ShiftState::empty(), true),
            Keyed::Stands(VirtualKey::UP, mods(&CS))
        );
        assert_eq!(
            fold(VirtualKey(0), ShiftState::empty(), true),
            Keyed::Cancel(false)
        );
        assert_eq!(
            fold(VirtualKey::ESCAPE, ShiftState::empty(), true),
            Keyed::Cancel(true)
        );
        assert_eq!(
            fold(VirtualKey::F1, ShiftState::empty(), true),
            Keyed::Stands(VirtualKey::F1, mods(&CS))
        );
    }

    #[test]
    fn alt_page_keys_are_tab_switching() {
        let a = mods(&[ShiftKey::Alt]);
        assert_eq!(
            fold(VirtualKey::NEXT, a, false),
            Keyed::Pass(VirtualKey::TAB, mods(&[ShiftKey::Ctrl]))
        );
        assert_eq!(
            fold(VirtualKey::PRIOR, a, false),
            Keyed::Pass(VirtualKey::TAB, mods(&CS))
        );
    }

    #[test]
    fn the_ides_own_alt_shift_keys_pass() {
        let asr = mods(&[ShiftKey::Alt, ShiftKey::Shift]);
        assert_eq!(fold(k('Z'), asr, false), Keyed::Pass(k('Z'), asr));
        let a = mods(&[ShiftKey::Alt]);
        assert_eq!(fold(k('F'), a, false), Keyed::Pass(k('F'), a));
    }

    #[test]
    fn shortcuts_are_shown_as_pressed() {
        assert_eq!(shown_on(ALL, "Shift+Ctrl+P"), "Alt+K P");
        assert_eq!(shown_on(ALL, "Ctrl+Shift+Home"), "Alt+K Home");
        assert_eq!(shown_on(ALL, "Ctrl+Tab"), "Alt+PgDn");
        assert_eq!(shown_on(ALL, "Shift+Ctrl+Tab"), "Alt+PgUp");
        assert_eq!(shown_on(ALL, "Shift+Ctrl+K E"), "Alt+K K E");
        assert_eq!(shown_on(ALL, "Shift+Ctrl+Up"), "Alt+K Up");
        assert_eq!(shown_on(ALL, "Shift+Ctrl+Alt+V"), "Shift+Ctrl+Alt+V");
        assert_eq!(shown_on(ALL, "Ctrl+S"), "Ctrl+S");
        assert_eq!(shown_on(NONE, "Shift+Ctrl+P"), "Shift+Ctrl+P");
        assert_eq!(shown_on(WINDOWS_TERMINAL, "Shift+Ctrl+P"), "Alt+K P");
        assert_eq!(
            shown_on(WINDOWS_TERMINAL, "Shift+Ctrl+K"),
            "Shift+Ctrl+K",
            "the console reports it"
        );
        assert_eq!(shown_on(WINDOWS_TERMINAL, "Ctrl+Tab"), "Alt+PgDn");
    }
}
