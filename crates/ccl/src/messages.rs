//! Window messages (`LM_*` / `WM_*`), as an enum.
//!
//! LCL encodes every message as an integer with two untyped parameters and a
//! handful of `TLMxxx` record overlays.  An enum with typed payloads is
//! exhaustive and cannot be mis-cast, and `&mut` payloads give the `var`
//! parameter semantics of `OnKeyDown(var Key)` or `OnCloseQuery(var CanClose)`.

use crate::types::{CloseAction, MouseButton, Point, ShiftState, VirtualKey};

#[derive(Clone, Debug, PartialEq)]
pub struct MouseArgs {
    pub button: MouseButton,
    pub shift: ShiftState,
    /// Client coordinates of the receiving control.
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MouseMoveArgs {
    pub shift: ShiftState,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MouseWheelArgs {
    pub shift: ShiftState,
    pub delta: i32,
    pub pos: Point,
    pub handled: bool,
}

/// `OnKeyDown` / `OnKeyUp` arguments.  Setting `key` to `None` swallows the
/// key, like `Key := 0`.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyArgs {
    pub key: Option<VirtualKey>,
    pub shift: ShiftState,
}

/// `OnKeyPress`: `ch = None` swallows the character (`Key := #0`).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyPressArgs {
    pub ch: Option<char>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CloseQueryArgs {
    pub can_close: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CloseArgs {
    pub action: CloseAction,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserArgs {
    pub id: u32,
    pub wparam: i64,
    pub lparam: i64,
    pub result: i64,
}

/// What a scroll bar asked for (`SB_LINEUP`, `SB_THUMBTRACK`, ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollCode {
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    /// The thumb was dragged to this position.
    Track(i32),
    Top,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollArgs {
    pub horizontal: bool,
    pub code: ScrollCode,
}

/// A message delivered to a control's `wnd_proc`.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// The native handle was created.
    Create,
    /// The native handle is about to be destroyed.
    Destroy,
    Size,
    Move,
    ShowWindow(bool),
    Enable(bool),
    TextChanged,
    FontChanged,
    ColorChanged,
    MouseDown(MouseArgs),
    MouseUp(MouseArgs),
    MouseMove(MouseMoveArgs),
    MouseWheel(MouseWheelArgs),
    /// The horizontal wheel (tilt); `delta > 0` is to the right.
    MouseWheelHorz(MouseWheelArgs),

    MouseEnter,
    MouseLeave,
    Click,
    DblClick,
    KeyDown(KeyArgs),
    KeyUp(KeyArgs),
    KeyPress(KeyPressArgs),
    SetFocus,
    KillFocus,
    Activate,
    Deactivate,
    CloseQuery(CloseQueryArgs),
    Close(CloseArgs),
    /// The user edited the text of a native edit control.
    NativeTextChanged(String),
    /// The user toggled a native check box / radio button.
    NativeToggled(bool),
    /// The user changed the selection of a native list (`-1` = none).
    NativeSelectionChanged(i32),
    /// A native scroll bar of the control was used (`WM_HSCROLL` / `WM_VSCROLL`).
    Scroll(ScrollArgs),
    /// Application-defined (`WM_USER + n`).
    User(UserArgs),
}
