//! Discoverability and navigation, headless: the Help menu and F1, the
//! keyboard reference, the Start page, the Problems tree (from build
//! messages), the Outline and References panes and Search Everywhere's
//! menu entry.

use std::path::PathBuf;

use ccl::comctrls::{PageControl, TabSheet};
use ccl::menus::MenuItem;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::codegen::BuildMessage;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use forge_core::discover::help::Topic;

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn captions(app: &App, container: ComponentId) -> Vec<String> {
    app.menu_items(container)
        .iter()
        .map(|i| app[Handle::<MenuItem>::from_id(*i)].plain_caption())
        .collect()
}

fn find_menu(app: &App, container: ComponentId, caption: &str) -> ComponentId {
    *app.menu_items(container)
        .iter()
        .find(|i| app[Handle::<MenuItem>::from_id(**i)].plain_caption() == caption)
        .unwrap_or_else(|| panic!("no {caption} in {:?}", captions(app, container)))
}

fn exec(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.sync();
}

/// A file outside any project (no language server starts for it).
fn loose_file(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_discover_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, text).unwrap();
    f
}

#[test]
fn the_help_menu_has_its_topics_and_f1() {
    let (app, ide) = ide();
    let menu = app[ide].form.menu().unwrap();
    let help = find_menu(&app, menu, "Help");
    let items = captions(&app, help);
    for want in [
        "Context Help",
        "Contents",
        "Search Help...",
        "Keyboard Shortcuts",
        "Component Reference",
        "Getting Started",
        "What's New",
        "About Final Forge...",
    ] {
        assert!(items.iter().any(|i| i == want), "{want} in {items:?}");
    }
    assert_eq!(
        items.last().map(String::as_str),
        Some("About Final Forge...")
    );
    // F1 is Context Help's key, shown on the menu.
    let f1 = app[ide].shortcut_of(IdeCommand::Ext(ExtCommand("Help.Context")));
    assert_eq!(f1.to_string(), "F1");
    // Search Everywhere and the navigation commands have menu items too.
    let search = find_menu(&app, menu, "Search");
    // An editor key the IDE layer also has is shown after a tab.
    let s: Vec<String> = captions(&app, search)
        .into_iter()
        .map(|c| c.split('\t').next().unwrap_or_default().to_string())
        .collect();
    for want in [
        "Search Everywhere...",
        "Peek Definition",
        "Go to Type Definition",
        "Next Problem",
    ] {
        assert!(s.iter().any(|i| i == want), "{want} in {s:?}");
    }
    let names: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    for want in [
        "Search: Search Everywhere",
        "View: Tool Windows: Problems",
        "Help: Context Help",
        "Search: Commands Only",
        "Help: Rebuild the Help",
    ] {
        assert!(names.iter().any(|n| n == want), "{want} in {names:?}");
    }
    let view = find_menu(&app, menu, "View");
    assert!(captions(&app, view).iter().any(|c| c == "Start Page"));
    let tw = find_menu(&app, view, "Tool Windows");
    let t = captions(&app, tw);
    for want in ["Outline", "References", "Problems"] {
        assert!(t.iter().any(|i| i == want), "{want} in {t:?}");
    }
}

#[test]
fn f1_opens_the_topic_of_the_word_at_the_caret() {
    let (mut app, ide) = ide();
    let f = loose_file(
        "f1.rs",
        "fn main() {\n    let b = Button::default();\n    let v = frobnicate();\n}\n",
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &f,
            Some(ccl::extra::TextPos::new(1, 14))
        ))
        .unwrap()
    );
    let editor = app[ide].active_editor(&app).unwrap();
    app.set_focus(editor.id());
    exec(&mut app, ide, "Help.Context");
    let url = app[ide].last_help_url();
    // The help is found in the repository (docs/out/html) when it is built.
    if let Some(url) = url {
        assert!(url.contains("components/Button.html"), "{url}");
        app[editor].goto(ccl::extra::TextPos::new(2, 14));
        exec(&mut app, ide, "Help.Context");
        let url = app[ide].last_help_url().unwrap();
        assert!(url.contains("search.html?q=frobnicate"), "{url}");
        assert!(url.starts_with("file:///"));
    }
}

