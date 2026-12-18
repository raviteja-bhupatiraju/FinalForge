//! Where the Qt shim is, and loading it.
//!
//! The shim (`libccl_qtshim.so`, `ccl_qtshim.dll`, `libccl_qtshim.dylib`, built
//! from `shim/` with CMake against Qt 6) is found, in order, at:
//! `CCL_QT_SHIM` (a file, or a folder holding it), beside the program, in a
//! `qt` / `lib` folder beside the program (or `../lib`, as bundles have it),
//! the shim's build folder in the source tree (development), and last by name
//! through the system's library search (`LD_LIBRARY_PATH`, `PATH`...).  Qt 6
//! itself is found by the shim's own rpath or the system's search; on Windows
//! the Qt DLLs may sit in the shim's folder.

use std::path::{Path, PathBuf};

/// The shim's file name on this platform.
pub fn library_name() -> &'static str {
    if cfg!(windows) {
        "ccl_qtshim.dll"
    } else if cfg!(target_os = "macos") {
        "libccl_qtshim.dylib"
    } else {
        "libccl_qtshim.so"
    }
}

/// The places to look, in order (existing or not).
pub fn candidates() -> Vec<PathBuf> {
    let name = library_name();
    let mut out = Vec::new();
    if let Some(v) = std::env::var_os("CCL_QT_SHIM").map(PathBuf::from) {
        out.push(if v.is_dir() { v.join(name) } else { v });
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        for sub in ["", "qt", "lib", "../lib", "../Frameworks", "../PlugIns"] {
            out.push(dir.join(sub).join(name));
        }
    }
    // Development: the source tree this crate was built from.
    // (Debug builds only: a release binary must not carry the build machine's path.)
    #[cfg(debug_assertions)]
    {
        out.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/widgetsets/qt/shim/build")
                .join(name),
        );
        out.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/widgetsets/qt/shim/build/Release")
                .join(name),
        );
    }
    out
}

/// Loads the shim.
pub fn load_shim() -> Result<libloading::Library, String> {
    let mut last = String::new();
    for path in candidates() {
        if !path.is_file() {
            continue;
        }
        // SAFETY: loading the shim runs its static initializers and Qt's.
        match unsafe { libloading::Library::new(&path) } {
            Ok(lib) => return Ok(lib),
            Err(e) => last = format!("{}: {e}", path.display()),
        }
    }
    // SAFETY: as above, by name.
    match unsafe { libloading::Library::new(library_name()) } {
        Ok(lib) => Ok(lib),
        Err(e) => Err(if last.is_empty() {
            format!(
                "the Qt shim ({}) was not found (set CCL_QT_SHIM, or build it: src/widgetsets/qt/shim/build.sh): {e}",
                library_name()
            )
        } else {
            last
        }),
    }
}
