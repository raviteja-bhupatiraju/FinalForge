//! Text the property grid shows around its rows: the description pane,
//! the tooltip, set chips, type-ahead, the shortcut list.

use super::rows::GridRow;
use crate::graphics::TextMetrics;
use crate::reflect::PropKind;
use crate::types::*;

/// The members of a set value written `[a, b]`.
pub(crate) fn parse_set(text: &str) -> Vec<String> {
    text.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// The shortcuts a `ShortCut` drop-down offers (any other can be typed).
pub fn common_shortcuts() -> Vec<&'static str> {
    let mut v = vec![
        "",
        "Ctrl+N",
        "Ctrl+O",
        "Ctrl+S",
        "Shift+Ctrl+S",
        "Ctrl+P",
        "Ctrl+W",
        "Ctrl+Q",
        "Ctrl+Z",
        "Ctrl+Y",
        "Ctrl+X",
        "Ctrl+C",
        "Ctrl+V",
        "Ctrl+A",
        "Ctrl+F",
        "Ctrl+H",
        "Ctrl+G",
        "Ctrl+D",
        "Ctrl+E",
        "Ctrl+R",
        "Ctrl+T",
        "Ctrl+B",
        "Ctrl+I",
        "Ctrl+U",
        "Ctrl+Ins",
        "Shift+Ins",
        "Shift+Del",
        "Del",
        "Ins",
        "Ctrl+Del",
        "Esc",
        "Enter",
        "Ctrl+Enter",
        "Ctrl+F4",
        "Alt+F4",
        "Ctrl+Tab",
    ];
    const F: [&str; 12] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    ];
    v.extend(F);
    v
}

/// The chips a set value shows: its first `max` members, then `+k` for the rest.
pub fn set_chips(value: &str, max: usize) -> Vec<String> {
    let members = parse_set(value);
    let mut out: Vec<String> = members.iter().take(max).cloned().collect();
    if members.len() > max {
        out.push(format!("+{}", members.len() - max));
    }
    out
}

/// The row after `from` (wrapping) whose name starts with `prefix` (case blind): type-ahead.
pub fn typeahead_match(names: &[&str], from: usize, prefix: &str) -> Option<usize> {
    if prefix.is_empty() || names.is_empty() {
        return None;
    }
    let p = prefix.to_ascii_lowercase();
    let n = names.len();
    // A growing prefix may stay on the current row.
    let start = if prefix.chars().count() > 1 {
        from
    } else {
        from + 1
    };
    (0..n)
        .map(|k| (start + k) % n)
        .find(|&i| names[i].to_ascii_lowercase().starts_with(&p))
}

/// A short type name for the tooltip and the description pane.
pub fn kind_label(r: &GridRow) -> &'static str {
    match r.kind {
        None => "Category",
        Some(PropKind::Bool) => "Boolean",
        Some(PropKind::Int) => "Integer",
        Some(PropKind::Float) => "Number",
        Some(PropKind::Str) => "Text",
        Some(PropKind::Ident) => "Enumeration",
        Some(PropKind::Set) => "Set",
        Some(PropKind::Color) => "Color",
        Some(PropKind::ShortCut) => "Shortcut",
        Some(PropKind::Ref) => "Component",
        Some(PropKind::Strings) => "Strings",
        Some(PropKind::Object) => "Object",
        Some(PropKind::Collection) => "Collection",
        Some(PropKind::Event) => "Event",
        Some(PropKind::Picture) => "Picture",
    }
}

