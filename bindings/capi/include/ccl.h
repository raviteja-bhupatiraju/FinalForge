/*
 * ccl.h - the C ABI of CCL (ccl-capi).  Hand-written; matches src/lib.rs.
 *
 * Rules:
 *  - All calls on the thread that made the app (else CCL_E_THREAD);
 *    other threads use ccl_sender_queue.
 *  - Status: int32_t, 0 = ok, < 0 = CCL_E_*; message in ccl_last_error().
 *  - Strings in: UTF-8, NUL-terminated.  Strings out: valid until the
 *    next call on the same app.
 *  - Components are uint64_t ids; CCL_NONE is "none".  Stale ids fail.
 *  - Callbacks must not unwind (no C++ throw / longjmp across them).
 *  - Check ccl_abi_version() == CCL_ABI_VERSION once at start-up: a stale
 *    library next to a newer header fails in undefined ways otherwise.
 */
#ifndef CCL_H
#define CCL_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CclApp CclApp;
typedef struct CclSender CclSender;
typedef struct CclArgs CclArgs;
typedef uint64_t CclId;

/* The ABI version these declarations describe; bumped on any incompatible change. */
#define CCL_ABI_VERSION 1u
uint32_t ccl_abi_version(void);
const char *ccl_version(void); /* "0.1.0"; static, never freed */

#define CCL_NONE ((CclId)UINT64_MAX)

enum {
    CCL_OK = 0,
    CCL_E_ARG = -1,
    CCL_E_NO_COMPONENT = -2,
    CCL_E_NO_PROPERTY = -3,
    CCL_E_TYPE = -4,
    CCL_E_INVALID = -5,
    CCL_E_LOAD = -6,
    CCL_E_THREAD = -7,
    CCL_E_PANIC = -8,
    CCL_E_UNSUPPORTED = -9,
    CCL_E_NO_CLASS = -10,
    CCL_E_STATE = -11
};

/* ccl_app_new flags */
#define CCL_APP_FULL 1u

/* Event argument kinds (ccl_args_kind).  Every event binds; the types
 * without a constant here are CCL_ARGS_OTHER (ccl_args_type names them,
 * ccl_args_fields lists their fields). */
enum {
    CCL_ARGS_NONE = 0,        /* OnClick, OnChange ...                  */
    CCL_ARGS_MOUSE = 1,       /* button, shift, x, y                    */
    CCL_ARGS_MOUSE_MOVE = 2,  /* shift, x, y                            */
    CCL_ARGS_MOUSE_WHEEL = 3, /* shift, delta, pos (point), handled (rw) */
    CCL_ARGS_KEY = 4,         /* key (rw, 0 = swallow), shift           */
    CCL_ARGS_KEY_PRESS = 5,   /* ch (rw, 0 = swallow), text (rw)        */
    CCL_ARGS_CLOSE_QUERY = 6, /* can_close (rw)                         */
    CCL_ARGS_CLOSE = 7,       /* action (rw, CCL_CA_*)                  */
    CCL_ARGS_STRING = 8,      /* value (rw)                             */
    CCL_ARGS_OTHER = 9        /* TreeNodeArgs, PaintArgs, ... by name   */
};

/* Values: method arguments and results, event argument fields.  The kinds
 * are CCL's (ccl::methods::ArgKind). */
enum { CCL_V_NIL = 0, CCL_V_BOOL, CCL_V_INT, CCL_V_FLOAT, CCL_V_STR, CCL_V_COLOR, CCL_V_REF, CCL_V_LIST,
       CCL_V_RECT, CCL_V_POINT };
typedef struct CclValue {
    int32_t kind;   /* CCL_V_* */
    int32_t b;      /* BOOL */
    int64_t i;      /* INT; REF: the id (CCL_NONE: nil); COLOR: 0xRRGGBB */
    double f;       /* FLOAT */
    const char *s;  /* STR; LIST: lines joined by '\n'; COLOR: name (clRed), wins over i when set */
    int32_t r[4];   /* RECT: left, top, right, bottom; POINT: x, y */
} CclValue;

/* shift bits */
enum { CCL_SHIFT_SHIFT = 1, CCL_SHIFT_ALT = 2, CCL_SHIFT_CTRL = 4, CCL_SHIFT_LEFT = 8,
       CCL_SHIFT_RIGHT = 16, CCL_SHIFT_MIDDLE = 32, CCL_SHIFT_DOUBLE = 64, CCL_SHIFT_META = 128 };
