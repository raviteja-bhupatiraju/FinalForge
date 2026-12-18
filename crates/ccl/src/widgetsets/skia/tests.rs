//! Tests of the Skia widgetset over the headless host: what a form paints, how taps, keys and
//! gestures reach it, and how it follows the window size.

use super::*;
use crate::prelude::*;

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
) -> Handle<T> {
    let h = app.create_named::<T>(Some(parent), name);
    app.set_parent(h.id(), Some(parent));
    h
}

struct Rig {
    app: App,
    host: HeadlessHandle,
    form: ComponentId,
    list: Handle<ListBox>,
    button: Handle<Button>,
    edit: Handle<Edit>,
    clicks: std::rc::Rc<std::cell::Cell<u32>>,
}

/// A phone-style form: bar on top, button strip at the bottom, an edit, a list filling the rest.
fn rig(width: i32, height: i32, scale: f32, multi: bool) -> Rig {
    let (ws, host) = SkiaWidgetset::headless(width, height, scale, multi);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().set_caption("Rig");
    app.form_mut(form).unwrap().ctl_mut().set_size(360, 640);
    let bar = add::<Panel>(&mut app, me, "Bar");
    {
        let c = app.control_mut(bar).unwrap();
        c.ctl_mut().set_align(Align::Top);
        c.ctl_mut().set_height(56);
        c.ctl_mut().set_color(Color::Rgb(0x1E, 0x58, 0xC8));
    }
    let footer = add::<Panel>(&mut app, me, "Footer");
    {
        let c = app.control_mut(footer).unwrap();
        c.ctl_mut().set_align(Align::Bottom);
        c.ctl_mut().set_height(64);
    }
    let button = add::<Button>(&mut app, footer.id(), "Go");
    app.control_mut(button)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.get_mut::<Button>(button).unwrap().set_caption("Go");
    let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
    let c2 = clicks.clone();
    app.get_mut::<Button>(button)
        .unwrap()
        .on_click
        .set(move |_, _, _| c2.set(c2.get() + 1));
    let edit = add::<Edit>(&mut app, me, "Name");
    {
        let c = app.control_mut(edit).unwrap();
        c.ctl_mut().set_align(Align::Top);
        c.ctl_mut().set_height(40);
    }
    let list = add::<ListBox>(&mut app, me, "List");
    app.control_mut(list)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    for i in 0..60 {
        app.get_mut::<ListBox>(list)
            .unwrap()
            .items_mut()
            .add(format!("Item {i}"));
    }
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(3);
    Rig {
        app,
        host,
        form: me,
        list,
        button,
        edit,
        clicks,
    }
}

/// The bounds of `id` in its form's client space.
fn rect(app: &App, id: impl Into<ComponentId>) -> Rect {
    let id = id.into();
    let b = app.control(id).unwrap().ctl().bounds();
    let (mut x, mut y) = (b.left, b.top);
    let mut cur = app.control(id).unwrap().ctl().parent();
    while let Some(p) = cur {
        let c = app.control(p).unwrap();
        if c.ctl().parent().is_none() {
            break;
        }
        let pb = c.ctl().bounds();
        let o = c.client_origin();
        x += pb.left + o.x;
        y += pb.top + o.y;
        cur = c.ctl().parent();
    }
    Rect::bounds(x, y, b.width(), b.height())
}

#[test]
fn a_form_is_painted_with_its_colors_and_text() {
    let r = rig(360, 640, 1.0, false);
    let f = r.host.frame(0).expect("a frame");
    assert_eq!((f.width, f.height), (360, 640));
    assert_eq!(
        r.host.pixel(0, 180, 20),
        Some((0x1E, 0x58, 0xC8)),
        "the bar's color"
    );
    let list = rect(&r.app, r.list);
    assert_eq!(
        r.host.pixel(0, list.right - 10, list.bottom - 10),
        Some((255, 255, 255))
    );
    let mut dark = 0;
    for y in list.top..list.top + 40 {
        for x in list.left..list.left + 120 {
            if r.host
                .pixel(0, x, y)
                .is_some_and(|(a, b, c)| a < 100 && b < 100 && c < 100)
            {
                dark += 1;
            }
        }
    }
    assert!(
        dark > 30,
        "the first item's text is drawn ({dark} dark pixels)"
    );
    assert!(
        r.host
            .png(0)
            .is_some_and(|p| p.starts_with(&[0x89, b'P', b'N', b'G']))
    );
}

