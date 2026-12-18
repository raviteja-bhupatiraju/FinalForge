//! The professional templates of New Items (Templates page): Splash
//! Screen, About Box, Modern Wizard, Settings Dialog (added to a project)
//! and Modern Main Window (a project).  Each generates, lists itself in
//! `main.rs` and `Cargo.toml`, and its forms load headless and behave.
//!
//! `templates_pro_projects_compile` runs `cargo check` on what they make
//! (`#[ignore = "external"]`; `CARGO_TARGET_DIR` is used when set,
//! `CCL_TEMPLATES_DIR` keeps the projects).  `templates_pro_shots` draws
//! every form at 192 DPI, light and dark, off-screen with GDI:
//! `CCL_SHOTS=<dir> cargo test -p final-forge --test suite templates_pro_shots -- --ignored`.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use final_forge::designer::templates_pro::{self, ProTemplate};
use final_forge::designer::wizards::{self, Wizard};

/// A scratch folder for `name` (emptied).
fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("CCL_TEMPLATES_DIR").map_or_else(
        || std::env::temp_dir().join(format!("ccl-templates-pro-{}", std::process::id())),
        PathBuf::from,
    );
    let dir = base.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A new Application project (File > New Items > Application) in `dir`.
fn application(dir: &Path) {
    let rfm = final_forge::designer::codegen::create_project(dir, "Form1").unwrap();
    std::fs::write(&rfm, "object Form1: Form\n  Left = 200\n  Top = 120\n  Width = 480\n  Height = 360\n  Caption = 'Form1'\nend\n").unwrap();
}

/// The project with all four forms added.
fn project_with_all_forms(name: &str) -> PathBuf {
    let dir = scratch(name);
    application(&dir);
    for t in [
        ProTemplate::SplashScreen,
        ProTemplate::AboutBox,
        ProTemplate::ModernWizard,
        ProTemplate::SettingsDialog,
    ] {
        let rfm = wizards::add_unit_to_project(&dir, Wizard::Pro(t))
            .unwrap_or_else(|e| panic!("{t:?}: {e}"));
        assert!(rfm.is_file(), "{t:?}");
    }
    dir
}

/// Loads a form file as the designer does: the root and its warnings.
fn load(app: &mut App, rfm: &Path) -> ComponentId {
    let text = std::fs::read_to_string(rfm).unwrap();
    let r = ccl::rfm::load(app, &text).unwrap_or_else(|e| panic!("{}: {e}", rfm.display()));
    assert!(
        r.warnings.iter().all(|w| w.contains("is not registered")),
        "{}: {:?}",
        rfm.display(),
        r.warnings
    );
    r.root.unwrap()
}

fn read(p: impl AsRef<Path>) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn templates_pro_are_on_the_templates_page() {
    final_forge::register_languages();
    let pro: Vec<Wizard> = Wizard::all()
        .into_iter()
        .filter(|w| matches!(w, Wizard::Pro(_)))
        .collect();
    assert_eq!(pro.len(), 5);
    for w in &pro {
        assert_eq!(Wizard::PAGES[w.page()], "Templates", "{w:?}");
        assert!(!w.description().is_empty());
        assert_eq!(w.glyph_class(), "Form");
    }
    assert!(Wizard::Pro(ProTemplate::ModernMainWindow).makes_project());
    assert_eq!(
        Wizard::Pro(ProTemplate::ModernMainWindow).key(),
        Some("modern_main_window")
    );
    for t in [
        ProTemplate::SplashScreen,
        ProTemplate::AboutBox,
        ProTemplate::ModernWizard,
        ProTemplate::SettingsDialog,
    ] {
        assert!(
            !Wizard::Pro(t).makes_project(),
            "{t:?} adds to the open project"
        );
        assert_eq!(Wizard::Pro(t).key(), None);
    }
    // Before the Rust project templates on their page.
    let page: Vec<Wizard> = Wizard::all()
        .into_iter()
        .filter(|w| w.page() == 1)
        .collect();
    assert!(
        matches!(page[0], Wizard::Pro(ProTemplate::ModernMainWindow)),
        "{:?}",
        page[0]
    );
}

