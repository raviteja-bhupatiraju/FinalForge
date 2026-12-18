//! The shim's C functions (src/widgetsets/qt/shim/ccl_qt.h, the contract),
//! loaded from `libccl_qtshim` at run time.  The list below must match the
//! header: a test compares them.

#![allow(non_camel_case_types, dead_code, clippy::too_many_arguments)]

use std::ffi::{CString, c_char, c_double, c_int, c_void};
use std::sync::OnceLock;

/// Any shim object (a QWidget, QMenu, QAction, QPainter...).
pub type P = *mut c_void;
pub type U32 = u32;

/// `CclEvent`.
#[repr(C)]
pub struct CclEvent {
    pub kind: c_int,
    pub obj: P,
    pub window: P,
    pub a: c_int,
    pub b: c_int,
    pub c: c_int,
    pub d: c_int,
    pub data: i64,
    pub text: *const c_char,
}

pub type EventCb = unsafe extern "C" fn(user: *mut c_void, ev: *const CclEvent) -> c_int;
pub type PaintCb = unsafe extern "C" fn(
    user: *mut c_void,
    widget: P,
    painter: P,
    w: c_int,
    h: c_int,
    cx: c_int,
    cy: c_int,
    cw: c_int,
    ch: c_int,
);

#[repr(C)]
pub struct AccessibleListRow {
    pub key: c_int,
    pub selected: c_int,
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
    pub name: *const c_char,
    pub description: *const c_char,
}

/// `CclEventKind`.
pub mod ev {
    pub const MOUSE_DOWN: i32 = 1;
    pub const MOUSE_UP: i32 = 2;
    pub const MOUSE_MOVE: i32 = 3;
    pub const MOUSE_DBL: i32 = 4;
    pub const WHEEL: i32 = 5;
    pub const LEAVE: i32 = 6;
    pub const KEY_DOWN: i32 = 7;
    pub const KEY_UP: i32 = 8;
    pub const CLOSE: i32 = 9;
    pub const MOVE: i32 = 10;
    pub const STATE: i32 = 11;
    pub const FOCUS_IN: i32 = 12;
    pub const ACTIVATE: i32 = 13;
    pub const CLICK: i32 = 14;
    pub const TEXT: i32 = 15;
    pub const SELECT: i32 = 16;
    pub const SELECT_MULTI: i32 = 17;
    pub const LIST_DBL: i32 = 18;
    pub const MENU: i32 = 19;
    pub const TRAY: i32 = 20;
    pub const DROP_FILES: i32 = 21;
    pub const APP_ACTIVE: i32 = 22;
    pub const THEME: i32 = 23;
    pub const TEXT_INPUT: i32 = 24;
    pub const SELECTION: i32 = 25;
    pub const DESTROYED: i32 = 26;
    pub const QUERY_DESIGN: i32 = 27;
    pub const CLIPBOARD: i32 = 28;
    pub const END_SESSION: i32 = 29;
}

/// `CclNativeKind` and flags.
pub mod kind {
    pub const BUTTON: i32 = 1;
    pub const CHECK: i32 = 2;
    pub const RADIO: i32 = 3;
    pub const EDIT: i32 = 4;
    pub const MEMO: i32 = 5;
    pub const LIST: i32 = 6;
    pub const COMBO: i32 = 7;
    pub const PROGRESS: i32 = 8;
    pub const F_EDITABLE: i32 = 1;
    pub const F_VERTICAL: i32 = 2;
    pub const F_MOUSE_TRANSPARENT: i32 = 4;
    pub const F_ACCESSIBLE_LIST: i32 = 8;
}

macro_rules! shim_api {
    ($( fn $name:ident($($arg:ident : $ty:ty),* $(,)?) $(-> $ret:ty)?; )*) => {
        /// The loaded shim.
        pub struct Api {
            $(pub $name: unsafe extern "C" fn($($ty),*) $(-> $ret)?,)*
            _lib: libloading::Library,
        }

        /// The names of the functions declared here (checked against the header by a test).
        pub const FUNCTION_NAMES: &[&str] = &[$(stringify!($name)),*];

        impl Api {
            fn load(lib: libloading::Library) -> Result<Api, String> {
                // SAFETY: the symbols have the signatures declared above (the header is the contract).
                unsafe {
                    Ok(Api {
                        $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes()).map_err(|e| format!("the Qt shim lacks {}: {e}", stringify!($name)))?,)*
                        _lib: lib,
                    })
                }
            }
        }
    };
}

