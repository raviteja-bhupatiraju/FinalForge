//! Task bar button progress through `ITaskbarList3` (feature `taskbar`).
//! The COM interface is declared by hand (its vtable slots), as the WIC
//! code in `canvas.rs` is: no dependency.

use std::cell::Cell;
use std::ffi::c_void;

use super::ffi::{CLSCTX_INPROC_SERVER, CoCreateInstance, ComInit, GUID, HWND};
use crate::taskbar::{TaskbarProgress, TaskbarState};

const CLSID_TASKBAR_LIST: GUID = GUID(
    0x56fd_f344,
    0xfd6d,
    0x11d0,
    [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
);
const IID_ITASKBAR_LIST3: GUID = GUID(
    0xea1a_fb91,
    0x9e28,
    0x4b86,
    [0x90, 0xe9, 0x9e, 0x9f, 0x8a, 0x5e, 0xef, 0xaf],
);

// `ITaskbarList3` vtable slots: IUnknown (0-2), ITaskbarList (3 HrInit, 4
// AddTab, 5 DeleteTab, 6 ActivateTab, 7 SetActiveAlt), ITaskbarList2 (8
// MarkFullscreenWindow), ITaskbarList3 (9 SetProgressValue, 10
// SetProgressState, ...).
const HR_INIT: usize = 3;
const SET_PROGRESS_VALUE: usize = 9;
const SET_PROGRESS_STATE: usize = 10;

thread_local! {
    /// The `ITaskbarList3` object (made once, on the UI thread); null when
    /// the shell has none.
    static LIST: Cell<Option<*mut c_void>> = const { Cell::new(None) };
}

/// The method in slot `slot` of COM object `obj`.
unsafe fn method(obj: *mut c_void, slot: usize) -> usize {
    unsafe {
        let vtbl = *(obj as *const *const usize);
        *vtbl.add(slot)
    }
}

fn list() -> Option<*mut c_void> {
    LIST.with(|l| {
        if let Some(p) = l.get() {
            return (!p.is_null()).then_some(p);
        }
        let mut obj: *mut c_void = std::ptr::null_mut();
        // The object is kept for the thread's life, so COM is too.
        ComInit::thread();
        unsafe {
            let hr = CoCreateInstance(
                &CLSID_TASKBAR_LIST,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ITASKBAR_LIST3,
                &mut obj,
            );
            if hr < 0 || obj.is_null() {
                obj = std::ptr::null_mut();
            } else {
                let init: unsafe extern "system" fn(*mut c_void) -> i32 =
                    std::mem::transmute(method(obj, HR_INIT));
                if init(obj) < 0 {
                    obj = std::ptr::null_mut();
                }
            }
        }
        l.set(Some(obj));
        (!obj.is_null()).then_some(obj)
    })
}

/// Shows `p` on the task bar button of window `hwnd`.
pub(crate) fn set_progress(hwnd: HWND, p: TaskbarProgress) {
    let Some(obj) = list() else { return };
    let flags: u32 = match p.state {
        TaskbarState::None => 0,
        TaskbarState::Indeterminate => 1,
        TaskbarState::Normal => 2,
        TaskbarState::Error => 4,
        TaskbarState::Paused => 8,
    };
    unsafe {
        let set_state: unsafe extern "system" fn(*mut c_void, HWND, u32) -> i32 =
            std::mem::transmute(method(obj, SET_PROGRESS_STATE));
        set_state(obj, hwnd, flags);
        if matches!(
            p.state,
            TaskbarState::Normal | TaskbarState::Error | TaskbarState::Paused
        ) && p.total > 0
        {
            let set_value: unsafe extern "system" fn(*mut c_void, HWND, u64, u64) -> i32 =
                std::mem::transmute(method(obj, SET_PROGRESS_VALUE));
            set_value(obj, hwnd, p.completed, p.total);
        }
    }
}
