//! The widgetset interface: what a platform backend must provide.
//!
//! LCL's `TWidgetSet` has two layers: an emulated Win32 API (`HDC`, `HWND`,
//! `SendMessage`...) and per-control `TWSxxx` class methods (`CreateHandle`,
//! `SetBounds`, `SetText`, `ShowHide`).  Only the second layer carries any
//! real information, so [`Widgetset`] keeps that and drops the Win32
//! emulation.  The contract is *push-based*: the application tells the
//! widgetset which control changed and how ([`Dirty`]), and the widgetset
//! reads the control's state through `&App`.
//!
//! Two widgetsets ship with the crate: [`NoGui`] (headless, records what it
//! is told, for tests and services) and `widgetsets::text::TextWidgetset`
//! (renders forms as character grids).  A GTK/Qt/Win32 backend would
//! implement this trait with real windows.

use std::any::Any;
use std::time::Duration;

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, NativeHandle};
use crate::graphics::{MonospaceMetrics, TextMetrics};
use crate::messages::Message;
use crate::types::*;

/// An event produced by a widgetset.  Messages addressed to a control go
/// straight to its `wnd_proc`; keyboard and mouse events go through the
/// application's routing (`KeyPreview`, focus, hit testing).
#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    Message(ComponentId, Message),
    KeyDown {
        key: VirtualKey,
        shift: ShiftState,
    },
    KeyUp {
        key: VirtualKey,
        shift: ShiftState,
    },
    KeyPress(char),
    MouseDown {
        form: ComponentId,
        button: MouseButton,
        shift: ShiftState,
        pos: Point,
    },
    MouseUp {
        form: ComponentId,
        button: MouseButton,
        shift: ShiftState,
        pos: Point,
    },
    MouseMove {
        form: ComponentId,
        shift: ShiftState,
        pos: Point,
    },
    /// The user pressed a mouse button on a native control that handles it itself (a combo box opening its
    /// list): only hints are dismissed.
    NativePress,
    /// A double click at `pos` (sent after the second `MouseDown`); routed
    /// like a mouse press.
    DblClick {
        form: ComponentId,
        pos: Point,
    },
    /// The user asked to close a form (window close button).
    CloseRequest(ComponentId),
    /// A menu item was chosen natively.
    MenuClick(ComponentId),
    /// The native focus moved (`None` = no CCL control has it).
    FocusChanged(Option<ComponentId>),
    /// A top-level window was activated by the user.
    Activated(ComponentId),
    /// The user moved or resized a top-level window.
    WindowMoved {
        form: ComponentId,
        bounds: Rect,
    },
    /// The user maximized or restored a top-level window.  `restored` is
    /// where the window goes back to when it is restored (its normal
    /// bounds, in the form's coordinates).
    WindowStateChanged {
        form: ComponentId,
        state: WindowState,
        restored: Rect,
    },
    /// The DPI of a top-level window's monitor is `ppi` (when the window
    /// is made, and after `WM_DPICHANGED`: see [`crate::dpi`]).
    DpiChanged {
        form: ComponentId,
        ppi: i32,
    },
    /// An application-defined text command (used by the designer and by
    /// scripted widgetsets); delivered to `App::on_command`.
    Command(String),
    /// Something happened to a tray icon.
    Tray(ComponentId, crate::trayicon::TrayEvent),
    /// The platform asked the application to quit.
    Quit,
    // ---- package F (framework) ----
    /// Files were dropped on a form from the desktop (`WM_DROPFILES`);
    /// `pos` in the form's client coordinates.
    DropFiles {
        form: ComponentId,
        files: Vec<String>,
        pos: Point,
    },
    /// The user right-clicked the main menu bar of `form` (`pos`: where, in the form's client
    /// coordinates, so above the client area).
    MenuBarContext {
        form: ComponentId,
        pos: Point,
    },
    /// The application was activated (`true`) or deactivated as a whole
    /// (`WM_ACTIVATEAPP`).
    AppActivate(bool),
    /// A system setting changed (`WM_SETTINGCHANGE`, the theme: `"Theme"`).
    SettingChange(String),
    /// The session is ending (log off, shut down): may the application
    /// end?
    QueryEndSession,
    /// The session ends now.
    EndSession,
}

/// Parameters of a native open/save file dialog.
#[derive(Clone, Debug, Default)]
pub struct FileDialogParams {
    pub title: String,
    /// `Text files (*.txt)|*.txt|All files (*.*)|*.*`
    pub filter: String,
    pub filter_index: i32,
    pub initial_dir: String,
    pub file_name: String,
    pub default_ext: String,
    pub multi_select: bool,
    pub must_exist: bool,
    pub overwrite_prompt: bool,
    pub save: bool,
}