shim_api! {
    fn ccl_qt_abi_version() -> c_int;
    fn ccl_qt_version(buf: *mut c_char, len: c_int);
    fn ccl_qt_init(app_name: *const c_char, err: *mut c_char, errlen: c_int) -> c_int;
    fn ccl_qt_set_callbacks(ev: EventCb, paint: PaintCb, user: *mut c_void);
    fn ccl_qt_process();
    fn ccl_qt_wait(timeout_ms: c_int);
    fn ccl_qt_has_pending() -> c_int;
    fn ccl_qt_wake();
    fn ccl_qt_shutdown();
    fn ccl_free(p: *mut c_void);
    fn ccl_qt_platform(buf: *mut c_char, len: c_int);

    fn ccl_font_get(family: *const c_char, pixel_size: c_int, flags: c_int) -> P;
    fn ccl_font_extent(font: P, text: *const c_char, w: *mut c_int, h: *mut c_int);
    fn ccl_font_metrics(font: P, height: *mut c_int, ascent: *mut c_int, avg: *mut c_int);
    fn ccl_default_font(buf: *mut c_char, len: c_int) -> c_int;
    fn ccl_font_families() -> *mut c_char;
    fn ccl_text_mask(font: P, text: *const c_char, angle: c_int, w: *mut c_int, h: *mut c_int, ox: *mut c_int, oy: *mut c_int) -> *mut u8;
    fn ccl_decode_image(bytes: *const u8, len: c_int, w: *mut c_int, h: *mut c_int) -> *mut u32;

    fn ccl_p_fill_rect(p: P, x: c_int, y: c_int, w: c_int, h: c_int, rgb: U32);
    fn ccl_p_frame_rect(p: P, x: c_int, y: c_int, w: c_int, h: c_int, rgb: U32);
    fn ccl_p_line(p: P, x0: c_int, y0: c_int, x1: c_int, y1: c_int, rgb: U32, dash: c_int);
    fn ccl_p_dots(p: P, x: c_int, y: c_int, w: c_int, h: c_int, sx: c_int, sy: c_int, ox: c_int, oy: c_int, rgb: U32);
    fn ccl_p_text(p: P, x: c_int, y: c_int, text: *const c_char, font: P, rgb: U32, angle: c_int);
    fn ccl_p_clip_rect(p: P, x: c_int, y: c_int, w: c_int, h: c_int);
    fn ccl_p_clip_none(p: P);
    fn ccl_p_clip_rects(p: P, rects: *const c_int, n: c_int);
    fn ccl_p_fill_path(p: P, pts: *const c_double, counts: *const c_int, ncontours: c_int, rgb: U32, evenodd: c_int, aa: c_int);
    fn ccl_p_image(p: P, dx: c_int, dy: c_int, dw: c_int, dh: c_int, pixels: *const u32, w: c_int, h: c_int, sx: c_int, sy: c_int, sw: c_int, sh: c_int, opacity: c_int, filter: c_int);
    fn ccl_p_pixel_ratio(p: P) -> c_double;

    fn ccl_window_new() -> P;
    fn ccl_window_client(win: P) -> P;
    fn ccl_surface_new(parent: P, flags: c_int) -> P;
    fn ccl_native_new(kind: c_int, parent: P, flags: c_int) -> P;
    fn ccl_popup_new() -> P;
    fn ccl_widget_destroy(w: P);
    fn ccl_widget_set_geometry(w: P, x: c_int, y: c_int, cw: c_int, ch: c_int);
    fn ccl_widget_set_visible(w: P, visible: c_int);
    fn ccl_widget_set_enabled(w: P, enabled: c_int);
    fn ccl_widget_update(w: P);
    fn ccl_widget_raise(w: P);
    fn ccl_widget_set_font(w: P, font: P);
    fn ccl_widget_set_focus(w: P);
    fn ccl_widget_set_text(w: P, text: *const c_char);
    fn ccl_widget_set_cursor(w: P, shape: c_int);
    fn ccl_widget_set_rtl(w: P, rtl: c_int);
    fn ccl_accessibility_active() -> c_int;
    fn ccl_accessible_list_rows(w: P, rows: *const AccessibleListRow, count: c_int);
    fn ccl_widget_set_accessible(w: P, name: *const c_char, description: *const c_char);
    fn ccl_widget_set_tooltip(w: P, text: *const c_char);
    fn ccl_widget_win_id(w: P) -> u64;
    fn ccl_widget_to_global(w: P, x: c_int, y: c_int, gx: *mut c_int, gy: *mut c_int);
    fn ccl_widget_size(w: P, cw: *mut c_int, ch: *mut c_int);
    fn ccl_combo_line_edit(combo: P) -> P;

    fn ccl_window_set_flags(win: P, resizable: c_int, decorated: c_int, on_top: c_int, tool: c_int);
    fn ccl_window_set_icon(win: P, pixels: *const u32, w: c_int, h: c_int);
    fn ccl_window_show(win: P, state: c_int);
    fn ccl_window_hide(win: P);
    fn ccl_window_state(win: P) -> c_int;
    fn ccl_window_set_modal(win: P, owner: P, modal: c_int);
    fn ccl_window_get_frame(win: P, x: *mut c_int, y: *mut c_int, cw: *mut c_int, ch: *mut c_int);
    fn ccl_window_set_frame(win: P, mv: c_int, x: c_int, y: c_int, cw: c_int, ch: c_int);
    fn ccl_window_client_origin(win: P, gx: *mut c_int, gy: *mut c_int);
    fn ccl_window_menubar_height(win: P) -> c_int;
    fn ccl_window_to_front(win: P);
    fn ccl_window_set_dark_title(win: P, dark: c_int);

    fn ccl_menubar_clear(win: P);
    fn ccl_menubar_add_menu(win: P, text: *const c_char, enabled: c_int) -> P;
    fn ccl_menu_new() -> P;
    fn ccl_menu_add_submenu(menu: P, text: *const c_char, enabled: c_int) -> P;
    fn ccl_menu_add_action(menu: P, text: *const c_char, shortcut: *const c_char, id: i64, flags: c_int, icon: *const u32, iw: c_int, ih: c_int) -> P;
    fn ccl_menu_add_separator(menu: P);
    fn ccl_menu_set_font(menu: P, font: P);
    fn ccl_menu_exec(menu: P, gx: c_int, gy: c_int, id: *mut i64) -> c_int;
    fn ccl_menu_close_active();
    fn ccl_menu_destroy(menu: P);

    fn ccl_check_set(w: P, state: c_int);
    fn ccl_radio_set(w: P, checked: c_int);
    fn ccl_edit_set(w: P, text: *const c_char, read_only: c_int, max_len: c_int, password: U32, placeholder: *const c_char, align: c_int);
    fn ccl_memo_set(w: P, text: *const c_char, read_only: c_int, word_wrap: c_int, hbar: c_int, vbar: c_int, align: c_int);
    fn ccl_edit_get_selection(w: P, start: *mut c_int, end: *mut c_int);
    fn ccl_edit_select(w: P, anchor: c_int, caret: c_int);
    fn ccl_edit_command(w: P, cmd: c_int) -> c_int;
    fn ccl_list_clear(w: P);
    fn ccl_list_append(w: P, text: *const c_char);
    fn ccl_list_set_multi(w: P, multi: c_int);
    fn ccl_list_set_current(w: P, index: c_int);
    fn ccl_list_set_selected(w: P, index: c_int, on: c_int);
    fn ccl_list_is_selected(w: P, index: c_int) -> c_int;
    fn ccl_list_selected(w: P, out: *mut c_int, cap: c_int) -> c_int;
    fn ccl_combo_clear(w: P);
    fn ccl_combo_append(w: P, text: *const c_char);
    fn ccl_combo_set_current(w: P, index: c_int);
    fn ccl_combo_current(w: P) -> c_int;
    fn ccl_combo_set_edit(w: P, text: *const c_char, read_only: c_int, max_len: c_int, placeholder: *const c_char);
    fn ccl_combo_select_text(w: P, start: c_int, len: c_int);
    fn ccl_progress_set(w: P, min: c_int, max: c_int, pos: c_int, marquee: c_int);

    fn ccl_msgbox(parent: P, title: *const c_char, text: *const c_char, icon: c_int, labels: *const *const c_char, n: c_int, default_index: c_int, escape_index: c_int) -> c_int;
    fn ccl_file_dialog(parent: P, mode: c_int, multi: c_int, title: *const c_char, dir: *const c_char, file: *const c_char, filters: *const c_char, filter_index: *mut c_int, overwrite_prompt: c_int, must_exist: c_int) -> *mut c_char;
    fn ccl_dir_dialog(parent: P, title: *const c_char, initial: *const c_char, places: *const c_char) -> *mut c_char;
    fn ccl_color_dialog(parent: P, initial: U32, out: *mut U32) -> c_int;

    fn ccl_clip_text() -> *mut c_char;
    fn ccl_clip_set_text(text: *const c_char);
    fn ccl_clip_formats() -> *mut c_char;
    fn ccl_clip_get(mime: *const c_char, len: *mut c_int) -> *mut u8;
    fn ccl_clip_set(mimes: *const *const c_char, data: *const *const u8, lens: *const c_int, n: c_int);
    fn ccl_clip_sequence() -> u64;

    fn ccl_tray_available() -> c_int;
    fn ccl_tray_new() -> P;
    fn ccl_tray_set(t: P, icon: *const u32, w: c_int, h: c_int, tooltip: *const c_char, visible: c_int);
    fn ccl_tray_message(t: P, title: *const c_char, text: *const c_char, icon: c_int, ms: c_int);
    fn ccl_tray_destroy(t: P);

    fn ccl_screen_count() -> c_int;
    fn ccl_screen_info(i: c_int, out: *mut c_int) -> c_int;
    fn ccl_dark_mode() -> c_int;
    fn ccl_accent_color() -> i64;
    fn ccl_palette_color(group: c_int, role: c_int) -> U32;
    fn ccl_set_palette(roles: *const c_int, rgb: *const U32, n: c_int);
    fn ccl_set_color_scheme(scheme: c_int);
    fn ccl_metric(which: c_int) -> c_int;
    fn ccl_cursor_pos(x: *mut c_int, y: *mut c_int);
    fn ccl_set_cursor_pos(x: c_int, y: c_int);
    fn ccl_keyboard_modifiers() -> c_int;
    fn ccl_mouse_buttons() -> c_int;
    fn ccl_override_cursor(shape: c_int);
    fn ccl_cursor_custom(shape: c_int, pixels: *const u32, w: c_int, h: c_int, hot_x: c_int, hot_y: c_int);
    fn ccl_app_set_icon(pixels: *const u32, w: c_int, h: c_int);
    fn ccl_app_set_name(name: *const c_char);
    fn ccl_open_url(url: *const c_char);
}

