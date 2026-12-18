//! What the designer's surface and host paint: pixel checks on a bitmap
//! (the selection frame and hover outline in the accent, the soft shadow and
//! the canvas tone around the form, readable guide colors).

use ccl::bitmap::{Bitmap, paint_to};
use ccl::prelude::*;
use ccl::styles::design::contrast_ratio;
use final_forge::designer::guides::GuideColors;
use final_forge::designer::{DesignHost, DesignSurface, bounds_in_root};

/// A host form with a design root holding one button, and a surface.
fn setup() -> (
    App,
    ComponentId,
    ComponentId,
    Handle<DesignSurface>,
    ComponentId,
) {
    let mut app = App::headless();
    let host = app.create_form::<Form>();
    app.control_mut(host).unwrap().ctl_mut().set_size(600, 500);
    let root = app.create::<Form>(None);
    {
        let f = app.get_mut::<Form>(root).unwrap();
        f.form.ctl.base.set_name("Form1");
        f.form.ctl.set_bounds(20, 30, 400, 300);
    }
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, root.id());
    app.show_form(host);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.restore(app, "object Form1: Form\n  Width = 400\n  Height = 300\n  object B1: Button\n    Left = 40\n    Top = 48\n    Width = 90\n    Height = 30\n    Caption = 'B1'\n  end\n  object B2: Button\n    Left = 200\n    Top = 48\n    Width = 90\n    Height = 30\n    Caption = 'B2'\n  end\nend\n").unwrap();
    });
    app.sync();
    app.process_messages();
    let b1 = app.find_component(root.id(), "B1").unwrap();
    (app, host.id(), root.id(), surface, b1)
}

fn shot(app: &App, host: ComponentId) -> Bitmap {
    let b = app.control(host).unwrap().ctl().bounds();
    let mut bmp = Bitmap::filled(b.width(), b.height(), Color::Rgb(255, 0, 255));
    {
        let mut c = bmp.canvas();
        paint_to(app, host, &mut c, Point::default());
    }
    bmp
}

fn rgb(p: u32) -> (u8, u8, u8) {
    ((p >> 16) as u8, (p >> 8) as u8, p as u8)
}

/// Whether a pixel of the accent lies in the column `x` within 6 rows of `y` (the host's
/// chrome shifts the form by a few pixels).
fn accent_near(img: &Bitmap, x: i32, y: i32) -> bool {
    (y - 6..=y + 6).any(|y| rgb(img.image.pixel(x, y)) == accent())
}

fn accent() -> (u8, u8, u8) {
    let (r, g, b) = ccl::styles::tokens::current().accent.to_rgb_default();
    (r, g, b)
}

#[test]
fn the_selection_frame_is_accent_and_the_hover_outline_too() {
    final_forge::register_languages();
    let (mut app, host, root, surface, b1) = setup();
    let origin = bounds_in_root(&app, host, surface.id()).top_left();
    let r = bounds_in_root(&app, root, b1);
    // The middle of the top edge of B1, in host coordinates.
    let edge = Point::new(origin.x + r.left + r.width() / 2, origin.y + r.top);
    let before = shot(&app, host);
    assert!(!accent_near(&before, edge.x, edge.y), "no frame yet");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select(app, vec![b1]));
    app.sync();
    let selected = shot(&app, host);
    assert!(
        accent_near(&selected, edge.x, edge.y),
        "the selection frame"
    );
    // A handle: the accent border and a light (or dark) fill.
    let corner = Point::new(origin.x + r.left, origin.y + r.top);
    assert!(
        accent_near(&selected, corner.x - 3, corner.y - 3),
        "the corner handle's border"
    );

    // Hover over B2 (not selected): outlined the same way; B1 stays framed.
    let b2 = app.find_component(root, "B2").unwrap();
    let r2 = bounds_in_root(&app, root, b2);
    let edge2 = Point::new(origin.x + r2.left + r2.width() / 2, origin.y + r2.top);
    assert!(!accent_near(&selected, edge2.x, edge2.y));
    app.mouse_move(host, ShiftState::empty(), Point::new(edge2.x, edge2.y + 10));
    app.sync();
    let hovered = shot(&app, host);
    assert!(accent_near(&hovered, edge2.x, edge2.y), "the hover outline");
    assert_eq!(
        rgb(hovered.image.pixel(edge2.x, edge2.y + 40)),
        rgb(selected.image.pixel(edge2.x, edge2.y + 40)),
        "only an outline, the control is not covered"
    );
    // Over the selected control: no extra outline (its frame is there anyway) and no handles on B2.
    app.mouse_move(host, ShiftState::empty(), Point::new(edge.x, edge.y + 10));
    app.sync();
    let again = shot(&app, host);
    assert!(
        !accent_near(&again, edge2.x, edge2.y),
        "the hover moved away"
    );
}

