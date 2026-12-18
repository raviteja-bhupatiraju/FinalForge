//! The build: two help sets from one run.
//!
//! * the Final Forge help (`docs/src/SUMMARY.markdown`) -> `docs/out/html`
//! * the CCL documentation (`docs/src/ccl/SUMMARY.markdown` and the component reference read
//!   from CCL) -> `docs/out/html/ccl`, a complete site of its own (sidebar, search index,
//!   images), so it can also be shipped and compiled (`CCL.chm`) separately.

use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use crate::crosslinks::{self, Set};
use crate::site::{self, Brand, Page, TocNode};
use crate::{
    Entry, Paths, chm, classpages, components, markdown, menus_md, read_menus, read_summary,
    refpages, search, shortcuts_md,
};

const IDE_BRAND: Brand = Brand {
    title: "Final Forge Help",
    other_label: "CCL docs",
    other_href: "ccl/index.html",
    search_hint: "Search the help",
    class: "set-ide",
};
const CCL_BRAND: Brand = Brand {
    title: "CCL Documentation",
    other_label: "Final Forge help",
    other_href: "../index.html",
    search_hint: "Search the CCL docs",
    class: "set-ccl",
};

struct Guides {
    pages: Vec<Page>,
    toc: Vec<TocNode>,
    missing: usize,
}

/// The pages of a SUMMARY: `strip` is a prefix of the sources' paths that is not part of the
/// page's URL (`ccl/`).
fn read_guides(
    p: &Paths,
    summary_file: &str,
    strip: &str,
    first_group: &str,
    subst: &dyn Fn(&str) -> String,
) -> Result<Guides, String> {
    let summary = std::fs::read_to_string(p.src.join(summary_file))
        .map_err(|e| format!("docs/src/{summary_file}: {e}"))?;
    let mut g = Guides {
        pages: Vec::new(),
        toc: Vec::new(),
        missing: 0,
    };
    let mut group = first_group.to_string();
    for e in read_summary(&summary) {
        match e {
            Entry::Group(name) => group = name,
            Entry::Page(title, path) => {
                let Ok(md) = std::fs::read_to_string(p.src.join(&path)) else {
                    eprintln!("missing page: docs/src/{path}");
                    g.missing += 1;
                    continue;
                };
                let r = markdown::render(&subst(&md));
                let stem = path.trim_end_matches(".markdown").trim_end_matches(".md");
                // A page that lives outside the set's folder (docs/widgetset-porting.md) is a guide.
                let rel = if stem.contains("..") {
                    format!("guides/{}.html", stem.rsplit('/').next().unwrap_or(stem))
                } else {
                    format!("{}.html", stem.strip_prefix(strip).unwrap_or(stem))
                };
                let page_title = if r.title.is_empty() {
                    title.clone()
                } else {
                    r.title.clone()
                };
                let node = TocNode {
                    title: title.clone(),
                    rel: Some(rel.clone()),
                    children: vec![],
                };
                match g.toc.iter_mut().find(|n| n.title == group) {
                    Some(n) => n.children.push(node),
                    None => g.toc.push(TocNode {
                        title: group.clone(),
                        rel: None,
                        children: vec![node],
                    }),
                }
                g.pages.push(Page {
                    rel,
                    title: page_title,
                    section: group.clone(),
                    body: r.html,
                });
            }
        }
    }
    Ok(g)
}

fn toc_links(toc: &[TocNode], prefix: &str, out: &mut Vec<String>) {
    for n in toc {
        if let Some(r) = &n.rel {
            out.push(format!("{prefix}{r}"));
        }
        toc_links(&n.children, prefix, out);
    }
}

