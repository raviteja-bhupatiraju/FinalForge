//! Updates a project made with Final Forge 0.1.0, when the component library was named RCL (Rust Component
//! Library), to its new name CCL (Common Component Library): the manifest, sources, forms, `.rcls` styles,
//! settings and Android files of every language.  The word rules are those of `scripts/rename/ccl.py`, which
//! renamed Final Forge itself: "circle", "superclass" and "srcline" stay as they are.
//!
//! [`Upgrade::plan`] only reads; [`Upgrade::apply`] copies every file it changes or renames into a backup
//! folder first.

use std::path::{Path, PathBuf};

/// Continuations of a lowercase "rcl" that are part of the name (`rclcache`, `.rcls`, `_rclass`).
const LOWER_SUFFIX: [&str; 12] = [
    "s", "cache", "core", "form", "go", "hello", "ref", "path", "todo", "todotest", "ass", "mem",
];
/// Letters before "rcl" that still make it the name: `librcl`, `dllrcl_stubs` (OCaml), `libHSrcl` (GHC).
const PREFIX: [&str; 3] = ["lib", "dll", "libHS"];
/// Ids inside saved data that keep their letters (see `scripts/rename/ccl-allow.txt`).
const KEPT: [&str; 4] = ["RCLI", "RCLR", "RCLDLT1", "RCLMEM1"];
/// Folders of build output and tools, never part of what the user wrote.
const SKIP_DIRS: [&str; 13] = [
    ".git",
    ".forge",
    ".craw",
    "node_modules",
    "zig-out",
    ".zig-cache",
    "nimcache",
    "_build",
    "dist-newstyle",
    ".venv",
    "__pycache__",
    ".stack-work",
    "_opam",
];
const MAX_TEXT: u64 = 4 << 20;
/// The folder under the project's `.forge` that holds the copies made before an upgrade.
pub const BACKUP_DIR: &str = "rcl-to-ccl-backup";

fn is_letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

/// Whether the three letters at `i` are the library's old name (in any of its spellings: `rcl`, `RCL`, `Rcl`).
pub fn is_old_name_at(text: &str, i: usize) -> bool {
    let b = text.as_bytes();
    let Some(word) = b.get(i..i + 3) else {
        return false;
    };
    if !matches!(word, b"rcl" | b"RCL" | b"Rcl") {
        return false;
    }
    let mut j = i;
    while j > 0 && is_letter(b[j - 1]) {
        j -= 1;
    }
    let (left, pre) = (&text[j..i], j.checked_sub(1).map(|p| b[p]));
    let mut k = i + 3;
    while k < b.len() && is_letter(b[k]) {
        k += 1;
    }
    let right = &text[i + 3..k];
    if !left.is_empty() {
        let flag = left.len() == 1
            && ((pre == Some(b'-') && "lD".contains(left))
                || (matches!(pre, Some(b'\\' | b'`')) && "ntbrf".contains(left)));
        if !flag && !(word == b"rcl" && PREFIX.contains(&left)) {
            return false;
        }
    }
    let Some(first) = right.chars().next() else {
        return true;
    };
    if word == b"RCL" {
        return first.is_ascii_uppercase();
    }
    first.is_ascii_uppercase()
        || LOWER_SUFFIX.iter().any(|s| {
            right == *s
                || right
                    .strip_prefix(s)
                    .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_uppercase()))
        })
}

/// The text with the old name replaced, or `None` when it has none.
pub fn rename_text(text: &str) -> Option<String> {
    let mut t = text
        .replace("Rust Component Library", "Common Component Library")
        .replace("rust component library", "common component library");
    t = an_before_name(&t);
    let b = t.as_bytes();
    let kept = |i: usize| KEPT.iter().any(|k| t[i..].starts_with(k));
    let mut out = String::with_capacity(t.len());
    let mut last = 0;
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i..i + 3].eq_ignore_ascii_case(b"rcl") && is_old_name_at(&t, i) && !kept(i) {
            out.push_str(&t[last..i]);
            out.push_str(match &b[i..i + 3] {
                b"rcl" => "ccl",
                b"RCL" => "CCL",
                _ => "Ccl",
            });
            last = i + 3;
            i += 3;
        } else {
            i += 1;
        }
    }
    out.push_str(&t[last..]);
    let out = no_rcl_word(&out);
    (out != text).then_some(out)
}

