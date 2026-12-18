//! Installed component packages, on the IDE's side: the package's
//! design-time library is built (once per change) and loaded, and each of
//! its classes is registered with a stand-in, [`PackageComponent`], that
//! the designer places, the inspector edits and the `.rfm` writer streams
//! like any component, forwarding to the library through
//! [`ccl::package`]'s C interface.  Programs use the package itself,
//! as a Cargo dependency.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Weak};

use ccl::app::App;
use ccl::component::{Component, ComponentAccess, ComponentBase, ComponentId};
use ccl::controls::{Control, ControlAccess, ControlBase, PaintInfo};
use ccl::graphics::{Canvas, TextMetrics};
use ccl::package::{self, CallFn, FreeFn, Op};
use ccl::reflect::{ErasedHandler, PropError, PropInfo, PropKind, Reflect, Value};
use ccl::types::*;

/// Dropping the window's owner cancels its queued and running package builds.
#[derive(Default)]
pub struct BuildOwner(Arc<()>);

impl BuildOwner {
    pub fn token(&self) -> Weak<()> {
        Arc::downgrade(&self.0)
    }
}

fn build_output(
    cmd: &mut std::process::Command,
    keep_running: impl Fn() -> bool,
) -> std::io::Result<std::process::Output> {
    use std::sync::{Mutex, TryLockError};
    static BUILD: Mutex<()> = Mutex::new(());
    let _guard = loop {
        if !keep_running() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "package build canceled",
            ));
        }
        match BUILD.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::Poisoned(error)) => break error.into_inner(),
            Err(TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    };
    cmd.args(["--jobs", "1"]);
    crate::workflow::process_tree::output_while(cmd, keep_running)
}

/// A package: a crate of components.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageInfo {
    /// The crate's name (`my-widgets`).
    pub name: String,
    pub dir: PathBuf,
    /// The palette page its classes go on (the `.rpk`'s `palette`, else
    /// `[package.metadata.ccl] palette`, else the crate's name).
    pub palette: String,
    pub description: String,
    /// The package file (`gauges.rpk`), when it has one.
    pub rpk: Option<PathBuf>,
    /// The data package (`kind = "data-engines"`): storage engines for the
    /// data components, not components (see [`load_engines`]).
    pub engines: bool,
}

/// The `.rpk` of the package in `dir` (Delphi's `.dpk`): the file the
/// IDE opens and installs, beside the crate's `Cargo.toml`.
pub fn rpk_file(dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_rpk(p))
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Whether `path` is a package file.
pub fn is_rpk(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rpk"))
}

/// The text of a new `.rpk`.
pub fn rpk_text(description: &str, palette: &str) -> String {
    format!(
        "# A Final Forge package (Delphi's .dpk).  Component > Install Package\n\
         # builds it into the IDE; programs use the crate beside it.\n\
         description = {}\n\
         palette = {}\n",
        toml_edit::Value::from(description),
        toml_edit::Value::from(palette)
    )
}

