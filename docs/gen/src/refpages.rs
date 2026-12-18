//! The component reference pages: one per class, one per palette page,
//! and the reference's index.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::components::{ClassDoc, Model, kind_name};
use crate::markdown::{escape, inline};
use crate::site::Page;

/// What the snippets need to know about the sources.
pub struct SnippetInfo {
    /// Words of CCL's prelude (`Button` is written bare, others with
    /// their path).
    pub prelude: Vec<String>,
    /// The palette's default events (`PaintBox` -> `OnPaint`).
    pub default_events: HashMap<String, String>,
}

impl SnippetInfo {
    pub fn read(lib_rs: &str, palette_rs: &str) -> SnippetInfo {
        let mut prelude = Vec::new();
        if let Some(start) = lib_rs.find("pub mod prelude {") {
            let body = &lib_rs[start..];
            let end = body.find("\n}").unwrap_or(body.len());
            prelude = body[..end]
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect();
        }
        let mut default_events = HashMap::new();
        if let Some(start) = palette_rs.find("pub fn default_event") {
            let body = &palette_rs[start..];
            let end = body.find("_ => return None").unwrap_or(body.len());
            for line in body[..end].lines().filter(|l| l.contains("=>")) {
                let (lhs, rhs) = line.split_once("=>").unwrap();
                let event = rhs.split('"').nth(1).unwrap_or("").to_string();
                for (i, part) in lhs.split('"').enumerate() {
                    if i % 2 == 1 && !event.is_empty() {
                        default_events.insert(part.to_string(), event.clone());
                    }
                }
            }
        }
        SnippetInfo {
            prelude,
            default_events,
        }
    }

    pub fn type_name(&self, c: &ClassDoc) -> String {
        let short = c
            .type_path
            .rsplit("::")
            .next()
            .unwrap_or(&c.name)
            .to_string();
        if self.prelude.iter().any(|w| *w == short) || c.type_path.is_empty() {
            short
        } else {
            c.type_path.clone()
        }
    }
}

