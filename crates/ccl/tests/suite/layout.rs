//! Alignment, anchors, AnchorSide, ChildSizing, auto-size.

use ccl::prelude::*;

fn bounds(app: &App, id: impl Into<ComponentId>) -> Rect {
    app.control(id.into()).unwrap().ctl().bounds()
}

#[test]
fn align_top_client_bottom() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let top = app.create_control::<Panel>(Some(f.id()), f.id());
    let bottom = app.create_control::<Panel>(Some(f.id()), f.id());
    let client = app.create_control::<Memo>(Some(f.id()), f.id());
    app.control_mut(top).unwrap().ctl_mut().set_height(30);
    app.control_mut(top)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Top);
    app.control_mut(bottom).unwrap().ctl_mut().set_height(20);
    app.control_mut(bottom)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Bottom);
    app.control_mut(client)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.control_mut(client)
        .unwrap()
        .ctl_mut()
        .set_border_spacing(BorderSpacing::uniform(4));
    app.sync();
    assert_eq!(bounds(&app, top), Rect::bounds(0, 0, 400, 30));
    assert_eq!(bounds(&app, bottom), Rect::bounds(0, 280, 400, 20));
    assert_eq!(bounds(&app, client), Rect::bounds(4, 34, 392, 242));

    // Resize the form: everything follows.
    app.control_mut(f).unwrap().ctl_mut().set_size(500, 400);
    app.sync();
    assert_eq!(bounds(&app, top), Rect::bounds(0, 0, 500, 30));
    assert_eq!(bounds(&app, bottom), Rect::bounds(0, 380, 500, 20));
    assert_eq!(bounds(&app, client), Rect::bounds(4, 34, 492, 342));
}

#[test]
fn anchors_follow_parent_resize() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 200);
    let ok = app.create_control::<Button>(Some(f.id()), f.id());
    let edit = app.create_control::<Edit>(Some(f.id()), f.id());
    let centered = app.create_control::<Label>(Some(f.id()), f.id());
    {
        let c = app.control_mut(ok).unwrap().ctl_mut();
        c.set_bounds(215, 165, 75, 25);
        c.set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
    }
    {
        let c = app.control_mut(edit).unwrap().ctl_mut();
        c.set_bounds(10, 10, 280, 23);
        c.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
    }
    {
        let c = app.control_mut(centered).unwrap().ctl_mut();
        c.set_auto_size(false);
        c.set_bounds(100, 90, 100, 20);
        c.set_anchors(Anchors::empty());
    }
    app.sync();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    app.sync();
    assert_eq!(bounds(&app, ok), Rect::bounds(315, 265, 75, 25));
    assert_eq!(bounds(&app, edit), Rect::bounds(10, 10, 380, 23));
    assert_eq!(bounds(&app, centered), Rect::bounds(150, 140, 100, 20));
}

#[test]
fn anchor_sides_glue_to_siblings() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 200);
    let label = app.create_control::<Label>(Some(f.id()), f.id());
    let edit = app.create_control::<Edit>(Some(f.id()), f.id());
    {
        let c = app.control_mut(label).unwrap().ctl_mut();
        c.set_auto_size(false);
        c.set_bounds(10, 10, 60, 20);
    }
    {
        let c = app.control_mut(edit).unwrap().ctl_mut();
        c.set_size(100, 23);
        c.set_border_spacing(BorderSpacing {
            left: 6,
            ..Default::default()
        });
        // Left edge glued to the label's right edge, vertically centered on it,
        // right edge glued to the form's right edge.
        c.set_anchor_side(
            AnchorKind::Left,
            Some(label.id()),
            AnchorSideReference::Bottom,
        );
        c.set_anchor_side(
            AnchorKind::Top,
            Some(label.id()),
            AnchorSideReference::Center,
        );
        c.set_anchor_side(AnchorKind::Right, Some(f.id()), AnchorSideReference::Bottom);
        c.set_border_spacing(BorderSpacing {
            left: 6,
            right: 8,
            ..Default::default()
        });
    }
    app.sync();
    let b = bounds(&app, edit);
    assert_eq!(b.left, 76, "label.right (70) + spacing 6");
    assert_eq!(b.right, 292, "form.right (300) - spacing 8");
    assert_eq!(b.top, 20 - 11, "centered on the label (10..30)");
    assert_eq!(b.height(), 23);

    // Move the label: the edit follows.
    app.control_mut(label)
        .unwrap()
        .ctl_mut()
        .set_position(20, 40);
    app.sync();
    let b = bounds(&app, edit);
    assert_eq!(b.left, 86);
    assert_eq!(b.top, 50 - 11);
}

