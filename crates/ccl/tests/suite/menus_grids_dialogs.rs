//! Menus, combo boxes, string grids and dialogs.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::prelude::*;
use ccl::stdctrls::ComboBoxStyle;
use ccl::widgetset::NoGui;
use ccl::widgetsets::text::TextWidgetset;

#[test]
fn menu_signature_changes_with_enabled_and_caption() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let menu = app.create::<MainMenu>(Some(f.id()));
    let file = app.create_menu_item(Some(f.id()), menu.id(), "&File");
    let open = app.create_menu_item(Some(f.id()), file.id(), "&Open...");
    let full = |app: &App| app.menu_signature(menu.id(), 96, true);
    let shape = |app: &App| app.menu_signature(menu.id(), 96, false);
    let (f0, s0) = (full(&app), shape(&app));
    assert_eq!(f0, full(&app));
    // WIN32-14: enabling a leaf changes the full fingerprint only, so the
    // native menu is updated in place.
    app.get_mut::<MenuItem>(open).unwrap().set_enabled(false);
    assert_ne!(f0, full(&app));
    assert_eq!(s0, shape(&app));
    // A caption is structure.
    app.get_mut::<MenuItem>(open)
        .unwrap()
        .set_caption("&Open File");
    assert_ne!(s0, shape(&app));
    // The DPI is part of it (the pictures are made for it).
    assert_ne!(full(&app), app.menu_signature(menu.id(), 144, true));
}

#[test]
fn main_menu_items_click_and_shortcuts() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let menu = app.create::<MainMenu>(Some(f.id()));
    let file = app.create_menu_item(Some(f.id()), menu.id(), "&File");
    let open = app.create_menu_item(Some(f.id()), file.id(), "&Open...");
    let sep = app.create_menu_item(Some(f.id()), file.id(), "-");
    let quit = app.create_menu_item(Some(f.id()), file.id(), "&Quit");
    let view = app.create_menu_item(Some(f.id()), menu.id(), "&View");
    let bold = app.create_menu_item(Some(f.id()), view.id(), "&Bold");
    app.get_mut::<MenuItem>(open)
        .unwrap()
        .set_shortcut(ShortCut::parse("Ctrl+O").unwrap());
    app.get_mut::<MenuItem>(bold).unwrap().set_auto_check(true);
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_menu(Some(menu.id()));
    let log = Rc::new(RefCell::new(Vec::new()));
    for (item, name) in [(open, "open"), (quit, "quit"), (bold, "bold")] {
        let l = log.clone();
        app.get_mut::<MenuItem>(item)
            .unwrap()
            .on_click
            .set(move |_, _, _| l.borrow_mut().push(name));
    }
    app.show_form(f);

    let entries = app.menu_entries(menu.id());
    let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "File",
            "File/Open...",
            "File/-",
            "File/Quit",
            "View",
            "View/Bold"
        ]
    );
    assert!(entries[2].separator);
    assert_eq!(entries[1].shortcut, "Ctrl+O");
    assert_eq!(app.menu_form(open.id()), Some(f.id()));

    app.menu_click(app.find_menu_item(menu.id(), "File/Quit").unwrap());
    assert!(app.key_down(
        VirtualKey::from_char('o'),
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    app.menu_click(bold.id());
    assert!(app.get::<MenuItem>(bold).unwrap().checked());
    assert_eq!(*log.borrow(), vec!["quit", "open", "bold"]);

    // Disabled items do not fire, destroyed items disappear from the tree.
    app.get_mut::<MenuItem>(quit).unwrap().set_enabled(false);
    app.menu_click(quit.id());
    assert_eq!(log.borrow().len(), 3);
    app.destroy(sep);
    assert_eq!(app.menu_items(file.id()), vec![open.id(), quit.id()]);
    app.destroy(menu);
    assert_eq!(app.form(f).unwrap().form().menu(), None);
}

#[test]
fn popup_menu_on_right_click() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(200, 200);
    let panel = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 100, 100);
    let label = app.create_control::<Label>(Some(f.id()), panel.id());
    app.get_mut::<Label>(label).unwrap().set_caption("Hello");
    let popup = app.create::<PopupMenu>(Some(f.id()));
    let copy = app.create_menu_item(Some(f.id()), popup.id(), "Copy");
    let popped = Rc::new(RefCell::new(Vec::new()));
    let p = popped.clone();
    app.get_mut::<PopupMenu>(popup)
        .unwrap()
        .on_popup
        .set(move |app, sender, _| {
            let pc = sender
                .downcast_ref::<PopupMenu>()
                .unwrap()
                .popup_component()
                .unwrap();
            p.borrow_mut().push(format!(
                "popup on {}",
                app.get_dyn(pc).unwrap().class_name()
            ));
        });
    let p = popped.clone();
    app.get_mut::<MenuItem>(copy)
        .unwrap()
        .on_click
        .set(move |_, _, _| p.borrow_mut().push("copy".into()));
    app.control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_popup_menu(Some(popup.id()));
    app.widgetset_as::<NoGui>().unwrap().popup_answer = Some(copy.id());
    app.show_form(f);
    // Right click on the label inside the panel: the panel's popup is used.
    app.mouse_down(
        f.id(),
        MouseButton::Right,
        ShiftState::empty(),
        Point::new(15, 15),
    );
    app.mouse_up(
        f.id(),
        MouseButton::Right,
        ShiftState::empty(),
        Point::new(15, 15),
    );
    assert_eq!(*popped.borrow(), vec!["popup on Label", "copy"]);
    let _ = label;
}

