//! Events, the take-out rule, forms, focus and keyboard routing.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::prelude::*;

#[test]
fn click_handler_gets_sender_and_app() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let l = app.create_control::<Label>(Some(f.id()), f.id());
    let log = Rc::new(RefCell::new(Vec::new()));
    let log2 = log.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |app, sender, _| {
            let btn = sender.downcast_mut::<Button>().unwrap();
            btn.set_caption("Clicked");
            // The sender is not reachable through the app while its event fires…
            assert!(app.get::<Button>(btn.base().id()).is_none());
            // …but every other component is.
            app.get_mut::<Label>(l).unwrap().set_caption("Done");
            log2.borrow_mut().push("click");
        });
    // Multicast: a second subscriber.
    let log3 = log.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .add(move |_, _, _| log3.borrow_mut().push("second"));
    app.click(b);
    assert_eq!(*log.borrow(), vec!["click", "second"]);
    assert_eq!(app.get::<Button>(b).unwrap().caption(), "Clicked");
    assert_eq!(app.get::<Label>(l).unwrap().caption(), "Done");
}

#[test]
fn disabled_button_does_not_click() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let hit = Rc::new(RefCell::new(false));
    let h = hit.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |_, _, _| *h.borrow_mut() = true);
    app.control_mut(b).unwrap().ctl_mut().set_enabled(false);
    app.sync();
    app.click(b);
    assert!(!*hit.borrow());
}

#[test]
fn mouse_routing_hit_tests_nested_controls() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 200);
    let panel = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_bounds(50, 50, 200, 100);
    let b = app.create_control::<Button>(Some(f.id()), panel.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 75, 25);
    let clicks = Rc::new(RefCell::new(Vec::<(i32, i32)>::new()));
    let c = clicks.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_mouse_down
        .set(move |_, _, a| c.borrow_mut().push((a.x, a.y)));
    app.show_form(f);
    // Panel client origin is (1,1) because of its bevel; button at 50+1+10.
    app.click_at(f.id(), Point::new(65, 65));
    assert_eq!(*clicks.borrow(), vec![(4, 4)]);
    assert_eq!(app.focused(), Some(b.id()), "clicking focuses a tab stop");
    let hit = app
        .control_at_pos(f.id(), Point::new(5, 5))
        .map(|(id, _)| id);
    assert_eq!(hit, Some(f.id()));
}

#[test]
fn modal_dialog_with_modal_result_buttons() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    let dlg = app.create_form::<Form>();
    let ok = app.create_control::<Button>(Some(dlg.id()), dlg.id());
    {
        let b = app.get_mut::<Button>(ok).unwrap();
        b.set_modal_result(ModalResult::Ok);
        b.set_default(true);
    }
    app.show_form(main);
    // Drive the dialog from an idle handler: press Enter once it is active.
    let pressed = Rc::new(RefCell::new(false));
    let p = pressed.clone();
    app.on_idle.set(move |app, _| {
        if app.screen.active_form() == Some(dlg.id()) && !*p.borrow() {
            *p.borrow_mut() = true;
            app.key_down(VirtualKey::RETURN, ShiftState::empty());
        }
    });
    let result = app.show_modal(dlg);
    assert_eq!(result, ModalResult::Ok);
    assert!(
        !app.control(dlg).unwrap().ctl().visible(),
        "hidden after ShowModal"
    );
    assert_eq!(app.screen.active_form(), Some(main.id()));
}

/// Presses Escape once `dlg` is active and returns how its modal loop ended.
fn escape_in_modal(app: &mut App, dlg: Handle<Form>) -> (ModalResult, bool) {
    let pressed = Rc::new(RefCell::new(false));
    let p = pressed.clone();
    app.on_idle.set(move |app, _| {
        if app.screen.active_form() == Some(dlg.id()) && !*p.borrow() {
            *p.borrow_mut() = true;
            app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
        }
    });
    let result = app.show_modal(dlg);
    let pressed = *pressed.borrow();
    (result, pressed)
}