#[test]
fn child_sizing_grid() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let panel = app.create_control::<Panel>(Some(f.id()), f.id());
    {
        let p = app.control_mut(panel).unwrap();
        p.ctl_mut().set_bounds(0, 0, 230, 120);
        let cs = ChildSizing {
            layout: ControlChildrenLayout::LeftToRightThenTopToBottom,
            controls_per_line: 2,
            horizontal_spacing: 10,
            vertical_spacing: 5,
            left_right_spacing: 4,
            top_bottom_spacing: 3,
            ..Default::default()
        };
        p.ctl_mut().set_child_sizing(cs);
    }
    let mut buttons = Vec::new();
    for i in 0..3 {
        let b = app.create_control::<Button>(Some(f.id()), panel.id());
        app.get_mut::<Button>(b)
            .unwrap()
            .set_caption(format!("B{i}"));
        buttons.push(b);
    }
    app.sync();
    let inset = app.control(panel).unwrap().client_origin();
    assert_eq!(inset, Point::new(1, 1), "raised bevel of width 1");
    assert_eq!(bounds(&app, buttons[0]), Rect::bounds(4, 3, 75, 25));
    assert_eq!(
        bounds(&app, buttons[1]),
        Rect::bounds(4 + 75 + 10, 3, 75, 25)
    );
    assert_eq!(
        bounds(&app, buttons[2]),
        Rect::bounds(4, 3 + 25 + 5, 75, 25)
    );
}

#[test]
fn auto_size_labels_and_constraints() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let label = app.create_control::<Label>(Some(f.id()), f.id());
    app.get_mut::<Label>(label)
        .unwrap()
        .set_caption("Hello, world");
    app.sync();
    // The headless metrics are 8x16 per character.
    assert_eq!(bounds(&app, label).size(), Size::new(12 * 8, 16));
    app.get_mut::<Label>(label).unwrap().set_caption("Hi");
    app.sync();
    assert_eq!(bounds(&app, label).size(), Size::new(16, 16));

    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_constraints(SizeConstraints {
            min_width: 100,
            max_height: 20,
            ..Default::default()
        });
    app.control_mut(b).unwrap().ctl_mut().set_size(50, 50);
    app.sync();
    assert_eq!(bounds(&app, b).size(), Size::new(100, 20));
}

#[test]
fn resize_events_fire_once_per_change() {
    use std::cell::Cell;
    use std::rc::Rc;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let p = app.create_control::<Panel>(Some(f.id()), f.id());
    let count = Rc::new(Cell::new(0));
    let c2 = count.clone();
    app.control_mut(p)
        .unwrap()
        .ctl_mut()
        .on_resize
        .set(move |_, _, _| c2.set(c2.get() + 1));
    app.sync();
    assert_eq!(count.get(), 0, "initial bounds do not count as a resize");
    app.control_mut(p).unwrap().ctl_mut().set_size(10, 10);
    app.control_mut(p).unwrap().ctl_mut().set_size(20, 20);
    app.sync();
    assert_eq!(count.get(), 1, "coalesced into one Size message");
    app.control_mut(p).unwrap().ctl_mut().set_position(5, 5);
    app.sync();
    assert_eq!(count.get(), 1, "moving is not resizing");
}

#[test]
fn hidden_controls_do_not_take_part_in_alignment() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(200, 200);
    let top = app.create_control::<Panel>(Some(f.id()), f.id());
    let client = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(top)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Top);
    app.control_mut(top).unwrap().ctl_mut().set_height(50);
    app.control_mut(client)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.sync();
    assert_eq!(bounds(&app, client).top, 50);
    app.control_mut(top).unwrap().ctl_mut().hide();
    app.sync();
    assert_eq!(bounds(&app, client), Rect::bounds(0, 0, 200, 200));
}

