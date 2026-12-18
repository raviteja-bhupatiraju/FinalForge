//! The Craw form designer with the real `craw lsp`: a `.crawform` opens on the design surface, a
//! dropped component, a property, an event and an undo reach the text through `craw/formEdit`, comments
//! survive, and the text tab's edits come back onto the surface.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::DesignSurface;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::craw_forms as cf;
use final_forge::lang::Language;
use final_forge::lang::craw as craw_lang;

fn require_craw_lsp() {
    assert!(
        craw_lang::find_mode(final_forge::lang::craw_tools::Mode::Lsp, "").is_some(),
        "craw lsp (the Craw tools) is not installed"
    );
}

fn project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-crawforms-{tag}-{}", std::process::id()))
        .join("proj");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    craw_lang::Craw
        .create_from_template("craw_login_sample", &d)
        .unwrap();
    d
}

fn open(dir: &Path) -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let form = dir.join("main.crawform");
    let ok = app
        .with_taken_as::<Ide, _>(ide, |app, ide| ide.open_file(app, &form, None))
        .unwrap();
    assert!(ok, "the form opens");
    // craw lsp starts in the background: the open is queued and done on idle once the server is ready.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while cf::current_text().is_none() || cf::current_path().as_deref() != Some(form.as_path()) {
        assert!(
            std::time::Instant::now() < end,
            "the form did not open in the designer within 60 s; status {:?}; error {:?}; path {:?}",
            app[ide].last_message,
            cf::current_error(),
            cf::current_path()
        );
        app.pump(1);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    (app, ide)
}

fn surface(app: &mut App, ide: Handle<Ide>) -> Handle<DesignSurface> {
    app[ide].surface.expect("surface")
}

/// Runs `f` on the surface, then lets the IDE sync the change to the text.
fn edit<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut App, &mut DesignSurface) -> R,
) -> R {
    let s = surface(app, ide);
    let r = app.with_taken_as::<DesignSurface, _>(s, f).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.refresh(app));
    r
}

fn id_of(app: &mut App, ide: Handle<Ide>, name: &str) -> ComponentId {
    let root = app[ide].design_root.unwrap();
    app.find_component(root, name)
        .unwrap_or_else(|| panic!("no component {name}"))
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn designing_a_form_edits_its_text_and_undo_takes_it_back() {
    final_forge::register_languages();
    require_craw_lsp();
    let dir = project("flow");
    let (mut app, ide) = open(&dir);
    let text = cf::current_text().expect("a Craw form is open");
    assert!(
        text.contains("object LoginButton: Button") && text.starts_with("# The login window"),
        "{text}"
    );
    let root = app[ide].design_root.unwrap();
    assert_eq!(app.get_dyn(root).unwrap().class_name(), "Form");
    // The surface has the components, placed by their left/top.
    let login = id_of(&mut app, ide, "LoginButton");
    let b = app.control(login).unwrap().ctl().bounds();
    assert_eq!((b.left, b.top, b.width()), (120, 150, 90));

    // Drop a component.
    let id = edit(&mut app, ide, |app, s| {
        s.add_component(app, "Button", Point::new(30, 150))
            .expect("dropped")
    });
    let name = app.get_dyn(id).unwrap().name().to_string();
    let t = cf::current_text().unwrap();
    assert!(t.contains(&format!("object {name}: Button")), "{t}");
    // Comments and untouched lines survive.
    assert!(t.starts_with("# The login window"));
    assert!(t.contains("on Click = login_click"));

    // A property.
    edit(&mut app, ide, |app, s| {
        s.set_property(app, id, "Caption", "Go").unwrap()
    });
    assert!(cf::current_text().unwrap().contains("caption = \"Go\""));

    // An event.
    edit(&mut app, ide, |app, s| {
        s.set_property(app, id, "OnClick", "go_click").unwrap()
    });
    assert!(cf::current_text().unwrap().contains("on Click = go_click"));

    // A move changes left/top only.
    edit(&mut app, ide, |app, s| {
        s.set_control_bounds(app, id, Rect::bounds(40, 60, 100, 28))
    });
    let t = cf::current_text().unwrap();
    assert!(t.contains("left = 40") && t.contains("top = 60"), "{t}");

    // Undo three times: the move, the event, the caption.
    for _ in 0..3 {
        edit(&mut app, ide, |app, s| assert!(s.undo(app)));
    }
    let t = cf::current_text().unwrap();
    assert!(
        !t.contains("go_click")
            && !t.contains("\"Go\"")
            && t.contains(&format!("object {name}: Button")),
        "{t}"
    );
    // And once more: the component is gone.
    edit(&mut app, ide, |app, s| assert!(s.undo(app)));
    assert!(!cf::current_text().unwrap().contains(&name));
    // Redo brings it back.
    edit(&mut app, ide, |app, s| assert!(s.redo(app)));
    assert!(
        cf::current_text()
            .unwrap()
            .contains(&format!("object {name}: Button"))
    );

    // Delete and rename.
    let cancel = id_of(&mut app, ide, "CancelButton");
    edit(&mut app, ide, |app, s| {
        s.rename(app, cancel, "AbortButton").unwrap()
    });
    let t = cf::current_text().unwrap();
    assert!(
        t.contains("object AbortButton: Button")
            && !t.contains("CancelButton")
            && t.contains("on Click = cancel_click"),
        "{t}"
    );

    // Save writes the text.
    let form = dir.join("main.crawform");
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        assert!(ide.save(app, &form.display().to_string()))
    });
    assert_eq!(
        std::fs::read_to_string(&form).unwrap(),
        cf::current_text().unwrap()
    );
    let code = std::fs::read_to_string(dir.join("main.craw")).unwrap();
    assert!(code.contains("def login_click"), "{code}");
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn text_that_does_not_parse_keeps_the_last_good_surface() {
    final_forge::register_languages();
    require_craw_lsp();
    let dir = project("badtext");
    let (mut app, ide) = open(&dir);
    let before = app[ide]
        .design_root
        .map(|r| app.get_dyn(r).unwrap().name().to_string());
    assert_eq!(before.as_deref(), Some("LoginForm"));
    // The text tab holds text that does not parse: the designer stays as it was.
    let memo = app[ide].rfm_memo.unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.execute(app, final_forge::designer::ide::IdeCommand::ToggleView);
        app[memo].set_text("object MainForm Form\n  oops");
        ide.execute(app, final_forge::designer::ide::IdeCommand::ToggleView);
    });
    assert!(cf::current_error().is_some(), "an error is shown");
    assert!(
        cf::current_text().unwrap().contains("LoginButton"),
        "the last good text is kept"
    );
    let root = app[ide].design_root.unwrap();
    assert!(app.find_component(root, "LoginButton").is_some());
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn text_edits_come_back_on_the_surface() {
    final_forge::register_languages();
    require_craw_lsp();
    let dir = project("textedit");
    let (mut app, ide) = open(&dir);
    let memo = app[ide].rfm_memo.unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.execute(app, final_forge::designer::ide::IdeCommand::ToggleView);
        let t = app[memo]
            .text()
            .replace("caption = \"Sign in\"", "caption = \"Enter\"")
            .replace("object CancelButton", "object QuitButton");
        app[memo].set_text(&t);
        ide.execute(app, final_forge::designer::ide::IdeCommand::ToggleView);
    });
    let root = app[ide].design_root.unwrap();
    assert!(
        app.find_component(root, "QuitButton").is_some()
            && app.find_component(root, "CancelButton").is_none()
    );
    assert!(cf::current_text().unwrap().contains("caption = \"Enter\""));
}

