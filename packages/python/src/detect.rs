//! Finds the Pythons installed on the machine (the design-time "Auto-detect
//! Python..." verb of `PythonEngine`): the `PATH`, the Windows `py`
//! launcher, the usual install folders, pyenv, conda and virtual
//! environments.  Each candidate is asked for its version and checked for a
//! loadable library ([`crate::ffi::find_library`]).  No UI here: the IDE
//! shows the list ([`ccl::component::DesignVerbReply`]).

use std::path::{Path, PathBuf};

use ccl::component::DesignVerbReply;

use crate::ffi;

/// The oldest Python the engine supports.
pub const MIN_VERSION: (u32, u32) = (3, 10);

/// An installed Python that can be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonInstall {
    /// The interpreter (`PythonExecutable`).
    pub exe: PathBuf,
    /// `(major, minor, micro)`.
    pub version: (u32, u32, u32),
    /// The library file found for it (`DllPath` / `DllName`).
    pub library: PathBuf,
}

impl PythonInstall {
    /// `3.12.4`.
    pub fn version_text(&self) -> String {
        format!("{}.{}.{}", self.version.0, self.version.1, self.version.2)
    }
    /// The folder of the library (`DllPath`).
    pub fn library_dir(&self) -> String {
        self.library
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
    /// The file name of the library (`DllName`).
    pub fn library_name(&self) -> String {
        self.library
            .file_name()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Whether `version` is one the engine supports (3.10 and later).
pub fn is_supported(version: (u32, u32, u32)) -> bool {
    (version.0, version.1) >= MIN_VERSION
}

/// `3.12.4`, `3.13.0rc1` or `3.12.4 (main, ...)` as numbers.
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let first = text.split_whitespace().next()?;
    let mut parts = first.split('.');
    let num = |s: Option<&str>| -> Option<u32> {
        let digits: String = s?.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    let major = num(parts.next())?;
    let minor = num(parts.next())?;
    let micro = num(parts.next()).unwrap_or(0);
    Some((major, minor, micro))
}

/// The interpreters `py -0p` lists (Windows launcher): lines like
/// ` -V:3.12 *        C:\Python312\python.exe` or
/// ` -3.11-64        C:\Program Files\Python311\python.exe`.
pub fn parse_py_launcher(output: &str) -> Vec<PathBuf> {
    output
        .lines()
        .filter_map(|l| {
            let b = l.as_bytes();
            // The path starts at a drive letter (`C:\`) or a slash.
            let at = (0..b.len()).find(|&i| {
                (b[i].is_ascii_alphabetic()
                    && b.get(i + 1) == Some(&b':')
                    && matches!(b.get(i + 2), Some(b'\\' | b'/'))
                    && (i == 0 || b[i - 1] == b' '))
                    || (b[i] == b'/' && (i == 0 || b[i - 1] == b' '))
            })?;
            let p = l[at..].trim();
            (!p.is_empty()).then(|| PathBuf::from(p))
        })
        .collect()
}

/// Files named `names` in the folders of `PATH`.
fn on_path(names: &[String]) -> Vec<PathBuf> {
    let Some(path) = std::env::var_os("PATH") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for dir in std::env::split_paths(&path) {
        // The Microsoft Store's stubs open the Store instead of Python.
        if dir.to_string_lossy().contains("WindowsApps") {
            continue;
        }
        for n in names {
            let p = dir.join(n);
            if p.is_file() {
                out.push(p);
            }
        }
    }
    out
}

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

/// `dir/python` of an environment root (`bin/python3` or `python.exe`).
fn env_interpreters(root: &Path) -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["python.exe", "Scripts/python.exe"]
    } else {
        &["bin/python3", "bin/python"]
    };
    names
        .iter()
        .map(|n| root.join(n))
        .filter(|p| p.is_file())
        .collect()
}

/// The sub-folders of `dir` (sorted).
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    v.sort();
    v
}

