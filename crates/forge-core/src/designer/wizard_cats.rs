//! New Items by language: the categories of the dialog's left tree, which
//! wizards each lists, and the badge of a polyglot one.  A wizard that
//! uses more than one language (a Rust crate that is a Python extension,
//! a Nim module for Node.js) is listed under each of its languages: the
//! same wizard, so it makes the same project from either place.  What is
//! no language's (forms, data modules, frames and the other units of the
//! open project) stays in the Files group.

use super::templates::Template;
use super::wizards::Wizard;
use crate::lang::common::{self, Common};
use crate::lang::project_langs::{LanguageId, display_name};

/// A category of the New Items tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Every wizard.
    All,
    /// The wizards that use the language.
    Language(LanguageId),
    /// The units that are added to the open project.
    Files,
}

impl Category {
    /// What settings remember (`all`, `files`, `lang:rust`).
    pub fn key(self) -> String {
        match self {
            Category::All => "all".into(),
            Category::Files => "files".into(),
            Category::Language(id) => format!("lang:{id}"),
        }
    }

    /// The category a remembered key names; `None` when it is unknown (or its language has no
    /// templates any more).
    pub fn parse(key: &str) -> Option<Category> {
        categories().into_iter().find(|c| c.key() == key.trim())
    }

    pub fn name(self) -> String {
        match self {
            Category::All => "All languages".into(),
            Category::Files => "Files".into(),
            Category::Language(id) => display_name(id),
        }
    }
}

/// The languages a wizard uses (the first is its main one) and the names of
/// further languages that CCL has no support of its own for (Lua).
pub struct Languages {
    pub ids: Vec<LanguageId>,
    pub other: &'static [&'static str],
}

/// The languages of wizard `w`; none for a unit that is added to the open project.
pub fn languages_of(w: Wizard) -> Languages {
    let rust = |also: &[LanguageId], other: &'static [&'static str]| {
        let mut ids = vec!["rust"];
        ids.extend_from_slice(also);
        Languages { ids, other }
    };
    match w {
        Wizard::Application
        | Wizard::ButtonDemo
        | Wizard::MdiApplication
        | Wizard::DynamicPackage
        | Wizard::App(_)
        | Wizard::TodoSample
        | Wizard::GallerySample => rust(&[], &[]),
        Wizard::PythonLabSample => rust(&["python"], &[]),
        Wizard::PolyglotSample => rust(&["zig", "nim"], &[]),
        Wizard::Template(t) => match t {
            Template::CDynamicLibrary | Template::CbindgenLibrary => rust(&["cpp"], &[]),
            Template::PyO3Extension => rust(&["python"], &[]),
            Template::WasmLibrary | Template::NodeAddon => rust(&["javascript"], &[]),
            Template::LuaModule => rust(&[], &["Lua"]),
            _ => rust(&[], &[]),
        },
        Wizard::Pro(t) if t.makes_project() => rust(&[], &[]),
        Wizard::Pro(_)
        | Wizard::Form
        | Wizard::InheritedForm
        | Wizard::DataModule
        | Wizard::Frame => Languages {
            ids: Vec::new(),
            other: &[],
        },
        Wizard::Tour(t) => Languages {
            ids: vec![t.lang],
            other: &[],
        },
        Wizard::Lang(t) => {
            let mut ids = vec![t.lang];
            let mut other: &'static [&'static str] = &[];
            if matches!(
                t.key,
                "python_application" | "python_button_demo" | "python_skia_gallery"
            ) {
                // A Rust program (Python4Rust) that Python scripts.
                ids.push("rust");
            } else if t.key.ends_with("_python_extension") {
                ids.push("python");
            } else if t.key.ends_with("_node_addon") {
                ids.push("javascript");
            } else if t.key.ends_with("_lua_module") {
                other = &["Lua"];
            }
            Languages { ids, other }
        }
    }
}

