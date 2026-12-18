//! Dataset export (Lazarus' `TCSVExporter`, `TSimpleJSONExporter`,
//! `TSimpleXMLExporter`, the HTML export of `TJvDBGrid`): the records a
//! dataset shows, as CSV, JSON, HTML or XML text, or a file.  The
//! columns are the dataset's visible persistent fields (with their
//! labels) or every field.
//!
//! `DataSetExporter` is the component: `DataSet`, `FileName`,
//! `ExportFormat`, `Execute`.

use super::fields::PersistentField;
use super::memory::{json_string, json_value};
use super::{DataSetCore, FieldValue};
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};

crate::ccl_enum! {
    /// The format of an export.
    pub enum ExportFormat {
        Csv => "efCSV",
        Json => "efJSON",
        Html => "efHTML",
        Xml => "efXML",
    }
}

impl ExportFormat {
    /// The format of a file named `path` (by extension; CSV otherwise).
    pub fn for_path(path: &str) -> ExportFormat {
        match std::path::Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .as_deref()
        {
            Some("json") => ExportFormat::Json,
            Some("html" | "htm") => ExportFormat::Html,
            Some("xml") => ExportFormat::Xml,
            _ => ExportFormat::Csv,
        }
    }
}

/// How an export writes.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    /// CSV's separator.
    pub separator: char,
    /// A header row (CSV) or the column titles (HTML).
    pub header: bool,
    /// Values as shown (`DisplayFormat`), not as stored.
    pub display_text: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            separator: ',',
            header: true,
            display_text: false,
        }
    }
}

/// The columns exported: field index, name, title, and how it is shown.
fn columns(
    core: &DataSetCore,
    fields: &[PersistentField],
) -> Vec<(usize, String, String, Option<PersistentField>)> {
    let shown: Vec<&PersistentField> = fields.iter().filter(|p| p.visible).collect();
    if shown.is_empty() {
        return core
            .fields()
            .iter()
            .enumerate()
            .map(|(i, f)| (i, f.name.clone(), f.name.clone(), None))
            .collect();
    }
    shown
        .into_iter()
        .filter_map(|p| {
            core.field_index(&p.field_name).map(|i| {
                (
                    i,
                    core.fields()[i].name.clone(),
                    p.caption().to_string(),
                    Some(p.clone()),
                )
            })
        })
        .collect()
}

fn text(v: &FieldValue, p: Option<&PersistentField>, o: &ExportOptions) -> String {
    match p {
        Some(p) if o.display_text => p.display(v),
        _ => v.display(),
    }
}