#[test]
fn menus_in_rfm_and_text_rendering() {
    let src = r"object F: Form
  Caption = 'Menus'
  Width = 320
  Height = 64
  Menu = MainMenu1
  object MainMenu1: MainMenu
    object FileItem: MenuItem
      Caption = '&File'
      object NewItem: MenuItem
        Caption = '&New'
        ShortCut = 'Ctrl+N'
        OnClick = NewClick
      end
    end
    object HelpItem: MenuItem
      Caption = '&Help'
      Enabled = False
    end
  end
end
";
    let ws = TextWidgetset::scripted(["menu File/New", "quit"]).silent();
    let mut app = App::new(Box::new(ws));
    let clicked = Rc::new(RefCell::new(0));
    let c = clicked.clone();
    app.methods
        .register::<()>("NewClick", move |_, _, _| *c.borrow_mut() += 1);
    let report = ccl::rfm::load(&mut app, src).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let f = report.root.unwrap();
    let menu = app.find::<MainMenu>(f, "MainMenu1").unwrap();
    assert_eq!(app.form(f).unwrap().form().menu(), Some(menu.id()));
    assert_eq!(app.menu_items(menu.id()).len(), 2);
    let out = ccl::rfm::write(&app, f);
    assert!(out.contains("  Menu = MainMenu1\n"), "{out}");
    assert!(out.contains("    object FileItem: MenuItem\n      Caption = '&File'\n      object NewItem: MenuItem\n"), "{out}");
    app.run_loop();
    assert_eq!(*clicked.borrow(), 1);
    let render = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f)
        .unwrap()
        .to_string();
    let lines: Vec<&str> = render.lines().collect();
    assert!(lines[0].starts_with("==[ Menus ]"));
    assert_eq!(lines[1].trim(), "File  (Help)");
}

