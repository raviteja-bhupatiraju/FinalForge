//! Finding out what is missing: by looking (a program on the `PATH`, a
//! library file, a probe command), never by guessing.  [`Probe`] is what
//! looks; the tests give a fake one with a fake `PATH`.

use std::path::{Path, PathBuf};

use super::deps::{self, Check, Dep};

/// What the checks look at.
pub trait Probe {
    /// Whether program `name` is found (on the `PATH` and in the tool folders).
    fn program(&self, name: &str) -> bool;
    /// Whether a library file matching `pattern` (`*` is any text) is in the library folders.
    fn library(&self, pattern: &str) -> bool;
    /// Whether the file exists.
    fn file(&self, path: &str) -> bool;
    /// Whether the command exits with 0.
    fn runs(&self, argv: &[&str]) -> bool;
}

/// Whether `check` passes.
pub fn passes(check: &Check, p: &dyn Probe) -> bool {
    match check {
        Check::AnyProgram(names) => names.iter().any(|n| p.program(n)),
        Check::All(list) => list.iter().all(|c| passes(c, p)),
        Check::Library(pat) => p.library(pat),
        Check::File(paths) => paths.iter().any(|x| p.file(x)),
        Check::Runs(argv) => {
            // A probe that runs a program needs the program: no python3, no venv.
            argv.first()
                .is_some_and(|prog| *prog == "sh" || p.program(prog))
                && p.runs(argv)
        }
    }
}

/// Whether `dep` is there.
pub fn present(dep: Dep, p: &dyn Probe) -> bool {
    passes(&deps::info_of(dep).check, p)
}

/// The dependencies of `wanted` that are not there.
pub fn missing(wanted: &[Dep], p: &dyn Probe) -> Vec<Dep> {
    wanted.iter().copied().filter(|d| !present(*d, p)).collect()
}

/// `*` pattern match (any text), the whole name.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let mut rest = name;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(part) else {
                return false;
            };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(part) && rest.len() >= part.len();
        } else {
            let Some(at) = rest.find(part) else {
                return false;
            };
            rest = &rest[at + part.len()..];
        }
    }
    true
}

/// The folders libraries are in on Linux.
pub fn library_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for base in [
        "/usr/lib",
        "/usr/lib64",
        "/lib",
        "/lib64",
        "/usr/local/lib",
        "/usr/local/lib64",
    ] {
        v.push(base.into());
        for multi in [
            "x86_64-linux-gnu",
            "aarch64-linux-gnu",
            "arm-linux-gnueabihf",
            "riscv64-linux-gnu",
            "powerpc64le-linux-gnu",
            "i386-linux-gnu",
        ] {
            v.push(Path::new(base).join(multi));
        }
    }
    if let Some(paths) = std::env::var_os("LD_LIBRARY_PATH") {
        v.extend(std::env::split_paths(&paths));
    }
    v
}

thread_local! {
    static OVERRIDE: std::cell::RefCell<Option<std::rc::Rc<dyn Probe>>> = const { std::cell::RefCell::new(None) };
}

/// Replaces what [`CurrentProbe`] looks at (tests give a fake machine); `None`: the real one.
pub fn set_override(p: Option<std::rc::Rc<dyn Probe>>) {
    OVERRIDE.with(|o| *o.borrow_mut() = p);
}

/// The probe the dialogs use: the override when set, else the real system.
pub struct CurrentProbe;

impl Probe for CurrentProbe {
    fn program(&self, name: &str) -> bool {
        OVERRIDE
            .with(|o| o.borrow().clone())
            .map_or_else(|| SystemProbe.program(name), |p| p.program(name))
    }
    fn library(&self, pattern: &str) -> bool {
        OVERRIDE
            .with(|o| o.borrow().clone())
            .map_or_else(|| SystemProbe.library(pattern), |p| p.library(pattern))
    }
    fn file(&self, path: &str) -> bool {
        OVERRIDE
            .with(|o| o.borrow().clone())
            .map_or_else(|| SystemProbe.file(path), |p| p.file(path))
    }
    fn runs(&self, argv: &[&str]) -> bool {
        OVERRIDE
            .with(|o| o.borrow().clone())
            .map_or_else(|| SystemProbe.runs(argv), |p| p.runs(argv))
    }
}

/// The real system.
pub struct SystemProbe;

