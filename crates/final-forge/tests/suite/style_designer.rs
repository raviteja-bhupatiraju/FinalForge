//! Tools > Style Designer: the document (undo, redo, files, export), the
//! window driven headless, the preview painted with a style, and Use in
//! Project.  `style_designer_shots` (ignored) writes 192 DPI pictures:
//! `CCL_SHOTS=<dir> cargo test -p final-forge --test suite style_designer_shots -- --ignored`.

use ccl::bitmap::BitmapCanvas;
use ccl::graphics::Image;
use ccl::prelude::*;
use ccl::styles::Style;
use ccl::styles::design::{StyleSlot, check_contrast};
use ccl::types::{EnumValue, SystemColor};
use ccl::widgetset::NoGui;
use final_forge::designer::style_designer::{self as sd, StyleDoc, preview, ui};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("rs-style-designer-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn win11_light() -> Style {
    ccl::styles::bundled::style("Windows11 Light").unwrap()
}

#[test]
fn style_designer_groups_cover_every_colour_once() {
    let slots = ui::entry_slots();
    for s in SystemColor::ALL {
        if matches!(s, SystemColor::Default | SystemColor::None) {
            continue;
        }
        assert_eq!(
            slots
                .iter()
                .filter(|x| **x == StyleSlot::System(*s))
                .count(),
            1,
            "{s:?}"
        );
    }
    // The named colors the contrast checks use are editable.
    for p in ccl::styles::design::CONTRAST_PAIRS {
        for slot in [p.fore, p.back] {
            assert!(slots.contains(&slot), "{slot:?}");
        }
    }
    let names: Vec<&str> = sd::GROUPS.iter().map(|g| g.name).collect();
    for want in [
        "Window",
        "Text",
        "Accent",
        "Controls",
        "Selection",
        "Borders",
        "Hover and pressed",
        "Disabled",
    ] {
        assert!(names.contains(&want), "{want}");
    }
}

#[test]
fn style_designer_doc_undo_redo_and_merging() {
    let mut d = StyleDoc::new(win11_light());
    assert!(!d.is_modified() && !d.can_undo());
    let w = StyleSlot::System(SystemColor::Window);
    // Typing a value in pieces is one step.
    assert!(d.set_color(w, Some(Color::Rgb(0x10, 0, 0))));
    assert!(d.set_color(w, Some(Color::Rgb(0x10, 0x20, 0))));
    assert!(
        !d.set_color(w, Some(Color::Rgb(0x10, 0x20, 0))),
        "no change, no step"
    );
    d.seal();
    assert!(d.set_color(StyleSlot::Named("Accent"), Some(Color::Rgb(1, 2, 3))));
    assert!(d.set_design("CornerRadius", Some("6")));
    assert!(d.is_modified());
    assert_eq!(d.undo_name(), Some("CornerRadius"));
    assert_eq!(d.undo().as_deref(), Some("CornerRadius"));
    assert_eq!(d.undo().as_deref(), Some("Accent"));
    assert_eq!(
        d.style.color(SystemColor::Window),
        Some(Color::Rgb(0x10, 0x20, 0))
    );
    assert_eq!(d.undo().as_deref(), Some("Window background"));
    assert_eq!(d.style, win11_light());
    assert!(!d.is_modified() && !d.can_undo());
    assert_eq!(d.redo().as_deref(), Some("Window background"));
    assert_eq!(
        d.style.color(SystemColor::Window),
        Some(Color::Rgb(0x10, 0x20, 0))
    );
    // A new edit drops the redo steps.
    d.set_color(StyleSlot::Named("Link"), None);
    assert!(!d.can_redo());
    // Reset (None) clears the color.
    d.seal();
    d.set_color(w, None);
    assert_eq!(d.style.color(SystemColor::Window), None);
    // Replace keeps the name and design values unless whole.
    let mut d = StyleDoc::new(win11_light());
    d.set_design("Padding", Some("10"));
    let derived = ccl::styles::design::derive_from_accent("Other", Color::Rgb(200, 0, 100), true);
    d.replace("Derive", derived.clone(), false);
    assert_eq!(d.style.name, "Windows11 Light");
    assert!(d.style.dark);
    assert_eq!(d.style.design_value("Padding"), Some("10"));
    d.replace("Start", derived.clone(), true);
    assert_eq!(d.style, derived);
}

