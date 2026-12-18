//! The design tokens' effect on controls: the flat tab strip carries the
//! accent indicator on the active tab and takes its height from the density.

use ccl::bitmap::BitmapCanvas;
use ccl::comctrls::{PageControl, TabLook, TabSheet};
use ccl::graphics::Image;
use ccl::prelude::*;
use ccl::styles::tokens::{self, Appearance, Density};
use ccl::widgetset::NoGui;

fn strip(look: TabLook) -> (App, Handle<PageControl>) {
    let mut app = App::new(Box::new(NoGui::pixel()));
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 200);
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    app[pc].ctl.set_bounds(0, 0, 400, 200);
    for c in ["Structure", "Outline"] {
        let s = app.create_control::<TabSheet>(Some(f.id()), pc.id());
        app[s].set_caption(c);
    }
    app[pc].set_tab_look(look);
    (app, pc)
}

fn paint(app: &App, pc: Handle<PageControl>) -> Image {
    let mut img = Image::new(400, 200);
    let mut c = BitmapCanvas::new(&mut img);
    let info = app.paint_info(pc.id()).unwrap();
    app.control(pc.id())
        .unwrap()
        .paint_with_app(app, &mut c, &info);
    img
}

fn rgb(img: &Image, x: i32, y: i32) -> (u8, u8, u8) {
    let p = img.pixels[(y * img.width + x) as usize];
    ((p >> 16) as u8, (p >> 8) as u8, p as u8)
}

#[test]
fn tab_height_follows_the_look_and_the_density() {
    tokens::set_appearance_quiet(Appearance::default());
    let (_app, pc) = strip(TabLook::Editor);
    let (mut app, panel) = strip(TabLook::Panel);
    assert_eq!(_app[pc].tab_height(), 24);
    assert_eq!(app[panel].tab_height(), 22);
    tokens::set_appearance_quiet(Appearance {
        density: Density::Comfortable,
        ..Appearance::default()
    });
    app[panel].refresh_tab_look();
    assert_eq!(app[panel].tab_height(), 28);
    let (a2, pc2) = strip(TabLook::Editor);
    assert_eq!(a2[pc2].tab_height(), 32);
    // The classic look keeps the control's own height.
    let (a3, pc3) = strip(TabLook::Classic);
    assert_eq!(a3[pc3].tab_height(), 24);
    tokens::set_appearance_quiet(Appearance::default());
}

#[test]
fn the_active_tab_has_the_accent_bar() {
    tokens::set_appearance_quiet(Appearance::default());
    let (app, pc) = strip(TabLook::Editor);
    let t = tokens::current();
    let img = paint(&app, pc);
    // Two pixels of indicator along the top edge of the active (first) tab, none on the other.
    let (r, g, b) = t.tab_indicator.to_rgb_default();
    assert_eq!(rgb(&img, 20, 0), (r, g, b));
    assert_eq!(rgb(&img, 20, 1), (r, g, b));
    assert_ne!(rgb(&img, 20, 3), (r, g, b));
}
