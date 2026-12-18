//! $NAME: loads plugins at run time and runs them.  A plugin is a
//! dynamic library that exports, with the C ABI:
//!
//! - `plugin_abi() -> u32`: the interface version, `PLUGIN_ABI`
//! - `plugin_name() -> *const c_char`: its name, a static C string
//! - `plugin_run(input, emit, ctx)`: does its work on the C string
//!   `input`, giving its output to `emit(ctx, text)`
//!
//! plugins/greeter is one.  A C interface works across compilers and
//! languages; Rust's own ABI is not stable between builds.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};

use libloading::Library;

/// The interface's version: plugins made for another are skipped.
const PLUGIN_ABI: u32 = 1;

type AbiFn = unsafe extern "C" fn() -> u32;
type NameFn = unsafe extern "C" fn() -> *const c_char;
type EmitFn = unsafe extern "C" fn(ctx: *mut c_void, text: *const c_char);
type RunFn = unsafe extern "C" fn(input: *const c_char, emit: EmitFn, ctx: *mut c_void);

/// A loaded plugin; its library stays loaded while this lives.
struct Plugin {
    name: String,
    run: RunFn,
    _library: Library,
}

impl Plugin {
    /// Loads the library at `path`: None when it is not a plugin.
    fn load(path: &Path) -> Result<Option<Plugin>, libloading::Error> {
        // Safety: loading a library runs its initialization code, so load
        // only libraries you trust.
        let library = unsafe { Library::new(path)? };
        // Safety: the symbols have the types the interface says.
        let (name, run) = unsafe {
            let Ok(abi) = library.get::<AbiFn>(b"plugin_abi") else { return Ok(None) };
            if abi() != PLUGIN_ABI {
                return Ok(None);
            }
            let name = library.get::<NameFn>(b"plugin_name")?;
            let run = library.get::<RunFn>(b"plugin_run")?;
            (CStr::from_ptr(name()).to_string_lossy().into_owned(), *run)
        };
        Ok(Some(Plugin { name, run, _library: library }))
    }

    /// Runs the plugin on `input`: what it gave back.
    fn run(&self, input: &str) -> String {
        unsafe extern "C" fn emit(ctx: *mut c_void, text: *const c_char) {
            // Safety: ctx is the String `run` passed; text a C string.
            let out = unsafe { &mut *(ctx as *mut String) };
            out.push_str(&unsafe { CStr::from_ptr(text) }.to_string_lossy());
        }
        let mut out = String::new();
        let input = CString::new(input.replace('\0', "")).unwrap_or_default();
        unsafe { (self.run)(input.as_ptr(), emit, &mut out as *mut String as *mut c_void) };
        out
    }
}

/// Whether `path` is named like a dynamic library of this platform.
fn is_library(path: &Path) -> bool {
    path.extension().is_some_and(|x| x == std::env::consts::DLL_EXTENSION)
}

/// The plugins in `dir`.
fn load_all(dir: &Path) -> Vec<Plugin> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| is_library(p)).collect();
    paths.sort();
    let mut plugins = Vec::new();
    for path in paths {
        match Plugin::load(&path) {
            Ok(Some(plugin)) => plugins.push(plugin),
            Ok(None) => {}
            Err(e) => eprintln!("{}: {e}", path.display()),
        }
    }
    plugins
}

fn main() {
    let mut args = std::env::args().skip(1);
    let input = args.next().unwrap_or_else(|| "World".into());
    // By default the program's own folder, where cargo puts the plugins.
    let dir = args.next().map(PathBuf::from).or_else(|| Some(std::env::current_exe().ok()?.parent()?.to_path_buf())).unwrap_or_default();
    let plugins = load_all(&dir);
    if plugins.is_empty() {
        println!("No plugins in {}: `cargo build` builds plugins/greeter there.", dir.display());
    }
    for plugin in &plugins {
        println!("{}: {}", plugin.name, plugin.run(&input));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dynamic_libraries_are_tried() {
        assert!(is_library(Path::new(&format!("greeter.{}", std::env::consts::DLL_EXTENSION))));
        assert!(!is_library(Path::new("greeter.txt")));
        assert!(!is_library(Path::new("greeter")));
    }

    #[test]
    fn a_folder_without_plugins_has_none() {
        assert!(load_all(Path::new("src")).is_empty());
    }
}
