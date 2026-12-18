//! Haskell as the IDE has it, with the real tools (ghcup's GHC, cabal and haskell-language-server):
//! the build and its messages read from GHC's real output, the tests of a cabal package in the Test
//! Explorer's results, and HLS answering the requests the editor makes (hover, definition, completion,
//! diagnostics, code actions, code lenses, formatting, semantic tokens).
//!
//! The tools are found like the IDE finds them (`lang::haskell::find_tool`: the PATH and ~/.ghcup/bin).
//! The tests are `#[ignore]`d (`external:`): run them with `--run-ignored`; a missing tool fails them.  No display is needed.  (Linking needs the
//! system's libgmp development files, or `LIBRARY_PATH` pointing at a libgmp.so.)

use crate::support_ide::scratch_in;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use final_forge::designer::build::BuildEvent;
use final_forge::lang::haskell::{self as hs, Haskell};
use final_forge::lang::testing::TestEvent;
use final_forge::lang::{self, Language, ToolPaths};
use final_forge::lsp::{LspClient, LspEvent};
use final_forge::testing::TestStatus;
use lsp_types as lt;

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-hs", name, "proj")
}

fn require(what: &[&str]) {
    for t in what {
        assert!(hs::find_tool(t, "").is_some(), "{t} is not installed");
    }
}

fn ghc() -> PathBuf {
    hs::find_ghc("").unwrap()
}

fn build(dir: &Path, profile: &str) -> (Vec<BuildEvent>, bool, Option<PathBuf>) {
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let e2 = events.clone();
    let job = Haskell
        .build(
            dir,
            profile,
            &ghc(),
            Box::new(move |ev| e2.lock().unwrap().push(ev)),
        )
        .expect("a build");
    let end = Instant::now() + Duration::from_secs(600);
    loop {
        let finished = events
            .lock()
            .unwrap()
            .iter()
            .find(|e| matches!(e, BuildEvent::Finished { .. }))
            .cloned();
        if let Some(BuildEvent::Finished {
            success,
            executable,
            ..
        }) = finished
        {
            let all = events.lock().unwrap().clone();
            drop(job);
            return (all, success, executable);
        }
        assert!(Instant::now() < end, "the build did not finish");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn run_tests(
    dir: &Path,
    items: Option<&[final_forge::testing::TestItem]>,
    known: &[final_forge::testing::TestItem],
) -> Vec<TestEvent> {
    let support = Haskell.tests().unwrap();
    let mut events = Vec::new();
    for cmd in support.run_commands(dir, &ghc(), items) {
        let mut c = std::process::Command::new(&cmd.program);
        c.args(&cmd.args).current_dir(&cmd.dir).envs(hs::tool_env());
        let o = c.output().unwrap();
        let mut parser = support.parser(dir, known);
        for line in String::from_utf8_lossy(&o.stdout)
            .lines()
            .chain(String::from_utf8_lossy(&o.stderr).lines())
        {
            events.extend(parser.line(line));
        }
        events.extend(parser.finish(o.status.code()));
    }
    events
}

fn results(events: &[TestEvent]) -> Vec<(String, TestStatus)> {
    events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Finished(id, r) => Some((id.clone(), r.status)),
            TestEvent::Discovered(i, r) => Some((i.id.clone(), r.status)),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "external: ghc, cabal and haskell-language-server"]
fn a_package_builds_runs_and_reports_ghcs_errors() {
    final_forge::register_languages();
    require(&["ghc", "cabal"]);
    let dir = scratch("build");
    let main = Haskell
        .create_from_template("haskell_console", &dir)
        .unwrap();
    assert!(main.ends_with("Main.hs"));
    let (events, ok, exe) = build(&dir, "dev");
    assert!(ok, "{events:?}");
    let exe = exe.expect("the program");
    assert!(
        exe.starts_with(dir.join("bin")) && exe.is_file(),
        "{}",
        exe.display()
    );
    let out = std::process::Command::new(&exe)
        .arg("IDE")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "Hello, IDE!");
    // A broken one: the message has file, line and column, and the text GHC gives.
    let src = dir.join("src").join("Greeting.hs");
    let text = std::fs::read_to_string(&src)
        .unwrap()
        .replace("\"Hello, \" ++ name", "\"Hello, \" ++ nme");
    std::fs::write(&src, text).unwrap();
    let (events, ok, exe) = build(&dir, "dev");
    assert!(!ok && exe.is_none(), "{events:?}");
    let msgs: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let BuildEvent::Message(m) = e {
                Some(m.clone())
            } else {
                None
            }
        })
        .collect();
    let bad = msgs
        .iter()
        .find(|m| m.text.contains("not in scope") && m.text.contains("nme"))
        .unwrap_or_else(|| panic!("{msgs:?}"));
    assert_eq!((bad.level.as_str(), bad.line), ("error", 12), "{bad:?}");
    assert!(
        bad.column > 1
            && bad
                .file
                .as_ref()
                .is_some_and(|f| f.ends_with("src/Greeting.hs")),
        "{bad:?}"
    );
    assert!(!bad.detail.is_empty());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: ghc, cabal and haskell-language-server"]
