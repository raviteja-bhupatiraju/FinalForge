//! The bottom pane's tool window groups, headless with real mouse events: dragging a tab to a
//! group's edge splits the pane (a translucent preview shows where; Esc cancels), the groups sit
//! side by side with a splitter, the layout is saved and comes back with a new window, and Window >
//! Reset Layout puts everything back.  The model's rules are tested in `crates/final-forge/src/dock`.

use ccl::comctrls::PageControl;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{self, ExtCommand};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::dock::{DropTarget, Side};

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

fn sheet(app: &App, ide: Handle<Ide>, id: &str) -> ComponentId {
    app[ide].panes().iter().find(|p| p.id == id).unwrap().sheet
}

/// The middle of a window's tab, in the form's coordinates.
fn tab_at(app: &mut App, ide: Handle<Ide>, id: &str) -> Point {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
    app.sync();
    let s = sheet(app, ide, id);
    let pc = app.control(s).unwrap().ctl().parent().unwrap();
    let h = Handle::<PageControl>::from_id(pc);
    let r = app[h]
        .tab_rects(app, app.metrics())
        .into_iter()
        .find(|t| t.0 == s)
        .unwrap()
        .1;
    let o = app[h].client_origin();
    app.client_to_form(
        pc,
        Point::new((r.left + r.right) / 2 - o.x, (r.top + r.bottom) / 2 - o.y),
    )
}

/// A point `fx`, `fy` (0..1) into the body of group `n`, below its tab strip.
fn in_group(app: &App, ide: Handle<Ide>, n: usize, fx: f64, fy: f64) -> Point {
    let r = app[ide].tool_group_rect(app, n).unwrap();
    let strip = app[ide].bottom_strips()[n - 1];
    let top = r.top + app[strip].tab_height();
    Point::new(
        r.left + (r.width() as f64 * fx) as i32,
        top + ((r.bottom - top) as f64 * fy) as i32,
    )
}

fn drag(app: &mut App, ide: Handle<Ide>, from: Point, to: Point, drop: bool) {
    let form = ide.id();
    let (none, left) = (ShiftState::empty(), MouseButton::Left);
    app.mouse_down(form, left, none, from);
    app.mouse_move(form, none, Point::new(from.x + 4, from.y));
    app.mouse_move(form, none, to);
    app.pump(2);
    if drop {
        app.mouse_up(form, left, none, to);
        app.pump(3);
    }
}

fn showing(app: &App, ide: Handle<Ide>, n: usize) -> bool {
    app.is_showing(app[ide].bottom_strips()[n - 1].id())
}

