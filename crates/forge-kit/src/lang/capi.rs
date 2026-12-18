//! The CCL runtime of a Nim or Zig project: CCL's C ABI (`ccl-capi`,
//! `bindings/capi`) built as a static library together with the
//! component packages the project's forms use (a program links one Rust
//! static library, so the packages go into it), and the language
//! bindings generated from that build (`ccl-bindgen`), so the types
//! always match the library.
//!
//! It is built before the language's own build ([`Runtime::steps`]) and
//! cached per CCL, target and set of packages:
//!
//! ```text
//! <cache>/FinalForge/ccl-runtime/<os>-<arch>[-<packages hash>]/
//!   crate/              the generated crate (bindings/capi's sources, the packages added)
//!   target/             cargo's build
//!   lib/                libccl.a (ccl.lib), native-libs.txt
//!   lib/dll/            Windows: ccl.dll (Go links it with MinGW, which cannot read the MSVC .lib) and
//!                       ccl.dll.lib, its import library (OCaml's flexlink needs it)
//!   nim/                ccl.nim, cclform.nim, ccl_classes.nim
//!   zig/                ccl.zig, ccl_classes.zig
//!   haskell/            the ccl-ffi cabal package (Ccl.hs, Ccl/*.hs, ccl-ffi.cabal, lib/): see haskell_runtime.rs
//!   .stamp              what it was made from (key=value lines: the first thing to send when it rebuilds too often)
//!   .lock               held while one build makes or checks it
//! ```
//!
//! `FINAL_FORGE_RUNTIME_DIR` puts the cache elsewhere (tests).
//!
//! A runtime is only made when it has to be ([`super::capi_cache`]): a stamp
//! (`.stamp`) records what it was made from, and when that still holds no
//! cargo runs; a lock serializes the builds; and a prebuilt runtime the
//! installer carries is copied instead of compiled when no package is needed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::build::{BuildStep, LineKind};
use crate::lang::BuildMessage;
use crate::packages::PackageInfo;

use super::capi_cache::{self, Prebuilt, RuntimeLock, Stamp};
use super::forms::write_if_changed;

/// A project's CCL runtime (see the module docs).
#[derive(Clone, Debug, PartialEq)]
pub struct Runtime {
    pub root: PathBuf,
    pub packages: Vec<PackageInfo>,
    /// Built with the Skia widgetset and the Material controls (cargo features `skia` and `material`
    /// of `bindings/capi`), for a project whose run target is Skia ([`wants_skia`]).
    pub skia: bool,
    /// Built with the terminal widgetset (cargo feature `tui`), for a project whose run target is the terminal
    /// ([`wants_tui`]); without it `CCL_WIDGETSET=tui` finds no such widgetset and a native window opens.
    pub tui: bool,
}

/// The cargo features of `bindings/capi` a Skia runtime adds (empty: none).
pub fn skia_features(skia: bool) -> Vec<String> {
    if skia {
        vec!["--features".into(), "skia,material".into()]
    } else {
        Vec::new()
    }
}

/// The settings a runtime built on this machine uses instead of the crate's release profile (fat LTO in one codegen
/// unit over all of CCL: it commits tens of gigabytes and takes an hour).  The result is a little slower at run time;
/// `FINAL_FORGE_RUNTIME_FULL_OPT=1` builds it the full way.
pub fn light_profile() -> Vec<(String, String)> {
    if std::env::var("FINAL_FORGE_RUNTIME_FULL_OPT")
        .is_ok_and(|v| !v.trim().is_empty() && v.trim() != "0")
    {
        return Vec::new();
    }
    let jobs = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(2, 8);
    vec![
        ("CARGO_PROFILE_RELEASE_LTO".into(), "off".into()),
        ("CARGO_PROFILE_RELEASE_CODEGEN_UNITS".into(), "16".into()),
        ("CARGO_PROFILE_RELEASE_INCREMENTAL".into(), "false".into()),
        ("CARGO_BUILD_JOBS".into(), jobs.to_string()),
    ]
}

/// The cargo features a runtime adds for its widgetset: Skia (with Material), else the terminal.
pub fn widgetset_features(skia: bool, tui: bool) -> Vec<String> {
    if tui && !skia {
        vec!["--features".into(), "tui".into()]
    } else {
        skia_features(skia)
    }
}

/// Whether the Run target is the terminal widgetset (`FINAL_FORGE_WIDGETSET=tui`), so the runtime is built with it.
pub fn wants_tui(dir: &Path) -> bool {
    !wants_skia(dir)
        && crate::workflow::child_env_var("FINAL_FORGE_WIDGETSET")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("tui"))
}

/// Whether the project in `dir` runs on the Skia widgetset, so its CCL runtime is built with it:
/// `FINAL_FORGE_WIDGETSET=skia` (the Run target sets it), a `ccl-widgetset` file in the project
/// holding `skia`, an `android/AndroidManifest.xml` (an Android project is Skia by definition), or a
/// form that uses a Material control (`: MdButton` ...), which only the Skia widgetset draws well.
pub fn wants_skia(dir: &Path) -> bool {
    if crate::workflow::child_env_var("FINAL_FORGE_WIDGETSET")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("skia"))
    {
        return true;
    }
    if std::fs::read_to_string(dir.join("ccl-widgetset"))
        .is_ok_and(|t| t.trim().eq_ignore_ascii_case("skia"))
        || dir.join("android").join("AndroidManifest.xml").is_file()
    {
        return true;
    }
    crate::workspace::project_files(dir)
        .iter()
        .filter(|f| {
            f.extension().is_some_and(|e| {
                e.eq_ignore_ascii_case("rfm") || e.eq_ignore_ascii_case("crawform")
            })
        })
        .any(|f| std::fs::read_to_string(f).is_ok_and(|t| uses_material(&t)))
}

/// Whether `.rfm` text declares a Material control (`object Save: MdButton`).
pub fn uses_material(rfm: &str) -> bool {
    rfm.lines().any(|l| {
        let l = l.trim_start();
        l.strip_prefix("object")
            .or_else(|| l.strip_prefix("inherited"))
            .and_then(|r| r.split_once(':'))
            .is_some_and(|(_, c)| {
                let c = c.trim();
                c.len() > 2
                    && c.starts_with("Md")
                    && c.chars().nth(2).is_some_and(char::is_uppercase)
            })
    })
}

/// Where CCL's C bindings are (`bindings/` of the CCL `CCL_PATH` names).
fn bindings_dir() -> PathBuf {
    Path::new(&crate::codegen::ccl_path()).join("bindings")
}

/// The cache folder all runtimes share.
pub fn cache_root() -> PathBuf {
    if let Some(d) = std::env::var_os("FINAL_FORGE_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|d| d.join("FinalForge"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| super::home_dir().map(|h| h.join(".cache")))
            .map(|d| d.join("final-forge"))
    };
    base.unwrap_or_else(crate::tempdirs::private_temp_dir)
        .join("ccl-runtime")
}

/// FNV-1a, for the cache folders' names.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The component packages the forms in `dir` (a project) use: `.rfm` forms (the classes of the
/// packages Final Forge has loaded), Craw's `.crawform` forms (the same, and a `Chart` or
/// `ChartToolset` is the Charts package) and `import charts` in a `.craw` file.
pub fn packages_of_project(dir: &Path) -> Vec<PackageInfo> {
    let mut out: Vec<PackageInfo> = Vec::new();
    for f in crate::workspace::project_files(dir) {
        let ext = f
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "rfm" | "crawform" | "craw") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for p in packages_of_text(&ext, &text) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The packages one file (`ext`: `rfm`, `crawform` or `craw`) uses.
pub fn packages_of_text(ext: &str, text: &str) -> Vec<PackageInfo> {
    let charts =
        || crate::packages::read_package(&crate::packages::default_package_dir("charts")).ok();
    match ext {
        "rfm" => crate::packages::packages_used(text),
        "crawform" => {
            let mut v = crate::packages::packages_used(text);
            if craw_form_uses_charts(text) && !v.iter().any(|p| p.name == "ccl-charts") {
                v.extend(charts());
            }
            v
        }
        "craw" if craw_imports_charts(text) => charts().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Whether a `.crawform` names a `Chart` or `ChartToolset` (`object Sales: Chart`).
fn craw_form_uses_charts(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        l.strip_prefix("object")
            .and_then(|r| r.split_once(':'))
            .is_some_and(|(_, class)| matches!(class.trim(), "Chart" | "ChartToolset"))
    })
}

/// Whether Craw source has `import charts` or `from charts import ...` (at the start of a line).
pub fn craw_imports_charts(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        let l = l.split('#').next().unwrap_or("").trim_end();
        l.strip_prefix("import ").is_some_and(|r| {
            r.split(',')
                .any(|m| m.split_whitespace().next() == Some("charts"))
        }) || l.strip_prefix("from charts import").is_some()
    })
}

/// The file name of the CCL C library (`ccl.dll`, `libccl.so`).
pub fn ccl_lib_name() -> &'static str {
    if cfg!(windows) {
        "ccl.dll"
    } else if cfg!(target_os = "macos") {
        "libccl.dylib"
    } else {
        "libccl.so"
    }
}

/// Whether file `a` is newer than file `b` (or `b` is not there).
pub fn is_newer(a: &Path, b: &Path) -> bool {
    match (
        std::fs::metadata(a).and_then(|m| m.modified()),
        std::fs::metadata(b).and_then(|m| m.modified()),
    ) {
        (Ok(x), Ok(y)) => x > y,
        (Ok(_), Err(_)) => true,
        _ => false,
    }
}

impl Runtime {
    /// The runtime of the project in `dir`.
    pub fn for_project(dir: &Path) -> Runtime {
        Runtime::with_packages(packages_of_project(dir))
            .with_skia(wants_skia(dir))
            .with_tui(wants_tui(dir))
    }

    /// The same runtime built with Skia and Material (its own cache folder).
    pub fn with_skia(mut self, skia: bool) -> Runtime {
        if skia && !self.skia {
            let name = self
                .root
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            self.root = self.root.with_file_name(format!("{name}-skia"));
        }
        self.skia = skia;
        self
    }

    /// The same runtime built with the terminal widgetset (its own cache folder).
    pub fn with_tui(mut self, tui: bool) -> Runtime {
        if tui && !self.tui && !self.skia {
            let name = self
                .root
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            self.root = self.root.with_file_name(format!("{name}-tui"));
        }
        self.tui = tui && !self.skia;
        self
    }

    /// The environment a program runs with on this runtime (the Skia or terminal widgetset when it is built with it).
    pub fn run_env(&self) -> Vec<(String, String)> {
        if self.skia {
            vec![("CCL_WIDGETSET".into(), "skia".into())]
        } else if self.tui {
            vec![("CCL_WIDGETSET".into(), "tui".into())]
        } else {
            Vec::new()
        }
    }

