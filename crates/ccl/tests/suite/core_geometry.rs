//! Geometry: overflow-safe sizing, clamping and arithmetic, and anchors.

use super::core_support::with_timeout;
use ccl::prelude::*;

#[test]
fn child_sizing_with_huge_controls_per_line() {
    let r = with_timeout(20, || {
        let mut app = App::headless();
        let src = "object F: Form\n  ChildSizing.Layout = cclLeftToRightThenTopToBottom\n  ChildSizing.ControlsPerLine = 30000000\n  ChildSizing.HorizontalSpacing = 100\n  object B: Button\n  end\nend\n";
        ccl::rfm::load(&mut app, src).is_ok()
    });
    assert!(r);
}

#[test]
fn huge_left_is_clamped() {
    let left = with_timeout(10, || {
        let mut app = App::headless();
        let src = "object F: Form\n  object B: Button\n    Left = 2147483647\n    Width = 2147483647\n  end\nend\n";
        let r = ccl::rfm::load(&mut app, src).unwrap();
        let b = app.find_component(r.root.unwrap(), "B").unwrap();
        let ctl = app.control(b).unwrap().ctl();
        (ctl.left(), ctl.width())
    });
    assert_eq!(left, (ccl::controls::MAX_COORD, ccl::controls::MAX_COORD));
}

#[test]
fn rect_arithmetic_saturates() {
    let r = Rect::bounds(i32::MAX - 1, 0, 100, 10);
    assert_eq!(r.right, i32::MAX);
    assert!(r.width() >= 0);
    assert_eq!(Rect::new(i32::MIN, 0, i32::MAX, 0).width(), i32::MAX);
}

#[test]
fn anchor_side_control_plus_parent_right_anchor_stretches() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = "object F: Form\n  Width = 300\n  Height = 200\n  object L: Label\n    Left = 8\n    Top = 8\n  end\n  object E: Edit\n    Left = 8\n    Top = 40\n    Width = 284\n    Anchors = [akTop, akLeft, akRight]\n    AnchorSideTop.Control = L\n    AnchorSideTop.Side = asrBottom\n  end\n  object E2: Edit\n    Left = 8\n    Top = 100\n    Width = 284\n    Anchors = [akTop, akLeft, akRight]\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    app.show_form(f);
    let e = app.find_component(f.id(), "E").unwrap();
    let e2 = app.find_component(f.id(), "E2").unwrap();
    let w0 = app.control(e).unwrap().ctl().width();
    let w20 = app.control(e2).unwrap().ctl().width();
    app.form_mut(f).unwrap().ctl_mut().set_width(500);
    app.sync();
    let w1 = app.control(e).unwrap().ctl().width();
    let w21 = app.control(e2).unwrap().ctl().width();
    assert_eq!(w21 - w20, 200);
    assert_eq!(
        w1 - w0,
        200,
        "the side-anchored edit stretches like the plain one"
    );
    // And the top is still glued below the label.
    let l = app.find_component(f.id(), "L").unwrap();
    assert_eq!(
        app.control(e).unwrap().ctl().top(),
        app.control(l).unwrap().ctl().bounds().bottom
    );
}

/// CCLCORE-18: huge spacing values from a form file do not overflow the layout.
#[test]
fn huge_spacing_does_not_overflow() {
    let mut app = App::headless();
    let text = "object F: Form\n  object P: Panel\n    BorderSpacing.Around = 2147483647\n    BorderSpacing.Left = 5\n    Align = alTop\n  end\n  ChildSizing.LeftRightSpacing = 2147483647\nend\n";
    let root = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    app.show_form(root);
    app.pump(2);
}