/// The description pane text of a row: its path (or name), and what it
/// holds or how it is edited.
pub fn describe(r: &GridRow) -> (String, String) {
    let list = |v: &[String]| {
        let shown: Vec<&str> = v.iter().take(6).map(|s| s.as_str()).collect();
        format!(
            "{}{}",
            shown.join(", "),
            if v.len() > 6 { ", ..." } else { "" }
        )
    };
    let Some(kind) = r.kind else {
        return (
            r.name.clone(),
            if r.description.is_empty() {
                "Category.".to_string()
            } else {
                r.description.clone()
            },
        );
    };
    let detail = match (&r.member, kind) {
        (Some(m), _) => format!(
            "Member {m} of the set {}. Click to include or exclude it.",
            r.path
        ),
        (None, PropKind::Bool) => "Boolean. Click the box to toggle it.".to_string(),
        (None, PropKind::Int) => "Integer.".to_string(),
        (None, PropKind::Float) => "Number.".to_string(),
        (None, PropKind::Str) => "Text.".to_string(),
        (None, PropKind::Ident) => format!("One of: {}. Double-click to cycle.", list(&r.values)),
        (None, PropKind::Set) => format!("A set of: {}.", list(&r.values)),
        (None, PropKind::Color) => {
            "Color: a name (clRed, clBtnFace) or $BBGGRR. Click ... for a color dialog.".to_string()
        }
        (None, PropKind::ShortCut) => "Keyboard shortcut, e.g. Ctrl+S.".to_string(),
        (None, PropKind::Ref) => "Reference to another component on the form.".to_string(),
        (None, PropKind::Strings) => "List of lines. Click ... to edit.".to_string(),
        (None, PropKind::Object) => "Nested properties. Click + to expand.".to_string(),
        (None, PropKind::Collection) => "Collection of items. Click ... to edit.".to_string(),
        (None, PropKind::Event) => "Event handler. Double-click to name a handler.".to_string(),
        (None, PropKind::Picture) => {
            "Picture. Click ... to load one from a file (PNG, BMP, ICO) or clear it.".to_string()
        }
    };
    // A guided row: its help and what to do next, instead of the type's generic line.
    let detail = if !r.guide.is_empty() && r.member.is_none() {
        format!("{}. {}", r.description.trim_end_matches('.'), r.guide)
    } else {
        detail
    };
    let detail = if r.description.is_empty() || r.member.is_some() || !r.guide.is_empty() {
        detail
    } else {
        format!("{}. {detail}", r.description.trim_end_matches('.'))
    };
    if let Some(b) = &r.bound {
        return (
            r.path.clone(),
            format!("Bound: {b}. Right-click to edit or remove the binding."),
        );
    }
    (r.path.clone(), detail)
}

/// The tooltip of a property: its path with the type, then the description.
pub fn hint_of(r: &GridRow) -> String {
    let (title, detail) = describe(r);
    crate::richhint::Hint::rich(format!("{title}  ({})", kind_label(r)), detail, "").text()
}

/// `text` over two lines: the first fits `w1` pixels (cut at a space), the rest goes on the second.
pub(crate) fn wrap_two(m: &dyn TextMetrics, text: &str, w1: i32, font: &Font) -> (String, String) {
    let mut end = 0;
    for (i, _) in text.match_indices(' ') {
        if m.text_width(&text[..i], font) > w1 {
            break;
        }
        end = i;
    }
    if m.text_width(text, font) <= w1 {
        return (text.to_string(), String::new());
    }
    (
        text[..end].to_string(),
        text[end..].trim_start().to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_renderers_text() {
        assert_eq!(set_chips("[fsBold, fsItalic]", 3), ["fsBold", "fsItalic"]);
        assert_eq!(set_chips("[a, b, c, d, e]", 3), ["a", "b", "c", "+2"]);
        assert!(set_chips("[]", 3).is_empty());
    }

    #[test]
    fn type_ahead_finds_the_next_name_and_wraps() {
        let names = ["Name", "Left", "Layout", "Top", "Tag"];
        assert_eq!(typeahead_match(&names, 0, "l"), Some(1));
        assert_eq!(
            typeahead_match(&names, 1, "l"),
            Some(2),
            "the same letter again goes on"
        );
        assert_eq!(typeahead_match(&names, 1, "la"), Some(2));
        assert_eq!(typeahead_match(&names, 4, "t"), Some(3), "wraps around");
        assert_eq!(typeahead_match(&names, 0, "x"), None);
    }

    #[test]
    fn the_tooltip_names_the_type_and_the_description() {
        let mut r = GridRow::blank("Caption", "Caption", 0, Some(PropKind::Str));
        r.description = "The text shown".into();
        let h = crate::richhint::Hint::parse(&hint_of(&r));
        assert!(
            h.title.starts_with("Caption") && h.title.contains("Text"),
            "{h:?}"
        );
        assert!(h.description.contains("The text shown"), "{h:?}");
    }
}