/// Every interpreter that might be a Python, with where it was found
/// (duplicates are removed later).
pub fn candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);

    // The PATH.
    let mut names: Vec<String> = ["python3", "python"].iter().map(|n| exe_name(n)).collect();
    names.extend(
        (MIN_VERSION.1..=20)
            .rev()
            .map(|m| exe_name(&format!("python3.{m}"))),
    );
    out.extend(on_path(&names));

    // The Windows launcher.
    if cfg!(windows) {
        let mut c = std::process::Command::new("py");
        c.arg("-0p")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        if let Some(o) = c.output().ok().filter(|o| o.status.success()) {
            out.extend(parse_py_launcher(&String::from_utf8_lossy(&o.stdout)));
        }
    }

    // The usual install folders.
    let mut roots: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for base in [
            env("LOCALAPPDATA").map(|p| p.join("Programs").join("Python")),
            env("ProgramFiles").map(|p| p.join("Python")),
            Some(PathBuf::from("C:\\")),
        ]
        .into_iter()
        .flatten()
        {
            roots.extend(subdirs(&base).into_iter().filter(|d| {
                d.file_name().is_some_and(|n| {
                    n.to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with("python")
                })
            }));
        }
        for base in [env("ProgramFiles"), env("ProgramFiles(x86)")]
            .into_iter()
            .flatten()
        {
            roots.extend(subdirs(&base).into_iter().filter(|d| {
                d.file_name().is_some_and(|n| {
                    n.to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with("python3")
                })
            }));
        }
    } else {
        for dir in [
            "/usr/bin",
            "/usr/local/bin",
            "/opt/homebrew/bin",
            "/opt/local/bin",
            "/Library/Frameworks/Python.framework/Versions/Current/bin",
        ] {
            for m in (MIN_VERSION.1..=20).rev() {
                let p = Path::new(dir).join(format!("python3.{m}"));
                if p.is_file() {
                    out.push(p);
                }
            }
            let p = Path::new(dir).join("python3");
            if p.is_file() {
                out.push(p);
            }
        }
    }
    // pyenv (and pyenv-win).
    let pyenv = env("PYENV_ROOT").or_else(|| home.as_ref().map(|h| h.join(".pyenv")));
    if let Some(p) = pyenv {
        roots.extend(subdirs(&p.join("versions")));
        roots.extend(subdirs(&p.join("pyenv-win").join("versions")));
    }
    // conda and friends, and their environments.
    let mut conda: Vec<PathBuf> = Vec::new();
    if let Some(h) = &home {
        for n in [
            "anaconda3",
            "miniconda3",
            "miniforge3",
            "mambaforge",
            "micromamba",
            ".conda",
        ] {
            conda.push(h.join(n));
        }
    }
    conda.extend(
        [
            "/opt/conda",
            "/opt/miniconda3",
            "/opt/anaconda3",
            "C:\\ProgramData\\anaconda3",
            "C:\\ProgramData\\miniconda3",
        ]
        .iter()
        .map(PathBuf::from),
    );
    conda.extend(env("CONDA_PREFIX"));
    for c in conda {
        roots.extend(subdirs(&c.join("envs")));
        roots.push(c);
    }
    // The active virtual environment.
    roots.extend(env("VIRTUAL_ENV"));
    for r in roots {
        out.extend(env_interpreters(&r));
    }
    out
}

