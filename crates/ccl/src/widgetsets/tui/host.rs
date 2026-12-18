//! What the terminal widgetset needs from the terminal: a screen of cells to show, and events.
//! The host is a thin layer (crossterm for a real terminal, a scripted one for tests); everything CCL
//! (painting, hit testing, windows, menus, dialogs) is done above it.

use std::sync::Arc;
use std::time::Duration;

use super::cell::{Caps, CursorState, Grid};
use crate::types::{MouseButton, ShiftState, VirtualKey};

/// What the mouse did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseKind {
    Down(MouseButton),
    Up(MouseButton),
    /// Moved with a button held.
    Drag(MouseButton),
    /// Moved with none held.
    Move,
    /// The wheel: `dy` > 0 away from the user, `dx` > 0 to the right, in notches.
    Wheel {
        dx: i32,
        dy: i32,
    },
}

/// Something the terminal reports.  Positions are cells (column, row) from the top left.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TermEvent {
    /// A key.  `key` is `VirtualKey(0)` for a character that has no virtual key (`!`); `ch` is what it types
    /// (none for command keys and with Ctrl or Alt).
    Key {
        key: VirtualKey,
        shift: ShiftState,
        ch: Option<char>,
        release: bool,
    },
    Mouse {
        kind: MouseKind,
        col: i32,
        row: i32,
        shift: ShiftState,
    },
    /// Text pasted into the terminal (bracketed paste).
    Paste(String),
    /// The terminal window got or lost the keyboard focus.
    Focus(bool),
    Resize {
        cols: usize,
        rows: usize,
    },
    /// The terminal is going away (input closed).
    Quit,
}

/// The terminal layer.
pub trait TermHost {
    fn name(&self) -> &'static str;
    /// The size of the screen in cells.
    fn size(&self) -> (usize, usize);
    /// What the terminal can do.
    fn caps(&self) -> Caps;
    /// Shows `grid` (the same size as `size`) and puts the cursor where `cursor` says (`None`: hidden).
    fn present(&mut self, grid: &Grid, cursor: Option<CursorState>);
    /// Waits for events (at most `timeout`; `None`: until one comes) and appends them to `out`.
    fn pump(&mut self, timeout: Option<Duration>, out: &mut Vec<TermEvent>);
    fn set_title(&mut self, _title: &str) {}
    /// Puts `text` on the user's clipboard (`OSC 52`); whether the terminal was asked.
    fn set_clipboard(&mut self, _text: &str) -> bool {
        false
    }
    fn bell(&mut self) {}
    /// What the terminal can do beyond colors.
    fn features(&self) -> super::features::Features {
        super::features::Features::none()
    }
    /// The taskbar / tab progress (`OSC 9;4`): a percentage, or `None` to remove it.
    fn set_progress(&mut self, _percent: Option<u8>) {}
    /// A desktop notification, the way the terminal takes it.
    fn notify(&mut self, _title: &str, _body: &str) {}
    /// Changes the color depth the frames are written in (the View menu of the gallery).
    fn set_depth(&mut self, _depth: super::cell::ColorDepth) {}
    /// The mouse pointer's shape (`OSC 22`, a CSS cursor name: `text`, `pointer`, `ew-resize`...).
    fn set_pointer(&mut self, _name: &str) {}
    /// Ends a `pump` early from any thread.
    fn waker(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        None
    }
    /// Nobody is at the screen (a test).
    fn unattended(&self) -> bool {
        false
    }
    /// Whether the desktop is dark, when the terminal tells.
    fn dark_mode(&self) -> Option<bool> {
        None
    }
    fn terminate(&mut self) {}
}
