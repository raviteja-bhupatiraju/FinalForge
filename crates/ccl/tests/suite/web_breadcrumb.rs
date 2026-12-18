//! `Breadcrumb` (feature `breadcrumb`): the path and its items, layout
//! and the "…" overflow menu, clicks and keys, automatic navigation, a
//! binding on `Path`, accessibility and streaming.  `breadcrumb_render`
//! (ignored) draws it at 192 DPI.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
use ccl::breadcrumb::{Breadcrumb, CrumbPart};
use ccl::prelude::*;
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(700, 300);
    f
}

fn crumb(app: &mut App, f: ComponentId, path: &str, width: i32) -> Handle<Breadcrumb> {
    let b = app.create_control::<Breadcrumb>(Some(f), f);
    app[b].ctl_mut().set_bounds(10, 10, width, 28);
    app[b].ctl_mut().set_name("Breadcrumb1");
    app[b].set_path(path);
    b
}

fn parts(app: &App, b: Handle<Breadcrumb>) -> Vec<CrumbPart> {
    app[b].layout(app.metrics(), &Font::default())
}

/// The center of item `i`'s part (form coordinates), if shown.
fn item_at(app: &App, b: Handle<Breadcrumb>, i: usize) -> Option<Point> {
    let bb = app[b].ctl().bounds();
    parts(app, b).into_iter().find_map(|p| match p {
        CrumbPart::Item(j, r, _) if j == i => Some(Point::new(
            bb.left + r.left + r.width() / 2,
            bb.top + r.top + r.height() / 2,
        )),
        _ => None,
    })
}

#[test]
fn breadcrumb_path_and_items_are_one() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = crumb(&mut app, f.id(), "Home/Documents//CCL", 600);
    let caps: Vec<&str> = app[b].items().iter().map(|i| i.caption.as_str()).collect();
    assert_eq!(
        caps,
        ["Home", "Documents", "CCL"],
        "empty parts are left out"
    );
    assert_eq!(app[b].path(), "Home/Documents/CCL");
    app[b].set_path_delimiter("\\");
    assert_eq!(app[b].path(), "Home\\Documents\\CCL");
    app[b].set_path("C:\\Users\\Ada");
    assert_eq!(app[b].items().len(), 3);
    assert_eq!(
        app[b].get_prop("Path"),
        Some(Value::Str("C:\\Users\\Ada".into()))
    );
    app[b].set_prop("Path", Value::Str("D:\\x".into())).unwrap();
    assert_eq!(app[b].items().get(1).unwrap().caption, "x");
}

#[test]
fn breadcrumb_shows_all_items_when_wide_and_folds_the_middle_when_narrow() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = crumb(
        &mut app,
        f.id(),
        "Home/Documents/Projects/Reports/Quarterly/Summary",
        680,
    );
    let p = parts(&app, b);
    assert!(
        p.iter().all(|x| !matches!(x, CrumbPart::Overflow(..))),
        "everything fits: {p:?}"
    );
    assert_eq!(
        p.iter()
            .filter(|x| matches!(x, CrumbPart::Separator(_)))
            .count(),
        5
    );
    // Separators sit between the items, left to right.
    let rects: Vec<Rect> = p
        .iter()
        .map(|x| match x {
            CrumbPart::Item(_, r, _) | CrumbPart::Overflow(r, _) | CrumbPart::Separator(r) => *r,
        })
        .collect();
    assert!(rects.windows(2).all(|w| w[0].right <= w[1].left));
    app[b].ctl_mut().set_bounds(10, 10, 260, 28);
    let p = parts(&app, b);
    let hidden = app[b].hidden_items(&app);
    assert!(!hidden.is_empty(), "{p:?}");
    assert!(
        matches!(p[0], CrumbPart::Item(0, ..)),
        "the first item stays: {p:?}"
    );
    assert!(
        matches!(p.last(), Some(CrumbPart::Item(5, ..))),
        "the last item stays: {p:?}"
    );
    assert!(!hidden.contains(&0) && !hidden.contains(&5));
    assert!(
        p.iter()
            .all(|x| x.hit_rect().is_none_or(|r| r.right <= 260)),
        "nothing past the edge: {p:?}"
    );
}

