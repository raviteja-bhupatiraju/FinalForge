//! The languages of a project, from its manifests: ONE function
//! ([`project_languages`]) for the three places that group by language
//! (New Items' polyglot badges are the templates' own; the Start page and
//! File > Reopen group recent projects; the Projects tree names the
//! components of a project of several languages).
//!
//! A language is found by the manifest it keeps, never by loose file
//! extensions: `Cargo.toml` (Rust), `go.mod`/`go.work` (Go), `*.nimble`/
//! `nim.cfg` (Nim), `build.zig` (Zig), `craw.toml`/`craw.yaml` (Craw),
//! `pyproject.toml`/`pixi.toml` (Python), `package.json` (Web: JavaScript
//! and TypeScript) and `CMakeLists.txt` (C/C++).  The folder itself comes
//! first, then its sub-folders (one level: a front end in `web/`, a
//! Python package in `py/`), skipping dependency and output folders.

use std::path::{Path, PathBuf};

/// A [`super::Language::id`] (`rust`, `go`, `nim`, `zig`, `craw`, `python`,
/// `javascript`, `cpp`).
pub type LanguageId = &'static str;

/// The manifests, per language, in the order languages are listed.  A name
/// with `*.` is any file with that extension.
const MANIFESTS: &[(LanguageId, &[&str])] = &[
    ("rust", &["Cargo.toml"]),
    ("go", &["go.mod", "go.work"]),
    ("nim", &["*.nimble", "nim.cfg"]),
    ("zig", &["build.zig"]),
    ("craw", &["craw.toml", "craw.yaml"]),
    ("python", &["pyproject.toml", "pixi.toml"]),
    ("javascript", &["package.json"]),
    ("cpp", &["CMakeLists.txt"]),
    ("ocaml", &["dune-project", "*.opam", "dune-workspace"]),
    ("haskell", &["*.cabal", "cabal.project", "stack.yaml"]),
];

/// Folders that hold dependencies or build output, never components.
const SKIP: &[&str] = &[
    "target",
    "node_modules",
    "vendor",
    "dist",
    "build",
    "out",
    "venv",
    "__pycache__",
    "third_party",
    "deps",
];

/// The languages whose manifest is directly in `dir`.
pub fn manifest_languages(dir: &Path) -> Vec<LanguageId> {
    let names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    MANIFESTS
        .iter()
        .filter(|(_, ms)| {
            ms.iter().any(|m| match m.strip_prefix("*.") {
                Some(ext) => names.iter().any(|n| {
                    n.rsplit_once('.')
                        .is_some_and(|(stem, x)| !stem.is_empty() && x.eq_ignore_ascii_case(ext))
                }),
                None => names.iter().any(|n| n == m),
            })
        })
        .map(|(id, _)| *id)
        .collect()
}

/// A top-level folder of a project that is a component of its own: its
/// folder name and the languages its manifests name.
pub fn components(root: &Path) -> Vec<(String, Vec<LanguageId>)> {
    let mut dirs: Vec<(String, PathBuf)> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.') && !SKIP.contains(&n.to_lowercase().as_str()))
        .collect();
    dirs.sort_by_key(|(n, _)| n.to_lowercase());
    dirs.into_iter()
        .map(|(n, p)| (n, manifest_languages(&p)))
        .filter(|(_, l)| !l.is_empty())
        .collect()
}

/// The languages of the project in `root`: those of its own manifests,
/// then those of its components.  Empty for a folder with no manifest.
pub fn project_languages(root: &Path) -> Vec<LanguageId> {
    let mut out = manifest_languages(root);
    for (_, langs) in components(root) {
        for l in langs {
            if !out.contains(&l) {
                out.push(l);
            }
        }
    }
    out
}

/// The language a project is mainly in (the first of [`project_languages`]).
pub fn primary_language(root: &Path) -> Option<LanguageId> {
    project_languages(root).first().copied()
}

/// The languages to group a recent project under: its manifests' ([`project_languages`]), else
/// the language whose project it is by that language's own markers.  Empty: none.
pub fn recent_languages(root: &Path) -> Vec<LanguageId> {
    let found = project_languages(root);
    if !found.is_empty() {
        return found;
    }
    super::of_project(root)
        .map(|l| vec![l.id()])
        .filter(|_| root.is_dir())
        .unwrap_or_default()
}

/// Recent projects of one language (`None`: of none, grouped as Other).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentGroup {
    pub language: Option<LanguageId>,
    /// Newest first, as given.
    pub items: Vec<PathBuf>,
}

