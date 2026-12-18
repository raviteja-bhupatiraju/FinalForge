//! The window chrome: the Start page stays inside its tab, the window title names the project and the
//! file, the editor's context menu starts with navigation and the clipboard, F10-family keys, themes.

use ccl::comctrls::{TabSheet, TreeView};
use ccl::extra::{CodeEdit, TextPos, TextRange};
use ccl::menus::{MenuItem, PopupMenu};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::TreeDecoration;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn project(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_ui_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    dir
}

#[test]
fn the_start_page_is_the_size_of_its_tab() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app[ide].form.ctl.set_size(1200, 760);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("View.StartPage")))
    });
    app.sync();
    let pc = app[ide].editor_pages.unwrap();
    let sheet = Handle::<TabSheet>::from_id(app[pc].active_page().unwrap());
    let kids = app[sheet].ctl.children().to_vec();
    assert_eq!(kids.len(), 1, "the page is one scroll box");
    let (page, tab) = (
        app.control(kids[0]).unwrap().ctl().bounds(),
        app[sheet].ctl.bounds(),
    );
    assert_eq!(
        (page.width(), page.height()),
        (tab.width(), tab.height()),
        "the page {page:?} fills its tab {tab:?} and no more"
    );
}

#[test]
fn the_window_title_names_the_project_and_the_file() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("title");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    app.pump(2);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &dir.join("src/main.rs"),
            None
        ))
        .unwrap()
    );
    app.pump(2);
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        app[ide].form.caption(),
        format!("Final Forge - {name} - main.rs")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_editor_menu_starts_with_navigation_and_the_clipboard() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("menu");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &dir.join("src/main.rs"),
            None
        ))
        .unwrap()
    );
    app.pump(2);
    let popup = app[ide].code_popup().unwrap();
    let items: Vec<String> = app
        .get::<PopupMenu>(popup)
        .unwrap()
        .items()
        .iter()
        .filter_map(|c| {
            app.get::<MenuItem>(*c).map(|m| {
                m.plain_caption()
                    .split('\t')
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
        })
        .collect();
    assert_eq!(
        &items[..9],
        [
            "Go to Definition",
            "Peek Definition",
            "Find All References",
            "Rename Symbol...",
            "Quick Fix...",
            "-",
            "Cut",
            "Copy",
            "Paste"
        ],
        "{items:?}"
    );
    // The rest is in submenus, so the whole menu fits on a screen.
    let top = app
        .menu_entries(popup)
        .into_iter()
        .filter(|e| e.depth == 0 && !e.separator)
        .count();
    assert!(top <= 16, "{top} items at the top level of the menu");
    let subs: Vec<String> = app
        .menu_entries(popup)
        .into_iter()
        .filter(|e| e.depth == 0 && e.has_children)
        .map(|e| e.path)
        .collect();
    for s in ["Go To", "Source", "Run and Debug", "Fold", "Transform"] {
        assert!(subs.iter().any(|p| p == s), "{s} submenu in {subs:?}");
    }
    let entries = app.menu_entries(popup);
    let sub = |name: &str| {
        entries
            .iter()
            .filter(|e| e.path.starts_with(&format!("{name}/")))
            .count()
    };
    assert!(
        sub("Fold") >= 4 && sub("Transform") >= 8 && sub("Source") >= 2,
        "the submenus are filled"
    );
    // The access keys of one level are not shared (an item and a submenu of the same menu).
    let mut keys: Vec<char> = Vec::new();
    for e in entries.iter().filter(|e| e.depth == 0 && !e.separator) {
        if let Some(k) = app
            .get::<ccl::menus::MenuItem>(e.id)
            .and_then(|m| ccl::menus::accel_char(m.caption()))
        {
            assert!(
                !keys.contains(&k.to_ascii_lowercase()),
                "{k} is used twice at the top of the editor menu"
            );
            keys.push(k.to_ascii_lowercase());
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Peek Definition, Run Test at Cursor and Set Next Statement all had Shift+Ctrl+F10, so two of
/// them could never be run by key.
#[test]
fn the_f10_family_has_a_key_each() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let rows = app[ide].key_rows();
    let key = |command: &str| {
        rows.iter()
            .find(|r| r.command == command)
            .map(|r| r.key.clone())
            .unwrap_or_else(|| panic!("no {command}"))
    };
    let (peek, test) = (key("Peek Definition"), key("Run Test at Cursor"));
    assert_ne!(peek, test);
    assert!(!peek.is_empty() && !test.is_empty());
    assert_ne!(test, "Ctrl+Shift+F10", "Set Next Statement's");
    assert_ne!(peek, "Ctrl+Shift+F10", "Set Next Statement's");
    // No other command of the IDE shares a key with them.
    for r in &rows {
        if r.command != "Peek Definition" && r.command != "Run Test at Cursor" {
            assert!(
                r.key != peek && r.key != test,
                "{} has {}",
                r.command,
                r.key
            );
        }
    }
}

/// Edits the IDE makes itself (Format, Rename, Quick Fix, Clippy's fixes) were not heard: the
/// handler of the editor's change found the IDE taken, and did nothing, so the language server
/// kept the old text and the tab did not show the change until the next key.
#[test]
fn an_edit_made_by_the_ide_is_noticed_like_a_typed_one() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("own_edit");
    let main = dir.join("src/main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.pump(2);
    let page = app[ide].docs[0].page;
    assert!(!app[page].caption().ends_with('\u{25CF}'));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        let editor = i.editor_of(&main).unwrap();
        let end = TextPos::new(0, 12);
        app.with_taken_as::<CodeEdit, _>(editor.id(), |app, ed| {
            ed.apply_edits(
                app,
                &[(TextRange::new(end, end), " // formatted".to_string())],
            )
        });
    });
    app.pump(2);
    assert!(
        app[page].caption().ends_with('\u{25CF}'),
        "{}",
        app[page].caption()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// "WSL Toolchains..." on a machine without WSL said "No WSL distribution is installed", and
/// blanked the window while it did.
#[test]
fn the_wsl_menu_items_are_for_machines_that_have_wsl() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let shown = |id: &'static str| {
        let item = app[ide]
            .command_menu_item(IdeCommand::Ext(ExtCommand(id)))
            .expect("the command has a menu item");
        app.get::<MenuItem>(item).unwrap().visible()
    };
    let has_wsl = final_forge::remote::wsl::wsl_exe().is_some();
    assert_eq!(
        shown(final_forge::designer::ide::features::wsl::TOOLCHAINS),
        has_wsl
    );
    assert_eq!(
        shown(final_forge::designer::ide::features::wsl::SELECT_TARGET),
        has_wsl
    );
}

/// Showing a pane refreshed the designer's state, and the title went back to "Final Forge -
/// Form1" over a code tab.
#[test]
fn the_title_stays_with_the_code_tab_when_the_ide_refreshes() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("title2");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &dir.join("src/main.rs"),
            None
        ))
        .unwrap()
    );
    app.pump(2);
    let before = app[ide].form.caption().to_string();
    assert!(before.ends_with("main.rs"), "{before}");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.refresh(app));
    app.pump(2);
    assert_eq!(app[ide].form.caption(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Projects tree's source control colors were made for the theme of the moment (dark
/// green on a dark tree was unreadable after switching to Dark).
#[test]
fn the_projects_tree_colours_follow_the_theme() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("tree_colours");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let green = Color::Rgb(0x00, 0x71, 0x00);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_tree_decorations(
            app,
            "test",
            vec![(
                dir.join("src").join("main.rs"),
                TreeDecoration {
                    color: Some(green),
                    bold: false,
                },
            )],
        )
    });
    let colour_of_main = |app: &App| {
        let t = app.get::<TreeView>(app[ide].explorer.unwrap()).unwrap();
        t.items()
            .iter_depth_first()
            .map(|(n, _)| t.items().get(n).unwrap())
            .find(|n| n.text == "main.rs")
            .and_then(|n| n.font_color)
    };
    assert_eq!(colour_of_main(&app), Some(green));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "exec Theme: Dark"));
    app.sync();
    let dark = colour_of_main(&app).unwrap();
    assert_eq!(dark, ccl::styles::adapt_dark(green));
    assert_ne!(dark, green);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "exec Theme: Light"));
    app.sync();
    assert_eq!(colour_of_main(&app), Some(green));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The AI transcript stayed white in the dark IDE.
#[test]
fn the_assistant_transcript_follows_the_theme() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "assistant"));
    app.sync();
    let background = |app: &App| {
        app.registry
            .iter()
            .filter_map(|(_, c)| c.as_any().downcast_ref::<ccl::extra::MarkdownView>())
            .next()
            .map(|v| v.theme().background)
            .expect("the transcript")
    };
    assert_eq!(
        background(&app),
        ccl::extra::EditorTheme::light().background
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "exec Theme: Dark"));
    app.sync();
    assert_eq!(background(&app), ccl::extra::EditorTheme::dark().background);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "exec Theme: Light"));
    app.sync();
}
