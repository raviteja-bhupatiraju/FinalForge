/*
 * ccl_qt.h - the contract between CCL's Qt widgetset (Rust, src/widgetsets/qt)
 * and the Qt 6 Widgets shim (ccl_qt.cpp, built into libccl_qtshim).
 *
 * Rust never links Qt: it loads the shim at run time (libloading) and calls the
 * flat C functions below.  The shim is the only C++ in the backend.
 *
 * Rules
 *  - Every function is called on the thread that called ccl_qt_init (the GUI
 *    thread), except ccl_qt_wake, which any thread may call.
 *  - CclObj is an opaque pointer to a QWidget / QMenu / QAction / QPainter /
 *    QSystemTrayIcon.  The shim never hands out ownership: objects made by
 *    ccl_*_new are destroyed by ccl_*_destroy (children go with their parent;
 *    the shim reports that with CCL_EV_DESTROYED).
 *  - Colors are 0xRRGGBB.  Coordinates are Qt's device independent ("logical")
 *    pixels, which are CCL's: Qt does the HiDPI scaling itself.
 *  - Strings are UTF-8.  Strings and arrays *returned* by the shim that are
 *    marked "malloc" are freed with ccl_free.
 *  - Qt key codes, keyboard modifier bits and mouse button bits are Qt's own
 *    values (Qt::Key, Qt::KeyboardModifier, Qt::MouseButton): they are stable
 *    across Qt 5 and 6 and across platforms, and Rust translates them
 *    (src/widgetsets/qt/keys.rs).
 *  - On macOS Qt swaps Ctrl and Cmd (Qt::ControlModifier is Cmd): CCL sees Cmd
 *    as Ctrl, which is what shortcuts want.
 *  - No Linux-only API is used, so the same source builds on Windows and macOS.
 *
 * Bump CCL_QT_ABI when anything below changes incompatibly; Rust refuses a shim
 * with another number.
 */
#ifndef CCL_QT_H
#define CCL_QT_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#if defined(_WIN32)
#define CCL_API __declspec(dllexport)
#else
#define CCL_API __attribute__((visibility("default")))
#endif

#define CCL_QT_ABI 2

typedef void *CclObj;

/* ------------------------------------------------------------------------- */
/* Events (shim -> Rust)                                                      */
/* ------------------------------------------------------------------------- */