#[test]
fn breadcrumb_clicks_and_navigates() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = crumb(&mut app, f.id(), "Home/Documents/CCL", 600);
    app.show_form(f.id());
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app[b]
        .on_item_click
        .set(move |_, _, a| l.borrow_mut().push(format!("click {}", a.index)));
    let l = log.clone();
    app[b].on_change.set(move |_, s, _| {
        l.borrow_mut()
            .push(format!("change {:?}", s.get_prop("Path").unwrap()))
    });
    app.click_at(f.id(), item_at(&app, b, 1).unwrap());
    assert_eq!(*log.borrow(), ["click 1"]);
    assert_eq!(
        app[b].path(),
        "Home/Documents/CCL",
        "no AutoNavigate: the path stays"
    );
    app[b].set_auto_navigate(true);
    app.click_at(f.id(), item_at(&app, b, 1).unwrap());
    assert_eq!(app[b].path(), "Home/Documents");
    assert_eq!(log.borrow()[2], "change Str(\"Home/Documents\")");
    // The last item (the current place) changes nothing.
    log.borrow_mut().clear();
    app.click_at(f.id(), item_at(&app, b, 1).unwrap());
    assert_eq!(*log.borrow(), ["click 1"]);
}

#[test]
fn breadcrumb_overflow_menu_lists_the_hidden_items() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = crumb(
        &mut app,
        f.id(),
        "Home/Documents/Projects/Reports/Quarterly/Summary",
        250,
    );
    app.show_form(f.id());
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let c = clicked.clone();
    app[b]
        .on_item_click
        .set(move |_, _, a| c.borrow_mut().push(a.index));
    let hidden = app[b].hidden_items(&app);
    let menu = app
        .with_taken_as::<Breadcrumb, _>(b.id(), |app, x| x.build_overflow_menu(app))
        .flatten()
        .unwrap();
    let entries = app.menu_entries(menu);
    let caps: Vec<&str> = entries.iter().map(|e| e.caption.as_str()).collect();
    let want: Vec<&str> = hidden
        .iter()
        .map(|i| {
            [
                "Home",
                "Documents",
                "Projects",
                "Reports",
                "Quarterly",
                "Summary",
            ][*i]
        })
        .collect();
    assert_eq!(caps, want);
    // The menu is nobody's: the form does not stream it.
    assert!(!ccl::rfm::write(&app, f.id()).contains("PopupMenu"));
    app.menu_click(entries[0].id);
    assert_eq!(*clicked.borrow(), [hidden[0] as i32]);
    // A click on the "…" shows it (here the widgetset chooses nothing).
    let dots = app[b]
        .layout(app.metrics(), &Font::default())
        .into_iter()
        .find_map(|p| {
            if let CrumbPart::Overflow(r, _) = p {
                Some(r)
            } else {
                None
            }
        })
        .unwrap();
    app.click_at(f.id(), Point::new(10 + dots.left + 2, 10 + dots.top + 5));
    assert_eq!(clicked.borrow().len(), 1);
}

#[test]
fn breadcrumb_keys_move_over_the_items() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = crumb(&mut app, f.id(), "Home/Documents/CCL", 600);
    app.show_form(f.id());
    app.set_focus(b.id());
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let c = clicked.clone();
    app[b]
        .on_item_click
        .set(move |_, _, a| c.borrow_mut().push(a.index));
    assert_eq!(
        app[b].focused_part(3),
        2,
        "the focus starts on the current item"
    );
    app.key_down(VirtualKey::LEFT, ShiftState::empty());
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    app.key_down(VirtualKey::HOME, ShiftState::empty());
    app.key_down(VirtualKey::SPACE, ShiftState::empty());
    app.key_down(VirtualKey::END, ShiftState::empty());
    app.key_down(VirtualKey::RIGHT, ShiftState::empty());
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(*clicked.borrow(), [1, 0, 2]);
}

#[test]
fn breadcrumb_path_binds() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let text = "object Form1: Form
  Width = 600
  Height = 200
  object PathEdit: Edit
    Text = 'Home/Music'
  end
  object Crumb: Breadcrumb
    Top = 40
    Width = 500
    Height = 28
  end
  object PathBinding: Binding
    Source = PathEdit
    SourcePath = 'Text'
    Target = Crumb
    TargetProperty = 'Path'
  end
