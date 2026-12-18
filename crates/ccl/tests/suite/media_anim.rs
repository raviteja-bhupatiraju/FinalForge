//! Animated pictures: GIF, APNG and WebP frames, delays and loop counts,
//! and the `Image` control playing them by the fake clock of
//! `ccl::motion` (no sleeping): loops, pause and play, stop, nothing
//! moving off screen.
//!
//! `media_anim_render` (ignored) draws an animation's frames at 192 DPI:
//! `cargo test -p ccl --test suite media_anim_render -- --ignored`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::extctrls::ImageControl;
use ccl::graphics::Image;
use ccl::motion;
use ccl::picture::{self, Frame, ImageFormat};
use ccl::prelude::*;

const RED: u32 = 0xFFFF_0000;
const GREEN: u32 = 0xFF00_FF00;
const BLUE: u32 = 0xFF00_00FF;

/// Three 8 x 8 frames of one color each.
fn frames(delays: [u32; 3]) -> Vec<Frame> {
    [RED, GREEN, BLUE]
        .into_iter()
        .zip(delays)
        .map(|(c, d)| Frame {
            image: Image::filled(8, 8, c),
            delay_ms: d,
        })
        .collect()
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A shown form with an `Image` playing `bytes`.
fn playing(bytes: &[u8]) -> (App, Handle<Form>, Handle<ImageControl>) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.show_form(f.id());
    let i = app.create_control::<ImageControl>(Some(f.id()), f.id());
    app[i].set_picture(Some(picture::decode(bytes).unwrap()));
    app[i].set_animate(true);
    (app, f, i)
}

#[test]
fn gif_frames_delays_and_loops() {
    let gif = ccl::codecs::gif::encode_animation(&frames([100, 50, 200]), 3);
    let a = picture::decode_animation(&gif).unwrap();
    assert_eq!(
        a.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
        [100, 50, 200]
    );
    assert_eq!(a.loops, 3);
    assert_eq!(
        a.frames[1].image.pixel(3, 3) & 0xFFFF_FF00,
        GREEN & 0xFFFF_FF00
    );
    let forever = ccl::codecs::gif::encode_animation(&frames([100, 100, 100]), 0);
    assert_eq!(picture::decode_animation(&forever).unwrap().loops, 0);
}

#[test]
fn apng_frames_delays_and_loops() {
    let png = ccl::codecs::png::encode_apng(&frames([40, 80, 120]), 2);
    assert_eq!(picture::sniff(&png), Some(ImageFormat::Png));
    let a = picture::decode_animation(&png).unwrap();
    assert_eq!(a.frames.len(), 3);
    assert_eq!(
        a.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
        [40, 80, 120]
    );
    assert_eq!(a.loops, 2);
    assert_eq!(a.frames[2].image.pixel(0, 0), BLUE);
    // The still picture is the first frame.
    assert_eq!(picture::decode(&png).unwrap().pixel(4, 4), RED);
    let p = picture::Picture::from_image(picture::decode(&png).unwrap());
    assert!(p.is_animated());
    assert_eq!(p.loop_count(), 2);
    // A still PNG is no animation.
    assert!(picture::decode_animation(&Image::filled(2, 2, RED).save_png()).is_none());
}

#[cfg(feature = "image-webp")]
#[test]
fn webp_frames_delays_and_loops() {
    let webp = ccl::codecs::webp::encode_animation(&frames([30, 60, 90]), 5);
    assert_eq!(picture::sniff(&webp), Some(ImageFormat::WebP));
    let a = picture::decode_animation(&webp).unwrap();
    assert_eq!(
        a.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
        [30, 60, 90]
    );
    assert_eq!(a.loops, 5);
    assert_eq!(a.frames[1].image.pixel(7, 7), GREEN);
    assert_eq!(picture::decode(&webp).unwrap().pixel(0, 0), RED);
}