#[test]
fn a_multiple_selection_gets_a_dashed_box_around_all() {
    final_forge::register_languages();
    let (mut app, host, root, surface, b1) = setup();
    let b2 = app.find_component(root, "B2").unwrap();
    let origin = bounds_in_root(&app, host, surface.id()).top_left();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select(app, vec![b1, b2]));
    app.sync();
    let img = shot(&app, host);
    // The box is 4 px outside the union (x 40..290, y 48..78): its left edge at x = 34, dashed every 4 px.
    let x = origin.x + 34;
    let hits = (origin.y + 40..origin.y + 90)
        .filter(|y| rgb(img.image.pixel(x, *y)) == accent())
        .count();
    assert!(
        (8..=30).contains(&hits),
        "a dashed line down the left of both, not solid and not missing: {hits} of 50 pixels"
    );
}

#[test]
fn the_host_draws_a_toned_canvas_and_a_soft_shadow_under_the_form() {
    final_forge::register_languages();
    let mut app = App::headless();
    let top = app.create_form::<Form>();
    app.control_mut(top).unwrap().ctl_mut().set_size(700, 560);
    let host = app.create_control::<DesignHost>(Some(top.id()), top.id());
    app[host].ctl.set_bounds(0, 0, 700, 560);
    let root = app.create::<Form>(None);
    {
        let f = app.get_mut::<Form>(root).unwrap();
        f.form.ctl.base.set_name("Form1");
        f.form.ctl.set_bounds(60, 80, 300, 200);
    }
    app.embed_form(root.id(), host.id());
    app.show_form(top);
    app.sync();
    let img = shot(&app, top.id());
    let fr = app.control(root.id()).unwrap().ctl().bounds();
    let far = rgb(img.image.pixel(690, 550));
    let lum = |c: (u8, u8, u8)| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
    // Right of the form's frame: darker than the canvas far away (the shadow), fading out.
    let near = rgb(img.image.pixel(fr.right + 3, fr.top + 80));
    let mid = rgb(img.image.pixel(fr.right + 14, fr.top + 80));
    let tk = ccl::styles::tokens::current();
    if tk.appearance.reduce_effects {
        return;
    }
    assert!(
        lum(near) < lum(far),
        "shadow beside the form: {near:?} vs canvas {far:?}"
    );
    assert!(
        lum(mid) <= lum(far) && lum(mid) >= lum(near),
        "it fades out: {near:?} {mid:?} {far:?}"
    );
    // The canvas is not the panel color: a touch darker (light) or lighter (dark).
    let panel = ccl::styles::adapt(Color::BTN_FACE).to_rgb_default();
    if !tk.high_contrast {
        assert_ne!(far, panel, "toned canvas");
    }
}

#[test]
fn guide_colors_read_on_light_and_dark_forms() {
    final_forge::register_languages();
    let c = GuideColors::scheme("Standard");
    for (name, color) in [
        ("edge", c.edge),
        ("center", c.center),
        ("baseline", c.baseline),
        ("spacing", c.spacing),
        ("equal", c.equal),
        ("size", c.size),
        ("distance", c.distance),
    ] {
        for back in [
            Color::Rgb(255, 255, 255),
            Color::Rgb(240, 240, 240),
            Color::Rgb(32, 32, 32),
            Color::Rgb(37, 37, 38),
        ] {
            let ratio = contrast_ratio(color, back);
            assert!(ratio >= 3.0, "{name} guide against {back:?}: {ratio:.2}");
        }
        assert!(
            contrast_ratio(color, Color::WHITE) >= 3.0,
            "{name} under its white number"
        );
    }
    // Not the selection's blue.
    let (r, _g, b) = c.edge.to_rgb_default();
    assert!(r > b, "the alignment guides are magenta-ish, not blue");
}

#[test]
fn a_palette_drop_preview_is_an_accent_outline_with_the_class_name() {
    final_forge::register_languages();
    let (mut app, host, _root, surface, _b1) = setup();
    let origin = bounds_in_root(&app, host, surface.id()).top_left();
    let at = Point::new(100, 150);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_drop_preview(app, Some(("Button", at)))
    });
    app.sync();
    let (r, ok) = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .drop_preview()
        .expect("a preview");
    assert!(ok);
    let img = shot(&app, host);
    let (x, y) = (origin.x + r.left + r.width() / 2, origin.y + r.top);
    assert!(accent_near(&img, x, y), "the outline in the accent");
    // The class pill sits above the outline: accent pixels in a row above it, which the plain form does not have.
    let above = (y - 20..y - 4).any(|yy| {
        (origin.x + r.left..origin.x + r.left + 40)
            .any(|xx| rgb(img.image.pixel(xx, yy)) == accent())
    });
    assert!(above, "the class name pill");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_drop_preview(app, None));
    app.sync();
    assert!(
        !accent_near(&shot(&app, host), x, y),
        "gone with the preview"
    );
}
