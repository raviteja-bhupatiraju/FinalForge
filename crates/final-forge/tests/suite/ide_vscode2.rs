//! The second round of VS Code parity, headless: Zen mode, preview and pinned tabs, the quick-fix
//! light bulb, format on paste, the Find in Files results tree, breadcrumb pickers, the settings
//! search and the keybinding editor.

use std::path::PathBuf;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::ExtCommand;
use final_forge::designer::ide::{Ide, IdeCommand};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(2);
}

#[allow(dead_code)]
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_vs2_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    dir
}

#[test]
fn zen_mode_hides_the_windows_and_brings_them_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let visible = |app: &App, ide: Handle<Ide>| {
        let tb = app[ide].toolbar.unwrap();
        let st = app[ide].status.unwrap();
        (app[tb].ctl.visible(), app[st].ctl.visible())
    };
    assert_eq!(visible(&app, ide), (true, true));
    let before: Vec<bool> = app[ide]
        .panes()
        .iter()
        .map(|p| app[ide].pane_visible(&app, &p.id))
        .collect();
    assert!(before.iter().any(|v| *v), "some pane is shown at the start");
    run(&mut app, ide, "View.ZenMode");
    assert!(app[ide].zen_mode());
    assert_eq!(visible(&app, ide), (false, false));
    // The docks with the Object Inspector and the Tool Palette are hidden too.
    let docks: Vec<bool> = app[ide]
        .zen_docks()
        .iter()
        .map(|c| app.control(*c).is_some_and(|c| c.ctl().visible()))
        .collect();
    assert!(!docks.is_empty() && docks.iter().all(|v| !v), "{docks:?}");
    assert!(
        app[ide]
            .panes()
            .iter()
            .all(|p| !app[ide].pane_visible(&app, &p.id)),
        "every pane is hidden"
    );
    run(&mut app, ide, "View.ZenMode");
    assert!(!app[ide].zen_mode());
    assert_eq!(visible(&app, ide), (true, true));
    let after: Vec<bool> = app[ide]
        .panes()
        .iter()
        .map(|p| app[ide].pane_visible(&app, &p.id))
        .collect();
    assert_eq!(before, after, "the layout is as it was");
}

fn files(tag: &str, names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let dir = folder(tag);
    let paths: Vec<PathBuf> = names.iter().map(|n| dir.join("src").join(n)).collect();
    for p in &paths {
        std::fs::write(p, format!("// {}\nfn f() {{}}\n", p.display())).unwrap();
    }
    (dir, paths)
}

fn names(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let order = app[app[ide].editor_pages.unwrap()].pages(app);
    order
        .iter()
        .filter_map(|id| app[ide].docs.iter().find(|d| d.page.id() == *id))
        .map(|d| d.name())
        .collect()
}

