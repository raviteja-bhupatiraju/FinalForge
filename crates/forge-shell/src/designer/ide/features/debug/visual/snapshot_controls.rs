use super::*;

pub(super) fn build(app: &mut App, me: ComponentId, parent: ComponentId) -> [Handle<Button>; 3] {
    let actions: [(&str, &str, &str, super::super::panes::Action); 3] = [
        (
            "Capture",
            "DebugVisualCapture",
            "Capture this loaded table page as an immutable snapshot (up to 1 MiB)",
            |d, ide, app| d.capture_visual_snapshot(ide, app),
        ),
        (
            "Compare",
            "DebugVisualCompare",
            "Compare the current table page with the captured snapshot",
            |d, ide, app| d.compare_visual_snapshot(ide, app),
        ),
        (
            "Clear",
            "DebugVisualClearSnapshot",
            "Clear the captured snapshot and comparison",
            |d, ide, app| {
                d.reset_visual_snapshot(app);
                d.render_visual(ide, app);
            },
        ),
    ];
    // Right-aligned so the buttons follow the pane's right edge instead of
    // clipping at fixed offsets; created last-to-first so each new one docks
    // to the left of the previous (Capture, Compare, Clear reading left to right).
    let mut made: [Option<Handle<Button>>; 3] = [None; 3];
    for index in (0..3).rev() {
        let (caption, name, hint, action) = actions[index];
        let button = app.create_control::<Button>(Some(me), parent);
        app[button].ctl.set_align(Align::Right);
        app[button].ctl.set_width(76);
        app[button].set_caption(caption);
        app[button].ctl.base.set_name(name);
        app[button].ctl.set_hint(hint);
        app[button].ctl.set_show_hint(true);
        app[button].on_click.set(move |app, sender, _| {
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, action);
            });
        });
        made[index] = Some(button);
    }
    made.map(|button| button.expect("every snapshot button is created"))
}
