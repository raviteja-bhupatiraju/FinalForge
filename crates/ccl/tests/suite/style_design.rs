//! `ccl::styles::design` and the style file additions the Style Designer
//! needs: design values, JSON output, contrast and derived palettes.

use ccl::styles::Style;
use ccl::styles::design::*;
use ccl::types::{Color, EnumValue, SystemColor};
use ccl::utils::SystemMetric;

#[test]
fn style_design_files_round_trip_through_toml_and_json() {
    let mut st = derive_from_accent("Round Trip \"Dark\"", Color::Rgb(0x6B, 0x4C, 0xE6), true);
    st.description = "two\nlines".into();
    st.palette_mut()
        .set_metric(SystemMetric::ScrollBarWidth, Some(12));
    st.set_design_value("FontName", Some("Segoe UI Variable"));
    st.set_design_value("FontSize", Some("10"));
    st.set_design_value("Custom key", Some("x"));
    st.set_class_color("TabBar", SystemColor::BtnFace, Color::Rgb(1, 2, 3));
    let toml = st.to_toml();
    assert!(toml.contains("[design]\nCornerRadius = 4\n"), "{toml}");
    assert!(toml.contains("FontName = \"Segoe UI Variable\""), "{toml}");
    assert_eq!(Style::parse(&toml).unwrap(), st);
    let json = st.to_json();
    assert!(json.trim_start().starts_with('{'), "{json}");
    assert_eq!(Style::parse(&json).unwrap(), st, "{json}");
    assert_eq!(st.design_int("cornerradius"), Some(4));
    st.set_design_value("CornerRadius", None);
    assert_eq!(st.design_value("CornerRadius"), None);
}

#[test]
fn style_design_contrast_ratios_match_wcag() {
    let (black, white) = (Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255));
    assert!((contrast_ratio(black, white) - 21.0).abs() < 1e-9);
    assert!((contrast_ratio(white, white) - 1.0).abs() < 1e-9);
    // #767676 on white is the classic 4.54:1.
    let r = contrast_ratio(Color::Rgb(0x76, 0x76, 0x76), white);
    assert!((r - 4.54).abs() < 0.01, "{r}");
    assert_eq!(best_text(Color::Rgb(0x00, 0x67, 0xC0)), white);
    assert_eq!(best_text(Color::Rgb(0x4C, 0xC2, 0xFF)), black);
    let c = ensure_contrast(Color::Rgb(0x99, 0xCC, 0xFF), white, AA_TEXT);
    assert!(contrast_ratio(c, white) >= AA_TEXT);
    let (h0, _, _) = to_hsl(Color::Rgb(0x99, 0xCC, 0xFF));
    let (h1, _, _) = to_hsl(c);
    assert!((h0 - h1).abs() < 3.0, "the hue is kept: {h0} {h1}");
}

#[test]
fn style_design_derived_palettes_pass_every_contrast_check() {
    let accents = [
        Color::Rgb(0x00, 0x78, 0xD4),
        Color::Rgb(0xFF, 0xD7, 0x00),
        Color::Rgb(0x10, 0x7C, 0x10),
        Color::Rgb(0xE8, 0x11, 0x23),
        Color::Rgb(0x88, 0x17, 0x98),
        Color::Rgb(0x00, 0xB7, 0xC3),
        Color::Rgb(0x80, 0x80, 0x80),
        Color::Rgb(0xFF, 0xFF, 0xFF),
        Color::Rgb(0x00, 0x00, 0x00),
        Color::Rgb(0xFF, 0x8C, 0x00),
    ];
    for a in accents {
        for dark in [false, true] {
            let st = derive_from_accent("Derived", a, dark);
            assert_eq!(st.dark, dark);
            for c in check_contrast(&st) {
                assert!(
                    c.passes(),
                    "{a:?} dark={dark}: {} {} < {}",
                    c.pair.label,
                    c.ratio_text(),
                    c.pair.min
                );
            }
            // Every system color but the two placeholders is set.
            for s in SystemColor::ALL {
                if !matches!(s, SystemColor::Default | SystemColor::None) {
                    assert!(st.color(*s).is_some(), "{s:?}");
                }
            }
            assert!(
                st.named_color("Accent").is_some() && st.named_color("HoverBackground").is_some()
            );
            assert_eq!(
                ccl::styles::luminance(st.color(SystemColor::Window).unwrap()) < 128,
                dark
            );
        }
    }
}

#[test]
fn style_design_counterpart_swaps_light_and_dark() {
    let light = ccl::styles::bundled::style("Windows11 Light").unwrap();
    let dark = counterpart(&light);
    assert!(dark.dark);
    assert_eq!(dark.name, "Windows11 Dark");
    assert_eq!(counterpart_name("Ocean", false), "Ocean Dark");
    assert_eq!(counterpart_name("Ocean Dark", true), "Ocean Light");
    assert!(check_contrast(&dark).iter().all(|c| c.passes()));
    // The hue of the accent survives.
    let (h0, _, _) = to_hsl(accent_of(&light));
    let (h1, _, _) = to_hsl(accent_of(&dark));
    assert!((h0 - h1).abs() < 4.0, "{h0} {h1}");
}

#[test]
fn style_design_bundled_styles_are_measured() {
    for (name, _) in ccl::styles::bundled::ALL {
        let st = ccl::styles::bundled::style(name).unwrap();
        let checks = check_contrast(&st);
        assert_eq!(checks.len(), CONTRAST_PAIRS.len());
        let body = checks
            .iter()
            .find(|c| c.pair.label == "Window text")
            .unwrap();
        assert!(body.ratio > 10.0, "{name}: {}", body.ratio_text());
    }
    // An unset color of a dark style stands in with the built-in dark one.
    let st = Style::new("Bare Dark", true);
    let w = StyleSlot::System(SystemColor::Window).resolve(&st);
    assert!(ccl::styles::luminance(w) < 64);
}