#[test]
fn the_keyboard_reference_lists_the_live_keys() {
    let (mut app, ide) = ide();
    let rows = app[ide].key_rows();
    let find = |cat: &str, cmd: &str| {
        rows.iter()
            .find(|r| r.category == cat && r.command == cmd)
            .map(|r| r.key.clone())
    };
    assert_eq!(find("File", "Save").as_deref(), Some("Ctrl+S"));
    assert_eq!(find("Help", "Context Help").as_deref(), Some("F1"));
    assert_eq!(
        find("Search", "Search Everywhere").as_deref(),
        Some("Ctrl+Q")
    );
    // A remapped key shows as remapped.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_shortcuts(
            app,
            &[(IdeCommand::Save, ShortCut::parse("Ctrl+Alt+S").unwrap())],
        )
    });
    let rows = app[ide].key_rows();
    assert_eq!(
        rows.iter()
            .find(|r| r.command == "Save")
            .map(|r| r.key.as_str()),
        Some("Ctrl+Alt+S")
    );
    exec(&mut app, ide, "Help.KeyboardShortcuts");
    let page = std::fs::read_to_string(
        final_forge::tempdirs::private_temp_dir().join("final-forge-keyboard-shortcuts.html"),
    )
    .unwrap();
    assert!(page.contains("<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>S</kbd>"));
}

#[test]
fn the_start_page_opens_and_closes() {
    let (mut app, ide) = ide();
    // Scripted (no settings file): not shown by itself.
    app.idle();
    assert!(!app[ide].start_page_open(&app));
    exec(&mut app, ide, "View.StartPage");
    assert!(app[ide].start_page_open(&app));
    let pc = app[ide].editor_pages.unwrap();
    let active = app[pc].active_page().unwrap();
    assert_eq!(app[Handle::<TabSheet>::from_id(active)].caption(), "Start");
    // Again: the same tab.
    exec(&mut app, ide, "View.StartPage");
    let starts = app[pc]
        .pages(&app)
        .into_iter()
        .filter(|p| app[Handle::<TabSheet>::from_id(*p)].caption() == "Start")
        .count();
    assert_eq!(starts, 1);
    // Its close box closes it.
    let mut a = ccl::comctrls::TabCloseArgs {
        page: active,
        allow: true,
    };
    app.with_taken_as::<PageControl, _>(pc, |app, p| {
        let ev = std::mem::take(&mut p.on_close_tab);
        ev.fire(app, p, &mut a);
        p.on_close_tab = ev;
    });
    // The page control destroys a page its handlers allow to close.
    assert!(a.allow, "the Start tab may close");
    app.destroy(active);
    app.sync();
    assert!(!app[ide].start_page_open(&app));
}

#[test]
fn close_tab_and_close_all_close_the_start_page() {
    let (mut app, ide) = ide();
    exec(&mut app, ide, "View.StartPage");
    assert!(app[ide].start_page_open(&app));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseTab));
    app.sync();
    assert!(
        !app[ide].start_page_open(&app),
        "File > Close Tab (Ctrl+F4) closes the Start page"
    );
    // Close All does too.
    exec(&mut app, ide, "View.StartPage");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseAll));
    app.sync();
    assert!(
        !app[ide].start_page_open(&app),
        "Close All closes the Start page"
    );
}

