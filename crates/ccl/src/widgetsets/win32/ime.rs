//! The input method (IME) follows the caret of CCL-painted editors
//! (WIN32-12): the composition string and the candidate list of Chinese,
//! Japanese and Korean input methods appear at the insertion point, in the
//! editor's font, instead of at the corner of the window.

#![allow(non_snake_case)]

use std::cell::RefCell;

use super::ffi::*;
use super::{hwnd_of, metrics_for};
use crate::app::App;
use crate::component::ComponentId;
use crate::types::Rect;

const CFS_POINT: u32 = 0x0002;
const CFS_EXCLUDE: u32 = 0x0080;

type HIMC = *mut std::ffi::c_void;

#[repr(C)]
struct COMPOSITIONFORM {
    dwStyle: u32,
    ptCurrentPos: POINT,
    rcArea: RECT,
}

#[repr(C)]
struct CANDIDATEFORM {
    dwIndex: u32,
    dwStyle: u32,
    ptCurrentPos: POINT,
    rcArea: RECT,
}

#[repr(C)]
struct LOGFONTW {
    lfHeight: i32,
    lfWidth: i32,
    lfEscapement: i32,
    lfOrientation: i32,
    lfWeight: i32,
    lfItalic: u8,
    lfUnderline: u8,
    lfStrikeOut: u8,
    lfCharSet: u8,
    lfOutPrecision: u8,
    lfClipPrecision: u8,
    lfQuality: u8,
    lfPitchAndFamily: u8,
    lfFaceName: [u16; 32],
}

#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmGetContext(hwnd: HWND) -> HIMC;
    fn ImmReleaseContext(hwnd: HWND, himc: HIMC) -> BOOL;
    fn ImmSetCompositionWindow(himc: HIMC, form: *const COMPOSITIONFORM) -> BOOL;
    fn ImmSetCandidateWindow(himc: HIMC, form: *const CANDIDATEFORM) -> BOOL;
    fn ImmSetCompositionFontW(himc: HIMC, font: *const LOGFONTW) -> BOOL;
}

thread_local! {
    /// The last area handed to the input method: window, caret, DPI.
    static LAST: RefCell<Option<(usize, Rect, i32)>> = const { RefCell::new(None) };
}

/// Tells the input method where the focused control's caret is, when the
/// control paints its own text (`Control::text_input_rect`) and has the keyboard
/// focus.  Only a change reaches Windows.
pub(super) fn follow_caret(app: &App) {
    let Some(id) = app.focused() else { return };
    let Some(caret) = app.control(id).and_then(|c| c.text_input_rect()) else {
        return;
    };
    set_area(app, id, caret);
}

fn set_area(app: &App, id: ComponentId, caret: Rect) {
    let Some(hwnd) = hwnd_of(id) else { return };
    unsafe {
        if GetFocus() != hwnd {
            return;
        }
        let m = metrics_for(hwnd);
        if LAST.with(|l| *l.borrow() == Some((hwnd as usize, caret, m.dpi))) {
            return;
        }
        LAST.with(|l| *l.borrow_mut() = Some((hwnd as usize, caret, m.dpi)));
        let r = m.dev_rect(caret);
        let at = POINT {
            x: r.left,
            y: r.top,
        };
        let area = RECT {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        let himc = ImmGetContext(hwnd);
        if himc.is_null() {
            return;
        }
        ImmSetCompositionWindow(
            himc,
            &COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: at,
                rcArea: RECT::default(),
            },
        );
        ImmSetCandidateWindow(
            himc,
            &CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_EXCLUDE,
                ptCurrentPos: at,
                rcArea: area,
            },
        );
        if let Some(c) = app.control(id) {
            let font = c.ctl().font();
            let mut lf = LOGFONTW {
                lfHeight: crate::dpi::font_height(font.size, m.dpi),
                lfWidth: 0,
                lfEscapement: 0,
                lfOrientation: 0,
                lfWeight: 400,
                lfItalic: 0,
                lfUnderline: 0,
                lfStrikeOut: 0,
                lfCharSet: 1, // DEFAULT_CHARSET
                lfOutPrecision: 0,
                lfClipPrecision: 0,
                lfQuality: 0,
                lfPitchAndFamily: 0,
                lfFaceName: [0; 32],
            };
            let face = if font.name == "default" || font.name.is_empty() {
                "Segoe UI"
            } else {
                font.name.as_str()
            };
            for (d, s) in lf.lfFaceName.iter_mut().take(31).zip(face.encode_utf16()) {
                *d = s;
            }
            ImmSetCompositionFontW(himc, &lf);
        }
        ImmReleaseContext(hwnd, himc);
    }
}
