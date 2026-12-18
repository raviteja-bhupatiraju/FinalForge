//! `EmptyState` (feature `empty-state`): the centered layout, text
//! wrapping, the action button (mouse, keys, a linked action),
//! accessibility and streaming.  `empty_state_render` (ignored) draws it
//! at 192 DPI.

use std::cell::Cell;
use std::rc::Rc;

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
use ccl::emptystate::{EmptyState, wrap_text};
use ccl::graphics::{Canvas, Image};
use ccl::prelude::*;
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(600, 500);
    f
}

fn empty(app: &mut App, f: ComponentId) -> Handle<EmptyState> {
    let e = app.create_control::<EmptyState>(Some(f), f);
    app[e].ctl_mut().set_bounds(10, 10, 360, 280);
    app[e].ctl_mut().set_name("Empty1");
    app[e].set_title("No messages");
    app[e].set_text("When someone writes to you, their messages show up here.");
    app[e].set_action_caption("Write a message");
    e
}

#[test]
fn empty_state_centres_its_parts() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let e = empty(&mut app, f.id());
    let l = app[e].layout(app.metrics(), &Font::default());
    let b = l.button.unwrap();
    assert!(!l.icon.is_empty());
    assert!(
        l.icon.bottom <= l.title[0].0.top
            && l.title.last().unwrap().0.bottom <= l.text[0].0.top
            && l.text.last().unwrap().0.bottom <= b.top
    );
    assert!(
        (l.icon.left + l.icon.right - 360).abs() <= 1 && (b.left + b.right - 360).abs() <= 1,
        "centered across"
    );
    let (top, bottom) = (l.icon.top, b.bottom);
    assert!(
        (top - (280 - bottom)).abs() <= 1,
        "centered down: {top} / {}",
        280 - bottom
    );
    // No caption, no button; a short control drops the icon.
    app[e].set_action_caption("");
    assert!(
        app[e]
            .layout(app.metrics(), &Font::default())
            .button
            .is_none()
    );
    app[e].ctl_mut().set_bounds(10, 10, 360, 70);
    assert!(
        app[e]
            .layout(app.metrics(), &Font::default())
            .icon
            .is_empty()
    );
}

/// `name|color` draws the icon in that color.
#[test]
fn empty_state_icon_takes_a_colour() {
    thread_local! {
        static SEEN: std::cell::RefCell<Vec<(String, Color)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn provider(_: &mut dyn Canvas, name: &str, _: Rect, color: Color) -> bool {
        SEEN.with(|s| s.borrow_mut().push((name.to_string(), color)));
        true
    }
    let mut app = pixel_app();
    let f = form(&mut app);
    let e = empty(&mut app, f.id());
    app[e].set_icon_name("inbox|clAccent");
    ccl::iconhook::set_icon_provider(Some(provider));
    let mut rec = ccl::graphics::RecordingCanvas::default();
    let info = app.paint_info(e.id()).unwrap();
    app.control(e.id())
        .unwrap()
        .paint_with_app(&app, &mut rec, &info);
    // A hex color, and the color given when there is none.
    let mut rec = ccl::graphics::RecordingCanvas::default();
    assert!(ccl::iconhook::draw_icon(
        &mut rec,
        "star | #E0A000",
        Rect::new(0, 0, 48, 48),
        Color::GRAY_TEXT
    ));
    assert!(ccl::iconhook::draw_icon(
        &mut rec,
        "star",
        Rect::new(0, 0, 48, 48),
        Color::GRAY_TEXT
    ));
    ccl::iconhook::set_icon_provider(None);
    let seen = SEEN.with(|s| s.borrow().clone());
    assert_eq!(
        seen,
        vec![
            ("inbox".to_string(), Color::ACCENT),
            ("star".to_string(), Color::Rgb(0xE0, 0xA0, 0x00)),
            ("star".to_string(), Color::GRAY_TEXT)
        ]
    );
}

#[test]
fn empty_state_wraps_text() {
    let app = pixel_app();
    let m = app.metrics();
    let font = Font::default();
    let w = m.text_width("aaaa bbbb", &font);
    assert_eq!(
        wrap_text(m, "aaaa bbbb cccc dddd", &font, w),
        ["aaaa bbbb", "cccc dddd"]
    );
    assert_eq!(wrap_text(m, "one\ntwo", &font, 1000), ["one", "two"]);
    assert_eq!(
        wrap_text(m, "averyveryverylongword x", &font, 10),
        ["averyveryverylongword", "x"]
    );
}

#[test]
fn empty_state_button_acts() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let e = empty(&mut app, f.id());
    app.show_form(f.id());
    let fired = Rc::new(Cell::new(0));
    let c = fired.clone();
    app[e].on_action.set(move |_, _, _| c.set(c.get() + 1));
    let b = app[e].button_rect(&app).unwrap();
    app.click_at(f.id(), Point::new(10 + b.left + 4, 10 + b.top + 4));
    assert_eq!(fired.get(), 1);
    // A click beside the button does nothing.
    app.click_at(f.id(), Point::new(14, 14));
    assert_eq!(fired.get(), 1);
    app.set_focus(e.id());
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    app.key_down(VirtualKey::SPACE, ShiftState::empty());
    assert_eq!(fired.get(), 3);
    // `Click` from code presses it too.
    app.click(e.id());
    assert_eq!(fired.get(), 4);
    app[e].set_action_caption("");
    assert!(!app.control(e.id()).unwrap().can_focus());
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(fired.get(), 4);
}