#[test]
fn the_form_fills_the_screen_and_follows_a_rotation() {
    let mut r = rig(360, 640, 1.0, false);
    assert_eq!(
        r.app.control(r.form).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 360, 640)
    );
    assert_eq!(rect(&r.app, r.list).right, 360);
    // Rotate: the window is wider than tall; every container is laid out again.
    r.host.resize(0, 640, 360);
    r.app.pump(4);
    assert_eq!(
        r.app.control(r.form).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 640, 360)
    );
    let list = rect(&r.app, r.list);
    assert_eq!(list.right, 640, "the list is as wide as the new screen");
    assert_eq!(list.bottom, 360 - 64, "above the bottom strip");
    let button = rect(&r.app, r.button);
    assert!(
        button.right >= 638 && button.bottom >= 358,
        "the button fills its strip (inside its border): {button:?}"
    );
    let f = r.host.frame(0).unwrap();
    assert_eq!(
        (f.width, f.height),
        (640, 360),
        "the frame has the new size"
    );
}

#[test]
fn a_dpi_scale_changes_pixels_not_layout() {
    let r = rig(945, 1680, 2.625, false);
    // 945 / 2.625 = 360 dp.
    assert_eq!(
        r.app.control(r.form).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 360, 640)
    );
    assert_eq!(r.host.frame(0).unwrap().width, 945);
    // The bar is 56 dp tall: 147 device pixels.
    assert_eq!(r.host.pixel(0, 400, 140), Some((0x1E, 0x58, 0xC8)));
    assert_ne!(r.host.pixel(0, 400, 160), Some((0x1E, 0x58, 0xC8)));
}

#[test]
fn a_tap_clicks_a_button_and_a_tap_elsewhere_does_not() {
    let mut r = rig(720, 1280, 2.0, false);
    let b = rect(&r.app, r.button);
    r.host.tap(
        (b.left + b.width() / 2) as f32 * 2.0,
        (b.top + b.height() / 2) as f32 * 2.0,
        true,
    );
    r.app.pump(3);
    assert_eq!(r.clicks.get(), 1);
    r.host.tap(100.0, 400.0, true);
    r.app.pump(3);
    assert_eq!(r.clicks.get(), 1);
}

#[test]
fn typing_goes_to_the_focused_edit() {
    let mut r = rig(360, 640, 1.0, false);
    let e = rect(&r.app, r.edit);
    r.host.tap((e.left + 10) as f32, (e.top + 10) as f32, false);
    r.app.pump(2);
    r.host.type_text("Ada");
    r.app.pump(3);
    assert_eq!(r.app.get::<Edit>(r.edit).unwrap().text(), "Ada");
    assert!(
        r.host.text_input_wanted(),
        "the soft keyboard is wanted while an edit has the focus"
    );
}

