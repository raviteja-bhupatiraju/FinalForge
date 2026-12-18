//! W2-S styles and dark mode, N4 theme settings: `.ccls` parsing (TOML and
//! JSON), color resolution with and without a style, style switching
//! (repaint, `OnStyleChanged`), the `System` style, high contrast,
//! per-class palettes, `StyleName`/`StyleElements`, and the simulated
//! desktop settings of the text widgetset.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::controls::Dirty;
use ccl::extctrls::Panel;
use ccl::prelude::*;
use ccl::styles::{Style, StyleElement, StyleElements, StyleManager};
use ccl::types::{EnumSet, SystemColor};
use ccl::utils::{SystemMetric, SystemSettings};
use ccl::widgetset::InputEvent;
use ccl::widgetsets::text::TextWidgetset;

const DARK: &str = r##"
# A test style.
name = "Test Dark"
dark = true
description = "for the tests"

[colors]
clBtnFace = "#202020"   # the face
clWindow = "#101010"
clWindowText = "#F0F0F0"
clBtnText = "rgb(250, 250, 250)"
clForm = "clBtnFace"
clHighlight = "$00FF0000"

[metrics]
smScrollBarWidth = 11

[named]
Accent = "#4CC2FF"
"Git.Added" = "#00FF00"

[class.Panel]
clBtnFace = "#303030"
"##;

const DARK_JSON: &str = r##"{
  "name": "Test Dark",
  "dark": true,
  "description": "for the tests",
  "colors": { "clBtnFace": "#202020", "clWindow": "#101010", "clWindowText": "#F0F0F0",
              "clBtnText": "rgb(250, 250, 250)", "clForm": "clBtnFace", "clHighlight": "$00FF0000" },
  "metrics": { "smScrollBarWidth": 11 },
  "named": { "Accent": "#4CC2FF", "Git.Added": "#00FF00" },
  "class": { "Panel": { "clBtnFace": "#303030" } }
}"##;

fn text_app(system: SystemSettings) -> App {
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.system = system;
    App::new(Box::new(ws))
}

fn rgb(c: Option<Color>) -> Option<(u8, u8, u8)> {
    c.map(|c| c.to_rgb_default())
}

/// The color of the pixel in the middle of a control's picture.
fn centre(app: &App, id: ComponentId) -> u32 {
    let img = ccl::bitmap::control_image(app, id);
    img.pixel(img.width / 2, img.height / 2) & 0x00FF_FFFF
}

/// A form with a panel holding another panel (both `clBtnFace`, not the
/// parent's color).
fn panels(app: &mut App) -> (Handle<Form>, Handle<Panel>, Handle<Panel>) {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 200);
    let outer = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(outer)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 150);
    app.control_mut(outer)
        .unwrap()
        .ctl_mut()
        .set_color(Color::BTN_FACE);
    let inner = app.create_control::<Panel>(Some(f.id()), outer.id());
    app.control_mut(inner)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 100, 80);
    app.control_mut(inner)
        .unwrap()
        .ctl_mut()
        .set_color(Color::BTN_FACE);
    app.show_form(f);
    (f, outer, inner)
}

#[test]
fn parses_toml_and_json_alike_and_round_trips() {
    let st = Style::parse(DARK).unwrap();
    assert_eq!(st.name, "Test Dark");
    assert!(st.dark);
    assert_eq!(st.description, "for the tests");
    assert_eq!(
        rgb(st.color(SystemColor::BtnFace)),
        Some((0x20, 0x20, 0x20))
    );
    assert_eq!(rgb(st.color(SystemColor::BtnText)), Some((250, 250, 250)));
    // Another system color of the style; `$00BBGGRR`.
    assert_eq!(st.color(SystemColor::Form), st.color(SystemColor::BtnFace));
    assert_eq!(rgb(st.color(SystemColor::Highlight)), Some((0, 0, 255)));
    assert_eq!(st.color(SystemColor::GrayText), None);
    assert_eq!(st.metric(SystemMetric::ScrollBarWidth), Some(11));
    assert_eq!(st.named_color("accent"), Some(Color::Rgb(0x4C, 0xC2, 0xFF)));
    assert_eq!(st.named_color("Git.Added"), Some(Color::Rgb(0, 255, 0)));
    assert_eq!(
        rgb(st
            .class_palette("TPanel")
            .unwrap()
            .get(SystemColor::BtnFace)),
        Some((0x30, 0x30, 0x30))
    );
    assert!(st.class_palette("Button").is_none());

    let json = Style::parse(DARK_JSON).unwrap();
    assert_eq!(json, st);
    let again = Style::parse(&st.to_toml()).unwrap();
    assert_eq!(again, st);
    assert_eq!(Style::from_bytes(DARK.as_bytes()).unwrap(), st);

    for (bad, why) in [
        ("dark = true", "no name"),
        (
            "name = \"x\"\n[colors]\nclNoSuch = \"#000000\"",
            "unknown system color",
        ),
        ("name = \"x\"\n[colors]\nclWindow = \"nope\"", "not a color"),
        ("name = \"x\"\n[colors\n", "']' expected"),
        ("{\"name\": \"x\", }", "JSON"),
    ] {
        let e = Style::parse(bad).unwrap_err();
        assert!(e.contains(why), "{bad}: {e}");
    }
}

