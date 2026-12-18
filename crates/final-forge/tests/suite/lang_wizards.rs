//! The wizard categories across every language (moved from the core's unit tests: they need every language linked).

use final_forge::designer::wizard_cats::{
    Category, badge, categories, items, list_title, row_text, search,
};
use final_forge::designer::wizards::Wizard;

fn titles(c: Category) -> Vec<&'static str> {
    items(c).into_iter().map(|w| w.title()).collect()
}

#[test]
fn languages_with_templates_are_categories_and_empty_ones_are_not() {
    final_forge::register_languages();
    let cats = categories();
    assert_eq!(cats.first(), Some(&Category::All));
    assert_eq!(cats.last(), Some(&Category::Files));
    for id in [
        "rust",
        "go",
        "nim",
        "zig",
        "craw",
        "python",
        "javascript",
        "cpp",
    ] {
        assert!(cats.contains(&Category::Language(id)), "{id}");
    }
    // HTML, CSS and JSON have no templates of their own: no category.
    for id in ["html", "css", "json"] {
        assert!(!cats.contains(&Category::Language(id)), "{id}");
    }
    for c in &cats {
        assert!(!items(*c).is_empty(), "{c:?} is empty");
    }
}

#[test]
fn every_wizard_is_in_a_category_and_all_has_them_all() {
    final_forge::register_languages();
    assert_eq!(items(Category::All).len(), Wizard::all().len());
    for w in Wizard::all() {
        let in_some = categories()
            .into_iter()
            .filter(|c| matches!(c, Category::Language(_) | Category::Files))
            .any(|c| items(c).contains(&w));
        assert!(in_some, "{} is in no category", w.title());
    }
}

#[test]
fn a_polyglot_template_is_listed_under_each_of_its_languages() {
    final_forge::register_languages();
    let t = "Python Extension (PyO3)";
    assert!(titles(Category::Language("rust")).contains(&t));
    assert!(titles(Category::Language("python")).contains(&t));
    assert!(!titles(Category::Language("go")).contains(&t));
    // The same wizard, not a copy.
    let a = items(Category::Language("rust"))
        .into_iter()
        .find(|w| w.title() == t)
        .unwrap();
    let b = items(Category::Language("python"))
        .into_iter()
        .find(|w| w.title() == t)
        .unwrap();
    assert_eq!(a, b);
    assert_eq!(a.key(), b.key());
    // Nim and Zig modules for Python and Node.js are under Python / the web too.
    assert!(titles(Category::Language("python")).contains(&"Nim: Python Extension (nimpy)"));
    assert!(titles(Category::Language("javascript")).contains(&"Zig: Node.js Addon (N-API)"));
    assert!(titles(Category::Language("cpp")).contains(&"Dynamic Library (C ABI)"));
    // Each of the two languages has its own shared library template (a C ABI .dll / .so).
    assert!(titles(Category::Language("rust")).contains(&"Rust: Shared Library (C ABI)"));
    assert!(titles(Category::Language("cpp")).contains(&"C++: Shared Library (C ABI)"));
    assert!(titles(Category::Language("zig")).contains(&"Sample: Polyglot (Rust + Zig + Nim)"));
    // Lua is no language of the IDE: no category, only a badge.
    assert!(!categories().iter().any(|c| c.name() == "Lua"));
    let lua = items(Category::Language("rust"))
        .into_iter()
        .find(|w| w.title() == "Lua Module (mlua)")
        .unwrap();
    assert_eq!(badge(lua, Category::Language("rust")), "+ Lua");
    // A unit of a project, a form, belongs to no language.
    assert!(titles(Category::Files).contains(&"Data Module"));
    assert!(!titles(Category::Language("rust")).contains(&"Data Module"));
}

#[test]
fn a_language_lists_its_own_wizards_before_polyglot_ones_of_another() {
    final_forge::register_languages();
    let python = titles(Category::Language("python"));
    // The common types first, then Python's own extras before another language's templates that use Python.
    assert_eq!(
        &python[..2],
        ["Python: Application", "Python: Button and Event Demo"]
    );
    assert!(
        python
            .iter()
            .position(|t| *t == "Python: Console Application (Pixi)")
            < python.iter().position(|t| *t == "Python Extension (PyO3)")
    );
    assert!(python.iter().position(|t| *t == "Python Extension (PyO3)") > Some(3));
}