#[test]
fn dragging_a_list_scrolls_it_and_a_tap_selects() {
    let mut r = rig(360, 640, 1.0, false);
    // The gesture's events carry no times: on a stopped clock the release has no speed, so no fling follows.
    r.app
        .widgetset_mut()
        .as_any_mut()
        .downcast_mut::<SkiaWidgetset>()
        .unwrap()
        .set_manual_clock(Some(1000));
    let list = rect(&r.app, r.list);
    assert_eq!(r.app.get::<ListBox>(r.list).unwrap().top_index(), 0);
    let x = (list.left + 100) as f32;
    let (y0, y1) = (
        (list.top + list.height() - 20) as f32,
        (list.top + 20) as f32,
    );
    r.host.push(HostEvent::PointerDown {
        win: 0,
        x,
        y: y0,
        button: MouseButton::Left,
        touch: true,
    });
    let steps = 12;
    for i in 1..=steps {
        r.host.push(HostEvent::PointerMove {
            win: 0,
            x,
            y: y0 + (y1 - y0) * i as f32 / steps as f32,
            touch: true,
        });
    }
    r.host.push(HostEvent::PointerUp {
        win: 0,
        x,
        y: y1,
        button: MouseButton::Left,
        touch: true,
    });
    r.app.pump(4);
    let top = r.app.get::<ListBox>(r.list).unwrap().top_index();
    assert!(
        top > 5,
        "the list scrolled up with the finger (top index {top})"
    );
    assert_eq!(
        r.app.get::<ListBox>(r.list).unwrap().item_index(),
        -1,
        "a scroll selects nothing"
    );
    // A tap selects the row under the finger.
    r.host
        .tap((list.left + 50) as f32, (list.top + 10) as f32, true);
    r.app.pump(3);
    assert_eq!(
        r.app.get::<ListBox>(r.list).unwrap().item_index(),
        top,
        "the first visible row"
    );
}

#[test]
fn a_message_box_without_a_screen_answers_with_its_default() {
    let (mut ws, _host) = SkiaWidgetset::headless(360, 640, 1.0, false);
    let mut buttons = MsgDlgButtons::empty();
    buttons.include(MsgDlgBtn::Yes);
    buttons.include(MsgDlgBtn::No);
    assert_eq!(
        ws.prompt_user(
            "Delete",
            "Delete it?",
            MsgDlgType::Confirmation,
            buttons,
            Some(MsgDlgBtn::No)
        ),
        ModalResult::No
    );
}

#[test]
fn escape_answers_no_and_return_answers_ok_in_a_message_box() {
    let mut mb = MessageBox::new(
        "Title",
        "A message that is long enough to wrap onto more than one line in a narrow window.",
        MsgDlgType::Warning,
        vec![MsgDlgBtn::Yes, MsgDlgBtn::No],
        Some(MsgDlgBtn::Yes),
    );
    let mut img = crate::bitmap::Bitmap::filled(300, 400, Color::WHITE);
    {
        let mut c = img.canvas();
        mb.paint(&mut c, Size::new(300, 400));
    }
    mb.key(VirtualKey::ESCAPE);
    assert_eq!(
        mb.result(),
        Some(ModalResult::No),
        "Escape is the No button"
    );
    let mut mb = MessageBox::new("T", "m", MsgDlgType::Information, vec![MsgDlgBtn::Ok], None);
    mb.key(VirtualKey::RETURN);
    assert_eq!(mb.result(), Some(ModalResult::Ok));
}

#[test]
fn a_menu_tree_drops_mnemonic_markers_and_nests_items() {
    let mut r = rig(360, 640, 1.0, false);
    let me = r.form;
    let menu = r.app.create::<MainMenu>(Some(me));
    let file = r.app.create_menu_item(Some(me), menu.id(), "&File");
    r.app.create_menu_item(Some(me), file.id(), "&Open");
    r.app.sync();
    let entries = r.app.menu_entries(menu.id());
    let t = MenuTree::from_entries(&entries);
    assert_eq!(t.roots.len(), 1);
    assert_eq!(
        t.items[t.roots[0]].caption, "File",
        "the mnemonic marker is dropped"
    );
    assert_eq!(t.items[t.roots[0]].children.len(), 1);
}

