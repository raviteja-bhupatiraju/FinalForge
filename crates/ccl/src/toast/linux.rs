//! Linux notifications: `org.freedesktop.Notifications.Notify` over the
//! session bus, through GIO loaded at first use (only non-variadic GVariant
//! constructors are called). `ActionInvoked` and `NotificationClosed` are
//! subscribed to once; they arrive in the GLib main loop (the GTK
//! widgetset runs one) and are queued to the UI thread.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Mutex, OnceLock};

use super::{ShownToast, ToastDismissReason, ToastDuration, ToastEvent, post};
use crate::app::AppSender;
use crate::component::ComponentId;

type Gv = *mut c_void;

#[repr(C)]
struct GError {
    domain: u32,
    code: i32,
    message: *const c_char,
}

type SignalCb = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    Gv,
    *mut c_void,
);

struct Gio {
    _lib: libloading::Library,
    bus_get_sync: unsafe extern "C" fn(i32, *mut c_void, *mut *mut GError) -> *mut c_void,
    call_sync: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        Gv,
        *const c_void,
        i32,
        i32,
        *mut c_void,
        *mut *mut GError,
    ) -> Gv,
    subscribe: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        i32,
        SignalCb,
        *mut c_void,
        *mut c_void,
    ) -> u32,
    new_string: unsafe extern "C" fn(*const c_char) -> Gv,
    new_uint32: unsafe extern "C" fn(u32) -> Gv,
    new_int32: unsafe extern "C" fn(i32) -> Gv,
    new_boolean: unsafe extern "C" fn(i32) -> Gv,
    new_strv: unsafe extern "C" fn(*const *const c_char, isize) -> Gv,
    new_array: unsafe extern "C" fn(*const c_void, *const Gv, usize) -> Gv,
    new_tuple: unsafe extern "C" fn(*const Gv, usize) -> Gv,
    new_dict_entry: unsafe extern "C" fn(Gv, Gv) -> Gv,
    new_variant: unsafe extern "C" fn(Gv) -> Gv,
    type_new: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    type_free: unsafe extern "C" fn(*mut c_void),
    child: unsafe extern "C" fn(Gv, usize) -> Gv,
    get_uint32: unsafe extern "C" fn(Gv) -> u32,
    get_string: unsafe extern "C" fn(Gv, *mut usize) -> *const c_char,
    type_string: unsafe extern "C" fn(Gv) -> *const c_char,
    unref: unsafe extern "C" fn(Gv),
    error_free: unsafe extern "C" fn(*mut GError),
}

/// The bus connection (a `GDBusConnection*`, kept for the program's life).
struct Bus(usize);

struct State {
    gio: Gio,
    bus: Bus,
}

// SAFETY: the function pointers and the connection (GDBusConnection is
// thread-safe) are only used through `STATE`.
unsafe impl Send for State {}
unsafe impl Sync for State {}

static STATE: OnceLock<Result<State, String>> = OnceLock::new();
/// Where a notification's events go: the app, the component, and the serial.
type Target = (AppSender, ComponentId, u64);
/// Notification id -> where its events go.
static TARGETS: Mutex<Option<HashMap<u32, Target>>> = Mutex::new(None);

const DEST: &CStr = c"org.freedesktop.Notifications";
const PATH: &CStr = c"/org/freedesktop/Notifications";

