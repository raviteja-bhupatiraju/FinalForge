//! Markdown to HTML (pulldown-cmark), with the help's conventions:
//! links to `.md` files become links to the `.html` pages, headings get
//! stable ids (`## Anchors` is `#anchors`), and the page's text and
//! headings are kept for the search index; fenced code in a language is
//! highlighted (`highlight`).

use pulldown_cmark::{
    CodeBlockKind, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html,
};

pub struct Rendered {
    pub title: String,
    pub html: String,
}

pub fn heading_id(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if (c == ' ' || c == '-' || c == '_' || c == '/' || c == '.')
            && !out.ends_with('-')
            && !out.is_empty()
        {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

fn rewrite_link(dest: &str) -> String {
    if dest.contains("://") || dest.starts_with("mailto:") || dest.starts_with('#') {
        return dest.to_string();
    }
    let (path, frag) = match dest.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (dest, None),
    };
    let path = match path
        .strip_suffix(".markdown")
        .or_else(|| path.strip_suffix(".md"))
    {
        Some(p) => format!("{p}.html"),
        None => path.to_string(),
    };
    match frag {
        Some(f) => format!("{path}#{f}"),
        None => path,
    }
}

pub fn render(md: &str) -> Rendered {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    let events: Vec<Event> = Parser::new_ext(md, opts).collect();
    let mut out: Vec<Event> = Vec::with_capacity(events.len());
    let mut title = String::new();
    let mut used = std::collections::HashSet::new();
    let mut skip_link_ends = 0;
    let mut i = 0;
    while i < events.len() {
        match &events[i] {
            Event::Start(Tag::Heading {
                level,
                id,
                classes,
                attrs,
            }) => {
                // The heading's text, for its id and the page title.
                let mut text = String::new();
                let mut j = i + 1;
                while j < events.len() && !matches!(events[j], Event::End(TagEnd::Heading(_))) {
                    if let Event::Text(t) | Event::Code(t) = &events[j] {
                        text.push_str(t);
                    }
                    j += 1;
                }
                if *level == HeadingLevel::H1 && title.is_empty() {
                    title = text.clone();
                }
                let mut hid = match id {
                    Some(id) => id.to_string(),
                    None => heading_id(&text),
                };
                if !used.insert(hid.clone()) {
                    let mut n = 2;
                    while !used.insert(format!("{hid}-{n}")) {
                        n += 1;
                    }
                    hid = format!("{hid}-{n}");
                }
                out.push(Event::Start(Tag::Heading {
                    level: *level,
                    id: Some(CowStr::from(hid)),
                    classes: classes.clone(),
                    attrs: attrs.clone(),
                }));
            }
            // A rustdoc path (`Self::alpha_sort`, `crate::x`): text only.
            Event::Start(Tag::Link { dest_url, .. })
                if dest_url.contains("::") && !dest_url.contains("://") =>
            {
                skip_link_ends += 1;
            }
            Event::End(TagEnd::Link) if skip_link_ends > 0 => {
                skip_link_ends -= 1;
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                out.push(Event::Start(Tag::Link {
                    link_type: *link_type,
                    dest_url: CowStr::from(rewrite_link(dest_url)),
                    title: title.clone(),
                    id: id.clone(),
                }));
            }
            // A fenced block in a language: highlighted (unlabeled blocks
            // stay plain).
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(lang)))
                if !lang.trim().is_empty() =>
            {
                let mut code = String::new();
                i += 1;
                while i < events.len() && !matches!(events[i], Event::End(TagEnd::CodeBlock)) {
                    if let Event::Text(t) = &events[i] {
                        code.push_str(t);
                    }
                    i += 1;
                }
                out.push(Event::Html(CowStr::from(crate::highlight::code_block(
                    lang, &code,
                ))));
            }
            e => out.push(e.clone()),
        }
        i += 1;
    }
    let mut html_out = String::new();
    html::push_html(&mut html_out, out.into_iter());
    Rendered {
        title,
        html: html_out,
    }
}

/// Inline Markdown (a description) as HTML without the paragraph.
pub fn inline(md: &str) -> String {
    let r = render(md).html;
    let r = r.trim();
    let r = r
        .strip_prefix("<p>")
        .and_then(|s| s.strip_suffix("</p>"))
        .unwrap_or(r);
    r.to_string()
}

/// The text of an HTML page (tags dropped, entities decoded) and the text
/// of its headings.
pub fn text_of(html: &str) -> (String, String) {
    let mut text = String::new();
    let mut heads = String::new();
    let mut in_head = false;
    let mut in_script = false;
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        let chunk = decode(&rest[..lt]);
        if !in_script {
            text.push_str(&chunk);
            if in_head {
                heads.push_str(&chunk);
            }
        }
        let Some(gt) = rest[lt..].find('>') else {
            break;
        };
        let tag = rest[lt + 1..lt + gt].to_ascii_lowercase();
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        let closing = tag.starts_with('/');
        if matches!(name.as_str(), "h1" | "h2" | "h3" | "h4" | "th") {
            in_head = !closing;
            heads.push(' ');
        }
        if name == "script" || name == "style" {
            in_script = !closing;
        }
        // A highlighted code token's span is within a word.
        if name != "span" {
            text.push(' ');
        }
        rest = &rest[lt + gt + 1..];
    }
    text.push_str(&decode(rest));
    (text, heads)
}

fn decode(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_md_links_and_ids_headings() {
        let r = render(
            "# The form designer\n\nSee [menus](menus.md#the-menu-designer) and [web](https://x.org/a.md).\n\n## Anchors & align\n\n## Anchors & align\n",
        );
        assert_eq!(r.title, "The form designer");
        assert!(
            r.html.contains("href=\"menus.html#the-menu-designer\""),
            "{}",
            r.html
        );
        assert!(r.html.contains("href=\"https://x.org/a.md\""));
        assert!(r.html.contains("<h2 id=\"anchors-align\">"), "{}", r.html);
        assert!(r.html.contains("<h2 id=\"anchors-align-2\">"));
    }

    #[test]
    fn extracts_text_and_headings() {
        let (t, h) = text_of("<h1>Button</h1><p>Runs &amp; clicks</p><script>var x;</script>");
        assert!(t.contains("Runs & clicks") && !t.contains("var x"));
        assert_eq!(h.trim(), "Button");
    }
}
