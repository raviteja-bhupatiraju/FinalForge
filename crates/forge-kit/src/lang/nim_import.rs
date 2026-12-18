//! Module names after `import`, `from`, `include` and `export` in a Nim file.
//!
//! nimlangserver (nimsuggest) completes symbols but not the names of modules, so the editor asks
//! this for the line being typed: the standard library's modules (`std/strutils`), the project's
//! own files and the installed nimble packages.  Everything here is plain file listing, with the
//! folders passed in, so it needs no Nim and is tested without one.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What was typed on a line that names modules.
#[derive(Debug, PartialEq, Eq)]
pub struct ImportContext {
    /// The module path typed so far before the word being completed, `std/` in `import std/str`
    /// (empty for none).
    pub dir: String,
    /// The word typed so far (`str`).
    pub word: String,
}

/// The import statement `line_before_caret` is in the middle of, or `None` when the line is not
/// one: `import `, `import a, b`, `import std/[a, b`, `from std/`, `include `, `export `.
pub fn import_context(line_before_caret: &str) -> Option<ImportContext> {
    let t = line_before_caret.trim_start();
    let rest = ["import", "include", "export", "from"]
        .iter()
        .find_map(|k| {
            t.strip_prefix(k)
                .filter(|r| r.starts_with(char::is_whitespace))
        })?;
    // `from x import y` completes y's names, not modules: only the part before ` import `.
    if t.starts_with("from") && rest.contains(" import ") {
        return None;
    }
    // The current item: after the last `,` or `[`, up to the caret.
    let item = rest.rsplit([',', '[']).next().unwrap_or(rest).trim_start();
    // An `except`, `as` or `in` clause is not a module path.
    if item.contains(char::is_whitespace) {
        return None;
    }
    let (dir, word) = match item.rfind('/') {
        Some(i) => (item[..=i].to_string(), item[i + 1..].to_string()),
        None => (String::new(), item.to_string()),
    };
    // Only module-path characters.
    item.chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '/' | '.' | '-'))
        .then_some(ImportContext { dir, word })
}

/// The `.nim` modules in `dir` (names without the extension), skipping the private ones (`_x.nim`)
/// and `except`ions the caller passes.
fn modules_in(dir: &Path, out: &mut BTreeSet<String>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "nim")
            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
            && !stem.starts_with('_')
            && !stem.ends_with(".nimble")
        {
            out.insert(stem.to_string());
        }
    }
}

/// The modules `import std/` offers: Nim's `lib/pure` (with its collection and concurrency
/// subfolders), `lib/std` and `lib/core`.
pub fn std_modules(nim_lib: &Path) -> Vec<String> {
    let mut out = BTreeSet::new();
    for d in ["pure", "std", "core", "impure"] {
        let dir = nim_lib.join(d);
        modules_in(&dir, &mut out);
        if d == "pure" || d == "std" {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    modules_in(&e.path(), &mut out);
                }
            }
        }
    }
    out.into_iter().collect()
}

/// The folder names of the installed nimble packages (`~/.nimble/pkgs2/chronos-4.2.3-<hash>` is
/// `chronos`).
pub fn nimble_packages(pkgs: &Path) -> Vec<String> {
    let mut out = BTreeSet::new();
    for e in std::fs::read_dir(pkgs).into_iter().flatten().flatten() {
        if e.path().is_dir()
            && let Some(name) = e.file_name().to_str()
        {
            // `name-1.2.3-hash`: the name is what precedes the first `-` followed by a digit.
            let bytes = name.as_bytes();
            let end = (0..bytes.len().saturating_sub(1))
                .find(|&i| bytes[i] == b'-' && bytes[i + 1].is_ascii_digit())
                .unwrap_or(name.len());
            out.insert(name[..end].to_string());
        }
    }
    out.into_iter().collect()
}

/// Where the names come from.
#[derive(Default)]
pub struct Sources {
    /// Nim's `lib` folder.
    pub nim_lib: Option<PathBuf>,
    /// The folders of the project's own modules (the file's folder, `src`).
    pub project_dirs: Vec<PathBuf>,
    /// The file being edited (not offered to itself).
    pub current: Option<PathBuf>,
    /// `~/.nimble/pkgs2`.
    pub nimble_pkgs: Option<PathBuf>,
}

