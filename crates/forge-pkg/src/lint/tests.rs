use super::*;

fn cargo(text: &str) -> Vec<ManifestDiag> {
    lint(Flavor::Cargo, text, None)
}

/// (line, col, end_col, code) of each finding.
fn spots(d: &[ManifestDiag]) -> Vec<(usize, usize, usize, &'static str)> {
    d.iter()
        .map(|d| (d.line, d.col, d.end_col, d.code))
        .collect()
}

const VALID: &str = r#"[package]
name = "demo"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["rlib", "cdylib"]

[[bin]]
name = "demo"
path = "src/main.rs"

[dependencies]
serde = "1"
regex = { version = "1.5", features = ["unicode"], default-features = false }
local = { path = "../local" }

[target.'cfg(unix)'.dependencies]
libc = "0.2"

[profile.release]
lto = "thin"
opt-level = 3
panic = "abort"

[profile.dev.package."*"]
opt-level = 1
"#;

#[test]
fn a_valid_manifest_has_no_findings() {
    assert_eq!(cargo(VALID), vec![]);
}

#[test]
fn every_manifest_of_the_workspace_lints_clean() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = crates.join("../Cargo.toml");
    let members = std::fs::read_dir(&crates)
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path().join("Cargo.toml")))
        .filter(|p| p.is_file());
    let mut checked = 0;
    for path in std::iter::once(root).chain(members).filter(|p| p.is_file()) {
        let text = std::fs::read_to_string(&path).unwrap();
        let found = cargo(&text);
        assert!(found.is_empty(), "{}: {found:?}", path.display());
        checked += 1;
    }
    assert!(checked > 5, "only {checked} manifests found");
}

#[test]
fn syntax_error_is_placed_on_its_line() {
    let d = cargo("[package]\nname = \"demo\nversion = \"1\"\n");
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(
        (d[0].code, d[0].line, d[0].severity),
        ("manifest-syntax", 1, Severity::Error)
    );
    let d = cargo("[package]\nname = \"a\"\nname = \"b\"\n");
    assert_eq!(spots(&d), vec![(2, 0, 4, "manifest-syntax")], "{d:?}");
    let d = cargo("[package]\nname\n");
    assert_eq!(d[0].code, "manifest-syntax");
    assert_eq!(d[0].line, 1);
}

#[test]
fn unknown_table_suggests_the_nearest_name() {
    let d =
        cargo("[package]\nname = \"a\"\nversion = \"1.0.0\"\n\n[dependancies]\nserde = \"1\"\n");
    assert_eq!(spots(&d), vec![(4, 1, 13, "manifest-unknown-key")]);
    assert_eq!(d[0].severity, Severity::Warning);
    assert_eq!(d[0].fix.as_deref(), Some("dependencies"));
    assert!(
        d[0].message.contains("did you mean `dependencies`"),
        "{}",
        d[0].message
    );
}

#[test]
fn unknown_key_in_package_and_target_tables() {
    let d = cargo(
        "[package]\nname = \"a\"\nversion = \"1.0.0\"\nedtion = \"2021\"\n\n[[bin]]\nname = \"a\"\npth = \"x.rs\"\n",
    );
    assert_eq!(
        spots(&d),
        vec![
            (3, 0, 6, "manifest-unknown-key"),
            (7, 0, 3, "manifest-unknown-key")
        ]
    );
    assert_eq!(d[0].fix.as_deref(), Some("edition"));
    assert_eq!(d[1].fix.as_deref(), Some("path"));
}

#[test]
fn unknown_key_without_a_near_name_has_no_fix() {
    let d = cargo("[package]\nname = \"a\"\nversion = \"1.0.0\"\nzzzzzzzz = 1\n");
    assert_eq!(spots(&d), vec![(3, 0, 8, "manifest-unknown-key")]);
    assert_eq!(d[0].fix, None);
}

#[test]
fn crate_names_in_dependency_tables_are_not_unknown() {
    let d = cargo(
        "[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nanything-goes = \"1\"\n[dependencies.other]\nversion = \"2\"\n",
    );
    assert_eq!(d, vec![]);
}

#[test]
fn unknown_key_in_an_inline_dependency() {
    let d = cargo("[dependencies]\nserde = { version = \"1\", featurs = [\"derive\"] }\n");
    assert_eq!(spots(&d), vec![(1, 25, 32, "manifest-unknown-key")]);
    assert_eq!(d[0].fix.as_deref(), Some("features"));
}

#[test]
fn edition_must_be_a_known_one() {
    let d = cargo("[package]\nname = \"a\"\nversion = \"1.0.0\"\nedition = \"2022\"\n");
    assert_eq!(spots(&d), vec![(3, 10, 16, "manifest-edition")]);
    let d = cargo("[package]\nname = \"a\"\nversion = \"1.0.0\"\nedition = 2021\n");
    assert_eq!(spots(&d), vec![(3, 10, 14, "manifest-edition")]);
}

#[test]
fn package_version_must_be_semver() {
    let d = cargo("[package]\nname = \"a\"\nversion = \"1.0\"\n");
    assert_eq!(spots(&d), vec![(2, 10, 15, "manifest-version")]);
}

#[test]
fn dependency_requirement_must_parse() {
    let d = cargo("[dependencies]\nserde = \"^^1\"\nrand = { version = \">=x\" }\n");
    assert_eq!(
        spots(&d),
        vec![
            (1, 8, 13, "manifest-dep-version"),
            (2, 19, 24, "manifest-dep-version")
        ]
    );
}

