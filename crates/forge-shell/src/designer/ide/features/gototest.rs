//! Go to Related Test: from a source file (or function) to its tests, and back.
//!
//! The command **Navigate: Go to Related Test or Source** (command palette) jumps by naming
//! convention, no test index needed:
//!
//! * Rust: the `mod tests` block of the same file (the test named `test_<fn>` or `<fn>_...` for
//!   the function under the caret, else the block itself), `tests/<name>.rs`, `<name>_test(s).rs`,
//!   `test_<name>.rs`; from inside a test, the function it is named after.
//! * Go `foo.go` / `foo_test.go`; Python `foo.py` / `test_foo.py` / `foo_test.py`; JavaScript and
//!   TypeScript `foo.ts` / `foo.test.ts` / `foo.spec.ts`; Haskell `Foo.hs` / `FooSpec.hs`;
//!   OCaml `foo.ml` / `test_foo.ml` / `foo_test.ml`; C and C++ `foo.c` / `foo_test.c`.
//!
//! One match opens; several show a list (Up, Down, Enter, Esc); none says so in the status line.

use std::path::{Path, PathBuf};

use super::*;
use ccl::extra::codeedit::TextPos;

pub const GO: &str = "GoToTest.Go";

/// Where a jump lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    File(PathBuf),
    /// A 0-based line of a file.
    Line(PathBuf, usize),
}

impl Target {
    pub fn path(&self) -> &Path {
        match self {
            Target::File(p) | Target::Line(p, _) => p,
        }
    }
}

const TEST_DIRS: &[&str] = &["tests", "test", "__tests__", "spec", "specs"];
const SKIP_DIRS: &[&str] = &[
    "target",
    "node_modules",
    ".git",
    "dist",
    "build",
    ".omo",
    "__pycache__",
    ".venv",
    "venv",
    "out",
];
const MAX_FILES: usize = 60_000;
const MAX_DEPTH: usize = 10;

/// The source names a test file stem stands for: `foo_test` -> `foo`, `test_foo` -> `foo`,
/// `foo.spec` -> `foo`, `FooSpec` -> `Foo`.  A plain stem gives itself.
pub fn source_stems(stem: &str) -> Vec<String> {
    fn add(out: &mut Vec<String>, s: &str) {
        if !s.is_empty() && !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    }
    let mut out = Vec::new();
    for suffix in ["_tests", "_test", ".test", ".spec", "Spec"] {
        if let Some(s) = stem.strip_suffix(suffix) {
            add(&mut out, s);
        }
    }
    if let Some(s) = stem.strip_prefix("test_") {
        add(&mut out, s);
    }
    if out.is_empty() {
        add(&mut out, stem);
    }
    out
}

/// Whether the file name itself says "test" (`foo_test.go`, `test_foo.py`, `Foo.spec.ts`).
fn decorated(stem: &str) -> bool {
    !(source_stems(stem).len() == 1 && source_stems(stem)[0] == stem)
}

/// Whether `rel` (a path under the search root) is a test file.
fn is_test_path(rel: &Path) -> bool {
    let stem = rel
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    decorated(&stem)
        || rel
            .parent()
            .into_iter()
            .flat_map(|p| p.components())
            .any(|c| TEST_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref()))
}

fn same_language(a: &Path, b: &Path) -> bool {
    let group = |p: &Path| {
        let e = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match e.as_str() {
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "mts" | "cts" | "cjs" => "js".to_string(),
            "ml" | "mli" => "ml".to_string(),
            "c" | "h" | "cc" | "cpp" | "hpp" | "cxx" => "c".to_string(),
            _ => e,
        }
    };
    let g = group(a);
    !g.is_empty() && g == group(b)
}

fn walk(root: &Path, max_depth: usize, max_files: usize) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ty) = e.file_type() else { continue };
            if ty.is_dir() {
                if depth < max_depth && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push((path, depth + 1));
                }
            } else if ty.is_file() {
                files.push(path);
                if files.len() >= max_files {
                    return files;
                }
            }
        }
    }
    files
}

fn fn_name(line: &str) -> Option<&str> {
    let mut t = line.trim_start();
    // FEATA-32: skip the qualifiers in front of `fn`.
    loop {
        if let Some(r) = t.strip_prefix("pub(") {
            t = r.split_once(')')?.1.trim_start();
            continue;
        }
        let mut hit = false;
        for q in ["pub ", "const ", "async ", "unsafe ", "default ", "extern "] {
            if let Some(r) = t.strip_prefix(q) {
                t = r.trim_start();
                hit = true;
                if q == "extern " && t.starts_with('"') {
                    t = t[1..].split_once('"')?.1.trim_start();
                }
                break;
            }
        }
        if !hit {
            break;
        }
    }
    let t = t.strip_prefix("fn ")?;
    let end = t
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(t.len());
    (end > 0).then(|| &t[..end])
}

