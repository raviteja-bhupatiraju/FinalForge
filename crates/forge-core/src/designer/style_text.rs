//! The application style a project registers in `main.rs`: the text edits belong to the language that writes the projects
//! (Rust's), offered through [`super::codegen::CodegenProvider`].

/// The styles a new project can start with.
pub const STYLES: [&str; 5] = [
    "System",
    "Windows11 Light",
    "Windows11 Dark",
    "Adwaita Light",
    "Adwaita Dark",
];
/// The CCL feature that bundles them.
pub const FEATURE: &str = "styles-bundled";

pub fn style_of(main: &str) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.style_style_of(main),
        None => None,
    }
}

pub fn style_file_of(main: &str) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.style_style_file_of(main),
        None => None,
    }
}

pub fn has_style(main: &str) -> bool {
    match super::codegen::provider() {
        Some(p) => p.style_has_style(main),
        None => false,
    }
}

pub fn with_style(main: &str, style: Option<&str>) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.style_with_style(main, style),
        None => None,
    }
}

pub fn with_style_file(main: &str, style: &str, file: &str) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.style_with_style_file(main, style, file),
        None => None,
    }
}
