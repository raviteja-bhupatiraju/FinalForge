//! Text entry on a touch screen: the bridge between the input method (which edits a mirror of the
//! focused field and reports its whole state) and CCL's edit controls (which take key presses),
//! the choice of the keyboard for a field, and keeping the focused field in view above the keyboard.

use super::host::{ImeAction, TextField, TextKind};
use super::*;
use crate::stdctrls::{Edit, Memo};

/// One key press on a control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Key(VirtualKey, ShiftState),
    Char(char),
}

/// The index in UTF-16 units to the index in chars (the input method counts in UTF-16).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn utf16_to_char(text: &str, idx16: usize) -> usize {
    let mut n16 = 0;
    for (i, c) in text.chars().enumerate() {
        if n16 >= idx16 {
            return i;
        }
        n16 += c.len_utf16();
    }
    text.chars().count()
}

/// The common start and end of two texts: (chars in common at the start, chars removed, what is inserted).
pub fn diff(old: &str, new: &str) -> (usize, usize, String) {
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let max = o.len().min(n.len());
    let mut p = 0;
    while p < max && o[p] == n[p] {
        p += 1;
    }
    let mut s = 0;
    while s < max - p && o[o.len() - 1 - s] == n[n.len() - 1 - s] {
        s += 1;
    }
    (p, o.len() - p - s, n[p..n.len() - s].iter().collect())
}

fn key(k: VirtualKey) -> Op {
    Op::Key(k, ShiftState::empty())
}

fn walk(from: usize, to: usize, out: &mut Vec<Op>) {
    let k = if to > from {
        VirtualKey::RIGHT
    } else {
        VirtualKey::LEFT
    };
    for _ in 0..from.abs_diff(to) {
        out.push(key(k));
    }
}

/// The key presses that turn a field with `old` text and selection into one with `new`.
pub fn plan(old: &str, old_sel: (usize, usize), new: &str, new_sel: (usize, usize)) -> Vec<Op> {
    let (p, del, ins) = diff(old, new);
    let mut out = Vec::new();
    let mut cur = old_sel.1;
    let mut ins_chars: Vec<char> = ins.chars().collect();
    if old_sel.0 != old_sel.1 {
        if p == old_sel.0 && p + del == old_sel.1 {
            // The selection is what is replaced: the first key press (or a backspace) consumes it.
            if ins_chars.is_empty() {
                out.push(key(VirtualKey::BACK));
            } else {
                let c = ins_chars.remove(0);
                out.push(if c == '\n' {
                    key(VirtualKey::RETURN)
                } else {
                    Op::Char(c)
                });
            }
            cur = p + usize::from(!ins.is_empty());
            for c in ins_chars {
                out.push(if c == '\n' {
                    key(VirtualKey::RETURN)
                } else {
                    Op::Char(c)
                });
                cur += 1;
            }
            walk(cur, new_sel.0, &mut out);
            if new_sel.1 > new_sel.0 {
                for _ in new_sel.0..new_sel.1 {
                    out.push(Op::Key(
                        VirtualKey::RIGHT,
                        ShiftState::of(&[ShiftKey::Shift]),
                    ));
                }
            }
            return out;
        }
        // Another place: collapse the selection first.
        out.push(key(VirtualKey::LEFT));
        cur = old_sel.0;
    }
    walk(cur, p + del, &mut out);
    for _ in 0..del {
        out.push(key(VirtualKey::BACK));
    }
    for c in &ins_chars {
        out.push(if *c == '\n' {
            key(VirtualKey::RETURN)
        } else {
            Op::Char(*c)
        });
    }
    walk(p + ins_chars.len(), new_sel.0, &mut out);
    if new_sel.1 > new_sel.0 {
        for _ in new_sel.0..new_sel.1 {
            out.push(Op::Key(
                VirtualKey::RIGHT,
                ShiftState::of(&[ShiftKey::Shift]),
            ));
        }
    }
    out
}

