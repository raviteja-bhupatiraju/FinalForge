//! The manual: the help as one book, made on the user's machine from the
//! installed HTML help, so the installer carries neither a PDF nor an EPUB.
//!
//! * EPUB 3: a zip of one XHTML file per page, the pictures, a style sheet and a
//!   contents page.  Nothing but this module is needed.
//! * PDF: the pages as one print-styled page, printed by the system's Edge or
//!   Chrome (`--headless --print-to-pdf`).
//!
//! The book is the help's pages of `guides/` and `components/` (the component reference: the
//! palette pages and a page for every class) in the order of the help's contents
//! (`assets/toc.js`).  Links between pages stay links, links out of the book lose their
//! target, ids are prefixed with their page's name so that two pages can have the same
//! heading.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::help::file_url;
use crate::brand;

/// What a manual is called and says of itself: the IDE's help, or the CCL documentation beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Book {
    pub title: &'static str,
    pub description: &'static str,
    /// The help's own name for files and ids (`final-forge`, `ccl`).
    pub id: &'static str,
}

/// The IDE's help.
pub const IDE_BOOK: Book = Book {
    title: "Final Forge Manual",
    description: brand::DESCRIPTION,
    id: brand::EXE_STEM,
};

/// The CCL documentation (the `ccl` folder of the help): CCL as a library.
pub const CCL_BOOK: Book = Book {
    title: "CCL Manual",
    description: "CCL, the component library: guides and the component reference.",
    id: "ccl",
};

/// One page of the book: a guide, or a page of the component reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    /// The group of the contents it is in (`Getting started`, `Component reference: Standard`).
    pub section: String,
    /// What names it in the book: the file name without `.html` (`first-run`); a reference
    /// page's has `c-` in front (`c-Button`), as `guides/charts.html` and `components/charts.html`
    /// are two pages.
    pub stem: String,
    /// The folder of the help it is from (`guides`, `components`).
    pub dir: &'static str,
    /// The page's content, as the help's pages have it.
    pub body: String,
}

/// The folder and the book name of the help's page `rel` (`components/Button.html`: `components`,
/// `c-Button`), when the book has such pages.
fn page_key(rel: &str) -> Option<(&'static str, String)> {
    if let Some(f) = rel.strip_prefix("guides/").filter(|f| !f.contains('/')) {
        return Some(("guides", f.strip_suffix(".html")?.to_string()));
    }
    let f = rel
        .strip_prefix("components/")
        .filter(|f| !f.contains('/'))?;
    Some(("components", format!("c-{}", f.strip_suffix(".html")?)))
}

/// `path` as a page or a picture of the help, from the page in folder `dir`
/// (`../components/Button.html` from `guides` is `components/Button.html`).
fn resolve(dir: &str, path: &str) -> Option<String> {
    let mut segs: Vec<&str> = dir.split('/').collect();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                segs.pop()?;
            }
            s => segs.push(s),
        }
    }
    Some(segs.join("/"))
}

/// The pages of the help in `dir`, in the order of its contents: the guides, then the component
/// reference (its palette pages, each followed by its classes).
pub fn chapters(dir: &Path) -> Result<Vec<Chapter>, String> {
    let js = std::fs::read_to_string(dir.join("assets/toc.js"))
        .map_err(|e| format!("the help's contents (assets/toc.js): {e}"))?;
    let json = js
        .trim()
        .strip_prefix("window.RS_TOC=")
        .ok_or("assets/toc.js is not the help's contents")?
        .trim_end_matches(';');
    let toc: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("assets/toc.js: {e}"))?;
    let mut found: Vec<(String, String, String)> = Vec::new();
    collect_pages(&toc, "", "", &mut found);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (section, title, rel) in found {
        let Some((folder, stem)) = page_key(&rel) else {
            continue;
        };
        if !seen.insert(stem.clone()) {
            continue;
        }
        let html = std::fs::read_to_string(dir.join(&rel)).map_err(|e| format!("{rel}: {e}"))?;
        let Some(body) = main_body(&html) else {
            continue;
        };
        out.push(Chapter {
            title,
            section,
            stem,
            dir: folder,
            body: without_crumbs(body),
        });
    }
    if out.is_empty() {
        return Err("the help has no pages to make a manual from".into());
    }
    Ok(out)
}