/// Asks `exe` for its version and finds its library: `None` when it is no
/// Python, is older than 3.10, or has no library to load.
pub fn probe(exe: &Path) -> Option<PythonInstall> {
    let mut c = std::process::Command::new(exe);
    c.arg("-c").arg("import sys; v = sys.version_info; print('%d.%d.%d' % (v[0], v[1], v[2])); print(sys.executable)").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    // EXT-17: a hung interpreter (a broken shim, a dead network mount) is given up on after 5 s.
    c.stdout(std::process::Stdio::piped());
    let mut child = c.spawn().ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let mut text = String::new();
    {
        use std::io::Read;
        let mut bytes = Vec::new();
        child.stdout.take()?.read_to_end(&mut bytes).ok()?;
        text.push_str(&String::from_utf8_lossy(&bytes));
    }
    let mut lines = text.lines();
    let version = parse_version(lines.next()?)?;
    if !is_supported(version) {
        return None;
    }
    let reported = lines
        .next()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from);
    // A symlink or a launcher shim is kept as found when Python agrees it
    // is the same file; otherwise Python's own answer is the interpreter.
    let exe = reported
        .filter(|r| r.is_file())
        .unwrap_or_else(|| exe.to_path_buf());
    let library = ffi::find_library("", "", &exe.to_string_lossy())
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())?;
    Some(PythonInstall {
        exe,
        version,
        library,
    })
}

/// The same file under another name (symlinks, `python3` and `python3.12`).
fn same_file(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Orders installs newest first (then by path) and drops those that are
/// the same interpreter.
pub fn tidy(mut installs: Vec<PythonInstall>) -> Vec<PythonInstall> {
    installs.sort_by(|a, b| b.version.cmp(&a.version).then_with(|| a.exe.cmp(&b.exe)));
    let mut seen: Vec<PathBuf> = Vec::new();
    installs.retain(|i| {
        let key = same_file(&i.exe);
        let fresh = !seen.contains(&key);
        seen.push(key);
        fresh
    });
    installs
}

/// All the usable Pythons on this machine, newest first.
pub fn detect() -> Vec<PythonInstall> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut found = Vec::new();
    for c in candidates() {
        let key = same_file(&c);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        if let Some(i) = probe(&c) {
            found.push(i);
        }
    }
    tidy(found)
}

/// The line the IDE shows for an install.
pub fn describe(i: &PythonInstall) -> String {
    format!("Python {}  -  {}", i.version_text(), i.exe.display())
}

/// The properties and message a chosen install gives.
pub fn apply(i: &PythonInstall) -> DesignVerbReply {
    DesignVerbReply::Set {
        props: vec![
            (
                "PythonExecutable".into(),
                i.exe.to_string_lossy().into_owned(),
            ),
            ("DllPath".into(), i.library_dir()),
            ("DllName".into(), i.library_name()),
        ],
        message: format!(
            "Python {} found: {}.",
            i.version_text(),
            i.library.display()
        ),
    }
}

/// The "Auto-detect Python..." verb over a list of installs: none gives a
/// message, one is used at once, several are offered (`choice` is the
/// interpreter picked).
pub fn verb_reply(installs: &[PythonInstall], choice: &str) -> DesignVerbReply {
    if !choice.is_empty() {
        return match installs.iter().find(|i| i.exe.to_string_lossy() == choice) {
            Some(i) => apply(i),
            None => DesignVerbReply::Message(format!(
                "{choice} is not a usable Python (3.10 or later with its library)."
            )),
        };
    }
    match installs {
        [] => DesignVerbReply::Message(format!(
            "No Python {}.{} or later was found (looked on the PATH, the py launcher, the usual install folders, pyenv and conda). Install Python from python.org, or set PythonExecutable and DllPath by hand.",
            MIN_VERSION.0, MIN_VERSION.1
        )),
        [one] => apply(one),
        many => DesignVerbReply::Choose {
            title: "Auto-detect Python: choose the Python to use".into(),
            items: many
                .iter()
                .map(|i| (describe(i), i.exe.to_string_lossy().into_owned()))
                .collect(),
        },
    }
}

