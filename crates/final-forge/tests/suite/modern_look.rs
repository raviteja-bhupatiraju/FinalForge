//! Modern window chrome in the designer: the form's `Backdrop`,
//! `TitleBarTheme`, `Corners`, `CaptionColor` and `BorderColor` in the
//! Object Inspector (enum pickers, editing, `.rfm`), and the designer's
//! preview of them on the drawn title bar.

use ccl::controls::PaintInfo;
use ccl::forms::{Backdrop, TitleBarTheme};
use ccl::prelude::*;
use final_forge::designer::{DesignHost, inspector};

#[test]
fn the_inspector_lists_and_edits_the_form_chrome() {
    let mut app = App::headless();
    let root = app.create_form::<Form>().id();
    let rows = inspector::rows(&app, root, false);
    for (name, value) in [
        ("Backdrop", "bdNone"),
        ("TitleBarTheme", "tbDefault"),
        ("Corners", "wcDefault"),
        ("CaptionColor", "clDefault"),
        ("BorderColor", "clDefault"),
    ] {
        let row = rows
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no {name} row"));
        assert_eq!(row.value, value, "{name}");
    }
    assert_eq!(
        inspector::kind_of(&app, root, "Backdrop"),
        Some(ccl::reflect::PropKind::Ident)
    );
    assert_eq!(
        inspector::kind_of(&app, root, "CaptionColor"),
        Some(ccl::reflect::PropKind::Color)
    );
    // The pickers' lists.
    let c = app.get::<Form>(root).unwrap();
    assert_eq!(
        c.enum_values("Backdrop").unwrap(),
        ["bdNone", "bdAuto", "bdMica", "bdMicaAlt", "bdAcrylic"]
    );
    assert_eq!(
        c.enum_values("TitleBarTheme").unwrap(),
        ["tbDefault", "tbSystem", "tbLight", "tbDark"]
    );
    assert_eq!(
        c.enum_values("Corners").unwrap(),
        ["wcDefault", "wcRound", "wcRoundSmall", "wcSquare"]
    );
    // Edited as text, as the inspector does.
    inspector::apply(&mut app, root, root, "Backdrop", "bdMica").unwrap();
    inspector::apply(&mut app, root, root, "TitleBarTheme", "tbDark").unwrap();
    inspector::apply(&mut app, root, root, "CaptionColor", "clAccent").unwrap();
    let fb = app.form(root).unwrap().form();
    assert_eq!(
        (fb.backdrop(), fb.title_bar_theme(), fb.caption_color()),
        (Backdrop::Mica, TitleBarTheme::Dark, Color::ACCENT)
    );
    let text = ccl::rfm::write(&app, root);
    assert!(
        text.contains("  Backdrop = bdMica\n")
            && text.contains("  TitleBarTheme = tbDark\n")
            && text.contains("  CaptionColor = clAccent\n"),
        "{text}"
    );
    // The color list offers clAccent.
    assert!(inspector::apply(&mut app, root, root, "BorderColor", "clAccent").is_ok());
}

/// The design host draws the designed form's title bar in its caption
/// color (with readable text), or dark for `tbDark`, and names the
/// backdrop the running program will show.
#[test]
fn the_design_host_previews_the_title_bar() {
    let mut app = App::headless();
    let outer = app.create_form::<Form>();
    app.control_mut(outer).unwrap().ctl_mut().set_size(800, 600);
    let host = app
        .create_control::<DesignHost>(Some(outer.id()), outer.id())
        .id();
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 700, 400);
    let root = app.create::<Form>(None);
    app.get_mut::<Form>(root)
        .unwrap()
        .form
        .ctl
        .set_bounds(24, 54, 520, 300);
    app.embed_form(root.id(), host);
    {
        let fb = &mut app.get_mut::<Form>(root).unwrap().form;
        fb.set_caption("Settings");
        fb.set_caption_color(Color::Rgb(0x10, 0x40, 0x80));
        fb.set_backdrop(Backdrop::Mica);
    }
    let caption_at = |app: &App| -> Vec<String> {
        // A pixel canvas (no character cell): the full title bar.
        let mut rec = ccl::graphics::RecordingCanvas::default();
        let info = PaintInfo {
            color: Color::BTN_FACE,
            font: Font::default(),
            enabled: true,
            focused: false,
            client: Rect::new(0, 0, 700, 400),
        };
        app.get::<DesignHost>(host)
            .unwrap()
            .paint_with_app(app, &mut rec, &info);
        rec.ops
    };
    let log = caption_at(&app);
    // The bar (24..544 wide, 30 high above the form) in the caption color.
    assert!(
        log.iter()
            .any(|l| l.starts_with("fill ") && l.ends_with("$00804010")),
        "{log:#?}"
    );
    // White title text on the dark blue bar, and the backdrop's note.
    assert!(
        log.iter()
            .any(|l| l.contains("\"Settings\"") && l.ends_with("clWhite")),
        "{log:#?}"
    );
    assert!(log.iter().any(|l| l.contains("Mica when run")), "{log:#?}");
    // tbDark without a caption color: the dark bar.
    {
        let fb = &mut app.get_mut::<Form>(root).unwrap().form;
        fb.set_caption_color(Color::DEFAULT);
        fb.set_backdrop(Backdrop::None);
        fb.set_title_bar_theme(TitleBarTheme::Dark);
    }
    let log = caption_at(&app);
    assert!(
        log.iter()
            .any(|l| l.starts_with("fill ") && l.ends_with("$00202020")),
        "{log:#?}"
    );
    assert!(!log.iter().any(|l| l.contains("when run")), "{log:#?}");

    // Pictures at 192 DPI (a 200 % screen), light and dark bars.
    #[cfg(windows)]
    if let Some(dir) = std::env::var_os("CCL_MODERN_LOOK_PNG") {
        let dir = std::path::PathBuf::from(dir);
        for (file, caption, theme, backdrop) in [
            (
                "designer-chrome-accent-192.png",
                Color::ACCENT,
                TitleBarTheme::Default,
                Backdrop::Mica,
            ),
            (
                "designer-chrome-dark-192.png",
                Color::DEFAULT,
                TitleBarTheme::Dark,
                Backdrop::MicaAlt,
            ),
            (
                "designer-chrome-light-192.png",
                Color::DEFAULT,
                TitleBarTheme::Light,
                Backdrop::None,
            ),
        ] {
            {
                let fb = &mut app.get_mut::<Form>(root).unwrap().form;
                fb.set_caption_color(caption);
                fb.set_title_bar_theme(theme);
                fb.set_backdrop(backdrop);
            }
            let png = final_forge::designer::uml::export::render_png(570, 100, Some(192), |c| {
                let info = PaintInfo {
                    color: Color::BTN_FACE,
                    font: Font::default(),
                    enabled: true,
                    focused: false,
                    client: Rect::new(0, 0, 570, 100),
                };
                app.get::<DesignHost>(host)
                    .unwrap()
                    .paint_with_app(&app, c, &info);
            })
            .unwrap();
            std::fs::write(dir.join(file), png).unwrap();
        }
    }
}
