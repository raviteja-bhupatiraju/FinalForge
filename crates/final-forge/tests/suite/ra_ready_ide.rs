//! Evidence for the status panel's "ready": the whole IDE on the mixed Craw + Rust project, the panel
//! text over time next to the editor's real semantic tokens and inlay hints.
//! `cargo test -p final-forge --test ra_ready_ide -- --ignored --nocapture`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::lang::Language;
use final_forge::lang::craw as craw_lang;

fn mixed(tag: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-raready-{tag}-{}", std::process::id()))
        .join("proj");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    craw_lang::Craw
        .create_from_template("craw_rust_interop", &d)
        .unwrap();
    d
}

fn panels(app: &App, ide: Handle<Ide>) -> String {
    let Some(s) = app[ide].status else {
        return String::new();
    };
    app[s]
        .panels()
        .iter()
        .map(|p| p.text.as_str())
        .filter(|t| t.contains("rust-analyzer") || t.contains("Craw"))
        .collect::<Vec<_>>()
        .join(" | ")
}

#[test]
#[ignore = "external: rust-analyzer"]
fn panel_ready_against_real_editor_features() {
    final_forge::register_languages();
    assert!(
        final_forge::lsp::rust_analyzer_path().is_some(),
        "rust-analyzer is installed"
    );
    let dir = mixed("ide");
    let lib = dir.join("src/rust/helpers.rs");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let t0 = Instant::now();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.open_file(app, &dir.join("main.craw"), None);
        i.open_file(app, &lib, None);
    });
    let e = app[ide].editor_of(&lib).expect("helpers.rs open");
    let (mut last, mut ready_at, mut hints_at, mut tokens_at) = (String::new(), None, None, None);
    let mut quiet_since: Option<Instant> = None;
    while t0.elapsed() < Duration::from_secs(150) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
        let now = panels(&app, ide);
        let secs = t0.elapsed().as_secs_f32();
        if now != last {
            eprintln!("[{secs:7.2}s] panels: {now}");
            if ready_at.is_none() && now.contains("rust-analyzer: ready") {
                ready_at = Some(secs);
            }
            last = now;
        }
        if tokens_at.is_none() && !app[e].semantic_tokens().is_empty() {
            tokens_at = Some(secs);
            eprintln!(
                "[{secs:7.2}s] editor has semantic tokens: {}",
                app[e].semantic_tokens().len()
            );
        }
        if hints_at.is_none() && !app[e].inlay_hints().is_empty() {
            hints_at = Some(secs);
            eprintln!(
                "[{secs:7.2}s] editor has inlay hints: {}",
                app[e].inlay_hints().len()
            );
        }
        if ready_at.is_some() && hints_at.is_some() {
            let q = *quiet_since.get_or_insert_with(Instant::now);
            if q.elapsed() > Duration::from_secs(8) {
                break;
            }
        }
    }
    eprintln!(
        "SUMMARY panel ready {ready_at:?}; semantic tokens {tokens_at:?}; inlay hints {hints_at:?}"
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// The interop project made a Cargo package too (`src/lib.rs`), as the `mixed_project` fixture of `craw_forms`.
fn mixed_cargo(tag: &str) -> PathBuf {
    let d = mixed(tag);
    std::fs::write(
        d.join("Cargo.toml"),
        "[package]\nname = \"mixed\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(
        d.join("src/lib.rs"),
        "pub fn one() -> u32 { 1 }\npub fn two() -> u32 { one() + 1 }\n",
    )
    .unwrap();
    d
}

#[test]
#[ignore = "external: rust-analyzer"]
fn mixed_cargo_timeline() {
    final_forge::register_languages();
    assert!(
        final_forge::lsp::rust_analyzer_path().is_some(),
        "rust-analyzer is installed"
    );
    let dir = mixed_cargo("timeline");
    let lib = dir.join("src/lib.rs");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let t0 = Instant::now();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.open_file(app, &lib, None);
    });
    let e = app[ide].editor_of(&lib).expect("lib.rs open");
    let mut last = String::new();
    while t0.elapsed() < Duration::from_secs(90) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
        let now = panels(&app, ide);
        let secs = t0.elapsed().as_secs_f32();
        if now != last {
            eprintln!("[{secs:7.2}s] panels: {now}");
            last = now;
        }
        if !app[e].semantic_tokens().is_empty() {
            eprintln!(
                "[{secs:7.2}s] semantic tokens: {}",
                app[e].semantic_tokens().len()
            );
            break;
        }
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// Opens `src/lib.rs` of the mixed project and pumps until `done` (or `secs` pass); returns the panel history.
fn open_mixed_lib(
    secs: u64,
    done: impl Fn(&App, Handle<Ide>, Handle<ccl::extra::CodeEdit>) -> bool,
) -> (Vec<(f32, String)>, bool) {
    final_forge::register_languages();
    let dir = mixed_cargo("regress");
    let lib = dir.join("src/lib.rs");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let t0 = Instant::now();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.open_file(app, &lib, None);
    });
    let e = app[ide].editor_of(&lib).expect("lib.rs open");
    let (mut history, mut last, mut ok) = (Vec::new(), String::new(), false);
    while t0.elapsed() < Duration::from_secs(secs) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
        let now = panels(&app, ide);
        if now != last {
            history.push((t0.elapsed().as_secs_f32(), now.clone()));
            last = now;
        }
        if done(&app, ide, e) {
            ok = true;
            break;
        }
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    (history, ok)
}

/// A Cargo package that is also a Craw project: its own `src/lib.rs` is the package's, so rust-analyzer starts
/// for the Cargo root at once (the Craw shadow crate is for the program's `rust/` folder only).
#[test]
fn mixed_project_cargo_file_never_waits_for_the_shadow_crate() {
    // 3 s: long enough for the session to start, far too short for a shadow crate to be built.
    let (history, _) = open_mixed_lib(3, |_, _, _| false);
    assert!(
        history
            .iter()
            .all(|(_, p)| !p.contains("no analysis project") && !p.contains("preparing project")),
        "a Cargo file of a mixed project went through the shadow crate: {history:?}"
    );
}

#[test]
#[ignore = "external: rust-analyzer"]
fn mixed_project_cargo_file_gets_rust_analyzer_features_quickly() {
    final_forge::register_languages();
    assert!(
        final_forge::lsp::rust_analyzer_path().is_some(),
        "rust-analyzer is installed"
    );
    let (history, ok) = open_mixed_lib(60, |app, _, e| !app[e].semantic_tokens().is_empty());
    assert!(
        ok,
        "src/lib.rs got no semantic tokens from rust-analyzer in 60 s; panels: {history:?}"
    );
}
