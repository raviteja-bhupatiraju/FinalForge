//! What the Skia widgetset needs from the platform: windows to present pixels
//! in, and input.  A host is a thin layer (winit on the desktop, the
//! NativeActivity glue on Android, a scripted one for tests); everything CCL
//! (painting, hit testing, menus, dialogs) is done above it.

use std::sync::Arc;
use std::time::Duration;

use skia_safe as sk;

use crate::types::{Cursor, MouseButton, ShiftState, VirtualKey};

/// A window of the host (index into the host's own table).
pub type WinId = usize;

/// How the host wants a window made.
#[derive(Clone, Debug)]
pub struct WindowSpec {
    pub title: String,
    /// The client size in device pixels.
    pub width: i32,
    pub height: i32,
    /// The top-left of the window on the desktop in device pixels, when the program chose it.
    pub position: Option<(i32, i32)>,
    pub resizable: bool,
    pub decorated: bool,
    pub always_on_top: bool,
    pub visible: bool,
}

/// The screen the program runs on.
#[derive(Clone, Copy, Debug)]
pub struct HostScreen {
    pub width: i32,
    pub height: i32,
    /// Device pixels per logical pixel (1.0 at 96 PPI; on Android the density over 160).
    pub scale: f32,
}

/// Safe-area insets in device pixels (status bar, navigation bar, cutouts, soft keyboard).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Insets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Something the platform reports.  Positions are device pixels in the window's client area.
#[derive(Clone, Debug)]
pub enum HostEvent {
    Resized {
        win: WinId,
        width: i32,
        height: i32,
    },
    ScaleChanged {
        win: WinId,
        scale: f32,
    },
    Moved {
        win: WinId,
        x: i32,
        y: i32,
    },
    CloseRequested {
        win: WinId,
    },
    Focus {
        win: WinId,
        focused: bool,
    },
    PointerDown {
        win: WinId,
        x: f32,
        y: f32,
        button: MouseButton,
        touch: bool,
    },
    PointerUp {
        win: WinId,
        x: f32,
        y: f32,
        button: MouseButton,
        touch: bool,
    },
    PointerMove {
        win: WinId,
        x: f32,
        y: f32,
        touch: bool,
    },
    PointerLeave {
        win: WinId,
    },
    /// Scrolling: `dy` > 0 away from the user, in wheel notches.
    Wheel {
        win: WinId,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// A key; `text` is what it types (none for command keys).
    Key {
        key: VirtualKey,
        down: bool,
        shift: ShiftState,
        text: Option<String>,
    },
    /// Text from an input method (committed).
    Text(String),
    /// The input method edited the field: its new text, selection and composing region (char indices).
    ImeState {
        text: String,
        sel: (usize, usize),
        comp: Option<(usize, usize)>,
    },
    /// The input method's action key was pressed.
    ImeAction(ImeAction),
    /// A key the input method sent as a key event (Android key code, shift 1 / ctrl 2 / alt 4).
    ImeKey {
        code: u32,
        meta: u32,
    },
    /// The area not covered by system bars changed.
    Insets {
        win: WinId,
        insets: Insets,
    },
    Redraw {
        win: WinId,
    },
    /// The time of the pointer events that follow, in milliseconds (the platform's own clock).
    EventTime {
        ms: u64,
    },
    /// The app went to the background or came back (Android).
    Visibility {
        visible: bool,
    },
    /// A system setting changed (`"Theme"`, `"FontScale"`, `"Locale"`, `"Insets"`); see `Host::dark_mode`, `Host::text_scale`.
    Setting(String),
    /// The system's Back button or gesture (Android).
    Back,
    /// The platform asked the application to end.
    Quit,
}

/// What kind of text a field takes (the input method adapts its keys).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextKind {
    #[default]
    Text,
    Password,
    Number,
    Decimal,
    Email,
    Url,
    Phone,
}

/// The action key of the soft keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImeAction {
    None,
    #[default]
    Done,
    Go,
    Search,
    Send,
    Next,
}

/// The text field that has the focus, for the input method: its kind, its action key and its content (char indices).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextField {
    pub kind: TextKind,
    pub action: ImeAction,
    pub multiline: bool,
    pub text: String,
    pub sel: (usize, usize),
}