#[test]
fn escape_closes_a_modal_form_that_has_no_cancel_button() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    let dlg = app.create_form::<Form>();
    app.show_form(main);
    let (result, pressed) = escape_in_modal(&mut app, dlg);
    assert!(pressed);
    assert_eq!(result, ModalResult::Cancel);
}

#[test]
fn escape_leaves_a_yes_no_question_open() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    let dlg = app.create_form::<Form>();
    let yes = app.create_control::<Button>(Some(dlg.id()), dlg.id());
    app[yes].set_modal_result(ModalResult::Yes);
    app.show_form(main);
    app.on_idle.set(move |app, _| {
        if app.screen.active_form() == Some(dlg.id()) {
            app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
            assert_eq!(app.modal_result(dlg.id()), Some(ModalResult::None));
            app[dlg].set_modal_result(ModalResult::Yes);
        }
    });
    assert_eq!(app.show_modal(dlg), ModalResult::Yes);
}

#[test]
fn close_query_can_veto_and_close_actions() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    let other = app.create_form::<Form>();
    let veto = Rc::new(RefCell::new(true));
    let v = veto.clone();
    app.form_mut(other)
        .unwrap()
        .form_mut()
        .on_close_query
        .set(move |_, _, a| a.can_close = !*v.borrow());
    let closed = Rc::new(RefCell::new(None));
    let c = closed.clone();
    app.form_mut(other)
        .unwrap()
        .form_mut()
        .on_close
        .set(move |_, _, a| *c.borrow_mut() = Some(a.action));
    app.show_form(main);
    app.show_form(other);
    assert!(!app.close_form(other));
    assert!(app.control(other).unwrap().ctl().visible());
    *veto.borrow_mut() = false;
    assert!(app.close_form(other));
    assert_eq!(
        *closed.borrow(),
        Some(CloseAction::Hide),
        "non-main forms hide by default"
    );
    assert!(!app.control(other).unwrap().ctl().visible());
    assert!(app.exists(other.id()));
    // Closing the main form frees it and terminates.
    assert!(app.close_form(main));
    app.process_messages();
    assert!(!app.exists(main.id()));
    assert!(app.terminated());
}

#[test]
fn typing_backspace_tab_shift_tab_and_escape_route_to_the_focused_control_and_cancel_button() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let e1 = app.create_control::<Edit>(Some(f.id()), f.id());
    let e2 = app.create_control::<Edit>(Some(f.id()), f.id());
    let cancel = app.create_control::<Button>(Some(f.id()), f.id());
    app.get_mut::<Button>(cancel).unwrap().set_cancel(true);
    let cancelled = Rc::new(RefCell::new(false));
    let c = cancelled.clone();
    app.get_mut::<Button>(cancel)
        .unwrap()
        .on_click
        .set(move |_, _, _| *c.borrow_mut() = true);
    app.show_form(f);
    assert_eq!(
        app.focused(),
        Some(e1.id()),
        "first tab stop gets focus on activation"
    );
    app.type_text("abc");
    assert_eq!(app.get::<Edit>(e1).unwrap().text(), "abc");
    app.key_down(VirtualKey::BACK, ShiftState::empty());
    assert_eq!(app.get::<Edit>(e1).unwrap().text(), "ab");
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    assert_eq!(app.focused(), Some(e2.id()));
    app.key_down(VirtualKey::TAB, ShiftState::of(&[ShiftKey::Shift]));
    assert_eq!(app.focused(), Some(e1.id()));
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    assert!(*cancelled.borrow(), "Esc clicks the Cancel button");

    // KeyPreview on the form swallows keys before the control sees them.
    app.form_mut(f).unwrap().form_mut().set_key_preview(true);
    app.form_mut(f)
        .unwrap()
        .ctl_mut()
        .on_key_press
        .set(|_, _, a| {
            if a.ch == Some('x') {
                a.ch = None;
            }
        });
    // Tabbing back selected all of E1 (AutoSelect): End puts the caret
    // after the text again.
    app.key_down(VirtualKey::END, ShiftState::empty());
    app.type_text("xy");
    assert_eq!(app.get::<Edit>(e1).unwrap().text(), "aby");
}