/// A save dialog asked about the name the user typed; `DefaultExt` is added afterwards, so the real name was never
/// confirmed.  `Some(name)` when the appended `name` exists and an overwrite prompt was asked for: the widgetset
/// must ask again about it (XPLAT-06).
pub fn appended_name_needs_confirmation(
    typed: &str,
    default_ext: &str,
    overwrite_prompt: bool,
    exists: impl Fn(&str) -> bool,
) -> Option<String> {
    if default_ext.is_empty()
        || !overwrite_prompt
        || std::path::Path::new(typed).extension().is_some()
    {
        return None;
    }
    let name = format!("{typed}.{}", default_ext.trim_start_matches('.'));
    exists(&name).then_some(name)
}

#[derive(Clone, Copy, Debug)]
pub struct ScreenInfo {
    pub width: i32,
    pub height: i32,
    pub pixels_per_inch: i32,
}

pub trait Widgetset {
    fn name(&self) -> &'static str;
    /// `AppInit`.
    fn init(&mut self) -> ScreenInfo;
    /// `AppProcessMessages`: move pending native events into `out`.  `app`
    /// is available (read-only) because native backends may have to paint
    /// custom-drawn controls while dispatching.
    fn poll_events(&mut self, app: &App, out: &mut Vec<InputEvent>);
    /// `AppWaitMessage`: block until an event arrives or `timeout` passes.
    fn wait_event(&mut self, app: &App, timeout: Option<Duration>);
    /// `AppTerminate`.
    fn terminate(&mut self) {}
    /// The size of one character cell in logical pixels, for a widgetset
    /// whose screen is a grid of cells (the terminal); `None` otherwise.
    fn cell_size(&self) -> Option<Size> {
        None
    }
    /// The largest a modal form may be (a screen smaller than the form: the terminal); `None`: no limit.
    fn max_modal_size(&self, _app: &App) -> Option<Size> {
        None
    }
    /// Something any thread can call to end a `wait_event` early (work was
    /// queued for the UI thread through an `AppSender`).  `None`: waits
    /// end by their timeout.
    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        None
    }
    fn set_app_title(&mut self, _title: &str) {}
    /// Nobody is at the screen (a headless or scripted run): a panic a
    /// message loop catches is not reported to anyone who could end the
    /// loop, so with no `OnException` handler it goes on to the caller.
    fn unattended(&self) -> bool {
        false
    }
    /// The work areas of the monitors (the desktop minus task bars), in
    /// logical pixels, primary monitor first.  Empty means "the screen":
    /// `App::work_areas` then uses the size reported by `init`.
    fn work_areas(&self) -> Vec<Rect> {
        Vec::new()
    }

    /// `TWSWinControl.CreateHandle`.
    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle;
    /// `TWSWinControl.DestroyHandle`.
    fn destroy_handle(&mut self, app: &App, id: ComponentId, handle: NativeHandle);
    /// Pushes changed state (`SetBounds`, `SetText`, `ShowHide`, ...).
    fn sync_control(&mut self, app: &App, id: ComponentId, dirty: Dirty);
    /// Called before and after each round of `sync_control` calls of a sync
    /// pass, so a widgetset can apply all moves and resizes of the round as
    /// one batch (one repaint of what they uncover, no intermediate sizes).
    fn begin_sync_round(&mut self) {}
    fn end_sync_round(&mut self, _app: &App) {}
    /// Shows the marks of an `Overlay` control above its siblings.  Called
    /// after every sync pass; widgetsets that paint the overlay control
    /// itself (character grids, headless) ignore it.
    fn set_overlay(
        &mut self,
        _app: &App,
        _overlay: ComponentId,
        _marks: &[crate::controls::OverlayMark],
    ) {
    }
    /// Shows a hint window with `text` near `pos` (client coordinates of
    /// `form`), or hides it (`None`).  Widgetsets without windows ignore it.
    fn show_hint(&mut self, _app: &App, _text: Option<&str>, _form: ComponentId, _pos: Point) {}
    /// Shows `image` (in logical pixels) beside the mouse pointer, or hides
    /// it (`None`): the drag image of a drag & drop.  Called again on every
    /// move to follow the pointer.  Widgetsets without windows ignore it.
    fn show_drag_image(&mut self, _app: &App, _image: Option<&crate::graphics::Image>) {}
    /// Repaints whatever needs it (custom-drawn widgetsets).
    fn paint(&mut self, _app: &App) {}
    /// Text measurement for auto-size.
    fn metrics(&self) -> &dyn TextMetrics;
    fn set_focus(&mut self, _app: &App, _id: ComponentId) {}
    /// `TWSCustomForm.ShowModal` – the message loop itself is run by the
    /// application; this only lets the backend mark the window modal.
    fn begin_modal(&mut self, _app: &App, _form: ComponentId) {}
    fn end_modal(&mut self, _app: &App, _form: ComponentId) {}
    /// `PromptUser`: a native message box.  Headless widgetsets return the
    /// default button.
    fn prompt_user(
        &mut self,
        _caption: &str,
        _message: &str,
        _dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        default
            .or_else(|| buttons.iter().next())
            .map_or(ModalResult::Cancel, |b| b.modal_result())
    }
    /// `PromptUser` with the application at hand: the widgetset can pick
    /// the owner window and keep the windows behind the box painting.  The
    /// default forwards to [`Widgetset::prompt_user`].
    fn prompt_user_for(
        &mut self,
        _app: &App,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        self.prompt_user(caption, message, dlg_type, buttons, default)
    }
    /// Whether the native message box can show exactly `buttons`; when it
    /// cannot, the caller builds CCL's own dialog with those buttons.
    fn can_prompt_natively(&self, _buttons: MsgDlgButtons) -> bool {
        true
    }
    /// Tells the system why the session (logoff, shutdown, an installer's
    /// restart manager) must not end now, or clears the reason (`None`).
    /// Windows decides before the application can be asked, so the veto has
    /// to be in place in advance.  Other widgetsets ignore it.
    fn set_session_end_blocker(&mut self, _reason: Option<&str>) {}
    /// A native file dialog; `None` when canceled or unsupported.
    fn file_dialog(&mut self, _app: &App, _params: &FileDialogParams) -> Option<Vec<String>> {
        None
    }
    /// A native color picker.
    fn color_dialog(&mut self, _app: &App, _initial: Color) -> Option<Color> {
        None
    }
    /// A native folder picker; `None` when canceled or unsupported.
    fn select_directory(&mut self, _app: &App, _title: &str, _initial: &str) -> Option<String> {
        None
    }
    /// The text on the system clipboard (`Clipboard.AsText`).  `None` when
    /// the widgetset has no system clipboard; the application then keeps
    /// its own.
    fn clipboard_text(&mut self) -> Option<String> {
        None
    }
    /// Puts `text` on the system clipboard; `false` without one.
    fn set_clipboard_text(&mut self, _text: &str) -> bool {
        false
    }
    /// Shows `menu` (a `PopupMenu`) at `pos` on `form` and returns the chosen
    /// item, if any.
    fn show_popup_menu(
        &mut self,
        _app: &App,
        _menu: ComponentId,
        _form: ComponentId,
        _pos: Point,
    ) -> Option<ComponentId> {
        None
    }
    /// Shows `menu` as a drop-down of `anchor` (form client coordinates): below it and never
    /// over it; a menu taller than the room below gets that room and scrolls.  Widgetsets
    /// that cannot keep it there show it as a popup at the anchor's bottom-left corner.
    fn show_drop_down_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        anchor: Rect,
    ) -> Option<ComponentId> {
        self.show_popup_menu(app, menu, form, Point::new(anchor.left, anchor.bottom))
    }
    /// Shows `menu` at `pos` in screen coordinates (a tray icon's menu).
    fn show_popup_menu_at(
        &mut self,
        _app: &App,
        _menu: ComponentId,
        _pos: Point,
    ) -> Option<ComponentId> {
        None
    }
    /// Puts tray icon `id` in the notification area or changes it
    /// (`Some`), or removes it (`None`).  Widgetsets without a tray
    /// ignore it.
    fn tray_icon(
        &mut self,
        _app: &App,
        _id: ComponentId,
        _state: Option<&crate::trayicon::TrayIconState>,
    ) {
    }
    /// A balloon notification from tray icon `id`.
    fn tray_balloon(
        &mut self,
        _app: &App,
        _id: ComponentId,
        _title: &str,
        _text: &str,
        _flags: crate::trayicon::BalloonFlags,
        _timeout_ms: u32,
    ) {
    }
    /// The native window of component `id` (an `HWND` on Windows), for
    /// embedding a native view (a web view); `None` when there is none.
    fn native_window(&self, _id: ComponentId) -> Option<usize> {
        None
    }

    // Wave 1: new methods only, each with a default body (the text,
    // NoGui and package widgetsets keep compiling), under the package's
    // line.
    // ---- package A (graphics) ----

    // ---- package B (edits) ----
    /// Runs `cmd` on native edit `id` (`WM_COPY`, `gtk_editable_cut_clipboard`,
    /// ...): whether it did something; `None` when `id` is not a native
    /// edit, and the control's own model does it.
    fn edit_command(
        &mut self,
        _app: &App,
        _id: ComponentId,
        _cmd: crate::controls::EditCommand,
    ) -> Option<bool> {
        None
    }
    /// The native selection of edit `id` as (start, length) in chars;
    /// `None`: the control's model holds it.
    fn edit_selection(&mut self, _app: &App, _id: ComponentId) -> Option<(usize, usize)> {
        None
    }

    // ---- package C (lists) ----

    // ---- package D (containers) ----

    // ---- package E (buttons, indicators) ----

    // ---- package F (framework) ----
    /// The cursor shown over every window (`Screen.Cursor`, a drag's
    /// cursor), or `None`: each control's own `Cursor` again.
    fn set_screen_cursor(&mut self, _app: &App, _cursor: Option<Cursor>) {}
    /// The picture of cursor `cursor` (`Screen.Cursors[crCustom1] :=`);
    /// `None` gives back the system's.
    fn set_cursor_image(
        &mut self,
        _cursor: Cursor,
        _image: Option<&crate::graphics::Image>,
        _hot_spot: Point,
    ) {
    }
    /// Where the mouse pointer is, in screen coordinates (`Mouse.CursorPos`);
    /// `None` where the widgetset cannot tell.
    fn cursor_pos(&self) -> Option<Point> {
        None
    }
    /// Moves the mouse pointer (screen coordinates); `false` when it cannot.
    fn set_cursor_pos(&mut self, _p: Point) -> bool {
        false
    }
    /// Whether `key` is held down now (`GetKeyState`); `None` when unknown.
    fn key_pressed(&self, _key: VirtualKey) -> Option<bool> {
        None
    }
    /// Where the client area of `id`'s window starts on the screen
    /// (`ClientToScreen(0, 0)`); `None`: the application uses the form's
    /// bounds.
    fn client_origin(&self, _app: &App, _id: ComponentId) -> Option<Point> {
        None
    }
    /// The monitors (`Screen.Monitors`), primary first; empty: the
    /// application makes them from `work_areas`.
    fn monitors(&self) -> Vec<crate::screen::MonitorInfo> {
        Vec::new()
    }
    /// The installed font families (`Screen.Fonts`), sorted.
    fn font_names(&self) -> Vec<String> {
        Vec::new()
    }
    /// A system metric (scroll bar width, double-click time...); `None`
    /// where the widgetset does not know it (a default is used).
    fn system_metric(&self, _metric: crate::utils::SystemMetric) -> Option<i32> {
        None
    }
    /// Whether the desktop uses a dark color theme; `None`: unknown.
    fn dark_mode(&self) -> Option<bool> {
        None
    }
    /// Brings form `form` to the front and gives it the keyboard
    /// (`Application.BringToFront`).
    fn bring_to_front(&mut self, _app: &App, _form: ComponentId) {}
    /// The application's icon (`Application.Icon`): the icon of forms
    /// without one of their own.
    fn set_app_icon(&mut self, _app: &App, _icon: Option<&crate::graphics::Image>) {}
    /// Closes the popup menu being shown (`PopupMenu.Close`).
    fn close_popup_menu(&mut self) {}
    /// Whether the system clipboard holds `format` (`text/plain`,
    /// `text/html`, `text/uri-list` or a custom name); `None`: no system
    /// clipboard (the application keeps its own).
    fn clipboard_has(&mut self, _format: &str) -> Option<bool> {
        None
    }
    /// The formats on the system clipboard, by the names above.
    fn clipboard_formats(&mut self) -> Option<Vec<String>> {
        None
    }
    /// The data of `format` on the system clipboard (text as UTF-8, a file
    /// list as `text/uri-list` lines).
    fn clipboard_get(&mut self, _format: &str) -> Option<Vec<u8>> {
        None
    }
    /// Replaces the system clipboard with `items` (one per format); `false`
    /// without a system clipboard.
    fn clipboard_set(&mut self, _items: &[(String, Vec<u8>)]) -> bool {
        false
    }
    /// A number that changes whenever the system clipboard does (for
    /// change notification); `None`: unknown.
    fn clipboard_sequence(&mut self) -> Option<u64> {
        None
    }

    // ---- package G (data) ----

    // ---- package H (dialogs, services) ----
    /// A native color picker with custom colors and options
    /// (`ColorDialog`); the custom colors come back changed.  The
    /// default asks `color_dialog`.
    fn color_dialog_ex(
        &mut self,
        app: &App,
        params: &mut crate::dialogs::ColorDialogParams,
    ) -> Option<Color> {
        self.color_dialog(app, params.color)
    }
    /// A native folder picker that can return several folders (`multi`);
    /// the default asks `select_directory` for one.
    fn select_directories(
        &mut self,
        app: &App,
        title: &str,
        initial: &str,
        _multi: bool,
    ) -> Option<Vec<String>> {
        self.select_directory(app, title, initial).map(|d| vec![d])
    }

    /// The folder dialog of the platform, or the widgetset's own picker, for `params` (purpose, places, several
    /// folders).  The default asks `select_directories`.  Callers go through [`crate::folder_picker::run`], which
    /// records what was chosen.
    fn select_folder(
        &mut self,
        app: &App,
        params: &crate::folder_picker::FolderDialogParams,
    ) -> Option<Vec<String>> {
        self.select_directories(app, &params.title, &params.initial, params.multi)
    }

    // ---- .NET gap hooks (N0) ----
    /// Tells the platform's assistive technology (UI Automation, AT-SPI)
    /// about `event` on control `id` (see [`crate::access`]).  Default:
    /// nothing (native controls report themselves).
    fn notify_accessibility(
        &mut self,
        _app: &App,
        _id: ComponentId,
        _event: &crate::access::AccessibilityEvent,
    ) {
    }
    /// Shows `progress` on form `form`'s task bar button (Windows:
    /// `ITaskbarList3`, feature `taskbar`).  Default: nothing.
    fn set_taskbar_progress(
        &mut self,
        _app: &App,
        _form: ComponentId,
        _progress: crate::taskbar::TaskbarProgress,
    ) {
    }
    // .NET gap packages (N9, feature `i18n`):
    /// The user's number and date formats (`None`: the invariant ones;
    /// the headless widgetset says `None`).  By default the OS's.
    #[cfg(feature = "i18n")]
    fn locale_settings(&self) -> Option<crate::i18n::FormatSettings> {
        crate::i18n::locale::os_format_settings()
    }
    /// Control `id`'s native window reads (and, for `bdRightToLeft`, lays
    /// out) right to left, or not (`bdLeftToRight`).
    #[cfg(feature = "i18n")]
    fn set_bidi_mode(&mut self, _app: &App, _id: ComponentId, _mode: crate::ctlext::BiDiMode) {}

    // ---- W2-S + N4 (styles, theme settings) ----
    /// Whether the desktop's high contrast mode is on; `None`: the
    /// system's answer (Windows) or unknown.
    fn high_contrast(&self) -> Option<bool> {
        None
    }
    /// The desktop's accent color; `None`: the system's (Windows) or none.
    fn accent_color(&self) -> Option<Color> {
        None
    }
    /// The user's text scale factor; `None`: the system's (Windows) or 1.0.
    fn text_scale_factor(&self) -> Option<f64> {
        None
    }

    // ---- transitions (feature `animation`, see `crate::transition`) ----
    /// Starts animating `req` (called before the change is synced: the old
    /// page still shows); whether an animation runs.  Default: none (the
    /// change shows at once).
    fn begin_transition(
        &mut self,
        _app: &App,
        _req: &crate::transition::TransitionRequest,
    ) -> bool {
        false
    }
    /// Whether a transition of `container` is running.
    fn transition_active(&self, _container: ComponentId) -> bool {
        false
    }
    /// Ends the transitions of `container` (all: `None`) at once.
    fn finish_transition(&mut self, _app: &App, _container: Option<ComponentId>) {}
    /// Whether form `form` shows keyboard cues natively (Windows: the
    /// window's `UISF_HIDEFOCUS` is clear); `None`: unknown.  See
    /// [`crate::visuals`].
    fn keyboard_cues(&self, _form: ComponentId) -> Option<bool> {
        None
    }
    /// Keyboard navigation happened on form `form`: show its keyboard
    /// cues natively (Windows: `WM_CHANGEUISTATE` with `UIS_CLEAR`).
    fn show_keyboard_cues(&mut self, _form: ComponentId) {}
    /// Whether controls with a native kind (list boxes, edits...) are native widgets that handle the
    /// wheel and scrolling themselves.  A widgetset that paints every control (Skia) says `false`: the
    /// controls then scroll themselves.
    fn native_controls(&self) -> bool {
        true
    }
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// The headless widgetset.  Every call is appended to `log`, and simulated
/// events can be queued through [`NoGui::push_event`].
pub struct NoGui {
    pub log: Vec<String>,
    pub pending: Vec<InputEvent>,
    next_handle: u64,
    metrics: MonospaceMetrics,
    /// [`NoGui::pixel`]: the same cells, but no character cell.
    pixel: Option<PixelCells>,
    /// Answer returned by `prompt_user` when set.
    pub prompt_answer: Option<ModalResult>,
    pub prompts: Vec<String>,
    /// Answer returned by `file_dialog` when set.
    pub file_answer: Option<Vec<String>>,
    /// Answer returned by `show_popup_menu` when set.
    pub popup_answer: Option<ComponentId>,
    /// Instead: the index of the item `show_popup_menu` chooses (when `popup_answer` is unset).
    pub popup_pick: Option<usize>,
    /// The captions (access keys kept) of each menu `show_popup_menu` was asked to show.
    pub popups: Vec<Vec<String>>,
    /// Simulated monitors for `work_areas` (empty: the 1024x768 screen).
    pub work_areas: Vec<Rect>,
    /// The forms' keyboard cue state (`keyboard_cues`; `None`: unknown,
    /// cues shown).  Keyboard navigation sets it.
    pub keyboard_cues: Option<bool>,
    /// `begin_modal` / `end_modal` calls (`"begin <name> window=<bool>"`,
    /// `"end <name>"`), for tests.
    pub modal_calls: Vec<String>,
    /// Reports itself as attended (not [`Widgetset::unattended`]), so that
    /// the default exception box of `App::handle_exception` shows.
    pub attended: bool,
}

