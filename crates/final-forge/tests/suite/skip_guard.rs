//! A test that cannot run says so: it is `#[ignore = "external: <what>"]`, never a test that prints "skipped"
//! and returns (which counts as a pass).  This scans every Rust source in the workspace for that pattern.

use std::fs;
use std::path::{Path, PathBuf};

const WORDS: [&str; 5] = [
    "skipped",
    "skipping",
    "not found",
    "not installed",
    "not available",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !(name.starts_with("target")
                || name.starts_with('.')
                || name == "templates"
                || name == "assets")
            {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

fn prints_a_skip(line: &str) -> bool {
    let l = line.to_lowercase();
    (l.contains("eprintln!") || l.contains("println!")) && WORDS.iter().any(|w| l.contains(w))
}

/// 1-based line numbers of the `return;` that follows a printed skip notice inside a `#[test]` that is not ignored.
/// Files that may skip in the open: the skip depends on how the build was configured, or the file is a template that
/// ships into users' projects (checked against its sample byte for byte).
const ALLOWED: [&str; 2] = [
    "crates/final-forge/tests/suite/ide_db_explorer.rs",
    "crates/forge-kit/src/lang/polyglot/rust_lua_module/tests/lua.rs",
];

fn skip_sites(src: &str) -> Vec<usize> {
    let lines: Vec<&str> = src.lines().collect();
    let mut hits = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() != "#[test]" {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut ignored = false;
        while j + 1 < lines.len() && !lines[j].contains("fn ") {
            ignored |= lines[j].contains("#[ignore");
            j += 1;
        }
        let (mut depth, mut started, mut k) = (0i32, false, j);
        while k < lines.len() {
            for c in lines[k].chars() {
                match c {
                    '{' => {
                        depth += 1;
                        started = true;
                    }
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            if !ignored
                && prints_a_skip(lines[k])
                && let Some(r) =
                    (k..(k + 3).min(lines.len())).find(|&r| lines[r].trim() == "return;")
            {
                hits.push(r + 1);
            }
            if started && depth <= 0 {
                break;
            }
            k += 1;
        }
        i = k.max(i) + 1;
    }
    hits
}

#[test]
fn the_scan_sees_a_printed_skip_followed_by_a_return() {
    let src = "#[test]\nfn a() {\n    if !tool() {\n        eprintln!(\"no tool: skipped\");\n        return;\n    }\n}\n\n#[test]\n#[ignore = \"external: tool\"]\nfn b() {\n    eprintln!(\"skipped\");\n    return;\n}\n\n#[test]\nfn c() {\n    assert!(true);\n}\n";
    assert_eq!(skip_sites(src), vec![5]);
}

#[test]
fn no_test_returns_early_when_a_tool_is_missing() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["crates", "packages", "bindings", "scripts"] {
        rust_files(&root.join(dir), &mut files);
    }
    let mut sites = Vec::new();
    for f in &files {
        let Ok(src) = fs::read_to_string(f) else {
            continue;
        };
        let shown = f.strip_prefix(&root).unwrap_or(f).display().to_string();
        if ALLOWED.contains(&shown.as_str()) {
            continue;
        }
        sites.extend(skip_sites(&src).into_iter().map(|n| format!("{shown}:{n}")));
    }
    sites.sort();
    assert!(
        sites.is_empty(),
        "these tests print a skip notice and return, which counts as a pass; mark them #[ignore = \"external: <what>\"] instead:\n{}",
        sites.join("\n")
    );
}
