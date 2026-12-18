//! `LottieView`: the sample animation parsed by velato and rasterized by
//! CCL, played by the fake clock of `ccl::motion`, looping or completing,
//! holding off screen, and streamed.
//!
//! `media_lottie_render` (ignored) draws the sample at a few points of its
//! loop at 192 DPI: `set CCL_SHOTS=<dir>` and
//! `cargo test -p ccl --test suite --features lottie media_lottie_render -- --ignored`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::lottie::{Lottie, LottieView, SAMPLE_JSON};
use ccl::motion;
use ccl::prelude::*;
use ccl::visuals;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A shown form with a view of the sample, playing.
fn view() -> (App, Handle<Form>, Handle<LottieView>) {
    visuals::set_motion_override(Some(true));
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.show_form(f.id());
    let v = app.create_control::<LottieView>(Some(f.id()), f.id());
    app[v].set_animation(SAMPLE_JSON);
    (app, f, v)
}

fn argb(p: u32) -> (u8, u8, u8, u8) {
    ((p >> 24) as u8, (p >> 16) as u8, (p >> 8) as u8, p as u8)
}

#[test]
fn the_sample_parses() {
    let l = Lottie::parse(SAMPLE_JSON).unwrap();
    assert_eq!(l.size(), Size::new(120, 120));
    assert_eq!(l.frame_rate(), 60.0);
    assert_eq!(l.frames(), 0.0..60.0);
    assert!((l.duration() - 1.0).abs() < 1e-9);
    assert!(Lottie::parse("{\"not\": \"lottie\"}").is_err());
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let v = app.create_control::<LottieView>(Some(f.id()), f.id());
    app[v].set_animation("nonsense");
    assert!(app[v].error().is_some() && app[v].lottie().is_none());
}

#[test]
fn frames_are_drawn_with_their_colours() {
    let l = Lottie::parse(SAMPLE_JSON).unwrap();
    let img = l.render(0.0, 240, 240);
    // The center dot: the gradient's blue, opaque.
    let (a, r, g, b) = argb(img.pixel(120, 120));
    assert_eq!(a, 255);
    assert!(b > 150 && r < 80 && g > 60, "{:?}", (r, g, b));
    // The ring at the left (9 o'clock), outside the arc at frame 0: the faint track.
    let (a, ..) = argb(img.pixel(120 - 84, 120));
    assert!(a > 20 && a < 120, "track alpha {a}");
    // The arc at frame 0 runs from 3 o'clock to about half past four:
    // opaque accent blue there.
    let (a, r, g, b) = argb(img.pixel(120 + 73, 120 + 42));
    assert!(a > 200 && b > 150 && r < 40, "{:?}", (a, r, g, b));
    // Corners stay empty.
    assert_eq!(img.pixel(2, 2), 0);
    // Antialiased: the ring's edge has partly covered pixels.
    assert!(img.pixels.iter().any(|p| (1..200).contains(&(p >> 24))));
    // Another frame differs (the arc turns and grows).
    assert_ne!(l.render(30.0, 240, 240), img);
}

#[test]
fn it_plays_by_the_clock_and_loops() {
    let t0 = Instant::now();
    motion::set_fake_now(Some(t0));
    let (mut app, _f, v) = view();
    app.idle();
    assert!(app[v].playing(), "AutoPlay");
    motion::advance_fake(ms(500));
    app.idle();
    assert!((app[v].frame() - 30.0).abs() < 1e-6, "{}", app[v].frame());
    assert!((app[v].progress() - 0.5).abs() < 1e-6);
    // Past the end: round again.
    motion::advance_fake(ms(750));
    app.idle();
    assert!((app[v].frame() - 15.0).abs() < 1e-6, "{}", app[v].frame());
    // Twice as fast.
    app[v].set_speed(2.0);
    motion::advance_fake(ms(250));
    app.idle();
    assert!((app[v].frame() - 45.0).abs() < 1e-6, "{}", app[v].frame());
    motion::set_fake_now(None);
    visuals::set_motion_override(None);
}

#[test]
fn without_loop_it_completes() {
    motion::set_fake_now(Some(Instant::now()));
    let (mut app, _f, v) = view();
    app[v].set_looped(false);
    let done = Rc::new(Cell::new(0));
    let d = done.clone();
    app[v].on_complete.set(move |_, _, _| d.set(d.get() + 1));
    app.idle();
    for _ in 0..30 {
        motion::advance_fake(ms(100));
        app.idle();
    }
    assert_eq!(done.get(), 1);
    assert!(!app[v].playing());
    assert_eq!(app[v].frame(), 60.0);
    // Play again: from the start.
    app[v].play();
    app.idle();
    motion::advance_fake(ms(100));
    app.idle();
    assert!((app[v].frame() - 6.0).abs() < 1e-6, "{}", app[v].frame());
    motion::set_fake_now(None);
    visuals::set_motion_override(None);
}

