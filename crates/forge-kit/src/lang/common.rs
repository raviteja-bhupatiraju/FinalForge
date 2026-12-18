//! The common application types of New Items: the same names, the same order and the same
//! behavior in every language where they make sense, listed first in each language's category
//! (then a separator, then the language's own extras).
//!
//! | type | key | what it makes |
//! |---|---|---|
//! | Application | `app_empty` | the standard entry and an empty main form: `Form1`, 480 x 360, centered, with an empty paired unit |
//! | Button and Event Demo | `app_button_demo` | that form with `Button1` (`Click me`) and `Label1` (`Ready`), whose `OnClick` handler is written in the unit and counts: `Clicked 1 time`, `Clicked 2 times` |
//! | Console Application | `console` | hello world, arguments, exit code |
//! | Library | `library` | a reusable library or package with one function and a test |
//! | Unit Test Project | `unit_test` | only where the language has a project made of tests (Go) |
//!
//! [`TABLE`] says which template of which language is which type; the languages' own template
//! keys do not change.  The Button and Event Demo of every language with forms is made by
//! [`button_demo`] from the one form text [`BUTTON_DEMO_RFM`](super::BUTTON_DEMO_RFM), so the
//! `.rfm` is the same bytes everywhere; only the handler's code is the language's.

use std::path::{Path, PathBuf};

use super::FormUnits;

/// A common application type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Common {
    Application,
    ButtonDemo,
    Console,
    Library,
    UnitTest,
}

impl Common {
    /// The types in the order New Items lists them.
    pub const ALL: [Common; 5] = [
        Common::Application,
        Common::ButtonDemo,
        Common::Console,
        Common::Library,
        Common::UnitTest,
    ];

    /// Its language-neutral key.
    pub fn key(self) -> &'static str {
        match self {
            Common::Application => "app_empty",
            Common::ButtonDemo => "app_button_demo",
            Common::Console => "console",
            Common::Library => "library",
            Common::UnitTest => "unit_test",
        }
    }

    /// Its title, the same in every language (New Items adds `Go: ` in the All languages list).
    pub fn title(self) -> &'static str {
        match self {
            Common::Application => "Application",
            Common::ButtonDemo => "Button and Event Demo",
            Common::Console => "Console Application",
            Common::Library => "Library",
            Common::UnitTest => "Unit Test Project",
        }
    }

    /// Its place in the list (0 first).
    pub fn rank(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// Which template (its key, see `Wizard::key`) of which language is which common type.  A
/// language lists its types in [`Common::ALL`] order, whatever order this table has.
pub const TABLE: &[(&str, Common, &str)] = &[
    ("rust", Common::Application, "application"),
    ("rust", Common::ButtonDemo, "button_demo"),
    ("rust", Common::Console, "console"),
    ("rust", Common::Library, "library"),
    ("nim", Common::Application, "nim_application"),
    ("nim", Common::ButtonDemo, "nim_button_demo"),
    ("nim", Common::Console, "nim_console"),
    ("nim", Common::Library, "nim_library"),
    ("zig", Common::Application, "zig_application"),
    ("zig", Common::ButtonDemo, "zig_button_demo"),
    ("zig", Common::Console, "zig_console"),
    ("zig", Common::Library, "zig_library"),
    ("python", Common::Application, "python_application"),
    ("python", Common::ButtonDemo, "python_button_demo"),
    ("python", Common::Console, "python_uv_app"),
    ("python", Common::Library, "python_library"),
    ("javascript", Common::Application, "web_application"),
    ("javascript", Common::ButtonDemo, "web_button_demo"),
    ("javascript", Common::Console, "node_application"),
    ("javascript", Common::Library, "web_library"),
    ("craw", Common::Application, "craw_application"),
    ("craw", Common::ButtonDemo, "craw_button_demo"),
    ("craw", Common::Console, "craw_console"),
    ("craw", Common::Library, "craw_library"),
    ("go", Common::Application, "go_application"),
    ("go", Common::ButtonDemo, "go_button_demo"),
    ("go", Common::Console, "go_console"),
    ("go", Common::Library, "go_library"),
    ("go", Common::UnitTest, "go_tests"),
    ("cpp", Common::Application, "cpp_application"),
    ("cpp", Common::ButtonDemo, "cpp_button_demo"),
    ("cpp", Common::Console, "cpp_console"),
    ("cpp", Common::Library, "cpp_library"),
    ("ocaml", Common::Application, "ocaml_application"),
    ("ocaml", Common::ButtonDemo, "ocaml_button_demo"),
    ("ocaml", Common::Console, "ocaml_console"),
    ("ocaml", Common::Library, "ocaml_library"),
    ("ocaml", Common::UnitTest, "ocaml_tests"),
    ("haskell", Common::Application, "haskell_application"),
    ("haskell", Common::ButtonDemo, "haskell_button_demo"),
    ("haskell", Common::Console, "haskell_console"),
    ("haskell", Common::Library, "haskell_library"),
    ("haskell", Common::UnitTest, "haskell_tests"),
];

/// The common type that template `key` is (in any language).
pub fn of_key(key: &str) -> Option<(&'static str, Common)> {
    TABLE
        .iter()
        .find(|(_, _, k)| *k == key)
        .map(|(l, c, _)| (*l, *c))
}

/// The template key of type `common` in language `lang`.
pub fn key_of(lang: &str, common: Common) -> Option<&'static str> {
    TABLE
        .iter()
        .find(|(l, c, _)| *l == lang && *c == common)
        .map(|(_, _, k)| *k)
}