/// What a package says about itself: its `.rpk` (or the folder of one)
/// and its `Cargo.toml`.
pub fn read_package(path: &Path) -> Result<PackageInfo, String> {
    let (dir, rpk) = if is_rpk(path) {
        (
            path.parent().unwrap_or(Path::new(".")).to_path_buf(),
            Some(path.to_path_buf()),
        )
    } else {
        (path.to_path_buf(), rpk_file(path))
    };
    let text = std::fs::read_to_string(dir.join("Cargo.toml"))
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| e.to_string())?;
    let package = doc.get("package");
    let name = package
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .ok_or("the Cargo.toml has no [package] name")?
        .to_string();
    // The name becomes a folder and text of a generated manifest (PKG-17).
    let valid = name.len() <= 64
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !valid {
        return Err(format!("\"{name}\" is not a valid crate name"));
    }
    let rpk_doc = match &rpk {
        Some(f) => Some(
            std::fs::read_to_string(f)
                .map_err(|e| format!("{}: {e}", f.display()))?
                .parse::<toml_edit::DocumentMut>()
                .map_err(|e| format!("{}: {e}", f.display()))?,
        ),
        None => None,
    };
    let from_rpk = |key: &str| {
        rpk_doc
            .as_ref()
            .and_then(|d| d.get(key))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let metadata = package
        .and_then(|p| p.get("metadata"))
        .and_then(|m| m.get("ccl"))
        .and_then(|r| r.get("palette"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let palette = from_rpk("palette")
        .or(metadata)
        .unwrap_or_else(|| name.clone());
    let description = from_rpk("description")
        .or_else(|| {
            package
                .and_then(|p| p.get("description"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let engines = from_rpk("kind").as_deref() == Some("data-engines");
    Ok(PackageInfo {
        name,
        dir,
        palette,
        description,
        rpk,
        engines,
    })
}

/// A Rust identifier for crate `name` (`my-widgets` is `my_widgets`).
pub fn crate_ident(name: &str) -> String {
    name.replace('-', "_")
}

/// Where the design-time library of `pkg` is built.
pub fn design_dir(root: &Path, pkg: &PackageInfo) -> PathBuf {
    root.join(crate_ident(&pkg.name))
}

/// Writes the design-time library's crate for `pkg` in `dir`: a
/// `cdylib` of the package and this CCL, exporting the package
/// interface.
pub fn write_design_crate(dir: &Path, pkg: &PackageInfo) -> std::io::Result<()> {
    std::fs::create_dir_all(dir.join("src"))?;
    let ccl = super::codegen::ccl_crate_dir(&super::codegen::ccl_path());
    let quote = |s: &str| toml_edit::Value::from(s.replace('\\', "/")).to_string();
    let bad_path = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the package folder is not valid text",
        )
    };
    let pkg_dir = quote(pkg.dir.to_str().ok_or_else(bad_path)?);
    let ccl = quote(&ccl);
    let manifest = format!(
        r#"# Made by Final Forge: the design-time library of {name}.
[package]
name = "ccl-design-{ident}"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
ccl = {{ path = {ccl}, default-features = false, features = ["prop-meta"] }}
{name} = {{ path = {pkg_dir} }}

# The package's CCL is this one, wherever it says it comes from.
[patch.crates-io]
ccl = {{ path = {ccl} }}

[workspace]
"#,
        name = pkg.name,
        ident = crate_ident(&pkg.name),
    );
    std::fs::write(dir.join("Cargo.toml"), manifest)?;
    std::fs::write(
        dir.join("src").join("lib.rs"),
        format!(
            "//! Made by Final Forge.\nccl::design_package!({}::register_classes);\n",
            crate_ident(&pkg.name)
        ),
    )
}

/// The build folder all design-time libraries share (CCL is built once
/// for them all, not once per package).
fn design_target(dir: &Path) -> PathBuf {
    dir.parent().unwrap_or(dir).join("target")
}

/// Where the design-time library of `pkg` is once built.
pub fn design_library(root: &Path, pkg: &PackageInfo) -> PathBuf {
    let name = format!("ccl_design_{}", crate_ident(&pkg.name));
    let file = if cfg!(windows) {
        format!("{name}.dll")
    } else if cfg!(target_os = "macos") {
        format!("lib{name}.dylib")
    } else {
        format!("lib{name}.so")
    };
    design_target(&design_dir(root, pkg))
        .join("debug")
        .join(file)
}

/// Builds the design-time library in `dir` (`cargo build`, on the calling
/// thread): the library's path.
pub fn build_design_crate(dir: &Path) -> Result<PathBuf, String> {
    build_design_crate_while(dir, || true)
}

pub fn build_design_crate_while(
    dir: &Path,
    keep_running: impl Fn() -> bool,
) -> Result<PathBuf, String> {
    let mut cmd = std::process::Command::new(super::toolchain::cargo_command());
    cmd.args(["build", "--message-format=short", "--color=never"])
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", design_target(dir));
    crate::workflow::hide_console(&mut cmd);
    // The build (cargo, rustc, build scripts) ends with the IDE.
    let out =
        build_output(&mut cmd, keep_running).map_err(|e| format!("could not start cargo: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err
            .lines()
            .filter(|l| l.contains("error"))
            .take(6)
            .collect::<Vec<_>>()
            .join("\n");
        return Err(if first.is_empty() {
            err.into_owned()
        } else {
            first
        });
    }
    let name = std::fs::read_to_string(dir.join("Cargo.toml"))
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.strip_prefix("name = \"")
                    .map(|n| n.trim_end_matches('"').replace('-', "_"))
            })
        })
        .ok_or("no package name")?;
    let file = if cfg!(windows) {
        format!("{name}.dll")
    } else if cfg!(target_os = "macos") {
        format!("lib{name}.dylib")
    } else {
        format!("lib{name}.so")
    };
    let built = design_target(dir).join("debug").join(file);
    built
        .exists()
        .then_some(built)
        .ok_or_else(|| "cargo built no library".into())
}

// ---------------------------------------------------------------------------
// The data package
// ---------------------------------------------------------------------------

/// The data package Final Forge loads unless told not to: the storage
/// engines of the data components (`packages/data` of this CCL).
pub fn data_package_dir() -> PathBuf {
    PathBuf::from(super::codegen::ccl_path())
        .join("packages")
        .join("data")
}

thread_local! {
    /// Why the data package's engines are not loaded (not found, failed to load, uninstalled,
    /// still building); `None` once they are.
    static DATA_PROBLEM: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Records why the data package is not loaded (`None`: it is).
pub fn set_data_package_problem(problem: Option<String>) {
    DATA_PROBLEM.with(|p| *p.borrow_mut() = problem);
}

/// Why the data package is not loaded, as recorded by [`set_data_package_problem`].
pub fn data_package_problem() -> Option<String> {
    DATA_PROBLEM.with(|p| p.borrow().clone())
}

/// The data package Final Forge loads by default: [`data_package_in`] for this executable.
pub fn data_package() -> Result<PackageInfo, String> {
    let exe = std::env::current_exe().ok();
    data_package_in(&data_package_dir(), exe.as_deref().and_then(Path::parent))
}

/// The data package of a Final Forge in `exe_dir` whose CCL keeps it in `source`: the package
/// there, else the library shipped beside the executable.  A Final Forge run away from the CCL it
/// was built from (a cross-build, a copied folder) has no `source`, but its library still loads.
pub fn data_package_in(source: &Path, exe_dir: Option<&Path>) -> Result<PackageInfo, String> {
    let missing = match read_package(source) {
        Ok(pkg) => return Ok(pkg),
        Err(e) => e,
    };
    let shipped = PackageInfo {
        name: "ccl-data".into(),
        dir: source.to_path_buf(),
        palette: "Data Access".into(),
        description: "The data components' storage engines.".into(),
        rpk: None,
        engines: true,
    };
    if exe_dir.is_some_and(|d| engines_beside(d, &shipped).is_some()) {
        return Ok(shipped);
    }
    Err(format!(
        "{} is not beside Final Forge and the data package's source is not there ({missing}). \
         Reinstall Final Forge, or set CCL_PATH to a CCL checkout and use Component > Rebuild Packages.",
        library_file(&shipped)
    ))
}

/// The component packages installed by default (like the data package),
/// each in `packages/<name>` beside CCL: Python4Rust, the Net package
/// (REST and other service components) and the Charts package.  Settings remember the ones
/// uninstalled (`<name>_package=off`).
pub const DEFAULT_PACKAGES: &[&str] = &["python", "net", "charts"];

/// The folder of the default package `name` (one of [`DEFAULT_PACKAGES`]).
pub fn default_package_dir(name: &str) -> PathBuf {
    PathBuf::from(super::codegen::ccl_path())
        .join("packages")
        .join(name)
}

/// The default package whose folder is `dir`, if it is one.
pub fn default_package_of(dir: &Path) -> Option<&'static str> {
    DEFAULT_PACKAGES
        .iter()
        .copied()
        .find(|n| super::workspace::same_path(dir, &default_package_dir(n)))
}

/// The design-time library of `pkg` built beside Final Forge itself (a
/// package that ships prebuilt), if it is.
pub fn design_library_beside_exe(pkg: &PackageInfo) -> Option<PathBuf> {
    let name = format!("ccl_design_{}", crate_ident(&pkg.name));
    let file = if cfg!(windows) {
        format!("{name}.dll")
    } else if cfg!(target_os = "macos") {
        format!("lib{name}.dylib")
    } else {
        format!("lib{name}.so")
    };
    let exe = std::env::current_exe().ok()?;
    crate::sysdeps::bundle_dirs(exe.parent()?)
        .into_iter()
        .map(|d| d.join(&file))
        .find(|p| p.exists())
}

/// The file name of a package's library (`ccl_data.dll`).
fn library_file(pkg: &PackageInfo) -> String {
    let name = crate_ident(&pkg.name);
    if cfg!(windows) {
        format!("{name}.dll")
    } else if cfg!(target_os = "macos") {
        format!("lib{name}.dylib")
    } else {
        format!("lib{name}.so")
    }
}

/// The engines library built beside Final Forge itself (`final-forge.cmd`
/// builds it there), if it is.
pub fn engines_beside_exe(pkg: &PackageInfo) -> Option<PathBuf> {
    engines_beside(std::env::current_exe().ok()?.parent()?, pkg)
}

/// [`engines_beside_exe`] for a Final Forge in `exe_dir`.
pub fn engines_beside(exe_dir: &Path, pkg: &PackageInfo) -> Option<PathBuf> {
    let file = library_file(pkg);
    crate::sysdeps::bundle_dirs(exe_dir)
        .into_iter()
        .map(|d| d.join(&file))
        .find(|p| p.exists())
}

/// Where Final Forge builds the engines library of `pkg` itself.
pub fn engines_library(root: &Path, pkg: &PackageInfo) -> PathBuf {
    root.join("target").join("release").join(library_file(pkg))
}

/// Builds the engines library (`cargo build --release`, on the calling
/// thread): its path.
pub fn build_engines(root: &Path, pkg: &PackageInfo) -> Result<PathBuf, String> {
    build_engines_while(root, pkg, || true)
}

pub fn build_engines_while(
    root: &Path,
    pkg: &PackageInfo,
    keep_running: impl Fn() -> bool,
) -> Result<PathBuf, String> {
    let mut cmd = std::process::Command::new(super::toolchain::cargo_command());
    cmd.args([
        "build",
        "--release",
        "--message-format=short",
        "--color=never",
        "--manifest-path",
    ])
    .arg(pkg.dir.join("Cargo.toml"))
    .current_dir(&pkg.dir)
    .env("CARGO_TARGET_DIR", root.join("target"));
    crate::workflow::hide_console(&mut cmd);
    // The build (cargo, rustc, build scripts) ends with the IDE.
    let out =
        build_output(&mut cmd, keep_running).map_err(|e| format!("could not start cargo: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err
            .lines()
            .filter(|l| l.contains("error"))
            .take(6)
            .collect::<Vec<_>>()
            .join("\n");
        return Err(if first.is_empty() {
            err.into_owned()
        } else {
            first
        });
    }
    let built = engines_library(root, pkg);
    built
        .exists()
        .then_some(built)
        .ok_or_else(|| "cargo built no library".into())
}

/// Loads the engines library at `path` (a copy of it, so it can be built
/// again while Final Forge runs) and gives its engines to the data
/// components: their names.
pub fn load_engines(path: &Path, pkg: &PackageInfo, copies: &Path) -> Result<Vec<String>, String> {
    let (lib, copy) = match take_staged(path, true) {
        Some(staged) => staged?,
        None => stage_engines(path, pkg, copies)?,
    };
    // SAFETY: the data package, built from `data_engines_package!`; its
    // interface version is checked before anything else is called.
    let (abi, call, free) = unsafe {
        let abi: libloading::Symbol<ccl::db::bridge::AbiFn> = lib
            .get(b"ccl_db_abi")
            .map_err(|e| format!("{}: not a data package ({e})", path.display()))?;
        let call: libloading::Symbol<ccl::db::bridge::CallFn> =
            lib.get(b"ccl_db_call").map_err(|e| e.to_string())?;
        let free: libloading::Symbol<ccl::db::bridge::FreeFn> =
            lib.get(b"ccl_db_free").map_err(|e| e.to_string())?;
        (abi(), *call, *free)
    };
    let _ = copy;
    if abi != ccl::db::bridge::ABI {
        return Err(format!(
            "{} was built for another Final Forge (interface {abi}, this one {})",
            pkg.name,
            ccl::db::bridge::ABI
        ));
    }
    // Never unloaded (until Final Forge exits): the engines' threads and the
    // databases it keeps open would not survive that.
    std::mem::forget(lib);
    // SAFETY: as above, and the library stays loaded.
    let remote = unsafe { ccl::db::bridge::Remote::new(call, free, Box::new(())) }?;
    let names = ccl::db::engine::Engines::names(&remote);
    ccl::db::engine::install(&pkg.name, Rc::new(remote));
    Ok(names)
}

/// A library copied and opened ahead of its use ([`prefetch_design`],
/// [`prefetch_engines`]): the copy and the load are the slow part of
/// loading a package (the data package is large), and need
/// no UI thread.
type Staged = Result<(libloading::Library, PathBuf), String>;

/// A library being staged, by (path, is the engines library), and where its result comes.
type Staging = ((PathBuf, bool), std::sync::mpsc::Receiver<Staged>);

/// Libraries being staged on background threads.
static STAGED: std::sync::Mutex<Vec<Staging>> = std::sync::Mutex::new(Vec::new());

/// The staged load of `path`, waiting for it when it is still running;
/// `None` when nothing was staged for it (or it was used already).
fn take_staged(path: &Path, engines: bool) -> Option<Staged> {
    let rx = {
        let mut all = STAGED.lock().unwrap_or_else(|e| e.into_inner());
        let i = all
            .iter()
            .position(|((p, e), _)| *e == engines && p == path)?;
        all.remove(i).1
    };
    rx.recv().ok()
}

/// Starts copying and opening the design-time library at `path` on a
/// background thread; [`Library::load`] then finds it ready.
pub fn prefetch_design(path: PathBuf) {
    prefetch(path.clone(), false, move || stage_design(&path));
}

/// As [`prefetch_design`] for the engines library at `path` of package
/// `pkg`, copied under `copies`.
pub fn prefetch_engines(path: PathBuf, pkg: PackageInfo, copies: PathBuf) {
    prefetch(path.clone(), true, move || {
        stage_engines(&path, &pkg, &copies)
    });
}

fn prefetch(path: PathBuf, engines: bool, work: impl FnOnce() -> Staged + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let mut all = STAGED.lock().unwrap_or_else(|e| e.into_inner());
        if all.iter().any(|((p, e), _)| *e == engines && *p == path) {
            return;
        }
        all.push(((path, engines), rx));
    }
    // A thread that cannot start leaves the receiver without a sender: `take_staged` gives `None` then.
    if std::thread::Builder::new()
        .name("package-prefetch".into())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .is_err()
    {
        // Nothing staged.
    }
}

fn stage_engines(path: &Path, pkg: &PackageInfo, copies: &Path) -> Staged {
    std::fs::create_dir_all(copies).map_err(|e| format!("{}: {e}", copies.display()))?;
    // Copies of earlier runs (those still loaded elsewhere stay).
    let stem = crate_ident(&pkg.name);
    for old in std::fs::read_dir(copies).into_iter().flatten().flatten() {
        if old
            .file_name()
            .to_string_lossy()
            .starts_with(&format!("{stem}-"))
        {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let copy = copies.join(format!(
        "{stem}-{stamp}.{}",
        path.extension().unwrap_or_default().to_string_lossy()
    ));
    std::fs::copy(path, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
    // SAFETY: the data package, built from `data_engines_package!`.
    let lib = unsafe { libloading::Library::new(&copy) }
        .map_err(|e| format!("{}: {e}", copy.display()))?;
    Ok((lib, copy))
}

/// Copies the design-time library at `path` (so it can be built again
/// while Final Forge runs) and opens the copy.
fn stage_design(path: &Path) -> Staged {
    let (stem, ext) = (
        path.file_stem().unwrap_or_default().to_string_lossy(),
        path.extension().unwrap_or_default().to_string_lossy(),
    );
    // Copies of earlier loads, `<stem>-<stamp>.<ext>` (those still loaded stay).
    if let Some(dir) = path.parent() {
        for old in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = old.file_name().to_string_lossy().into_owned();
            let stamp = name
                .strip_prefix(&format!("{stem}-"))
                .and_then(|r| r.strip_suffix(&format!(".{ext}")));
            if stamp.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                && old.path() != path
            {
                let _ = std::fs::remove_file(old.path());
            }
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let copy = path.with_file_name(format!("{stem}-{stamp}.{ext}"));
    std::fs::copy(path, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
    // SAFETY: a library Final Forge built from `design_package!`.
    let lib = unsafe { libloading::Library::new(&copy) }
        .map_err(|e| format!("{}: {e}", copy.display()))?;
    Ok((lib, copy))
}

// ---------------------------------------------------------------------------
// A loaded library
// ---------------------------------------------------------------------------

/// A package's loaded design-time library.
pub struct Library {
    pub package: PackageInfo,
    _lib: libloading::Library,
    call: CallFn,
    free: FreeFn,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library")
            .field("package", &self.package.name)
            .finish()
    }
}

extern "C" fn measure(ctx: *mut c_void, text: *const c_char, font: *const c_char) -> u64 {
    // SAFETY: `ctx` is the `&&dyn TextMetrics` `Library::call_measured` passed.
    let m: &&dyn TextMetrics = unsafe { &*(ctx as *const &dyn TextMetrics) };
    let (text, font) = unsafe {
        (
            CStr::from_ptr(text).to_string_lossy(),
            CStr::from_ptr(font).to_string_lossy(),
        )
    };
    let s = m.text_extent(&text, &package::parse_font(&font));
    u64::from(s.cx.max(0) as u32) | (u64::from(s.cy.max(0) as u32) << 32)
}

impl Library {
    /// Loads the library at `path` (a copy of it, so it can be built again
    /// while Final Forge runs).
    pub fn load(path: &Path, package: PackageInfo) -> Result<Rc<Library>, String> {
        let (lib, _copy) = match take_staged(path, false) {
            Some(staged) => staged?,
            None => stage_design(path)?,
        };
        // SAFETY: a library Final Forge built from `design_package!`.
        let (abi, call, free) = unsafe {
            let abi: libloading::Symbol<package::AbiFn> =
                lib.get(b"ccl_pkg_abi").map_err(|e| e.to_string())?;
            let call: libloading::Symbol<CallFn> =
                lib.get(b"ccl_pkg_call").map_err(|e| e.to_string())?;
            let free: libloading::Symbol<FreeFn> =
                lib.get(b"ccl_pkg_free").map_err(|e| e.to_string())?;
            (abi(), *call, *free)
        };
        if abi != package::ABI {
            return Err(format!(
                "{} was built for another Final Forge (interface {abi}, this one {})",
                package.name,
                package::ABI
            ));
        }
        Ok(Rc::new(Library {
            package,
            _lib: lib,
            call,
            free,
        }))
    }

    fn call_measured(
        &self,
        op: Op,
        handle: u64,
        a: &str,
        b: &str,
        m: Option<&dyn TextMetrics>,
    ) -> Option<String> {
        let (a, b) = (
            CString::new(a).unwrap_or_default(),
            CString::new(b).unwrap_or_default(),
        );
        let ctx = m.as_ref().map_or(std::ptr::null_mut(), |m| {
            m as *const &dyn TextMetrics as *mut c_void
        });
        // SAFETY: the interface `design_package!` exports.
        let p = unsafe {
            (self.call)(
                op as u32,
                handle,
                a.as_ptr(),
                b.as_ptr(),
                m.map(|_| measure as package::MeasureFn),
                ctx,
            )
        };
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { (self.free)(p) };
        Some(s)
    }

    pub fn call(&self, op: Op, handle: u64, a: &str, b: &str) -> Option<String> {
        self.call_measured(op, handle, a, b, None)
    }

    /// `(class, Rust type, is a control)` of each class of the package.
    pub fn classes(&self) -> Vec<(String, String, bool)> {
        self.call(Op::Classes, 0, "", "")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                Some((
                    f.next()?.to_string(),
                    f.next()?.to_string(),
                    f.next()? == "1",
                ))
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// The installed packages
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ClassEntry {
    lib: Rc<Library>,
    class: &'static str,
    type_path: &'static str,
    control: bool,
}

thread_local! {
    static CLASSES: RefCell<HashMap<String, ClassEntry>> = RefCell::new(HashMap::new());
    /// `(class, event)` (lower case) to its argument type, as the
    /// library reported it.
    static EVENT_ARGS: RefCell<HashMap<(String, String), &'static str>> = RefCell::new(HashMap::new());
    /// The names and values the libraries reported, leaked once each.
    static INTERNED: RefCell<std::collections::HashSet<&'static str>> = RefCell::new(std::collections::HashSet::new());
}

/// `s` as a `&'static str`, leaked only the first time it is seen
/// (property names and enumeration values are asked for again and again:
/// on every component made, every inspector refresh, every `.rfm` lint).
fn intern(s: &str) -> &'static str {
    INTERNED.with(|set| {
        let mut set = set.borrow_mut();
        if let Some(&k) = set.get(s) {
            return k;
        }
        let k: &'static str = Box::leak(s.to_string().into_boxed_str());
        set.insert(k);
        k
    })
}

/// Registers the classes of `lib` with `app` (constructing stand-ins);
/// their names.
pub fn install(app: &mut App, lib: &Rc<Library>) -> Vec<String> {
    let mut names = Vec::new();
    for (class, type_path, control) in lib.classes() {
        let entry = ClassEntry {
            lib: lib.clone(),
            class: Box::leak(class.clone().into_boxed_str()),
            type_path: Box::leak(type_path.into_boxed_str()),
            control,
        };
        let e = entry.clone();
        app.classes.register_with(
            &class,
            Some(entry.type_path),
            Rc::new(move || Box::new(PackageComponent::new(&e)) as Box<dyn Component>),
        );
        CLASSES.with(|c| c.borrow_mut().insert(class.to_ascii_lowercase(), entry));
        names.push(class);
    }
    names
}

/// Forgets the classes of package `name`.
pub fn uninstall(app: &mut App, name: &str) -> Vec<String> {
    let gone: Vec<String> = CLASSES
        .with(|c| {
            c.borrow()
                .iter()
                .filter(|(_, e)| e.lib.package.name == name)
                .map(|(k, e)| (k.clone(), e.class.to_string()))
                .collect::<Vec<_>>()
        })
        .into_iter()
        .map(|(k, class)| {
            CLASSES.with(|c| c.borrow_mut().remove(&k));
            app.classes.unregister(&class);
            class
        })
        .collect();
    gone
}

/// The package a class comes from, if it comes from one.
pub fn package_of(class: &str) -> Option<PackageInfo> {
    CLASSES.with(|c| {
        c.borrow()
            .get(&class.to_ascii_lowercase())
            .map(|e| e.lib.package.clone())
    })
}

/// An event's argument type for a package class (`None`: not one).
pub fn event_args(class: &str, event: &str) -> Option<&'static str> {
    // The library says (a package registers its own argument types);
    // before an instance was made, `()`.
    package_of(class)?;
    Some(
        EVENT_ARGS
            .with(|m| {
                m.borrow()
                    .get(&(class.to_ascii_lowercase(), event.to_ascii_lowercase()))
                    .copied()
            })
            .unwrap_or("()"),
    )
}

// ---------------------------------------------------------------------------
// The stand-in
// ---------------------------------------------------------------------------

/// A sub-object (`Font`, ...) of a package component that the IDE does
/// not hold itself: its properties are the library's.
struct Remote {
    lib: Rc<Library>,
    handle: u64,
    prefix: String,
    props: Vec<PropInfo>,
    subs: Vec<(String, Remote)>,
    /// `(event, argument type)` of the component's events.
    event_args: Vec<(String, String)>,
    /// The library's property metadata (`#[meta(..)]`, `editor = ..`).
    metas: Vec<(String, ccl::reflect::PropMeta)>,
    /// The items of collection properties (`Series[3]`), made when first asked for
    /// (their properties are the library's too); never removed while the Remote lives.
    items: RefCell<HashMap<String, Box<Remote>>>,
}

impl Remote {
    fn new(lib: &Rc<Library>, handle: u64, prefix: &str) -> Remote {
        let mut event_args_found: Vec<(String, String)> = Vec::new();
        let props: Vec<PropInfo> = lib
            .call(Op::Props, handle, prefix, "")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let name = intern(f.next()?);
                let kind = package::parse_kind(f.next()?)?;
                let stored = f.next() != Some("0");
                if kind == PropKind::Event
                    && let Some(args) = f.next().filter(|a| !a.is_empty())
                {
                    event_args_found.push((name.to_string(), args.to_string()));
                }
                Some(PropInfo { name, kind, stored })
            })
            .collect();
        let subs = props
            .iter()
            .filter(|p| p.kind == PropKind::Object)
            .map(|p| {
                (
                    p.name.to_string(),
                    Remote::new(lib, handle, &Remote::join(prefix, p.name)),
                )
            })
            .collect();
        // A library built before property metadata answers nothing.
        let metas = lib
            .call(Op::Meta, handle, prefix, "")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| package::parse_meta_line(l, &mut |s| intern(s)))
            .collect();
        Remote {
            lib: lib.clone(),
            handle,
            prefix: prefix.to_string(),
            props,
            subs,
            event_args: event_args_found,
            metas,
            items: RefCell::new(HashMap::new()),
        }
    }
    /// The Remote of item `index` of collection property `name`.
    fn item(&self, name: &str, index: usize) -> Option<*mut Remote> {
        if !self
            .props
            .iter()
            .any(|p| p.kind == PropKind::Collection && p.name.eq_ignore_ascii_case(name))
        {
            return None;
        }
        let key = format!(
            "{}[{index}]",
            self.props
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name))?
                .name
        );
        let mut m = self.items.borrow_mut();
        if !m.contains_key(&key) {
            m.insert(
                key.clone(),
                Box::new(Remote::new(
                    &self.lib,
                    self.handle,
                    &Remote::join(&self.prefix, &key),
                )),
            );
        }
        m.get_mut(&key).map(|b| &mut **b as *mut Remote)
    }
    fn join(prefix: &str, name: &str) -> String {
        if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}.{name}")
        }
    }
    fn get(&self, name: &str) -> Option<Value> {
        let text = self
            .lib
            .call(Op::Get, self.handle, &Remote::join(&self.prefix, name), "")?;
        ccl::rfm::parse_value(&text).ok()
    }
    fn set(&self, name: &str, v: &Value) -> Result<(), PropError> {
        match self.lib.call(
            Op::Set,
            self.handle,
            &Remote::join(&self.prefix, name),
            &ccl::rfm::value_text(v),
        ) {
            Some(e) if e.starts_with('!') => Err(PropError::Invalid(e[1..].to_string())),
            _ => Ok(()),
        }
    }
}