#[test]
fn the_image_control_plays_by_the_clock() {
    let t0 = Instant::now();
    motion::set_fake_now(Some(t0));
    let (mut app, _f, i) = playing(&ccl::codecs::png::encode_apng(&frames([100, 50, 200]), 0));
    app.idle();
    assert!(app[i].playing());
    assert_eq!(app[i].frame_index(), 0);
    motion::advance_fake(ms(99));
    app.idle();
    assert_eq!(app[i].frame_index(), 0);
    motion::advance_fake(ms(1));
    app.idle();
    assert_eq!(app[i].frame_index(), 1);
    motion::advance_fake(ms(50));
    app.idle();
    assert_eq!(app[i].frame_index(), 2);
    // A late idle cycle catches up instead of slowing down.
    motion::advance_fake(ms(200 + 100 + 50));
    app.idle();
    assert_eq!(app[i].frame_index(), 2);
    motion::set_fake_now(None);
}

#[test]
fn loop_counts_end_with_on_animation_end() {
    motion::set_fake_now(Some(Instant::now()));
    let (mut app, _f, i) = playing(&ccl::codecs::gif::encode_animation(
        &frames([100, 100, 100]),
        2,
    ));
    assert_eq!(app[i].file_loop_count(), 2);
    let ended = Rc::new(Cell::new(0));
    let e = ended.clone();
    app[i]
        .on_animation_end
        .set(move |_, _, _| e.set(e.get() + 1));
    app.idle();
    for _ in 0..10 {
        motion::advance_fake(ms(100));
        app.idle();
    }
    assert_eq!(ended.get(), 1);
    assert!(!app[i].playing());
    assert_eq!(app[i].frame_index(), 2, "it stops on the last frame");
    // LoopCount overrides the file: -1 plays for ever.
    app[i].set_loop_count(-1);
    app[i].play();
    app.idle();
    for _ in 0..20 {
        motion::advance_fake(ms(100));
        app.idle();
    }
    assert!(app[i].playing());
    assert_eq!(ended.get(), 1);
    motion::set_fake_now(None);
}

#[test]
fn pause_play_and_stop() {
    motion::set_fake_now(Some(Instant::now()));
    let (mut app, _f, i) = playing(&ccl::codecs::png::encode_apng(&frames([100, 100, 100]), 0));
    app.idle();
    motion::advance_fake(ms(100));
    app.idle();
    assert_eq!(app[i].frame_index(), 1);
    app[i].pause();
    motion::advance_fake(ms(1000));
    app.idle();
    assert_eq!(app[i].frame_index(), 1, "paused");
    assert!(!app[i].playing());
    app[i].play();
    app.idle();
    motion::advance_fake(ms(100));
    app.idle();
    assert_eq!(app[i].frame_index(), 2);
    app[i].stop();
    assert_eq!(app[i].frame_index(), 0);
    motion::advance_fake(ms(500));
    app.idle();
    assert_eq!(app[i].frame_index(), 0, "stopped");
    motion::set_fake_now(None);
}

#[test]
fn off_screen_it_holds_and_asks_for_no_frames() {
    motion::set_fake_now(Some(Instant::now()));
    let (mut app, _f, i) = playing(&ccl::codecs::png::encode_apng(&frames([100, 100, 100]), 0));
    app.idle();
    motion::advance_fake(ms(100));
    app.idle();
    assert_eq!(app[i].frame_index(), 1);
    app[i].ctl.set_visible(false);
    // The next idle cycle finds it hidden.
    app.idle();
    let _ = motion::take_requested_frame();
    for _ in 0..5 {
        motion::advance_fake(ms(100));
        app.idle();
    }
    assert_eq!(app[i].frame_index(), 1, "hidden: no frames");
    assert!(!app[i].playing());
    assert_eq!(
        motion::take_requested_frame(),
        None,
        "and no wake-ups asked for"
    );
    // Shown again, it goes on from where it was.
    app[i].ctl.set_visible(true);
    app.idle();
    assert!(app[i].playing());
    assert!(motion::take_requested_frame().is_some());
    motion::advance_fake(ms(100));
    app.idle();
    assert_eq!(app[i].frame_index(), 2);
    motion::set_fake_now(None);
}