#[test]
fn a_second_form_is_a_window_on_the_desktop_and_a_layer_on_a_phone() {
    let r = rig(360, 640, 1.0, true);
    assert_eq!(r.host.window_count(), 1);
    assert_eq!(r.host.title(0), "Rig");
    assert!(r.host.is_visible(0));
    let mut s = rig(360, 640, 1.0, false);
    let dlg = s.app.create_form::<Form>();
    s.app.form_mut(dlg).unwrap().ctl_mut().set_size(200, 120);
    let did = dlg.id();
    s.app.show_form(did);
    s.app.pump(3);
    assert_eq!(s.host.window_count(), 1, "no second window on a phone");
    assert_eq!(
        s.app.control(did).unwrap().ctl().bounds().width(),
        200,
        "the dialog keeps its size"
    );
    assert_eq!(
        s.app.control(s.form).unwrap().ctl().bounds().width(),
        360,
        "and the first form still fills the screen"
    );
}

#[test]
fn fonts_measure_what_they_draw() {
    let m = SkiaMetrics::new(12.0);
    let font = Font::default();
    let w = m.text_extent("Hello", &font);
    let w2 = m.text_extent("Hello Hello", &font);
    assert!(
        w.cx > 20 && w2.cx > w.cx * 2 - 6 && w.cy >= 12,
        "{w:?} {w2:?}"
    );
    let big = Font {
        size: 24,
        ..Font::default()
    };
    assert!(m.text_extent("Hello", &big).cx > w.cx * 2 - 4);
    assert_eq!(m.text_extent("", &font).cx, 0);
    assert!(m.font_metrics(&font).ascent > 0);
}

#[test]
fn text_beyond_latin_still_measures() {
    let m = SkiaMetrics::new(14.0);
    let font = Font::default();
    let a = m.text_extent("abc", &font);
    let b = m.text_extent("abc \u{4e2d}\u{6587} \u{2713}", &font);
    assert!(b.cx > a.cx);
}

/// Every class CCL registers that is a visible control can be made, placed on a form and painted by the Skia
/// widgetset: none needs a native widget, and none panics when it paints (with whatever its defaults are).
#[test]
fn every_registered_control_paints_in_skia() {
    let names: Vec<String> = {
        let mut classes = crate::component::ClassRegistry::new();
        crate::register_standard_classes(&mut classes);
        classes.names().to_vec()
    };
    let (mut controls, mut failed) = (0, Vec::new());
    for name in &names {
        let (ws, host) = SkiaWidgetset::headless(640, 480, 1.0, false);
        let mut app = App::new(Box::new(ws));
        let Some(comp) = app.classes.construct(name) else {
            continue;
        };
        if comp.as_control().is_none() || comp.as_form().is_some() {
            continue;
        }
        controls += 1;
        let name = name.clone();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let form = app.create_form::<Form>();
            app.form_mut(form).unwrap().ctl_mut().set_size(640, 480);
            let id = app.insert_boxed(comp, Some(form.id()));
            app.set_parent(id, Some(form.id()));
            app.control_mut(id)
                .unwrap()
                .ctl_mut()
                .set_bounds(20, 20, 300, 200);
            app.set_main_form(Some(form.id()));
            app.show_form(form.id());
            app.pump(3);
            host.frame_count(0)
        }));
        match r {
            Ok(n) if n > 0 => {}
            Ok(_) => failed.push(format!("{name}: nothing was painted")),
            Err(_) => failed.push(format!("{name}: panicked")),
        }
    }
    eprintln!(
        "{controls} control classes painted by Skia; {} classes registered",
        names.len()
    );
    assert!(
        failed.is_empty(),
        "{} of {controls} control classes failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[test]
fn closing_the_window_over_a_message_box_does_not_answer_the_default_xplat_02() {
    let mut r = rig(360, 640, 1.0, false);
    r.app.pump(3);
    r.host.push(HostEvent::CloseRequested { win: 0 });
    let answer = r.app.message_dlg(
        "Q",
        "Delete?",
        MsgDlgType::Confirmation,
        MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No),
    );
    assert_eq!(answer, ModalResult::No);
}