#[test]
fn checkbox_toggle_radio_group_exclusion_and_listbox_multiselect_fire_change_events() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let cb = app.create_control::<CheckBox>(Some(f.id()), f.id());
    let r1 = app.create_control::<RadioButton>(Some(f.id()), f.id());
    let r2 = app.create_control::<RadioButton>(Some(f.id()), f.id());
    let lb = app.create_control::<ListBox>(Some(f.id()), f.id());
    let changes = Rc::new(RefCell::new(0));
    let c = changes.clone();
    app.get_mut::<CheckBox>(cb)
        .unwrap()
        .on_change
        .set(move |_, _, _| *c.borrow_mut() += 1);
    app.click(cb);
    assert!(app.get::<CheckBox>(cb).unwrap().checked());
    app.click(cb);
    assert!(!app.get::<CheckBox>(cb).unwrap().checked());
    assert_eq!(*changes.borrow(), 2);

    app.click(r1);
    app.click(r2);
    assert!(!app.get::<RadioButton>(r1).unwrap().checked());
    assert!(app.get::<RadioButton>(r2).unwrap().checked());

    {
        let l = app.get_mut::<ListBox>(lb).unwrap();
        l.items_mut().add("one");
        l.items_mut().add("two");
        l.items_mut().add("three");
    }
    let sel = Rc::new(RefCell::new(Vec::new()));
    let s = sel.clone();
    app.get_mut::<ListBox>(lb)
        .unwrap()
        .on_selection_change
        .set(move |_, sender, _| {
            s.borrow_mut()
                .push(sender.downcast_ref::<ListBox>().unwrap().item_index());
        });
    app.show_form(f);
    app.set_focus(lb.id());
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    app.key_down(VirtualKey::END, ShiftState::empty());
    assert_eq!(*sel.borrow(), vec![0, 1, 2]);
    assert_eq!(
        app.get::<ListBox>(lb).unwrap().selected_text(),
        Some("three")
    );
}

