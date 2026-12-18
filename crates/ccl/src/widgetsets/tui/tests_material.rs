//! The Material look on the terminal (feature `material`).

use super::tests::*;
use super::*;

#[cfg(feature = "material")]
#[test]
fn material_controls_react_to_the_pointer_with_few_bytes() {
    use crate::reflect::Value;
    let mut r = rig(100, 40, false);
    crate::material::install(&mut r.app, false);
    r.app.pump(3);
    let t = |s: &str| Value::Str(s.into());
    // (class, bounds, props, the text to point at or the cell offset from the control's origin)
    type Case<'a> = (&'a str, Rect, Vec<(&'a str, Value)>, (i32, i32));
    let cases: Vec<Case> = vec![
        (
            "MdSegmented",
            Rect::bounds(320, 0, 288, 24),
            vec![("Items", t("Day|Week|Month"))],
            (2, 0),
        ),
        (
            "MdNavBar",
            Rect::bounds(320, 48, 288, 48),
            vec![("Items", t("home:Home|search:Search|me:Me"))],
            (2, 1),
        ),
        (
            "MdCheck",
            Rect::bounds(320, 120, 200, 24),
            vec![("Caption", t("Check"))],
            (0, 0),
        ),
        (
            "MdRadio",
            Rect::bounds(320, 144, 200, 24),
            vec![("Caption", t("Radio"))],
            (0, 0),
        ),
        ("MdFab", Rect::bounds(320, 168, 64, 48), vec![], (3, 0)),
        (
            "MdAppBar",
            Rect::bounds(320, 216, 288, 48),
            vec![("Caption", t("Inbox")), ("Actions", t("search|more"))],
            (35, 0),
        ),
        (
            "MdListTile",
            Rect::bounds(320, 264, 288, 48),
            vec![("Caption", t("Tile"))],
            (4, 0),
        ),
        (
            "MdTextField",
            Rect::bounds(320, 320, 288, 72),
            vec![("Label", t("Name"))],
            (3, 0),
        ),
    ];
    for (class, b, props, (dc, dr)) in cases {
        make(&mut r, class, b, &props);
        r.app.pump(3);
        r.settle();
        let (c0, r0) = (b.left / 8, (b.top + 12) / 24);
        let before = r.h.grid().unwrap();
        r.h.mouse_move(0, 0);
        r.settle();
        r.h.take_ansi();
        r.h.mouse_move(c0 + dc, r0 + dr);
        r.settle();
        let bytes = r.h.take_ansi().len();
        let after = r.h.grid().unwrap();
        let changed = (0..after.rows)
            .flat_map(|y| (0..after.cols).map(move |x| (x, y)))
            .filter(|&(x, y)| before.get(x as i32, y as i32) != after.get(x as i32, y as i32))
            .count();
        println!("{class}: {changed} cells, {bytes} bytes");
        assert!(changed > 0, "{class} shows the pointer:\n{}", r.h.screen());
        assert!(
            bytes < 700,
            "{class}: a hover writes a few bytes, not {bytes}"
        );
    }
}