    /// The runtime with `packages` compiled in.
    pub fn with_packages(packages: Vec<PackageInfo>) -> Runtime {
        let mut name = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        // Another CCL (another checkout) gets its own.
        // The folders by their canonical spelling: every way of writing a path names one runtime.
        let mut key = capi_cache::path_key(Path::new(&crate::codegen::ccl_path()));
        for p in &packages {
            key.push('|');
            key.push_str(&capi_cache::path_key(&p.dir));
        }
        name.push_str(&format!("-{:08x}", fnv(&key) as u32));
        Runtime {
            root: cache_root().join(name),
            packages,
            skia: false,
            tui: false,
        }
    }

    pub fn crate_dir(&self) -> PathBuf {
        self.root.join("crate")
    }
    pub fn target_dir(&self) -> PathBuf {
        self.root.join("target")
    }
    /// The folder of the static library (and `native-libs.txt`).
    pub fn lib_dir(&self) -> PathBuf {
        self.root.join("lib")
    }
    /// The static library a program links.
    pub fn lib_file(&self) -> PathBuf {
        self.lib_dir().join(lib_name())
    }
    /// Windows: the folder of the DLL (`ccl.dll`) and nothing else, so that a
    /// linker's `-lccl` finds the DLL and not the MSVC static library in `lib/`.
    pub fn dll_dir(&self) -> PathBuf {
        self.lib_dir().join("dll")
    }
    /// Windows: the CCL C library as a DLL, which MinGW's linker and Zig can link
    /// (they cannot read the MSVC static library); programs ship it beside the exe.
    pub fn dll_file(&self) -> PathBuf {
        self.dll_dir().join(DLL_NAME)
    }
    /// Windows: the DLL's import library, beside it (named `.dll.lib`, so a `-lccl` never finds it).
    /// OCaml's flexlink cannot take the DLL itself, only an import library.
    pub fn dll_implib_file(&self) -> PathBuf {
        self.dll_dir().join(DLL_IMPLIB_NAME)
    }
    /// Windows: copies the DLL cargo built (the crate is also a `cdylib`) into
    /// [`dll_dir`](Self::dll_dir) when it is new, and checks that it exports the C ABI.
    fn install_dll(&self) -> std::io::Result<()> {
        let built = self.target_dir().join("release").join(DLL_NAME);
        if built.is_file()
            && (!self.dll_file().is_file()
                || std::fs::metadata(&built).and_then(|m| m.modified())?
                    > std::fs::metadata(self.dll_file()).and_then(|m| m.modified())?)
        {
            std::fs::create_dir_all(self.dll_dir())?;
            std::fs::copy(&built, self.dll_file())?;
        }
        let implib = self.target_dir().join("release").join(DLL_IMPLIB_NAME);
        if implib.is_file() {
            std::fs::create_dir_all(self.dll_dir())?;
            std::fs::copy(&implib, self.dll_implib_file())?;
        }
        let bytes = std::fs::read(self.dll_file()).map_err(|e| {
            std::io::Error::other(format!(
                "{} was not built ({e}); the crate must be a cdylib",
                self.dll_file().display()
            ))
        })?;
        let exports = super::go_win::pe_exports(&bytes)
            .map_err(|e| std::io::Error::other(format!("{}: {e}", self.dll_file().display())))?;
        if !exports.iter().any(|n| n.starts_with("ccl_")) {
            return Err(std::io::Error::other(format!(
                "{} exports no ccl_* functions",
                self.dll_file().display()
            )));
        }
        Ok(())
    }

    /// Windows: the static library Zig programs link, without Rust's copy
    /// of the compiler's helper routines (`__divti3`...), which Zig's own
    /// copy would define a second time.
    pub fn zig_lib_file(&self) -> PathBuf {
        self.lib_dir().join(ZIG_LIB_NAME)
    }

