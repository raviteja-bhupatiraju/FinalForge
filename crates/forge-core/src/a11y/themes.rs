//! The IDE's high contrast themes: `Final Forge High Contrast Dark`
//! (white on black, cyan selection) and `... Light` (black on white,
//! purple selection), every text pair at 7:1 or better, a wide focus ring,
//! square corners.  View > Theme offers them; the OS's own high contrast
//! mode still wins while it is on (CCL's style manager follows it).

use ccl::styles::{Style, StyleManager};

pub const DARK_NAME: &str = "Final Forge High Contrast Dark";
pub const LIGHT_NAME: &str = "Final Forge High Contrast Light";

/// The handful of colors a high contrast theme is made from.
struct Scheme {
    name: &'static str,
    dark: bool,
    /// Window, face and menu background.
    back: &'static str,
    /// Text and borders.
    text: &'static str,
    /// Selection background and its text.
    select: &'static str,
    select_text: &'static str,
    /// Disabled and inactive text.
    gray: &'static str,
    /// Links.
    link: &'static str,
    error: &'static str,
    warning: &'static str,
    success: &'static str,
    /// The selection that has lost the focus.
    inactive: &'static str,
}

const DARK: Scheme = Scheme {
    name: DARK_NAME,
    dark: true,
    back: "#000000",
    text: "#FFFFFF",
    select: "#1AEBFF",
    select_text: "#000000",
    gray: "#3FF23F",
    link: "#FFFF00",
    error: "#FF8080",
    warning: "#FFFF00",
    success: "#3FF23F",
    inactive: "#404040",
};

const LIGHT: Scheme = Scheme {
    name: LIGHT_NAME,
    dark: false,
    back: "#FFFFFF",
    text: "#000000",
    select: "#37006E",
    select_text: "#FFFFFF",
    gray: "#600000",
    link: "#00009F",
    error: "#8B0000",
    warning: "#6B4E00",
    success: "#005A00",
    inactive: "#D0D0D0",
};

fn ccls(s: &Scheme) -> String {
    let c = |k: &str, v: &str| format!("{k} = \"{v}\"\n");
    let mut t = format!(
        "name = \"{}\"\ndark = {}\ndescription = \"High contrast, 7:1 or better\"\n\n[colors]\n",
        s.name, s.dark
    );
    for k in [
        "clBtnFace",
        "clWindow",
        "clForm",
        "clMenu",
        "clMenuBar",
        "clBackground",
        "clActiveCaption",
        "clInactiveCaption",
        "clAppWorkSpace",
        "clScrollBar",
        "clInfoBk",
        "clGradientActiveCaption",
        "clGradientInactiveCaption",
    ] {
        t += &c(k, s.back);
    }
    for k in [
        "clBtnText",
        "clWindowText",
        "clMenuText",
        "clCaptionText",
        "clInfoText",
        "clBtnShadow",
        "clBtnHighlight",
        "clWindowFrame",
        "clActiveBorder",
        "clInactiveBorder",
        "cl3DDkShadow",
        "cl3DLight",
    ] {
        t += &c(k, s.text);
    }
    for k in ["clHighlight", "clMenuHighlight"] {
        t += &c(k, s.select);
    }
    t += &c("clHighlightText", s.select_text);
    t += &c("clGrayText", s.gray);
    t += &c("clInactiveCaptionText", s.gray);
    t += &c("clHotLight", s.link);
    t += "\n[named]\n";
    t += &c("Accent", s.select);
    t += &c("AccentText", s.select_text);
    t += &c("Border", s.text);
    t += &c("HoverBackground", s.select);
    t += &c("SelectedInactive", s.inactive);
    t += &c("Link", s.link);
    t += &c("Error", s.error);
    t += &c("Warning", s.warning);
    t += &c("Success", s.success);
    t += "\n[design]\nFocusRingWidth = \"3\"\nCornerRadius = \"0\"\n";
    t
}

fn build(s: &Scheme) -> Style {
    Style::parse(&ccls(s)).expect("the high contrast scheme parses")
}

pub fn high_contrast_dark() -> Style {
    build(&DARK)
}

pub fn high_contrast_light() -> Style {
    build(&LIGHT)
}

/// Registers the two themes with the style manager (once per thread).
pub fn register() {
    for s in [high_contrast_dark(), high_contrast_light()] {
        if !StyleManager::is_registered(&s.name) {
            StyleManager::register_style(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_contrast_themes_parse_register_and_carry_a_three_pixel_focus_ring() {
        assert!(high_contrast_dark().dark);
        assert!(!high_contrast_light().dark);
        register();
        assert!(StyleManager::is_registered(DARK_NAME) && StyleManager::is_registered(LIGHT_NAME));
        assert_eq!(high_contrast_dark().design_int("FocusRingWidth"), Some(3));
    }
}