#[test]
fn bundled_styles_parse_and_system_dark_matches_windows11_dark() {
    let names: Vec<String> = ccl::styles::bundled::register_all()
        .iter()
        .map(|s| s.name.clone())
        .collect();
    assert_eq!(
        names,
        [
            "Windows11 Light",
            "Windows11 Dark",
            "Adwaita Light",
            "Adwaita Dark"
        ]
    );
    let w11 = StyleManager::style("Windows11 Dark").unwrap();
    let builtin = ccl::styles::builtin_dark();
    for s in SystemColor::ALL {
        assert_eq!(w11.color(*s), builtin.color(*s), "{s}");
    }
    for n in ["Windows11 Light", "Adwaita Light"] {
        let st = StyleManager::style(n).unwrap();
        assert!(!st.dark);
        assert!(
            ccl::styles::luminance(st.color(SystemColor::Window).unwrap()) > 200,
            "{n}"
        );
    }
    for n in ["Windows11 Dark", "Adwaita Dark"] {
        let st = StyleManager::style(n).unwrap();
        assert!(st.dark);
        assert!(st.named_color("Accent").is_some());
        assert!(
            ccl::styles::luminance(st.color(SystemColor::Window).unwrap()) < 64,
            "{n}"
        );
        assert!(
            ccl::styles::luminance(st.color(SystemColor::WindowText).unwrap()) > 200,
            "{n}"
        );
    }
}

#[test]
fn colours_resolve_against_the_active_style_and_back() {
    let mut app = App::headless();
    let (_f, outer, _inner) = panels(&mut app);
    // No style: the light defaults.
    assert_eq!(ccl::styles::sys_rgb(SystemColor::Window), None);
    assert_eq!(Color::WINDOW.to_rgb_default(), (255, 255, 255));
    assert_eq!(centre(&app, outer.id()), 0xF0F0F0);
    assert_eq!(
        app.system_metric(SystemMetric::ScrollBarWidth),
        SystemMetric::ScrollBarWidth.default_value()
    );

    let mut st = Style::parse(DARK).unwrap();
    st.clear_class_palettes();
    app.register_style(st);
    assert!(app.style_names().contains(&"Test Dark".to_string()));
    assert!(app.set_style("Test Dark"));
    assert_eq!(app.active_style_name(), "Test Dark");
    assert_eq!(app.active_style().unwrap().name, "Test Dark");
    assert!(StyleManager::is_dark());
    assert_eq!(ccl::styles::sys_rgb(SystemColor::Window), Some(0x101010));
    assert_eq!(Color::WINDOW.to_rgb_default(), (0x10, 0x10, 0x10));
    // Unstyled entries keep the light default.
    assert_eq!(Color::GRAY_TEXT.to_rgb_default(), (109, 109, 109));
    assert!(ccl::styles::is_dark());
    assert_eq!(centre(&app, outer.id()), 0x202020);
    assert_eq!(app.system_metric(SystemMetric::ScrollBarWidth), 11);
    assert_eq!(
        StyleManager::named_color("Accent", Color::BLACK),
        Color::Rgb(0x4C, 0xC2, 0xFF)
    );
    assert_eq!(
        StyleManager::named_color("Missing", Color::BLACK),
        Color::BLACK
    );
    // RGB colors are never styled.
    assert_eq!(Color::RED.to_rgb_default(), (255, 0, 0));

    assert!(!app.set_style("No Such Style"));
    assert_eq!(app.active_style_name(), "Test Dark");
    assert!(app.set_style("Native"));
    assert_eq!(app.active_style(), None);
    assert_eq!(Color::WINDOW.to_rgb_default(), (255, 255, 255));
    assert_eq!(centre(&app, outer.id()), 0xF0F0F0);
}

