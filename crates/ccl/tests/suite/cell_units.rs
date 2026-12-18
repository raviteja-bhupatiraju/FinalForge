//! Cell units: `App::cell_size`, `App::cells` and `App::cell_rect` on and off the terminal.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

fn text_app() -> App {
    App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ))
}

#[test]
fn cell_size_defaults_off_terminal() {
    assert_eq!(text_app().cell_size(), Size::new(8, 24));
}

#[test]
fn cells_converts_with_the_widgetset_cell_size() {
    let app = text_app();
    let c = app.cell_size();
    assert_eq!(app.cells(3, 2), Size::new(3 * c.cx, 2 * c.cy));
    assert_eq!(
        app.cell_rect(1, 2, 3, 2),
        Rect::bounds(c.cx, 2 * c.cy, 3 * c.cx, 2 * c.cy)
    );
}