/// The caption the handler gives `Label1` after `n` clicks: `Clicked 1 time`, `Clicked 2 times`.
pub fn clicked_text(n: u32) -> String {
    format!("Clicked {n} time{}", if n == 1 { "" } else { "s" })
}

/// The components of the Button and Event Demo, as the units' `sync_components` takes them.
/// `lower`: the names of a language that names components as values (`FormUnits::lowercase_names`).
pub fn demo_components(lower: bool) -> Vec<(String, String)> {
    let (b, l) = demo_names(lower);
    vec![
        (b.to_string(), "Button".to_string()),
        (l.to_string(), "Label".to_string()),
    ]
}

/// The names of the demo's button and label: `Button1`, `Label1`; `button1`, `label1` when `lower`.
pub fn demo_names(lower: bool) -> (&'static str, &'static str) {
    if lower {
        ("button1", "label1")
    } else {
        ("Button1", "Label1")
    }
}

/// [`BUTTON_DEMO_RFM`](super::BUTTON_DEMO_RFM) for a language that names components as values when `lower`
/// (the same form otherwise, byte for byte).
pub fn button_demo_rfm(lower: bool) -> String {
    let (b, l) = demo_names(lower);
    super::BUTTON_DEMO_RFM
        .replace("Button1", b)
        .replace("Label1", l)
}

/// The Button and Event Demo of a language with forms: its project (`create_project`), the form
/// [`BUTTON_DEMO_RFM`], the unit with a `Button1Click` handler stub (the one "Add event handler
/// stub" writes), `fill` putting the click-counting code in it, and the project files.  Returns
/// the form's path.
pub fn button_demo(
    units: &dyn FormUnits,
    dir: &Path,
    fill: fn(&str) -> String,
) -> std::io::Result<PathBuf> {
    let step = |what: &str, r: std::io::Result<()>| {
        r.map_err(|e| std::io::Error::new(e.kind(), format!("{what}: {e}")))
    };
    let rfm = units.create_project(dir, "Form1")?;
    step(
        "writing the form",
        std::fs::write(&rfm, button_demo_rfm(units.lowercase_names())),
    )?;
    let unit = units.unit_path(&rfm);
    step(
        "listing the components",
        units
            .sync_components(&unit, "Form1", &demo_components(units.lowercase_names()))
            .map(|_| ()),
    )?;
    step(
        "adding the handler",
        units
            .add_handler(
                &unit,
                "Form1",
                &format!("{}Click", demo_names(units.lowercase_names()).0),
                "OnClick",
                "()",
                "Button",
            )
            .map(|_| ()),
    )?;
    let text = std::fs::read_to_string(&unit)
        .map_err(|e| std::io::Error::new(e.kind(), format!("reading {}: {e}", unit.display())))?;
    step("writing the handler", std::fs::write(&unit, fill(&text)))?;
    step(
        "writing the project files",
        units.ensure_project_files(dir, &rfm, "Form1").map(|_| ()),
    )?;
    Ok(rfm)
}

// ---- the Skia / Material Gallery ------------------------------------------------------------

/// The form of every language's "Skia / Material Gallery" template: `Form1` with a Material app bar and
/// navigation bar over a scrolling stage holding the Material, Modern, Classic, Data and Dialogs sections of the
/// designed gallery (`scripts/skia-gallery/make_gallery.py` makes it from `samples/android/gallery/forms`).
/// Handlers: `FilledButtonClick`, `DarkSwitchChange`, `NavSelect`.
pub const GALLERY_RFM: &str = include_str!("../../templates/skia-gallery/Gallery.rfm");