fn xml_escape(s: &str) -> String {
    // XCUT-18: characters XML 1.0 forbids (most control characters) are dropped.
    s.chars()
        .filter(|c| !matches!(*c as u32, 0..=8 | 0xB | 0xC | 0xE..=0x1F))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn csv_field(s: &str, sep: char) -> String {
    if s.contains([sep, '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// The records `core` shows, exported as `format`.
pub fn export(
    core: &DataSetCore,
    fields: &[PersistentField],
    format: ExportFormat,
    o: &ExportOptions,
) -> String {
    let cols = columns(core, fields);
    let mut out = String::new();
    // Each record is encoded on its own (several threads for a big set, joined in record order).
    let recs: Vec<&super::Row> = core.records().collect();
    let encode = |f: &(dyn Fn(&super::Row) -> String + Sync)| -> Vec<String> {
        crate::par::par_map_min(&recs, 4096, |r| f(r))
    };
    match format {
        ExportFormat::Csv => {
            let line = |cells: Vec<String>| {
                cells
                    .iter()
                    .map(|c| csv_field(c, o.separator))
                    .collect::<Vec<_>>()
                    .join(&o.separator.to_string())
            };
            if o.header {
                out.push_str(&line(
                    cols.iter()
                        .map(|c| {
                            if o.display_text {
                                c.2.clone()
                            } else {
                                c.1.clone()
                            }
                        })
                        .collect(),
                ));
                out.push_str("\r\n");
            }
            for l in encode(&|r| {
                line(
                    cols.iter()
                        .map(|(i, _, _, p)| text(&r.values[*i], p.as_ref(), o))
                        .collect(),
                ) + "\r\n"
            }) {
                out.push_str(&l);
            }
        }
        ExportFormat::Json => {
            out.push('[');
            let objects = encode(&|r| {
                let mut s = String::new();
                for (n, (i, name, _, p)) in cols.iter().enumerate() {
                    if n > 0 {
                        s.push_str(", ");
                    }
                    let v = &r.values[*i];
                    let value = if o.display_text && p.is_some() && !v.is_null() {
                        json_string(&text(v, p.as_ref(), o))
                    } else {
                        json_value(v)
                    };
                    s.push_str(&format!("{}: {value}", json_string(name)));
                }
                s.push('}');
                s
            });
            for (k, obj) in objects.iter().enumerate() {
                out.push_str(if k > 0 { ",\n  {" } else { "\n  {" });
                out.push_str(obj);
            }
            out.push_str("\n]\n");
        }
        ExportFormat::Html => {
            out.push_str("<table>\n");
            if o.header {
                out.push_str("  <tr>");
                for c in &cols {
                    out.push_str(&format!("<th>{}</th>", xml_escape(&c.2)));
                }
                out.push_str("</tr>\n");
            }
            for l in encode(&|r| {
                let mut s = String::from("  <tr>");
                for (i, _, _, p) in &cols {
                    let align = p
                        .as_ref()
                        .filter(|p| p.alignment == crate::types::Alignment::RightJustify)
                        .map_or("", |_| " align=\"right\"");
                    s.push_str(&format!(
                        "<td{align}>{}</td>",
                        xml_escape(&text(&r.values[*i], p.as_ref(), o))
                    ));
                }
                s.push_str("</tr>\n");
                s
            }) {
                out.push_str(&l);
            }
            out.push_str("</table>\n");
        }
        ExportFormat::Xml => {
            out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<records>\n");
            for l in encode(&|r| {
                let mut s = String::from("  <record>");
                for (i, name, _, p) in &cols {
                    let tag: String = name
                        .chars()
                        .map(|c| {
                            if c.is_alphanumeric() || c == '_' {
                                c
                            } else {
                                '_'
                            }
                        })
                        .collect();
                    let v = &r.values[*i];
                    if v.is_null() {
                        s.push_str(&format!("<{tag}/>"));
                    } else {
                        s.push_str(&format!(
                            "<{tag}>{}</{tag}>",
                            xml_escape(&text(v, p.as_ref(), o))
                        ));
                    }
                }
                s.push_str("</record>\n");
                s
            }) {
                out.push_str(&l);
            }
            out.push_str("</records>\n");
        }
    }
    out
}

/// Exports dataset `id` as `format`.
pub fn export_data_set(
    app: &App,
    id: ComponentId,
    format: ExportFormat,
    o: &ExportOptions,
) -> Result<String, String> {
    let ds = app
        .get_dyn(id)
        .and_then(|c| c.as_data_set())
        .ok_or("not a dataset")?;
    if !ds.core().active() {
        return Err("the dataset is not open".into());
    }
    let fields: Vec<PersistentField> = ds.persistent_fields().iter().cloned().collect();
    Ok(export(ds.core(), &fields, format, o))
}

/// `DataSetExporter`: writes a dataset's records to `FileName`.
#[derive(Debug)]
pub struct DataSetExporter {
    pub(crate) base: ComponentBase,
    /// `DataSet`.
    pub data_set: Option<ComponentId>,
    pub file_name: String,
    /// `ExportFormat` (`efCSV` and the file's extension decide: see
    /// [`ExportFormat::for_path`]).
    pub format: ExportFormat,
    /// CSV's `Delimiter` (one character).
    pub delimiter: String,
    /// `HeaderRow`.
    pub header_row: bool,
    /// `UseDisplayText`: values as shown.
    pub use_display_text: bool,
}

impl Default for DataSetExporter {
    fn default() -> Self {
        DataSetExporter {
            base: ComponentBase::default(),
            data_set: None,
            file_name: String::new(),
            format: ExportFormat::Csv,
            delimiter: ",".into(),
            header_row: true,
            use_display_text: false,
        }
    }
}

impl DataSetExporter {
    fn options(&self) -> ExportOptions {
        ExportOptions {
            separator: self.delimiter.chars().next().unwrap_or(','),
            header: self.header_row,
            display_text: self.use_display_text,
        }
    }
    /// The export as text.
    pub fn export_to_string(&self, app: &App) -> Result<String, String> {
        export_data_set(
            app,
            self.data_set.ok_or("DataSet is not set")?,
            self.format,
            &self.options(),
        )
    }
    /// `Execute`: writes `FileName`.
    pub fn execute(&self, app: &App) -> Result<(), String> {
        if self.file_name.is_empty() {
            return Err("FileName is empty".into());
        }
        let text = self.export_to_string(app)?;
        std::fs::write(&self.file_name, text).map_err(|e| format!("{}: {e}", self.file_name))
    }
}

crate::impl_component!(DataSetExporter, class = "DataSetExporter", base = base);

impl Component for DataSetExporter {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.data_set == Some(component) {
            self.data_set = None;
        }
    }
}

crate::published! {
    impl DataSetExporter {
        @base base;
        DataSet: Ref { get(s) s.data_set; set(s, v) s.data_set = v; }
        #[meta(editor = "file")] FileName: Str (file_name);
        ExportFormat: Ident (format);
        Delimiter: Str (delimiter);
        HeaderRow: Bool (header_row);
        UseDisplayText: Bool (use_display_text);
    }
}

#[cfg(test)]
mod xcut18_tests {
    use super::xml_escape;

    #[test]
    fn xml_escape_drops_forbidden_control_characters() {
        assert_eq!(xml_escape("a\u{0}b\u{1b}c\td&<"), "abc\td&amp;&lt;");
    }
}
