//! Editor groups, headless: split editors (several tabs of one file), up to four groups in a grid,
//! moving tabs between groups by command and by dragging, the focus commands, closing groups, and the
//! layout in the session.

use std::path::{Path, PathBuf};

use ccl::comctrls::{TabDragArgs, TabDragPhase};
use ccl::extra::TextPos;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::ExtCommand;
use final_forge::designer::ide::groups::{DropAt, Layout, Side};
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

fn files(tag: &str, names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let dir = std::env::temp_dir().join(format!("ccl_ide_groups_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let paths: Vec<PathBuf> = names.iter().map(|n| dir.join("src").join(n)).collect();
    for p in &paths {
        std::fs::write(p, format!("// {}\nfn f() {{}}\n", p.display())).unwrap();
    }
    (dir, paths)
}

fn open_all(app: &mut App, ide: Handle<Ide>, dir: &Path, paths: &[PathBuf]) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
    for p in paths {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, p, None));
        app.pump(2);
    }
}

fn doc(app: &App, ide: Handle<Ide>, name: &str, group: usize) -> usize {
    let order = app[ide].groups_in_order();
    (0..app[ide].docs.len())
        .find(|i| {
            app[ide].docs[*i].name() == name && app[ide].doc_group(app, *i) == Some(order[group])
        })
        .unwrap_or_else(|| panic!("{name} in group {group}"))
}