#[test]
fn combo_box_selection_and_typing() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let combo = app.create_control::<ComboBox>(Some(f.id()), f.id());
    {
        let c = app.get_mut::<ComboBox>(combo).unwrap();
        c.items_mut().add("apple");
        c.items_mut().add("banana");
        c.items_mut().add("cherry");
    }
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app.get_mut::<ComboBox>(combo)
        .unwrap()
        .on_select
        .set(move |_, s, _| {
            l.borrow_mut().push(format!(
                "select {}",
                s.downcast_ref::<ComboBox>().unwrap().text()
            ))
        });
    app.show_form(f);
    assert_eq!(app.focused(), Some(combo.id()));
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    assert_eq!(app.get::<ComboBox>(combo).unwrap().item_index(), 1);
    assert_eq!(app.get::<ComboBox>(combo).unwrap().text(), "banana");
    app.type_text("s");
    assert_eq!(app.get::<ComboBox>(combo).unwrap().text(), "bananas");
    assert_eq!(
        app.get::<ComboBox>(combo).unwrap().item_index(),
        -1,
        "typed text no longer matches an item"
    );
    assert_eq!(*log.borrow(), vec!["select apple", "select banana"]);

    app.get_mut::<ComboBox>(combo)
        .unwrap()
        .set_style(ComboBoxStyle::DropDownList);
    app.type_text("c");
    assert_eq!(
        app.get::<ComboBox>(combo).unwrap().text(),
        "cherry",
        "DropDownList jumps by first letter"
    );
    app.get_mut::<ComboBox>(combo)
        .unwrap()
        .set_prop("ItemIndex", Value::Int(0))
        .unwrap();
    assert_eq!(app.get::<ComboBox>(combo).unwrap().text(), "apple");
    assert_eq!(
        app.get::<ComboBox>(combo).unwrap().get_prop("Items"),
        Some(Value::List(vec![
            "apple".into(),
            "banana".into(),
            "cherry".into()
        ]))
    );
}

#[test]
fn file_and_colour_dialogs_and_input_query() {
    let mut app = App::headless();
    let dlg = app.create::<OpenDialog>(None);
    app.get_mut::<OpenDialog>(dlg)
        .unwrap()
        .set_filter("Text|*.txt");
    assert!(
        !app.with_taken_as::<OpenDialog, _>(dlg, |app, d| d.execute(app))
            .unwrap(),
        "canceled by default"
    );
    app.widgetset_as::<NoGui>().unwrap().file_answer =
        Some(vec!["/tmp/a.txt".into(), "/tmp/b.txt".into()]);
    assert!(
        app.with_taken_as::<OpenDialog, _>(dlg, |app, d| d.execute(app))
            .unwrap()
    );
    let d = app.get::<OpenDialog>(dlg).unwrap();
    assert_eq!(d.file_name(), "/tmp/a.txt");
    assert_eq!(d.files().count(), 2);
    let log = app.widgetset_as::<NoGui>().unwrap().take_log();
    assert!(
        log.iter().any(|l| l.starts_with("filedialog open")),
        "{log:?}"
    );

    let cd = app.create::<ColorDialog>(None);
    assert!(
        !app.with_taken_as::<ColorDialog, _>(cd, |app, d| d.execute(app))
            .unwrap()
    );

    // InputQuery drives a modal form built from ordinary controls.
    let main = app.create_form::<Form>();
    app.show_form(main);
    let typed = Rc::new(RefCell::new(false));
    let t = typed.clone();
    app.on_idle.set(move |app, _| {
        if !*t.borrow()
            && let Some(edit) = ccl::dialogs::active_input_edit(app)
        {
            *t.borrow_mut() = true;
            app.set_focus(edit.id());
            // Focus entry selected the text (AutoSelect): append after it.
            app.key_down(VirtualKey::END, ShiftState::empty());
            app.type_text("!");
            app.key_down(VirtualKey::RETURN, ShiftState::empty());
        }
    });
    let mut value = String::from("hello");
    assert!(input_query(&mut app, "Ask", "Say something:", &mut value));
    assert_eq!(value, "hello!");
    assert_eq!(app.screen.form_count(), 1, "the prompt form was destroyed");
    assert_eq!(app.screen.active_form(), Some(main.id()));
}