enum CclEventKind {
    /* Pointer events arrive for the top-level form's client area, in its
     * coordinates, whatever widget the pointer is over (surfaces ignore them
     * and Qt bubbles them up to the client).  obj = the client, window = the
     * form's window.  a = button (Qt::MouseButton, 0 for a move), b = keyboard
     * modifiers, c,d = position, data = buttons held (Qt::MouseButtons). */
    CCL_EV_MOUSE_DOWN = 1,
    CCL_EV_MOUSE_UP = 2,
    CCL_EV_MOUSE_MOVE = 3,
    CCL_EV_MOUSE_DBL = 4,
    /* a = angle delta of a notch of 120 (positive: away from the user),
     * b = modifiers, c,d = position, data = buttons held. */
    CCL_EV_WHEEL = 5,
    /* The pointer left a client; c,d = where it is now (client coordinates). */
    CCL_EV_LEAVE = 6,
    /* Keys, seen first at the application (before the focus widget): obj = the
     * widget with the keyboard focus, window = its window.  a = Qt::Key,
     * b = modifiers (Qt::KeypadModifier tells keypad keys), c = auto-repeat,
     * text = what the key types.  Return 1 to consume the key. */
    CCL_EV_KEY_DOWN = 7,
    CCL_EV_KEY_UP = 8,
    /* obj = window.  The user asked to close it; the shim has ignored the
     * request (CCL decides). */
    CCL_EV_CLOSE = 9,
    /* obj = window.  a,b = position of the frame, c,d = size of the window
     * (the menu bar included). */
    CCL_EV_MOVE = 10,
    /* obj = window; a = 0 normal, 1 minimized, 2 maximized, 3 full screen. */
    CCL_EV_STATE = 11,
    /* obj = a widget that took the keyboard focus. */
    CCL_EV_FOCUS_IN = 12,
    /* obj = a window that became the active one. */
    CCL_EV_ACTIVATE = 13,
    /* A button was clicked: a = check state (0, 1 checked, 2 partly) for
     * check boxes, 1 for radio buttons. */
    CCL_EV_CLICK = 14,
    /* An edit, memo or editable combo's text changed (text). */
    CCL_EV_TEXT = 15,
    /* A list's current row or a combo's item changed: a = index (-1 none). */
    CCL_EV_SELECT = 16,
    /* The selected rows of a list changed (ask ccl_list_selected). */
    CCL_EV_SELECT_MULTI = 17,
    /* A list item was double clicked. */
    CCL_EV_LIST_DBL = 18,
    /* obj = action, data = the id given to ccl_menu_add_action. */
    CCL_EV_MENU = 19,
    /* obj = tray icon; a = 0 click, 1 double click, 2 context menu (c,d = the
     * pointer, global), 3 balloon clicked. */
    CCL_EV_TRAY = 20,
    /* Files dropped on a client: window, text = the paths, one per line,
     * c,d = position in the client. */
    CCL_EV_DROP_FILES = 21,
    /* a = 1 the application was activated, 0 deactivated. */
    CCL_EV_APP_ACTIVE = 22,
    /* The color scheme or the palette changed. */
    CCL_EV_THEME = 23,
    /* Text committed by an input method (IME) into the focused surface. */
    CCL_EV_TEXT_INPUT = 24,
    /* The selection or caret of an edit or memo changed. */
    CCL_EV_SELECTION = 25,
    /* A widget was destroyed (with its parent perhaps): forget the pointer. */
    CCL_EV_DESTROYED = 26,
    /* Asks whether native widget obj is being designed (its mouse goes to the
     * form designer instead of to the widget): return 1 for yes. */
    CCL_EV_QUERY_DESIGN = 27,
    /* The primary clipboard changed. */
    CCL_EV_CLIPBOARD = 28,
    /* The session is ending (QGuiApplication::commitDataRequest). */
    CCL_EV_END_SESSION = 29
};

typedef struct CclEvent {
    int kind;
    CclObj obj;
    CclObj window;
    int a, b, c, d;
    int64_t data;
    const char *text; /* valid during the call only */
} CclEvent;

/* The return value matters for CCL_EV_KEY_* and CCL_EV_QUERY_DESIGN only. */
typedef int (*ccl_event_cb)(void *user, const CclEvent *ev);

/* A surface (or popup) must paint itself on `painter` (valid during the call,
 * drawing in the widget's coordinates).  w,h = the widget's size;
 * cx,cy,cw,ch = the part that needs painting. */
typedef void (*ccl_paint_cb)(void *user, CclObj widget, CclObj painter, int w, int h, int cx, int cy, int cw, int ch);

/* ------------------------------------------------------------------------- */
/* Life cycle and the event loop                                              */
/* ------------------------------------------------------------------------- */

CCL_API int ccl_qt_abi_version(void);
/* Qt's version ("6.8.3"), into buf. */
CCL_API void ccl_qt_version(char *buf, int len);
/* Creates the QApplication.  0 = ok; else an error text in err.  Call once. */
CCL_API int ccl_qt_init(const char *app_name, char *err, int errlen);
CCL_API void ccl_qt_set_callbacks(ccl_event_cb ev, ccl_paint_cb paint, void *user);
/* Delivers the pending events without waiting. */
CCL_API void ccl_qt_process(void);
/* Blocks until an event arrives or timeout_ms passes (< 0: no limit), then
 * delivers what is pending. */
