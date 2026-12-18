//! A form on the terminal widgetset: a menu, a list, an edit, check boxes, a progress bar, a memo and a
//! modal dialog.  Everything is CCL's own controls; the program does not know it runs in a terminal.
//!
//!   cargo run --example tui_demo --features tui                          in the terminal you are in
//!   cargo run --example tui_demo --features tui -- --widgetset=text      the same program as text
//!
//! `-- --dump [COLSxROWS]` draws one frame on a screen in memory and prints it as text (what the tests do);
//! `-- --dump-ansi FILE` also writes the escape sequences a terminal would have been sent.
//!
//! Mouse: click, drag to select text, wheel over the list, drag a dialog by its title.  Keys: Tab and
//! Shift+Tab move the focus, F10 opens the menu, Ctrl+Q closes the top window.

use ccl::prelude::*;
use ccl::widgetsets::tui::TuiWidgetset;

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
    bounds: Rect,
) -> Handle<T> {
    let h = app.create_named::<T>(Some(parent), name);
    app.set_parent(h.id(), Some(parent));
    app.control_mut(h)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(bounds);
    h
}

fn about(app: &mut App) {
    let dlg = app.create_form::<Form>();
    let id = dlg.id();
    {
        let f = app.form_mut(dlg).unwrap();
        f.set_caption("About");
        f.ctl_mut().set_size(320, 128);
    }
    let text = add::<Label>(app, id, "Text", Rect::bounds(16, 16, 288, 48));
    app.get_mut::<Label>(text)
        .unwrap()
        .set_caption("CCL on the terminal widgetset.\nThe same form, in cells.");
    let ok = add::<Button>(app, id, "Ok", Rect::bounds(112, 72, 96, 32));
    app.get_mut::<Button>(ok).unwrap().set_caption("OK");
    app.get_mut::<Button>(ok)
        .unwrap()
        .set_modal_result(ModalResult::Ok);
    app.show_modal(id);
    app.destroy(id);
}

