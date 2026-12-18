//! Maximize Editor, headless with real mouse events: a double-click on an editor tab hides the
//! docks, the splitters and the bottom pane so the editor fills the window (menu, tool bar, status
//! bar and the tab strip stay), a second one restores the layout exactly, with split editor groups
//! the clicked group fills the area, the Options setting turns it off, and a click followed by a
//! drag is not a double click.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{self, ExtCommand};
use final_forge::designer::ide::{Ide, IdeCommand};

fn ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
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
    app.pump(3);
}

fn project(tag: &str, names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let dir = std::env::temp_dir().join(format!("ccl_ide_maxed_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let paths: Vec<PathBuf> = names.iter().map(|n| dir.join("src").join(n)).collect();
    for p in &paths {
        std::fs::write(p, "fn f() {}\n").unwrap();
    }
    (dir, paths)
}

fn open(app: &mut App, ide: Handle<Ide>, dir: &Path, paths: &[PathBuf]) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
    for p in paths {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, p, None));
        app.pump(2);
    }
    app.pump(3);
}

/// The tab of document `i` in the form's coordinates: the point `fx` (0..1) along it.
fn tab_point(app: &App, ide: Handle<Ide>, i: usize, fx: f64) -> Point {
    tab_point_at(app, ide, i, fx, 0)
}

/// `dx` pixels from the tab's right end when `fx` is 1.
fn tab_point_at(app: &App, ide: Handle<Ide>, i: usize, fx: f64, dx: i32) -> Point {
    let pc = app[ide].doc_group(app, i).unwrap();
    let sheet = app[ide].docs[i].page.id();
    let r = app[pc]
        .tab_rects(app, app.metrics())
        .into_iter()
        .find(|t| t.0 == sheet)
        .unwrap()
        .1;
    let o = app[pc].client_origin();
    let x = r.left + (r.width() as f64 * fx) as i32 + dx;
    app.client_to_form(pc.id(), Point::new(x - o.x, (r.top + r.bottom) / 2 - o.y))
}

fn click(app: &mut App, ide: Handle<Ide>, p: Point) {
    let (none, left) = (ShiftState::empty(), MouseButton::Left);
    app.mouse_down(ide.id(), left, none, p);
    app.mouse_up(ide.id(), left, none, p);
    app.pump(2);
}

/// Two presses within the double-click time, messages processed between (GTK's order: press,
/// release, then the double click event).
fn double_click(app: &mut App, ide: Handle<Ide>, p: Point) {
    click(app, ide, p);
    app.dbl_click(ide.id(), p);
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), p);
    app.pump(3);
}

/// The group's rectangle in the form's coordinates.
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

/// The window's panels, splitters and tab strips: rectangle and whether visible (not the scroll
/// bars inside the lists, which follow their content, nor the pages of the tab strips).
fn snapshot(app: &App, ide: Handle<Ide>) -> Vec<(ComponentId, Rect, bool)> {
    let mut all = Vec::new();
    for id in app.descendants(ide.id()) {
        if let Some(c) = app.control(id).filter(|_| {
            app.get_dyn(id).is_some_and(|d| {
                matches!(
                    d.class_name(),
                    "Panel" | "Splitter" | "PageControl" | "ToolBar" | "StatusBar"
                )
            })
        }) {
            all.push((id, rect_of(app, id), c.ctl().visible()));
        }
    }
    all
}

fn pane_state(app: &App, ide: Handle<Ide>) -> Vec<bool> {
    app[ide]
        .panes()
        .iter()
        .map(|p| app[ide].pane_visible(app, &p.id))
        .collect()
}

fn showing(app: &App, id: ComponentId) -> bool {
    app.is_showing(id)
}