CCL_API void ccl_qt_wait(int timeout_ms);
CCL_API int ccl_qt_has_pending(void);
/* Any thread: ends ccl_qt_wait early. */
CCL_API void ccl_qt_wake(void);
/* Flushes the clipboard and closes every window. */
CCL_API void ccl_qt_shutdown(void);
CCL_API void ccl_free(void *p);
/* The Qt platform ("xcb", "wayland", "cocoa", "windows", "offscreen"...). */
CCL_API void ccl_qt_platform(char *buf, int len);

/* ------------------------------------------------------------------------- */
/* Fonts and text                                                             */
/* ------------------------------------------------------------------------- */

enum { CCL_FONT_BOLD = 1, CCL_FONT_ITALIC = 2, CCL_FONT_UNDERLINE = 4, CCL_FONT_STRIKEOUT = 8 };

/* A font (cached by the shim, never freed): family "" = the application's;
 * pixel_size <= 0 = the application's. */
CCL_API CclObj ccl_font_get(const char *family, int pixel_size, int flags);
CCL_API void ccl_font_extent(CclObj font, const char *text, int *w, int *h);
CCL_API void ccl_font_metrics(CclObj font, int *height, int *ascent, int *avg_char_width);
/* The application's default font: family into buf, size in pixels. */
CCL_API int ccl_default_font(char *buf, int len);
/* Installed families, one per line (malloc). */
CCL_API char *ccl_font_families(void);
/* `text` rendered as white-on-transparent coverage (8 bit, w*h, malloc),
 * rotated by angle tenths of a degree about its top-left corner, which is at
 * (ox, oy) in the mask. */
CCL_API uint8_t *ccl_text_mask(CclObj font, const char *text, int angle, int *w, int *h, int *ox, int *oy);
/* Decodes an image file (any format Qt reads) into w*h 0xAARRGGBB pixels
 * (malloc); NULL when unreadable. */
CCL_API uint32_t *ccl_decode_image(const uint8_t *bytes, int len, int *w, int *h);

/* ------------------------------------------------------------------------- */
/* Painting (all on the QPainter handed to the paint callback)                */
/* ------------------------------------------------------------------------- */

CCL_API void ccl_p_fill_rect(CclObj p, int x, int y, int w, int h, uint32_t rgb);
CCL_API void ccl_p_frame_rect(CclObj p, int x, int y, int w, int h, uint32_t rgb);
/* dash: 0 solid, 1 dash, 2 dot.  A pixel line like GDI's: the last pixel is left out. */
CCL_API void ccl_p_line(CclObj p, int x0, int y0, int x1, int y1, uint32_t rgb, int dash);
/* A dot of rgb at every multiple of (sx, sy) from (sx, sy) on, inside the area
 * (x,y,w,h in the control's coordinates); (ox, oy) is where those coordinates
 * start on the painter. */
CCL_API void ccl_p_dots(CclObj p, int x, int y, int w, int h, int sx, int sy, int ox, int oy, uint32_t rgb);
CCL_API void ccl_p_text(CclObj p, int x, int y, const char *text, CclObj font, uint32_t rgb, int angle);
/* Clip: a rectangle, none, or a list of rectangles (x,y,w,h each). */
CCL_API void ccl_p_clip_rect(CclObj p, int x, int y, int w, int h);
CCL_API void ccl_p_clip_none(CclObj p);
CCL_API void ccl_p_clip_rects(CclObj p, const int *rects, int n);
/* Contours of closed polygons: counts[i] points each, as x,y doubles in pts.
 * evenodd 0/1, aa 0/1. */
CCL_API void ccl_p_fill_path(CclObj p, const double *pts, const int *counts, int ncontours, uint32_t rgb, int evenodd, int aa);
/* pixels: w*h 0xAARRGGBB (not premultiplied).  filter 0 nearest, 1 bilinear,
 * 2 smooth.  opacity 0..255. */
CCL_API void ccl_p_image(CclObj p, int dx, int dy, int dw, int dh, const uint32_t *pixels, int w, int h, int sx, int sy, int sw, int sh, int opacity, int filter);
/* The painting device's pixel ratio (2.0 on a 200% screen). */
CCL_API double ccl_p_pixel_ratio(CclObj p);