/// "an RCL" becomes "a CCL" (the letters are replaced after this).
fn an_before_name(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(p) = rest.find("n ") {
        let (head, tail) = rest.split_at(p);
        let article = head.ends_with('a') || head.ends_with('A');
        let before_ok = head.len() < 2 || !is_letter(head.as_bytes()[head.len() - 2]);
        let name = tail[2..].trim_start_matches('`');
        let is_name = ["RCL", "rcl", "Rcl"].iter().any(|n| {
            name.starts_with(n) && !name[3..].starts_with(|c: char| c.is_ascii_lowercase())
        });
        out.push_str(head);
        if article && before_ok && is_name {
            out.push(' ');
        } else {
            out.push_str("n ");
        }
        rest = &tail[2..];
    }
    out.push_str(rest);
    out
}

/// The word `norcl` ("no RCL") as a whole.
fn no_rcl_word(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(p) = rest.find("norcl") {
        let b = rest.as_bytes();
        let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        let whole = (p == 0 || !ident(b[p - 1])) && b.get(p + 5).is_none_or(|&c| !ident(c));
        out.push_str(&rest[..p]);
        out.push_str(if whole { "noccl" } else { "norcl" });
        rest = &rest[p + 5..];
    }
    out.push_str(rest);
    out
}

/// One file's change.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// New text, under the same or a new name.
    Text {
        from: PathBuf,
        to: PathBuf,
        text: String,
    },
    /// Only the name changes (a file that is not text).
    Rename { from: PathBuf, to: PathBuf },
    /// The file is replaced by new bytes under a new name (the Android host's `rcl-host.dex`).
    Replace {
        from: PathBuf,
        to: PathBuf,
        bytes: &'static [u8],
    },
}

impl Change {
    pub fn from(&self) -> &Path {
        match self {
            Change::Text { from, .. }
            | Change::Rename { from, .. }
            | Change::Replace { from, .. } => from,
        }
    }
    pub fn to(&self) -> &Path {
        match self {
            Change::Text { to, .. } | Change::Rename { to, .. } | Change::Replace { to, .. } => to,
        }
    }
}

/// What updating one project changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Upgrade {
    pub root: PathBuf,
    pub changes: Vec<Change>,
}

