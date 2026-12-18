//! GTK 3 bindings, declared by hand and loaded at run time: building needs
//! no GTK and no pkg-config, and a program finds the libraries where they
//! are (the system's on Linux, a runtime folder beside it or Final Forge's
//! on Windows; see `runtime`).  Only what the widgetset uses is here.

#![allow(
    non_camel_case_types,
    non_snake_case,
    dead_code,
    clippy::too_many_arguments
)]

use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
use std::sync::OnceLock;

/// Any GObject, GTK widget, GDK window, cairo context, ...
pub type P = *mut c_void;
pub type gboolean = c_int;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GdkRectangle {
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GdkRGBA {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

/// `GtkTextIter`: opaque, on the stack (80 bytes in GTK 3; room to spare).
#[repr(C, align(8))]
pub struct GtkTextIter(pub [u8; 128]);

impl Default for GtkTextIter {
    fn default() -> Self {
        GtkTextIter([0; 128])
    }
}

/// `GList` / `GSList` nodes (`prev` is GList's only).
#[repr(C)]
pub struct GList {
    pub data: P,
    pub next: *mut GList,
    pub prev: *mut GList,
}

// GTK and GDK enumerations and flags.
pub const GTK_WINDOW_TOPLEVEL: c_int = 0;
pub const GTK_WINDOW_POPUP: c_int = 1;
pub const GTK_ORIENTATION_HORIZONTAL: c_int = 0;
pub const GTK_ORIENTATION_VERTICAL: c_int = 1;
pub const GTK_POLICY_ALWAYS: c_int = 0;
pub const GTK_POLICY_AUTOMATIC: c_int = 1;
pub const GTK_POLICY_NEVER: c_int = 2;
pub const GTK_POLICY_EXTERNAL: c_int = 3;
pub const GTK_SHADOW_NONE: c_int = 0;

/// `GdkEventButton` (the fields a synthetic trigger event for a popup menu needs).
#[repr(C)]
pub struct GdkEventButtonRaw {
    pub type_: c_int,
    pub window: P,
    pub send_event: i8,
    pub time: u32,
    pub x: f64,
    pub y: f64,
    pub axes: *mut f64,
    pub state: c_uint,
    pub button: c_uint,
    pub device: P,
    pub x_root: f64,
    pub y_root: f64,
}

/// `GtkTargetEntry`: a kind of data a drag destination takes.
#[repr(C)]
pub struct GtkTargetEntry {
    pub target: *const c_char,
    pub flags: c_uint,
    pub info: c_uint,
}

/// `GTK_DEST_DEFAULT_ALL` (motion, highlight and drop handled by GTK).
pub const GTK_DEST_DEFAULT_ALL: c_int = 7;
/// `GDK_ACTION_COPY | GDK_ACTION_LINK`: a drop never asks the source to
/// delete what it hands over (`GDK_ACTION_MOVE` would).
pub const GDK_ACTION_COPY_LINK: c_int = 2 | 4;

/// `GDK_GRAVITY_NORTH_WEST`.
pub const GDK_GRAVITY_NORTH_WEST: c_int = 1;
/// `GDK_GRAVITY_SOUTH_WEST`.
pub const GDK_GRAVITY_SOUTH_WEST: c_int = 7;
/// `GDK_ANCHOR_FLIP_X | GDK_ANCHOR_SLIDE_X | GDK_ANCHOR_RESIZE_Y`: a drop-down may move
/// sideways to stay on the screen, but not up over what it drops from; it is made shorter.
pub const GDK_ANCHOR_DROP_DOWN: c_int = 1 | 4 | 32;
pub const GTK_SHADOW_IN: c_int = 1;
pub const GTK_SELECTION_SINGLE: c_int = 1;
pub const GTK_SELECTION_MULTIPLE: c_int = 3;
pub const GTK_WRAP_NONE: c_int = 0;
pub const GTK_WRAP_WORD_CHAR: c_int = 3;
pub const GTK_DIALOG_MODAL: c_int = 1;
pub const GTK_DIALOG_DESTROY_WITH_PARENT: c_int = 2;
pub const GTK_MESSAGE_INFO: c_int = 0;
pub const GTK_MESSAGE_WARNING: c_int = 1;
pub const GTK_MESSAGE_QUESTION: c_int = 2;
pub const GTK_MESSAGE_ERROR: c_int = 3;
pub const GTK_MESSAGE_OTHER: c_int = 4;
pub const GTK_BUTTONS_NONE: c_int = 0;
pub const GTK_RESPONSE_ACCEPT: c_int = -3;
pub const GTK_RESPONSE_DELETE_EVENT: c_int = -4;
pub const GTK_RESPONSE_OK: c_int = -5;
pub const GTK_RESPONSE_CANCEL: c_int = -6;
pub const GTK_FILE_CHOOSER_ACTION_OPEN: c_int = 0;
pub const GTK_FILE_CHOOSER_ACTION_SAVE: c_int = 1;
pub const GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER: c_int = 2;
pub const GTK_STYLE_PROVIDER_PRIORITY_APPLICATION: c_uint = 600;
pub const GTK_WIN_POS_CENTER: c_int = 1;
pub const GDK_WINDOW_TYPE_HINT_TOOLTIP: c_int = 10;

pub const GDK_SHIFT_MASK: c_uint = 1;
pub const GDK_CONTROL_MASK: c_uint = 1 << 2;
pub const GDK_MOD1_MASK: c_uint = 1 << 3;
pub const GDK_BUTTON1_MASK: c_uint = 1 << 8;
pub const GDK_BUTTON2_MASK: c_uint = 1 << 9;
pub const GDK_BUTTON3_MASK: c_uint = 1 << 10;
pub const GDK_SUPER_MASK: c_uint = 1 << 26;

pub const GDK_POINTER_MOTION_MASK: c_int = 1 << 2;
pub const GDK_BUTTON_PRESS_MASK: c_int = 1 << 8;
pub const GDK_BUTTON_RELEASE_MASK: c_int = 1 << 9;
pub const GDK_KEY_PRESS_MASK: c_int = 1 << 10;
pub const GDK_KEY_RELEASE_MASK: c_int = 1 << 11;
pub const GDK_ENTER_NOTIFY_MASK: c_int = 1 << 12;
pub const GDK_LEAVE_NOTIFY_MASK: c_int = 1 << 13;
pub const GDK_FOCUS_CHANGE_MASK: c_int = 1 << 14;
pub const GDK_STRUCTURE_MASK: c_int = 1 << 15;
pub const GDK_SCROLL_MASK: c_int = 1 << 21;
pub const GDK_SMOOTH_SCROLL_MASK: c_int = 1 << 23;

pub const GDK_BUTTON_PRESS: c_int = 4;
pub const GDK_2BUTTON_PRESS: c_int = 5;
pub const GDK_3BUTTON_PRESS: c_int = 6;
pub const GDK_SCROLL_UP: c_int = 0;
pub const GDK_SCROLL_DOWN: c_int = 1;
pub const GDK_SCROLL_SMOOTH: c_int = 4;
pub const GDK_WINDOW_STATE_ICONIFIED: c_int = 1 << 1;
pub const GDK_WINDOW_STATE_MAXIMIZED: c_int = 1 << 2;
pub const GDK_WINDOW_STATE_FULLSCREEN: c_int = 1 << 4;
pub const GDK_COLORSPACE_RGB: c_int = 0;

pub const CAIRO_FORMAT_ARGB32: c_int = 0;
pub const CAIRO_FILL_RULE_WINDING: c_int = 0;
pub const CAIRO_FILL_RULE_EVEN_ODD: c_int = 1;
pub const CAIRO_ANTIALIAS_DEFAULT: c_int = 0;
pub const CAIRO_ANTIALIAS_NONE: c_int = 1;
pub const CAIRO_FILTER_NEAREST: c_int = 3;
pub const CAIRO_FILTER_BILINEAR: c_int = 4;
pub const CAIRO_FILTER_GOOD: c_int = 1;
pub const PANGO_SCALE: c_int = 1024;
pub const PANGO_WEIGHT_BOLD: c_int = 700;
pub const PANGO_STYLE_ITALIC: c_int = 2;
pub const PANGO_UNDERLINE_SINGLE: c_int = 1;

/// `GtkWidget*` callbacks connected with `g_signal_connect_data`.
pub type GCallback = *const c_void;

/// A GObject type id (`gsize`).
pub type GType = usize;

/// `GTypeQuery`: what `g_type_query` tells of a type.
#[repr(C)]
#[derive(Debug)]
pub struct GTypeQuery {
    pub type_: GType,
    pub type_name: *const c_char,
    pub class_size: c_uint,
    pub instance_size: c_uint,
}

/// Byte offsets of `GtkWidgetClass`'s `get_preferred_height` and `get_preferred_width` (GTK 3's frozen ABI):
/// the class starts with `GObjectClass` (17 pointer-sized fields) and `guint activate_signal` (padded to a
/// pointer), then its methods, `get_preferred_height` the 21st and `get_preferred_width` the 23rd.
pub const WIDGET_CLASS_GET_PREFERRED_HEIGHT: usize = 38 * std::mem::size_of::<usize>();
pub const WIDGET_CLASS_GET_PREFERRED_WIDTH: usize = 40 * std::mem::size_of::<usize>();

macro_rules! api {
    ($( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?; )*) => {
        /// The functions, looked up in the loaded libraries.
        pub struct Api {
            $( pub $name: unsafe extern "C" fn($($ty),*) $(-> $ret)?, )*
            /// `gtk_message_dialog_new(parent, flags, type, buttons, format, ...)`.
            pub gtk_message_dialog_new: unsafe extern "C" fn(P, c_int, c_int, c_int, *const c_char, ...) -> P,
            _libs: Vec<libloading::Library>,
        }
        impl Api {
            fn load(libs: Vec<libloading::Library>) -> Result<Api, String> {
                // SAFETY: each symbol is declared with its C signature.
                unsafe {
                    Ok(Api {
                        $( $name: find(&libs, concat!(stringify!($name), "\0"))?, )*
                        gtk_message_dialog_new: find(&libs, "gtk_message_dialog_new\0")?,
                        _libs: libs,
                    })
                }
            }
        }
    };
}

/// `name` from the first of `libs` that has it.
unsafe fn find<T: Copy>(libs: &[libloading::Library], name: &str) -> Result<T, String> {
    for lib in libs {
        if let Ok(s) = unsafe { lib.get::<T>(name.as_bytes()) } {
            return Ok(*s);
        }
    }
    Err(format!(
        "{} not found in the GTK libraries",
        name.trim_end_matches('\0')
    ))
}

api! {
    // GLib and GObject
    fn g_free(p: P);
    fn g_list_free(l: *mut GList);
    fn g_slist_free(l: *mut GList);
    fn g_object_set_data(o: P, key: *const c_char, value: P);
    fn g_object_get_data(o: P, key: *const c_char) -> P;
    fn g_object_ref(o: P) -> P;
    fn g_object_unref(o: P);
    fn g_object_ref_sink(o: P) -> P;
    fn g_signal_connect_data(instance: P, signal: *const c_char, handler: GCallback, data: P, destroy: P, flags: c_int) -> c_ulong;
    fn g_timeout_add(ms: c_uint, f: GCallback, data: P) -> c_uint;
    fn g_source_remove(id: c_uint) -> gboolean;
    fn g_main_context_wakeup(ctx: P);
    fn g_set_application_name(name: *const c_char);
    fn g_setenv(name: *const c_char, value: *const c_char, overwrite: gboolean) -> gboolean;
    // The main loop
    fn gtk_init_check(argc: *mut c_int, argv: *mut *mut *mut c_char) -> gboolean;
    fn gtk_events_pending() -> gboolean;
    fn gtk_main_iteration_do(blocking: gboolean) -> gboolean;
    fn gtk_get_minor_version() -> c_uint;
    // Windows
    fn gtk_window_new(kind: c_int) -> P;
    fn gtk_window_set_title(w: P, title: *const c_char);
    fn gtk_window_resize(w: P, width: c_int, height: c_int);
    fn gtk_window_set_default_size(w: P, width: c_int, height: c_int);
    fn gtk_window_move(w: P, x: c_int, y: c_int);
    fn gtk_window_get_position(w: P, x: *mut c_int, y: *mut c_int);
    fn gtk_window_get_size(w: P, width: *mut c_int, height: *mut c_int);
    fn gtk_window_set_resizable(w: P, on: gboolean);
    fn gtk_window_set_decorated(w: P, on: gboolean);
    fn gtk_window_set_modal(w: P, on: gboolean);
    fn gtk_window_set_transient_for(w: P, parent: P);
    fn gtk_window_maximize(w: P);
    fn gtk_window_unmaximize(w: P);
    fn gtk_window_iconify(w: P);
    fn gtk_window_deiconify(w: P);
    fn gtk_window_fullscreen(w: P);
    fn gtk_window_unfullscreen(w: P);
    fn gtk_window_present(w: P);
    fn gtk_window_set_keep_above(w: P, on: gboolean);
    fn gtk_window_set_type_hint(w: P, hint: c_int);
    fn gtk_window_set_skip_taskbar_hint(w: P, on: gboolean);
    fn gtk_window_set_icon(w: P, pixbuf: P);
    fn gtk_window_set_position(w: P, pos: c_int);
    fn gtk_window_set_accept_focus(w: P, on: gboolean);
    fn gtk_window_set_default_icon(pixbuf: P);
    // Input methods (dead keys, compose, IBus/Fcitx) for the controls CCL paints itself
    fn gtk_im_multicontext_new() -> P;
    fn gtk_im_context_set_client_window(ctx: P, window: P);
    fn gtk_im_context_filter_keypress(ctx: P, event: P) -> gboolean;
    fn gtk_im_context_focus_in(ctx: P);
    fn gtk_im_context_focus_out(ctx: P);
    fn gtk_im_context_reset(ctx: P);
    fn gtk_im_context_set_use_preedit(ctx: P, use_preedit: gboolean);
    fn gtk_im_context_set_cursor_location(ctx: P, area: *const GdkRectangle);
    // Containers
    fn gtk_box_new(orientation: c_int, spacing: c_int) -> P;
    fn gtk_box_pack_start(b: P, child: P, expand: gboolean, fill: gboolean, padding: c_uint);
    fn gtk_box_reorder_child(b: P, child: P, position: c_int);
    fn gtk_drawing_area_new() -> P;
    fn gtk_container_add(c: P, child: P);
    fn gtk_container_remove(c: P, child: P);
    fn gtk_container_get_children(c: P) -> *mut GList;
    fn gtk_fixed_new() -> P;
    fn gtk_fixed_get_type() -> GType;
    fn g_type_query(t: GType, query: *mut GTypeQuery);
    fn g_type_register_static_simple(parent: GType, name: *const c_char, class_size: c_uint, class_init: GCallback, instance_size: c_uint, instance_init: GCallback, flags: c_int) -> GType;
    fn g_object_new_with_properties(t: GType, n: c_uint, names: P, values: P) -> P;
    fn gtk_fixed_put(f: P, child: P, x: c_int, y: c_int);
    fn gtk_fixed_move(f: P, child: P, x: c_int, y: c_int);
    fn gtk_scrolled_window_new(h: P, v: P) -> P;
    fn gtk_scrolled_window_set_policy(s: P, h: c_int, v: c_int);
    fn gtk_scrolled_window_set_shadow_type(s: P, t: c_int);
    fn gtk_bin_get_child(b: P) -> P;
    fn gtk_viewport_set_shadow_type(v: P, t: c_int);
    // Widgets
    fn gtk_widget_show(w: P);
    fn gtk_widget_show_all(w: P);
    fn gtk_widget_hide(w: P);
    fn gtk_widget_destroy(w: P);
    fn gtk_widget_set_size_request(w: P, width: c_int, height: c_int);
    fn gtk_widget_override_font(w: P, desc: P);
    fn gtk_widget_set_sensitive(w: P, on: gboolean);
    fn gtk_widget_set_direction(w: P, dir: c_int);
    fn gtk_widget_grab_focus(w: P);
    fn gtk_widget_set_can_focus(w: P, on: gboolean);
    fn gtk_widget_has_focus(w: P) -> gboolean;
    fn gtk_widget_queue_draw(w: P);
    fn gtk_widget_add_events(w: P, events: c_int);
    // Files dropped from the desktop (`text/uri-list`)
    fn gtk_drag_dest_set(w: P, flags: c_int, targets: *const GtkTargetEntry, n_targets: c_int, actions: c_int);
    fn gtk_drag_dest_unset(w: P);
    fn gtk_drag_dest_get_target_list(w: P) -> P;
    fn gtk_selection_data_get_uris(data: P) -> *mut *mut c_char;
    fn gtk_selection_data_get_length(data: P) -> c_int;
    fn gtk_selection_data_get_data(data: P) -> *const u8;
    fn g_strfreev(v: *mut *mut c_char);
    fn gtk_widget_translate_coordinates(src: P, dest: P, sx: c_int, sy: c_int, dx: *mut c_int, dy: *mut c_int) -> gboolean;
    fn gtk_widget_get_window(w: P) -> P;
    fn gtk_widget_get_toplevel(w: P) -> P;
    fn gtk_widget_get_parent(w: P) -> P;
    fn gtk_widget_set_has_window(w: P, on: gboolean);
    fn gtk_widget_set_app_paintable(w: P, on: gboolean);
    fn gtk_widget_set_tooltip_text(w: P, text: *const c_char);
    fn gtk_widget_get_style_context(w: P) -> P;
    fn gtk_widget_set_name(w: P, name: *const c_char);
    fn gtk_widget_get_preferred_height(w: P, min: *mut c_int, natural: *mut c_int);
    fn gtk_widget_get_allocated_width(w: P) -> c_int;
    fn gtk_widget_get_allocated_height(w: P) -> c_int;
    fn gtk_widget_set_visual(w: P, visual: P);
    fn gtk_widget_get_realized(w: P) -> gboolean;
    fn gtk_widget_realize(w: P);
    fn gtk_widget_get_visible(w: P) -> gboolean;
    fn gtk_style_context_add_class(ctx: P, name: *const c_char);
    fn gtk_css_provider_new() -> P;
    fn gtk_css_provider_load_from_data(p: P, data: *const c_char, len: isize, error: *mut P) -> gboolean;
    fn gtk_style_context_add_provider_for_screen(screen: P, provider: P, priority: c_uint);
    // Buttons
    fn gtk_button_new() -> P;
    fn gtk_button_set_label(b: P, text: *const c_char);
    fn gtk_button_set_use_underline(b: P, on: gboolean);
    fn gtk_check_button_new() -> P;
    fn gtk_radio_button_new(group: P) -> P;
    fn gtk_radio_button_new_from_widget(member: P) -> P;
    fn gtk_toggle_button_set_active(b: P, on: gboolean);
    fn gtk_toggle_button_get_active(b: P) -> gboolean;
    fn gtk_toggle_button_set_inconsistent(b: P, on: gboolean);
    // Text
    fn gtk_label_new(text: *const c_char) -> P;
    fn gtk_label_set_xalign(l: P, x: f32);
    fn gtk_entry_new() -> P;
    fn gtk_entry_set_text(e: P, text: *const c_char);
    fn gtk_entry_get_text(e: P) -> *const c_char;
    fn gtk_entry_set_visibility(e: P, on: gboolean);
    fn gtk_entry_set_invisible_char(e: P, ch: u32);
    fn gtk_entry_set_max_length(e: P, n: c_int);
    fn gtk_entry_set_width_chars(e: P, n: c_int);
    fn gtk_entry_set_placeholder_text(e: P, text: *const c_char);
    fn gtk_editable_set_editable(e: P, on: gboolean);
    fn gtk_text_view_new() -> P;
    fn gtk_text_view_get_buffer(v: P) -> P;
    fn gtk_text_view_set_wrap_mode(v: P, mode: c_int);
    fn gtk_text_view_set_editable(v: P, on: gboolean);
    fn gtk_text_buffer_set_text(b: P, text: *const c_char, len: c_int);
    fn gtk_text_buffer_get_start_iter(b: P, it: *mut GtkTextIter);
    fn gtk_text_buffer_get_end_iter(b: P, it: *mut GtkTextIter);
    fn gtk_text_buffer_get_text(b: P, start: *const GtkTextIter, end: *const GtkTextIter, hidden: gboolean) -> *mut c_char;
    // Lists
    fn gtk_overlay_new() -> P;
    fn gtk_overlay_add_overlay(overlay: P, child: P);
    fn gtk_overlay_set_overlay_pass_through(overlay: P, child: P, pass_through: gboolean);
    fn gtk_widget_set_opacity(widget: P, opacity: f64);
    fn gtk_list_box_get_type() -> GType;
    fn gtk_list_box_accessible_get_type() -> GType;
    fn gtk_widget_class_set_accessible_type(class: P, accessible: GType);
    fn gtk_list_box_row_new() -> P;
    fn gtk_list_box_new() -> P;
    fn gtk_list_box_insert(l: P, child: P, at: c_int);
    fn gtk_list_box_get_row_at_index(l: P, i: c_int) -> P;
    fn gtk_list_box_select_row(l: P, row: P);
    fn gtk_list_box_unselect_row(l: P, row: P);
    fn gtk_list_box_unselect_all(l: P);
    fn gtk_list_box_set_selection_mode(l: P, mode: c_int);
    fn gtk_list_box_get_selected_rows(l: P) -> *mut GList;
    fn gtk_list_box_set_activate_on_single_click(l: P, on: gboolean);
    fn gtk_list_box_row_get_index(r: P) -> c_int;
    fn gtk_list_box_row_is_selected(r: P) -> gboolean;
    fn gtk_combo_box_text_new() -> P;
    fn gtk_combo_box_text_new_with_entry() -> P;
    fn gtk_combo_box_text_append_text(c: P, text: *const c_char);
    fn gtk_combo_box_text_remove_all(c: P);
    fn gtk_combo_box_set_active(c: P, i: c_int);
    fn gtk_combo_box_get_active(c: P) -> c_int;
    fn gtk_combo_box_get_has_entry(c: P) -> gboolean;
    fn gtk_combo_box_popup(c: P);
    fn gtk_combo_box_popdown(c: P);
    fn gtk_progress_bar_new() -> P;
    fn gtk_progress_bar_set_fraction(p: P, f: f64);
    fn gtk_progress_bar_set_inverted(p: P, on: gboolean);
    fn gtk_orientable_set_orientation(o: P, orientation: c_int);
    // Menus
    fn gtk_menu_bar_new() -> P;
    fn gtk_menu_new() -> P;
    fn gtk_menu_item_new_with_mnemonic(label: *const c_char) -> P;
    fn gtk_check_menu_item_new_with_mnemonic(label: *const c_char) -> P;
    // Deprecated in GTK 3 but there: the plain way to show a picture beside a caption.
    fn gtk_image_menu_item_new_with_mnemonic(label: *const c_char) -> P;
    fn gtk_image_menu_item_set_image(m: P, image: P);
    fn gtk_image_menu_item_set_always_show_image(m: P, on: gboolean);
    fn gtk_image_new_from_pixbuf(pixbuf: P) -> P;
    fn gtk_check_menu_item_set_active(m: P, on: gboolean);
    fn gtk_check_menu_item_set_draw_as_radio(m: P, on: gboolean);
    fn gtk_separator_menu_item_new() -> P;
    fn gtk_menu_item_set_submenu(m: P, sub: P);
    fn gtk_menu_shell_append(s: P, child: P);
    fn gtk_accel_label_set_accel(l: P, key: c_uint, mods: c_uint);
    fn gtk_menu_popup_at_pointer(m: P, event: P);
    fn gtk_menu_popup_at_rect(m: P, rect_window: P, rect: *const GdkRectangle, rect_anchor: c_int, menu_anchor: c_int, event: P);
    fn gtk_menu_popdown(m: P);
    fn gtk_widget_get_mapped(w: P) -> gboolean;
    fn gdk_screen_get_root_window(s: P) -> P;
    // Dialogs
    fn gtk_dialog_add_button(d: P, text: *const c_char, response: c_int) -> P;
    fn gtk_dialog_set_default_response(d: P, response: c_int);
    fn gtk_dialog_run(d: P) -> c_int;
    fn gtk_file_chooser_native_new(title: *const c_char, parent: P, action: c_int, accept: *const c_char, cancel: *const c_char) -> P;
    fn gtk_native_dialog_run(d: P) -> c_int;
    fn gtk_file_chooser_set_select_multiple(c: P, on: gboolean);
    fn gtk_file_chooser_set_do_overwrite_confirmation(c: P, on: gboolean);
    fn gtk_file_chooser_set_current_folder(c: P, dir: *const c_char) -> gboolean;
    fn gtk_file_chooser_add_shortcut_folder(c: P, folder: *const c_char, error: *mut P) -> gboolean;
    fn gtk_file_chooser_set_current_name(c: P, name: *const c_char);
    fn gtk_file_chooser_set_filename(c: P, name: *const c_char) -> gboolean;
    fn gtk_file_chooser_get_filename(c: P) -> *mut c_char;
    fn gtk_file_chooser_get_filenames(c: P) -> *mut GList;
    fn gtk_file_chooser_add_filter(c: P, f: P);
    fn gtk_file_chooser_set_filter(c: P, f: P);
    fn gtk_file_filter_new() -> P;
    fn gtk_file_filter_set_name(f: P, name: *const c_char);
    fn gtk_file_filter_add_pattern(f: P, pattern: *const c_char);
    fn gtk_color_chooser_dialog_new(title: *const c_char, parent: P) -> P;
    fn gtk_color_chooser_set_rgba(c: P, color: *const GdkRGBA);
    fn gtk_color_chooser_get_rgba(c: P, color: *mut GdkRGBA);
    fn gtk_color_chooser_set_use_alpha(c: P, on: gboolean);
    // The clipboard
    fn gdk_atom_intern(name: *const c_char, only_if_exists: gboolean) -> P;
    fn gtk_clipboard_get(selection: P) -> P;
    fn gtk_clipboard_wait_for_text(c: P) -> *mut c_char;
    fn gtk_clipboard_set_text(c: P, text: *const c_char, len: c_int);
    fn gtk_clipboard_store(c: P);
    fn gtk_clipboard_set_with_data(c: P, targets: *const GtkTargetEntry, n: c_uint, get: unsafe extern "C" fn(P, P, c_uint, P), clear: unsafe extern "C" fn(P, P), data: P) -> gboolean;
    fn gtk_clipboard_wait_for_contents(c: P, target: P) -> P;
    fn gtk_clipboard_wait_for_targets(c: P, targets: *mut *mut P, n: *mut c_int) -> gboolean;
    fn gtk_selection_data_free(d: P);
    fn gtk_selection_data_set(d: P, ty: P, format: c_int, data: *const u8, len: c_int);
    fn gtk_selection_data_get_target(d: P) -> P;
    fn gdk_atom_name(atom: P) -> *mut c_char;
    // Tray icons
    fn gtk_status_icon_new() -> P;
    fn gtk_status_icon_set_from_pixbuf(s: P, pixbuf: P);
    fn gtk_status_icon_set_from_icon_name(s: P, name: *const c_char);
    fn gtk_status_icon_set_tooltip_text(s: P, text: *const c_char);
    fn gtk_status_icon_set_visible(s: P, on: gboolean);
    // GDK
    fn gdk_event_new(kind: c_int) -> P;
    fn gdk_event_free(e: P);
    fn gdk_event_set_device(e: P, d: P);
    fn gdk_event_get_coords(e: P, x: *mut f64, y: *mut f64) -> gboolean;
    fn gdk_event_get_root_coords(e: P, x: *mut f64, y: *mut f64) -> gboolean;
    fn gdk_event_get_button(e: P, button: *mut c_uint) -> gboolean;
    fn gdk_event_get_state(e: P, state: *mut c_uint) -> gboolean;
    fn gdk_event_get_keyval(e: P, keyval: *mut c_uint) -> gboolean;
    fn gdk_event_get_event_type(e: P) -> c_int;
    fn gdk_event_get_window(e: P) -> P;
    fn gdk_event_get_scroll_direction(e: P, dir: *mut c_int) -> gboolean;
    fn gdk_event_get_scroll_deltas(e: P, dx: *mut f64, dy: *mut f64) -> gboolean;
    fn gdk_keyval_to_unicode(keyval: c_uint) -> u32;
    fn gdk_window_get_origin(w: P, x: *mut c_int, y: *mut c_int) -> c_int;
    fn gdk_window_set_cursor(w: P, cursor: P);
    fn gdk_window_raise(w: P);
    fn gdk_window_get_state(w: P) -> c_int;
    fn gdk_window_input_shape_combine_region(w: P, region: P, dx: c_int, dy: c_int);
    fn gdk_cursor_new_from_name(display: P, name: *const c_char) -> P;
    fn gdk_set_allowed_backends(backends: *const c_char);
    fn gdk_display_get_default() -> P;
    fn gdk_display_get_n_monitors(d: P) -> c_int;
    fn gdk_display_get_monitor(d: P, i: c_int) -> P;
    fn gdk_monitor_get_workarea(m: P, r: *mut GdkRectangle);
    fn gdk_monitor_get_geometry(m: P, r: *mut GdkRectangle);
    fn gdk_monitor_is_primary(m: P) -> gboolean;
    fn gdk_display_get_default_seat(d: P) -> P;
    fn gdk_seat_get_pointer(s: P) -> P;
    fn gdk_device_get_position(d: P, screen: *mut P, x: *mut c_int, y: *mut c_int);
    fn gdk_screen_get_default() -> P;
    fn gdk_screen_get_rgba_visual(s: P) -> P;
    fn gdk_pixbuf_new(colorspace: c_int, alpha: gboolean, bits: c_int, width: c_int, height: c_int) -> P;
    fn gdk_pixbuf_get_pixels(p: P) -> *mut u8;
    fn gdk_pixbuf_get_rowstride(p: P) -> c_int;
    // cairo
    fn cairo_set_source_rgb(cr: P, r: f64, g: f64, b: f64);
    fn cairo_set_source_rgba(cr: P, r: f64, g: f64, b: f64, a: f64);
    fn cairo_rectangle(cr: P, x: f64, y: f64, w: f64, h: f64);
    fn cairo_fill(cr: P);
    fn cairo_stroke(cr: P);
    fn cairo_move_to(cr: P, x: f64, y: f64);
    fn cairo_line_to(cr: P, x: f64, y: f64);
    fn cairo_set_line_width(cr: P, w: f64);
    fn cairo_set_dash(cr: P, dashes: *const f64, n: c_int, offset: f64);
    fn cairo_save(cr: P);
    fn cairo_restore(cr: P);
    fn cairo_clip(cr: P);
    fn cairo_paint(cr: P);
    fn cairo_set_antialias(cr: P, a: c_int);
    fn cairo_image_surface_create(format: c_int, w: c_int, h: c_int) -> P;
    fn cairo_image_surface_get_data(s: P) -> *mut u8;
    fn cairo_image_surface_get_stride(s: P) -> c_int;
    fn cairo_surface_flush(s: P);
    fn cairo_surface_status(s: P) -> c_int;
    fn cairo_surface_mark_dirty(s: P);
    fn cairo_surface_destroy(s: P);
    fn cairo_set_source_surface(cr: P, s: P, x: f64, y: f64);
    fn cairo_region_create() -> P;
    fn cairo_region_destroy(r: P);
    // cairo and gdk-pixbuf for the canvas: paths, transforms, images (package A).
    fn cairo_create(surface: P) -> P;
    fn cairo_destroy(cr: P);
    fn cairo_new_path(cr: P);
    fn cairo_close_path(cr: P);
    fn cairo_set_fill_rule(cr: P, rule: c_int);
    fn cairo_paint_with_alpha(cr: P, alpha: f64);
    fn cairo_translate(cr: P, x: f64, y: f64);
    fn cairo_scale(cr: P, x: f64, y: f64);
    fn cairo_rotate(cr: P, angle: f64);
    fn cairo_get_source(cr: P) -> P;
    fn cairo_pattern_set_filter(p: P, filter: c_int);
    fn pango_layout_get_baseline(l: P) -> c_int;
    fn gdk_pixbuf_loader_new() -> P;
    fn gdk_pixbuf_loader_write(l: P, buf: *const u8, len: usize, error: *mut P) -> gboolean;
    fn gdk_pixbuf_loader_close(l: P, error: *mut P) -> gboolean;
    fn gdk_pixbuf_loader_get_pixbuf(l: P) -> P;
    fn gdk_pixbuf_get_width(p: P) -> c_int;
    fn gdk_pixbuf_get_height(p: P) -> c_int;
    fn gdk_pixbuf_get_n_channels(p: P) -> c_int;
    fn gdk_pixbuf_get_has_alpha(p: P) -> gboolean;
    fn g_error_free(e: P);
    fn gdk_keymap_get_for_display(display: P) -> P;
    fn gdk_keymap_get_modifier_state(keymap: P) -> c_uint;
    // Pango
    fn pango_cairo_create_layout(cr: P) -> P;
    fn pango_cairo_show_layout(cr: P, layout: P);
    fn pango_cairo_font_map_get_default() -> P;
    fn pango_font_map_list_families(map: P, families: *mut *mut P, n: *mut c_int);
    fn pango_font_family_get_name(f: P) -> *const c_char;
    fn pango_font_map_create_context(map: P) -> P;
    fn pango_cairo_context_set_resolution(ctx: P, dpi: f64);
    fn pango_layout_new(ctx: P) -> P;
    fn pango_layout_set_text(l: P, text: *const c_char, len: c_int);
    fn pango_layout_set_font_description(l: P, desc: P);
    fn pango_layout_set_attributes(l: P, attrs: P);
    fn pango_layout_get_pixel_size(l: P, w: *mut c_int, h: *mut c_int);
    fn pango_layout_get_context(l: P) -> P;
    fn pango_layout_context_changed(l: P);
    fn pango_font_description_new() -> P;
    fn pango_font_description_set_family(d: P, family: *const c_char);
    fn pango_font_description_set_size(d: P, size: c_int);
    fn pango_font_description_set_weight(d: P, weight: c_int);
    fn pango_font_description_set_style(d: P, style: c_int);
    fn pango_font_description_free(d: P);
    fn pango_attr_list_new() -> P;
    fn pango_attr_list_insert(l: P, attr: P);
    fn pango_attr_list_unref(l: P);
    fn pango_attr_underline_new(u: c_int) -> P;
    fn pango_attr_strikethrough_new(on: gboolean) -> P;
    fn pango_attr_font_features_new(features: *const c_char) -> P;
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// The GTK functions, loaded the first time (`Err`: why they could not be).
pub fn try_api() -> Result<&'static Api, &'static str> {
    API.get_or_init(|| super::runtime::load_libraries().and_then(Api::load))
        .as_ref()
        .map_err(|e| e.as_str())
}

/// The GTK functions (the widgetset only exists once they loaded).
pub fn api() -> &'static Api {
    try_api().expect("the GTK libraries are loaded before the GTK widgetset is made")
}

/// A C string for GTK (interior NULs dropped).
pub fn cstr(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// A string GTK returned (`NULL`: empty), not freed.
pub unsafe fn from_c(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { std::ffi::CStr::from_ptr(p) }
            .to_string_lossy()
            .into_owned()
    }
}

/// A string GTK returned that the caller owns: copied and freed.
pub unsafe fn take_c(p: *mut c_char) -> String {
    let s = unsafe { from_c(p) };
    if !p.is_null() {
        unsafe { (api().g_free)(p as P) };
    }
    s
}

/// The data pointers of a `GList` / `GSList`.
pub unsafe fn list_items(mut l: *mut GList) -> Vec<P> {
    let mut out = Vec::new();
    while !l.is_null() {
        out.push(unsafe { (*l).data });
        l = unsafe { (*l).next };
    }
    out
}

/// Connects `signal` of `instance` to the C function `f`.
pub unsafe fn connect(instance: P, signal: &str, f: GCallback) {
    let s = cstr(signal);
    unsafe {
        (api().g_signal_connect_data)(
            instance,
            s.as_ptr(),
            f,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
}