/// A form whose anchored controls sit on pages of an aligned page control:
/// neither the sheets' nor the page control's size is in the form file.
const ANCHORED_PAGES: &str = "object F: Form
  ClientWidth = 800
  ClientHeight = 600
  object Pages: PageControl
    Align = alClient
    object Sheet1: TabSheet
      Caption = 'One'
      object Group1: GroupBox
        Left = 8
        Top = 8
        Width = 700
        Height = 500
        Anchors = [akLeft, akTop, akRight, akBottom]
        object Ok1: Button
          Left = 600
          Top = 440
          Width = 75
          Height = 25
          Anchors = [akRight, akBottom]
        end
      end
    end
    object Sheet2: TabSheet
      Caption = 'Two'
      object Group2: GroupBox
        Left = 8
        Top = 8
        Width = 700
        Height = 500
        Anchors = [akLeft, akTop, akRight, akBottom]
        object Ok2: Button
          Left = 600
          Top = 440
          Width = 75
          Height = 25
          Anchors = [akRight, akBottom]
        end
        object Hidden2: Button
          Left = 600
          Top = 400
          Width = 75
          Height = 25
          Anchors = [akRight, akBottom]
          Visible = False
        end
      end
    end
    object Sheet3: TabSheet
      Caption = 'Three'
      object Panel3: Panel
        Align = alClient
        object Ok3: Button
          Left = 600
          Top = 440
          Width = 75
          Height = 25
          Anchors = [akRight, akBottom]
        end
      end
    end
  end
end
";

/// The distances of a control's right and bottom edges to its parent's
/// client edges.
fn far_gaps(app: &App, id: ComponentId) -> (i32, i32) {
    let c = app.control(id).unwrap();
    let p = app.control(c.ctl().parent().unwrap()).unwrap();
    let (b, client) = (c.ctl().bounds(), p.client_rect());
    (client.right - b.right, client.bottom - b.bottom)
}

/// Anchors keep the distances of the form file (Delphi's design-time
/// positions, against the parents' sizes as loaded), also for controls on a
/// page that is not shown at first, inside aligned parents whose size the
/// form file does not hold.
#[test]
fn anchors_on_hidden_pages_keep_their_design_distances() {
    let mut app = App::headless();
    let form = ccl::rfm::load(&mut app, ANCHORED_PAGES)
        .unwrap()
        .root
        .unwrap();
    app.sync();
    let id = |app: &App, name: &str| app.find_component(form, name).unwrap();
    let (group1, ok1, group2, ok2, pages) = (
        id(&app, "Group1"),
        id(&app, "Ok1"),
        id(&app, "Group2"),
        id(&app, "Ok2"),
        id(&app, "Pages"),
    );
    let (hidden2, ok3) = (id(&app, "Hidden2"), id(&app, "Ok3"));
    // Every sheet has the page control's display area, shown or not.
    let sheet1 = app.control(group1).unwrap().ctl().parent().unwrap();
    let sheet2 = app.control(group2).unwrap().ctl().parent().unwrap();
    assert!(!app.control(sheet2).unwrap().ctl().visible());
    assert_eq!(bounds(&app, sheet1), bounds(&app, sheet2));
    // The design distances: the controls as loaded.
    let group_gaps = far_gaps(&app, group1);
    let ok_design = far_gaps(&app, ok1);
    assert_eq!(
        bounds(&app, group1),
        Rect::bounds(8, 8, 700, 500),
        "nothing moves before a resize"
    );
    assert_eq!(far_gaps(&app, group2), group_gaps);
    assert_eq!(far_gaps(&app, ok2), ok_design);
    let hidden_design = far_gaps(&app, hidden2);
    assert_eq!(hidden_design, (ok_design.0, ok_design.1 + 40));
    // An aligned panel without a size in the file: as big as its page.
    let ok3_design = far_gaps(&app, ok3);
    assert_eq!(bounds(&app, ok3), Rect::bounds(600, 440, 75, 25));
    assert_eq!(
        bounds(&app, app.control(ok3).unwrap().ctl().parent().unwrap()).size(),
        bounds(&app, sheet1).size()
    );

    // The second page shown: its controls are where they were designed.
    app.with_taken_as::<PageControl, _>(pages, |app, p| p.select_page_index(app, 1));
    app.sync();
    assert_eq!(bounds(&app, group2), Rect::bounds(8, 8, 700, 500));
    assert_eq!(far_gaps(&app, ok2), ok_design);

    // A bigger form: the anchored edges keep their distances, on both pages.
    app.control_mut(form).unwrap().ctl_mut().set_size(1000, 700);
    app.sync();
    assert_eq!(far_gaps(&app, group2), group_gaps);
    assert_eq!(far_gaps(&app, ok2), ok_design);
    assert_eq!(bounds(&app, group2).size(), Size::new(900, 600));
    // A control shown only now is where its anchors put it.
    app.control_mut(hidden2).unwrap().ctl_mut().show();
    app.sync();
    assert_eq!(far_gaps(&app, hidden2), hidden_design);
    app.with_taken_as::<PageControl, _>(pages, |app, p| p.select_page_index(app, 2));
    app.sync();
    assert_eq!(far_gaps(&app, ok3), ok3_design);
    app.with_taken_as::<PageControl, _>(pages, |app, p| p.select_page_index(app, 0));
    app.sync();
    assert_eq!(far_gaps(&app, group1), group_gaps);
    assert_eq!(far_gaps(&app, ok1), ok_design);
    assert_eq!(bounds(&app, group1).size(), Size::new(900, 600));
}

