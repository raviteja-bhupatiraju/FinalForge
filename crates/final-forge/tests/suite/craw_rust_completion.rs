//! Rust completion in a Craw "Rust Interop" project, driven through the real IDE with the real servers (`craw lsp`
//! and rust-analyzer): the project's `src/rust/*.rs` files (rust-analyzer reads them as modules of the program's shadow
//! crate, with the `craw.toml` crates), inline `rust:` blocks of `.craw` files, and the Rust names of
//! `from rust.helpers import ` with hover and go to definition across Craw and Rust.
//!
//! Needs the Craw tools and rust-analyzer (the crates `sha2` and `regex` must be in Cargo's cache: the first run downloads
//! them), so the tests are ignored and do nothing where a tool is missing:
//! `cargo nextest run -p final-forge --test suite craw_rust_completion --run-ignored all`

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::support_ide::scratch_in;
use ccl::extra::{CodeEdit, CompletionRequestArgs, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;

const KEY: &str = "craw_rust_interop";

fn require_tools() {
    final_forge::register_languages();
    let craw = final_forge::lang::craw::find_tool("craw", "").is_some();
    let analyzer = final_forge::lsp::rust_analyzer_path().is_some();
    assert!(craw && analyzer, "craw or rust-analyzer not installed");
}

fn scratch(tag: &str) -> PathBuf {
    scratch_in("rs-crawrustc", tag, "interop")
}

/// The IDE with a Rust Interop project made by New Items in `dir`.
fn interop_ide(dir: &Path) -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let wizard = Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some(KEY))
        .expect("New Items offers the Craw Rust Interop project");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, wizard, dir))
        .unwrap()
        .unwrap();
    (app, ide)
}

fn open(app: &mut App, ide: Handle<Ide>, file: &Path) -> Handle<CodeEdit> {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, file, None));
    let index = app[ide]
        .docs
        .iter()
        .position(|d| d.path == file)
        .expect("the file is open");
    app[ide].docs[index].editor
}

fn pump_for(app: &mut App, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn request(app: &mut App, editor: Handle<CodeEdit>, pos: TextPos, trigger: Option<char>) {
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.set_caret(pos, false);
        let mut args = CompletionRequestArgs {
            pos,
            trigger,
            manual: trigger.is_none(),
        };
        ccl::fire!(e.on_completion_request, app, e, &mut args);
    });
}

/// Asks for completion at `pos` (again every two seconds: a server that is still loading answers nothing) until the
/// list shows; the labels, and the seconds until the first one.
fn complete(
    app: &mut App,
    editor: Handle<CodeEdit>,
    pos: TextPos,
    trigger: Option<char>,
    secs: u64,
) -> (Vec<String>, f64) {
    let began = Instant::now();
    let mut last = Instant::now() - Duration::from_secs(10);
    while began.elapsed() < Duration::from_secs(secs) {
        if last.elapsed() > Duration::from_secs(2) {
            request(app, editor, pos, trigger);
            last = Instant::now();
        }
        pump_for(app, 50);
        if app[editor].completion_visible() {
            return (
                app[editor].completion_labels(),
                began.elapsed().as_secs_f64(),
            );
        }
    }
    (Vec::new(), began.elapsed().as_secs_f64())
}

/// Types `text` at the end of the file and returns the caret there.
fn type_at_end(app: &mut App, editor: Handle<CodeEdit>, text: &str) -> TextPos {
    let last = app[editor].line_count().saturating_sub(1);
    let col = app[editor].line_text(last).chars().count();
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(last, col), false);
        e.insert_text(app, text);
    });
    app[editor].caret()
}

/// Whether some label is `name` (rust-analyzer adds `()`, `(…)` or `!` to callables).
fn offers(labels: &[String], name: &str) -> bool {
    labels
        .iter()
        .any(|l| l.split(['(', '!']).next() == Some(name))
}

fn escape(app: &mut App, editor: Handle<CodeEdit>) {
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.hide_completions());
}

fn line_of(editor: &CodeEdit, needle: &str) -> usize {
    (0..editor.line_count())
        .find(|&l| editor.line_text(l).contains(needle))
        .unwrap_or_else(|| panic!("{needle}"))
}

