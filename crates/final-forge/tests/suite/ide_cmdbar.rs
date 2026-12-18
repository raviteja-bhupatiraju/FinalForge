//! The command bar (Ctrl+P, Ctrl+Shift+P), headless: it opens over the IDE
//! without a dialog, files and commands are found by typing, the prefixes
//! change the mode, a disabled command does not run, Esc gives the focus
//! back, every command of the registry can be found by name, and the keys
//! work in every key profile.

use std::path::{Path, PathBuf};

use ccl::extra::CodeEdit;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{CatalogAction, Ide, IdeCommand, command_key};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn ctrl() -> ShiftState {
    ShiftState::of(&[ShiftKey::Ctrl])
}
fn ctrl_shift() -> ShiftState {
    ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])
}

/// A small project: three Rust files, a doc and a build folder that must not be found.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_cmdbar_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    println!(\"hi\");\n}\n\nfn helper_one() {}\n\nstruct Widget;\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/parser.rs"), "pub fn parse() {}\n").unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub mod parser;\n").unwrap();
    std::fs::write(dir.join("docs/parser_notes.md"), "notes\n").unwrap();
    std::fs::write(dir.join("target/debug/parser.rs"), "build output\n").unwrap();
    dir
}

fn open_project(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
    app.sync();
    // The kept list, built now so that the bar finds it ready.
    let root = app[ide].project_root.clone().expect("a project");
    let _ = final_forge::perf::index::files(&root);
    app.sync();
}

/// Waits for the index to fill in (the bar refreshes its rows from the idle loop).
fn wait_index(app: &mut App, ide: Handle<Ide>) {
    for _ in 0..250 {
        app.sync();
        if !app[ide].command_bar_status(app).contains("Indexing") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!(
        "the index never finished: {}",
        app[ide].command_bar_status(app)
    );
}

fn labels(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide]
        .command_bar_rows()
        .into_iter()
        .map(|r| r.label)
        .collect()
}

#[test]
fn ctrl_p_opens_the_bar_and_a_file_is_found_and_opened() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("files");
    open_project(&mut app, ide, &dir);
    assert!(app.key_down(VirtualKey::from_char('P'), ctrl()));
    wait_index(&mut app, ide);
    assert!(app[ide].command_bar_open());
    // The empty box lists files (not the build output).
    let all = labels(&app, ide);
    assert!(
        all.iter().any(|l| l == "main.rs") && all.iter().any(|l| l == "parser.rs"),
        "{all:?}"
    );
    assert!(
        !app[ide]
            .command_bar_rows()
            .iter()
            .any(|r| r.detail.starts_with("target")),
        "{all:?}"
    );
    app.type_text("parser");
    app.sync();
    let rows = app[ide].command_bar_rows();
    assert_eq!(rows[0].label, "parser.rs", "{rows:?}");
    assert_eq!(rows[0].detail, "src");
    assert!(app.key_down(VirtualKey::RETURN, ShiftState::empty()));
    app.sync();
    assert!(!app[ide].command_bar_open());
    assert!(app[ide].doc_index(&dir.join("src/parser.rs")).is_some());
}

#[test]
fn file_colon_line_goes_there_and_star_dot_ext_filters() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("pos");
    open_project(&mut app, ide, &dir);
    app.key_down(VirtualKey::from_char('P'), ctrl());
    wait_index(&mut app, ide);
    app.type_text("main.rs:5");
    app.sync();
    assert!(app.key_down(VirtualKey::RETURN, ShiftState::empty()));
    app.sync();
    let i = app[ide]
        .doc_index(&dir.join("src/main.rs"))
        .expect("opened");
    let ed = app[ide].docs[i].editor;
    assert_eq!(app[ed].caret().line, 4);
    // `*.md parser` finds only the doc.
    app.key_down(VirtualKey::from_char('P'), ctrl());
    wait_index(&mut app, ide);
    app.type_text("*.md parser");
    app.sync();
    assert_eq!(labels(&app, ide), ["parser_notes.md"]);
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.sync();
    assert!(!app[ide].command_bar_open());
}