/// `Button1Click` -> `button1_click` (as Final Forge names handlers).
pub fn snake(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, ch) in chars.iter().enumerate() {
        if ch.is_ascii_uppercase() {
            let prev_lower =
                i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = chars.get(i + 1).is_some_and(|c| c.is_ascii_lowercase());
            if i > 0 && (prev_lower || (next_lower && chars[i - 1].is_ascii_uppercase())) {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_ascii_alphanumeric() || *ch == '_' {
            out.push(*ch);
        }
    }
    out
}

fn icon(c: &str, root: &str) -> String {
    format!(
        "<img class=\"cls-icon\" src=\"{root}components/icons/{c}.png\" alt=\"\" width=\"16\" height=\"16\">"
    )
}

/// A plain-text listing of every class's own members (for the people who write
/// `docs/src/component-guides/*.toml`: the names `start` and `events` may use).
pub fn members_dump(model: &Model) -> String {
    let mut s = String::from(
        "# Members per class: own members (introduced by the class) and the inherited names.
# Written by the docs generator; names in `start` / `events` of a guide must appear here.

",
    );
    for b in &model.bases {
        let _ = writeln!(s, "## {} (base, {} heirs)", b.name, b.heirs);
        for p in b.props.iter().filter(|p| p.depth == 0) {
            let _ = writeln!(
                s,
                "  P {} [{}] {}",
                p.path,
                kind_name(p.kind),
                first_line(&p.description)
            );
        }
        for e in &b.events {
            let _ = writeln!(s, "  E {} {}", e.name, first_line(&e.description));
        }
        s.push('\n');
    }
    for cat in &model.categories {
        for name in &cat.classes {
            let Some(c) = model.classes.get(name) else {
                continue;
            };
            let _ = writeln!(
                s,
                "## {} [{}] {} parent={}",
                c.name,
                c.category,
                c.type_path,
                c.parent.as_deref().unwrap_or("-")
            );
            let _ = writeln!(s, "  purpose: {}", c.purpose);
            for p in c.props.iter().filter(|p| p.depth == 0 && p.from.is_none()) {
                let vals = if p.values.is_empty() {
                    String::new()
                } else {
                    format!(" {{{}}}", p.values.join("|"))
                };
                let _ = writeln!(
                    s,
                    "  P {} [{}]{vals} default={} {}",
                    p.path,
                    kind_name(p.kind),
                    p.default,
                    first_line(&p.description)
                );
            }
            for e in c
                .events
                .iter()
                .filter(|e| e.from.is_none() && !e.name.contains('.'))
            {
                let _ = writeln!(s, "  E {} {}", e.name, first_line(&e.description));
            }
            let inh: Vec<String> = c
                .props
                .iter()
                .filter(|p| p.depth == 0 && p.from.is_some())
                .map(|p| p.path.clone())
                .chain(
                    c.events
                        .iter()
                        .filter(|e| e.from.is_some() && !e.name.contains('.'))
                        .map(|e| e.name.clone()),
                )
                .collect();
            let _ = writeln!(s, "  inherited ({}): {}", inh.len(), inh.join(", "));
            s.push('\n');
        }
    }
    s
}

/// The first sentence of a description (for lists).
pub fn first_line(d: &str) -> String {
    let b = d.as_bytes();
    match (0..b.len().saturating_sub(1))
        .find(|&i| b[i] == b'.' && b[i + 1] == b' ' && (i == 0 || b[i - 1] != b'.'))
    {
        Some(i) => d[..=i].to_string(),
        None => d.to_string(),
    }
}

pub fn category_page(model: &Model, idx: usize) -> Page {
    let cat = &model.categories[idx];
    let mut b = String::new();
    b.push_str("<p class=\"crumbs\"><a href=\"../index.html\">CCL</a> &rsaquo; <a href=\"index.html\">Component reference</a></p>\n");
    let _ = write!(b, "<h1>{}</h1>\n", escape(&cat.name));
    if cat.slug == "other-classes" {
        b.push_str("<p class=\"lead\">Classes that are registered (so <code>.rfm</code> files can name them) but are not on the Tool Palette: forms and frames, and items their parents' editors make (menu items, tab sheets, tool buttons...).</p>\n");
    } else {
        let _ = write!(
            b,
            "<p class=\"lead\">The components on the <b>{}</b> page of the Tool Palette, in palette order. Click one on the palette, then click the form to place it.</p>\n",
            escape(&cat.name)
        );
    }
    b.push_str("<div class=\"table-wrap\"><table class=\"classes\"><tbody>\n");
    for name in &cat.classes {
        if let Some(c) = model.classes.get(name) {
            let _ = write!(
                b,
                "<tr><td class=\"nowrap\">{}<a href=\"{n}.html\">{n}</a></td><td>{}</td></tr>\n",
                icon(name, "../"),
                inline(&c.purpose),
                n = escape(name)
            );
        }
    }
    b.push_str("</tbody></table></div>\n");
    Page {
        rel: format!("components/{}.html", cat.slug),
        title: format!("{} page", cat.name),
        section: "Component reference".into(),
        body: b,
    }
}

pub fn reference_index(model: &Model) -> Page {
    let mut b = String::new();
    b.push_str(
        "<p class=\"crumbs\"><a href=\"../index.html\">CCL</a></p>\n<h1>Component reference</h1>\n",
    );
    let _ = write!(
        b,
        "<p class=\"lead\">Every component CCL offers ({} classes), with its properties, events, defaults and an example. These pages are generated from CCL itself: each class is created and its published properties are read, so they match the Object Inspector.</p>\n",
        model.classes.len()
    );
    b.push_str("<h2 id=\"palette-pages\">By palette page</h2>\n<div class=\"cards\">\n");
    for cat in &model.categories {
        let first: Vec<String> = cat.classes.iter().take(6).map(|c| escape(c)).collect();
        let _ = write!(
            b,
            "<a class=\"card\" href=\"{}.html\"><b>{}</b><span class=\"count\">{}</span><small>{}{}</small></a>\n",
            cat.slug,
            escape(&cat.name),
            cat.classes.len(),
            first.join(", "),
            if cat.classes.len() > 6 { ", ..." } else { "" }
        );
    }
    b.push_str("</div>\n<h2 id=\"a-z\">A to Z</h2>\n<ul class=\"az\">\n");
    for (name, c) in &model.classes {
        let _ = write!(
            b,
            "<li>{}<a href=\"{n}.html\">{n}</a> <small>{}</small></li>\n",
            icon(name, "../"),
            escape(&c.category),
            n = escape(name)
        );
    }
    b.push_str("</ul>\n");
    Page {
        rel: "components/index.html".into(),
        title: "Component reference".into(),
        section: "Component reference".into(),
        body: b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_handlers_as_the_ide() {
        assert_eq!(snake("Button1Click"), "button1_click");
        assert_eq!(snake("OKButtonClick"), "ok_button_click");
        assert_eq!(snake("PaintBox1Paint"), "paint_box1_paint");
    }

    #[test]
    fn reads_default_events() {
        let palette = "pub fn default_event(class: &str) -> Option<&'static str> {\n    Some(match x {\n        \"PaintBox\" | \"Image\" => \"OnPaint\",\n        \"Thread\" => \"OnBegin\",\n        _ => return None,\n    })\n}";
        let info = SnippetInfo::read(
            "pub mod prelude {\n    pub use crate::stdctrls::{Button, Edit};\n}\n",
            palette,
        );
        assert_eq!(
            info.default_events.get("Image").map(String::as_str),
            Some("OnPaint")
        );
        assert_eq!(
            info.default_events.get("Thread").map(String::as_str),
            Some("OnBegin")
        );
        assert!(info.prelude.contains(&"Button".to_string()));
    }
}
