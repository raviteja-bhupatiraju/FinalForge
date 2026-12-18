//! The designer's inspector and renaming.

use crate::support_designer::{add, setup};
use ccl::prelude::*;
use final_forge::designer::DesignSurface;

#[test]
fn one_click_on_a_list_valued_property_drops_its_list() {
    final_forge::register_languages();
    use ccl::stdctrls::ComboBox;
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;
    use final_forge::designer::propgrid::PropertyGrid;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let (inspector, events) = {
        let i = app.get::<Ide>(ide).unwrap();
        (i.inspector.unwrap(), i.events.unwrap())
    };
    // The inspector opens on the grouped Common view; this test clicks properties by name in the A-Z list.
    for g in [inspector, events] {
        app.with_taken_as::<PropertyGrid, _>(g, |app, pg| pg.set_grouped(app, false));
    }
    // (The text widgetset draws no drop buttons, so an event's list is only
    // reachable from the keyboard there.)
    let click_value =
        |app: &mut App, grid: ccl::Handle<PropertyGrid>, name: &str, at_button: bool| {
            // Rows below the visible ones are not hit: scroll the row into view first.
            app.with_taken_as::<PropertyGrid, _>(grid, |app, g| g.select_key(app.metrics(), name));
            let g = app.get::<PropertyGrid>(grid).unwrap();
            let i = g.rows().iter().position(|r| r.path == name).unwrap();
            let rh = g.row_height(app.metrics());
            let w = g.width();
            let y = (i - g.top_row()) as i32 * rh + rh / 2;
            let x = if at_button { w - 30 } else { g.split() + 20 };
            let p = app.client_to_form(grid.id(), Point::new(x, y));
            app.click_at(ide.id(), p);
        };
    let dropped = |app: &App| {
        app.registry
            .iter()
            .filter_map(|(_, c)| c.downcast_ref::<ComboBox>())
            .filter(|c| c.visible() && c.dropped_down())
            .count()
    };
    click_value(&mut app, inspector, "BorderStyle", false);
    assert_eq!(dropped(&app), 1, "an enumeration drops on the first click");
    // Events drop from their button; a click on the text keeps double click for the handler.
    app.run_command("events".into());
    click_value(&mut app, events, "OnClick", false);
    // (The inspector's list from above stays open behind the hidden page; only the events grid's own count.)
    let in_events = app
        .registry
        .iter()
        .filter_map(|(_, c)| c.downcast_ref::<ComboBox>())
        .filter(|c| c.visible() && c.dropped_down() && c.ctl.parent() == Some(events.id()))
        .count();
    assert_eq!(in_events, 0);
}

#[test]
fn nothing_can_take_the_forms_name() {
    final_forge::register_languages();
    let (mut app, _host, _root, surface) = setup();
    let b = add(&mut app, surface, "Button", 16, 16);
    let r = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| s.rename(app, b, "form1"))
        .unwrap();
    assert!(r.is_err());
}
