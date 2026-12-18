//! Workspace trust: the pure rules (the IDE's side is `designer/ide/features/trust.rs`).
//!
//! A folder is *trusted* when the user said so (or the IDE made it); anything else is
//! *restricted*: the IDE edits, searches and navigates it, but runs nothing that the
//! folder's own files define (run configurations, tasks, builds, tests, debugging, dev
//! containers, remote definitions, clippy runs...).  Trusting a folder trusts everything
//! below it, so "Trust Parent Folder" covers all projects beside each other.
//!
//! Paths are compared normalized ([`normalize`]): `/` separators, no trailing slash, and
//! case-insensitive on Windows.  They are stored as settings `trust.folder.<hash>=<path>`
//! (the hash keeps one line per folder however the path was spelled).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The global switch (default on): off, every folder counts as trusted.
pub const SETTING_ENABLED: &str = "security.workspace_trust.enabled";
/// Prefix of the settings that hold the trusted folders.
pub const FOLDER_PREFIX: &str = "trust.folder.";

/// Whether paths compare case-insensitively on this platform.
pub const CASE_INSENSITIVE: bool = cfg!(windows);

/// `path` in the form trust compares: `/` separators, no `\\?\` prefix, no repeated or
/// trailing slash (a drive or the root keeps one), `.` and `..` resolved lexically (never
/// above the root; TRUST-24, KIT-12), lower case when `case_insensitive`.
pub fn normalize(path: &str, case_insensitive: bool) -> String {
    let mut s = path.trim().replace('\\', "/");
    if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }
    // The root part stays fixed: a UNC `//server/share`, a drive `C:`, or a leading `/`.
    let unc = s.starts_with("//") && !s.starts_with("///");
    let mut segs = s.split('/');
    let mut root = String::new();
    let mut absolute = false;
    if unc {
        segs.next();
        segs.next();
        let server = segs.next().unwrap_or("");
        let share = segs.next().unwrap_or("");
        root = format!("//{server}");
        if !share.is_empty() {
            root.push('/');
            root.push_str(share);
        }
        absolute = true;
    } else if s.starts_with('/') {
        absolute = true;
    } else if s.len() >= 2 && s.as_bytes()[1] == b':' && s.as_bytes()[0].is_ascii_alphabetic() {
        let mut it = s.splitn(2, '/');
        root = it.next().unwrap_or("").to_string();
        absolute = s.len() > 2 && s.as_bytes()[2] == b'/';
        segs = it.next().unwrap_or("").split('/');
    }
    let mut stack: Vec<&str> = Vec::new();
    for seg in segs {
        match seg {
            "" | "." => {}
            ".." => {
                if stack.last().is_some_and(|l| *l != "..") {
                    stack.pop();
                } else if !absolute && root.is_empty() {
                    // A relative path cannot be resolved further; keep what is left.
                    stack.push("..");
                }
                // Above the root: dropped.
            }
            other => stack.push(other),
        }
    }
    let joined = stack.join("/");
    let mut out = if absolute {
        if joined.is_empty() {
            if root.is_empty() || root.ends_with(':') {
                format!("{root}/")
            } else {
                root
            }
        } else {
            format!("{root}/{joined}")
        }
    } else {
        format!("{root}{joined}")
    };
    if out.len() > 1 && out.ends_with('/') && !out.ends_with(":/") {
        out.pop();
    }
    if case_insensitive {
        out = out.to_lowercase();
    }
    out
}

/// The settings key of the trusted folder `path`: `trust.folder.<16 hex digits>`.
pub fn entry_key(path: &str, case_insensitive: bool) -> String {
    // FNV-1a: stable across runs and platforms (std's hasher is not promised to be).
    let mut h: u64 = 0xcbf29ce484222325;
    for b in normalize(path, case_insensitive).bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{FOLDER_PREFIX}{h:016x}")
}