#[test]
fn pause_stop_and_off_screen() {
    motion::set_fake_now(Some(Instant::now()));
    let (mut app, _f, v) = view();
    app.idle();
    motion::advance_fake(ms(100));
    app.idle();
    app[v].pause();
    motion::advance_fake(ms(300));
    app.idle();
    assert!((app[v].frame() - 6.0).abs() < 1e-6);
    app[v].play();
    app.idle();
    // Hidden: holds and asks for no frames.
    app[v].ctl.set_visible(false);
    app.idle();
    let _ = motion::take_requested_frame();
    for _ in 0..5 {
        motion::advance_fake(ms(100));
        app.idle();
    }
    assert!((app[v].frame() - 6.0).abs() < 1e-6, "{}", app[v].frame());
    assert_eq!(motion::take_requested_frame(), None);
    app[v].ctl.set_visible(true);
    app.idle();
    assert!(motion::take_requested_frame().is_some());
    motion::advance_fake(ms(100));
    app.idle();
    assert!((app[v].frame() - 12.0).abs() < 1e-6, "{}", app[v].frame());
    app[v].stop();
    assert_eq!(app[v].frame(), 0.0);
    assert!(!app[v].playing());
    motion::set_fake_now(None);
    visuals::set_motion_override(None);
}

#[test]
fn reduced_motion_keeps_auto_play_still() {
    visuals::set_motion_override(Some(false));
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.show_form(f.id());
    let v = app.create_control::<LottieView>(Some(f.id()), f.id());
    app[v].set_animation(SAMPLE_JSON);
    app.idle();
    assert!(!app[v].playing());
    app[v].play();
    app.idle();
    assert!(app[v].playing(), "the program may still play it");
    visuals::set_motion_override(None);
}

#[test]
fn it_streams() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let v = app.create_control::<LottieView>(Some(f.id()), f.id());
    app[v].base_mut().set_name("Lottie1");
    app[v].set_animation(SAMPLE_JSON);
    app[v].set_looped(false);
    app[v].set_speed(1.5);
    let out = ccl::rfm::write(&app, f);
    let mut app2 = App::headless();
    app2.classes.register::<LottieView>();
    let r = ccl::rfm::load(&mut app2, &out).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let v2 = app2.find::<LottieView>(r.root.unwrap(), "Lottie1").unwrap();
    assert_eq!(app2[v2].animation(), SAMPLE_JSON);
    assert!(!app2[v2].looped());
    assert_eq!(app2[v2].speed(), 1.5);
    assert!(app2[v2].lottie().is_some());
}

#[test]
fn screen_readers_hear_an_animation() {
    let (mut app, f, v) = view();
    // Building the tree registers what the classes tell.
    assert!(ccl::access::tree::build_tree(&app, f.id()).is_some());
    let info = ccl::access::accessible_info(&app, v.id()).unwrap();
    assert_eq!(info.role, ccl::access::AccessibleRole::Animation);
    assert_eq!(info.name, "Animation");
    assert_eq!(info.value.as_deref(), Some("Paused"));
    app.idle();
    let info = ccl::access::accessible_info(&app, v.id()).unwrap();
    assert_eq!(info.value.as_deref(), Some("Playing"));
    visuals::set_motion_override(None);
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI)
// ---------------------------------------------------------------------------

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn media_lottie_render() {
    use ccl::graphics::Image;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    let dir = std::env::var("CCL_SHOTS").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("ccl-shots-f4")
            .to_string_lossy()
            .into_owned()
    });
    std::fs::create_dir_all(&dir).unwrap();
    ccl::styles::bundled::register_all();
    for theme in ["light", "dark"] {
        let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
        ccl::styles::bundled::register_all();
        app.set_style(if theme == "dark" {
            "Windows11 Dark"
        } else {
            "Native"
        });
        let f = app.create_form::<Form>();
        let v = app.create_control::<LottieView>(Some(f.id()), f.id());
        app[v].ctl.set_bounds(0, 0, 96, 96);
        app[v].set_animation(SAMPLE_JSON);
        let metrics = GdiMetrics::with_dpi(192);
        let (lw, lh) = (4 * 112, 112);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        let img = unsafe {
            use ccl::widgetsets::win32::ffi::*;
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
                let canvas: &mut dyn ccl::graphics::Canvas = &mut c;
                canvas.fill_rect(Rect::new(0, 0, lw, lh), Color::FORM);
                for (n, p) in [0.0, 0.25, 0.5, 0.75].into_iter().enumerate() {
                    app[v].set_progress(p);
                    let pi = app.paint_info(v.id()).unwrap();
                    canvas.set_origin(Point::new(8 + n as i32 * 112, 8));
                    app.control(v.id())
                        .unwrap()
                        .paint_with_app(&app, canvas, &pi);
                    canvas.set_origin(Point::default());
                }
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
        };
        std::fs::write(format!("{dir}/lottie-{theme}-192.png"), img.save_png()).unwrap();
    }
}
