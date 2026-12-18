use super::*;

#[test]
fn visualizer_snapshot_survives_step_and_failed_load_then_clears_with_session() {
    let (mut app, ide, dir) = paused_visualizer("visualsnapshots");
    exec(&mut app, ide, dbg::SHOW_VISUAL);
    let capture = app
        .find::<Button>(ide.id(), "DebugVisualCapture")
        .expect("Capture snapshot control");
    let compare = app.find::<Button>(ide.id(), "DebugVisualCompare").unwrap();
    let clear = app
        .find::<Button>(ide.id(), "DebugVisualClearSnapshot")
        .unwrap();
    let expression = app.find::<Edit>(ide.id(), "DebugVisualExpression").unwrap();
    let load = app.find::<Button>(ide.id(), "DebugVisualLoad").unwrap();
    let grid = app
        .find::<StringGrid>(ide.id(), "DebugVisualTable")
        .unwrap();
    assert!(!app[capture].ctl.enabled());
    app[expression].set_text("records");
    app.click(load);
    assert!(!app[capture].ctl.enabled());
    wait_for(&mut app, ide, 5, "snapshot source", |_, app| {
        visual_ready(app, ide)
    });
    app.click(capture);
    assert!(app[clear].ctl.enabled());
    exec(&mut app, ide, dbg::STEP_OVER);
    wait_for(&mut app, ide, 5, "stepped", |f, _| {
        f.phase == Phase::Paused && f.frames.first().is_some_and(|frame| frame.line == 3)
    });
    assert!(app[clear].ctl.enabled());
    assert!(!app[capture].ctl.enabled());
    app[expression].set_text("nope");
    app.click(load);
    wait_for(&mut app, ide, 5, "failed load", |_, app| {
        visual_message(app, ide).contains("nope")
    });
    assert!(app[clear].ctl.enabled());
    assert!(!app[compare].ctl.enabled());
    app[expression].set_text("records");
    app.click(load);
    wait_for(&mut app, ide, 5, "reloaded snapshot source", |_, app| {
        visual_ready(app, ide)
    });
    app.click(compare);
    assert_eq!(app[grid].cell(2, 0), "Status");
    assert_eq!(app[grid].row_count(), 7);
    assert_eq!(app[grid].cell(2, 1), "unchanged");
    let sheet = app[ide].page(dbg::PAGE_VISUAL).unwrap();
    app.click(descendant_button(&app, sheet.id(), "Copy CSV").unwrap());
    assert!(app.clipboard_text().contains("\"Before\",\"Current\""));
    app.click(clear);
    assert!(!app[clear].ctl.enabled());
    assert_eq!(app[grid].cell(0, 0), "Name");
    app.click(capture);
    assert!(app[clear].ctl.enabled());
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "session ended", |f, _| {
        f.phase == Phase::Idle
    });
    assert!(!app[clear].ctl.enabled());
    debug::set_client_factory(None);
    std::fs::remove_dir_all(dir).unwrap();
}