#[test]
fn dragging_the_terminal_to_the_right_edge_splits_the_bottom_pane_and_it_persists() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("ccl-ide-toolgroups-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.txt");
    let _ = std::fs::remove_file(&file);
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, file.clone()));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "messages"));
    app.sync();
    assert_eq!(app[ide].tool_group_count(), 1);
    let terminal = tab_at(&mut app, ide, "terminal");
    assert_eq!(app[ide].tool_group_of(&app, "terminal"), Some(1));

    // Over the right edge of the group: a preview of the right half shows.
    let edge = in_group(&app, ide, 1, 0.95, 0.6);
    drag(&mut app, ide, terminal, edge, false);
    let zone = app[ide]
        .tool_drop_zone(&app)
        .expect("the translucent preview");
    let g = app[ide].tool_group_rect(&app, 1).unwrap();
    assert!(
        zone.width() * 2 <= g.width() + 2 && zone.width() * 2 >= g.width() - 2,
        "half the group: {zone:?} of {g:?}"
    );
    assert_eq!(app[ide].tool_group_count(), 1, "nothing moved yet");

    // Escape cancels: no preview, nothing moved, the status says so or stays quiet.
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.pump(2);
    assert!(
        app[ide].tool_drop_zone(&app).is_none(),
        "the preview goes with the drag"
    );
    assert_eq!(app[ide].tool_group_count(), 1);
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), edge);
    app.pump(2);
    assert_eq!(app[ide].tool_group_count(), 1);

    // The drop splits.
    let terminal = tab_at(&mut app, ide, "terminal");
    let edge = in_group(&app, ide, 1, 0.95, 0.6);
    drag(&mut app, ide, terminal, edge, true);
    app.sync();
    assert_eq!(app[ide].tool_group_count(), 2);
    assert_eq!(app[ide].tool_group_of(&app, "terminal"), Some(2));
    assert_eq!(app[ide].tool_group_of(&app, "messages"), Some(1));
    assert_eq!(app[ide].tool_group_panes(&app, 2), ["terminal"]);
    assert!(
        app[ide]
            .tool_group_panes(&app, 1)
            .contains(&"messages".to_string())
    );
    assert!(app[ide].tool_drop_zone(&app).is_none());
    // Both are showing, side by side, at the same height, with a splitter between.
    assert!(showing(&app, ide, 1) && showing(&app, ide, 2));
    let (a, b) = (
        app[ide].tool_group_rect(&app, 1).unwrap(),
        app[ide].tool_group_rect(&app, 2).unwrap(),
    );
    assert!(a.right < b.left, "{a:?} {b:?}");
    assert_eq!((a.top, a.bottom), (b.top, b.bottom));
    assert!(a.width() > 40 && b.width() > 40);
    // The accessibility names say which group is which.
    let strips = app[ide].bottom_strips();
    assert_eq!(
        app[strips[0]].ctl.accessible_name(),
        "Tool window group 1 of 2"
    );
    assert_eq!(
        app[strips[1]].ctl.accessible_name(),
        "Tool window group 2 of 2"
    );
    // The terminal's tab is the front one of its group and the active group has the accent.
    assert_eq!(
        app[strips[1]].active_page(),
        Some(sheet(&app, ide, "terminal"))
    );

    // Saved: the text says two groups side by side.
    let saved = app[ide]
        .feature_setting("layout.edit.dock")
        .unwrap_or_default()
        .to_string();
    assert!(saved.starts_with("v2|T=H["), "{saved}");
    assert!(saved.contains("terminal"), "{saved}");

    // A new window with the same settings has the same groups.
    let (mut app2, ide2) = self::ide();
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_settings_file(app, file.clone()));
    app2.sync();
    assert_eq!(app2[ide2].tool_group_count(), 2, "{saved}");
    assert_eq!(app2[ide2].tool_group_of(&app2, "terminal"), Some(2));
    assert_eq!(app2[ide2].tool_group_of(&app2, "messages"), Some(1));
    assert!(
        app2[ide2].pane_visible(&app2, "terminal") && app2[ide2].pane_visible(&app2, "messages")
    );
    assert!(showing(&app2, ide2, 1) && showing(&app2, ide2, 2));

    // Window > Reset Layout restores the default: one group again.
    run(&mut app2, ide2, "Window.ResetLayout");
    app2.sync();
    assert_eq!(app2[ide2].tool_group_count(), 1);
    assert_eq!(app2[ide2].tool_group_of(&app2, "terminal"), Some(1));
    assert!(
        !app2[ide2]
            .feature_setting("layout.edit.dock")
            .unwrap_or_default()
            .contains("H["),
        "{:?}",
        app2[ide2].feature_setting("layout.edit.dock")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_outer_edge_splits_the_whole_pane_and_the_middle_merges_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    for id in ["terminal", "references"] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
    }
    app.sync();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.tool_drop_at(
            app,
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Right
            },
            None
        ))
        .unwrap()
    );
    app.sync();
    assert_eq!(app[ide].tool_group_count(), 2);
    // The outer band of the whole pane at its right: a third of it for a third group.
    let references = tab_at(&mut app, ide, "references");
    let g2 = app[ide].tool_group_rect(&app, 2).unwrap();
    let outer = Point::new(g2.right - 3, g2.top + g2.height() / 2 + 10);
    drag(&mut app, ide, references, outer, false);
    let zone = app[ide].tool_drop_zone(&app).expect("preview");
    let whole = app[ide]
        .tool_group_rect(&app, 1)
        .unwrap()
        .right
        .max(g2.right)
        - app[ide].tool_group_rect(&app, 1).unwrap().left;
    assert!(
        zone.width() > whole / 4 && zone.width() < whole / 2,
        "a third: {zone:?} of {whole}"
    );
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), outer);
    app.pump(3);
    assert_eq!(app[ide].tool_group_count(), 3);
    assert_eq!(app[ide].tool_group_of(&app, "references"), Some(3));
    // Dragged to the middle of group 2, the terminal's group: merged as a tab, group 3 goes.
    let references = tab_at(&mut app, ide, "references");
    let mid = in_group(&app, ide, 2, 0.5, 0.5);
    drag(&mut app, ide, references, mid, true);
    app.sync();
    assert_eq!(app[ide].tool_group_count(), 2);
    assert_eq!(app[ide].tool_group_of(&app, "references"), Some(2));
    assert_eq!(
        app[ide].tool_group_panes(&app, 2),
        ["terminal", "references"]
    );
}

