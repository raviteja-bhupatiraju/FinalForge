//! Files and folders dropped on the IDE window, headless: the widgetset's `DropFiles` input event goes
//! through the application to the IDE form, which opens files in editor tabs (in the group under the
//! pointer), asks before opening many, asks what to do with a folder when a project is open, and
//! opens it plainly when none is.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetset::InputEvent;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{self, ExtCommand};
use final_forge::designer::ide::{Ide, IdeCommand};

/// An IDE whose message dialogs are answered `answer`.
fn ide(answer: Option<ModalResult>) -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.prompt_answer = answer;
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn project(tag: &str, files: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let dir = std::env::temp_dir().join(format!("ccl_ide_drop_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let paths: Vec<PathBuf> = files.iter().map(|n| dir.join("src").join(n)).collect();
    for p in &paths {
        std::fs::write(p, "fn f() {}\n").unwrap();
    }
    (dir, paths)
}

/// The widgetset's drop event for `names` at `pos`.
fn drop_on(app: &mut App, ide: Handle<Ide>, names: &[&Path], pos: Point) {
    app.handle_input(InputEvent::DropFiles {
        form: ide.id(),
        files: names.iter().map(|p| p.display().to_string()).collect(),
        pos,
    });
    app.pump(3);
}

fn open_names(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide].docs.iter().map(|d| d.name()).collect()
}

#[test]
fn a_dropped_file_opens_in_an_editor_tab() {
    final_forge::register_languages();
    let (mut app, ide) = ide(None);
    let (dir, p) = project("one", &["a.rs"]);
    drop_on(&mut app, ide, &[&p[0]], Point::new(400, 300));
    assert_eq!(open_names(&app, ide), vec!["a.rs"]);
    // Dropped again: the tab is the same one.
    drop_on(&mut app, ide, &[&p[0]], Point::new(400, 300));
    assert_eq!(app[ide].docs.len(), 1);
    // Names that are not there open nothing, and say so.
    drop_on(&mut app, ide, &[&dir.join("gone.rs")], Point::new(400, 300));
    assert_eq!(app[ide].docs.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn several_dropped_files_all_open() {
    final_forge::register_languages();
    let (mut app, ide) = ide(None);
    let (dir, p) = project("many", &["a.rs", "b.rs", "c.rs"]);
    let refs: Vec<&Path> = p.iter().map(PathBuf::as_path).collect();
    drop_on(&mut app, ide, &refs, Point::new(400, 300));
    assert_eq!(open_names(&app, ide), vec!["a.rs", "b.rs", "c.rs"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn more_than_twenty_files_ask_first() {
    final_forge::register_languages();
    let names: Vec<String> = (0..25).map(|i| format!("f{i}.rs")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    // "No": nothing opens.
    let (mut app, ide) = ide(Some(ModalResult::No));
    let (dir, p) = project("cap_no", &refs);
    let paths: Vec<&Path> = p.iter().map(PathBuf::as_path).collect();
    drop_on(&mut app, ide, &paths, Point::new(400, 300));
    assert!(
        app[ide].docs.is_empty(),
        "declined: {:?}",
        open_names(&app, ide)
    );
    // "Yes": all of them.
    let (mut app, ide) = self::ide(Some(ModalResult::Yes));
    drop_on(&mut app, ide, &paths, Point::new(400, 300));
    assert_eq!(app[ide].docs.len(), 25);
    // Exactly twenty need no question: even a "No" opens them.
    let (mut app, ide) = self::ide(Some(ModalResult::No));
    drop_on(&mut app, ide, &paths[..20], Point::new(400, 300));
    assert_eq!(app[ide].docs.len(), 20);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dropped_folder_opens_as_the_project_when_none_is_open() {
    final_forge::register_languages();
    // Dialog answers say "Cancel" to anything asked: nothing should be asked.
    let (mut app, ide) = ide(Some(ModalResult::Cancel));
    let (dir, _) = project("fresh", &["a.rs"]);
    drop_on(&mut app, ide, &[&dir], Point::new(400, 300));
    assert_eq!(app[ide].project_root(), Some(dir.as_path()));
    // A folder that holds no project opens as a plain folder.
    let (mut app, ide) = self::ide(Some(ModalResult::Cancel));
    let plain = std::env::temp_dir().join(format!("ccl_ide_drop_plain_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&plain);
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("notes.txt"), "x").unwrap();
    drop_on(&mut app, ide, &[&plain], Point::new(400, 300));
    assert_eq!(app[ide].project_root(), Some(plain.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&plain);
}

#[test]
fn a_dropped_folder_with_a_project_open_is_added_or_opened_as_asked() {
    final_forge::register_languages();
    let (a, _) = project("fa", &["a.rs"]);
    let (b, _) = project("fb", &["b.rs"]);
    // "No": added to the workspace beside the project.
    let (mut app, ide) = ide(Some(ModalResult::No));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a));
    drop_on(&mut app, ide, &[&b], Point::new(400, 300));
    assert_eq!(app[ide].roots().len(), 2);
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    // "Cancel": nothing happens.
    let (mut app, ide) = self::ide(Some(ModalResult::Cancel));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a));
    drop_on(&mut app, ide, &[&b], Point::new(400, 300));
    assert_eq!(app[ide].roots().len(), 1);
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    // "Yes": the project changes.
    let (mut app, ide) = self::ide(Some(ModalResult::Yes));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a));
    drop_on(&mut app, ide, &[&b], Point::new(400, 300));
    assert_eq!(app[ide].project_root(), Some(b.as_path()));
    assert_eq!(app[ide].roots().len(), 1);
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
}

/// The control's rectangle in the form's coordinates.
fn rect_of(app: &App, id: ComponentId) -> Rect {
    let c = app.control(id).unwrap().ctl();
    let o = c.parent().map_or(Point::new(0, 0), |p| {
        app.client_to_form(p, Point::new(0, 0))
    });
    Rect::new(
        o.x + c.left(),
        o.y + c.top(),
        o.x + c.left() + c.width(),
        o.y + c.top() + c.height(),
    )
}

#[test]
fn a_file_dropped_over_an_editor_group_opens_there() {
    final_forge::register_languages();
    let (mut app, ide) = ide(None);
    let (dir, p) = project("groups", &["a.rs", "b.rs", "c.rs"]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    for f in &p[..2] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, f, None));
        app.pump(2);
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Files.SplitRight")))
    });
    app.pump(2);
    let groups = app[ide].groups_in_order();
    assert_eq!(groups.len(), 2);
    // The second group (the split) is the active one; drop over the first.
    let r = rect_of(&app, groups[0].id());
    let center = Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    drop_on(&mut app, ide, &[&p[2]], center);
    let c = (0..app[ide].docs.len())
        .find(|i| app[ide].docs[*i].name() == "c.rs")
        .expect("c.rs opened");
    assert_eq!(app[ide].doc_group(&app, c), Some(groups[0]));
    // And over the second group: there.
    let (dir2, q) = project("groups2", &["d.rs"]);
    let r = rect_of(&app, groups[1].id());
    let center = Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    drop_on(&mut app, ide, &[&q[0]], center);
    let d = (0..app[ide].docs.len())
        .find(|i| app[ide].docs[*i].name() == "d.rs")
        .expect("d.rs opened");
    assert_eq!(app[ide].doc_group(&app, d), Some(groups[1]));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn the_ide_window_accepts_file_drops() {
    let (app, ide) = ide(None);
    assert!(
        ccl::forms::FormAccess::form(&app[ide]).allow_drop_files(),
        "the widgetset only offers the window to the desktop when it allows drops"
    );
}
