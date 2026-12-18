//! A phone-style form on the Skia widgetset: it is laid out with `Align` and a `StackPanel`, so
//! it fits any window size and orientation.
//!
//!   cargo run --example skia_demo --features skia                       a window
//!   cargo run --example skia_demo --features skia -- --shot out.png     one frame to a PNG
//!   cargo run --example skia_demo --features skia -- --shot out.png --size 891x411 --scale 2.625

use ccl::pairsplitter::{StackHorizontalPositioning, StackPanel, StackPanelOrientation};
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

fn build(app: &mut App) -> ComponentId {
    let form = app.create_form::<Form>();
    let me = form.id();
    {
        let f = app.form_mut(form).unwrap();
        f.set_caption("Skia demo");
        f.ctl_mut().set_size(360, 640);
        f.ctl_mut().set_font({
            let mut font = Font::default();
            font.size = 12;
            font
        });
    }
    // The app bar.
    let bar = add::<Panel>(app, me, "AppBar");
    {
        let p = app.control_mut(bar).unwrap();
        p.ctl_mut().set_align(Align::Top);
        p.ctl_mut().set_height(56);
        p.ctl_mut().set_color(Color::Rgb(0x1E, 0x58, 0xC8));
        p.ctl_mut().set_font(Font {
            color: Color::WHITE,
            size: 14,
            style: EnumSet::empty().with(FontStyle::Bold),
            ..Font::default()
        });
    }
    app.get_mut::<Panel>(bar).unwrap().set_caption("Contacts");
    // The content stacks and fills.
    let body = add::<StackPanel>(app, me, "Body");
    {
        let b = app.get_mut::<StackPanel>(body).unwrap();
        b.set_orientation(StackPanelOrientation::Vertical);
        b.set_spacing(12);
        b.set_horizontal_positioning(StackHorizontalPositioning::Fill);
        b.ctl_mut().set_align(Align::Client);
        b.ctl_mut().set_border_spacing(BorderSpacing {
            around: 16,
            ..BorderSpacing::default()
        });
    }
    let name = add::<Edit>(app, body.id(), "NameEdit");
    app.control_mut(name).unwrap().ctl_mut().set_size(320, 48);
    app.get_mut::<Edit>(name).unwrap().set_text_hint("Name");
    let list = add::<ListBox>(app, body.id(), "ContactList");
    app.control_mut(list).unwrap().ctl_mut().set_size(320, 260);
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
    let fav = add::<CheckBox>(app, body.id(), "Favorites");
    app.control_mut(fav).unwrap().ctl_mut().set_size(320, 40);
    app.get_mut::<CheckBox>(fav)
        .unwrap()
        .set_caption("Only favorites");
    let add_btn = add::<Button>(app, body.id(), "AddButton");
    app.control_mut(add_btn)
        .unwrap()
        .ctl_mut()
        .set_size(320, 48);
    app.get_mut::<Button>(add_btn)
        .unwrap()
        .set_caption("Add contact");
    let status = add::<Label>(app, body.id(), "Status");
    app.get_mut::<Label>(status)
        .unwrap()
        .set_caption("7 contacts");
    app.get_mut::<Button>(add_btn)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            let n = {
                let l = app.get_mut::<ListBox>(list).unwrap();
                let n = l.items().len() + 1;
                l.items_mut().add(format!("New contact {n}"));
                n
            };
            app.get_mut::<Label>(status)
                .unwrap()
                .set_caption(format!("{n} contacts"));
        });
    me
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let ws = match arg("--shot") {
        Some(file) => {
            let (w, h) = arg("--size")
                .and_then(|s| {
                    s.split_once('x')
                        .map(|(a, b)| (a.parse().unwrap_or(411), b.parse().unwrap_or(891)))
                })
                .unwrap_or((411, 891));
            let scale: f32 = arg("--scale").and_then(|s| s.parse().ok()).unwrap_or(2.625);
            SkiaWidgetset::scripted(
                (w as f32 * scale) as i32,
                (h as f32 * scale) as i32,
                scale,
                ["wait 20".to_string(), format!("shot {file}"), "quit".into()],
            )
        }
        None => SkiaWidgetset::new().expect("window"),
    };
    let mut app = App::new(Box::new(ws));
    app.title = "Skia demo".into();
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}