#[test]
fn double_click_on_a_tab_maximizes_the_editor_and_again_restores_it_exactly() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = project("one", &["a.rs", "b.rs"]);
    open(&mut app, ide, &dir, &p);
    let group = app[ide].doc_group(&app, 0).unwrap();
    let (before_panes, before_rect) = (pane_state(&app, ide), rect_of(&app, group.id()));
    let bottom = app[ide].bottom_pages.unwrap();
    let bottom_rect = rect_of(&app, bottom.id());
    let every_control = snapshot(&app, ide);
    assert!(before_panes.iter().any(|v| *v));
    let form_w = app[ide].form.ctl.width();
    assert!(
        before_rect.left > 0 && before_rect.right < form_w,
        "docks beside the editor: {before_rect:?}"
    );

    let at = tab_point(&app, ide, 1, 0.3);

    double_click(&mut app, ide, at);
    assert!(app[ide].editor_maximized() && !app[ide].zen_mode());
    assert!(
        app[ide]
            .panes()
            .iter()
            .all(|p| !app[ide].pane_visible(&app, &p.id)),
        "every tool window is hidden"
    );
    assert!(!showing(&app, bottom.id()), "the bottom pane is hidden");
    let r = rect_of(&app, group.id());
    assert_eq!(
        (r.left, r.right),
        (0, form_w),
        "no dock, splitter or margin beside the editor: {r:?} in {form_w}"
    );
    // The menu bar, tool bar and status bar stay; so does the tab strip.
    assert!(
        showing(&app, app[ide].toolbar.unwrap().id())
            && showing(&app, app[ide].status.unwrap().id())
    );
    assert!(showing(&app, group.id()) && app[group].tab_rects(&app, app.metrics()).len() >= 2);
    let menu = app[ide].form.menu().unwrap();
    assert!(
        app.menu_entries(menu)
            .into_iter()
            .any(|e| e.path == "View/Maximize Editor" && e.checked)
    );

    // Another tab: the editor stays maximized.
    let at = tab_point(&app, ide, 0, 0.3);
    click(&mut app, ide, at);
    assert!(app[ide].editor_maximized());
    assert_eq!(app[group].active_page(), Some(app[ide].docs[0].page.id()));
    // Not the close box, not the strip's empty space.
    // (The close box is at the tab's right end; the empty space is past the last tab.)
    let at = tab_point(&app, ide, 0, 0.3);
    double_click(&mut app, ide, at);
    assert!(
        !app[ide].editor_maximized(),
        "a double click on any tab restores"
    );
    assert_eq!(pane_state(&app, ide), before_panes);
    assert_eq!(
        rect_of(&app, group.id()),
        before_rect,
        "the editor has its old size"
    );
    assert_eq!(
        rect_of(&app, bottom.id()),
        bottom_rect,
        "the bottom pane has its old size"
    );
    let now = snapshot(&app, ide);
    let changed: Vec<_> = every_control
        .iter()
        .filter(|b| now.iter().find(|n| n.0 == b.0).is_none_or(|n| n != *b))
        .map(|b| {
            (
                b.0,
                b.1,
                b.2,
                now.iter().find(|n| n.0 == b.0).map(|n| (n.1, n.2)),
            )
        })
        .collect();
    assert!(
        changed.is_empty(),
        "every control is back where it was: {changed:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn close_box_empty_strip_space_and_drags_do_not_toggle() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = project("miss", &["a.rs", "b.rs", "c.rs"]);
    open(&mut app, ide, &dir, &p);
    let group = app[ide].doc_group(&app, 0).unwrap();
    // The empty space at the strip's right end.
    let space = {
        let o = app[group].client_origin();
        app.client_to_form(
            group.id(),
            Point::new(app[group].ctl.width() - 4 - o.x - 40, 8 - o.y),
        )
    };
    double_click(&mut app, ide, space);
    assert!(!app[ide].editor_maximized(), "empty strip space");
    // A click, then a press-and-drag: no double click event, no toggle.
    let from = tab_point(&app, ide, 1, 0.3);
    click(&mut app, ide, from);
    let (none, left) = (ShiftState::empty(), MouseButton::Left);
    app.mouse_down(ide.id(), left, none, from);
    app.mouse_move(ide.id(), none, Point::new(from.x + 4, from.y));
    app.mouse_move(ide.id(), none, Point::new(from.x + 60, from.y));
    app.mouse_up(ide.id(), left, none, Point::new(from.x + 60, from.y));
    app.pump(3);
    assert!(!app[ide].editor_maximized(), "click then drag");
    // The close box: the tab closes, nothing maximizes.
    let n = app[ide].docs.len();
    let last = app[ide].docs.len() - 1;
    let at = tab_point_at(&app, ide, last, 1.0, -7);
    double_click(&mut app, ide, at);
    assert!(!app[ide].editor_maximized(), "close box");
    assert!(app[ide].docs.len() < n, "the close box closed the tab");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_option_turns_the_double_click_off() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = project("opt", &["a.rs"]);
    open(&mut app, ide, &dir, &p);
    assert!(app[ide].tab_dblclick_maximizes());
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(
            app,
            final_forge::designer::ide::layout::SET_DBLCLICK,
            "false",
        )
    });
    let before = pane_state(&app, ide);
    let at = tab_point(&app, ide, 0, 0.3);
    double_click(&mut app, ide, at);
    assert!(!app[ide].editor_maximized());
    assert_eq!(pane_state(&app, ide), before);
    // The command still works.
    run(&mut app, ide, "View.MaximizeEditor");
    assert!(app[ide].editor_maximized());
    run(&mut app, ide, "View.MaximizeEditor");
    assert!(!app[ide].editor_maximized());
    assert_eq!(pane_state(&app, ide), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn split_groups_the_clicked_group_fills_the_area_and_restores() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = project("split", &["a.rs", "b.rs"]);
    open(&mut app, ide, &dir, &p);
    run(&mut app, ide, "Files.SplitRight");
    assert_eq!(app[ide].group_count(), 2);
    let groups = app[ide].groups_in_order();
    let before: Vec<Rect> = groups.iter().map(|g| rect_of(&app, g.id())).collect();
    let in_second = (0..app[ide].docs.len())
        .find(|i| app[ide].doc_group(&app, *i) == Some(groups[1]))
        .unwrap();
    let form_w = app[ide].form.ctl.width();
    let at = tab_point(&app, ide, in_second, 0.3);
    double_click(&mut app, ide, at);
    assert!(app[ide].editor_maximized());
    assert!(!showing(&app, groups[0].id()), "the other group is hidden");
    let r = rect_of(&app, groups[1].id());
    assert_eq!((r.left, r.right), (0, form_w), "{r:?}");
    let at = tab_point(&app, ide, in_second, 0.3);
    double_click(&mut app, ide, at);
    assert!(!app[ide].editor_maximized());
    assert!(showing(&app, groups[0].id()) && showing(&app, groups[1].id()));
    let after: Vec<Rect> = groups.iter().map(|g| rect_of(&app, g.id())).collect();
    assert_eq!(before, after, "the split proportions are as they were");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn showing_a_tool_window_restores_the_layout_and_shows_it() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, p) = project("tool", &["a.rs"]);
    open(&mut app, ide, &dir, &p);
    let before = pane_state(&app, ide);
    run(&mut app, ide, "View.MaximizeEditor");
    assert!(app[ide].editor_maximized());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "output"));
    app.pump(3);
    assert!(!app[ide].editor_maximized());
    assert!(app[ide].pane_visible(&app, "output") && before.iter().filter(|v| **v).count() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zen_and_maximize_editor_do_not_mix() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let before = pane_state(&app, ide);
    run(&mut app, ide, "View.MaximizeEditor");
    run(&mut app, ide, "View.ZenMode");
    assert!(app[ide].zen_mode() && !app[ide].editor_maximized());
    run(&mut app, ide, "View.MaximizeEditor");
    assert!(!app[ide].editor_maximized(), "Zen is on: no change");
    run(&mut app, ide, "View.ZenMode");
    assert_eq!(pane_state(&app, ide), before);
}

#[test]
fn split_bottom_tool_groups_come_back_as_they_were() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.show_page(app, "output");
        i.show_page(app, "problems");
        i.tool_move_to_new_group(app, "output", final_forge::dock::Side::Right);
    });
    app.pump(3);
    assert_eq!(app[ide].tool_group_count(), 2);
    let (text, rects) = (
        app.with_taken_as::<Ide, _>(ide, |app, i| i.tool_layout_text(app))
            .unwrap(),
        snapshot(&app, ide),
    );
    run(&mut app, ide, "View.MaximizeEditor");
    run(&mut app, ide, "View.MaximizeEditor");
    assert_eq!(app[ide].tool_group_count(), 2, "both groups are back");
    // The groups, their windows and active tabs (the split's share may differ by a pixel).
    let again = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.tool_layout_text(app))
        .unwrap();
    let groups = |t: &str| {
        t.split('|')
            .filter(|p| !p.starts_with("T="))
            .collect::<Vec<_>>()
            .join("|")
    };
    assert_eq!(groups(&again), groups(&text));
    assert_eq!(snapshot(&app, ide).len(), rects.len());
}
