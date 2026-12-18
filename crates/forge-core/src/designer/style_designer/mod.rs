//! Tools > Style Designer: makes and edits CCL styles (`.ccls` files, see
//! `ccl::styles`), as Delphi's VCL Style Designer does for VCL styles.
//!
//! A style is a palette (a color for every `clXxx` system color), named
//! colors (`Accent`, `Link`, `HoverBackground`...), system metrics, design
//! values (`CornerRadius`, `FontName`...) and per-class palettes.  The
//! designer opens a bundled style, a style file or the style in use, edits
//! its colors by group with contrast warnings (WCAG ratios of the
//! text/background pairs), derives whole palettes from one accent color,
//! previews the result on real CCL controls at 100, 150 and 200% (light
//! or dark), and saves it, exports it (TOML, JSON, Rust) or puts it into
//! the open project as its application style.
//!
//! This module is the document (what is edited, undo and redo, files);
//! [`preview`] paints the controls, [`ui`] is the window.

pub mod preview;
pub mod ui;

use std::path::{Path, PathBuf};

use ccl::styles::Style;
use ccl::styles::design::StyleSlot;
use ccl::types::{Color, SystemColor};
use ccl::utils::SystemMetric;

pub use ui::{Designer, build, style_designer_dialog};

// ---------------------------------------------------------------------------
// What is edited
// ---------------------------------------------------------------------------

/// One color row of the designer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorEntry {
    pub slot: StyleSlot,
    pub label: &'static str,
}

/// A group of color rows (`Window`, `Text`...).
#[derive(Clone, Copy, Debug)]
pub struct ColorGroup {
    pub name: &'static str,
    pub entries: &'static [ColorEntry],
}

const fn sys(s: SystemColor, label: &'static str) -> ColorEntry {
    ColorEntry {
        slot: StyleSlot::System(s),
        label,
    }
}
const fn named(n: &'static str, label: &'static str) -> ColorEntry {
    ColorEntry {
        slot: StyleSlot::Named(n),
        label,
    }
}

/// Every color a style has, grouped as the designer lists them.
pub const GROUPS: &[ColorGroup] = {
    use SystemColor as S;
    &[
        ColorGroup {
            name: "Window",
            entries: &[
                sys(S::Window, "Window background"),
                sys(S::Form, "Form"),
                sys(S::BtnFace, "Button face, panels"),
                sys(S::AppWorkSpace, "Workspace (MDI)"),
                sys(S::InfoBk, "Hint background"),
                sys(S::Menu, "Menu"),
                sys(S::MenuBar, "Menu bar"),
                sys(S::ScrollBar, "Scroll bar"),
                sys(S::Background, "Desktop"),
            ],
        },
        ColorGroup {
            name: "Text",
            entries: &[
                sys(S::WindowText, "Window text"),
                sys(S::BtnText, "Button text"),
                sys(S::MenuText, "Menu text"),
                sys(S::InfoText, "Hint text"),
                named("Link", "Links"),
                sys(S::HotLight, "Hot-tracked items"),
            ],
        },
        ColorGroup {
            name: "Accent",
            entries: &[
                named("Accent", "Accent"),
                named("AccentText", "Text on the accent"),
                sys(S::Accent, "System accent (clAccent)"),
            ],
        },
        ColorGroup {
            name: "Controls",
            entries: &[
                sys(S::BtnHighlight, "Raised edge"),
                sys(S::Light3D, "Light edge"),
                sys(S::BtnShadow, "Shadow"),
                sys(S::DkShadow3D, "Dark shadow"),
            ],
        },
        ColorGroup {
            name: "Selection",
            entries: &[
                sys(S::Highlight, "Selection"),
                sys(S::HighlightText, "Selected text"),
                sys(S::MenuHighlight, "Highlighted menu item"),
                named("SelectedInactive", "Selection, unfocused"),
            ],
        },
        ColorGroup {
            name: "Borders",
            entries: &[
                named("Border", "Control border"),
                sys(S::WindowFrame, "Window frame"),
                sys(S::ActiveBorder, "Active border"),
                sys(S::InactiveBorder, "Inactive border"),
            ],
        },
        ColorGroup {
            name: "Hover and pressed",
            entries: &[
                named("HoverBackground", "Hover background"),
                named("PressedBackground", "Pressed background"),
            ],
        },
        ColorGroup {
            name: "Disabled",
            entries: &[sys(S::GrayText, "Disabled text")],
        },
        ColorGroup {
            name: "Title bar",
            entries: &[
                sys(S::ActiveCaption, "Title bar"),
                sys(S::CaptionText, "Title bar text"),
                sys(S::GradientActiveCaption, "Title bar gradient"),
                sys(S::InactiveCaption, "Inactive title bar"),
                sys(S::InactiveCaptionText, "Inactive title text"),
                sys(S::GradientInactiveCaption, "Inactive gradient"),
            ],
        },
        ColorGroup {
            name: "Status",
            entries: &[
                named("Error", "Error"),
                named("Warning", "Warning"),
                named("Success", "Success"),
            ],
        },
    ]
};