/// The components the gallery's handlers use, as the units' `sync_components` takes them (`lower`: a language
/// that names components as values, `appBar`).
pub fn gallery_components(lower: bool) -> Vec<(String, String)> {
    [
        ("AppBar", "MdAppBar"),
        ("Nav", "MdNavBar"),
        ("FilledButton", "MdButton"),
        ("DarkSwitch", "MdSwitch"),
    ]
    .iter()
    .map(|(n, c)| (gallery_name(n, lower), c.to_string()))
    .collect()
}

/// `AppBar` as the language names it: `appBar` when `lower`.
pub fn gallery_name(name: &str, lower: bool) -> String {
    if !lower {
        return name.to_string();
    }
    let mut c = name.chars();
    c.next()
        .map(|f| f.to_ascii_lowercase().to_string() + c.as_str())
        .unwrap_or_default()
}

/// [`GALLERY_RFM`] with the names of the components and handlers the language uses.
pub fn gallery_rfm(lower: bool) -> String {
    let mut t = GALLERY_RFM.to_string();
    if lower {
        for n in [
            "AppBar",
            "Nav",
            "FilledButtonClick",
            "DarkSwitchChange",
            "NavSelect",
            "FilledButton",
            "DarkSwitch",
        ] {
            // Whole words, in the `object Name:` lines and the `OnX = Name` values.
            let (from, to) = (n.to_string(), gallery_name(n, true));
            t = t
                .replace(&format!("object {from}:"), &format!("object {to}:"))
                .replace(&format!("= {from}\n"), &format!("= {to}\n"));
        }
    }
    t
}

/// The gallery's handlers: (method, event, arguments, sender class), in `FormUnits::add_handler`'s terms.
pub const GALLERY_HANDLERS: [(&str, &str, &str, &str); 3] = [
    ("FilledButtonClick", "OnClick", "()", "MdButton"),
    ("DarkSwitchChange", "OnChange", "()", "MdSwitch"),
    ("NavSelect", "OnSelect", "IndexArgs", "MdNavBar"),
];

/// The Skia / Material Gallery of a language with forms: its project, the form [`GALLERY_RFM`], the unit with a stub
/// for each of [`GALLERY_HANDLERS`], `fill` writing the bodies, and the project files.  Returns the form's path.
pub fn skia_gallery(
    units: &dyn FormUnits,
    dir: &Path,
    fill: fn(&str) -> String,
) -> std::io::Result<PathBuf> {
    let step = |what: &str, r: std::io::Result<()>| {
        r.map_err(|e| std::io::Error::new(e.kind(), format!("{what}: {e}")))
    };
    let lower = units.lowercase_names();
    let rfm = units.create_project(dir, "Form1")?;
    step("writing the form", std::fs::write(&rfm, gallery_rfm(lower)))?;
    let unit = units.unit_path(&rfm);
    step(
        "listing the components",
        units
            .sync_components(&unit, "Form1", &gallery_components(lower))
            .map(|_| ()),
    )?;
    for (m, ev, args, sender) in GALLERY_HANDLERS {
        step(
            "adding a handler",
            units
                .add_handler(&unit, "Form1", &gallery_name(m, lower), ev, args, sender)
                .map(|_| ()),
        )?;
    }
    let text = std::fs::read_to_string(&unit)
        .map_err(|e| std::io::Error::new(e.kind(), format!("reading {}: {e}", unit.display())))?;
    step("writing the handlers", std::fs::write(&unit, fill(&text)))?;
    step(
        "writing the project files",
        units.ensure_project_files(dir, &rfm, "Form1").map(|_| ()),
    )?;
    Ok(rfm)
}

/// The page names the navigation bar's destinations have, in order.
pub const GALLERY_PAGES: [&str; 5] = ["Material", "Modern", "Classic", "Data", "Dialogs"];

/// The README.md and .gitignore of a form project (files that exist are kept; `ignore` lines are added to the .gitignore).
/// `unit` names the file with the handlers, `run` how it is built and run.
pub fn form_notes(
    dir: &Path,
    lang: &str,
    demo: bool,
    unit: &str,
    run: &str,
    ignore: &str,
) -> std::io::Result<()> {
    form_notes_named(dir, lang, demo, unit, run, ignore, false)
}

