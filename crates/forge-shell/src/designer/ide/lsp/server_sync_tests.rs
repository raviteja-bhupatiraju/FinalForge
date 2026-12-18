//! What the session asks of and takes from its servers, against a server that records: scrolling, superseded
//! requests, late diagnostics, and the companion server's saves and restarts.

use super::*;
use ccl::widgetsets::text::TextWidgetset;
use lsp_server::{Message, Response};
use serde_json::{Value, json};
use std::io::{BufReader, PipeWriter};
use std::sync::Mutex;

/// A language of its own (no main server to start); its companion is a shell script.
struct SyncLanguage;
struct SyncCompanion;

impl Language for SyncLanguage {
    fn id(&self) -> &'static str {
        "sync-test"
    }
    fn name(&self) -> &'static str {
        "Sync test"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["synctest"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[]
    }
    fn comments(&self) -> langs::Comments {
        langs::Comments {
            line: "//",
            block: None,
        }
    }
    fn highlighting(&self) -> ccl::extra::CodeLanguage {
        ccl::extra::CodeLanguage::None
    }
    fn companion_server(
        &self,
    ) -> Option<(&'static dyn langs::LanguageServer, PathBuf, Vec<String>)> {
        let script = companion_dir().join("companion.sh");
        script.is_file().then(|| {
            let args = vec![script.display().to_string()];
            (&SyncCompanion as _, PathBuf::from("/bin/sh"), args)
        })
    }
}

impl langs::LanguageServer for SyncCompanion {
    fn name(&self) -> &'static str {
        "sync companion"
    }
    fn command(&self, _: &langs::ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        None
    }
}

/// Where the companion's script and its log are (made by the tests that start one).
fn companion_dir() -> PathBuf {
    std::env::temp_dir().join(format!("forge-companion-{}", std::process::id()))
}

/// What a server was sent: the method and the parameters.
type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// A client whose server records everything and answers a request of `method` with `answer(method)` (`None`: not at all).
fn recording_client(
    dir: &Path,
    answer: fn(&str) -> Option<Value>,
) -> (LspClient, Seen, PipeWriter) {
    let (client_in, mut server_out) = std::io::pipe().unwrap();
    let (server_in, client_out) = std::io::pipe().unwrap();
    let mut client = LspClient::with_streams(
        Box::new(BufReader::new(client_in)),
        Box::new(client_out),
        dir,
        crate::lsp::ServerSettings::default(),
        Box::new(|| {}),
    );
    let mut reader = BufReader::new(server_in);
    let Message::Request(init) = Message::read(&mut reader).unwrap().unwrap() else {
        panic!("expected initialize");
    };
    let legend = json!({"tokenTypes": ["function"], "tokenModifiers": []});
    Message::Response(Response::new_ok(
        init.id,
        json!({"capabilities": {
            "positionEncoding": "utf-16",
            "textDocumentSync": {"openClose": true, "change": 2, "save": {"includeText": false}},
            "semanticTokensProvider": {"legend": legend, "full": true},
            "inlayHintProvider": true,
            "diagnosticProvider": {"interFileDependencies": false, "workspaceDiagnostics": false}
        }}),
    ))
    .write(&mut server_out)
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !client.is_ready() {
        client.poll();
        assert!(Instant::now() < deadline, "initialize timed out");
        std::thread::yield_now();
    }
    let seen = Seen::default();
    let (log, mut out) = (seen.clone(), server_out.try_clone().unwrap());
    std::thread::spawn(move || {
        while let Ok(Some(message)) = Message::read(&mut reader) {
            let (method, params) = match message {
                Message::Request(r) => {
                    if let Some(v) = answer(&r.method) {
                        Message::Response(Response::new_ok(r.id, v))
                            .write(&mut out)
                            .unwrap();
                    }
                    (r.method, r.params)
                }
                Message::Notification(n) => (n.method, n.params),
                Message::Response(_) => continue,
            };
            log.lock().unwrap().push((method, params));
        }
    });
    (client, seen, server_out)
}

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    editor: Handle<CodeEdit>,
    path: PathBuf,
    seen: Seen,
    _writer: PipeWriter,
}

