use super::super::tests::{variable, with_visual};
use super::*;

fn source(d: &mut DebugFeature, ide: &mut Ide, app: &mut App) {
    d.frames = vec![crate::debug::session::StackFrame {
        id: 1,
        can_restart: None,
        name: "main".into(),
        path: None,
        line: 1,
        column: 1,
        instruction_pointer: None,
    }];
    d.visual.source_expression = Some("row".into());
    d.visual.source = Some(variable("row", 0));
    d.load_visual_page(ide, app);
}

#[test]
fn snapshot_is_not_overwritten_by_pending_errors_or_stale_replies() {
    with_visual(|d, ide, app| {
        source(d, ide, app);
        d.capture_visual_snapshot(ide, app);
        let old_request = d.visual.request;
        let tag = d.tag(Tag::Visual {
            request: old_request,
            row: None,
        });
        d.visual.pending = 1;
        d.capture_visual_snapshot(ide, app);
        d.visual.error = Some("adapter failed".into());
        d.visual.pending = 0;
        d.capture_visual_snapshot(ide, app);
        d.resumed(ide, app);
        d.visual_variables(ide, app, tag, vec![variable("stale", 0)]);
        assert!(d.visual.snapshot.saved.is_some());
        assert!(d.visual.source.is_none());
        d.phase = Phase::Paused;
        source(d, ide, app);
        d.compare_visual_snapshot(ide, app);
        let table = d.visual.snapshot.comparison.as_ref().unwrap();
        assert_eq!(table.rows[0], ["row", "Value", "unchanged", "row", "row"]);
        d.load_project(ide, app, None);
        assert!(d.visual.snapshot.saved.is_none());
        assert!(d.visual.snapshot.comparison.is_none());
        assert!(d.visual.source.is_none());
    });
}

#[test]
fn comparison_pages_are_bounded_and_csv_exports_every_cell() {
    with_visual(|d, ide, app| {
        source(d, ide, app);
        d.visual.vars = (0..128)
            .map(|i| variable(&format!("row{i:03}"), 0))
            .collect();
        d.visual.fields = (0..128).map(|i| (i, vec![variable("field", 0)])).collect();
        d.render_visual(ide, app);
        d.capture_visual_snapshot(ide, app);
        d.visual.vars[0].value = "changed".into();
        d.render_visual(ide, app);
        d.compare_visual_snapshot(ide, app);
        let c = d.visual.controls.unwrap();
        assert_eq!(app[c.grid].row_count(), 129);
        assert_eq!(app[c.grid].cell(2, 1), "changed");
        assert!(d.page_comparison(ide, app, true));
        assert_eq!(app[c.grid].row_count(), 129);
        assert_eq!(app[c.grid].cell(0, 1), "row064");
        d.copy_visual_csv(app);
        let csv = app.clipboard_text();
        assert_eq!(csv.lines().count(), 257);
        assert!(csv.contains("row000"));
        assert!(csv.contains("row127"));
        d.reset_visual_snapshot(app);
        d.render_visual(ide, app);
        assert_eq!(app[c.mode].item_index(), 0);
        assert!(d.visual.snapshot.saved.is_none());
    });
}