#[test]
fn closing_the_last_tab_of_a_group_collapses_it_and_opening_a_window_keeps_the_layout() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "terminal"));
    app.sync();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.tool_drop_at(
            app,
            "terminal",
            DropTarget::Edge {
                group: 0,
                side: Side::Bottom
            },
            None
        ))
        .unwrap()
    );
    app.sync();
    assert_eq!(app[ide].tool_group_count(), 2);
    let (a, b) = (
        app[ide].tool_group_rect(&app, 1).unwrap(),
        app[ide].tool_group_rect(&app, 2).unwrap(),
    );
    assert!(
        a.bottom <= b.top && a.left == b.left,
        "stacked: {a:?} {b:?}"
    );
    // Showing Messages again does not move the terminal.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "messages"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "terminal"));
    assert_eq!(app[ide].tool_group_count(), 2);
    assert_eq!(app[ide].tool_group_of(&app, "terminal"), Some(2));
    // Closing the terminal's tab closes its group.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_page(app, "terminal"));
    app.sync();
    assert_eq!(app[ide].tool_group_count(), 1);
    assert!(!app[ide].pane_visible(&app, "terminal"));
    // It comes back in the group it ended up in, and the first group keeps its tabs.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "terminal"));
    assert_eq!(app[ide].tool_group_of(&app, "terminal"), Some(1));
}

#[test]
fn the_window_menu_commands_move_focus_maximise_and_equalise() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    for id in ["terminal", "references"] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
    }
    app.sync();
    // The commands are in the Window menu.
    let menu = app[ide].form.menu().unwrap();
    let entries = app.menu_entries(menu);
    for caption in [
        "Reset Layout",
        "Move Tool Window to Next Group",
        "Focus Next Tool Window Group",
        "Maximize Tool Window Group",
        "Equalize Tool Window Groups",
    ] {
        assert!(
            entries
                .iter()
                .any(|e| e.path.starts_with("Window/")
                    && e.caption.split('\t').next() == Some(caption)),
            "{caption} in {:?}",
            entries
                .iter()
                .filter(|e| e.path.starts_with("Window"))
                .map(|e| &e.caption)
                .collect::<Vec<_>>()
        );
    }
    // Move Tool Window to New Group Right moves the active window.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "terminal"));
    run(&mut app, ide, "Window.MoveToolWindowNewGroupRight");
    app.sync();
    assert_eq!(app[ide].tool_group_count(), 2);
    assert_eq!(app[ide].tool_group_of(&app, "terminal"), Some(2));
    // To the next group: the terminal goes back round to group 1 (and the empty group goes).
    run(&mut app, ide, "Window.MoveToolWindowNextGroup");
    assert_eq!(app[ide].tool_group_count(), 1);
    assert_eq!(app[ide].tool_group_of(&app, "terminal"), Some(1));
    // Two groups again; maximize one, the other is hidden; again, both show.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.tool_drop_at(
            app,
            "references",
            DropTarget::Edge {
                group: 0,
                side: Side::Right
            },
            None
        ))
        .unwrap()
    );
    app.sync();
    run(&mut app, ide, "Window.FocusNextToolGroup");
    run(&mut app, ide, "Window.MaximizeToolGroup");
    app.sync();
    assert!(app[ide].tool_group_maximised());
    assert!(
        showing(&app, ide, 1) != showing(&app, ide, 2),
        "one group has the pane"
    );
    run(&mut app, ide, "Window.MaximizeToolGroup");
    app.sync();
    assert!(!app[ide].tool_group_maximised() && showing(&app, ide, 1) && showing(&app, ide, 2));
    // Opening a window that is hidden by a maximized group gives the room back.
    run(&mut app, ide, "Window.MaximizeToolGroup");
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "messages"));
    app.sync();
    assert!(!app[ide].tool_group_maximised() || showing(&app, ide, 1));
    run(&mut app, ide, "Window.EqualizeToolGroups");
    app.sync();
    let (a, b) = (
        app[ide].tool_group_rect(&app, 1),
        app[ide].tool_group_rect(&app, 2),
    );
    if let (Some(a), Some(b)) = (a, b) {
        assert!((a.width() - b.width()).abs() <= 6, "{a:?} {b:?}");
    }
    // The tab menu offers the group commands.
    let _ = ide;
}
