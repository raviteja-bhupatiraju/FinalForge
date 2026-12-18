//! Format on save against a scripted server: the server must format exactly the text the buffer
//! holds, and an answer is applied only to that text.

use super::*;
use ccl::widgetsets::text::TextWidgetset;
use lsp_server::{Message, Response};
use std::io::{BufReader, PipeWriter};

/// A language of its own (no server to start): the unit tests have no Rust language registered.
struct FormatLanguage;

impl Language for FormatLanguage {
    fn id(&self) -> &'static str {
        "format-test"
    }
    fn name(&self) -> &'static str {
        "Format test"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["fmtsave"]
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
}

/// What the scripted server does when it is asked to format.
#[derive(Clone, Copy)]
enum Script {
    /// Answers with one edit upper-casing the text it holds for the file.
    Upcase,
    /// Like `Upcase`, but first asks the client to insert `x ` at the start of the file (the
    /// buffer changes while the answer is awaited).
    EditFirst,
}

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    editor: Handle<CodeEdit>,
    path: PathBuf,
    _writer: PipeWriter,
}

impl Fixture {
    fn new(script: Script) -> Self {
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let dir = std::env::temp_dir().join(format!("forge-format-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(match script {
            Script::Upcase => "up.fmtsave",
            Script::EditFirst => "edit.fmtsave",
        });
        let editor = app
            .with_taken_as::<Ide, _>(ide, |app, ide| {
                let i = ide.new_doc(app, &path, crate::designer::textfile::decode(b"original\n"));
                ide.docs[i].editor
            })
            .unwrap();
        let (client_in, mut server_out) = std::io::pipe().unwrap();
        let (server_in, client_out) = std::io::pipe().unwrap();
        let mut client = LspClient::with_streams(
            Box::new(BufReader::new(client_in)),
            Box::new(client_out),
            &dir,
            crate::lsp::ServerSettings::default(),
            Box::new(|| {}),
        );
        let mut reader = BufReader::new(server_in);
        let Message::Request(init) = Message::read(&mut reader).unwrap().unwrap() else {
            panic!("expected initialize");
        };
        Message::Response(Response::new_ok(
            init.id,
            serde_json::json!({"capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": 1,
                "documentFormattingProvider": true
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
        client.did_open(&path, "format-test", &app[editor].text());
        langs::register(&FormatLanguage);
        app[ide].lsp.view.quiescent = true;
        app[ide].lsp.lang = "format-test";
        app[ide].lsp.client = Some(client);
        app[ide].lsp.root = Some(dir);
        app[ide]
            .settings
            .features
            .set("editor.format_on_save.format-test", "true");
        let mut out = server_out.try_clone().unwrap();
        std::thread::spawn(move || {
            let mut held = String::new();
            while let Ok(Some(message)) = Message::read(&mut reader) {
                match message {
                    Message::Notification(n)
                        if n.method == "textDocument/didChange"
                            || n.method == "textDocument/didOpen" =>
                    {
                        // Full sync: the last change holds the whole text.
                        let text = n.params["contentChanges"][0]["text"]
                            .as_str()
                            .or_else(|| n.params["textDocument"]["text"].as_str());
                        if let Some(text) = text {
                            held = text.to_string();
                        }
                    }
                    Message::Request(r) if r.method == "textDocument/formatting" => {
                        if let Script::EditFirst = script {
                            let uri = r.params["textDocument"]["uri"].clone();
                            Message::Request(lsp_server::Request::new(
                                "server-edit".to_string().into(),
                                "workspace/applyEdit".into(),
                                serde_json::json!({"edit": {"changes": {
                                    uri.as_str().unwrap(): [{
                                        "range": {"start": {"line": 0, "character": 0},
                                                  "end": {"line": 0, "character": 0}},
                                        "newText": "x "
                                    }]
                                }}}),
                            ))
                            .write(&mut out)
                            .unwrap();
                        }
                        let lines = held.matches('\n').count();
                        Message::Response(Response::new_ok(
                            r.id,
                            serde_json::json!([{
                                "range": {"start": {"line": 0, "character": 0},
                                          "end": {"line": lines, "character": 0}},
                                "newText": held.to_uppercase()
                            }]),
                        ))
                        .write(&mut out)
                        .unwrap();
                    }
                    _ => {}
                }
            }
        });
        Self {
            app,
            ide,
            editor,
            path,
            _writer: server_out,
        }
    }

    fn type_without_notice(&mut self, text: &str) {
        // The edit reaches the buffer, but `doc_edited` has not run (its notice is deferred).
        self.app
            .with_taken_as::<CodeEdit, _>(self.editor, |app, ed| ed.insert_text(app, text));
        let i = self.app[self.ide].doc_index(&self.path).unwrap();
        self.app[self.ide]
            .lsp
            .edit_due
            .retain(|(p, _)| *p != self.path);
        let _ = i;
    }

    fn format(&mut self) {
        let i = self.app[self.ide].doc_index(&self.path).unwrap();
        let path = self.path.clone();
        let (on, caps) = (
            crate::designer::ide::features::editor::format_on_save_enabled(
                &self.app[self.ide],
                &path,
            ),
            self.app[self.ide].lsp_capabilities(&path).is_some(),
        );
        assert!(on && caps, "on={on} caps={caps}");
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| ide.format_before_save(app, i));
    }
}

#[test]
fn format_on_save_sends_an_unreported_edit_first() {
    let mut f = Fixture::new(Script::Upcase);
    f.type_without_notice("user ");
    assert_eq!(f.app[f.editor].text(), "user original\n");
    f.format();
    assert_eq!(
        f.app[f.editor].text(),
        "USER ORIGINAL\n",
        "the server formatted an older text: {}",
        f.app[f.ide].last_message
    );
}

#[test]
fn format_on_save_refuses_an_answer_for_a_buffer_that_changed_meanwhile() {
    let mut f = Fixture::new(Script::EditFirst);
    f.type_without_notice("user ");
    f.format();
    // The server edited the buffer before it answered: its answer is for older text.
    assert_eq!(f.app[f.editor].text(), "x user original\n");
    assert!(
        f.app[f.ide].last_message.contains("saved unformatted"),
        "{}",
        f.app[f.ide].last_message
    );
}

#[test]
fn format_on_save_does_not_wait_long_for_a_loading_server() {
    // LSPDBG-04
    let mut f = Fixture::new(Script::Upcase);
    f.app[f.ide].lsp.view.quiescent = false;
    let started = Instant::now();
    f.format();
    f.format();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert!(
        f.app[f.ide].last_message.contains("still loading"),
        "{}",
        f.app[f.ide].last_message
    );
    assert_eq!(f.app[f.editor].text(), "original\n");
}
