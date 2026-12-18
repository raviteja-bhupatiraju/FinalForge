//! Missing crates: the quick fix "Add `reqwest` to craw.toml [dependencies]".
//!
//! A diagnostic that says a crate is not a dependency (Craw: "`reqwest` is not a dependency: add it
//! under [dependencies] in craw.toml"; rust-analyzer: "unresolved import `reqwest`") gets the fix on
//! Ctrl+. (Quick Fix, from the editor or the Problems pane) and the command "Packages: Add Missing
//! Crate to Manifest".  The latest release comes from the crates.io index (through the same fetch as
//! the Cargo.toml completion, so a failed or offline lookup changes nothing and says so in the status
//! bar only).  The manifest is the project's `craw.toml` for a Craw file (created when the project,
//! a scratch project for one, has none) or the nearest `Cargo.toml` for a Rust file; an open manifest
//! is edited as one undo step and saved, a closed one is written.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use super::crates::{CratesQuery, fetch_via, parse_versions};
use super::features::packages::{PackagesFeature, PkgSettings};
use super::lsp::Problem;
use super::*;
use crate::designer::workspace;
use crate::pkg::manifest::{self, AddSpec, ManifestKind};
use lsp_types as lt;

/// Names a diagnostic can mention that no manifest provides.
const BUILT_IN: [&str; 8] = [
    "std",
    "core",
    "alloc",
    "crate",
    "self",
    "super",
    "proc_macro",
    "test",
];

/// The crate a diagnostic message says is missing from the manifest, if it does.
pub fn missing_crate(message: &str) -> Option<String> {
    static CRAW: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"`([A-Za-z_][\w-]*)` is not a dependency").unwrap());
    static RUST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?:unresolved import|unlinked crate|undeclared crate or module|undeclared crate|can't find crate for) `([A-Za-z_]\w*)",
        )
        .unwrap()
    });
    let name = CRAW.captures(message).or_else(|| RUST.captures(message))?[1].to_string();
    (!BUILT_IN.contains(&name.as_str())).then_some(name)
}

/// The crate names to try on crates.io for an identifier (a Rust path writes `-` as `_`).
pub fn crate_names(name: &str) -> Vec<String> {
    let dashed = name.replace('_', "-");
    if dashed == name {
        vec![name.to_string()]
    } else {
        vec![name.to_string(), dashed]
    }
}

/// The `craw.toml` of a project that has none: its name from the folder.
pub fn new_craw_manifest(folder: &str) -> String {
    format!("[project]\nname = \"{folder}\"\n")
}

/// The manifest `old` with every `(crate, version)` under `[dependencies]`.
pub fn with_crates(old: &str, found: &[(String, String)]) -> Result<String, String> {
    found
        .iter()
        .try_fold(old.to_string(), |text, (name, version)| {
            manifest::add_dependency(
                ManifestKind::CargoToml,
                &text,
                &AddSpec {
                    name: name.clone(),
                    req: version.clone(),
                    section: "dependencies".into(),
                    ..Default::default()
                },
            )
        })
}

/// The manifest that gets the crates of a missing-crate diagnostic in `file`, and whether it has to
/// be created: a Craw file's `craw.toml` (the nearest above it, else the project folder's), a Rust
/// file's nearest `Cargo.toml`.
fn manifest_for(file: &Path, project_root: Option<&Path>) -> Option<PathBuf> {
    let dir = file.parent()?;
    let near = |name: &str| {
        dir.ancestors()
            .take_while(|d| project_root.is_none_or(|r| d.starts_with(r)))
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    };
    match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "craw" => near("craw.toml").or_else(|| {
            let root = project_root.filter(|r| dir.starts_with(r)).unwrap_or(dir);
            Some(root.join("craw.toml"))
        }),
        "rs" => near("Cargo.toml"),
        _ => None,
    }
}

