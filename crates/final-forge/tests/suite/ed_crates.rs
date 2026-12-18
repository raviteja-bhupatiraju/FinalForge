//! Lane ed-crates, through the real key path of the headless IDE: newer-version hints and one-click
//! updates in `craw.toml`, and the quick fix "Add `reqwest` to craw.toml [dependencies]" on the
//! diagnostic of a crate the project does not list (saved and scratch projects).  The registry is a
//! fake transport (no network); the one test that needs crates.io is ignored:
//! `cargo test -p final-forge --test suite ed_crates -- --ignored --nocapture`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support_ide::{new_ide, pump_until, scratch_in};
use ccl::extra::TextPos;
use ccl::prelude::*;
use final_forge::designer::ide::features::packages::PackagesFeature;
use final_forge::designer::ide::{CratesQuery, ExtCommand, Ide, IdeCommand};
use final_forge::lang::craw as craw_lang;
use final_forge::lang::craw_tools::Mode;
use final_forge::lsp::LspEvent;
use final_forge::pkg::http::{Request, Response, Transport};
use lsp_types as lt;

const CRAW_MESSAGE: &str = "cannot find module `reqwest` (looked for `reqwest.craw`) (`reqwest` is not a dependency: add it under [dependencies] in craw.toml; for a Rust item, write `use crate_name::item`)";

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-ed-crates", name, "project1")
}

fn cleanup(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A crates.io index file: one JSON line per version.
fn index(name: &str, versions: &[&str]) -> String {
    versions
        .iter()
        .map(|v| {
            format!("{{\"name\":\"{name}\",\"vers\":\"{v}\",\"yanked\":false,\"features\":{{}}}}\n")
        })
        .collect()
}

/// The registry's answers by URL; anything else is "not found".
struct Registry(HashMap<String, String>);

impl Registry {
    fn of(crates: &[(&str, &[&str])]) -> Registry {
        Registry(
            crates
                .iter()
                .map(|(n, v)| {
                    let url = CratesQuery::Versions((*n).to_string()).url();
                    (url, index(n, v))
                })
                .collect(),
        )
    }
}

impl Transport for Registry {
    fn send(&self, req: &Request, _: Option<&str>, _: Duration) -> Result<Response, String> {
        Ok(match self.0.get(&req.url) {
            Some(body) => Response {
                status: 200,
                body: body.clone(),
                ..Default::default()
            },
            None => Response {
                status: 404,
                ..Default::default()
            },
        })
    }
}

/// The IDE's completion fetch answers from `crates` (a crate not in it is a failed lookup).
fn fake_fetch(app: &mut App, ide: Handle<Ide>, crates: &[(&str, &[&str])]) {
    let reg = Arc::new(Registry::of(crates));
    app[ide].crates.fetch = Some(Arc::new(move |q: &CratesQuery| {
        reg.0.get(&q.url()).cloned()
    }));
}

fn open(app: &mut App, ide: Handle<Ide>, file: &Path) -> Handle<ccl::extra::CodeEdit> {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            file,
            Some(TextPos::new(0, 0))
        ))
        .unwrap()
    );
    let editor = app[ide].editor_of(file).unwrap();
    app.set_focus(editor.id());
    editor
}

fn ctrl_1(app: &mut App) {
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    assert!(app.key_down(VirtualKey::from_char('1'), ctrl));
}

/// The server's diagnostic for line `line` as the IDE receives it.
fn publish(app: &mut App, ide: Handle<Ide>, file: &Path, line: u32, message: &str) {
    let range = lt::Range::new(lt::Position::new(line, 0), lt::Position::new(line, 12));
    let diagnostics = vec![lt::Diagnostic {
        range,
        severity: Some(lt::DiagnosticSeverity::ERROR),
        code: Some(lt::NumberOrString::String("E0106".into())),
        source: Some("craw".into()),
        message: message.to_string(),
        ..Default::default()
    }];
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.lsp_event(
            app,
            LspEvent::Diagnostics {
                path: file.to_path_buf(),
                version: None,
                diagnostics,
            },
        )
    });
}

fn ghost_of(app: &App, ide: Handle<Ide>, file: &Path, line: usize) -> Option<String> {
    app[ide]
        .decorations_of(app, file, "packages")?
        .ghost
        .iter()
        .find(|g| g.line == line)
        .map(|g| g.text.clone())
}

