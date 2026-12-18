//! The `HeaderControl`: owner draw, sort symbol and streaming.

use super::common::{render, text_app};
use ccl::headerctrl::{HeaderControl, HeaderSectionStyle, HeaderSortSymbol, HeaderStyle};
use ccl::prelude::*;

#[test]
fn header_owner_draw_sort_symbol_and_streaming() {
    let mut app = text_app();
    let f = app.create_form::<Form>();
    let h = app.create_control::<HeaderControl>(Some(f.id()), f.id());
    app[h].add_section("Name", 120);
    app[h].add_section("Own", 120);
    app[h].sections_mut().get_mut(1).unwrap().style = HeaderSectionStyle::OwnerDraw;
    app[h].set_sort_symbol(0, HeaderSortSymbol::Up);
    app[h].on_draw_section.set(|_, _, c, a: &mut DrawItemArgs| {
        c.text_out(
            Point::new(a.rect.left + 8, a.rect.top),
            &format!("#{}", a.index),
            &Font::default(),
            Color::BLACK,
        );
        a.handled = true;
    });
    app.show_form(f);
    let text = render(&mut app, f.id());
    assert!(
        text.contains("Name") && text.contains("#1") && !text.contains("Own"),
        "{text}"
    );
    assert!(
        text.lines().any(|l| l.contains("Name") && l.contains('▴')),
        "the sort arrow (a chevron since the terminal polish) sits in the header row: {text}"
    );
    app[h].set_drag_reorder(true);
    app[h].set_style(HeaderStyle::Flat);
    let out = ccl::rfm::write(&app, f);
    for s in [
        "DragReorder = True",
        "Style = hsFlat",
        "SortSymbol = ssUp",
        "Style = hsOwnerDraw",
    ] {
        assert!(out.contains(s), "{s}: {out}");
    }
    let mut app2 = App::headless();
    let f2 = app2.create_form::<Form>();
    ccl::rfm::load_into(&mut app2, f2, &out).unwrap();
    assert_eq!(ccl::rfm::write(&app2, f2), out);
}