impl Ide {
    /// The missing crates the file's diagnostics name (at `line`, or anywhere), in order, once each.
    pub fn missing_crates_in(&self, path: &Path, line: Option<usize>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let touches = |p: &Problem| {
            line.is_none_or(|l| match &p.lsp {
                Some(d) => (d.range.start.line as usize) <= l && (d.range.end.line as usize) >= l,
                None => p.pos.line == l,
            })
        };
        for name in self
            .problem_list()
            .iter()
            .filter(|p| workspace::same_path(&p.path, path) && touches(p))
            .filter_map(|p| missing_crate(&p.message))
        {
            if !out.contains(&name) {
                out.push(name);
            }
        }
        out
    }

    /// Ctrl+. on a line with a missing-crate diagnostic: add the crate; `false` when there is none.
    pub fn crate_dep_quick_fix(&mut self, app: &mut App) -> bool {
        let Some(i) = self.active_doc(app) else {
            return false;
        };
        let (path, line) = (
            self.docs[i].path.clone(),
            app[self.docs[i].editor].caret().line,
        );
        let names = self.missing_crates_in(&path, Some(line));
        self.add_crates(app, path, names)
    }

    /// The Problems pane's quick fix of one problem.
    pub fn crate_dep_quick_fix_problem(&mut self, app: &mut App, p: &Problem) -> bool {
        let names: Vec<String> = missing_crate(&p.message).into_iter().collect();
        self.add_crates(app, p.path.clone(), names)
    }

    /// The command: the crate at the caret's line, else every missing crate of the file.
    pub fn add_missing_crates_command(&mut self, app: &mut App) {
        let Some(i) = self.active_doc(app) else {
            self.set_status(app, "Add Missing Crate works in a code tab.");
            return;
        };
        let (path, line) = (
            self.docs[i].path.clone(),
            app[self.docs[i].editor].caret().line,
        );
        let mut names = self.missing_crates_in(&path, Some(line));
        if names.is_empty() {
            names = self.missing_crates_in(&path, None);
        }
        if !self.add_crates(app, path, names) {
            self.set_status(app, "No missing crate is reported in this file.");
        }
    }

