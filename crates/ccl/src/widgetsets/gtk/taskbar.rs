//! Task bar progress for the GTK widgetset (feature `taskbar`).
//!
//! - Linux and other Unix desktops: the Unity launcher API, a D-Bus signal
//!   `com.canonical.Unity.LauncherEntry.Update(app_uri, {progress,
//!   progress-visible, urgent})` that KDE Plasma, Ubuntu's dock, Dash to
//!   Dock/Panel and Plank show on the program's launcher.  GIO (part of
//!   every GTK runtime) sends it; the launcher finds the program by its
//!   desktop file ([`crate::taskbar::set_desktop_id`]).  `Error` and
//!   `Paused` show as the bar plus the "urgent" mark; GNOME without a dock
//!   extension shows nothing.
//! - GTK on Windows: the form's `HWND` (`gdk_win32_window_get_handle`) goes
//!   to the Win32 `ITaskbarList3` code.

use super::ffi::P;
use crate::taskbar::{TaskbarProgress, TaskbarState};

/// Shows `p` for the GTK window `window` (a form's `GtkWindow`).
pub(super) fn set_progress(window: P, p: TaskbarProgress) {
    #[cfg(windows)]
    windows::set_progress(window, p);
    #[cfg(unix)]
    {
        let _ = window;
        unity::set_progress(p);
    }
    #[cfg(not(any(windows, unix)))]
    let _ = (window, p);
}

