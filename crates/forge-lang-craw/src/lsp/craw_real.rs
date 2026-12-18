//! The real `craw lsp` through the IDE's client, for each way a Craw file is opened: the status
//! panel's sequence (starting, then ready) and the first diagnostics must arrive within seconds.
//! These tests are ignored (`external: craw lsp`): run them where a Craw language server is installed, with
//! `CRAW_LSP` set (a `craw`, or an older `craw-lsp`) or Craw built.

use super::*;
use crate::lang::LanguageServer;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The server and its leading arguments (`craw lsp`).
fn craw_lsp() -> Option<(PathBuf, Vec<String>)> {
    use crate::lang::craw_tools::{Mode, mode_args};
    let given = std::env::var_os("CRAW_LSP")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .map(|p| {
            let lead = mode_args(&p, Mode::Lsp);
            (p, lead)
        });
    given.or_else(|| crate::lang::craw::find_mode(Mode::Lsp, ""))
}

/// Starts the real server in `root`, opens `open` (a path and its text) and returns the panel texts in
/// the order they changed, up to the first diagnostics (or the end of the wait).
fn session(root: &Path, open: Option<(&Path, &str)>) -> Vec<String> {
    let (program, lead) = craw_lsp().expect("craw lsp not found: set CRAW_LSP or build Craw");
    let notify = Box::new(|| {});
    let lead: Vec<&str> = lead.iter().map(String::as_str).collect();
    let mut client = LspClient::start(
        &program,
        &lead,
        root,
        crate::lang::craw::CrawLsp.settings(),
        notify,
    )
    .expect("spawn craw lsp");
    let t0 = Instant::now();
    let mut view = StatusView::default();
    view.restart(t0);
    let mut texts = vec![view.text("Craw", t0)];
    if let Some((path, text)) = open {
        client.did_open(path, "craw", text);
    }
    let mut diagnostics = open.is_none();
    while t0.elapsed() < Duration::from_secs(20)
        && !(view.ready && diagnostics && view.progress.is_empty())
    {
        std::thread::sleep(Duration::from_millis(10));
        for ev in client.poll() {
            diagnostics |= matches!(ev, LspEvent::Diagnostics { .. });
            view.apply(&ev, false);
            let t = view.text("Craw", Instant::now());
            if texts.last() != Some(&t) {
                texts.push(t);
            }
        }
        view.watchdog(Instant::now());
    }
    assert!(
        client.is_running(),
        "craw lsp is still running: {}",
        client.stderr_tail()
    );
    assert!(
        view.ready,
        "craw lsp answered initialize within 20 s: {texts:?}\n{}",
        client.stderr_tail()
    );
    assert!(
        diagnostics,
        "the opened file's diagnostics arrived: {texts:?}"
    );
    assert!(
        t0.elapsed() < Duration::from_secs(10),
        "ready in time: {:?}",
        t0.elapsed()
    );
    client.shutdown();
    texts
}