#[test]
fn scroll_box_range_bars_and_scrolling() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let sb = app.create_control::<ScrollBox>(Some(form.id()), form.id());
    app.control_mut(sb)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 100);
    let b = app.create_control::<Button>(Some(form.id()), sb.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(20, 150, 75, 25);
    app.sync();
    app.idle();
    let s = app.get::<ScrollBox>(sb).unwrap();
    assert_eq!(s.range(), Size::new(95, 175));
    assert_eq!(s.bars(), (false, true), "only the vertical bar is needed");
    assert_eq!(s.viewport(), Size::new(200 - 2 - 17, 100 - 2));
    // Scrolling moves the children by the position; hit testing follows.
    app.with_taken_as::<ScrollBox, _>(sb, |app, s| {
        s.scroll(
            app,
            ScrollArgs {
                horizontal: false,
                code: ScrollCode::Bottom,
            },
        )
    });
    app.sync();
    let pos = app.get::<ScrollBox>(sb).unwrap().position();
    assert_eq!(pos, Point::new(0, 175 - 98));
    let at = Point::new(1 + 30, 1 + 150 - pos.y + 5);
    assert_eq!(
        app.control_at_pos(form.id(), at).map(|(c, _)| c),
        Some(b.id())
    );
    // The wheel scrolls back up.
    app.dispatch(
        sb.id(),
        Message::MouseWheel(MouseWheelArgs {
            shift: ShiftState::empty(),
            delta: 120,
            pos: Point::new(5, 5),
            handled: false,
        }),
    );
    assert_eq!(
        app.get::<ScrollBox>(sb).unwrap().position().y,
        175 - 98 - 24
    );
}

/// A wheel over a control that does not scroll (an edit) goes up to the
/// scroll box around it (`DoMouseWheel`), as over Options > Languages.
#[test]
fn a_wheel_over_an_edit_scrolls_the_scroll_box() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let sb = app.create_control::<ScrollBox>(Some(form.id()), form.id());
    app.control_mut(sb)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 100);
    let e = app.create_control::<Edit>(Some(form.id()), sb.id());
    app.control_mut(e)
        .unwrap()
        .ctl_mut()
        .set_bounds(20, 10, 120, 23);
    let b = app.create_control::<Button>(Some(form.id()), sb.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(20, 300, 75, 25);
    app.sync();
    app.idle();
    let msg = app.dispatch(
        e.id(),
        Message::MouseWheel(MouseWheelArgs {
            shift: ShiftState::empty(),
            delta: -120,
            pos: Point::new(5, 5),
            handled: false,
        }),
    );
    assert!(
        matches!(msg, Some(Message::MouseWheel(a)) if a.handled),
        "the scroll box took the wheel"
    );
    assert_eq!(app.get::<ScrollBox>(sb).unwrap().position().y, 24);
}

