//! A diagram's own file: which elements it shows and where the user put
//! them, never the model (the code is that).  It lives in the project as
//! `.forge/diagrams/<name>.json`, small and diff-friendly, so a team can
//! keep its diagrams with the code.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// What a diagram shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagramKind {
    /// Types with their members and relations.
    #[default]
    Class,
    /// The modules and their `use` dependencies.
    Modules,
    /// A function's callers and callees (rust-analyzer's call hierarchy).
    Calls,
    /// A form's data bindings: sources and controls with their members,
    /// a line from each source member to the property it sets (drawn by
    /// [`super::links`]).
    Bindings,
    /// A data module's tables, views and queries with their columns and
    /// the foreign keys between them (drawn by [`super::erd_paint`]).
    Erd,
}

/// What a class diagram shows of each type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewOptions {
    pub show_fields: bool,
    pub show_methods: bool,
    /// Only `pub` members.
    pub public_only: bool,
    /// Leaves out the derives of std traits (Debug, Clone...) and the
    /// implementations of std traits.
    pub hide_noise: bool,
    /// Dependencies through method signatures.
    pub show_dependencies: bool,
    /// Modules of other crates (module diagrams).
    pub show_external: bool,
    /// Module diagrams: mark modules that depend on each other (a strongly
    /// connected group of two or more) in red.
    pub mark_cycles: bool,
    /// How the boxes are arranged.
    pub layout: LayoutMode,
}

/// How a diagram's boxes are laid out when the user has not moved them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    /// Layered; wrapped to the window's shape when the drawing would be a
    /// long thin strip.
    #[default]
    Auto,
    /// Layered, never wrapped.
    Layered,
    /// Layered, always wrapped to the window's aspect ratio.
    Compact,
}

impl Default for ViewOptions {
    fn default() -> Self {
        ViewOptions {
            show_fields: true,
            show_methods: true,
            public_only: false,
            hide_noise: true,
            show_dependencies: false,
            show_external: false,
            mark_cycles: true,
            layout: LayoutMode::Auto,
        }
    }
}

/// A diagram file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiagramDoc {
    pub version: u32,
    pub kind: DiagramKind,
    pub title: String,
    /// The shown elements: type ids (`crate::module::Type`), module paths,
    /// or function keys.  For a module diagram empty means all modules.
    pub elements: Vec<String>,
    /// Where the user put them (top-left corners); empty: laid out
    /// automatically.
    pub positions: BTreeMap<String, (i32, i32)>,
    /// Elements whose members are hidden.
    pub collapsed: Vec<String>,
    pub selection: Vec<String>,
    pub options: ViewOptions,
    pub zoom: f64,
    /// A module diagram that follows the default choice of modules (read
    /// from the model each time) instead of a list the user made.
    pub auto_scope: bool,
    /// The project's language id (`rust`, `python`...), for the notation of
    /// types and what counts as noise; empty: Rust.  Not saved.
    #[serde(skip)]
    pub lang: String,
    /// The window's width over its height, for the compact layout; 0: unknown.  Not saved.
    #[serde(skip)]
    pub aspect: f64,
    /// The window's size in pixels (0: unknown), to judge how readable a drawing would be.  Not saved.
    #[serde(skip)]
    pub view_size: (i32, i32),
}

impl DiagramDoc {
    pub fn new(kind: DiagramKind, title: &str) -> Self {
        DiagramDoc {
            version: 1,
            kind,
            title: title.to_string(),
            zoom: 1.0,
            ..Default::default()
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default() + "\n"
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut d: DiagramDoc = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if d.zoom <= 0.0 {
            d.zoom = 1.0;
        }
        Ok(d)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text)
    }

    /// Writes the file when its text changed.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = self.to_json();
        if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
            return Ok(());
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        ccl::fsutil::write_atomic(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Shows `id` too (at the end).
    pub fn add(&mut self, id: &str) -> bool {
        if self.elements.iter().any(|e| e == id) {
            return false;
        }
        self.elements.push(id.to_string());
        true
    }

    /// Stops showing `id` (the code keeps it).
    pub fn remove(&mut self, id: &str) {
        self.elements.retain(|e| e != id);
        self.positions.remove(id);
        self.collapsed.retain(|e| e != id);
        self.selection.retain(|e| e != id);
    }

    /// Follows a rename of an element.
    pub fn rename(&mut self, old: &str, new: &str) {
        for e in self
            .elements
            .iter_mut()
            .chain(self.collapsed.iter_mut())
            .chain(self.selection.iter_mut())
        {
            if e == old {
                *e = new.to_string();
            }
        }
        if let Some(p) = self.positions.remove(old) {
            self.positions.insert(new.to_string(), p);
        }
    }
}

/// The folder of a project's diagrams.
pub fn diagrams_dir(root: &Path) -> PathBuf {
    root.join(".forge").join("diagrams")
}

/// A diagram's file name from its title (`app::shapes` is
/// `app.shapes.json`).
pub fn file_name_for(title: &str) -> String {
    let mut s: String = title
        .replace("::", ".")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    let s = s.trim_matches(['_', '.']).to_string();
    format!("{}.json", if s.is_empty() { "diagram" } else { &s })
}

/// Whether `path` is a diagram file (in some project's `.forge/diagrams`).
pub fn is_diagram_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "json")
        && path
            .parent()
            .is_some_and(|d| d.ends_with(Path::new(".forge").join("diagrams")))
}

/// The project a diagram file belongs to.
pub fn project_of_diagram(path: &Path) -> Option<PathBuf> {
    path.parent()?.parent()?.parent().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_file_round_trip() {
        let mut d = DiagramDoc::new(DiagramKind::Class, "app::shapes");
        d.add("app::shapes::Circle");
        d.add("app::shapes::Shape");
        assert!(!d.add("app::shapes::Shape"));
        d.positions.insert("app::shapes::Circle".into(), (40, 120));
        d.collapsed.push("app::shapes::Shape".into());
        d.options.public_only = true;
        let text = d.to_json();
        assert!(text.contains("\"kind\": \"class\""), "{text}");
        let back = DiagramDoc::from_json(&text).unwrap();
        assert_eq!(back, d);
        // Older or partial files load with defaults.
        let partial = DiagramDoc::from_json("{\"kind\":\"modules\",\"elements\":[]}").unwrap();
        assert_eq!(
            (partial.kind, partial.zoom, partial.options.show_fields),
            (DiagramKind::Modules, 1.0, true)
        );
        let mut r = back.clone();
        r.rename("app::shapes::Circle", "app::shapes::Disc");
        assert_eq!(r.positions.get("app::shapes::Disc"), Some(&(40, 120)));
        r.remove("app::shapes::Shape");
        assert_eq!(r.elements, ["app::shapes::Disc"]);
        assert!(r.collapsed.is_empty());
        let dir = std::env::temp_dir().join(format!("rs-diagram-{}", std::process::id()));
        let path = diagrams_dir(&dir).join(file_name_for("app::shapes"));
        assert!(path.ends_with(Path::new(".forge/diagrams/app.shapes.json")));
        d.save(&path).unwrap();
        assert_eq!(DiagramDoc::load(&path).unwrap(), d);
        assert!(is_diagram_file(&path));
        assert_eq!(project_of_diagram(&path).as_deref(), Some(dir.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(file_name_for("Calls of fn main()"), "Calls_of_fn_main.json");
    }
}