/* mouse buttons */
enum { CCL_MB_LEFT = 0, CCL_MB_RIGHT = 1, CCL_MB_MIDDLE = 2 };
/* close actions */
enum { CCL_CA_NONE = 0, CCL_CA_HIDE = 1, CCL_CA_FREE = 2, CCL_CA_MINIMIZE = 3 };
/* message dialog types and buttons (bits) */
enum { CCL_MT_WARNING = 0, CCL_MT_ERROR = 1, CCL_MT_INFORMATION = 2, CCL_MT_CONFIRMATION = 3, CCL_MT_CUSTOM = 4 };
enum { CCL_BTN_YES = 1 << 0, CCL_BTN_NO = 1 << 1, CCL_BTN_OK = 1 << 2, CCL_BTN_CANCEL = 1 << 3, CCL_BTN_ABORT = 1 << 4,
       CCL_BTN_RETRY = 1 << 5, CCL_BTN_IGNORE = 1 << 6, CCL_BTN_ALL = 1 << 7, CCL_BTN_NO_TO_ALL = 1 << 8,
       CCL_BTN_YES_TO_ALL = 1 << 9, CCL_BTN_CLOSE = 1 << 10 };
/* modal results */
enum { CCL_MR_NONE = 0, CCL_MR_OK, CCL_MR_CANCEL, CCL_MR_ABORT, CCL_MR_RETRY, CCL_MR_IGNORE, CCL_MR_YES,
       CCL_MR_NO, CCL_MR_ALL, CCL_MR_NO_TO_ALL, CCL_MR_YES_TO_ALL, CCL_MR_CLOSE };
/* property kinds (ccl_prop_kind) */
enum { CCL_KIND_BOOL = 0, CCL_KIND_INT, CCL_KIND_FLOAT, CCL_KIND_STR, CCL_KIND_IDENT, CCL_KIND_SET, CCL_KIND_COLOR,
       CCL_KIND_SHORTCUT, CCL_KIND_REF, CCL_KIND_STRINGS, CCL_KIND_OBJECT, CCL_KIND_COLLECTION, CCL_KIND_EVENT,
       CCL_KIND_PICTURE };

typedef void (*CclEventFn)(CclApp *app, CclId sender, CclArgs *args, void *user);
typedef void (*CclFreeFn)(void *user);
typedef void (*CclJobFn)(CclApp *app, void *user);
typedef void (*CclProgressFn)(CclApp *app, int64_t value, const char *text, void *user);
typedef void (*CclWorkFn)(void *user);
typedef void (*CclDoneFn)(CclApp *app, const char *error, void *user); /* error: NULL, or why the work failed */
typedef struct CclProgress CclProgress;

/* app */
CclApp *ccl_app_new(uint32_t flags, const char *widgetset); /* NULL widgetset = platform's; always lean: call ccl_register_all for every class */
int32_t ccl_app_free(CclApp *app); /* not inside a callback (event, job, progress, done): CCL_E_STATE */
const char *ccl_last_error(void);
const char *ccl_load_warnings(CclApp *app);

/* classes: ccl_register_<Name> in ccl_classes.h links only that class */
int32_t ccl_register_all(CclApp *app);
int32_t ccl_register_class(CclApp *app, const char *name); /* links every class */

/* forms; with free_user, `user` is the binding's once the call succeeds
 * (freed with it); on an error it stays the caller's */
int32_t ccl_register_method(CclApp *app, const char *method, CclEventFn cb, void *user, CclFreeFn free_user);
int32_t ccl_load_form(CclApp *app, const char *rfm, CclId *out_form);
/* an inherited form: texts[0] the first ancestor's .rfm, the form's own last */
int32_t ccl_load_form_chain(CclApp *app, const char *const *texts, int32_t count, CclId *out_form);
/* a frame (user component) as class `cls`: forms hold it like any class;
 * its methods are registered as "<cls>_<method>"; ccl_frame_of(sender) is
 * the frame instance an event of its components is in */
int32_t ccl_register_frame(CclApp *app, const char *cls, const char *rfm);
CclId ccl_frame_of(CclApp *app, CclId id);
CclId ccl_find(CclApp *app, CclId owner, const char *name);
CclId ccl_main_form(CclApp *app);
CclId ccl_form_of(CclApp *app, CclId id); /* the form a component belongs to */
const char *ccl_component_name(CclApp *app, CclId id);
const char *ccl_component_class(CclApp *app, CclId id);

