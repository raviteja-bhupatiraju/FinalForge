//! Craw as the IDE has it, with the real Craw tools: `craw lsp` answering the
//! requests the editor makes, the IDE's language wiring (diagnostics in the
//! editor and Problems, completion, forms checked as forms), F9 compiling
//! with `craw build`, Run Without Compiling in the interpreter, and a
//! breakpoint under `craw dap`.
//!
//! The tools are found like the IDE finds them: `CRAW_BIN_DIR` (the folder
//! of a Craw build, `target/debug`), the `PATH`, `~/.cargo/bin`.  The
//! tests are `#[ignore]`d (`external:`): run them with `--run-ignored`; a missing tool fails them,
//! and the compile tests also need `rustc`.  No display is needed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::support_ide::{pump_until, scratch_in};
use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::debug::{DebugFeature, Phase};
use final_forge::designer::ide::features::{self, craw as craw_feature};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::lang::craw::{self as craw_lang, Craw};
use final_forge::lang::craw_tools::Mode;
use final_forge::lang::{self, Language, ToolPaths};
use final_forge::lsp::{CharPos, LspClient, LspEvent};
use lsp_types as lt;
use lsp_types::request as req;

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-craw", name, "proj")
}

fn has_rustc() -> bool {
    lang::find_on_path("rustc")
        .or_else(|| {
            final_forge::designer::toolchain::cargo_bin_dir()
                .map(|d| d.join("rustc"))
                .filter(|p| p.is_file())
        })
        .is_some()
}

fn require_craw_and_rustc() {
    assert!(
        craw_lang::find_tool("craw", "").is_some(),
        "craw (the Craw tools) is not installed"
    );
    assert!(has_rustc(), "rustc is not installed");
}

