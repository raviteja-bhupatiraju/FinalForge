//! What an installer carries: the program, the extra files (by glob), the
//! license, the icon, each with its place relative to the installation
//! folder.

use std::path::{Path, PathBuf};

use super::settings::ExtraFiles;

/// One file to install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayloadFile {
    pub source: PathBuf,
    /// Relative to the installation folder, with `/` (`assets/logo.png`).
    pub dest: String,
}

/// Folders never searched by a glob (build output, version control).
const SKIP: &[&str] = &[
    "target",
    ".rust-studio",
    ".git",
    ".hg",
    ".svn",
    "zig-out",
    ".zig-cache",
    "zig-cache",
    "node_modules",
    "__pycache__",
    ".venv",
    "nimcache",
];

fn is_glob(s: &str) -> bool {
    s.contains(['*', '?', '[', '{'])
}

/// Every file below `dir` (relative paths with `/`), sorted.
fn walk(root: &Path, rel: &str, out: &mut Vec<String>) {
    let dir = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        match e.file_type() {
            // A link (a project's way to the Final Forge runtime) is never part of what is shipped.
            Ok(t) if t.is_symlink() => {}
            Ok(t) if t.is_dir() => {
                if !SKIP.contains(&name.as_str()) {
                    walk(root, &path, out);
                }
            }
            Ok(_) => out.push(path),
            Err(_) => {}
        }
    }
}

/// The literal folder a glob starts in (`assets/img/**/*.png` →
/// `assets/img`).
fn literal_prefix(pattern: &str) -> String {
    let parts: Vec<&str> = pattern.split('/').collect();
    let lit: Vec<&str> = parts.iter().take_while(|p| !is_glob(p)).copied().collect();
    let n = if lit.len() == parts.len() {
        lit.len().saturating_sub(1)
    } else {
        lit.len()
    };
    parts[..n].join("/")
}

/// The project's files that `pattern` names (relative to `dir`, with `/`):
/// a file, every file of a folder, or a glob's matches.
pub fn expand_glob(dir: &Path, pattern: &str) -> Result<Vec<String>, String> {
    let pattern = pattern.trim().replace('\\', "/");
    let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    if !is_glob(pattern) {
        let full = dir.join(pattern);
        if full.is_file() {
            return Ok(vec![pattern.to_string()]);
        }
        let mut out = Vec::new();
        if full.is_dir() {
            walk(dir, pattern, &mut out);
        }
        return Ok(out);
    }
    let glob = globset::GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map_err(|e| format!("{pattern}: {e}"))?
        .compile_matcher();
    let prefix = literal_prefix(pattern);
    let mut all = Vec::new();
    walk(dir, &prefix, &mut all);
    Ok(all.into_iter().filter(|p| glob.is_match(p)).collect())
}

/// `a/b` joined with `c` (either may be empty).
pub fn join(a: &str, b: &str) -> String {
    let a = a.trim_matches('/');
    let b = b.trim_matches('/');
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a}/{b}"),
    }
}

/// The extra files of `rules`, each with its place: a file goes into
/// `dest` by its name, a folder's files keep their path below the folder
/// (the folder's name included), a glob's matches keep their path below
/// the glob's literal folder.
pub fn extra_files(dir: &Path, rules: &[ExtraFiles]) -> Result<Vec<PayloadFile>, String> {
    let mut out: Vec<PayloadFile> = Vec::new();
    for r in rules {
        let pattern = r.source.trim().replace('\\', "/");
        let pattern = pattern
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_string();
        let dest_dir = r.dest.trim().replace('\\', "/");
        let base = if is_glob(&pattern) {
            literal_prefix(&pattern)
        } else if dir.join(&pattern).is_dir() {
            // The folder itself goes in (`data` → `<dest>/data/...`).
            Path::new(&pattern)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default()
        } else {
            Path::new(&pattern)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default()
        };
        for rel in expand_glob(dir, &pattern)? {
            let below = rel
                .strip_prefix(&base)
                .unwrap_or(&rel)
                .trim_start_matches('/')
                .to_string();
            let dest = join(&dest_dir, &below);
            if !out.iter().any(|f| f.dest == dest) {
                out.push(PayloadFile {
                    source: dir.join(&rel),
                    dest,
                });
            }
        }
    }
    Ok(out)
}