#[test]
fn actions_drive_controls_and_shortcuts() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let list = app.create::<ActionList>(Some(f.id()));
    let act = app.create::<Action>(Some(f.id()));
    app.with_taken(act.id(), |app, a| {
        a.set_parent_component(app, Some(list.id()))
    });
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let cb = app.create_control::<CheckBox>(Some(f.id()), f.id());
    let runs = Rc::new(RefCell::new(0));
    let r = runs.clone();
    {
        let a = app.get_mut::<Action>(act).unwrap();
        a.set_caption("&Save");
        a.set_shortcut(ShortCut::parse("Ctrl+S").unwrap());
        a.set_auto_check(true);
        a.on_execute.set(move |_, _, _| *r.borrow_mut() += 1);
    }
    app.set_action(b.id(), Some(act.id()));
    app.set_action(cb.id(), Some(act.id()));
    app.sync();
    assert_eq!(app.get::<Button>(b).unwrap().caption(), "&Save");
    assert_eq!(
        app.get::<ActionList>(list).unwrap().actions(&app),
        vec![act.id()]
    );

    app.click(b);
    assert_eq!(*runs.borrow(), 1);
    app.pump(1); // idle propagates the auto-checked state
    assert!(app.get::<CheckBox>(cb).unwrap().checked());

    assert!(app.key_down(
        VirtualKey::from_char('s'),
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    assert_eq!(*runs.borrow(), 2);

    // OnUpdate disables the action during idle; clients follow.
    app.get_mut::<Action>(act)
        .unwrap()
        .on_update
        .set(|_, sender, _| {
            sender.downcast_mut::<Action>().unwrap().set_enabled(false);
        });
    app.pump(1);
    assert!(!app.control(b).unwrap().ctl().enabled());
    assert!(!app.key_down(
        VirtualKey::from_char('s'),
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    assert_eq!(*runs.borrow(), 2);
}

#[test]
fn timers_fire_from_idle() {
    let mut app = App::headless();
    let t = app.create::<Timer>(None);
    let ticks = Rc::new(RefCell::new(0));
    let tk = ticks.clone();
    {
        let timer = app.get_mut::<Timer>(t).unwrap();
        timer.on_timer.set(move |_, _, _| *tk.borrow_mut() += 1);
        timer.set_interval(5);
    }
    std::thread::sleep(std::time::Duration::from_millis(8));
    app.pump(1);
    assert_eq!(*ticks.borrow(), 1);
    app.get_mut::<Timer>(t).unwrap().set_enabled(false);
    std::thread::sleep(std::time::Duration::from_millis(8));
    app.pump(1);
    assert_eq!(*ticks.borrow(), 1);
}

ccl::form! {
    pub Form1 {
        Edit1: Edit,
        Button1: Button,
    }
}

fn button1_click(app: &mut Form1, sender: &mut Button, _: &mut ()) {
    let text = app.Edit1().text().to_string();
    sender.set_caption(format!("got {text}"));
    app.Edit1().set_text("Hello");
    let form = app.controls().form;
    assert!(app.form(form).is_some(), "app is still the App");
}

#[test]
fn form_handlers_reach_the_form_s_controls_by_name() {
    let mut app = App::headless();
    app.methods.register_form("Button1Click", button1_click);
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form\n  object Edit1: Edit\n    Text = 'x'\n  end\n  object Button1: Button\n    OnClick = Button1Click\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    let b = app.find::<Button>(f.id(), "Button1").unwrap();
    let e = app.find::<Edit>(f.id(), "Edit1").unwrap();
    app.click(b);
    assert_eq!(app[b].caption(), "got x");
    assert_eq!(app[e].text(), "Hello");
}

#[test]
fn a_lean_app_loads_its_form_with_only_the_classes_it_registers() {
    let mut app = App::lean(Box::new(ccl::widgetset::NoGui::new()));
    assert!(
        !app.classes.contains("Button"),
        "nothing but Form until registered"
    );
    register_classes(&mut app.classes);
    let f = app.create_form::<Form>();
    let rfm =
        "object Form1: Form\n  object Edit1: Edit\n  end\n  object Button1: Button\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(app.find::<Button>(f.id(), "Button1").is_some());
    assert!(
        ccl::rfm::load_into(
            &mut app,
            f,
            "object Form1: Form\n  object L: Label\n  end\nend\n"
        )
        .is_err(),
        "an unregistered class does not load"
    );
}

// ---- keyboard navigation -----------------------------------------------------

#[test]
fn tab_order_follows_the_screen_until_set() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    // Made out of screen order: the bottom row first, then right to left.
    let ok = app.create_control::<Button>(Some(f.id()), f.id());
    app[ok].ctl.set_bounds(10, 100, 75, 25);
    let last = app.create_control::<Edit>(Some(f.id()), f.id());
    app[last].ctl.set_bounds(120, 40, 100, 23);
    let first = app.create_control::<Edit>(Some(f.id()), f.id());
    app[first].ctl.set_bounds(120, 10, 100, 23);
    // A little higher than the edit beside it: still the same row.
    let beside = app.create_control::<CheckBox>(Some(f.id()), f.id());
    app[beside].ctl.set_bounds(10, 42, 100, 17);
    let left_top = app.create_control::<Edit>(Some(f.id()), f.id());
    app[left_top].ctl.set_bounds(10, 12, 100, 23);
    app.show_form(f);
    let ids = |v: &[ComponentId]| v.to_vec();
    assert_eq!(
        app.tab_order_list(f.id()),
        ids(&[left_top.id(), first.id(), beside.id(), last.id(), ok.id()])
    );
    assert_eq!(app.focused(), Some(left_top.id()));
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    assert_eq!(app.focused(), Some(first.id()));
    app.key_down(VirtualKey::TAB, ShiftState::of(&[ShiftKey::Shift]));
    assert_eq!(app.focused(), Some(left_top.id()));
    // Once a TabOrder is given, the siblings go by it.
    app.control_mut(ok).unwrap().ctl_mut().set_tab_order(0);
    assert_eq!(app.tab_order_list(f.id())[0], ok.id());
}

#[test]
fn ctrl_tab_and_ctrl_page_keys_cycle_the_pages_around_the_focus() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    app[pc].ctl.set_bounds(0, 0, 300, 200);
    let mut edits = Vec::new();
    for caption in ["&General", "&Editor", "&Keys"] {
        let page = app.create_control::<TabSheet>(Some(f.id()), pc.id());
        app[page].set_caption(caption);
        let e = app.create_control::<Edit>(Some(f.id()), page.id());
        edits.push((page.id(), e.id()));
    }
    app.show_form(f);
    app.set_focus(edits[0].1);
    let active = |app: &App| app[pc].active_page();
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    assert!(app.key_down(VirtualKey::TAB, ctrl));
    assert_eq!(active(&app), Some(edits[1].0));
    assert_eq!(
        app.focused(),
        Some(edits[1].1),
        "focus goes to the new page"
    );
    assert!(app.key_down(VirtualKey::NEXT, ctrl));
    assert_eq!(active(&app), Some(edits[2].0));
    assert!(app.key_down(VirtualKey::TAB, ctrl));
    assert_eq!(active(&app), Some(edits[0].0), "wraps around");
    assert!(app.key_down(
        VirtualKey::TAB,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])
    ));
    assert_eq!(active(&app), Some(edits[2].0));
    assert!(app.key_down(VirtualKey::PRIOR, ctrl));
    assert_eq!(active(&app), Some(edits[1].0));
    // With the tabs focused, the arrows move between them and focus stays.
    app.set_focus(pc.id());
    app.key_down(VirtualKey::RIGHT, ShiftState::empty());
    assert_eq!(active(&app), Some(edits[2].0));
    assert_eq!(app.focused(), Some(pc.id()));
    // Ctrl+Tab no longer moves to the next control.
    app.key_down(VirtualKey::TAB, ctrl);
    assert_eq!(app.focused(), Some(pc.id()));
}

