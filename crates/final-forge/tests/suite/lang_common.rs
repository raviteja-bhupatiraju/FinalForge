//! The common templates in every language (the same form, the same demo, a readme and a .gitignore), moved here from the
//! core's unit tests: they need every language linked, which only this crate does.
use std::path::{Path, PathBuf};

use final_forge::designer::wizard_cats::{self, Category, Row};
use final_forge::designer::wizards::{self, Wizard};
use final_forge::lang::common::{self, Common};
use final_forge::lang::{self, BUTTON_DEMO_RFM, NEW_FORM_RFM};

fn scratch(name: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "rs-common-{}-{}-{name}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The languages that have common templates, in the order of the language list.
fn languages() -> Vec<&'static str> {
    final_forge::register_languages();
    let mut out: Vec<&'static str> = Vec::new();
    for l in lang::all() {
        if common::TABLE.iter().any(|(id, _, _)| *id == l.id()) {
            out.push(l.id());
        }
    }
    out
}

fn wizard_for(lang: &str, c: Common) -> Option<Wizard> {
    let key = common::key_of(lang, c)?;
    Wizard::all().into_iter().find(|w| w.key() == Some(key))
}

/// Makes the common template `c` of `lang` in a scratch folder: the folder, and the file it opens.
fn make(lang: &str, c: Common) -> (PathBuf, PathBuf) {
    final_forge::register_languages();
    let dir = scratch(&format!("{lang}-{}", c.key()));
    let key = common::key_of(lang, c).unwrap();
    let w = wizard_for(lang, c).unwrap_or_else(|| panic!("{lang} {key} is no wizard"));
    let opened = match w {
        Wizard::Application => wizards::application(&dir),
        Wizard::ButtonDemo => wizards::button_demo(&dir),
        Wizard::Template(t) => final_forge::designer::templates::create(t, &dir),
        Wizard::Lang(t) => lang::by_id(t.lang)
            .unwrap()
            .create_from_template(t.key, &dir),
        other => panic!("{other:?}"),
    }
    .unwrap_or_else(|e| panic!("{lang} {key}: {e}"));
    (dir, opened)
}