/// The module names to offer for `ctx`, each with a short description of where it comes from,
/// sorted, those starting with the typed word first.
pub fn candidates(ctx: &ImportContext, src: &Sources) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    let dir = ctx.dir.trim_end_matches('/');
    match dir {
        "" => {
            out.push(("std".into(), "the standard library: std/..."));
            let mut own = BTreeSet::new();
            for d in &src.project_dirs {
                modules_in(d, &mut own);
            }
            if let Some(cur) = src
                .current
                .as_ref()
                .and_then(|c| c.file_stem())
                .and_then(|s| s.to_str())
            {
                own.remove(cur);
            }
            out.extend(own.into_iter().map(|m| (m, "this project")));
            if let Some(p) = &src.nimble_pkgs {
                out.extend(
                    nimble_packages(p)
                        .into_iter()
                        .map(|m| (m, "nimble package")),
                );
            }
        }
        "std" => {
            if let Some(lib) = &src.nim_lib {
                out.extend(
                    std_modules(lib)
                        .into_iter()
                        .map(|m| (m, "standard library")),
                );
            }
        }
        "pkg" => {
            if let Some(p) = &src.nimble_pkgs {
                out.extend(
                    nimble_packages(p)
                        .into_iter()
                        .map(|m| (m, "nimble package")),
                );
            }
        }
        _ => {
            // A subfolder of the project (`import util/str`).
            let mut own = BTreeSet::new();
            for d in &src.project_dirs {
                modules_in(&d.join(dir), &mut own);
            }
            out.extend(own.into_iter().map(|m| (m, "this project")));
        }
    }
    let w = ctx.word.to_lowercase();
    out.retain(|(m, _)| m.to_lowercase().contains(&w));
    out.sort_by_key(|(m, _)| (!m.to_lowercase().starts_with(&w), m.to_lowercase()));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// Nim's `lib` folder, asked once from `nim dump` (the `nim` on the path may be choosenim's proxy,
/// whose own folder has no `lib`); a `nim` that cannot dump is looked for beside its folder.
pub fn nim_lib_dir() -> Option<PathBuf> {
    static LIB: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        let nim = crate::lang::locate_program(
            "",
            "nim",
            &crate::lang::all()
                .iter()
                .flat_map(|l| l.tool_dirs())
                .collect::<Vec<_>>(),
        )?;
        lib_from_dump(&nim).or_else(|| {
            let real = std::fs::canonicalize(&nim).unwrap_or(nim);
            let lib = real.parent()?.parent()?.join("lib");
            lib.join("pure").is_dir().then_some(lib)
        })
    })
    .clone()
}

/// The `libpath` of `nim dump --dump.format:json`.
fn lib_from_dump(nim: &Path) -> Option<PathBuf> {
    let mut cmd = std::process::Command::new(nim);
    cmd.args(["--hints:off", "dump", "--dump.format:json", "."])
        .current_dir(crate::tempdirs::system_temp_dir())
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    lib_from_dump_text(&String::from_utf8_lossy(&out.stdout))
}

/// The folder `"libpath"` names in the dump's JSON, when it holds Nim's `pure` modules.
fn lib_from_dump_text(json: &str) -> Option<PathBuf> {
    let v: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
    let lib = PathBuf::from(v.get("libpath")?.as_str()?);
    lib.join("pure").is_dir().then_some(lib)
}