/// Whether `dir` is one of `trusted` or below one of them.
pub fn covers(trusted: &[String], dir: &Path, case_insensitive: bool) -> bool {
    let d = normalize(&dir.to_string_lossy(), case_insensitive);
    trusted.iter().any(|t| {
        let t = normalize(t, case_insensitive);
        !t.is_empty()
            && (d == t
                || d.strip_prefix(&t)
                    .is_some_and(|rest| t.ends_with('/') || rest.starts_with('/')))
    })
}

/// Whether the resolved filesystem path is covered by a trusted folder.
/// Native characters are preserved: a backslash is a filename character on Unix.
pub fn covers_resolved(trusted: &[String], dir: &Path, case_insensitive: bool) -> bool {
    let Some(d) = resolved_key(dir, case_insensitive) else {
        return false;
    };
    trusted.iter().any(|t| {
        if t.is_empty() {
            return false;
        }
        let Some(t) = resolved_key(Path::new(t), case_insensitive) else {
            return false;
        };
        d.starts_with(t)
    })
}

fn resolved_key(path: &Path, case_insensitive: bool) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    for ancestor in absolute.ancestors() {
        match std::fs::canonicalize(ancestor) {
            Ok(real) => {
                let suffix = absolute.strip_prefix(ancestor).ok()?;
                let mut key = PathBuf::new();
                for component in real.join(suffix).components() {
                    match component {
                        std::path::Component::ParentDir => {
                            key.pop();
                        }
                        std::path::Component::CurDir => {}
                        other => key.push(other.as_os_str()),
                    }
                }
                return Some(if case_insensitive {
                    PathBuf::from(key.to_string_lossy().to_lowercase())
                } else {
                    key
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::symlink_metadata(ancestor) {
                    Ok(m) if m.file_type().is_symlink() => return None,
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return None,
                    _ => {}
                }
            }
            Err(_) => return None,
        }
    }
    None
}

/// The folder "Trust Parent Folder" trusts: `dir`'s parent, never a drive or file system
/// root (that would trust the whole machine), never one of `never` (the home folder,
/// Downloads, the temp folder: places where unrelated projects land) and never a folder that
/// holds one of them (TRUST-23).
pub fn parent_to_trust(dir: &Path, never: &[PathBuf]) -> Option<PathBuf> {
    let parent = dir.parent()?;
    parent.parent()?;
    let n = normalize(&parent.to_string_lossy(), true);
    // `C:/` and `/` are roots; a drive's direct children are fine.
    if n.len() <= 3 && n.ends_with(['/', ':']) {
        return None;
    }
    let holder = [parent.to_string_lossy().into_owned()];
    if never
        .iter()
        .any(|x| covers_resolved(&holder, x, CASE_INSENSITIVE))
    {
        return None;
    }
    Some(parent.to_path_buf())
}

/// How a file of [`RUNS_CODE`] comes to run something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunsCode {
    /// It holds the commands or code that run.
    Script,
    /// A manifest the project's tool reads: edited routinely, and what it names (scripts,
    /// dependencies' build scripts and proc macros) runs on build.
    Manifest,
}