/* ------------------------------------------------------------------------- */
/* Widgets                                                                    */
/* ------------------------------------------------------------------------- */

enum CclNativeKind {
    CCL_K_BUTTON = 1,
    CCL_K_CHECK = 2,
    CCL_K_RADIO = 3,
    CCL_K_EDIT = 4,
    CCL_K_MEMO = 5,
    CCL_K_LIST = 6,
    CCL_K_COMBO = 7,    /* flags: CCL_F_EDITABLE */
    CCL_K_PROGRESS = 8  /* flags: CCL_F_VERTICAL */
};
enum { CCL_F_EDITABLE = 1, CCL_F_VERTICAL = 2, CCL_F_MOUSE_TRANSPARENT = 4, CCL_F_ACCESSIBLE_LIST = 8 };

/* A top-level window (a QMainWindow) with a client surface in the middle. */
CCL_API CclObj ccl_window_new(void);
CCL_API CclObj ccl_window_client(CclObj win);
/* A widget CCL paints (paint callback); parent may be NULL only for windows. */
CCL_API CclObj ccl_surface_new(CclObj parent, int flags);
/* A native widget (CclNativeKind). */
CCL_API CclObj ccl_native_new(int kind, CclObj parent, int flags);
/* A frameless, input-transparent top-level that paints itself (hints, drag image). */
CCL_API CclObj ccl_popup_new(void);
CCL_API void ccl_widget_destroy(CclObj w);

CCL_API void ccl_widget_set_geometry(CclObj w, int x, int y, int cw, int ch);
CCL_API void ccl_widget_set_visible(CclObj w, int visible);
CCL_API void ccl_widget_set_enabled(CclObj w, int enabled);
CCL_API void ccl_widget_update(CclObj w);
CCL_API void ccl_widget_raise(CclObj w);
CCL_API void ccl_widget_set_font(CclObj w, CclObj font); /* NULL: the default */
CCL_API void ccl_widget_set_focus(CclObj w);
CCL_API void ccl_widget_set_text(CclObj w, const char *text); /* caption / title / edit text */
/* shape: Qt::CursorShape, 100.. custom (ccl_cursor_custom), -1 the parent's. */
CCL_API void ccl_widget_set_cursor(CclObj w, int shape);
CCL_API void ccl_widget_set_rtl(CclObj w, int rtl);
typedef struct {
    int key, selected, x, y, width, height;
    const char *name, *description;
} CclAccessibleListRow;
CCL_API int ccl_accessibility_active(void);
CCL_API void ccl_accessible_list_rows(CclObj w, const CclAccessibleListRow *rows, int count);
CCL_API void ccl_widget_set_accessible(CclObj w, const char *name, const char *description);
CCL_API void ccl_widget_set_tooltip(CclObj w, const char *text);
CCL_API uint64_t ccl_widget_win_id(CclObj w);
CCL_API void ccl_widget_to_global(CclObj w, int x, int y, int *gx, int *gy);
CCL_API void ccl_widget_size(CclObj w, int *cw, int *ch);
/* The editable combo's line edit (NULL otherwise): focus and keys arrive there. */
CCL_API CclObj ccl_combo_line_edit(CclObj combo);

/* Top-level windows */
CCL_API void ccl_window_set_flags(CclObj win, int resizable, int decorated, int on_top, int tool);
CCL_API void ccl_window_set_icon(CclObj win, const uint32_t *pixels, int w, int h);
CCL_API void ccl_window_show(CclObj win, int state); /* 0 normal 1 minimized 2 maximized 3 full screen */
CCL_API void ccl_window_hide(CclObj win);
CCL_API int ccl_window_state(CclObj win);
CCL_API void ccl_window_set_modal(CclObj win, CclObj owner, int modal);
CCL_API void ccl_window_get_frame(CclObj win, int *x, int *y, int *cw, int *ch);
/* Moves the frame to (x,y) (when move != 0) and sizes the window (menu bar included). */
CCL_API void ccl_window_set_frame(CclObj win, int move, int x, int y, int cw, int ch);
CCL_API void ccl_window_client_origin(CclObj win, int *gx, int *gy);
CCL_API int ccl_window_menubar_height(CclObj win);
CCL_API void ccl_window_to_front(CclObj win);
CCL_API void ccl_window_set_dark_title(CclObj win, int dark);