/// Every file of `dir` below it (not `target`), relative.
fn files(dir: &Path) -> Vec<PathBuf> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if !matches!(
                    p.file_name().and_then(|n| n.to_str()),
                    Some("target" | ".git" | "node_modules")
                ) {
                    walk(base, &p, out);
                }
            } else {
                out.push(p.strip_prefix(base).unwrap().to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn form_file(dir: &Path) -> Option<PathBuf> {
    files(dir)
        .into_iter()
        .find(|f| f.extension().is_some_and(|e| e == "rfm"))
        .map(|f| dir.join(f))
}

/// The text of `object <name>: ...` to its `end`, with the indentation of its first line removed.
fn block(rfm: &str, name: &str) -> String {
    let lines: Vec<&str> = rfm.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.trim_start().starts_with(&format!("object {name}:")))
        .unwrap_or_else(|| panic!("no {name} in\n{rfm}"));
    let indent = lines[start].len() - lines[start].trim_start().len();
    let mut out = Vec::new();
    for l in &lines[start..] {
        out.push(&l[indent.min(l.len() - l.trim_start().len())..]);
        if l.len() - l.trim_start().len() == indent && l.trim() == "end" {
            break;
        }
    }
    out.join("\n")
}

/// The file called `rel`'s last part, wherever it is below `dir` (Nim and Zig put units in `src`).
fn read(dir: &Path, rel: &str) -> String {
    let name = Path::new(rel).file_name().unwrap().to_owned();
    let found = files(dir)
        .into_iter()
        .find(|f| f.ends_with(rel) || f.file_name() == Some(&name));
    let path = found.map_or_else(|| dir.join(rel), |f| dir.join(f));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn every_language_lists_the_common_types_first_in_the_same_order() {
    final_forge::register_languages();
    for id in languages() {
        let rows = wizard_cats::rows(Category::Language(id));
        let expected: Vec<Common> = Common::ALL
            .into_iter()
            .filter(|c| common::key_of(id, *c).is_some())
            .collect();
        // Every language has the Console Application and the Library; the forms are a language's own.
        assert!(
            expected.len() >= 2
                && expected.contains(&Common::Console)
                && expected.contains(&Common::Library),
            "{id}"
        );
        // The common types: the same titles, the table's keys, in the standard order.
        for (i, c) in expected.iter().enumerate() {
            let Row::Item(w) = rows[i] else {
                panic!("{id}: row {i} is the separator")
            };
            assert_eq!(
                wizard_cats::list_title(w, Category::Language(id)),
                c.title(),
                "{id} row {i}"
            );
            assert_eq!(w.key(), common::key_of(id, *c), "{id} {c:?}");
        }
        // Then one separator, then the language's own extras (none of them a common type).
        let n = expected.len();
        assert_eq!(wizard_cats::common_len(Category::Language(id)), n, "{id}");
        assert_eq!(rows.get(n), Some(&Row::Separator), "{id}");
        for r in &rows[n + 1..] {
            let Row::Item(w) = r else {
                panic!("{id}: a second separator")
            };
            assert!(
                wizard_cats::common_of(*w).is_none()
                    || wizard_cats::languages_of(*w).ids.first() != Some(&id),
                "{id}: {} is common but below the separator",
                w.title()
            );
        }
    }
    // Craw leads the languages, so its Application is the first of New Items; Rust's follows.
    assert_eq!(
        wizard_cats::items(Category::All)
            .first()
            .and_then(|w| w.key()),
        Some("craw_application")
    );
    assert_eq!(
        wizard_cats::items(Category::Language("rust"))
            .first()
            .copied(),
        Some(Wizard::Application)
    );
}

#[test]
fn all_languages_groups_the_common_types_by_type() {
    final_forge::register_languages();
    let items = wizard_cats::items(Category::All);
    let n = wizard_cats::common_len(Category::All);
    assert_eq!(n, common::TABLE.len());
    let mut last = (0usize, 0usize);
    for w in &items[..n] {
        let c = wizard_cats::common_of(*w).unwrap();
        let lang_index = lang::all()
            .iter()
            .position(|l| Some(l.id()) == wizard_cats::languages_of(*w).ids.first().copied())
            .unwrap();
        assert!(
            (c.rank(), lang_index) > last || last == (0, 0),
            "{} is out of order",
            w.title()
        );
        last = (c.rank(), lang_index);
    }
    // Every language's Application is adjacent: the first n_languages rows.
    let langs = languages();
    let with_forms = langs
        .iter()
        .filter(|id| common::key_of(id, Common::Application).is_some())
        .count();
    let first: Vec<&str> = items[..with_forms].iter().map(|w| w.title()).collect();
    assert!(
        first
            .iter()
            .all(|t| *t == "Application" || t.ends_with(": Application")),
        "{first:?}"
    );
    assert!(
        first.contains(&"Application") && first[0] != "Application",
        "Craw leads the languages: {first:?}"
    );
    let rows = wizard_cats::rows(Category::All);
    assert_eq!(rows[n], Row::Separator);
    assert!(rows[..n].iter().all(|r| matches!(r, Row::Item(_))));
}

#[test]
fn the_table_names_real_wizards_with_unique_keys() {
    final_forge::register_languages();
    let mut keys: Vec<&str> = common::TABLE.iter().map(|(_, _, k)| *k).collect();
    for (lang, c, key) in common::TABLE {
        let w = wizard_for(lang, *c).unwrap_or_else(|| panic!("{lang} {c:?} {key}: no wizard"));
        assert_eq!(w.key(), Some(*key));
    }
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), common::TABLE.len());
}

