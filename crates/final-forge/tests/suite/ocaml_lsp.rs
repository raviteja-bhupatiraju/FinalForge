//! OCaml as the IDE has it, with the real opam toolchain: ocamllsp answering the requests the editor makes (hover
//! with types, definition, completion with documentation, diagnostics, code actions Destruct and Construct, code
//! lenses, inlay hints, formatting, and its custom requests), the build (`dune build`) and its messages read from the
//! compiler's real output, and `dune test` read into the Test Explorer's results.
//!
//! The tools are found like the IDE finds them (`lang::ocaml::find_tool`: the project's `_opam`, the environment of
//! `opam env`, the PATH).  Where one is missing a test says so and does nothing.  No display is needed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use final_forge::designer::build::BuildEvent;
use final_forge::lang::ocaml as ocamllang;
use final_forge::lang::testing::TestEvent;
use final_forge::lang::{self, ToolPaths};
use final_forge::lsp::{CharPos, CharRange, LspClient, LspEvent};
use final_forge::testing::TestStatus;
use final_forge::testing::runner::{self, RunReport};
use serde_json::{Value, json};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-ml-{name}-{}", std::process::id()))
        .join("project1");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn require(dir: &Path, what: &[&str]) {
    for t in what {
        assert!(
            ocamllang::find_tool(t, dir, "").is_some(),
            "{t} is installed"
        );
    }
}

fn uri(p: &Path) -> String {
    final_forge::lsp::path_to_uri(p).to_string()
}

/// A running ocamllsp on a project, started the way the IDE starts it.
struct Ocamllsp {
    client: LspClient,
    diagnostics: HashMap<PathBuf, Vec<lsp_types::Diagnostic>>,
    messages: Vec<String>,
}