/* Menus.  A menu bar is made of menus; a popup is a menu of its own. */
CCL_API void ccl_menubar_clear(CclObj win);
CCL_API CclObj ccl_menubar_add_menu(CclObj win, const char *text, int enabled);
CCL_API CclObj ccl_menu_new(void);
CCL_API CclObj ccl_menu_add_submenu(CclObj menu, const char *text, int enabled);
enum { CCL_M_ENABLED = 1, CCL_M_CHECKABLE = 2, CCL_M_CHECKED = 4, CCL_M_RADIO = 8 };
/* shortcut: text shown in the accelerator column ("Ctrl+O"), "" for none; it
 * is only shown: CCL handles the key itself.  icon: w*h 0xAARRGGBB or NULL. */
CCL_API CclObj ccl_menu_add_action(CclObj menu, const char *text, const char *shortcut, int64_t id, int flags, const uint32_t *icon, int iw, int ih);
CCL_API void ccl_menu_add_separator(CclObj menu);
CCL_API void ccl_menu_set_font(CclObj menu, CclObj font);
/* Shows the menu at the global position and runs it; 1 and *id when an item was chosen. */
CCL_API int ccl_menu_exec(CclObj menu, int gx, int gy, int64_t *id);
CCL_API void ccl_menu_close_active(void);
CCL_API void ccl_menu_destroy(CclObj menu);

/* Native widget state */
CCL_API void ccl_check_set(CclObj w, int state); /* 0, 1, 2 (partly) */
CCL_API void ccl_radio_set(CclObj w, int checked);
/* align: 0 left, 1 center, 2 right.  password: a char or 0.  The text is only
 * set when it differs (the caret stays). */
CCL_API void ccl_edit_set(CclObj w, const char *text, int read_only, int max_len, uint32_t password, const char *placeholder, int align);
CCL_API void ccl_memo_set(CclObj w, const char *text, int read_only, int word_wrap, int hbar, int vbar, int align);
/* Scroll bar policy: 0 as needed, 1 always, 2 never. */
CCL_API void ccl_edit_get_selection(CclObj w, int *start, int *end);
CCL_API void ccl_edit_select(CclObj w, int anchor, int caret);
/* 0 cut, 1 copy, 2 paste, 3 delete, 4 select all, 5 undo, 6 redo.  1 = done. */
CCL_API int ccl_edit_command(CclObj w, int cmd);

CCL_API void ccl_list_clear(CclObj w);
CCL_API void ccl_list_append(CclObj w, const char *text);
CCL_API void ccl_list_set_multi(CclObj w, int multi);
CCL_API void ccl_list_set_current(CclObj w, int index);
CCL_API void ccl_list_set_selected(CclObj w, int index, int on);
CCL_API int ccl_list_is_selected(CclObj w, int index);
CCL_API int ccl_list_selected(CclObj w, int *out, int cap); /* the count; fills up to cap */

CCL_API void ccl_combo_clear(CclObj w);
CCL_API void ccl_combo_append(CclObj w, const char *text);
CCL_API void ccl_combo_set_current(CclObj w, int index);
CCL_API int ccl_combo_current(CclObj w);
CCL_API void ccl_combo_set_edit(CclObj w, const char *text, int read_only, int max_len, const char *placeholder);
CCL_API void ccl_combo_select_text(CclObj w, int start, int len);

CCL_API void ccl_progress_set(CclObj w, int min, int max, int pos, int marquee);

/* ------------------------------------------------------------------------- */
/* Dialogs, clipboard, tray, screens, system                                  */
/* ------------------------------------------------------------------------- */

