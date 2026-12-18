//! Templates of several values in one text: `{FirstName} {LastName}`,
//! `{Price:N2} x {Qty}` (LiveBindings' expressions, kept to what a
//! format string does: no scripting).  Each `{Path}` or `{Path:Format}` is
//! a property path (or a dataset field) of the source's current item; the
//! format is a [`format_value`](super::format_value) spec (`N2`, `F1`,
//! `D4`, `P0`, `#,##0.00`).  `{{` and `}}` are literal braces.

use super::convert::format_value;
use crate::reflect::Value;

/// A piece of a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    /// A value: its path, and its format spec (empty: as text).
    Value {
        path: String,
        format: String,
    },
}

/// Whether `s` is a template rather than a single path (it has a `{`).
pub fn is_template(s: &str) -> bool {
    s.contains('{')
}

/// The pieces of template `s`; `Err` for an unclosed `{` or an empty path.
pub fn parse(s: &str) -> Result<Vec<Segment>, String> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                text.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                text.push('}');
            }
            '{' => {
                let mut inner = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => inner.push(c),
                        None => return Err(format!("'{s}': a '{{' is not closed")),
                    }
                }
                let (path, format) = inner
                    .split_once(':')
                    .map_or((inner.as_str(), ""), |(p, f)| (p, f));
                let path = path.trim();
                if path.is_empty() {
                    return Err(format!("'{s}': '{{}}' names no property"));
                }
                if !text.is_empty() {
                    out.push(Segment::Text(std::mem::take(&mut text)));
                }
                out.push(Segment::Value {
                    path: path.to_string(),
                    format: format.trim().to_string(),
                });
            }
            c => text.push(c),
        }
    }
    if !text.is_empty() {
        out.push(Segment::Text(text));
    }
    Ok(out)
}

/// The paths a template reads, in order.
pub fn paths(segments: &[Segment]) -> Vec<&str> {
    segments
        .iter()
        .filter_map(|s| match s {
            Segment::Value { path, .. } => Some(path.as_str()),
            Segment::Text(_) => None,
        })
        .collect()
}

/// The template's text, each value read by `get` (its path; `None`:
/// shown empty) and formatted by its spec.
pub fn render(segments: &[Segment], mut get: impl FnMut(&str) -> Option<Value>) -> String {
    let mut out = String::new();
    for s in segments {
        match s {
            Segment::Text(t) => out.push_str(t),
            Segment::Value { path, format } => {
                let v = get(path).unwrap_or(Value::Nil);
                if format.is_empty() {
                    if !v.is_nil() {
                        out.push_str(&v.to_text());
                    }
                } else {
                    out.push_str(&format_value(&format!("{{0:{format}}}"), &v));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_list_paths_render_values_and_keep_escaped_braces() {
        let t = parse("{First} {Last}").unwrap();
        assert_eq!(paths(&t), ["First", "Last"]);
        let s = render(&t, |p| {
            Some(Value::Str(
                if p == "First" { "Ada" } else { "Lovelace" }.into(),
            ))
        });
        assert_eq!(s, "Ada Lovelace");
        let t = parse("{Price:N2} x {Qty} {{each}}").unwrap();
        let s = render(&t, |p| {
            Some(if p == "Price" {
                Value::Float(1234.5)
            } else {
                Value::Int(3)
            })
        });
        assert_eq!(s, "1,234.50 x 3 {each}");
        assert!(parse("{Open").is_err());
        assert!(parse("{ }").is_err());
    }
}
