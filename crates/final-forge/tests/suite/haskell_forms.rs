//! Haskell applications with forms through the IDE's own code: the New Items templates, a form designed (a button, an
//! edit, a label, the button's click and the edit's key-down handled) as the designer saves it and keeps its unit
//! (handler stubs, rename, removal), and, where GHC, cabal and Rust are installed, the build (the CCL runtime first,
//! then `cabal build` over the `ccl-ffi` package) and the program run headless with its handler.
//!
//! The build tests are `#[ignore]`d (`external:`) and fail where a tool is missing; they take minutes the first time (CCL's library is built once;
//! `FINAL_FORGE_RUNTIME_DIR` keeps that runtime in a folder of the test run's choosing, `RS_HS_KEEP` keeps the project).

use crate::support_ide::scratch_in;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use ccl::reflect::Value;
use final_forge::designer::build::BuildEvent;
use final_forge::lang::haskell::Haskell;
use final_forge::lang::haskell_forms::{self, HaskellUnits};
use final_forge::lang::{FormUnits, Language};

/// One build of the shared runtime at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-hs", name, "project1")
}

fn finish(dir: &Path) {
    if std::env::var_os("RS_HS_KEEP").is_some() {
        eprintln!("kept {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// The designer's part: Form1 with Button1 (OnClick), Edit1 (OnKeyDown) and Label1, saved to `rfm`; the unit
/// brought up to date as Save All does.
fn design(dir: &Path, rfm: &Path) -> PathBuf {
    let units = &HaskellUnits;
    let mut app = ccl::App::headless();
    let root = app.create_form::<ccl::forms::Form>().id();
    {
        let f = app.get_mut::<ccl::forms::Form>(root).unwrap();
        f.form.ctl.base.set_name("Form1");
        f.form.set_caption("Greeter");
        f.form.ctl.set_bounds(200, 120, 360, 200);
    }
    let mut add = |class: &str, name: &str, props: &[(&str, Value)]| {
        let mut c = app.classes.construct(class).unwrap();
        c.base_mut().set_name(name);
        let id = app.insert_boxed(c, Some(root));
        app.set_parent(id, Some(root));
        for (p, v) in props {
            app.get_dyn_mut(id).unwrap().set_path(p, v.clone()).unwrap();
        }
    };
    let click = units.handler_name("Button1Click");
    let key = units.handler_name("Edit1KeyDown");
    add(
        "Edit",
        "Edit1",
        &[
            ("Left", Value::Int(16)),
            ("Top", Value::Int(16)),
            ("OnKeyDown", Value::Method(Some(key))),
        ],
    );
    add(
        "Button",
        "Button1",
        &[
            ("Left", Value::Int(248)),
            ("Top", Value::Int(12)),
            ("Caption", Value::Str("Greet".into())),
            ("OnClick", Value::Method(Some(click))),
        ],
    );
    add(
        "Label",
        "Label1",
        &[
            ("Left", Value::Int(16)),
            ("Top", Value::Int(64)),
            ("Caption", Value::Str("Type a name".into())),
        ],
    );
    std::fs::write(rfm, ccl::rfm::write(&app, root)).unwrap();
    let unit = units.unit_path(rfm);
    units.ensure_project_files(dir, rfm, "Form1").unwrap();
    units
        .sync_components(
            &unit,
            "Form1",
            &final_forge::designer::form_fields(&app, root),
        )
        .unwrap();
    let handlers = final_forge::designer::form_handlers(&app, root);
    assert_eq!(handlers.len(), 2, "{handlers:?}");
    assert!(
        handlers.iter().any(|h| h.2 == "KeyArgs"),
        "typed arguments: {handlers:?}"
    );
    units.sync_handlers(&unit, "Form1", &handlers).unwrap();
    unit
}

/// A designed application made from the template: the project, its form and its unit.
fn designed(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(name);
    let template = Haskell
        .templates()
        .iter()
        .find(|t| t.key == "haskell_application")
        .expect("a Haskell application template");
    assert!(template.form && template.runs);
    let rfm = Haskell.create_from_template(template.key, &dir).unwrap();
    assert_eq!(rfm, dir.join("src").join("unit1.rfm"));
    let unit = design(&dir, &rfm);
    (dir, rfm, unit)
}

#[test]
fn a_haskell_application_is_designed() {
    final_forge::register_languages();
    let (dir, rfm, unit) = designed("design");
    assert_eq!(unit, dir.join("src").join("Unit1.hs"));
    let cabal = std::fs::read_to_string(dir.join("project1.cabal")).unwrap();
    assert!(
        cabal.contains("ccl-ffi")
            && cabal.contains("-threaded")
            && cabal
                .contains("other-modules:\n        Unit1\n        Unit1Form\n        Unit1Wire\n"),
        "{cabal}"
    );
    let project = std::fs::read_to_string(dir.join("cabal.project")).unwrap();
    assert!(
        project.contains("CCL runtime")
            && project.contains("./*.cabal")
            && project.contains("haskell"),
        "{project}"
    );
    assert!(haskell_forms::is_ccl_project(&dir));
    let code = std::fs::read_to_string(&unit).unwrap();
    assert!(
        code.contains(
            "button1Click :: Form1 -> Button -> IO ()\nbutton1Click _form _sender =\n  return ()"
        ),
        "{code}"
    );
    assert!(
        code.contains("edit1KeyDown :: Form1 -> Edit -> KeyArgs -> IO ()")
            && code.contains("import Ccl.Args (KeyArgs)"),
        "{code}"
    );
    let module = std::fs::read_to_string(haskell_forms::form_module_path(&unit)).unwrap();
    for needle in [
        "edit1 :: Edit",
        "button1 :: Button",
        "label1 :: Label",
        "Ccl.Button.register app",
        "formText = \"object Form1: Form",
        "thisForm :: Form",
    ] {
        assert!(module.contains(needle), "{needle} in {module}");
    }
    let wire = std::fs::read_to_string(haskell_forms::wire_module_path(&unit)).unwrap();
    assert!(
        wire.contains("registerMethod app \"button1Click\"")
            && wire.contains("runHandler f U.button1Click ev")
            && wire.contains("\"edit1KeyDown\""),
        "{wire}"
    );
    let main = std::fs::read_to_string(dir.join("src").join("Main.hs")).unwrap();
    assert_eq!(HaskellUnits.project_units(&main), ["unit1"]);
    assert!(
        main.contains("import qualified Unit1Wire as Unit1")
            && main.contains("Unit1.registerClasses app")
            && main.contains("_ <- Unit1.create app"),
        "{main}"
    );
    // The handlers are found again from the code.
    let mut hs: Vec<_> = HaskellUnits
        .handlers(&code)
        .into_iter()
        .map(|h| (h.method, h.sender, h.args))
        .collect();
    hs.sort();
    let want = [
        ("button1Click", "Button", "()"),
        ("edit1KeyDown", "Edit", "KeyArgs"),
        ("form1Create", "Form", "()"),
    ]
    .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
    assert_eq!(hs, want);
    assert_eq!(HaskellUnits.generated_files(&unit).len(), 2);
    assert_eq!(
        final_forge::lang::form_units_for(&rfm).unit_path(&rfm),
        unit,
        "the designer finds the Haskell units"
    );

    // Double-clicking an event of a component added later: a stub, with the import its types need.
    let line = HaskellUnits
        .add_handler(&unit, "Form1", "Edit1Change", "OnChange", "()", "Edit")
        .unwrap();
    let code = std::fs::read_to_string(&unit).unwrap();
    assert_eq!(
        code.lines().nth(line - 1).map(str::trim),
        Some("return ()"),
        "{line}\n{code}"
    );
    assert!(
        code.contains("edit1Change :: Form1 -> Edit -> IO ()"),
        "{code}"
    );
    assert!(!HaskellUnits.handler_has_code(&unit, "Edit1Change"));
    // Renaming the method renames the function (and the wiring follows).
    assert!(
        HaskellUnits
            .rename_handler(&unit, "Edit1Change", "NameChanged")
            .unwrap()
    );
    let code = std::fs::read_to_string(&unit).unwrap();
    assert!(
        code.contains("nameChanged :: Form1 -> Edit -> IO ()") && !code.contains("edit1Change"),
        "{code}"
    );
    // Code in a body keeps the handler; an empty one can be removed.
    std::fs::write(
        &unit,
        code.replace(
            "nameChanged _form _sender =\n  return ()",
            "nameChanged _form _sender =\n  putStrLn \"changed\"",
        ),
    )
    .unwrap();
    assert!(
        HaskellUnits.handler_has_code(&unit, "NameChanged")
            && !HaskellUnits.remove_handler(&unit, "NameChanged").unwrap()
    );
    assert!(HaskellUnits.remove_handler(&unit, "Button1Click").unwrap());
    {
        let t = std::fs::read_to_string(&unit).unwrap();
        assert!(!t.contains("Handles @OnClick@"), "{t}");
    }
    // A second form is listed in the project.
    let rfm2 = dir.join("src").join("unit2.rfm");
    std::fs::write(&rfm2, "object Form2: Form\n  Caption = 'Two'\nend\n").unwrap();
    HaskellUnits
        .sync_components(&HaskellUnits.unit_path(&rfm2), "Form2", &[])
        .unwrap();
    assert!(
        HaskellUnits
            .add_project_unit(&dir, &rfm2, "Form2", false)
            .unwrap()
    );
    let main = std::fs::read_to_string(dir.join("src").join("Main.hs")).unwrap();
    assert_eq!(
        HaskellUnits.project_units(&main),
        ["unit1", "unit2"],
        "{main}"
    );
    assert!(
        std::fs::read_to_string(dir.join("project1.cabal"))
            .unwrap()
            .contains("        Unit2Wire\n")
    );
    finish(&dir);
}

#[test]
fn the_button_demo_template_has_its_handler() {
    final_forge::register_languages();
    let dir = scratch("demo");
    let rfm = Haskell
        .create_from_template("haskell_button_demo", &dir)
        .unwrap();
    let unit = HaskellUnits.unit_path(&rfm);
    let code = std::fs::read_to_string(&unit).unwrap();
    for needle in [
        "button1Click :: Form1 -> Button -> IO ()",
        "atomicModifyIORef' clicks",
        "Label.setCaption (label1 form)",
        "{-# NOINLINE clicks #-}",
    ] {
        assert!(code.contains(needle), "{needle} in\n{code}");
    }
    assert_eq!(
        std::fs::read_to_string(&rfm).unwrap(),
        final_forge::lang::common::button_demo_rfm(true).replacen(
            "  Caption = 'Form1'\n",
            "  Caption = 'Form1'\n  OnCreate = Form1Create\n",
            1
        )
    );
    assert!(
        code.contains("form1Create form _sender = do")
            && code.contains("Label.setCaption (label1 form) \"Set by OnCreate\""),
        "{code}"
    );
    assert!(
        std::fs::read_to_string(&rfm)
            .unwrap()
            .contains("  OnCreate = Form1Create\n")
    );
    // The module header is the first code: the counter and the imports come after it (GHC: "parse error on input module").
    let first_code = code
        .lines()
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with("--"));
    assert_eq!(first_code, Some("module Unit1 where"), "{code}");
    assert!(
        code.find("module Unit1 where").unwrap() < code.find("clicks ::").unwrap(),
        "{code}"
    );
    assert!(HaskellUnits.lowercase_names());
    assert!(
        std::fs::read_to_string(&rfm)
            .unwrap()
            .contains("object button1: Button")
    );
    finish(&dir);
}

#[test]
fn the_form_samples_are_complete_projects() {
    final_forge::register_languages();
    for key in ["haskell_sample_form_counter", "haskell_sample_form_todo"] {
        let dir = scratch(key);
        Haskell.create_from_template(key, &dir).unwrap();
        assert!(haskell_forms::is_ccl_project(&dir), "{key}");
        let unit = dir.join("src").join("Unit1.hs");
        assert!(
            haskell_forms::form_module_path(&unit).is_file()
                && haskell_forms::wire_module_path(&unit).is_file(),
            "{key}"
        );
        let wire = std::fs::read_to_string(haskell_forms::wire_module_path(&unit)).unwrap();
        // Every method the form names is wired to a function of Unit1.
        let rfm = std::fs::read_to_string(dir.join("src").join("unit1.rfm")).unwrap();
        let info = final_forge::lang::forms::parse_rfm(&rfm);
        assert!(!info.methods.is_empty());
        for m in &info.methods {
            assert!(
                wire.contains(&format!("registerMethod app \"{}\"", m.name)),
                "{key}: {} is not wired:\n{wire}",
                m.name
            );
        }
        assert!(
            std::fs::read_to_string(dir.join(format!(
                "{}.cabal",
                key.trim_start_matches("haskell_sample_").replace('_', "-")
            )))
            .unwrap()
            .contains("Unit1Wire"),
            "{key}"
        );
        finish(&dir);
    }
}

/// Builds the project in `dir` as F9 does: the events, and the program when it built.
fn build(dir: &Path, ghc: &Path) -> (Vec<BuildEvent>, Option<PathBuf>) {
    // These tests build and run the native program: a Debug run of a form program uses the GHCi session by default
    // (Auto run mode), whose launcher is not an executable to start by hand.
    let mut settings = final_forge::lang::haskell::settings();
    settings.run_mode = forge_lang_haskell::lang::haskell_modes::RunMode::Native;
    final_forge::lang::haskell::set_settings(settings);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let _job = Haskell
        .build(
            dir,
            "debug",
            ghc,
            Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
        )
        .expect("a build");
    let mut events = Vec::new();
    loop {
        let e = rx
            .recv_timeout(Duration::from_secs(2400))
            .expect("the build ends");
        if let BuildEvent::Finished {
            success,
            executable,
            ..
        } = &e
        {
            let exe = executable.clone().filter(|_| *success);
            events.push(e);
            return (events, exe);
        }
        events.push(e);
    }
}

fn show(events: &[BuildEvent]) -> String {
    events
        .iter()
        .map(|e| match e {
            BuildEvent::Status(s) => s.clone(),
            BuildEvent::Message(m) => format!("MESSAGE {m}"),
            BuildEvent::Finished { success, .. } => format!("FINISHED {success}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[ignore = "external: ghc, cabal and cargo"]
fn a_haskell_application_is_built_and_run() {
    final_forge::register_languages();
    let Some(ghc) = final_forge::lang::haskell::find_ghc("") else {
        panic!("ghc is not installed");
    };
    assert!(
        final_forge::lang::haskell::find_tool("cabal", "").is_some(),
        "cabal is not installed"
    );
    assert!(
        final_forge::designer::toolchain::cargo().is_some(),
        "cargo is not installed (the CCL runtime is built with it)"
    );
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, _rfm, unit) = designed("run");
    // The code you write in the handlers.
    let text = std::fs::read_to_string(&unit).unwrap();
    let text = text.replacen("button1Click _form _sender =\n  return ()", "button1Click form _sender = do\n  name <- Edit.text (edit1 form)\n  Label.setCaption (label1 form) (\"Hello, \" ++ name)\n  putStrLn \"clicked\"", 1);
    let text = text.replacen("edit1KeyDown _form _sender _args =\n  return ()", "edit1KeyDown form _sender args = do\n  k <- keyKey args\n  if k == 13 then Button.click (button1 form) else pure ()", 1);
    let text = text.replacen("import Unit1Form\n", "import Unit1Form\nimport qualified Ccl.Button as Button\nimport qualified Ccl.Edit as Edit\nimport qualified Ccl.Label as Label\nimport Ccl.Args (keyKey)\n", 1);
    assert!(
        text.contains("putStrLn \"clicked\"") && text.contains("keyKey args"),
        "{text}"
    );
    std::fs::write(&unit, &text).unwrap();
    // A selftest in place of the message loop.
    let main = dir.join("src").join("Main.hs");
    let m = std::fs::read_to_string(&main).unwrap().replace("import Ccl (run, withApp)", "import Ccl (run, withApp)\nimport qualified Ccl.Button as Button\nimport qualified Ccl.Edit as Edit\nimport qualified Ccl.Label as Label\nimport System.Environment (lookupEnv)\nimport Unit1Form").replace("  _ <- Unit1.create app\n", "  form1 <- Unit1.create app\n").replace(
        "  run app",
        "  selftest <- lookupEnv \"CCL_SELFTEST\"\n  case selftest of\n    Just _ -> do\n      Edit.setText (edit1 form1) \"Haskell\"\n      Button.click (button1 form1)\n      caption <- Label.caption (label1 form1)\n      putStrLn (\"selftest: \" ++ caption)\n    Nothing -> run app",
    );
    std::fs::write(&main, m).unwrap();

    let (events, exe) = build(&dir, &ghc);
    let log = show(&events);
    let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
    let out = std::process::Command::new(&exe)
        .current_dir(&dir)
        .env("CCL_SELFTEST", "1")
        .env("CCL_WIDGETSET", "text")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(
        text.contains("clicked") && text.contains("selftest: Hello, Haskell"),
        "{text}"
    );
    finish(&dir);
}

#[test]
fn the_empty_application_sets_its_caption_in_on_create() {
    final_forge::register_languages();
    let dir = scratch("empty_oncreate");
    let rfm = Haskell
        .create_from_template("haskell_application", &dir)
        .unwrap();
    let code = std::fs::read_to_string(HaskellUnits.unit_path(&rfm)).unwrap();
    assert!(
        code.contains("Form.setCaption (thisForm form) \"Form1 - set by OnCreate\""),
        "{code}"
    );
    assert_eq!(
        code.lines()
            .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with("--")),
        Some("module Unit1 where"),
        "{code}"
    );
    assert!(
        std::fs::read_to_string(&rfm)
            .unwrap()
            .contains("OnCreate = Form1Create")
    );
    finish(&dir);
}

fn have_toolchain() -> Option<PathBuf> {
    let ghc = final_forge::lang::haskell::find_ghc("")?;
    final_forge::lang::haskell::find_tool("cabal", "")?;
    final_forge::designer::toolchain::cargo()?;
    Some(ghc)
}

/// Runs `exe` headless with a time limit; (success, output). Programs with a window are not run.
fn run_console(exe: &Path, dir: &Path) -> (bool, String) {
    let mut child = std::process::Command::new(exe)
        .current_dir(dir)
        .env("CCL_WIDGETSET", "text")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    loop {
        if let Some(st) = child.try_wait().unwrap() {
            let out = child.wait_with_output().unwrap();
            return (
                st.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                ),
            );
        }
        if start.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            return (false, "timed out".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Every Haskell template and sample is made by the IDE's code, built as F9 builds it and, when it is a console
/// program, run. Forms are only built (no window). Slow: run with `--run-ignored`; `RS_HS_ONLY=text` narrows the keys.
#[test]
#[ignore = "external: ghc, cabal and cargo"]
fn every_haskell_template_builds() {
    final_forge::register_languages();
    let Some(ghc) = have_toolchain() else {
        panic!("no ghc, cabal or cargo");
    };
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let only = std::env::var("RS_HS_ONLY").unwrap_or_default();
    let mut failures = Vec::new();
    for t in Haskell.templates().iter().filter(|t| t.key.contains(&only)) {
        let root = std::env::temp_dir().join(format!("rs-hs-all-{}", std::process::id()));
        let dir = root.join(
            t.key
                .trim_start_matches("haskell_sample_")
                .replace('_', "-"),
        );
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Haskell.create_from_template(t.key, &dir).unwrap();
        let (events, exe) = build(&dir, &ghc);
        let success = events
            .iter()
            .any(|e| matches!(e, BuildEvent::Finished { success: true, .. }));
        eprintln!("{}: {}", t.key, if success { "built" } else { "FAILED" });
        match exe {
            None if success => {}
            None => {
                let tail = show(&events)
                    .lines()
                    .rev()
                    .take(40)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n");
                eprintln!("{}: build failed:\n{tail}", t.key);
                failures.push(format!("{}: build failed:\n{tail}", t.key));
            }
            Some(exe) if t.runs && !t.form && !haskell_forms::is_ccl_project(&dir) => {
                let (ok, text) = run_console(&exe, &dir);
                eprintln!("{}: ran {}", t.key, if ok { "ok" } else { "FAILED" });
                if !ok {
                    failures.push(format!("{}: run failed:\n{text}", t.key));
                }
            }
            Some(_) => {}
        }
        if std::env::var_os("RS_HS_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The designer path on a fresh form project: handlers added one after another and one renamed, building each time.
#[test]
#[ignore = "external: ghc, cabal and cargo"]
fn handlers_added_and_renamed_still_build() {
    final_forge::register_languages();
    let Some(ghc) = have_toolchain() else {
        panic!("no ghc, cabal or cargo");
    };
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, rfm, unit) = designed("handlers");
    let check = |what: &str| {
        let code = std::fs::read_to_string(&unit).unwrap();
        assert_eq!(
            code.lines()
                .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with("--")),
            Some("module Unit1 where"),
            "{what}\n{code}"
        );
        let (events, exe) = build(&dir, &ghc);
        assert!(
            exe.is_some(),
            "{what}: the build failed:\n{}\n{code}",
            show(&events)
        );
    };
    check("designed");
    let bind = |from: &str, to: &str| {
        let t = std::fs::read_to_string(&rfm).unwrap();
        std::fs::write(&rfm, t.replace(from, to)).unwrap();
    };
    bind(
        "object Edit1: Edit\n",
        "object Edit1: Edit\n    OnChange = Edit1Change\n",
    );
    HaskellUnits
        .add_handler(&unit, "Form1", "Edit1Change", "OnChange", "()", "Edit")
        .unwrap();
    HaskellUnits.sync_components(&unit, "Form1", &[]).unwrap();
    check("first handler");
    bind(
        "object Label1: Label\n",
        "object Label1: Label\n    OnClick = Label1Click\n",
    );
    HaskellUnits
        .add_handler(&unit, "Form1", "Label1Click", "OnClick", "()", "Label")
        .unwrap();
    HaskellUnits.sync_components(&unit, "Form1", &[]).unwrap();
    check("second handler");
    assert!(
        HaskellUnits
            .rename_handler(&unit, "Edit1Change", "NameChanged")
            .unwrap()
    );
    bind("Edit1Change", "NameChanged");
    HaskellUnits.sync_components(&unit, "Form1", &[]).unwrap();
    check("renamed");
    finish(&dir);
}
