//! `TrayIcon`: shown and changed at idle, its events, its context menu,
//! balloons, removal; streamed with its icon.

use ccl::graphics::Image;
use ccl::menus::PopupMenu;
use ccl::prelude::*;
use ccl::trayicon::{BalloonFlags, TrayEvent, TrayIcon};
use ccl::widgetset::{InputEvent, NoGui};

/// The tray lines of the headless widgetset's log (the icon is busy with
/// its idle while it talks to the widgetset, so it shows as taken).
fn log(app: &mut App) -> Vec<String> {
    let lines = app.widgetset_as::<NoGui>().unwrap().take_log();
    lines
        .into_iter()
        .filter(|l| l.starts_with("tray") || l.starts_with("balloon") || l.starts_with("popup"))
        .map(|l| match (l.find("<taken"), l.find('>')) {
            (Some(a), Some(b)) => format!("{}Tray{}", &l[..a], &l[b + 1..]),
            _ => l,
        })
        .collect()
}

#[test]
fn the_icon_follows_visible_and_hint_and_goes_with_the_component() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let tray = app.create_named::<TrayIcon>(Some(form.id()), "Tray");
    app.idle();
    assert!(log(&mut app).is_empty(), "invisible by default");
    app[tray].set_hint("Backups");
    app[tray].set_visible(true);
    app.idle();
    assert_eq!(log(&mut app), ["tray Tray \"Backups\""]);
    app.idle();
    assert!(log(&mut app).is_empty(), "nothing changed");
    app[tray].set_icon(Some(Image::new(16, 16)));
    app.idle();
    assert_eq!(log(&mut app), ["tray Tray \"Backups\" (icon)"]);
    app[tray].set_balloon_title("Done");
    app[tray].set_balloon_hint("3 files copied");
    app[tray].set_balloon_flags(BalloonFlags::Info);
    app.with_taken_as::<TrayIcon, _>(tray, |app, t| t.show_balloon_hint(app));
    assert_eq!(
        log(&mut app),
        ["balloon Tray \"Done\" \"3 files copied\" bfInfo"]
    );
    app.destroy(tray);
    assert_eq!(log(&mut app), ["tray Tray removed"]);
}

#[test]
fn clicks_fire_events_and_a_right_click_shows_the_popup_menu() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let tray = app.create_named::<TrayIcon>(Some(form.id()), "Tray");
    let menu = app.create_named::<PopupMenu>(Some(form.id()), "TrayMenu");
    let quit = app.create_menu_item(Some(form.id()), menu.id(), "Quit");
    app[tray].set_popup_menu(Some(menu.id()));
    app[tray].set_visible(true);
    let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
    let c = clicks.clone();
    app[tray].on_click.set(move |_, _, _| c.set(c.get() + 1));
    let quit_chosen = std::rc::Rc::new(std::cell::Cell::new(false));
    let q = quit_chosen.clone();
    app[quit].on_click.set(move |_, _, _| q.set(true));
    app.idle();
    app.handle_input(InputEvent::Tray(tray.id(), TrayEvent::Click));
    assert_eq!(clicks.get(), 1);
    app.widgetset_as::<NoGui>().unwrap().popup_answer = Some(quit.id());
    app.handle_input(InputEvent::Tray(
        tray.id(),
        TrayEvent::Menu(Point::new(900, 700)),
    ));
    assert!(quit_chosen.get());
    let lines = log(&mut app);
    assert!(
        lines
            .iter()
            .any(|l| l == "popup TrayMenu:PopupMenu at screen Point { x: 900, y: 700 }"),
        "{lines:?}"
    );
}

#[test]
fn the_icon_is_streamed_as_picture_data() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let tray = app.create_named::<TrayIcon>(Some(form.id()), "Tray");
    let mut img = Image::new(4, 4);
    img.set_pixel(1, 2, 0xFF12_3456);
    app[tray].set_icon(Some(img.clone()));
    app[tray].set_hint("Hi");
    let text = ccl::rfm::write(&app, form);
    assert!(text.contains("Icon.Data = {\n      52434C49"), "{text}");
    let mut again = App::headless();
    let root = ccl::rfm::load(&mut again, &text).unwrap().root.unwrap();
    let t = again.find::<TrayIcon>(root, "Tray").unwrap();
    assert_eq!(again[t].icon(), Some(&img));
    assert_eq!(again[t].hint(), "Hi");
    assert_eq!(ccl::rfm::write(&again, root), text, "a stable round trip");
}

#[test]
fn image_lists_and_form_icons_are_streamed() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let list = app.create_named::<ImageList>(Some(form.id()), "Images");
    let mut a = Image::new(16, 16);
    a.set_pixel(0, 0, 0xFFFF_0000);
    let mut b = Image::new(16, 16);
    b.set_pixel(15, 15, 0xFF00_FF00);
    app[list].add(a.clone());
    app[list].add(b.clone());
    app[form].form.set_icon(Some(b.clone()));
    let text = ccl::rfm::write(&app, form);
    assert!(
        text.contains("Bitmap.Data = {") && text.contains("Icon.Data = {"),
        "{text}"
    );
    let mut again = App::headless();
    let root = ccl::rfm::load(&mut again, &text).unwrap().root.unwrap();
    let l = again.find::<ImageList>(root, "Images").unwrap();
    assert_eq!(
        (again[l].count(), again[l].get(0), again[l].get(1)),
        (2, Some(&a), Some(&b))
    );
    assert_eq!(again.form(root).unwrap().form().icon(), Some(&b));
}