/// `recent` (newest first) in groups by language, the group of the newest project first; a
/// polyglot project is in the group of each of its languages (`languages` gives them), one with
/// none in Other, last.
pub fn group_recent(
    recent: &[PathBuf],
    languages: &dyn Fn(&Path) -> Vec<LanguageId>,
) -> Vec<RecentGroup> {
    let mut groups: Vec<RecentGroup> = Vec::new();
    let mut other = Vec::new();
    for p in recent {
        let langs = languages(p);
        if langs.is_empty() {
            other.push(p.clone());
        }
        for l in langs {
            match groups.iter_mut().find(|g| g.language == Some(l)) {
                Some(g) => g.items.push(p.clone()),
                None => groups.push(RecentGroup {
                    language: Some(l),
                    items: vec![p.clone()],
                }),
            }
        }
    }
    if !other.is_empty() {
        groups.push(RecentGroup {
            language: None,
            items: other,
        });
    }
    groups
}

/// A language's name for people in group headers and badges (the web
/// languages are one group, `Web (JS/TS)`).
pub fn display_name(id: &str) -> String {
    match id {
        "javascript" => "Web (JS/TS)".to_string(),
        "cpp" => "C/C++".to_string(),
        _ => super::by_id(id).map_or_else(|| id.to_string(), |l| l.name().to_string()),
    }
}

/// Craw's glyph: a crawfish (Lucide has none), drawn on Lucide's 24-unit grid in its style (stroke 2,
/// round caps and joins; the claws and the carapace are filled), so it takes the text color of the
/// light and dark themes like the other icons.  `crates/final-forge/assets/craw.svg` is the colored twin.
pub static CRAW_ICON: ccl::icons::IconData = ccl::icons::IconData::new(
    "craw",
    "FM12 6.5C10.5 6.5 9.6 8.2 9.6 10c0 1.4.5 2.6 1.1 3.5h2.6c.6-.9 1.1-2.1 1.1-3.5 0-1.8-.9-3.5-2.4-3.5Z;M12 13.5V19.5M10 15.8h4M10.4 18.4h3.2;M12 19.5 8.6 22M12 19.5V22.5M12 19.5 15.4 22;M9.8 10.2 5.6 9.4M14.2 10.2l4.2-.8;M9.6 12.2 7.6 13.8M14.4 12.2l2 1.6;FM5.8 9.2 2.6 7.2C1.6 5.8 1.9 4 3 3.2l1.5 2.3L6 3c1.2.7 1.4 2.7.8 4.2Z;FM18.2 9.2 21.4 7.2c1-1.4.7-3.2-.4-4l-1.5 2.3L18 3c-1.2.7-1.4 2.7-.8 4.2Z;M11.2 6.5 10.6 2M12.8 6.5 13.4 2",
);

/// Haskell's glyph: a lambda, on Lucide's 24-unit grid (stroke 2, round caps and joins).
pub static HASKELL_ICON: ccl::icons::IconData = ccl::icons::IconData::new(
    "haskell",
    "M6.5 4H10c.6 0 1 .4 1.3 1L17.5 20;M10.8 13 6.5 20",
);

/// OCaml's glyph: a camel in profile (the OCaml camel is the language's mascot) with two humps, on Lucide's 24-unit grid
/// (stroke 2, round caps and joins).  Original drawing.
pub static OCAML_ICON: ccl::icons::IconData = ccl::icons::IconData::new(
    "ocaml",
    "M5 21V12C5 8.5 9 8.5 9.5 12C10 8.5 14 8.5 14.5 12C15 10 15.5 8 16.5 6.5L21 6L21.5 8.5L18 9.5L16 12V21;M5 16H16",
);

/// The one-cell symbol of a language on a character canvas: that of its source files in the Projects tree.
pub fn cell_glyph(id: &str) -> char {
    use ccl::filekind::FileKind::*;
    match id {
        "rust" => Rust,
        "go" => Go,
        "nim" => Nim,
        "zig" => Zig,
        "python" => Python,
        "javascript" => Js,
        "cpp" => Cpp,
        "haskell" => Haskell,
        "ocaml" => OCaml,
        _ => Code,
    }
    .glyph()
}