    /// Looks the crates up on a worker thread and adds them to the file's manifest; `false` when
    /// there is nothing to add.
    fn add_crates(&mut self, app: &mut App, file: PathBuf, names: Vec<String>) -> bool {
        if names.is_empty() {
            return false;
        }
        if manifest_for(&file, self.project_root.as_deref()).is_none() {
            self.set_status(app, "There is no manifest for this file.");
            return true;
        }
        let fetch =
            self.crates.fetch.clone().unwrap_or_else(|| {
                fetch_via(PkgSettings::from(&self.settings.features).http(false))
            });
        let (sender, me) = (app.sender(), self.me());
        self.set_status(
            app,
            format!("Looking up {} on crates.io...", names.join(", ")),
        );
        std::thread::spawn(move || {
            let found: Vec<(String, Option<String>)> = names
                .into_iter()
                .map(|n| {
                    let latest = crate_names(&n).into_iter().find_map(|c| {
                        let versions = parse_versions(&fetch(&CratesQuery::Versions(c.clone()))?);
                        Some((c, versions.into_iter().next()?))
                    });
                    match latest {
                        Some((c, v)) => (c, Some(v)),
                        None => (n, None),
                    }
                })
                .collect();
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.crates_found(app, &file, found));
            });
        });
        true
    }

    /// The lookups are in: the crates found go into the manifest, the others are named in the status bar.
    fn crates_found(&mut self, app: &mut App, file: &Path, found: Vec<(String, Option<String>)>) {
        let missing: Vec<&str> = found
            .iter()
            .filter(|(_, v)| v.is_none())
            .map(|(n, _)| n.as_str())
            .collect();
        let add: Vec<(String, String)> = found
            .iter()
            .filter_map(|(n, v)| Some((n.clone(), v.clone()?)))
            .collect();
        let said = if missing.is_empty() {
            String::new()
        } else {
            format!(
                " crates.io has no answer for {} (offline, or no such crate).",
                missing.join(", ")
            )
        };
        if add.is_empty() {
            self.set_status(app, format!("Nothing added.{said}"));
            return;
        }
        let Some(target) = manifest_for(file, self.project_root.as_deref()) else {
            return;
        };
        match self.write_crates(app, &target, &add) {
            Ok(()) => {
                let list = add
                    .iter()
                    .map(|(n, v)| format!("{n} {v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let name = target.file_name().map(|n| n.to_string_lossy().into_owned());
                self.set_status(
                    app,
                    format!(
                        "Added {list} to [dependencies] of {}.{said}",
                        name.unwrap_or_default()
                    ),
                );
            }
            Err(e) => self.set_status(app, format!("Could not edit {}: {e}", target.display())),
        }
    }

    /// `add` into `target`: the open editor (one undo step, then saved), else the file (created
    /// when the project has none).
    fn write_crates(
        &mut self,
        app: &mut App,
        target: &Path,
        add: &[(String, String)],
    ) -> Result<(), String> {
        if let Some(i) = self.doc_index(target) {
            let old = app[self.docs[i].editor].text();
            let new = with_crates(&old, add)?;
            PackagesFeature::apply_text(self, app, target, &old, &new);
            self.save_doc(app, i);
            return Ok(());
        }
        let existed = target.is_file();
        let old = if existed {
            std::fs::read_to_string(target).map_err(|e| e.to_string())?
        } else {
            let folder = target
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "project".into());
            new_craw_manifest(&folder)
        };
        let new = with_crates(&old, add)?;
        ccl::fsutil::write_atomic(target, new).map_err(|e| e.to_string())?;
        let kind = if existed {
            lt::FileChangeType::CHANGED
        } else {
            lt::FileChangeType::CREATED
        };
        self.lsp_files_changed(&[(target.to_path_buf(), kind)]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_diagnostics_that_name_a_missing_crate() {
        let craw = "cannot find module `reqwest` (looked for `reqwest.craw`) (`reqwest` is not a dependency: add it under [dependencies] in craw.toml; for a Rust item, write `use crate_name::item`)";
        assert_eq!(missing_crate(craw).as_deref(), Some("reqwest"));
        assert_eq!(
            missing_crate("unresolved import `serde_json`").as_deref(),
            Some("serde_json")
        );
        assert_eq!(
            missing_crate("unresolved import `rand::Rng`").as_deref(),
            Some("rand")
        );
        assert_eq!(
            missing_crate("use of unresolved module or unlinked crate `regex`").as_deref(),
            Some("regex")
        );
        assert_eq!(missing_crate("unresolved import `std`"), None);
        assert_eq!(missing_crate("unresolved import `crate::util`"), None);
        assert_eq!(missing_crate("cannot find module `.nope`"), None);
    }

    #[test]
    fn identifiers_try_the_dashed_crate_name_too() {
        assert_eq!(crate_names("serde"), ["serde"]);
        assert_eq!(crate_names("serde_json"), ["serde_json", "serde-json"]);
    }

    #[test]
    fn crates_land_under_dependencies_of_the_manifest() {
        let found = vec![("reqwest".to_string(), "0.12.9".to_string())];
        let new = with_crates(&new_craw_manifest("project1"), &found).unwrap();
        assert_eq!(
            new,
            "[project]\nname = \"project1\"\n\n[dependencies]\nreqwest = \"0.12.9\"\n"
        );
        let again = with_crates(&new, &[("itoa".into(), "1.0.15".into())]).unwrap();
        assert!(
            again.contains("reqwest = \"0.12.9\"\nitoa = \"1.0.15\""),
            "{again}"
        );
    }

    #[test]
    fn the_manifest_follows_the_file() {
        let dir = std::env::temp_dir().join(format!("ff-crate-deps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let main = dir.join("src/main.craw");
        assert_eq!(manifest_for(&main, Some(&dir)), Some(dir.join("craw.toml")));
        std::fs::write(dir.join("src/craw.toml"), "").unwrap();
        assert_eq!(
            manifest_for(&main, Some(&dir)),
            Some(dir.join("src/craw.toml"))
        );
        assert_eq!(manifest_for(&dir.join("src/lib.rs"), Some(&dir)), None);
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        assert_eq!(
            manifest_for(&dir.join("src/lib.rs"), Some(&dir)),
            Some(dir.join("Cargo.toml"))
        );
        assert_eq!(manifest_for(&dir.join("notes.txt"), Some(&dir)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
