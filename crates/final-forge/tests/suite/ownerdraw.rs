//! Paint-time events in the designer: the inspector lists `OnPaint`, and
//! the handler the IDE writes for it takes the canvas.

use ccl::extctrls::PaintBox;
use ccl::prelude::*;
use final_forge::designer::{codegen, form_handlers, handler_candidates, inspector};

#[test]
fn the_inspector_and_codegen_know_paint_events() {
    final_forge::register_languages();
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    app.get_dyn_mut(form.id())
        .unwrap()
        .base_mut()
        .set_name("Form1".to_string());
    let pb = app.create_control::<PaintBox>(Some(form.id()), form.id());
    app.get_dyn_mut(pb.id())
        .unwrap()
        .base_mut()
        .set_name("PaintBox1".to_string());
    let rows = inspector::rows(&app, pb.id(), true);
    assert!(
        rows.iter().any(|r| r.name == "OnPaint"),
        "{:?}",
        rows.iter().map(|r| &r.name).collect::<Vec<_>>()
    );
    assert_eq!(
        codegen::event_args_type_for(&app, "PaintBox", "OnPaint"),
        "PaintArgs"
    );
    assert_eq!(
        codegen::event_args_type_for(&app, "PaintBox", "OnClick"),
        "()"
    );
    app[pb]
        .set_prop("OnPaint", Value::Method(Some("PaintBox1Paint".into())))
        .unwrap();
    let h = form_handlers(&app, form.id());
    assert!(
        h.iter()
            .any(|h| h.0 == "PaintBox1Paint" && h.2 == "PaintArgs"),
        "{h:?}"
    );
    // Only paint handlers are offered for a paint event.
    let unit = "#[ccl::handlers]\nimpl Form1 {\n    fn other_paint(&self, sender: &PaintBox, canvas: &mut dyn Canvas, args: &mut PaintArgs) {}\n    fn button1_click(&mut self, sender: &mut Button) {}\n}\n";
    let c = handler_candidates(&app, form.id(), pb.id(), "OnPaint", Some(unit));
    assert!(
        c.iter().any(|m| m == "other_paint") && !c.iter().any(|m| m == "button1_click"),
        "{c:?}"
    );
}
