//! Lists the language tours' files (`assets/tutorials/<lang>/...`) for
//! `include_str!` (`lang::tours`), so a new lesson needs no code change.

use std::path::{Path, PathBuf};

fn main() {
    tutorials();
}

/// What a build of a tour leaves in its folder (never part of a tour).
const SKIPPED: &[&str] = &[
    "target",
    "zig-out",
    ".zig-cache",
    "zig-cache",
    "nimcache",
    "Cargo.lock",
    ".rust-studio",
    ".craw",
];
/// The same at a tour's root only (Nim's programs; Rust lessons are in `lessons/`, not a bin folder).
const SKIPPED_AT_ROOT: &[&str] = &["bin"];

fn walk(dir: &Path, out: &mut Vec<PathBuf>, root: bool) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if SKIPPED.contains(&name.as_str())
            || (root && SKIPPED_AT_ROOT.contains(&name.as_str()))
            || name.ends_with(".exe")
            || name.ends_with(".pdb")
        {
            continue;
        }
        if p.is_dir() {
            // A folder's own date changes when a file is added or removed.
            println!("cargo:rerun-if-changed={}", p.display());
            walk(&p, out, false);
        } else {
            out.push(p);
        }
    }
}

/// `$OUT_DIR/tutorials.rs`: `TOUR_FILES`, `(language, path in the tour,
/// text)` for every file of every tour.
fn tutorials() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest
        .join("..")
        .join("final-forge")
        .join("assets")
        .join("tutorials");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut code = String::from(
        "/// Every file of every language tour: (language, path, text).\npub static TOUR_FILES: &[(&str, &str, &str)] = &[\n",
    );
    let mut langs: Vec<PathBuf> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    langs.sort();
    for lang_dir in langs {
        let lang = lang_dir.file_name().unwrap().to_string_lossy().into_owned();
        println!("cargo:rerun-if-changed={}", lang_dir.display());
        let mut files = Vec::new();
        walk(&lang_dir, &mut files, true);
        for f in files {
            let rel = f
                .strip_prefix(&lang_dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            println!("cargo:rerun-if-changed={}", f.display());
            code.push_str(&format!(
                "    ({lang:?}, {rel:?}, include_str!({:?})),\n",
                f.to_string_lossy()
            ));
        }
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("tutorials.rs");
    if std::fs::read_to_string(&out).ok().as_deref() != Some(code.as_str()) {
        std::fs::write(out, code).unwrap();
    }
}
