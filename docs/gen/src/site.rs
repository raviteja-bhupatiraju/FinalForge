//! The help site: page templates (the browser's), the
//! table of contents script and the search page.

use std::fmt::Write as _;
use std::path::Path;

use crate::markdown::escape;
use crate::search::json_str;

/// One page of the help.
#[derive(Clone, Debug)]
pub struct Page {
    /// Path under the output folder, `/`-separated (`guides/designer.html`).
    pub rel: String,
    pub title: String,
    /// The table of contents group (`Guides`, `Standard`...).
    pub section: String,
    /// The page's content (inside `<main>`).
    pub body: String,
}

/// A table of contents entry: a page, or a group of entries.
#[derive(Clone, Debug)]
pub struct TocNode {
    pub title: String,
    pub rel: Option<String>,
    pub children: Vec<TocNode>,
}

/// What differs between the two help sets (Final Forge's and CCL's).
#[derive(Clone, Debug)]
pub struct Brand {
    /// `Final Forge Help`, `CCL Documentation`.
    pub title: &'static str,
    /// The other set's name and its start page relative to this set's root.
    pub other_label: &'static str,
    pub other_href: &'static str,
    /// The search placeholder.
    pub search_hint: &'static str,
    /// Remembers the theme in the browser (shared by both sets of one origin on purpose).
    pub class: &'static str,
}

pub fn root_of(rel: &str) -> String {
    "../".repeat(rel.matches('/').count())
}

const STYLE: &str = include_str!("../assets/style.css");
const APP_JS: &str = include_str!("../assets/app.js");

pub fn write_assets(out: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(out.join("assets"))?;
    std::fs::write(
        out.join("assets/style.css"),
        format!("{STYLE}{}", crate::highlight::web_css()),
    )?;
    std::fs::write(out.join("assets/app.js"), APP_JS)?;
    Ok(())
}

pub fn toc_js(toc: &[TocNode]) -> String {
    fn node(s: &mut String, n: &TocNode) {
        s.push_str("{\"t\":");
        json_str(s, &n.title);
        if let Some(r) = &n.rel {
            s.push_str(",\"u\":");
            json_str(s, r);
        }
        if !n.children.is_empty() {
            s.push_str(",\"c\":[");
            for (i, c) in n.children.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                node(s, c);
            }
            s.push(']');
        }
        s.push('}');
    }
    let mut s = String::from("window.RS_TOC=[");
    for (i, n) in toc.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        node(&mut s, n);
    }
    s.push_str("];\n");
    s
}

/// The browser page: top bar with search and the theme switch, the
/// sidebar (filled by `app.js` from `toc.js`), the content, and the
/// previous / next links.
pub fn html_page(p: &Page, prev: Option<&Page>, next: Option<&Page>, brand: &Brand) -> String {
    let root = root_of(&p.rel);
    let mut nav = String::new();
    if prev.is_some() || next.is_some() {
        nav.push_str("<nav class=\"pager\">");
        match prev {
            Some(q) => {
                let _ = write!(
                    nav,
                    "<a class=\"prev\" href=\"{root}{}\"><span>Previous</span>{}</a>",
                    q.rel,
                    escape(&q.title)
                );
            }
            None => nav.push_str("<span></span>"),
        }
        if let Some(q) = next {
            let _ = write!(
                nav,
                "<a class=\"next\" href=\"{root}{}\"><span>Next</span>{}</a>",
                q.rel,
                escape(&q.title)
            );
        }
        nav.push_str("</nav>");
    }
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} - {brand}</title>
<link rel="stylesheet" href="{root}assets/style.css">
<script>try{{var t=localStorage.getItem("rs-help-theme");if(t)document.documentElement.setAttribute("data-theme",t)}}catch(e){{}}</script>
</head>
<body data-root="{root}" data-page="{rel}" class="{class}">
<header class="topbar">
<button id="nav-toggle" class="icon-btn" aria-label="Contents" title="Contents">&#9776;</button>
<a class="brand" href="{root}index.html"><img src="{root}images/icon.png" alt="" width="20" height="20">{brand}</a>
<a class="other-set" href="{root}{other_href}">{other_label}</a>
<div class="search"><input id="q" type="search" placeholder="{hint}  ( / )" autocomplete="off" aria-label="Search"><div id="results" role="listbox"></div></div>
<button id="theme" class="icon-btn" aria-label="Light or dark" title="Light or dark">&#9680;</button>
</header>
<div class="layout">
<nav id="sidebar" aria-label="Contents"><noscript><a href="{root}index.html#contents">Contents</a></noscript></nav>
<main class="content">
{body}
{nav}
</main>
</div>
<script src="{root}assets/toc.js"></script>
<script src="{root}assets/app.js"></script>
</body>
</html>
"#,
        title = escape(&p.title),
        rel = p.rel,
        body = p.body,
        brand = brand.title,
        class = brand.class,
        other_href = brand.other_href,
        other_label = brand.other_label,
        hint = brand.search_hint,
    )
}
