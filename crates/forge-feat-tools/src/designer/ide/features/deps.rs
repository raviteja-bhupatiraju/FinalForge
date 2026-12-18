//! Project > Manage Dependencies (Shift+Alt+D): the project's
//! dependencies with Installed, Browse and Updates pages, like NuGet's
//! package manager.  Rust: `Cargo.toml` edited in place, crates.io's
//! search (with downloads), versions and features from its index,
//! `cargo update`.  Nim: the `.nimble` file's `requires`, Nimble's
//! package list searched, versions from the packages' git tags.  Zig:
//! `build.zig.zon` (`zig fetch --save <url>`, pinned hashes shown,
//! versions from the repositories' git tags).  A status bar item counts
//! the dependencies with newer versions (checked in the background when
//! the project opens and when its manifest is saved; offline it stays
//! quiet).

mod dialog;

use std::path::{Path, PathBuf};

use super::*;
use crate::workflow::deps::{self, Dependency, Update};

pub const MANAGE: &str = "Deps.Manage";
pub const CHECK: &str = "Deps.CheckUpdates";
pub const UPDATE_LOCK: &str = "Deps.UpdateLock";
pub const STATUS: &str = "deps";
pub const SET_CHECK: &str = "deps.check_updates";

/// A dependency with a newer version: `(dependency, newest, kind)`.
pub type Outdated = (Dependency, String, Update);

#[derive(Default)]
pub struct DepsFeature {
    /// The last check's result for `checked_root`.
    pub outdated: Vec<Outdated>,
    checked_root: Option<PathBuf>,
    checking: bool,
    /// A check finished (tests).
    pub checks_done: usize,
}

impl IdeFeature for DepsFeature {
    fn id(&self) -> &'static str {
        "deps"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(MANAGE, "Manage &Dependencies...")
                .menu("&Project")
                .group(10)
                .key("Shift+Alt+D"),
            CommandSpec::new(CHECK, "Check for Dependency &Updates")
                .menu("&Project")
                .group(10),
            CommandSpec::new(UPDATE_LOCK, "Update Dependencies (cargo &update)")
                .menu("&Project")
                .group(10),
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 130,
        }]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            MANAGE => self.manage(ide, app),
            CHECK => {
                self.check(ide, app, true);
                let source = match Self::project(ide, app).map(|(_, l)| l) {
                    Some("nim") | Some("zig") => "the dependencies' git tags",
                    _ => "crates.io",
                };
                ide.set_status(
                    app,
                    format!(
                        "Checking {source} for newer versions of the project's dependencies..."
                    ),
                );
            }
            UPDATE_LOCK => self.run_update(ide, app),
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_) => {
                self.check(ide, app, false)
            }
            IdeEvent::ProjectClosed(_) => {
                self.outdated.clear();
                self.checked_root = None;
                ide.set_status_item(app, STATUS, "");
            }
            IdeEvent::FileSaved(p)
                if p.file_name().is_some_and(|n| {
                    n.eq_ignore_ascii_case("Cargo.toml") || n.eq_ignore_ascii_case("build.zig.zon")
                }) || p
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("nimble")) =>
            {
                self.check(ide, app, false)
            }
            _ => {}
        }
    }
}

impl DepsFeature {
    fn project(ide: &Ide, app: &App) -> Option<(PathBuf, &'static str)> {
        let root = ide.project_root.clone().or_else(|| {
            ide.active_path(app)
                .and_then(|p| crate::lang::find_project(&p).map(|(d, _)| d))
        })?;
        let l = crate::lang::of_project(&root)?;
        Some((root, l.id()))
    }