#[test]
fn alt_and_a_tab_letter_selects_its_page() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let pages: Vec<ComponentId> = ["&General", "&Editor", "Key &Mappings"]
        .into_iter()
        .map(|c| {
            let p = app.create_control::<TabSheet>(Some(f.id()), pc.id());
            app[p].set_caption(c);
            p.id()
        })
        .collect();
    let e = app.create_control::<Edit>(Some(f.id()), pages[0]);
    app.show_form(f);
    app.set_focus(e.id());
    let alt = ShiftState::of(&[ShiftKey::Alt]);
    assert!(app.has_accelerator('m'));
    assert!(app.key_down(VirtualKey::from_char('M'), alt));
    assert_eq!(app[pc].active_page(), Some(pages[2]));
    assert_eq!(app.focused(), Some(pc.id()), "the tabs take the focus");
    assert!(app.key_down(VirtualKey::from_char('E'), alt));
    assert_eq!(app[pc].active_page(), Some(pages[1]));
    assert!(!app.has_accelerator('x'));
    // The tab measures and draws without the marker.
    let rects = app[pc].tab_rects(&app, app.metrics());
    assert_eq!(rects.len(), 3);
}

#[test]
fn a_label_letter_focuses_the_control_after_it() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let l = app.create_control::<Label>(Some(f.id()), f.id());
    app[l].set_caption("&Name:");
    let name = app.create_control::<Edit>(Some(f.id()), f.id());
    let other = app.create_control::<Edit>(Some(f.id()), f.id());
    app.show_form(f);
    app.set_focus(other.id());
    assert!(app.key_down(VirtualKey::from_char('N'), ShiftState::of(&[ShiftKey::Alt])));
    assert_eq!(app.focused(), Some(name.id()));
}

