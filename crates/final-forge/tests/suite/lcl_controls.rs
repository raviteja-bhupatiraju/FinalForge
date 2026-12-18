//! The Lazarus palette controls: buttons, groups, spin edits, sliders,
//! lists, shapes, and how they stream and behave in the designer.

use ccl::buttons::{BitBtn, BitBtnKind, SpeedButton};
use ccl::checklst::CheckListBox;
use ccl::comctrls::{TabControl, TrackBar, UpDown, UpDownButton};
use ccl::extctrls::{CheckGroup, LabeledEdit, RadioGroup};
use ccl::prelude::*;
use ccl::spin::SpinEdit;
use ccl::stdctrls::{CheckBoxState, ScrollBar};
use final_forge::designer::{DesignSurface, bounds_in_root};

fn form() -> (App, ComponentId) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(500, 400);
    app.show_form(f);
    (app, f.id())
}

#[test]
fn speed_buttons_in_a_group_act_like_radio_buttons() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let a = app.create_control::<SpeedButton>(Some(f), f);
    let b = app.create_control::<SpeedButton>(Some(f), f);
    for h in [a, b] {
        app.get_mut::<SpeedButton>(h).unwrap().set_group_index(1);
    }
    app.click(a.id());
    assert!(app.get::<SpeedButton>(a).unwrap().down());
    app.click(b.id());
    assert!(
        !app.get::<SpeedButton>(a).unwrap().down() && app.get::<SpeedButton>(b).unwrap().down()
    );
    // Without AllowAllUp the down button stays down.
    app.click(b.id());
    assert!(app.get::<SpeedButton>(b).unwrap().down());
    // GroupIndex 0 never stays down.
    let c = app.create_control::<SpeedButton>(Some(f), f);
    app.get_mut::<SpeedButton>(c).unwrap().set_down(true);
    assert!(!app.get::<SpeedButton>(c).unwrap().down());
}

#[test]
fn bitbtn_kind_sets_caption_result_and_default() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let ok = app.create_control::<BitBtn>(Some(f), f);
    app.get_mut::<BitBtn>(ok).unwrap().set_kind(BitBtnKind::Ok);
    let b = app.get::<BitBtn>(ok).unwrap();
    assert_eq!(
        (b.caption(), b.modal_result(), b.default()),
        ("&OK", ModalResult::Ok, true)
    );
    // Enter on the form clicks the default button, whatever its class.
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let c2 = clicked.clone();
    app.get_mut::<BitBtn>(ok)
        .unwrap()
        .on_click
        .set(move |_, _, _| c2.set(true));
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert!(clicked.get());
}

#[test]
fn radio_group_buttons_follow_items_and_report_selection() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let g = app.create_control::<RadioGroup>(Some(f), f);
    app.get_mut::<RadioGroup>(g).unwrap().set_items(vec![
        "Red".into(),
        "Green".into(),
        "Blue".into(),
    ]);
    app.idle();
    let buttons = app.get::<RadioGroup>(g).unwrap().buttons().to_vec();
    assert_eq!(buttons.len(), 3);
    app.click(buttons[1]);
    app.sync();
    assert_eq!(app.get::<RadioGroup>(g).unwrap().item_index(), 1);
    // Columns lay the buttons out side by side.
    app.get_mut::<RadioGroup>(g).unwrap().set_columns(3);
    app.sync();
    let tops: Vec<i32> = buttons
        .iter()
        .map(|b| app.control(*b).unwrap().ctl().top())
        .collect();
    assert!(tops.iter().all(|t| *t == tops[0]), "{tops:?}");
    // The buttons belong to the group and are not streamed.
    app.get_mut::<Form>(f).unwrap().form.ctl.base.set_name("F");
    app.get_dyn_mut(g.id())
        .unwrap()
        .base_mut()
        .set_name("Colors");
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("object Colors: RadioGroup") && !text.contains("RadioButton"),
        "{text}"
    );
    assert!(text.contains("ItemIndex = 1"), "{text}");
}

#[test]
fn check_group_and_check_list_box() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let g = app.create_control::<CheckGroup>(Some(f), f);
    app.get_mut::<CheckGroup>(g)
        .unwrap()
        .set_items(vec!["A".into(), "B".into()]);
    app.idle();
    let boxes = app.get::<CheckGroup>(g).unwrap().boxes().to_vec();
    app.click(boxes[1]);
    app.sync();
    assert!(app.get::<CheckGroup>(g).unwrap().checked(1));
    let l = app.create_control::<CheckListBox>(Some(f), f);
    {
        let c = app.get_mut::<CheckListBox>(l).unwrap();
        c.add("one");
        c.add("two");
        c.set_allow_grayed(true);
    }
    app.with_taken_as::<CheckListBox, _>(l, |app, c| {
        c.toggle(app, 0);
        c.toggle(app, 0);
    });
    assert_eq!(
        app.get::<CheckListBox>(l).unwrap().state(0),
        CheckBoxState::Grayed
    );
    // A click on the box area of the second row checks it.
    let rh = app
        .get::<CheckListBox>(l)
        .unwrap()
        .row_height(app.metrics());
    app.dispatch(
        l.id(),
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: 2,
            y: rh + 2,
        }),
    );
    assert_eq!(
        app.get::<CheckListBox>(l).unwrap().checked_indexes(),
        vec![1]
    );
}

