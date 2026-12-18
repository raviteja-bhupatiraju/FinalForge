//! The guard of the RCL to CCL rename: the library's old name stays out of the sources, guides, bindings and
//! installer files, except where `scripts/rename/ccl-allow.txt` says it belongs (with the reason).  The word rules
//! are the project upgrade's (`forge_core::ccl_upgrade`), so "circle" and "superclass" are not hits.

use forge_core::ccl_upgrade::is_old_name_at;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

/// (path prefixes, (file, literal) pairs, literals kept everywhere)
type Allow = (Vec<String>, Vec<(String, String)>, Vec<String>);

fn allow(root: &Path) -> Allow {
    let text = std::fs::read_to_string(root.join("scripts/rename/ccl-allow.txt"))
        .expect("scripts/rename/ccl-allow.txt");
    let mut a: Allow = Default::default();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let line = line.split(" #").next().unwrap_or("").trim();
        if line.is_empty() {
        } else if let Some(t) = line.strip_prefix("token=") {
            a.2.push(t.to_string());
        } else if let Some((f, lit)) = line.split_once(" :: ") {
            a.1.push((f.trim().to_string(), lit.trim().to_string()));
        } else {
            a.0.push(line.to_string());
        }
    }
    a
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | "dist" | "out" | "stage" | "node_modules" | "__pycache__" | ".ruff_cache"
            ) || name.starts_with("target")
            {
                continue;
            }
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn old_name_hits(text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for line in text.lines() {
        let b = line.as_bytes();
        let named = line.contains("Rust Component Library")
            || (0..b.len().saturating_sub(2))
                .any(|i| b[i..i + 3].eq_ignore_ascii_case(b"rcl") && is_old_name_at(line, i));
        if named {
            hits.push(line.trim().chars().take(100).collect());
        }
    }
    hits
}

#[test]
fn the_old_library_name_is_only_where_allowed() {
    let root = root();
    let (prefixes, literals, tokens) = allow(&root);
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut bad = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if prefixes.iter().any(|p| rel.starts_with(p.as_str())) {
            continue;
        }
        if !old_name_hits(&rel).is_empty() {
            bad.push(format!("{rel}: the file name"));
        }
        let Ok(mut text) = std::fs::read_to_string(&f) else {
            continue;
        };
        // Longest first: a literal can contain a shorter one.
        let mut kept: Vec<&String> = literals
            .iter()
            .filter(|(lf, _)| *lf == rel)
            .map(|(_, l)| l)
            .chain(&tokens)
            .collect();
        kept.sort_by_key(|k| std::cmp::Reverse(k.len()));
        for k in kept {
            text = text.replace(k.as_str(), "");
        }
        for h in old_name_hits(&text).into_iter().take(3) {
            bad.push(format!("{rel}: {h}"));
        }
    }
    assert!(
        bad.is_empty(),
        "the old name outside scripts/rename/ccl-allow.txt ({} hits):\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn every_exception_is_there_and_has_a_reason() {
    let root = root();
    let text = std::fs::read_to_string(root.join("scripts/rename/ccl-allow.txt")).unwrap();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let (entry, reason) = line.split_once(" #").unwrap_or((line, ""));
        assert!(!reason.trim().is_empty(), "{line}: no reason");
        let entry = entry.trim();
        if entry.starts_with("token=") {
            continue;
        }
        let path = entry.split(" :: ").next().unwrap().trim();
        assert!(
            root.join(path).exists(),
            "{path} is listed but does not exist: remove it from the list"
        );
    }
}

#[test]
fn the_guard_sees_the_old_name_and_not_other_words() {
    assert!(!old_name_hits("use rcl::prelude::*;").is_empty());
    assert!(!old_name_hits("cc -lrcl -o app").is_empty());
    assert!(!old_name_hits("RCL_PATH=C:/x").is_empty());
    assert!(!old_name_hits("the Rust Component Library").is_empty());
    assert!(
        old_name_hits("a circle, a superclass, srcline, ErrorClick, rclick, CIRCLE").is_empty()
    );
}

#[test]
fn the_installer_removes_only_what_v0_1_0_installed_under_the_old_name() {
    let iss = std::fs::read_to_string(root().join("installer/FinalForge.iss")).unwrap();
    let section = iss
        .split("[InstallDelete]")
        .nth(1)
        .and_then(|s| s.split("\n[").next())
        .expect("an [InstallDelete] section");
    let old: Vec<&str> = section
        .lines()
        .filter(|l| l.starts_with("Type:") && l.to_lowercase().contains("rcl"))
        .collect();
    assert_eq!(
        old,
        [
            r#"Type: filesandordirs; Name: "{app}\rcl""#,
            r#"Type: filesandordirs; Name: "{app}\rcl-runtime""#,
            r#"Type: files; Name: "{app}\rcl_data.dll""#,
            r#"Type: files; Name: "{app}\rcl_design_rcl_net.dll""#,
            r#"Type: files; Name: "{app}\rcl_design_rcl_charts.dll""#,
            r#"Type: files; Name: "{app}\craw\rcl.dll""#,
        ]
    );
    assert!(
        iss.contains("AppId={{9DC3B7D1-134F-4C89-8729-BDF697E719CF}"),
        "the AppId must not change: a new one stops upgrades in place"
    );
}