impl Reflect for Remote {
    fn props(&self, out: &mut Vec<PropInfo>) {
        out.extend(self.props.iter().cloned());
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        self.props
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(name))
            .then(|| self.get(name))
            .flatten()
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        self.set(name, &value)
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        let lines = self.lib.call(
            Op::EnumValues,
            self.handle,
            &Remote::join(&self.prefix, name),
            "",
        )?;
        Some(lines.lines().map(intern).collect())
    }
    fn prop_meta(&self, name: &str) -> Option<ccl::reflect::PropMeta> {
        self.metas
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, m)| *m)
    }
    fn sub_object(&self, name: &str) -> Option<&dyn Reflect> {
        self.subs
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, r)| r as &dyn Reflect)
    }
    fn collection_item(&self, name: &str, index: usize) -> Option<&dyn Reflect> {
        // SAFETY: the item is boxed and never removed or moved while `self` lives.
        self.item(name, index)
            .map(|p| unsafe { &*p as &dyn Reflect })
    }
    fn collection_item_mut(&mut self, name: &str, index: usize) -> Option<&mut dyn Reflect> {
        // SAFETY: as above; `&mut self` makes the access exclusive.
        self.item(name, index)
            .map(|p| unsafe { &mut *p as &mut dyn Reflect })
    }
    fn sub_object_mut(&mut self, name: &str) -> Option<&mut dyn Reflect> {
        self.subs
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, r)| r as &mut dyn Reflect)
    }
}

