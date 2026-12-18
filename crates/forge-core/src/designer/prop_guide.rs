//! Property guide pages: for each component class, which few properties a newcomer sets first, in what
//! order, and what to do next, in plain words (Delphi's component editors and Object Inspector hints).
//!
//! Design-time only.  The table is a text file the IDE embeds (`prop_guide.txt`); nothing of it reaches the
//! `ccl` runtime or the programs people build, and every language shares it because they all use the same
//! `.rfm` classes.  A class without a page gets a generic one built from its purpose line and its reflection.
//!
//! File format (see the file's header): `[Class, Class]` starts a page, `intro: text` is its one-line
//! summary, and entries are `* Prop | help | next` (essential: set these first), `+ Prop | help | next`
//! (common) or `. Prop | help | next` (help only).  A page `[*]` holds help for properties every class has.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// How soon a newcomer needs a property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Set these first.
    Essential,
    /// Often changed.
    Common,
    /// Only a help text.
    Help,
}

/// One property (or event) of a page.
#[derive(Clone, Debug)]
pub struct Entry {
    pub prop: &'static str,
    pub tier: Tier,
    /// One plain sentence: what it does.
    pub help: &'static str,
    /// What to do next: how to set it, or what to wire up.
    pub next: &'static str,
}

/// The guide of one or more classes.
#[derive(Clone, Debug)]
pub struct Page {
    pub classes: Vec<&'static str>,
    pub intro: &'static str,
    pub entries: Vec<Entry>,
}

const SOURCE: &str = include_str!("prop_guide.txt");

/// The pages of the embedded table, in file order (the `*` page holds help every class shares).
pub fn pages() -> &'static [Page] {
    static PAGES: OnceLock<Vec<Page>> = OnceLock::new();
    PAGES.get_or_init(|| parse(SOURCE))
}

/// Parses the table text; lines that do not fit are skipped.
pub fn parse(text: &'static str) -> Vec<Page> {
    let mut out: Vec<Page> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(head) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push(Page {
                classes: head
                    .split(',')
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .collect(),
                intro: "",
                entries: Vec::new(),
            });
            continue;
        }
        let Some(page) = out.last_mut() else { continue };
        if let Some(intro) = line.strip_prefix("intro:") {
            page.intro = intro.trim();
            continue;
        }
        let tier = match line.chars().next() {
            Some('*') => Tier::Essential,
            Some('+') => Tier::Common,
            Some('.') => Tier::Help,
            _ => continue,
        };
        let mut parts = line[1..].split('|').map(str::trim);
        let Some(prop) = parts.next().filter(|p| !p.is_empty()) else {
            continue;
        };
        page.entries.push(Entry {
            prop,
            tier,
            help: parts.next().unwrap_or(""),
            next: parts.next().unwrap_or(""),
        });
    }
    out
}

/// The page of `class` (also under its modern name), if the table has one.
pub fn page(class: &str) -> Option<&'static Page> {
    let modern = ccl::component::modern_class_name(class);
    pages().iter().find(|p| {
        p.classes
            .iter()
            .any(|c| c.eq_ignore_ascii_case(class) || c.eq_ignore_ascii_case(modern))
    })
}

/// The entry for `prop` of `class`: the class's own page first, then the shared `*` page.
pub fn entry(class: &str, prop: &str) -> Option<&'static Entry> {
    let find = |p: &'static Page| p.entries.iter().find(|e| e.prop.eq_ignore_ascii_case(prop));
    page(class)
        .and_then(find)
        .or_else(|| pages().iter().find(|p| p.classes == ["*"]).and_then(find))
}

/// `text` as a `'static` string, kept once (the inspector's rows hold `&'static str`).
fn interned(text: String) -> &'static str {
    static SET: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut set = SET
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(s) = set.get(&text) {
        return s;
    }
    let s: &'static str = Box::leak(text.clone().into_boxed_str());
    set.insert(text, s);
    s
}

/// What the inspector shows for a row: the help sentence and the hint on what to do next.
pub fn row_help(class: &str, prop: &str) -> Option<(&'static str, &'static str)> {
    entry(class, prop)
        .filter(|e| !e.help.is_empty())
        .map(|e| (e.help, e.next))
}

/// The guide of one class, resolved: its page, or a generic one.
#[derive(Clone, Debug)]
pub struct Guide {
    /// The names to set first, in order (properties and events).
    pub essentials: Vec<&'static str>,
    /// Often changed, after the essentials.
    pub common: Vec<&'static str>,
    /// One line on what the class is and what to do first.
    pub intro: &'static str,
    /// Whether the class has no page of its own.
    pub generic: bool,
}