impl Probe for SystemProbe {
    fn program(&self, name: &str) -> bool {
        crate::lang::install::resolve_program(name).is_some()
    }
    fn library(&self, pattern: &str) -> bool {
        library_dirs().iter().any(|d| {
            std::fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| glob_match(pattern, &e.file_name().to_string_lossy()))
        })
    }
    fn file(&self, path: &str) -> bool {
        Path::new(path).exists()
    }
    fn runs(&self, argv: &[&str]) -> bool {
        let prog = if argv[0] == "sh" {
            Some(PathBuf::from("/bin/sh"))
        } else {
            crate::lang::install::resolve_program(argv[0])
        };
        let Some(prog) = prog else { return false };
        let mut cmd = std::process::Command::new(prog);
        cmd.args(&argv[1..])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        crate::workflow::hide_console(&mut cmd);
        cmd.status().is_ok_and(|s| s.success())
    }
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::HashSet;

    /// A system with exactly these programs and libraries.
    #[derive(Default)]
    pub struct Fake {
        pub programs: HashSet<String>,
        pub libraries: Vec<String>,
        pub files: HashSet<String>,
        pub runs_ok: HashSet<String>,
    }

    impl Fake {
        pub fn with(programs: &[&str]) -> Fake {
            Fake {
                programs: programs.iter().map(|s| s.to_string()).collect(),
                ..Fake::default()
            }
        }
    }

    impl Probe for Fake {
        fn program(&self, name: &str) -> bool {
            self.programs.contains(name)
        }
        fn library(&self, pattern: &str) -> bool {
            self.libraries.iter().any(|l| glob_match(pattern, l))
        }
        fn file(&self, path: &str) -> bool {
            self.files.contains(path)
        }
        fn runs(&self, argv: &[&str]) -> bool {
            self.runs_ok.contains(&argv.join(" "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::Fake;
    use super::*;

    #[test]
    fn compiler_needs_cc_cxx_and_make() {
        assert!(!present(Dep::Compiler, &Fake::with(&["gcc"])));
        assert!(!present(Dep::Compiler, &Fake::with(&["gcc", "g++"])));
        assert!(present(Dep::Compiler, &Fake::with(&["gcc", "g++", "make"])));
        assert!(present(
            Dep::Compiler,
            &Fake::with(&["clang", "clang++", "gmake"])
        ));
    }

    #[test]
    fn an_empty_path_misses_everything_required() {
        let m = missing(
            &[Dep::CMake, Dep::Ninja, Dep::Git, Dep::Clangd],
            &Fake::default(),
        );
        assert_eq!(m, vec![Dep::CMake, Dep::Ninja, Dep::Git, Dep::Clangd]);
        let m = missing(
            &[Dep::CMake, Dep::Ninja, Dep::Git, Dep::Clangd],
            &Fake::with(&["cmake", "git"]),
        );
        assert_eq!(m, vec![Dep::Ninja, Dep::Clangd]);
    }

    #[test]
    fn libraries_are_found_by_file_name() {
        let mut f = Fake::default();
        assert!(!present(Dep::Gtk3, &f));
        f.libraries.push("libgtk-3.so.0".into());
        assert!(present(Dep::Gtk3, &f));
        assert!(!present(Dep::LibPython, &f));
        f.libraries.push("libpython3.13.so.1.0".into());
        assert!(present(Dep::LibPython, &f));
    }

    #[test]
    fn venv_is_a_probe_and_needs_python() {
        let mut f = Fake::default();
        f.runs_ok.insert("python3 -c import venv, ensurepip".into());
        // No python3 on the PATH: the probe is not even tried.
        assert!(!present(Dep::PythonVenv, &f));
        f.programs.insert("python3".into());
        assert!(present(Dep::PythonVenv, &f));
        f.runs_ok.clear();
        assert!(!present(Dep::PythonVenv, &f));
    }

    #[test]
    fn node_needs_npm_too() {
        assert!(!present(Dep::Node, &Fake::with(&["node"])));
        assert!(present(Dep::Node, &Fake::with(&["node", "npm"])));
    }

    #[test]
    fn glob_matches_shared_library_file_names() {
        assert!(glob_match("libpython3.*.so.1.0", "libpython3.12.so.1.0"));
        assert!(!glob_match("libpython3.*.so.1.0", "libpython3.12.so"));
        assert!(glob_match("libgtk-3.so.0", "libgtk-3.so.0"));
        assert!(!glob_match("libgtk-3.so.0", "libgtk-3.so.0.2"));
    }

    // Windows has no `sh` on the PATH unless Git's is added.
    #[cfg(unix)]
    #[test]
    fn the_real_probe_finds_sh() {
        assert!(SystemProbe.runs(&["sh", "-c", "true"]));
        assert!(!SystemProbe.runs(&["sh", "-c", "false"]));
        assert!(!SystemProbe.program("definitely-not-a-program-xyz"));
    }
}