/// The mixed Craw + Rust template ("Craw: Rust Interop"): its form opens in the designer, never as
/// text with a "could not be started" dialog, however soon after the project opens it is asked for.
fn interop_project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-crawinterop-{tag}-{}", std::process::id()))
        .join("proj");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    craw_lang::Craw
        .create_from_template("craw_rust_interop", &d)
        .unwrap();
    d
}

fn wait_for_form(app: &mut App, ide: Handle<Ide>, form: &Path) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while cf::current_text().is_none() || cf::current_path().as_deref() != Some(form) {
        assert!(
            std::time::Instant::now() < end,
            "the form did not open in the designer within 60 s; status {:?}; error {:?}",
            app[ide].last_message,
            cf::current_error(),
        );
        app.pump(1);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        !cf::last_failure().is_some_and(|f| !f.is_empty()),
        "the designer reported a failure: {:?}",
        cf::last_failure()
    );
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn interop_project_form_opens_in_the_designer_from_open_project() {
    final_forge::register_languages();
    require_craw_lsp();
    let dir = interop_project("openproject");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    cf::clear_failure();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.open_project_dir(app, &dir))
            .unwrap()
    );
    wait_for_form(&mut app, ide, &dir.join("main.crawform"));
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn interop_project_form_opened_right_after_the_project() {
    final_forge::register_languages();
    require_craw_lsp();
    let dir = interop_project("rightafter");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    cf::clear_failure();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.set_project_root(app, Some(dir.clone()));
        assert!(ide.open_file(app, &dir.join("main.craw"), None));
        assert!(ide.open_file(app, &dir.join("src/rust/helpers.rs"), None));
        assert!(ide.open_file(app, &dir.join("main.crawform"), None));
    });
    wait_for_form(&mut app, ide, &dir.join("main.crawform"));
}