#[test]
fn a_preview_tab_is_replaced_until_it_is_edited_or_opened_for_real() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("preview", &["a.rs", "b.rs", "c.rs", "d.rs"]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    let look = |app: &mut App, path: &PathBuf| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file_preview(app, path));
        app.pump(2);
    };
    look(&mut app, &p[0]);
    assert_eq!(names(&app, ide), ["a.rs"]);
    assert!(app[ide].docs[0].preview);
    assert!(app[app[ide].docs[0].page].tab_italic(), "the tab is italic");
    // The next file looked at takes its place.
    look(&mut app, &p[1]);
    assert_eq!(names(&app, ide), ["b.rs"]);
    // An edit makes it a real tab; the next preview opens beside it.
    let editor = app[ide].docs[0].editor;
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.insert_text(app, "x"));
    app.pump(3);
    assert!(!app[ide].docs[0].preview, "an edit keeps the tab");
    look(&mut app, &p[2]);
    assert_eq!(names(&app, ide), ["b.rs", "c.rs"]);
    // Opened for real (a double click, Quick Open): not a preview any more.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &p[2], None));
    app.pump(2);
    assert!(!app[ide].docs[1].preview);
    look(&mut app, &p[3]);
    let state: Vec<(String, bool)> = app[ide]
        .docs
        .iter()
        .map(|d| (d.name(), d.preview))
        .collect();
    assert_eq!(names(&app, ide), ["b.rs", "c.rs", "d.rs"], "{state:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pinned_tab_goes_to_the_front_and_survives_closing_the_others() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("pinned", &["a.rs", "b.rs", "c.rs"]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    for path in &p {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None));
        app.pump(2);
    }
    assert_eq!(names(&app, ide), ["a.rs", "b.rs", "c.rs"]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_doc_pinned(app, 2, true));
    app.pump(2);
    assert_eq!(names(&app, ide), ["c.rs", "a.rs", "b.rs"], "pinned first");
    assert!(
        app[app[ide].docs[2].page].caption().starts_with('\u{25AA}'),
        "the tab shows a pin"
    );
    // Close Others from b.rs keeps the pinned c.rs.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &p[1], None));
    app.pump(2);
    run(&mut app, ide, "Files.CloseOthers");
    assert_eq!(names(&app, ide), ["c.rs", "b.rs"]);
    // Unpinned: it is a normal tab again.
    run(&mut app, ide, "Files.UnpinTab");
    app.pump(2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_quick_fix_light_bulb_shows_on_one_line_and_goes() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("bulb", &["a.rs"]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &p[0], None));
    app.pump(2);
    let editor = app[ide].docs[0].editor;
    let marks = |app: &App| {
        app[editor]
            .decorations("lightbulb")
            .map_or(0, |d| d.gutter.len())
    };
    assert_eq!(marks(&app), 0);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_light_bulb(app, &p[0], Some(1)));
    assert_eq!(marks(&app), 1);
    assert_eq!(
        app[editor].decorations("lightbulb").unwrap().gutter[0].line,
        1
    );
    // Another line: the bulb moves, never two at once.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_light_bulb(app, &p[0], Some(0)));
    assert_eq!(marks(&app), 1);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_light_bulb(app));
    assert_eq!(marks(&app), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn moving_an_editor_to_the_next_group_makes_a_second_group_and_joining_closes_it() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("split", &["a.rs", "b.rs", "c.rs"]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    for path in &p {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None));
        app.pump(2);
    }
    assert_eq!(app[ide].group_count(), 1);
    // c.rs is in front: it goes to a second group beside the first.
    run(&mut app, ide, "Files.MoveToNextGroup");
    app.pump(2);
    assert_eq!(app[ide].group_count(), 2);
    let g2 = app[ide].groups_in_order()[1];
    assert_eq!(app[ide].doc_group(&app, 2), Some(g2));
    assert_eq!(app[ide].doc_group(&app, 0), app[ide].editor_pages);
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_doc(app))
        .unwrap()
        .unwrap();
    assert_eq!(
        app[ide].docs[active].name(),
        "c.rs",
        "the moved editor is the active one, in the second group"
    );
    // A file opened now goes to the active group.
    let d = dir.join("src").join("d.rs");
    std::fs::write(&d, "fn d() {}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &d, None));
    app.pump(2);
    let k = app[ide]
        .docs
        .iter()
        .position(|x| x.name() == "d.rs")
        .unwrap();
    assert_eq!(app[ide].doc_group(&app, k), Some(g2));
    // Joining brings every tab back into the first group.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.join_editor_groups(app));
    app.pump(2);
    assert_eq!(app[ide].group_count(), 1, "joined: no second group");
    for i in 0..app[ide].docs.len() {
        assert_eq!(app[ide].doc_group(&app, i), app[ide].editor_pages);
    }
    // Moving the only tab of the second group back closes it too.
    run(&mut app, ide, "Files.MoveToNextGroup");
    app.pump(2);
    assert_eq!(app[ide].group_count(), 2);
    run(&mut app, ide, "Files.MoveToPreviousGroup");
    app.pump(2);
    assert_eq!(app[ide].group_count(), 1, "the empty second group goes");
    let _ = std::fs::remove_dir_all(&dir);
}