/// The categories, in order: All, each language that has wizards (in the order of
/// [`crate::lang::all`]), Files.
pub fn categories() -> Vec<Category> {
    let all = Wizard::all();
    let mut out = vec![Category::All];
    for l in crate::lang::all() {
        let id = l.id();
        if all.iter().any(|w| languages_of(*w).ids.contains(&id)) {
            out.push(Category::Language(id));
        }
    }
    if all.iter().any(|w| languages_of(*w).ids.is_empty()) {
        out.push(Category::Files);
    }
    out
}

/// The common application type `w` is (see [`crate::lang::common`]), if it is one.
pub fn common_of(w: Wizard) -> Option<Common> {
    let (lang, common) = common::of_key(w.key()?)?;
    languages_of(w)
        .ids
        .first()
        .is_some_and(|first| *first == lang)
        .then_some(common)
}

/// Whether the list of `category` puts `w` among the common types at its top: in a language's
/// category those of that language, in All languages those of every language.
fn is_common_here(w: Wizard, category: Category) -> bool {
    match (common_of(w), category) {
        (Some(_), Category::All) => true,
        (Some(_), Category::Language(id)) => languages_of(w).ids.first() == Some(&id),
        _ => false,
    }
}

/// A row of the list: a wizard, or the separator between the common types and a language's extras.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Item(Wizard),
    Separator,
}

impl Row {
    /// The wizard of the row (none for the separator).
    pub fn wizard(self) -> Option<Wizard> {
        match self {
            Row::Item(w) => Some(w),
            Row::Separator => None,
        }
    }
}

/// What the separator row shows.
pub const SEPARATOR_TEXT: &str = "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}  more  \u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}";

/// How many wizards at the top of [`items`] are common application types.
pub fn common_len(category: Category) -> usize {
    items(category)
        .into_iter()
        .take_while(|w| is_common_here(*w, category))
        .count()
}

/// The list of `category` as rows: the common types, a separator, then the extras (no separator when
/// one of the two is empty).
pub fn rows(category: Category) -> Vec<Row> {
    let all = items(category);
    let n = common_len(category);
    let mut out: Vec<Row> = all.iter().take(n).map(|w| Row::Item(*w)).collect();
    if n > 0 && n < all.len() {
        out.push(Row::Separator);
    }
    out.extend(all.iter().skip(n).map(|w| Row::Item(*w)));
    out
}

/// The wizards of `category`: the common application types first (in a language's category its
/// own, in All languages grouped by type: every language's Application, then every language's
/// Button and Event Demo, and so on), then applications, project templates, samples and tours
/// (the order of [`Wizard::all`] within each).
pub fn items(category: Category) -> Vec<Wizard> {
    let mut found: Vec<Wizard> = Wizard::all()
        .into_iter()
        .filter(|w| match category {
            Category::All => true,
            Category::Language(id) => languages_of(*w).ids.contains(&id),
            Category::Files => languages_of(*w).ids.is_empty(),
        })
        .collect();
    // A language's own wizards before those another language's that use it too.
    let order = |id: &str| {
        crate::lang::all()
            .iter()
            .position(|l| l.id() == id)
            .unwrap_or(usize::MAX)
    };
    found.sort_by_key(|w| {
        let l = languages_of(*w);
        if is_common_here(*w, category) {
            let first = l.ids.first().copied().unwrap_or("");
            return (
                0u8,
                common_of(*w).map_or(0, Common::rank),
                order(first),
                0u8,
                0usize,
            );
        }
        let (a, b) = match (l.ids.first(), category) {
            (None, _) => (0, 3),
            (Some(first), Category::Language(id)) => (u8::from(*first != id), w.page().min(2)),
            _ => (0, w.page().min(2)),
        };
        (1u8, 0, 0, a, b)
    });
    found
}

/// A language's short name for a badge.
fn short(id: &str) -> String {
    match id {
        "javascript" => "JS/TS".into(),
        _ => display_name(id),
    }
}

