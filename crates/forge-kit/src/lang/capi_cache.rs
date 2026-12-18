//! The cache discipline of the CCL runtime ([`super::capi`]): what makes a
//! cached runtime still good, so that a project's build starts at once
//! instead of asking cargo (which rebuilds CCL whenever it doubts).
//!
//! * a **stamp** (`<runtime>/.stamp`, plain `key=value` lines) records what
//!   the runtime was made from: the Final Forge version, the CCL folder and a
//!   fingerprint of its sources, the component packages, the Rust toolchain,
//!   the target and the recipe.  When the stamp matches and the files are
//!   there, no cargo runs at all.  It is written last and atomically, and
//!   removed before a rebuild starts, so a crashed build leaves none;
//! * a **lock** (`<runtime>/.lock`) so that two builds (two projects) never
//!   make the same runtime at once: the second waits, then finds it cached;
//! * a **prebuilt runtime** the installer carries (`<app>/ccl-runtime/<os>-<arch>`):
//!   copied into the cache instead of compiling CCL, when the project needs no
//!   component package.
//!
//! The file times of CCL's sources matter to cargo, not to this module: a
//! source whose time lies in the future (an installer that stores local
//! times, a clock that runs behind) makes cargo rebuild forever, so
//! [`tree_fingerprint`] sets such times to now.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The file recording what a runtime was made from.
pub const STAMP_FILE: &str = ".stamp";
/// The file whose lock serializes the builds of one runtime.
pub const LOCK_FILE: &str = ".lock";
/// The file naming a prebuilt runtime (`id=`, `target=`).
pub const PREBUILT_STAMP: &str = "prebuilt.stamp";
/// Changes when the recipe (the crate, the cargo calls, the installed files) does.
pub const RECIPE: &str = "3";

// ---- paths ---------------------------------------------------------------------------