/// A package class in the IDE: its control base (position, size, font,
/// ...) is the IDE's, its own properties and painting the library's.
pub struct PackageComponent {
    ctl: ControlBase,
    class: &'static str,
    control: bool,
    remote: Remote,
    /// Handler names of the library's events (bound in programs).
    events: HashMap<String, Option<String>>,
    /// The library's component references (`DataSet = MemDataSet1`): the
    /// library's own application has none of the form's components, so the
    /// IDE holds them (streamed to the `.rfm`, resolved in programs).
    refs: HashMap<String, Value>,
}

impl std::fmt::Debug for PackageComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PackageComponent")
            .field("class", &self.class)
            .finish()
    }
}

impl PackageComponent {
    fn new(e: &ClassEntry) -> PackageComponent {
        let handle = e
            .lib
            .call(Op::Create, 0, e.class, "")
            .and_then(|h| h.parse().ok())
            .unwrap_or(u64::MAX);
        let remote = Remote::new(&e.lib, handle, "");
        EVENT_ARGS.with(|m| {
            let mut m = m.borrow_mut();
            for (event, args) in &remote.event_args {
                m.entry((e.class.to_ascii_lowercase(), event.to_ascii_lowercase()))
                    .or_insert_with(|| Box::leak(args.clone().into_boxed_str()));
            }
        });
        let mut me = PackageComponent {
            ctl: ControlBase::with_size(80, 24),
            class: e.class,
            control: e.control,
            remote,
            events: HashMap::new(),
            refs: HashMap::new(),
        };
        // The library's defaults for what the IDE holds (size, caption, ...).
        let local: Vec<PropInfo> = me.local_props();
        for p in local
            .iter()
            .filter(|p| p.stored && p.kind != PropKind::Event && p.kind != PropKind::Object)
        {
            if me.remote.props.iter().any(|r| r.name == p.name)
                && let Some(v) = me.remote.get(p.name)
            {
                let _ = me.local_mut().set_prop(p.name, v);
            }
        }
        me
    }
    fn local(&self) -> &dyn Reflect {
        if self.control {
            &self.ctl
        } else {
            &self.ctl.base
        }
    }
    fn local_mut(&mut self) -> &mut dyn Reflect {
        if self.control {
            &mut self.ctl
        } else {
            &mut self.ctl.base
        }
    }
    fn local_props(&self) -> Vec<PropInfo> {
        let mut v = Vec::new();
        self.local().props(&mut v);
        v
    }
    fn is_local(&self, name: &str) -> bool {
        self.local_props()
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(name))
    }
    fn remote_kind(&self, name: &str) -> Option<PropKind> {
        self.remote
            .props
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .map(|p| p.kind)
    }
}

