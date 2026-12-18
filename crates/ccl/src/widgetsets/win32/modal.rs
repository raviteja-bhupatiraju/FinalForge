//! Native modal loops keep the application alive (WIN32-04, reduced fix).
//!
//! Dragging a window border or title bar, opening the menu bar and dragging
//! the thumb of a native scroll bar make `DefWindowProcW` run its own message
//! loop inside `DispatchMessageW`, so `pump` does not return until the mouse
//! is released.  While such a loop runs, a timer (and `WM_SIZE` / `WM_MOVE` /
//! scroll messages) runs one application round through
//! [`crate::app::run_nested_round`], which only exists while the application
//! is inside `poll_events`.  Not tested on Windows yet.

use std::cell::Cell;

use super::Win32Widgetset;
use super::ffi::*;

const WM_ENTERMENULOOP: u32 = 0x0211;
const WM_EXITMENULOOP: u32 = 0x0212;
const WM_ENTERSIZEMOVE: u32 = 0x0231;
const WM_EXITSIZEMOVE: u32 = 0x0232;
const WM_SYSCOMMAND: u32 = 0x0112;
const SC_VSCROLL: usize = 0xF070;
const SC_HSCROLL: usize = 0xF080;
const TICK_MS: u32 = 15;

#[link(name = "user32")]
unsafe extern "system" {
    fn SetTimer(
        hwnd: HWND,
        id: usize,
        ms: u32,
        proc_: Option<unsafe extern "system" fn(HWND, u32, usize, u32)>,
    ) -> usize;
    fn KillTimer(hwnd: HWND, id: usize) -> BOOL;
}

thread_local! {
    /// How many native modal loops are running.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static TIMER: Cell<usize> = const { Cell::new(0) };
    /// The widgetset whose `pump` is dispatching right now.
    static WS: Cell<*mut Win32Widgetset> = const { Cell::new(std::ptr::null_mut()) };
    /// A nested round runs: `pump` must not take messages away from the
    /// native loop that is waiting for them.
    static SUPPRESS_PUMP: Cell<bool> = const { Cell::new(false) };
}

/// `pump` is entered by `ws`; the previous value comes back from [`PumpGuard`].
pub(super) struct PumpGuard(*mut Win32Widgetset);
impl PumpGuard {
    pub(super) fn enter(ws: *mut Win32Widgetset) -> PumpGuard {
        PumpGuard(WS.with(|w| w.replace(ws)))
    }
}
impl Drop for PumpGuard {
    fn drop(&mut self) {
        WS.with(|w| w.set(self.0));
    }
}

/// Whether `pump` must do nothing (a nested round is running).
pub(super) fn pump_suppressed() -> bool {
    SUPPRESS_PUMP.with(|s| s.get())
}

/// A modal form begins inside a nested round: its own loop needs the pump.
pub(super) fn lift_suppression() {
    SUPPRESS_PUMP.with(|s| s.set(false));
}

fn enter() {
    let first = DEPTH.with(|d| {
        d.set(d.get() + 1);
        d.get() == 1
    });
    if first && TIMER.with(|t| t.get()) == 0 {
        let id = unsafe { SetTimer(std::ptr::null_mut(), 0, TICK_MS, Some(timer_proc)) };
        TIMER.with(|t| t.set(id));
    }
}

fn leave() {
    let last = DEPTH.with(|d| {
        d.set(d.get().saturating_sub(1));
        d.get() == 0
    });
    if last {
        let id = TIMER.with(|t| t.replace(0));
        if id != 0 {
            unsafe {
                KillTimer(std::ptr::null_mut(), id);
            }
        }
    }
}

unsafe extern "system" fn timer_proc(_hwnd: HWND, _msg: u32, _id: usize, _time: u32) {
    crate::fault::callback(|| (), tick);
}

/// One application round, when a native modal loop runs inside `poll_events`.
fn tick() {
    if DEPTH.with(|d| d.get()) == 0 {
        return;
    }
    let ws = WS.with(|w| w.get());
    if ws.is_null() {
        return;
    }
    SUPPRESS_PUMP.with(|s| s.set(true));
    crate::app::run_nested_round(ws as *mut dyn crate::widgetset::Widgetset);
    SUPPRESS_PUMP.with(|s| s.set(false));
}

/// Called by the window procedure before the message is handled: tracks the
/// start and the end of the native loops.  Returns whether `msg` starts a
/// scroll-bar loop that ends when the message has been answered.
pub(super) fn before(msg: u32, w: WPARAM) -> bool {
    match msg {
        WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => enter(),
        WM_EXITSIZEMOVE | WM_EXITMENULOOP => leave(),
        WM_SYSCOMMAND if matches!(w & 0xFFF0, SC_VSCROLL | SC_HSCROLL) => {
            enter();
            return true;
        }
        _ => {}
    }
    false
}

/// Called after the message was handled.
pub(super) fn after(msg: u32, scroll_loop: bool) {
    if scroll_loop {
        leave();
    } else if matches!(msg, WM_SIZE | WM_MOVE | WM_HSCROLL | WM_VSCROLL) {
        tick();
    }
}