/// Writes one set's site into `dir`; returns its search index term count.
fn write_set(
    dir: &Path,
    pages: &[Page],
    toc: &[TocNode],
    brand: &Brand,
    other_search: &str,
    extra: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<usize, String> {
    let io = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(dir).map_err(io)?;
    site::write_assets(dir).map_err(io)?;
    extra(dir).map_err(io)?;
    std::fs::write(dir.join("assets/toc.js"), site::toc_js(toc)).map_err(io)?;
    let mut index = search::SearchIndex::default();
    for (i, pg) in pages.iter().enumerate() {
        let prev = if i > 0 { pages.get(i - 1) } else { None };
        let next = pages.get(i + 1);
        let path = dir.join(&pg.rel);
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(io)?;
        }
        std::fs::write(&path, site::html_page(pg, prev, next, brand)).map_err(io)?;
        let (text, heads) = markdown::text_of(&pg.body);
        let summary: String = text
            .split_whitespace()
            .skip_while(|w| *w == pg.title || *w == "Help" || *w == "CCL" || *w == "›")
            .take(24)
            .collect::<Vec<_>>()
            .join(" ");
        index.add(
            search::Doc {
                title: pg.title.clone(),
                url: pg.rel.clone(),
                section: pg.section.clone(),
                summary,
            },
            &heads,
            &text,
        );
    }
    index.finish();
    let search_page = Page {
        rel: "search.html".into(),
        title: "Search".into(),
        section: String::new(),
        body: format!(
            "<h1>Search</h1>\n<div id=\"search-page\"><p>Type words in the search box above; every word must match (the start of a word is enough).</p></div>\n<p class=\"hint\"><a id=\"other-search\" href=\"{other_search}\">Search the other documentation set for the same words</a></p>\n"
        ),
    };
    std::fs::write(
        dir.join("search.html"),
        site::html_page(&search_page, None, None, brand),
    )
    .map_err(io)?;
    std::fs::write(dir.join("assets/search-index.js"), index.to_js()).map_err(io)?;
    Ok(index.terms.len())
}