#[test]
fn switching_repaints_and_fires_on_style_changed() {
    let mut app = App::headless();
    let (f, outer, inner) = panels(&mut app);
    app.sync();
    assert!(
        !app.control(inner)
            .unwrap()
            .ctl()
            .dirty()
            .contains(Dirty::PAINT)
    );
    app.register_style(Style::parse(DARK).unwrap());
    let seen: Rc<RefCell<Vec<String>>> = Rc::default();
    let s = seen.clone();
    app.on_style_changed(move |_app, a| {
        s.borrow_mut().push(format!(
            "{} {} {} {}",
            a.name, a.effective, a.dark, a.high_contrast
        ))
    });
    assert!(app.set_style("Test Dark"));
    for id in [f.id(), outer.id(), inner.id()] {
        assert!(
            app.control(id)
                .unwrap()
                .ctl()
                .dirty()
                .contains(Dirty::PAINT),
            "{id:?}"
        );
    }
    app.sync();
    // The same style again: nothing changes, nothing fires.
    assert!(app.set_style("Test Dark"));
    assert!(
        !app.control(inner)
            .unwrap()
            .ctl()
            .dirty()
            .contains(Dirty::PAINT)
    );
    assert!(app.set_style("Native"));
    assert_eq!(
        *seen.borrow(),
        [
            "Test Dark Test Dark true false",
            "Native Native false false"
        ]
    );
    StyleManager::clear_style_changed_handlers();
}

#[test]
fn class_palettes_and_style_elements_and_style_name() {
    let mut app = App::headless();
    let (f, outer, inner) = panels(&mut app);
    app.register_style(Style::parse(DARK).unwrap());
    let mut light = Style::new("Test Light", false);
    light.set_color(SystemColor::BtnFace, Some(Color::Rgb(0xE0, 0xE0, 0xE0)));
    app.register_style(light);
    assert!(app.set_style("Test Dark"));
    // Panels have a palette of their own; the form has the style's.
    assert_eq!(centre(&app, outer.id()), 0x303030);
    let form_px = {
        let img = ccl::bitmap::control_image(&app, f.id());
        img.pixel(250, 180) & 0xFFFFFF
    };
    assert_eq!(form_px, 0x202020);

    // Without seClient the panel's background is the platform's.
    let no_client: StyleElements = EnumSet::of(&[StyleElement::Font, StyleElement::Border]);
    app.control_mut(inner)
        .unwrap()
        .ctl_mut()
        .set_style_elements(no_client);
    assert_eq!(
        app.control(inner).unwrap().ctl().style_elements(),
        no_client
    );
    assert_eq!(centre(&app, inner.id()), 0xF0F0F0);
    // The outer panel outside the inner one.
    assert_eq!(
        ccl::bitmap::control_image(&app, outer.id()).pixel(180, 130) & 0xFFFFFF,
        0x303030
    );
    let p = StyleManager::palette_for(&app, inner.id()).unwrap();
    assert_eq!(p.get(SystemColor::BtnFace), None);
    assert_eq!(
        p.get(SystemColor::WindowText),
        Some(Color::Rgb(0xF0, 0xF0, 0xF0))
    );
    app.control_mut(inner)
        .unwrap()
        .ctl_mut()
        .set_style_elements(ccl::styles::all_elements());

    // StyleName on the outer panel: it and the panel inside take that style.
    app.control_mut(outer)
        .unwrap()
        .ctl_mut()
        .set_style_name("Test Light");
    assert_eq!(app.control(outer).unwrap().ctl().style_name(), "Test Light");
    assert_eq!(centre(&app, outer.id()), 0xE0E0E0);
    assert_eq!(centre(&app, inner.id()), 0xE0E0E0);
    // `Native` on a control: the platform's colors there.
    app.control_mut(inner)
        .unwrap()
        .ctl_mut()
        .set_style_name("Native");
    assert_eq!(centre(&app, inner.id()), 0xF0F0F0);

    // Streamed like any property.
    let text = ccl::rfm::write(&app, f.id());
    assert!(text.contains("StyleName = 'Test Light'"), "{text}");
    assert!(text.contains("StyleName = 'Native'"), "{text}");
    let mut app2 = App::headless();
    let report = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(ccl::rfm::write(&app2, report.root.unwrap()), text);
    assert!(app.set_style("Native"));
}