/* icon: 0 information 1 warning 2 error 3 question 4 none.  Returns the index
 * of the button pressed, or the escape button's index when closed. */
CCL_API int ccl_msgbox(CclObj parent, const char *title, const char *text, int icon, const char *const *labels, int n, int default_index, int escape_index);
/* Qt filter syntax ("Text (*.txt *.md);;All (*)").  mode 0 open, 1 save.
 * *filter_index in/out (0-based).  Returns the paths, one per line (malloc),
 * or NULL when canceled. */
CCL_API char *ccl_file_dialog(CclObj parent, int mode, int multi, const char *title, const char *dir, const char *file, const char *filters, int *filter_index, int overwrite_prompt, int must_exist);
/* A folder dialog with a sidebar of home, desktop, documents and `places` (one path per line). */
CCL_API char *ccl_dir_dialog(CclObj parent, const char *title, const char *initial, const char *places);
/* 1 and *out when a color was chosen. */
CCL_API int ccl_color_dialog(CclObj parent, uint32_t initial, uint32_t *out);

CCL_API char *ccl_clip_text(void);                       /* malloc, NULL when none */
CCL_API void ccl_clip_set_text(const char *text);
CCL_API char *ccl_clip_formats(void);                    /* MIME types, one per line (malloc) */
CCL_API uint8_t *ccl_clip_get(const char *mime, int *len); /* malloc, NULL when none */
CCL_API void ccl_clip_set(const char *const *mimes, const uint8_t *const *data, const int *lens, int n);
CCL_API uint64_t ccl_clip_sequence(void);

CCL_API int ccl_tray_available(void);
CCL_API CclObj ccl_tray_new(void);
CCL_API void ccl_tray_set(CclObj t, const uint32_t *icon, int w, int h, const char *tooltip, int visible);
CCL_API void ccl_tray_message(CclObj t, const char *title, const char *text, int icon, int ms);
CCL_API void ccl_tray_destroy(CclObj t);

CCL_API int ccl_screen_count(void);
/* out[0..11]: x,y,w,h, avail x,y,w,h, primary, pixel ratio*100, logical dpi, refresh Hz. 0 when i is out of range. */
CCL_API int ccl_screen_info(int i, int *out);

/* -1 unknown, 0 light, 1 dark. */
CCL_API int ccl_dark_mode(void);
/* -1 unknown, else 0xRRGGBB. */
CCL_API int64_t ccl_accent_color(void);
/* QPalette color: group 0 active 1 disabled 2 inactive; role = QPalette::ColorRole. */
CCL_API uint32_t ccl_palette_color(int group, int role);
/* Sets palette roles for all groups (n pairs; a role with 0x1000 added is for
 * disabled widgets only); n = 0 restores the platform's. */
CCL_API void ccl_set_palette(const int *roles, const uint32_t *rgb, int n);
/* 0 follow the system, 1 light, 2 dark. */
CCL_API void ccl_set_color_scheme(int scheme);

/* Metrics: 0 scroll bar width, 1 double click ms, 2 double click distance,
 * 3 drag distance, 4 wheel lines, 5 cursor flash ms, 6 menu bar height, 7 icon
 * size, 8 small icon size, 9 frame width.  -1 unknown. */
CCL_API int ccl_metric(int which);
CCL_API void ccl_cursor_pos(int *x, int *y);
CCL_API void ccl_set_cursor_pos(int x, int y);
CCL_API int ccl_keyboard_modifiers(void);
CCL_API int ccl_mouse_buttons(void);
/* The cursor over every window (-1: none). */
CCL_API void ccl_override_cursor(int shape);
CCL_API void ccl_cursor_custom(int shape, const uint32_t *pixels, int w, int h, int hot_x, int hot_y);
CCL_API void ccl_app_set_icon(const uint32_t *pixels, int w, int h);
CCL_API void ccl_app_set_name(const char *name);
/* Opens a URL or file with the desktop's handler. */
CCL_API void ccl_open_url(const char *url);

#ifdef __cplusplus
}
#endif
#endif