#[test]
fn split_editor_opens_the_same_file_in_a_new_group_and_the_text_is_shared() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("view", &["a.rs", "b.rs"]);
    open_all(&mut app, ide, &dir, &p);
    run(&mut app, ide, "Files.SplitRight");
    assert_eq!(app[ide].group_count(), 2);
    // b.rs is in both groups; a.rs only in the first.
    let (first, view) = (doc(&app, ide, "b.rs", 0), doc(&app, ide, "b.rs", 1));
    assert!(!app[ide].docs[first].view && app[ide].docs[view].view);
    assert_eq!(app[ide].docs.len(), 3);
    // The view is the active one.
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_doc(app))
        .unwrap()
        .unwrap();
    assert_eq!(active, view);
    // An edit in one shows in the other, as a small edit: the other keeps its caret.
    let (e1, e2) = (app[ide].docs[first].editor, app[ide].docs[view].editor);
    app[e1].set_caret(TextPos::new(1, 3), false);
    app.with_taken_as::<ccl::extra::CodeEdit, _>(e2, |app, e| {
        e.set_caret(TextPos::new(0, 0), false);
        e.insert_text(app, "// new line\n");
    });
    app.pump(6);
    assert_eq!(app[e1].text(), app[e2].text());
    assert!(app[e1].text().starts_with("// new line\n"));
    assert_eq!(
        app[e1].caret(),
        TextPos::new(2, 3),
        "the caret of the other view follows the lines inserted above it"
    );
    // Both are modified; saving one clears both.
    assert!(app[e1].modified() && app[e2].modified());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_doc(app, view));
    app.pump(2);
    assert!(!app[e1].modified() && !app[e2].modified());
    assert!(
        std::fs::read_to_string(&p[1])
            .unwrap()
            .starts_with("// new line\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_one_view_keeps_the_file_and_the_last_tab_of_a_group_closes_the_group() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("close", &["a.rs"]);
    open_all(&mut app, ide, &dir, &p);
    run(&mut app, ide, "Files.SplitDown");
    assert_eq!(app[ide].group_count(), 2);
    // An edit in the view, then close the view: nothing to ask, nothing lost.
    let view = doc(&app, ide, "a.rs", 1);
    let e = app[ide].docs[view].editor;
    app.with_taken_as::<ccl::extra::CodeEdit, _>(e, |app, e| e.insert_text(app, "x"));
    app.pump(6);
    let first = doc(&app, ide, "a.rs", 0);
    assert!(app[app[ide].docs[first].editor].text().starts_with('x'));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.close_doc(app, view, true))
            .unwrap()
    );
    app.pump(2);
    assert_eq!(
        app[ide].group_count(),
        1,
        "the group of the closed view goes"
    );
    assert_eq!(app[ide].docs.len(), 1);
    assert!(
        app[app[ide].docs[0].editor].modified(),
        "the file still has its unsaved edit"
    );
    // Closing the first tab while a view remains: the view takes over as the file's tab.
    run(&mut app, ide, "Files.SplitRight");
    let first = doc(&app, ide, "a.rs", 0);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.close_doc(app, first, true));
    app.pump(2);
    assert_eq!(app[ide].docs.len(), 1);
    assert!(
        !app[ide].docs[0].view,
        "the remaining tab is the file's tab now"
    );
    // (This project has no form: the first group has no tab left, so the file's group takes its place.)
    assert_eq!(app[ide].group_count(), 1, "no empty first group stays");
    assert_eq!(app[ide].doc_group(&app, 0), app[ide].editor_pages);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn up_to_four_groups_in_a_grid_and_no_fifth() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("grid", &["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"]);
    open_all(&mut app, ide, &dir, &p);
    run(&mut app, ide, "Files.SplitRight");
    run(&mut app, ide, "Files.SplitDown");
    run(&mut app, ide, "Files.SplitRight");
    assert_eq!(app[ide].group_count(), 4);
    let before = app[ide].docs.len();
    run(&mut app, ide, "Files.SplitRight");
    assert_eq!(app[ide].group_count(), 4, "at most four groups");
    // The fifth split shows the file in the next group instead.
    assert!(app[ide].docs.len() >= before);
    // Every group is on screen with some size, and none is wider than the window.
    app.sync();
    for g in app[ide].groups_in_order() {
        let c = app.control(g.id()).unwrap().ctl();
        assert!(c.width() > 0 && c.height() > 0, "{:?}", c.bounds());
    }
    let layout = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.groups_layout_text(app))
        .unwrap();
    let tree = Layout::decode(&layout).unwrap_or_else(|| panic!("{layout}"));
    assert_eq!(tree.leaves().len(), 4);
    // Equal sizes, then join them all.
    run(&mut app, ide, "Files.EqualGroups");
    run(&mut app, ide, "Files.JoinGroups");
    assert_eq!(app[ide].group_count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_focus_commands_walk_the_groups_and_the_active_one_gets_the_accent() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("focus", &["a.rs", "b.rs"]);
    open_all(&mut app, ide, &dir, &p);
    assert!(
        !app[app[ide].editor_pages.unwrap()].active_accent(),
        "no accent while there is one group"
    );
    run(&mut app, ide, "Files.MoveToNextGroup");
    let g = app[ide].groups_in_order();
    assert_eq!(g.len(), 2);
    assert!(
        app[g[1]].active_accent() && !app[g[0]].active_accent(),
        "the group that has the focus carries the accent"
    );
    run(&mut app, ide, "Files.FocusGroup1");
    assert_eq!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.active_group(app))
            .unwrap(),
        Some(g[0])
    );
    assert!(app[g[0]].active_accent() && !app[g[1]].active_accent());
    run(&mut app, ide, "Files.FocusOtherGroup");
    assert_eq!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.active_group(app))
            .unwrap(),
        Some(g[1])
    );
    run(&mut app, ide, "Files.FocusPreviousGroup");
    assert_eq!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.active_group(app))
            .unwrap(),
        Some(g[0])
    );
    // A group that is not there: nothing moves.
    run(&mut app, ide, "Files.FocusGroup4");
    assert_eq!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.active_group(app))
            .unwrap(),
        Some(g[0])
    );
    // Close Group closes its tabs and the group.
    run(&mut app, ide, "Files.FocusGroup2");
    run(&mut app, ide, "Files.CloseGroup");
    assert_eq!(app[ide].group_count(), 1);
    assert_eq!(app[ide].docs.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The middle of control `id` and a point `fx`, `fy` (0..1) inside it, in the form's coordinates.
fn point_in(app: &App, id: ComponentId, fx: f64, fy: f64) -> Point {
    let c = app.control(id).unwrap().ctl();
    let b = c.bounds();
    let at = c.parent().map_or(Point::new(b.left, b.top), |p| {
        app.client_to_form(p, Point::new(b.left, b.top))
    });
    Point::new(
        at.x + (b.width() as f64 * fx) as i32,
        at.y + (b.height() as f64 * fy) as i32,
    )
}

#[test]
fn dragging_a_tab_to_an_edge_splits_and_to_the_middle_moves() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("drag", &["a.rs", "b.rs", "c.rs"]);
    open_all(&mut app, ide, &dir, &p);
    app.sync();
    let first = app[ide].groups_in_order()[0];
    // The right edge of the only group: a new group on its right.
    let right = point_in(&app, first.id(), 0.95, 0.6);
    assert!(matches!(
        app[ide].editor_drop_target(&app, right),
        Some(DropAt::Edge {
            side: Side::Right,
            ..
        })
    ));
    let middle = point_in(&app, first.id(), 0.5, 0.6);
    assert!(matches!(
        app[ide].editor_drop_target(&app, middle),
        Some(DropAt::Middle { .. })
    ));
    let strip = point_in(&app, first.id(), 0.5, 0.0);
    assert!(matches!(
        app[ide].editor_drop_target(&app, strip),
        Some(DropAt::Strip { .. })
    ));
    let page = app[ide].docs[2].page.id();
    let drag = |app: &mut App, phase, pos| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.editor_tab_drag(
                app,
                &TabDragArgs {
                    phase,
                    page,
                    pos,
                    allow: true,
                },
            )
        });
        app.pump(2);
    };
    drag(&mut app, TabDragPhase::Begin, right);
    drag(&mut app, TabDragPhase::Move, right);
    drag(&mut app, TabDragPhase::Drop, right);
    assert_eq!(app[ide].group_count(), 2);
    assert_eq!(
        app[ide].doc_group(&app, 2),
        Some(app[ide].groups_in_order()[1]),
        "c.rs moved to the new group on the right"
    );
    // A tab dragged to the left edge of the second group: a group before it.
    app.sync();
    let second = app[ide].groups_in_order()[1];
    let left = point_in(&app, second.id(), 0.02, 0.6);
    // Its only tab cannot be split off itself (that would leave an empty group)...
    drag(&mut app, TabDragPhase::Begin, left);
    drag(&mut app, TabDragPhase::Drop, left);
    assert_eq!(
        app[ide].group_count(),
        2,
        "a group's only tab does not split from itself"
    );
    // ...but a tab of the first group dropped on the second group's middle moves there.
    let page_b = app[ide].docs[1].page.id();
    let mid2 = point_in(&app, second.id(), 0.5, 0.6);
    for phase in [TabDragPhase::Begin, TabDragPhase::Drop] {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.editor_tab_drag(
                app,
                &TabDragArgs {
                    phase,
                    page: page_b,
                    pos: mid2,
                    allow: true,
                },
            )
        });
        app.pump(2);
    }
    assert_eq!(app[ide].doc_group(&app, 1), Some(second));
    // Escape cancels: nothing moves.
    let page_a = app[ide].docs[0].page.id();
    for phase in [
        TabDragPhase::Begin,
        TabDragPhase::Move,
        TabDragPhase::Cancel,
    ] {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.editor_tab_drag(
                app,
                &TabDragArgs {
                    phase,
                    page: page_a,
                    pos: mid2,
                    allow: true,
                },
            )
        });
    }
    assert_eq!(app[ide].doc_group(&app, 0), app[ide].editor_pages);
    assert!(!app[ide].editor_drag_active());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_a_tab_within_its_strip_reorders_the_tabs() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = files("reorder", &["a.rs", "b.rs", "c.rs"]);
    open_all(&mut app, ide, &dir, &p);
    app.sync();
    let group = app[ide].groups_in_order()[0];
    let names = |app: &App| -> Vec<String> {
        let pages = app[group].pages(app);
        pages
            .iter()
            .filter_map(|pg| {
                app[ide]
                    .docs
                    .iter()
                    .find(|d| d.page.id() == *pg)
                    .map(|d| d.name().to_string())
            })
            .collect()
    };
    let before = names(&app);
    assert_eq!(before.len(), 3, "{before:?}");
    // The last tab dragged to the left end of the strip goes first.
    let last = app[group].pages(&app).into_iter().last().unwrap();
    let strip_left = point_in(&app, group.id(), 0.0, 0.0);
    let strip_left = Point::new(strip_left.x + 2, strip_left.y + 4);
    for phase in [TabDragPhase::Begin, TabDragPhase::Move, TabDragPhase::Drop] {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.editor_tab_drag(
                app,
                &TabDragArgs {
                    phase,
                    page: last,
                    pos: strip_left,
                    allow: true,
                },
            )
        });
        app.pump(2);
    }
    let after = names(&app);
    assert_eq!(after.len(), 3);
    assert_eq!(
        after[0], before[2],
        "the dragged tab is first now: {before:?} -> {after:?}"
    );
    assert_eq!(
        app[ide].group_count(),
        1,
        "a reorder does not split the group"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_groups_and_their_tabs_come_back_with_the_session() {
    final_forge::register_languages();
    let (dir, p) = files("session", &["a.rs", "b.rs", "c.rs"]);
    let settings = dir.join("settings.txt");
    {
        let (mut app, ide) = ide();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
        open_all(&mut app, ide, &dir, &p);
        // c.rs to a second group beside; b.rs shown in a third, under the second (the same file as in the first).
        run(&mut app, ide, "Files.MoveToNextGroup");
        let second = app[ide].groups_in_order()[1];
        let b = (0..3).find(|i| app[ide].docs[*i].name() == "b.rs").unwrap();
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            let n = i.split_group(app, second, true, false).unwrap();
            i.open_view(app, b, n);
        });
        app.pump(4);
        assert_eq!(app[ide].group_count(), 3);
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.feature_event(app, &final_forge::designer::ide::IdeEvent::Shutdown)
        });
    }
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    app.pump(4);
    assert_eq!(app[ide].group_count(), 3, "the groups are back");
    let mut by_group: Vec<Vec<String>> = vec![Vec::new(); 3];
    for i in 0..app[ide].docs.len() {
        let order = app[ide].groups_in_order();
        let g = order
            .iter()
            .position(|h| Some(*h) == app[ide].doc_group(&app, i))
            .unwrap();
        by_group[g].push(app[ide].docs[i].name());
    }
    for g in &mut by_group {
        g.sort();
    }
    assert_eq!(by_group[0], ["a.rs", "b.rs"]);
    assert_eq!(by_group[1], ["c.rs"]);
    assert_eq!(
        by_group[2],
        ["b.rs"],
        "the same file in two groups is two tabs again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_commands_are_in_the_view_menu_and_the_palette() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let list = app[ide].command_list();
    for id in [
        "Files.SplitRight",
        "Files.SplitDown",
        "Files.MoveToNextGroup",
        "Files.MoveToPreviousGroup",
        "Files.FocusOtherGroup",
        "Files.FocusPreviousGroup",
        "Files.EqualGroups",
        "Files.JoinGroups",
        "Files.CloseGroup",
        "Files.FocusGroup1",
        "Files.FocusGroup2",
        "Files.FocusGroup3",
        "Files.FocusGroup4",
    ] {
        assert!(
            list.iter()
                .any(|c| c.cmd == IdeCommand::Ext(ExtCommand(id))),
            "{id}"
        );
    }
    let split = list
        .iter()
        .find(|c| c.cmd == IdeCommand::Ext(ExtCommand("Files.SplitDown")))
        .unwrap();
    assert!(split.item.is_some(), "Split Editor Down is a menu item");
}

