//! Where the GTK 3 runtime is, and loading it.
//!
//! On Linux (and other Unix systems) GTK is the system's.  On Windows it is
//! a folder of DLLs that is used where it is, never installed: the
//! `CCL_GTK_RUNTIME` folder when set, a `gtk` folder beside the program
//! (installers put it there), the program's own folder, or the runtime Final
//! Forge fetched for its users (`%LOCALAPPDATA%\FinalForge\gtk3-*`).  The
//! folder holds `bin` (the DLLs) and `share` / `lib` (icons, themes, image
//! loaders), as the gvsbuild GTK 3 bundles have them.

use std::path::{Path, PathBuf};

/// The library each part of GTK is in, by platform: the names to try.
fn library_names() -> Vec<&'static [&'static str]> {
    if cfg!(windows) {
        vec![
            &[
                "gtk-3-vs17.dll",
                "gtk-3-vs16.dll",
                "libgtk-3-0.dll",
                "gtk-3.dll",
            ],
            &[
                "gdk-3-vs17.dll",
                "gdk-3-vs16.dll",
                "libgdk-3-0.dll",
                "gdk-3.dll",
            ],
            &["gobject-2.0-0.dll", "libgobject-2.0-0.dll"],
            &["glib-2.0-0.dll", "libglib-2.0-0.dll"],
            &["pangocairo-1.0-0.dll", "libpangocairo-1.0-0.dll"],
            &["pango-1.0-0.dll", "libpango-1.0-0.dll"],
            &["cairo-2.dll", "libcairo-2.dll"],
            &["gdk_pixbuf-2.0-0.dll", "libgdk_pixbuf-2.0-0.dll"],
        ]
    } else if cfg!(target_os = "macos") {
        vec![
            &["libgtk-3.0.dylib"],
            &["libgdk-3.0.dylib"],
            &["libgobject-2.0.0.dylib"],
            &["libglib-2.0.0.dylib"],
            &["libpangocairo-1.0.0.dylib"],
            &["libpango-1.0.0.dylib"],
            &["libcairo.2.dylib"],
            &["libgdk_pixbuf-2.0.0.dylib"],
        ]
    } else {
        vec![
            &["libgtk-3.so.0"],
            &["libgdk-3.so.0"],
            &["libgobject-2.0.so.0"],
            &["libglib-2.0.so.0"],
            &["libpangocairo-1.0.so.0"],
            &["libpango-1.0.so.0"],
            &["libcairo.so.2"],
            &["libgdk_pixbuf-2.0.so.0"],
        ]
    }
}

/// Whether `dir` holds the GTK DLLs.
fn has_gtk(dir: &Path) -> bool {
    library_names()[0].iter().any(|n| dir.join(n).is_file())
}

/// The folders a Windows program looks for GTK in, in order.
pub fn candidate_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(d) = std::env::var_os("CCL_GTK_RUNTIME").map(PathBuf::from) {
        out.push(d.join("bin"));
        out.push(d);
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        out.push(exe_dir.join("gtk").join("bin"));
        out.push(exe_dir.join("gtk"));
        out.push(exe_dir);
    }
    out.extend(fetched_runtimes().into_iter().map(|r| r.join("bin")));
    out
}

/// The runtimes Final Forge fetched (`%LOCALAPPDATA%\FinalForge\gtk3-*`),
/// newest first.
pub fn fetched_runtimes() -> Vec<PathBuf> {
    let Some(base) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("FinalForge"))
    else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(&base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("gtk3-"))
                && p.join("bin").is_dir()
        })
        .collect();
    found.sort();
    found.reverse();
    found
}

/// The folder of the GTK DLLs this program uses (Windows), if any.
pub fn runtime_bin() -> Option<PathBuf> {
    candidate_dirs().into_iter().find(|d| has_gtk(d))
}

#[cfg(windows)]
fn use_dll_directory(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetDllDirectoryW(path: *const u16) -> i32;
    }
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: a NUL-terminated path.
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
}

/// Loads the GTK libraries (one per part, in [`library_names`] order).
pub fn load_libraries() -> Result<Vec<libloading::Library>, String> {
    let dir = if cfg!(windows) { runtime_bin() } else { None };
    #[cfg(windows)]
    {
        let Some(d) = &dir else {
            return Err("the GTK 3 runtime was not found (set CCL_GTK_RUNTIME, put it in a gtk folder beside the program, or let Final Forge fetch it: Project > Fetch GTK Runtime)".into());
        };
        // The DLLs find each other there.
        use_dll_directory(d);
    }
    library_names()
        .into_iter()
        .map(|names| {
            let mut last = String::new();
            for n in names {
                let path = dir.as_ref().map_or_else(|| PathBuf::from(n), |d| d.join(n));
                if dir.is_some() && !path.is_file() {
                    continue;
                }
                // SAFETY: loading GTK runs only its own initializers.
                match unsafe { libloading::Library::new(&path) } {
                    Ok(lib) => return Ok(lib),
                    Err(e) => last = format!("{}: {e}", path.display()),
                }
            }
            Err(if last.is_empty() {
                format!("{} not found", names[0])
            } else {
                last
            })
        })
        .collect()
}

/// Which GDK backend to ask for: `Some("x11")` on a Wayland session that also has X11 (XWayland), where GTK 3
/// cannot place windows by position when it runs natively on Wayland.  Nothing when the user chose a backend
/// (`GDK_BACKEND`), opted in to native Wayland (`CCL_GTK_WAYLAND=1`) or there is no X display (XPLAT-04).
pub fn backend_choice(
    gdk_backend: Option<&str>,
    opt_in: Option<&str>,
    display: Option<&str>,
) -> Option<&'static str> {
    let set = |v: Option<&str>| v.is_some_and(|v| !v.is_empty());
    if set(gdk_backend) || opt_in == Some("1") || !set(display) {
        return None;
    }
    Some("x11")
}

/// The backend this process asks GDK for by default (XPLAT-04), from the environment.  Asked through
/// `gdk_set_allowed_backends("x11,*")` rather than by setting `GDK_BACKEND`, which programs started from the
/// IDE would inherit.  Not tried on a native Wayland session: none was available to test it.
pub fn default_backend() -> Option<&'static str> {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return None;
    }
    let get = |k: &str| std::env::var(k).ok();
    backend_choice(
        get("GDK_BACKEND").as_deref(),
        get("CCL_GTK_WAYLAND").as_deref(),
        get("DISPLAY").as_deref(),
    )
}

#[cfg(test)]
mod backend_tests {
    use super::backend_choice;

    #[test]
    fn x11_is_the_default_backend_only_when_nothing_is_chosen_xplat_04() {
        assert_eq!(backend_choice(None, None, Some(":0")), Some("x11"));
        assert_eq!(backend_choice(None, Some("0"), Some(":0")), Some("x11"));
        assert_eq!(backend_choice(Some("wayland"), None, Some(":0")), None);
        assert_eq!(backend_choice(None, Some("1"), Some(":0")), None);
        assert_eq!(backend_choice(None, None, None), None);
        assert_eq!(backend_choice(None, None, Some("")), None);
    }
}