const SEMANTIC: &str = "textDocument/semanticTokens/full";
const INLAY: &str = "textDocument/inlayHint";
const PULL: &str = "textDocument/diagnostic";

fn one_token(method: &str) -> Option<Value> {
    Some(match method {
        SEMANTIC => json!({"data": [0, 0, 4, 0, 0]}),
        INLAY => json!([]),
        PULL => json!({"kind": "full", "items": []}),
        _ => Value::Null,
    })
}

impl Fixture {
    fn new(answer: fn(&str) -> Option<Value>) -> Self {
        langs::register(&SyncLanguage);
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let dir = std::env::temp_dir().join(format!("forge-server-sync-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.synctest");
        let (client, seen, writer) = recording_client(&dir, answer);
        app[ide].lsp.view.quiescent = true;
        app[ide].lsp.lang = "sync-test";
        app[ide].lsp.client = Some(client);
        app[ide].lsp.root = Some(dir);
        let editor = app
            .with_taken_as::<Ide, _>(ide, |app, ide| {
                let text = "line\n".repeat(1000);
                let i = ide.new_doc(
                    app,
                    &path,
                    crate::designer::textfile::decode(text.as_bytes()),
                );
                ide.docs[i].editor
            })
            .unwrap();
        app.sync();
        Fixture {
            app,
            ide,
            editor,
            path,
            seen,
            _writer: writer,
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ide, &mut App) -> R) -> R {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| f(ide, app))
            .unwrap()
    }

    /// How often the server was asked for `method`.
    fn count(&self, method: &str) -> usize {
        let seen = self.seen.lock().unwrap();
        seen.iter().filter(|(m, _)| m == method).count()
    }

    fn wait(&mut self, what: &str, done: impl Fn(&mut Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "{what}; seen: {:?}",
                self.seen
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|(m, _)| m)
                    .collect::<Vec<_>>()
            );
            self.app.process_messages();
            self.with(|ide, app| ide.lsp_idle(app));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Idles long enough for everything due to be asked for and answered.
    fn rest(&mut self) {
        let until = Instant::now() + REFRESH_DELAY + Duration::from_millis(250);
        while Instant::now() < until {
            self.app.process_messages();
            self.with(|ide, app| ide.lsp_idle(app));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn scroll(&mut self, line: usize) {
        let editor = self.editor;
        self.app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
            e.scroll_to_line(line);
            ccl::fire!(e.on_viewport_changed, app, e, &mut ());
        });
    }

    fn type_text(&mut self, text: &str) {
        let editor = self.editor;
        self.app
            .with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, text));
        self.app.process_messages();
    }
}

#[test]
fn scrolling_asks_only_for_the_hints_of_the_new_lines() {
    let mut f = Fixture::new(one_token);
    f.rest();
    let (full, hints, pulls) = (f.count(SEMANTIC), f.count(INLAY), f.count(PULL));
    assert!(full > 0 && hints > 0 && pulls > 0);

    f.scroll(500);
    f.rest();
    assert_eq!(f.count(INLAY), hints + 1);
    assert_eq!((f.count(SEMANTIC), f.count(PULL)), (full, pulls));
    let first_line = {
        let seen = f.seen.lock().unwrap();
        let (_, params) = seen.iter().rfind(|(m, _)| m == INLAY).unwrap();
        params["range"]["start"]["line"].as_u64().unwrap()
    };
    assert!((400..=500).contains(&first_line), "{first_line}");

    // Another text: everything again.
    f.type_text("x");
    f.rest();
    assert_eq!((f.count(SEMANTIC), f.count(PULL)), (full + 1, pulls + 1));
    // So after a save, which another file's answers may follow.
    f.with(|ide, app| ide.doc_saved(app, 0));
    f.scroll(100);
    f.rest();
    assert_eq!(f.count(SEMANTIC), full + 2);
}

