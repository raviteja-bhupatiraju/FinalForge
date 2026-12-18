//! Buttons, labels, edits and memos: runtime setters, default buttons, accelerators and font streaming.

use ccl::prelude::*;

#[test]
fn edit_and_memo_runtime_setters() {
    let mut e = Edit::default();
    e.set_read_only(true);
    e.set_max_length(3);
    e.set_password_char(Some('*'));
    assert!(e.read_only() && e.max_length() == 3 && e.password_char() == Some('*'));
    e.set_password_char(Some('\0'));
    assert_eq!(e.password_char(), None);
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let m = app.create_control::<Memo>(Some(f.id()), f.id());
    app.get_mut::<Memo>(m).unwrap().set_max_length(2);
    app.show_form(f);
    app.set_focus(m.id());
    for ch in ['a', 'b', 'c'] {
        app.key_press(ch);
    }
    assert_eq!(
        app.get::<Memo>(m).unwrap().lines().to_vec(),
        vec!["ab".to_string()]
    );
}

#[test]
fn speed_button_set_down_releases_group() {
    use ccl::buttons::SpeedButton;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let a = app.create_control::<SpeedButton>(Some(f.id()), f.id());
    let b = app.create_control::<SpeedButton>(Some(f.id()), f.id());
    for h in [a, b] {
        app.get_mut::<SpeedButton>(h).unwrap().set_group_index(1);
    }
    app.get_mut::<SpeedButton>(a).unwrap().set_down(true);
    app.get_mut::<SpeedButton>(b).unwrap().set_down(true);
    app.idle();
    assert!(!app.get::<SpeedButton>(a).unwrap().down());
    assert!(app.get::<SpeedButton>(b).unwrap().down());
}

#[test]
fn default_button_on_hidden_panel_is_ignored() {
    use ccl::extctrls::Panel;
    use std::cell::Cell;
    use std::rc::Rc;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let p = app.create_control::<Panel>(Some(f.id()), f.id());
    let b = app.create_control::<Button>(Some(f.id()), p.id());
    let hit = Rc::new(Cell::new(false));
    let h = hit.clone();
    {
        let bb = app.get_mut::<Button>(b).unwrap();
        bb.set_default(true);
        bb.on_click.set(move |_, _, _| h.set(true));
    }
    app.get_mut::<Panel>(p).unwrap().set_visible(false);
    app.show_form(f);
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert!(
        !hit.get(),
        "a Default button on a hidden panel must not be clicked"
    );
    app.get_mut::<Panel>(p).unwrap().set_visible(true);
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert!(
        hit.get(),
        "the Default button on a visible panel is clicked"
    );
}

#[test]
fn label_accelerators_are_hidden_and_focus_their_control() {
    assert_eq!(
        ccl::menus::split_accel("&From:"),
        ("From:".to_string(), Some(0))
    );
    assert_eq!(
        ccl::menus::split_accel("Fish && &Chips"),
        ("Fish & Chips".to_string(), Some(7))
    );
    assert_eq!(ccl::menus::accel_char("Install &into"), Some('i'));
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = "object F: Form\n  object L: Label\n    Caption = '&Quantity:'\n    FocusControl = E\n  end\n  object E: Edit\n  end\n  object B: CheckBox\n    Caption = '&Bold'\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    app.show_form(f);
    app.sync();
    let (l, e, b) = (
        app.find::<Label>(f.id(), "L").unwrap(),
        app.find::<Edit>(f.id(), "E").unwrap(),
        app.find::<CheckBox>(f.id(), "B").unwrap(),
    );
    // Measured without the `&`.
    let shown = app.get::<Label>(l).unwrap().ctl.width();
    app.get_mut::<Label>(l).unwrap().set_caption("Quantity:");
    app.sync();
    assert_eq!(app.get::<Label>(l).unwrap().ctl.width(), shown);
    app.get_mut::<Label>(l).unwrap().set_caption("&Quantity:");
    app.sync();
    let alt = ShiftState::of(&[ShiftKey::Alt]);
    assert!(app.key_down(VirtualKey::from_char('q'), alt));
    assert_eq!(app.focused(), Some(e.id()));
    assert!(app.key_down(VirtualKey::from_char('b'), alt));
    assert!(app.get::<CheckBox>(b).unwrap().checked());
    assert!(!app.key_down(VirtualKey::from_char('z'), alt));
}

#[test]
fn a_font_property_in_a_form_file_clears_parent_font() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = "object F: Form\n  object L: Label\n    Font.Name = 'Consolas'\n    Font.Size = 36\n  end\n  object M: Label\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    let (l, m) = (
        app.find::<Label>(f.id(), "L").unwrap(),
        app.find::<Label>(f.id(), "M").unwrap(),
    );
    let font = app.effective_font(l.id());
    assert_eq!((font.name.as_str(), font.size), ("Consolas", 36));
    assert!(app.get::<Label>(m).unwrap().ctl.parent_font());
    // And it is written back.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("Font.Size = 36") && text.contains("Font.Name = 'Consolas'"),
        "{text}"
    );
}

/// A toggle box shows `&x` as an underlined `x`, as a button does.
#[test]
fn toggle_box_underlines_its_accelerator() {
    use ccl::controls::PaintInfo;
    use ccl::graphics::RecordingCanvas;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<ccl::buttons::ToggleBox>(Some(f.id()), f.id());
    app[t].set_caption("&Bold && more");
    let info = PaintInfo {
        color: Color::BTN_FACE,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, 90, 25),
    };
    let mut c = RecordingCanvas::new();
    // Drawn as on a pixel canvas.
    c.metrics = None;
    app[t].paint(&mut c, &info);
    let texts: Vec<&String> = c.ops.iter().filter(|o| o.starts_with("text")).collect();
    assert_eq!(texts.len(), 1, "{:?}", c.ops);
    assert!(texts[0].contains("\"Bold & more\""), "{texts:?}");
    let at = c.ops.iter().position(|o| o.starts_with("text")).unwrap();
    assert!(
        c.ops[at + 1..].iter().any(|o| o.starts_with("line")),
        "the accelerator is underlined: {:?}",
        c.ops
    );
}
