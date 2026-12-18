//! The Haskell side of the CCL runtime ([`super::capi::Runtime`]): the `ccl-ffi` cabal package in the runtime's
//! `haskell/` folder: the hand-written core `Ccl.hs` (bindings/haskell), the modules `ccl-bindgen classes haskell`
//! generates (`Ccl/*.hs`), a cabal file Final Forge writes (it knows where the library is), and `lib/` holding the
//! static library alone, so that `-lccl` links it statically (the shared library next to it would win).
//!
//! Decision: link time, not `dlopen`.  The foreign imports are checked by GHC, only the classes a program registers
//! are linked in (as for Nim and Zig), the executable is self-contained, and no `unix`/`Win32` package is needed
//! (`base` alone has no portable `dlopen`).  The price is that the library must exist when the program is linked,
//! which the runtime's build steps guarantee.

use std::path::{Path, PathBuf};

use super::capi::Runtime;
use super::forms::write_if_changed;

/// The file that says `ccl-bindgen classes haskell` made the runtime's modules.
const GENERATED: &str = ".generated";

/// The Haskell parts of the CCL runtime (`capi::Runtime` is the core's type: these are its Haskell methods).
pub trait HaskellRuntime {
    fn haskell_dir(&self) -> PathBuf;
    fn seed_haskell(&self) -> std::io::Result<()>;
    fn install_haskell(&self, bindgen: &Path, stale: bool) -> std::io::Result<()>;
    fn write_haskell_cabal(&self) -> std::io::Result<()>;
}

impl HaskellRuntime for Runtime {
    /// The `ccl-ffi` package's folder.
    fn haskell_dir(&self) -> PathBuf {
        self.root.join("haskell")
    }

    /// The bindings that come with CCL (`bindings/haskell`: the core and the checked-in generated modules), copied
    /// when missing, so the language server knows CCL before the first build.
    fn seed_haskell(&self) -> std::io::Result<()> {
        // Editor seeding must not mutate a snapshot's inputs during publication
        // or wait for a native build; its installer supplies the bindings then.
        let Some(_lock) = super::capi_cache::RuntimeLock::try_acquire(&self.root)? else {
            return Ok(());
        };
        let from = Path::new(&crate::designer::codegen::ccl_path())
            .join("bindings")
            .join("haskell");
        let mut files = vec![PathBuf::from("Ccl.hs")];
        // Once the generator has run (`.generated`), its modules are the whole class set: the checked-in ones (a
        // Windows-generated subset, no Material or ext classes) must not be put back over them.
        if !self.haskell_dir().join(GENERATED).exists() {
            files.push(PathBuf::from("modules.txt"));
            for e in std::fs::read_dir(from.join("Ccl"))
                .into_iter()
                .flatten()
                .flatten()
            {
                files.push(Path::new("Ccl").join(e.file_name()));
            }
        }
        for f in files {
            self.seed_file(&from.join(&f), &self.haskell_dir().join(&f))?;
        }
        self.write_haskell_cabal()
    }

    /// The core copied from CCL and the generated modules made by `bindgen`; `stale`: they are made again.
    fn install_haskell(&self, bindgen: &Path, stale: bool) -> std::io::Result<()> {
        let from = Path::new(&crate::designer::codegen::ccl_path())
            .join("bindings")
            .join("haskell")
            .join("Ccl.hs");
        if from.is_file() {
            write_if_changed(
                &self.haskell_dir().join("Ccl.hs"),
                &std::fs::read_to_string(&from)?,
            )?;
        }
        // `modules.txt` alone is no sign of a generated set: the seed brings the checked-in one (older than the class
        // list: no Material classes, no ext ones), so a marker says the generator ran.
        let marker = self.haskell_dir().join(GENERATED);
        if stale || !marker.exists() || !self.haskell_dir().join("modules.txt").exists() {
            let mut cmd = std::process::Command::new(bindgen);
            cmd.args(["classes", "haskell"])
                .arg(self.haskell_dir())
                .stdin(std::process::Stdio::null());
            crate::workflow::hide_console(&mut cmd);
            let out = cmd.output()?;
            if !out.status.success() {
                return Err(std::io::Error::other(format!(
                    "ccl-bindgen classes haskell failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
            std::fs::write(&marker, "ccl-bindgen classes haskell\n")?;
        }
        self.write_haskell_cabal()
    }

    /// `ccl-ffi.cabal` and `lib/`: the package over the static library (Windows: the DLL).
    fn write_haskell_cabal(&self) -> std::io::Result<()> {
        let dir = self.haskell_dir();
        std::fs::create_dir_all(&dir)?;
        let mut modules: Vec<String> = std::fs::read_to_string(dir.join("modules.txt"))
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        modules.insert(0, "Ccl".into());
        let slash = |p: &Path| p.to_string_lossy().replace('\\', "/");
        let (libdir, libs) = if cfg!(windows) {
            (slash(&self.dll_dir()), vec!["ccl".to_string()])
        } else {
            // The static library alone in a folder of its own.
            let lib = dir.join("lib");
            std::fs::create_dir_all(&lib)?;
            let link = lib.join(super::capi::lib_name());
            let target = self.lib_file();
            if std::fs::read_link(&link).ok().as_deref() != Some(target.as_path()) {
                let _ = std::fs::remove_file(&link);
                #[cfg(unix)]
                std::os::unix::fs::symlink(&target, &link)?;
            }
            let mut libs = vec!["ccl".to_string()];
            let mut native: Vec<String> = self
                .native_libs()
                .split_whitespace()
                .filter_map(|w| w.strip_prefix("-l").map(str::to_string))
                .filter(|l| l != "c")
                .collect();
            if native.is_empty() {
                native = ["dl", "gcc_s", "util", "rt", "pthread", "m"]
                    .map(String::from)
                    .to_vec();
            }
            for l in native {
                if !libs.contains(&l) {
                    libs.push(l);
                }
            }
            (slash(&lib), libs)
        };
        let text = format!(
            "cabal-version:      2.4\n-- Made by Final Forge from bindings/haskell: the CCL runtime of Haskell projects.  Do not edit.\nname:               ccl-ffi\nversion:            0.1.0.0\nsynopsis:           CCL over the C ABI (ccl.h), base only\nbuild-type:         Simple\n\nlibrary\n    default-language: Haskell2010\n    hs-source-dirs:   .\n    exposed-modules:  {}\n    build-depends:    base >=4.14 && <5\n    extra-lib-dirs:   {libdir}\n    extra-libraries:  {}\n    ld-options:       -Wl,--gc-sections\n",
            modules.join("\n                      "),
            libs.join(" ")
        );
        write_if_changed(&dir.join("ccl-ffi.cabal"), &text)?;
        Ok(())
    }
}
