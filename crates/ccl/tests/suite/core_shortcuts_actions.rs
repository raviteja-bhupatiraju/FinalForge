//! Shortcuts and actions: form scoping, chords, update-first, parsing, Lazarus integers and radio-like groups.

use std::cell::Cell;
use std::rc::Rc;

use ccl::prelude::*;

#[test]
fn shortcut_ignores_actions_of_other_forms() {
    let mut app = App::headless();
    let f1 = app.create_form::<Form>();
    let f2 = app.create_form::<Form>();
    let a = app.create::<Action>(Some(f2.id()));
    let hit = Rc::new(Cell::new(false));
    let h2 = hit.clone();
    {
        let act = app.get_mut::<Action>(a).unwrap();
        act.set_shortcut(ShortCut::parse("Ctrl+S").unwrap());
        act.on_execute.set(move |_, _, _| h2.set(true));
    }
    app.show_form(f1);
    let handled = app.key_down(
        VirtualKey::from_char('S'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    assert!(!handled);
    assert!(!hit.get());
    // The active form's own action does fire.
    app.show_form(f2);
    assert!(app.key_down(
        VirtualKey::from_char('S'),
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    assert!(hit.get());
}

#[test]
fn chord_shortcuts_run_actions_and_menu_items() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let a = app.create::<Action>(Some(f.id()));
    let hits = Rc::new(Cell::new(0));
    let h = hits.clone();
    {
        let act = app.get_mut::<Action>(a).unwrap();
        act.set_shortcut(ShortCut::parse("Ctrl+K Ctrl+C").unwrap());
        act.on_execute.set(move |_, _, _| h.set(h.get() + 1));
    }
    let menu = app.create::<MainMenu>(Some(f.id()));
    let top = app.create_menu_item(Some(f.id()), menu.id(), "&File");
    let item = app.create_menu_item(Some(f.id()), top.id(), "Save &All");
    app[item].set_shortcut(ShortCut::parse("Ctrl+K S").unwrap());
    let saved = Rc::new(Cell::new(false));
    let s2 = saved.clone();
    app[item].on_click.set(move |_, _, _| s2.set(true));
    app[f].set_menu(Some(menu.id()));
    app.show_form(f);
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    let k = VirtualKey::from_char('K');
    // The first stroke waits; a modifier alone does not end the wait.
    assert!(app.key_down(k, ctrl));
    assert_eq!(app.key_chord_pending(), ShortCut::parse("Ctrl+K"));
    app.key_down(VirtualKey::CONTROL, ctrl);
    assert!(app.key_down(VirtualKey::from_char('C'), ctrl));
    assert_eq!((hits.get(), app.key_chord_pending()), (1, None));
    // The menu item's chord, with an unmodified second key that is not typed.
    assert!(app.key_down(k, ctrl));
    assert!(app.key_down(VirtualKey::from_char('S'), ShiftState::empty()));
    assert!(saved.get());
    assert!(app.key_press('s'), "the S is not typed");
    assert!(!app.key_press('x'), "the next character is");
    // An unknown chord and Esc are consumed and run nothing.
    assert!(app.key_down(k, ctrl));
    assert!(app.key_down(VirtualKey::from_char('Q'), ctrl));
    assert!(app.key_down(k, ctrl));
    assert!(app.key_down(VirtualKey::ESCAPE, ShiftState::empty()));
    assert_eq!(hits.get(), 1);
    // Ctrl+C alone is not the chord.
    assert!(!app.key_down(VirtualKey::from_char('C'), ctrl));
    assert_eq!(hits.get(), 1);
}

#[test]
fn shortcut_runs_action_update_first() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let a = app.create::<Action>(Some(f.id()));
    let hit = Rc::new(Cell::new(false));
    let h2 = hit.clone();
    {
        let act = app.get_mut::<Action>(a).unwrap();
        act.set_shortcut(ShortCut::parse("Ctrl+S").unwrap());
        act.on_execute.set(move |_, _, _| h2.set(true));
        act.on_update
            .set(|_, s, _| s.downcast_mut::<Action>().unwrap().set_enabled(false));
    }
    app.show_form(f);
    assert!(!app.key_down(
        VirtualKey::from_char('S'),
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    assert!(!hit.get());
}

#[test]
fn shortcut_parsing() {
    let sc = ShortCut::parse("Ctrl+.").unwrap();
    assert_eq!(sc.key, Some(VirtualKey::OEM_PERIOD));
    assert_eq!(sc.to_string(), "Ctrl+.");
    assert_eq!(
        ShortCut::parse("Ctrl+,").unwrap().key,
        Some(VirtualKey::OEM_COMMA)
    );
    assert_eq!(
        ShortCut::parse("Ctrl+-").unwrap().key,
        Some(VirtualKey::OEM_MINUS)
    );
    let plus = ShortCut::parse("Ctrl++").unwrap();
    assert_eq!(plus.key, Some(VirtualKey::OEM_PLUS));
    assert!(plus.shift.contains(ShiftKey::Ctrl));
    assert_eq!(ShortCut::parse(&plus.to_string()), Some(plus));
    assert_eq!(ShortCut::parse("Ctrl"), None);
    assert_eq!(ShortCut::parse("Ctrl+Shift"), None);
    assert_eq!(
        ShortCut::parse("Ins").unwrap().key,
        Some(VirtualKey::INSERT)
    );
    assert_eq!(
        ShortCut::parse("PgUp").unwrap().key,
        Some(VirtualKey::PRIOR)
    );
    assert_eq!(ShortCut::parse("PgDn").unwrap().key, Some(VirtualKey::NEXT));
    assert_eq!(
        ShortCut::parse("Backspace").unwrap().key,
        Some(VirtualKey::BACK)
    );
    for s in [
        "Ctrl+S",
        "Shift+F1",
        "Alt+BkSp",
        "Ctrl+Ins",
        "PgDn",
        "Ctrl+Shift+/",
    ] {
        assert_eq!(ShortCut::parse(s).unwrap().to_string(), s);
    }
    assert_eq!(ShortCut::from_int(16467), ShortCut::parse("Ctrl+S"));
    assert_eq!(
        ShortCut::parse("Ctrl+Shift+S").unwrap().to_int(),
        0x4000 | 0x2000 | 0x53
    );
}

#[test]
fn lazarus_integer_shortcut_loads() {
    let mut app = App::headless();
    let src = "object F: Form\n  object A: ActionList\n    object Save: Action\n      ShortCut = 16467\n    end\n  end\nend\n";
    let r = ccl::rfm::load(&mut app, src).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let save = app.find::<Action>(r.root.unwrap(), "Save").unwrap();
    assert_eq!(
        app.get::<Action>(save).unwrap().shortcut(),
        ShortCut::parse("Ctrl+S").unwrap()
    );
}

#[test]
fn grouped_auto_check_actions_behave_as_radio_items() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let list = app.create::<ActionList>(Some(f.id()));
    let mut acts = Vec::new();
    for _ in 0..3 {
        let a = app.create::<Action>(Some(f.id()));
        app.with_taken(a.id(), |app, c| {
            c.set_parent_component(app, Some(list.id()))
        });
        let act = app.get_mut::<Action>(a).unwrap();
        act.set_auto_check(true);
        act.set_group_index(1);
        act.on_execute.set(|_, _, _| {});
        acts.push(a);
    }
    app.execute_action(acts[0].id());
    app.execute_action(acts[2].id());
    app.execute_action(acts[2].id());
    let checked: Vec<bool> = acts
        .iter()
        .map(|a| app.get::<Action>(*a).unwrap().checked())
        .collect();
    assert_eq!(checked, vec![false, false, true]);
}