impl Default for NoGui {
    fn default() -> Self {
        NoGui {
            log: Vec::new(),
            pending: Vec::new(),
            next_handle: 1,
            metrics: MonospaceMetrics {
                cell: Size::new(8, 16),
            },
            pixel: None,
            prompt_answer: None,
            prompts: Vec::new(),
            file_answer: None,
            popup_answer: None,
            popup_pick: None,
            popups: Vec::new(),
            work_areas: Vec::new(),
            keyboard_cues: None,
            modal_calls: Vec::new(),
            attended: false,
        }
    }
}

/// Pixel glyphs without a character cell ([`NoGui::pixel`]): 8 x 16 in
/// the default font, `size` x `2 * size` in a font of another size.
#[derive(Clone, Copy, Debug)]
struct PixelCells(MonospaceMetrics);

impl TextMetrics for PixelCells {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        if font.size <= 0 {
            return self.0.text_extent(text, font);
        }
        Size::new(text.chars().count() as i32 * font.size, font.size * 2)
    }
    fn character_cell(&self) -> Option<Size> {
        None
    }
}

impl NoGui {
    pub fn new() -> Self {
        Self::default()
    }
    /// Measuring as a pixel widgetset does (8 x 16 pixel glyphs in the
    /// default font, `size` x `2 * size` in another; no character cell):
    /// controls lay out their fine details, such as a code editor's glyph
    /// margin.
    pub fn pixel() -> Self {
        let n = Self::default();
        NoGui {
            pixel: Some(PixelCells(n.metrics)),
            ..n
        }
    }
    pub fn push_event(&mut self, ev: InputEvent) {
        self.pending.push(ev);
    }
    pub fn push_message(&mut self, target: ComponentId, msg: Message) {
        self.pending.push(InputEvent::Message(target, msg));
    }
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

impl NoGui {
    /// Records the captions of `menu` and picks its item as `popup_answer` or `popup_pick` say.
    fn answer_popup(&mut self, app: &App, menu: ComponentId) -> Option<ComponentId> {
        let items = app
            .get::<crate::menus::PopupMenu>(menu)
            .map_or_else(Vec::new, |m| m.items().to_vec());
        let caption = |i: &ComponentId| {
            app.get::<crate::menus::MenuItem>(*i)
                .map_or_else(String::new, |m| m.caption().to_string())
        };
        self.popups.push(items.iter().map(caption).collect());
        self.popup_answer
            .or_else(|| self.popup_pick.and_then(|i| items.get(i).copied()))
    }
}

impl Widgetset for NoGui {
    fn name(&self) -> &'static str {
        "nogui"
    }
    fn unattended(&self) -> bool {
        !self.attended
    }
    fn begin_modal(&mut self, app: &App, form: ComponentId) {
        let window = app
            .control(form)
            .is_some_and(|c| c.ctl().handle().is_some());
        self.modal_calls
            .push(format!("begin {} window={window}", app.debug_name(form)));
    }
    fn end_modal(&mut self, app: &App, form: ComponentId) {
        self.modal_calls
            .push(format!("end {}", app.debug_name(form)));
    }
    // Tests get the invariant formats whatever the machine's locale.
    #[cfg(feature = "i18n")]
    fn locale_settings(&self) -> Option<crate::i18n::FormatSettings> {
        None
    }
    #[cfg(feature = "i18n")]
    fn set_bidi_mode(&mut self, _app: &App, id: ComponentId, mode: crate::ctlext::BiDiMode) {
        self.log.push(format!("bidi {id:?} {}", mode.ident()));
    }
    fn init(&mut self) -> ScreenInfo {
        ScreenInfo {
            width: 1024,
            height: 768,
            pixels_per_inch: 96,
        }
    }
    fn work_areas(&self) -> Vec<Rect> {
        self.work_areas.clone()
    }
    fn poll_events(&mut self, _app: &App, out: &mut Vec<InputEvent>) {
        out.append(&mut self.pending);
    }
    fn wait_event(&mut self, _app: &App, timeout: Option<Duration>) {
        if let Some(t) = timeout {
            std::thread::sleep(t.min(Duration::from_millis(10)));
        }
    }
    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle {
        let h = NativeHandle(self.next_handle);
        self.next_handle += 1;
        let kind = app
            .control(id)
            .map(|c| format!("{:?}", c.native_kind()))
            .unwrap_or_default();
        self.log
            .push(format!("create {} {}", app.debug_name(id), kind));
        h
    }
    fn destroy_handle(&mut self, app: &App, id: ComponentId, _handle: NativeHandle) {
        self.log.push(format!("destroy {}", app.debug_name(id)));
    }
    fn sync_control(&mut self, app: &App, id: ComponentId, dirty: Dirty) {
        if let Some(c) = app.control(id) {
            let mut parts = Vec::new();
            if dirty.contains(Dirty::BOUNDS) {
                parts.push(format!("bounds={:?}", c.ctl().bounds()));
            }
            if dirty.contains(Dirty::TEXT | Dirty::CONTENT) {
                parts.push(format!("text={:?}", c.ctl().text()));
            }
            if dirty.contains(Dirty::VISIBLE) {
                parts.push(format!("visible={}", c.ctl().visible()));
            }
            if dirty.contains(Dirty::ENABLED) {
                parts.push(format!("enabled={}", c.ctl().enabled()));
            }
            if !parts.is_empty() {
                self.log
                    .push(format!("sync {} {}", app.debug_name(id), parts.join(" ")));
            }
        }
    }
    fn metrics(&self) -> &dyn TextMetrics {
        if let Some(p) = &self.pixel {
            return p;
        }
        &self.metrics
    }
    fn prompt_user(
        &mut self,
        caption: &str,
        message: &str,
        _dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        self.prompts.push(format!("{caption}: {message}"));
        self.prompt_answer
            .or_else(|| {
                default
                    .or_else(|| buttons.iter().next())
                    .map(|b| b.modal_result())
            })
            .unwrap_or(ModalResult::Cancel)
    }
    fn file_dialog(&mut self, _app: &App, params: &FileDialogParams) -> Option<Vec<String>> {
        self.log.push(format!(
            "filedialog {} {:?}",
            if params.save { "save" } else { "open" },
            params.title
        ));
        self.file_answer.clone()
    }
    fn show_popup_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        _form: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        self.log
            .push(format!("popup {} at {:?}", app.debug_name(menu), pos));
        self.answer_popup(app, menu)
    }
    fn show_drop_down_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        _form: ComponentId,
        anchor: Rect,
    ) -> Option<ComponentId> {
        // A control taken out of the registry (its handler still running) is not painted.
        let owner = app
            .get::<crate::menus::PopupMenu>(menu)
            .and_then(|m| m.popup_component())
            .filter(|c| app.registry.is_taken(*c))
            .map_or("", |_| " (its control taken)");
        self.log.push(format!(
            "popup {} at {:?}{owner} drop-down of {anchor:?}",
            app.debug_name(menu),
            Point::new(anchor.left, anchor.bottom)
        ));
        self.answer_popup(app, menu)
    }
    fn show_popup_menu_at(
        &mut self,
        app: &App,
        menu: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        self.log.push(format!(
            "popup {} at screen {:?}",
            app.debug_name(menu),
            pos
        ));
        self.answer_popup(app, menu)
    }
    fn tray_icon(
        &mut self,
        app: &App,
        id: ComponentId,
        state: Option<&crate::trayicon::TrayIconState>,
    ) {
        match state {
            Some(s) => self.log.push(format!(
                "tray {} {:?}{}",
                app.debug_name(id),
                s.hint,
                if s.icon.is_some() { " (icon)" } else { "" }
            )),
            None => self
                .log
                .push(format!("tray {} removed", app.debug_name(id))),
        }
    }
    fn tray_balloon(
        &mut self,
        app: &App,
        id: ComponentId,
        title: &str,
        text: &str,
        flags: crate::trayicon::BalloonFlags,
        _timeout_ms: u32,
    ) {
        self.log.push(format!(
            "balloon {} {title:?} {text:?} {flags}",
            app.debug_name(id)
        ));
    }
    /// Logs `transition <container id> <kind> <ms>ms <old> -> <new>` (or
    /// `show` / `hide` for a window); nothing animates.
    fn begin_transition(&mut self, app: &App, req: &crate::transition::TransitionRequest) -> bool {
        use crate::transition::TransitionTarget;
        let name = |id: Option<ComponentId>| id.map_or("-".to_string(), |id| app.debug_name(id));
        let what = match req.target {
            TransitionTarget::Pages { old, new } => format!("{} -> {}", name(old), name(new)),
            TransitionTarget::ShowWindow => "show".to_string(),
            TransitionTarget::HideWindow => "hide".to_string(),
        };
        // The container is taken out of the application (it asks from its
        // own method): by id.
        self.log.push(format!(
            "transition {:?} {} {}ms {what}",
            req.container,
            req.kind.ident(),
            req.duration_ms
        ));
        false
    }
    fn keyboard_cues(&self, _form: ComponentId) -> Option<bool> {
        self.keyboard_cues
    }
    fn show_keyboard_cues(&mut self, _form: ComponentId) {
        self.keyboard_cues = Some(true);
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

static SHORTCUT_DISPLAY: std::sync::OnceLock<fn(&str) -> String> = std::sync::OnceLock::new();

/// A widgetset whose input cannot send some shortcuts says how the user presses them instead (the terminal does).
pub fn set_shortcut_display(f: fn(&str) -> String) {
    let _ = SHORTCUT_DISPLAY.set(f);
}

/// `shortcut` as the user has to press it on the running widgetset (as written, unless it says otherwise).
pub fn display_shortcut(shortcut: &str) -> String {
    SHORTCUT_DISPLAY
        .get()
        .map_or_else(|| shortcut.to_string(), |f| f(shortcut))
}

#[cfg(test)]
mod xplat06_tests {
    use super::appended_name_needs_confirmation as needs;

    // Ticket XPLAT-06.
    #[test]
    fn an_appended_extension_that_names_an_existing_file_is_confirmed() {
        let exists = |n: &str| n == "/d/x.txt";
        assert_eq!(needs("/d/x", "txt", true, exists), Some("/d/x.txt".into()));
        assert_eq!(needs("/d/x", ".txt", true, exists), Some("/d/x.txt".into()));
        assert_eq!(
            needs("/d/x.txt", "txt", true, exists),
            None,
            "typed by the user"
        );
        assert_eq!(needs("/d/x", "txt", false, exists), None);
        assert_eq!(needs("/d/y", "txt", true, exists), None);
        assert_eq!(needs("/d/x", "", true, exists), None);
    }
}

/// The strip a form's menu bar takes: `bar` high, right above the client area `client` (in the
/// window's coordinates).  The widgetsets that draw the bar hit-test a right click against it.
pub fn menu_bar_row(client: Rect, bar: i32) -> Rect {
    Rect::new(client.left, client.top - bar, client.right, client.top)
}

/// Whether a `WM_NCHITTEST` result is the menu bar (`HTMENU`, which includes the empty part right
/// of the last title).
pub fn is_menu_bar_hit(hit: usize) -> bool {
    hit == 5
}

/// Whether a native widgetset swallows a system key-menu request (`SC_KEYMENU`: Alt alone, with
/// `ch` 0, or Alt and the character `ch`).
pub fn swallow_keymenu(menu_shown: bool, ch: u32) -> bool {
    !menu_shown && ch != u32::from(' ')
}

/// What a native window does when its menu bar shows or hides (the ribbon replaces the bar), so
/// that the client area keeps its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarResize {
    /// The window grows or shrinks by the bar's height.
    Resize,
    /// The window stays where the system put it (snapped to an edge: the client area follows).
    Keep,
    /// The window is maximized or minimized: its rectangle to restore to changes by the bar's height.
    AdjustRestore,
}

/// How a window of `state` follows the bar; `snapped` is whether the system holds it in a snap
/// layout (it reports itself as normal).
pub fn bar_resize(state: crate::types::WindowState, snapped: bool) -> BarResize {
    use crate::types::WindowState::{FullScreen, Maximized, Minimized, Normal};
    match state {
        Normal if snapped => BarResize::Keep,
        Normal => BarResize::Resize,
        Maximized | Minimized => BarResize::AdjustRestore,
        FullScreen => BarResize::Keep,
    }
}

/// Whether a window that reports itself as normal is snapped: it is not where its restore
/// rectangle (`left, top, right, bottom`) says it would be.
pub fn is_snapped(window: [i32; 4], restore: [i32; 4]) -> bool {
    window.iter().zip(restore).any(|(a, b)| (a - b).abs() > 2)
}