pub fn build(p: &Paths) -> Result<i32, String> {
    let t0 = Instant::now();
    let io = |e: std::io::Error| e.to_string();
    let read =
        |rel: &str| std::fs::read_to_string(p.repo.join(rel)).map_err(|e| format!("{rel}: {e}"));

    // ---- the component reference, from CCL --------------------------------
    let model = components::collect(&p.repo)?;
    let info = refpages::SnippetInfo::read(
        &read("crates/ccl/src/lib.rs")?,
        &read("crates/forge-core/src/designer/palette.rs")?,
    );
    let menus = read_menus(&read("docs/gen/menus.tsv")?);
    if menus.is_empty() {
        eprintln!(
            "warning: docs/gen/menus.tsv lists no menu commands (the keyboard shortcut and menu pages are empty)"
        );
    }
    eprintln!(
        "reflection: {} classes on {} palette pages; {} menu commands ({:.1}s)",
        model.classes.len(),
        model.categories.len(),
        menus.len(),
        t0.elapsed().as_secs_f32()
    );

    std::fs::create_dir_all(&p.out).map_err(io)?;
    std::fs::write(p.out.join("members.txt"), refpages::members_dump(&model)).map_err(io)?;
    write_coverage(p, &model)?;

    // ---- the guides of both sets -------------------------------------------
    let palette_md = {
        let mut s = String::new();
        for c in &model.categories {
            s.push_str(&format!(
                "- [{}](components/{}.md) ({} components)\n",
                c.name,
                c.slug,
                c.classes.len()
            ));
        }
        s
    };
    let subst = |md: &str| {
        md.replace("<!-- gen:shortcuts -->", &shortcuts_md(&menus))
            .replace("<!-- gen:menus -->", &menus_md(&menus))
            .replace("<!-- gen:palette -->", &palette_md)
            .replace("<!-- gen:class-count -->", &model.classes.len().to_string())
            .replace(
                "<!-- gen:palette-count -->",
                &model.categories.len().to_string(),
            )
    };
    let mut ide = read_guides(p, "SUMMARY.markdown", "", "Final Forge", &subst)?;
    let mut ccl = read_guides(p, "ccl/SUMMARY.markdown", "ccl/", "CCL", &subst)?;
    let missing = ide.missing + ccl.missing;

    // ---- the CCL set's generated pages -------------------------------------
    let n_ccl_guides = ccl.pages.len();
    let mut model_node = TocNode {
        title: "Object model".into(),
        rel: Some("components/object-model.html".into()),
        children: vec![],
    };
    ccl.pages.push(classpages::object_model_page(&model));
    for base in &model.bases {
        ccl.pages.push(classpages::base_page(base, &model));
        model_node.children.push(TocNode {
            title: base.name.clone(),
            rel: Some(format!("components/{}.html", base.name)),
            children: vec![],
        });
    }
    ccl.toc.push(model_node);
    ccl.pages.push(refpages::reference_index(&model));
    let mut ref_toc = TocNode {
        title: "Component reference".into(),
        rel: Some("components/index.html".into()),
        children: vec![],
    };
    for (i, cat) in model.categories.iter().enumerate() {
        ccl.pages.push(refpages::category_page(&model, i));
        let mut node = TocNode {
            title: cat.name.clone(),
            rel: Some(format!("components/{}.html", cat.slug)),
            children: vec![],
        };
        for name in &cat.classes {
            if let Some(c) = model.classes.get(name) {
                let shot = p
                    .src
                    .join("images/components")
                    .join(format!("{name}.png"))
                    .exists();
                ccl.pages
                    .push(classpages::class_page(c, &model, &info, shot));
                node.children.push(TocNode {
                    title: name.clone(),
                    rel: Some(format!("components/{name}.html")),
                    children: vec![],
                });
            }
        }
        ref_toc.children.push(node);
    }
    ccl.toc.push(ref_toc);
    ide.toc.push(TocNode {
        title: "CCL documentation".into(),
        rel: Some("ccl/index.html".into()),
        children: vec![],
    });

    // ---- links between the sets -------------------------------------------
    let ide_rels: HashSet<String> = ide.pages.iter().map(|p| p.rel.clone()).collect();
    let ccl_rels: HashSet<String> = ccl.pages.iter().map(|p| p.rel.clone()).collect();
    for pg in &mut ide.pages {
        pg.body = crosslinks::fix(&pg.body, &pg.rel, Set::Ide, &ide_rels, &ccl_rels);
    }
    for pg in &mut ccl.pages {
        pg.body = crosslinks::fix(&pg.body, &pg.rel, Set::Ccl, &ide_rels, &ccl_rels);
    }

    // ---- write the sites ----------------------------------------------------
    let html_dir = p.out.join("html");
    let _ = std::fs::remove_dir_all(&html_dir);
    let ccl_dir = html_dir.join("ccl");
    let mut images = Vec::new();
    let n_ide_terms = write_set(
        &html_dir,
        &ide.pages,
        &ide.toc,
        &IDE_BRAND,
        "ccl/search.html",
        |dir| {
            crate::copy_dir(
                &p.src.join("images"),
                &dir.join("images"),
                &mut images,
                "images/",
            )?;
            ensure_icon(p, dir)?;
            Ok(())
        },
    )?;
    // The CCL set carries the pictures its pages show.
    let used_images: HashSet<String> = ccl
        .pages
        .iter()
        .flat_map(|pg| crate::linkcheck::attr_values(&pg.body, "src"))
        .filter_map(|s| s.rsplit_once("images/").map(|(_, f)| f.to_string()))
        .filter(|f| !f.contains('/') && !f.is_empty())
        .collect();
    let n_ccl_terms = write_set(
        &ccl_dir,
        &ccl.pages,
        &ccl.toc,
        &CCL_BRAND,
        "../search.html",
        |dir| {
            std::fs::create_dir_all(dir.join("images"))?;
            for f in &used_images {
                let from = p.src.join("images").join(f);
                if from.exists() {
                    std::fs::copy(&from, dir.join("images").join(f))?;
                }
            }
            if html_dir.join("images/icon.png").exists() {
                std::fs::copy(
                    html_dir.join("images/icon.png"),
                    dir.join("images/icon.png"),
                )?;
            }
            std::fs::create_dir_all(dir.join("components/shots"))?;
            for c in model.classes.values() {
                let from = p
                    .src
                    .join("images/components")
                    .join(format!("{}.png", c.name));
                if from.exists() {
                    std::fs::copy(&from, dir.join(format!("components/shots/{}.png", c.name)))?;
                }
            }
            std::fs::create_dir_all(dir.join("components/icons"))?;
            for c in model.classes.values() {
                std::fs::write(
                    dir.join(format!("components/icons/{}.png", c.name)),
                    &c.icon_png,
                )?;
            }
            Ok(())
        },
    )?;

    // The topics the IDE opens for F1 (see docs/README.md).
    let mut topics = String::from("{\n  \"classes\": {\n");
    let mut names: Vec<String> = model.classes.keys().cloned().collect();
    names.extend(model.bases.iter().map(|b| b.name.clone()));
    for (i, n) in names.iter().enumerate() {
        topics.push_str(&format!(
            "    \"{n}\": \"ccl/components/{n}.html\"{}\n",
            if i + 1 < names.len() { "," } else { "" }
        ));
    }
    topics.push_str("  },\n  \"pages\": {\n");
    let mut entries: Vec<(String, String)> = Vec::new();
    for pg in &ide.pages {
        entries.push((
            pg.rel
                .trim_end_matches(".html")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string(),
            pg.rel.clone(),
        ));
    }
    for pg in &ccl.pages[..n_ccl_guides] {
        let key = pg
            .rel
            .trim_end_matches(".html")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
        let key = if key == "index" {
            "ccl".to_string()
        } else {
            key
        };
        if !entries.iter().any(|(k, _)| *k == key) {
            entries.push((key, format!("ccl/{}", pg.rel)));
        }
    }
    entries.push(("components".into(), "ccl/components/index.html".into()));
    for (i, (k, v)) in entries.iter().enumerate() {
        topics.push_str(&format!(
            "    \"{k}\": \"{v}\"{}\n",
            if i + 1 < entries.len() { "," } else { "" }
        ));
    }
    topics.push_str("  },\n  \"inherited\": {\n");
    for (i, b) in model.bases.iter().enumerate() {
        let list: Vec<String> = b
            .props
            .iter()
            .filter(|p| p.depth == 0)
            .map(|p| format!("\"{}\"", p.path))
            .chain(
                b.events
                    .iter()
                    .filter(|e| !e.name.contains('.'))
                    .map(|e| format!("\"{}\"", e.name)),
            )
            .collect();
        topics.push_str(&format!(
            "    \"{}\": [{}]{}\n",
            b.name,
            list.join(", "),
            if i + 1 < model.bases.len() { "," } else { "" }
        ));
    }
    topics.push_str("  }\n}\n");
    std::fs::write(html_dir.join("help-topics.json"), topics).map_err(io)?;

    // ---- the CHM projects ---------------------------------------------------
    for (spec, toc, pages) in [
        (
            chm::ChmSpec {
                name: "FinalForge",
                title: "Final Forge Help",
                other_chm: "CCL",
                html: &html_dir,
                skip_dir: Some("ccl"),
                dir: &p.out.join("chm/FinalForge"),
                is_ccl: false,
            },
            &ide.toc,
            &ide.pages,
        ),
        (
            chm::ChmSpec {
                name: "CCL",
                title: "CCL Documentation",
                other_chm: "FinalForge",
                html: &ccl_dir,
                skip_dir: None,
                dir: &p.out.join("chm/CCL"),
                is_ccl: true,
            },
            &ccl.toc,
            &ccl.pages,
        ),
    ] {
        match chm::write(&spec, toc, pages)? {
            Some(f) => eprintln!("compiled {}", f.display()),
            None => eprintln!(
                "{}.hhp written to {} (hhc.exe not found: compile it with HTML Help Workshop)",
                spec.name,
                spec.dir.display()
            ),
        }
    }

    // ---- check ----------------------------------------------------------------
    let mut extra = Vec::new();
    toc_links(&ide.toc, "", &mut extra);
    toc_links(&ccl.toc, "ccl/", &mut extra);
    let broken = check_dirs(p, &extra);
    eprintln!(
        "wrote {} pages to {}: Final Forge help {} pages ({} terms), CCL documentation {} pages ({} terms) in {:.1}s",
        ide.pages.len() + ccl.pages.len(),
        html_dir.display(),
        ide.pages.len(),
        n_ide_terms,
        ccl.pages.len(),
        n_ccl_terms,
        t0.elapsed().as_secs_f32()
    );
    Ok(if broken + missing > 0 { 1 } else { 0 })
}