#[test]
fn a_minimized_form_holds_the_animation() {
    motion::set_fake_now(Some(Instant::now()));
    let (mut app, f, i) = playing(&ccl::codecs::png::encode_apng(&frames([100, 100, 100]), 0));
    app.idle();
    app[f].form.set_window_state(WindowState::Minimized);
    app.idle();
    motion::advance_fake(ms(300));
    app.idle();
    assert_eq!(app[i].frame_index(), 0);
    app[f].form.set_window_state(WindowState::Normal);
    app.idle();
    motion::advance_fake(ms(100));
    app.idle();
    assert_eq!(app[i].frame_index(), 1);
    motion::set_fake_now(None);
}

#[test]
fn loop_count_and_animate_stream() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let i = app.create_control::<ImageControl>(Some(f.id()), f.id());
    app[i].base_mut().set_name("Image1");
    app[i].set_picture(Some(
        picture::decode(&ccl::codecs::png::encode_apng(&frames([100, 100, 100]), 0)).unwrap(),
    ));
    app[i].set_animate(true);
    app[i].set_loop_count(3);
    let out = ccl::rfm::write(&app, f);
    assert!(out.contains("LoopCount = 3"), "{out}");
    let mut app2 = App::headless();
    let r = ccl::rfm::load(&mut app2, &out).unwrap();
    let i2 = app2
        .find::<ImageControl>(r.root.unwrap(), "Image1")
        .unwrap();
    assert_eq!(app2[i2].loop_count(), 3);
    assert!(app2[i2].animate());
    assert_eq!(
        app2[i2].frames().len(),
        3,
        "the APNG streams as itself and animates again"
    );
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI)
// ---------------------------------------------------------------------------

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn media_anim_render() {
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    let dir = std::env::var("CCL_SHOTS").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("ccl-shots-f4")
            .to_string_lossy()
            .into_owned()
    });
    std::fs::create_dir_all(&dir).unwrap();
    // A spinner: twelve frames of a dot going round.
    let fr: Vec<Frame> = (0..12)
        .map(|k| {
            let mut img = Image::new(48, 48);
            {
                let mut c = ccl::bitmap::BitmapCanvas::new(&mut img);
                let old = c.set_antialias(true);
                for j in 0..12 {
                    let a = std::f64::consts::TAU * j as f64 / 12.0;
                    let (x, y) = (24.0 + 16.0 * a.sin(), 24.0 - 16.0 * a.cos());
                    let behind = (k - j as i32).rem_euclid(12);
                    let color = if behind == 0 {
                        Color::Rgb(0, 120, 212)
                    } else {
                        Color::Rgb(200, 210, 225)
                    };
                    c.fill_path(
                        &[ccl::graphics::ellipse_path(
                            x - 4.0,
                            y - 4.0,
                            x + 4.0,
                            y + 4.0,
                        )],
                        color,
                        ccl::graphics::FillRule::NonZero,
                    );
                }
                c.set_antialias(old);
            }
            Frame {
                image: img,
                delay_ms: 80,
            }
        })
        .collect();
    let a = picture::decode_animation(&ccl::codecs::png::encode_apng(&fr, 0)).unwrap();
    let metrics = GdiMetrics::with_dpi(192);
    let img = render(&metrics, 3 * 64, 64, |c| {
        c.fill_rect(Rect::new(0, 0, 192, 64), Color::WINDOW);
        for (n, k) in [0usize, 4, 8].into_iter().enumerate() {
            let f = &a.frames[k].image;
            c.draw_image_ex(
                Rect::bounds(8 + n as i32 * 64, 8, 48, 48),
                f,
                Rect::new(0, 0, f.width, f.height),
                255,
                ccl::graphics::ImageFilter::Bilinear,
            );
        }
    });
    std::fs::write(format!("{dir}/anim-frames-192.png"), img.save_png()).unwrap();

    fn render(
        metrics: &GdiMetrics,
        lw: i32,
        lh: i32,
        paint: impl FnOnce(&mut dyn ccl::graphics::Canvas),
    ) -> Image {
        use ccl::widgetsets::win32::ffi::*;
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
                let mut c = GdiCanvas::new(dc, metrics);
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
}