/// The files that run code once a build, a task, a test, a package manager or the IDE reads
/// them: run configurations and tasks, dev containers, VS Code tasks and launches, cargo's own
/// config (runners, aliases), build scripts, justfiles and makefiles, and the manifests of the
/// languages the IDE builds.  A name ending in `/` is a folder, with everything in it; `*.x`
/// is any file with that extension, shown as the third column says.  Matched by
/// [`runs_code`] in any folder and without regard to case.
const RUNS_CODE: &[(&str, RunsCode, &str)] = {
    use RunsCode::{Manifest, Script};
    &[
        (".rust-studio/run.toml", Script, ""),
        (".rust-studio/tasks.toml", Script, ""),
        (".devcontainer/", Script, ""),
        (".devcontainer.json", Script, ""),
        (".vscode/tasks.json", Script, ""),
        (".vscode/launch.json", Script, ""),
        (".cargo/config.toml", Script, ""),
        (".cargo/config", Script, ""),
        ("build.rs", Script, ""),
        ("xtask/", Script, ""),
        ("justfile", Script, ""),
        ("Makefile", Script, ""),
        ("GNUmakefile", Script, ""),
        ("build.zig", Script, ""),
        ("package.json", Manifest, ""),
        ("Cargo.toml", Manifest, ""),
        ("CMakeLists.txt", Manifest, ""),
        ("dune-project", Manifest, ""),
        ("stack.yaml", Manifest, ""),
        ("go.mod", Manifest, ""),
        ("pyproject.toml", Manifest, ""),
        ("setup.py", Script, ""),
        ("conftest.py", Script, ""),
        ("Setup.hs", Script, ""),
        ("config.nims", Script, ""),
        ("nim.cfg", Script, ""),
        ("build.zig.zon", Manifest, ""),
        ("rust-toolchain.toml", Manifest, ""),
        ("rust-toolchain", Manifest, ""),
        (".npmrc", Script, ""),
        (".envrc", Script, ""),
        (".git/hooks/", Script, ""),
        ("*.nimble", Manifest, "a .nimble file"),
        ("*.cabal", Manifest, "a .cabal file"),
        ("*.code-workspace", Manifest, "a workspace file"),
    ]
};

/// Whether the path `parts` (folders, then the name) is, or is in, the [`RUNS_CODE`] entry
/// `pattern`.
fn matches_entry(pattern: &str, parts: &[&str]) -> bool {
    if let Some(ext) = pattern.strip_prefix("*.") {
        return parts
            .last()
            .and_then(|n| n.rsplit_once('.'))
            .is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext));
    }
    let want: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
    let same = |have: &[&str]| {
        have.iter()
            .zip(&want)
            .all(|(h, w)| h.eq_ignore_ascii_case(w))
    };
    if pattern.ends_with('/') {
        parts.windows(want.len()).any(same)
    } else {
        parts.len() >= want.len() && same(&parts[parts.len() - want.len()..])
    }
}

/// Whether the file `rel` (relative to its project) runs code ([`RUNS_CODE`]), in whatever
/// folder it is.
pub fn runs_code(rel: &Path) -> Option<RunsCode> {
    let parts: Vec<_> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    let parts: Vec<&str> = parts.iter().map(|p| p.as_ref()).collect();
    RUNS_CODE
        .iter()
        .find(|(pattern, ..)| matches_entry(pattern, &parts))
        .map(|(_, kind, _)| *kind)
}

/// How far [`executable_config`] looks below a folder that has nothing executable itself.
const LOOK_DEPTH: usize = 3;
const LOOK_FOLDERS: usize = 200;

/// The files and folders of `dir` that make the IDE run something the project defines
/// ([`RUNS_CODE`]): those in `dir` itself, else the first found in the folders below it.
/// Empty: the folder holds nothing executable by itself (a lone text file, a folder of notes).
pub fn executable_config(dir: &Path) -> Vec<&'static str> {
    let mut level = vec![dir.to_path_buf()];
    let mut left = LOOK_FOLDERS;
    for _ in 0..=LOOK_DEPTH {
        let mut below = Vec::new();
        for folder in level {
            if left == 0 {
                return Vec::new();
            }
            left -= 1;
            let (found, folders) = look_in(&folder);
            if !found.is_empty() {
                return found;
            }
            below.extend(folders);
        }
        level = below;
    }
    Vec::new()
}

