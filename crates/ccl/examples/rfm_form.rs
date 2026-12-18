//! A form loaded from `examples/main.rfm`, with handlers bound by name
//! through the method table (the equivalent of a form's published methods).
//!
//!   cargo run --example rfm_form -- "type Grace" "key Enter" "type Ada" "click GreetButton" "key Down" quit

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ws = if args.is_empty() {
        TextWidgetset::new()
    } else {
        TextWidgetset::scripted(args)
    };
    let mut app = App::new(Box::new(ws));

    // "Published methods" of the form.
    app.methods
        .register::<()>("GreetActionExecute", |app, _action, _| {
            let form = app.main_form().unwrap();
            let edit = app.find::<Edit>(form, "NameEdit").unwrap();
            let history = app.find::<ListBox>(form, "History").unwrap();
            let status = app.find::<Label>(form, "StatusLabel").unwrap();
            let name = app.get::<Edit>(edit).unwrap().text().trim().to_string();
            let count = {
                let h = app.get_mut::<ListBox>(history).unwrap();
                h.items_mut().insert(0, format!("Hello, {name}!"));
                h.set_item_index(0);
                h.count()
            };
            app.get_mut::<Label>(status)
                .unwrap()
                .set_caption(format!("{count} greeting(s)"));
            app.get_mut::<Edit>(edit).unwrap().clear();
        });
    app.methods
        .register::<()>("GreetActionUpdate", |app, action, _| {
            // Enabled only while there is a name: the button follows automatically.
            let form = app.main_form().unwrap();
            let edit = app.find::<Edit>(form, "NameEdit").unwrap();
            let has_text = !app.get::<Edit>(edit).unwrap().text().trim().is_empty();
            action
                .downcast_mut::<Action>()
                .unwrap()
                .set_enabled(has_text);
        });
    app.methods
        .register::<()>("NameEditChange", |app, sender, _| {
            let n = sender
                .downcast_ref::<Edit>()
                .unwrap()
                .text()
                .chars()
                .count();
            let form = app.main_form().unwrap();
            let status = app.find::<Label>(form, "StatusLabel").unwrap();
            app.get_mut::<Label>(status)
                .unwrap()
                .set_caption(format!("{n} character(s)"));
        });
    app.methods
        .register::<()>("HistorySelectionChange", |app, sender, _| {
            let lb = sender.downcast_ref::<ListBox>().unwrap();
            if let Some(text) = lb.selected_text() {
                let form = app.main_form().unwrap();
                let status = app.find::<Label>(form, "StatusLabel").unwrap();
                app.get_mut::<Label>(status)
                    .unwrap()
                    .set_caption(format!("selected: {text}"));
            }
        });
    app.methods
        .register::<()>("QuitButtonClick", |app, _, _| app.terminate());
    app.methods
        .register::<CloseQueryArgs>("FormCloseQuery", |app, _, args| {
            args.can_close = app.message_dlg(
                "Quit",
                "Really quit?",
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) == ModalResult::Yes;
        });

    let form = app.create_form::<Form>();
    let rfm = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/main.rfm"))
        .expect("main.rfm");
    let report = ccl::rfm::load_into(&mut app, form, &rfm).expect("valid .rfm");
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    app.run();

    // What the form looks like after the session, streamed back out:
    if std::env::var_os("CCL_DUMP").is_some() {
        println!("{}", ccl::rfm::write(&app, form));
    }
}