impl Ocamllsp {
    fn start(dir: &Path) -> Option<Ocamllsp> {
        let ml = lang::by_id("ocaml").unwrap();
        let server = ml.server().unwrap();
        let (program, args) = server.command_for(&ToolPaths::default(), dir)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let client = LspClient::start(
            &program,
            &args,
            dir,
            server.settings_for(&ToolPaths::default(), dir),
            Box::new(|| {}),
        )
        .unwrap();
        let mut s = Ocamllsp {
            client,
            diagnostics: HashMap::new(),
            messages: Vec::new(),
        };
        let settings = server.settings_for(&ToolPaths::default(), dir);
        assert!(
            server.push_configuration(),
            "ocamllsp takes its settings by didChangeConfiguration"
        );
        let deadline = Instant::now() + Duration::from_secs(120);
        while !s.client.is_ready() {
            assert!(Instant::now() < deadline, "ocamllsp did not become ready");
            s.pump();
            std::thread::sleep(Duration::from_millis(20));
        }
        // What the IDE does when the server is ready.
        s.client
            .notify::<lsp_types::notification::DidChangeConfiguration>(
                lsp_types::DidChangeConfigurationParams {
                    settings: settings.configuration,
                },
            );
        Some(s)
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
                LspEvent::Message { text, .. } => self.messages.push(text),
                other => others.push(other),
            }
        }
        others
    }

    fn answer(&mut self, id: final_forge::lsp::RequestId) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            for e in self.pump() {
                if let LspEvent::Response { id: i, result, .. } = e
                    && i == id
                {
                    return result.map_err(|e| format!("{e:?}"));
                }
            }
            assert!(Instant::now() < deadline, "no answer from ocamllsp");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn raw(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.client.request_raw(method, params);
        self.answer(id)
    }

    fn open(&mut self, file: &Path, text: &str) {
        let id = final_forge::lang::ocaml::language_id_of(file);
        self.client.did_open(file, id, text);
    }

    /// Waits until diagnostics for `file` satisfy `ok` (or 40 s).
    fn wait_diagnostics(
        &mut self,
        file: &Path,
        ok: impl Fn(&[lsp_types::Diagnostic]) -> bool,
    ) -> Vec<lsp_types::Diagnostic> {
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            self.pump();
            if let Some(d) = self.diagnostics.get(file).filter(|d| ok(d)) {
                return d.clone();
            }
            if Instant::now() > deadline {
                return self.diagnostics.get(file).cloned().unwrap_or_default();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn text_of(v: &Value) -> String {
    v.to_string()
}

#[test]
#[ignore = "external: ocamllsp+dune"]
fn ocamllsp_serves_an_ocaml_project_the_way_the_ide_asks() {
    final_forge::register_languages();
    let ml = lang::by_id("ocaml").unwrap();
    let dir = scratch("console");
    require(&dir, &["dune", "ocamllsp", "ocamlfind"]);
    let main = ml.create_from_template("ocaml_console", &dir).unwrap();
    let lib = dir.join("src").join("project1_lib.ml");
    // The IDE builds a project that was never built once, before ocamllsp is asked about its libraries.
    let dune = ocamllang::find_tool("dune", &dir, "").unwrap();
    let built = std::process::Command::new(&dune)
        .arg("build")
        .current_dir(&dir)
        .envs(ocamllang::tool_env(&dir))
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let mut s = Ocamllsp::start(&dir).expect("ocamllsp starts");
    let mut report: Vec<String> = Vec::new();
    let mut check = |name: &str, ok: bool, detail: String| {
        report.push(format!(
            "{} {name}: {detail}",
            if ok { "ok  " } else { "FAIL" }
        ));
    };
    let caps = s.client.capabilities().cloned().unwrap();
    check(
        "capabilities",
        caps.hover_provider.is_some()
            && caps.completion_provider.is_some()
            && caps.code_lens_provider.is_some()
            && caps.inlay_hint_provider.is_some(),
        "hover, completion, code lens, inlay hints".into(),
    );

    // A program that uses the library: hover, definition, completion with documentation.
    let src =
        "let () = print_endline (Project1_lib.greeting \"x\")\n\nlet n : int = Project1_lib.\n";
    s.open(&main, src);
    s.open(&lib, &std::fs::read_to_string(&lib).unwrap());
    // XCUT-17: ask again until the server knows the type (10 s at most) instead of sleeping.
    let hover_params = json!({ "textDocument": { "uri": uri(&main) }, "position": { "line": 0, "character": 38 } });
    let hover_by = std::time::Instant::now() + Duration::from_secs(10);
    let mut hover = s
        .raw("textDocument/hover", hover_params.clone())
        .unwrap_or_default();
    while !text_of(&hover).contains("string -> string") && std::time::Instant::now() < hover_by {
        std::thread::sleep(Duration::from_millis(100));
        hover = s
            .raw("textDocument/hover", hover_params.clone())
            .unwrap_or_default();
    }
    check(
        "hover shows the type",
        text_of(&hover).contains("string -> string"),
        text_of(&hover),
    );
    let def = s.raw("textDocument/definition", json!({ "textDocument": { "uri": uri(&main) }, "position": { "line": 0, "character": 38 } })).unwrap_or_default();
    check(
        "definition is in the library",
        text_of(&def).contains("project1_lib.ml"),
        text_of(&def),
    );
    let comp = s.raw("textDocument/completion", json!({ "textDocument": { "uri": uri(&main) }, "position": { "line": 2, "character": 27 } })).unwrap_or_default();
    check(
        "completion offers greeting",
        text_of(&comp).contains("greeting"),
        format!("{} bytes", text_of(&comp).len()),
    );
    let lens = s
        .raw(
            "textDocument/codeLens",
            json!({ "textDocument": { "uri": uri(&lib) } }),
        )
        .unwrap_or_default();
    check(
        "code lens has the signature",
        text_of(&lens).contains("string -> string"),
        text_of(&lens),
    );
    let inlay = s.raw("textDocument/inlayHint", json!({ "textDocument": { "uri": uri(&main) }, "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 3, "character": 0 } } })).unwrap_or_default();
    check("inlay hints answer", inlay.is_array(), text_of(&inlay));
    let tokens = s
        .raw(
            "textDocument/semanticTokens/full",
            json!({ "textDocument": { "uri": uri(&lib) } }),
        )
        .unwrap_or_default();
    check(
        "semantic tokens",
        tokens["data"].as_array().is_some_and(|d| !d.is_empty()),
        format!("{} numbers", tokens["data"].as_array().map_or(0, Vec::len)),
    );
    let te = s.raw("ocamllsp/typeEnclosing", json!({ "uri": uri(&main), "at": { "line": 0, "character": 38 }, "index": 0, "verbosity": 0 })).unwrap_or_default();
    check(
        "type enclosing",
        te["type"].as_str().is_some_and(|t| t.contains("string")),
        text_of(&te),
    );

    // An error: a diagnostic with the right place.
    let broken = "let x : int = \"no\"\n";
    s.client.did_change(&main, broken);
    let d = s.wait_diagnostics(&main, |d| {
        d.iter()
            .any(|x| x.message.contains("This expression has type"))
    });
    check(
        "diagnostic for a type error",
        d.iter()
            .any(|x| x.message.contains("string") && x.range.start.line == 0),
        format!(
            "{:?}",
            d.iter()
                .map(|x| (&x.message, x.range.start.character))
                .collect::<Vec<_>>()
        ),
    );

    // Destruct (case split) and Construct (fill a hole) are code actions.
    let src2 = "type t = A | B of int\n\nlet f (x : t) : int =\n  match x with\n  | A -> 0\n\nlet h : int list = _\n";
    s.client.did_change(&main, src2);
    std::thread::sleep(Duration::from_millis(1500));
    let acts = s.raw("textDocument/codeAction", json!({ "textDocument": { "uri": uri(&main) }, "range": { "start": { "line": 3, "character": 8 }, "end": { "line": 3, "character": 8 } }, "context": { "diagnostics": [], "only": ["destruct (enumerate cases)", "quickfix", "refactor"] } })).unwrap_or_default();
    check(
        "destruct is offered on a match",
        text_of(&acts).to_lowercase().contains("destruct")
            || text_of(&acts).contains("missing cases"),
        text_of(&acts).chars().take(300).collect(),
    );
    let holes = s.raw("textDocument/codeAction", json!({ "textDocument": { "uri": uri(&main) }, "range": { "start": { "line": 6, "character": 19 }, "end": { "line": 6, "character": 20 } }, "context": { "diagnostics": [], "only": ["construct"] } })).unwrap_or_default();
    check(
        "construct is offered on a typed hole",
        text_of(&holes).to_lowercase().contains("construct"),
        text_of(&holes).chars().take(300).collect(),
    );
    let jump = s.raw("ocamllsp/jumpToTypedHole", json!({ "uri": uri(&main), "position": { "line": 0, "character": 0 }, "direction": "next" })).unwrap_or_default();
    check(
        "next typed hole",
        jump["start"]["line"] == json!(6),
        text_of(&jump),
    );

    // Switch .ml <-> .mli and the generated interface.
    let sw = s
        .raw("ocamllsp/switchImplIntf", json!([uri(&lib)]))
        .unwrap_or_default();
    check(
        "switch goes to the .mli",
        text_of(&sw).contains("project1_lib.mli") || text_of(&sw).contains(".mli"),
        text_of(&sw),
    );
    let infer = s
        .raw("ocamllsp/inferIntf", json!([uri(&lib)]))
        .unwrap_or_default();
    check(
        "inferred interface",
        infer
            .as_str()
            .is_some_and(|t| t.contains("val greeting : string -> string")),
        text_of(&infer),
    );

    // Formatting (the template has a .ocamlformat).
    s.client.did_change(
        &lib,
        "let   greeting   name =   Printf.sprintf \"Hello, %s!\"   name\n",
    );
    let fmt = s.raw("textDocument/formatting", json!({ "textDocument": { "uri": uri(&lib) }, "options": { "tabSize": 2, "insertSpaces": true } }));
    check(
        "formatting answers",
        fmt.as_ref().is_ok_and(|v| v.is_array()),
        format!("{fmt:?}").chars().take(300).collect(),
    );
    s.client.shutdown();
    let failed: Vec<&String> = report.iter().filter(|l| l.starts_with("FAIL")).collect();
    eprintln!("{}", report.join("\n"));
    assert!(
        failed.is_empty(),
        "{}",
        failed
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let _ = (
        CharPos::new(0, 0),
        CharRange::new(CharPos::new(0, 0), CharPos::new(0, 0)),
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: dune"]
fn a_build_error_is_a_message_with_its_place_and_a_good_build_makes_the_program() {
    final_forge::register_languages();
    let ml = lang::by_id("ocaml").unwrap();
    let dir = scratch("build");
    require(&dir, &["dune", "ocamlfind"]);
    ml.create_from_template("ocaml_console", &dir).unwrap();
    let dune = ocamllang::find_tool("dune", &dir, "").unwrap();
    let run = |dir: &Path| -> (Vec<final_forge::lang::BuildMessage>, bool, Option<PathBuf>) {
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let e2 = events.clone();
        let job = ml
            .build(
                dir,
                "dev",
                &dune,
                Box::new(move |ev| e2.lock().unwrap().push(ev)),
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            if events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, BuildEvent::Finished { .. }))
            {
                break;
            }
            assert!(Instant::now() < deadline, "the build did not finish");
            std::thread::sleep(Duration::from_millis(50));
        }
        drop(job);
        let evs = events.lock().unwrap();
        let msgs = evs
            .iter()
            .filter_map(|e| {
                if let BuildEvent::Message(m) = e {
                    Some(m.clone())
                } else {
                    None
                }
            })
            .collect();
        let (ok, exe) = evs
            .iter()
            .find_map(|e| {
                if let BuildEvent::Finished {
                    success,
                    executable,
                    ..
                } = e
                {
                    Some((*success, executable.clone()))
                } else {
                    None
                }
            })
            .unwrap();
        (msgs, ok, exe)
    };
    let (msgs, ok, exe) = run(&dir);
    assert!(ok && msgs.is_empty(), "a fresh project builds: {msgs:?}");
    let exe = exe.expect("the program");
    assert!(exe.is_file(), "{} exists", exe.display());
    let out = std::process::Command::new(&exe)
        .arg("Ada")
        .envs(ocamllang::tool_env(&dir))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "Hello, Ada!");

    // A type error in the library, and a warning that dune's dev profile makes an error.
    std::fs::write(
        dir.join("src/project1_lib.ml"),
        "let greeting name = Printf.sprintf \"Hello, %s!\" 42\n\nlet unused y = 3\n",
    )
    .unwrap();
    let (msgs, ok, _) = run(&dir);
    assert!(!ok);
    let e = msgs
        .iter()
        .find(|m| m.text.contains("has type"))
        .unwrap_or_else(|| panic!("a type error among {msgs:?}"));
    assert_eq!((e.line, e.column), (1, 49), "{e:?}");
    assert!(
        e.file
            .as_ref()
            .is_some_and(|f| f.ends_with("src/project1_lib.ml")),
        "{e:?}"
    );
    assert!(
        e.text.contains("int") && e.text.contains("string"),
        "{}",
        e.text
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: dune"]
fn dune_test_results_reach_the_test_explorer() {
    final_forge::register_languages();
    let ml = lang::by_id("ocaml").unwrap();
    let dir = scratch("tests");
    require(&dir, &["dune", "ocamlfind"]);
    ml.create_from_template("ocaml_tests", &dir).unwrap();
    // One test fails.
    std::fs::write(dir.join("test/test_strings.ml"), "let () =\n  Check.check \"concat\" (String.concat \", \" [ \"a\"; \"b\" ] = \"a; b\");\n  Check.finish \"strings\"\n").unwrap();
    let dune = ocamllang::find_tool("dune", &dir, "").unwrap();
    let support = ml.tests().unwrap();
    let items = support.scan(&dir);
    assert_eq!(
        items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        ["test/test_lists", "test/test_strings"]
    );
    let cmds = support.run_commands(&dir, &dune, None);
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let e2 = events.clone();
    let parser_src = support.parser(&dir, &items);
    let cell = std::sync::Mutex::new(Some(parser_src));
    let _run = runner::start(
        cmds,
        move || {
            cell.lock()
                .unwrap()
                .take()
                .unwrap_or_else(|| Box::new(Dummy))
        },
        move |r| e2.lock().unwrap().push(r),
    );
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        if events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, RunReport::Done { .. }))
        {
            break;
        }
        assert!(Instant::now() < deadline, "the run did not finish");
        std::thread::sleep(Duration::from_millis(100));
    }
    let evs = events.lock().unwrap();
    let status = |id: &str| {
        evs.iter().rev().find_map(|e| {
            if let RunReport::Event(b) = e {
                if let TestEvent::Finished(i, r) = &**b {
                    (i == id).then_some(r.status)
                } else {
                    None
                }
            } else {
                None
            }
        })
    };
    assert_eq!(
        status("test/test_lists"),
        Some(TestStatus::Passed),
        "{:?}",
        evs.iter()
            .filter_map(|e| if let RunReport::Line(l) = e {
                Some(l.clone())
            } else {
                None
            })
            .collect::<Vec<_>>()
    );
    assert_eq!(status("test/test_strings"), Some(TestStatus::Failed));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

struct Dummy;
impl final_forge::lang::testing::TestOutputParser for Dummy {
    fn line(&mut self, _: &str) -> Vec<TestEvent> {
        Vec::new()
    }
}