/// The icon (`ccl::icons`) that stands for a language; Craw's is registered here.
pub fn glyph(id: &str) -> &'static str {
    match id {
        "rust" => "cog",
        "go" => "zap",
        "nim" => "gem",
        "zig" => "bolt",
        "craw" => {
            ccl::icons::register(&CRAW_ICON);
            "craw"
        }
        "python" => "worm",
        "javascript" => "globe",
        "cpp" => "cpu",
        "haskell" => {
            ccl::icons::register(&HASKELL_ICON);
            "haskell"
        }
        "ocaml" => {
            ccl::icons::register(&OCAML_ICON);
            "ocaml"
        }
        _ => "code",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(files: &[&str]) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rs-projlangs-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        for f in files {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `crates/final-forge/assets/craw-mono.svg` (and the colored `craw.svg`) draw the same crawfish as the glyph.
    #[test]
    fn the_crawfish_asset_is_the_glyph() {
        let svg = include_str!("../../../final-forge/assets/craw-mono.svg");
        let elements: Vec<String> = svg
            .lines()
            .filter(|l| l.starts_with("<path"))
            .map(|l| {
                let d = l
                    .split(" d=\"")
                    .nth(1)
                    .and_then(|r| r.split('"').next())
                    .unwrap();
                format!("{}{d}", if l.contains("fill=") { "F" } else { "" })
            })
            .collect();
        assert_eq!(elements.join(";"), CRAW_ICON.data());
        assert_eq!(
            include_str!("../../../final-forge/assets/craw.svg").replace("#E4472A", "currentColor"),
            svg
        );
    }

    #[test]
    fn craw_has_a_crawfish_glyph_of_its_own() {
        let name = glyph("craw");
        assert_eq!(name, "craw");
        assert!(ccl::icons::find(name).is_some_and(|i| std::ptr::eq(i, &CRAW_ICON)));
        assert!(
            CRAW_ICON
                .to_svg(24, ccl::types::Color::BLACK)
                .contains("<path")
        );
        // Every language has a glyph that resolves once the whole set is linked.
        ccl::icons::register_all();
        for id in [
            "rust",
            "go",
            "nim",
            "zig",
            "craw",
            "python",
            "javascript",
            "cpp",
            "ocaml",
        ] {
            assert!(ccl::icons::find(glyph(id)).is_some(), "{id}");
        }
    }

    #[test]
    fn a_single_language_project() {
        let d = layout(&[
            "Cargo.toml",
            "src/main.rs",
            "tests/test.py",
            "scripts/run.js",
        ]);
        // Loose .py and .js files do not make it Python or JavaScript.
        assert_eq!(project_languages(&d), ["rust"]);
        assert_eq!(primary_language(&d), Some("rust"));
        assert!(components(&d).is_empty());
        let n = layout(&["app.nimble", "src/app.nim"]);
        assert_eq!(project_languages(&n), ["nim"]);
        for (file, id) in [
            ("go.mod", "go"),
            ("build.zig", "zig"),
            ("craw.yaml", "craw"),
            ("pyproject.toml", "python"),
            ("package.json", "javascript"),
            ("CMakeLists.txt", "cpp"),
            ("nim.cfg", "nim"),
        ] {
            assert_eq!(project_languages(&layout(&[file])), [id], "{file}");
        }
    }

    #[test]
    fn a_polyglot_project_lists_each_language_once() {
        // Rust with a web front end and a Python package; target/ and node_modules/ are not components.
        let d = layout(&[
            "Cargo.toml",
            "web/package.json",
            "py/pyproject.toml",
            "py2/pyproject.toml",
            "node_modules/x/package.json",
            "target/Cargo.toml",
            ".hidden/go.mod",
            "docs/readme.md",
        ]);
        // (Components in the order of their folder names: py before web.)
        assert_eq!(project_languages(&d), ["rust", "python", "javascript"]);
        assert_eq!(primary_language(&d), Some("rust"));
        let c = components(&d);
        assert_eq!(
            c.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["py", "py2", "web"]
        );
        // Rust with a package.json beside it (a Node addon).
        assert_eq!(
            project_languages(&layout(&["Cargo.toml", "package.json"])),
            ["rust", "javascript"]
        );
        // No manifest of its own: the components decide.
        assert_eq!(
            project_languages(&layout(&["backend/go.mod", "ui/package.json"])),
            ["go", "javascript"]
        );
    }

    #[test]
    fn a_folder_with_no_manifest_has_no_language() {
        let d = layout(&["notes.txt", "src/a.rs", "x.py"]);
        assert!(project_languages(&d).is_empty());
        assert_eq!(primary_language(&d), None);
        assert!(project_languages(Path::new("/no/such/folder/at/all")).is_empty());
    }

    #[test]
    fn recent_projects_group_by_language_and_a_polyglot_one_is_in_each() {
        let rust = layout(&["Cargo.toml"]);
        let go = layout(&["go.mod"]);
        let poly = layout(&["Cargo.toml", "ui/package.json"]);
        let none = layout(&["readme.txt"]);
        let rust2 = layout(&["Cargo.toml"]);
        let recent = vec![
            go.clone(),
            poly.clone(),
            none.clone(),
            rust.clone(),
            rust2.clone(),
        ];
        let groups = group_recent(&recent, &|p| project_languages(p));
        let shape: Vec<(Option<&str>, usize)> =
            groups.iter().map(|g| (g.language, g.items.len())).collect();
        // Go has the newest project, so it is first; Rust has the polyglot one and two more; Other is last.
        assert_eq!(
            shape,
            [
                (Some("go"), 1),
                (Some("rust"), 3),
                (Some("javascript"), 1),
                (None, 1)
            ]
        );
        assert_eq!(
            groups[1].items,
            [poly.clone(), rust, rust2],
            "newest first inside"
        );
        assert_eq!(groups[2].items, [poly]);
        assert_eq!(groups[3].items, [none]);
        assert!(group_recent(&[], &|_| vec![]).is_empty());
    }

    #[test]
    fn names_and_glyphs() {
        assert_eq!(display_name("javascript"), "Web (JS/TS)");
        assert_eq!(display_name("cpp"), "C/C++");
    }
}