#[test]
fn every_common_template_makes_a_project_with_a_readme_and_a_gitignore() {
    final_forge::register_languages();
    for (lang, c, key) in common::TABLE {
        let (dir, opened) = make(lang, *c);
        assert!(
            opened.is_file(),
            "{lang} {key}: {} is not a file",
            opened.display()
        );
        assert!(
            dir.join("README.md").is_file(),
            "{lang} {key}: no README.md in {:?}",
            files(&dir)
        );
        assert!(
            dir.join(".gitignore").is_file(),
            "{lang} {key}: no .gitignore"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The languages whose Application and Button and Event Demo are a CCL form (an .rfm).
const RFM_LANGUAGES: [&str; 6] = ["rust", "go", "nim", "zig", "cpp", "haskell"];

/// Go keeps the designer's names (`Button1`: its form fields are exported); the others name components as values (`button1`).
fn lower(id: &str) -> bool {
    id != "go"
}

/// The form text without its `OnCreate = ...` line (each language binds the handler under its own name), and whether it had one.
fn without_on_create(rfm: &str) -> (String, bool) {
    let had = rfm
        .lines()
        .any(|l| l.trim_start().starts_with("OnCreate = "));
    (
        rfm.lines()
            .filter(|l| !l.trim_start().starts_with("OnCreate = "))
            .map(|l| format!("{l}\n"))
            .collect(),
        had,
    )
}

#[test]
fn the_empty_application_is_the_same_form_in_every_language() {
    final_forge::register_languages();
    for id in RFM_LANGUAGES {
        let (dir, _) = make(id, Common::Application);
        let rfm = form_file(&dir).unwrap_or_else(|| panic!("{id}: no .rfm in {:?}", files(&dir)));
        // The empty form, plus the OnCreate handler every language's template has (its name is the language's own).
        let (text, had) = without_on_create(&std::fs::read_to_string(&rfm).unwrap());
        assert_eq!(text, NEW_FORM_RFM, "{id}");
        assert!(had, "{id}: the form binds OnCreate");
        assert!(
            NEW_FORM_RFM.contains("Width = 480")
                && NEW_FORM_RFM.contains("Height = 360")
                && NEW_FORM_RFM.contains("Position = poScreenCenter")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn the_button_demo_form_has_the_same_bytes_in_every_language() {
    final_forge::register_languages();
    let mut blocks: Vec<(String, String, String)> = Vec::new();
    for id in RFM_LANGUAGES {
        let (dir, _) = make(id, Common::ButtonDemo);
        let rfm = form_file(&dir).unwrap_or_else(|| panic!("{id}: no .rfm"));
        let text = std::fs::read_to_string(&rfm).unwrap();
        // The whole file is the one text (without the OnCreate binding each language adds); the button and label
        // blocks are compared on their own too.  Go keeps Button1/Label1, the others name them as values.
        let (plain, had) = without_on_create(&text);
        assert!(had, "{id}: the form binds OnCreate");
        assert_eq!(plain, common::button_demo_rfm(lower(id)), "{id}");
        let (b, l) = common::demo_names(lower(id));
        blocks.push((id.to_string(), block(&text, b), block(&text, l)));
        let _ = std::fs::remove_dir_all(&dir);
    }
    for (id, button, label) in &blocks {
        let first = blocks.iter().find(|(i, ..)| lower(i) == lower(id)).unwrap();
        assert_eq!(button, &first.1, "{id} button");
        assert_eq!(label, &first.2, "{id} label");
    }
    for (id, button, label) in &blocks {
        let click = if lower(id) {
            "OnClick = button1Click"
        } else {
            "OnClick = Button1Click"
        };
        assert!(
            button.contains("Caption = 'Click me'") && button.contains(click),
            "{id}: {button}"
        );
        assert!(label.contains("Caption = 'Ready'"), "{id}: {label}");
    }
}

#[test]
fn the_demo_form_and_the_empty_form_load_in_the_designer() {
    final_forge::register_languages();
    for text in [NEW_FORM_RFM, BUTTON_DEMO_RFM] {
        let mut app = ccl::app::App::headless();
        let root = ccl::rfm::load(&mut app, text)
            .unwrap_or_else(|e| panic!("{e}\n{text}"))
            .root
            .expect("a form");
        assert_eq!(
            app.get_dyn(root).map(|c| c.name().to_string()).as_deref(),
            Some("Form1")
        );
        if text == BUTTON_DEMO_RFM {
            for (name, class) in [("Button1", "Button"), ("Label1", "Label")] {
                let id = app
                    .find_component(root, name)
                    .unwrap_or_else(|| panic!("no {name}"));
                assert_eq!(app.get_dyn(id).map(|c| c.class_name()), Some(class));
            }
            // Written again, the same text: it is the form the designer would save.
            assert_eq!(ccl::rfm::write(&app, root), text);
        }
    }
}

#[test]
fn the_button_demo_has_its_handler_written_in_every_language() {
    final_forge::register_languages();
    let want: [(&str, &str, &[&str]); 9] = [
        (
            "haskell",
            "Unit1.hs",
            &[
                "button1Click :: Form1 -> Button -> IO ()",
                "\"Clicked \"",
                "Label.setCaption (label1 form)",
            ],
        ),
        (
            "rust",
            "src/unit1.rs",
            &[
                "fn button1_click",
                "Clicked {n} time",
                "self.label1().set_caption",
            ],
        ),
        (
            "go",
            "unit1.go",
            &[
                "Button1Click(form *Form1, sender ccl.Button)",
                "Clicked %d time%s",
                "form.Label1.SetCaption",
            ],
        ),
        (
            "nim",
            "unit1.nim",
            &[
                "proc button1Click(self: Form1; sender: Button)",
                "Clicked ",
                "self.label1.caption",
            ],
        ),
        (
            "zig",
            "unit1.zig",
            &[
                "pub fn button1Click(",
                "Clicked {d} time{s}",
                "form.label1().setCaption",
            ],
        ),
        (
            "cpp",
            "src/unit1.cpp",
            &[
                "void Form1::button1Click",
                "\"Clicked \"",
                "ccl_set_str(app, label1",
            ],
        ),
        (
            "craw",
            "main.craw",
            &[
                "def button1_click(sender):",
                "Clicked {clicks} time{plural}",
                "find(\"label1\").caption",
            ],
        ),
        (
            "javascript",
            "app.js",
            &[
                "addEventListener(\"click\"",
                "Clicked ${clicks} time",
                "getElementById(\"Label1\")",
            ],
        ),
        (
            "python",
            "src/handlers.py",
            &[
                "def button1_click",
                "Clicked %d time",
                "form.label1.Caption",
            ],
        ),
    ];
    for (id, file, needles) in want {
        let (dir, _) = make(id, Common::ButtonDemo);
        let text = read(&dir, file);
        for n in needles {
            assert!(text.contains(n), "{id} {file} lacks {n:?}:\n{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn craw_and_the_web_have_the_same_demo_with_the_same_names_and_sizes() {
    final_forge::register_languages();
    let (craw, _) = make("craw", Common::ButtonDemo);
    let form = read(&craw, "main.crawform");
    for needle in [
        "object Form1: Form",
        "object button1: Button",
        "caption = \"Click me\"",
        "left = 24",
        "top = 24",
        "width = 120",
        "height = 32",
        "object label1: Label",
        "caption = \"Ready\"",
        "top = 72",
        "width = 432",
        "height = 24",
        "width = 480",
        "height = 360",
        "position = \"screen_center\"",
        "on Click = button1_click",
    ] {
        assert!(form.contains(needle), "{needle}:\n{form}");
    }
    let empty = scratch("craw-empty");
    lang::by_id("craw")
        .unwrap()
        .create_from_template("craw_application", &empty)
        .unwrap();
    let form = read(&empty, "main.crawform");
    assert!(
        form.contains("object Form1: Form")
            && form.contains("width = 480")
            && form.contains("height = 360")
            && form.contains("position = \"screen_center\"")
            && form.matches("object ").count() == 1,
        "{form}"
    );
    let (web, _) = make("javascript", Common::ButtonDemo);
    let page = read(&web, "index.html");
    assert!(
        page.contains("id=\"Button1\"")
            && page.contains(">Click me<")
            && page.contains("id=\"Label1\"")
            && page.contains(">Ready<"),
        "{page}"
    );
    let (shell, _) = make("javascript", Common::Application);
    let page = read(&shell, "index.html");
    assert!(
        page.contains("<title>Form1</title>") && !page.contains("<button"),
        "{page}"
    );
}

#[test]
fn the_languages_with_forms_have_nothing_else_in_the_empty_application() {
    final_forge::register_languages();
    // The paired unit has no components and one handler: the OnCreate every language's template writes.
    let (dir, _) = make("rust", Common::Application);
    let unit = read(&dir, "src/unit1.rs");
    assert!(
        unit.contains("pub Form1 in \"unit1.rfm\" {}")
            && unit.matches("fn ").count() == 1
            && unit.contains("fn form1_create"),
        "{unit}"
    );
    let (dir, _) = make("go", Common::Application);
    assert_eq!(read(&dir, "unit1.go").matches("func (h").count(), 1, "go");
    let (dir, _) = make("nim", Common::Application);
    assert_eq!(
        read(&dir, "unit1.nim")
            .lines()
            .filter(|l| l.starts_with("proc "))
            .count(),
        1,
        "nim"
    );
    let (dir, _) = make("zig", Common::Application);
    assert_eq!(
        read(&dir, "unit1.zig")
            .lines()
            .filter(|l| l.trim_start().starts_with("pub fn "))
            .count(),
        1,
        "zig"
    );
    let (dir, _) = make("haskell", Common::Application);
    assert_eq!(
        read(&dir, "Unit1.hs")
            .lines()
            .filter(|l| !l.trim_start().starts_with("--") && l.contains(" :: "))
            .count(),
        1,
        "haskell"
    );
}

/// Makes every common template into `$RS_COMMON_OUT/<language>-<key>`, to build and run them by hand
/// (`RS_COMMON_OUT=/tmp/x cargo test -p final-forge --lib generate_every_common_template -- --ignored`).
#[test]
#[ignore = "tool: writes projects into $RS_COMMON_OUT for end-to-end runs"]
fn generate_every_common_template() {
    final_forge::register_languages();
    let out = PathBuf::from(std::env::var_os("RS_COMMON_OUT").expect("RS_COMMON_OUT"));
    for (lang, c, key) in common::TABLE {
        let (dir, _) = make(lang, *c);
        let to = out.join(format!("{lang}-{key}"));
        let _ = std::fs::remove_dir_all(&to);
        std::fs::create_dir_all(&out).unwrap();
        if std::fs::rename(&dir, &to).is_err() {
            let status = std::process::Command::new("cp")
                .arg("-a")
                .arg(&dir)
                .arg(&to)
                .status()
                .unwrap();
            assert!(status.success());
        }
    }
}

#[test]
fn the_cpp_form_project_finds_the_ccl_runtime_through_a_generated_cmake_file() {
    final_forge::register_languages();
    let (dir, _) = make("cpp", Common::ButtonDemo);
    let cml = read(&dir, "CMakeLists.txt");
    assert!(
        cml.contains("include(\"${CMAKE_CURRENT_SOURCE_DIR}/ccl-runtime.cmake\" OPTIONAL)")
            && cml.contains("CCL_LIB")
            && cml.contains("CCL_INCLUDE_DIR"),
        "{cml}"
    );
    assert!(read(&dir, ".gitignore").contains("ccl-runtime.cmake"));
    assert!(final_forge::lang::cpp::is_ccl_form_project(&dir));
    // The console project does not build the runtime.
    let (console, _) = make("cpp", Common::Console);
    assert!(!final_forge::lang::cpp::is_ccl_form_project(&console));
}

/// A Cargo project is Rust's, ahead of a Makefile (C++'s); `.rs` files are Rust's.
#[test]
fn cargo_wins_over_a_makefile_and_rs_files_are_rust() {
    final_forge::register_languages();
    let d = std::env::temp_dir().join(format!("rs-suite-cargo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("rs")).unwrap();
    std::fs::write(d.join("rs/Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    std::fs::write(d.join("rs/Makefile"), "").unwrap();
    assert_eq!(
        final_forge::lang::of_project(&d.join("rs")).map(|l| l.id()),
        Some("rust")
    );
    assert_eq!(
        final_forge::lang::for_path(std::path::Path::new("a.rs")).map(|l| l.id()),
        Some("rust")
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// A Rust project keeps F9 unless an HTML page is in the editor; Craw projects hold `.rs` files, so Rust is registered with Craw.
#[test]
fn f9_in_a_rust_project_and_craw_projects_have_rust_support() {
    use final_forge::designer::ide::features::web::{WebRun, web_run};
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("rs-suite-f9-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rust = dir.join("rust");
    std::fs::create_dir_all(&rust).unwrap();
    std::fs::write(rust.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    std::fs::write(
        rust.join("package.json"),
        "{\"scripts\":{\"start\":\"node x\"}}",
    )
    .unwrap();
    assert_eq!(web_run(Some(&rust), Some(&rust.join("a.js"))), None);
    assert_eq!(
        web_run(Some(&rust), Some(&rust.join("doc").join("a.html"))),
        Some(WebRun::Serve {
            root: rust.clone(),
            page: rust.join("doc").join("a.html")
        })
    );
    assert!(
        final_forge::lang::by_id("craw").is_some() && final_forge::lang::by_id("rust").is_some()
    );
    assert_eq!(
        final_forge::lang::for_path(&dir.join("proj").join("src").join("helper.rs"))
            .map(|l| l.id()),
        Some("rust")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rust_and_cpp_forms_name_new_components_in_lower_case() {
    final_forge::register_languages();
    assert!(lang::units_of("rust").lowercase_names());
    // C++ has its own (read-only) form units since LANG-03; its templates name components in lower case too.
    assert!(lang::units_of("cpp").lowercase_names());
}

/// The Application and the Button and Event Demo of Craw and Python set a property when the form is made.
#[test]
fn craw_and_python_set_a_property_on_create() {
    let want: [(&str, Common, &str, &[&str]); 4] = [
        (
            "craw",
            Common::Application,
            "main.craw",
            &["form.caption = \"Form1 - set by OnCreate\""],
        ),
        (
            "craw",
            Common::ButtonDemo,
            "main.craw",
            &[
                "form.find(\"label1\").caption = \"Set by OnCreate\"",
                "Clicked {clicks} time{plural}",
            ],
        ),
        (
            "python",
            Common::Application,
            "src/handlers.py",
            &[
                "def form_create",
                "app.form.Caption = \"Form1 - set by OnCreate\"",
            ],
        ),
        (
            "python",
            Common::ButtonDemo,
            "src/handlers.py",
            &[
                "def form_create",
                "app.form.label1.Caption = \"Set by OnCreate\"",
                "Clicked %d time",
            ],
        ),
    ];
    for (id, c, file, needles) in want {
        let (dir, rfm) = make(id, c);
        let text = read(&dir, file);
        for n in needles {
            assert!(
                text.contains(n),
                "{id} {file} lacks {n:?}:
{text}"
            );
        }
        if id == "python" {
            assert!(
                std::fs::read_to_string(&rfm).unwrap().contains(
                    "  OnCreate = FormCreate
"
                ),
                "the form binds OnCreate"
            );
            let unit = read(&dir, "src/unit1.rs");
            assert!(
                unit.contains("fn form_create") && unit.contains("\"form_create(app.form)\""),
                "{unit}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