#[test]
fn empty_state_runs_its_action() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let e = empty(&mut app, f.id());
    app[e].set_action_caption("");
    let a = app.create::<Action>(Some(f.id()));
    app[a].set_caption("&Import files");
    let ran = Rc::new(Cell::new(0));
    let r = ran.clone();
    app[a].on_execute.set(move |_, _, _| r.set(r.get() + 1));
    app.set_action(e.id(), Some(a.id()));
    app.show_form(f.id());
    app.pump(1);
    assert_eq!(
        app[e].button_caption(),
        "Import files",
        "the action's caption"
    );
    assert!(
        app[e]
            .layout(app.metrics(), &Font::default())
            .button
            .is_some()
    );
    assert!(
        app.with_taken_as::<EmptyState, _>(e.id(), |app, x| x.activate(app))
            .unwrap()
    );
    assert_eq!(ran.get(), 1);
    app[a].set_enabled(false);
    app.pump(1);
    assert!(!app[e].button_enabled());
    assert!(
        !app.with_taken_as::<EmptyState, _>(e.id(), |app, x| x.activate(app))
            .unwrap()
    );
    assert_eq!(ran.get(), 1);
}

#[test]
fn empty_state_tells_screen_readers() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let e = empty(&mut app, f.id());
    app.show_form(f.id());
    let fired = Rc::new(Cell::new(0));
    let c = fired.clone();
    app[e].on_action.set(move |_, _, _| c.set(c.get() + 1));
    let tree = build_control_tree(&app, e.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(
        (n.info.role, n.info.name.as_str()),
        (R::Grouping, "No messages")
    );
    assert!(n.info.description.starts_with("When someone"));
    let items = tree.children_of(tree.root);
    assert_eq!(
        items
            .iter()
            .map(|i| (i.info.role, i.info.name.as_str()))
            .collect::<Vec<_>>(),
        [(R::PushButton, "Write a message")]
    );
    assert!(perform_action(
        &mut app,
        e.id(),
        items[0].item,
        &AccessAction::Click
    ));
    assert_eq!(fired.get(), 1);
}

#[test]
fn empty_state_streams() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let e = empty(&mut app, f.id());
    app[e].set_icon_name("search");
    let mut img = Image::new(4, 3);
    img.set_pixel(1, 1, 0xFF11_2233);
    app[e].set_picture(Some(img.clone()));
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("Title = 'No messages'")
            && text.contains("ActionCaption = 'Write a message'")
            && text.contains("IconName = 'search'")
            && text.contains("Picture.Data"),
        "{text}"
    );
    let f2 = app.create::<Form>(None);
    let r = ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let e2 = app.find::<EmptyState>(f2.id(), "Empty1").unwrap();
    assert_eq!(
        (app[e2].title(), app[e2].icon_name()),
        ("No messages", "search")
    );
    assert_eq!(app[e2].picture().map(|p| p.pixel(1, 1)), Some(0xFF11_2233));
    // The defaults: a sensible title and text out of the box.
    let d = app.create_control::<EmptyState>(Some(f.id()), f.id());
    assert!(
        !app[d].title().is_empty() && !app[d].text().is_empty() && app[d].icon_name() == "inbox"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn empty_state_render() {
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        render::theme(&mut app, theme);
        let f = form(&mut app);
        let a = empty(&mut app, f.id());
        app[a].ctl_mut().set_bounds(0, 0, 360, 260);
        let b = empty(&mut app, f.id());
        app[b].ctl_mut().set_bounds(0, 0, 360, 260);
        app[b].set_icon_name("search");
        app[b].set_title("No results for \u{201c}quarterly\u{201d}");
        app[b].set_text("Check the spelling or try other words.");
        app[b].set_action_caption("Clear the search");
        let c = empty(&mut app, f.id());
        app[c].ctl_mut().set_bounds(0, 0, 360, 200);
        app[c].set_action_caption("");
        app[c].set_icon_name("folder|clAccent");
        app[c].set_title("This folder is empty");
        app.show_form(f.id());
        // Hover on the first button (at once: no fade).
        ccl::visuals::set_motion_override(Some(false));
        let br = app[a].button_rect(&app).unwrap();
        app.dispatch(a.id(), Message::MouseEnter);
        app.dispatch(
            a.id(),
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x: br.left + 4,
                y: br.top + 4,
            }),
        );
        render::sheet(
            &app,
            "empty-state",
            theme,
            &[
                ("hover", a.id(), false),
                ("focus", b.id(), true),
                ("no button", c.id(), false),
            ],
        );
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
