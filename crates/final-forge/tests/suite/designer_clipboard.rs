//! Designer clipboard: pasting.

use crate::support_designer::{add, names, setup};
use ccl::prelude::*;
use final_forge::designer::DesignSurface;

#[test]
fn paste_never_clashes_and_keeps_references_inside_the_pasted_group() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let b1 = add(&mut app, surface, "Button", 16, 16);
    let b2 = add(&mut app, surface, "Button", 16, 56);
    let b3 = add(&mut app, surface, "Button", 16, 96);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.rename(app, b2, "Button9"))
        .unwrap()
        .unwrap();
    // Button9's left side glued to Button1.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.glue_anchor(app, b2, AnchorKind::Left, b1, AnchorSideReference::Bottom)
    })
    .unwrap()
    .unwrap();
    let _ = b3;
    let b1 = app.find_component(root, "Button1").unwrap();
    let b9 = app.find_component(root, "Button9").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select(app, vec![b1, b9]));
    let text = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| s.copy_selection(app))
        .flatten()
        .unwrap();
    let pasted = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| s.paste(app, &text))
        .unwrap()
        .unwrap();
    assert_eq!(pasted.len(), 2);
    let mut all = names(&app, root);
    assert_eq!(all.len(), 5, "{all:?}");
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 5, "duplicate names: {all:?}");
    // The copy of Button9 is glued to the copy of Button1, not the original.
    let (copy1, copy9) = (pasted[0], pasted[1]);
    assert_eq!(
        app.control(copy9)
            .unwrap()
            .ctl()
            .anchor_side(AnchorKind::Left)
            .control,
        Some(copy1)
    );
}