/// The [`RUNS_CODE`] entries in the folder `dir`, and its folders (no links, no build output
/// or downloaded packages).
fn look_in(dir: &Path) -> (Vec<&'static str>, Vec<PathBuf>) {
    let entries: Vec<(String, bool)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            (e.file_name().to_string_lossy().into_owned(), is_dir)
        })
        .collect();
    let found = RUNS_CODE
        .iter()
        .filter(|(pattern, ..)| {
            let (first, rest) = match pattern.trim_end_matches('/').split_once('/') {
                Some((first, rest)) => (first, Some(rest)),
                None => (*pattern, None),
            };
            entries.iter().any(|(name, _)| {
                matches_entry(first, &[name.as_str()])
                    && rest.is_none_or(|r| dir.join(name).join(r).exists())
            })
        })
        .map(|(pattern, _, label)| {
            if label.is_empty() {
                pattern.trim_end_matches('/')
            } else {
                label
            }
        })
        .collect();
    let folders = entries
        .into_iter()
        .filter(|(name, is_dir)| {
            *is_dir && !matches!(name.as_str(), ".git" | "node_modules" | "target")
        })
        .map(|(name, _)| dir.join(name))
        .collect();
    (found, folders)
}

static RESTRICTED: AtomicBool = AtomicBool::new(false);

/// The IDE tells the analysis layer whether the open folder is restricted: rust-analyzer
/// is then configured without build scripts and proc macros (both run project code).
pub fn set_restricted(on: bool) {
    RESTRICTED.store(on, Ordering::Relaxed);
}

/// Whether language servers must not run project code (build scripts, proc macros).
pub fn restricted() -> bool {
    RESTRICTED.load(Ordering::Relaxed)
}