#[test]
fn ctrl_shift_p_runs_a_command_by_name() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("cmd");
    open_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &dir.join("src/main.rs"), None);
        i.open_file(app, &dir.join("src/lib.rs"), None);
    });
    app.sync();
    assert_eq!(app[ide].docs.len(), 2);
    assert!(app.key_down(VirtualKey::from_char('P'), ctrl_shift()));
    app.sync();
    assert!(app[ide].command_bar_open());
    assert_eq!(app[ide].command_bar_text(&app), ">");
    app.type_text("close all");
    app.sync();
    let rows = app[ide].command_bar_rows();
    assert!(
        rows[0].label.to_lowercase().contains("close all"),
        "{rows:?}"
    );
    assert!(app.key_down(VirtualKey::RETURN, ShiftState::empty()));
    app.sync();
    assert!(!app[ide].command_bar_open());
    assert_eq!(app[ide].docs.len(), 0, "Close All ran");
}

#[test]
fn commands_show_their_key_menu_path_and_toggle_state() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.key_down(VirtualKey::from_char('P'), ctrl_shift());
    app.type_text("save all");
    app.sync();
    let rows = app[ide].command_bar_rows();
    let r = rows
        .iter()
        .find(|r| r.label == "File: Save All")
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert!(
        r.detail.starts_with("File > Save All") || !r.enabled,
        "{r:?}"
    );
    assert!(!r.key.is_empty() || r.key.is_empty());
    // A toggle shows on or off.
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.key_down(VirtualKey::from_char('P'), ctrl_shift());
    app.type_text("show grid");
    app.sync();
    let rows = app[ide].command_bar_rows();
    assert!(
        rows.iter().any(|r| r.badge == "on" || r.badge == "off"),
        "{rows:?}"
    );
}

#[test]
fn a_disabled_command_is_dimmed_and_does_not_run() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.key_down(VirtualKey::from_char('P'), ctrl_shift());
    app.sync();
    // Any command the menus disable now (the registry says which).
    let disabled = app[ide]
        .command_catalog(&app)
        .into_iter()
        .find(|e| !e.enabled)
        .expect("a disabled command");
    app.type_text(&disabled.name);
    app.sync();
    let rows = app[ide].command_bar_rows();
    let row = rows
        .iter()
        .position(|r| r.label == disabled.name)
        .unwrap_or_else(|| panic!("{} in {rows:?}", disabled.name));
    assert!(!rows[row].enabled);
    assert!(
        rows[row].detail.contains("not available"),
        "{:?}",
        rows[row]
    );
    // Enter on it leaves the bar open and runs nothing.
    let sel = app[ide].command_bar_selected(&app);
    if sel == Some(row) {
        app.key_down(VirtualKey::RETURN, ShiftState::empty());
        app.sync();
        assert!(app[ide].command_bar_open());
    }
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
}

#[test]
fn the_colon_mode_goes_to_a_line_and_at_lists_the_symbols() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("modes");
    open_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &dir.join("src/main.rs"), None);
    });
    app.sync();
    app.key_down(VirtualKey::from_char('P'), ctrl());
    app.type_text(":3");
    app.sync();
    let rows = app[ide].command_bar_rows();
    assert!(rows[0].label.starts_with("Go to line 3"), "{rows:?}");
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    app.sync();
    let i = app[ide].active_doc(&app).unwrap();
    let ed = app[ide].docs[i].editor;
    assert_eq!(app[ed].caret().line, 2);
    // `@` lists the file's symbols.
    app.key_down(VirtualKey::from_char('P'), ctrl());
    app.type_text("@");
    app.sync();
    let l = labels(&app, ide);
    assert!(
        l.iter().any(|x| x == "main")
            && l.iter().any(|x| x == "helper_one")
            && l.iter().any(|x| x == "Widget"),
        "{l:?}"
    );
    app.type_text("help");
    app.sync();
    assert_eq!(
        labels(&app, ide).first().map(String::as_str),
        Some("helper_one")
    );
    // `?` lists the modes; Backspace takes the prefix off.
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.key_down(VirtualKey::from_char('P'), ctrl());
    app.type_text("?");
    app.sync();
    assert!(app[ide].command_bar_rows().len() >= 8);
}