#[test]
fn menu_items_take_their_pictures_from_the_menus_image_list() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = "object F: Form\n  Menu = MainMenu1\n  object ImageList1: ImageList\n  end\n  object MainMenu1: MainMenu\n    Images = ImageList1\n    object FileMenu: MenuItem\n      Caption = '&File'\n      object OpenItem: MenuItem\n        Caption = '&Open'\n        ImageIndex = 1\n      end\n      object PlainItem: MenuItem\n        Caption = 'Plain'\n      end\n    end\n  end\n  object PopupMenu1: PopupMenu\n    object CutItem: MenuItem\n      Caption = 'Cu&t'\n      ImageIndex = 0\n    end\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    let il = app.find::<ImageList>(f.id(), "ImageList1").unwrap();
    {
        let il = app.get_mut::<ImageList>(il).unwrap();
        il.add(ccl::graphics::Image::new(16, 16));
        let mut red = ccl::graphics::Image::new(16, 16);
        red.set_pixel(0, 0, 0xFFFF_0000);
        il.add(red);
    }
    let item = |app: &App, n: &str| app.find_component(f.id(), n).unwrap();
    let open = item(&app, "OpenItem");
    assert_eq!(
        app.menu_item_image(open).map(|i| i.pixel(0, 0)),
        Some(0xFFFF_0000)
    );
    assert!(app.menu_item_image(item(&app, "PlainItem")).is_none());
    // A popup menu without Images shows none, then picks them up.
    let cut = item(&app, "CutItem");
    assert!(app.menu_item_image(cut).is_none());
    let popup = app.find::<PopupMenu>(f.id(), "PopupMenu1").unwrap();
    app.get_mut::<PopupMenu>(popup)
        .unwrap()
        .set_images(Some(il.id()));
    assert!(app.menu_item_image(cut).is_some());
    // Saved with the form.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("Images = ImageList1") && text.contains("ImageIndex = 1"),
        "{text}"
    );
    // Deleting the image list clears the reference.
    app.destroy(il);
    assert!(app.menu_item_image(open).is_none());
}

#[test]
fn auto_hotkeys_give_each_item_a_unique_access_key() {
    use ccl::menus::{accel_char, assign_access_keys};
    let got = assign_access_keys(&[
        "&Undo",
        "&Redo",
        "Cu&t",
        "&Copy",
        "Align &Tops",
        "Align &Rights",
        "-",
        "Center",
        "Zoom In",
        "Zoom Out",
        "Copy &All\tShift+Ctrl+C",
        "Fish && Chips",
    ]);
    assert_eq!(
        &got[..4],
        ["&Undo", "&Redo", "Cu&t", "&Copy"],
        "the first holder keeps its letter"
    );
    assert_eq!(got[6], "-");
    assert!(got[10].ends_with("\tShift+Ctrl+C"));
    assert!(
        got[11].contains("&&"),
        "a literal & stays literal: {}",
        got[11]
    );
    let keys: Vec<char> = got
        .iter()
        .filter(|c| *c != "-")
        .map(|c| accel_char(c.split('\t').next().unwrap()).unwrap_or_else(|| panic!("no key: {c}")))
        .collect();
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "{got:?}");
    // "Zoom In" takes z first; "Zoom Out" has only z o m u t, all taken
    // but z: "Zoom In" moves to i so that both get one.
    let got = assign_access_keys(&["&Open", "&Undo", "&Tools", "&Merge", "Zoom In", "Zoom Out"]);
    assert!(got.iter().all(|c| accel_char(c).is_some()), "{got:?}");

    // At run time a menu's captions get them (AutoHotkeys = maAutomatic).
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let menu = app.create::<MainMenu>(Some(f.id()));
    let file = app.create_menu_item(Some(f.id()), menu.id(), "&File");
    let a = app.create_menu_item(Some(f.id()), file.id(), "&Save");
    let b = app.create_menu_item(Some(f.id()), file.id(), "&Save As...");
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_menu(Some(menu.id()));
    app.show_form(f);
    app.sync();
    assert_eq!(app[a].caption(), "&Save");
    assert_eq!(app[b].caption(), "Save &As...");
    app[menu].set_auto_hotkeys(ccl::menus::MenuAutoFlag::Manual);
    let c = app.create_menu_item(Some(f.id()), file.id(), "Close");
    app.sync();
    assert_eq!(app[c].caption(), "Close", "maManual keeps the captions");
}

// ---- CTRLS-05 / CTRLS-06: the in-place editor, paste and validation -------