#[cfg(test)]
#[path = "trust_links.rs"]
mod link_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_unifies_separators_and_trailing_slashes() {
        assert_eq!(normalize("C:\\Code\\App\\", false), "C:/Code/App");
        assert_eq!(normalize("//?/C:/Code//App/", false), "C:/Code/App");
        assert_eq!(normalize("/home/me/", false), "/home/me");
        assert_eq!(normalize("/", false), "/");
        assert_eq!(normalize("C:/", false), "C:/");
        assert_eq!(normalize("C:\\Code\\App", true), "c:/code/app");
        assert_eq!(normalize("//server/share/x", false), "//server/share/x");
    }

    #[test]
    // Ticket: trust_24.
    fn normalize_resolves_dots_lexically() {
        assert_eq!(normalize("C:\\a\\.\\b\\..\\c", false), "C:/a/c");
        assert_eq!(normalize("C:\\a\\.\\b\\..\\C", true), "c:/a/c");
        assert_eq!(normalize("/a/b/../../../c", false), "/c");
        assert_eq!(normalize("/..", false), "/");
        assert_eq!(normalize("C:/../x", false), "C:/x");
        assert_eq!(
            normalize("//server/share/a/../../x", false),
            "//server/share/x"
        );
    }

    #[test]
    fn keys_are_stable_and_follow_the_spelling_rules() {
        assert_eq!(entry_key("/a/b", false), entry_key("/a/b/", false));
        assert_ne!(entry_key("/a/b", false), entry_key("/a/B", false));
        assert_eq!(entry_key("C:\\X\\Y", true), entry_key("c:/x/y/", true));
        assert!(entry_key("/a", false).starts_with(FOLDER_PREFIX));
        // A fixed value: the key must not change between releases (saved settings).
        assert_eq!(entry_key("/a", false), "trust.folder.07d66707b49cd92d");
    }

    #[test]
    fn a_trusted_folder_covers_itself_and_what_is_below_it_only() {
        let t = vec!["/work/projects".to_string()];
        assert!(covers(&t, Path::new("/work/projects"), false));
        assert!(covers(&t, Path::new("/work/projects/app/src"), false));
        assert!(!covers(&t, Path::new("/work/projects2"), false));
        assert!(!covers(&t, Path::new("/work"), false));
        assert!(!covers(&[], Path::new("/work"), false));
        assert!(!covers(&[String::new()], Path::new("/work"), false));
        // Windows spelling: case does not matter, separators do not matter.
        let w = vec!["C:\\Work\\Projects".to_string()];
        assert!(covers(&w, Path::new("c:/work/projects/App"), true));
        assert!(!covers(&w, Path::new("c:/work/projects/App"), false));
        assert!(covers(&["/".to_string()], Path::new("/anything"), false));
        // `..` does not escape (TRUST-24, KIT-12).
        assert!(!covers(&t, Path::new("/work/projects/../other"), false));
        assert!(covers(&t, Path::new("/work/projects/a/../b"), false));
    }

    #[test]
    fn the_parent_to_trust_is_never_a_root() {
        assert_eq!(
            parent_to_trust(Path::new("/home/me/app"), &[]),
            Some(PathBuf::from("/home/me"))
        );
        assert_eq!(parent_to_trust(Path::new("/app"), &[]), None);
        assert_eq!(parent_to_trust(Path::new("/"), &[]), None);
        // TRUST-23: not the home folder, Downloads, the temp folder or a folder holding them.
        let never = [
            PathBuf::from("/home/me"),
            PathBuf::from("/home/me/Downloads"),
        ];
        assert_eq!(parent_to_trust(Path::new("/home/me/app"), &never), None);
        assert_eq!(
            parent_to_trust(Path::new("/home/me/Downloads/evil"), &never),
            None
        );
        assert_eq!(parent_to_trust(Path::new("/home/x"), &never), None);
        assert_eq!(
            parent_to_trust(Path::new("/home/me/work/app"), &never),
            Some(PathBuf::from("/home/me/work"))
        );
    }

    #[test]
    fn files_that_run_code_are_known_in_any_folder_and_case() {
        for p in [
            "package.json",
            "web/app/package.json",
            "CMakeLists.txt",
            "native/cmakelists.txt",
            "build.zig",
            "crates/a/.cargo/config.toml",
            "a/.CARGO/Config.toml",
            "sub/.git/hooks/pre-commit",
            "a/.devcontainer/post.sh",
            "BUILD.RS",
            "lib/My.Nimble",
        ] {
            assert!(runs_code(Path::new(p)).is_some(), "{p}");
        }
        for p in [
            "src/main.rs",
            "config.toml",
            "docs/hooks/a.md",
            "my-package.json",
            "notes.txt",
        ] {
            assert_eq!(runs_code(Path::new(p)), None, "{p}");
        }
        assert_eq!(
            runs_code(Path::new("a/Cargo.toml")),
            Some(RunsCode::Manifest)
        );
        assert_eq!(runs_code(Path::new("a/build.rs")), Some(RunsCode::Script));
    }

    #[test]
    fn executable_config_looks_below_a_folder_without_any() {
        let dir = std::env::temp_dir().join(format!("trust-deep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("web/app")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join("node_modules/x/package.json"), "{}").unwrap();
        assert!(executable_config(&dir).is_empty());
        std::fs::write(dir.join("web/app/Package.json"), "{}").unwrap();
        assert_eq!(executable_config(&dir), vec!["package.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn executable_config_names_what_would_run() {
        let dir = std::env::temp_dir().join(format!("trust-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.txt"), "hello").unwrap();
        assert!(executable_config(&dir).is_empty());
        std::fs::create_dir_all(dir.join(".rust-studio")).unwrap();
        std::fs::write(dir.join(".rust-studio/run.toml"), "").unwrap();
        std::fs::create_dir_all(dir.join(".devcontainer")).unwrap();
        assert_eq!(
            executable_config(&dir),
            vec![".rust-studio/run.toml", ".devcontainer"]
        );
        // Manifests, a .nimble file and a workspace file name what would run too.
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        std::fs::write(dir.join("app.nimble"), "").unwrap();
        std::fs::write(dir.join("x.code-workspace"), "").unwrap();
        let found = executable_config(&dir);
        assert!(found.contains(&"Cargo.toml"));
        assert!(found.contains(&"a .nimble file"));
        assert!(found.contains(&"a workspace file"));
        assert!(!found.contains(&".forge"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
