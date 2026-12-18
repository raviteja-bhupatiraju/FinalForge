//! Every OCaml template and sample through the IDE's own code: made from New Items, built as F9 builds (the CCL runtime
//! first for the form projects, then `dune build`), the console programs run, `dune test` run, the form programs run
//! with a self-test (no window: `CCL_SELFTEST`, text widget set), and the designer path (a handler added to a form's unit,
//! then rebuilt).  Where dune is missing (or cargo, for the form projects) the tests are ignored (external) and need them.
//! `RS_ML_KEEP` keeps the projects; `RS_ML_ONLY` (a template key) restricts the build tests to one.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use final_forge::designer::build::BuildEvent;
use final_forge::lang::ocaml as ocamllang;
use final_forge::lang::ocaml::Ocaml;
use final_forge::lang::{FormUnits, Language};

/// One build of the shared runtime at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-mlf-{name}-{}", std::process::id()))
        .join("project1");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn finish(dir: &Path) {
    if std::env::var_os("RS_ML_KEEP").is_some() {
        eprintln!("kept {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

fn build(dir: &Path, dune: &Path) -> (String, Option<PathBuf>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let _job = Ocaml
        .build(
            dir,
            "debug",
            dune,
            Box::new(move |e| tx.lock().unwrap().send(e).unwrap()),
        )
        .expect("a build");
    let mut log = Vec::new();
    loop {
        let e = rx
            .recv_timeout(Duration::from_secs(2400))
            .expect("the build ends");
        match e {
            BuildEvent::Status(s) => log.push(s),
            BuildEvent::Message(m) => log.push(format!("MESSAGE {m}")),
            BuildEvent::Finished {
                success,
                executable,
                ..
            } => {
                log.push(format!("FINISHED {success}"));
                return (log.join("\n"), executable.filter(|_| success));
            }
        }
    }
}

fn run(exe: &Path, dir: &Path) -> (bool, String) {
    let out = std::process::Command::new(exe)
        .current_dir(dir)
        .envs(ocamllang::tool_env(dir))
        .env("CCL_SELFTEST", "1")
        .env("CCL_WIDGETSET", "text")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// A form program shows its window in `Ccl.App.run`; under test the program only creates its forms.
fn selftest_main(dir: &Path) {
    let main = dir.join("bin").join("main.ml");
    let text = std::fs::read_to_string(&main).unwrap();
    assert!(text.contains("Ccl.App.run app"), "{text}");
    std::fs::write(&main, text.replacen("Ccl.App.run app", "if Sys.getenv_opt \"CCL_SELFTEST\" <> None then print_endline \"selftest: ok\" else Ccl.App.run app", 1)).unwrap();
}

#[test]
fn every_template_is_offered_and_made() {
    final_forge::register_languages();
    let templates = Ocaml.templates();
    assert!(templates.len() >= 6 + 15, "{}", templates.len());
    for t in templates {
        let dir = scratch(&format!("make-{}", t.key));
        let made = Ocaml
            .create_from_template(t.key, &dir)
            .unwrap_or_else(|e| panic!("{}: {e}", t.key));
        assert!(made.exists(), "{}: {}", t.key, made.display());
        assert!(dir.join("dune-project").is_file(), "{}", t.key);
        finish(&dir);
    }
}

#[test]
#[ignore = "external: dune+cargo"]
fn the_templates_and_samples_build_run_and_test() {
    final_forge::register_languages();
    // The Skia template's runtime build runs `curl`, which is the IDE's executable (this test binary cannot act as curl).
    unsafe {
        std::env::set_var(
            forge_core::httpcompat::CURL_EXE_VAR,
            env!("CARGO_BIN_EXE_final-forge"),
        )
    };
    let probe = std::env::temp_dir();
    let dune = ocamllang::find_tool("dune", &probe, "").expect("dune is installed");
    assert!(
        final_forge::designer::toolchain::cargo().is_some(),
        "cargo is installed (the CCL runtime)"
    );
    let only = std::env::var("RS_ML_ONLY").ok();
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut failures = Vec::new();
    for t in Ocaml.templates() {
        if only.as_deref().is_some_and(|k| k != t.key) {
            continue;
        }
        let dir = scratch(&format!("all-{}", t.key));
        Ocaml.create_from_template(t.key, &dir).unwrap();
        let forms = final_forge::lang::ocaml_forms::uses_ccl(&dir);
        if forms {
            selftest_main(&dir);
        }
        let (log, exe) = build(&dir, &dune);
        // The web view is part of CCL's C library only where the platform has a web engine (Windows: WebView2); the
        // control gallery shows one, so elsewhere its bindings lack the class.
        if exe.is_none() && !cfg!(windows) && log.contains("Ccl.WebView") {
            eprintln!("{}: this CCL runtime has no web view: skipped", t.key);
            finish(&dir);
            continue;
        }
        let mut problems = Vec::new();
        match exe {
            None if t.runs => problems.push(format!("build failed:\n{log}")),
            None => {
                if log.contains("FINISHED false") {
                    problems.push(format!("build failed:\n{log}"));
                }
            }
            Some(exe) if t.runs => {
                let (ok, text) = run(&exe, &dir);
                if !ok {
                    problems.push(format!("run failed: {text}"));
                } else if forms && !text.contains("selftest: ok") {
                    problems.push(format!("no self-test line: {text}"));
                }
            }
            Some(_) => {}
        }
        // dune's tests, for every project that has some.
        let has_tests = dir.join("test").is_dir() || dir.join("tests").is_dir();
        if has_tests && problems.is_empty() {
            let out = std::process::Command::new(&dune)
                .arg("test")
                .current_dir(&dir)
                .envs(ocamllang::tool_env(&dir))
                .output()
                .unwrap();
            if !out.status.success() {
                problems.push(format!(
                    "dune test failed: {}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        }
        if !problems.is_empty() {
            failures.push(format!("{}: {}", t.key, problems.join("\n")));
        }
        finish(&dir);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
#[ignore = "external: dune+cargo"]
fn a_handler_added_in_the_designer_builds() {
    final_forge::register_languages();
    let probe = std::env::temp_dir();
    let dune = ocamllang::find_tool("dune", &probe, "").expect("dune is installed");
    assert!(
        final_forge::designer::toolchain::cargo().is_some(),
        "cargo is installed (the CCL runtime)"
    );
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("handler");
    let rfm = Ocaml
        .create_from_template("ocaml_button_demo", &dir)
        .unwrap();
    selftest_main(&dir);
    let unit = final_forge::lang::ocaml_forms::OcamlUnits.unit_path(&rfm);
    // What the designer does when an event is double-clicked in the Object Inspector.
    final_forge::lang::ocaml_forms::OcamlUnits
        .add_handler(&unit, "Form1", "Form1Resize", "OnResize", "()", "Form")
        .unwrap();
    let text = std::fs::read_to_string(&rfm).unwrap().replacen(
        "  Caption = 'Form1'\n",
        "  Caption = 'Form1'\n  OnResize = Form1Resize\n",
        1,
    );
    std::fs::write(&rfm, text).unwrap();
    let code = std::fs::read_to_string(&unit).unwrap();
    assert!(code.contains("form1_resize"), "{code}");
    let (log, exe) = build(&dir, &dune);
    let exe = exe.unwrap_or_else(|| panic!("the build failed:\n{log}"));
    let (ok, out) = run(&exe, &dir);
    assert!(ok && out.contains("selftest: ok"), "{out}");
    finish(&dir);
}
