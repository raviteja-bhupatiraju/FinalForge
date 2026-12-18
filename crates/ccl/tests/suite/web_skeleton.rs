//! `Skeleton` and `SkeletonPanel` (feature `skeleton`): the placeholder
//! shapes, the shimmer on a fake clock (moving with time, no frames asked
//! for while hidden or with reduced motion), the panel hiding and showing
//! its controls, accessibility and streaming.  `skeleton_render`
//! (ignored) draws them at 192 DPI.

use std::time::{Duration, Instant};

use ccl::access::AccessibleRole as R;
use ccl::access::tree::build_control_tree;
use ccl::motion;
use ccl::prelude::*;
use ccl::skeleton::{
    Placeholder, SHIMMER_MS, Skeleton, SkeletonPanel, SkeletonShape, placeholder_for,
};
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(500, 400);
    f
}

/// The leftmost and rightmost x of a polygon.
fn xs(p: &[(f64, f64)]) -> (f64, f64) {
    p.iter()
        .fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.0), b.max(q.0)))
}

#[test]
fn skeleton_shapes() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = app.create_control::<Skeleton>(Some(f.id()), f.id());
    app[s].ctl_mut().set_bounds(0, 0, 200, 60);
    let bars = app[s].shapes();
    assert_eq!(bars.len(), 3);
    let (l0, r0) = xs(&bars[0]);
    let (_, r2) = xs(&bars[2]);
    assert_eq!((l0, r0), (0.0, 200.0));
    assert!((r2 - 120.0).abs() < 0.5, "the last line is 60 %: {r2}");
    app[s].set_shape(SkeletonShape::Circle);
    let c = &app[s].shapes()[0];
    let (l, r) = xs(c);
    assert!(
        (r - l - 60.0).abs() < 1.0 && (l - 70.0).abs() < 1.0,
        "a circle centered in the control: {l}..{r}"
    );
    app[s].set_shape(SkeletonShape::RoundRect);
    assert_eq!(app[s].shapes().len(), 1);
    // Placeholders for other controls.
    assert_eq!(placeholder_for("Label", 80, 15), Placeholder::Bar);
    assert_eq!(placeholder_for("Edit", 120, 23), Placeholder::Bar);
    assert_eq!(placeholder_for("Memo", 200, 120), Placeholder::Lines);
    assert_eq!(placeholder_for("Button", 75, 25), Placeholder::Box);
    assert_eq!(placeholder_for("ImageControl", 64, 64), Placeholder::Box);
    assert_eq!(placeholder_for("Avatar", 40, 40), Placeholder::Circle);
}

#[test]
fn skeleton_shimmer_moves_with_the_clock() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = app.create_control::<Skeleton>(Some(f.id()), f.id());
    app.show_form(f.id());
    ccl::visuals::set_motion_override(Some(true));
    let t0 = Instant::now();
    motion::set_fake_now(Some(t0));
    app.idle();
    assert_eq!(app[s].shimmer_phase(motion::now()), Some(0.0));
    let asked = app[s].frame_requests();
    assert!(asked >= 1);
    motion::advance_fake(Duration::from_millis(SHIMMER_MS / 2));
    app.idle();
    let p = app[s].shimmer_phase(motion::now()).unwrap();
    assert!((p - 0.5).abs() < 1e-9, "{p}");
    assert!(app[s].frame_requests() > asked);
    // One sweep later it starts over.
    motion::advance_fake(Duration::from_millis(SHIMMER_MS));
    assert!((app[s].shimmer_phase(motion::now()).unwrap() - 0.5).abs() < 1e-9);

    // Hidden: still, and no frames asked for.
    app[s].ctl_mut().set_visible(false);
    app.idle();
    let asked = app[s].frame_requests();
    for _ in 0..3 {
        motion::advance_fake(Duration::from_millis(100));
        app.idle();
    }
    assert_eq!(app[s].frame_requests(), asked);
    assert_eq!(app[s].shimmer_phase(motion::now()), None);

    // Reduced motion: likewise.
    app[s].ctl_mut().set_visible(true);
    ccl::visuals::set_motion_override(Some(false));
    for _ in 0..3 {
        app.idle();
    }
    assert_eq!(app[s].frame_requests(), asked);
    // Not animated: nothing either.
    ccl::visuals::set_motion_override(Some(true));
    app[s].set_animate(false);
    app.idle();
    assert_eq!(app[s].frame_requests(), asked);
    motion::set_fake_now(None);
    ccl::visuals::set_motion_override(None);
}

