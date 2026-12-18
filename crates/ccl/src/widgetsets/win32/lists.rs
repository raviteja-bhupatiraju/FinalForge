//! Package C: what the native `LISTBOX` and `COMBOBOX` windows need beyond
//! the items and the selection: extended and multi-column lists, the
//! horizontal extent, a combo box's text limit, cue banner, drop-down
//! width, read-only edit and the edit selection (`AutoComplete`).

use super::ffi::*;
use super::metrics_for;
use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, NativeKind};
use crate::stdctrls::{ComboBox, ListBox};

const LBS_MULTICOLUMN: u32 = 0x0200;
const LBS_EXTENDEDSEL: u32 = 0x0800;
const LB_SETHORIZONTALEXTENT: u32 = 0x0194;
const LB_SETCOLUMNWIDTH: u32 = 0x0195;
const CB_LIMITTEXT: u32 = 0x0141;
const CB_SETEDITSEL: u32 = 0x0142;
const CB_SETDROPPEDWIDTH: u32 = 0x0160;
const CB_SETCUEBANNER: u32 = 0x1703;
const GW_CHILD: u32 = 5;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
}

/// The window style of a list box `id` (`MultiSelect`, `ExtendedSelect`,
/// `Columns`, `ScrollWidth`, `IntegralHeight`).
pub(super) fn listbox_style(app: &App, id: ComponentId) -> u32 {
    let Some(l) = app.get::<ListBox>(id) else {
        return LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | WS_VSCROLL;
    };
    let mut s = LBS_NOTIFY | WS_VSCROLL;
    if !l.integral_height {
        s |= LBS_NOINTEGRALHEIGHT;
    }
    if l.multi_select {
        s |= if l.extended_select {
            LBS_EXTENDEDSEL
        } else {
            LBS_MULTIPLESEL
        };
    }
    if l.columns > 0 {
        s |= LBS_MULTICOLUMN | WS_HSCROLL;
    } else if l.scroll_width > 0 {
        s |= WS_HSCROLL;
    }
    s
}

/// UTF-16 offset of character `chars` of `text`.
fn utf16_at(text: &str, chars: usize) -> usize {
    text.chars().take(chars).map(char::len_utf16).sum()
}

/// Applies the list extras after the sync of the items and selection.
pub(super) fn sync(app: &App, id: ComponentId, kind: NativeKind, hwnd: HWND, dirty: Dirty) {
    unsafe {
        match kind {
            NativeKind::ListBox if dirty.contains(Dirty::CONTENT) => {
                let Some(l) = app.get::<ListBox>(id) else {
                    return;
                };
                if l.columns > 0 {
                    let w = (l.ctl.width() - 4).max(l.columns) / l.columns;
                    SendMessageW(
                        hwnd,
                        LB_SETCOLUMNWIDTH,
                        metrics_for(hwnd).dev(w) as usize,
                        0,
                    );
                }
                SendMessageW(
                    hwnd,
                    LB_SETHORIZONTALEXTENT,
                    metrics_for(hwnd).dev(l.scroll_width.max(0)) as usize,
                    0,
                );
            }
            NativeKind::ComboBox => {
                let Some(cb) = app.get::<ComboBox>(id) else {
                    return;
                };
                if dirty.contains(Dirty::CONTENT) {
                    SendMessageW(hwnd, CB_LIMITTEXT, cb.max_length.max(0) as usize, 0);
                    if cb.drop_down_width > 0 {
                        SendMessageW(
                            hwnd,
                            CB_SETDROPPEDWIDTH,
                            metrics_for(hwnd).dev(cb.drop_down_width) as usize,
                            0,
                        );
                    }
                    let hint = wide(cb.text_hint());
                    SendMessageW(hwnd, CB_SETCUEBANNER, 0, hint.as_ptr() as LPARAM);
                    let edit = GetWindow(hwnd, GW_CHILD);
                    if !edit.is_null() {
                        SendMessageW(edit, EM_SETREADONLY, cb.read_only as usize, 0);
                    }
                }
                if cb.sel_pending.replace(false) {
                    let text = cb.text();
                    let a = utf16_at(text, cb.sel_start());
                    let b = utf16_at(text, cb.sel_start() + cb.sel_length());
                    SendMessageW(
                        hwnd,
                        CB_SETEDITSEL,
                        0,
                        (a.min(0xFFFF) | (b.min(0xFFFF) << 16)) as LPARAM,
                    );
                }
            }
            _ => {}
        }
    }
}