/* properties, by path ("Caption", "Font.Size", "Panels[1].Text") */
int32_t ccl_get_str(CclApp *app, CclId id, const char *path, const char **out);
int32_t ccl_get_int(CclApp *app, CclId id, const char *path, int64_t *out);
int32_t ccl_get_bool(CclApp *app, CclId id, const char *path, bool *out);
int32_t ccl_set_str(CclApp *app, CclId id, const char *path, const char *value);
int32_t ccl_set_int(CclApp *app, CclId id, const char *path, int64_t value);
int32_t ccl_set_bool(CclApp *app, CclId id, const char *path, bool value);
int32_t ccl_prop_kind(CclApp *app, CclId id, const char *path);
int32_t ccl_prop_list(CclApp *app, CclId id, const char **out);

/* collections (ccl_prop_kind == CCL_KIND_COLLECTION: Columns, Tabs, Panels...).
 * Each item is a flat list of fields; every write re-applies the whole list
 * through the component's setter.  Strings out live until the next call. */
int64_t ccl_items_count(CclApp *app, CclId id, const char *prop);   /* -1 on error */
int32_t ccl_items_clear(CclApp *app, CclId id, const char *prop);
int64_t ccl_items_add(CclApp *app, CclId id, const char *prop);     /* new index, or -1; default (empty) item */
int32_t ccl_items_remove(CclApp *app, CclId id, const char *prop, int64_t index);
int32_t ccl_items_field_list(CclApp *app, CclId id, const char *prop, int64_t index, const char **out); /* "Name:Kind" lines */
int32_t ccl_items_get_str(CclApp *app, CclId id, const char *prop, int64_t index, const char *field, const char **out);
int32_t ccl_items_get_int(CclApp *app, CclId id, const char *prop, int64_t index, const char *field, int64_t *out);
int32_t ccl_items_get_bool(CclApp *app, CclId id, const char *prop, int64_t index, const char *field, bool *out);
/* set_str converts the text to the field's current type; unknown fields are added as strings */
int32_t ccl_items_set_str(CclApp *app, CclId id, const char *prop, int64_t index, const char *field, const char *value);
int32_t ccl_items_set_int(CclApp *app, CclId id, const char *prop, int64_t index, const char *field, int64_t value);
int32_t ccl_items_set_bool(CclApp *app, CclId id, const char *prop, int64_t index, const char *field, bool value);
/* one item per "\n"-separated line, each with only `field` set (e.g. Tabs / Caption); "" clears */
int32_t ccl_items_set_all_str(CclApp *app, CclId id, const char *prop, const char *field, const char *text);

/* events; `user` and free_user as ccl_register_method */
int32_t ccl_bind_event(CclApp *app, CclId id, const char *event, CclEventFn cb, void *user, CclFreeFn free_user);
int32_t ccl_args_kind(CclArgs *args);
int32_t ccl_args_get_int(CclArgs *args, const char *field, int64_t *out);
int32_t ccl_args_set_int(CclArgs *args, const char *field, int64_t value);
int32_t ccl_args_set_bool(CclArgs *args, const char *field, bool value);
int32_t ccl_args_get_str(CclArgs *args, const char *field, const char **out);
int32_t ccl_args_set_str(CclArgs *args, const char *field, const char *value);
const char *ccl_args_type(CclArgs *args);                       /* "TreeNodeArgs", "()" */
int32_t ccl_args_fields(CclArgs *args, const char **out);       /* "name:Kind" lines */
int32_t ccl_args_get(CclArgs *args, const char *field, CclValue *out);
int32_t ccl_args_set(CclArgs *args, const char *field, const CclValue *value);
int32_t ccl_args_get_bool(CclArgs *args, const char *field, bool *out);
int32_t ccl_args_get_float(CclArgs *args, const char *field, double *out);
int32_t ccl_args_set_float(CclArgs *args, const char *field, double value);
int32_t ccl_args_get_rect(CclArgs *args, const char *field, int32_t out[4]);

/* methods, by name ("Add", "AddNode", "SetCell", "ShowModal"): argv holds
 * argc values; *out (may be NULL) gets the result.  CCL_E_NO_PROPERTY: no
 * such method; CCL_E_TYPE: wrong arguments; CCL_E_INVALID: it failed. */
int32_t ccl_call(CclApp *app, CclId id, const char *method, const CclValue *argv, int32_t argc, CclValue *out);
int32_t ccl_method_list(CclApp *app, CclId id, const char **out); /* "Name(p: Kind): Kind" lines */