#[test]
fn skeleton_panel_hides_its_controls_while_loading() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let p = app.create_control::<SkeletonPanel>(Some(f.id()), f.id());
    app[p].ctl_mut().set_bounds(0, 0, 300, 200);
    let label = app.create_control::<Label>(Some(f.id()), p.id());
    app[label].ctl_mut().set_caption("Name");
    app[label].ctl_mut().set_bounds(10, 10, 100, 15);
    let memo = app.create_control::<Memo>(Some(f.id()), p.id());
    app[memo].ctl_mut().set_bounds(10, 40, 200, 100);
    let hidden = app.create_control::<Button>(Some(f.id()), p.id());
    app[hidden].ctl_mut().set_bounds(10, 150, 75, 25);
    app[hidden].ctl_mut().set_visible(false);
    app.show_form(f.id());
    app[p].set_loading(true);
    app.idle();
    assert!(!app[label].ctl().visible() && !app[memo].ctl().visible());
    let kinds: Vec<Placeholder> = app[p].placeholders().iter().map(|x| x.0).collect();
    assert_eq!(
        kinds,
        [Placeholder::Bar, Placeholder::Lines],
        "no placeholder for a control hidden before"
    );
    assert_eq!(app[p].placeholders()[1].1, Rect::bounds(10, 40, 200, 100));
    // A control added while loading is hidden too.
    let late = app.create_control::<Edit>(Some(f.id()), p.id());
    app.idle();
    assert!(!app[late].ctl().visible());
    app[p].set_loading(false);
    app.idle();
    assert!(app[label].ctl().visible() && app[memo].ctl().visible() && app[late].ctl().visible());
    assert!(
        !app[hidden].ctl().visible(),
        "what was hidden before stays hidden"
    );
    assert!(app[p].placeholders().is_empty());
    // While loading, the form streams the controls as they were.
    app[p].set_loading(true);
    app.idle();
    let text = ccl::rfm::write(&app, f.id());
    assert!(text.contains("Loading = True"), "{text}");
}

#[test]
fn skeleton_panel_loads_loading() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let text = "object Form1: Form
  object Panel1: SkeletonPanel
    Width = 300
    Height = 200
    Loading = True
    Animate = False
    object Label1: Label
      Left = 8
      Top = 8
      Caption = 'Hello'
    end
  end
end
";
    let r = ccl::rfm::load_into(&mut app, f, text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let p = app.find::<SkeletonPanel>(f.id(), "Panel1").unwrap();
    let l = app.find::<Label>(f.id(), "Label1").unwrap();
    assert!(app[p].loading() && !app[p].animate());
    app.idle();
    assert!(!app[l].ctl().visible());
    assert_eq!(app[p].placeholders().len(), 1);
}

