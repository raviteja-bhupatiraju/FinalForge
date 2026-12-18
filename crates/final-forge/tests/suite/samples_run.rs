//! Makes every project template and sample, builds each with its language's own `build` (what F9 starts in the IDE), and writes
//! the outcome beside it: `<dir>/.sample-result` (`OK <program>` or `FAIL <reason>`), `<dir>/.sample-log` (the build output).
//! A script then runs the programs on a virtual display (`tools/run-samples.sh`).
//!
//! `CCL_SAMPLES_DIR=<folder> CCL_SAMPLES_ONLY=<text> CCL_SAMPLES_LANGS=go,nim cargo test -p final-forge --test suite builds_every_sample -- --ignored --nocapture`
//! (`CCL_SAMPLES_LIST=1` only lists the keys; `CCL_SAMPLES_ONLY` keeps the keys that contain the text, `CCL_SAMPLES_LANGS` the languages named, default all, `CCL_SAMPLES_SKIP`
//! drops the keys that contain it; `CCL_SAMPLES_PROFILE` is the build profile, default `release`).

use final_forge::designer::build::BuildEvent;
use final_forge::designer::wizards::Wizard;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

fn make(w: Wizard, dir: &Path) -> std::io::Result<PathBuf> {
    match w {
        Wizard::Application => final_forge::designer::wizards::application(dir),
        Wizard::ButtonDemo => final_forge::designer::wizards::button_demo(dir),
        Wizard::MdiApplication => final_forge::designer::wizards::mdi_application(dir),
        Wizard::DynamicPackage => final_forge::designer::wizards::dynamic_package(dir),
        Wizard::TodoSample => final_forge::designer::wizards::todo_sample(dir),
        Wizard::Pro(t) if t.makes_project() => {
            final_forge::designer::templates_pro::create_project(t, dir)
        }
        Wizard::PolyglotSample => final_forge::designer::wizards::polyglot_sample(dir),
        Wizard::Tour(t) => final_forge::lang::tours::create(t.lang, dir),
        Wizard::PythonLabSample => final_forge::designer::wizards::python_lab_sample(dir),
        Wizard::GallerySample => final_forge::designer::gallery::gallery_sample(dir),
        Wizard::Template(t) => final_forge::designer::templates::create(t, dir),
        Wizard::App(a) => final_forge::designer::apps::create(a, dir),
        Wizard::Lang(t) => final_forge::lang::by_id(t.lang)
            .unwrap()
            .create_from_template(t.key, dir),
        _ => Err(std::io::Error::other("not a project wizard")),
    }
}

