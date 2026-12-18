//! Languages are found by file and by project, across every language (moved from the core's unit tests).

use std::path::{Path, PathBuf};

use ccl::extra::codeedit::TokenKind;
use final_forge::lang;

#[test]
fn languages_are_found_by_file_and_project() {
    final_forge::register_languages();
    assert_eq!(
        lang::for_path(Path::new("src/main.rs")).map(|l| l.id()),
        Some("rust")
    );
    assert_eq!(
        lang::for_path(Path::new("hello.NIM")).map(|l| l.id()),
        Some("nim")
    );
    assert_eq!(
        lang::for_path(Path::new("build.zig")).map(|l| l.id()),
        Some("zig")
    );
    assert_eq!(
        lang::for_path(Path::new("x.py")).map(|l| l.id()),
        Some("python")
    );
    assert_eq!(
        lang::for_path(Path::new("m.craw")).map(|l| l.id()),
        Some("craw")
    );
    assert!(lang::for_path(Path::new("Cargo.toml")).is_none());
    let ids: Vec<&str> = lang::all().iter().map(|l| l.id()).collect();
    let mut unique = ids.clone();
    unique.dedup();
    assert_eq!(ids, unique);
    assert!(
        lang::all()
            .iter()
            .all(|l| lang::by_id(l.id()).is_some_and(|b| b.name() == l.name()))
    );

    let dir = std::env::temp_dir().join(format!("rs-lang-projects-{}", std::process::id()));
    for (sub, marker, lang) in [
        ("r", "Cargo.toml", "rust"),
        ("n", "hello.nimble", "nim"),
        ("z", "build.zig", "zig"),
    ] {
        let d = dir.join(sub);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join(marker), "").unwrap();
        assert_eq!(lang::of_project(&d).map(|l| l.id()), Some(lang));
        let (found, l) = lang::find_project(&d.join("src").join("unit1.rfm")).unwrap();
        assert_eq!((found, l.id()), (d.clone(), lang));
    }
    assert!(lang::of_project(&dir).is_none());
    // Each language's forms have their units.
    assert_eq!(
        lang::form_units_for(&dir.join("n").join("src").join("unit1.rfm"))
            .unit_path(Path::new("unit1.rfm")),
        PathBuf::from("unit1.nim")
    );
    assert_eq!(
        lang::form_units_for(&dir.join("z").join("src").join("unit1.rfm"))
            .unit_path(Path::new("unit1.rfm")),
        PathBuf::from("unit1.zig")
    );
    assert_eq!(
        lang::form_units_for(&dir.join("r").join("src").join("unit1.rfm"))
            .unit_path(Path::new("unit1.rfm")),
        PathBuf::from("unit1.rs")
    );
    // A form outside a project is Rust's.
    assert_eq!(
        lang::form_units_for(&dir.join("unit1.rfm")).unit_path(Path::new("unit1.rfm")),
        PathBuf::from("unit1.rs")
    );
    assert_eq!(
        lang::units_for_new_project(&dir, Some("zig")).unit_path(Path::new("a.rfm")),
        PathBuf::from("a.zig")
    );
    // Rust, Nim, Zig, C++ (read-only units: handlers are written by hand) and Craw (its `.crawform` designer), and Go (once it is one of `lang::all()`: cgo over the C ABI like Nim and Zig).
    let form_ids: Vec<&str> = lang::form_languages().iter().map(|l| l.id()).collect();
    assert_eq!(
        form_ids,
        if lang::all().iter().any(|l| l.id() == "go") {
            vec![
                "craw", "rust", "nim", "zig", "go", "cpp", "haskell", "ocaml",
            ]
        } else {
            vec!["craw", "rust", "nim", "zig", "cpp", "haskell", "ocaml"]
        }
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Every language that debugs says which adapters it can use (the split-out languages are checked here: the core only sees its own).
#[test]
fn every_language_that_debugs_names_its_adapters() {
    final_forge::register_languages();
    for id in ["rust", "nim", "zig", "craw", "go", "python"] {
        let d = final_forge::lang::by_id(id)
            .and_then(|l| l.debug())
            .unwrap_or_else(|| panic!("{id} debugs"));
        assert!(!d.adapters().is_empty(), "{id}");
    }
}

// Dune, opam and cabal files are claimed by their languages and get lexers of their own; every such file of the samples lexes.
#[test]
fn build_files_resolve_to_their_language_and_a_highlighter() {
    final_forge::register_languages();
    for n in [
        "dune",
        "dune-project",
        "dune-workspace",
        "dune-workspace.ci",
        "dune.inc",
        "foo.opam",
        "foo.opam.locked",
    ] {
        let p = Path::new("proj").join(n);
        assert_eq!(lang::for_path(&p).map(|l| l.id()), Some("ocaml"), "{n}");
        assert!(lang::custom_highlighter(&p).is_some(), "{n}");
    }
    for n in [
        "foo.cabal",
        "cabal.project",
        "cabal.project.local",
        "cabal.project.freeze",
    ] {
        let p = Path::new("proj").join(n);
        assert_eq!(lang::for_path(&p).map(|l| l.id()), Some("haskell"), "{n}");
        assert!(lang::custom_highlighter(&p).is_some(), "{n}");
        assert_eq!(
            lang::code_language(&p),
            ccl::extra::CodeLanguage::None,
            "{n}"
        );
    }
    assert!(lang::custom_highlighter(Path::new("a.ml")).is_none());
    assert!(lang::custom_highlighter(Path::new("A.hs")).is_none());
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if !matches!(
                p.file_name().and_then(|n| n.to_str()),
                Some("_build" | "dist-newstyle" | "target")
            ) {
                collect(&p, out);
            }
        } else if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            matches!(
                n,
                "dune" | "dune-project" | "dune-workspace" | "dune.inc" | "cabal.project"
            ) || n.ends_with(".opam")
                || n.ends_with(".cabal")
        }) {
            out.push(p);
        }
    }
}

#[test]
fn every_sample_build_file_lexes() {
    final_forge::register_languages();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("samples");
    let mut files = Vec::new();
    collect(&root.join("ocaml"), &mut files);
    collect(&root.join("haskell"), &mut files);
    assert!(files.len() > 20, "found {} build files", files.len());
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let h = lang::custom_highlighter(&f)
            .unwrap_or_else(|| panic!("no highlighter for {}", f.display()));
        let mut state = 0;
        let mut tokens = 0;
        for (n, line) in text.lines().enumerate() {
            let (toks, next) = h.highlight_line(line, state);
            state = next;
            let len = line.chars().count();
            let mut last = 0;
            for t in &toks {
                assert!(
                    t.start >= last && t.start < t.end && t.end <= len,
                    "{}:{}: bad token {t:?}",
                    f.display(),
                    n + 1
                );
                assert!(
                    t.kind != TokenKind::Text,
                    "{}:{}: unknown token {t:?}",
                    f.display(),
                    n + 1
                );
                last = t.end;
            }
            tokens += toks.len();
        }
        assert!(
            tokens > 0 || text.trim().is_empty(),
            "{} has no tokens",
            f.display()
        );
        // (A cabal file may end inside a package list: its state is not a string or comment.)
        let cabal = f.extension().is_some_and(|e| e == "cabal")
            || f.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("cabal.project"));
        assert!(
            cabal || state == 0,
            "{} ends inside a string or comment",
            f.display()
        );
    }
}