#[test]
fn a_server_that_has_no_colors_yet_is_asked_again_on_scrolling() {
    let mut f = Fixture::new(|m| match m {
        SEMANTIC => Some(json!({"data": []})),
        _ => one_token(m),
    });
    f.rest();
    let full = f.count(SEMANTIC);
    f.scroll(500);
    f.rest();
    assert_eq!(f.count(SEMANTIC), full + 1);
}

#[test]
fn a_newer_request_cancels_the_one_still_waiting() {
    let mut f = Fixture::new(|m| if m == INLAY { None } else { one_token(m) });
    f.rest();
    assert_eq!(f.count("$/cancelRequest"), 0);
    f.scroll(500);
    f.rest();
    assert_eq!(f.count("$/cancelRequest"), 1);
    let waiting = f.with(|ide, _| {
        let all = ide.lsp.pending.values();
        all.filter(|p| matches!(p, Pending::Inlay { .. })).count()
    });
    assert_eq!(waiting, 1);
}

/// A diagnostic on the first four columns of `line`, with a related place three lines below it.
fn finding(path: &Path, message: &str, line: u32) -> lt::Diagnostic {
    let on = |line| lt::Range::new(lt::Position::new(line, 0), lt::Position::new(line, 4));
    lt::Diagnostic {
        range: on(line),
        message: message.into(),
        related_information: Some(vec![lt::DiagnosticRelatedInformation {
            location: lt::Location::new(crate::lsp::path_to_uri(path), on(line + 3)),
            message: "from here".into(),
        }]),
        ..Default::default()
    }
}

impl Fixture {
    /// The server publishes one finding on line 5 of the text `version`.
    fn publish(&mut self, version: Option<i32>, message: &str) {
        let path = self.path.clone();
        let diagnostics = vec![finding(&path, message, 5)];
        let ev = LspEvent::Diagnostics {
            path,
            version,
            diagnostics,
        };
        self.with(|ide, app| ide.lsp_event(app, ev));
    }

    /// What the editor shows: each message with its line and its related line.
    fn shown(&self) -> Vec<(String, usize, usize)> {
        let all = self.app[self.editor].diagnostics();
        all.iter()
            .map(|d| {
                let related = d.related[0].range.start.line;
                (d.message.clone(), d.range.start.line, related)
            })
            .collect()
    }

    fn insert(&mut self, line: usize, text: &str) {
        self.app[self.editor].set_caret(TextPos::new(line, 0), false);
        self.type_text(text);
    }

    /// The version of the text the server was sent last.
    fn sent(&mut self) -> i32 {
        let path = self.path.clone();
        self.with(|ide, app| {
            ide.flush_lsp_doc(app, &path);
            ide.sent_version(&path).unwrap()
        })
    }
}

#[test]
fn late_diagnostics_move_with_the_edits_made_since() {
    let mut f = Fixture::new(|_| None);
    let checked = f.sent();
    // Not sent yet when the diagnostics arrive.
    f.insert(0, "above\n");
    f.publish(Some(checked), "late");
    assert_eq!(f.shown(), [("late".to_string(), 6, 9)]);
    assert!(f.sent() > checked);
    let path = f.path.clone();
    let listed = f.with(|ide, _| ide.lsp.diag_starts[&path].clone());
    assert_eq!(listed, [TextPos::new(6, 0)], "the Problems pane");

    // An edit below changes nothing, and no later set is needed to keep them.
    f.insert(500, "below\n");
    f.rest();
    assert_eq!(f.shown(), [("late".to_string(), 6, 9)]);
    f.publish(Some(checked), "late again");
    assert_eq!(f.shown(), [("late again".to_string(), 6, 9)]);
}

#[test]
fn a_set_older_than_the_one_shown_is_ignored() {
    let mut f = Fixture::new(|_| None);
    let old = f.sent();
    f.insert(500, "below\n");
    let now = f.sent();
    f.publish(Some(now), "newer");
    f.publish(Some(old), "older");
    assert_eq!(f.shown(), [("newer".to_string(), 5, 8)]);
}