#[test]
fn problems_are_a_tree_by_file_with_build_messages() {
    let (mut app, ide) = ide();
    let f = loose_file("p.rs", "fn main() {\n    let a = x;\n}\n");
    // The built-in flat list's tab is hidden; the tree's page is there.
    let old = app[ide].problems.unwrap();
    let old_sheet = app
        .control(old.id())
        .and_then(|c| c.ctl().parent())
        .unwrap();
    assert!(!app[Handle::<TabSheet>::from_id(old_sheet)].tab_visible());
    app[ide].build_messages.push(Some(BuildMessage {
        level: "error[E0425]".into(),
        text: "cannot find value `x` in this scope".into(),
        file: Some(f.clone()),
        line: 2,
        column: 13,
        detail: String::new(),
    }));
    app[ide].build_messages.push(Some(BuildMessage {
        level: "warning".into(),
        text: "unused variable: `a`".into(),
        file: Some(f.clone()),
        line: 2,
        column: 9,
        detail: String::new(),
    }));
    app.idle();
    let rows = app[ide].problem_rows(&app);
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(
        rows[0].starts_with("p.rs") || rows[0].contains("p.rs"),
        "{rows:?}"
    );
    assert!(
        rows[1].contains("2:13") && rows[1].contains("E0425") && rows[1].contains("[build]"),
        "{rows:?}"
    );
    assert!(rows[2].contains("unused variable"), "{rows:?}");
    // Next Problem goes to the first one.
    exec(&mut app, ide, "Problems.Next");
    let e = app[ide].active_editor(&app).unwrap();
    assert_eq!(app[e].caret(), ccl::extra::TextPos::new(1, 12));
}

#[test]
fn the_outline_and_references_panes_say_what_to_do() {
    let (mut app, ide) = ide();
    let f = loose_file("o.rs", "fn main() {}\n");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &f, None))
            .unwrap()
    );
    app.idle();
    // No server for a loose file: the Outline is empty (and says why), the
    // breadcrumbs show the file.
    assert!(app[ide].outline_rows(&app).is_empty());
    let crumbs = app[ide].breadcrumbs(&app);
    // A crumb is "<kind glyph> <name>" on the character-cell widgetsets (the headless one too) and just
    // the name elsewhere: the file name, with at most one glyph before it.
    assert!(
        crumbs.last().is_some_and(|c| {
            c == "o.rs"
                || c.strip_suffix(" o.rs")
                    .is_some_and(|glyph| glyph.chars().count() == 1)
        }),
        "{crumbs:?}"
    );
    assert!(app[ide].references_rows(&app).is_empty());
    // Peek needs a server: a message, no crash.
    exec(&mut app, ide, "Nav.PeekDefinition");
    assert!(
        app[ide].last_message.contains("needs"),
        "{}",
        app[ide].last_message
    );
}

/// Opening a hit of Search Help (`Topic::Path`) reaches the launcher with a real, plain file: a
/// page directly, a `#fragment` through the redirect page; also from a help folder with spaces.
#[test]
fn search_hits_open_real_files_through_the_launcher() {
    let tmp = std::env::temp_dir().join(format!("ff help open {}", std::process::id()));
    let dir = tmp.join("the help");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "<html></html>").unwrap();
    std::fs::create_dir_all(dir.join("guides")).unwrap();
    std::fs::write(dir.join("guides/debugging.html"), "<html></html>").unwrap();
    let log = tmp.join("launch.log");
    // SAFETY: nextest runs each test in its own process.
    unsafe { std::env::set_var("FINAL_FORGE_HELP_LAUNCH_LOG", &log) };
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "help.dir", dir.to_string_lossy())
    });
    for url in ["guides/debugging.html", "guides/debugging.html#breakpoints"] {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.open_help_topic(app, Topic::Path(url.into()));
        });
    }
    let lines = std::fs::read_to_string(&log).unwrap_or_default();
    let rows: Vec<Vec<&str>> = lines.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(rows.len(), 2, "{lines}");
    assert!(
        rows[0][0].ends_with("the help/guides/debugging.html"),
        "{lines}"
    );
    assert!(std::path::Path::new(rows[0][0]).is_file());
    assert!(!rows[0][0].starts_with(r"\\?\"));
    assert!(
        rows[1][0].ends_with("final-forge-help-open.html"),
        "{lines}"
    );
    assert!(
        rows[1][1].contains("the%20help/guides/debugging.html#breakpoints"),
        "{lines}"
    );
    assert!(std::path::Path::new(rows[1][0]).is_file());
    let _ = std::fs::remove_dir_all(tmp);
}