/* paint-time events (OnPaint, OnDrawItem, OnDrawCell ...): the canvas, with
 * a pen, a brush and a font (SetPen, SetBrush, SetFont, FillRect, Rectangle,
 * Ellipse, Line, TextOut, TextWidth, Draw ...).  Only reads and canvas
 * calls are allowed while painting (others: CCL_E_STATE). */
int32_t ccl_canvas_call(CclArgs *args, const char *method, const CclValue *argv, int32_t argc, CclValue *out);
const char *ccl_canvas_methods(void);
/* tests: pixel (x, y) of control id painted offscreen, 0xRRGGBB */
int32_t ccl_control_pixel(CclApp *app, CclId id, int32_t x, int32_t y, uint32_t *out);

/* running */
int32_t ccl_show_form(CclApp *app, CclId form);
int32_t ccl_hide_form(CclApp *app, CclId form);
int32_t ccl_show_modal(CclApp *app, CclId form);
int32_t ccl_run(CclApp *app);

/* Material look (built with the `material` feature, Skia widgetset): light (dark = 0) or dark.
   The Skia widgetset installs the light look itself when the app is made. */
int32_t ccl_material_dark(CclApp *app, int32_t dark);
/* 1 when the Material look is dark now, 0 when light (CCL_E_UNSUPPORTED without the `material` feature). */
int32_t ccl_material_is_dark(CclApp *app);

/* A popup menu of `items` (newline separated; a "-" line is a separator) at the screen
   point (x, y) (negative: where the pointer or finger is); the index chosen goes to *chosen (-1: dismissed). */
int32_t ccl_popup_menu(CclApp *app, const char *items, int32_t x, int32_t y, int32_t *chosen);

/* Skia widgetset (CCL_E_UNSUPPORTED otherwise, and without the `skia` feature): */
typedef void (*CclActionFn)(void *user);
/* A snackbar (action may be NULL); on_action(user) runs when the action is tapped. */
int32_t ccl_snackbar(CclApp *app, const char *text, const char *action, CclActionFn on_action, void *user);
/* A modal bottom sheet listing `items` (newline separated); the index chosen goes to *chosen (-1: dismissed). */
int32_t ccl_bottom_sheet(CclApp *app, const char *title, const char *items, int32_t *chosen);
/* The Material date picker starting at year-month-day (year 0: today); the date goes to ymd[0..3]; returns 1 chosen, 0 canceled. */
int32_t ccl_date_picker(CclApp *app, int32_t year, int32_t month, int32_t day, int32_t ymd[3]);
/* The Material time picker starting at hour:minute; the time goes to hm[0..2]; returns 1 chosen, 0 canceled. */
int32_t ccl_time_picker(CclApp *app, int32_t hour, int32_t minute, int32_t is24, int32_t hm[2]);
int32_t ccl_terminate(CclApp *app);
int32_t ccl_process_messages(CclApp *app);
int32_t ccl_sync(CclApp *app);
int32_t ccl_pump(CclApp *app, uint32_t n);
int32_t ccl_click(CclApp *app, CclId id);
int32_t ccl_message_dlg(CclApp *app, const char *caption, const char *msg, int32_t type, uint32_t buttons);
int32_t ccl_show_message(CclApp *app, const char *msg);

/* threads */
CclSender *ccl_sender_new(CclApp *app);
int32_t ccl_sender_queue(const CclSender *sender, CclJobFn job, void *user);
void ccl_sender_free(CclSender *sender);

/* progress and background work: a reporter any thread calls, its handler
 * runs on the UI thread with the latest report (at most once per message
 * cycle); work on a thread of its own, then `done` on the UI thread */
CclProgress *ccl_progress_new(CclApp *app, CclProgressFn cb, void *user, CclFreeFn free_user);
int32_t ccl_progress_report(const CclProgress *p, int64_t value, const char *text); /* any thread */
void ccl_progress_free(CclProgress *p); /* free_user runs after the last pending report, on the UI thread or the one freeing p */
int32_t ccl_run_background(CclApp *app, CclWorkFn work, CclJobFn done, void *user); /* done does not run once the app is freed */
/* `user` is freed with free_user exactly once, after done or when done cannot run (the app was freed: on the
 * thread that finds out); on an error returned here it stays the caller's */
int32_t ccl_run_background_ex(CclApp *app, CclWorkFn work, CclDoneFn done, void *user, CclFreeFn free_user);
/* task bar button progress (Windows): state 0 none, 1 indeterminate, 2 normal, 3 error, 4 paused */
int32_t ccl_set_taskbar_progress(CclApp *app, CclId form, int32_t state, uint64_t completed, uint64_t total);

#ifdef __cplusplus
}
#endif
#endif
