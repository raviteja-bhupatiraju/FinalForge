//! `BiDiMode` on native windows (N9, feature `i18n`): right-to-left
//! reading (`WS_EX_RTLREADING`), the scroll bar on the left
//! (`WS_EX_LEFTSCROLLBAR`) and, for native controls without children
//! under `bdRightToLeft`, a mirrored layout (`WS_EX_LAYOUTRTL`: check
//! boxes, combo buttons and list columns on the other side).  Containers
//! are not mirrored by Windows: CCL flips their children itself
//! (`ccl::i18n::flip_children`), so their coordinates stay left to right.

use super::ffi::*;
use crate::app::App;
use crate::component::ComponentId;

const WS_EX_RTLREADING: u32 = 0x0000_2000;
const WS_EX_LEFTSCROLLBAR: u32 = 0x0000_4000;
const WS_EX_LAYOUTRTL: u32 = 0x0040_0000;

/// Sets the right-to-left styles of `hwnd` (reading, scroll bar, layout).
pub(super) fn set(hwnd: HWND, reading: bool, scroll_left: bool, layout: bool) {
    // SAFETY: `hwnd` is a live window of this thread.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let mut new = ex & !(WS_EX_RTLREADING | WS_EX_LEFTSCROLLBAR | WS_EX_LAYOUTRTL);
        if reading {
            new |= WS_EX_RTLREADING;
        }
        if scroll_left {
            new |= WS_EX_LEFTSCROLLBAR;
        }
        if layout {
            new |= WS_EX_LAYOUTRTL;
        }
        if new != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new as i32 as isize);
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

/// A window was made: it gets the `BiDiMode` that applies to it.
pub(super) fn created(app: &App, id: ComponentId, hwnd: HWND, is_top_form: bool) {
    let (reading, scroll_left, layout) = crate::i18n::bidi::native_flags(app, id);
    if reading || layout {
        set(hwnd, reading, scroll_left, layout && !is_top_form);
    }
}