fn load() -> Result<State, String> {
    unsafe {
        let lib = libloading::Library::new("libgio-2.0.so.0").map_err(|e| format!("GIO: {e}"))?;
        macro_rules! sym {
            ($n:literal) => {
                *lib.get(concat!($n, "\0").as_bytes())
                    .map_err(|e| format!("GIO {}: {e}", $n))?
            };
        }
        let gio = Gio {
            bus_get_sync: sym!("g_bus_get_sync"),
            call_sync: sym!("g_dbus_connection_call_sync"),
            subscribe: sym!("g_dbus_connection_signal_subscribe"),
            new_string: sym!("g_variant_new_string"),
            new_uint32: sym!("g_variant_new_uint32"),
            new_int32: sym!("g_variant_new_int32"),
            new_boolean: sym!("g_variant_new_boolean"),
            new_strv: sym!("g_variant_new_strv"),
            new_array: sym!("g_variant_new_array"),
            new_tuple: sym!("g_variant_new_tuple"),
            new_dict_entry: sym!("g_variant_new_dict_entry"),
            new_variant: sym!("g_variant_new_variant"),
            type_new: sym!("g_variant_type_new"),
            type_free: sym!("g_variant_type_free"),
            child: sym!("g_variant_get_child_value"),
            get_uint32: sym!("g_variant_get_uint32"),
            get_string: sym!("g_variant_get_string"),
            type_string: sym!("g_variant_get_type_string"),
            unref: sym!("g_variant_unref"),
            error_free: sym!("g_error_free"),
            _lib: lib,
        };
        let mut err: *mut GError = std::ptr::null_mut();
        let bus = (gio.bus_get_sync)(2, std::ptr::null_mut(), &mut err);
        if bus.is_null() {
            return Err(take_error(&gio, err, "no session bus"));
        }
        for signal in [c"ActionInvoked", c"NotificationClosed"] {
            (gio.subscribe)(
                bus,
                DEST.as_ptr(),
                DEST.as_ptr(),
                signal.as_ptr(),
                PATH.as_ptr(),
                std::ptr::null(),
                0,
                on_signal,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
        }
        Ok(State {
            gio,
            bus: Bus(bus as usize),
        })
    }
}

unsafe fn take_error(gio: &Gio, err: *mut GError, fallback: &str) -> String {
    if err.is_null() {
        return fallback.to_string();
    }
    unsafe {
        let m = if (*err).message.is_null() {
            fallback.to_string()
        } else {
            CStr::from_ptr((*err).message)
                .to_string_lossy()
                .into_owned()
        };
        (gio.error_free)(err);
        m
    }
}

fn state() -> Result<&'static State, String> {
    STATE.get_or_init(load).as_ref().map_err(Clone::clone)
}

unsafe extern "C" fn on_signal(
    c: *mut c_void,
    s: *const c_char,
    p: *const c_char,
    i: *const c_char,
    signal: *const c_char,
    params: Gv,
    u: *mut c_void,
) {
    // XPLAT-28: a panic must not unwind into GLib.
    crate::fault::callback(Default::default, || unsafe {
        on_signal_inner(c, s, p, i, signal, params, u)
    })
}