#[test]
fn system_settings_come_from_the_widgetset_and_change_through_on_setting_change() {
    let mut app = text_app(SystemSettings {
        dark_mode: Some(false),
        high_contrast: Some(false),
        accent_color: Some(Color::Rgb(0, 0x78, 0xD4)),
        text_scale_factor: Some(1.5),
        caret_blink_time: Some(600),
        double_click_time: Some(400),
        wheel_scroll_lines: Some(5),
    });
    assert!(!app.dark_mode());
    assert!(!app.high_contrast());
    assert_eq!(app.accent_color(), Some(Color::Rgb(0, 0x78, 0xD4)));
    assert_eq!(app.text_scale_factor(), 1.5);
    assert_eq!(app.caret_blink_time(), 600);
    assert_eq!(app.double_click_time(), 400);
    assert_eq!(app.wheel_scroll_lines(), 5);
    ccl::utils::set_reduced_motion(Some(true));
    assert!(ccl::utils::reduced_motion());
    ccl::utils::set_reduced_motion(Some(false));
    assert!(!ccl::utils::reduced_motion());
    ccl::utils::set_reduced_motion(None);

    // The System style follows the desktop: light is the platform's colors.
    let changes: Rc<RefCell<Vec<String>>> = Rc::default();
    let c = changes.clone();
    app.on_style_changed(move |_app, a| c.borrow_mut().push(format!("{}:{}", a.effective, a.dark)));
    let s = changes.clone();
    app.events.on_setting_change.add(move |_app, a| {
        s.borrow_mut()
            .push(format!("setting {} {}", a.section, a.dark_mode))
    });
    assert!(app.set_style(ccl::styles::SYSTEM));
    assert_eq!(app.active_style(), None);
    assert_eq!(Color::WINDOW.to_rgb_default(), (255, 255, 255));

    // The desktop turns dark: a dark style (the built-in one: nothing is
    // registered on this thread), before OnSettingChange runs.
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .dark_mode = Some(true);
    app.handle_input(InputEvent::SettingChange("Theme".into()));
    assert!(app.dark_mode());
    assert_eq!(app.active_style_name(), "System");
    assert_eq!(app.active_style().unwrap().name, "System Dark");
    assert_eq!(Color::WINDOW.to_rgb_default(), (0x19, 0x19, 0x19));

    // High contrast wins over the style while it is on.
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .high_contrast = Some(true);
    app.handle_input(InputEvent::SettingChange("HighContrast".into()));
    assert!(app.high_contrast());
    assert!(StyleManager::high_contrast_active());
    assert_eq!(app.active_style().unwrap().name, ccl::styles::HIGH_CONTRAST);
    let hc = ccl::styles::high_contrast_style(&app);
    assert_eq!(
        Color::WINDOW.to_rgb_default(),
        hc.color(SystemColor::Window).unwrap().to_rgb_default()
    );
    // ... unless the program says otherwise.
    StyleManager::set_follow_high_contrast(&mut app, false);
    assert_eq!(app.active_style().unwrap().name, "System Dark");
    StyleManager::set_follow_high_contrast(&mut app, true);
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .high_contrast = Some(false);
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .dark_mode = Some(false);
    app.handle_input(InputEvent::SettingChange("Theme".into()));
    assert_eq!(app.active_style(), None);
    // On Windows the high contrast colors are the system's (whatever this
    // desktop has now), elsewhere white on black.
    let hc = format!("High Contrast:{}", hc.dark);
    assert_eq!(
        *changes.borrow(),
        [
            "System Dark:true",
            "setting Theme true",
            &hc,
            "setting HighContrast true",
            "System Dark:true",
            &hc,
            "Native:false",
            "setting Theme false"
        ]
    );
    StyleManager::clear_style_changed_handlers();
    assert!(app.set_style("Native"));
}