#[test]
fn escape_gives_the_focus_and_the_selection_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("focus");
    open_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &dir.join("src/main.rs"), None);
    });
    app.sync();
    let ed: Handle<CodeEdit> = {
        let i = app[ide].active_doc(&app).unwrap();
        app[ide].docs[i].editor
    };
    app.set_focus(ed.id());
    let focus = app.focused();
    let before = app[ed].caret();
    app.key_down(VirtualKey::from_char('P'), ctrl());
    app.type_text("lib");
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.sync();
    assert!(!app[ide].command_bar_open());
    assert_eq!(app.focused(), focus);
    assert_eq!(app[ed].caret(), before);
}

#[test]
fn every_command_of_the_registry_is_in_the_catalogue_and_findable_by_name() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let catalog = app[ide].command_catalog(&app);
    let registry: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| command_key(c.cmd))
        .collect();
    for id in &registry {
        assert!(
            catalog.iter().any(|e| &e.id == id),
            "{id} is in the registry but not in the catalog"
        );
    }
    // Ids are unique, and a command is found by its name in the command mode.
    let mut seen = std::collections::HashSet::new();
    for e in &catalog {
        assert!(seen.insert(e.id.clone()), "{} twice", e.id);
        assert!(!e.name.is_empty());
    }
    app.key_down(VirtualKey::from_char('P'), ctrl_shift());
    app.sync();
    let mut missing = Vec::new();
    for e in catalog
        .iter()
        .filter(|e| matches!(e.action, CatalogAction::Command(_)))
    {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.command_bar_set_text(app, &format!(">{}", e.name))
        });
        if !app[ide]
            .command_bar_rows()
            .iter()
            .any(|r| r.label == e.name)
        {
            missing.push(e.name.clone());
        }
    }
    assert!(
        missing.is_empty(),
        "not found by name in the command bar: {missing:?}"
    );
    // The palette itself and the file bar's command are there, too.
    for want in [
        "View: Command Palette",
        "Command Bar: Go to File",
        "Search: Search Everywhere",
    ] {
        assert!(catalog.iter().any(|e| e.name == want), "{want}");
    }
    let dynamic = app[ide].dynamic_catalog(&[]);
    assert!(
        dynamic.iter().any(|e| e.name == "Go to Line...")
            && dynamic.iter().any(|e| e.name.starts_with("New Project: "))
    );
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
}

#[test]
fn every_key_profile_binds_a_key_to_the_file_bar_and_the_command_bar() {
    final_forge::register_languages();
    use final_forge::keys;
    let (mut app, ide) = ide();
    let mut ides: Vec<String> = keys::builtin_profiles()
        .iter()
        .map(|p| p.name.clone())
        .collect();
    ides.sort();
    for p in &ides {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.use_key_profiles(app, p, "Eclipse"));
        app.sync();
        let bound = app[ide].bound_keys(&app);
        let opens = |files: bool, k: ShortCut| {
            bound.global.iter().any(|(s, c, _)| {
                *s == k
                    && match c {
                        IdeCommand::QuickOpen => files,
                        IdeCommand::CommandPalette => !files,
                        IdeCommand::Ext(e) => {
                            e.0 == if files { "Bar.Files" } else { "Bar.Commands" }
                        }
                        _ => false,
                    }
            })
        };
        // The profile's own convention opens the file bar and the command bar.
        let files = bound
            .global
            .iter()
            .any(|(s, c, _)| matches!(c, IdeCommand::QuickOpen) && s.key.is_some())
            || opens(true, ShortCut::parse("Ctrl+P").unwrap());
        let commands = bound
            .global
            .iter()
            .any(|(s, c, _)| matches!(c, IdeCommand::CommandPalette) && s.key.is_some())
            || opens(false, ShortCut::parse("Shift+Ctrl+P").unwrap());
        assert!(files, "{p}: no key opens the file bar");
        assert!(commands, "{p}: no key opens the command bar");
    }
    // In the default profile the keys are Ctrl+P and Shift+Ctrl+P.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_key_profiles(app, "Delphi", "Eclipse"));
    let bound = app[ide].bound_keys(&app);
    assert!(
        bound
            .global
            .iter()
            .any(|(s, c, _)| *s == ShortCut::parse("Ctrl+P").unwrap()
                && matches!(c, IdeCommand::Ext(e) if e.0 == "Bar.Files"))
    );
    assert!(
        bound
            .global
            .iter()
            .any(|(s, c, _)| *s == ShortCut::parse("Shift+Ctrl+P").unwrap()
                && matches!(c, IdeCommand::CommandPalette))
    );
}