/// `(progress 0..1, visible, urgent)` for the launcher.
#[cfg_attr(not(unix), allow(dead_code))]
fn launcher_values(p: TaskbarProgress) -> (f64, bool, bool) {
    let fraction = if p.total > 0 {
        p.completed as f64 / p.total as f64
    } else {
        0.0
    };
    match p.state {
        TaskbarState::None => (0.0, false, false),
        // The API has no marquee: an empty bar says "busy".
        TaskbarState::Indeterminate => (0.0, true, false),
        TaskbarState::Normal => (fraction, true, false),
        TaskbarState::Error | TaskbarState::Paused => (fraction, true, true),
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::c_void;

    type GetHandle = unsafe extern "C" fn(P) -> *mut c_void;

    fn get_handle() -> Option<GetHandle> {
        use std::sync::OnceLock;
        static F: OnceLock<Option<(libloading::Library, GetHandle)>> = OnceLock::new();
        F.get_or_init(|| {
            // Already loaded by the widgetset; this only finds it again.
            // By full path from the runtime folder, never a bare name searched for on the DLL path.
            let dir = super::super::runtime::runtime_bin()?;
            let path = [
                "gdk-3-vs17.dll",
                "gdk-3-vs16.dll",
                "libgdk-3-0.dll",
                "gdk-3.dll",
            ]
            .iter()
            .map(|n| dir.join(n))
            .find(|p| p.is_file())?;
            let lib = unsafe { libloading::Library::new(path) }.ok()?;
            let f: GetHandle = unsafe {
                *lib.get::<GetHandle>(b"gdk_win32_window_get_handle\0")
                    .ok()?
            };
            Some((lib, f))
        })
        .as_ref()
        .map(|(_, f)| *f)
    }

    pub(super) fn set_progress(window: P, p: TaskbarProgress) {
        if window.is_null() {
            return;
        }
        let api = super::super::ffi::api();
        let gdk = unsafe { (api.gtk_widget_get_window)(window) };
        let Some(f) = get_handle().filter(|_| !gdk.is_null()) else {
            return;
        };
        let hwnd = unsafe { f(gdk) };
        if !hwnd.is_null() {
            crate::widgetsets::win32::taskbar::set_progress(hwnd as _, p);
        }
    }
}

#[cfg(unix)]
mod unity {
    use super::*;
    use std::ffi::{CString, c_char, c_int};
    use std::sync::OnceLock;

    #[allow(non_snake_case)]
    struct Gio {
        _lib: libloading::Library,
        g_bus_get_sync: unsafe extern "C" fn(c_int, P, *mut P) -> P,
        g_variant_new_string: unsafe extern "C" fn(*const c_char) -> P,
        g_variant_new_double: unsafe extern "C" fn(f64) -> P,
        g_variant_new_boolean: unsafe extern "C" fn(c_int) -> P,
        g_variant_new_variant: unsafe extern "C" fn(P) -> P,
        g_variant_new_dict_entry: unsafe extern "C" fn(P, P) -> P,
        g_variant_new_array: unsafe extern "C" fn(P, *const P, usize) -> P,
        g_variant_new_tuple: unsafe extern "C" fn(*const P, usize) -> P,
        g_dbus_connection_emit_signal: unsafe extern "C" fn(
            P,
            *const c_char,
            *const c_char,
            *const c_char,
            *const c_char,
            P,
            *mut P,
        ) -> c_int,
        g_error_free: unsafe extern "C" fn(P),
    }

    fn gio() -> Option<&'static Gio> {
        static GIO: OnceLock<Option<Gio>> = OnceLock::new();
        GIO.get_or_init(|| unsafe {
            let lib = ["libgio-2.0.so.0", "libgio-2.0.so"]
                .iter()
                .find_map(|n| libloading::Library::new(*n).ok())?;
            macro_rules! sym {
                ($n:literal) => {
                    *lib.get(concat!($n, "\0").as_bytes()).ok()?
                };
            }
            Some(Gio {
                g_bus_get_sync: sym!("g_bus_get_sync"),
                g_variant_new_string: sym!("g_variant_new_string"),
                g_variant_new_double: sym!("g_variant_new_double"),
                g_variant_new_boolean: sym!("g_variant_new_boolean"),
                g_variant_new_variant: sym!("g_variant_new_variant"),
                g_variant_new_dict_entry: sym!("g_variant_new_dict_entry"),
                g_variant_new_array: sym!("g_variant_new_array"),
                g_variant_new_tuple: sym!("g_variant_new_tuple"),
                g_dbus_connection_emit_signal: sym!("g_dbus_connection_emit_signal"),
                g_error_free: sym!("g_error_free"),
                _lib: lib,
            })
        })
        .as_ref()
    }

    /// The session bus (made once; GIO keeps it).
    fn session_bus(g: &Gio) -> Option<usize> {
        static BUS: OnceLock<usize> = OnceLock::new();
        let bus = *BUS.get_or_init(|| {
            let mut err: P = std::ptr::null_mut();
            // G_BUS_TYPE_SESSION = 2.
            let c = unsafe { (g.g_bus_get_sync)(2, std::ptr::null_mut(), &mut err) };
            if !err.is_null() {
                unsafe { (g.g_error_free)(err) };
            }
            c as usize
        });
        (bus != 0).then_some(bus)
    }

    pub(super) fn set_progress(p: TaskbarProgress) {
        let Some(g) = gio() else { return };
        let Some(bus) = session_bus(g) else { return };
        let (progress, visible, urgent) = launcher_values(p);
        let uri = CString::new(format!("application://{}", crate::taskbar::desktop_id()))
            .unwrap_or_default();
        let path = CString::new(format!(
            "/com/canonical/unity/launcherentry/{}",
            object_suffix(&uri)
        ))
        .unwrap_or_default();
        unsafe {
            let entry = |key: &str, value: P| {
                let k = CString::new(key).unwrap_or_default();
                (g.g_variant_new_dict_entry)(
                    (g.g_variant_new_string)(k.as_ptr()),
                    (g.g_variant_new_variant)(value),
                )
            };
            let entries = [
                entry("progress", (g.g_variant_new_double)(progress)),
                entry(
                    "progress-visible",
                    (g.g_variant_new_boolean)(visible as c_int),
                ),
                entry("urgent", (g.g_variant_new_boolean)(urgent as c_int)),
            ];
            let dict =
                (g.g_variant_new_array)(std::ptr::null_mut(), entries.as_ptr(), entries.len());
            let args = [(g.g_variant_new_string)(uri.as_ptr()), dict];
            let params = (g.g_variant_new_tuple)(args.as_ptr(), args.len());
            let iface = c"com.canonical.Unity.LauncherEntry";
            let mut err: P = std::ptr::null_mut();
            // The floating `params` is consumed by the call.
            (g.g_dbus_connection_emit_signal)(
                bus as P,
                std::ptr::null(),
                path.as_ptr(),
                iface.as_ptr(),
                c"Update".as_ptr(),
                params,
                &mut err,
            );
            if !err.is_null() {
                (g.g_error_free)(err);
            }
        }
    }

    /// A D-Bus path element from the URI (letters and digits only).
    fn object_suffix(uri: &CString) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        uri.hash(&mut h);
        format!("ccl{:016x}", h.finish())
    }
}