/// Completion in a Rust file of the project: the standard library through a method, and a crate of `craw.toml`.
#[test]
#[ignore = "external: needs craw, rust-analyzer and the crates sha2 and regex"]
fn the_rust_file_of_a_craw_project_completes_std_and_crates() {
    require_tools();
    let dir = scratch("rsfile");
    let (mut app, ide) = interop_ide(&dir);
    let editor = open(&mut app, ide, &dir.join("src/rust/helpers.rs"));
    type_at_end(
        &mut app,
        editor,
        "\nfn probe(text: &str) {\n    let _n = text.",
    );
    let pos = app[editor].caret();
    let (labels, secs) = complete(&mut app, editor, pos, Some('.'), 240);
    eprintln!(
        "helpers.rs `text.`: {} items after {secs:.1}s",
        labels.len()
    );
    assert!(
        offers(&labels, "bytes") && offers(&labels, "split_whitespace"),
        "{labels:?}"
    );
    escape(&mut app, editor);
    type_at_end(&mut app, editor, "len();\n    let _d = sha2::Sha256::");
    let pos = app[editor].caret();
    let (labels, secs) = complete(&mut app, editor, pos, Some(':'), 60);
    eprintln!(
        "helpers.rs `sha2::Sha256::`: {} items after {secs:.1}s",
        labels.len()
    );
    assert!(
        offers(&labels, "digest") || offers(&labels, "new"),
        "{labels:?}"
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// The inline `rust:` block of main.craw, the names of `from rust.helpers import `, hover and go to definition.
#[test]
#[ignore = "external: needs craw, rust-analyzer and the crates sha2 and regex"]
fn craw_code_completes_inline_rust_and_the_imported_rust_names() {
    require_tools();
    let dir = scratch("craw");
    let (mut app, ide) = interop_ide(&dir);
    let editor = open(&mut app, ide, &dir.join("main.craw"));

    // Inside the `rust:` block, after `std::thread::`.
    let l = line_of(&app[editor], "std::thread::available_parallelism");
    let c = app[editor].line_text(l).find("std::thread::").unwrap() + "std::thread::".len();
    let (labels, secs) = complete(&mut app, editor, TextPos::new(l, c), Some(':'), 240);
    eprintln!(
        "inline `std::thread::`: {} items after {secs:.1}s",
        labels.len()
    );
    assert!(offers(&labels, "available_parallelism"), "{labels:?}");
    escape(&mut app, editor);

    // The Rust names of the module, after `import `.
    let pos = type_at_end(&mut app, editor, "\nfrom rust.helpers import ");
    let (labels, secs) = complete(&mut app, editor, pos, None, 60);
    eprintln!("`from rust.helpers import `: {labels:?} after {secs:.1}s");
    assert!(
        offers(&labels, "sha256_hex") && offers(&labels, "gauge_report"),
        "{labels:?}"
    );
    // A request outside inline Rust does not wait for the Rust shadow crate that every edit rebuilds.
    assert!(secs < 10.0, "completion after an edit took {secs:.1}s");
    escape(&mut app, editor);

    // Hover on an imported name shows the Rust signature and its documentation.
    let l = line_of(&app[editor], "from rust.helpers import checksum");
    let c = app[editor].line_text(l).find("checksum").unwrap() + 2;
    let began = Instant::now();
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        let mut pos = TextPos::new(l, c);
        ccl::fire!(e.on_hover_request, app, e, &mut pos);
    });
    while !app[editor].hover_visible() {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "no hover on an imported Rust function"
        );
        pump_for(&mut app, 50);
    }
    let hover = app[editor].hover_lines().join("\n");
    eprintln!(
        "hover on `checksum` after {:.2}s",
        began.elapsed().as_secs_f64()
    );
    assert!(hover.contains("fn checksum(text: &str) -> i64"), "{hover}");

    // Go to definition of an imported function lands in the Rust file.
    let l = line_of(&app[editor], "from rust.helpers import checksum");
    let c = app[editor].line_text(l).find("checksum").unwrap() + 2;
    app[editor].set_caret(TextPos::new(l, c), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenCode));
    let end = Instant::now() + Duration::from_secs(60);
    while !app[ide]
        .docs
        .iter()
        .any(|d| d.path.ends_with("src/rust/helpers.rs"))
    {
        assert!(
            Instant::now() < end,
            "go to definition did not open helpers.rs"
        );
        pump_for(&mut app, 50);
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// rust-analyzer is told the folders the shadow crate reads Rust files from: it ignores `vfs.extraIncludes` in
/// `rust-analyzer.toml`, and without them `src/rust/*.rs` is detached (status "ready", nothing completes).
#[test]
fn rust_analyzer_gets_the_extra_includes_of_a_generated_crate() {
    final_forge::register_languages();
    let dir = scratch("includes");
    std::fs::write(
        dir.join("rust-analyzer.toml"),
        "[vfs]\nextraIncludes = [\"/p/src/rust\"]\n",
    )
    .unwrap();
    let server = final_forge::lang::by_id("rust").unwrap().server().unwrap();
    let settings = server.settings_for(&final_forge::lang::ToolPaths::default(), &dir);
    assert_eq!(
        settings.initialization_options["vfs"]["extraIncludes"][0],
        "/p/src/rust"
    );
    assert_eq!(
        settings.configuration["vfs"]["extraIncludes"][0],
        "/p/src/rust"
    );
    let plain = server.settings_for(&final_forge::lang::ToolPaths::default(), &dir.join("none"));
    assert!(plain.configuration["vfs"].is_null());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