/// Runs the verb: detects, then [`verb_reply`].
pub fn run_verb(choice: &str) -> DesignVerbReply {
    verb_reply(&detect(), choice)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(exe: &str, v: (u32, u32, u32)) -> PythonInstall {
        PythonInstall {
            exe: PathBuf::from(exe),
            version: v,
            library: PathBuf::from("/usr/lib/libpython3.so"),
        }
    }

    #[test]
    fn python_version_strings_are_parsed() {
        assert_eq!(parse_version("3.12.4"), Some((3, 12, 4)));
        assert_eq!(parse_version("3.13.0rc1"), Some((3, 13, 0)));
        assert_eq!(parse_version("3.11 (main, Jun 1)"), Some((3, 11, 0)));
        assert_eq!(parse_version("nonsense"), None);
        assert!(
            is_supported((3, 10, 0))
                && is_supported((3, 12, 1))
                && !is_supported((3, 9, 18))
                && !is_supported((2, 7, 18))
        );
    }

    #[test]
    fn launcher_listing_parses() {
        let text = " -V:3.13 *        C:\\Python313\\python.exe\n -V:3.11          C:\\Program Files\\Python311\\python.exe\n -3.9-64          C:\\Python39\\python.exe\n";
        let v = parse_py_launcher(text);
        assert_eq!(
            v,
            vec![
                PathBuf::from("C:\\Python313\\python.exe"),
                PathBuf::from("C:\\Program Files\\Python311\\python.exe"),
                PathBuf::from("C:\\Python39\\python.exe")
            ]
        );
        assert!(parse_py_launcher("No installed Pythons found!").is_empty());
    }

    #[test]
    fn installs_are_ordered_newest_first_without_duplicates() {
        let v = tidy(vec![
            install("/x/python3.10", (3, 10, 1)),
            install("/x/python3.12", (3, 12, 4)),
            install("/x/python3.12", (3, 12, 4)),
        ]);
        assert_eq!(
            v.iter().map(|i| i.version_text()).collect::<Vec<_>>(),
            ["3.12.4", "3.10.1"]
        );
    }

    #[test]
    fn design_verb_reply_sets_the_executable_or_lists_choices() {
        assert!(
            matches!(verb_reply(&[], ""), DesignVerbReply::Message(m) if m.contains("No Python"))
        );
        let one = install("/x/python3.12", (3, 12, 4));
        match verb_reply(std::slice::from_ref(&one), "") {
            DesignVerbReply::Set { props, .. } => {
                assert_eq!(
                    props[0],
                    ("PythonExecutable".to_string(), "/x/python3.12".to_string())
                );
                assert_eq!(props[1], ("DllPath".to_string(), "/usr/lib".to_string()));
                assert_eq!(
                    props[2],
                    ("DllName".to_string(), "libpython3.so".to_string())
                );
            }
            other => panic!("{other:?}"),
        }
        let two = [one.clone(), install("/y/python3.11", (3, 11, 0))];
        let DesignVerbReply::Choose { items, .. } = verb_reply(&two, "") else {
            panic!("a choice")
        };
        assert_eq!(items.len(), 2);
        assert!(items[0].0.contains("3.12.4") && items[0].1 == "/x/python3.12");
        assert!(matches!(
            verb_reply(&two, "/y/python3.11"),
            DesignVerbReply::Set { .. }
        ));
        assert!(matches!(
            verb_reply(&two, "/nope"),
            DesignVerbReply::Message(_)
        ));
    }

    #[test]
    #[ignore = "external: Python installed on this machine"]
    fn what_is_detected_is_usable() {
        assert!(!detect().is_empty(), "no Python found");
        for i in detect() {
            assert!(is_supported(i.version) && i.library.is_file(), "{i:?}");
        }
    }

    /// EXT-17: an interpreter that never answers is given up on.
    #[cfg(unix)]
    #[test]
    // EXT-17
    fn a_hung_interpreter_probe_is_given_up_on() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ext17-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let exe = dir.join("python3");
        std::fs::write(&exe, "#!/bin/sh\nexec sleep 60\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = std::time::Instant::now();
        assert!(probe(&exe).is_none());
        assert!(t.elapsed() < std::time::Duration::from_secs(20));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
