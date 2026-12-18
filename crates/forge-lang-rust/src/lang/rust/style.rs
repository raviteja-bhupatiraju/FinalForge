//! The application style of a Rust project (Project > Application Style):
//! a block of `src/main.rs` between `// rust-studio: style` markers, right
//! after the `App` is made, that registers the bundled CCL styles and sets
//! one.  A project without the block has the platform's colors and links
//! none of the style code (the `styles-bundled` feature is turned on only
//! when the block is there).
//!
//! ```text
//!     let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));
//!     // rust-studio: style
//!     ccl::styles::bundled::register_all();
//!     app.set_style("Windows11 Dark");
//!     // rust-studio: end of style
//! ```
//!
//! A style of the project's own (made with Tools > Style Designer, kept
//! in `styles/<name>.ccls`) is compiled in and registered instead of the
//! bundled ones ([`with_style_file`]):
//!
//! ```text
//!     // rust-studio: style
//!     ccl::styles::StyleManager::register_style(ccl::styles::Style::from_bytes(include_bytes!("../../../../forge-kit/src/lang/styles/ocean.ccls")).expect("styles/ocean.ccls"));
//!     app.set_style("Ocean");
//!     // rust-studio: end of style
//! ```

pub use crate::designer::style_text::{FEATURE, STYLES};

const STYLE: &str = "// rust-studio: style";
const STYLE_END: &str = "// rust-studio: end of style";

/// The style `main.rs` sets in its style block.
pub fn style_of(main: &str) -> Option<String> {
    let mut inside = false;
    for line in main.lines() {
        let t = line.trim();
        if t.starts_with(STYLE_END) {
            break;
        }
        if t.starts_with(STYLE) {
            inside = true;
            continue;
        }
        if inside && let Some(rest) = t.strip_prefix("app.set_style(\"") {
            return rest.split('"').next().map(str::to_string);
        }
    }
    None
}

/// The style file `main.rs`'s style block compiles in (`../styles/ocean.ccls`,
/// relative to `src/main.rs`), `None` for a bundled style.
pub fn style_file_of(main: &str) -> Option<String> {
    let mut inside = false;
    for line in main.lines() {
        let t = line.trim();
        if t.starts_with(STYLE_END) {
            break;
        }
        if t.starts_with(STYLE) {
            inside = true;
            continue;
        }
        if inside && let Some(i) = t.find("include_bytes!(\"") {
            return t[i + 16..].split('"').next().map(str::to_string);
        }
    }
    None
}

/// Whether `main.rs` has a style block (its program needs `styles-bundled`).
pub fn has_style(main: &str) -> bool {
    main.lines().any(|l| l.trim().starts_with(STYLE))
}

/// `main` with its style block set to `style` (`None`: removed); `None`
/// when nothing changes or there is no place for it (no `let mut app`).
pub fn with_style(main: &str, style: Option<&str>) -> Option<String> {
    with_style_block(main, style, None)
}

/// `main` with a style block that registers style file `file` (relative
/// to `src/main.rs`: `../styles/ocean.ccls`) and sets its style `style`.
pub fn with_style_file(main: &str, style: &str, file: &str) -> Option<String> {
    with_style_block(main, Some(style), Some(file))
}

fn with_style_block(main: &str, style: Option<&str>, file: Option<&str>) -> Option<String> {
    if style_of(main).as_deref() == style
        && has_style(main) == style.is_some()
        && style_file_of(main).as_deref() == file
    {
        return None;
    }
    let eol = if main.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = main.lines().map(str::to_string).collect();
    // The old block out.
    if let Some(a) = lines
        .iter()
        .position(|l| l.trim().starts_with(STYLE) && !l.trim().starts_with(STYLE_END))
    {
        let b = lines[a..]
            .iter()
            .position(|l| l.trim().starts_with(STYLE_END))
            .map_or(a, |i| a + i);
        lines.drain(a..=b);
    }
    if let Some(style) = style {
        let at = lines.iter().position(|l| {
            let t = l.trim_start();
            t.starts_with("let mut app") && (t.contains("App::lean(") || t.contains("App::new("))
        })?;
        let indent: String = lines[at]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        let file = file.map(|f| f.replace(['"', '\\'], "/"));
        let register = match &file {
            Some(f) => {
                let shown = f.trim_start_matches("../");
                format!(
                    "{indent}ccl::styles::StyleManager::register_style(ccl::styles::Style::from_bytes(include_bytes!(\"{f}\")).expect(\"{shown}\"));"
                )
            }
            None => format!("{indent}ccl::styles::bundled::register_all();"),
        };
        let block = [
            format!("{indent}{STYLE}"),
            register,
            format!("{indent}app.set_style(\"{}\");", style.replace('"', "")),
            format!("{indent}{STYLE_END}"),
        ];
        for (i, l) in block.into_iter().enumerate() {
            lines.insert(at + 1 + i, l);
        }
    }
    let mut out = lines.join(eol);
    if main.ends_with('\n') {
        out.push_str(eol);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_replaces_and_removes_the_block() {
        crate::register();
        let main = crate::lang::rust::project::main_rs(&[]);
        assert_eq!(style_of(&main), None);
        let dark = with_style(&main, Some("Windows11 Dark")).unwrap();
        assert_eq!(style_of(&dark), Some("Windows11 Dark".into()));
        assert!(dark.contains("    ccl::styles::bundled::register_all();\n    app.set_style(\"Windows11 Dark\");\n"), "{dark}");
        assert!(crate::lang::rust::project::is_managed(&dark));
        assert_eq!(with_style(&dark, Some("Windows11 Dark")), None);
        let sys = with_style(&dark, Some("System")).unwrap();
        assert_eq!(style_of(&sys), Some("System".into()));
        assert_eq!(sys.matches(STYLE_END).count(), 1);
        assert_eq!(with_style(&sys, None).unwrap(), main);
        assert_eq!(with_style(&main, None), None);
    }

    #[test]
    fn a_style_file_of_the_project_is_compiled_in() {
        crate::register();
        let main = crate::lang::rust::project::main_rs(&[]);
        let own = with_style_file(&main, "Ocean Dark", "../styles/ocean-dark.ccls").unwrap();
        assert_eq!(style_of(&own), Some("Ocean Dark".into()));
        assert_eq!(
            style_file_of(&own),
            Some("../styles/ocean-dark.ccls".into())
        );
        assert!(
            own.contains(
                "include_bytes!(\"../styles/ocean-dark.ccls\")).expect(\"styles/ocean-dark.ccls\")"
            ),
            "{own}"
        );
        assert!(!own.contains("bundled::register_all"));
        assert_eq!(
            with_style_file(&own, "Ocean Dark", "../styles/ocean-dark.ccls"),
            None
        );
        // Back to a bundled style: the file goes.
        let bundled = with_style(&own, Some("Ocean Dark")).unwrap();
        assert_eq!(style_file_of(&bundled), None);
        assert!(bundled.contains("bundled::register_all"));
        assert_eq!(with_style(&own, None).unwrap(), main);
    }
}