unsafe fn on_signal_inner(
    _c: *mut c_void,
    _s: *const c_char,
    _p: *const c_char,
    _i: *const c_char,
    signal: *const c_char,
    params: Gv,
    _u: *mut c_void,
) {
    let Ok(st) = state() else { return };
    let g = &st.gio;
    unsafe {
        let name = CStr::from_ptr(signal).to_bytes();
        // Only the two signals' documented shapes are read (a malformed
        // one would make `get_string` return NULL).
        let shape: &[u8] = if name == b"ActionInvoked" {
            b"(us)"
        } else {
            b"(uu)"
        };
        if params.is_null() || CStr::from_ptr((g.type_string)(params)).to_bytes() != shape {
            return;
        }
        let first = (g.child)(params, 0);
        let nid = (g.get_uint32)(first);
        (g.unref)(first);
        let second = (g.child)(params, 1);
        let ev = if name == b"ActionInvoked" {
            let key = CStr::from_ptr((g.get_string)(second, std::ptr::null_mut()))
                .to_string_lossy()
                .into_owned();
            ToastEvent::Activated(if key == "default" {
                -1
            } else {
                key.parse().unwrap_or(-1)
            })
        } else {
            ToastEvent::Dismissed(match (g.get_uint32)(second) {
                1 => ToastDismissReason::TimedOut,
                3 => ToastDismissReason::ApplicationHidden,
                _ => ToastDismissReason::UserCanceled,
            })
        };
        (g.unref)(second);
        let target = TARGETS.lock().ok().and_then(|mut t| {
            let map = t.get_or_insert_with(HashMap::new);
            let hit = map.get(&nid).cloned();
            if !matches!(ev, ToastEvent::Activated(_)) || hit.is_some() {
                map.remove(&nid);
            }
            hit
        });
        if let Some((sender, id, serial)) = target {
            post(&sender, id, serial, ev);
        }
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Sends `Notify`; returns the notification id.
pub(crate) fn show(
    t: &ShownToast,
    sender: AppSender,
    id: ComponentId,
    serial: u64,
) -> Result<u32, String> {
    let st = state()?;
    let g = &st.gio;
    unsafe {
        let (app, icon, summary, body) = (cstr(&t.app_id), cstr(""), cstr(&t.title), cstr(&t.text));
        // Actions: key, label pairs ("default" is a click on the body).
        let mut actions: Vec<CString> = vec![cstr("default"), cstr("")];
        for (i, b) in t.buttons.iter().enumerate() {
            actions.push(cstr(&i.to_string()));
            actions.push(cstr(b));
        }
        let ptrs: Vec<*const c_char> = actions.iter().map(|a| a.as_ptr()).collect();
        // Hints: a{sv}.
        let mut hints: Vec<Gv> = Vec::new();
        if !t.image.is_empty() {
            let path = std::fs::canonicalize(&t.image)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| t.image.clone());
            let p = cstr(&path);
            hints.push((g.new_dict_entry)(
                (g.new_string)(c"image-path".as_ptr()),
                (g.new_variant)((g.new_string)(p.as_ptr())),
            ));
        }
        if t.silent {
            hints.push((g.new_dict_entry)(
                (g.new_string)(c"suppress-sound".as_ptr()),
                (g.new_variant)((g.new_boolean)(1)),
            ));
        }
        let entry_type = (g.type_new)(c"{sv}".as_ptr());
        let hints_v = (g.new_array)(entry_type, hints.as_ptr(), hints.len());
        (g.type_free)(entry_type);
        let timeout = if t.duration == ToastDuration::Long {
            25_000
        } else {
            -1
        };
        let args = [
            (g.new_string)(app.as_ptr()),
            (g.new_uint32)(0),
            (g.new_string)(icon.as_ptr()),
            (g.new_string)(summary.as_ptr()),
            (g.new_string)(body.as_ptr()),
            (g.new_strv)(ptrs.as_ptr(), ptrs.len() as isize),
            hints_v,
            (g.new_int32)(timeout),
        ];
        let params = (g.new_tuple)(args.as_ptr(), args.len());
        let mut err: *mut GError = std::ptr::null_mut();
        let reply = (g.call_sync)(
            st.bus.0 as *mut c_void,
            DEST.as_ptr(),
            PATH.as_ptr(),
            DEST.as_ptr(),
            c"Notify".as_ptr(),
            params,
            std::ptr::null(),
            0,
            5000,
            std::ptr::null_mut(),
            &mut err,
        );
        if reply.is_null() {
            return Err(take_error(g, err, "Notify failed"));
        }
        let c = (g.child)(reply, 0);
        let nid = (g.get_uint32)(c);
        (g.unref)(c);
        (g.unref)(reply);
        if let Ok(mut m) = TARGETS.lock() {
            m.get_or_insert_with(HashMap::new)
                .insert(nid, (sender, id, serial));
        }
        Ok(nid)
    }
}

/// `CloseNotification`.
pub(crate) fn close(nid: u32) {
    let Ok(st) = state() else { return };
    let g = &st.gio;
    if let Ok(mut m) = TARGETS.lock() {
        m.get_or_insert_with(HashMap::new).remove(&nid);
    }
    unsafe {
        let a = [(g.new_uint32)(nid)];
        let params = (g.new_tuple)(a.as_ptr(), 1);
        let mut err: *mut GError = std::ptr::null_mut();
        let r = (g.call_sync)(
            st.bus.0 as *mut c_void,
            DEST.as_ptr(),
            PATH.as_ptr(),
            DEST.as_ptr(),
            c"CloseNotification".as_ptr(),
            params,
            std::ptr::null(),
            0,
            2000,
            std::ptr::null_mut(),
            &mut err,
        );
        if r.is_null() {
            let _ = take_error(g, err, "");
        } else {
            (g.unref)(r);
        }
    }
}