/// `\\?\C:\x` and `\\?\UNC\srv\share` without the verbatim prefix.
pub fn strip_verbatim(path: &str) -> String {
    if let Some(r) = path
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| path.strip_prefix("//?/UNC/"))
    {
        return format!(r"\\{r}");
    }
    path.strip_prefix(r"\\?\")
        .or_else(|| path.strip_prefix(r"\\.\"))
        .or_else(|| path.strip_prefix("//?/"))
        .unwrap_or(path)
        .to_string()
}

/// A path as text that is the same for every spelling of it: forward slashes, no verbatim
/// (`\\?\`) prefix, no `.` or empty segments, no trailing slash, and on `windows` lower case
/// (drive letter and names).  8.3 short names (`A12345~1`) cannot be expanded by text: see
/// [`path_key`].
pub fn normalize_path_text(path: &str, windows: bool) -> String {
    let s = strip_verbatim(path).replace('\\', "/");
    let (lead, rest) = if s.starts_with("//") && !s.starts_with("///") {
        ("//", &s[2..])
    } else {
        ("", s.as_str())
    };
    let parts: Vec<&str> = rest
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect();
    let mut out = format!(
        "{lead}{}{}",
        if rest.starts_with('/') { "/" } else { "" },
        parts.join("/")
    );
    if out.ends_with(':') {
        out.push('/');
    }
    if windows { out.to_lowercase() } else { out }
}

/// The key of a folder for hashing and comparing: on Windows its canonical long name (the
/// operating system expands 8.3 short names and fixes the case) in [`normalize_path_text`] form.
pub fn path_key(path: &Path) -> String {
    let mut p = path.to_path_buf();
    if cfg!(windows)
        && let Ok(c) = std::fs::canonicalize(&p)
    {
        p = c;
    }
    normalize_path_text(&p.to_string_lossy(), cfg!(windows))
}

/// `path` as a manifest says it: on Windows the canonical long name with forward slashes (the
/// case kept), else as it is.
pub fn manifest_path(path: &str) -> String {
    if cfg!(windows) {
        let p = std::fs::canonicalize(path)
            .map(|c| c.to_string_lossy().to_string())
            .unwrap_or_else(|_| path.to_string());
        return strip_verbatim(&p).replace('\\', "/");
    }
    path.to_string()
}

// ---- the stamp -------------------------------------------------------------------------

/// `key=value` lines.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stamp {
    pub fields: Vec<(String, String)>,
}

impl Stamp {
    pub fn parse(text: &str) -> Stamp {
        Stamp {
            fields: text
                .lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                .collect(),
        }
    }
    pub fn get(&self, key: &str) -> &str {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into().replace(['\r', '\n'], " ");
        match self.fields.iter_mut().find(|(k, _)| k == key) {
            Some(f) => f.1 = value,
            None => self.fields.push((key.to_string(), value)),
        }
    }
    pub fn with(mut self, key: &str, value: impl Into<String>) -> Stamp {
        self.set(key, value);
        self
    }
    pub fn render(&self) -> String {
        let mut s = String::from(
            "# Final Forge: what this CCL runtime was made from (delete this file to make cargo check it again).\n",
        );
        for (k, v) in &self.fields {
            s.push_str(&format!("{k}={v}\n"));
        }
        s
    }
    /// One line for the build output.
    pub fn summary(&self) -> String {
        self.fields
            .iter()
            .map(|(k, v)| format!("{k}={}", v.lines().next().unwrap_or("")))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// Why a runtime made by a build (`have`) is not what `want` asks for, in words; `None` when it is.
pub fn why_stale(want: &Stamp, have: &Stamp) -> Option<String> {
    let changed = |k: &str, what: &str| (want.get(k) != have.get(k)).then(|| what.to_string());
    changed("recipe", "the runtime recipe changed")
        .or_else(|| changed("target", "the target changed"))
        .or_else(|| {
            changed(
                "ide",
                &format!(
                    "Final Forge was updated ({} to {})",
                    have.get("ide"),
                    want.get("ide")
                ),
            )
        })
        .or_else(|| {
            changed(
                "ccl",
                &format!("CCL moved ({} to {})", have.get("ccl"), want.get("ccl")),
            )
        })
        .or_else(|| changed("ccl-src", "CCL's sources changed"))
        .or_else(|| changed("packages", "the component packages changed"))
        .or_else(|| changed("packages-src", "a component package's sources changed"))
        .or_else(|| {
            changed(
                "toolchain",
                &format!(
                    "the Rust toolchain changed ({} to {})",
                    have.get("toolchain").lines().next().unwrap_or(""),
                    want.get("toolchain").lines().next().unwrap_or("")
                ),
            )
        })
}

/// Why a runtime seeded from a prebuilt one (`have`) is not what is wanted now; `None` when it is.
/// Only the prebuilt's identity, the package set, the target and the recipe count: the toolchain
/// of the machine that built it does not matter.
pub fn why_prebuilt_stale(
    want: &Stamp,
    have: &Stamp,
    prebuilt: Option<&Prebuilt>,
) -> Option<String> {
    let changed = |k: &str, what: &str| (want.get(k) != have.get(k)).then(|| what.to_string());
    changed("recipe", "the runtime recipe changed")
        .or_else(|| changed("target", "the target changed"))
        .or_else(|| changed("packages", "the component packages changed"))
        .or_else(|| {
            prebuilt
                .filter(|p| p.id != have.get("prebuilt-id"))
                .map(|_| "the installed prebuilt runtime was updated".to_string())
        })
}

/// Writes `stamp` to `<root>/.stamp` atomically (a temporary file renamed over it).
pub fn write_stamp(root: &Path, stamp: &Stamp) -> std::io::Result<()> {
    let to = root.join(STAMP_FILE);
    let part = root.join(".stamp.part");
    std::fs::write(&part, stamp.render())?;
    std::fs::rename(&part, &to)
}

/// The stamp of the runtime in `root`, when it has a readable one.
pub fn read_stamp(root: &Path) -> Option<Stamp> {
    std::fs::read_to_string(root.join(STAMP_FILE))
        .ok()
        .map(|t| Stamp::parse(&t))
        .filter(|s| !s.fields.is_empty())
}

// ---- the lock --------------------------------------------------------------------------

/// The lock of a runtime folder, held until dropped (the operating system also releases it
/// when the process dies).
pub struct RuntimeLock {
    _file: File,
}

fn open_lock(root: &Path) -> std::io::Result<File> {
    std::fs::create_dir_all(root)?;
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(LOCK_FILE))
}

impl RuntimeLock {
    /// Waits for the lock.
    pub fn acquire(root: &Path) -> std::io::Result<RuntimeLock> {
        let file = open_lock(root)?;
        file.lock()?;
        Ok(RuntimeLock { _file: file })
    }
    /// Waits for the lock until `stopped` says so (`None`).
    pub fn acquire_unless(
        root: &Path,
        stopped: &dyn Fn() -> bool,
    ) -> std::io::Result<Option<RuntimeLock>> {
        while !stopped() {
            if let Some(lock) = RuntimeLock::try_acquire(root)? {
                return Ok(Some(lock));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(None)
    }
    /// The lock when it is free, `None` when someone holds it.
    pub fn try_acquire(root: &Path) -> std::io::Result<Option<RuntimeLock>> {
        let file = open_lock(root)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(RuntimeLock { _file: file })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

// ---- fingerprints ----------------------------------------------------------------------

/// FNV-1a of `bytes`.
pub fn fnv64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

fn skipped_dir(name: &str) -> bool {
    name.starts_with("target")
        || matches!(
            name,
            ".git"
                | "node_modules"
                | "nimcache"
                | ".zig-cache"
                | "zig-out"
                | "__pycache__"
                | ".forge"
        )
}

/// How far in the future a file time may lie before it counts as wrong.
const FUTURE_SLACK: Duration = Duration::from_secs(120);

/// A fingerprint of the files of `subs` (folders or files under `base`): their names and sizes
/// (and times when `with_mtime`), and the whole content of the `key_files`.  Files whose time lies
/// in the future get the time of now, and are counted (cargo would think them new for ever).
pub fn tree_fingerprint(
    base: &Path,
    subs: &[&str],
    key_files: &[&str],
    with_mtime: bool,
) -> (String, usize) {
    let now = SystemTime::now();
    let mut lines: Vec<String> = Vec::new();
    let mut fixed = 0usize;
    fn walk(
        base: &Path,
        dir: &Path,
        lines: &mut Vec<String>,
        with_mtime: bool,
        now: SystemTime,
        fixed: &mut usize,
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                if !skipped_dir(&name) {
                    walk(base, &path, lines, with_mtime, now, fixed);
                }
            } else {
                file_line(base, &path, &meta, lines, with_mtime, now, fixed);
            }
        }
    }
    fn file_line(
        base: &Path,
        path: &Path,
        meta: &std::fs::Metadata,
        lines: &mut Vec<String>,
        with_mtime: bool,
        now: SystemTime,
        fixed: &mut usize,
    ) {
        let rel = path
            .strip_prefix(base)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let mut modified = meta.modified().ok();
        if let Some(m) = modified
            && m > now + FUTURE_SLACK
            && std::fs::OpenOptions::new()
                .write(true)
                .open(path)
                .and_then(|f| f.set_modified(now))
                .is_ok()
        {
            *fixed += 1;
            modified = Some(now);
        }
        let secs = modified
            .and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        lines.push(if with_mtime {
            format!("{rel}\0{}\0{secs}", meta.len())
        } else {
            format!("{rel}\0{}", meta.len())
        });
    }
    for s in subs {
        let p = base.join(s);
        match std::fs::metadata(&p) {
            Ok(m) if m.is_dir() => walk(base, &p, &mut lines, with_mtime, now, &mut fixed),
            Ok(m) => file_line(base, &p, &m, &mut lines, with_mtime, now, &mut fixed),
            Err(_) => {}
        }
    }
    lines.sort();
    for k in key_files {
        lines.push(format!(
            "{k}\0{:016x}",
            fnv64(&std::fs::read(base.join(k)).unwrap_or_default())
        ));
    }
    (
        format!("{:016x}", fnv64(lines.join("\n").as_bytes())),
        fixed,
    )
}

// ---- the prebuilt runtime --------------------------------------------------------------

/// A prebuilt runtime the installer carries: `lib/` (the static library, `native-libs.txt`,
/// `dll/` on Windows), `bin/ccl-bindgen` (which generates the bindings), and `prebuilt.stamp`
/// (`target=<os>-<arch>`, `packages=` empty, `id=` unique to the build).
#[derive(Clone, Debug, PartialEq)]
pub struct Prebuilt {
    pub dir: PathBuf,
    pub id: String,
}

impl Prebuilt {
    /// The prebuilt runtime in `dir` when it is for `target` (and has no packages) and is complete.
    pub fn open(dir: &Path, target: &str) -> Option<Prebuilt> {
        let stamp = Stamp::parse(&std::fs::read_to_string(dir.join(PREBUILT_STAMP)).ok()?);
        if stamp.get("target") != target
            || !stamp.get("packages").is_empty()
            || stamp.get("id").is_empty()
            || stamp.get("recipe") != RECIPE
        {
            return None;
        }
        let p = Prebuilt {
            dir: dir.to_path_buf(),
            id: stamp.get("id").to_string(),
        };
        p.required().iter().all(|f| f.is_file()).then_some(p)
    }
    pub fn lib_dir(&self) -> PathBuf {
        self.dir.join("lib")
    }
    /// Whether its `native-libs.txt` is a list that can be the whole one ([`native_libs_plausible`]).
    pub fn native_libs_plausible(&self) -> bool {
        std::fs::read_to_string(self.lib_dir().join("native-libs.txt"))
            .is_ok_and(|t| native_libs_plausible(&t))
    }
    pub fn bindgen(&self) -> PathBuf {
        self.dir
            .join("bin")
            .join(format!("ccl-bindgen{}", std::env::consts::EXE_SUFFIX))
    }
    fn required(&self) -> Vec<PathBuf> {
        let mut v = vec![
            self.lib_dir().join(super::capi::lib_name()),
            self.lib_dir().join("native-libs.txt"),
            self.bindgen(),
        ];
        if cfg!(windows) {
            v.push(self.lib_dir().join("dll").join(super::capi::DLL_NAME));
            v.push(
                self.lib_dir()
                    .join("dll")
                    .join(super::capi::DLL_IMPLIB_NAME),
            );
        }
        v
    }
}

/// Whether a `native-libs.txt` list (what rustc printed for the static library) can be the whole list.
/// An MSVC list (`.lib` names) names at least 15 different libraries, among them the ones every Rust
/// program needs; a list that cut off after the first line of rustc's note (the installer once shipped
/// eight) makes every link of a forms project fail.  Any list must be non-empty.
pub fn native_libs_plausible(libs: &str) -> bool {
    let words: std::collections::BTreeSet<&str> = libs.split_whitespace().collect();
    if words.is_empty() {
        return false;
    }
    if !words.iter().any(|w| w.ends_with(".lib")) {
        return true;
    }
    words.len() >= 15
        && [
            "kernel32.lib",
            "advapi32.lib",
            "ws2_32.lib",
            "userenv.lib",
            "ntdll.lib",
        ]
        .iter()
        .all(|w| words.contains(w))
}

/// `<os>-<arch>`, the name of a runtime's target.
pub fn target_name() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The prebuilt runtime of this Final Forge, when it carries one: `FINAL_FORGE_PREBUILT_RUNTIME`
/// (a folder), else `ccl-runtime/<os>-<arch>` in the folders the installed files are in.
pub fn find_prebuilt() -> Option<Prebuilt> {
    let target = target_name();
    if let Some(d) = std::env::var_os("FINAL_FORGE_PREBUILT_RUNTIME").filter(|d| !d.is_empty()) {
        return Prebuilt::open(Path::new(&d), &target);
    }
    let exe = std::env::current_exe().ok()?;
    crate::sysdeps::bundle_dirs(exe.parent()?)
        .into_iter()
        .find_map(|d| Prebuilt::open(&d.join("ccl-runtime").join(&target), &target))
}

/// Copies the files under `from` to `to`, folders included.
pub fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &dest)?;
        } else {
            std::fs::copy(e.path(), dest)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_spellings_have_one_key() {
        let a = normalize_path_text(r"C:\Users\Jo\AppData\Local\Programs\FinalForge\ccl\", true);
        for other in [
            r"c:/users/jo/appdata/local/programs/finalforge/ccl",
            r"\\?\C:\Users\Jo\AppData\Local\Programs\FinalForge\ccl",
            r"C:\Users\Jo\.\AppData\Local\Programs\FinalForge\\ccl",
            "C://Users/JO/AppData/Local/Programs/FinalForge/ccl/",
        ] {
            assert_eq!(normalize_path_text(other, true), a, "{other}");
        }
        assert_eq!(a, "c:/users/jo/appdata/local/programs/finalforge/ccl");
        assert_eq!(
            normalize_path_text(r"\\?\UNC\srv\Share\ccl", true),
            "//srv/share/ccl"
        );
        assert_eq!(
            normalize_path_text(r"\\srv\Share\ccl", true),
            "//srv/share/ccl"
        );
        assert_eq!(normalize_path_text(r"C:\", true), "c:/");
        // Not Windows: the case counts, and the root stays.
        assert_eq!(normalize_path_text("/Home/jo//ccl/", false), "/Home/jo/ccl");
        assert_ne!(
            normalize_path_text("/Home/jo/ccl", false),
            normalize_path_text("/home/jo/ccl", false)
        );
        assert_eq!(normalize_path_text("/", false), "/");
        assert_eq!(strip_verbatim(r"\\?\C:\x"), r"C:\x");
        assert_eq!(strip_verbatim(r"\\?\UNC\srv\share"), r"\\srv\share");
    }

    #[test]
    fn a_stamp_round_trips_and_says_why_it_is_stale() {
        let want = Stamp::default()
            .with("recipe", RECIPE)
            .with("target", "linux-x86_64")
            .with("ide", "1.0")
            .with("ccl", "/ccl")
            .with("ccl-src", "aa")
            .with("packages", "")
            .with("toolchain", "cargo 1.99\nrelease: 1.99");
        let have = Stamp::parse(&want.clone().with("source", "built").render());
        assert_eq!(
            have.get("toolchain"),
            "cargo 1.99 release: 1.99",
            "one line"
        );
        let same = want.clone().with("toolchain", "cargo 1.99 release: 1.99");
        assert_eq!(why_stale(&same, &have), None);
        assert!(
            why_stale(&same.clone().with("packages", "x@/p"), &have)
                .unwrap()
                .contains("packages")
        );
        assert!(
            why_stale(&same.clone().with("ccl-src", "bb"), &have)
                .unwrap()
                .contains("CCL's sources")
        );
        assert!(
            why_stale(&same.clone().with("ide", "2.0"), &have)
                .unwrap()
                .contains("updated")
        );
        assert!(
            why_stale(&same.clone().with("toolchain", "cargo 2.0"), &have)
                .unwrap()
                .contains("toolchain")
        );
        assert!(
            why_stale(&same.with("ccl", "/elsewhere"), &have)
                .unwrap()
                .contains("moved")
        );
        // A prebuilt-seeded runtime ignores the toolchain and the sources, not the package set or the prebuilt's identity.
        let seeded = want
            .clone()
            .with("source", "prebuilt")
            .with("prebuilt-id", "p1");
        let pre = Prebuilt {
            dir: PathBuf::from("/x"),
            id: "p1".into(),
        };
        assert_eq!(
            why_prebuilt_stale(
                &want
                    .clone()
                    .with("toolchain", "other")
                    .with("ccl-src", "zz"),
                &seeded,
                Some(&pre)
            ),
            None
        );
        assert!(
            why_prebuilt_stale(&want.clone().with("packages", "a@b"), &seeded, Some(&pre))
                .is_some()
        );
        assert!(
            why_prebuilt_stale(
                &want,
                &seeded,
                Some(&Prebuilt {
                    id: "p2".into(),
                    ..pre
                })
            )
            .unwrap()
            .contains("prebuilt")
        );
        assert_eq!(
            why_prebuilt_stale(&want, &seeded, None),
            None,
            "no prebuilt any more: what is cached stays good"
        );
    }

    #[test]
    fn a_truncated_native_library_list_is_not_plausible() {
        let old = "gdi32.lib kernel32.lib gdi32.lib winspool.lib user32.lib gdi32.lib user32.lib shell32.lib";
        let full = "gdi32.lib kernel32.lib winspool.lib user32.lib shell32.lib shcore.lib msimg32.lib ole32.lib comdlg32.lib comctl32.lib advapi32.lib imm32.lib dwmapi.lib ntdll.lib uxtheme.lib userenv.lib ws2_32.lib dbghelp.lib /defaultlib:msvcrt";
        assert!(
            !native_libs_plausible(old),
            "the 8 words the installer shipped"
        );
        assert!(native_libs_plausible(full));
        assert!(
            native_libs_plausible(&format!("{full}\r\n{full}")),
            "duplicates count once"
        );
        assert!(!native_libs_plausible(""), "empty");
        assert!(!native_libs_plausible(" \r\n"), "blank");
        assert!(
            !native_libs_plausible(&full.replace("kernel32.lib", "gdi32.lib")),
            "no kernel32"
        );
        let dupes = format!("{} {}", old, old.repeat(3));
        assert!(!native_libs_plausible(&dupes), "many words, few libraries");
        assert!(
            native_libs_plausible("-lc -lm"),
            "Unix lists have no requirement"
        );
    }

    #[test]
    fn the_lock_is_held_by_one_at_a_time() {
        let d = std::env::temp_dir().join(format!("ccl-lock-{}", std::process::id()));
        let first = RuntimeLock::try_acquire(&d).unwrap().expect("free");
        assert!(RuntimeLock::try_acquire(&d).unwrap().is_none(), "held");
        drop(first);
        assert!(
            RuntimeLock::try_acquire(&d).unwrap().is_some(),
            "free again"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn fingerprints_ignore_times_but_not_sizes_and_fix_future_times() {
        let d = std::env::temp_dir().join(format!("ccl-fp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("target")).unwrap();
        std::fs::write(d.join("src").join("a.rs"), "fn a() {}").unwrap();
        std::fs::write(d.join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(d.join("target").join("junk"), "1").unwrap();
        let fp = |mt: bool| tree_fingerprint(&d, &["src"], &["Cargo.toml"], mt);
        let (a, fixed) = fp(false);
        assert_eq!(fixed, 0);
        std::fs::write(d.join("target").join("junk"), "12345").unwrap();
        assert_eq!(fp(false).0, a, "target is not part of it");
        let future = SystemTime::now() + Duration::from_secs(5 * 3600);
        let f = std::fs::OpenOptions::new()
            .write(true)
            .open(d.join("src").join("a.rs"))
            .unwrap();
        f.set_modified(future).unwrap();
        drop(f);
        let (b, fixed) = fp(false);
        assert_eq!(
            (b.as_str(), fixed),
            (a.as_str(), 1),
            "a time in the future is set to now; times are not in the fingerprint"
        );
        assert!(
            std::fs::metadata(d.join("src").join("a.rs"))
                .unwrap()
                .modified()
                .unwrap()
                < SystemTime::now() + Duration::from_secs(60)
        );
        assert_eq!(fp(false).1, 0, "once");
        std::fs::write(d.join("src").join("a.rs"), "fn a() { 1 }").unwrap();
        assert_ne!(fp(false).0, a, "a size");
        std::fs::write(d.join("Cargo.toml"), "[package]\nx").unwrap();
        let c = fp(false).0;
        std::fs::write(d.join("Cargo.toml"), "[package]\ny").unwrap();
        assert_ne!(fp(false).0, c, "a key file's content, same size");
        let _ = std::fs::remove_dir_all(&d);
    }
}