impl Upgrade {
    /// The changes the project in `root` needs, or `None` when it does not use the old name (already on CCL,
    /// or never used the library).  `replacements` gives new contents for binary files by their old file name.
    pub fn plan(root: &Path, replacements: &[(&str, &'static [u8])]) -> Option<Upgrade> {
        let mut files = Vec::new();
        walk(root, &mut files);
        files.sort();
        let changes: Vec<Change> = files
            .into_iter()
            .filter_map(|from| change_of(root, from, replacements))
            .collect();
        (!changes.is_empty()).then(|| Upgrade {
            root: root.to_path_buf(),
            changes,
        })
    }

    /// The files, relative to the project, as the question lists them ("a -> b" for a new name).
    pub fn listing(&self) -> Vec<String> {
        let rel = |p: &Path| {
            p.strip_prefix(&self.root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        };
        self.changes
            .iter()
            .map(|c| match (rel(c.from()), rel(c.to())) {
                (a, b) if a == b => a,
                (a, b) => format!("{a} -> {b}"),
            })
            .collect()
    }

    /// A new backup folder under the project's `.forge`.
    pub fn backup_dir(&self) -> PathBuf {
        let base = self.root.join(".forge").join(BACKUP_DIR);
        (0..)
            .map(|n| {
                if n == 0 {
                    base.clone()
                } else {
                    base.with_file_name(format!("{BACKUP_DIR}-{n}"))
                }
            })
            .find(|p| !p.exists())
            .unwrap_or(base)
    }

    /// Copies every file that changes into `backup` (same relative paths), then writes the changes.  Nothing is
    /// written when a copy fails.
    pub fn apply(&self, backup: &Path) -> std::io::Result<()> {
        for c in &self.changes {
            let rel = c.from().strip_prefix(&self.root).unwrap_or(c.from());
            let dest = backup.join(rel);
            if let Some(d) = dest.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::copy(c.from(), &dest)?;
        }
        for c in &self.changes {
            if let Some(d) = c.to().parent() {
                std::fs::create_dir_all(d)?;
            }
            match c {
                Change::Text { from, to, text } => {
                    std::fs::write(to, text)?;
                    if from != to {
                        std::fs::remove_file(from)?;
                    }
                }
                Change::Rename { from, to } => std::fs::rename(from, to)?,
                Change::Replace { from, to, bytes } => {
                    std::fs::write(to, bytes)?;
                    if from != to {
                        std::fs::remove_file(from)?;
                    }
                }
            }
        }
        // Folders whose name changed are left empty by the moves.
        let mut dirs: Vec<&Path> = self
            .changes
            .iter()
            .filter(|c| c.from() != c.to())
            .filter_map(|c| c.from().parent())
            .collect();
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for d in dirs {
            let _ = std::fs::remove_dir(d);
        }
        Ok(())
    }
}

fn change_of(root: &Path, from: PathBuf, replacements: &[(&str, &'static [u8])]) -> Option<Change> {
    let rel = from.strip_prefix(root).ok()?;
    let to = rel
        .components()
        .map(|c| {
            let s = c.as_os_str().to_string_lossy();
            rename_text(&s).unwrap_or_else(|| s.into_owned())
        })
        .fold(root.to_path_buf(), |p, c| p.join(c));
    let name = from.file_name()?.to_string_lossy();
    if let Some((_, bytes)) = replacements.iter().find(|(n, _)| *n == name) {
        return Some(Change::Replace { from, to, bytes });
    }
    let text = std::fs::metadata(&from)
        .is_ok_and(|m| m.len() <= MAX_TEXT)
        .then(|| std::fs::read(&from).ok())
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
        .filter(|t| !t.contains('\0'));
    match text.as_deref().and_then(rename_text) {
        Some(text) => Some(Change::Text { from, to, text }),
        None if to != from => Some(Change::Rename { from, to }),
        None => None,
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(ft) = e.file_type() else {
            continue;
        };
        if ft.is_dir() {
            if !SKIP_DIRS.contains(&name.as_str()) && !name.starts_with("target") {
                walk(&e.path(), out);
            }
        } else if ft.is_file() {
            out.push(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ccl_upgrade_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn other_words_keep_their_letters() {
        for w in [
            "circle",
            "Circle",
            "CIRCLE",
            "stCircle",
            "superclasses",
            "srcline",
            "rclick",
            "ErrorClick",
            "PAPERCLIP",
            "RCLI",
            "b\"RCLR\"",
            "RCLMEM1",
            "ROS rclcpp",
        ] {
            assert_eq!(rename_text(w), None, "{w}");
        }
    }

    #[test]
    fn the_name_changes_in_every_spelling() {
        for (old, new) in [
            ("librcl.so", "libccl.so"),
            ("-lrcl -Drcl=1 -DRCL_LIB", "-lccl -Dccl=1 -DCCL_LIB"),
            (
                "uses_rcl _rcl_id __rcl_prop_meta",
                "uses_ccl _ccl_id __ccl_prop_meta",
            ),
            ("dllrcl_stubs libHSrcl-ffi", "dllccl_stubs libHSccl-ffi"),
            ("\"\\nrcl::x\\trcl\"", "\"\\nccl::x\\tccl\""),
            ("RclApp rcl_app_new RCL_PATH", "CclApp ccl_app_new CCL_PATH"),
            ("rcl_design_rcl_net.dll", "ccl_design_ccl_net.dll"),
            ("x.rcls rclgoDone", "x.ccls cclgoDone"),
            (
                "an RCL program, An `rcl` crate",
                "a CCL program, A `ccl` crate",
            ),
            ("Rust Component Library", "Common Component Library"),
            ("/opt/norcl/x", "/opt/noccl/x"),
        ] {
            assert_eq!(rename_text(old).as_deref(), Some(new), "{old}");
        }
    }

    fn v010_project(d: &Path) {
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("android/res/values")).unwrap();
        std::fs::create_dir_all(d.join("target/debug")).unwrap();
        std::fs::write(
            d.join("Cargo.toml"),
            "[package]\nname = \"app\"\n\n[dependencies]\nrcl = { path = \"C:/FinalForge/rcl/crates/rcl\" }\n",
        )
        .unwrap();
        std::fs::write(
            d.join("src/main.rs"),
            "use rcl::prelude::*;\n// draw a circle\n",
        )
        .unwrap();
        std::fs::write(d.join("src/look.rcls"), "Button { color: red }\n").unwrap();
        std::fs::write(d.join("android/rcl-host.dex"), b"dex\n035\0old").unwrap();
        std::fs::write(
            d.join("android/res/values/rcl_theme.xml"),
            "<style name=\"RclTheme\"/>",
        )
        .unwrap();
        std::fs::write(d.join("target/debug/x.d"), "rcl").unwrap();
    }

    #[test]
    fn accepting_updates_the_project_and_keeps_a_backup() {
        let d = dir("accept");
        v010_project(&d);
        let up = Upgrade::plan(&d, &[("rcl-host.dex", b"dex\n035\0new")])
            .expect("a v0.1.0 project needs it");
        assert_eq!(
            up.listing(),
            [
                "Cargo.toml",
                "android/rcl-host.dex -> android/ccl-host.dex",
                "android/res/values/rcl_theme.xml -> android/res/values/ccl_theme.xml",
                "src/look.rcls -> src/look.ccls",
                "src/main.rs",
            ]
        );
        let backup = up.backup_dir();
        up.apply(&backup).unwrap();
        let cargo = std::fs::read_to_string(d.join("Cargo.toml")).unwrap();
        assert!(
            cargo.contains("ccl = { path = \"C:/FinalForge/ccl/crates/ccl\" }"),
            "{cargo}"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("src/main.rs")).unwrap(),
            "use ccl::prelude::*;\n// draw a circle\n"
        );
        assert!(d.join("src/look.ccls").is_file() && !d.join("src/look.rcls").exists());
        assert_eq!(
            std::fs::read(d.join("android/ccl-host.dex")).unwrap(),
            b"dex\n035\0new"
        );
        assert!(!d.join("android/rcl-host.dex").exists());
        assert_eq!(
            std::fs::read_to_string(d.join("target/debug/x.d")).unwrap(),
            "rcl",
            "build output is left"
        );
        assert_eq!(
            std::fs::read_to_string(backup.join("src/main.rs")).unwrap(),
            "use rcl::prelude::*;\n// draw a circle\n"
        );
        assert!(backup.join("android/rcl-host.dex").is_file());
        assert_eq!(
            Upgrade::plan(&d, &[("rcl-host.dex", b"")]),
            None,
            "the backup is not offered again"
        );
    }

    #[test]
    fn declining_changes_nothing() {
        let d = dir("decline");
        v010_project(&d);
        let before = std::fs::read_to_string(d.join("src/main.rs")).unwrap();
        let up = Upgrade::plan(&d, &[]);
        assert!(up.is_some());
        drop(up);
        assert_eq!(
            std::fs::read_to_string(d.join("src/main.rs")).unwrap(),
            before
        );
        assert!(d.join("src/look.rcls").is_file());
    }

    #[test]
    fn a_project_on_ccl_or_without_the_library_needs_nothing() {
        let d = dir("current");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(
            d.join("Cargo.toml"),
            "[dependencies]\nccl = { path = \"../ccl\" }\n",
        )
        .unwrap();
        std::fs::write(
            d.join("src/main.rs"),
            "use ccl::prelude::*;\nfn circle() {}\n",
        )
        .unwrap();
        assert_eq!(Upgrade::plan(&d, &[]), None);
        let plain = dir("plain");
        std::fs::write(
            plain.join("main.py"),
            "print('a circle, a superclass, a right click: rclick')\n",
        )
        .unwrap();
        assert_eq!(Upgrade::plan(&plain, &[]), None);
    }
}