#[test]
fn skeletons_tell_screen_readers_they_are_loading() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = app.create_control::<Skeleton>(Some(f.id()), f.id());
    let p = app.create_control::<SkeletonPanel>(Some(f.id()), f.id());
    app[p].set_loading(true);
    app.show_form(f.id());
    let tree = build_control_tree(&app, s.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(
        (n.info.role, n.info.name.as_str()),
        (R::Animation, "Loading")
    );
    let tree = build_control_tree(&app, p.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(n.info.role, R::Pane);
    assert!(
        n.info.description.contains("Loading"),
        "{:?}",
        n.info.description
    );
}

#[test]
fn skeleton_streams() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = app.create_control::<Skeleton>(Some(f.id()), f.id());
    app[s].ctl_mut().set_name("Skeleton1");
    app[s].set_shape(SkeletonShape::Circle);
    app[s].set_lines(5);
    app[s].set_animate(false);
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("Shape = sksCircle")
            && text.contains("Lines = 5")
            && text.contains("Animate = False"),
        "{text}"
    );
    let f2 = app.create::<Form>(None);
    let r = ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let s2 = app.find::<Skeleton>(f2.id(), "Skeleton1").unwrap();
    assert_eq!(
        (app[s2].shape(), app[s2].lines(), app[s2].animate()),
        (SkeletonShape::Circle, 5, false)
    );
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn skeleton_render() {
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        render::theme(&mut app, theme);
        let f = form(&mut app);
        let make = |app: &mut App, shape: SkeletonShape, w: i32, h: i32| {
            let s = app.create_control::<Skeleton>(Some(f.id()), f.id());
            app[s].set_shape(shape);
            app[s].ctl_mut().set_bounds(0, 0, w, h);
            s
        };
        let text = make(&mut app, SkeletonShape::Text, 320, 60);
        let rect = make(&mut app, SkeletonShape::RoundRect, 320, 80);
        let circ = make(&mut app, SkeletonShape::Circle, 48, 48);
        let panel = app.create_control::<SkeletonPanel>(Some(f.id()), f.id());
        app[panel].ctl_mut().set_bounds(0, 0, 320, 150);
        let pic = app.create_control::<ccl::extctrls::ImageControl>(Some(f.id()), panel.id());
        app[pic].ctl_mut().set_bounds(8, 8, 48, 48);
        let l1 = app.create_control::<Label>(Some(f.id()), panel.id());
        app[l1].ctl_mut().set_caption("Ada Lovelace, mathematician");
        app[l1].ctl_mut().set_auto_size(false);
        app[l1].ctl_mut().set_bounds(68, 12, 180, 15);
        let l2 = app.create_control::<Edit>(Some(f.id()), panel.id());
        app[l2].ctl_mut().set_bounds(68, 34, 230, 23);
        let m = app.create_control::<Memo>(Some(f.id()), panel.id());
        app[m].ctl_mut().set_bounds(8, 66, 290, 44);
        let b = app.create_control::<Button>(Some(f.id()), panel.id());
        app[b].ctl_mut().set_bounds(223, 118, 75, 25);
        app.show_form(f.id());
        app[panel].set_loading(true);
        // The shimmer a third of the way across.
        ccl::visuals::set_motion_override(Some(true));
        let t0 = Instant::now();
        motion::set_fake_now(Some(t0));
        app.idle();
        motion::advance_fake(Duration::from_millis(SHIMMER_MS * 45 / 100));
        render::sheet(
            &app,
            "skeleton",
            theme,
            &[
                ("text", text.id(), false),
                ("rounded", rect.id(), false),
                ("circle", circ.id(), false),
                ("panel loading", panel.id(), false),
            ],
        );
        motion::set_fake_now(None);
        render::reset();
    }
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI), for looking at
// ---------------------------------------------------------------------------