#[test]
fn high_contrast_style_has_every_colour() {
    let app = text_app(SystemSettings::default());
    let hc = ccl::styles::high_contrast_style(&app);
    assert_eq!(hc.name, "High Contrast");
    for s in SystemColor::ALL {
        if !matches!(s, SystemColor::Default | SystemColor::None) {
            assert!(hc.color(*s).is_some(), "{s}");
        }
    }
    // Text stands out from its background.
    let (w, t) = (
        ccl::styles::luminance(hc.color(SystemColor::Window).unwrap()),
        ccl::styles::luminance(hc.color(SystemColor::WindowText).unwrap()),
    );
    assert!(w.abs_diff(t) > 128, "{w} {t}");
}

#[test]
fn all_system_colours_stream_by_name_and_number() {
    for s in SystemColor::ALL {
        let c = Color::System(*s);
        assert_eq!(Color::from_rfm(&c.to_rfm()), Some(c), "{s}");
    }
    assert_eq!(
        Color::from_rfm("cl3DDkShadow"),
        Some(Color::System(SystemColor::DkShadow3D))
    );
    assert_eq!(
        Color::from_rfm("$8000001E"),
        Some(Color::System(SystemColor::MenuBar))
    );
    assert_eq!(
        Color::from_rfm("$80000021"),
        Some(Color::System(SystemColor::Form))
    );
    assert_eq!(SystemColor::COUNT, SystemColor::ALL.len());
}

#[test]
fn dark_styles_lighten_thin_strokes_but_not_large_dark_areas() {
    use ccl::graphics::Image;
    // A 16x16 glyph: a one-pixel black line, a black 10x10 box (a
    // terminal's screen) with a white prompt in it, and a red dot.
    let mut img = Image::filled(16, 16, 0);
    let set = |img: &mut Image, x: i32, y: i32, argb: u32| img.pixels[(y * 16 + x) as usize] = argb;
    for x in 0..16 {
        set(&mut img, x, 0, 0xFF00_0000);
    }
    for y in 4..14 {
        for x in 3..13 {
            set(&mut img, x, y, 0xFF10_1010);
        }
    }
    set(&mut img, 5, 6, 0xFFFF_FFFF);
    set(&mut img, 15, 15, 0xFFE0_2020);
    let out = ccl::styles::adapt_image_dark(&img);
    let luma = |p: u32| ((p >> 16 & 0xFF) * 299 + (p >> 8 & 0xFF) * 587 + (p & 0xFF) * 114) / 1000;
    let px = |x: i32, y: i32| out.pixels[(y * 16 + x) as usize];
    // The line: light.
    assert!(
        (0..16).all(|x| luma(px(x, 0)) > 180),
        "the stroke is made light"
    );
    // The box: its inside stays dark, its edge gets light.
    assert!(luma(px(8, 9)) < 40, "inside the box: {:08x}", px(8, 9));
    assert!(
        luma(px(3, 4)) > 180 && luma(px(12, 13)) > 180 && luma(px(7, 4)) > 180,
        "the box's edge"
    );
    // Light and colored pixels, and transparent ones, are left alone.
    assert_eq!(px(5, 6), 0xFFFF_FFFF);
    assert_eq!(px(15, 15), 0xFFE0_2020);
    assert_eq!(px(1, 2), 0);
    // A two-pixel-wide stroke is a stroke.
    let mut bar = Image::filled(16, 16, 0);
    for y in 2..14 {
        for x in 7..9 {
            bar.pixels[y * 16 + x] = 0xFF00_0000;
        }
    }
    let out = ccl::styles::adapt_image_dark(&bar);
    assert!((2..14).all(|y| (7..9).all(|x| luma(out.pixels[y * 16 + x]) > 180)));
}

#[test]
fn a_re_registered_style_gets_a_new_palette_not_a_stale_one() {
    let mut app = App::headless();
    let (_f, outer, inner) = panels(&mut app);
    app.control_mut(outer)
        .unwrap()
        .ctl_mut()
        .set_style_name("Swap");
    // Registering a style again (a new allocation, perhaps at the old
    // one's address) must not hand out the palette picked for the old one.
    for i in 1..=24u8 {
        let mut st = Style::new("Swap", true);
        st.set_color(SystemColor::BtnFace, Some(Color::Rgb(i, i, i)));
        app.register_style(st);
        for id in [outer.id(), inner.id()] {
            let p = StyleManager::palette_for(&app, id).unwrap();
            assert_eq!(
                p.get(SystemColor::BtnFace),
                Some(Color::Rgb(i, i, i)),
                "round {i}"
            );
        }
    }
    assert_eq!(centre(&app, inner.id()), 0x181818);
}