/// The platform layer.
pub trait Host {
    fn name(&self) -> &'static str;
    /// Whether every top-level form can have a window of its own (desktop);
    /// else forms are stacked in the one surface there is (a phone).
    fn multi_window(&self) -> bool;
    /// The pixel format the host presents.
    fn color_type(&self) -> sk::ColorType {
        sk::ColorType::BGRA8888
    }
    fn screen(&self) -> HostScreen;
    fn create_window(&mut self, spec: &WindowSpec) -> Option<WinId>;
    fn destroy_window(&mut self, win: WinId);
    fn set_title(&mut self, _win: WinId, _title: &str) {}
    /// Moves and/or resizes the window (device pixels; `None`: leave it).
    fn set_frame(&mut self, _win: WinId, _position: Option<(i32, i32)>, _size: Option<(i32, i32)>) {
    }
    fn set_visible(&mut self, _win: WinId, _visible: bool) {}
    fn set_maximized(&mut self, _win: WinId, _maximized: bool) {}
    fn raise(&mut self, _win: WinId) {}
    /// Whether the window is maximized (or full screen): its size is the system's then.
    fn is_maximized(&self, _win: WinId) -> bool {
        false
    }
    /// The client size of the window in device pixels and its scale.
    fn window_size(&self, win: WinId) -> (i32, i32);
    fn window_scale(&self, win: WinId) -> f32;
    /// The window's top-left on the desktop, device pixels.
    fn window_position(&self, _win: WinId) -> (i32, i32) {
        (0, 0)
    }
    fn insets(&self, _win: WinId) -> Insets {
        Insets::default()
    }
    /// Shows `pixels` (`height` rows of `row_bytes`, in [`Host::color_type`]) in the window.
    fn present(&mut self, win: WinId, pixels: &[u8], width: i32, height: i32, row_bytes: usize);
    /// Waits for platform events (at most `timeout`; `None`: until one comes) and appends them to `out`.
    fn pump(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>);
    /// A short tick under the finger (a long press was recognized).
    fn haptic(&mut self) {}
    /// Ends a `pump` early from any thread.
    fn waker(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        None
    }
    /// The text field that is about to get the keyboard (called before [`Host::text_input`]).
    fn text_field(&mut self, _field: &TextField) {}
    /// The field's text or selection changed in the program, not through the input method.
    fn ime_sync(&mut self, _text: &str, _sel: (usize, usize)) {}
    /// The soft keyboard (or an input method) is wanted for text entry.
    fn text_input(&mut self, _on: bool) {}
    /// Where the caret of the field with the keyboard is in window `win` (logical pixels: left,
    /// top, width, height), for an input method to put its candidate window next to it (XPLAT-21).
    fn ime_area(&mut self, _win: WinId, _area: (i32, i32, i32, i32)) {}
    /// Whether the system's Back button should be reported as Escape (a dialog is open) rather than leave the app.
    fn intercept_back(&mut self, _on: bool) {}
    fn set_cursor(&mut self, _win: WinId, _cursor: Cursor) {}
    fn dark_mode(&self) -> Option<bool> {
        None
    }
    fn clipboard_text(&mut self) -> Option<String> {
        None
    }
    fn set_clipboard_text(&mut self, _text: &str) -> bool {
        false
    }
    /// Nobody is at the screen.
    fn unattended(&self) -> bool {
        false
    }
    /// Where the pointer is on the desktop, device pixels.
    fn cursor_pos(&self) -> Option<(i32, i32)> {
        None
    }
    fn terminate(&mut self) {}

    // ----- phones: system bars, text scale, pickers -----

    /// The system bars draw over the window (edge to edge): `insets` is what they and the cutouts cover, and
    /// the base form fills the whole window.
    fn edge_to_edge(&self) -> bool {
        false
    }
    /// The soft keyboard's height in device pixels (0: hidden).
    fn ime_height(&self, _win: WinId) -> i32 {
        0
    }
    /// Dark icons on the status bar and on the navigation bar (the content behind them is light).
    fn set_system_bar_icons(&mut self, _dark_status: bool, _dark_nav: bool) {}
    /// The color behind the first frame and behind a window being resized.
    fn set_backdrop(&mut self, _argb: u32) {}
    /// The user's text size factor (Settings > Display > Font size); `None`: 1.0.
    fn text_scale(&self) -> Option<f64> {
        None
    }
    /// Right-to-left layout direction of the system language.
    fn rtl(&self) -> bool {
        false
    }
    /// Like [`Host::present`], but only `damage` (device pixels: left, top, right, bottom) changed since the
    /// last frame; hosts that can copy less do.
    fn present_region(
        &mut self,
        win: WinId,
        pixels: &[u8],
        width: i32,
        height: i32,
        row_bytes: usize,
        _damage: (i32, i32, i32, i32),
    ) {
        self.present(win, pixels, width, height, row_bytes);
    }
    /// Frame timings go to the log (Android: `adb shell setprop debug.ccl.frames 1`).
    fn debug_frames(&self) -> bool {
        false
    }
    /// The system file picker: `mode` 0 open, 1 save, 2 folder.  Returns paths of local copies of the chosen
    /// documents; `None` when canceled or unsupported.
    fn pick_documents(
        &mut self,
        _mode: u8,
        _mime: &str,
        _name: &str,
        _multiple: bool,
    ) -> Option<Vec<String>> {
        None
    }
    /// Opens a link in the system's viewer.
    fn open_url(&mut self, _url: &str) -> bool {
        false
    }
    /// Offers text to the system's share sheet.
    fn share_text(&mut self, _text: &str) -> bool {
        false
    }
}