/// The sources for a file being edited at `file`.
pub fn sources_for(file: &Path) -> Sources {
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut project_dirs = vec![dir.clone()];
    if let Some(root) = dir
        .parent()
        .filter(|_| dir.file_name().is_some_and(|n| n == "src"))
    {
        project_dirs.push(root.to_path_buf());
    }
    Sources {
        nim_lib: nim_lib_dir(),
        project_dirs,
        current: Some(file.to_path_buf()),
        nimble_pkgs: crate::lang::home_dir().map(|h| h.join(".nimble").join("pkgs2")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(line: &str) -> Option<(String, String)> {
        import_context(line).map(|c| (c.dir, c.word))
    }

    #[test]
    fn the_statement_and_the_word_are_read_from_the_line() {
        assert_eq!(ctx("import "), Some((String::new(), String::new())));
        assert_eq!(ctx("import str"), Some((String::new(), "str".into())));
        assert_eq!(ctx("import std/"), Some(("std/".into(), String::new())));
        assert_eq!(
            ctx("  import std/strut"),
            Some(("std/".into(), "strut".into()))
        );
        assert_eq!(ctx("import os, std/ta"), Some(("std/".into(), "ta".into())));
        assert_eq!(
            ctx("import std/[strutils, ta"),
            Some((String::new(), "ta".into()))
        );
        assert_eq!(ctx("include "), Some((String::new(), String::new())));
        assert_eq!(ctx("from std/os"), Some(("std/".into(), "os".into())));
    }

    #[test]
    fn other_lines_are_not_imports() {
        assert_eq!(ctx("echo 1"), None);
        assert_eq!(ctx("importer.x"), None);
        assert_eq!(ctx("let important = 1"), None);
        assert_eq!(ctx("from os import "), None);
        assert_eq!(ctx("import os except "), None);
        assert_eq!(ctx("import strutils as "), None);
        assert_eq!(ctx("# import std/"), None);
        assert_eq!(ctx("x = a / b"), None);
    }

    fn tree(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-nim-import-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (dir, files) in [
            ("lib/pure", vec!["strutils.nim", "os.nim", "_private.nim"]),
            ("lib/pure/collections", vec!["tables.nim", "sets.nim"]),
            ("lib/std", vec!["syncio.nim"]),
            ("lib/core", vec!["macros.nim"]),
            ("proj/src", vec!["main.nim", "helpers.nim"]),
            ("pkgs/chronos-4.2.3-abc", vec![]),
            ("pkgs/json_rpc-0.7.0-def", vec![]),
        ] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
            for f in files {
                std::fs::write(d.join(dir).join(f), "").unwrap();
            }
        }
        d
    }

    #[test]
    fn std_lists_the_standard_modules_with_their_collections_and_without_private_ones() {
        let d = tree("std");
        let m = std_modules(&d.join("lib"));
        for want in ["strutils", "os", "tables", "sets", "syncio", "macros"] {
            assert!(m.iter().any(|x| x == want), "{want} in {m:?}");
        }
        assert!(!m.iter().any(|x| x == "_private"), "{m:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_lib_folder_is_read_from_the_dump() {
        let d = tree("dump");
        let lib = d.join("lib");
        let json = format!(
            "{{\"version\":\"2.2.12\",\"libpath\":{},\"x\":[1]}}",
            serde_json::to_string(&lib.to_string_lossy()).unwrap()
        );
        assert_eq!(lib_from_dump_text(&json), Some(lib));
        assert_eq!(lib_from_dump_text("{\"libpath\":\"/no/such/lib\"}"), None);
        assert_eq!(lib_from_dump_text("not json"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nimble_package_folders_give_their_names() {
        let d = tree("pkgs");
        assert_eq!(nimble_packages(&d.join("pkgs")), ["chronos", "json_rpc"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn candidates_depend_on_what_was_typed() {
        let d = tree("cands");
        let src = Sources {
            nim_lib: Some(d.join("lib")),
            project_dirs: vec![d.join("proj/src")],
            current: Some(d.join("proj/src/main.nim")),
            nimble_pkgs: Some(d.join("pkgs")),
        };
        let names = |line: &str| {
            candidates(&import_context(line).unwrap(), &src)
                .into_iter()
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        // A bare import: std, the project's other modules (not the file itself), the packages.
        let all = names("import ");
        assert_eq!(all, ["chronos", "helpers", "json_rpc", "std"]);
        // `std/` and a prefix: prefix matches first, then names that merely contain it.
        let s = names("import std/s");
        assert_eq!(&s[..3], ["sets", "strutils", "syncio"]);
        assert!(names("import std/zzz").is_empty());
        assert_eq!(names("import he"), ["helpers"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