/// The text and selection (char indices) of an edit control, as far as it can tell.
pub fn read_field(app: &App, id: ComponentId) -> Option<(String, (usize, usize))> {
    if let Some(e) = app.get::<Edit>(id) {
        let s = e.sel_start();
        return Some((e.text().to_string(), (s, s + e.sel_length())));
    }
    if let Some(m) = app.get::<Memo>(id) {
        let s = m.sel_start();
        return Some((m.text(), (s, s + m.sel_length())));
    }
    None
}

/// The keyboard a control wants.
pub fn field_of(app: &App, id: ComponentId) -> TextField {
    let class = app.control(id).map_or("", |c| c.class_name());
    let mut f = TextField::default();
    if let Some((t, s)) = read_field(app, id) {
        f.text = t;
        f.sel = s;
    }
    if let Some(e) = app.get::<Edit>(id) {
        if e.password_char().is_some() {
            f.kind = TextKind::Password;
        } else if e.numbers_only {
            f.kind = TextKind::Number;
        }
    }
    if class.contains("Memo") || class.contains("RichEdit") || class.contains("CodeEdit") {
        f.multiline = true;
        f.action = ImeAction::None;
    }
    if class.contains("Number") || class.contains("Spin") || class.contains("Currency") {
        f.kind = TextKind::Decimal;
    } else if class.contains("Email") {
        f.kind = TextKind::Email;
    } else if class.contains("Url") || class.contains("Link") {
        f.kind = TextKind::Url;
    } else if class.contains("Phone") {
        f.kind = TextKind::Phone;
    }
    if class.contains("Search") {
        f.action = ImeAction::Search;
    }
    f
}

/// What the widgetset keeps for the field with the keyboard.
#[derive(Default)]
pub(super) struct State {
    /// The focused field and the text and selection the input method and the control agree on.
    pub sync: Option<Sync>,
    /// A control to bring into view above the keyboard, and the tries left.
    pub reveal: Option<(ComponentId, u32)>,
    pub reveal_tick: u32,
    /// The caret area the host was last told (window, area).
    pub ime_area: Option<(usize, (i32, i32, i32, i32))>,
}

pub(super) struct Sync {
    pub id: ComponentId,
    pub text: String,
    pub sel: (usize, usize),
    pub readable: bool,
}

impl SkiaWidgetset {
    /// The input method changed the field: the difference becomes key presses on the control.
    pub(super) fn ime_state(&mut self, text: String, sel: (usize, usize)) {
        let Some(s) = self.ti.sync.as_mut() else {
            return;
        };
        // While the selection bar is up, an input method that only restates the selection (it starts up and reports
        // its caret) must not collapse what a long press selected.
        if self.sel.is_some() && text == s.text {
            return;
        }
        let ops = plan(&s.text, s.sel, &text, sel);
        s.text = text;
        s.sel = sel;
        for op in ops {
            match op {
                Op::Char(c) => self.pending.push(InputEvent::KeyPress(c)),
                Op::Key(k, shift) => {
                    self.pending.push(InputEvent::KeyDown { key: k, shift });
                    self.pending.push(InputEvent::KeyUp { key: k, shift });
                }
            }
        }
    }

    /// The action key: Enter for the control, and the keyboard goes away (except for a Next).
    pub(super) fn ime_action(&mut self, action: ImeAction) {
        if self.ti.sync.is_none() {
            return;
        }
        let k = VirtualKey::RETURN;
        self.pending.push(InputEvent::KeyDown {
            key: k,
            shift: ShiftState::empty(),
        });
        self.pending.push(InputEvent::KeyUp {
            key: k,
            shift: ShiftState::empty(),
        });
        if !matches!(action, ImeAction::None | ImeAction::Next) {
            self.hide_keyboard();
        }
    }

    pub(super) fn hide_keyboard(&mut self) {
        if self.text_input {
            self.text_input = false;
            self.host.text_input(false);
        }
        self.ti.sync = None;
    }