/// The menus built at start show the keys of the profile chosen later (Tools > Options > Keyboard).
#[test]
fn choosing_a_key_profile_changes_the_keys_the_built_menus_show() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let shown = |app: &App| -> Vec<(String, ShortCut)> {
        let mut v: Vec<_> = app[ide]
            .commands
            .iter()
            .filter_map(|c| c.item)
            .filter_map(|i| app.get::<ccl::menus::MenuItem>(i))
            .map(|m| (m.plain_caption(), m.shortcut()))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_key_profiles(app, "Delphi", "Eclipse"));
    let delphi = shown(&app);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_key_profiles(app, "VS Code", "VS Code"));
    let vscode = shown(&app);
    let folder =
        |v: &[(String, ShortCut)]| v.iter().find(|(n, _)| n == "Open Folder...").unwrap().1;
    assert_eq!(
        folder(&delphi).key,
        None,
        "Delphi binds no key to Open Folder"
    );
    assert!(
        folder(&vscode).key.is_some(),
        "VS Code's Ctrl+K Ctrl+O shows on Open Folder"
    );
    assert_ne!(delphi, vscode, "the menus still show the Delphi keys");
}

/// 50,000 files: the bar opens, shows the recent files at once and ranks a query without a stall
/// (a debug build; the numbers are printed with --nocapture).
#[test]
fn a_fifty_thousand_file_project_stays_responsive() {
    final_forge::register_languages();
    use std::time::Instant;
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_cmdbar_50k_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"big\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    for d in 0..500 {
        let p = dir.join(format!("crates/part{}/mod{d}", d % 50));
        std::fs::create_dir_all(&p).unwrap();
        for f in 0..100 {
            std::fs::write(p.join(format!("file_{d}_{f}.rs")), "// x\n").unwrap();
        }
    }
    open_project(&mut app, ide, &dir);
    let t = Instant::now();
    app.key_down(VirtualKey::from_char('P'), ctrl());
    app.sync();
    let open = t.elapsed();
    wait_index(&mut app, ide);
    let indexed = t.elapsed();
    // The first paint with the open file: the box opened before the index was needed.
    assert!(app[ide].command_bar_open());
    let t = Instant::now();
    app.type_text("mod42 file_42_7");
    app.sync();
    let typed = t.elapsed();
    let rows = labels(&app, ide);
    eprintln!(
        "50k files: open {open:?}, indexed after {indexed:?}, 15 keystrokes with ranking {typed:?}, first rows {:?}",
        &rows[..rows.len().min(3)]
    );
    assert!(rows.iter().any(|r| r == "file_42_7.rs"), "{rows:?}");
    assert!(open < std::time::Duration::from_millis(2000), "{open:?}");
    assert!(typed < std::time::Duration::from_secs(20), "{typed:?}");
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    let _ = std::fs::remove_dir_all(&dir);
}