    /// Looks for newer versions on a worker thread (Rust: crates.io; Nim
    /// and Zig: the git tags of each dependency's repository).  `asked`:
    /// the user asked (the setting does not stop it).
    pub fn check(&mut self, ide: &mut Ide, app: &mut App, asked: bool) {
        let Some((root, language)) = Self::project(ide, app) else {
            return;
        };
        if !matches!(language, "rust" | "nim" | "zig")
            || self.checking
            || (!asked && ide.feature_setting(SET_CHECK) == Some("false"))
        {
            return;
        }
        // PKG-05: an untrusted folder's manifest must not make the IDE contact its hosts.
        if !asked && !ide.path_trusted(&root) {
            return;
        }
        // PKG-06: Tools > Options > Packages > Offline means nothing is fetched.
        if ide.feature_setting("pkg.offline") == Some("true") {
            if asked {
                ide.set_status(
                    app,
                    "Offline mode is on (Tools > Options > Packages): nothing was checked.",
                );
            }
            return;
        }
        let Some(manifest) = deps::manifest_of(&root, language) else {
            return;
        };
        let deps = deps::read_manifest(&manifest);
        if deps.is_empty() {
            self.outdated.clear();
            self.show_badge(ide, app);
            return;
        }
        self.checking = true;
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            // PKG-05: a panic must still queue `checked`, or `checking` stays set for good.
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                find_outdated(language, &root, &deps, !asked)
            }))
            .unwrap_or_default();
            sender.queue(move |app| {
                with_feature::<DepsFeature, _>(app, me, |f, ide, app| {
                    f.checked(ide, app, root, found, asked)
                });
            });
        });
    }

    fn checked(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        root: PathBuf,
        found: Vec<Outdated>,
        asked: bool,
    ) {
        self.checking = false;
        self.checks_done += 1;
        // Another project opened while it ran (its own check was skipped):
        // check that one instead.
        let now = Self::project(ide, app);
        if now.as_ref().is_none_or(|(r, _)| *r != root) {
            self.outdated.clear();
            self.checked_root = None;
            self.show_badge(ide, app);
            if now.is_some() {
                self.check(ide, app, asked);
            }
            return;
        }
        self.outdated = found;
        self.checked_root = Some(root);
        self.show_badge(ide, app);
        if asked {
            let n = self.outdated.len();
            ide.set_status(app, if n == 0 { "Every dependency is at its newest version (or its source could not be reached).".to_string() } else { format!("{n} dependenc{} newer versions: Project > Manage Dependencies (Shift+Alt+D), Updates page.", if n == 1 { "y has" } else { "ies have" }) });
        }
    }

    fn show_badge(&mut self, ide: &mut Ide, app: &mut App) {
        let n = self.outdated.len();
        let what = if self
            .checked_root
            .as_deref()
            .and_then(crate::lang::of_project)
            .is_some_and(|l| l.id() != "rust")
        {
            "package"
        } else {
            "crate"
        };
        let text = match n {
            0 => String::new(),
            1 => format!("\u{2B06} 1 {what} update"),
            _ => format!("\u{2B06} {n} {what} updates"),
        };
        ide.set_status_item(app, STATUS, text);
    }

    fn manage(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((root, language)) = Self::project(ide, app) else {
            ide.set_status(
                app,
                "Dependencies belong to a project: open or create one first.",
            );
            return;
        };
        let Some(manifest) = deps::manifest_of(&root, language) else {
            let what = match language {
                "nim" => "a .nimble file",
                "zig" => "build.zig.zon",
                "python" => "pyproject.toml or pixi.toml",
                _ => "Cargo.toml",
            };
            ide.set_status(
                app,
                format!("The project has no {what} to list its dependencies."),
            );
            return;
        };
        if language == "python" {
            let rows = deps::read_manifest(&manifest)
                .iter()
                .map(Dependency::row)
                .collect();
            crate::designer::ide::quick_pick_dialog_noted(
                app,
                "Python Dependencies",
                "Filter by package or group",
                &format!("Declared in {} (read-only)", manifest.display()),
                rows,
                false,
            );
            return;
        }
        // Unsaved edits of the manifest go to disk first.
        if !ide.flush_doc(app, &manifest) {
            return;
        }
        let outdated = if self.checked_root.as_deref() == Some(root.as_path()) {
            self.outdated.clone()
        } else {
            Vec::new()
        };
        let r = dialog::manage(
            app,
            &manifest,
            language,
            outdated,
            ide.feature_setting("pkg.offline") == Some("true"),
        );
        if r.changed {
            ide.reload_doc(app, &manifest);
            self.outdated.retain(|(d, _, _)| r.still(&d.name));
            self.show_badge(ide, app);
            ide.set_status(
                app,
                format!(
                    "Saved {}; the language server reloads the project.",
                    manifest.display()
                ),
            );
        }
        if let Some(o) = r.outdated {
            self.outdated = o;
            self.checked_root = Some(root.clone());
            self.show_badge(ide, app);
        }
        if !r.run.is_empty() {
            let mut steps = Vec::new();
            let mut shown = Vec::new();
            let mut whats = Vec::new();
            for (program, args, what) in r.run {
                let program = super::runcfg::resolve_tool(ide, &program);
                shown.push(crate::workflow::command_line(
                    &program
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    &args,
                ));
                if !whats.contains(&what) {
                    whats.push(what);
                }
                steps.push(crate::designer::build::BuildStep::Run {
                    program,
                    args,
                    dir: root.clone(),
                    env: Vec::new(),
                    read: crate::workflow::tasks::line_reader(
                        crate::workflow::tasks::Matcher::Auto,
                    ),
                    on_line: None,
                });
            }
            ide.run_steps_in_messages(app, &root, &whats.join(", "), &shown.join(" && "), steps);
        }
    }

    fn run_update(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((root, language)) = Self::project(ide, app) else {
            ide.set_status(app, "Open a project first.");
            return;
        };
        let (program, args): (&str, Vec<String>) = match language {
            "rust" => ("cargo", vec!["update".into()]),
            "nim" => (
                "nimble",
                vec!["install".into(), "--depsOnly".into(), "-y".into()],
            ),
            "zig" => ("zig", vec!["build".into(), "--fetch".into()]),
            _ => return,
        };
        let shown = crate::workflow::command_line(program, &args);
        let program = super::runcfg::resolve_tool(ide, program);
        let step = crate::designer::build::BuildStep::Run {
            program,
            args,
            dir: root.clone(),
            env: Vec::new(),
            read: crate::workflow::tasks::line_reader(crate::workflow::tasks::Matcher::Auto),
            on_line: None,
        };
        ide.run_steps_in_messages(app, &root, "the dependency update", &shown, vec![step]);
    }
}