/// The rows of every group in order: `(group index, entry)`.
pub fn all_entries() -> Vec<(usize, ColorEntry)> {
    GROUPS
        .iter()
        .enumerate()
        .flat_map(|(g, grp)| grp.entries.iter().map(move |e| (g, *e)))
        .collect()
}

/// The system metrics the designer offers (the others are kept as they
/// are), with their labels.
pub const METRICS: &[(SystemMetric, &str)] = &[
    (SystemMetric::BorderWidth, "Border width"),
    (SystemMetric::ScrollBarWidth, "Scroll bar width"),
    (SystemMetric::ScrollBarHeight, "Scroll bar height"),
    (SystemMetric::CaptionHeight, "Title bar height"),
    (SystemMetric::MenuHeight, "Menu height"),
];

// ---------------------------------------------------------------------------
// The document
// ---------------------------------------------------------------------------

/// How many edits undo keeps.
pub const MAX_UNDO: usize = 200;

/// The style being designed, its file and its undo and redo stacks.
#[derive(Clone, Debug)]
pub struct StyleDoc {
    pub style: Style,
    /// The file it was read from or saved to.
    pub path: Option<PathBuf>,
    /// The style as last saved or opened (what "modified" compares with).
    saved: Style,
    undo: Vec<(String, Style)>,
    redo: Vec<(String, Style)>,
    /// The key of the last edit, while further edits with the same key
    /// merge into it (typing a hex value digit by digit).
    merge_key: Option<String>,
}

impl StyleDoc {
    pub fn new(style: Style) -> StyleDoc {
        StyleDoc {
            saved: style.clone(),
            style,
            path: None,
            undo: Vec::new(),
            redo: Vec::new(),
            merge_key: None,
        }
    }

    /// Reads a style file (`.ccls` TOML, or JSON).
    pub fn open(path: &Path) -> Result<StyleDoc, String> {
        let st = Style::load(path)?;
        let mut d = StyleDoc::new(st);
        d.path = Some(path.to_path_buf());
        Ok(d)
    }

    /// Whether the style differs from the file (or from how it started).
    pub fn is_modified(&self) -> bool {
        self.style != self.saved
    }

    /// Changes the style by `f`, as one undo step named `what`; `false`
    /// (and no step) when nothing changed.
    pub fn edit(&mut self, what: &str, f: impl FnOnce(&mut Style)) -> bool {
        self.edit_merging(what, None, f)
    }