/// The guide for `class`.  Without a page: `Name`, `Caption` and `Text` and the class's default event,
/// introduced by its purpose line (the properties the class lacks are skipped where the guide is applied).
pub fn guide(class: &str) -> Guide {
    if let Some(p) = page(class) {
        let names = |t: Tier| {
            p.entries
                .iter()
                .filter(|e| e.tier == t)
                .map(|e| e.prop)
                .collect()
        };
        return Guide {
            essentials: names(Tier::Essential),
            common: names(Tier::Common),
            intro: p.intro,
            generic: false,
        };
    }
    let event = super::palette::default_event(class).unwrap_or("OnClick");
    let intro = match super::palette::class_purpose(class) {
        Some(p) => interned(format!(
            "{} Start with its name and caption or text, then give it an event handler.",
            p.trim_end()
        )),
        None => "Start with its name and caption or text, then give it an event handler.",
    };
    Guide {
        essentials: vec!["Name", "Caption", "Text", event],
        common: Vec::new(),
        intro,
        generic: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::reflect::Reflect;

    /// Classes that live in a package or need an engine are not in a headless app; their pages are skipped.
    fn names_of(app: &ccl::app::App, class: &str) -> Option<Vec<String>> {
        let comp = app.classes.construct(class)?;
        Some(
            Reflect::prop_list(comp.as_component() as &dyn Reflect)
                .iter()
                .map(|p| p.name.to_string())
                .collect(),
        )
    }

    #[test]
    fn the_table_parses_into_pages_with_tiers() {
        let p = parse(
            "# c\n[A, b]\nintro: Hi.\n* One | help | next\n+ Two | h2\n. Three\nbad line\n[*]\n. Four | h4 | n4\n",
        );
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].classes, ["A", "b"]);
        assert_eq!(p[0].intro, "Hi.");
        let tiers: Vec<(&str, Tier, &str, &str)> = p[0]
            .entries
            .iter()
            .map(|e| (e.prop, e.tier, e.help, e.next))
            .collect();
        assert_eq!(
            tiers,
            [
                ("One", Tier::Essential, "help", "next"),
                ("Two", Tier::Common, "h2", ""),
                ("Three", Tier::Help, "", "")
            ]
        );
    }

    #[test]
    fn every_page_is_complete_and_the_lookups_resolve() {
        for p in pages() {
            assert!(!p.entries.is_empty(), "{:?} has no entries", p.classes);
            if p.classes != ["*"] {
                assert!(!p.intro.is_empty(), "{:?} has no intro", p.classes);
                assert!(
                    p.entries.iter().any(|e| e.tier == Tier::Essential),
                    "{:?} has no essential entry",
                    p.classes
                );
            }
            for e in &p.entries {
                assert!(!e.help.is_empty(), "{:?}.{} has no help", p.classes, e.prop);
            }
        }
        let g = guide("button");
        assert!(!g.generic && g.essentials.starts_with(&["Caption", "OnClick"]));
        assert_eq!(
            row_help("Button", "Caption").map(|h| h.0),
            Some("The text on the button.")
        );
        // A property the class page lacks falls back to the shared help.
        assert!(row_help("Button", "Left").is_some());
        assert!(row_help("Button", "NoSuchProp").is_none());
    }

    #[test]
    fn every_palette_class_resolves_to_a_page_or_the_generic_fallback() {
        let app = ccl::app::App::headless();
        for class in super::super::shared::palette_classes() {
            let g = guide(&class);
            assert!(
                !g.essentials.is_empty() && !g.intro.is_empty(),
                "{class}: empty guide"
            );
            if g.generic {
                assert_eq!(g.common.len(), 0);
                // The generic page names only things the class can have: at least Name exists.
                if let Some(names) = names_of(&app, &class) {
                    assert!(
                        names.iter().any(|n| n == "Name"),
                        "{class}: no Name property"
                    );
                }
            }
        }
    }

    #[test]
    fn every_name_a_page_lists_exists_on_its_classes() {
        let app = ccl::app::App::headless();
        let mut bad = Vec::new();
        let mut checked = 0;
        for p in pages().iter().filter(|p| p.classes != ["*"]) {
            for class in &p.classes {
                let Some(names) = names_of(&app, class) else {
                    continue;
                };
                checked += 1;
                for e in &p.entries {
                    if !names.iter().any(|n| n == e.prop) {
                        bad.push(format!("{class}.{}", e.prop));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "properties not on their class: {bad:?}");
        assert!(checked >= 45, "only {checked} classes could be checked");
        // The shared page: every name is a property of a common control.
        let edit = names_of(&app, "Edit").unwrap();
        for e in pages()
            .iter()
            .filter(|p| p.classes == ["*"])
            .flat_map(|p| &p.entries)
        {
            assert!(
                edit.iter().any(|n| n == e.prop)
                    || names_of(&app, "Form").is_some_and(|f| f.iter().any(|n| n == e.prop)),
                "shared help for unknown property {}",
                e.prop
            );
        }
    }

    #[test]
    fn the_guide_lives_in_the_ide_only() {
        // Nothing of the feature is in the ccl runtime (its root src/), so programs people build do not carry it.
        fn walk(dir: &std::path::Path, hits: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, hits);
                } else if p.extension().is_some_and(|x| x == "rs")
                    && std::fs::read_to_string(&p)
                        .is_ok_and(|t| t.contains("prop_guide") || t.contains("PropGuide"))
                {
                    hits.push(p.display().to_string());
                }
            }
        }
        let ccl_src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/ccl/src");
        assert!(ccl_src.is_dir());
        let mut hits = Vec::new();
        walk(&ccl_src, &mut hits);
        assert!(
            hits.is_empty(),
            "the property guide leaked into ccl: {hits:?}"
        );
    }
}