#[test]
fn crate_type_must_be_a_known_one() {
    let d = cargo("[lib]\ncrate-type = [\"rlib\", \"dyn\"]\n");
    assert_eq!(spots(&d), vec![(1, 22, 27, "manifest-crate-type")]);
}

#[test]
fn profile_values_are_checked() {
    let d = cargo("[profile.release]\nopt-level = 4\nlto = \"max\"\npanic = \"exit\"\n");
    assert_eq!(
        spots(&d),
        vec![
            (1, 12, 13, "manifest-opt-level"),
            (2, 6, 11, "manifest-lto"),
            (3, 8, 14, "manifest-panic"),
        ]
    );
    assert_eq!(
        cargo("[profile.release]\nopt-level = \"s\"\nlto = false\ncodegen-units = 1\n"),
        vec![]
    );
}

#[test]
fn resolver_and_publish_are_checked() {
    let d = cargo(
        "[workspace]\nresolver = \"4\"\nmembers = []\n[package]\nname = \"a\"\nversion = \"1.0.0\"\npublish = \"no\"\n",
    );
    assert_eq!(
        spots(&d),
        vec![
            (1, 11, 14, "manifest-resolver"),
            (6, 10, 14, "manifest-type")
        ]
    );
}

#[test]
fn wrong_types_name_the_key() {
    let d = cargo(
        "[package]\nname = 5\nversion = \"1.0.0\"\nauthors = \"me\"\n[dependencies]\nx = 3\n",
    );
    assert_eq!(
        spots(&d),
        vec![
            (1, 7, 8, "manifest-type"),
            (3, 10, 14, "manifest-type"),
            (5, 4, 5, "manifest-type"),
        ]
    );
    assert!(
        d[0].message.contains("`name` must be a string"),
        "{}",
        d[0].message
    );
}

#[test]
fn workspace_inheritance_is_accepted() {
    let text =
        "[package]\nname = \"a\"\nversion.workspace = true\nedition = { workspace = true }\n";
    assert_eq!(cargo(text), vec![]);
}

#[test]
fn package_needs_a_name_and_warns_without_a_version() {
    let d = cargo("[package]\nversion = \"1.0.0\"\n");
    assert_eq!(spots(&d), vec![(0, 1, 8, "manifest-missing-name")]);
    assert_eq!(d[0].severity, Severity::Error);
    let d = cargo("\n[package]\nname = \"a\"\n");
    assert_eq!(spots(&d), vec![(1, 1, 8, "manifest-missing-version")]);
    assert_eq!(d[0].severity, Severity::Warning);
    assert_eq!(cargo("[package]\nname = \"a\"\npublish = false\n"), vec![]);
    assert_eq!(cargo("[workspace]\nmembers = [\"a\"]\n"), vec![]);
}

#[test]
fn path_and_git_together_warn() {
    let d = cargo("[dependencies]\nx = { path = \"../x\", git = \"https://example.com/x\" }\n");
    assert_eq!(spots(&d), vec![(1, 0, 1, "manifest-dep-source")]);
    assert_eq!(d[0].severity, Severity::Warning);
}

#[test]
fn craw_toml_reads_only_its_tables() {
    let text = "[project]\nname = \"app\"\nentry = \"main.craw\"\nauthor = \"me\"\n[dependencies]\nserde = \"1\"\n[bin]\n";
    let d = lint(Flavor::Craw, text, None);
    assert_eq!(
        spots(&d),
        vec![
            (3, 0, 6, "manifest-unknown-key"),
            (6, 1, 4, "manifest-unknown-key")
        ]
    );
    assert_eq!(d[0].severity, Severity::Warning);
    assert_eq!(
        lint(
            Flavor::Craw,
            "[project]\nname = \"a\"\n[package]\nworkspace = \"..\"\n[features]\nx = []\n",
            None
        ),
        vec![]
    );
}

#[test]
fn craw_entry_must_exist_when_the_folder_is_known() {
    let dir = std::env::temp_dir().join(format!("forge-pkg-lint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.craw"), "").unwrap();
    let text = "[project]\nname = \"a\"\nentry = \"gone.craw\"\n";
    let d = lint(Flavor::Craw, text, Some(&dir));
    assert_eq!(spots(&d), vec![(2, 8, 19, "craw-entry")]);
    assert_eq!(lint(Flavor::Craw, text, None), vec![]);
    assert_eq!(
        lint(
            Flavor::Craw,
            "[project]\nentry = \"main.craw\"\n",
            Some(&dir)
        ),
        vec![]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn columns_count_characters_not_bytes() {
    let d = cargo("[package]\nname = \"é\"\nversion = \"1.0.0\"\ndescriptoin = \"ü\"\n");
    assert_eq!(spots(&d), vec![(3, 0, 11, "manifest-unknown-key")]);
    let d = cargo("[package]\nname = \"é\"\nversion = \"x\"\n");
    assert_eq!(spots(&d), vec![(2, 10, 13, "manifest-version")]);
}

#[test]
fn flavor_is_found_by_file_name() {
    assert_eq!(Flavor::of(Path::new("p/Cargo.toml")), Some(Flavor::Cargo));
    assert_eq!(Flavor::of(Path::new("p/CRAW.toml")), Some(Flavor::Craw));
    assert_eq!(Flavor::of(Path::new("p/pyproject.toml")), None);
}