#[test]
fn templates_pro_reads_the_project() {
    final_forge::register_languages();
    let dir = scratch("info");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"photo-tidy\"\nversion = \"2.3.1\"\nauthors = [\"Ada Lovelace\", \"Charles Babbage\"]\ndescription = \"Sorts photos.\"\n\n[dependencies]\nccl = { path = \"C:/code/RustStudio\", default-features = false }\n",
    )
    .unwrap();
    let info = templates_pro::project_info(&dir);
    assert_eq!(info.title, "Photo Tidy");
    assert_eq!(info.version, "2.3.1");
    assert_eq!(info.authors, "Ada Lovelace, Charles Babbage");
    assert_eq!(info.description, "Sorts photos.");
    assert_eq!(
        info.credits,
        vec![("ccl".to_string(), "0.1.0".to_string(), "MIT".to_string())]
    );
    assert_eq!(templates_pro::title_of("my_app-two"), "My App Two");
}

#[test]
fn templates_pro_forms_are_added_to_the_project() {
    final_forge::register_languages();
    let dir = project_with_all_forms("forms");
    let src = dir.join("src");
    let main = read(src.join("main.rs"));
    for (module, form) in [
        ("splash_screen", "SplashForm"),
        ("about_box", "AboutBox"),
        ("wizard_dialog", "WizardDialog"),
        ("settings_dialog", "SettingsDialog"),
    ] {
        assert!(main.contains(&format!("mod {module};")), "{main}");
        assert!(
            main.contains(&format!("{module}::register(&mut app.methods);")),
            "{main}"
        );
        // Made when they are needed, not at start-up.
        assert!(
            !main.contains(&format!("{module}::{form}::create(&mut app)")),
            "{main}"
        );
        let code = read(src.join(format!("{module}.rs")));
        assert!(
            code.contains(&format!("pub {form} in \"{module}.rfm\"")),
            "{code}"
        );
    }
    // The splash screen shows before the forms are made, after its registration.
    let show = main
        .find("splash_screen::SplashForm::show_splash(&mut app);")
        .expect("show_splash");
    assert!(
        show > main
            .find("splash_screen::register(&mut app.methods);")
            .unwrap()
    );
    assert!(show < main.find("// rust-studio: forms").unwrap());
    assert!(
        main.find("unit1::Form1::create(&mut app)").unwrap() > show,
        "{main}"
    );
    // The features the forms use.
    let manifest = read(dir.join("Cargo.toml"));
    for f in [
        "stepper",
        "cardpanel",
        "pagelist",
        "settings",
        "empty-state",
        "markuplabel",
        "toggleswitch",
        "animation",
        "icons",
    ] {
        assert!(manifest.contains(&format!("\"{f}\"")), "{f}: {manifest}");
    }
    assert!(main.contains("ccl::icons::use_icons("), "{main}");
    // The program's name and version are in the forms and read in code.
    let splash = read(src.join("splash_screen.rfm"));
    assert!(splash.contains("Version 0.1.0"), "{splash}");
    assert!(read(src.join("about_box.rs")).contains("env!(\"CARGO_PKG_VERSION\")"));
    // Once only.
    let again = wizards::add_unit_to_project(&dir, Wizard::Pro(ProTemplate::AboutBox));
    assert!(again.is_err());
    assert_eq!(
        read(src.join("main.rs")).matches("mod about_box;").count(),
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn templates_pro_forms_load_headless() {
    final_forge::register_languages();
    let dir = project_with_all_forms("load");
    let src = dir.join("src");
    let mut app = App::headless();
    // Splash: borderless, on top, the brand, a progress bar and two timers.
    let splash = load(&mut app, &src.join("splash_screen.rfm"));
    let f = app.get::<Form>(splash).unwrap();
    assert_eq!(f.form.border_style(), FormBorderStyle::None);
    assert_eq!(f.form.form_style(), FormStyle::StayOnTop);
    assert!(app.find_component(splash, "Brand").is_some());
    assert!(app.find_component(splash, "Progress").is_some());
    let fade = app.find_component(splash, "FadeTimer").unwrap();
    assert!(
        !app.get::<ccl::extctrls::Timer>(fade).unwrap().enabled(),
        "the splash starts its timers itself"
    );
    // About: the credits list has CCL.
    let about = load(&mut app, &src.join("about_box.rfm"));
    let list = app.find_component(about, "CreditsList").unwrap();
    let lv = app.get::<ccl::comctrls::ListView>(list).unwrap();
    assert_eq!(lv.columns().count(), 3);
    assert!(
        lv.items().iter().any(|i| i.caption == "ccl"),
        "{:?}",
        lv.items()
    );
    // Wizard: four steps beside four pages that slide.
    let wizard = load(&mut app, &src.join("wizard_dialog.rfm"));
    let steps = app.find_component(wizard, "Steps").unwrap();
    assert_eq!(
        app.get::<ccl::stepper::Stepper>(steps)
            .unwrap()
            .step_count(),
        4
    );
    let pages = app.find_component(wizard, "Pages").unwrap();
    let cp = app.get::<ccl::cardpanel::CardPanel>(pages).unwrap();
    assert_eq!(cp.page_count(&app), 4);
    assert_eq!(cp.transition(), ccl::transition::Transition::SlideLeft);
    // Settings: the tree lists the four pages.
    let settings = load(&mut app, &src.join("settings_dialog.rfm"));
    let tree = app.find_component(settings, "CategoryTree").unwrap();
    let tv = app.get::<ccl::comctrls::TreeView>(tree);
    assert_eq!(tv.unwrap().items().count(), 4);
    let pl = app.find_component(settings, "Pages").unwrap();
    assert_eq!(
        app.get::<ccl::pagelist::PageList>(pl)
            .unwrap()
            .page_count(&app),
        4
    );
    assert!(app.find_component(settings, "AppSettings1").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn templates_pro_main_window_project() {
    final_forge::register_languages();
    let dir = scratch("main-window");
    let rfm = templates_pro::create_project(ProTemplate::ModernMainWindow, &dir).unwrap();
    let src = dir.join("src");
    assert_eq!(rfm, src.join("main_form.rfm"));
    let main = read(src.join("main.rs"));
    assert!(
        main.contains("main_form::MainForm::create(&mut app)"),
        "{main}"
    );
    assert!(
        main.contains("mod about_box;") && main.contains("mod settings_dialog;"),
        "{main}"
    );
    assert_eq!(
        final_forge::lang::rust::style::style_of(&main).as_deref(),
        Some("System"),
        "follows the desktop: {main}"
    );
    let manifest = read(dir.join("Cargo.toml"));
    for f in [
        "splitview",
        "cardpanel",
        "styles-bundled",
        "settings",
        "icons",
        "animation",
    ] {
        assert!(manifest.contains(&format!("\"{f}\"")), "{f}: {manifest}");
    }
    let text = read(&rfm);
    assert!(text.contains("Backdrop = bdMica"), "{text}");
    assert!(text.contains("TitleBarTheme = tbSystem"), "{text}");
    let mut app = App::headless();
    let root = load(&mut app, &rfm);
    for name in [
        "CommandBar",
        "NavPane",
        "Content",
        "StatusBar1",
        "HomeButton",
        "SettingsButton",
        "RecentList",
        "DocumentsEmpty",
    ] {
        assert!(app.find_component(root, name).is_some(), "{name}");
    }
    load(&mut app, &src.join("about_box.rfm"));
    load(&mut app, &src.join("settings_dialog.rfm"));
    // It is a project: New Items makes it, the assistant finds it by name.
    assert!(
        Wizard::all()
            .into_iter()
            .any(|w| w.key() == Some("modern_main_window"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `cargo check` of what the templates make: an application with the
/// four forms, and the Modern Main Window project.
#[test]
#[ignore = "external"]
fn templates_pro_projects_compile() {
    final_forge::register_languages();
    let forms = project_with_all_forms("check-forms");
    let window = scratch("check-window");
    templates_pro::create_project(ProTemplate::ModernMainWindow, &window).unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::env::temp_dir().join("ccl-templates-pro-target"),
        PathBuf::from,
    );
    let mut failed = Vec::new();
    for dir in [&forms, &window] {
        let out = std::process::Command::new("cargo")
            .args(["check", "--quiet", "--message-format", "short"])
            .current_dir(dir)
            .env("CARGO_TARGET_DIR", &target)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        if !out.status.success() || stderr.contains("warning") {
            failed.push(format!("{}:\n{stderr}", dir.display()));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
    if std::env::var_os("CCL_TEMPLATES_DIR").is_none() {
        let _ = std::fs::remove_dir_all(&forms);
        let _ = std::fs::remove_dir_all(&window);
    }
}

#[cfg(windows)]
mod shots {
    use super::*;
    use ccl::graphics::{Canvas, Image};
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

    /// A frame round the client area, like the window's (the captures are
    /// of the client area only: no title bar).
    fn framed(img: Image, dark: bool) -> Image {
        let mut out = img.clone();
        let edge = if dark { 0xFF3C_3C3C } else { 0xFFC8_C8C8 };
        let (w, h) = (out.width, out.height);
        for x in 0..w {
            out.pixels[x as usize] = edge;
            out.pixels[((h - 1) * w + x) as usize] = edge;
        }
        for y in 0..h {
            out.pixels[(y * w) as usize] = edge;
            out.pixels[(y * w + w - 1) as usize] = edge;
        }
        out
    }

    #[test]
    #[ignore = "tool: writes template pictures into $CCL_SHOTS"]
    fn templates_pro_shots() {
        final_forge::register_languages();
        let Ok(out) = std::env::var("CCL_SHOTS") else {
            return;
        };
        std::fs::create_dir_all(&out).unwrap();
        ccl::visuals::set_motion_override(Some(false));
        ccl::icons::register_all();
        let forms = project_with_all_forms("shots-forms");
        let window = scratch("shots-window");
        templates_pro::create_project(ProTemplate::ModernMainWindow, &window).unwrap();
        let shots: [(&str, PathBuf, &[&str]); 5] = [
            ("main-window", window.join("src").join("main_form.rfm"), &[]),
            ("splash", forms.join("src").join("splash_screen.rfm"), &[]),
            ("about", forms.join("src").join("about_box.rfm"), &[]),
            (
                "wizard",
                forms.join("src").join("wizard_dialog.rfm"),
                &["NameEdit=Ada Lovelace", "EmailEdit=ada@example"],
            ),
            (
                "settings",
                forms.join("src").join("settings_dialog.rfm"),
                &[],
            ),
        ];
        for theme in ["light", "dark"] {
            for (name, rfm, edits) in &shots {
                let mut app = App::new(Box::new(NoGui::pixel()));
                ccl::styles::bundled::register_all();
                assert!(app.set_style(if theme == "dark" {
                    "Windows11 Dark"
                } else {
                    "Windows11 Light"
                }));
                let text = std::fs::read_to_string(rfm).unwrap();
                let root = ccl::rfm::load(&mut app, &text).unwrap().root.unwrap();
                for e in edits.iter() {
                    let (n, v) = e.split_once('=').unwrap();
                    let id = app.find_component(root, n).unwrap();
                    app.get_mut::<ccl::stdctrls::Edit>(id).unwrap().set_text(v);
                }
                if *name == "wizard" {
                    // The second field fails its check: the error shows.
                    let err = app.find_component(root, "ErrorLabel").unwrap();
                    app.control_mut(err)
                        .unwrap()
                        .ctl_mut()
                        .set_caption("Enter an email address like ada@example.com.");
                    let red = if theme == "dark" {
                        Color::Rgb(0xFF, 0x99, 0xA4)
                    } else {
                        Color::Rgb(0xC4, 0x2B, 0x1C)
                    };
                    let c = app.control_mut(err).unwrap();
                    let font = Font {
                        color: red,
                        ..c.ctl().font().clone()
                    };
                    c.ctl_mut().set_font(font);
                }
                if *name == "splash" {
                    let p = app.find_component(root, "Progress").unwrap();
                    app.get_mut::<ccl::extctrls::ProgressBar>(p)
                        .unwrap()
                        .set_position(62);
                    let l = app.find_component(root, "StatusLabel").unwrap();
                    app.control_mut(l)
                        .unwrap()
                        .ctl_mut()
                        .set_caption("Loading settings\u{2026}");
                }
                if *name == "settings" {
                    let pl = app.find_component(root, "Pages").unwrap();
                    let page = app.find_component(root, "AppearancePage").unwrap();
                    app.with_taken_as::<ccl::pagelist::PageList, _>(pl, |app, p| {
                        p.select(app, Some(page))
                    });
                    let tree = app.find_component(root, "CategoryTree").unwrap();
                    let _ = tree;
                    let t = app.find_component(root, "PageTitle").unwrap();
                    app.control_mut(t)
                        .unwrap()
                        .ctl_mut()
                        .set_caption("Appearance");
                }
                app.show_form(root);
                app.sync();
                if *name == "settings" {
                    let tree = app.find_component(root, "CategoryTree").unwrap();
                    let node = app
                        .get::<ccl::comctrls::TreeView>(tree)
                        .unwrap()
                        .items()
                        .roots()
                        .get(1)
                        .copied();
                    app.with_taken_as::<ccl::comctrls::TreeView, _>(tree, |app, t| {
                        t.select(app, node)
                    });
                }
                app.sync();
                let size = app.control(root).unwrap().ctl().bounds();
                let img = render(size.width(), size.height(), 192, |c| {
                    paint_control(&app, root, c, Point::new(0, 0))
                });
                let img = framed(img, theme == "dark");
                std::fs::write(format!("{out}/template-{name}-{theme}.png"), img.save_png())
                    .unwrap();
            }
        }
        ccl::visuals::set_motion_override(None);
        let _ = std::fs::remove_dir_all(&forms);
        let _ = std::fs::remove_dir_all(&window);
    }
}