fn build(app: &mut App) -> ComponentId {
    let form = app.create_form::<Form>();
    let me = form.id();
    {
        let f = app.form_mut(form).unwrap();
        f.set_caption("CCL terminal demo");
        f.ctl_mut().set_size(640, 400);
    }
    // The menu.
    let menu = app.create::<MainMenu>(Some(me));
    let file = app.create_menu_item(Some(me), menu.id(), "&File");
    let new = app.create_menu_item(Some(me), file.id(), "&New contact");
    let _sep = app.create_menu_item(Some(me), file.id(), "-");
    let exit = app.create_menu_item(Some(me), file.id(), "E&xit");
    let help = app.create_menu_item(Some(me), menu.id(), "&Help");
    let about_item = app.create_menu_item(Some(me), help.id(), "&About...");
    app.form_mut(form)
        .unwrap()
        .form_mut()
        .set_menu(Some(menu.id()));

    // The contacts.
    let group = add::<GroupBox>(app, me, "Contacts", Rect::bounds(16, 0, 304, 280));
    app.get_mut::<GroupBox>(group)
        .unwrap()
        .set_caption("Contacts");
    let name = add::<Edit>(app, group.id(), "NameEdit", Rect::bounds(16, 40, 272, 24));
    app.get_mut::<Edit>(name).unwrap().set_text_hint("Name");
    let list = add::<ListBox>(
        app,
        group.id(),
        "ContactList",
        Rect::bounds(16, 80, 272, 144),
    );
    for n in [
        "Ada Lovelace",
        "Grace Hopper",
        "Alan Turing",
        "Margaret Hamilton",
        "Edsger Dijkstra",
        "Barbara Liskov",
        "Donald Knuth",
        "Frances Allen",
    ] {
        app.get_mut::<ListBox>(list).unwrap().items_mut().add(n);
    }
    let add_btn = add::<Button>(app, group.id(), "AddButton", Rect::bounds(16, 232, 120, 24));
    app.get_mut::<Button>(add_btn).unwrap().set_caption("&Add");
    let fav = add::<CheckBox>(
        app,
        group.id(),
        "Favorites",
        Rect::bounds(152, 232, 136, 24),
    );
    app.get_mut::<CheckBox>(fav)
        .unwrap()
        .set_caption("Only favorites");

    // Options, progress and notes.
    let opts = add::<GroupBox>(app, me, "Options", Rect::bounds(336, 0, 288, 128));
    app.get_mut::<GroupBox>(opts)
        .unwrap()
        .set_caption("Sort by");
    let by_name = add::<RadioButton>(app, opts.id(), "ByName", Rect::bounds(16, 32, 120, 24));
    app.get_mut::<RadioButton>(by_name)
        .unwrap()
        .set_caption("Name");
    app.get_mut::<RadioButton>(by_name)
        .unwrap()
        .set_checked(true);
    let by_year = add::<RadioButton>(app, opts.id(), "ByYear", Rect::bounds(16, 64, 120, 24));
    app.get_mut::<RadioButton>(by_year)
        .unwrap()
        .set_caption("Year");
    let combo = add::<ComboBox>(app, opts.id(), "Field", Rect::bounds(152, 32, 120, 24));
    for s in ["First name", "Last name", "Field"] {
        app.get_mut::<ComboBox>(combo).unwrap().items_mut().add(s);
    }
    app.get_mut::<ComboBox>(combo).unwrap().set_item_index(0);
    let bar = add::<ProgressBar>(app, me, "Progress", Rect::bounds(336, 144, 288, 24));
    app.get_mut::<ProgressBar>(bar).unwrap().set_position(40);
    let notes = add::<Memo>(app, me, "Notes", Rect::bounds(336, 176, 288, 104));
    app.get_mut::<Memo>(notes)
        .unwrap()
        .set_text("Notes go here.\nSelect text with the mouse.");
    let status = add::<Label>(app, me, "Status", Rect::bounds(16, 296, 608, 24));
    app.get_mut::<Label>(status)
        .unwrap()
        .set_caption("8 contacts");

    app.get_mut::<Button>(add_btn)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            let text = app.get::<Edit>(name).unwrap().text().to_string();
            let text = if text.is_empty() {
                "New contact".to_string()
            } else {
                text
            };
            let n = {
                let l = app.get_mut::<ListBox>(list).unwrap();
                l.items_mut().add(text);
                l.items().len()
            };
            app.get_mut::<Edit>(name).unwrap().clear();
            app.get_mut::<Label>(status)
                .unwrap()
                .set_caption(format!("{n} contacts"));
            let p = (n as i32 * 5).min(100);
            app.get_mut::<ProgressBar>(bar).unwrap().set_position(p);
        });
    app.get_mut::<MenuItem>(new)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            app.set_focus(name.id());
        });
    app.get_mut::<MenuItem>(about_item)
        .unwrap()
        .on_click
        .set(|app, _, _| about(app));
    app.get_mut::<MenuItem>(exit)
        .unwrap()
        .on_click
        .set(|app, _, _| app.terminate());
    me
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--dump") {
        let (cols, rows) = args
            .get(i + 1)
            .and_then(|s| s.split_once('x'))
            .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
            .unwrap_or((80, 25));
        let (ws, screen) = TuiWidgetset::headless(cols, rows);
        let mut app = App::new(Box::new(ws));
        let main = build(&mut app);
        app.set_main_form(Some(main));
        app.show_form(main);
        app.pump(4);
        println!("{}", screen.screen());
        for (i, a) in args.iter().enumerate() {
            if a == "--cell"
                && let Some((c, r)) = args.get(i + 1).and_then(|v| v.split_once(','))
                && let (Ok(c), Ok(r)) = (c.parse(), r.parse())
            {
                println!("cell {c},{r}: {:?}", screen.cell(c, r));
            }
        }
        if args.iter().any(|a| a == "--colors") {
            println!("{}", screen.color_map());
        }
        if let Some(j) = args.iter().position(|a| a == "--dump-ansi") {
            let _ = std::fs::write(
                args.get(j + 1).map(String::as_str).unwrap_or("tui.ansi"),
                screen.take_ansi(),
            );
        }
        return;
    }
    let mut app = if std::env::args().any(|a| a == "--widgetset=text" || a == "--widgetset=nogui") {
        App::new(ccl::widgetsets::default_widgetset(Vec::new()))
    } else {
        match TuiWidgetset::new() {
            Ok(ws) => App::new(Box::new(ws)),
            Err(e) => {
                eprintln!("tui_demo: {e}; run it in a terminal");
                return;
            }
        }
    };
    app.title = "CCL terminal demo".into();
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}