/// The ABI number this crate was written for (`CCL_QT_ABI`).
pub const ABI: i32 = 2;

static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// The shim, loaded on first use.
pub fn try_api() -> Result<&'static Api, &'static str> {
    API.get_or_init(|| {
        let lib = super::runtime::load_shim()?;
        let api = Api::load(lib)?;
        // SAFETY: a plain function.
        let abi = unsafe { (api.ccl_qt_abi_version)() };
        if abi != ABI {
            return Err(format!(
                "the Qt shim has ABI {abi}, this program wants {ABI}: rebuild the shim"
            ));
        }
        Ok(api)
    })
    .as_ref()
    .map_err(String::as_str)
}

/// The shim; panics when it is not loaded (only called after [`try_api`] worked).
pub fn api() -> &'static Api {
    try_api().expect("the Qt shim is loaded")
}

/// A NUL-terminated copy of `s` (interior NULs removed).
pub fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Text from a C string (lossy), empty for null.
///
/// # Safety
/// `p` is null or a NUL-terminated string.
pub unsafe fn from_c(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { std::ffi::CStr::from_ptr(p) }
            .to_string_lossy()
            .into_owned()
    }
}

/// Text from a malloc'd C string, which is freed.
///
/// # Safety
/// `p` is null or a string the shim made.
pub unsafe fn take_c(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { from_c(p) };
    unsafe { (api().ccl_free)(p as P) };
    Some(s)
}