fn ensure_icon(p: &Paths, dir: &Path) -> std::io::Result<()> {
    if !dir.join("images/icon.png").exists() {
        // Final Forge's own icon, else the form glyph.
        std::fs::create_dir_all(dir.join("images"))?;
        let icon = p.repo.join("crates/final-forge/assets/final-forge-256.png");
        if icon.exists() {
            std::fs::copy(&icon, dir.join("images/icon.png"))?;
        } else {
            std::fs::write(
                dir.join("images/icon.png"),
                ccl::glyphs::class_glyph("Form").save_png(),
            )?;
        }
    }
    Ok(())
}

/// `out/coverage.txt`: what is still described by kind only, and which classes lack guidance.
fn write_coverage(p: &Paths, model: &components::Model) -> Result<(), String> {
    let mut list: Vec<_> = model.fallbacks.iter().collect();
    list.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    let guided: Vec<&str> = model
        .classes
        .values()
        .filter(|c| c.guide.as_ref().is_some_and(|g| !g.use_when.is_empty()))
        .map(|c| c.name.as_str())
        .collect();
    let palette: Vec<&str> = model
        .categories
        .iter()
        .filter(|c| c.slug != "other-classes")
        .flat_map(|c| c.classes.iter().map(String::as_str))
        .collect();
    let pal_guided = palette.iter().filter(|c| guided.contains(c)).count();
    let mut s = format!(
        "# Guidance (docs/src/component-guides): {} of {} classes have it; {} of {} palette components\n\n",
        guided.len(),
        model.classes.len(),
        pal_guided,
        palette.len()
    );
    s.push_str("# Classes without curated guidance (they keep their one-liner)\n");
    for c in model
        .classes
        .values()
        .filter(|c| !guided.contains(&c.name.as_str()))
    {
        s.push_str(&format!("{}\t{}\n", c.name, c.category));
    }
    s.push_str(&format!(
        "\n# Classes without a purpose line in components.toml ({})\n",
        model.no_purpose.len()
    ));
    for c in &model.no_purpose {
        s.push_str(&format!("{c}\n"));
    }
    s.push_str(&format!(
        "\n# Properties and events described by kind only ({})\n",
        list.len()
    ));
    for (name, types) in list {
        let mut t = types.clone();
        t.dedup();
        s.push_str(&format!("{name}\t{}\t{}\n", types.len(), t.join(" ")));
    }
    std::fs::write(p.out.join("coverage.txt"), s).map_err(|e| e.to_string())?;
    eprintln!(
        "guidance: {} of {} palette components ({} of {} classes in all)",
        pal_guided,
        palette.len(),
        guided.len(),
        model.classes.len()
    );
    Ok(())
}

fn check_dirs(p: &Paths, extra: &[String]) -> usize {
    let mut total = 0;
    let mut dirs = vec![p.out.join("html")];
    for d in ["chm/FinalForge", "chm/CCL"] {
        dirs.push(p.out.join(d));
    }
    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        let ex: &[String] = if dir.ends_with("html") { extra } else { &[] };
        let broken = crate::linkcheck::check(&dir, ex);
        for (page, link, why) in &broken {
            eprintln!(
                "broken link in {}/{page}: {link} ({why})",
                dir.strip_prefix(&p.out).unwrap_or(&dir).display()
            );
        }
        total += broken.len();
    }
    if total == 0 {
        eprintln!("links: all resolve");
    }
    total
}

pub fn check(p: &Paths) -> i32 {
    if check_dirs(p, &[]) > 0 { 1 } else { 0 }
}
