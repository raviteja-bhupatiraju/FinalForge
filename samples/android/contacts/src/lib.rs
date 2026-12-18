//! Contacts: a phone-style CCL app.  Layout is `Align`: strips at the top and bottom, a list that fills the rest, so it fits any
//! screen size and both orientations.
use ccl::prelude::*;
use ccl::widgetsets::skia::SkiaWidgetset;

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
) -> Handle<T> {
    let h = app.create_named::<T>(Some(parent), name);
    app.set_parent(h.id(), Some(parent));
    h
}

pub fn build(app: &mut App) -> ComponentId {
    let form = app.create_form::<Form>();
    let me = form.id();
    {
        let f = app.form_mut(form).unwrap();
        f.set_caption("Contacts");
        f.ctl_mut().set_size(360, 640);
    }
    // A strip: a panel with an alignment, a height and some padding.
    let strip = |app: &mut App, name: &str, align: Align, height: i32| -> Handle<Panel> {
        let p = add::<Panel>(app, me, name);
        let c = app.control_mut(p).unwrap();
        c.ctl_mut().set_align(align);
        c.ctl_mut().set_height(height);
        c.ctl_mut().set_border_spacing(BorderSpacing {
            around: 8,
            ..BorderSpacing::default()
        });
        app.get_mut::<Panel>(p).unwrap().set_caption("");
        p
    };
    // Alignment order matters: strips first (top, bottom), then what fills the rest.
    let bar = add::<Panel>(app, me, "AppBar");
    {
        let c = app.control_mut(bar).unwrap();
        c.ctl_mut().set_align(Align::Top);
        c.ctl_mut().set_height(56);
        c.ctl_mut().set_color(Color::Rgb(0x1E, 0x58, 0xC8));
    }
    app.get_mut::<Panel>(bar).unwrap().set_caption("Contacts");
    let footer = strip(app, "Footer", Align::Bottom, 72);
    let search = strip(app, "SearchStrip", Align::Top, 64);
    let options = strip(app, "OptionStrip", Align::Top, 48);
    let list = add::<ListBox>(app, me, "ContactList");
    app.control_mut(list)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);

    let name = add::<Edit>(app, search.id(), "NameEdit");
    app.control_mut(name)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.get_mut::<Edit>(name).unwrap().set_text_hint("Name");
    let status = add::<Label>(app, options.id(), "Status");
    app.control_mut(status)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Right);
    app.control_mut(status).unwrap().ctl_mut().set_width(110);
    app.get_mut::<Label>(status)
        .unwrap()
        .set_caption("7 contacts");
    let fav = add::<CheckBox>(app, options.id(), "Favorites");
    app.control_mut(fav)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.get_mut::<CheckBox>(fav)
        .unwrap()
        .set_caption("Only favorites");
    let add_btn = add::<Button>(app, footer.id(), "AddButton");
    app.control_mut(add_btn)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.get_mut::<Button>(add_btn)
        .unwrap()
        .set_caption("Add contact");
    for n in [
        "Ada Lovelace",
        "Grace Hopper",
        "Alan Turing",
        "Margaret Hamilton",
        "Edsger Dijkstra",
        "Barbara Liskov",
        "Donald Knuth",
    ] {
        app.get_mut::<ListBox>(list).unwrap().items_mut().add(n);
    }
    app.get_mut::<Button>(add_btn)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            let text = app
                .get::<Edit>(name)
                .map(|e| e.text().to_string())
                .unwrap_or_default();
            let n = {
                let l = app.get_mut::<ListBox>(list).unwrap();
                let n = l.items().len() + 1;
                l.items_mut().add(if text.is_empty() {
                    format!("New contact {n}")
                } else {
                    text
                });
                n
            };
            app.get_mut::<Edit>(name).unwrap().set_text("");
            app.get_mut::<Label>(status)
                .unwrap()
                .set_caption(format!("{n} contacts"));
        });
    me
}

/// The entry point the NativeActivity calls.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android: ccl::widgetsets::skia::AndroidApp) {
    ccl::widgetsets::skia::android::redirect_stdio_to_logcat("contacts");
    let ws = SkiaWidgetset::new(android).expect("Skia widgetset");
    let mut app = App::new(Box::new(ws));
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}

/// The same app on a desktop (`cargo run`).
#[cfg(not(target_os = "android"))]
pub fn desktop_main() {
    let mut app = App::new(Box::new(SkiaWidgetset::new().expect("window")));
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}
