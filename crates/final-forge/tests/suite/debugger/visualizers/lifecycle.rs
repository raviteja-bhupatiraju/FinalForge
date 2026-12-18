use super::*;

#[test]
fn visualizer_watch_edit_keeps_inflight_load_and_snapshot_valid() {
    let (mut app, ide, dir) = paused_visualizer("visualwatch");
    with(&mut app, ide, |f, ide, app| {
        f.visualize_expression(ide, app, "records");
        f.add_watch(ide, app, "x");
    });
    wait_for(
        &mut app,
        ide,
        5,
        "visual load across watch edit",
        |f, app| visual_ready(app, ide) && f.watch_rows(app).iter().any(|v| v.contains("42")),
    );
    let grid = app
        .find::<StringGrid>(ide.id(), "DebugVisualTable")
        .unwrap();
    assert_eq!(app[grid].cell(2, 1), "record-0");
    with(&mut app, ide, |f, ide, app| f.add_watch(ide, app, "v"));
    assert!(visual_ready(&app, ide));
    assert_eq!(app[grid].cell(2, 1), "record-0");
    finish_visualizer(app, ide, dir);
}

#[test]
fn visualizer_assignment_and_thread_switch_clear_snapshot_immediately() {
    let (mut app, ide, dir) = paused_visualizer("visualassign");
    wait_for(&mut app, ide, 5, "local x", |f, _| {
        f.local_node("x").is_some()
    });
    with(&mut app, ide, |f, ide, app| {
        f.visualize_expression(ide, app, "x")
    });
    wait_for(&mut app, ide, 5, "x snapshot", |_, app| {
        visual_ready(app, ide)
    });
    let grid = app
        .find::<StringGrid>(ide.id(), "DebugVisualTable")
        .unwrap();
    assert_eq!(app[grid].cell(1, 1), "42");
    with(&mut app, ide, |f, ide, app| {
        let node = f.local_node("x").unwrap();
        f.value_edited(ide, app, dbg::Pane::Locals, node, "x = 42   (i32)", "7");
    });
    wait_for(&mut app, ide, 5, "assignment", |f, app| {
        f.locals_rows(app).iter().any(|v| v.1.starts_with("x = 7"))
    });
    assert_eq!(
        app[grid].row_count(),
        1,
        "assignment must clear obsolete pixels and cells"
    );
    with(&mut app, ide, |f, ide, app| {
        f.visualize_expression(ide, app, "x")
    });
    wait_for(&mut app, ide, 5, "updated snapshot", |_, app| {
        visual_ready(app, ide)
    });
    assert_eq!(app[grid].cell(1, 1), "7");
    with(&mut app, ide, |f, ide, app| {
        f.write_memory_at(ide, app, 0x2000, &[65])
    });
    wait_for(&mut app, ide, 5, "memory write refresh", |f, app| {
        f.console_lines(app)
            .iter()
            .any(|line| line.contains("Wrote 1 bytes"))
    });
    assert_eq!(
        app[grid].row_count(),
        1,
        "memory write must invalidate the visual snapshot"
    );
    with(&mut app, ide, |f, ide, app| {
        f.visualize_expression(ide, app, "x")
    });
    wait_for(&mut app, ide, 5, "snapshot after memory write", |_, app| {
        visual_ready(app, ide)
    });
    with(&mut app, ide, |f, ide, app| f.switch_thread(ide, app, 2));
    assert_eq!(
        app[grid].row_count(),
        1,
        "switching thread must clear before its stack arrives"
    );
    assert!(!visual_ready(&app, ide));
    finish_visualizer(app, ide, dir);
}

#[test]
fn visualizer_graph_refresh_keeps_drilled_reference() {
    let (mut app, ide, dir) = paused_visualizer("visualgraph");
    with(&mut app, ide, |f, ide, app| {
        f.visualize_expression(ide, app, "records")
    });
    wait_for(&mut app, ide, 5, "records", |_, app| visual_ready(app, ide));
    let mode = app.find::<ComboBox>(ide.id(), "DebugVisualMode").unwrap();
    let graph = app.find::<GraphView>(ide.id(), "DebugVisualGraph").unwrap();
    let grid = app
        .find::<StringGrid>(ide.id(), "DebugVisualTable")
        .unwrap();
    app.dispatch(mode.id(), Message::NativeSelectionChanged(2));
    app[graph].set_selected(&[1]);
    app.dispatch(
        graph.id(),
        Message::KeyDown(KeyArgs {
            key: Some(VirtualKey::RETURN),
            shift: ShiftState::empty(),
        }),
    );
    wait_for(&mut app, ide, 5, "drilled record", |_, app| {
        visual_ready(app, ide)
    });
    assert_eq!(app[grid].cell(0, 1), "name");
    assert_eq!(app[grid].cell(1, 1), "record-0");
    let sheet = app[ide].page(dbg::PAGE_VISUAL).unwrap();
    let refresh = descendant_button(&app, sheet.id(), "Refresh").unwrap();
    app.click(refresh);
    wait_for(&mut app, ide, 5, "refreshed record", |_, app| {
        visual_ready(app, ide)
    });
    assert_eq!(
        app[grid].cell(0, 1),
        "name",
        "Refresh must not return to records root"
    );
    assert_eq!(app[grid].cell(1, 1), "record-0");
    let expression = app.find::<Edit>(ide.id(), "DebugVisualExpression").unwrap();
    assert_eq!(
        app[expression].text(),
        "",
        "no guessed expression for a DAP-only reference"
    );
    finish_visualizer(app, ide, dir);
}

#[test]
fn visualizer_graph_fits_after_show_and_viewport_resize_without_paint_reset() {
    let (mut app, ide, dir) = paused_visualizer("visualgraphfit");
    app[ide].form.ctl.set_size(1400, 920);
    let pane = app[ide].messages_pane.unwrap();
    app[pane].ctl.set_height(230);
    with(&mut app, ide, |f, ide, app| {
        f.visualize_expression(ide, app, "records")
    });
    wait_for(&mut app, ide, 5, "records", |_, app| visual_ready(app, ide));
    let mode = app.find::<ComboBox>(ide.id(), "DebugVisualMode").unwrap();
    let graph = app.find::<GraphView>(ide.id(), "DebugVisualGraph").unwrap();
    app.dispatch(mode.id(), Message::NativeSelectionChanged(2));
    for height in [230, 180, 350] {
        app[pane].ctl.set_height(height);
        app.sync();
        let width = app[graph].ctl().width();
        let height = app[graph].ctl().height();
        assert!(width > 0 && height > 0);
        for index in 0..3 {
            let bounds = app[graph].node_screen_rect(&app, index).unwrap();
            assert!(
                bounds.left >= 0
                    && bounds.top >= 0
                    && bounds.right <= width
                    && bounds.bottom <= height,
                "node {index} outside viewport {width}x{height}: {bounds:?}"
            );
        }
    }
    let zoom = app[graph].zoom() * 1.2;
    app[graph].set_zoom(zoom);
    app.sync();
    assert!((app[graph].zoom() - zoom).abs() < 1e-9);
    finish_visualizer(app, ide, dir);
}
