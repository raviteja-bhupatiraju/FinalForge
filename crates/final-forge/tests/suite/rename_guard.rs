//! The rename guards: the old product name stays out of the sources, guides and installer files
//! (except where `scripts/rename/allow.txt` says it belongs), and what must not change did not.

use std::path::{Path, PathBuf};

/// The repository root (this crate is `crates/final-forge`).
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

fn allowed_prefixes(root: &Path) -> Vec<String> {
    std::fs::read_to_string(root.join("scripts/rename/allow.txt"))
        .expect("scripts/rename/allow.txt")
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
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
                ".git" | "dist" | "out" | "stage" | "node_modules" | "__pycache__"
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

/// Files whose "Rust Studio" is split over two lines and still waits for the documentation pass (REL-08; the work
/// order keeps `docs/` and the READMEs out of the code fixes).  Delete an entry when its file is fixed: the guard
/// then covers it too.  Nothing outside documentation belongs here.
const WRAPPED_NAME_AWAITS_DOC_PASS: &[&str] = &[
    "README.md",
    "samples/polyglot/nim-app/README.md",
    "samples/polyglot/zig-app/README.md",
    "docs/src/guides/ai-assistant.markdown",
    "docs/src/guides/building-running.markdown",
    "docs/src/guides/cpp.markdown",
    "docs/src/guides/debugging.markdown",
    "docs/src/guides/getting-started.markdown",
    "docs/src/guides/go.markdown",
    "docs/src/guides/haskell.markdown",
    "docs/src/guides/linux.markdown",
    "docs/src/guides/nim-zig.markdown",
    "docs/src/guides/polyglot.markdown",
    "docs/src/guides/python.markdown",
    "docs/src/guides/workspaces.markdown",
    "docs/src/ccl/guides/data-access.markdown",
    "docs/src/ccl/guides/net.markdown",
];

/// The old name where a line wrap splits it ("Rust" at the end of a line, "Studio" at the start of the next, after
/// the comment leader, REL-08).  The fragment is the end of the first line and the start of the second.
fn wrapped_name_hits(text: &str) -> Vec<String> {
    const LEADERS: [&str; 9] = ["//!", "///", "//", "##", "#", "--", "*", "(*", "rem"];
    let strip = |l: &str| {
        let l = l.trim();
        for p in LEADERS {
            if let Some(rest) = l.strip_prefix(p) {
                return rest.trim().to_string();
            }
        }
        l.to_string()
    };
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.contains("legacy-name-ok"))
        .collect();
    let mut hits = Vec::new();
    for pair in lines.windows(2) {
        let (a, b) = (strip(pair[0]), strip(pair[1]));
        let (la, lb) = (a.to_lowercase(), b.to_lowercase());
        let Some(before) = la.strip_suffix("rust") else {
            continue;
        };
        // "trust" and "frust..." are other words.
        if before
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
            || !lb.starts_with("studio")
        {
            continue;
        }
        let tail: String = a
            .chars()
            .rev()
            .take(30)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        hits.push(format!(
            "{tail} / {}",
            b.chars().take(30).collect::<String>()
        ));
    }
    hits
}

/// The old names, minus the places that must keep them: the repository folder, the dn1 working folder
/// and the old installers' file names; including a name split over two lines.
fn old_name_hits(text: &str) -> Vec<String> {
    let mut hits = single_line_hits(text);
    hits.extend(wrapped_name_hits(text));
    hits
}

fn single_line_hits(text: &str) -> Vec<String> {
    let mut t = text.to_string();
    // io.github.ruststudio: the reverse-DNS id follows the GitHub organization, which is the user's open decision (R9).
    // The names stored in users' projects keep their spelling until a read-old-write-new path renames them:
    // the .rust-studio folder, the `rust-studio:` region markers (and the AppId seed), rust-studio-installer.toml
    // and the installer settings table.
    for keep in [
        ".rust-studio",
        "rust-studio:",
        "rust-studio-installer",
        "\"rust-studio\", \"installer\"",
    ] {
        t = t.replace(keep, "");
    }
    for keep in [
        "RustStudio-winbuild",
        "RustStudio-Setup-0.1.0",
        "io.github.ruststudio",
    ] {
        t = t.replace(keep, "");
    }
    let mut hits = Vec::new();
    for line in t.lines().filter(|l| !l.contains("legacy-name-ok")) {
        let l = line
            .to_lowercase()
            .replace("code\\ruststudio", "")
            .replace("code\\\\ruststudio", "")
            .replace("code/ruststudio", "");
        if [
            "rust studio",
            "ruststudio",
            "rust-studio",
            "rust_studio",
            "studio-core",
            "studio-shell",
            "studio_core",
            "studio_shell",
        ]
        .iter()
        .any(|n| l.contains(n))
        {
            hits.push(line.trim().chars().take(100).collect());
        }
    }
    hits
}

