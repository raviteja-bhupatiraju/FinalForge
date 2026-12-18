use super::*;
use ccl::widgetsets::text::TextWidgetset;
use lsp_server::{Message, Request, Response};
use std::io::{BufReader, PipeReader, PipeWriter};

/// A language with a server entry, so that the IDE routes files of it to the fixture's client.
struct QfLanguage;

impl langs::Language for QfLanguage {
    fn id(&self) -> &'static str {
        "qf-test"
    }
    fn name(&self) -> &'static str {
        "Quick fix test"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["qfx"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[]
    }
    fn is_project(&self, _: &Path) -> bool {
        false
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
    fn server(&self) -> Option<&dyn langs::LanguageServer> {
        Some(&QfServer)
    }
}

struct QfServer;

impl langs::LanguageServer for QfServer {
    fn name(&self) -> &'static str {
        "quick fix test server"
    }
    fn command(&self, _: &langs::ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        None
    }
}

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    editors: [Handle<CodeEdit>; 2],
    paths: [PathBuf; 2],
    reader: BufReader<PipeReader>,
    _writer: PipeWriter,
}

impl Fixture {
    fn new() -> Self {
        Self::with_capabilities(
            serde_json::json!({"positionEncoding": "utf-16", "textDocumentSync": 1}),
            "rs",
        )
    }

    /// `ext` of the two files: `qfx` belongs to the test language that has a server entry.
    fn with_capabilities(capabilities: serde_json::Value, ext: &str) -> Self {
        langs::register(&QfLanguage);
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let paths = ["first", "second"]
            .map(|n| format!("{n}.{ext}"))
            .map(|name| std::env::temp_dir().join("forge-code-action").join(name));
        let editors = app
            .with_taken_as::<Ide, _>(ide, |app, ide| {
                paths.each_ref().map(|path| {
                    let i =
                        ide.new_doc(app, path, crate::designer::textfile::decode(b"original\n"));
                    ide.docs[i].editor
                })
            })
            .unwrap();
        app.with_taken_as::<CodeEdit, _>(editors[0], |app, editor| {
            editor.insert_text(app, "user ");
        });
        let (client_in, mut server_out) = std::io::pipe().unwrap();
        let (server_in, client_out) = std::io::pipe().unwrap();
        let mut client = LspClient::with_streams(
            Box::new(BufReader::new(client_in)),
            Box::new(client_out),
            paths[0].parent().unwrap(),
            crate::lsp::ServerSettings::default(),
            Box::new(|| {}),
        );
        let mut reader = BufReader::new(server_in);
        let Message::Request(init) = Message::read(&mut reader).unwrap().unwrap() else {
            panic!("expected initialize");
        };
        Message::Response(Response::new_ok(
            init.id,
            serde_json::json!({ "capabilities": capabilities }),
        ))
        .write(&mut server_out)
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !client.is_ready() {
            client.poll();
            assert!(Instant::now() < deadline, "initialize timed out");
            std::thread::yield_now();
        }
        for (path, editor) in paths.iter().zip(editors) {
            client.did_open(path, "rust", &app[editor].text());
        }
        app[ide].lsp.client = Some(client);
        Self {
            app,
            ide,
            editors,
            paths,
            reader,
            _writer: server_out,
        }
    }

    fn action(&self) -> lt::CodeAction {
        let edits = self
            .paths
            .iter()
            .map(|path| lt::TextDocumentEdit {
                text_document: lt::OptionalVersionedTextDocumentIdentifier {
                    uri: crate::lsp::path_to_uri(path),
                    version: None,
                },
                edits: vec![lt::OneOf::Left(lt::TextEdit {
                    range: lt::Range::new(lt::Position::new(0, 0), lt::Position::new(0, 0)),
                    new_text: "fixed ".into(),
                })],
            })
            .collect();
        lt::CodeAction {
            title: "Fix both files".into(),
            edit: Some(lt::WorkspaceEdit {
                document_changes: Some(lt::DocumentChanges::Edits(edits)),
                ..Default::default()
            }),
            command: Some(lt::Command {
                title: "Finish fix".into(),
                command: "fixture.finishFix".into(),
                arguments: Some(vec![serde_json::json!("done")]),
            }),
            ..Default::default()
        }
    }

    fn run(&mut self, action: lt::CodeAction) -> Vec<Request> {
        let barrier = self
            .app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| {
                ide.run_code_action(app, lt::CodeActionOrCommand::CodeAction(action));
                ide.lsp
                    .client
                    .as_mut()
                    .unwrap()
                    .request_raw("fixture/barrier", serde_json::Value::Null)
            })
            .unwrap();
        let mut requests = Vec::new();
        loop {
            if let Message::Request(request) = Message::read(&mut self.reader).unwrap().unwrap() {
                if request.id == barrier.into() {
                    return requests;
                }
                requests.push(request);
            }
        }
    }
}