impl Drop for PackageComponent {
    fn drop(&mut self) {
        self.remote
            .lib
            .call(Op::Destroy, self.remote.handle, "", "");
    }
}

impl ComponentAccess for PackageComponent {
    fn base(&self) -> &ComponentBase {
        &self.ctl.base
    }
    fn base_mut(&mut self) -> &mut ComponentBase {
        &mut self.ctl.base
    }
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn as_component_mut(&mut self) -> &mut dyn Component {
        self
    }
    fn as_component(&self) -> &dyn Component {
        self
    }
    fn as_control(&self) -> Option<&dyn Control> {
        if self.control { Some(self) } else { None }
    }
    fn as_control_mut(&mut self) -> Option<&mut dyn Control> {
        if self.control { Some(self) } else { None }
    }
}

impl ControlAccess for PackageComponent {
    fn ctl(&self) -> &ControlBase {
        &self.ctl
    }
    fn ctl_mut(&mut self) -> &mut ControlBase {
        &mut self.ctl
    }
}

impl Component for PackageComponent {
    /// The library's design-time verbs (`id`, caption).
    fn design_verbs(&self) -> Vec<(String, String)> {
        self.remote
            .lib
            .call(Op::Verbs, self.remote.handle, "", "")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                l.split_once('\t')
                    .map(|(i, c)| (package::unescape(i), package::unescape(c)))
            })
            .collect()
    }
    fn design_verb(&mut self, id: &str, choice: &str) -> Option<ccl::component::DesignVerbReply> {
        package::decode_reply(
            &self
                .remote
                .lib
                .call(Op::Verb, self.remote.handle, id, choice)?,
        )
    }
}

