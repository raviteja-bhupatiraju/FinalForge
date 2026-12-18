//! Pictures of the gallery's Dashboard page and of the Icon Picker at
//! 192 DPI, light, dark and high contrast, drawn off-screen with GDI (no
//! window opens): `CCL_SHOTS=<dir> cargo test -p final-forge --test suite
//! dashboard_shots -- --ignored`.

#![cfg(windows)]

use ccl::graphics::{Canvas, Image};
use ccl::prelude::*;
use ccl::widgetset::NoGui;
use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
use ccl::widgetsets::win32::ffi::*;

/// Paints `paint` on a `lw` x `lh` (logical) bitmap at `dpi`.
fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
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

/// Paints control `id` and its visible children at `at`.
fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point) {
    let Some(ctl) = app.control(id) else { return };
    let Some(info) = app.paint_info(id) else {
        return;
    };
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
            );
        }
    }
    c.set_origin(Point::default());
    c.set_clip(clip);
    c.set_origin(o);
}

/// The high contrast black colors.
fn hc_black_style() -> ccl::styles::Style {
    use ccl::types::SystemColor as S;
    let mut st = ccl::styles::Style::new("HC Shot Black", true);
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

fn themed(app: &mut App, theme: &str) {
    ccl::styles::bundled::register_all();
    match theme {
        "dark" => {
            ccl::visuals::set_high_contrast_override(Some(false));
            assert!(app.set_style("Windows11 Dark"));
        }
        "hc" => {
            app.register_style(hc_black_style());
            assert!(app.set_style("HC Shot Black"));
            ccl::visuals::set_high_contrast_override(Some(true));
        }
        _ => {
            ccl::visuals::set_high_contrast_override(Some(false));
            assert!(app.set_style("Windows11 Light") || app.set_style("Native"));
        }
    }
}

#[test]
#[ignore = "tool: writes the dashboard pictures to CCL_SHOTS=<folder>"]
fn dashboard_shots() {
    final_forge::register_languages();
    let out = std::env::var("CCL_SHOTS").expect("set CCL_SHOTS=<folder>");
    std::fs::create_dir_all(&out).unwrap();
    ccl::visuals::set_motion_override(Some(false));
    ccl::icons::register_all();
    let dir = std::env::temp_dir().join(format!("ccl-dash-shots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rfm = final_forge::designer::gallery::gallery_sample(&dir).unwrap();
    let text = std::fs::read_to_string(&rfm).unwrap();
    for theme in ["light", "dark", "hc"] {
        let mut app = App::new(Box::new(NoGui::pixel()));
        themed(&mut app, theme);
        let report = ccl::rfm::load(&mut app, &text).unwrap();
        let root = report.root.unwrap();
        app.control_mut(root)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 1100, 760);
        // The page is in a category's tab (the gallery's tabs: categories, and the
        // pages of a category on the left).
        let pages = app.find_component(root, "Pages").unwrap();
        let tab = app.find_component(root, "CategoryTab6").unwrap();
        let sub = app.find_component(root, "SubPages6").unwrap();
        let page = app.find_component(root, "DashboardPage").unwrap();
        app.with_taken_as::<PageControl, _>(pages, |app, p| p.select_page(app, Some(tab)));
        app.with_taken_as::<PageControl, _>(sub, |app, p| p.select_page(app, Some(page)));
        app.show_form(root);
        app.sync();
        app.sync();
        let pc = app.control(page).unwrap().ctl().bounds();
        let (w, h) = (pc.width(), pc.height());
        let img = render(w, h, 192, |c| {
            paint_control(&app, page, c, Point::new(0, 0));
        });
        std::fs::write(format!("{out}/dashboard-{theme}.png"), img.save_png()).unwrap();
        // The frame: menu-less top with the tool bar's icons.
        let tb = app.find_component(root, "ToolBar1").unwrap();
        let tbb = app.control(tb).unwrap().ctl().bounds();
        let img = render(tbb.width().min(640), tbb.height(), 192, |c| {
            paint_control(&app, tb, c, Point::new(0, 0))
        });
        std::fs::write(format!("{out}/toolbar-{theme}.png"), img.save_png()).unwrap();

        // The Icon Picker.
        let p = final_forge::designer::icon_picker::build(
            &mut app,
            "Icon Picker - SpeedButton1.IconName",
            "bell|clAccent",
        );
        app.show_form(p.form);
        app.sync();
        app.get_mut::<ccl::searchbox::SearchBox>(p.search)
            .unwrap()
            .set_text("arrow");
        app.sync();
        app.sync();
        final_forge::designer::icon_picker::select_icon(&mut app, &p, "arrow-big-right");
        app.sync();
        let fb = app.control(p.form).unwrap().ctl().bounds();
        let img = render(fb.width(), fb.height(), 192, |c| {
            paint_control(&app, p.form, c, Point::new(0, 0))
        });
        std::fs::write(format!("{out}/icon-picker-{theme}.png"), img.save_png()).unwrap();
    }
    ccl::visuals::set_high_contrast_override(None);
    ccl::visuals::set_motion_override(None);
    let _ = std::fs::remove_dir_all(&dir);
}