    /// [`edit`](Self::edit) that merges with the previous step when both
    /// have the same `key` (one undo step for a value typed in pieces).
    pub fn edit_merging(
        &mut self,
        what: &str,
        key: Option<&str>,
        f: impl FnOnce(&mut Style),
    ) -> bool {
        let before = self.style.clone();
        f(&mut self.style);
        if self.style == before {
            return false;
        }
        let merge = key.is_some() && self.merge_key.as_deref() == key && !self.undo.is_empty();
        if !merge {
            self.undo.push((what.to_string(), before));
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.merge_key = key.map(str::to_string);
        self.redo.clear();
        true
    }

    /// Ends merging: the next edit is a step of its own.
    pub fn seal(&mut self) {
        self.merge_key = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// What undo would take back (`Accent`).
    pub fn undo_name(&self) -> Option<&str> {
        self.undo.last().map(|(w, _)| w.as_str())
    }
    pub fn redo_name(&self) -> Option<&str> {
        self.redo.last().map(|(w, _)| w.as_str())
    }

    /// Takes the last edit back; its name.
    pub fn undo(&mut self) -> Option<String> {
        let (what, st) = self.undo.pop()?;
        self.redo
            .push((what.clone(), std::mem::replace(&mut self.style, st)));
        self.merge_key = None;
        Some(what)
    }

    /// Does the last undone edit again; its name.
    pub fn redo(&mut self) -> Option<String> {
        let (what, st) = self.redo.pop()?;
        self.undo
            .push((what.clone(), std::mem::replace(&mut self.style, st)));
        self.merge_key = None;
        Some(what)
    }

    /// Sets (`Some`) or clears (back to the platform's) a color.
    pub fn set_color(&mut self, slot: StyleSlot, c: Option<Color>) -> bool {
        let label = entry_label(slot);
        self.edit_merging(&label, Some(slot.key()), |st| slot.set(st, c))
    }

    /// Sets or clears a system metric.
    pub fn set_metric(&mut self, m: SystemMetric, v: Option<i32>) -> bool {
        let label = METRICS
            .iter()
            .find(|(x, _)| *x == m)
            .map_or("Metric", |(_, l)| l);
        self.edit_merging(label, Some(&format!("metric:{m:?}")), |st| {
            st.palette_mut().set_metric(m, v)
        })
    }

    /// Sets or clears a design value (`CornerRadius`).
    pub fn set_design(&mut self, key: &str, v: Option<&str>) -> bool {
        let v = v.map(str::trim).filter(|v| !v.is_empty());
        self.edit_merging(key, Some(&format!("design:{key}")), |st| {
            st.set_design_value(key, v)
        })
    }

    /// Replaces the whole palette (Derive from Accent, Make Counterpart),
    /// keeping the name, design values and metrics unless `whole`.
    pub fn replace(&mut self, what: &str, new: Style, whole: bool) -> bool {
        self.edit(what, |st| {
            if whole {
                *st = new;
            } else {
                let (name, design, metrics) =
                    (st.name.clone(), st.design.clone(), st.palette().clone());
                let dark = new.dark;
                *st = new;
                st.name = name;
                st.dark = dark;
                st.design = design;
                for (m, _) in METRICS {
                    if let Some(v) = metrics.metric(*m) {
                        st.palette_mut().set_metric(*m, Some(v));
                    }
                }
            }
        })
    }

    /// Writes the style to `path`: JSON for `.json`, else `.ccls` TOML.
    /// The document then belongs to that file.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        crate::designer::fsutil::write_atomic(path, file_text(&self.style, path).as_bytes())
            .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        self.path = Some(path.to_path_buf());
        self.saved = self.style.clone();
        Ok(())
    }

    /// Writes a copy to `path` in the format its extension names (`.ccls`,
    /// `.json`, `.rs`); the document keeps its own file.
    pub fn export(&self, path: &Path) -> Result<(), String> {
        crate::designer::fsutil::write_atomic(path, file_text(&self.style, path).as_bytes())
            .map_err(|e| format!("Could not write {}: {e}", path.display()))
    }
}

/// The text of a style file named `path`: JSON, Rust or `.ccls` TOML.
pub fn file_text(st: &Style, path: &Path) -> String {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("json") => st.to_json(),
        Some("rs") => to_rust(st),
        _ => format!(
            "# {} (made with the Final Forge Style Designer)\n{}",
            one_line(&st.name),
            st.to_toml()
        ),
    }
}

/// The label of a color row.
pub fn entry_label(slot: StyleSlot) -> String {
    all_entries()
        .iter()
        .find(|(_, e)| e.slot == slot)
        .map_or_else(|| slot.key().to_string(), |(_, e)| e.label.to_string())
}

/// A Rust function that makes the style (`Style::parse` of its text): for
/// a program that keeps its styles in code.
/// DESIGN-21: a style's name on one line, safe inside a comment.
fn one_line(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .replace('"', "'")
}