impl Reflect for PackageComponent {
    fn props(&self, out: &mut Vec<PropInfo>) {
        self.local().props(out);
        for p in &self.remote.props {
            if !out.iter().any(|q| q.name.eq_ignore_ascii_case(p.name)) {
                out.push(p.clone());
            }
        }
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        if self.is_local(name) {
            return self.local().get_prop(name);
        }
        match self.remote_kind(name)? {
            PropKind::Event => Some(Value::Method(
                self.events
                    .get(&name.to_ascii_lowercase())
                    .cloned()
                    .flatten(),
            )),
            PropKind::Ref => Some(
                self.refs
                    .get(&name.to_ascii_lowercase())
                    .cloned()
                    .unwrap_or(Value::Ref(None)),
            ),
            _ => self.remote.get(name),
        }
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        if self.is_local(name) {
            // The library paints from its own copy too (a caption, a font).
            if self
                .remote_kind(name)
                .is_some_and(|k| k != PropKind::Event && k != PropKind::Ref)
            {
                let _ = self.remote.set(name, &value);
            }
            self.ctl.mark_dirty(ccl::controls::Dirty::PAINT);
            return self.local_mut().set_prop(name, value);
        }
        match self.remote_kind(name) {
            Some(PropKind::Event) => {
                let handler = match value {
                    Value::Method(m) => m,
                    Value::Ident(s) | Value::Str(s) if !s.is_empty() => Some(s),
                    _ => None,
                };
                self.events.insert(name.to_ascii_lowercase(), handler);
                Ok(())
            }
            Some(PropKind::Ref) => {
                self.refs.insert(name.to_ascii_lowercase(), value);
                Ok(())
            }
            Some(_) => {
                self.ctl.mark_dirty(ccl::controls::Dirty::PAINT);
                self.remote.set(name, &value)
            }
            None => Err(PropError::NoSuchProperty(name.to_string())),
        }
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        if self.is_local(name) {
            self.local().enum_values(name)
        } else {
            self.remote.enum_values(name)
        }
    }
    fn prop_meta(&self, name: &str) -> Option<ccl::reflect::PropMeta> {
        if self.is_local(name) {
            None
        } else {
            self.remote.prop_meta(name)
        }
    }
    fn sub_object(&self, name: &str) -> Option<&dyn Reflect> {
        self.local()
            .sub_object(name)
            .or_else(|| self.remote.sub_object(name))
    }
    fn collection_item(&self, name: &str, index: usize) -> Option<&dyn Reflect> {
        self.remote.collection_item(name, index)
    }
    fn collection_item_mut(&mut self, name: &str, index: usize) -> Option<&mut dyn Reflect> {
        self.remote.collection_item_mut(name, index)
    }
    fn sub_object_mut(&mut self, name: &str) -> Option<&mut dyn Reflect> {
        if self.local().sub_object(name).is_some() {
            return self.local_mut().sub_object_mut(name);
        }
        self.remote.sub_object_mut(name)
    }
    fn bind_event(&mut self, name: &str, _handler: ErasedHandler) -> Result<(), PropError> {
        // The IDE never runs a package's events.
        if self.remote_kind(name) == Some(PropKind::Event)
            || self
                .local()
                .prop_list()
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(name))
        {
            Ok(())
        } else {
            Err(PropError::NoSuchProperty(name.to_string()))
        }
    }
}