    /// Makes [`zig_lib_file`](Self::zig_lib_file): the library with its
    /// `compiler_builtins` members removed by `zig ar`.
    pub fn make_zig_lib(&self, zig: &Path) -> std::io::Result<()> {
        let to = self.zig_lib_file();
        let part = to.with_extension("lib.part");
        std::fs::copy(self.lib_file(), &part)?;
        let ar = |args: &[&std::ffi::OsStr]| -> std::io::Result<std::process::Output> {
            let mut cmd = std::process::Command::new(zig);
            cmd.arg("ar").args(args).stdin(std::process::Stdio::null());
            crate::workflow::hide_console(&mut cmd);
            cmd.output()
        };
        let list = ar(&[std::ffi::OsStr::new("t"), part.as_os_str()])?;
        let builtins: Vec<String> = String::from_utf8_lossy(&list.stdout)
            .lines()
            .filter(|m| m.contains("compiler_builtins"))
            .map(str::to_string)
            .collect();
        if !builtins.is_empty() {
            let mut args: Vec<&std::ffi::OsStr> = vec![std::ffi::OsStr::new("d"), part.as_os_str()];
            args.extend(builtins.iter().map(std::ffi::OsStr::new));
            let out = ar(&args)?;
            if !out.status.success() {
                let _ = std::fs::remove_file(&part);
                return Err(std::io::Error::other(format!(
                    "zig ar could not make {}: {}",
                    to.display(),
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
        }
        std::fs::rename(&part, &to)
    }
    pub fn nim_dir(&self) -> PathBuf {
        self.root.join("nim")
    }
    pub fn zig_dir(&self) -> PathBuf {
        self.root.join("zig")
    }
    /// OCaml: the sources of the `ccl` library (the hand-written core and C stubs of `bindings/ocaml/ccl`, and the
    /// modules and register stubs `ccl-bindgen classes ocaml` generates), which a project's `ccl/dune` has dune copy.
    pub fn ocaml_dir(&self) -> PathBuf {
        self.root.join("ocaml")
    }
    /// The system libraries the static library needs, as rustc listed
    /// them when it built it (`-lgcc_s -lutil ...`, `kernel32.lib ...`);
    /// empty before the first build.  A runtime built here with Skia also
    /// names `skia.lib`, `skia-bindings.lib` and `windows.0.52.0.lib`, which
    /// live in cargo's build folders: the folders follow the list
    /// (`/link /LIBPATH:...`, `-L...`), or a static link (a Nim Release
    /// build) cannot find them.  Computed when read, so a runtime built
    /// before this needs no rebuild.
    pub fn native_libs(&self) -> String {
        let listed = std::fs::read_to_string(self.lib_dir().join("native-libs.txt"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let flags = link_search_flags(&link_search_dirs(&self.target_dir().join("release")));
        if listed.is_empty() || flags.is_empty() {
            listed
        } else {
            format!("{listed} {flags}")
        }
    }

    /// `ccl-runtime.cmake`, which a C++ form project (`cpp_application`) includes: where the headers,
    /// the static library and the system libraries it needs are.
    pub fn cmake_include(&self) -> String {
        let slash = |p: &Path| p.to_string_lossy().replace('\\', "/");
        let libs: Vec<String> = self
            .native_libs()
            .split_whitespace()
            .filter_map(|w| {
                w.strip_prefix("-l")
                    .map(str::to_string)
                    .or_else(|| w.strip_suffix(".lib").map(str::to_string))
            })
            .filter(|l| {
                !matches!(
                    l.as_str(),
                    "c" | "msvcrt" | "ucrt" | "vcruntime" | "legacy_stdio_definitions"
                )
            })
            .collect();
        let dirs: Vec<String> = self
            .native_libs()
            .split_whitespace()
            .filter_map(|w| w.strip_prefix("/LIBPATH:").or_else(|| w.strip_prefix("-L")))
            .map(|d| format!("\"{}\"", d.trim_matches('"')))
            .collect();
        format!(
            "# Written by Final Forge before each build: where the CCL runtime is.  Do not edit or commit.\nset(CCL_INCLUDE_DIR \"{}\")\nset(CCL_LIB \"{}\")\nset(CCL_NATIVE_LIBS {})\n# The same library as a DLL (Windows): MinGW cannot read the static library and links this.\nset(CCL_DLL \"{}\")\n# Folders the linker searches (Skia's static libraries, for a runtime built with Skia).\nset(CCL_LINK_DIRS {})\n",
            slash(&bindings_dir().join("capi").join("include")),
            slash(&self.lib_file()),
            libs.join(" "),
            if cfg!(windows) {
                slash(&self.dll_file())
            } else {
                String::new()
            },
            dirs.join(" ")
        )
    }

    /// Puts the bindings that come with CCL in place when there are none
    /// yet, so the editors' language servers know CCL before the first
    /// build (which generates them from the library it builds).
    pub fn seed(&self) -> std::io::Result<()> {
        let b = bindings_dir();
        for (from, to) in [
            (
                b.join("nim").join("ccl.nim"),
                self.nim_dir().join("ccl.nim"),
            ),
            (
                b.join("nim").join("cclform.nim"),
                self.nim_dir().join("cclform.nim"),
            ),
            (
                b.join("nim").join("ccl_classes.nim"),
                self.nim_dir().join("ccl_classes.nim"),
            ),
            (
                b.join("zig").join("ccl").join("ccl.zig"),
                self.zig_dir().join("ccl.zig"),
            ),
            (
                b.join("zig").join("ccl").join("ccl_classes.zig"),
                self.zig_dir().join("ccl_classes.zig"),
            ),
        ] {
            self.seed_file(&from, &to)?;
        }
        // OCaml: the bindings that come with CCL (the generated modules are checked in beside the core).
        // A generated file already in the cache is the generator's (the whole set, more classes than the checked-in
        // subset): seeding it again would put back an `args.ml` without the argument modules the other modules name.
        for e in std::fs::read_dir(b.join("ocaml").join("ccl"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let to = self.ocaml_dir().join(e.file_name());
            if std::fs::read_to_string(&to).is_ok_and(|t| {
                t.starts_with("(* Generated by ccl-bindgen")
                    || t.starts_with("/* Generated by ccl-bindgen")
            }) {
                continue;
            }
            self.seed_file(&e.path(), &to)?;
        }
        for l in super::all() {
            l.runtime_seed(self)?;
        }
        Ok(())
    }

    /// Puts the checked-in binding file `from` at `to`: when it is missing, and when it differs from what is there
    /// (a cached runtime made before CCL's bindings changed would otherwise mix an old `args.ml` with new class
    /// files).  A runtime with packages keeps the generated files it has: those are made over the packages' classes.
    pub fn seed_file(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        let Ok(text) = std::fs::read_to_string(from) else {
            return Ok(());
        };
        let generated = |t: &str| {
            [
                "(* Generated by ccl-bindgen",
                "/* Generated by ccl-bindgen",
                "-- Generated by ccl-bindgen",
                "## Generated by ccl-bindgen",
                "//! Generated by ccl-bindgen",
            ]
            .iter()
            .any(|h| t.starts_with(h))
        };
        match std::fs::read_to_string(to) {
            Ok(have)
                if have == text
                    || (!self.packages.is_empty()
                        && (generated(&have)
                            || to.file_name().is_some_and(|n| n == "modules.txt"))) =>
            {
                Ok(())
            }
            _ => write_if_changed(to, &text).map(|_| ()),
        }
    }

    /// Writes the runtime's crate: `bindings/capi` with its paths made
    /// absolute, only the static library, and the packages added (each
    /// registered by `ccl_register_packages`, which the generated form
    /// modules call when a form uses one of their classes).
    pub fn write_crate(&self) -> std::io::Result<()> {
        let capi = bindings_dir().join("capi");
        let dir = self.crate_dir();
        std::fs::create_dir_all(dir.join("src").join("bin"))?;
        std::fs::create_dir_all(dir.join("include"))?;
        let manifest = std::fs::read_to_string(capi.join("Cargo.toml"))?;
        write_if_changed(
            &dir.join("Cargo.toml"),
            &self.manifest(&manifest).map_err(std::io::Error::other)?,
        )?;
        let mut lib = std::fs::read_to_string(capi.join("src").join("lib.rs"))?;
        lib.push_str(&self.packages_code());
        write_if_changed(&dir.join("src").join("lib.rs"), &lib)?;
        for (from, to) in [
            (capi.join("build.rs"), dir.join("build.rs")),
            (capi.join("classes.txt"), dir.join("classes.txt")),
            (
                capi.join("include").join("ccl.h"),
                dir.join("include").join("ccl.h"),
            ),
        ] {
            if from.exists() {
                write_if_changed(&to, &std::fs::read_to_string(&from)?)?;
            }
        }
        // ccl-bindgen, generating types for the packages' classes too.
        let bindgen = std::fs::read_to_string(capi.join("src").join("bin").join("ccl-bindgen.rs"))?;
        write_if_changed(
            &dir.join("src").join("bin").join("ccl-bindgen.rs"),
            &self.bindgen_code(&bindgen),
        )?;
        let lock = capi.join("Cargo.lock");
        if lock.exists() && !dir.join("Cargo.lock").exists() {
            std::fs::copy(lock, dir.join("Cargo.lock"))?;
        }
        Ok(())
    }

    /// The crate's manifest from `bindings/capi`'s.
    fn manifest(&self, capi: &str) -> Result<String, String> {
        let ccl = capi_cache::manifest_path(&crate::codegen::ccl_path());
        let mut doc = capi
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| e.to_string())?;
        // CCL wherever it is (`../../crates/ccl` from bindings/capi).
        fn fix_paths(item: &mut toml_edit::Item, ccl: &str) {
            if let Some(t) = item.as_table_like_mut() {
                for (_, v) in t.iter_mut() {
                    if let Some(dep) = v.as_table_like_mut()
                        && let Some(p) =
                            dep.get("path").and_then(|p| p.as_str()).map(str::to_string)
                        && (p == "../../crates/ccl" || p == "../../crates/ccl/")
                    {
                        dep.insert("path", toml_edit::value(crate::codegen::ccl_crate_dir(ccl)));
                    }
                }
            }
        }
        if let Some(d) = doc.get_mut("dependencies") {
            fix_paths(d, &ccl);
        }
        if let Some(targets) = doc.get_mut("target").and_then(|t| t.as_table_like_mut()) {
            for (_, t) in targets.iter_mut() {
                if let Some(d) = t.get_mut("dependencies") {
                    fix_paths(d, &ccl);
                }
            }
        }
        // The crate types stay `bindings/capi`'s (`staticlib` and `cdylib`): the static library is
        // what Nim, Zig and Go link, the shared one is Craw's (`libccl.so`) and, on Windows,
        // the `ccl.dll` programs ship beside the exe ([`Runtime::install_dll`]).
        if !self.packages.is_empty() {
            let deps = doc
                .entry("dependencies")
                .or_insert(toml_edit::table())
                .as_table_like_mut()
                .ok_or("no [dependencies]")?;
            for p in &self.packages {
                let mut t = toml_edit::InlineTable::new();
                t.insert("path", p.dir.to_string_lossy().replace('\\', "/").into());
                deps.insert(
                    &p.name,
                    toml_edit::Item::Value(toml_edit::Value::InlineTable(t)),
                );
            }
            // A package's CCL is this one, wherever it says it comes from.
            let patch = doc.entry("patch").or_insert(toml_edit::table());
            if let Some(t) = patch.as_table_mut() {
                t.set_implicit(true);
            }
            let cio = patch
                .as_table_like_mut()
                .ok_or("no [patch]")?
                .entry("crates-io")
                .or_insert(toml_edit::table());
            let mut r = toml_edit::InlineTable::new();
            r.insert("path", crate::codegen::ccl_crate_dir(&ccl).into());
            cio.as_table_like_mut()
                .ok_or("no [patch.crates-io]")?
                .insert(
                    "ccl",
                    toml_edit::Item::Value(toml_edit::Value::InlineTable(r)),
                );
        }
        let mut text = format!(
            "# Made by Final Forge from {}/bindings/capi: the CCL runtime of Nim and Zig projects.\n",
            ccl
        );
        text.push_str(&doc.to_string());
        Ok(text)
    }

    /// `ccl_register_packages`, appended to the C ABI's sources.
    fn packages_code(&self) -> String {
        let mut s = String::from(
            "\n// ---- Final Forge: the project's component packages ----\n\n/// Registers the classes of the component packages compiled in.\n#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn ccl_register_packages(app: *mut CclApp) -> i32 {\n    call(app, |c| {\n        let _ = &c;\n",
        );
        for p in &self.packages {
            s.push_str(&format!(
                "        {}::register_classes(&mut c.app().classes);\n",
                crate::packages::crate_ident(&p.name)
            ));
        }
        s.push_str("        Ok(CCL_OK)\n    })\n}\n");
        s
    }

    /// ccl-bindgen's source with its `register_packages` registering the
    /// project's packages, so their classes get typed bindings.
    fn bindgen_code(&self, source: &str) -> String {
        const START: &str = "// rust-studio: packages";
        const END: &str = "// rust-studio: end packages";
        let (Some(a), Some(b)) = (source.find(START), source.find(END)) else {
            return source.to_string();
        };
        if self.packages.is_empty() || b < a {
            return source.to_string();
        }
        let mut f = String::from(
            "// rust-studio: packages (written by Final Forge for this project)\nfn register_packages(classes: &mut ccl_core::component::ClassRegistry) {\n",
        );
        for p in &self.packages {
            f.push_str(&format!(
                "    {}::register_classes(classes);\n",
                crate::packages::crate_ident(&p.name)
            ));
        }
        f.push_str("}\n");
        format!("{}{f}{}", &source[..a], &source[b..])
    }

    /// The files a complete runtime has.
    pub fn expected_files(&self) -> Vec<PathBuf> {
        let mut v = vec![
            self.lib_file(),
            self.lib_dir().join("native-libs.txt"),
            self.nim_dir().join("ccl.nim"),
            self.nim_dir().join("ccl_classes.nim"),
            self.zig_dir().join("ccl.zig"),
            self.zig_dir().join("ccl_classes.zig"),
            self.ocaml_dir().join("app.ml"),
            self.ocaml_dir().join("ccl_stubs.c"),
        ];
        if cfg!(windows) {
            v.push(self.dll_file());
            v.push(self.dll_implib_file());
        }
        v.extend(super::all().iter().flat_map(|l| l.runtime_files(self)));
        v
    }

    fn missing_files(&self) -> Vec<String> {
        self.expected_files()
            .into_iter()
            .filter(|f| !f.is_file())
            .map(|f| {
                f.strip_prefix(&self.root)
                    .unwrap_or(&f)
                    .display()
                    .to_string()
            })
            .collect()
    }

    /// What the runtime would be made from now: Final Forge, CCL (its folder and a fingerprint of its
    /// sources), the packages (folders and sources), the toolchain `cargo` belongs to, the target.
    /// The second is how many source files had a time in the future (set to now).
    fn wanted_stamp(&self, cargo: &Path, path_env: Option<&str>) -> (Stamp, usize) {
        let ccl = crate::codegen::ccl_path();
        let ccl_dir = Path::new(&ccl);
        // An installed CCL does not change: its sizes tell an update; a checkout is edited, so its times count.
        let bundled = crate::codegen::bundled_ccl_dir()
            .is_some_and(|b| crate::codegen::same_ccl_path(&b.to_string_lossy(), &ccl));
        let (src, mut fixed) = capi_cache::tree_fingerprint(
            ccl_dir,
            &[
                "Cargo.toml",
                "crates/ccl/Cargo.toml",
                "crates/ccl/src",
                "crates/ccl-macros",
                "bindings",
            ],
            &[
                "Cargo.toml",
                "crates/ccl/Cargo.toml",
                "crates/ccl-macros/Cargo.toml",
                "bindings/capi/Cargo.toml",
                "bindings/capi/build.rs",
                "bindings/capi/classes.txt",
                "bindings/capi/src/lib.rs",
                "bindings/capi/src/bin/ccl-bindgen.rs",
                "bindings/capi/include/ccl.h",
            ],
            !bundled,
        );
        let mut pk_names: Vec<String> = Vec::new();
        let mut pk_src: Vec<String> = Vec::new();
        for p in &self.packages {
            pk_names.push(format!("{}@{}", p.name, capi_cache::path_key(&p.dir)));
            let (s, f) = capi_cache::tree_fingerprint(&p.dir, &["."], &[], true);
            fixed += f;
            pk_src.push(s);
        }
        let mut toolchain = std::process::Command::new(cargo);
        // The crate's folder does not exist yet on a first use (the stamp is computed before the lock, the folder
        // is made after it): a missing current directory would fail the spawn and stamp an empty toolchain.
        toolchain.arg("-vV").stdin(std::process::Stdio::null());
        if self.crate_dir().is_dir() {
            toolchain.current_dir(self.crate_dir());
        } else if self.root.is_dir() {
            toolchain.current_dir(&self.root);
        }
        if let Some(p) = path_env {
            toolchain.env("PATH", p);
        }
        crate::workflow::hide_console(&mut toolchain);
        let toolchain = toolchain
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let stamp = Stamp::default()
            .with("recipe", capi_cache::RECIPE)
            .with("target", capi_cache::target_name())
            .with("ide", env!("CARGO_PKG_VERSION"))
            .with("ccl", capi_cache::path_key(ccl_dir))
            .with("ccl-src", src)
            .with("skia", if self.skia { "1" } else { "0" })
            .with("tui", if self.tui { "1" } else { "0" })
            .with(
                "profile",
                if light_profile().is_empty() {
                    "full"
                } else {
                    "light"
                },
            )
            .with("packages", pk_names.join(","))
            .with("packages-src", pk_src.join(","))
            .with("toolchain", toolchain);
        (stamp, fixed)
    }

    /// The stamp of a runtime copied from `prebuilt`: only what counts for it.
    fn prebuilt_stamp(&self, prebuilt: &Prebuilt) -> Stamp {
        Stamp::default()
            .with("recipe", capi_cache::RECIPE)
            .with("target", capi_cache::target_name())
            .with("ide", env!("CARGO_PKG_VERSION"))
            .with("packages", "")
            .with("source", "prebuilt")
            .with("prebuilt-id", prebuilt.id.clone())
    }

    /// Decides what this build of the runtime does, with the lock held: nothing (it is up to date),
    /// copy the prebuilt runtime, or make it with cargo.
    fn plan(
        &self,
        cargo: &Path,
        path_env: Option<&str>,
        prebuilt: Option<&Prebuilt>,
        mut wanted: Option<(Stamp, usize)>,
    ) -> Result<Plan, String> {
        let stamp_file = self.root.join(capi_cache::STAMP_FILE);
        let have = capi_cache::read_stamp(&self.root);
        let missing = self.missing_files();
        let packages_none = self.packages.is_empty();
        // What the prebuilt gives, when it can be used: a list of system libraries that is clearly cut short
        // (the installer once shipped the first eight of about nineteen) breaks every link, so such a runtime is
        // neither copied nor trusted: it is built here, as when there is no prebuilt.
        let truncated = prebuilt.is_some_and(|p| packages_none && !p.native_libs_plausible());
        let use_prebuilt = prebuilt.filter(|p| packages_none && p.native_libs_plausible());
        let mut why: String;
        let mut want_diag = String::new();
        let mut want: Option<Stamp> = None;
        match have.as_ref().map(|h| h.get("source").to_string()) {
            Some(s) if s == "prebuilt" => {
                let h = have.as_ref().unwrap();
                let w = self.prebuilt_stamp(use_prebuilt.unwrap_or(&Prebuilt {
                    dir: PathBuf::new(),
                    id: h.get("prebuilt-id").to_string(),
                }));
                match capi_cache::why_prebuilt_stale(&w, h, use_prebuilt) {
                    None if missing.is_empty()
                        && !capi_cache::native_libs_plausible(&self.native_libs()) =>
                    {
                        why = "the library list of the cached runtime looked truncated".to_string()
                    }
                    None if missing.is_empty() => {
                        return Ok(Plan::Cached(format!(
                            "CCL runtime up to date (cached, from the installed prebuilt runtime): {}",
                            self.root.display()
                        )));
                    }
                    None => why = format!("files are missing ({})", missing.join(", ")),
                    Some(r) => why = r,
                }
            }
            Some(_) => {
                let (w, fixed) = wanted
                    .take()
                    .unwrap_or_else(|| self.wanted_stamp(cargo, path_env));
                let h = have.as_ref().unwrap();
                match capi_cache::why_stale(&w, h) {
                    None if missing.is_empty() => {
                        return Ok(Plan::Cached(format!(
                            "CCL runtime up to date (cached): {}",
                            self.root.display()
                        )));
                    }
                    None => why = format!("files are missing ({})", missing.join(", ")),
                    Some(r) => why = r,
                }
                want_diag = format!("have: {}; want: {}", h.summary(), w.summary());
                if fixed > 0 {
                    why.push_str(&format!(
                        "; {fixed} source files had a time in the future and were set to now"
                    ));
                }
                want = Some(w);
            }
            None => {
                why = if use_prebuilt.is_some() {
                    "first use".to_string()
                } else if self.root.join("target").is_dir() {
                    "no stamp yet (cargo checks the existing build once)".to_string()
                } else {
                    "first use".to_string()
                }
            }
        }
        if truncated {
            why = format!(
                "the bundled runtime's library list looked truncated, so it is not used; {why}"
            );
        }
        if let Some(p) = use_prebuilt {
            let _ = std::fs::remove_file(&stamp_file);
            match self.seed_from(p) {
                Ok(()) => {
                    return Ok(Plan::Seeded(format!(
                        "CCL runtime: ready, copied from the installed prebuilt runtime ({why})"
                    )));
                }
                Err(e) => why = format!("the prebuilt runtime could not be used ({e}); {why}"),
            }
        }
        let (w, fixed) = match want {
            Some(w) => (w, 0),
            None => wanted
                .take()
                .unwrap_or_else(|| self.wanted_stamp(cargo, path_env)),
        };
        if fixed > 0 {
            why.push_str(&format!(
                "; {fixed} source files had a time in the future and were set to now"
            ));
        }
        if want_diag.is_empty() {
            want_diag = format!(
                "have: {}; want: {}",
                have.as_ref().map_or("no stamp".to_string(), Stamp::summary),
                w.summary()
            );
        }
        let _ = std::fs::remove_file(&stamp_file);
        Ok(Plan::Build {
            reason: why,
            want: w,
            diag: want_diag,
        })
    }

    /// Copies the prebuilt runtime into this one and generates the bindings with its `ccl-bindgen`.
    pub fn seed_from(&self, prebuilt: &Prebuilt) -> std::io::Result<()> {
        capi_cache::copy_tree(&prebuilt.lib_dir(), &self.lib_dir())?;
        if cfg!(windows)
            && let Some(zig) = super::locate_program("", "zig", &[])
        {
            // Zig is optional: without it the library is made when a Zig project needs it.
            let _ = self.make_zig_lib(&zig);
        }
        self.install_bindings(&prebuilt.bindgen(), true)?;
        if let Some(missing) = self.missing_files().first() {
            return Err(std::io::Error::other(format!("{missing} is missing")));
        }
        capi_cache::write_stamp(&self.root, &self.prebuilt_stamp(prebuilt))
    }

    /// The steps that bring the runtime up to date before a build.  With the runtime's lock held
    /// ([`RuntimeLock`]) they check its stamp ([`capi_cache`]): up to date, nothing more is done;
    /// otherwise the installed prebuilt runtime is copied, or (packages, a changed CCL or
    /// toolchain, first use) the crate is written, cargo builds the library and `ccl-bindgen`,
    /// the library and the bindings are installed and the stamp is written last.  The status
    /// lines say which and why.
    pub fn steps(&self, cargo: &Path) -> Vec<BuildStep> {
        // FINAL_FORGE_PREBUILT_RUNTIME names a runtime on purpose: it is used without the bundled-CCL check.
        let named = std::env::var_os("FINAL_FORGE_PREBUILT_RUNTIME").is_some_and(|d| !d.is_empty());
        let prebuilt = (self.packages.is_empty()
            && !self.skia
            && !self.tui
            && (named
                || crate::codegen::bundled_ccl_dir().is_some_and(|b| {
                    crate::codegen::same_ccl_path(&b.to_string_lossy(), &crate::codegen::ccl_path())
                })))
        .then(capi_cache::find_prebuilt)
        .flatten();
        self.steps_with(cargo, prebuilt)
    }

    /// [`steps`](Self::steps) with the prebuilt runtime to use (`None`: build).
    pub fn steps_with(&self, cargo: &Path, prebuilt: Option<Prebuilt>) -> Vec<BuildStep> {
        let shared = Arc::new(Shared::default());
        let (self_skia, self_tui) = (self.skia, self.tui);
        // The Skia runtime's build script runs `curl`: this build gets the shim on its PATH, nothing else does.
        let path_env =
            crate::httpcompat::build_path(self_skia).map(|p| p.to_string_lossy().to_string());
        let mut env = vec![(
            "CARGO_TARGET_DIR".to_string(),
            self.target_dir().to_string_lossy().to_string(),
        )];
        // CCL's own warnings are not the project's.
        env.push(("RUSTFLAGS".into(), "-Awarnings".into()));
        env.extend(light_profile());
        if let Some(path) = &path_env {
            env.push(("PATH".into(), path.clone()));
        }
        // 1. Wait for the lock, then decide.
        let (me, sh, cargo_path, penv) = (
            self.clone(),
            shared.clone(),
            cargo.to_path_buf(),
            path_env.clone(),
        );
        let check = BuildStep::Feed {
            status: format!(
                "Checking the CCL runtime in {} (waits when another build is making it)",
                self.root.display()
            ),
            dir: self.root.clone(),
            read: Box::new(|_, _| LineKind::Skip),
            work: Box::new(move |_, stopped| {
                // What the runtime would be made from (a fingerprint of CCL's sources and `cargo -vV`) needs no lock:
                // taking it before the wait keeps the lock held for the decision only, so many checks of a runtime
                // that is up to date do not queue behind each other's process spawns.
                let wanted =
                    (prebuilt.is_none()).then(|| me.wanted_stamp(&cargo_path, penv.as_deref()));
                let lock = RuntimeLock::acquire_unless(&me.root, stopped).map_err(|e| {
                    format!(
                        "Could not lock the CCL runtime in {}: {e}",
                        me.root.display()
                    )
                })?;
                let Some(lock) = lock else {
                    return Ok(()); // Stopped, which is no error: no step runs after this one.
                };
                *sh.lock
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(lock);
                std::fs::create_dir_all(me.crate_dir())
                    .map_err(|e| format!("Could not create {}: {e}", me.crate_dir().display()))?;
                let plan = me.plan(&cargo_path, penv.as_deref(), prebuilt.as_ref(), wanted)?;
                *sh.plan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = plan;
                Ok(())
            }),
        };

        // 2. The decision, as a status line; writing the crate when building.
        let (me, sh) = (self.clone(), shared.clone());
        let write = BuildStep::Later(Box::new(move || {
            let plan = sh
                .plan
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            match plan {
                Plan::Cached(msg) | Plan::Seeded(msg) => BuildStep::Work {
                    status: msg,
                    work: Box::new(|| Ok(())),
                },
                Plan::Build { reason, .. } => BuildStep::Work {
                    status: format!(
                        "CCL runtime: rebuilding because {reason}; preparing the crate in {}",
                        me.root.display()
                    ),
                    work: Box::new(move || {
                        me.write_crate().map_err(|e| {
                            format!(
                                "Could not write the CCL runtime's crate in {}: {e}",
                                me.crate_dir().display()
                            )
                        })
                    }),
                },
                Plan::Pending => BuildStep::Work {
                    status: String::new(),
                    work: Box::new(|| Err("The CCL runtime was not checked".to_string())),
                },
            }
        }));

        // 3. What the decision was made from, for a report when it rebuilds when it should not.
        let (me, sh) = (self.clone(), shared.clone());
        let diag = BuildStep::Later(Box::new(move || {
            let plan = sh
                .plan
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let detail = match plan {
                Plan::Build { diag, .. } if !diag.is_empty() => format!(" ({diag})"),
                _ => capi_cache::read_stamp(&me.root)
                    .map_or(String::new(), |s| format!(" (stamp: {})", s.summary())),
            };
            BuildStep::Work {
                status: format!("CCL runtime cache: {}{detail}", me.root.display()),
                work: Box::new(|| Ok(())),
            }
        }));

        // 4. cargo, when building.
        let native = Arc::new(Mutex::new(None::<String>));
        let (sh, seen, cargo_path, e1, dir) = (
            shared.clone(),
            native.clone(),
            cargo.to_path_buf(),
            env.clone(),
            self.crate_dir(),
        );
        let build = BuildStep::Later(Box::new(move || {
            if !matches!(
                *sh.plan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                Plan::Build { .. }
            ) {
                return BuildStep::Work {
                    status: String::new(),
                    work: Box::new(|| Ok(())),
                };
            }
            BuildStep::Run {
                program: cargo_path,
                // `rustc --print native-static-libs` names what the library
                // needs from the system (printed when it is linked).
                args: ["rustc", "--release", "--lib"]
                    .map(String::from)
                    .into_iter()
                    .chain(widgetset_features(self_skia, self_tui))
                    .chain(
                        [
                            "--message-format=json",
                            "--color=never",
                            "--",
                            "--print",
                            "native-static-libs",
                        ]
                        .map(String::from),
                    )
                    .collect(),
                dir,
                env: e1,
                read: Box::new(read_cargo_line),
                on_line: Some(Box::new(move |line: &str| {
                    if let Some(libs) = native_libs_of(line) {
                        *seen
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(libs.trim().to_string());
                    }
                })),
            }
        }));
        let (sh, cargo_path, dir) = (shared.clone(), cargo.to_path_buf(), self.crate_dir());
        let bindgen = BuildStep::Later(Box::new(move || {
            if !matches!(
                *sh.plan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                Plan::Build { .. }
            ) {
                return BuildStep::Work {
                    status: String::new(),
                    work: Box::new(|| Ok(())),
                };
            }
            BuildStep::Run {
                program: cargo_path,
                args: ["build", "--release", "--bin", "ccl-bindgen"]
                    .map(String::from)
                    .into_iter()
                    .chain(widgetset_features(self_skia, self_tui))
                    .chain(["--message-format=json", "--color=never"].map(String::from))
                    .collect(),
                dir,
                env,
                read: Box::new(read_cargo_line),
                on_line: None,
            }
        }));

        // 5. Install what cargo made, write the stamp last, let the lock go.
        let (me, sh) = (self.clone(), shared);
        let finish = BuildStep::Work {
            status: String::new(),
            work: Box::new(move || {
                let plan = sh
                    .plan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                if let Plan::Build { want, .. } = plan {
                    me.install(
                        native
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .take(),
                    )
                    .map_err(|e| format!("The CCL runtime: {e}"))?;
                    if let Some(missing) = me.missing_files().first() {
                        return Err(format!(
                            "The CCL runtime is incomplete: {missing} was not made"
                        ));
                    }
                    capi_cache::write_stamp(&me.root, &want.with("source", "built"))
                        .map_err(|e| format!("Could not write the CCL runtime's stamp: {e}"))?;
                }
                sh.lock
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                Ok(())
            }),
        };
        vec![check, write, diag, build, bindgen, finish]
    }

    /// After cargo: the library and its system libraries into `lib/`,
    /// the hand-written bindings copied and the generated ones made again
    /// when the library is new.
    fn install(&self, native: Option<String>) -> std::io::Result<()> {
        let built = self.target_dir().join("release").join(lib_name());
        std::fs::create_dir_all(self.lib_dir())?;
        let newer = is_newer;
        let lib_changed = newer(&built, &self.lib_file());
        if lib_changed {
            std::fs::copy(&built, self.lib_file())?;
        }
        // Linux and macOS: the shared library too (the crate is also a cdylib), which Craw programs
        // that `import ui` load (see `craw::find_ccl_lib`).
        if !cfg!(windows) {
            let (so, kept) = (
                self.target_dir().join("release").join(ccl_lib_name()),
                self.lib_dir().join(ccl_lib_name()),
            );
            if so.is_file() && newer(&so, &kept) {
                std::fs::copy(&so, &kept)?;
            }
        }
        if cfg!(windows)
            && (lib_changed || !self.zig_lib_file().exists())
            && let Some(zig) = super::locate_program("", "zig", &[])
        {
            self.make_zig_lib(&zig)?;
        }
        if cfg!(windows) {
            self.install_dll()?;
        }
        if let Some(libs) = native {
            write_if_changed(
                &self.lib_dir().join("native-libs.txt"),
                &format!("{libs}\n"),
            )?;
        }
        let bindgen = self
            .target_dir()
            .join("release")
            .join(format!("ccl-bindgen{}", std::env::consts::EXE_SUFFIX));
        self.install_bindings(&bindgen, lib_changed)
    }

    /// The hand-written bindings copied from CCL, and the class bindings `bindgen` generates
    /// (again when `force`, or when `bindgen` is newer than they are).
    fn install_bindings(&self, bindgen: &Path, force: bool) -> std::io::Result<()> {
        let newer = |a: &Path, b: &Path| match (
            std::fs::metadata(a).and_then(|m| m.modified()),
            std::fs::metadata(b).and_then(|m| m.modified()),
        ) {
            (Ok(x), Ok(y)) => x > y,
            (Ok(_), Err(_)) => true,
            _ => false,
        };
        let b = bindings_dir();
        for (from, to) in [
            (
                b.join("nim").join("ccl.nim"),
                self.nim_dir().join("ccl.nim"),
            ),
            (
                b.join("nim").join("cclform.nim"),
                self.nim_dir().join("cclform.nim"),
            ),
            (
                b.join("zig").join("ccl").join("ccl.zig"),
                self.zig_dir().join("ccl.zig"),
            ),
        ] {
            if from.exists() {
                write_if_changed(&to, &std::fs::read_to_string(&from)?)?;
            }
        }
        for (lang, file) in [
            ("nim", self.nim_dir().join("ccl_classes.nim")),
            ("zig", self.zig_dir().join("ccl_classes.zig")),
        ] {
            if !newer(bindgen, &file) && !force && file.exists() {
                continue;
            }
            let mut cmd = std::process::Command::new(bindgen);
            cmd.args(["classes", lang])
                .stdin(std::process::Stdio::null());
            crate::workflow::hide_console(&mut cmd);
            let out = cmd.output()?;
            if !out.status.success() || out.stdout.is_empty() {
                return Err(std::io::Error::other(format!(
                    "ccl-bindgen classes {lang} failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
            write_if_changed(&file, &String::from_utf8_lossy(&out.stdout))?;
        }
        // OCaml: the hand-written core, then the generated modules over it (a folder, not one file).
        for e in std::fs::read_dir(b.join("ocaml").join("ccl"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if e.path().is_file()
                && !std::fs::read_to_string(e.path()).is_ok_and(|t| {
                    t.starts_with("(* Generated by ccl-bindgen")
                        || t.starts_with("/* Generated by ccl-bindgen")
                })
            {
                write_if_changed(
                    &self.ocaml_dir().join(e.file_name()),
                    &std::fs::read_to_string(e.path())?,
                )?;
            }
        }
        let marker = self.ocaml_dir().join("app.ml");
        // `args.ml` as the checked-in subset has it is not the generator's output (an earlier seeding put it back over it).
        let args_is_seed = std::fs::read_to_string(self.ocaml_dir().join("args.ml"))
            .ok()
            .is_some_and(|t| {
                std::fs::read_to_string(b.join("ocaml").join("ccl").join("args.ml"))
                    .ok()
                    .as_deref()
                    == Some(t.as_str())
            });
        if force
            || newer(bindgen, &marker)
            || args_is_seed
            || !self.ocaml_dir().join("args.ml").exists()
        {
            let mut cmd = std::process::Command::new(bindgen);
            cmd.args(["classes", "ocaml"])
                .arg(self.ocaml_dir())
                .stdin(std::process::Stdio::null());
            crate::workflow::hide_console(&mut cmd);
            let out = cmd.output()?;
            if !out.status.success() {
                return Err(std::io::Error::other(format!(
                    "ccl-bindgen classes ocaml failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
            // Newer than the generator: it is not run again until the generator changes.
            let text = std::fs::read_to_string(&marker)?;
            std::fs::write(&marker, text)?;
        }
        for l in super::all() {
            l.runtime_install(self, bindgen, force)?;
        }
        Ok(())
    }
}

/// The folders cargo's build scripts asked the linker to search (`cargo:rustc-link-search=...` in
/// `<release>/build/*/output`) that exist: for a Skia runtime, where `skia.lib` and `skia-bindings.lib` are.
pub fn link_search_dirs(release_dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for e in std::fs::read_dir(release_dir.join("build"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let Ok(text) = std::fs::read_to_string(e.path().join("output")) else {
            continue;
        };
        for dir in text.lines().filter_map(link_search_dir) {
            let dir = PathBuf::from(dir);
            let has_lib = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .any(|f| {
                    let n = f.file_name().to_string_lossy().to_ascii_lowercase();
                    (n.starts_with("skia") || n.starts_with("libskia") || n.starts_with("windows."))
                        && (n.ends_with(".lib") || n.ends_with(".a"))
                });
            if has_lib && !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out
}

/// The folder in a `cargo:rustc-link-search=[KIND=]PATH` line.
pub fn link_search_dir(line: &str) -> Option<String> {
    let v = line.trim().strip_prefix("cargo:rustc-link-search=")?;
    let v = ["native=", "all=", "dependency=", "framework=", "crate="]
        .iter()
        .find_map(|k| v.strip_prefix(k))
        .unwrap_or(v);
    Some(v.replace('\\', "/")).filter(|v| !v.is_empty())
}

/// The linker flags for `dirs`: `/link /LIBPATH:dir ...` (MSVC: Nim's vccexe and cl pass what follows
/// `/link` to the linker) on Windows, `-Ldir` elsewhere.  Empty for no folders.
pub fn link_search_flags(dirs: &[PathBuf]) -> String {
    if dirs.is_empty() {
        return String::new();
    }
    let paths = dirs
        .iter()
        .map(|d| {
            let p = d.to_string_lossy().replace('\\', "/");
            let p = if p.contains(' ') {
                format!("\"{p}\"")
            } else {
                p
            };
            if cfg!(windows) {
                format!("/LIBPATH:{p}")
            } else {
                format!("-L{p}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if cfg!(windows) {
        format!("/link {paths}")
    } else {
        paths
    }
}

/// What a build of the runtime does (decided once the lock is held).
#[derive(Clone, Default)]
enum Plan {
    #[default]
    Pending,
    /// Up to date: nothing to do.
    Cached(String),
    /// Copied from the prebuilt runtime.
    Seeded(String),
    /// Make it with cargo: why, and the stamp to write when done.
    Build {
        reason: String,
        want: Stamp,
        diag: String,
    },
}

/// What the steps of one build share.
#[derive(Default)]
struct Shared {
    lock: Mutex<Option<RuntimeLock>>,
    plan: Mutex<Plan>,
}

/// The static library's file name.
/// The Windows library Zig programs link (see [`Runtime::zig_lib_file`]).
pub const ZIG_LIB_NAME: &str = "ccl_zig.lib";

/// The DLL of the CCL C library (Windows).
/// Puts the CCL DLL beside the program (when it is not there already or is older).
pub fn copy_dll(from: &Path, to: &Path) -> Result<(), String> {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if to.is_file()
        && modified(to) >= modified(from)
        && std::fs::metadata(to).map(|m| m.len()).ok()
            == std::fs::metadata(from).map(|m| m.len()).ok()
    {
        return Ok(());
    }
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("Could not copy {} to {}: {e}", from.display(), to.display()))
}

pub const DLL_NAME: &str = "ccl.dll";
/// Windows: the DLL's import library (MSVC format, named by rustc), which OCaml's flexlink reads.
pub const DLL_IMPLIB_NAME: &str = "ccl.dll.lib";

pub fn lib_name() -> &'static str {
    if cfg!(windows) { "ccl.lib" } else { "libccl.a" }
}

/// The libraries `rustc --print native-static-libs` names, from the note's line (plain text or a JSON diagnostic).
fn native_libs_of(line: &str) -> Option<String> {
    let text = match serde_json::from_str::<cargo_metadata::Message>(line.trim()) {
        Ok(cargo_metadata::Message::CompilerMessage(m)) => m.message.message,
        _ => line.to_string(),
    };
    text.split("native-static-libs:")
        .nth(1)
        .map(|l| l.trim().to_string())
}

/// What a failed link says, on one line: the linker's own error lines (`lld-link: error: duplicate symbol: x`,
/// `LNK2005: x already defined in y`, `LNK1169`) with the `>>> defined at` locations, from the notes of rustc's
/// "linking with ... failed" diagnostic.  The command line (one huge note) and the rest are left out.
fn linker_errors(rendered: &str) -> String {
    let lines: Vec<&str> = rendered
        .lines()
        .map(|l| l.trim().trim_start_matches("= note:").trim())
        .filter(|l| !l.starts_with('"') && !l.starts_with("some arguments are omitted"))
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("error")
                || low.contains("lnk")
                || low.contains("undefined")
                || low.contains("defined at")
                || l.starts_with(">>>")
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let text = lines
        .into_iter()
        .filter(|l| seen.insert(*l))
        .collect::<Vec<_>>()
        .join(" | ");
    match text.char_indices().nth(1500) {
        Some((i, _)) => format!("{}...", &text[..i]),
        None => text,
    }
}

/// A line of cargo building the runtime (`--message-format=json`, or plain text): errors are messages (CCL's own
/// warnings are hidden), the rest status lines.  A failed link carries the linker's error lines in its text: the
/// short message format leaves them out, and "exit code: 1169" alone does not say which symbol is defined twice.
fn read_cargo_line(dir: &Path, line: &str) -> LineKind {
    let t = line.trim_start();
    if t.starts_with('{') {
        return match serde_json::from_str::<cargo_metadata::Message>(t) {
            Ok(cargo_metadata::Message::CompilerMessage(m)) => {
                match crate::build::build_message(dir, &m.message) {
                    Some(b) if b.is_error() => {
                        let linker = if b.text.starts_with("linking with") {
                            linker_errors(&b.detail)
                        } else {
                            String::new()
                        };
                        let text = if linker.is_empty() {
                            b.text
                        } else {
                            format!("{}: {linker}", b.text)
                        };
                        LineKind::Message(BuildMessage {
                            text: format!("CCL runtime: {text}"),
                            ..b
                        })
                    }
                    _ => LineKind::Skip,
                }
            }
            Ok(_) => LineKind::Skip,
            Err(_) => LineKind::Status(t.to_string()),
        };
    }
    if t.contains("native-static-libs:")
        || t.starts_with("note: Link against")
        || t.starts_with("note: native-static-libs")
    {
        return LineKind::Skip;
    }
    match super::parse_build_line(dir, line) {
        Some(m) if m.is_error() => LineKind::Message(BuildMessage {
            text: format!("CCL runtime: {}", m.text),
            ..m
        }),
        Some(_) => LineKind::Skip,
        None => LineKind::Status(t.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_search_dirs_are_read_from_build_script_output() {
        assert_eq!(
            link_search_dir("cargo:rustc-link-search=native=C:\\x\\lib").as_deref(),
            Some("C:/x/lib")
        );
        assert_eq!(
            link_search_dir("cargo:rustc-link-search=/a/b").as_deref(),
            Some("/a/b")
        );
        assert_eq!(link_search_dir("cargo:rustc-link-lib=skia"), None);
        let flags = link_search_flags(&[PathBuf::from("/a b/c"), PathBuf::from("/d")]);
        assert!(
            flags.contains(if cfg!(windows) {
                "/link /LIBPATH:\"/a b/c\" /LIBPATH:/d"
            } else {
                "-L\"/a b/c\" -L/d"
            }),
            "{flags}"
        );
        let d = std::env::temp_dir().join(format!("rs-ls-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (b, out) = (d.join("build").join("skia-1"), d.join("skia-out"));
        std::fs::create_dir_all(&b).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("skia.lib"), "").unwrap();
        std::fs::write(
            b.join("output"),
            format!(
                "cargo:rustc-link-search=native={}
cargo:rustc-link-search=native=/nowhere
",
                out.display()
            ),
        )
        .unwrap();
        assert_eq!(
            link_search_dirs(&d),
            [PathBuf::from(out.to_string_lossy().replace('\\', "/"))]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A Skia runtime's list names `skia.lib`, `skia-bindings.lib` and `windows.0.52.0.lib`, which are
    /// not system libraries: a static link (a Nim Release build) also needs the folders that hold them.
    #[test]
    fn native_libs_name_the_folders_of_skias_libraries() {
        let d = std::env::temp_dir().join(format!("rs-nl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let rt = Runtime {
            root: d.join("rt"),
            packages: Vec::new(),
            skia: true,
            tui: false,
        };
        std::fs::create_dir_all(rt.lib_dir()).unwrap();
        std::fs::write(
            rt.lib_dir().join("native-libs.txt"),
            "kernel32.lib skia.lib\n",
        )
        .unwrap();
        // Without the runtime's own build output (a prebuilt runtime): the list as written.
        assert_eq!(rt.native_libs(), "kernel32.lib skia.lib");
        let release = rt.target_dir().join("release");
        let (b, out) = (
            release.join("build").join("skia-bindings-1"),
            d.join("skia out"),
        );
        std::fs::create_dir_all(&b).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("skia.lib"), "").unwrap();
        std::fs::write(
            b.join("output"),
            format!("cargo:rustc-link-search={}\n", out.display()),
        )
        .unwrap();
        let flags = link_search_flags(&link_search_dirs(&release));
        assert!(!flags.is_empty());
        assert_eq!(rt.native_libs(), format!("kernel32.lib skia.lib {flags}"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn skia_runtime_has_its_own_cache_env_and_project_markers() {
        assert!(uses_material(
            "object F: Form
  object B: MdButton
  end
end"
        ));
        assert!(!uses_material(
            "object F: Form
  object B: Button
  Caption = 'MdButton'
end"
        ));
        assert!(!uses_material("object B: Mdx"));
        assert!(skia_features(false).is_empty());
        assert_eq!(skia_features(true), ["--features", "skia,material"]);
        let plain = Runtime::with_packages(Vec::new());
        let sk = Runtime::with_packages(Vec::new()).with_skia(true);
        assert_ne!(plain.root, sk.root, "its own cache folder");
        assert!(sk.root.to_string_lossy().ends_with("-skia"));
        assert_eq!(
            sk.run_env(),
            [("CCL_WIDGETSET".to_string(), "skia".to_string())]
        );
        assert!(plain.run_env().is_empty());
        let d = std::env::temp_dir().join(format!("rs-skia-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("android")).unwrap();
        std::fs::write(d.join("android").join("AndroidManifest.xml"), "<manifest/>").unwrap();
        assert!(wants_skia(&d), "an Android project");
        std::fs::remove_dir_all(d.join("android")).unwrap();
        assert!(!wants_skia(&d));
        std::fs::write(
            d.join("ccl-widgetset"),
            "skia
",
        )
        .unwrap();
        assert!(wants_skia(&d), "the marker file");
        std::fs::remove_file(d.join("ccl-widgetset")).unwrap();
        std::fs::write(
            d.join("a.rfm"),
            "object F: Form
  object B: MdFab
  end
end
",
        )
        .unwrap();
        assert!(wants_skia(&d), "a Material control");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A cached runtime made before CCL's bindings changed gets the new checked-in files, the generated ones
    /// included (an old `args.ml` beside a new class file does not build); one with packages keeps its generated files.
    #[test]
    fn seeding_replaces_stale_bindings_unless_packages_made_them() {
        let dir = std::env::temp_dir().join(format!("rs-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("from.ml"), dir.join("to").join("args.ml"));
        std::fs::write(&from, "(* Generated by ccl-bindgen *)\nnew").unwrap();
        let plain = Runtime::with_packages(Vec::new());
        plain.seed_file(&from, &to).unwrap();
        assert!(
            std::fs::read_to_string(&to).unwrap().ends_with("new"),
            "missing: copied"
        );
        std::fs::write(&to, "(* Generated by ccl-bindgen *)\nold").unwrap();
        plain.seed_file(&from, &to).unwrap();
        assert!(
            std::fs::read_to_string(&to).unwrap().ends_with("new"),
            "stale: replaced"
        );
        std::fs::write(&to, "(* Generated by ccl-bindgen *)\nold").unwrap();
        let pkg = PackageInfo {
            name: "g".into(),
            dir: PathBuf::from("/pk/g"),
            palette: String::new(),
            description: String::new(),
            rpk: None,
            engines: false,
        };
        Runtime::with_packages(vec![pkg.clone()])
            .seed_file(&from, &to)
            .unwrap();
        assert!(
            std::fs::read_to_string(&to).unwrap().ends_with("old"),
            "with packages: kept"
        );
        std::fs::write(&to, "hand written").unwrap();
        Runtime::with_packages(vec![pkg])
            .seed_file(&from, &to)
            .unwrap();
        assert!(
            std::fs::read_to_string(&to).unwrap().ends_with("new"),
            "not generated: replaced"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_runtime_crate_is_bindings_capi_with_the_packages() {
        let capi = "[package]\nname = \"ccl-capi\"\n\n[lib]\nname = \"ccl\"\ncrate-type = [\"staticlib\", \"cdylib\"]\n\n[dependencies]\nccl_core = { package = \"ccl\", path = \"../../crates/ccl\", default-features = false, features = [\"reflect-methods\"] }\n\n[target.'cfg(not(windows))'.dependencies]\nccl_core = { package = \"ccl\", path = \"../../crates/ccl\", default-features = false, features = [\"gtk\", \"reflect-methods\"] }\n\n[workspace]\n";
        let none = Runtime::with_packages(Vec::new());
        let m = none.manifest(capi).unwrap();
        let ccl = crate::codegen::ccl_crate_dir(&crate::codegen::ccl_path());
        assert_eq!(m.matches(&format!("path = \"{ccl}\"")).count(), 2, "{m}");
        assert!(
            m.contains("crate-type = [\"staticlib\", \"cdylib\"]")
                && m.contains("reflect-methods")
                && !m.contains("[patch"),
            "{m}"
        );
        assert!(none.packages_code().contains("fn ccl_register_packages"));
        let pkg = PackageInfo {
            name: "my-gauges".into(),
            dir: PathBuf::from("/pk/gauges"),
            palette: String::new(),
            description: String::new(),
            rpk: None,
            engines: false,
        };
        let with = Runtime::with_packages(vec![pkg]);
        assert_ne!(with.root, none.root, "a runtime per set of packages");
        let m = with.manifest(capi).unwrap();
        assert!(
            m.contains("my-gauges = { path = \"/pk/gauges\" }") && m.contains("[patch.crates-io]"),
            "{m}"
        );
        assert!(
            with.packages_code()
                .contains("my_gauges::register_classes(&mut c.app().classes);")
        );
        assert_eq!(
            Runtime::with_packages(Vec::new()),
            none,
            "the same for the same packages"
        );
        // ccl-bindgen registers the packages, so their classes are typed.
        let src = "fn a() {}\n// rust-studio: packages (x)\nfn register_packages(_classes: &mut ccl_core::component::ClassRegistry) {}\n// rust-studio: end packages\nfn b() {}\n";
        assert_eq!(none.bindgen_code(src), src);
        let code = with.bindgen_code(src);
        assert!(code.contains("fn register_packages(classes: &mut ccl_core::component::ClassRegistry) {\n    my_gauges::register_classes(classes);\n}\n// rust-studio: end packages\nfn b() {}"), "{code}");
        let real = std::fs::read_to_string(
            bindings_dir()
                .join("capi")
                .join("src")
                .join("bin")
                .join("ccl-bindgen.rs"),
        )
        .unwrap();
        assert!(
            with.bindgen_code(&real)
                .contains("my_gauges::register_classes(classes);"),
            "the marker is in ccl-bindgen.rs"
        );
    }

    #[test]
    fn cargo_lines_of_the_runtime() {
        let d = Path::new("x");
        assert!(
            matches!(read_cargo_line(d, "   Compiling ccl v0.1.0"), LineKind::Status(s) if s == "Compiling ccl v0.1.0")
        );
        assert!(matches!(
            read_cargo_line(d, "src/a.rs:1:2: warning: unused"),
            LineKind::Skip
        ));
        assert!(
            matches!(read_cargo_line(d, "src/a.rs:1:2: error: bad"), LineKind::Message(m) if m.text == "CCL runtime: bad")
        );
        assert!(matches!(
            read_cargo_line(d, "note: native-static-libs: -lgcc_s -lc"),
            LineKind::Skip
        ));
    }

    #[test]
    fn a_failed_link_shows_the_linker_lines() {
        let rendered = "error: linking with `link.exe` failed: exit code: 1169\n  |\n  = note:  \"link.exe\" \"/NOLOGO\" \"x.o\"\n  = note: msvcprt.lib(vector_algorithms.obj) : error LNK2005: __std_search_1 already defined in ccl.rlib(a.o)\n          LINK : fatal error LNK1169: one or more multiply defined symbols found\n";
        let json = serde_json::json!({"reason": "compiler-message", "package_id": "ccl-capi 0.1.0 (path+file:///c)", "manifest_path": "/c/Cargo.toml",
            "target": {"kind": ["lib"], "crate_types": ["lib"], "name": "ccl", "src_path": "/c/src/lib.rs", "edition": "2024", "doc": true, "doctest": true, "test": true},
            "message": {"$message_type": "diagnostic", "message": "linking with `link.exe` failed: exit code: 1169", "code": null, "level": "error", "spans": [], "children": [], "rendered": rendered}});
        let LineKind::Message(m) = read_cargo_line(Path::new("x"), &json.to_string()) else {
            panic!("not a message")
        };
        assert!(
            m.text
                .starts_with("CCL runtime: linking with `link.exe` failed: exit code: 1169: "),
            "{}",
            m.text
        );
        assert!(
            m.text
                .contains("LNK2005: __std_search_1 already defined in ccl.rlib(a.o)"),
            "{}",
            m.text
        );
        assert!(m.text.contains("LNK1169"), "{}", m.text);
        assert!(!m.text.contains("/NOLOGO"), "{}", m.text);
        assert_eq!(
            native_libs_of("note: native-static-libs: -lc -lm").as_deref(),
            Some("-lc -lm")
        );
    }

    // ---- the cache: stamp, fast path, lock, prebuilt ----

    #[cfg(unix)]
    mod cache {
        use super::*;
        use crate::build::BuildEvent;
        use std::os::unix::fs::PermissionsExt;

        fn scratch(name: &str) -> PathBuf {
            let d = std::env::temp_dir().join(format!("ccl-cache-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            d
        }
        fn script(path: &Path, text: &str) {
            std::fs::write(path, text).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        /// A `cargo` that makes the files a build makes and logs its calls (not `-vV`) beside the target folder.
        fn fake_cargo(dir: &Path) -> PathBuf {
            let p = dir.join("cargo");
            script(
                &p,
                "#!/bin/sh\nT=\"$CARGO_TARGET_DIR\"\ncase \"$1\" in -vV) echo \"cargo 9.9.9 (fake)\"; echo \"release: 9.9.9\"; exit 0;; esac\nmkdir -p \"$T/release\"\necho \"$1\" >> \"$T/../cargo-calls.log\"\nif [ \"$1\" = build ] && [ -e \"$T/../fail\" ]; then echo \"error: boom\"; exit 1; fi\nmkdir -p \"$T/release\"\ncase \"$1\" in\n rustc) echo \"   Compiling ccl v0.1.0\"; : > \"$T/release/libccl.a\"; : > \"$T/release/libccl.so\"; echo \"note: native-static-libs: -lc -lm\" >&2;;\n build) printf '#!/bin/sh\\necho \"// classes $2\"\\n' > \"$T/release/ccl-bindgen\"; chmod +x \"$T/release/ccl-bindgen\";;\nesac\n",
            );
            p
        }
        fn calls(rt: &Runtime) -> Vec<String> {
            std::fs::read_to_string(rt.root.join("cargo-calls.log"))
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect()
        }
        fn run(steps: Vec<BuildStep>) -> (bool, Vec<String>) {
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            let _job = crate::build::start_steps(
                steps,
                None,
                Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
            );
            let mut lines = Vec::new();
            loop {
                match rx
                    .recv_timeout(std::time::Duration::from_secs(120))
                    .expect("the build ends")
                {
                    BuildEvent::Status(s) => lines.push(s),
                    BuildEvent::Message(m) => lines.push(format!("{}: {}", m.level, m.text)),
                    BuildEvent::Finished { success, .. } => return (success, lines),
                }
            }
        }
        fn has(lines: &[String], text: &str) -> bool {
            lines.iter().any(|l| l.contains(text))
        }

        #[test]
        fn a_second_build_of_the_same_runtime_runs_no_cargo() {
            let d = scratch("fast");
            let cargo = fake_cargo(&d);
            let rt = Runtime {
                root: d.join("rt"),
                packages: Vec::new(),
                skia: false,
                tui: false,
            };
            let (ok, lines) = run(rt.steps_with(&cargo, None));
            assert!(ok, "{lines:?}");
            assert!(has(&lines, "rebuilding because first use"), "{lines:?}");
            assert_eq!(calls(&rt), ["rustc", "build"]);
            assert!(
                rt.root.join(".stamp").is_file() && rt.native_libs() == "-lc -lm",
                "the stamp is written last"
            );
            // Another project, the same packages: nothing runs.
            let again = Runtime {
                root: rt.root.clone(),
                packages: Vec::new(),
                skia: false,
                tui: false,
            };
            let (ok, lines) = run(again.steps_with(&cargo, None));
            assert!(
                ok && has(&lines, "up to date (cached)") && !has(&lines, "Compiling"),
                "{lines:?}"
            );
            assert_eq!(calls(&rt).len(), 2, "no new cargo call");
            assert!(
                has(&lines, "CCL runtime cache:"),
                "the report line: {lines:?}"
            );
            // The toolchain changed: rebuilt, and told why.
            script(
                &cargo,
                &std::fs::read_to_string(&cargo)
                    .unwrap()
                    .replace("9.9.9", "9.9.10"),
            );
            let (ok, lines) = run(again.steps_with(&cargo, None));
            assert!(
                ok && has(&lines, "rebuilding because the Rust toolchain changed"),
                "{lines:?}"
            );
            assert_eq!(calls(&rt).len(), 4);
            // A file of the runtime is gone: rebuilt.
            std::fs::remove_file(rt.lib_dir().join("native-libs.txt")).unwrap();
            let (ok, lines) = run(again.steps_with(&cargo, None));
            assert!(
                ok && has(&lines, "files are missing")
                    && rt.lib_dir().join("native-libs.txt").is_file(),
                "{lines:?}"
            );
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn another_package_set_rebuilds_and_a_failed_build_leaves_no_stamp() {
            let d = scratch("pk");
            let cargo = fake_cargo(&d);
            let rt = Runtime {
                root: d.join("rt"),
                packages: Vec::new(),
                skia: false,
                tui: false,
            };
            assert!(run(rt.steps_with(&cargo, None)).0);
            let pkdir = d.join("gauges");
            std::fs::create_dir_all(pkdir.join("src")).unwrap();
            std::fs::write(
                pkdir.join("src").join("lib.rs"),
                "pub fn register_classes(_: &mut ccl::component::ClassRegistry) {}",
            )
            .unwrap();
            let pkg = PackageInfo {
                name: "my-gauges".into(),
                dir: pkdir.clone(),
                palette: String::new(),
                description: String::new(),
                rpk: None,
                engines: false,
            };
            let with = Runtime {
                root: rt.root.clone(),
                packages: vec![pkg],
                skia: false,
                tui: false,
            };
            std::fs::write(rt.root.join("fail"), "").unwrap();
            let (ok, lines) = run(with.steps_with(&cargo, None));
            assert!(
                !ok && has(&lines, "rebuilding because the component packages changed"),
                "{lines:?}"
            );
            assert!(
                !rt.root.join(".stamp").exists(),
                "a failed build leaves no stamp"
            );
            assert!(
                RuntimeLock::try_acquire(&rt.root).unwrap().is_some(),
                "and the lock is let go"
            );
            std::fs::remove_file(rt.root.join("fail")).unwrap();
            assert!(run(with.steps_with(&cargo, None)).0);
            let n = calls(&rt).len();
            let (ok, lines) = run(with.steps_with(&cargo, None));
            assert!(
                ok && has(&lines, "up to date (cached)") && calls(&rt).len() == n,
                "{lines:?}"
            );
            // Editing the package's source rebuilds it.
            std::fs::write(
                pkdir.join("src").join("lib.rs"),
                "pub fn register_classes(_: &mut ccl::component::ClassRegistry) { }\n",
            )
            .unwrap();
            let (ok, lines) = run(with.steps_with(&cargo, None));
            assert!(
                ok && has(&lines, "a component package's sources changed"),
                "{lines:?}"
            );
            let _ = std::fs::remove_dir_all(&d);
        }

        fn fake_prebuilt(d: &Path, id: &str) -> Prebuilt {
            fake_prebuilt_with(d, id, "-lc\n")
        }

        fn fake_prebuilt_with(d: &Path, id: &str, libs: &str) -> Prebuilt {
            let p = d.join("prebuilt");
            std::fs::create_dir_all(p.join("lib")).unwrap();
            std::fs::create_dir_all(p.join("bin")).unwrap();
            std::fs::write(
                p.join("prebuilt.stamp"),
                format!(
                    "target={}\npackages=\nid={id}\nrecipe={}\n",
                    capi_cache::target_name(),
                    capi_cache::RECIPE
                ),
            )
            .unwrap();
            std::fs::write(p.join("lib").join(lib_name()), "lib").unwrap();
            std::fs::write(p.join("lib").join("native-libs.txt"), libs).unwrap();
            script(
                &p.join("bin").join("ccl-bindgen"),
                "#!/bin/sh\necho \"// prebuilt classes $2\"\n",
            );
            Prebuilt::open(&p, &capi_cache::target_name()).expect("a complete prebuilt runtime")
        }

        #[test]
        fn the_prebuilt_runtime_seeds_the_cache_without_cargo() {
            let d = scratch("seed");
            let cargo = fake_cargo(&d);
            let pre = fake_prebuilt(&d, "p1");
            let rt = Runtime {
                root: d.join("rt"),
                packages: Vec::new(),
                skia: false,
                tui: false,
            };
            let (ok, lines) = run(rt.steps_with(&cargo, Some(pre.clone())));
            assert!(
                ok && has(&lines, "copied from the installed prebuilt runtime"),
                "{lines:?}"
            );
            assert!(calls(&rt).is_empty(), "no cargo");
            assert_eq!(rt.native_libs(), "-lc");
            assert!(
                std::fs::read_to_string(rt.nim_dir().join("ccl_classes.nim"))
                    .unwrap()
                    .contains("prebuilt classes nim")
            );
            assert!(
                std::fs::read_to_string(rt.zig_dir().join("ccl_classes.zig"))
                    .unwrap()
                    .contains("prebuilt classes zig")
            );
            let stamp = capi_cache::read_stamp(&rt.root).unwrap();
            assert_eq!(
                (stamp.get("source"), stamp.get("prebuilt-id")),
                ("prebuilt", "p1")
            );
            // Again: cached, and not even the toolchain is asked.
            let (ok, lines) = run(rt.steps_with(&cargo, Some(pre)));
            assert!(
                ok && has(
                    &lines,
                    "up to date (cached, from the installed prebuilt runtime)"
                ),
                "{lines:?}"
            );
            // An updated installation (another id) is copied again.
            let newer = fake_prebuilt(&d, "p2");
            let (ok, lines) = run(rt.steps_with(&cargo, Some(newer)));
            assert!(
                ok && has(&lines, "the installed prebuilt runtime was updated"),
                "{lines:?}"
            );
            assert_eq!(
                capi_cache::read_stamp(&rt.root).unwrap().get("prebuilt-id"),
                "p2"
            );
            // Packages: the prebuilt has none, so the runtime is built.
            let pkdir = d.join("pk");
            std::fs::create_dir_all(&pkdir).unwrap();
            let pkg = PackageInfo {
                name: "pk".into(),
                dir: pkdir,
                palette: String::new(),
                description: String::new(),
                rpk: None,
                engines: false,
            };
            let with = Runtime {
                root: d.join("rt2"),
                packages: vec![pkg],
                skia: false,
                tui: false,
            };
            let (ok, lines) = run(with.steps_with(&cargo, Some(fake_prebuilt(&d, "p2"))));
            assert!(
                ok && has(&lines, "rebuilding because first use") && calls(&with).len() == 2,
                "{lines:?}"
            );
            let _ = std::fs::remove_dir_all(&d);
        }

        const SHORT_LIBS: &str = "gdi32.lib kernel32.lib gdi32.lib winspool.lib user32.lib gdi32.lib user32.lib shell32.lib\r\n";
        const FULL_LIBS: &str = "gdi32.lib kernel32.lib winspool.lib user32.lib shell32.lib shcore.lib msimg32.lib ole32.lib comdlg32.lib comctl32.lib advapi32.lib imm32.lib dwmapi.lib ntdll.lib uxtheme.lib userenv.lib ws2_32.lib dbghelp.lib /defaultlib:msvcrt\r\n";

        fn plain(d: &Path, name: &str) -> Runtime {
            Runtime {
                root: d.join(name),
                packages: Vec::new(),
                skia: false,
                tui: false,
            }
        }

        #[test]
        fn a_prebuilt_runtime_with_a_truncated_library_list_is_built_instead() {
            let d = scratch("short");
            let cargo = fake_cargo(&d);
            let rt = plain(&d, "rt");
            let (ok, lines) =
                run(rt.steps_with(&cargo, Some(fake_prebuilt_with(&d, "p1", SHORT_LIBS))));
            assert!(
                ok && has(&lines, "library list looked truncated")
                    && has(&lines, "rebuilding because"),
                "{lines:?}"
            );
            assert_eq!(calls(&rt).len(), 2, "cargo built the runtime");
            assert_eq!(
                rt.native_libs(),
                "-lc -lm",
                "the list is the one cargo printed"
            );
            assert_ne!(
                capi_cache::read_stamp(&rt.root).unwrap().get("source"),
                "prebuilt"
            );
            // A prebuilt with the full list is used.
            let good = plain(&d, "rt-good");
            let (ok, lines) =
                run(good.steps_with(&cargo, Some(fake_prebuilt_with(&d, "p2", FULL_LIBS))));
            assert!(
                ok && has(&lines, "copied from the installed prebuilt runtime"),
                "{lines:?}"
            );
            assert!(calls(&good).is_empty(), "no cargo");
            assert_eq!(good.native_libs(), FULL_LIBS.trim());
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn a_seeded_runtime_with_a_truncated_list_is_not_reused() {
            let d = scratch("stale");
            let cargo = fake_cargo(&d);
            let good = fake_prebuilt_with(&d, "p1", FULL_LIBS);
            let rt = plain(&d, "rt");
            let (ok, _) = run(rt.steps_with(&cargo, Some(good.clone())));
            assert!(ok && calls(&rt).is_empty());
            // The cache holds what an older installation seeded.
            std::fs::write(rt.lib_dir().join("native-libs.txt"), SHORT_LIBS).unwrap();
            let (ok, lines) = run(rt.steps_with(&cargo, Some(good)));
            assert!(
                ok && has(&lines, "looked truncated")
                    && has(&lines, "copied from the installed prebuilt runtime"),
                "{lines:?}"
            );
            assert_eq!(
                rt.native_libs(),
                FULL_LIBS.trim(),
                "replaced from the healthy prebuilt"
            );
            // With no healthy prebuilt it is built.
            std::fs::write(rt.lib_dir().join("native-libs.txt"), SHORT_LIBS).unwrap();
            let (ok, lines) = run(rt.steps_with(&cargo, None));
            assert!(ok && has(&lines, "rebuilding because"), "{lines:?}");
            assert_eq!(rt.native_libs(), "-lc -lm");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn a_prebuilt_runtime_of_another_target_or_incomplete_is_not_used() {
            let d = scratch("pre");
            let pre = fake_prebuilt(&d, "p1");
            assert!(Prebuilt::open(&pre.dir, "plan9-mips").is_none());
            std::fs::remove_file(pre.lib_dir().join("native-libs.txt")).unwrap();
            assert!(Prebuilt::open(&pre.dir, &capi_cache::target_name()).is_none());
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn two_builds_of_one_runtime_take_turns() {
            let d = scratch("lock");
            let cargo = fake_cargo(&d);
            let root = d.join("rt");
            let held = RuntimeLock::acquire(&root).unwrap();
            let rt = Runtime {
                root: root.clone(),
                packages: Vec::new(),
                skia: false,
                tui: false,
            };
            let steps = rt.steps_with(&cargo, None);
            let t = std::thread::spawn(move || run(steps));
            std::thread::sleep(std::time::Duration::from_millis(400));
            assert!(!root.join(".stamp").exists(), "the second waits");
            drop(held);
            let (ok, lines) = t.join().unwrap();
            assert!(ok && root.join(".stamp").is_file(), "{lines:?}");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn stop_ends_a_build_that_waits_for_the_runtime_lock() {
            let d = scratch("stop");
            let cargo = fake_cargo(&d);
            let rt = plain(&d, "rt");
            let held = RuntimeLock::acquire(&rt.root).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            let job = crate::build::start_steps(rt.steps_with(&cargo, None), None, move |e| {
                let _ = tx.lock().unwrap().send(e);
            });
            std::thread::sleep(std::time::Duration::from_millis(400));
            assert!(job.is_running(), "it waits for the lock");
            job.kill();
            loop {
                match rx
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .expect("Stop ends the wait while the lock is still held")
                {
                    BuildEvent::Message(m) => panic!("a stop is no error: {}", m.text),
                    BuildEvent::Finished { success, .. } => break assert!(!success),
                    BuildEvent::Status(_) => {}
                }
            }
            assert!(calls(&rt).is_empty(), "nothing was built");
            drop(held);
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