/// A project that is both: a Cargo package (rust-analyzer is the primary session) and a Craw project.
fn mixed_project(tag: &str) -> PathBuf {
    let d = interop_project(tag);
    std::fs::write(
        d.join("Cargo.toml"),
        "[package]\nname = \"mixed\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("src/lib.rs"), "pub fn one() -> u32 { 1 }\n").unwrap();
    d
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn mixed_project_form_opens_in_the_designer_from_open_project() {
    final_forge::register_languages();
    require_craw_lsp();
    let dir = mixed_project("mixedopen");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    cf::clear_failure();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.open_project_dir(app, &dir))
            .unwrap()
    );
    wait_for_form(&mut app, ide, &dir.join("main.crawform"));
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn mixed_project_form_opened_right_after_the_project() {
    final_forge::register_languages();
    require_craw_lsp();
    let dir = mixed_project("mixedafter");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    cf::clear_failure();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.set_project_root(app, Some(dir.clone()));
        assert!(ide.open_file(app, &dir.join("src/lib.rs"), None));
        assert!(ide.open_file(app, &dir.join("main.crawform"), None));
    });
    wait_for_form(&mut app, ide, &dir.join("main.crawform"));
}

/// A restored session: the project opens (its form is queued), then the tabs come back at once.
fn restored_tabs(dir: &Path) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    cf::clear_failure();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.restoring_session = true;
        assert!(ide.open_project_dir(app, dir));
        for f in ["src/rust/helpers.rs", "main.craw", "main.crawform"] {
            let p = dir.join(f);
            if p.is_file() {
                assert!(ide.open_file(app, &p, None), "{f}");
            }
        }
        ide.restoring_session = false;
    });
    wait_for_form(&mut app, ide, &dir.join("main.crawform"));
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn interop_project_restored_tabs_keep_the_designer() {
    final_forge::register_languages();
    require_craw_lsp();
    restored_tabs(&interop_project("restored"));
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn mixed_project_restored_tabs_keep_the_designer() {
    final_forge::register_languages();
    require_craw_lsp();
    restored_tabs(&mixed_project("mixedrestored"));
}

/// A craw session whose start was tried and left nothing running (a start that failed once, a server
/// that died, a session shut down by a project change right after the form was queued): the form
/// is not given up for the text tab with a dialog; the start is tried again and the designer opens.
fn dead_craw_session(dir: &Path) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    cf::clear_failure();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.set_project_root(app, Some(dir.to_path_buf()));
        for s in std::iter::once(&mut ide.lsp).chain(ide.lsp_parked.iter_mut()) {
            if s.lang == "craw" {
                s.shutdown();
                s.tried = true;
            }
        }
        assert!(ide.open_file(app, &dir.join("main.crawform"), None));
    });
    wait_for_form(&mut app, ide, &dir.join("main.crawform"));
    assert!(
        !app[ide].last_message.to_string().contains("opened as text"),
        "{:?}",
        app[ide].last_message
    );
}

/// Without craw (here: Tools > Options > Languages names a craw that does not exist), a Craw form
/// opens as text at once with the reason: Craw is not found, where it was looked for and how to
/// fix it.  The blank Form1 is not put up in the designer as if it were the form.
#[test]
fn a_craw_form_without_craw_says_craw_is_not_found_and_shows_no_stand_in_form() {
    final_forge::register_languages();
    let dir = project("nocraw");
    let form = dir.join("main.crawform");
    let missing = dir.join("no-such-folder").join("craw");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    cf::clear_failure();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.settings.set_tool_paths(
            "craw",
            final_forge::lang::ToolPaths {
                toolchain: missing.to_string_lossy().to_string(),
                server: String::new(),
            },
        );
        ide.set_project_root(app, Some(dir.clone()));
        assert!(ide.open_file(app, &form, None), "the form opens as text");
    });
    app.pump(2);
    let status = app[ide].last_message.to_string();
    assert!(
        status.contains("Craw is not installed or not found"),
        "the status says Craw is missing: {status:?}; failure {:?}",
        cf::last_failure()
    );
    let why = cf::last_failure().unwrap_or_default();
    for part in [
        "does not exist",
        "Tools > Options > Languages",
        "Check Environment",
    ] {
        assert!(why.contains(part), "the reason says {part:?}: {why:?}");
    }
    assert!(
        why.contains(&*missing.to_string_lossy()),
        "the reason names where craw was looked for: {why:?}"
    );
    assert!(
        app[ide].doc_index(&form).is_some(),
        "the form is open in a code tab"
    );
    assert!(
        !app.is_showing(app[ide].design_page.unwrap().id()),
        "no stand-in form in the designer"
    );
    assert!(
        !cf::CrawIde::craw_form_open(&app[ide]),
        "nothing is waiting for a server that is not there"
    );
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn craw_session_that_is_not_running_is_started_again_before_the_form_is_given_up() {
    final_forge::register_languages();
    require_craw_lsp();
    dead_craw_session(&interop_project("deadcraw"));
}

#[test]
#[ignore = "external: craw lsp (the Craw tools)"]
fn mixed_project_with_the_craw_session_not_running_keeps_the_designer() {
    final_forge::register_languages();
    require_craw_lsp();
    dead_craw_session(&mixed_project("mixeddead"));
}