fn the_test_explorer_reads_a_cabal_test_run() {
    final_forge::register_languages();
    require(&["ghc", "cabal"]);
    let dir = scratch("tests");
    Haskell
        .create_from_template("haskell_console", &dir)
        .unwrap();
    let support = Haskell.tests().unwrap();
    let known = support.scan(&dir);
    assert_eq!(known.len(), 3, "{known:?}");
    let events = run_tests(&dir, None, &known);
    let r = results(&events);
    assert_eq!(r.len(), 3, "{r:?}");
    assert!(r.iter().all(|(_, s)| *s == TestStatus::Passed), "{r:?}");
    // One test, selected.
    let one = run_tests(&dir, Some(&known[..1]), &known);
    assert!(
        results(&one)
            .iter()
            .any(|(id, s)| id == &known[0].id && *s == TestStatus::Passed),
        "{one:?}"
    );
    // A failing one.
    let spec = dir.join("test").join("Spec.hs");
    let text = std::fs::read_to_string(&spec)
        .unwrap()
        .replace("greetAll [] == [\"Hello, world!\"]", "greetAll [] == []");
    std::fs::write(&spec, text).unwrap();
    let r = results(&run_tests(&dir, None, &known));
    assert!(
        r.iter()
            .any(|(id, s)| id.contains("by default") && *s == TestStatus::Failed),
        "{r:?}"
    );
    assert!(r.iter().any(|(_, s)| *s == TestStatus::Passed));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

// ---- HLS -----------------------------------------------------------------------------------

struct Server {
    client: LspClient,
    diagnostics: std::collections::HashMap<PathBuf, Vec<lt::Diagnostic>>,
    progress: Vec<String>,
}

impl Server {
    fn start(root: &Path) -> Server {
        let l = lang::by_id("haskell").unwrap();
        let s = l.server().unwrap();
        let (program, args) = s
            .command(&ToolPaths::default())
            .expect("haskell-language-server-wrapper");
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let client =
            LspClient::start(&program, &args, root, s.settings(), Box::new(|| {})).unwrap();
        let mut me = Server {
            client,
            diagnostics: Default::default(),
            progress: Vec::new(),
        };
        let end = Instant::now() + Duration::from_secs(120);
        while !me.client.is_ready() {
            assert!(Instant::now() < end, "HLS did not become ready");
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
                LspEvent::Progress { title: Some(t), .. } => self.progress.push(t),
                other => others.push(other),
            }
        }
        others
    }

    fn answer(&mut self, id: final_forge::lsp::RequestId) -> serde_json::Value {
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            for e in self.pump() {
                if let LspEvent::Response { id: i, result, .. } = e
                    && i == id
                {
                    return result.unwrap_or_else(|e| panic!("error answer: {e:?}"));
                }
            }
            assert!(Instant::now() < end, "no answer from HLS");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn raw(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.client.request_raw(method, params);
        self.answer(id)
    }

    /// Asks until the answer is not empty (HLS answers empty while it still loads the project).
    fn raw_until(
        &mut self,
        method: &str,
        params: serde_json::Value,
        ok: &dyn Fn(&serde_json::Value) -> bool,
    ) -> serde_json::Value {
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            let r = self.raw(method, params.clone());
            if ok(&r) {
                return r;
            }
            assert!(Instant::now() < end, "{method} stayed empty: {r}");
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

fn uri(p: &Path) -> String {
    final_forge::lsp::path_to_uri(p).as_str().to_string()
}

#[test]
#[ignore = "external: ghc, cabal and haskell-language-server"]
fn hls_answers_what_an_editor_asks() {
    final_forge::register_languages();
    require(&["ghc", "cabal", "haskell-language-server-wrapper"]);
    let dir = scratch("lsp");
    Haskell
        .create_from_template("haskell_sample_hello_functional", &dir)
        .unwrap();
    let file = dir.join("src").join("Shapes.hs");
    let text = std::fs::read_to_string(&file).unwrap();
    let mut s = Server::start(&dir);
    let caps = s.client.capabilities().cloned().unwrap();
    assert!(
        caps.hover_provider.is_some()
            && caps.completion_provider.is_some()
            && caps.definition_provider.is_some()
    );
    assert!(
        caps.code_lens_provider.is_some()
            && caps.rename_provider.is_some()
            && caps.document_formatting_provider.is_some()
    );
    s.client
        .did_open(&file, Haskell.lsp_language_id(&file), &text);
    let td = serde_json::json!({ "uri": uri(&file) });
    let line = |needle: &str| {
        text.lines()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle}")) as u32
    };
    // Hover: a type.
    let l = line("largest shapes = Just");
    let hover = s.raw_until(
        "textDocument/hover",
        serde_json::json!({ "textDocument": td, "position": { "line": l, "character": 20 } }),
        &|r| !r.is_null(),
    );
    let hv = hover.to_string();
    assert!(hv.contains("maximumBy") || hv.contains("Shape"), "{hv}");
    // Definition of `area` used in `largest`.
    let def = s.raw_until(
        "textDocument/definition",
        serde_json::json!({ "textDocument": td, "position": { "line": l, "character": 52 } }),
        &|r| !r.is_null() && r.as_array().is_none_or(|a| !a.is_empty()),
    );
    assert!(def.to_string().contains("Shapes.hs"), "{def}");
    // Completion with documentation / types.
    let lc = line("largest [] = Nothing");
    let comp = s.raw_until(
        "textDocument/completion",
        serde_json::json!({ "textDocument": td, "position": { "line": lc, "character": 2 } }),
        &|r| {
            r.get("items")
                .is_some_and(|i| i.as_array().is_some_and(|a| !a.is_empty()))
        },
    );
    assert!(
        comp["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["label"] == "largest"),
        "{comp}"
    );
    // Code lenses: the evaluate lens for `-- >>>`.
    let lenses = s.raw_until(
        "textDocument/codeLens",
        serde_json::json!({ "textDocument": td }),
        &|r| r.as_array().is_some_and(|a| !a.is_empty()),
    );
    assert!(
        lenses.to_string().contains("Evaluate") || lenses.to_string().contains("evalId"),
        "{lenses}"
    );
    // Formatting (ormolu is built into HLS).
    let fmt = s.raw("textDocument/formatting", serde_json::json!({ "textDocument": td, "options": { "tabSize": 2, "insertSpaces": true } }));
    assert!(fmt.is_array(), "{fmt}");
    // Symbols.
    let syms = s.raw(
        "textDocument/documentSymbol",
        serde_json::json!({ "textDocument": td }),
    );
    assert!(syms.to_string().contains("describe"), "{syms}");
    // Semantic tokens are on in the IDE's configuration.
    let tokens = s.raw(
        "textDocument/semanticTokens/full",
        serde_json::json!({ "textDocument": td }),
    );
    assert!(
        tokens["data"].as_array().is_some_and(|d| !d.is_empty()),
        "{tokens}"
    );
    // A mistake: a diagnostic, and the progress HLS reported.
    let broken = text.replace(
        "maximumBy (comparing area) shapes",
        "maximumBy (comparing areaa) shapes",
    );
    std::fs::write(&file, &broken).unwrap();
    s.client.did_change(&file, &broken);
    let end = Instant::now() + Duration::from_secs(300);
    let mut found = false;
    while Instant::now() < end && !found {
        s.pump();
        found = s
            .diagnostics
            .get(&file)
            .is_some_and(|d| d.iter().any(|d| d.message.contains("areaa")));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(found, "{:?}", s.diagnostics.get(&file));
    assert!(
        s.progress.iter().any(|t| t.contains("Setting up")
            || t.contains("Processing")
            || t.contains("Indexing")),
        "{:?}",
        s.progress
    );
    // Quick fixes are offered for the diagnostic.
    let d = s
        .diagnostics
        .get(&file)
        .unwrap()
        .iter()
        .find(|d| d.message.contains("areaa"))
        .unwrap()
        .clone();
    let actions = s.raw("textDocument/codeAction", serde_json::json!({ "textDocument": td, "range": d.range, "context": { "diagnostics": [d] } }));
    assert!(actions.as_array().is_some(), "{actions}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