pub fn to_rust(st: &Style) -> String {
    let ident: String = st
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let ident = ident.trim_matches('_').to_string();
    let ident = if ident.is_empty() || ident.starts_with(|c: char| c.is_ascii_digit()) {
        format!("style_{ident}")
    } else {
        format!("{ident}_style")
    };
    let text = st.to_toml();
    let mut hashes = String::from("#");
    while text.contains(&format!("\"{hashes}")) {
        hashes.push('#');
    }
    format!(
        "/// The \"{}\" style (made with the Final Forge Style Designer).  Register\n/// it with `ccl::styles::StyleManager::register_style({ident}())`, then\n/// `app.set_style({:?})`.\npub fn {ident}() -> ccl::styles::Style {{\n    ccl::styles::Style::parse(r{hashes}\"{text}\"{hashes}).expect(\"a valid style\")\n}}\n",
        one_line(&st.name),
        st.name
    )
}

/// `ocean-dark` for `Ocean Dark`: a file name for a style.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "style".into() } else { out }
}

/// The styles the designer can start from: the bundled ones, then the
/// style in use by the IDE (when it is not the platform's).
pub fn start_styles() -> Vec<Style> {
    let mut v: Vec<Style> = ccl::styles::bundled::ALL
        .iter()
        .filter_map(|(_, t)| Style::parse(t).ok())
        .collect();
    if let Some(cur) = ccl::styles::StyleManager::active_style()
        && !v.iter().any(|s| s.name.eq_ignore_ascii_case(&cur.name))
    {
        v.push((*cur).clone());
    }
    v
}

/// A new style to start with: a copy of `from` named "`from` Copy" (or
/// "My Style").
pub fn new_from(from: Option<&Style>) -> Style {
    match from {
        Some(s) => {
            let mut st = s.clone();
            st.name = format!("{} Copy", s.name);
            st
        }
        None => {
            let mut st = ccl::styles::design::derive_from_accent(
                "My Style",
                Color::Rgb(0x00, 0x78, 0xD4),
                false,
            );
            st.description.clear();
            st
        }
    }
}

/// Puts `style` into the project in `dir`: writes `styles/<slug>.ccls`
/// and makes `src/main.rs`'s style block compile it in and set it.
/// Returns the style file.  The caller updates the manifest's features
/// and reloads open documents (see `Ide::use_style_in_project`).
pub fn write_into_project(dir: &Path, style: &Style) -> Result<PathBuf, String> {
    let main = dir.join("src").join("main.rs");
    let text = std::fs::read_to_string(&main).map_err(|_| {
        "The project has no src/main.rs: the application style is a Rust project's.".to_string()
    })?;
    if !crate::designer::project::is_managed(&text) {
        return Err("src/main.rs has no Final Forge markers: register the style there yourself (StyleManager::register_style, app.set_style).".into());
    }
    let styles = dir.join("styles");
    std::fs::create_dir_all(&styles)
        .map_err(|e| format!("Could not make {}: {e}", styles.display()))?;
    let file = styles.join(format!("{}.ccls", slug(&style.name)));
    crate::designer::fsutil::write_atomic(&file, file_text(style, &file).as_bytes())
        .map_err(|e| format!("Could not write {}: {e}", file.display()))?;
    let rel = format!("../styles/{}.ccls", slug(&style.name));
    if let Some(new) = crate::designer::style_text::with_style_file(&text, &style.name, &rel) {
        crate::designer::fsutil::write_atomic(&main, new.as_bytes())
            .map_err(|e| format!("Could not change {}: {e}", main.display()))?;
    }
    Ok(file)
}

/// The style file a project's `main.rs` compiles in, as a path.
pub fn project_style_file(dir: &Path) -> Option<PathBuf> {
    let main = std::fs::read_to_string(dir.join("src").join("main.rs")).ok()?;
    let rel = crate::designer::style_text::style_file_of(&main)?;
    let p = dir.join("src").join(rel);
    p.exists().then_some(p)
}

#[cfg(test)]
mod design21_tests {
    use super::*;

    /// DESIGN-21: a style name with a line break stays inside the doc comment.
    #[test]
    fn a_name_with_a_line_break_stays_in_the_comment() {
        let st = Style::new("X\npub fn evil() {}", false);
        let text = to_rust(&st);
        for l in text.lines().take_while(|l| !l.starts_with("pub fn ")) {
            assert!(l.starts_with("///"), "{l}");
        }
        assert!(!text.contains("\npub fn evil"));
    }
}