#[cfg(windows)]
#[allow(dead_code)]
mod render {
    use ccl::graphics::{Canvas, Image};
    use ccl::prelude::*;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    /// Where the pictures go: `CCL_SHOTS`, else a folder in the temp directory.
    pub fn dir() -> std::path::PathBuf {
        let d = std::env::var_os("CCL_SHOTS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("ccl-shots"));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Paints `paint` on a `lw` x `lh` (logical) bitmap at `dpi`.
    pub fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
        let metrics = GdiMetrics::with_dpi(dpi);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            {
                let mut c = GdiCanvas::new(dc, &metrics);
                paint(&mut c);
            }
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut img = Image::new(w, h);
            for (i, p) in px.iter().enumerate() {
                img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            img
        }
    }

    /// Paints control `id` (and its children) at `at`, as focused or not.
    pub fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point, focused: bool) {
        let Some(ctl) = app.control(id) else { return };
        let mut info = app.paint_info(id).unwrap();
        info.focused = focused;
        let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
        let o = c.set_origin(Point::default());
        let clip = c.set_clip(Some(b));
        c.set_origin(at);
        c.fill_rect(Rect::new(0, 0, b.width(), b.height()), info.color);
        ctl.paint_with_app(app, c, &info);
        let co = ctl.client_origin();
        for ch in ctl.ctl().children().to_vec() {
            if let Some(cc) = app.control(ch)
                && cc.ctl().visible()
            {
                let cb = cc.ctl().bounds();
                c.set_origin(Point::default());
                paint_control(
                    app,
                    ch,
                    c,
                    Point::new(at.x + co.x + cb.left, at.y + co.y + cb.top),
                    false,
                );
            }
        }
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }

    /// The high contrast black colors (Windows' "High Contrast Black").
    pub fn hc_black_style() -> ccl::styles::Style {
        use ccl::types::SystemColor as S;
        let mut st = ccl::styles::Style::new("HC Test Black", true);
        for s in S::ALL {
            let v: u32 = match s {
                S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
                S::HighlightText => 0x000000,
                S::GrayText => 0x3FF23F,
                S::HotLight => 0xFFFF00,
                S::BtnText
                | S::WindowText
                | S::MenuText
                | S::InfoText
                | S::CaptionText
                | S::InactiveCaptionText => 0xFFFFFF,
                S::BtnShadow
                | S::BtnHighlight
                | S::WindowFrame
                | S::ActiveBorder
                | S::InactiveBorder
                | S::DkShadow3D
                | S::Light3D => 0xFFFFFF,
                _ => 0x000000,
            };
            st.set_color(
                *s,
                Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
            );
        }
        st
    }

    /// Sets theme `theme` ("light", "dark", "hc") on `app`.
    pub fn theme(app: &mut App, theme: &str) {
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                ccl::visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(hc_black_style());
                assert!(app.set_style("HC Test Black"));
                ccl::visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                ccl::visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
    }

    /// A contact sheet: `cells` (label, control, focused) in a column on
    /// the form color, written as `name-theme.png`.
    pub fn sheet(app: &App, name: &str, theme: &str, cells: &[(&str, ComponentId, bool)]) {
        let label_w = 120;
        let lw = label_w
            + cells
                .iter()
                .map(|c| app.control(c.1).unwrap().ctl().width())
                .max()
                .unwrap_or(0)
            + 24;
        let heights: Vec<i32> = cells
            .iter()
            .map(|c| app.control(c.1).unwrap().ctl().height() + 16)
            .collect();
        let lh = heights.iter().sum::<i32>() + 8;
        ccl::visuals::set_motion_override(Some(false));
        let img = render(lw, lh, 192, |c| {
            c.fill_rect(Rect::new(0, 0, lw, lh), Color::FORM);
            let font = Font::default();
            let mut y = 8;
            for ((label, id, focused), h) in cells.iter().zip(&heights) {
                c.text_out(Point::new(6, y + 4), label, &font, Color::WINDOW_TEXT);
                ccl::visuals::set_focus_cues_for_paint(true);
                paint_control(app, *id, c, Point::new(label_w, y), *focused);
                y += h;
            }
        });
        std::fs::write(dir().join(format!("{name}-{theme}.png")), img.save_png()).unwrap();
    }

    /// Back to the defaults after a sheet.
    pub fn reset() {
        ccl::visuals::set_high_contrast_override(None);
        ccl::visuals::set_motion_override(None);
    }
}