/// The line of the `mod tests` block of a Rust file.
fn tests_mod_line(lines: &[&str]) -> Option<usize> {
    lines.iter().position(|l| {
        let t = l.trim_start();
        let t = t.strip_prefix("pub ").unwrap_or(t);
        (t.starts_with("mod tests") || t.starts_with("mod test ")) && t.contains('{')
    })
}

/// The function whose body holds `line` (the nearest `fn` above it).
fn enclosing_fn(lines: &[&str], line: usize, from: usize) -> Option<(usize, String)> {
    (from..=line.min(lines.len().saturating_sub(1)))
        .rev()
        .find_map(|i| fn_name(lines[i]).map(|n| (i, n.to_string())))
}

/// Jumps inside a Rust file between a function and the tests of its `mod tests`.
fn inline_targets(file: &Path, text: &str, caret: usize) -> Vec<Target> {
    if file.extension().is_none_or(|e| e != "rs") {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let Some(m) = tests_mod_line(&lines) else {
        return Vec::new();
    };
    if caret < m {
        // From the source to a test.
        let name = enclosing_fn(&lines, caret, 0).map(|(_, n)| n);
        let hit = name.and_then(|n| {
            let (a, b) = (format!("test_{n}"), format!("{n}_"));
            (m + 1..lines.len()).find(|&i| {
                fn_name(lines[i]).is_some_and(|t| t.starts_with(&a) || t.starts_with(&b) || t == n)
            })
        });
        vec![Target::Line(file.to_path_buf(), hit.unwrap_or(m))]
    } else {
        // From a test to the function it is named after.
        let Some((_, test)) = enclosing_fn(&lines, caret, m) else {
            return Vec::new();
        };
        let mut name = test.strip_prefix("test_").unwrap_or(&test).to_string();
        loop {
            if let Some(i) = (0..m).find(|&i| fn_name(lines[i]) == Some(name.as_str())) {
                return vec![Target::Line(file.to_path_buf(), i)];
            }
            match name.rfind('_') {
                Some(k) if k > 0 => name.truncate(k),
                _ => return Vec::new(),
            }
        }
    }
}

/// The files related to `file` under `root` by name, and the in-file jump for Rust.
/// `caret` is the 0-based line of the caret in `text`.
pub fn find_related(file: &Path, text: &str, caret: usize, root: &Path) -> Vec<Target> {
    find_related_within(file, text, caret, root, MAX_DEPTH, MAX_FILES)
}

/// A Rust file's tests kept in a file of their own: `mod tests;` in `foo.rs` stands for
/// `foo/tests.rs` (or `tests.rs` beside `mod.rs`, `lib.rs`, `main.rs`); and back (FEATA-32).
fn rust_tests_file_targets(file: &Path, text: &str) -> Vec<Target> {
    if file.extension().is_none_or(|e| e != "rs") {
        return Vec::new();
    }
    let (Some(dir), Some(stem)) = (file.parent(), file.file_stem().and_then(|s| s.to_str())) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if stem == "tests" {
        if let Some(name) = dir.file_name() {
            let up = dir.parent().unwrap_or(dir);
            let mut cands = vec![
                up.join(format!("{}.rs", name.to_string_lossy())),
                dir.join("mod.rs"),
            ];
            cands.retain(|c| c.is_file());
            out.extend(cands.into_iter().map(Target::File));
        }
    } else if text.lines().any(|l| {
        let t = l.trim();
        let t = t.strip_prefix("pub ").unwrap_or(t);
        t == "mod tests;" || t == "mod test;"
    }) {
        let cands = if matches!(stem, "mod" | "lib" | "main") {
            vec![dir.join("tests.rs")]
        } else {
            vec![
                dir.join(stem).join("tests.rs"),
                dir.join(format!("{stem}_tests.rs")),
            ]
        };
        out.extend(cands.into_iter().filter(|c| c.is_file()).map(Target::File));
    }
    out
}

/// [`find_related`] with its own limits for the walk.
pub fn find_related_within(
    file: &Path,
    text: &str,
    caret: usize,
    root: &Path,
    max_depth: usize,
    max_files: usize,
) -> Vec<Target> {
    let mut out = inline_targets(file, text, caret);
    let rel = |p: &Path| {
        p.strip_prefix(root)
            .map(Path::to_path_buf)
            .unwrap_or(p.to_path_buf())
    };
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let me_is_test = is_test_path(&rel(file));
    let me_stems = source_stems(&stem);
    let own = rust_tests_file_targets(file, text);
    let mut found: Vec<PathBuf> = walk(root, max_depth, max_files)
        .into_iter()
        .filter(|f| f != file && same_language(f, file))
        .filter(|f| {
            let r = rel(f);
            let their_stem = f
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let theirs = is_test_path(&r);
            if me_is_test {
                // A source file named like what this test stands for.
                !theirs && me_stems.contains(&their_stem)
            } else {
                // A test file that stands for this source's name.
                theirs && source_stems(&their_stem).contains(&stem)
            }
        })
        .collect();
    found.sort();
    found.retain(|f| !own.iter().any(|t| t.path() == f.as_path()));
    out.extend(own);
    out.extend(found.into_iter().map(Target::File));
    out
}

#[derive(Default)]
pub struct GoToTestFeature;

impl GoToTestFeature {
    fn go(ide: &mut Ide, app: &mut App) {
        let (Some(path), Some(editor)) = (ide.active_path(app), ide.active_editor(app)) else {
            ide.set_status(app, "Open a source or test file first.");
            return;
        };
        let (text, caret) = (app[editor].text(), app[editor].caret().line);
        let in_project = ide
            .project_root()
            .filter(|r| path.starts_with(r))
            .map(Path::to_path_buf);
        // A lone file's folder may be a home or download folder: a shallow, small walk.
        let (max_depth, max_files) = if in_project.is_some() {
            (MAX_DEPTH, MAX_FILES)
        } else {
            (3, 5_000)
        };
        let root = in_project
            .or_else(|| path.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let found = find_related_within(&path, &text, caret, &root, max_depth, max_files);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target = match found.len() {
            0 => {
                ide.set_status(app, format!("No related test or source found for {name}."));
                return;
            }
            1 => found[0].clone(),
            _ => {
                let labels: Vec<String> = found
                    .iter()
                    .map(|t| {
                        let p = t.path().strip_prefix(&root).unwrap_or(t.path());
                        match t {
                            Target::Line(_, l) => format!("{} (line {})", p.display(), l + 1),
                            Target::File(_) => p.display().to_string(),
                        }
                    })
                    .collect();
                match crate::designer::ide::code::quick_pick_dialog(
                    app,
                    "Go to Related Test or Source",
                    "Type to filter",
                    labels,
                    true,
                ) {
                    Some(i) => found[i].clone(),
                    None => return,
                }
            }
        };
        let at = match &target {
            Target::Line(_, l) => Some(TextPos::new(*l, 0)),
            Target::File(_) => None,
        };
        ide.open_file(app, target.path(), at);
    }
}

impl IdeFeature for GoToTestFeature {
    fn id(&self) -> &'static str {
        "gototest"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![CommandSpec::new(
            GO,
            "Navigate: Go to Related Test or Source",
        )]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == GO {
            Self::go(ide, app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_strip_test_decoration() {
        assert_eq!(source_stems("foo_test"), ["foo"]);
        assert_eq!(source_stems("test_foo"), ["foo"]);
        assert_eq!(source_stems("foo.spec"), ["foo"]);
        assert_eq!(source_stems("FooSpec"), ["Foo"]);
        assert_eq!(source_stems("plain"), ["plain"]);
    }

    // Ticket id of the original fix: feat a32
    #[test]
    fn a_mod_tests_declaration_links_to_the_tests_file() {
        let d = std::env::temp_dir().join(format!("ff-a32-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src/a")).unwrap();
        std::fs::write(d.join("src/a.rs"), "mod tests;\nfn x() {}\n").unwrap();
        std::fs::write(d.join("src/a/tests.rs"), "fn t() {}\n").unwrap();
        let t = find_related(&d.join("src/a.rs"), "mod tests;\nfn x() {}\n", 1, &d);
        assert!(t.iter().any(|t| t.path() == d.join("src/a/tests.rs")));
        let back = find_related(&d.join("src/a/tests.rs"), "fn t() {}\n", 0, &d);
        assert!(back.iter().any(|t| t.path() == d.join("src/a.rs")));
        let _ = std::fs::remove_dir_all(&d);
    }

    // Ticket id of the original fix: feat a32
    #[test]
    fn fn_name_skips_qualifiers() {
        assert_eq!(fn_name("pub(super) const unsafe fn x()"), Some("x"));
        assert_eq!(fn_name("  pub(in a::b) async fn y<T>()"), Some("y"));
        assert_eq!(fn_name("extern \"C\" fn z()"), Some("z"));
        assert_eq!(fn_name("let fn_x = 1;"), None);
        assert!(same_language(Path::new("a.mts"), Path::new("b.js")));
    }
}