    /// The program changed the field: tell the input method.
    pub(super) fn ime_check(&mut self, app: &App) {
        if !self.pending.is_empty() {
            return;
        }
        let Some(s) = self.ti.sync.as_mut() else {
            return;
        };
        if !s.readable {
            return;
        }
        if let Some((t, sel)) = read_field(app, s.id)
            && (t != s.text || sel != s.sel)
        {
            self.host.ime_sync(&t, sel);
            s.text = t;
            s.sel = sel;
        }
    }

    /// The input method's candidate window follows the caret of the focused field (XPLAT-21).
    pub(super) fn ime_follow(&mut self, app: &App) {
        if !self.text_input {
            self.ti.ime_area = None;
            return;
        }
        let Some(id) = self.ti.sync.as_ref().map(|s| s.id) else {
            return;
        };
        let Some(r) = app.control(id).and_then(|c| c.text_input_rect()) else {
            return;
        };
        let Some(form) = app.parent_form(id) else {
            return;
        };
        let Some(win) = self.forms.get(&form).map(|s| s.win) else {
            return;
        };
        let Some(origin) = self.client_rect(app, form).map(|c| c.top_left()) else {
            return;
        };
        let p = app.client_to_form(id, crate::types::Point::new(0, 0));
        let area = (
            origin.x + p.x + r.left,
            origin.y + p.y + r.top,
            r.width().max(1),
            r.height().max(1),
        );
        if self.ti.ime_area == Some((win, area)) {
            return;
        }
        self.ti.ime_area = Some((win, area));
        if let Some(w) = self.wins.get(win) {
            let h = w.host;
            self.host.ime_area(h, area);
        }
    }

    /// Focus went to `id`: the keyboard it wants, or none.
    pub(super) fn focus_text(&mut self, app: &App, id: ComponentId) {
        let want = Self::wants_text(app, id);
        if want {
            let f = field_of(app, id);
            self.ti.sync = Some(Sync {
                id,
                text: f.text.clone(),
                sel: f.sel,
                readable: read_field(app, id).is_some(),
            });
            self.host.text_field(&f);
            self.text_input = true;
            self.host.text_input(true);
            self.ti.reveal = Some((id, 40));
        } else if self.text_input {
            self.text_input = false;
            self.host.text_input(false);
            self.ti.sync = None;
        }
    }

    /// Scrolls the scroll box around the focused field so that the field is above the keyboard.
    pub(super) fn reveal_tick(&mut self, app: &App) {
        let Some((id, left)) = self.ti.reveal else {
            return;
        };
        self.ti.reveal_tick += 1;
        if !self.ti.reveal_tick.is_multiple_of(4) {
            return;
        }
        if left == 0 || !self.text_input {
            self.ti.reveal = None;
            return;
        }
        self.ti.reveal = Some((id, left - 1));
        let Some(form) = app.parent_form(id) else {
            return;
        };
        let Some(me) = Self::control_rect(app, id) else {
            return;
        };
        // The nearest scrolling ancestor.
        let mut cur = app.control(id).and_then(|c| c.ctl().parent());
        while let Some(p) = cur {
            let Some(c) = app.control(p) else { return };
            if matches!(c.class_name(), "ScrollBox" | "ScrollingWinControl") {
                let Some(area) = Self::control_rect(app, p) else {
                    return;
                };
                let margin = 16;
                let w = self.forms.get(&form).map_or(0, |s| s.win);
                let (top, bottom) = (area.top + margin, area.bottom - margin);
                let step = 8;
                let d = if me.bottom > bottom {
                    -((me.bottom - bottom + step - 1) / step).min(40)
                } else if me.top < top {
                    ((top - me.top + step - 1) / step).min(40)
                } else {
                    self.ti.reveal = None;
                    return;
                };
                self.send_steps(app, form, p, w, d);
                return;
            }
            cur = c.ctl().parent();
        }
        self.ti.reveal = None;
    }
}