#[test]
fn code_action_applies_both_buffers_then_dispatches_one_command() {
    let mut f = Fixture::new();
    let requests = f.run(f.action());
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0].method, "workspace/executeCommand");
    assert_eq!(requests[0].params["command"], "fixture.finishFix");
    assert_eq!(requests[0].params["arguments"], serde_json::json!(["done"]));
    assert_eq!(f.app[f.editors[0]].text(), "fixed user original\n");
    assert_eq!(f.app[f.editors[1]].text(), "fixed original\n");
    assert!(f.app[f.editors[0]].modified());
    assert!(f.app[f.editors[1]].modified());
}

#[test]
fn code_action_failed_second_write_suppresses_command_and_restores_user_edits() {
    let mut f = Fixture::new();
    f.app[f.editors[1]].set_read_only(true);
    let requests = f.run(f.action());
    assert!(requests.is_empty(), "failed action dispatched {requests:?}");
    assert_eq!(f.app[f.editors[0]].text(), "user original\n");
    assert_eq!(f.app[f.editors[1]].text(), "original\n");
    assert!(f.app[f.editors[0]].modified());
    assert!(!f.app[f.editors[1]].modified());
    assert!(
        f.app[f.ide].last_message.contains("rolled back"),
        "{}",
        f.app[f.ide].last_message
    );
    f.app
        .with_taken_as::<CodeEdit, _>(f.editors[0], |app, editor| editor.undo(app));
    assert_eq!(
        f.app[f.editors[0]].text(),
        "original\n",
        "the user's undo history must survive"
    );
}

#[test]
fn code_action_disabled_reason_prevents_edits_and_commands() {
    let mut f = Fixture::new();
    let mut action = f.action();
    action.disabled = Some(lt::CodeActionDisabled {
        reason: "Select a declaration first".into(),
    });
    assert!(f.run(action).is_empty());
    assert_eq!(f.app[f.editors[0]].text(), "user original\n");
    assert_eq!(f.app[f.editors[1]].text(), "original\n");
    assert!(
        f.app[f.ide]
            .last_message
            .contains("Select a declaration first")
    );
}

#[test]
fn code_action_stale_version_rejects_all_edits_and_command() {
    let mut f = Fixture::new();
    let mut action = f.action();
    let Some(lt::DocumentChanges::Edits(edits)) =
        &mut action.edit.as_mut().unwrap().document_changes
    else {
        panic!("document edits")
    };
    edits[1].text_document.version = Some(-1);
    assert!(f.run(action).is_empty());
    assert_eq!(f.app[f.editors[0]].text(), "user original\n");
    assert_eq!(f.app[f.editors[1]].text(), "original\n");
    assert!(f.app[f.ide].last_message.contains("Nothing was changed"));
}

#[test]
fn code_action_invalid_second_range_is_rejected_before_first_write() {
    let mut f = Fixture::new();
    let mut action = f.action();
    let Some(lt::DocumentChanges::Edits(edits)) =
        &mut action.edit.as_mut().unwrap().document_changes
    else {
        panic!("document edits")
    };
    edits[1].edits = vec![lt::OneOf::Left(lt::TextEdit {
        range: lt::Range::new(lt::Position::new(0, 5), lt::Position::new(0, 1)),
        new_text: "invalid".into(),
    })];
    assert!(f.run(action).is_empty());
    assert_eq!(f.app[f.editors[0]].text(), "user original\n");
    assert_eq!(f.app[f.editors[1]].text(), "original\n");
    assert!(f.app[f.ide].last_message.contains("Nothing was changed"));
}

#[test]
fn code_action_rollback_does_not_undo_user_edit_for_an_empty_first_change() {
    let mut f = Fixture::new();
    f.app[f.editors[1]].set_read_only(true);
    let mut action = f.action();
    let Some(lt::DocumentChanges::Edits(edits)) =
        &mut action.edit.as_mut().unwrap().document_changes
    else {
        panic!("document edits")
    };
    edits[0].edits.clear();
    assert!(f.run(action).is_empty());
    assert_eq!(f.app[f.editors[0]].text(), "user original\n");
    assert!(f.app[f.editors[0]].modified());
    assert!(f.app[f.ide].last_message.contains("rolled back"));
    f.app
        .with_taken_as::<CodeEdit, _>(f.editors[0], |app, editor| editor.undo(app));
    assert_eq!(f.app[f.editors[0]].text(), "original\n");
}

#[test]
fn rename_answer_for_older_text_is_not_applied() {
    // LSPDBG-07
    let mut f = Fixture::new();
    let versions = f.app[f.ide].doc_versions(&f.app);
    f.app
        .with_taken_as::<CodeEdit, _>(f.editors[1], |app, editor| editor.insert_text(app, "x"));
    let edit = serde_json::json!({"changes": {
        crate::lsp::path_to_uri(&f.paths[1]).as_str(): [{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 8}},
            "newText": "renamed"
        }]
    }});
    let ide = f.ide;
    f.app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.lsp_response(app, Pending::Rename { versions }, edit)
    });
    assert_eq!(f.app[f.editors[1]].text(), "xoriginal\n");
    assert!(f.app[f.ide].last_message.contains("text changed"));
}