/// [`form_notes`] for a language that names components as values when `lower` (`button1`, `label1`).
pub fn form_notes_named(
    dir: &Path,
    lang: &str,
    demo: bool,
    unit: &str,
    run: &str,
    ignore: &str,
    lower: bool,
) -> std::io::Result<()> {
    let name = crate::codegen::package_name(dir);
    let (b, l) = demo_names(lower);
    let what = if demo { format!("a Button and Event Demo: `{b}` and `{l}` on `Form1`; the click handler in `{{unit}}` counts the clicks") } else { "an empty main form, `Form1`".to_string() }.replace("{unit}", unit);
    let readme = dir.join("README.md");
    if !readme.exists() {
        std::fs::write(
            &readme,
            format!(
                "# {name}\n\nA {lang} program with a form designed in Final Forge: {what}.\n\n- The form is the `.rfm` file beside `{unit}` (open it in the designer); `{unit}` holds its event handlers.\n- {run}\n"
            ),
        )?;
    }
    let ignore_file = dir.join(".gitignore");
    let old = std::fs::read_to_string(&ignore_file).unwrap_or_default();
    let missing: String = ignore
        .lines()
        .filter(|l| !old.lines().any(|o| o.trim() == l.trim()))
        .map(|l| format!("{l}\n"))
        .collect();
    if !missing.is_empty() || !ignore_file.exists() {
        let sep = if old.is_empty() || old.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        std::fs::write(&ignore_file, format!("{old}{sep}{missing}"))?;
    }
    Ok(())
}

/// `text` with `new` in place of the first `old` after `anchor`; unchanged when either is missing.
pub fn replace_after(text: &str, anchor: &str, old: &str, new: &str) -> String {
    let Some(a) = text.find(anchor) else {
        return text.to_string();
    };
    let Some(o) = text[a..].find(old).map(|i| a + i) else {
        return text.to_string();
    };
    format!("{}{new}{}", &text[..o], &text[o + old.len()..])
}

/// Go: a `clicks` field in the handlers, the handler's body, `fmt` imported.
pub fn fill_go(text: &str) -> String {
    let t = text
        .replacen("struct {\n}", "struct {\n\tclicks int\n}", 1)
        .replacen("import \"ccl\"", "import (\n\t\"fmt\"\n\n\t\"ccl\"\n)", 1);
    replace_after(
        &t,
        ") Button1Click(",
        "{\n}\n",
        "{\n\th.clicks++\n\tplural := \"s\"\n\tif h.clicks == 1 {\n\t\tplural = \"\"\n\t}\n\tform.Label1.SetCaption(fmt.Sprintf(\"Clicked %d time%s\", h.clicks, plural))\n}\n",
    )
}

/// OCaml: a `clicks` counter before the function, the function's body (the stub's `_self` is used now).
pub fn fill_ocaml(text: &str) -> String {
    let t = text.replacen(
        "let button1_click (_self :",
        "let clicks = ref 0\n\nlet button1_click (self :",
        1,
    );
    replace_after(
        &t,
        "let button1_click",
        "  (* Handles OnClick. *)\n  ()\n",
        "  incr clicks;\n  Ccl.Label.set_caption self.label1\n    (Printf.sprintf \"Clicked %d time%s\" !clicks (if !clicks = 1 then \"\" else \"s\"))\n",
    )
}

/// Rust: `text` with the body of method `name` (the stub's `{` to its closing brace, an indented empty line between) replaced by
/// `body`, whose lines are indented as a method's.
pub fn fill_rust_method(text: &str, name: &str, body: &str) -> String {
    let mut t = text.to_string();
    if let Some(a) = t.find(&format!("fn {name}("))
        && let Some(open) = t[a..].find("{\n").map(|i| a + i + 2)
        && let Some(close) = t[open..].find("    }\n").map(|i| open + i)
    {
        let lines: String = body
            .lines()
            .map(|l| {
                if l.is_empty() {
                    "\n".to_string()
                } else {
                    format!("        {l}\n")
                }
            })
            .collect();
        t.replace_range(open..close, &lines);
    }
    t
}

/// Rust: the handler's body and the counter after the impl.
pub fn fill_rust(text: &str) -> String {
    let body = "let n = CLICKS.get() + 1;\nCLICKS.set(n);\nself.Label1().set_caption(format!(\"Clicked {n} time{}\", if n == 1 { \"\" } else { \"s\" }));";
    let mut t = fill_rust_method(text, "button1_click", body);
    t.push_str("\nthread_local! {\n    /// How many times Button1 was clicked.\n    static CLICKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };\n}\n");
    t
}