impl Control for PackageComponent {
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let s = self.remote.lib.call_measured(
            Op::PreferredSize,
            self.remote.handle,
            "",
            "",
            Some(m),
        )?;
        let mut it = s.split(' ').filter_map(|v| v.parse().ok());
        Some(Size::new(it.next()?, it.next()?))
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let look = format!(
            "{} {} {} {} {}\t{}",
            self.ctl.width(),
            self.ctl.height(),
            u8::from(info.enabled),
            u8::from(info.focused),
            info.color.to_rfm(),
            package::escape(&package::font_text(&info.font))
        );
        let commands = {
            let metrics: &dyn TextMetrics = &*c;
            self.remote
                .lib
                .call_measured(Op::Paint, self.remote.handle, &look, "", Some(metrics))
        };
        match commands {
            Some(cmds) if !cmds.starts_with('!') => package::replay(&cmds, c),
            _ => {
                // The library failed: show where the control is.
                let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
                c.fill_rect(r, Color::WINDOW);
                c.frame_rect(r, Color::GRAY);
                c.text_rect(
                    r,
                    self.class,
                    &info.font,
                    Color::GRAY_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }
    }
}

/// `object Name: TClass` lines of an `.rfm`: the packages its classes
/// come from.
pub fn packages_used(rfm_text: &str) -> Vec<PackageInfo> {
    let mut out: Vec<PackageInfo> = Vec::new();
    for l in rfm_text.lines() {
        let Some((head, class)) = l.trim_start().split_once(':') else {
            continue;
        };
        if !["object", "inherited", "inline"]
            .iter()
            .any(|k| head.trim_start().starts_with(k))
        {
            continue;
        }
        if let Some(p) = package_of(class.trim().split(['[', ' ']).next().unwrap_or_default())
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// `manifest` with `packages` as path dependencies (each added once), or
/// `None` when it has them all.
pub fn with_package_dependencies(manifest: &str, packages: &[PackageInfo]) -> Option<String> {
    let mut doc = crate::codegen::parse_manifest(manifest)?;
    let deps = doc
        .entry("dependencies")
        .or_insert(toml_edit::table())
        .as_table_like_mut()?;
    let mut changed = false;
    for p in packages {
        if deps.get(&p.name).is_none() {
            let mut t = toml_edit::InlineTable::new();
            t.insert("path", p.dir.to_string_lossy().replace('\\', "/").into());
            deps.insert(
                &p.name,
                toml_edit::Item::Value(toml_edit::Value::InlineTable(t)),
            );
            changed = true;
        }
    }
    changed.then(|| crate::codegen::toml_roundtrip(manifest, &doc))
}

/// The id of a package component's library handle (tests).
pub fn handle_of(app: &App, id: ComponentId) -> Option<u64> {
    app.get::<PackageComponent>(id).map(|c| c.remote.handle)
}

#[cfg(test)]
mod build_owner_tests {
    use super::*;

    #[test]
    fn a_worker_does_not_keep_its_window_alive() {
        let owner = BuildOwner::default();
        let token = owner.token();
        assert_eq!(token.strong_count(), 1);
        drop(owner);
        assert_eq!(token.strong_count(), 0);
    }

    #[test]
    // Ticket: pkg17.
    fn a_package_name_with_path_parts_is_refused() {
        let dir = std::env::temp_dir().join(format!("ff-pkg17-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"../evil\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        assert!(read_package(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