#[test]
fn diagnostics_without_a_version_are_shown_where_they_say() {
    let mut f = Fixture::new(|_| None);
    f.insert(0, "above\n");
    f.sent();
    f.publish(None, "no version");
    assert_eq!(f.shown(), [("no version".to_string(), 5, 8)]);
    // Nor does a file that is not open have one.
    let other = f.path.with_file_name("b.synctest");
    let ev = LspEvent::Diagnostics {
        path: other.clone(),
        version: Some(0),
        diagnostics: vec![finding(&other, "elsewhere", 5)],
    };
    f.with(|ide, app| ide.lsp_event(app, ev));
    assert!(f.with(|ide, _| ide.lsp.diagnostics.iter().any(|(p, _)| *p == other)));
}

#[test]
fn a_late_pulled_answer_moves_with_the_edits_made_since() {
    let mut f = Fixture::new(|_| None);
    let path = f.path.clone();
    let pulled = f.with(|ide, app| {
        ide.request_decorations(app, &path);
        let id = ide
            .lsp
            .pending
            .iter()
            .find(|(_, p)| matches!(p, Pending::PulledDiagnostics { .. }))
            .map(|(id, _)| *id)
            .unwrap();
        ide.lsp.pending.remove(&id).unwrap()
    });
    f.insert(0, "above\n");
    let items = json!({"kind": "full", "items": [finding(&path, "late", 5)]});
    f.with(|ide, app| ide.lsp_response(app, pulled, items));
    assert_eq!(f.shown(), [("late".to_string(), 6, 9)]);
}

#[test]
fn the_companion_server_hears_of_a_save() {
    let mut f = Fixture::new(|_| None);
    let dir = f.path.parent().unwrap().to_path_buf();
    let (mut client, seen, _writer) = recording_client(&dir, |_| None);
    client.did_open(&f.path, "sync-test", "line\n");
    f.with(|ide, app| {
        ide.lsp.companion = Some(Companion {
            client,
            name: "sync companion",
            poll_queued: Arc::default(),
            pending: HashMap::new(),
        });
        ide.doc_saved(app, 0);
    });
    f.wait("no didSave reached the companion", |_| {
        let seen = seen.lock().unwrap();
        seen.iter().any(|(m, _)| m == "textDocument/didSave")
    });
}

/// Starts a companion that runs `script` (after logging its start); the fixture and the log.
#[cfg(unix)]
fn with_companion(script: &str) -> (Fixture, PathBuf) {
    let dir = companion_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("starts");
    std::fs::write(
        dir.join("companion.sh"),
        format!(
            "log='{}'\necho start >> \"$log\"\n{script}\n",
            log.display()
        ),
    )
    .unwrap();
    let mut f = Fixture::new(|_| None);
    f.with(|ide, app| {
        let root = ide.lsp.root.clone().unwrap();
        ide.start_companion(app, &root);
    });
    (f, log)
}

#[cfg(unix)]
fn starts(log: &Path) -> usize {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .count()
}

#[cfg(unix)]
#[test]
fn a_crashed_companion_server_comes_back_with_the_open_files() {
    let (mut f, log) = with_companion("[ $(wc -l < \"$log\") -ge 2 ] && cat > /dev/null");
    f.wait("the companion was not started again", |f| {
        let path = f.path.clone();
        starts(&log) == 2
            && f.with(|ide, _| {
                ide.lsp
                    .companion
                    .as_ref()
                    .is_some_and(|c| c.client.is_open(&path))
            })
    });
    let _ = std::fs::remove_dir_all(companion_dir());
}

#[cfg(unix)]
#[test]
fn a_companion_server_that_keeps_crashing_stays_off() {
    let (mut f, log) = with_companion("exit 1");
    f.wait("the companion was not started three more times", |f| {
        starts(&log) == 4 && f.with(|ide, _| ide.lsp.companion.is_none())
    });
    f.rest();
    assert_eq!(starts(&log), 4);
    let _ = std::fs::remove_dir_all(companion_dir());
}