// ---- the designer in a group of its own ------------------------------------------------------

/// A project with a form (`form1.rfm` + `form1.rs`), the form loaded and a code file open.
fn form_dir(tag: &str) -> PathBuf {
    let (dir, _) = files(tag, &["main.rs"]);
    std::fs::write(dir.join("src/form1.rfm"), "object Form1: Form\n  Left = 0\n  Top = 0\n  Width = 400\n  Height = 300\n  Caption = 'Form1'\n  object Button1: Button\n    Left = 20\n    Top = 20\n    Width = 80\n    Height = 24\n    Caption = 'Go'\n  end\nend\n").unwrap();
    std::fs::write(dir.join("src/form1.rs"), "// unit\nfn f() {}\n").unwrap();
    dir
}

fn open_form(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i
            .load(app, &dir.join("src/form1.rfm").to_string_lossy()))
            .unwrap()
    );
    app.pump(2);
}

fn group_of(app: &App, ide: Handle<Ide>, page: ComponentId) -> usize {
    let order = app[ide].groups_in_order();
    let g = app[ide]
        .group_of_page(app, page)
        .expect("a page in a group");
    order.iter().position(|h| *h == g).unwrap()
}

fn tab_visible(app: &App, id: ComponentId) -> bool {
    app.get::<ccl::comctrls::TabSheet>(id)
        .is_some_and(|t| t.tab_visible())
}