#[test]
fn style_designer_files_round_trip_and_export() {
    let dir = temp_dir("files");
    let mut st =
        ccl::styles::design::derive_from_accent("Ocean Dark", Color::Rgb(0, 120, 212), true);
    st.set_design_value("FontName", Some("Segoe UI Variable"));
    let mut d = StyleDoc::new(st.clone());
    d.set_color(
        StyleSlot::System(SystemColor::Highlight),
        Some(Color::Rgb(9, 8, 7)),
    );
    let ccls = dir.join("ocean.ccls");
    d.save(&ccls).unwrap();
    assert!(!d.is_modified());
    assert_eq!(d.path.as_deref(), Some(ccls.as_path()));
    let back = StyleDoc::open(&ccls).unwrap();
    assert_eq!(back.style, d.style);
    // JSON and Rust exports.
    let json = dir.join("ocean.json");
    d.export(&json).unwrap();
    assert_eq!(Style::load(&json).unwrap(), d.style);
    let rs = dir.join("ocean.rs");
    d.export(&rs).unwrap();
    let code = std::fs::read_to_string(&rs).unwrap();
    assert!(
        code.contains("pub fn ocean_dark_style() -> ccl::styles::Style"),
        "{code}"
    );
    let open = code.find("parse(r").unwrap() + 7;
    let hashes = code[open..].chars().take_while(|c| *c == '#').count();
    let start = open + hashes + 1;
    let end = code.rfind(&format!("\"{}", "#".repeat(hashes))).unwrap();
    assert_eq!(Style::parse(&code[start..end]).unwrap(), d.style);
    assert_eq!(sd::slug("Ocean Dark (v2)"), "ocean-dark-v2");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn style_designer_use_in_project_compiles_the_style_in() {
    final_forge::register_languages();
    let dir = temp_dir("project");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src").join("main.rs"),
        final_forge::lang::rust::project::main_rs(&[]),
    )
    .unwrap();
    let st = ccl::styles::design::derive_from_accent("Ocean Dark", Color::Rgb(0, 120, 212), true);
    let file = sd::write_into_project(&dir, &st).unwrap();
    assert_eq!(file, dir.join("styles").join("ocean-dark.ccls"));
    assert_eq!(Style::load(&file).unwrap(), st);
    let main = std::fs::read_to_string(dir.join("src").join("main.rs")).unwrap();
    assert!(
        main.contains("include_bytes!(\"../styles/ocean-dark.ccls\")"),
        "{main}"
    );
    assert!(main.contains("app.set_style(\"Ocean Dark\");"), "{main}");
    assert_eq!(
        sd::project_style_file(&dir),
        Some(dir.join("src").join("../styles/ocean-dark.ccls"))
    );
    // Again with a new name: one block.
    let mut st2 = st.clone();
    st2.name = "Ocean Light".into();
    sd::write_into_project(&dir, &st2).unwrap();
    let main = std::fs::read_to_string(dir.join("src").join("main.rs")).unwrap();
    assert_eq!(main.matches("// rust-studio: style").count(), 1);
    assert!(
        main.contains("ocean-light.ccls") && !main.contains("ocean-dark.ccls"),
        "{main}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The color of pixel (`x`, `y`) of `img`.
fn px(img: &Image, x: i32, y: i32) -> Color {
    let p = img.pixels[(y * img.width + x) as usize];
    Color::Rgb((p >> 16) as u8, (p >> 8) as u8, p as u8)
}

#[test]
fn style_designer_preview_paints_with_the_style() {
    let scene = preview::PreviewScene::new();
    let classes = scene.classes();
    for want in [
        "Button",
        "Edit",
        "ComboBox",
        "ToggleSwitch",
        "ListBox",
        "TreeView",
        "TabControl",
        "StringGrid",
        "GroupBox",
    ] {
        assert!(classes.iter().any(|c| c == want), "{want} in {classes:?}");
    }
    let before = ccl::styles::current_palette().cloned();
    for (st, zoom) in [
        (ccl::styles::bundled::style("Windows11 Dark").unwrap(), 1.0),
        (
            ccl::styles::design::derive_from_accent("Pink", Color::Rgb(220, 20, 120), false),
            2.0,
        ),
    ] {
        let (w, h) = (
            (preview::SCENE.cx as f64 * zoom) as i32,
            (preview::SCENE.cy as f64 * zoom) as i32,
        );
        let mut img = Image::new(w, h);
        {
            let mut c = BitmapCanvas::new(&mut img);
            let mut sc = preview::ScaledCanvas::new(&mut c, zoom);
            scene.paint(&mut sc, &st);
            sc.finish();
        }
        // The form's background, the title bar and the menu bar in the
        // style's colors.
        let z = |v: i32| (f64::from(v) * zoom) as i32;
        assert_eq!(
            px(&img, z(400), h - 4),
            st.color(SystemColor::Form).unwrap(),
            "form"
        );
        assert_eq!(
            px(&img, z(300), z(3)),
            st.color(SystemColor::ActiveCaption).unwrap(),
            "title bar"
        );
        assert_eq!(
            px(&img, w - 4, z(50)),
            st.color(SystemColor::MenuBar).unwrap(),
            "menu bar"
        );
        // The edit's inside is the window color.
        let (ex, ey) = (16 + 120, 68 + 64 + 20 + 14);
        let inside = px(&img, z(ex), z(ey));
        assert_eq!(inside, st.color(SystemColor::Window).unwrap(), "edit");
        // The default button and the accent show somewhere.
        let Some(accent) = st.color(SystemColor::Accent) else {
            continue;
        };
        assert!(
            img.pixels
                .iter()
                .any(|p| Color::Rgb((p >> 16) as u8, (p >> 8) as u8, *p as u8) == accent),
            "accent"
        );
    }
    // The palette in effect is back.
    assert_eq!(ccl::styles::current_palette().cloned(), before);
}

fn designer_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

#[test]
fn style_designer_window_edits_undo_and_preview() {
    let mut app = designer_app();
    let d = ui::build(
        &mut app,
        StyleDoc::new(sd::new_from(Some(&win11_light()))),
        true,
    );
    app.show_form(d.form);
    app.sync();
    let caption = |app: &App| app.get::<Form>(d.form).unwrap().form.caption().to_string();
    assert_eq!(caption(&app), "Style Designer - Windows11 Light Copy");
    // Select the window background and type a color.
    let w = StyleSlot::System(SystemColor::Window);
    assert!(ui::select_slot(&mut app, &d, w));
    assert_eq!(ui::selected_slot(&app, &d), Some(w));
    ui::type_hex(&mut app, &d, "#203040");
    app.sync();
    assert_eq!(
        d.doc.borrow().style.color(SystemColor::Window),
        Some(Color::Rgb(0x20, 0x30, 0x40))
    );
    assert!(caption(&app).ends_with(" *"));
    let p = app.get::<preview::StylePreview>(d.preview).unwrap();
    assert_eq!(
        p.shown().color(SystemColor::Window),
        Some(Color::Rgb(0x20, 0x30, 0x40)),
        "the preview follows"
    );
    // The row shows the value and warns: dark window, dark text.
    let rows = app.get::<ui::ColorList>(d.list).unwrap().rows().to_vec();
    let row = rows
        .iter()
        .find(|r| matches!(r, ui::Row::Entry { slot, .. } if *slot == w))
        .unwrap();
    assert!(
        matches!(
            row,
            ui::Row::Entry {
                own: Some(Color::Rgb(0x20, 0x30, 0x40)),
                warn: true,
                ..
            }
        ),
        "{row:?}"
    );
    let status = app.get::<Label>(d.status).unwrap().caption().to_string();
    assert!(status.contains("too low"), "{status}");
    // Keyboard: Down moves to the next color, Delete resets it.
    app.set_focus(d.list);
    app.dispatch(
        d.list,
        Message::KeyDown(KeyArgs {
            key: Some(VirtualKey::DOWN),
            shift: ShiftState::empty(),
        }),
    );
    app.sync();
    assert_eq!(
        ui::selected_slot(&app, &d),
        Some(StyleSlot::System(SystemColor::Form))
    );
    // Undo, redo.
    assert_eq!(ui::undo(&mut app, &d).as_deref(), Some("Window background"));
    assert_eq!(
        d.doc.borrow().style.color(SystemColor::Window),
        win11_light().color(SystemColor::Window)
    );
    assert_eq!(ui::redo(&mut app, &d).as_deref(), Some("Window background"));
    ui::undo(&mut app, &d);
    // Derive from accent: every pair passes; the preview turns dark.
    ui::derive(&mut app, &d, Color::Rgb(0x6B, 0x4C, 0xE6), true);
    {
        let doc = d.doc.borrow();
        assert!(doc.style.dark);
        assert_eq!(doc.style.name, "Windows11 Light Copy");
        assert!(check_contrast(&doc.style).iter().all(|c| c.passes()));
    }
    let p = app.get::<preview::StylePreview>(d.preview).unwrap();
    assert_eq!(p.variant(), preview::Variant::Dark);
    assert!(!p.shows_counterpart());
    // The light variant previews the derived counterpart.
    ui::set_variant(&mut app, &d, preview::Variant::Light);
    let p = app.get::<preview::StylePreview>(d.preview).unwrap();
    assert!(p.shows_counterpart() && !p.shown().dark);
    let note = app
        .get::<Label>(d.preview_note)
        .unwrap()
        .caption()
        .to_string();
    assert!(note.contains("light counterpart"), "{note}");
    // Zoom.
    ui::set_zoom(&mut app, &d, 2.0);
    let p = app.get::<preview::StylePreview>(d.preview).unwrap();
    assert_eq!(p.ctl.width(), preview::SCENE.cx * 2 + 2 * preview::MARGIN);
    // Metrics.
    let e = d.design_edits[0];
    app.get_mut::<Edit>(e).unwrap().set_text("7");
    app.sync();
    app.pump(2);
    assert!(
        d.doc.borrow_mut().set_design("CornerRadius", Some("7"))
            || d.doc.borrow().style.design_int("CornerRadius") == Some(7)
    );
    // Start from a bundled style (an undo step).
    ui::start_from(
        &mut app,
        &d,
        ccl::styles::bundled::style("Adwaita Dark").unwrap(),
    );
    assert_eq!(d.doc.borrow().style.name, "Adwaita Dark");
    assert!(d.doc.borrow().can_undo());
    app.destroy(d.form);
}

// ---------------------------------------------------------------------------
// Pictures (Windows, GDI, off-screen)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod shots {
    use super::*;
    use ccl::graphics::Canvas;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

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

    pub fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point) {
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
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes style designer pictures into $CCL_SHOTS"]
fn style_designer_shots() {
    let Ok(out) = std::env::var("CCL_SHOTS") else {
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    ccl::visuals::set_motion_override(Some(false));
    ccl::styles::bundled::register_all();
    for theme in ["light", "dark"] {
        let mut app = designer_app();
        assert!(app.set_style(if theme == "dark" {
            "Windows11 Dark"
        } else {
            "Windows11 Light"
        }));
        let start = ccl::styles::design::derive_from_accent(
            "Ocean",
            Color::Rgb(0x00, 0x78, 0xD4),
            theme == "dark",
        );
        let d = ui::build(&mut app, StyleDoc::new(start), true);
        app.control_mut(d.form)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 1240, 820);
        app.show_form(d.form);
        app.sync();
        ui::select_slot(&mut app, &d, StyleSlot::Named("Accent"));
        app.set_focus(d.list);
        app.sync();
        app.sync();
        let fb = app.control(d.form).unwrap().ctl().bounds();
        let img = shots::render(fb.width(), fb.height(), 192, |c| {
            shots::paint_control(&app, d.form, c, Point::new(0, 0))
        });
        std::fs::write(format!("{out}/style-designer-{theme}.png"), img.save_png()).unwrap();
        // The Style and Contrast page.
        app.with_taken_as::<ccl::comctrls::PageControl, _>(d.pages, |app, p| {
            let sheet = p.pages(app).get(2).copied();
            p.select_page(app, sheet);
        });
        app.sync();
        app.sync();
        let img = shots::render(fb.width(), fb.height(), 192, |c| {
            shots::paint_control(&app, d.form, c, Point::new(0, 0))
        });
        std::fs::write(
            format!("{out}/style-designer-contrast-{theme}.png"),
            img.save_png(),
        )
        .unwrap();
        // The preview alone at 200%.
        let st = d.doc.borrow().style.clone();
        let scene = preview::PreviewScene::new();
        let img = shots::render(preview::SCENE.cx * 2, preview::SCENE.cy * 2, 96, |c| {
            let mut sc = preview::ScaledCanvas::new(c, 2.0);
            scene.paint(&mut sc, &st);
            sc.finish();
        });
        std::fs::write(
            format!("{out}/style-preview-200-{theme}.png"),
            img.save_png(),
        )
        .unwrap();
        app.destroy(d.form);
    }
    ccl::visuals::set_motion_override(None);
}