/// `(group, title, page)` for every page of the contents; the groups are the contents' sections,
/// and a palette page's classes are a group of their own (`Component reference: Standard`).
fn collect_pages(
    nodes: &serde_json::Value,
    top: &str,
    group: &str,
    out: &mut Vec<(String, String, String)>,
) {
    let Some(list) = nodes.as_array() else { return };
    for n in list {
        let title = n.get("t").and_then(|t| t.as_str()).unwrap_or_default();
        let page = n.get("u").and_then(|u| u.as_str());
        if top.is_empty() {
            // A section of the contents.
            if let Some(children) = n.get("c") {
                collect_pages(children, title, title, out);
            }
            continue;
        }
        if let Some(u) = page {
            out.push((group.to_string(), title.to_string(), u.to_string()));
        }
        if let Some(children) = n.get("c") {
            collect_pages(children, top, &format!("{top}: {title}"), out);
        }
    }
}

/// The reference pages start with a trail of links (`Help > Component reference > Standard`):
/// a book has its contents.
fn without_crumbs(body: &str) -> String {
    const OPEN: &str = "<p class=\"crumbs\">";
    if let Some(i) = body.find(OPEN)
        && let Some(len) = body[i..].find("</p>")
    {
        return format!("{}{}", &body[..i], body[i + len + 4..].trim_start());
    }
    body.to_string()
}

/// `&name;` as `&#number;` for the names XML does not have (an EPUB is XML), and the tags HTML
/// leaves open (`<img ...>`) closed.
fn xhtml(html: &str) -> String {
    const NAMES: &[(&str, u32)] = &[
        ("nbsp", 160),
        ("middot", 183),
        ("rsaquo", 8250),
        ("lsaquo", 8249),
        ("mdash", 8212),
        ("ndash", 8211),
        ("hellip", 8230),
        ("rarr", 8594),
        ("larr", 8592),
        ("copy", 169),
        ("reg", 174),
        ("times", 215),
        ("laquo", 171),
        ("raquo", 187),
        ("lsquo", 8216),
        ("rsquo", 8217),
        ("ldquo", 8220),
        ("rdquo", 8221),
        ("bull", 8226),
        ("trade", 8482),
        ("deg", 176),
    ];
    let mut text = html.to_string();
    for (name, n) in NAMES {
        text = text.replace(&format!("&{name};"), &format!("&#{n};"));
    }
    let mut out = String::with_capacity(text.len() + 64);
    let mut rest = text.as_str();
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tag = &rest[i..];
        let Some(end) = tag.find('>') else {
            out.push_str(tag);
            rest = "";
            break;
        };
        let name_len = tag[1..]
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(tag.len() - 1);
        let is_void = ["img", "br", "hr", "col", "input", "wbr"].contains(&&tag[1..1 + name_len]);
        if is_void && !tag[..end].ends_with('/') {
            out.push_str(&tag[..end]);
            out.push_str(" />");
        } else {
            out.push_str(&tag[..=end]);
        }
        rest = &tag[end + 1..];
    }
    out.push_str(rest);
    out
}

/// What a page says between its header and its Previous / Next links.
fn main_body(html: &str) -> Option<&str> {
    const OPEN: &str = "<main class=\"content\">";
    let start = html.find(OPEN)? + OPEN.len();
    let rest = &html[start..];
    let end = rest
        .find("<nav class=\"pager\">")
        .or_else(|| rest.find("</main>"))?;
    Some(rest[..end].trim())
}

