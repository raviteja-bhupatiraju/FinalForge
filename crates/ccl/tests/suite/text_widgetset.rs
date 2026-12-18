//! Rendering through the text widgetset.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

#[test]
fn renders_a_form_as_text() {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let f = app.create_form::<Form>();
    {
        let form = app.form_mut(f).unwrap();
        form.set_caption("Demo");
        form.ctl_mut().set_size(40 * 8, 8 * 16);
    }
    let label = app.create_control::<Label>(Some(f.id()), f.id());
    app.get_mut::<Label>(label).unwrap().set_caption("Name:");
    app.control_mut(label)
        .unwrap()
        .ctl_mut()
        .set_position(2 * 8, 2 * 16);
    let edit = app.create_control::<Edit>(Some(f.id()), f.id());
    app.get_mut::<Edit>(edit).unwrap().set_text("Ada");
    app.control_mut(edit)
        .unwrap()
        .ctl_mut()
        .set_bounds(8 * 8, 16, 14 * 8, 3 * 16);
    let ok = app.create_control::<Button>(Some(f.id()), f.id());
    app.get_mut::<Button>(ok).unwrap().set_caption("OK");
    app.control_mut(ok)
        .unwrap()
        .ctl_mut()
        .set_bounds(28 * 8, 5 * 16, 10 * 8, 3 * 16);
    app.show_form(f);
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    let lines: Vec<&str> = text.lines().collect();
    // Row 0 is the title; the client area starts on row 1.
    assert!(lines[0].starts_with("==[ Demo ]"), "{}", lines[0]);
    assert!(lines[2].contains("+------------+"), "{}", lines[2]);
    assert!(lines[3].contains("Name:"));
    assert!(lines[3].contains("|Ada"), "{}", lines[3]);
    assert!(lines[6].contains("+--------+"), "{}", lines[6]);
    assert!(lines[7].contains("|   OK   |"), "{}", lines[7]);
    assert!(lines[8].contains("+--------+"), "{}", lines[8]);
}

#[test]
fn scripted_input_drives_the_application() {
    let ws = TextWidgetset::scripted(["focus Name", "type Bob", "click Go", "quit"]).silent();
    let mut app = App::new(Box::new(ws));
    let f = app.create_form::<Form>();
    let edit = app.create_named::<Edit>(Some(f.id()), "Name");
    app.set_parent(edit.id(), Some(f.id()));
    let go = app.create_named::<Button>(Some(f.id()), "Go");
    app.set_parent(go.id(), Some(f.id()));
    app.control_mut(go).unwrap().ctl_mut().set_position(0, 40);
    let seen = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let s = seen.clone();
    app.get_mut::<Button>(go)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            *s.borrow_mut() = app.get::<Edit>(edit).unwrap().text().to_string();
        });
    app.run();
    assert_eq!(*seen.borrow(), "Bob");
    assert!(app.terminated());
}

#[test]
fn input_lines_lose_the_byte_order_mark_a_pipe_may_send() {
    use ccl::widgetsets::text::input_line;
    // Windows PowerShell pipes UTF-8 with a BOM before the first line.
    assert_eq!(input_line("\u{feff}exec Save All\r\n"), "exec Save All");
    assert_eq!(input_line("  click Button1 \n"), "click Button1");
    assert_eq!(input_line("\u{feff}"), "");
}

#[test]
fn text_widgetset_scripted_dialog_answers() {
    let ws = TextWidgetset::scripted([
        "answer /tmp/x.txt",
        "click Open",
        "answer Paste",
        "rclick 2 2",
        "quit",
    ])
    .silent();
    let mut app = App::new(Box::new(ws));
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(240, 80);
    let open = app.create_named::<Button>(Some(f.id()), "Open");
    app.set_parent(open.id(), Some(f.id()));
    app.control_mut(open)
        .unwrap()
        .ctl_mut()
        .set_bounds(100, 0, 80, 48);
    let dlg = app.create::<OpenDialog>(Some(f.id()));
    let chosen = Rc::new(RefCell::new(String::new()));
    let c = chosen.clone();
    app.get_mut::<Button>(open)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            if app
                .with_taken_as::<OpenDialog, _>(dlg, |app, d| d.execute(app))
                .unwrap()
            {
                *c.borrow_mut() = app.get::<OpenDialog>(dlg).unwrap().file_name().to_string();
            }
        });
    let popup = app.create::<PopupMenu>(Some(f.id()));
    let paste = app.create_menu_item(Some(f.id()), popup.id(), "&Paste");
    let pasted = Rc::new(RefCell::new(false));
    let p = pasted.clone();
    app.get_mut::<MenuItem>(paste)
        .unwrap()
        .on_click
        .set(move |_, _, _| *p.borrow_mut() = true);
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_popup_menu(Some(popup.id()));
    app.run_loop();
    assert_eq!(*chosen.borrow(), "/tmp/x.txt");
    assert!(*pasted.borrow());
}