#[test]
fn page_keys_switch_tabs_even_from_a_list_that_wants_page_down() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tabs = app.create_control::<ccl::comctrls::TabControl>(Some(f.id()), f.id());
    app[tabs].set_tabs(vec![
        "&Applications".into(),
        "&Templates".into(),
        "&Samples".into(),
    ]);
    let list = app.create_control::<ListBox>(Some(f.id()), tabs.id());
    app[list]
        .items_mut()
        .set_from_vec((0..40).map(|i| i.to_string()).collect());
    app.show_form(f);
    app.set_focus(list.id());
    assert!(app.takes_page_key(
        list.id(),
        VirtualKey::NEXT,
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    assert!(app.key_down(VirtualKey::NEXT, ShiftState::of(&[ShiftKey::Ctrl])));
    assert_eq!(app[tabs].tab_index(), 1);
    assert!(app.key_down(VirtualKey::PRIOR, ShiftState::of(&[ShiftKey::Ctrl])));
    assert_eq!(app[tabs].tab_index(), 0);
    assert_eq!(app.focused(), Some(list.id()));
    // Alt + a tab's letter.
    assert!(app.key_down(VirtualKey::from_char('S'), ShiftState::of(&[ShiftKey::Alt])));
    assert_eq!(app[tabs].tab_index(), 2);
    // Plain PgDn is still the list's.
    assert!(!app.takes_page_key(list.id(), VirtualKey::NEXT, ShiftState::empty()));
}

#[test]
fn a_destroyed_control_does_not_silence_the_form_s_handlers() {
    let mut app = App::headless();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let h = heard.clone();
    app.methods.register_form(
        "Button1Click",
        move |app: &mut Form1, sender: &mut Button, _: &mut ()| {
            let edit = app.controls().Edit1;
            h.borrow_mut()
                .push((sender.name().to_string(), app.get::<Edit>(edit).is_some()));
        },
    );
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form\n  object Edit1: Edit\n  end\n  object Button1: Button\n    OnClick = Button1Click\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    let b = app.find::<Button>(f.id(), "Button1").unwrap();
    let e = app.find::<Edit>(f.id(), "Edit1").unwrap();
    app.click(b);
    app.destroy(e.id());
    app.click(b);
    let name = "Button1".to_string();
    assert_eq!(*heard.borrow(), [(name.clone(), true), (name, false)]);
}

fn logging_timer(app: &mut App) -> (Handle<Timer>, Rc<RefCell<Vec<&'static str>>>) {
    let t = app.create::<Timer>(None);
    let log = Rc::new(RefCell::new(Vec::new()));
    let (start, stop, tick) = (log.clone(), log.clone(), log.clone());
    let timer = &mut app[t];
    timer
        .on_start_timer
        .set(move |_, _, _| start.borrow_mut().push("start"));
    timer
        .on_stop_timer
        .set(move |_, _, _| stop.borrow_mut().push("stop"));
    timer
        .on_timer
        .set(move |_, _, _| tick.borrow_mut().push("tick"));
    (t, log)
}

#[test]
fn a_timer_tells_when_it_starts_and_stops() {
    let mut app = App::headless();
    let (t, log) = logging_timer(&mut app);
    app[t].set_interval(60_000);
    app.pump(2);
    assert_eq!(log.take(), ["start"]);
    app[t].set_enabled(false);
    app.pump(2);
    assert_eq!(log.take(), ["stop"]);
    // Never ran in between: nothing to tell.
    app[t].set_enabled(true);
    app[t].set_enabled(false);
    app.pump(2);
    assert!(log.take().is_empty());
    app[t].set_enabled(true);
    app.pump(1);
    app[t].set_enabled(false);
    app[t].set_enabled(true);
    // Setting it again, or another interval, is not a transition.
    app[t].set_enabled(true);
    app[t].set_interval(50_000);
    app.pump(2);
    assert_eq!(log.take(), ["start", "stop", "start"]);
}

#[test]
fn a_late_timer_keeps_its_beat_and_skips_missed_ticks() {
    let mut app = App::headless();
    let (t, log) = logging_timer(&mut app);
    app[t].set_interval(20);
    app.pump(1);
    let due = app[t].deadline().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(75));
    app.pump(1);
    assert_eq!(log.take(), ["start", "tick"]);
    let late = app[t].deadline().unwrap() - due;
    assert!(late.as_millis() >= 40, "{late:?}");
    assert_eq!(late.as_nanos() % 20_000_000, 0, "{late:?}");
}
