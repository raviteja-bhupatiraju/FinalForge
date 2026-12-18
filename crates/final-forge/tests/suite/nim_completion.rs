//! Nim code completion (and the rest nimlangserver gives) as the IDE asks for it:
//! the language server the IDE starts for Nim, opened on a project made
//! from the New Items templates, asked at the places a programmer types.
//!
//! The tests do nothing where Nim, nimble or nimlangserver are not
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
        .join(format!("rs-nc-{name}-{}", std::process::id()))
        .join("project1");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A running nimlangserver on a project, the way the IDE starts and asks it.
struct Nls {
    client: LspClient,
    diagnostics: HashMap<PathBuf, Vec<lt::Diagnostic>>,
    /// What the server said (`window/showMessage`, error logs).
    messages: Vec<String>,
    /// Seconds from the start to `initialized`.
    ready_after: Duration,
}

impl Nls {
    /// `None` (with the reason printed) where there is no nimble or no nimlangserver.
    fn start(dir: &Path) -> Option<Nls> {
        let nim = lang::by_id("nim").unwrap();
        let paths = ToolPaths::default();
        nim.toolchain().unwrap().locate("")?;
        let server = nim.server().unwrap();
        let Some((program, args)) = server.command(&paths) else {
            eprintln!("nimlangserver is not installed: skipped");
            return None;
        };
        if let Err(e) = server.check(&program, &paths) {
            eprintln!("nimlangserver completion skipped: {e}");
            return None;
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let began = Instant::now();
        let client =
            LspClient::start(&program, &args, dir, server.settings(), Box::new(|| {})).unwrap();
        let mut server = Nls {
            client,
            diagnostics: HashMap::new(),
            messages: Vec::new(),
            ready_after: Duration::ZERO,
        };
        let deadline = Instant::now() + Duration::from_secs(120);
        while !server.client.is_ready() {
            assert!(
                Instant::now() < deadline,
                "nimlangserver did not become ready"
            );
            server.pump();
            std::thread::sleep(Duration::from_millis(20));
        }
        server.ready_after = began.elapsed();
        Some(server)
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
            assert!(Instant::now() < deadline, "no answer from nimlangserver");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn open(&mut self, file: &Path, text: &str) {
        self.client.did_open(file, "nim", text);
    }

    /// The editor changed (the whole text, as the IDE sends it).
    fn change(&mut self, file: &Path, text: &str) {
        self.client.did_change(file, text);
    }

    /// Completion at `pos` with the typed `trigger`: the items, and how long server took.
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

/// Nim needs nim, nimble and a C compiler to start a project's nimsuggest; the ignored tests need them (run with --run-ignored).
fn nim_installed() -> bool {
    let nim = lang::by_id("nim").unwrap();
    if nim.toolchain().unwrap().locate("").is_none() {
        eprintln!("nimble is not installed: skipped");
        return false;
    }
    true
}

const HEADER: &str = "import std/[strutils, tables]\n\ntype\n  Color = enum\n    red, green, blue\n  Point = object\n    x, y: int\n\n## The squared distance from the origin.\nproc norm2(p: Point, scale: int): int =\n  (p.x * p.x + p.y * p.y) * scale\n\n";

/// The body typed in `main` after the header (cursor `|`).
fn program(body: &str) -> String {
    format!("{HEADER}proc main() =\n{body}\n\nmain()\n")
}

/// Asks until the server answers with something: nimlangserver starts a nimsuggest for the project on
/// the first request, which is empty or an error until it has read the standard library.
fn complete_warm(
    s: &mut Nls,
    file: &Path,
    pos: CharPos,
    trigger: Option<char>,
) -> (Vec<lt::CompletionItem>, Duration, bool, Duration) {
    let began = Instant::now();
    let (mut items, mut took) = s.complete(file, pos, trigger);
    let first_empty = items.is_empty();
    while items.is_empty() && began.elapsed() < Duration::from_secs(90) {
        std::thread::sleep(Duration::from_millis(250));
        (items, took) = s.complete(file, pos, trigger);
    }
    (items, took, first_empty, began.elapsed())
}

#[test]
#[ignore = "external: nimlangserver"]
fn nimlangserver_completes_what_a_programmer_types_in_a_nim_project() {
    final_forge::register_languages();
    assert!(nim_installed(), "nim and nimble are installed");
    let nim = lang::by_id("nim").unwrap();
    let dir = scratch("console");
    let main = nim.create_from_template("nim_console", &dir).unwrap();
    // The unit as a programmer has it saved before typing: the tests below change only its `main`
    // (nimsuggest recompiles incrementally; a whole-file replacement is not what typing does).
    std::fs::write(&main, program("  discard")).unwrap();
    let mut s = Nls::start(&dir).expect("nimlangserver starts");
    let initial = std::fs::read_to_string(&main).unwrap();
    s.open(&main, &initial);
    eprintln!("main file {} :\n{initial}", main.display());
    if std::env::var_os("RS_NC_SAVE").is_some() {
        s.client.did_save(&main, &initial);
    }
    if let Some(w) = std::env::var("RS_NC_WAIT")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        let end = Instant::now() + Duration::from_secs(w);
        while Instant::now() < end {
            s.pump();
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("after waiting {w} s: messages {:?}", s.messages);
    }
    eprintln!("nimlangserver ready after {:?}", s.ready_after);
    eprintln!(
        "completion provider: {:?}",
        s.client
            .capabilities()
            .and_then(|c| c.completion_provider.clone())
    );
    let mut report = Vec::new();
    let mut check = |name: &str, ok: bool, detail: String| {
        report.push(format!(
            "{} {name}: {detail}",
            if ok { "ok  " } else { "FAIL" }
        ));
        ok
    };

    // A record's fields and the procs that take it (UFCS: `p.norm2`).
    let (text, pos) = at(&program("  let p = Point(x: 1, y: 2)\n  echo p.|"));
    s.change(&main, &text);
    let (items, took, first_empty, warm) = complete_warm(&mut s, &main, pos, Some('.'));
    check(
        "p. fields and UFCS proc",
        has(&items, "x") && has(&items, "y") && has(&items, "norm2"),
        format!(
            "{:?} in {took:?}; first answer {}; warm after {warm:?}",
            labels(&items).iter().take(8).collect::<Vec<_>>(),
            if first_empty { "empty" } else { "full" }
        ),
    );
    if let Some(m) = items.iter().find(|i| i.label == "norm2") {
        eprintln!(
            "norm2 item: insert_text={:?} format={:?} text_edit={:?} detail={:?} doc={:?}",
            m.insert_text, m.insert_text_format, m.text_edit, m.detail, m.documentation
        );
    }

    // A string: strutils procs through UFCS and the system ones.
    let (text, pos) = at(&program("  let s = \"abc\"\n  echo s.|"));
    s.change(&main, &text);
    let (items, took) = s.complete(&main, pos, Some('.'));
    check(
        "string.",
        has(&items, "len") && has(&items, "toUpperAscii") && has(&items, "split"),
        format!("{} items in {took:?}", items.len()),
    );

    // A seq and a table.
    let (text, pos) = at(&program("  var xs = @[1, 2, 3]\n  xs.|"));
    s.change(&main, &text);
    let (items, took) = s.complete(&main, pos, Some('.'));
    check(
        "seq.",
        has(&items, "add") && has(&items, "len") && has(&items, "pop"),
        format!("{} items in {took:?}", items.len()),
    );
    let (text, pos) = at(&program("  var t = initTable[string, int]()\n  t.|"));
    s.change(&main, &text);
    let (items, took) = s.complete(&main, pos, Some('.'));
    check(
        "table.",
        has(&items, "hasKey") && has(&items, "pairs") || has(&items, "del"),
        format!("{} items in {took:?}", items.len()),
    );

    // An enum value by its prefix, a local by its prefix, a proc of the unit.
    let (text, pos) = at(&program("  let c: Color = gre|"));
    s.change(&main, &text);
    let (items, _) = s.complete(&main, pos, None);
    check(
        "enum value by prefix",
        has(&items, "green"),
        format!("{:?}", labels(&items).iter().take(6).collect::<Vec<_>>()),
    );
    let (text, pos) = at(&program("  let alpha_value = 1\n  echo alpha_|"));
    s.change(&main, &text);
    let (items, _) = s.complete(&main, pos, None);
    check(
        "local by prefix",
        has(&items, "alpha_value"),
        format!("{:?}", labels(&items).iter().take(6).collect::<Vec<_>>()),
    );
    let (text, pos) = at(&program("  echo norm|"));
    s.change(&main, &text);
    let (items, _) = s.complete(&main, pos, None);
    check(
        "proc of the unit by prefix",
        has(&items, "norm2"),
        format!("{:?}", labels(&items).iter().take(6).collect::<Vec<_>>()),
    );

    // Imports: nimsuggest offers no module names (the IDE lists them from the file system: see the
    // typing test below), so an empty answer here is expected and must not be an error.
    let (text, pos) = at("import std/|\n");
    s.change(&main, &text);
    let (items, took) = s.complete(&main, pos, Some('/'));
    check(
        "import std/ (the server has none)",
        items.len() < 5,
        format!("{} items in {took:?}", items.len()),
    );

    // Nothing in a comment or a string.
    let (text, pos) = at(&program("  # echo s.|"));
    s.change(&main, &text);
    let (items, _) = s.complete(&main, pos, Some('.'));
    check(
        "in a comment",
        items.is_empty(),
        format!("{} items", items.len()),
    );
    let (text, pos) = at(&program("  let s = \"abc.|\""));
    s.change(&main, &text);
    let (items, _) = s.complete(&main, pos, Some('.'));
    check(
        "in a string",
        items.is_empty(),
        format!("{} items", items.len()),
    );

    // Signature help, hover and the definition.
    let (text, pos) = at(&program("  let p = Point(x: 1, y: 2)\n  echo norm2(|"));
    s.change(&main, &text);
    let id = s.client.signature_help(&main, pos);
    let sig = s.answer(id).ok().and_then(|v| {
        LspClient::parse::<req::SignatureHelpRequest>(v)
            .ok()
            .flatten()
    });
    let sig_label = sig
        .as_ref()
        .and_then(|g| g.signatures.first())
        .map(|g| g.label.clone())
        .unwrap_or_default();
    check(
        "signature help",
        sig_label.contains("norm2") && sig_label.contains("scale"),
        format!("{sig_label:?}"),
    );

    let (text, pos) = at(&program("  let p = Point(x: 1, y: 2)\n  echo p.norm|2(1)"));
    s.change(&main, &text);
    let id = s.client.hover(&main, pos);
    let hover = s
        .answer(id)
        .ok()
        .and_then(|v| LspClient::parse::<req::HoverRequest>(v).ok().flatten());
    let hover_text = hover
        .map(|h| format!("{:?}", h.contents))
        .unwrap_or_default();
    check(
        "hover",
        hover_text.contains("norm2"),
        hover_text.chars().take(160).collect(),
    );
    let id = s.client.goto_definition(&main, pos);
    let def = s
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

    // Diagnostics after a save: a type error.
    let mistyped = program("  let x: int = \"text\"\n  echo x");
    std::fs::write(&main, &mistyped).unwrap();
    s.change(&main, &mistyped);
    s.client.did_save(&main, &mistyped);
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut type_error = false;
    while !type_error && Instant::now() < deadline {
        s.pump();
        type_error = s.diagnostics.get(&main).is_some_and(|d| {
            d.iter()
                .any(|x| x.message.contains("type mismatch") || x.message.contains("expression"))
        });
        std::thread::sleep(Duration::from_millis(100));
    }
    check(
        "type error on save",
        type_error,
        format!(
            "{:?}",
            s.diagnostics.get(&main).map(|d| d
                .iter()
                .map(|x| x.message.chars().take(80).collect::<String>())
                .collect::<Vec<_>>())
        ),
    );

    eprintln!("messages {:?}", s.messages);
    s.client.shutdown();
    if std::env::var_os("RS_NC_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
    for line in &report {
        eprintln!("{line}");
    }
    let failed: Vec<&String> = report.iter().filter(|l| l.starts_with("FAIL")).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
#[ignore = "external: nimlangserver"]
fn nimlangserver_completes_the_ccl_bindings_in_a_form_unit() {
    final_forge::register_languages();
    assert!(nim_installed(), "nim and nimble are installed");
    let nim = lang::by_id("nim").unwrap();
    let dir = scratch("form");
    let template = nim
        .templates()
        .iter()
        .find(|t| t.form && t.key == "nim_application")
        .unwrap();
    let rfm = nim.create_from_template(template.key, &dir).unwrap();
    let units = lang::form_units_for(&rfm);
    let unit = units.unit_path(&rfm);
    let mut s = Nls::start(&dir).expect("nimlangserver starts");
    let text = std::fs::read_to_string(&unit).unwrap();
    let form_unit = unit.with_file_name("unit1_form.nim");
    let form_text = std::fs::read_to_string(&form_unit).unwrap_or_default();
    eprintln!(
        "form unit {}:\n{text}\n--- {}:\n{form_text}",
        unit.display(),
        form_unit.display()
    );
    s.open(&unit, &text);
    s.client.did_save(&unit, &text);
    // nimsuggest ignores edits until it is up: wait for its message (and a moment more).
    let up = Instant::now() + Duration::from_secs(60);
    while !s
        .messages
        .iter()
        .any(|m| m.starts_with("Nimsuggest initialized"))
        && Instant::now() < up
    {
        s.pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut found = Vec::new();
    // At the end of the unit: `self.` is the form with its components, `For` the bindings' Form class.
    {
        let (typed, expect, trigger) = ("self.", "caption", Some('.'));
        let probe = format!("{text}\nproc probe*(self: Form1) =\n  discard {typed}\n");
        // The `discard` line: the last one, before the final newline.
        let line = probe.matches('\n').count() as u32 - 1;
        let col = (2 + 8 + typed.len()) as u32;
        s.change(&unit, &probe);
        let (items, took, _, warm) = complete_warm(&mut s, &unit, CharPos::new(line, col), trigger);
        found.push(format!(
            "{typed} {} items in {took:?} (warm after {warm:?}): {:?}",
            items.len(),
            labels(&items).iter().take(10).collect::<Vec<_>>()
        ));
        assert!(
            items
                .iter()
                .any(|i| i.label.trim_end_matches('=') == expect),
            "{expect} after `{typed}` in {:?}\nmessages {:?}",
            labels(&items).iter().take(30).collect::<Vec<_>>(),
            s.messages
        );
    }
    eprintln!("{found:#?}");
    eprintln!("messages {:?}", s.messages);
    s.client.shutdown();
    if std::env::var_os("RS_NC_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// The IDE with a real nimlangserver: typing in the editor pops the lists up (`.` members; the `/` of
/// `import std/` lists module names, which nimsuggest does not offer, the IDE does from the file system).
#[test]
#[ignore = "external: nimlangserver"]
fn typing_in_a_nim_editor_pops_the_lists_up() {
    final_forge::register_languages();
    use ccl::extra::{CodeEdit, TextPos};
    use ccl::prelude::*;
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;

    assert!(nim_installed(), "nim and nimble are installed");
    let nim = lang::by_id("nim").unwrap();
    let paths = ToolPaths::default();
    let server = nim.server().unwrap();
    assert!(
        server
            .command(&paths)
            .is_some_and(|(p, _)| server.check(&p, &paths).is_ok()),
        "nimlangserver is installed"
    );
    let dir = scratch("typing");
    let main = nim.create_from_template("nim_console", &dir).unwrap();
    std::fs::write(&main, program("  let p = Point(x: 1, y: 2)\n  discard")).unwrap();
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
                assert!(
                    Instant::now() < end,
                    "timed out waiting for {what}: the editor holds {:?}, caret {:?}, list {:?}",
                    app[editor].text(),
                    app[editor].caret(),
                    app[editor]
                        .completion_labels()
                        .iter()
                        .take(5)
                        .collect::<Vec<_>>()
                );
                app.pump(1);
                std::thread::sleep(Duration::from_millis(30));
            }
        };
    assert_eq!(app[editor].completion_triggers(), ['.', '/']);
    app.set_focus(editor.id());
    // nimlangserver starts a nimsuggest for the project when the file opens, and ignores what is typed
    // until it is up (a few seconds, once per project): a programmer types after that.
    let settle = Instant::now()
        + Duration::from_millis(if std::env::var_os("RS_NC_NOSETTLE").is_some() {
            300
        } else {
            12_000
        });
    while Instant::now() < settle {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(30));
    }

    // `.` pops the members of a record up once nimsuggest is ready (the last line, `discard`, is replaced).
    let at_line = HEADER.matches('\n').count() + 2;
    let n = app[editor].line_text(at_line).chars().count();
    app[editor].set_selections(&[(TextPos::new(at_line, 0), TextPos::new(at_line, n))]);
    app.type_text("  echo p.");
    // (Letters typed before the `.` have popped the general list up already: wait for the members.)
    pump_until(
        &mut app,
        90,
        "members",
        Box::new(move |app| {
            app[editor].completion_labels().iter().any(|l| l == "x")
                && app[editor].completion_labels().iter().any(|l| l == "y")
        }),
    );
    let labels_now = app[editor].completion_labels();
    assert!(
        labels_now.iter().any(|l| l == "x") && labels_now.iter().any(|l| l == "norm2"),
        "{labels_now:?}"
    );
    app[editor].hide_completions();

    // Module names after `import std/` (the first line of the file is replaced).
    let n = app[editor].line_text(0).chars().count();
    app[editor].set_selections(&[(TextPos::new(0, 0), TextPos::new(0, n))]);
    app.type_text("import std/");
    pump_until(
        &mut app,
        30,
        "module names",
        Box::new(move |app| {
            app[editor]
                .completion_labels()
                .iter()
                .any(|l| l == "strutils")
        }),
    );
    let labels_now = app[editor].completion_labels();
    assert!(
        labels_now.iter().any(|l| l == "strutils") && labels_now.iter().any(|l| l == "tables"),
        "{labels_now:?}"
    );
    app[editor].hide_completions();

    // A `/` in an expression asks nothing.
    let last = app[editor].line_count() - 1;
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.set_caret(TextPos::new(last, 0), false));
    app.type_text("let q = 4 /");
    for _ in 0..30 {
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