#[test]
fn the_design_page_moves_to_a_group_beside_the_code_and_back_without_duplicating() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = form_dir("dmove");
    open_form(&mut app, ide, &dir);
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let (design, rfm) = (
        app[ide].design_page.unwrap().id(),
        app[ide].rfm_page.unwrap().id(),
    );
    // Design active: Move Editor to Next Group makes a group on its right and moves the page there.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    run(&mut app, ide, "Files.MoveToNextGroup");
    assert_eq!(app[ide].group_count(), 2);
    assert_eq!(group_of(&app, ide, design), 1, "the Design page moved");
    assert_eq!(
        group_of(&app, ide, rfm),
        1,
        "the form text follows the Design page"
    );
    assert_eq!(
        group_of(&app, ide, app[ide].docs[0].page.id()),
        0,
        "the code stays in the first group"
    );
    // One Design page only, still with its canvas, shown in the new group.
    app.sync();
    assert!(app.is_showing(design) && app.is_showing(app[ide].host.unwrap().id()));
    assert!(app[ide].design_group(&app) == Some(app[ide].groups_in_order()[1]));
    // The structure and the inspector still follow the form.
    assert!(app[app[ide].structure.unwrap()].items().count() >= 2);
    // Back: Move Editor to Previous Group.
    run(&mut app, ide, "Files.MoveToPreviousGroup");
    assert_eq!(group_of(&app, ide, design), 0);
    assert_eq!(app[ide].group_count(), 1, "the emptied group closed");
    // Split Editor Down with Design active: designer in the bottom group.
    run(&mut app, ide, "Files.SplitDown");
    assert_eq!(app[ide].group_count(), 2);
    assert_eq!(group_of(&app, ide, design), 1);
    let order = app[ide].groups_in_order();
    app.sync();
    let (top, bottom) = (app[order[0]].ctl.top(), app[order[1]].ctl.top());
    assert!(bottom > top, "stacked: the designer's group is under");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_the_design_tab_to_an_edge_splits_like_a_code_tab() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = form_dir("ddrag");
    open_form(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &dir.join("src/main.rs"), None)
    });
    app.sync();
    let design = app[ide].design_page.unwrap().id();
    let first = app[ide].groups_in_order()[0];
    let right = point_in(&app, first.id(), 0.95, 0.6);
    assert!(matches!(
        app[ide].editor_drop_target(&app, right),
        Some(DropAt::Edge {
            side: Side::Right,
            ..
        })
    ));
    let drag = |app: &mut App, phase, pos| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.editor_tab_drag(
                app,
                &TabDragArgs {
                    phase,
                    page: design,
                    pos,
                    allow: true,
                },
            )
        });
        app.pump(2);
    };
    drag(&mut app, TabDragPhase::Begin, right);
    drag(&mut app, TabDragPhase::Move, right);
    drag(&mut app, TabDragPhase::Drop, right);
    assert_eq!(app[ide].group_count(), 2);
    assert_eq!(group_of(&app, ide, design), 1);
    // A second drag of the same page onto the first group's tab strip brings it back.
    app.sync();
    let strip = point_in(&app, app[ide].groups_in_order()[0].id(), 0.9, 0.0);
    drag(&mut app, TabDragPhase::Begin, strip);
    drag(&mut app, TabDragPhase::Drop, strip);
    assert_eq!(group_of(&app, ide, design), 0);
    assert_eq!(app[ide].group_count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn show_code_beside_designer_opens_the_unit_in_a_group_and_handlers_go_there() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = form_dir("dbeside");
    open_form(&mut app, ide, &dir);
    run(&mut app, ide, "Files.CodeBeside");
    app.pump(2);
    assert!(app[ide].code_beside);
    assert_eq!(app[ide].group_count(), 2);
    assert_eq!(app[ide].docs.len(), 1);
    let unit = app[ide].docs[0].page.id();
    let design = app[ide].design_page.unwrap().id();
    assert_ne!(
        group_of(&app, ide, unit),
        group_of(&app, ide, design),
        "the unit is beside the designer"
    );
    assert_eq!(
        group_of(&app, ide, design),
        0,
        "the designer stays on the left"
    );
    // A double click on Button1 writes its handler in the code beside it.
    let root = app[ide].design_root.unwrap();
    let b1 = final_forge::designer::inspector::tree(&app, root)
        .into_iter()
        .find(|r| r.name == "Button1")
        .unwrap()
        .id;
    let surface = app[ide].surface.unwrap();
    app.with_taken_as::<final_forge::designer::DesignSurface, _>(surface, |app, s| {
        s.select_one(app, b1)
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.default_event(app));
    app.pump(4);
    let editor = app[ide].docs[0].editor;
    assert!(
        app[editor].text().contains("button1_click"),
        "{}",
        app[editor].text()
    );
    assert_eq!(app[ide].group_count(), 2, "no third group");
    assert_ne!(
        group_of(&app, ide, app[ide].docs[0].page.id()),
        group_of(&app, ide, design)
    );
    // It persists in the session and Reset/Join restores one group.
    run(&mut app, ide, "Files.CodeBeside");
    assert!(!app[ide].code_beside);
    assert_eq!(app[ide].group_count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_things_with_the_designer_in_another_group_leaves_no_empty_group() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = form_dir("dclose");
    open_form(&mut app, ide, &dir);
    let main = dir.join("src/main.rs");
    let design = app[ide].design_page.unwrap().id();
    // Designer beside code, then Close All: code tabs go, one group with the designer is left.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    run(&mut app, ide, "Files.MoveToNextGroup");
    assert_eq!(app[ide].group_count(), 2);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseAll));
    app.pump(2);
    assert_eq!(
        app[ide].group_count(),
        1,
        "the group of the code closed (the designer took its place)"
    );
    assert_eq!(group_of(&app, ide, app[ide].rfm_page.unwrap().id()), 0);
    assert!(app.is_showing(design) && tab_visible(&app, design));
    // Closing the only code tab of the first group while the designer is on the right.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    run(&mut app, ide, "Files.MoveToNextGroup");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.close_doc(app, 0, false));
    app.pump(2);
    assert_eq!(app[ide].group_count(), 1);
    assert_eq!(group_of(&app, ide, design), 0);
    assert!(app.is_showing(design));
    // Close Project with the designer in the second group.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    run(&mut app, ide, "Files.MoveToNextGroup");
    assert_eq!(app[ide].group_count(), 2);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    app.pump(2);
    assert_eq!(app[ide].group_count(), 1, "no empty group stays");
    assert!(!app.is_showing(design) && !tab_visible(&app, design));
    assert!(app.is_showing(app[ide].empty_editor.unwrap().id()));
    // A new form brings the designer back in the first group.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::New));
    app.pump(2);
    assert!(app.is_showing(design) && group_of(&app, ide, design) == 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_designer_group_comes_back_with_the_session_and_join_brings_it_home() {
    final_forge::register_languages();
    let dir = form_dir("dsession");
    let settings = dir.join("settings.txt");
    let main = dir.join("src/main.rs");
    {
        let (mut app, ide) = ide();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
        open_form(&mut app, ide, &dir);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
        run(&mut app, ide, "Files.MoveToNextGroup");
        assert_eq!(app[ide].group_count(), 2);
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.feature_event(app, &final_forge::designer::ide::IdeEvent::Shutdown)
        });
    }
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    app.pump(4);
    let design = app[ide].design_page.unwrap().id();
    assert_eq!(app[ide].group_count(), 2, "the groups are back");
    assert_eq!(
        group_of(&app, ide, design),
        1,
        "the designer is in the group it was in"
    );
    assert_eq!(group_of(&app, ide, app[ide].rfm_page.unwrap().id()), 1);
    // Reset Window Layout is one group again.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.reset_layout(app));
    assert_eq!(app[ide].group_count(), 1);
    assert_eq!(group_of(&app, ide, design), 0);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.move_page_to_neighbour_group(app, design, true)
    });
    assert_eq!(app[ide].group_count(), 2);
    // Join Groups brings every page, the designer's too, into the first group.
    run(&mut app, ide, "Files.JoinGroups");
    assert_eq!(app[ide].group_count(), 1);
    assert_eq!(group_of(&app, ide, design), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_form_designer_menu_has_show_code_beside_designer() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let list = app[ide].command_list();
    let c = list
        .iter()
        .find(|c| c.cmd == IdeCommand::Ext(ExtCommand("Files.CodeBeside")))
        .expect("the command");
    assert!(c.item.is_some(), "a menu item in View > Form Designer");
}