fn require_tools(what: &[Mode]) {
    for m in what {
        assert!(
            craw_lang::find_mode(*m, "").is_some(),
            "craw {} (the Craw tools) is not installed",
            m.command()
        );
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

/// A running `craw lsp`, started the way the IDE starts it.
struct Server {
    client: LspClient,
    diagnostics: std::collections::HashMap<PathBuf, Vec<lt::Diagnostic>>,
}

impl Server {
    fn start(root: &Path) -> Server {
        let craw = lang::by_id("craw").unwrap();
        let s = craw.server().unwrap();
        let (program, args) = s.command(&ToolPaths::default()).expect("craw lsp");
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let client =
            LspClient::start(&program, &args, root, s.settings(), Box::new(|| {})).unwrap();
        let mut me = Server {
            client,
            diagnostics: Default::default(),
        };
        let end = Instant::now() + Duration::from_secs(30);
        while !me.client.is_ready() {
            assert!(Instant::now() < end, "craw lsp did not become ready");
            me.pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        me
    }

    fn pump(&mut self) -> Vec<LspEvent> {
        let mut others = Vec::new();
        for e in self.client.poll() {
            match e {
                LspEvent::Diagnostics {
                    path, diagnostics, ..
                } => {
                    self.diagnostics.insert(path, diagnostics);
                }
                other => others.push(other),
            }
        }
        others
    }

    fn answer(&mut self, id: final_forge::lsp::RequestId) -> serde_json::Value {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            for e in self.pump() {
                if let LspEvent::Response { id: i, result, .. } = e
                    && i == id
                {
                    return result.unwrap_or_else(|e| panic!("error answer: {e:?}"));
                }
            }
            assert!(Instant::now() < end, "no answer from craw lsp");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn open(&mut self, file: &Path, text: &str) {
        std::fs::write(file, text).unwrap();
        self.client
            .did_open(file, craw_lang::Craw.lsp_language_id(file), text);
    }

    fn diagnostics_of(&mut self, file: &Path) -> Vec<lt::Diagnostic> {
        let end = Instant::now() + Duration::from_secs(10);
        while !self.diagnostics.contains_key(file) && Instant::now() < end {
            self.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.diagnostics.get(file).cloned().unwrap_or_default()
    }
}

const SOURCE: &str = "component Control:
    published property caption = \"\"
    event Click(sender)

def add(a, b):
    return a + b

class Counter:
    def init(self):
        self.n = 0
    def bump(self):
        self.n = self.n + 1
        return self.n

total = add(1, 2)
c = Counter()
c.bump()
bad = undefined_name + total
print(total)
";

fn line_of(text: &str, needle: &str) -> u32 {
    text.lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle}")) as u32
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn craw_lsp_answers_what_an_editor_asks() {
    final_forge::register_languages();
    require_tools(&[Mode::Lsp]);
    let dir = scratch("lsp");
    let file = dir.join("main.craw");
    let mut s = Server::start(&dir);
    let caps = s.client.capabilities().cloned().unwrap();
    s.open(&file, SOURCE);

    // Diagnostics: the unresolved name, with its code, on its line.
    let d = s.diagnostics_of(&file);
    let unresolved = d
        .iter()
        .find(|d| d.message.contains("undefined_name"))
        .unwrap_or_else(|| panic!("{d:?}"));
    assert_eq!(
        unresolved.range.start.line,
        line_of(SOURCE, "undefined_name")
    );
    assert_eq!(
        unresolved.code,
        Some(lt::NumberOrString::String("E0100".into()))
    );

    // Hover and signature help on `add`.
    let call = line_of(SOURCE, "total = add");
    let id = s.client.hover(&file, CharPos::new(call, 9));
    let hover = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(hover.contains("def add(a, b)"), "{hover}");
    let id = s.client.signature_help(&file, CharPos::new(call, 13));
    let sig = s.answer(id);
    assert_eq!(sig["signatures"][0]["label"], "add(a, b)");
    assert_eq!(sig["activeParameter"], 0);

    // Go to definition, references (the declaration and the call), rename.
    let id = s.client.goto_definition(&file, CharPos::new(call, 9));
    let def = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        def.contains(&format!("\"line\":{}", line_of(SOURCE, "def add"))),
        "{def}"
    );
    let id = s.client.references(&file, CharPos::new(call, 9), true);
    let refs = LspClient::parse::<req::References>(s.answer(id))
        .unwrap()
        .unwrap();
    assert_eq!(refs.len(), 2, "{refs:?}");
    let id = s.client.rename(&file, CharPos::new(call, 9), "plus");
    let edit = LspClient::parse::<req::Rename>(s.answer(id))
        .unwrap()
        .unwrap();
    // lsp-types' `Uri` keys only look mutable to clippy: their hash never changes.
    #[allow(clippy::mutable_key_type)]
    let changes = edit.changes.unwrap_or_default();
    assert_eq!(
        changes.values().map(Vec::len).sum::<usize>(),
        2,
        "{changes:?}"
    );

    // Completion at the start of a statement offers the program's names; a class's members after `c.`.
    let (text, pos) = at("def add(a, b):\n    return a + b\n\nc = add(1, 2)\nad|\n");
    s.client.did_change(&file, &text);
    let id = s.client.completion(&file, pos, None);
    let items = match LspClient::parse::<req::Completion>(s.answer(id)).unwrap() {
        Some(lt::CompletionResponse::Array(a)) => a,
        Some(lt::CompletionResponse::List(l)) => l.items,
        None => Vec::new(),
    };
    assert!(
        items.iter().any(|i| i.label == "add"),
        "{:?}",
        items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );
    s.client.did_change(&file, SOURCE);

    // Document symbols, workspace symbols, folding, inlay hints, selection.
    let id = s.client.document_symbols(&file);
    let syms = serde_json::to_string(&s.answer(id)).unwrap();
    for name in ["Control", "Counter", "add", "caption", "Click"] {
        assert!(
            syms.contains(&format!("\"name\":\"{name}\"")),
            "{name} in {syms}"
        );
    }
    let id = s.client.workspace_symbols("Counter");
    assert!(
        serde_json::to_string(&s.answer(id))
            .unwrap()
            .contains("Counter")
    );
    let id = s.client.folding_ranges(&file);
    let folds = s.answer(id);
    assert!(folds.as_array().is_some_and(|a| a.len() >= 3), "{folds}");
    let id = s.client.inlay_hints(
        &file,
        final_forge::lsp::CharRange::new(CharPos::new(0, 0), CharPos::new(30, 0)),
    );
    let hints = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(hints.contains("\"a:\""), "parameter name hints: {hints}");

    // Semantic tokens decode with the server's legend (it adds `event`).
    let id = s.client.semantic_tokens_full(&file);
    let tokens = LspClient::parse::<req::SemanticTokensFullRequest>(s.answer(id))
        .unwrap()
        .unwrap();
    let lt::SemanticTokensResult::Tokens(tokens) = tokens else {
        panic!("tokens")
    };
    let decoded = s.client.decode_semantic_tokens(&file, &tokens);
    let is = |name: &str| decoded.tokens.iter().any(|t| decoded.type_name(t) == name);
    assert!(is("class") && is("function"), "{decoded:?}");
    assert!(is("event"), "the Click event: {decoded:?}");

    // Formatting an untidy document, call hierarchy, code actions.
    let messy = "def add( a,b ):\n    return a+b\n";
    s.client.did_change(&file, messy);
    let id = s.client.formatting(&file, 4, true);
    let edits = LspClient::parse::<req::Formatting>(s.answer(id))
        .unwrap()
        .unwrap_or_default();
    assert!(
        edits.iter().any(|e| e.new_text.contains("def add(a, b):")),
        "{edits:?}"
    );
    s.client.did_change(&file, SOURCE);
    let id = s.client.request_raw("textDocument/prepareCallHierarchy", serde_json::json!({ "textDocument": { "uri": final_forge::lsp::path_to_uri(&file).as_str() }, "position": { "line": line_of(SOURCE, "def add"), "character": 5 } }));
    assert!(
        serde_json::to_string(&s.answer(id))
            .unwrap()
            .contains("add")
    );
    let line = line_of(SOURCE, "undefined_name");
    let range = final_forge::lsp::CharRange::new(CharPos::new(line, 6), CharPos::new(line, 20));
    let id = s.client.code_actions(
        &file,
        range,
        s.diagnostics.get(&file).cloned().unwrap_or_default(),
    );
    let actions = LspClient::parse::<req::CodeActionRequest>(s.answer(id))
        .unwrap()
        .unwrap_or_default();
    eprintln!("code actions on the unresolved name: {}", actions.len());

    // The capabilities the IDE relies on are on offer.
    assert!(
        caps.call_hierarchy_provider.is_some()
            && caps.signature_help_provider.is_some()
            && caps.workspace_symbol_provider.is_some()
            && caps.rename_provider.is_some()
            && caps.semantic_tokens_provider.is_some()
            && caps.inlay_hint_provider.is_some()
    );

    // craw/project lists the modules and the tests.
    let id = s.client.request_raw("craw/project", serde_json::json!({}));
    let project = s.answer(id);
    assert_eq!(project["modules"][0]["module"], "main", "{project}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn a_form_is_checked_as_a_form() {
    final_forge::register_languages();
    require_tools(&[Mode::Lsp]);
    let dir = scratch("form");
    let code = dir.join("main.craw");
    let form = dir.join("main.crawform");
    let mut s = Server::start(&dir);
    s.open(&code, "component Form:\n    published property title = \"\"\ncomponent Button:\n    published property caption = \"\"\n    event Click(sender)\ndef ok_click(sender):\n    print(sender)\n");
    s.open(&form, "object MainForm: Form\n    title = \"Demo\"\n    object Ok: Button\n        caption = \"OK\"\n        on Click = ok_click\n");
    let d = s.diagnostics_of(&form);
    assert!(
        d.is_empty(),
        "a good form has no diagnostics (and no code ones): {d:?}"
    );
    // An unknown class, an unknown property and a missing handler.
    std::fs::write(&form, "").unwrap();
    s.client.did_change(&form, "object MainForm: Form\n    colour = 1\n    object Ok: Buton\n    object Go: Button\n        on Click = missing\n");
    let end = Instant::now() + Duration::from_secs(10);
    let mut d = Vec::new();
    while Instant::now() < end {
        s.pump();
        d = s.diagnostics.get(&form).cloned().unwrap_or_default();
        if d.len() >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = d
        .iter()
        .map(|d| d.message.clone())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(
        text.contains("Buton") && text.contains("colour") && text.contains("missing"),
        "{text}"
    );
    assert!(
        d.iter()
            .all(|d| matches!(&d.code, Some(lt::NumberOrString::String(c)) if c.starts_with('F'))),
        "form codes: {d:?}"
    );
    // Code features do not answer on a form.
    let id = s.client.semantic_tokens_full(&form);
    assert!(s.answer(id).is_null());
    // craw/formParse gives the component tree the IDE lists, and a handler stub.
    let id = s.client.request_raw("craw/formParse", serde_json::json!({ "textDocument": { "uri": final_forge::lsp::path_to_uri(&form).as_str() } }));
    let parsed = s.answer(id);
    let rows = craw_feature::outline_rows(&parsed["form"]);
    assert_eq!(rows[0].0, "MainForm: Form");
    assert!(
        rows.iter()
            .any(|(t, _)| t.trim_start().starts_with("Go: Button  [on Click=missing]")),
        "{rows:?}"
    );
    let id = s.client.request_raw("craw/formHandlerStub", serde_json::json!({ "textDocument": { "uri": final_forge::lsp::path_to_uri(&form).as_str() }, "path": ["MainForm", "Go"], "event": "Click" }));
    let stub = s.answer(id);
    assert_eq!(stub["handler"], "missing");
    assert!(
        stub["stub"]
            .as_str()
            .is_some_and(|t| t.contains("def missing(sender)")),
        "{stub}"
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

fn new_ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    (app, ide)
}

fn output_has(app: &App, ide: Handle<Ide>, text: &str) -> bool {
    app[ide]
        .output
        .is_some_and(|lb| app[lb].items().iter().any(|r| r.contains(text)))
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn the_ide_gives_craw_files_a_language_server() {
    final_forge::register_languages();
    require_tools(&[Mode::Lsp]);
    let dir = scratch("ide");
    let main = Craw.create_from_template("craw_components", &dir).unwrap();
    std::fs::write(
        dir.join("src").join("bad.craw"),
        "x = undefined_name + 1\nprint(x)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src").join("bad.crawform"),
        "object F: Form\n    object B: NoSuchClass\n",
    )
    .unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let bad = dir.join("src").join("bad.craw");
    let bad_form = dir.join("src").join("bad.crawform");
    for f in [&main, &bad, &bad_form] {
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, f, None))
                .unwrap()
        );
    }
    let editor = app[ide].editor_of(&bad).unwrap();
    pump_until(&mut app, 60, "Craw diagnostics", |app| {
        app[editor]
            .diagnostics()
            .iter()
            .any(|d| d.message.contains("undefined_name"))
    });
    assert_eq!(app[editor].diagnostics()[0].range.start.line, 0);
    // A form opens in the designer (not in a text editor); its diagnostics from craw lsp are the ones the surface shows.
    let _ = &bad_form;
    pump_until(&mut app, 60, "the form's diagnostics", |_| {
        final_forge::designer::ide::craw_forms::current_diagnostics()
            .iter()
            .any(|d| d.message.contains("NoSuchClass"))
    });
    let problems = app[ide].problems.unwrap();
    pump_until(&mut app, 10, "the Problems rows", |app| {
        app[problems].items().iter().any(|r| r.contains("bad.craw"))
    });

    // Completion: typing a name's start offers the program's variable.
    let code_editor = app[ide].editor_of(&main).unwrap();
    app.with_taken_as::<CodeEdit, _>(code_editor, |app, e| {
        let n = e.line_count();
        e.set_caret(TextPos::new(n, 0), false);
        e.insert_text(app, "\nfo");
    });
    let end = app[code_editor].line_count() - 1;
    app.with_taken_as::<CodeEdit, _>(code_editor, |app, e| {
        e.set_caret(TextPos::new(end, 2), false);
        let mut args = ccl::extra::CompletionRequestArgs {
            pos: TextPos::new(end, 2),
            trigger: None,
            manual: true,
        };
        ccl::fire!(e.on_completion_request, app, e, &mut args);
    });
    pump_until(&mut app, 30, "completions", |app| {
        app[code_editor].completion_visible()
    });
    assert!(
        app[code_editor]
            .completion_labels()
            .iter()
            .any(|l| l == "form"),
        "{:?}",
        app[code_editor].completion_labels()
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn run_without_compiling_uses_the_interpreter() {
    final_forge::register_languages();
    require_tools(&[Mode::Repl]);
    let dir = scratch("interp");
    let main = Craw.create_from_template("craw_components", &dir).unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(
            app,
            IdeCommand::Ext(ExtCommand(craw_feature::RUN_INTERPRETED)),
        )
    });
    pump_until(&mut app, 30, "the program's output", |app| {
        output_has(app, ide, "clicked: OK") && output_has(app, ide, "Demo 1")
    });
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn f9_compiles_a_craw_project_and_runs_it() {
    final_forge::register_languages();
    require_craw_and_rustc();
    let dir = scratch("build");
    let main = Craw.create_from_template("craw_console", &dir).unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.set_build_config(app, "release");
    });
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    pump_until(&mut app, 300, "the compiled program's output", |app| {
        output_has(app, ide, "Hello, Craw!")
    });
    assert!(
        output_has(&app, ide, "squared norms: [5, 25, 25]"),
        "{:?}",
        app[ide].output.map(|lb| app[lb]
            .items()
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>())
    );
    assert!(craw_lang::program_of(&main).is_file());

    // A syntax error is a compiler message on its line (Messages, Problems).
    std::fs::write(&main, "x = 1 +\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    // (The status line is not waited on: the file watcher's "Reloaded ..." may replace it.)
    pump_until(&mut app, 120, "the failed build", |app| {
        !app[ide].building
            && app[ide]
                .build_messages
                .iter()
                .flatten()
                .any(|m| m.is_error())
    });
    assert!(
        app[ide]
            .build_messages
            .iter()
            .flatten()
            .any(|m| m.is_error()
                && m.line == 1
                && m.file.as_deref().is_some_and(|f| f.ends_with("main.craw"))),
        "{:?}",
        app[ide].build_messages
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn build_makes_the_library_of_a_shared_library_project_and_does_not_run_it() {
    final_forge::register_languages();
    require_craw_and_rustc();
    let dir = scratch("shared_library");
    let main = Craw
        .create_from_template("craw_shared_library", &dir)
        .unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.set_build_config(app, "release");
    });
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    let library = dir.join("dist").join(if cfg!(windows) {
        "mathlib.dll"
    } else {
        "libmathlib.so"
    });
    pump_until(&mut app, 600, "the library", |app| {
        !app[ide].building && library.is_file()
    });
    assert!(
        !app[ide]
            .build_messages
            .iter()
            .flatten()
            .any(|m| m.is_error()),
        "{:?}",
        app[ide].build_messages
    );
    // Both examples got a copy.
    for example in ["examples/c", "examples/python"] {
        assert!(
            dir.join(example)
                .join(library.file_name().unwrap())
                .is_file(),
            "{example}"
        );
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn build_makes_the_module_of_a_python_extension_project_and_does_not_run_it() {
    final_forge::register_languages();
    require_craw_and_rustc();
    let dir = scratch("python_extension");
    let main = Craw
        .create_from_template("craw_python_extension_pyo3", &dir)
        .unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.set_build_config(app, "release");
    });
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    let library = dir.join("dist").join(if cfg!(windows) {
        "craw_ext.pyd"
    } else {
        "craw_ext.so"
    });
    pump_until(&mut app, 600, "the module", |app| {
        !app[ide].building && library.is_file()
    });
    assert!(
        !app[ide]
            .build_messages
            .iter()
            .flatten()
            .any(|m| m.is_error()),
        "{:?}",
        app[ide].build_messages
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn a_breakpoint_stops_the_program_under_craw_dap() {
    final_forge::register_languages();
    require_tools(&[Mode::Dap]);
    let dir = scratch("dap");
    let main = Craw.create_from_template("craw_console", &dir).unwrap();
    let text = std::fs::read_to_string(&main).unwrap();
    let stop = text
        .lines()
        .position(|l| l.starts_with("squares = "))
        .unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(stop, 0))
        ))
        .unwrap()
    );
    let with = |app: &mut App, f: &mut dyn FnMut(&mut DebugFeature, &mut Ide, &mut App)| {
        features::with_feature::<DebugFeature, _>(app, ide.id(), |d, i, a| f(d, i, a)).unwrap();
    };
    with(&mut app, &mut |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, stop)
    });
    let language: &'static dyn Language = &Craw;
    with(&mut app, &mut |f, ide, app| {
        f.launch_program(ide, app, &main, &dir.join("src"), language, None)
    });
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        app.pump(2);
        with(&mut app, &mut |f, ide, app| f.poll(ide, app));
        let f = app[ide].feature::<DebugFeature>().unwrap();
        if f.phase == Phase::Paused && f.frames.first().is_some_and(|fr| fr.line == stop + 1) {
            break;
        }
        assert!(
            Instant::now() < end,
            "no stop; phase {:?}; status {:?}; frames {:?}; console {:?}",
            f.phase,
            app[ide].last_message,
            f.frames.iter().take(2).collect::<Vec<_>>(),
            f.console_lines(&app)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    // The variables come in separate round trips after the frames do: wait for them.
    let end = Instant::now() + Duration::from_secs(10);
    let rows = loop {
        app.pump(2);
        with(&mut app, &mut |f, ide, app| f.poll(ide, app));
        let f = app[ide].feature::<DebugFeature>().unwrap();
        let rows: Vec<String> = f.locals_rows(&app).into_iter().map(|(_, t)| t).collect();
        if rows.iter().any(|r| r.starts_with("points")) || Instant::now() > end {
            break rows;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert!(
        rows.iter().any(|r| r.starts_with("points")),
        "the program's variables in Locals: {rows:?}; status {:?}; console {:?}",
        app[ide].last_message,
        f.console_lines(&app)
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A program that fails three calls deep (the report is checked in full).
const FAILING_MAIN: &str = "def third(xs):\n    return xs[5]\n\ndef outer(xs):\n    y = third(xs)\n    return y\n\nnums = [1, 2, 3]\nprint(\"start\")\nr = outer(nums)\n";

/// A project whose entry file is [`FAILING_MAIN`].
fn failing_project(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let main = Craw.create_from_template("craw_console", &dir).unwrap();
    std::fs::write(&main, FAILING_MAIN).unwrap();
    (dir, main)
}

/// What a runtime error of [`FAILING_MAIN`] leaves in the IDE: Messages rows
/// with the file, line and column of the error and of each stack frame, the
/// editor on the line with the message inline and as a squiggle.
fn assert_runtime_error_shown(app: &mut App, ide: Handle<Ide>, main: &Path) {
    pump_until(app, 60, "the process to exit", |app| {
        output_has(app, ide, "Process exited with code 1")
    });
    let app: &App = &*app;
    let msgs: Vec<_> = app[ide].build_messages.iter().flatten().cloned().collect();
    let e = msgs
        .iter()
        .find(|m| m.is_error())
        .unwrap_or_else(|| panic!("no error message: {msgs:?}"));
    assert_eq!((e.line, e.column), (2, 14), "{e:?}");
    assert!(
        e.text
            .starts_with("IndexError: list index out of range (index 5, length 3)"),
        "{}",
        e.text
    );
    assert!(
        e.file.as_deref().is_some_and(|f| lang::same_file(f, main)),
        "{:?}",
        e.file
    );
    // The stack: one note per caller, at the call.
    let notes: Vec<(String, usize, usize)> = msgs
        .iter()
        .filter(|m| m.level == "note")
        .map(|m| (m.text.clone(), m.line, m.column))
        .collect();
    assert_eq!(
        notes,
        [
            ("at outer".to_string(), 5, 9),
            ("at <module>".to_string(), 10, 5)
        ],
        "{msgs:?}"
    );
    let rows: Vec<String> = app[ide]
        .messages
        .map(|lb| app[lb].items().iter().map(|r| r.to_string()).collect())
        .unwrap_or_default();
    assert!(
        rows.iter()
            .any(|r| r.starts_with("[Craw Error] main.craw(2,14): IndexError")),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r.contains("at outer") && r.contains("main.craw(5,9)")),
        "{rows:?}"
    );
    // The editor is on the error line, with the message inline and a squiggle.
    let editor = app[ide]
        .editor_of(main)
        .expect("the file is open at the error");
    assert_eq!((app[editor].caret().line, app[editor].caret().col), (1, 13));
    let marks = app[ide]
        .decorations_of(app, main, craw_feature::RUN_ERROR_LAYER)
        .expect("error marks");
    assert!(
        marks
            .ghost
            .iter()
            .any(|g| g.line == 1 && g.text.contains("IndexError")),
        "{marks:?}"
    );
    assert!(marks.backgrounds.iter().any(|b| b.line == 1));
    // The squiggle is kept only until the language server next publishes the
    // file's diagnostics, which replaces them: when it is there, it is right.
    for d in app[editor]
        .diagnostics()
        .iter()
        .filter(|d| d.source.as_deref() == Some("craw run"))
    {
        assert_eq!(d.range.start, TextPos::new(1, 13));
        assert!(d.message.contains("IndexError"), "{d:?}");
    }
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn a_runtime_error_in_the_interpreter_reaches_messages_and_the_editor() {
    final_forge::register_languages();
    require_tools(&[Mode::Repl]);
    let (dir, main) = failing_project("rt-interp");
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(
            app,
            IdeCommand::Ext(ExtCommand(craw_feature::RUN_INTERPRETED)),
        )
    });
    assert_runtime_error_shown(&mut app, ide, &main);
    assert!(
        output_has(&app, ide, "start"),
        "the output printed before the error is kept"
    );
    // The report is in the Output pane too, with the stack.
    assert!(output_has(&app, ide, "  at third (") && output_has(&app, ide, "  at <module> ("));
    // Another run replaces the marks of the last one: one squiggle, not two.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(
            app,
            IdeCommand::Ext(ExtCommand(craw_feature::RUN_INTERPRETED)),
        )
    });
    pump_until(&mut app, 60, "the second run", |app| {
        app[ide].output.is_some_and(|lb| {
            app[lb]
                .items()
                .iter()
                .filter(|r| r.contains("Process exited with code 1"))
                .count()
                >= 1
        }) && output_has(app, ide, "start")
    });
    let editor = app[ide].editor_of(&main).unwrap();
    pump_until(&mut app, 30, "the marks", |app| {
        app[ide]
            .decorations_of(app, &main, craw_feature::RUN_ERROR_LAYER)
            .is_some()
    });
    let squiggles = app[editor]
        .diagnostics()
        .iter()
        .filter(|d| d.source.as_deref() == Some("craw run"))
        .count();
    assert!(squiggles <= 1, "{:?}", app[editor].diagnostics());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn a_runtime_error_in_a_compiled_run_reaches_messages_and_the_editor() {
    final_forge::register_languages();
    require_craw_and_rustc();
    let (dir, main) = failing_project("rt-compiled");
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    assert_runtime_error_shown(&mut app, ide, &main);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: the Craw tools and rustc"]
fn an_uncaught_error_stops_the_debugger_with_the_stack() {
    final_forge::register_languages();
    require_tools(&[Mode::Dap]);
    let (dir, main) = failing_project("rt-dap");
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    let with = |app: &mut App, f: &mut dyn FnMut(&mut DebugFeature, &mut Ide, &mut App)| {
        features::with_feature::<DebugFeature, _>(app, ide.id(), |d, i, a| f(d, i, a)).unwrap();
    };
    let language: &'static dyn Language = &Craw;
    with(&mut app, &mut |f, ide, app| {
        f.launch_program(ide, app, &main, &dir.join("src"), language, None)
    });
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        app.pump(2);
        with(&mut app, &mut |f, ide, app| f.poll(ide, app));
        let f = app[ide].feature::<DebugFeature>().unwrap();
        // The IDE words an interpreter error stop as a panic.
        if f.phase == Phase::Paused
            && matches!(f.stop_reason.as_str(), "exception" | "panic")
            && f.frames.len() >= 3
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "no exception stop; phase {:?}; reason {:?}; status {:?}; frames {:?}",
            f.phase,
            f.stop_reason,
            app[ide].last_message,
            f.frames.iter().take(3).collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let f = app[ide].feature::<DebugFeature>().unwrap();
    let frames: Vec<(String, usize, usize)> = f
        .frames
        .iter()
        .map(|fr| (fr.name.clone(), fr.line, fr.column))
        .collect();
    assert_eq!(
        frames,
        [
            ("third".to_string(), 2, 14),
            ("outer".to_string(), 5, 9),
            ("<module>".to_string(), 10, 5)
        ]
    );
    assert!(f.frames.iter().all(|fr| {
        fr.path
            .as_deref()
            .is_some_and(|p| lang::same_file(p, &main))
    }));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn craws_tools_are_located_like_the_other_languages() {
    final_forge::register_languages();
    let craw = lang::by_id("craw").unwrap();
    let tc = craw.toolchain().unwrap();
    assert_eq!(tc.program(), "craw");
    assert!(
        craw.server()
            .unwrap()
            .command(&ToolPaths {
                toolchain: "rs-no-such-craw-xyz".into(),
                server: String::new()
            })
            .is_none()
    );
    assert!(tc.install_hint().contains("craw"));
}

/// The Android templates' forms are clean forms for the real craw lsp (every class, property and handler
/// exists: `ui` has the Material classes), the class catalog the designer's palette is built from has them,
/// and the designer's projection of a form (the text the surface loads) keeps the Material classes.
#[test]
#[ignore = "external: the Craw tools and rustc"]
fn the_android_template_forms_are_clean_forms() {
    final_forge::register_languages();
    require_tools(&[Mode::Lsp]);
    for (key, shell) in [
        ("craw_android_app", "Main.crawform"),
        ("craw_android_gallery", "Shell.crawform"),
    ] {
        let dir = scratch(&format!("android-{key}"));
        Craw.create_from_template(key, &dir).unwrap();
        let mut s = Server::start(&dir);
        let code = std::fs::read_to_string(dir.join("main.craw")).unwrap();
        s.open(&dir.join("main.craw"), &code);
        let mut forms: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "crawform"))
            .collect();
        forms.sort();
        assert!(
            forms
                .iter()
                .any(|f| f.file_name().is_some_and(|n| n == shell))
        );
        for f in &forms {
            let text = std::fs::read_to_string(f).unwrap();
            s.open(f, &text);
            let d = s.diagnostics_of(f);
            let msgs: Vec<String> = d
                .iter()
                .filter(|d| d.severity != Some(lt::DiagnosticSeverity::HINT))
                .map(|d| d.message.clone())
                .collect();
            // The Rust gallery's forms name handlers the gallery's main.craw defines; a form's own handlers must exist.
            assert!(msgs.is_empty(), "{key}: {}: {msgs:?}", f.display());
        }
        let form = dir.join(shell);
        let id = s.client.request_raw("craw/formClasses", serde_json::json!({ "textDocument": { "uri": final_forge::lsp::path_to_uri(&form).as_str() } }));
        let classes = s.answer(id);
        let names: Vec<String> = classes["classes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["name"].as_str().map(String::from))
            .collect();
        for n in [
            "MdAppBar",
            "MdNavBar",
            "MdCard",
            "MdButton",
            "MdSwitch",
            "MdTextField",
            "MdListTile",
            "MdSlider",
            "MdSegmented",
            "MdFab",
        ] {
            assert!(
                names.iter().any(|c| c == n),
                "{key}: the class catalog has {n}"
            );
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// The Control Gallery's forms and its main.craw are clean for the real craw lsp: every class and property the forms
/// name exists, and every handler is defined (main.craw has the functions the forms name).
#[test]
#[ignore = "external: the Craw tools and rustc"]
fn the_control_gallery_forms_are_clean_forms() {
    final_forge::register_languages();
    require_tools(&[Mode::Lsp]);
    let dir = scratch("control-gallery");
    Craw.create_from_template("craw_control_gallery", &dir)
        .unwrap();
    let mut s = Server::start(&dir);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e == "crawform" || e == "craw")
        })
        .collect();
    files.sort();
    assert_eq!(
        files
            .iter()
            .filter(|f| f.extension().is_some_and(|e| e == "crawform"))
            .count(),
        30
    );
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        s.open(f, &text);
        let msgs: Vec<String> = s
            .diagnostics_of(f)
            .iter()
            .filter(|d| d.severity != Some(lt::DiagnosticSeverity::HINT))
            .map(|d| d.message.clone())
            .collect();
        assert!(msgs.is_empty(), "{}: {msgs:?}", f.display());
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
