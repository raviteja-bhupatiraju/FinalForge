//! $NAME: a static site generator.  Every content/*.md becomes
//! site/<name>.html in templates/page.html; site/index.html lists the
//! pages (with content/index.md above the list).

use std::path::Path;

use pulldown_cmark::{Options, Parser, html};

const PAGE: &str = include_str!("../templates/page.html");
const STYLE: &str = include_str!("../templates/style.css");

/// A page made from a Markdown file.
#[derive(Debug, PartialEq)]
struct Page {
    slug: String,
    title: String,
    html: String,
}

/// The page for the Markdown `text` of `<slug>.md`; its title is the
/// first `# ` heading (else the slug).
fn render(slug: &str, text: &str) -> Page {
    let title = text.lines().find_map(|l| l.strip_prefix("# ")).map_or_else(|| slug.to_string(), |t| t.trim().to_string());
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut body = String::new();
    html::push_html(&mut body, Parser::new_ext(text, options));
    Page { slug: slug.to_string(), title, html: body }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A whole HTML document: the template with the title and body put in.
fn layout(title: &str, body: &str) -> String {
    PAGE.replace("{{title}}", &escape(title)).replace("{{body}}", body)
}

/// The index's body: `intro`, then a link to each page by title.
fn index(intro: &str, pages: &[Page]) -> String {
    let mut sorted: Vec<&Page> = pages.iter().collect();
    sorted.sort_by(|a, b| a.title.cmp(&b.title));
    let mut body = format!("{intro}<ul class=\"pages\">\n");
    for p in sorted {
        body.push_str(&format!("<li><a href=\"{}.html\">{}</a></li>\n", p.slug, escape(&p.title)));
    }
    body.push_str("</ul>\n");
    body
}

fn main() -> std::io::Result<()> {
    let (content, site) = (Path::new("content"), Path::new("site"));
    std::fs::create_dir_all(site)?;
    let mut paths: Vec<_> = std::fs::read_dir(content)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md")).collect();
    paths.sort();
    let (mut pages, mut intro, mut title) = (Vec::new(), String::new(), "$NAME".to_string());
    for path in paths {
        let slug = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let page = render(&slug, &std::fs::read_to_string(&path)?);
        if slug == "index" {
            (intro, title) = (page.html, page.title);
            continue;
        }
        std::fs::write(site.join(format!("{slug}.html")), layout(&page.title, &page.html))?;
        println!("{} -> site/{slug}.html", path.display());
        pages.push(page);
    }
    std::fs::write(site.join("index.html"), layout(&title, &index(&intro, &pages)))?;
    std::fs::write(site.join("style.css"), STYLE)?;
    println!("Wrote {} pages and site/index.html: open it in a browser.", pages.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_is_the_first_heading() {
        let page = render("intro", "Some text\n\n# Hello *there*\n\n## Later\n");
        assert_eq!(page.title, "Hello *there*");
        assert!(page.html.contains("<h1>Hello <em>there</em></h1>"), "{}", page.html);
        assert_eq!(render("plain", "no heading").title, "plain");
    }

    #[test]
    fn tables_are_on() {
        assert!(render("t", "| a | b |\n|---|---|\n| 1 | 2 |\n").html.contains("<table>"));
    }

    #[test]
    fn the_index_links_every_page_by_title() {
        let pages = [render("b", "# Beta"), render("a", "# Alpha")];
        let body = index("<p>Hi</p>", &pages);
        assert!(body.starts_with("<p>Hi</p>"));
        assert!(body.find("Alpha").unwrap() < body.find("Beta").unwrap());
        assert!(body.contains("<a href=\"b.html\">Beta</a>"));
    }

    #[test]
    fn titles_are_escaped() {
        assert!(layout("a < b", "").contains("<title>a &lt; b</title>"));
    }
}