/// `Position`: a dialog shown with `MainFormCenter` is centered on the main
/// form, also while the main form is taken out (a command of its own).
#[test]
fn a_dialog_is_centred_on_the_main_form() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    app.control_mut(main)
        .unwrap()
        .ctl_mut()
        .set_bounds(100, 50, 800, 600);
    app.show_form(main.id());
    let dlg = app.create::<Form>(None);
    app.control_mut(dlg)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 100);
    app.get_mut::<Form>(dlg)
        .unwrap()
        .form
        .set_position(Position::MainFormCenter);
    app.with_taken(main.id(), |app, _| app.show_form(dlg.id()));
    assert_eq!(
        bounds(&app, dlg).top_left(),
        Point::new(100 + 300, 50 + 250)
    );
}

/// A 400x300 form with a panel at (280, 10, 80, 100).
fn form_with_panel(anchors: &[AnchorKind]) -> (App, ComponentId, Handle<Panel>) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app[f].ctl_mut().set_size(400, 300);
    let p = app.create_control::<Panel>(Some(f.id()), f.id());
    app[p].ctl.set_bounds(280, 10, 80, 100);
    app[p].ctl.set_anchors(Anchors::of(anchors));
    app.sync();
    (app, f.id(), p)
}

fn resize(app: &mut App, f: ComponentId, w: i32, h: i32) {
    app.control_mut(f).unwrap().ctl_mut().set_size(w, h);
    app.sync();
}

#[test]
fn anchored_controls_return_to_their_design_after_shrinking() {
    use AnchorKind::{Bottom, Left, Right, Top};
    for anchors in [vec![Left, Top, Right, Bottom], vec![Right, Bottom], vec![]] {
        let (mut app, f, p) = form_with_panel(&anchors);
        let designed = bounds(&app, p);
        // Odd sizes: a centered control must not drift by the halves either.
        for (w, h) in [(97, 41), (203, 155), (801, 603), (33, 33)] {
            resize(&mut app, f, w, h);
        }
        resize(&mut app, f, 400, 300);
        assert_eq!(bounds(&app, p), designed, "{anchors:?}");
    }
}

#[test]
fn constraints_do_not_replace_the_design_width() {
    let (mut app, f, p) = form_with_panel(&[AnchorKind::Left, AnchorKind::Right]);
    let mut k = app[p].ctl.constraints();
    k.min_width = 60;
    k.max_width = 100;
    app[p].ctl.set_constraints(k);
    resize(&mut app, f, 200, 300);
    assert_eq!(bounds(&app, p).width(), 60);
    resize(&mut app, f, 900, 300);
    assert_eq!(bounds(&app, p).width(), 100);
    resize(&mut app, f, 400, 300);
    assert_eq!(bounds(&app, p).width(), 80);
}

#[test]
fn an_explicit_change_is_the_new_design() {
    let (mut app, f, p) = form_with_panel(&[AnchorKind::Right]);
    resize(&mut app, f, 300, 300);
    assert_eq!(bounds(&app, p).left, 180);
    app[p].ctl.set_left(150);
    resize(&mut app, f, 400, 300);
    assert_eq!(bounds(&app, p).left, 250);
    // A change of one direction leaves the other's design alone.
    let (mut app, f, p) = form_with_panel(&[AnchorKind::Left, AnchorKind::Right]);
    resize(&mut app, f, 200, 300);
    assert_eq!(bounds(&app, p).width(), 0);
    app[p].ctl.set_height(44);
    resize(&mut app, f, 400, 300);
    assert_eq!(bounds(&app, p).width(), 80);
    assert_eq!(bounds(&app, p).height(), 44);
}

#[test]
fn removing_an_anchor_side_keeps_the_control_where_it_is() {
    let (mut app, _, p) = form_with_panel(&[AnchorKind::Left, AnchorKind::Top]);
    let f = app[p].ctl.parent().unwrap();
    let sibling = app.create_control::<Panel>(Some(f), f);
    app[sibling].ctl.set_bounds(0, 0, 50, 50);
    app[p].ctl.set_anchor_side(
        AnchorKind::Left,
        Some(sibling.id()),
        AnchorSideReference::Bottom,
    );
    app.sync();
    assert_eq!(bounds(&app, p).left, 50);
    app[p]
        .ctl
        .set_anchor_side(AnchorKind::Left, None, AnchorSideReference::Top);
    app.request_align(f);
    app.sync();
    assert_eq!(bounds(&app, p).left, 50);
}