end
";
    let r = ccl::rfm::load_into(&mut app, f, text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f.id());
    app.idle();
    let b = app.find::<Breadcrumb>(f.id(), "Crumb").unwrap();
    let e = app.find::<Edit>(f.id(), "PathEdit").unwrap();
    assert_eq!(app[b].items().len(), 2);
    app[e].set_text("Home/Music/Jazz");
    app.idle();
    assert_eq!(app[b].path(), "Home/Music/Jazz");
    // Two-way: navigating writes the path back.
    app[b].set_auto_navigate(true);
    app.with_taken_as::<Breadcrumb, _>(b.id(), |app, x| x.click_item(app, 0));
    app.idle();
    assert_eq!(app[e].text(), "Home");
}

#[test]
fn breadcrumb_tells_screen_readers_its_links() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = crumb(&mut app, f.id(), "Home/Documents/CCL", 600);
    app.show_form(f.id());
    let tree = build_control_tree(&app, b.id()).unwrap();
    let root = tree.get(tree.root).unwrap();
    assert_eq!(
        (root.info.role, root.info.value.as_deref()),
        (R::ToolBar, Some("Home/Documents/CCL"))
    );
    let items = tree.children_of(tree.root);
    let got: Vec<(R, &str, bool)> = items
        .iter()
        .map(|i| (i.info.role, i.info.name.as_str(), i.info.states.selected))
        .collect();
    assert_eq!(
        got,
        [
            (R::Link, "Home", false),
            (R::Link, "Documents", false),
            (R::Link, "CCL", true)
        ]
    );
    app[b].set_auto_navigate(true);
    assert!(perform_action(
        &mut app,
        b.id(),
        items[0].item,
        &AccessAction::Click
    ));
    assert_eq!(app[b].path(), "Home");
}

#[test]
fn breadcrumb_streams() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = crumb(&mut app, f.id(), "Home/Documents", 400);
    app[b].items_mut().get_mut(0).unwrap().hint = "Start here".into();
    app[b].set_auto_navigate(true);
    app[b].set_path_delimiter(" > ");
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("Caption = 'Documents'")
            && text.contains("Hint = 'Start here'")
            && text.contains("AutoNavigate = True")
            && text.contains("PathDelimiter = ' > '"),
        "{text}"
    );
    let f2 = app.create::<Form>(None);
    let r = ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let b2 = app.find::<Breadcrumb>(f2.id(), "Breadcrumb1").unwrap();
    assert_eq!(app[b2].path(), "Home > Documents");
    assert!(app[b2].auto_navigate());
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn breadcrumb_render() {
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        render::theme(&mut app, theme);
        let f = form(&mut app);
        let a = crumb(&mut app, f.id(), "Home/Documents/Projects/CCL", 420);
        app[a].ctl_mut().set_bounds(0, 0, 420, 28);
        let b = crumb(&mut app, f.id(), "Home/Documents/Projects/CCL", 420);
        app[b].ctl_mut().set_bounds(0, 0, 420, 28);
        let c = crumb(
            &mut app,
            f.id(),
            "Home/Documents/Projects/Reports/Quarterly/Summary",
            300,
        );
        app[c].ctl_mut().set_bounds(0, 0, 300, 28);
        let d = crumb(&mut app, f.id(), "Home/Documents/CCL", 300);
        app[d].ctl_mut().set_bounds(0, 0, 300, 28);
        app[d].ctl_mut().set_enabled(false);
        // Hover on the second item of `a` (at once: no fade).
        ccl::visuals::set_motion_override(Some(false));
        app.show_form(f.id());
        let p = app[a].layout(app.metrics(), &Font::default());
        if let Some(CrumbPart::Item(_, r, _)) = p.get(2) {
            app.dispatch(a.id(), Message::MouseEnter);
            app.dispatch(
                a.id(),
                Message::MouseMove(MouseMoveArgs {
                    shift: ShiftState::empty(),
                    x: r.left + 4,
                    y: 10,
                }),
            );
        }
        render::sheet(
            &app,
            "breadcrumb",
            theme,
            &[
                ("hover", a.id(), false),
                ("focus", b.id(), true),
                ("overflow", c.id(), false),
                ("disabled", d.id(), false),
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
