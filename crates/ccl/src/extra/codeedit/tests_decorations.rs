//! Decorations of the code editor: clickable code lens parts.

use std::cell::Cell as StdCell;
use std::rc::Rc;

use super::tests_support::*;
use super::*;

#[test]
fn virtual_line_room_counts_the_measured_width_of_the_smaller_font() {
    // 8 pixel glyphs in every size: the smaller font is no narrower (nearly so in GTK at 2x).
    let (_app, e) = editor(
        CodeLanguage::Rust,
        "fn main() {\n    let x = 1;\n}\n",
        600,
        200,
    );
    let avail = e.geom().text.width() - 4;
    assert_eq!(e.virtual_line_room(0), (avail / 8) as usize);
    assert_eq!(
        e.virtual_line_room(1),
        ((avail - 4 * 8) / 8) as usize,
        "from the line's indentation"
    );
}

#[test]
fn code_lens_parts_have_their_own_tags() {
    let v = VirtualLine::from_parts(
        3,
        &[
            ("\u{25B6} Run".to_string(), 7),
            ("2 references".to_string(), 9),
        ],
    );
    assert_eq!(v.text, "\u{25B6} Run | 2 references");
    assert_eq!(
        (v.tag_at(0), v.tag_at(4), v.tag_at(6), v.tag_at(10)),
        (7, 7, 7, 9)
    );
    // A click on the second part reports its tag.
    let (mut app, mut e) = editor(CodeLanguage::Rust, "fn main() {}\n", 600, 200);
    let v = VirtualLine::from_parts(
        0,
        &[
            ("\u{25B6} Run".to_string(), 7),
            ("2 references".to_string(), 9),
        ],
    );
    e.set_decorations(
        "lens",
        Decorations {
            virtual_lines: vec![v],
            ..Default::default()
        },
    );
    let got = Rc::new(StdCell::new(0u64));
    let g = got.clone();
    e.on_virtual_line_click
        .set(move |_, _, a: &mut VirtualLineClickArgs| g.set(a.tag));
    let geom = e.geom();
    let x = geom.text_x + (12.5 * e.small_wf.get()) as i32;
    e.on_mouse_down(
        &mut app,
        &MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::default(),
            x,
            y: 2,
        },
    );
    assert_eq!(got.get(), 9);
}
