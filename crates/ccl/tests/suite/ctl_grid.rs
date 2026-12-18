//! StringGrid: shrinking below the fixed counts, Ctrl+Home/End, the wheel and the horizontal scroll bar.

use super::ctl_support::mouse;
use ccl::prelude::*;

#[test]
fn grid_shrinks_below_fixed_counts() {
    let mut g = StringGrid::default();
    g.set_col_count(1);
    assert_eq!((g.col_count(), g.fixed_cols(), g.col()), (1, 0, 0));
    let mut g = StringGrid::default();
    g.set_row_count(1);
    assert_eq!((g.row_count(), g.fixed_rows(), g.row()), (1, 0, 0));
    let mut g = StringGrid::default();
    for _ in 0..10 {
        g.delete_row(0);
    }
    assert_eq!((g.row_count(), g.fixed_rows()), (1, 0));
}

#[test]
fn grid_rfm_col_count_one() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src =
        "object F: Form\n  object G: StringGrid\n    ColCount = 1\n    FixedCols = 0\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    let g = app.find::<StringGrid>(f.id(), "G").unwrap();
    let g = app.get::<StringGrid>(g).unwrap();
    assert_eq!((g.col_count(), g.fixed_cols()), (1, 0));
}

#[test]
fn grid_ctrl_home_end_and_wheel() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<StringGrid>(Some(f.id()), f.id());
    app.get_mut::<StringGrid>(g).unwrap().set_row_count(50);
    app.show_form(f);
    app.set_focus(g.id());
    app.key_down(VirtualKey::END, ShiftState::of(&[ShiftKey::Ctrl]));
    {
        let g = app.get::<StringGrid>(g).unwrap();
        assert_eq!((g.col(), g.row()), (4, 49));
    }
    app.key_down(VirtualKey::HOME, ShiftState::of(&[ShiftKey::Ctrl]));
    {
        let g = app.get::<StringGrid>(g).unwrap();
        assert_eq!((g.col(), g.row()), (1, 1));
    }
    // Wheel down scrolls without moving the selection: row 1 leaves the view.
    app.dispatch(
        g.id(),
        Message::MouseWheel(MouseWheelArgs {
            shift: ShiftState::empty(),
            delta: -120,
            pos: Point::new(5, 5),
            handled: false,
        }),
    );
    let gr = app.get::<StringGrid>(g).unwrap();
    assert_eq!(gr.row(), 1);
    assert!(
        gr.cell_rect(1, 1).is_empty(),
        "row 1 should be scrolled out"
    );
}

// CTRLS-07: horizontal scroll bars.
#[test]
fn grid_horizontal_thumb_scrolls_columns() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<StringGrid>(Some(f.id()), f.id());
    app.get_mut::<StringGrid>(g).unwrap().set_col_count(40);
    app.show_form(f);
    let (ch, fixed_w) = {
        let gr = app.get::<StringGrid>(g).unwrap();
        (gr.client_height() - 8, gr.col_width(0))
    };
    assert_eq!(app.get::<StringGrid>(g).unwrap().left_col(), 1);
    // The thumb starts right of the fixed column, in the bottom bar.
    mouse(&mut app, g.id(), Message::MouseDown, fixed_w + 4, ch + 2);
    app.dispatch(
        g.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x: fixed_w + 80,
            y: ch + 2,
        }),
    );
    mouse(&mut app, g.id(), Message::MouseUp, fixed_w + 80, ch + 2);
    let gr = app.get::<StringGrid>(g).unwrap();
    assert!(gr.left_col() > 1, "dragged to column {}", gr.left_col());
    assert_eq!(gr.col(), 1, "the selection did not move");
}

// CTRLS-07: horizontal scroll bars.
#[test]
fn shift_wheel_scrolls_grid_columns() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<StringGrid>(Some(f.id()), f.id());
    app.get_mut::<StringGrid>(g).unwrap().set_col_count(40);
    app.show_form(f);
    app.dispatch(
        g.id(),
        Message::MouseWheel(MouseWheelArgs {
            shift: ShiftState::of(&[ShiftKey::Shift]),
            delta: -120,
            pos: Point::new(5, 5),
            handled: false,
        }),
    );
    assert_eq!(app.get::<StringGrid>(g).unwrap().left_col(), 2);
}
