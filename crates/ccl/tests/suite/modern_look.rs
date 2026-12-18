//! Modern window chrome: the form properties (`Backdrop`, `TitleBarTheme`,
//! `Corners`, `CaptionColor`, `BorderColor`) and `.rfm` streaming, the
//! `clAccent` color (resolution, the desktop's changes, high contrast),
//! and on Windows the DWM attributes a real (hidden) form gets.

use ccl::forms::{Backdrop, TitleBarTheme, WindowCorners};
use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::types::SystemColor;
use ccl::utils::SystemSettings;
use ccl::widgetset::InputEvent;
use ccl::widgetsets::text::TextWidgetset;

const CHROME_RFM: &str = "object LookForm: Form
  Caption = 'Look'
  Backdrop = bdMica
  TitleBarTheme = tbSystem
  Corners = wcRoundSmall
  CaptionColor = clAccent
  BorderColor = clNone
end
";

#[test]
fn chrome_properties_default_to_the_plain_window_and_are_not_written() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let fb = app.form(f).unwrap().form();
    assert_eq!(fb.backdrop(), Backdrop::None);
    assert_eq!(fb.title_bar_theme(), TitleBarTheme::Default);
    assert_eq!(fb.corners(), WindowCorners::Default);
    assert_eq!(fb.caption_color(), Color::DEFAULT);
    assert_eq!(fb.border_color(), Color::DEFAULT);
    assert!(!fb.has_custom_chrome());
    let text = ccl::rfm::write(&app, f.id());
    for p in [
        "Backdrop",
        "TitleBarTheme",
        "Corners",
        "CaptionColor",
        "BorderColor",
    ] {
        assert!(
            !text.contains(p),
            "{p} is written although it is the default:\n{text}"
        );
    }
}

#[test]
fn chrome_properties_stream_through_rfm() {
    let mut app = App::headless();
    let report = ccl::rfm::load(&mut app, CHROME_RFM).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let root = report.root.unwrap();
    let fb = app.form(root).unwrap().form();
    assert_eq!(fb.backdrop(), Backdrop::Mica);
    assert_eq!(fb.title_bar_theme(), TitleBarTheme::System);
    assert_eq!(fb.corners(), WindowCorners::RoundSmall);
    assert_eq!(fb.caption_color(), Color::ACCENT);
    assert_eq!(fb.border_color(), Color::NONE);
    assert!(fb.has_custom_chrome());
    let text = ccl::rfm::write(&app, root);
    assert_eq!(text, CHROME_RFM);

    // Through reflection, as the Object Inspector sets them.
    let mut app2 = App::headless();
    let f = app2.create_form::<Form>();
    let form = app2.get_mut::<Form>(f).unwrap();
    form.set_prop("Backdrop", Value::Ident("bdAcrylic".into()))
        .unwrap();
    form.set_prop("TitleBarTheme", Value::Ident("tbDark".into()))
        .unwrap();
    form.set_prop("Corners", Value::Ident("wcSquare".into()))
        .unwrap();
    form.set_prop("CaptionColor", Value::Color(Color::Rgb(0x40, 0x30, 0x20)))
        .unwrap();
    form.set_prop("BorderColor", Value::Color(Color::ACCENT))
        .unwrap();
    // The inspector's drop-down lists.
    assert_eq!(
        form.enum_values("Backdrop").unwrap(),
        ["bdNone", "bdAuto", "bdMica", "bdMicaAlt", "bdAcrylic"]
    );
    assert_eq!(
        form.enum_values("TitleBarTheme").unwrap(),
        ["tbDefault", "tbSystem", "tbLight", "tbDark"]
    );
    assert_eq!(
        form.enum_values("Corners").unwrap(),
        ["wcDefault", "wcRound", "wcRoundSmall", "wcSquare"]
    );
    let fb = app2.form(f).unwrap().form();
    assert_eq!(fb.backdrop(), Backdrop::Acrylic);
    assert_eq!(fb.title_bar_theme(), TitleBarTheme::Dark);
    assert_eq!(fb.corners(), WindowCorners::Square);
    assert_eq!(fb.caption_color(), Color::Rgb(0x40, 0x30, 0x20));
    assert_eq!(fb.border_color(), Color::ACCENT);
}

