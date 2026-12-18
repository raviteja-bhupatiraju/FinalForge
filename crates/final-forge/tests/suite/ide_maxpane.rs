//! Maximize a tool window, headless with real mouse events: a double click on a tab of the
//! bottom pane, the left dock or the right dock (or on the strip's empty part, or the button at
//! its end) lets that dock fill the work area, a second one restores the layout exactly; only
//! one window is maximized; opening a file, closing the window, Reset Window Layout, Maximize
//! Editor and Zen mode give the layout back (or take over); the maximized state is not saved.

use std::path::PathBuf;

use ccl::comctrls::PageControl;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{self, ExtCommand, maxeditor};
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

fn project(tag: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("ccl_ide_maxpane_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let file = dir.join("src").join("a.rs");
    std::fs::write(&file, "fn f() {}\n").unwrap();
    (dir, file)
}

fn click(app: &mut App, ide: Handle<Ide>, p: Point) {
    let (none, left) = (ShiftState::empty(), MouseButton::Left);
    app.mouse_down(ide.id(), left, none, p);
    app.mouse_up(ide.id(), left, none, p);
    app.pump(2);
}

fn double_click(app: &mut App, ide: Handle<Ide>, p: Point) {
    click(app, ide, p);
    app.dbl_click(ide.id(), p);
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), p);
    app.pump(3);
}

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

/// The snapshot once the layout has stopped changing: opening a project starts a worker that
/// looks for its Git repository, and when it answers (a few milliseconds to a second later,
/// depending on the machine) the Source Control pane swaps its "looking" page for "not in a
/// repository". That is not what these tests are about, so it is waited for.
fn settled_snapshot(app: &mut App, ide: Handle<Ide>) -> Vec<(ComponentId, Rect, bool)> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let (mut last, mut since) = (snapshot(app, ide), std::time::Instant::now());
    while std::time::Instant::now() < end && since.elapsed() < std::time::Duration::from_millis(600)
    {
        app.pump(2);
        std::thread::sleep(std::time::Duration::from_millis(50));
        let now = snapshot(app, ide);
        if now != last {
            (last, since) = (now, std::time::Instant::now());
        }
    }
    last
}

fn pane_state(app: &App, ide: Handle<Ide>) -> Vec<bool> {
    app[ide]
        .panes()
        .iter()
        .map(|p| app[ide].pane_visible(app, &p.id))
        .collect()
}

/// A point on pane `id`'s tab, in the form's coordinates.
fn tab_of(app: &App, ide: Handle<Ide>, id: &str) -> (Handle<PageControl>, Point) {
    let pane = app[ide]
        .panes()
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .clone();
    let pc = app[ide].pane_strip(pane.place).unwrap();
    let r = app[pc]
        .tab_rects(app, app.metrics())
        .into_iter()
        .find(|t| t.0 == pane.sheet)
        .unwrap()
        .1;
    let o = app[pc].client_origin();
    (
        pc,
        app.client_to_form(
            pc.id(),
            Point::new(r.left + r.width() / 3 - o.x, (r.top + r.bottom) / 2 - o.y),
        ),
    )
}

fn same_layout(app: &App, ide: Handle<Ide>, before: &[(ComponentId, Rect, bool)], what: &str) {
    let now = snapshot(app, ide);
    let changed: Vec<_> = before
        .iter()
        .filter(|b| now.iter().find(|n| n.0 == b.0).is_none_or(|n| n != *b))
        .map(|b| {
            (
                b.0,
                app.get_dyn(b.0)
                    .map(|c| format!("{}:{}", c.class_name(), c.name())),
                b.1,
                b.2,
                now.iter().find(|n| n.0 == b.0).map(|n| (n.1, n.2)),
            )
        })
        .collect();
    assert!(
        changed.is_empty(),
        "{what}: the layout is not as it was: {changed:?}"
    );
}

fn editor_group(app: &App, ide: Handle<Ide>) -> ComponentId {
    app[ide].active_group(app).unwrap().id()
}

/// Opens the panes of the three docks.
fn open_all(app: &mut App, ide: Handle<Ide>) {
    for id in ["messages", "structure", "projects"] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_pane(app, id));
    }
    app.pump(3);
}