#[test]
#[ignore = "external: builds every sample with the real toolchains"]
fn builds_every_sample() {
    final_forge::register_languages();
    // `CCL_OCAML_MODE=bytecode|interpreted` builds OCaml programs in that run mode (Native is the default).
    if let Ok(m) = std::env::var("CCL_OCAML_MODE") {
        let mut s = final_forge::lang::ocaml::settings();
        s.run_mode = final_forge::lang::ocaml_modes::RunMode::parse(&m);
        final_forge::lang::ocaml::set_settings(s);
    }
    let base = PathBuf::from(std::env::var_os("CCL_SAMPLES_DIR").expect("CCL_SAMPLES_DIR"));
    let only = std::env::var("CCL_SAMPLES_ONLY").unwrap_or_default();
    let skip = std::env::var("CCL_SAMPLES_SKIP").unwrap_or_default();
    let langs: Vec<String> = std::env::var("CCL_SAMPLES_LANGS")
        .map(|v| v.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let profile = std::env::var("CCL_SAMPLES_PROFILE").unwrap_or_else(|_| "release".into());
    // `CCL_SAMPLES_SHARD=i/n` takes every n-th sample (offset i), to build them in n processes at once.
    let (shard, shards) = std::env::var("CCL_SAMPLES_SHARD")
        .ok()
        .and_then(|v| {
            v.split_once('/').map(|(i, n)| {
                (
                    i.parse::<usize>().unwrap_or(0),
                    n.parse::<usize>().unwrap_or(1).max(1),
                )
            })
        })
        .unwrap_or((0, 1));
    let mut seen = 0usize;
    let mut summary = Vec::new();
    for w in Wizard::all() {
        let Some(key) = w.key() else { continue };
        if !w.makes_project() || !key.contains(&only) || (!skip.is_empty() && key.contains(&skip)) {
            continue;
        }
        let wlangs = final_forge::designer::wizard_cats::languages_of(w).ids;
        if !langs.is_empty() && !wlangs.iter().any(|l| langs.iter().any(|x| x == l)) {
            continue;
        }
        seen += 1;
        if (seen - 1) % shards != shard {
            continue;
        }
        if std::env::var_os("CCL_SAMPLES_LIST").is_some() {
            println!("KEY {key} [{}]", wlangs.join(","));
            continue;
        }
        let dir = base.join(key);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let result = |text: String| {
            let _ = std::fs::write(dir.join(".sample-result"), &text);
            text
        };
        if let Err(e) = make(w, &dir) {
            summary.push(format!("{key}: {}", result(format!("FAIL make: {e}"))));
            continue;
        }
        let Some(lang) = final_forge::lang::of_project(&dir) else {
            summary.push(format!(
                "{key}: {}",
                result("FAIL no language owns the project".into())
            ));
            continue;
        };
        let Some(program) = lang.toolchain().and_then(|t| t.locate("")) else {
            summary.push(format!(
                "{key}: {}",
                result(format!("UNTESTED no {} toolchain", lang.id()))
            ));
            continue;
        };
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let cb: final_forge::lang::BuildCallback = Box::new(move |ev| {
            let _ = tx.lock().unwrap().send(ev);
        });
        let Some(_job) = lang.build(&dir, &profile, &program, cb) else {
            summary.push(format!(
                "{key}: {}",
                result("UNTESTED the language does not build projects".into())
            ));
            continue;
        };
        let mut log = String::new();
        let outcome = loop {
            match rx.recv_timeout(Duration::from_secs(3600)) {
                Ok(BuildEvent::Status(s)) => log.push_str(&format!("{s}\n")),
                Ok(BuildEvent::Message(m)) => log.push_str(&format!("{m:?}\n")),
                Ok(BuildEvent::Finished {
                    success,
                    executable,
                    ..
                }) => {
                    break if success {
                        format!(
                            "OK {}",
                            executable
                                .map(|p| p.display().to_string())
                                .unwrap_or_default()
                        )
                    } else {
                        "FAIL build".to_string()
                    };
                }
                Err(_) => break "FAIL build timed out".to_string(),
            }
        };
        let _ = std::fs::write(dir.join(".sample-log"), &log);
        let line = result(outcome);
        println!("SAMPLE {key}: {line}");
        summary.push(format!("{key}: {line}"));
    }
    println!("SUMMARY\n{}", summary.join("\n"));
}

/// A fresh Rust project (no `Cargo.lock`) built for the Skia run target (what F9 does with that target selected) must resolve and
/// compile: without the build's `prettyplease` patch, bindgen 0.73 meets prettyplease 0.3 (syn 3) and fails.
/// `cargo test -p final-forge --test suite fresh_rust_project_builds_with_the_skia_run_target -- --ignored`
#[test]
#[ignore = "external: builds Skia with cargo (minutes, needs the network)"]
fn fresh_rust_project_builds_with_the_skia_run_target() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("ff-fresh-skia-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    final_forge::designer::wizards::button_demo(&dir).unwrap();
    assert!(
        !dir.join("Cargo.lock").exists(),
        "the template must not carry a lock"
    );
    unsafe {
        std::env::set_var("FINAL_FORGE_CCL_FEATURES", "skia");
        // The Skia build script runs the IDE's curl shim, which is made from the program, not from this test binary.
        std::env::set_var("FINAL_FORGE_CURL_EXE", env!("CARGO_BIN_EXE_final-forge"));
    }
    let lang = final_forge::lang::of_project(&dir).unwrap();
    let program = lang.toolchain().and_then(|t| t.locate("")).expect("cargo");
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let _job = lang
        .build(
            &dir,
            "release",
            &program,
            Box::new(move |ev| {
                let _ = tx.lock().unwrap().send(ev);
            }),
        )
        .unwrap();
    let mut log = String::new();
    loop {
        match rx
            .recv_timeout(Duration::from_secs(3600))
            .expect("the build never finished")
        {
            BuildEvent::Status(s) => log.push_str(&format!("{s}\n")),
            BuildEvent::Message(m) => log.push_str(&format!("{m:?}\n")),
            BuildEvent::Finished { success, .. } => {
                assert!(success, "{log}");
                break;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the IDE does about OCaml on this machine: what it detects (dune, opam, the switch's tools), what Tools > Set Up Languages
/// offers when nothing or only part is there, and the real install of what is missing (non-root: opam and the switch live in the
/// home folder).  `CCL_OCAML_SETUP_RUN=1` runs the steps; without it the plan is only printed.
/// `CCL_OCAML_SETUP_RUN=1 cargo test -p final-forge --test suite ocaml_setup_on_this_machine -- --ignored --nocapture`
#[test]
#[ignore = "external: may run opam and build OCaml packages"]
fn ocaml_setup_on_this_machine() {
    use final_forge::lang::install as ins;
    final_forge::register_languages();
    let paths = |_: &str| final_forge::lang::ToolPaths::default();
    let lang = final_forge::lang::by_id("ocaml").unwrap();
    let tc = lang.toolchain().unwrap();
    println!("DETECT dune (the build tool): {:?}", tc.locate(""));
    for tool in ["opam", "ocamlfind", "ocamllsp", "ocamlformat", "utop"] {
        println!("DETECT {tool}: {:?}", ins::resolve_program(tool));
    }
    println!("HINT shown when dune is missing: {}", tc.install_hint());
    let keys = ["opam", "ocaml", "ocaml-lsp", "ocaml-tools"];
    for k in keys {
        println!("FOUND {k}: {}", ins::found(k, &paths));
    }
    let has = |p: &str| ins::resolve_program(p).is_some() || matches!(p, "sh" | "curl");
    let all: Vec<_> = keys.iter().filter_map(|k| ins::recipe(k)).collect();
    let none = ins::plan(&all, &|_| false, ins::Platform::current(), &has);
    println!(
        "PLAN when nothing is installed ({}):\n{}",
        none.names(),
        ins::confirmation(&none)
    );
    let opam_only = ins::plan(&all, &|k| k == "opam", ins::Platform::current(), &has);
    println!(
        "PLAN when only opam is there ({}):\n{}",
        opam_only.names(),
        ins::confirmation(&opam_only)
    );
    let wanted: Vec<_> = ["opam", "ocaml", "ocaml-lsp"]
        .iter()
        .filter_map(|k| ins::recipe(k))
        .collect();
    let real = ins::plan(
        &wanted,
        &|k| ins::found(k, &paths),
        ins::Platform::current(),
        &has,
    );
    println!(
        "PLAN for this machine ({}):\n{}",
        if real.recipes.is_empty() {
            "nothing to install".to_string()
        } else {
            real.names()
        },
        ins::confirmation(&real)
    );
    if std::env::var_os("CCL_OCAML_SETUP_RUN").is_some() && !real.recipes.is_empty() {
        let r =
            ins::run_steps_detailed(&real.steps(), &ins::SystemRunner, &|l| println!("  | {l}"));
        println!("RESULT: {:?}", r.map_err(|f| f.error));
        for k in keys {
            println!("FOUND after {k}: {}", ins::found(k, &paths));
        }
    }
}