#[test]
fn cl_accent_is_a_system_colour_that_follows_the_desktop() {
    assert_eq!(Color::from_rfm("clAccent"), Some(Color::ACCENT));
    assert_eq!(Color::ACCENT.to_rfm(), "clAccent");
    let mut app = App::new(Box::new(TextWidgetset::new()));
    app.widgetset_as::<TextWidgetset>().unwrap().system = SystemSettings {
        accent_color: Some(Color::Rgb(0xC4, 0x2B, 0x1C)),
        ..Default::default()
    };
    app.handle_input(InputEvent::SettingChange("Accent".into()));
    assert_eq!(Color::ACCENT.to_rgb_default(), (0xC4, 0x2B, 0x1C));
    // The desktop picks another accent.
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .accent_color = Some(Color::Rgb(0x00, 0x99, 0xBC));
    app.handle_input(InputEvent::SettingChange("Accent".into()));
    assert_eq!(Color::ACCENT.to_rgb_default(), (0x00, 0x99, 0xBC));
    // A style may set it.
    let mut st = ccl::styles::Style::new("Accented", false);
    st.set_color(SystemColor::Accent, Some(Color::Rgb(1, 2, 3)));
    app.register_style(st);
    assert!(app.set_style("Accented"));
    assert_eq!(Color::ACCENT.to_rgb_default(), (1, 2, 3));
    assert!(app.set_style(ccl::styles::NATIVE));
    ccl::types::set_accent_rgb(None);
}

#[test]
fn high_contrast_maps_the_accent_to_the_selection_colour() {
    let mut app = App::new(Box::new(TextWidgetset::new()));
    let hc = ccl::styles::high_contrast_style(&app);
    assert_eq!(
        hc.color(SystemColor::Accent),
        hc.color(SystemColor::Highlight)
    );
    assert!(app.set_style(ccl::styles::SYSTEM));
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .high_contrast = Some(true);
    app.handle_input(InputEvent::SettingChange("HighContrast".into()));
    assert!(app.high_contrast());
    assert_eq!(
        Color::ACCENT.to_rgb_default(),
        Color::HIGHLIGHT.to_rgb_default()
    );
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .high_contrast = Some(false);
    app.handle_input(InputEvent::SettingChange("HighContrast".into()));
    assert!(app.set_style(ccl::styles::NATIVE));
}

#[test]
fn chrome_changes_mark_the_form_for_the_widgetset() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.process_messages();
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_backdrop(Backdrop::Mica);
    assert!(
        app.control(f)
            .unwrap()
            .ctl()
            .dirty()
            .contains(ccl::controls::Dirty::CONTENT)
    );
}

/// A real form, off the screen: the DWM attributes follow the properties,
/// and the client area paints for the backdrop (Windows 11).
#[cfg(windows)]
#[test]
fn win32_form_chrome_reaches_the_dwm() {
    use ccl::widgetsets::win32::chrome::{applied, is_glass};
    use ccl::widgetsets::win32::ffi::*;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: HWND,
            attr: u32,
            value: *mut std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
    let f = app.create_form::<Form>();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -30000, 300, 200);
    {
        let fb = app.form_mut(f).unwrap().form_mut();
        fb.set_backdrop(Backdrop::Mica);
        fb.set_title_bar_theme(TitleBarTheme::Dark);
        fb.set_corners(WindowCorners::Square);
        fb.set_caption_color(Color::Rgb(0x20, 0x30, 0x40));
        fb.set_border_color(Color::NONE);
    }
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(8, 8, 75, 25);
    app.show_form(f);
    app.process_messages();
    let hwnd = app.native_window(f.id()).unwrap();
    let a = applied(hwnd).expect("the chrome was applied");
    assert_eq!(a.dark, Some(true));
    assert_eq!(a.corners, 1, "DWMWCP_DONOTROUND");
    assert_eq!(a.caption, 0x0040_3020, "COLORREF of the caption color");
    assert_eq!(a.text, 0x00FF_FFFF, "white text on a dark caption");
    assert_eq!(a.border, 0xFFFF_FFFE, "DWMWA_COLOR_NONE");
    assert_eq!(a.backdrop, 2, "DWMSBT_MAINWINDOW");
    let build = {
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn RtlGetVersion(info: *mut u32) -> i32;
        }
        let mut v = [0u32; 70];
        v[0] = (70 * 4) as u32;
        unsafe { RtlGetVersion(v.as_mut_ptr()) };
        v[3]
    };
    assert_eq!(a.glass, build >= 22000 && !app.high_contrast());
    assert_eq!(is_glass(hwnd), a.glass);
    // Where the DWM answers, it agrees.
    unsafe {
        let mut v: u32 = 99;
        if DwmGetWindowAttribute(hwnd as HWND, 20, (&mut v as *mut u32).cast(), 4) == 0 {
            assert_eq!(v, 1, "immersive dark mode");
        }
        if build >= 22000 {
            let mut v: u32 = 99;
            if DwmGetWindowAttribute(hwnd as HWND, 33, (&mut v as *mut u32).cast(), 4) == 0 {
                assert_eq!(v, 1, "corner preference");
            }
        }
        if build >= 22621 {
            let mut v: u32 = 99;
            if DwmGetWindowAttribute(hwnd as HWND, 38, (&mut v as *mut u32).cast(), 4) == 0 {
                assert_eq!(v, 2, "system backdrop type");
            }
        }
    }

    // Back to a plain window: the defaults go back, the client is solid.
    {
        let fb = app.form_mut(f).unwrap().form_mut();
        fb.set_backdrop(Backdrop::None);
        fb.set_title_bar_theme(TitleBarTheme::Default);
        fb.set_corners(WindowCorners::Default);
        fb.set_caption_color(Color::DEFAULT);
        fb.set_border_color(Color::DEFAULT);
    }
    app.process_messages();
    let a = applied(hwnd).unwrap();
    assert_eq!(
        (a.dark, a.corners, a.caption, a.border, a.backdrop, a.glass),
        (None, 0, 0xFFFF_FFFF, 0xFFFF_FFFF, 0, false)
    );
    assert!(!is_glass(hwnd));
    app.close_form(f);
    app.process_messages();
}