fn check_maximizes(id: &'static str) {
    let (mut app, ide) = ide();
    open_all(&mut app, ide);
    let before = snapshot(&app, ide);
    let panes = pane_state(&app, ide);
    let form_w = app[ide].form.ctl.width();
    let group = editor_group(&app, ide);
    assert!(app.is_showing(group));
    let (pc, at) = tab_of(&app, ide, id);

    double_click(&mut app, ide, at);
    assert!(app[ide].tool_window_maximized(), "{id}: maximized");
    assert_eq!(app[ide].maximized_pane(&app).as_deref(), Some(id));
    assert!(!app.is_showing(group), "{id}: the editor area is hidden");
    let r = rect_of(&app, pc.id());
    assert_eq!(
        (r.left, r.right),
        (0, form_w),
        "{id}: the dock fills the width: {r:?}"
    );
    let editor_top = rect_of(&app, group).top;
    assert!(
        r.top <= editor_top.max(r.top)
            && r.height() > before.iter().find(|b| b.0 == pc.id()).unwrap().1.height(),
        "{id}: and grows in height"
    );
    assert!(
        app.is_showing(app[ide].toolbar.unwrap().id())
            && app.is_showing(app[ide].status.unwrap().id()),
        "{id}: tool bar and status bar stay"
    );
    assert!(
        app.is_showing(pc.id()) && app[pc].tab_rects(&app, app.metrics()).len() >= 2,
        "{id}: the tab strip stays with its other tabs"
    );
    assert_eq!(
        app[pc].extra_button(),
        Some(true),
        "{id}: the button shows Restore"
    );
    assert_eq!(pane_state(&app, ide), panes, "{id}: no pane was closed");
    // Only one maximized: the others' buttons say Maximize.
    for other in ["messages", "structure", "projects"]
        .into_iter()
        .filter(|o| *o != id)
    {
        let place = app[ide]
            .panes()
            .iter()
            .find(|p| p.id == other)
            .unwrap()
            .place;
        assert_eq!(
            app[app[ide].pane_strip(place).unwrap()].extra_button(),
            Some(false)
        );
    }

    // The tab menu / double click again: restored exactly.
    let (_, at) = tab_of(&app, ide, id);
    double_click(&mut app, ide, at);
    assert!(!app[ide].tool_window_maximized());
    same_layout(&app, ide, &before, id);
    assert_eq!(pane_state(&app, ide), panes);
    assert_eq!(app[pc].extra_button(), Some(false));
}

#[test]
fn double_click_on_a_bottom_tab_maximizes_and_restores_exactly() {
    final_forge::register_languages();
    check_maximizes("messages");
}

#[test]
fn double_click_on_a_left_dock_tab_maximizes_and_restores_exactly() {
    final_forge::register_languages();
    check_maximizes("structure");
}

#[test]
fn double_click_on_a_right_dock_tab_maximizes_and_restores_exactly() {
    final_forge::register_languages();
    check_maximizes("projects");
}

#[test]
fn the_button_and_the_empty_strip_toggle_too() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    open_all(&mut app, ide);
    let before = snapshot(&app, ide);
    let (pc, _) = tab_of(&app, ide, "messages");
    // The button at the end of the strip.
    let b = app[pc].strip_buttons(&app).extra.expect("the button");
    let o = app[pc].client_origin();
    let at = app.client_to_form(
        pc.id(),
        Point::new((b.left + b.right) / 2 - o.x, (b.top + b.bottom) / 2 - o.y),
    );
    click(&mut app, ide, at);
    assert!(app[ide].tool_window_maximized());
    let b = app[pc].strip_buttons(&app).extra.unwrap();
    let at = app.client_to_form(
        pc.id(),
        Point::new((b.left + b.right) / 2 - o.x, (b.top + b.bottom) / 2 - o.y),
    );
    click(&mut app, ide, at);
    assert!(!app[ide].tool_window_maximized());
    same_layout(&app, ide, &before, "button");
    // The empty part of the strip (right of the last tab, left of the buttons).
    let last = app[pc]
        .tab_rects(&app, app.metrics())
        .into_iter()
        .map(|t| t.1.right)
        .max()
        .unwrap();
    let list = app[pc].strip_buttons(&app).list.unwrap().left;
    assert!(list - last > 6, "room in the strip: {last}..{list}");
    let at = app.client_to_form(
        pc.id(),
        Point::new((last + list) / 2 - o.x, app[pc].tab_height / 2 - o.y),
    );
    double_click(&mut app, ide, at);
    assert!(
        app[ide].tool_window_maximized(),
        "double click on the empty part"
    );
    // (The strip moved: the empty part is somewhere else now.)
    let list = app[pc].strip_buttons(&app).list.unwrap().left;
    let at = app.client_to_form(
        pc.id(),
        Point::new((last + list) / 2 - o.x, app[pc].tab_height / 2 - o.y),
    );
    double_click(&mut app, ide, at);
    assert!(!app[ide].tool_window_maximized());
    same_layout(&app, ide, &before, "strip");
}