fn fresh(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rs-crawreal-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn check(name: &str, files: &[(&str, &str)], open: &str) {
    let dir = fresh(name);
    for (f, text) in files {
        let p = dir.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let path = dir.join(open);
    let text = std::fs::read_to_string(&path).unwrap();
    let texts = session(&dir, Some((&path, &text)));
    assert_eq!(
        texts.first().map(String::as_str),
        Some("Craw: starting..."),
        "{name}"
    );
    assert_eq!(
        texts.iter().filter(|t| t.ends_with("ready")).count(),
        1,
        "{name}: {texts:?}"
    );
    assert_eq!(
        texts.last().map(String::as_str),
        Some("Craw: ready"),
        "{name}: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("no answer")),
        "{name}: {texts:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

const PROGRAM: &str = "def f(x):\n    return x + 1\n\nprint(f(2))\n";
const FORM: &str =
    "object Form1: Form\n    caption = \"Form1\"\n    width = 480\n    height = 360\n";

/// A project layout: its name, its files (path, text) and the file to open.
type Layout<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);

/// Each way a Craw file is opened: a plain folder, `craw.yaml`, `craw.toml` (with a form beside it), a path with
/// spaces and accents, and a `.crawform`.
#[test]
#[ignore = "external: craw lsp"]
fn a_craw_file_is_ready_in_each_project_layout() {
    crate::register();
    let layouts: [Layout; 5] = [
        ("plain", &[("a.craw", PROGRAM)], "a.craw"),
        (
            "yaml",
            &[
                ("craw.yaml", "name: demo\nentry: src/main.craw\n"),
                ("src/main.craw", PROGRAM),
            ],
            "src/main.craw",
        ),
        (
            "toml",
            &[
                ("craw.toml", "name = \"demo\"\nentry = \"main.craw\"\n"),
                ("main.craw", PROGRAM),
                ("main.crawform", FORM),
            ],
            "main.craw",
        ),
        (
            "my proj \u{e9}t\u{e9}",
            &[("sub dir/a b.craw", PROGRAM)],
            "sub dir/a b.craw",
        ),
        (
            "form",
            &[("main.crawform", FORM), ("main.craw", PROGRAM)],
            "main.crawform",
        ),
    ];
    for (name, files, open) in layouts {
        check(name, files, open);
    }
}

#[test]
#[ignore = "external: craw lsp"]
fn an_empty_folder_is_ready_without_a_document() {
    crate::register();
    let dir = fresh("empty");
    let texts = session(&dir, None);
    assert_eq!(
        texts.last().map(String::as_str),
        Some("Craw: ready"),
        "{texts:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The application template's two files: the form answers `craw/formParse` and the program has no problem.
#[test]
#[ignore = "external: craw lsp"]
fn the_application_template_is_a_valid_empty_form() {
    crate::register();
    use crate::lang::Language;
    let dir = fresh("template");
    crate::lang::craw::Craw
        .create_from_template("craw_application", &dir)
        .unwrap();
    let (program, lead) = craw_lsp().expect("craw lsp not found: set CRAW_LSP or build Craw");
    let lead: Vec<&str> = lead.iter().map(String::as_str).collect();
    let mut client = LspClient::start(
        &program,
        &lead,
        &dir,
        crate::lang::craw::CrawLsp.settings(),
        Box::new(|| {}),
    )
    .unwrap();
    let form = std::fs::read_to_string(dir.join("main.crawform")).unwrap();
    let id = client.request_raw("craw/formParse", json!({ "text": form, "textDocument": { "uri": path_to_uri(&dir.join("main.crawform")).as_str() } }));
    let t0 = Instant::now();
    let mut answer = None;
    while t0.elapsed() < Duration::from_secs(15) && answer.is_none() {
        std::thread::sleep(Duration::from_millis(10));
        for ev in client.poll() {
            if let LspEvent::Response { id: i, result, .. } = ev
                && i == id
            {
                answer = Some(result);
            }
        }
    }
    let v = answer.expect("an answer").expect("no error");
    assert_eq!(v["form"]["name"], "Form1", "{v}");
    assert!(
        v["diagnostics"].as_array().is_some_and(Vec::is_empty),
        "{v}"
    );
    client.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Rust inside Craw: inline Rust and the project's Rust files through the real craw lsp and rust-analyzer ----

fn rust_analyzer_present() -> bool {
    std::process::Command::new("rust-analyzer")
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Sends a request and waits for its answer (events of other kinds are kept in `events`).
fn ask(
    client: &mut LspClient,
    events: &mut Vec<LspEvent>,
    method: &str,
    params: serde_json::Value,
    secs: u64,
) -> Option<serde_json::Value> {
    let id = client.request_raw(method, params);
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(secs) {
        std::thread::sleep(Duration::from_millis(20));
        for ev in client.poll() {
            match ev {
                LspEvent::Response { id: i, result, .. } if i == id => return result.ok(),
                other => events.push(other),
            }
        }
    }
    None
}

fn labels_of(v: &serde_json::Value) -> Vec<String> {
    let items = if v.is_array() { v } else { &v["items"] };
    items
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|i| i["label"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The template's inline Rust gets rust-analyzer's completion and its Rust file is where go to definition lands;
/// a type error in a new `rust:` block is a diagnostic at the exact Craw column.
#[test]
#[ignore = "external: craw lsp and rust-analyzer"]
fn inline_rust_and_the_rust_file_of_the_interop_template_use_rust_analyzer() {
    crate::register();
    use crate::lang::Language;
    let (program, lead) = craw_lsp().expect("craw lsp");
    assert!(rust_analyzer_present(), "rust-analyzer");
    let dir = fresh("rustinterop");
    crate::lang::craw::Craw
        .create_from_template("craw_rust_interop", &dir)
        .unwrap();
    assert!(dir.join("src/rust/helpers.rs").is_file());
    let main = dir.join("main.craw");
    let text = std::fs::read_to_string(&main).unwrap();
    let lead: Vec<&str> = lead.iter().map(String::as_str).collect();
    let mut client = LspClient::start(
        &program,
        &lead,
        &dir,
        crate::lang::craw::CrawLsp.settings(),
        Box::new(|| {}),
    )
    .expect("spawn craw lsp");
    let mut events = Vec::new();
    client.did_open(&main, "craw", &text);
    let line_of = |t: &str, needle: &str| {
        t.lines()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle}"))
    };

    // Completion after `std::thread::` inside the `rust:` block.
    let l = line_of(&text, "std::thread::available_parallelism");
    let c = text.lines().nth(l).unwrap().find("std::thread::").unwrap() + "std::thread::".len();
    let t0 = Instant::now();
    let mut names = Vec::new();
    while t0.elapsed() < Duration::from_secs(150)
        && !names.iter().any(|n| n == "available_parallelism")
    {
        let answer = ask(
            &mut client,
            &mut events,
            "textDocument/completion",
            json!({"textDocument": {"uri": path_to_uri(&main).as_str()}, "position": {"line": l, "character": c}}),
            60,
        );
        names = answer.map(|a| labels_of(&a)).unwrap_or_default();
        std::thread::sleep(Duration::from_millis(500));
    }
    assert!(
        names.iter().any(|n| n == "available_parallelism"),
        "std::thread:: completions: {names:?}"
    );

    // Go to definition of an imported name: the function in the project's Rust file.
    let l = line_of(&text, "from rust.helpers import checksum");
    let c = text.lines().nth(l).unwrap().find("checksum").unwrap() + 2;
    let def = ask(&mut client, &mut events, "textDocument/definition", json!({"textDocument": {"uri": path_to_uri(&main).as_str()}, "position": {"line": l, "character": c}}), 30).unwrap_or_default();
    let uri = def["uri"]
        .as_str()
        .unwrap_or("")
        .replace('\\', "/")
        .to_ascii_lowercase();
    assert!(uri.ends_with("src/rust/helpers.rs"), "{def}");
    let helpers = std::fs::read_to_string(dir.join("src/rust/helpers.rs")).unwrap();
    assert_eq!(
        def["range"]["start"]["line"].as_u64().unwrap() as usize,
        line_of(&helpers, "pub fn checksum")
    );

    // A type error in a new block: the diagnostic is at the Craw column of the literal.
    let bad = format!("{text}\nrust:\n    let n: i64 = \"oops\";\n    println!(\"{{n}}\");\n");
    let bad_line = line_of(&bad, "\"oops\"");
    let bad_col = bad.lines().nth(bad_line).unwrap().find("\"oops\"").unwrap();
    client.did_change(&main, &bad);
    let t0 = Instant::now();
    let mut found = None;
    while t0.elapsed() < Duration::from_secs(120) && found.is_none() {
        std::thread::sleep(Duration::from_millis(100));
        events.extend(client.poll());
        found = events.iter().rev().find_map(|e| match e {
            LspEvent::Diagnostics {
                path, diagnostics, ..
            } if path == &main => diagnostics
                .iter()
                .find(|d| d.message.contains("i64") && d.range.start.line as usize == bad_line)
                .cloned(),
            _ => None,
        });
    }
    let d = found.unwrap_or_else(|| {
        let seen: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                LspEvent::Diagnostics {
                    path, diagnostics, ..
                } if path == &main => Some(
                    diagnostics
                        .iter()
                        .map(|d| (d.range.start.line, d.source.clone(), d.message.clone()))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .collect();
        panic!("a diagnostic for the type error on line {bad_line}; diagnostics seen: {seen:?}")
    });
    assert_eq!(d.range.start.character as usize, bad_col, "{d:?}");
    assert!(
        d.source.as_deref().is_some_and(|s| s.starts_with("rust")),
        "{d:?}"
    );
    // No "inline Rust (not analyzed)" information any more.
    assert!(events.iter().all(|e| !matches!(e, LspEvent::Diagnostics { diagnostics, .. } if diagnostics.iter().any(|d| d.code == Some(lsp_types::NumberOrString::String("I0300".into()))))));
    client.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Rust file of a Craw project is analyzed in the project's shadow crate: the Craw tools make a folder holding a
/// rust-project.json (or a crate with a rust-analyzer.toml) that lists the Rust folder.
#[test]
#[ignore = "external: craw"]
fn the_rust_file_of_a_craw_project_has_a_rust_analyzer_root() {
    crate::register();
    use crate::lang::Language;
    let dir = fresh("rustroot");
    crate::lang::craw::Craw
        .create_from_template("craw_rust_interop", &dir)
        .unwrap();
    let helpers = dir.join("src/rust/helpers.rs");
    let root = crate::lang::craw::Craw
        .rust_root_for(&helpers)
        .expect("craw not found: the shadow crate was not made");
    assert!(
        root.ends_with(".craw/shadow") || root.ends_with(r".craw\shadow"),
        "{root:?}"
    );
    // An older Craw writes rust-project.json; the current one a crate (Cargo.toml) with a
    // rust-analyzer.toml whose `extraIncludes` list the project's Rust folder.
    let lists_rust_folder = ["rust-project.json", "rust-analyzer.toml"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(root.join(f)).ok())
        .any(|text| text.contains("src/rust"));
    assert!(
        lists_rust_folder,
        "{root:?} does not list the project's Rust folder"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only a Rust file under a Craw project's Rust folder has a root: the program and a stray Rust file have none.
#[test]
fn other_files_of_a_craw_project_have_no_rust_analyzer_root() {
    crate::register();
    use crate::lang::Language;
    let dir = fresh("rustroot-none");
    crate::lang::craw::Craw
        .create_from_template("craw_rust_interop", &dir)
        .unwrap();
    assert!(
        crate::lang::craw::Craw
            .rust_root_for(&dir.join("main.craw"))
            .is_none()
    );
    assert!(crate::lang::craw::rust_root_of(&dir.join("elsewhere.rs")).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