/// `tbSystem` and `clAccent` follow the desktop: a setting change re-applies
/// them.
#[cfg(windows)]
#[test]
fn win32_system_title_bar_follows_setting_changes() {
    use ccl::widgetsets::win32::chrome::applied;
    let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
    let f = app.create_form::<Form>();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -30000, 300, 200);
    {
        let fb = app.form_mut(f).unwrap().form_mut();
        fb.set_title_bar_theme(TitleBarTheme::System);
        fb.set_caption_color(Color::ACCENT);
    }
    app.show_form(f);
    app.process_messages();
    let hwnd = app.native_window(f.id()).unwrap();
    let a = applied(hwnd).unwrap();
    assert_eq!(a.dark, Some(app.dark_mode()));
    let (r, g, b) = Color::ACCENT.to_rgb_default();
    assert_eq!(
        a.caption,
        u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
    );
    // The accent changes (simulated): the caption follows.
    ccl::types::set_accent_rgb(Some(0x00_11_22_33));
    app.form_mut(f)
        .unwrap()
        .ctl_mut()
        .mark_dirty(ccl::controls::Dirty::CONTENT);
    app.process_messages();
    assert_eq!(applied(hwnd).unwrap().caption, 0x0033_2211);
    ccl::types::set_accent_rgb(None);
    app.handle_input(InputEvent::SettingChange("Accent".into()));
    app.process_messages();
    let (r, g, b) = Color::ACCENT.to_rgb_default();
    assert_eq!(
        applied(hwnd).unwrap().caption,
        u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
    );
    app.close_form(f);
    app.process_messages();
}

/// What a form with a backdrop hands the DWM: the form's background is
/// transparent, controls with a color of their own and edits are opaque,
/// text over the material is partly covered (antialiased) and opaque at
/// its core.
#[cfg(windows)]
#[test]
fn win32_backdrop_paints_transparent_background_and_opaque_controls() {
    use ccl::widgetsets::win32::chrome::snapshot;
    let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
    let f = app.create_form::<Form>();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -30000, 300, 200);
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_backdrop(Backdrop::Mica);
    let card = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(card)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 100, 60);
    app.control_mut(card)
        .unwrap()
        .ctl_mut()
        .set_color(Color::WINDOW);
    app[card].set_caption("");
    let label = app.create_control::<Label>(Some(f.id()), f.id());
    app.control_mut(label)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 100, 200, 30);
    app[label].set_caption("WWWWWWWW");
    let edit = app.create_control::<Edit>(Some(f.id()), f.id());
    app.control_mut(edit)
        .unwrap()
        .ctl_mut()
        .set_bounds(150, 10, 120, 25);
    app.show_form(f);
    app.process_messages();
    let Some((w, h, px)) = snapshot(&app, f.id()) else {
        // Windows 10: no backdrop, nothing painted for it.
        assert!(!ccl::widgetsets::win32::chrome::is_glass(
            app.native_window(f.id()).unwrap()
        ));
        app.close_form(f);
        return;
    };
    let ppi = app.form_ppi(f);
    let at = |x: i32, y: i32| px[(y * ppi / 96 * w + x * ppi / 96) as usize];
    let alpha = |p: u32| p >> 24;
    assert_eq!(
        alpha(at(250, 150)),
        0,
        "the form's background shows the material"
    );
    assert_eq!(
        alpha(at(60, 40)),
        255,
        "a panel with its own color is solid"
    );
    assert_eq!(alpha(at(210, 22)), 255, "an edit is solid");
    let pxr = &px;
    let text: Vec<u32> = (100 * ppi / 96..130 * ppi / 96)
        .flat_map(|y| (10 * ppi / 96..210 * ppi / 96).map(move |x| pxr[(y * w + x) as usize] >> 24))
        .collect();
    assert!(text.contains(&255), "the text has an opaque core");
    assert!(
        text.iter().any(|a| *a > 0 && *a < 255),
        "and antialiased edges"
    );
    assert!(
        text.iter().filter(|a| **a == 0).count() > text.len() / 2,
        "between the letters, the material"
    );
    // Premultiplied: no channel above the alpha.
    assert!(px.iter().all(|p| {
        let a = p >> 24;
        (p & 0xFF) <= a && ((p >> 8) & 0xFF) <= a && ((p >> 16) & 0xFF) <= a
    }));
    let _ = h;
    app.close_form(f);
    app.process_messages();
}