#[test]
fn spin_edit_steps_and_clamps() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let s = app.create_control::<SpinEdit>(Some(f), f);
    {
        let se = app.get_mut::<SpinEdit>(s).unwrap();
        se.set_max_value(5);
        se.set_value(4);
    }
    app.sync();
    let arrows = app.control(s).unwrap().ctl().children()[1];
    for _ in 0..3 {
        app.with_taken_as::<UpDown, _>(arrows, |app, u| u.step(app, UpDownButton::Next));
    }
    assert_eq!(app.get::<SpinEdit>(s).unwrap().value(), 5);
    let edit = app.control(s).unwrap().ctl().children()[0];
    assert_eq!(app.get::<Edit>(edit).unwrap().text(), "5");
}

#[test]
fn up_down_writes_its_associate() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let e = app.create_control::<Edit>(Some(f), f);
    let u = app.create_control::<UpDown>(Some(f), f);
    {
        let ud = app.get_mut::<UpDown>(u).unwrap();
        ud.set_associate(Some(e.id()));
        ud.set_max(2000);
        ud.set_increment(600);
    }
    for _ in 0..2 {
        app.with_taken_as::<UpDown, _>(u, |app, ud| ud.step(app, UpDownButton::Next));
    }
    assert_eq!(app.get::<Edit>(e).unwrap().text(), "1,200");
}

#[test]
fn track_bar_scroll_bar_and_tab_control_keys() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let t = app.create_control::<TrackBar>(Some(f), f);
    app.set_focus(t.id());
    app.key_down(VirtualKey::END, ShiftState::empty());
    app.key_down(VirtualKey::PRIOR, ShiftState::empty());
    assert_eq!(app.get::<TrackBar>(t).unwrap().position(), 8);
    let s = app.create_control::<ScrollBar>(Some(f), f);
    {
        let sb = app.get_mut::<ScrollBar>(s).unwrap();
        sb.set_page_size(10);
        sb.set_large_change(10);
    }
    app.set_focus(s.id());
    app.key_down(VirtualKey::END, ShiftState::empty());
    assert_eq!(
        app.get::<ScrollBar>(s).unwrap().position(),
        91,
        "the thumb stops at Max - PageSize + 1"
    );
    let tc = app.create_control::<TabControl>(Some(f), f);
    app.get_mut::<TabControl>(tc)
        .unwrap()
        .set_tabs(vec!["One".into(), "Two".into()]);
    app.set_focus(tc.id());
    app.key_down(VirtualKey::RIGHT, ShiftState::empty());
    assert_eq!(app.get::<TabControl>(tc).unwrap().tab_index(), 1);
}

#[test]
fn labeled_edit_keeps_text_in_its_edit() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let le = app.create_control::<LabeledEdit>(Some(f), f);
    {
        let l = app.get_mut::<LabeledEdit>(le).unwrap();
        l.set_label_caption("Name");
        l.set_text("Ada");
    }
    app.idle();
    let edit = app.get::<LabeledEdit>(le).unwrap().edit().unwrap();
    assert_eq!(app.get::<Edit>(edit).unwrap().text(), "Ada");
    app.dispatch(edit, Message::NativeTextChanged("Grace".into()));
    app.sync();
    assert_eq!(app.get::<LabeledEdit>(le).unwrap().text(), "Grace");
}

#[test]
fn designer_selects_composites_not_their_parts() {
    final_forge::register_languages();
    let mut app = App::headless();
    let host = app.create_form::<Form>();
    app.control_mut(host).unwrap().ctl_mut().set_size(600, 500);
    let root = app.create::<Form>(None);
    app.get_mut::<Form>(root)
        .unwrap()
        .form
        .ctl
        .set_bounds(20, 30, 400, 300);
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, root.id());
    app.show_form(host);
    let spin = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "SpinEdit", Point::new(40, 40))
        })
        .flatten()
        .unwrap();
    app.sync();
    // A click on the spin edit's inner edit selects the spin edit.
    let r = bounds_in_root(&app, root.id(), spin);
    let at = Point::new(r.left + 5, r.top + 5);
    let hit = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .hit_control(&app, at);
    assert_eq!(hit, spin);
    // Select All leaves the parts out.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_all(app));
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selection(),
        &[spin]
    );
}

#[test]
fn hints_show_after_the_pause_and_follow_parent_show_hint() {
    final_forge::register_languages();
    let (mut app, f) = form();
    let panel = app.create_control::<Panel>(Some(f), f);
    app.control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 100);
    app.control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_show_hint(true);
    let b = app.create_control::<Button>(Some(f), panel.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 80, 25);
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_hint("Saves the file");
    app.sync();
    app.screen.hint_pause = std::time::Duration::ZERO;
    app.mouse_move(f, ShiftState::empty(), Point::new(20, 20));
    app.idle();
    assert_eq!(
        app.current_hint(),
        Some("Saves the file"),
        "ParentShowHint takes the panel's ShowHint"
    );
    // Moving away hides it; a press suppresses it until the mouse moves on.
    app.mouse_move(f, ShiftState::empty(), Point::new(300, 300));
    assert_eq!(app.current_hint(), None);
    app.mouse_move(f, ShiftState::empty(), Point::new(20, 20));
    app.mouse_down(
        f,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 20),
    );
    app.mouse_up(
        f,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 20),
    );
    app.idle();
    assert_eq!(app.current_hint(), None);
}