#[test]
fn craw_toml_shows_newer_versions_and_updates_one_crate_per_click() {
    let dir = scratch("hints");
    let manifest = dir.join("craw.toml");
    std::fs::write(
        &manifest,
        "[project]\nname = \"p\"\n\n[dependencies]\nsemver = \"=1.0.20\"\nitoa = \"0.4.1\"\nfresh = \"2.0.0\"\n",
    )
    .unwrap();
    let (mut app, ide) = new_ide();
    let registry = Arc::new(Registry::of(&[
        ("semver", &["1.0.20", "1.0.26"]),
        ("itoa", &["0.4.1", "1.0.15"]),
        ("fresh", &["2.0.0"]),
    ]));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<PackagesFeature, _>(app, |f, _, _| f.transport = Some(registry.clone()));
    });
    let editor = open(&mut app, ide, &manifest);
    pump_until(&mut app, 20, "the hints", |app| {
        ghost_of(app, ide, &manifest, 5).is_some()
    });
    let semver = ghost_of(&app, ide, &manifest, 4).unwrap();
    let itoa = ghost_of(&app, ide, &manifest, 5).unwrap();
    assert!(semver.contains("1.0.26 available"), "{semver}");
    assert!(itoa.contains("1.0.15 available"), "{itoa}");
    assert_eq!(
        ghost_of(&app, ide, &manifest, 6),
        None,
        "an up-to-date crate has no hint"
    );

    // One click on the hint of a line updates that crate only.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.feature_event(
            app,
            &final_forge::designer::ide::features::IdeEvent::GhostClicked {
                path: &manifest,
                line: 4,
            },
        )
    });
    assert_eq!(app[editor].line_text(4), "semver = \"=1.0.26\"");
    assert_eq!(app[editor].line_text(5), "itoa = \"0.4.1\"");

    // The command on the other line: that crate's preferred update (the major one).
    app[editor].set_caret(TextPos::new(5, 3), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Pkg.UpdateOne")))
    });
    assert!(
        app[editor].line_text(5).contains("1.0.15"),
        "{}",
        app[editor].line_text(5)
    );
    cleanup(&dir);
}

#[test]
fn upgrade_all_updates_every_crate_of_the_manifest() {
    let dir = scratch("all");
    let manifest = dir.join("craw.toml");
    std::fs::write(
        &manifest,
        "[dependencies]\nsemver = \"=1.0.20\"\nitoa = \"0.4.1\"\n",
    )
    .unwrap();
    let (mut app, ide) = new_ide();
    let registry = Arc::new(Registry::of(&[
        ("semver", &["1.0.20", "1.0.26"]),
        ("itoa", &["0.4.1", "1.0.15"]),
    ]));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<PackagesFeature, _>(app, |f, _, _| f.transport = Some(registry.clone()));
    });
    let editor = open(&mut app, ide, &manifest);
    pump_until(&mut app, 20, "the hints", |app| {
        ghost_of(app, ide, &manifest, 2).is_some()
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Pkg.UpdateAll")))
    });
    assert_eq!(app[editor].line_text(1), "semver = \"=1.0.26\"");
    assert!(app[editor].line_text(2).contains("1.0.15"));
    cleanup(&dir);
}

#[test]
fn the_quick_fix_adds_a_missing_crate_to_the_craw_toml_of_a_saved_project() {
    let dir = scratch("saved");
    let manifest = dir.join("craw.toml");
    std::fs::write(
        &manifest,
        "[project]\nname = \"p\"\nentry = \"main.craw\"\n",
    )
    .unwrap();
    let main = dir.join("main.craw");
    std::fs::write(&main, "from reqwest import Client\nprint(1)\n").unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    fake_fetch(
        &mut app,
        ide,
        &[("reqwest", &["0.11.27", "0.12.9", "0.12.10-rc.1"])],
    );
    let editor = open(&mut app, ide, &main);
    publish(&mut app, ide, &main, 0, CRAW_MESSAGE);
    app[editor].set_caret(TextPos::new(0, 5), false);
    ctrl_1(&mut app);
    pump_until(&mut app, 10, "craw.toml to list reqwest", |app| {
        app.pump(1);
        std::fs::read_to_string(&manifest).is_ok_and(|t| t.contains("reqwest"))
    });
    assert_eq!(
        std::fs::read_to_string(&manifest).unwrap(),
        "[project]\nname = \"p\"\nentry = \"main.craw\"\n\n[dependencies]\nreqwest = \"0.12.9\"\n"
    );
    cleanup(&dir);
}

#[test]
fn a_scratch_project_without_craw_toml_gets_one() {
    let dir = scratch("scratch");
    let main = dir.join("main.craw");
    std::fs::write(&main, "x = 1\nfrom reqwest import Client\n").unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    fake_fetch(&mut app, ide, &[("reqwest", &["0.12.9"])]);
    let editor = open(&mut app, ide, &main);
    publish(&mut app, ide, &main, 1, CRAW_MESSAGE);
    // The caret is on another line: the command takes the crates the file's diagnostics name.
    app[editor].set_caret(TextPos::new(0, 0), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Pkg.AddMissingCrate")))
    });
    let manifest = dir.join("craw.toml");
    pump_until(&mut app, 10, "craw.toml to be created", |_| {
        manifest.is_file()
    });
    assert_eq!(
        std::fs::read_to_string(&manifest).unwrap(),
        "[project]\nname = \"project1\"\n\n[dependencies]\nreqwest = \"0.12.9\"\n"
    );
    cleanup(&dir);
}

