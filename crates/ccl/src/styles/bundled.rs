//! The bundled styles (feature `styles-bundled`): `Windows11 Light`,
//! `Windows11 Dark`, `Adwaita Light` and `Adwaita Dark`, as `.ccls` text
//! (the files beside this module are a starting point for styles of your
//! own).
//!
//! ```no_run
//! # use ccl::prelude::*;
//! # fn f(app: &mut App) {
//! ccl::styles::bundled::register_all();
//! app.set_style("Adwaita Dark");
//! # }
//! ```

use std::rc::Rc;

use super::{Style, StyleManager};

/// `Windows11 Light`.
pub const WINDOWS11_LIGHT: &str = include_str!("bundled/windows11-light.ccls");
/// `Windows11 Dark`.
pub const WINDOWS11_DARK: &str = include_str!("bundled/windows11-dark.ccls");
/// `Adwaita Light`.
pub const ADWAITA_LIGHT: &str = include_str!("bundled/adwaita-light.ccls");
/// `Adwaita Dark`.
pub const ADWAITA_DARK: &str = include_str!("bundled/adwaita-dark.ccls");

/// The bundled styles' text, by name.
pub const ALL: [(&str, &str); 4] = [
    ("Windows11 Light", WINDOWS11_LIGHT),
    ("Windows11 Dark", WINDOWS11_DARK),
    ("Adwaita Light", ADWAITA_LIGHT),
    ("Adwaita Dark", ADWAITA_DARK),
];

/// A bundled style by name.
pub fn style(name: &str) -> Option<Style> {
    ALL.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .and_then(|(_, t)| Style::parse(t).ok())
}

/// Registers the four bundled styles with the [`StyleManager`] (`System`
/// then uses `Windows11 Dark` / `Adwaita Dark` for a dark desktop).
pub fn register_all() -> Vec<Rc<Style>> {
    ALL.iter()
        .filter_map(|(_, t)| Style::parse(t).ok())
        .map(StyleManager::register_style)
        .collect()
}
