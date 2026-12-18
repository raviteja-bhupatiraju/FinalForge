//! Culture deltas (.NET's localizable forms, `Form1.de.resx`): a
//! `Form1.de.rfm` beside `Form1.rfm` holding only what the culture changes,
//! captions and hints, and sizes or positions where the text is longer:
//!
//! ```text
//! object Form1: Form
//!   Caption = 'Kunden'
//!   object Button1: Button
//!     Caption = '&Speichern'
//!     Width = 96
//!   end
//! end
//! ```
//!
//! The nesting does not matter: components are found by name in the form.
//! [`register_delta`](super::register_delta) and
//! [`load_dir`](super::load_dir) make them known; a form loaded while its
//! culture (or the language of it) is the UI culture gets them, and
//! [`set_ui_culture`](super::set_ui_culture) re-applies them to the open
//! forms (restoring what the previous culture changed first).

use crate::reflect::Value;
use crate::rfm::RfmError;

/// One property a delta sets.
#[derive(Clone, Debug, PartialEq)]
pub struct DeltaEntry {
    /// The component (empty: the form itself).
    pub component: String,
    /// Its class (written into the `.rfm`; not used to apply).
    pub class: String,
    /// The property path (`Caption`, `Font.Size`, `EditLabel.Caption`).
    pub property: String,
    pub value: Value,
}

/// A form's culture delta.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delta {
    /// The form's name (`Form1`).
    pub form: String,
    /// The form's class (`Form`, `TForm1`).
    pub class: String,
    pub entries: Vec<DeltaEntry>,
}

impl Delta {
    /// An empty delta of `form`.
    pub fn new(form: &str, class: &str) -> Delta {
        Delta {
            form: form.to_string(),
            class: class.to_string(),
            entries: Vec::new(),
        }
    }

    /// Reads a delta's `.rfm` text.
    pub fn parse(text: &str) -> Result<Delta, RfmError> {
        let (form, class, list) = crate::rfm::delta_assignments(text)?;
        Ok(Delta {
            form,
            class,
            entries: list
                .into_iter()
                .map(|(component, class, property, value)| DeltaEntry {
                    component,
                    class,
                    property,
                    value,
                })
                .collect(),
        })
    }

    /// The value the delta gives `property` of `component` (empty: the
    /// form).
    pub fn get(&self, component: &str, property: &str) -> Option<&Value> {
        self.entries
            .iter()
            .find(|e| {
                e.component.eq_ignore_ascii_case(component)
                    && e.property.eq_ignore_ascii_case(property)
            })
            .map(|e| &e.value)
    }

    /// Sets (or adds) what the delta gives `property` of `component`.
    pub fn set(&mut self, component: &str, class: &str, property: &str, value: Value) {
        match self.entries.iter_mut().find(|e| {
            e.component.eq_ignore_ascii_case(component) && e.property.eq_ignore_ascii_case(property)
        }) {
            Some(e) => e.value = value,
            None => self.entries.push(DeltaEntry {
                component: component.to_string(),
                class: class.to_string(),
                property: property.to_string(),
                value,
            }),
        }
    }

    /// Drops what the delta gives `property` of `component`.
    pub fn remove(&mut self, component: &str, property: &str) {
        self.entries.retain(|e| {
            !(e.component.eq_ignore_ascii_case(component)
                && e.property.eq_ignore_ascii_case(property))
        });
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The delta as `.rfm` text (the form's properties, then one block per
    /// component, in the order they were set).
    pub fn to_rfm(&self) -> String {
        let mut out = format!(
            "object {}: {}\n",
            self.form,
            if self.class.is_empty() {
                "Form"
            } else {
                &self.class
            }
        );
        let line = |out: &mut String, indent: &str, e: &DeltaEntry| {
            out.push_str(&format!(
                "{indent}{} = {}\n",
                e.property,
                crate::rfm::value_text(&e.value)
            ));
        };
        for e in self.entries.iter().filter(|e| e.component.is_empty()) {
            line(&mut out, "  ", e);
        }
        let mut seen: Vec<&str> = Vec::new();
        for e in self.entries.iter().filter(|e| !e.component.is_empty()) {
            if seen.iter().any(|s| s.eq_ignore_ascii_case(&e.component)) {
                continue;
            }
            seen.push(&e.component);
            let class = if e.class.is_empty() {
                "Component"
            } else {
                &e.class
            };
            out.push_str(&format!("  object {}: {}\n", e.component, class));
            for x in self
                .entries
                .iter()
                .filter(|x| x.component.eq_ignore_ascii_case(&e.component))
            {
                line(&mut out, "    ", x);
            }
            out.push_str("  end\n");
        }
        out.push_str("end\n");
        out
    }
}

/// The culture of a delta file's name: `Form1.de-AT.rfm` -> `de-AT`
/// (`None` for `Form1.rfm`).
pub fn culture_of_file(path: &std::path::Path) -> Option<String> {
    let ext = path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("rfm") && !ext.eq_ignore_ascii_case("lfm") {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    let (_, culture) = stem.rsplit_once('.')?;
    is_culture_name(culture).then(|| culture.to_string())
}

/// Whether `s` looks like a culture name (`de`, `de-AT`, `zh-Hans-CN`,
/// `pt_BR`).
pub fn is_culture_name(s: &str) -> bool {
    let mut parts = s.split(['-', '_']);
    let lang = parts.next().unwrap_or("");
    (2..=3).contains(&lang.len())
        && lang.chars().all(|c| c.is_ascii_alphabetic())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Where the delta of form file `form` for `culture` lives
/// (`src/unit1.rfm` -> `src/unit1.de.rfm`).
pub fn delta_path(form: &std::path::Path, culture: &str) -> std::path::PathBuf {
    let stem = form.file_stem().and_then(|s| s.to_str()).unwrap_or("form");
    let ext = form.extension().and_then(|s| s.to_str()).unwrap_or("rfm");
    form.with_file_name(format!("{stem}.{culture}.{ext}"))
}

/// The cultures form file `form` has deltas for (files beside it).
pub fn delta_cultures(form: &std::path::Path) -> Vec<String> {
    let Some(stem) = form.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let dir = form
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let mut out: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let s = p.file_stem()?.to_str()?.to_string();
            let (base, _) = s.rsplit_once('.')?;
            if !base.eq_ignore_ascii_case(stem) {
                return None;
            }
            culture_of_file(&p)
        })
        .collect();
    out.sort();
    out
}