#[test]
fn only_one_window_is_maximized_and_the_command_toggles() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    open_all(&mut app, ide);
    let before = snapshot(&app, ide);
    let (pc, at) = tab_of(&app, ide, "projects");
    double_click(&mut app, ide, at);
    assert_eq!(app[ide].maximized_pane(&app).as_deref(), Some("projects"));
    // Another window's maximize switches; the layout is whole again in between.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "messages", true));
    app.pump(2);
    assert_eq!(app[ide].maximized_pane(&app).as_deref(), Some("messages"));
    assert_eq!(
        app[app[ide]
            .pane_strip(final_forge::designer::ide::features::PagePlace::Right)
            .unwrap()]
        .extra_button(),
        Some(false)
    );
    // The command restores.
    run(&mut app, ide, maxeditor::MAXIMIZE_TOOL);
    assert!(!app[ide].tool_window_maximized());
    same_layout(&app, ide, &before, "command");
    // With the keyboard in a strip, the command maximizes that window.
    app.set_focus(pc.id());
    run(&mut app, ide, maxeditor::MAXIMIZE_TOOL);
    assert_eq!(app[ide].maximized_pane(&app).as_deref(), Some("projects"));
    run(&mut app, ide, maxeditor::MAXIMIZE_TOOL);
    assert!(!app[ide].tool_window_maximized());
    same_layout(&app, ide, &before, "keyboard");
}

#[test]
fn opening_a_file_closing_the_window_and_the_reset_give_the_layout_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, file) = project("restore");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    open_all(&mut app, ide);
    let before = settled_snapshot(&mut app, ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "messages", true));
    app.pump(2);
    assert!(app[ide].tool_window_maximized());
    let saved = app[ide]
        .feature_setting("layout.edit.sizes")
        .map(str::to_string);
    assert!(
        saved.is_some(),
        "the layout was saved just before maximizing"
    );
    // Something else changes the controls' sizes meanwhile: still not saved.
    app[ide].form.ctl.mark_dirty(ccl::controls::Dirty::LAYOUT);
    // Not saved while maximized.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_layout(app));
    assert_eq!(
        app[ide]
            .feature_setting("layout.edit.sizes")
            .map(str::to_string),
        saved
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &file, None));
    app.pump(3);
    assert!(
        !app[ide].tool_window_maximized(),
        "opening a file shows the editor"
    );
    // (The editor group has its tab now: it shows.)
    let group = editor_group(&app, ide);
    let others: Vec<_> = before.iter().filter(|b| b.0 != group).cloned().collect();
    same_layout(&app, ide, &others, "open file");

    // Closing the maximized window.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "structure", true));
    app.pump(2);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_pane(app, "structure"));
    app.pump(2);
    assert!(
        !app[ide].tool_window_maximized(),
        "closing the maximized window restores"
    );
    assert!(app.is_showing(editor_group(&app, ide)));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_pane(app, "structure"));

    // A window of another dock shown: the layout comes back with it.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "projects", true));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_pane(app, "messages"));
    assert!(!app[ide].tool_window_maximized());

    // Reset Window Layout.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "projects", true));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.reset_layout(app));
    app.pump(3);
    assert!(!app[ide].tool_window_maximized());
    assert!(app.is_showing(editor_group(&app, ide)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn maximize_editor_and_zen_take_turns_with_a_maximized_window() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    open_all(&mut app, ide);
    let before = snapshot(&app, ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "messages", true));
    // Maximize Editor while a window is maximized: the editor takes over.
    run(&mut app, ide, maxeditor::MAXIMIZE);
    assert!(!app[ide].tool_window_maximized() && app[ide].editor_maximized());
    // A window maximized while the editor is: it switches.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "messages", true));
    assert!(app[ide].tool_window_maximized() && !app[ide].editor_maximized());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_pane_max(app));
    app.pump(2);
    same_layout(&app, ide, &before, "editor turns");
    // Zen: a window cannot be maximized, and Zen takes over a maximized one.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_zen_mode(app, true));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "messages", true));
    assert!(!app[ide].tool_window_maximized(), "not in Zen mode");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_zen_mode(app, false));
    app.pump(3);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, "messages", true));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_zen_mode(app, true));
    assert!(!app[ide].tool_window_maximized() && app[ide].zen_mode());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_zen_mode(app, false));
    app.pump(3);
    same_layout(&app, ide, &before, "zen turns");
}