#[test]
fn the_old_product_name_is_only_where_allowed() {
    let root = root();
    let allow = allowed_prefixes(&root);
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut bad = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if allow.iter().any(|a| rel.starts_with(a.as_str())) {
            continue;
        }
        let name = rel.replace("io.github.ruststudio", "");
        if name.contains("ruststudio")
            || name.contains("rust-studio")
            || name.contains("RustStudio")
            || name.contains("rust_studio")
        {
            bad.push(format!("{rel}: the file name"));
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let pending = WRAPPED_NAME_AWAITS_DOC_PASS.contains(&rel.as_str());
        let hits = if pending {
            single_line_hits(&text)
        } else {
            old_name_hits(&text)
        };
        for h in hits.into_iter().take(3) {
            bad.push(format!("{rel}: {h}"));
        }
    }
    assert!(
        bad.is_empty(),
        "the old name outside scripts/rename/allow.txt ({} hits):\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn the_installer_keeps_its_app_id_and_installs_without_spaces() {
    let root = root();
    let iss = std::fs::read_to_string(root.join("installer/FinalForge.iss"))
        .expect("installer/FinalForge.iss");
    assert!(
        iss.contains("AppId={{9DC3B7D1-134F-4C89-8729-BDF697E719CF}"),
        "the AppId must not change: a new one stops upgrades in place"
    );
    assert!(
        iss.contains("DefaultDirName={autopf}\\FinalForge"),
        "the install folder is FinalForge, no spaces"
    );
    assert!(
        iss.contains("OutputBaseFilename=FinalForge-Setup-"),
        "the installer is named FinalForge-Setup-<version>"
    );
    // REL-20: a folder the user chose is kept on upgrade (the default UsePreviousAppDir); the move from the old
    // product's folder is made in InitializeWizard.
    assert!(
        !iss.contains("UsePreviousAppDir=no") && iss.contains("procedure InitializeWizard"),
        "the upgrade keeps a chosen folder and moves the old product's folder to FinalForge once"
    );
}

#[test]
fn old_environment_variables_map_to_new_ones() {
    use forge_core::brand::{ENV_PREFIX, legacy_env_to_new};
    assert_eq!(
        legacy_env_to_new("RUST_STUDIO_THEME").as_deref(),
        Some("FINAL_FORGE_THEME")
    );
    assert_eq!(
        legacy_env_to_new("FINAL_FORGE_THEME"),
        None,
        "a new name is not remapped"
    );
    assert_eq!(legacy_env_to_new("PATH"), None);
    assert!(ENV_PREFIX.ends_with('_'));
}

#[test]
fn old_name_hits_sees_a_wrapped_name() {
    assert!(!old_name_hits("// run from Rust\n// Studio now").is_empty());
    assert!(!old_name_hits("%APPDATA%\\Rust\nStudio\\settings.txt").is_empty());
    // Other words ending in "rust" are not the name, and a plain sentence is not either.
    assert!(old_name_hits("// we trust\n// studio work").is_empty());
    assert!(old_name_hits("// Final\n// Forge").is_empty());
}

#[test]
fn only_documentation_may_wait_for_the_doc_pass() {
    let root = root();
    for f in WRAPPED_NAME_AWAITS_DOC_PASS {
        assert!(
            f.starts_with("docs/") || f.ends_with("README.md"),
            "{f}: only documentation may wait for the doc pass"
        );
        assert!(
            root.join(f).is_file(),
            "{f} is listed but does not exist: remove it from the list"
        );
    }
}