#[test]
fn system_colour_references_resolve_whatever_their_order() {
    // Each names one defined further down.
    let st = Style::parse("name = \"x\"\n[colors]\nclForm = \"clBtnFace\"\nclBtnFace = \"clWindow\"\nclWindow = \"#101010\"\n[class.Panel]\nclBtnFace = \"clForm\"\n").unwrap();
    for s in [SystemColor::Window, SystemColor::BtnFace, SystemColor::Form] {
        assert_eq!(st.color(s), Some(Color::Rgb(0x10, 0x10, 0x10)), "{s}");
    }
    assert_eq!(
        st.class_palette("Panel").unwrap().get(SystemColor::BtnFace),
        Some(Color::Rgb(0x10, 0x10, 0x10))
    );
    // A system color the style leaves alone: its light default.
    let st = Style::parse("name = \"x\"\nclForm = \"clBtnHighlight\"").unwrap();
    assert_eq!(st.color(SystemColor::Form), Some(Color::WHITE));
    // The last setting wins, a reference or not.
    let st = Style::parse(
        "name = \"x\"\nclWindow = \"#202020\"\nclForm = \"clWindow\"\nclForm = \"#123456\"",
    )
    .unwrap();
    assert_eq!(
        st.color(SystemColor::Form),
        Some(Color::Rgb(0x12, 0x34, 0x56))
    );
    // Cycles are errors, not whatever the file order makes of them.
    for bad in [
        "name = \"x\"\nclWindow = \"clWindow\"",
        "name = \"x\"\nclForm = \"clBtnFace\"\nclBtnFace = \"clForm\"",
        "name = \"x\"\nclForm = \"clBtnFace\"\nclBtnFace = \"clWindow\"\nclWindow = \"clForm\"\nclMenu = \"#000000\"",
    ] {
        let e = Style::parse(bad).unwrap_err();
        assert!(e.contains("circle"), "{bad}: {e}");
    }
}

#[test]
fn deeply_nested_json_is_an_error_not_a_stack_overflow() {
    let deep = format!(
        "{{\"name\": \"x\", {}\"a\": 1{}}}",
        "\"o\": {".repeat(100_000),
        "}".repeat(100_000)
    );
    let e = Style::parse(&deep).unwrap_err();
    assert!(e.contains("nested deeper"), "{e}");
    // Nesting a style uses is fine.
    let ok = "{\"name\": \"x\", \"class\": {\"Panel\": {\"clBtnFace\": \"#303030\"}}}";
    assert!(Style::parse(ok).is_ok());
}

#[test]
fn adapted_glyphs_are_made_once_per_style() {
    use ccl::graphics::Image;
    let mut glyph = Image::filled(16, 16, 0);
    glyph.pixels[..16].fill(0xFF00_0000);
    // No style was ever set: nothing adapts (and nothing is linked for it).
    assert!(ccl::styles::adapt_image(&glyph).is_none());
    let mut app = App::headless();
    app.register_style(Style::parse(DARK).unwrap());
    assert!(app.set_style("Test Dark"));
    let a = ccl::styles::adapt_image(&glyph).unwrap();
    assert_eq!(*a, ccl::styles::adapt_image_dark(&glyph));
    // Painted again: the same image, not a new one.
    let b = ccl::styles::adapt_image(&glyph.clone()).unwrap();
    assert!(Rc::ptr_eq(&a, &b));
    assert_eq!(ccl::styles::adapted_image_count(), 1);
    // Another glyph is another entry.
    let mut other = glyph.clone();
    other.pixels[20] = 0xFF00_0000;
    let c = ccl::styles::adapt_image(&other).unwrap();
    assert!(!Rc::ptr_eq(&a, &c));
    assert_eq!(ccl::styles::adapted_image_count(), 2);
    // A light style: glyphs as they are, and the cache is emptied.
    assert!(app.set_style("Native"));
    assert!(ccl::styles::adapt_image(&glyph).is_none());
    assert_eq!(ccl::styles::adapted_image_count(), 0);
}
