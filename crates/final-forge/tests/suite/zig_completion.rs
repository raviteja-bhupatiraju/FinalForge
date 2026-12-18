//! Zig code completion (and the rest zls gives) as the IDE asks for it:
//! the language server the IDE starts for Zig, opened on a project made
//! from the New Items templates, asked at the places a programmer types.
//!
//! The test does nothing where Zig, or a zls of Zig's version, is not
//! installed (they are not on every machine); it needs no display.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use final_forge::lang::{self, ToolPaths};
use final_forge::lsp::{CharPos, LspClient, LspEvent};
use lsp_types as lt;
use lsp_types::request as req;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-zc-{name}-{}", std::process::id()))
        .join("project1");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A running zls on a project, the way the IDE starts and asks it.
struct Zls {
    client: LspClient,
    diagnostics: HashMap<PathBuf, Vec<lt::Diagnostic>>,
    /// What the server said (`window/showMessage`, error logs).
    messages: Vec<String>,
    /// Seconds from the start to `initialized`.
    ready_after: Duration,
}

impl Zls {
    /// `None` (with the reason printed) where there is no zig or no zls of its version.
    fn start(dir: &Path) -> Option<Zls> {
        let zig = lang::by_id("zig").unwrap();
        let paths = ToolPaths::default();
        zig.toolchain().unwrap().locate("")?;
        let server = zig.server().unwrap();
        let Some((program, args)) = server.command(&paths) else {
            eprintln!("zls is not installed: skipped");
            return None;
        };
        if let Err(e) = server.check(&program, &paths) {
            eprintln!("zls completion skipped: {e}");
            return None;
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let began = Instant::now();
        let client =
            LspClient::start(&program, &args, dir, server.settings(), Box::new(|| {})).unwrap();
        let mut zls = Zls {
            client,
            diagnostics: HashMap::new(),
            messages: Vec::new(),
            ready_after: Duration::ZERO,
        };
        let deadline = Instant::now() + Duration::from_secs(120);
        while !zls.client.is_ready() {
            assert!(Instant::now() < deadline, "zls did not become ready");
            zls.pump();
            std::thread::sleep(Duration::from_millis(20));
        }
        zls.ready_after = began.elapsed();
        Some(zls)
    }

    /// Takes in what the server sent (diagnostics are kept).
    fn pump(&mut self) -> Vec<LspEvent> {
        let mut others = Vec::new();
        for e in self.client.poll() {
            match e {
                LspEvent::Diagnostics {
                    path, diagnostics, ..
                } => {
                    self.diagnostics.insert(path, diagnostics);
                }
                LspEvent::Message { text, .. } => self.messages.push(text),
                other => others.push(other),
            }
        }
        others
    }

    /// The server's answer to request `id`.
    fn answer(&mut self, id: final_forge::lsp::RequestId) -> Result<serde_json::Value, String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            for e in self.pump() {
                if let LspEvent::Response { id: i, result, .. } = e
                    && i == id
                {
                    return result.map_err(|e| format!("{e:?}"));
                }
            }
            assert!(Instant::now() < deadline, "no answer from zls");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn open(&mut self, file: &Path, text: &str) {
        self.client.did_open(file, "zig", text);
    }

    /// The editor changed (the whole text, as the IDE sends it).
    fn change(&mut self, file: &Path, text: &str) {
        self.client.did_change(file, text);
    }

    /// Completion at `pos` with the typed `trigger`: the items, and how long zls took.
    fn complete(
        &mut self,
        file: &Path,
        pos: CharPos,
        trigger: Option<char>,
    ) -> (Vec<lt::CompletionItem>, Duration) {
        let began = Instant::now();
        let id = self.client.completion(file, pos, trigger);
        let answer = self.answer(id);
        let took = began.elapsed();
        let items = match answer
            .ok()
            .and_then(|v| LspClient::parse::<req::Completion>(v).ok().flatten())
        {
            Some(lt::CompletionResponse::Array(a)) => a,
            Some(lt::CompletionResponse::List(l)) => l.items,
            None => Vec::new(),
        };
        (items, took)
    }
}

/// `text` with the cursor marked `|`: the text without it, and the position.
fn at(marked: &str) -> (String, CharPos) {
    let i = marked.find('|').expect("a | marks the cursor");
    let before = &marked[..i];
    let line = before.matches('\n').count() as u32;
    let col = before.rsplit('\n').next().unwrap().chars().count() as u32;
    (marked.replacen('|', "", 1), CharPos::new(line, col))
}

fn labels(items: &[lt::CompletionItem]) -> Vec<&str> {
    items.iter().map(|i| i.label.as_str()).collect()
}

fn has(items: &[lt::CompletionItem], want: &str) -> bool {
    items.iter().any(|i| i.label == want)
}

const HEADER: &str = "const std = @import(\"std\");\n\nconst Color = enum { red, green, blue };\n\nconst Point = struct {\n    x: i32,\n    y: i32,\n\n    /// The squared distance from the origin.\n    pub fn norm2(self: Point, scale: i32) i32 {\n        return (self.x * self.x + self.y * self.y) * scale;\n    }\n};\n\n";

/// The body typed in `main` (cursor `|`) after the header.
fn program(body: &str) -> String {
    format!("{HEADER}pub fn main() !void {{\n{body}\n}}\n")
}

#[test]
#[ignore = "external: zig+zls"]
fn zls_completes_what_a_programmer_types_in_a_zig_project() {
    final_forge::register_languages();
    let zig = lang::by_id("zig").unwrap();
    assert!(
        zig.toolchain().unwrap().locate("").is_some(),
        "zig is installed"
    );
    let dir = scratch("console");
    let template = zig
        .templates()
        .iter()
        .find(|t| t.key == "zig_console")
        .unwrap();
    let main = zig.create_from_template(template.key, &dir).unwrap();
    let mut zls = Zls::start(&dir).expect("zls starts");
    let initial = std::fs::read_to_string(&main).unwrap();
    zls.open(&main, &initial);
    eprintln!("zls ready after {:?}", zls.ready_after);
    let caps = zls.client.capabilities().cloned().unwrap();
    eprintln!("zls completion provider: {:?}", caps.completion_provider);
    let mut report = Vec::new();
    let mut check = |name: &str, ok: bool, detail: String| {
        report.push(format!(
            "{} {name}: {detail}",
            if ok { "ok  " } else { "FAIL" }
        ));
        ok
    };

    // Member completion after `std.`; the first request after the start finds zls still reading
    // std and the build configuration, so ask until it answers (the IDE shows nothing for an
    // empty answer: the cold start is measured here).
    let (text, pos) = at(&program("    _ = std.|"));
    zls.change(&main, &text);
    let began = Instant::now();
    let (mut items, mut took) = zls.complete(&main, pos, Some('.'));
    let first_empty = items.is_empty();
    while items.is_empty() && began.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(250));
        (items, took) = zls.complete(&main, pos, Some('.'));
    }
    check(
        "std.",
        has(&items, "mem") && has(&items, "debug") && has(&items, "fmt"),
        format!(
            "{} items in {took:?}; the first answer was {}; warm after {:?}",
            items.len(),
            if first_empty { "empty" } else { "full" },
            began.elapsed()
        ),
    );

    let (text, pos) = at(&program("    _ = std.mem.|"));
    zls.change(&main, &text);
    let (items, took) = zls.complete(&main, pos, Some('.'));
    check(
        "std.mem.",
        has(&items, "eql") && has(&items, "indexOf"),
        format!("{} items in {took:?}", items.len()),
    );

    // A struct instance, its fields and method (with the argument placeholders as a snippet).
    let (text, pos) = at(&program(
        "    const p = Point{ .x = 1, .y = 2 };\n    _ = p.|",
    ));
    zls.change(&main, &text);
    let (items, took) = zls.complete(&main, pos, Some('.'));
    let method = items.iter().find(|i| i.label == "norm2");
    check(
        "p. fields and method",
        has(&items, "x") && has(&items, "y") && method.is_some(),
        format!("{:?} in {took:?}", labels(&items)),
    );
    if let Some(m) = method {
        eprintln!(
            "norm2 item: insert_text={:?} format={:?} text_edit={:?} detail={:?} label_details={:?} doc={:?}",
            m.insert_text,
            m.insert_text_format,
            m.text_edit,
            m.detail,
            m.label_details,
            m.documentation
        );
    }

    // An enum literal after a dot, where the type is known.
    let (text, pos) = at(&program("    const c: Color = .|"));
    zls.change(&main, &text);
    let (items, took) = zls.complete(&main, pos, Some('.'));
    check(
        "enum literal",
        has(&items, "red") && has(&items, "green") && has(&items, "blue"),
        format!("{:?} in {took:?}", labels(&items)),
    );

    // Builtins after `@`: asked with no trigger (the IDE sends none for `@`) and with it.
    let (text, pos) = at(&program("    const n = @|"));
    zls.change(&main, &text);
    let (items, took) = zls.complete(&main, pos, None);
    check(
        "@ (invoked)",
        has(&items, "@sizeOf") || has(&items, "sizeOf"),
        format!(
            "{} items in {took:?}, e.g. {:?}",
            items.len(),
            labels(&items).iter().take(4).collect::<Vec<_>>()
        ),
    );
    let (items, _) = zls.complete(&main, pos, Some('@'));
    check(
        "@ (trigger)",
        has(&items, "@sizeOf") || has(&items, "sizeOf"),
        format!("{} items", items.len()),
    );

    // A prefix typed: builtins by their first letters, locals, parameters.
    let (text, pos) = at(&program("    const n = @siz|"));
    zls.change(&main, &text);
    let (items, _) = zls.complete(&main, pos, None);
    check(
        "@siz",
        has(&items, "@sizeOf") || has(&items, "sizeOf"),
        format!("{:?}", labels(&items).iter().take(5).collect::<Vec<_>>()),
    );

    let (text, pos) = at(&program(
        "    const alpha_value: i32 = 1;\n    const r = alpha_|",
    ));
    zls.change(&main, &text);
    let (items, _) = zls.complete(&main, pos, None);
    check(
        "local by prefix",
        has(&items, "alpha_value"),
        format!("{:?}", labels(&items).iter().take(5).collect::<Vec<_>>()),
    );

    // Import completion: `@import("` offers std and builtin.
    let (text, pos) = at(&program("    const m = @import(\"|"));
    zls.change(&main, &text);
    let (items, _) = zls.complete(&main, pos, Some('"'));
    check(
        "@import(\"",
        has(&items, "std") && has(&items, "builtin"),
        format!("{:?}", labels(&items).iter().take(6).collect::<Vec<_>>()),
    );

    // Inside a comment and inside a string zls offers nothing worth showing.
    let (text, pos) = at(&program("    // std.|"));
    zls.change(&main, &text);
    let (items, _) = zls.complete(&main, pos, Some('.'));
    check(
        "in a comment",
        items.is_empty(),
        format!("{} items", items.len()),
    );
    let (text, pos) = at(&program("    const s = \"std.|\";"));
    zls.change(&main, &text);
    let (items, _) = zls.complete(&main, pos, Some('.'));
    check(
        "in a string",
        items.is_empty(),
        format!("{} items", items.len()),
    );

    // Signature help for a method call, and hover and the definition of a name.
    let (text, pos) = at(&program(
        "    const p = Point{ .x = 1, .y = 2 };\n    _ = p.norm2(|",
    ));
    zls.change(&main, &text);
    let id = zls.client.signature_help(&main, pos);
    let sig = zls.answer(id).ok().and_then(|v| {
        LspClient::parse::<req::SignatureHelpRequest>(v)
            .ok()
            .flatten()
    });
    let sig_label = sig
        .as_ref()
        .and_then(|s| s.signatures.first())
        .map(|s| s.label.clone())
        .unwrap_or_default();
    check(
        "signature help",
        sig_label.contains("norm2") && sig_label.contains("scale"),
        format!("{sig_label:?}"),
    );

    let (text, pos) = at(&program(
        "    const p = Point{ .x = 1, .y = 2 };\n    _ = p.norm|2(1);",
    ));
    zls.change(&main, &text);
    let id = zls.client.hover(&main, pos);
    let hover = zls
        .answer(id)
        .ok()
        .and_then(|v| LspClient::parse::<req::HoverRequest>(v).ok().flatten());
    let hover_text = hover
        .map(|h| format!("{:?}", h.contents))
        .unwrap_or_default();
    check(
        "hover",
        hover_text.contains("norm2"),
        hover_text.chars().take(120).collect(),
    );

    let id = zls.client.goto_definition(&main, pos);
    let def = zls
        .answer(id)
        .ok()
        .and_then(|v| LspClient::parse::<req::GotoDefinition>(v).ok().flatten());
    let def_line = match def {
        Some(lt::GotoDefinitionResponse::Scalar(l)) => Some(l.range.start.line),
        Some(lt::GotoDefinitionResponse::Array(a)) => a.first().map(|l| l.range.start.line),
        Some(lt::GotoDefinitionResponse::Link(a)) => a.first().map(|l| l.target_range.start.line),
        None => None,
    };
    check(
        "go to definition",
        def_line == Some(9),
        format!("{def_line:?} (norm2 is on line 9)"),
    );

    // Diagnostics: a syntax error is reported as the text changes; a type error on save (zig build check).
    let broken = program("    const x: i32 = ;");
    zls.change(&main, &broken);
    let deadline = Instant::now() + Duration::from_secs(20);
    while zls.diagnostics.get(&main).is_none_or(|d| d.is_empty()) && Instant::now() < deadline {
        zls.pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    check(
        "syntax diagnostics",
        zls.diagnostics.get(&main).is_some_and(|d| !d.is_empty()),
        format!(
            "{:?}",
            zls.diagnostics
                .get(&main)
                .map(|d| d.iter().map(|x| x.message.clone()).collect::<Vec<_>>())
        ),
    );

    let mistyped = program("    const x: i32 = \"text\";\n    _ = x;");
    std::fs::write(&main, &mistyped).unwrap();
    zls.change(&main, &mistyped);
    zls.client.did_save(&main, &mistyped);
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut type_error = false;
    while !type_error && Instant::now() < deadline {
        zls.pump();
        type_error = zls.diagnostics.get(&main).is_some_and(|d| {
            d.iter()
                .any(|x| x.message.contains("expected type") || x.message.contains("type 'i32'"))
        });
        std::thread::sleep(Duration::from_millis(100));
    }
    check(
        "type error on save",
        type_error,
        format!(
            "{:?}",
            zls.diagnostics
                .get(&main)
                .map(|d| d.iter().map(|x| x.message.clone()).collect::<Vec<_>>())
        ),
    );

    zls.client.shutdown();
    if std::env::var_os("RS_ZC_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
    for line in &report {
        eprintln!("{line}");
    }
    let failed: Vec<&String> = report.iter().filter(|l| l.starts_with("FAIL")).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
#[ignore = "external: zig+zls"]
fn zls_completes_the_ccl_bindings_in_a_form_unit() {
    final_forge::register_languages();
    let zig = lang::by_id("zig").unwrap();
    assert!(
        zig.toolchain().unwrap().locate("").is_some(),
        "zig is installed"
    );
    let dir = scratch("form");
    let template = zig.templates().iter().find(|t| t.form).unwrap();
    let rfm = zig.create_from_template(template.key, &dir).unwrap();
    let units = lang::form_units_for(&rfm);
    let unit = units.unit_path(&rfm);
    let mut zls = Zls::start(&dir).expect("zls starts");
    let text = std::fs::read_to_string(&unit).unwrap();
    zls.open(&unit, &text);
    // A function at the end of the unit, as typed in the editor: the form's accessors and methods
    // (`f.`), CCL's module (`ccl.`) and the component classes (`cls.`).
    // zls learns the project's modules (`ccl`) from the build step it runs when a file is saved.
    if std::env::var_os("RS_ZC_NO_SAVE").is_none() {
        zls.client.did_save(&unit, &text);
    }
    let mut found = Vec::new();
    for (typed, expect) in [("f.", "show"), ("ccl.", "App"), ("cls.", "Button")] {
        let probe = format!("{text}\npub fn probe(f: Form1) !void {{\n    _ = {typed}\n}}\n");
        let line = probe.matches('\n').count() as u32 - 2;
        let col = (4 + 4 + typed.len()) as u32;
        zls.change(&unit, &probe);
        let began = Instant::now();
        let (mut items, mut took) = zls.complete(&unit, CharPos::new(line, col), Some('.'));
        while items.is_empty() && began.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(250));
            (items, took) = zls.complete(&unit, CharPos::new(line, col), Some('.'));
        }
        found.push(format!(
            "{typed} {} items in {took:?} (warm after {:?})",
            items.len(),
            began.elapsed()
        ));
        assert!(
            has(&items, expect),
            "{expect} after `{typed}` in {:?}\nzls said {:#?}\ndiagnostics {:#?}",
            labels(&items),
            zls.messages,
            zls.diagnostics
                .get(&unit)
                .map(|d| d.iter().map(|x| x.message.clone()).collect::<Vec<_>>())
        );
    }
    eprintln!("{found:#?}");
    zls.client.shutdown();
    if std::env::var_os("RS_ZC_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// A probe for looking at one project by hand: `RS_ZC_DIR=<project> RS_ZC_AT="src/unit1.zig:LINE:COL"`
/// (0-based, where `ccl.` or the like was typed) asks completion there and prints what zls says.
#[test]
#[ignore = "tool: hand probe, needs RS_ZC_DIR and RS_ZC_AT"]
fn zls_probe_a_project_folder() {
    final_forge::register_languages();
    let (Some(dir), Some(at)) = (
        std::env::var_os("RS_ZC_DIR"),
        std::env::var("RS_ZC_AT").ok(),
    ) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let mut parts = at.rsplitn(3, ':');
    let (col, line, file) = (
        parts.next().unwrap().parse::<u32>().unwrap(),
        parts.next().unwrap().parse::<u32>().unwrap(),
        parts.next().unwrap(),
    );
    let file = dir.join(file);
    let Some(mut zls) = Zls::start(&dir) else {
        return;
    };
    let text = std::fs::read_to_string(&file).unwrap();
    zls.open(&file, &text);
    if std::env::var_os("RS_ZC_SAVE").is_some() {
        zls.client.did_save(&file, &text);
    }
    let began = Instant::now();
    let mut items = Vec::new();
    while items.is_empty() && began.elapsed() < Duration::from_secs(20) {
        items = zls.complete(&file, CharPos::new(line, col), Some('.')).0;
        std::thread::sleep(Duration::from_millis(500));
    }
    eprintln!(
        "PROBE {} items after {:?}: {:?}",
        items.len(),
        began.elapsed(),
        labels(&items).iter().take(8).collect::<Vec<_>>()
    );
    eprintln!("PROBE messages {:?}", zls.messages);
    zls.client.shutdown();
}

/// The IDE with a real zls: typing in the editor pops the lists up (`.` members, `@` builtins, the
/// `"` of an `@import(`), a function accepted from the list gets its arguments as a snippet.
#[test]
#[ignore = "external: zig+zls"]
fn typing_in_a_zig_editor_pops_the_lists_up() {
    final_forge::register_languages();
    use ccl::extra::{CodeEdit, TextPos};
    use ccl::prelude::*;
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;

    let zig = lang::by_id("zig").unwrap();
    assert!(
        zig.toolchain().unwrap().locate("").is_some(),
        "zig is installed"
    );
    let paths = ToolPaths::default();
    let server = zig.server().unwrap();
    assert!(
        server
            .command(&paths)
            .is_some_and(|(p, _)| server.check(&p, &paths).is_ok()),
        "zls of zig's version is installed"
    );
    let dir = scratch("typing");
    let main = zig.create_from_template("zig_console", &dir).unwrap();
    std::fs::write(&main, program("    ")).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide].docs[0].editor;
    let pump_until =
        |app: &mut App, secs: u64, what: &str, mut done: Box<dyn FnMut(&mut App) -> bool>| {
            let end = Instant::now() + Duration::from_secs(secs);
            while !done(app) {
                assert!(Instant::now() < end, "timed out waiting for {what}");
                app.pump(1);
                std::thread::sleep(Duration::from_millis(30));
            }
        };

    // The server's trigger characters reach the editor when it is ready: `@` and `"` as well as `.`.
    // (Typing at once, before zls is ready, is part of the test: the first list comes late, not never.)
    assert_eq!(app[editor].completion_triggers(), ['.', '@', '"']);

    let at_line = HEADER.matches('\n').count() as u32 + 1;
    app.set_focus(editor.id());
    let type_text = |app: &mut App, text: &str| app.type_text(text);
    // The line typed on, replaced as a whole.
    let select_line = move |app: &mut App| {
        let n = app[editor].line_text(at_line as usize).chars().count();
        app[editor].set_selections(&[(
            TextPos::new(at_line as usize, 0),
            TextPos::new(at_line as usize, n),
        )]);
    };
    // `std.` pops the members of std up.
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| {
        e.set_caret(TextPos::new(at_line as usize, 4), false)
    });
    type_text(&mut app, "std.");
    assert!(
        app[editor].line_text(at_line as usize).contains("std."),
        "typed: {:?} / caret {:?}",
        app[editor].line_text(at_line as usize),
        app[editor].caret()
    );
    pump_until(
        &mut app,
        60,
        "std. members",
        Box::new(move |app| app[editor].completion_visible()),
    );
    assert!(
        app[editor].completion_labels().iter().any(|l| l == "mem"),
        "{:?}",
        app[editor].completion_labels()
    );
    app[editor].hide_completions();

    // `@` alone pops the builtins up.
    select_line(&mut app);
    type_text(&mut app, "@");
    pump_until(
        &mut app,
        30,
        "builtins",
        Box::new(move |app| app[editor].completion_visible()),
    );
    assert!(
        app[editor]
            .completion_labels()
            .iter()
            .any(|l| l.starts_with("@size")),
        "{:?}",
        app[editor].completion_labels()
    );
    app[editor].hide_completions();

    // The quote of `@import("` pops the module names up.
    select_line(&mut app);
    type_text(&mut app, "const m = @import(\"");
    pump_until(
        &mut app,
        30,
        "module names",
        Box::new(move |app| app[editor].completion_visible()),
    );
    assert!(
        app[editor].completion_labels().iter().any(|l| l == "std"),
        "{:?}",
        app[editor].completion_labels()
    );
    app[editor].hide_completions();

    // Nothing pops up in a comment.
    select_line(&mut app);
    type_text(&mut app, "// std.");
    for _ in 0..40 {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !app[editor].completion_visible(),
        "{:?}",
        app[editor].completion_labels()
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