/// Calls `f` with the value of each ` attr="value"` and puts what it returns (the whole
/// attribute, or nothing to drop it) in its place.  Quotes in text are `&quot;`, so a
/// match is always in a tag.
fn map_attr(html: &str, pat: &str, mut f: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(html.len() + html.len() / 16);
    let mut rest = html;
    while let Some(i) = rest.find(pat) {
        out.push_str(&rest[..i]);
        let after = &rest[i + pat.len()..];
        let Some(end) = after.find('"') else {
            out.push_str(&rest[i..]);
            return out;
        };
        out.push_str(&f(&after[..end]));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// How a chapter's links and pictures are written.
struct Form<'a> {
    /// Chapters of the book, to know which links stay.
    stems: &'a HashSet<String>,
    /// An EPUB has a file per chapter; the PDF's page has one document.
    epub: bool,
    /// What goes before a picture's path in the help (`components/icons/Button.png`): nothing in
    /// an EPUB (the pictures are in it under their paths), the help's folder in the print page.
    base: &'a str,
}

impl Form<'_> {
    /// Where `v`, a link in the page `here` (folder `dir`), goes in the book; none when it leaves it.
    fn href(&self, here: &str, dir: &str, v: &str) -> Option<String> {
        if v.starts_with("http://") || v.starts_with("https://") || v.starts_with("mailto:") {
            return Some(v.to_string());
        }
        let (path, frag) = match v.split_once('#') {
            Some((p, f)) => (p, Some(f).filter(|f| !f.is_empty())),
            None => (v, None),
        };
        let stem = if path.is_empty() {
            here.to_string()
        } else {
            page_key(&resolve(dir, path)?)?.1
        };
        if !self.stems.contains(&stem) {
            return None;
        }
        let id = match frag {
            Some(f) => format!("{stem}--{f}"),
            None => stem.clone(),
        };
        Some(if self.epub {
            format!("{stem}.xhtml#{id}")
        } else {
            format!("#{id}")
        })
    }

    /// The content of chapter `c`, and the pictures it uses (their paths in the help).
    fn rewrite(&self, c: &Chapter) -> (String, Vec<String>) {
        let (here, dir) = (c.stem.as_str(), c.dir);
        let body = xhtml(&c.body);
        let body = map_attr(&body, " id=\"", |v| format!(" id=\"{here}--{v}\""));
        let body = map_attr(&body, " href=\"", |v| {
            self.href(here, dir, v)
                .map(|h| format!(" href=\"{h}\""))
                .unwrap_or_default()
        });
        let mut pictures = Vec::new();
        let body = map_attr(&body, " src=\"", |v| {
            match resolve(dir, v).filter(|p| {
                !v.contains(':') && (p.starts_with("images/") || p.starts_with("components/icons/"))
            }) {
                Some(path) => {
                    let new = format!(" src=\"{}{path}\"", self.base);
                    if !pictures.contains(&path) {
                        pictures.push(path);
                    }
                    new
                }
                None => format!(" src=\"{v}\""),
            }
        });
        (body, pictures)
    }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const STYLE: &str = "\
body { font-family: serif; line-height: 1.45; margin: 0 1em; }
h1, h2, h3, h4 { font-family: sans-serif; line-height: 1.2; }
h1 { margin-top: 1.2em; }
img { max-width: 100%; height: auto; }
pre, code, kbd { font-family: monospace; font-size: 0.9em; }
pre { white-space: pre-wrap; overflow-wrap: anywhere; background: #f3f3f3; padding: 0.6em; border-radius: 4px; }
code { background: #f3f3f3; padding: 0 0.2em; }
pre code { background: none; padding: 0; }
kbd { border: 1px solid #999; border-radius: 3px; padding: 0 0.3em; }
table { border-collapse: collapse; margin: 0.8em 0; }
th, td { border: 1px solid #bbb; padding: 0.25em 0.5em; text-align: left; vertical-align: top; }
blockquote { margin: 0.8em 0; padding: 0.1em 1em; border-left: 4px solid #c0481f; background: #faf3ef; }
a:not([href]) { color: inherit; text-decoration: none; }
";

fn media_type(name: &str) -> Option<&'static str> {
    match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "svg" => Some("image/svg+xml"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// `secs` since 1970 as `2026-10-30T12:00:00Z`.
fn utc_stamp(secs: u64) -> String {
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn now_stamp() -> String {
    utc_stamp(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

/// Writes the EPUB of the help in `help_dir` to `out`; the number of guides in it.
pub fn build_epub(help_dir: &Path, out: &Path) -> Result<usize, String> {
    build_epub_of(IDE_BOOK, help_dir, out)
}

/// Writes the EPUB of `book`, whose help is in `help_dir`, to `out`.
pub fn build_epub_of(book: Book, help_dir: &Path, out: &Path) -> Result<usize, String> {
    let chapters = chapters(help_dir)?;
    let stems: HashSet<String> = chapters.iter().map(|c| c.stem.clone()).collect();
    let form = Form {
        stems: &stems,
        epub: true,
        base: "",
    };
    let title = book.title.to_string();
    let version = env!("CARGO_PKG_VERSION");

    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let e = |e: zip::result::ZipError| e.to_string();
    let w = |e: std::io::Error| e.to_string();
    let put = |z: &mut zip::ZipWriter<std::io::BufWriter<std::fs::File>>,
               name: &str,
               data: &[u8],
               opts|
     -> Result<(), String> {
        z.start_file(name, opts).map_err(e)?;
        z.write_all(data).map_err(w)
    };

    // The mimetype comes first and is not compressed (what readers look for).
    put(&mut z, "mimetype", b"application/epub+zip", stored)?;
    put(
        &mut z,
        "META-INF/container.xml",
        b"<?xml version=\"1.0\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>\n",
        deflated,
    )?;
    put(&mut z, "OEBPS/style.css", STYLE.as_bytes(), deflated)?;

    let mut pictures: Vec<String> = Vec::new();
    for c in &chapters {
        let (body, used) = form.rewrite(c);
        for p in used {
            if !pictures.contains(&p) {
                pictures.push(p);
            }
        }
        let page = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" lang=\"en\" xml:lang=\"en\">\n<head>\n<meta charset=\"utf-8\"/>\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n</head>\n<body>\n<section id=\"{}\">\n{body}\n</section>\n</body>\n</html>\n",
            xml(&c.title),
            c.stem
        );
        put(
            &mut z,
            &format!("OEBPS/{}.xhtml", c.stem),
            page.as_bytes(),
            deflated,
        )?;
    }

    // The pictures the guides use (a missing file is left out of the book, not an error).
    let mut manifest_images = String::new();
    for (i, name) in pictures.iter().enumerate() {
        let (Some(mt), Ok(data)) = (media_type(name), std::fs::read(help_dir.join(name))) else {
            continue;
        };
        put(&mut z, &format!("OEBPS/{name}"), &data, stored)?;
        manifest_images.push_str(&format!(
            "<item id=\"img{i}\" href=\"{}\" media-type=\"{mt}\"/>\n",
            xml(name)
        ));
    }

    // The contents page: the sections of the help's contents, the guides under them.
    let mut nav = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"en\" xml:lang=\"en\">\n<head><meta charset=\"utf-8\"/><title>Contents</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n<body>\n<nav epub:type=\"toc\" id=\"toc\">\n<h1>Contents</h1>\n<ol>\n",
    );
    let mut section: Option<&str> = None;
    for c in &chapters {
        if section != Some(c.section.as_str()) {
            if section.is_some() {
                nav.push_str("</ol></li>\n");
            }
            nav.push_str(&format!("<li><span>{}</span>\n<ol>\n", xml(&c.section)));
            section = Some(&c.section);
        }
        nav.push_str(&format!(
            "<li><a href=\"{}.xhtml\">{}</a></li>\n",
            c.stem,
            xml(&c.title)
        ));
    }
    nav.push_str("</ol></li>\n</ol>\n</nav>\n</body>\n</html>\n");
    put(&mut z, "OEBPS/nav.xhtml", nav.as_bytes(), deflated)?;

    let mut opf = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"id\">urn:{}:manual:{version}</dc:identifier>\n<dc:title>{}</dc:title>\n<dc:creator>{}</dc:creator>\n<dc:language>en</dc:language>\n<dc:description>{}</dc:description>\n<meta property=\"dcterms:modified\">{}</meta>\n</metadata>\n<manifest>\n<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n<item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n",
        book.id,
        xml(&title),
        xml(brand::NAME),
        xml(book.description),
        now_stamp()
    );
    for c in &chapters {
        opf.push_str(&format!(
            "<item id=\"c-{0}\" href=\"{0}.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
            c.stem
        ));
    }
    opf.push_str(&manifest_images);
    opf.push_str("</manifest>\n<spine>\n");
    for c in &chapters {
        opf.push_str(&format!("<itemref idref=\"c-{}\"/>\n", c.stem));
    }
    opf.push_str("</spine>\n</package>\n");
    put(&mut z, "OEBPS/content.opf", opf.as_bytes(), deflated)?;

    z.finish().map_err(e)?;
    Ok(chapters.len())
}

/// The whole manual as one page for printing: a title, the contents, every guide
/// starting on a new page.  Pictures are read from `help_dir`.
pub fn book_html(help_dir: &Path) -> Result<String, String> {
    book_html_of(IDE_BOOK, help_dir)
}

/// The print page of `book`, whose help is in `help_dir`.
pub fn book_html_of(book: Book, help_dir: &Path) -> Result<String, String> {
    let chapters = chapters(help_dir)?;
    let stems: HashSet<String> = chapters.iter().map(|c| c.stem.clone()).collect();
    let base = format!("{}/", file_url(help_dir));
    let form = Form {
        stems: &stems,
        epub: false,
        base: &base,
    };
    let title = book.title.to_string();

    let mut html = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{t}</title>\n<style>\n{STYLE}\
         @page {{ size: A4; margin: 18mm 16mm; }}\n\
         body {{ margin: 0; font-size: 10.5pt; }}\n\
         .cover {{ height: 240mm; display: flex; flex-direction: column; justify-content: center; }}\n\
         .cover h1 {{ font-size: 34pt; margin: 0; }}\n\
         .cover p {{ font-size: 13pt; color: #555; }}\n\
         section.chapter {{ break-before: page; }}\n\
         .toc {{ break-before: page; }}\n\
         .toc ol {{ list-style: none; padding-left: 1.2em; }}\n\
         .toc > ol {{ padding-left: 0; }}\n\
         h1, h2, h3 {{ break-after: avoid; }}\n\
         pre, img, blockquote, tr {{ break-inside: avoid; }}\n\
         img {{ max-height: 230mm; }}\n\
         </style>\n</head>\n<body>\n<div class=\"cover\"><h1>{t}</h1><p>{d}</p><p>Version {v}</p></div>\n<nav class=\"toc\">\n<h1>Contents</h1>\n<ol>\n",
        t = xml(&title),
        d = xml(book.description),
        v = env!("CARGO_PKG_VERSION"),
    );
    let mut section: Option<&str> = None;
    for c in &chapters {
        if section != Some(c.section.as_str()) {
            if section.is_some() {
                html.push_str("</ol></li>\n");
            }
            html.push_str(&format!("<li><strong>{}</strong>\n<ol>\n", xml(&c.section)));
            section = Some(&c.section);
        }
        html.push_str(&format!(
            "<li><a href=\"#{}\">{}</a></li>\n",
            c.stem,
            xml(&c.title)
        ));
    }
    html.push_str("</ol></li>\n</ol>\n</nav>\n");
    for c in &chapters {
        let (body, _) = form.rewrite(c);
        html.push_str(&format!(
            "<section class=\"chapter\" id=\"{}\">\n{body}\n</section>\n",
            c.stem
        ));
    }
    html.push_str("</body>\n</html>\n");
    Ok(html)
}

/// The Edge or Chrome that prints the PDF: `FINAL_FORGE_PDF_BROWSER`, then the usual
/// places of Edge (every Windows 10 and 11 has it), Chrome and Chromium.
pub fn find_browser() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("FINAL_FORGE_PDF_BROWSER")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
            let Some(base) = std::env::var_os(var).map(PathBuf::from) else {
                continue;
            };
            candidates.push(base.join(r"Microsoft\Edge\Application\msedge.exe"));
            candidates.push(base.join(r"Google\Chrome\Application\chrome.exe"));
            candidates.push(base.join(r"Chromium\Application\chrome.exe"));
        }
    } else if cfg!(target_os = "macos") {
        for app in ["Microsoft Edge", "Google Chrome", "Chromium"] {
            candidates.push(PathBuf::from(format!(
                "/Applications/{app}.app/Contents/MacOS/{app}"
            )));
        }
    }
    if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
        return Some(found);
    }
    let path = std::env::var_os("PATH")?;
    [
        "microsoft-edge",
        "microsoft-edge-stable",
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "chrome",
    ]
    .iter()
    .find_map(|name| {
        std::env::split_paths(&path)
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    })
}

/// Writes the PDF of the help in `help_dir` to `out` with `browser`.
pub fn build_pdf(help_dir: &Path, out: &Path, browser: &Path) -> Result<(), String> {
    build_pdf_of(IDE_BOOK, help_dir, out, browser)
}

/// Writes the PDF of `book`, whose help is in `help_dir`, to `out` with `browser`.
pub fn build_pdf_of(book: Book, help_dir: &Path, out: &Path, browser: &Path) -> Result<(), String> {
    let html = book_html_of(book, help_dir)?;
    // One folder (and browser profile) per build: two builds of one process do not share them.
    static BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let work = std::env::temp_dir().join(format!(
        "final-forge-manual-{}-{}",
        std::process::id(),
        BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let result = print(&work, &html, out, browser);
    // The browser's helper processes may still hold the profile folder for a moment.
    for _ in 0..5 {
        if std::fs::remove_dir_all(&work).is_ok() || !work.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    result
}

fn print(work: &Path, html: &str, out: &Path, browser: &Path) -> Result<(), String> {
    let page = work.join("manual.html");
    std::fs::write(&page, html).map_err(|e| format!("{}: {e}", page.display()))?;
    // DESIGN-24: print inside the work folder; the old PDF stays until a new one exists.
    let made = work.join("manual.pdf");
    let _ = std::fs::remove_file(&made);
    let mut cmd = std::process::Command::new(browser);
    // A profile of its own: with the user's, a running browser takes the request and this process ends at once.
    cmd.arg("--headless")
        .arg("--disable-gpu")
        .arg("--no-first-run")
        .arg("--no-pdf-header-footer")
        .arg("--allow-file-access-from-files")
        .arg(format!(
            "--user-data-dir={}",
            work.join("profile").display()
        ))
        .arg(format!("--print-to-pdf={}", made.display()))
        .arg(file_url(&page))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{}: {e}", browser.display()))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > Duration::from_secs(240) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the browser did not finish printing in four minutes".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
    match std::fs::metadata(&made) {
        Ok(m) if m.len() > 0 => {}
        _ => return Err(format!("{} made no PDF", browser.display())),
    }
    if std::fs::rename(&made, out).is_err() {
        std::fs::copy(&made, out).map_err(|e| format!("{}: {e}", out.display()))?;
        let _ = std::fs::remove_file(&made);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DESIGN-24: a failed print keeps the old PDF.
    #[test]
    fn a_failed_print_keeps_the_old_pdf() {
        let dir = std::env::temp_dir().join(format!("ff-manual-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("old.pdf");
        std::fs::write(&out, "old").unwrap();
        let r = print(&dir, "<p>x</p>", &out, &dir.join("no-such-browser"));
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "old");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn stems(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn takes_the_content_without_the_pager() {
        let html = "<body><main class=\"content\">\n<h1 id=\"a\">A</h1>\n<p>x</p>\n<nav class=\"pager\"><a href=\"b.html\">Next</a></nav>\n</main></body>";
        assert_eq!(main_body(html), Some("<h1 id=\"a\">A</h1>\n<p>x</p>"));
        assert_eq!(
            main_body("<main class=\"content\"><p>x</p></main>"),
            Some("<p>x</p>")
        );
        assert_eq!(main_body("<p>no main</p>"), None);
    }
    fn chapter(stem: &str, dir: &'static str, body: &str) -> Chapter {
        Chapter {
            title: stem.into(),
            section: "S".into(),
            stem: stem.into(),
            dir,
            body: body.into(),
        }
    }

    #[test]
    fn ids_links_and_pictures_follow_the_chapter() {
        let all = stems(&["first-run", "vscode", "charts", "c-charts", "c-Button"]);
        let epub = Form {
            stems: &all,
            epub: true,
            base: "",
        };
        let (body, pics) = epub.rewrite(&chapter(
            "first-run",
            "guides",
            "<h2 id=\"intro\">I</h2><a href=\"#intro\">up</a> <a href=\"vscode.html\">v</a> <a href=\"vscode.html#keys\">k</a> <a href=\"../components/Button.html#Caption\">B</a> <a href=\"../components/charts.html\">C</a> <a href=\"charts.html\">G</a> <a href=\"../index.html\">home</a> <a href=\"https://x.org/a#b\">w</a> <img src=\"../images/a.png\" alt=\"a\" /><img src=\"../images/a.png\" alt=\"again\" />&nbsp;&middot;<br>",
        ));
        assert!(body.contains("<h2 id=\"first-run--intro\">"), "{body}");
        assert!(
            body.contains("<a href=\"first-run.xhtml#first-run--intro\">up</a>"),
            "{body}"
        );
        assert!(
            body.contains("<a href=\"vscode.xhtml#vscode\">v</a>"),
            "{body}"
        );
        assert!(
            body.contains("<a href=\"vscode.xhtml#vscode--keys\">k</a>"),
            "{body}"
        );
        // The reference's pages are the book's too; a guide and a reference page of one name are two.
        assert!(
            body.contains("<a href=\"c-Button.xhtml#c-Button--Caption\">B</a>"),
            "{body}"
        );
        assert!(
            body.contains("<a href=\"c-charts.xhtml#c-charts\">C</a>")
                && body.contains("<a href=\"charts.xhtml#charts\">G</a>"),
            "{body}"
        );
        // Out of the book: the link goes, its text stays.
        assert!(body.contains("<a>home</a>"), "{body}");
        assert!(
            body.contains("<a href=\"https://x.org/a#b\">w</a>"),
            "{body}"
        );
        assert!(
            body.contains("src=\"images/a.png\"") && !body.contains("../images"),
            "{body}"
        );
        // XML: the entities it has, the tags closed.
        assert!(body.ends_with("&#160;&#183;<br />"), "{body}");
        assert_eq!(pics, vec!["images/a.png".to_string()]);

        let book = Form {
            stems: &all,
            epub: false,
            base: "file:///h/",
        };
        let (body, pics) = book.rewrite(&chapter("c-Button", "components", "<a href=\"../guides/vscode.html#keys\">k</a><a href=\"standard.html\">s</a><img class=\"cls-icon\" src=\"../components/icons/Button.png\" width=\"16\">"));
        assert!(
            body.contains("<a href=\"#vscode--keys\">k</a>") && body.contains("<a>s</a>"),
            "{body}"
        );
        assert!(
            body.contains("src=\"file:///h/components/icons/Button.png\" width=\"16\" />"),
            "{body}"
        );
        assert_eq!(pics, vec!["components/icons/Button.png".to_string()]);
    }

    #[test]
    fn dates_are_iso() {
        assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_stamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc_stamp(1_793_361_600), "2026-10-30T12:00:00Z");
    }

    fn fake_help(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ff-manual-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::create_dir_all(dir.join("guides")).unwrap();
        std::fs::create_dir_all(dir.join("components")).unwrap();
        std::fs::create_dir_all(dir.join("images")).unwrap();
        std::fs::write(
            dir.join("assets/toc.js"),
            "window.RS_TOC=[{\"t\":\"Final Forge\",\"c\":[{\"t\":\"Welcome\",\"u\":\"index.html\"}]},{\"t\":\"Start\",\"c\":[{\"t\":\"Second\",\"u\":\"guides/b.html\"},{\"t\":\"First\",\"u\":\"guides/a.html\"}]},{\"t\":\"Component reference\",\"c\":[{\"t\":\"Standard\",\"u\":\"components/standard.html\",\"c\":[{\"t\":\"Button\",\"u\":\"components/Button.html\"}]}]}];",
        )
        .unwrap();
        let page = |h: &str, body: &str| {
            format!(
                "<html><body><header>chrome</header><main class=\"content\">\n<h1 id=\"{h}\">{h}</h1>{body}\n<nav class=\"pager\"></nav></main></body></html>"
            )
        };
        std::fs::write(
            dir.join("guides/a.html"),
            page(
                "a",
                "<p><a href=\"b.html\">to b</a></p><img src=\"../images/p.png\" alt=\"p\" />",
            ),
        )
        .unwrap();
        std::fs::write(dir.join("guides/b.html"), page("b", "<p>b</p>")).unwrap();
        std::fs::write(
            dir.join("components/standard.html"),
            page("standard", "<p>palette</p>"),
        )
        .unwrap();
        std::fs::write(
            dir.join("components/Button.html"),
            "<html><body><main class=\"content\">
<p class=\"crumbs\"><a href=\"../index.html\">Help</a> &rsaquo; x</p>
<h1 id=\"Button\">Button</h1><p><a href=\"../guides/a.html\">see a</a></p>
</main></body></html>",
        )
        .unwrap();
        std::fs::write(dir.join("images/p.png"), [137u8, 80, 78, 71]).unwrap();
        dir
    }

    #[test]
    fn the_chapters_come_in_the_order_of_the_contents() {
        let dir = fake_help("order");
        let c = chapters(&dir).unwrap();
        assert_eq!(
            c.iter().map(|c| c.stem.as_str()).collect::<Vec<_>>(),
            ["b", "a", "c-standard", "c-Button"]
        );
        assert_eq!(c[3].section, "Component reference: Standard");
        assert_eq!(c[3].dir, "components");
        assert!(
            !c[3].body.contains("crumbs") && c[3].body.starts_with("<h1"),
            "{}",
            c[3].body
        );
        assert_eq!(c[0].section, "Start");
        assert!(!c[0].body.contains("chrome"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_epub_is_a_zip_with_the_mimetype_first() {
        let dir = fake_help("epub");
        let out = dir.join("m.epub");
        assert_eq!(build_epub(&dir, &out).unwrap(), 4);
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        assert_eq!(z.by_index(0).unwrap().name().unwrap(), "mimetype");
        let names: Vec<String> = (0..z.len())
            .map(|i| z.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        for want in [
            "META-INF/container.xml",
            "OEBPS/content.opf",
            "OEBPS/nav.xhtml",
            "OEBPS/a.xhtml",
            "OEBPS/b.xhtml",
            "OEBPS/c-Button.xhtml",
            "OEBPS/images/p.png",
        ] {
            assert!(names.iter().any(|n| n == want), "{want} in {names:?}");
        }
        let mut opf = String::new();
        std::io::Read::read_to_string(&mut z.by_name("OEBPS/content.opf").unwrap(), &mut opf)
            .unwrap();
        assert!(
            opf.contains("href=\"images/p.png\" media-type=\"image/png\"")
                && opf.contains("<itemref idref=\"c-b\"/>"),
            "{opf}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Balanced tags and only the entities XML has: what a strict reader needs of an XHTML file.
    fn well_formed(page: &str) -> Result<(), String> {
        let mut stack: Vec<String> = Vec::new();
        let mut rest = page;
        while let Some(i) = rest.find(['<', '&']) {
            let tail = &rest[i..];
            if let Some(entity) = tail.strip_prefix('&') {
                let end = entity
                    .find(';')
                    .filter(|e| *e < 10)
                    .ok_or_else(|| format!("a bare & at {:?}", &tail[..tail.len().min(30)]))?;
                let name = &entity[..end];
                if !(name.starts_with('#') || ["amp", "lt", "gt", "quot", "apos"].contains(&name)) {
                    return Err(format!("&{name}; is not an XML entity"));
                }
                rest = &entity[end + 1..];
                continue;
            }
            let end = tail.find('>').ok_or("an unclosed tag")?;
            let tag = &tail[1..end];
            rest = &tail[end + 1..];
            if tag.starts_with('?') || tag.starts_with('!') || tag.ends_with('/') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                match stack.pop() {
                    Some(open) if open == name.trim() => {}
                    other => return Err(format!("</{name}> closes {other:?}")),
                }
            } else {
                stack.push(
                    tag.split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
        }
        if stack.is_empty() {
            Ok(())
        } else {
            Err(format!("unclosed: {stack:?}"))
        }
    }

    /// The real help (docs/out/html), when it is built: every guide in, every link in the book resolves.
    /// The PDF too with FINAL_FORGE_TEST_PDF=1 (it starts a browser).
    #[test]
    #[ignore = "needs docs/out/html (built docs)"]
    fn the_real_help_makes_a_book() {
        let help = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/out/html"));
        assert!(
            help.join("index.html").is_file(),
            "docs/out/html is not built"
        );
        // FINAL_FORGE_MANUAL_OUT=folder keeps the books there (to look at them); else a temporary folder.
        let keep = std::env::var_os("FINAL_FORGE_MANUAL_OUT").map(PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("ff-manual-real-{}", std::process::id()))
        });
        std::fs::create_dir_all(&dir).unwrap();
        let epub = dir.join("Final Forge Manual.epub");
        let n = build_epub(&help, &epub).unwrap();
        // The component reference is in the CCL documentation (its own book), not in the IDE's help.
        assert!(n > 40, "{n} pages: the guides");
        // Every internal link of the book points at an id that exists in its file.
        let mut z = zip::ZipArchive::new(std::fs::File::open(&epub).unwrap()).unwrap();
        let mut files = std::collections::HashMap::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            if name.ends_with(".xhtml") {
                let mut s = String::new();
                std::io::Read::read_to_string(&mut f, &mut s).unwrap();
                if let Err(e) = well_formed(&s) {
                    panic!("{name} is not well-formed XML: {e}");
                }
                files.insert(name.trim_start_matches("OEBPS/").to_string(), s);
            }
        }
        let mut bad = Vec::new();
        for (name, text) in &files {
            map_attr(text, " href=\"", |v| {
                if let Some((file, id)) = v.split_once('#').filter(|(f, _)| f.ends_with(".xhtml"))
                    && !files
                        .get(file)
                        .is_some_and(|t| t.contains(&format!(" id=\"{id}\"")))
                {
                    bad.push(format!("{name}: {v}"));
                }
                String::new()
            });
        }
        assert!(
            bad.is_empty(),
            "{} dead links, for example {:?}",
            bad.len(),
            &bad[..bad.len().min(5)]
        );
        if std::env::var_os("FINAL_FORGE_TEST_PDF").is_some() {
            let browser =
                find_browser().expect("Edge, Chrome or Chromium for FINAL_FORGE_TEST_PDF");
            let pdf = dir.join("Final Forge Manual.pdf");
            build_pdf(&help, &pdf, &browser).unwrap();
            assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
            eprintln!(
                "PDF: {} bytes, EPUB: {} bytes",
                std::fs::metadata(&pdf).unwrap().len(),
                std::fs::metadata(&epub).unwrap().len()
            );
        }
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The CCL documentation (docs/out/html/ccl) is a book of its own, made the same way.
    #[test]
    #[ignore = "needs docs/out/html/ccl (built docs)"]
    fn the_ccl_documentation_makes_a_book() {
        let help = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/out/html/ccl"
        ));
        assert!(
            help.join("index.html").is_file(),
            "docs/out/html/ccl is not built"
        );
        let keep = std::env::var_os("FINAL_FORGE_MANUAL_OUT").map(PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("ff-manual-ccl-{}", std::process::id()))
        });
        std::fs::create_dir_all(&dir).unwrap();
        let epub = dir.join(format!("{}.epub", CCL_BOOK.title));
        let n = build_epub_of(CCL_BOOK, &help, &epub).unwrap();
        assert!(n > 50, "{n} pages: the guides and the component reference");
        let html = book_html_of(CCL_BOOK, &help).unwrap();
        assert!(html.contains("<h1>CCL Manual</h1>") && !html.contains("Final Forge Manual"));
        if std::env::var_os("FINAL_FORGE_TEST_PDF").is_some() {
            let browser =
                find_browser().expect("Edge, Chrome or Chromium for FINAL_FORGE_TEST_PDF");
            let pdf = dir.join(format!("{}.pdf", CCL_BOOK.title));
            build_pdf_of(CCL_BOOK, &help, &pdf, &browser).unwrap();
            assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
        }
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_print_page_has_every_guide_and_a_contents() {
        let dir = fake_help("pdf");
        let html = book_html(&dir).unwrap();
        assert!(
            html.contains("<section class=\"chapter\" id=\"a\">")
                && html.contains("<a href=\"#a\">First</a>"),
            "{html}"
        );
        assert!(
            html.contains("<a href=\"#b\">to b</a>") && html.contains("images/p.png"),
            "{html}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