#[test]
fn an_open_craw_toml_is_edited_in_the_editor_and_saved() {
    let dir = scratch("open");
    let manifest = dir.join("craw.toml");
    std::fs::write(&manifest, "[dependencies]\n").unwrap();
    let main = dir.join("main.craw");
    std::fs::write(&main, "from serde_json import Value\n").unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    fake_fetch(&mut app, ide, &[("serde_json", &["1.0.145"])]);
    let manifest_editor = open(&mut app, ide, &manifest);
    let editor = open(&mut app, ide, &main);
    publish(
        &mut app,
        ide,
        &main,
        0,
        &CRAW_MESSAGE.replace("reqwest", "serde_json"),
    );
    app[editor].set_caret(TextPos::new(0, 0), false);
    ctrl_1(&mut app);
    pump_until(&mut app, 10, "the manifest editor", |app| {
        app[manifest_editor].text().contains("serde_json")
    });
    assert_eq!(
        app[manifest_editor].text(),
        "[dependencies]\nserde_json = \"1.0.145\"\n"
    );
    assert_eq!(
        std::fs::read_to_string(&manifest).unwrap(),
        app[manifest_editor].text(),
        "saved"
    );
    cleanup(&dir);
}

#[test]
fn a_failed_lookup_changes_nothing() {
    let dir = scratch("offline");
    let main = dir.join("main.craw");
    std::fs::write(&main, "from reqwest import Client\n").unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    fake_fetch(&mut app, ide, &[]);
    let editor = open(&mut app, ide, &main);
    publish(&mut app, ide, &main, 0, CRAW_MESSAGE);
    app[editor].set_caret(TextPos::new(0, 0), false);
    ctrl_1(&mut app);
    for _ in 0..30 {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !dir.join("craw.toml").exists(),
        "nothing is written when crates.io does not answer"
    );
    cleanup(&dir);
}

/// The real `craw lsp` message for the crate that is not listed: it names the cause and the fix,
/// the path in it has no `\\?\` prefix, and the diagnostic is in the editor, not only a toast.
#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn the_real_craw_server_says_why_and_the_quick_fix_answers_it() {
    final_forge::register_languages();
    assert!(
        craw_lang::find_mode(Mode::Lsp, "").is_some(),
        "craw lsp (the Craw tools) not installed"
    );
    let dir = scratch("real");
    let main = dir.join("main.craw");
    std::fs::write(&main, "print(1)\nfrom reqwest import Client\nprint(2)\n").unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    fake_fetch(&mut app, ide, &[("reqwest", &["0.12.9"])]);
    let editor = open(&mut app, ide, &main);
    pump_until(&mut app, 60, "the diagnostic in the editor", |app| {
        app[editor]
            .diagnostics()
            .iter()
            .any(|d| d.message.contains("`reqwest` is not a dependency"))
    });
    let message = app[editor]
        .diagnostics()
        .iter()
        .find(|d| d.message.contains("reqwest"))
        .unwrap()
        .message
        .clone();
    assert!(
        message.contains("add it under [dependencies] in craw.toml"),
        "{message}"
    );
    assert!(!message.contains(r"\\?\"), "{message}");
    app[editor].set_caret(TextPos::new(1, 2), false);
    ctrl_1(&mut app);
    let manifest = dir.join("craw.toml");
    pump_until(&mut app, 10, "craw.toml", |_| manifest.is_file());
    assert!(
        std::fs::read_to_string(&manifest)
            .unwrap()
            .contains("reqwest = \"0.12.9\"")
    );
    cleanup(&dir);
}

/// Real crates.io: the latest `itoa` is looked up and written (the lookup path of the IDE, no fake).
#[test]
#[ignore = "external: needs crates.io"]
fn the_quick_fix_uses_the_latest_version_from_real_crates_io() {
    let dir = scratch("external");
    let main = dir.join("main.craw");
    std::fs::write(&main, "from itoa import Buffer\n").unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let editor = open(&mut app, ide, &main);
    publish(
        &mut app,
        ide,
        &main,
        0,
        &CRAW_MESSAGE.replace("reqwest", "itoa"),
    );
    app[editor].set_caret(TextPos::new(0, 0), false);
    ctrl_1(&mut app);
    let manifest = dir.join("craw.toml");
    pump_until(&mut app, 60, "crates.io's answer", |_| manifest.is_file());
    let text = std::fs::read_to_string(&manifest).unwrap();
    assert!(text.contains("itoa = \"1."), "{text}");
    cleanup(&dir);
}