/// What the dialog did.
#[derive(Default)]
pub struct Outcome {
    /// The manifest was written.
    pub changed: bool,
    /// The names removed.
    pub removed: Vec<String>,
    /// A new update check's result.
    pub outdated: Option<Vec<Outdated>>,
    /// Commands to run in Messages after it closed, in order: program,
    /// arguments, what it is.
    pub run: Vec<(String, Vec<String>, String)>,
}

/// The dependencies of the project in `root` with newer versions:
/// crates.io for Rust, the git tags of each dependency's repository for
/// Nim (found through Nimble's package list) and Zig (its URL).  Network:
/// run on a worker thread.
pub fn find_outdated(
    language: &str,
    root: &Path,
    list: &[Dependency],
    automatic: bool,
) -> Vec<Outdated> {
    match language {
        "rust" => deps::outdated(list, &lock_of(root), &deps::fetch_versions),
        "nim" => {
            let packages = deps::load_nim_packages();
            deps::outdated_by_tags(
                "nim",
                list,
                &|d| deps::nim_package_url(&packages, &d.name),
                &deps::ls_remote_tags,
            )
        }
        "zig" => deps::outdated_by_tags(
            "zig",
            list,
            // PKG-05: the automatic check only follows https URLs.
            &|d| {
                deps::zig_repo_url(&d.source_url())
                    .filter(|u| !automatic || u.to_ascii_lowercase().starts_with("https://"))
            },
            &deps::ls_remote_tags,
        ),
        _ => Vec::new(),
    }
}

impl Outcome {
    fn still(&self, name: &str) -> bool {
        !self.removed.iter().any(|r| r == name)
    }
}

/// The packages of the project's `Cargo.lock` (a workspace's is above it).
pub fn lock_of(root: &Path) -> Vec<(String, String)> {
    root.ancestors()
        .take(4)
        .map(|d| d.join("Cargo.lock"))
        .find(|p| p.is_file())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| deps::read_lock(&t))
        .unwrap_or_default()
}

/// The manifest's text, edited by `f`, written back.
pub fn edit_manifest(
    path: &Path,
    f: impl FnOnce(&str) -> Result<String, String>,
) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let new = f(&text)?;
    ccl::fsutil::write_atomic(path, new).map_err(|e| e.to_string())
}