fn insert_edit(path: &Path, text: &str) -> serde_json::Value {
    serde_json::json!({"changes": {
        crate::lsp::path_to_uri(path).as_str(): [{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
            "newText": text
        }]
    }})
}

#[test]
fn a_lone_server_suggestion_is_applied_without_a_list() {
    let mut f = Fixture::new();
    let answer =
        serde_json::json!([{ "title": "Add prefix", "edit": insert_edit(&f.paths[1], "fixed ") }]);
    let ide = f.ide;
    f.app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.lsp_response(app, Pending::CodeActions, answer)
    });
    assert_eq!(f.app[f.editors[1]].text(), "fixed original\n");
}

#[test]
fn no_suggestion_says_so() {
    let mut f = Fixture::new();
    let ide = f.ide;
    f.app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.lsp_response(app, Pending::CodeActions, serde_json::json!([]))
    });
    assert_eq!(f.app[f.ide].last_message, "No quick fixes here.");
}

/// A server that answers `textDocument/codeAction` with `actions` on another thread, so that a
/// blocking wait of the IDE (save, the Fix All command) can be tested.
fn serve_code_actions(f: &mut Fixture, actions: serde_json::Value) {
    let (mut reader, mut writer) = (
        std::mem::replace(&mut f.reader, BufReader::new(std::io::pipe().unwrap().0)),
        std::mem::replace(&mut f._writer, std::io::pipe().unwrap().1),
    );
    std::thread::spawn(move || {
        while let Ok(Some(message)) = Message::read(&mut reader) {
            let Message::Request(r) = message else {
                continue;
            };
            let answer = if r.method == "textDocument/codeAction" {
                actions.clone()
            } else {
                serde_json::Value::Null
            };
            if Message::Response(Response::new_ok(r.id, answer))
                .write(&mut writer)
                .is_err()
            {
                break;
            }
        }
    });
}

fn ready_session(f: &mut Fixture) {
    f.app[f.ide].lsp.lang = "qf-test";
    f.app[f.ide].lsp.view.quiescent = true;
    let root = f.paths[0].parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&root).unwrap();
    f.app[f.ide].lsp.root = Some(root);
}

#[test]
fn fix_all_applies_the_servers_whole_file_edit_as_one_undo_step() {
    let mut f = Fixture::with_capabilities(
        serde_json::json!({
            "positionEncoding": "utf-16", "textDocumentSync": 1,
            "codeActionProvider": {"codeActionKinds": ["source.fixAll"]}
        }),
        "qfx",
    );
    let edit = insert_edit(&f.paths[1], "fixed ");
    serve_code_actions(
        &mut f,
        serde_json::json!([{"title": "Fix all", "kind": "source.fixAll", "edit": edit}]),
    );
    ready_session(&mut f);
    let (ide, path) = (f.ide, f.paths[1].clone());
    let outcome = f.app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.run_source_action(app, &path, "source.fixAll", Duration::from_secs(5))
    });
    assert_eq!(
        outcome,
        Some(crate::designer::ide::features::quickfix::SourceOutcome::Applied)
    );
    assert_eq!(f.app[f.editors[1]].text(), "fixed original\n");
    f.app
        .with_taken_as::<CodeEdit, _>(f.editors[1], |app, e| e.undo(app));
    assert_eq!(f.app[f.editors[1]].text(), "original\n");
}

#[test]
fn a_server_without_the_kind_is_not_asked_and_an_edit_in_other_files_is_refused() {
    use crate::designer::ide::features::quickfix::SourceOutcome::*;
    let mut f = Fixture::with_capabilities(
        serde_json::json!({
            "positionEncoding": "utf-16", "textDocumentSync": 1,
            "codeActionProvider": {"codeActionKinds": ["quickfix"]}
        }),
        "qfx",
    );
    ready_session(&mut f);
    let (ide, path) = (f.ide, f.paths[1].clone());
    let outcome = f.app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.run_source_action(app, &path, "source.organizeImports", Duration::from_secs(1))
    });
    assert!(matches!(outcome, Some(Unavailable(why)) if why.contains("does not offer")));

    let mut f = Fixture::with_capabilities(
        serde_json::json!({
            "positionEncoding": "utf-16", "textDocumentSync": 1, "codeActionProvider": true
        }),
        "qfx",
    );
    let edit = insert_edit(&f.paths[0], "elsewhere ");
    serve_code_actions(
        &mut f,
        serde_json::json!([{"title": "Organize", "edit": edit}]),
    );
    ready_session(&mut f);
    let (ide, path) = (f.ide, f.paths[1].clone());
    let outcome = f.app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.run_source_action(app, &path, "source.organizeImports", Duration::from_secs(5))
    });
    assert!(matches!(outcome, Some(Unavailable(why)) if why.contains("other files")));
    assert_eq!(f.app[f.editors[0]].text(), "user original\n");
}