#[test]
fn badges_name_the_other_languages() {
    final_forge::register_languages();
    let pyo3 = items(Category::All)
        .into_iter()
        .find(|w| w.title() == "Python Extension (PyO3)")
        .unwrap();
    assert_eq!(badge(pyo3, Category::Language("rust")), "+ Python");
    assert_eq!(badge(pyo3, Category::Language("python")), "+ Rust");
    assert_eq!(badge(pyo3, Category::All), "Rust + Python");
    let console = items(Category::All)
        .into_iter()
        .find(|w| w.title() == "Console Application")
        .unwrap();
    assert_eq!(badge(console, Category::Language("rust")), "");
    assert_eq!(badge(console, Category::All), "Rust");
    let nim = items(Category::All)
        .into_iter()
        .find(|w| w.title() == "Nim: Node.js Addon (N-API)")
        .unwrap();
    assert_eq!(badge(nim, Category::All), "+ JS/TS");
    assert_eq!(
        list_title(nim, Category::Language("nim")),
        "Node.js Addon (N-API)"
    );
    assert_eq!(
        row_text(pyo3, Category::Language("python")),
        "Python Extension (PyO3)   [+ Rust]"
    );
}

#[test]
fn search_filters_across_languages() {
    final_forge::register_languages();
    let find = |t: &str| search(t).into_iter().map(|w| w.title()).collect::<Vec<_>>();
    assert!(find("python").contains(&"Python Extension (PyO3)"));
    assert!(find("python").contains(&"Python: Console Application"));
    assert!(find("zzqq").is_empty());
    assert_eq!(search("").len(), Wizard::all().len());
    // The language names are searched too: "go" finds Go's templates.
    assert!(
        find("go console")
            .iter()
            .any(|t| t.contains("Console Application"))
    );
}

/// Makes every project wizard of Rust, Python and Craw (and the samples) in `$CCL_TEMPLATES_DIR/<key>`, so a script can build
/// and test them (`tools/check-templates.sh`).  `CCL_TEMPLATES_ONLY=<text>` keeps the keys that contain it; `CCL_TEMPLATES_LANGS=all` (or `go,nim,...`) widens it to those languages.
#[test]
#[ignore = "tool: writes the project templates into $CCL_TEMPLATES_DIR for tools/check-templates.sh"]
fn generate_project_templates_for_building() {
    final_forge::register_languages();
    let base =
        std::path::PathBuf::from(std::env::var_os("CCL_TEMPLATES_DIR").expect("CCL_TEMPLATES_DIR"));
    let only = std::env::var("CCL_TEMPLATES_ONLY").unwrap_or_default();
    let mut failed = Vec::new();
    for w in Wizard::all() {
        let Some(key) = w.key() else { continue };
        let langs = final_forge::designer::wizard_cats::languages_of(w).ids;
        if !w.makes_project()
            || !key.contains(&only)
            || !langs.iter().any(|l| {
                std::env::var("CCL_TEMPLATES_LANGS")
                    .map_or(["rust", "python", "craw", "javascript"].contains(l), |v| {
                        v.split(',').any(|x| x == "all" || x == *l)
                    })
            })
        {
            continue;
        }
        let dir = base.join(key);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let made = match w {
            Wizard::Application => final_forge::designer::wizards::application(&dir),
            Wizard::ButtonDemo => final_forge::designer::wizards::button_demo(&dir),
            Wizard::MdiApplication => final_forge::designer::wizards::mdi_application(&dir),
            Wizard::DynamicPackage => final_forge::designer::wizards::dynamic_package(&dir),
            Wizard::TodoSample => final_forge::designer::wizards::todo_sample(&dir),
            Wizard::PythonLabSample => final_forge::designer::wizards::python_lab_sample(&dir),
            Wizard::GallerySample => final_forge::designer::gallery::gallery_sample(&dir),
            Wizard::Template(t) => final_forge::designer::templates::create(t, &dir),
            Wizard::App(a) => final_forge::designer::apps::create(a, &dir),
            Wizard::Lang(t) => final_forge::lang::by_id(t.lang)
                .unwrap()
                .create_from_template(t.key, &dir),
            _ => continue,
        };
        // CCL Direct needs the C library built first: not a template fault.
        if let Err(e) = made.map_err(|e| e.to_string()).map_err(|e| {
            if e.contains("was not found") {
                String::new()
            } else {
                e
            }
        }) && !e.is_empty()
        {
            failed.push(format!("{key}: {e}"));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