/// The badge of `w` in `category`: the other languages it uses (`+ Python`), or in All and in
/// search results the languages it uses when its title does not say them.  Empty when the
/// wizard uses one language that is evident.
pub fn badge(w: Wizard, category: Category) -> String {
    let l = languages_of(w);
    let names = |ids: Vec<&LanguageId>| -> Vec<String> {
        ids.into_iter()
            .map(|i| short(i))
            .chain(l.other.iter().map(|s| s.to_string()))
            .collect()
    };
    match category {
        Category::Language(here) => {
            let others = names(l.ids.iter().filter(|i| **i != here).collect());
            if others.is_empty() {
                String::new()
            } else {
                format!("+ {}", others.join(", "))
            }
        }
        Category::All | Category::Files => {
            let Some(main) = l.ids.first() else {
                return String::new();
            };
            let named = w
                .title()
                .split_once(": ")
                .is_some_and(|(pre, _)| title_prefix_is(pre, main));
            let shown = if named {
                names(l.ids.iter().skip(1).collect())
            } else {
                names(l.ids.iter().collect())
            };
            if shown.is_empty() {
                String::new()
            } else if named {
                format!("+ {}", shown.join(", "))
            } else {
                shown.join(" + ")
            }
        }
    }
}

/// The title of `w` in the list of `category`: without the `Nim: ` its category already says.
pub fn list_title(w: Wizard, category: Category) -> String {
    let title = w.title();
    if let Category::Language(id) = category
        && let Some((pre, rest)) = title.split_once(": ")
        && title_prefix_is(pre, id)
    {
        return rest.to_string();
    }
    title.to_string()
}

/// Whether `pre`, the part of a title before `: `, names language `id` (`Go`, `Web`, `C++`).
fn title_prefix_is(pre: &str, id: &str) -> bool {
    pre == display_name(id)
        || (id == "javascript" && pre == "Web")
        || (id == "cpp" && matches!(pre, "C++" | "C"))
        || crate::lang::by_id(id).is_some_and(|l| l.name() == pre)
}

/// The text of a list row: a wizard's (see [`row_text`]) or the separator's.
pub fn row_label(row: Row, category: Category) -> String {
    match row {
        Row::Item(w) => row_text(w, category),
        Row::Separator => SEPARATOR_TEXT.to_string(),
    }
}

/// A list row: the title and its badge.
pub fn row_text(w: Wizard, category: Category) -> String {
    let (title, badge) = (list_title(w, category), badge(w, category));
    if badge.is_empty() {
        title
    } else {
        format!("{title}   [{badge}]")
    }
}

/// The languages of `w` for the dialog's detail line (`Rust + Python`; empty for a unit).
pub fn language_line(w: Wizard) -> String {
    let l = languages_of(w);
    l.ids
        .iter()
        .map(|i| display_name(i))
        .chain(l.other.iter().map(|s| s.to_string()))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// What a search finds across every category: wizards that have all the words in the title, the
/// description, the language names or the group; those with the words in the title first.
pub fn search(text: &str) -> Vec<Wizard> {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let mut found: Vec<Wizard> = items(Category::All)
        .into_iter()
        .filter(|w| {
            let group = if languages_of(*w).ids.is_empty() {
                "files"
            } else {
                Wizard::PAGES[w.page()]
            };
            let hay = format!(
                "{} {} {} {}",
                w.title(),
                w.description(),
                group,
                language_line(*w)
            )
            .to_lowercase();
            words.iter().all(|word| hay.contains(word.as_str()))
        })
        .collect();
    found.sort_by_key(|w| {
        let title = w.title().to_lowercase();
        !words.iter().all(|word| title.contains(word.as_str()))
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_remembered_category_round_trips() {
        for c in categories() {
            assert_eq!(Category::parse(&c.key()), Some(c));
        }
        assert_eq!(Category::parse("lang:cobol"), None);
        assert_eq!(Category::parse(""), None);
    }
}