#[test]
fn list_view_report_sorting_checks_and_streaming() {
    final_forge::register_languages();
    use ccl::comctrls::{ListItem, ListView, SortDirection};
    let (mut app, f) = form();
    let lv = app.create_control::<ListView>(Some(f), f);
    {
        let l = app.get_mut::<ListView>(lv).unwrap();
        l.add_column("Name", 100);
        l.add_column("Age", 60);
        l.set_checkboxes(true);
        l.add_item(ListItem::new("Grace", &["85"]));
        l.add_item(ListItem::new("Ada", &["36"]));
        l.add_item(ListItem::new("Linus", &["9"]));
    }
    // A click on the "Age" header sorts numerically; again reverses.
    let rh = app.get::<ListView>(lv).unwrap().row_height(app.metrics());
    let click_header = |app: &mut App, x: i32| {
        app.dispatch(
            lv.id(),
            Message::MouseDown(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y: 2,
            }),
        )
    };
    click_header(&mut app, 120);
    let names: Vec<String> = app
        .get::<ListView>(lv)
        .unwrap()
        .items()
        .iter()
        .map(|i| i.caption.clone())
        .collect();
    assert_eq!(names, vec!["Linus", "Ada", "Grace"]);
    click_header(&mut app, 120);
    assert_eq!(
        app.get::<ListView>(lv).unwrap().sort_direction(),
        SortDirection::Descending
    );
    assert_eq!(app.get::<ListView>(lv).unwrap().items()[0].caption, "Grace");
    // A click in the check column of the second row checks it.
    let hh = rh;
    app.dispatch(
        lv.id(),
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: 2,
            y: hh + rh + 2,
        }),
    );
    let l = app.get::<ListView>(lv).unwrap();
    assert_eq!(l.selected(), Some(1));
    assert!(l.items()[1].checked);
    // Columns and items stream.
    app.get_dyn_mut(lv.id())
        .unwrap()
        .base_mut()
        .set_name("People");
    app.get_dyn_mut(f).unwrap().base_mut().set_name("F");
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("Columns = <") && text.contains("Caption = 'Age'"),
        "{text}"
    );
    assert!(text.contains("Grace"), "{text}");
}

#[test]
fn edit_button_reports_clicks_and_text() {
    final_forge::register_languages();
    use ccl::editbtn::EditButton;
    let (mut app, f) = form();
    let eb = app.create_control::<EditButton>(Some(f), f);
    let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
    let c2 = clicks.clone();
    app.get_mut::<EditButton>(eb)
        .unwrap()
        .on_button_click
        .set(move |_, _, _| c2.set(c2.get() + 1));
    app.get_mut::<EditButton>(eb).unwrap().set_text("abc");
    app.idle();
    let parts = app.control(eb).unwrap().ctl().children().to_vec();
    assert_eq!(app.get::<Edit>(parts[0]).unwrap().text(), "abc");
    app.click(parts[1]);
    app.sync();
    assert_eq!(clicks.get(), 1);
    app.dispatch(parts[0], Message::NativeTextChanged("xyz".into()));
    app.sync();
    assert_eq!(app.get::<EditButton>(eb).unwrap().text(), "xyz");
}

#[test]
fn a_dragged_splitter_resizes_at_most_once_a_frame_and_ends_where_released() {
    final_forge::register_languages();
    use ccl::extctrls::{Panel, Splitter};
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app[f].form.ctl.set_bounds(0, 0, 600, 400);
    let left = app.create_control::<Panel>(Some(f.id()), f.id());
    app[left].set_bounds(0, 0, 200, 400);
    app[left].set_align(Align::Left);
    let split = app.create_control::<Splitter>(Some(f.id()), f.id());
    app[split].set_bounds(200, 0, 5, 400);
    app.show_form(f);
    let width = |app: &App| app.control(left.id()).unwrap().ctl().width();
    let x = app.control(split.id()).unwrap().ctl().left() + 2;
    app.mouse_down(
        f.id(),
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Left]),
        Point::new(x, 100),
    );
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(x + 10, 100));
    assert_eq!(width(&app), 210, "the first move resizes at once");
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(x + 20, 100));
    assert_eq!(width(&app), 210, "the next one, right after, waits");
    std::thread::sleep(std::time::Duration::from_millis(20));
    app.idle();
    assert_eq!(width(&app), 220, "and comes at idle a frame later");
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(x + 30, 100));
    app.mouse_up(
        f.id(),
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(x + 30, 100),
    );
    assert_eq!(width(&app), 230, "releasing applies the last position");
}
