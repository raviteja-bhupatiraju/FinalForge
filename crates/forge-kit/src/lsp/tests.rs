//! Client tests against an in-process fake server over `std::io::pipe`.

use super::*;
use std::io::{PipeReader, PipeWriter};

const TIMEOUT: Duration = Duration::from_secs(10);

/// The server side of a fake connection, driven from the test thread.
struct FakeServer {
    rx: mpsc::Receiver<Message>,
    writer: Option<PipeWriter>,
}

impl FakeServer {
    fn recv(&self) -> Message {
        self.rx.recv_timeout(TIMEOUT).expect("client message")
    }
    fn recv_request(&self, method: &str) -> Request {
        match self.recv() {
            Message::Request(r) if r.method == method => r,
            other => panic!("expected request {method}, got {other:?}"),
        }
    }
    fn recv_notification(&self, method: &str) -> Notification {
        match self.recv() {
            Message::Notification(n) if n.method == method => n,
            other => panic!("expected notification {method}, got {other:?}"),
        }
    }
    fn send(&mut self, msg: impl Into<Message>) {
        msg.into().write(self.writer.as_mut().unwrap()).unwrap();
    }
}

fn fake_pair() -> (LspClient, FakeServer, Arc<AtomicBool>) {
    let (client_in, server_out): (PipeReader, PipeWriter) = std::io::pipe().unwrap();
    let (server_in, client_out) = std::io::pipe().unwrap();
    let notified = Arc::new(AtomicBool::new(false));
    let n = notified.clone();
    let client = LspClient::with_streams(
        Box::new(BufReader::new(client_in)),
        Box::new(client_out),
        Path::new("C:/work/demo proj"),
        test_settings(),
        Box::new(move || n.store(true, Ordering::SeqCst)),
    );
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut r = BufReader::new(server_in);
        while let Ok(Some(m)) = Message::read(&mut r) {
            if tx.send(m).is_err() {
                break;
            }
        }
    });
    (
        client,
        FakeServer {
            rx,
            writer: Some(server_out),
        },
        notified,
    )
}

/// Polls until `done` holds for the events collected so far.
fn poll_until(client: &mut LspClient, mut done: impl FnMut(&[LspEvent]) -> bool) -> Vec<LspEvent> {
    let deadline = Instant::now() + TIMEOUT;
    let mut events = Vec::new();
    loop {
        events.extend(client.poll());
        if done(&events) {
            return events;
        }
        assert!(
            Instant::now() < deadline,
            "timed out; events so far: {events:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Answers `initialize` with a UTF-16, incremental-sync server.
fn initialize(server: &mut FakeServer) {
    let init = server.recv_request("initialize");
    let p: lsp_types::InitializeParams = serde_json::from_value(init.params).unwrap();
    let encs = p.capabilities.general.unwrap().position_encodings.unwrap();
    assert_eq!(encs[0].as_str(), "utf-32");
    assert!(
        p.workspace_folders.unwrap()[0]
            .uri
            .as_str()
            .ends_with("/work/demo%20proj")
    );
    server.send(Response::new_ok(
        init.id,
        json!({
            "capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": { "openClose": true, "change": 2, "save": {} },
                "hoverProvider": true,
            }
        }),
    ));
}

#[test]
fn initialize_params_survive_lsp_types() {
    // Every capability we spell in JSON must be a field lsp-types knows,
    // otherwise it would be silently dropped.
    fn missing(raw: &Value, typed: &Value, at: &str, out: &mut Vec<String>) {
        if let (Value::Object(r), Value::Object(t)) = (raw, typed) {
            for (k, v) in r {
                match t.get(k) {
                    Some(tv) => missing(v, tv, &format!("{at}.{k}"), out),
                    None => out.push(format!("{at}.{k}")),
                }
            }
        }
    }
    let (client, _server, _) = fake_pair();
    let raw = client.initialize_json();
    let typed = serde_json::to_value(client.initialize_params()).unwrap();
    let mut dropped = Vec::new();
    // initializationOptions is an opaque Value and round-trips as is.
    missing(&raw, &typed, "", &mut dropped);
    assert!(
        dropped.is_empty(),
        "fields unknown to lsp-types: {dropped:?}"
    );
    let caps = &typed["capabilities"];
    assert_eq!(
        caps["textDocument"]["completion"]["completionItem"]["resolveSupport"]["properties"][2],
        "additionalTextEdits"
    );
    assert_eq!(
        caps["textDocument"]["signatureHelp"]["signatureInformation"]["activeParameterSupport"],
        true
    );
    assert_eq!(
        caps["textDocument"]["codeAction"]["resolveSupport"]["properties"][0],
        "edit"
    );
    assert_eq!(caps["workspace"]["semanticTokens"]["refreshSupport"], true);
    assert_eq!(caps["experimental"]["serverStatusNotification"], true);
    assert_eq!(typed["initializationOptions"]["files"]["watcher"], "server");
}

#[test]
fn a_fake_server_session_queues_before_initialize_then_serves_hover_completion_and_edits() {
    let (mut client, mut server, notified) = fake_pair();
    let file = Path::new("C:/work/demo proj/src/main.rs");
    let text = "fn main() {\n    let s = \"😀\"; s.len();\n}\n";

    // Before initialization: recorded and queued.
    client.did_open(file, "rust", text);
    client.did_change(file, &text.replace("main", "start"));
    assert_eq!(client.version(file), Some(2));
    let hover_params = lsp_types::HoverParams {
        text_document_position_params: TextDocumentPositionParams::new(
            TextDocumentIdentifier::new(path_to_uri(file)),
            Position::new(1, 18),
        ),
        work_done_progress_params: Default::default(),
    };
    let hover_id = client.request::<req::HoverRequest>(hover_params);
    // Position wrappers refuse to guess the encoding before initialization.
    let early = client.hover(file, CharPos::new(0, 0));
    let ev = client.poll();
    assert!(
        matches!(&ev[..], [LspEvent::Response { id, result: Err(e), .. }] if *id == early && e.code == -32002)
    );

    // LSPDBG-16: formatting with positions is refused too.
    let fmt = client.on_type_formatting(file, CharPos::new(0, 0), ';', 4, true);
    let ev = client.poll();
    assert!(
        matches!(&ev[..], [LspEvent::Response { id, result: Err(e), .. }] if *id == fmt && e.code == -32002),
        "LSPDBG-16 on_type_formatting_before_ready_is_rejected"
    );

    initialize(&mut server);
    poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Ready))
    });
    assert!(client.is_ready());
    assert!(notified.load(Ordering::SeqCst));
    assert_eq!(client.position_encoding(), Encoding::Utf16);
    assert!(client.capabilities().unwrap().hover_provider.is_some());

    server.recv_notification("initialized");
    let open: lsp_types::DidOpenTextDocumentParams =
        serde_json::from_value(server.recv_notification("textDocument/didOpen").params).unwrap();
    assert_eq!(open.text_document.version, 2);
    assert!(open.text_document.text.starts_with("fn start()"));
    assert!(uri_to_path(&open.text_document.uri).is_some_and(|p| same_path(&p, file)));
    let hover = server.recv_request("textDocument/hover");
    assert_eq!(hover.id, hover_id.into());

    // Server -> client traffic.
    let uri = path_to_uri(file);
    // The drive letter differently spelled: the same file on Windows.
    server.send(Notification::new(
        "textDocument/publishDiagnostics".into(),
        json!({ "uri": if cfg!(windows) { uri.as_str().replace("C:", "c%3A") } else { uri.as_str().to_string() }, "version": 2, "diagnostics": [
            { "range": { "start": { "line": 1, "character": 18 }, "end": { "line": 1, "character": 19 } }, "message": "unused" }
        ]}),
    ));
    server.send(Request::new(
        100.into(),
        "window/workDoneProgress/create".into(),
        json!({ "token": "rustAnalyzer/Indexing" }),
    ));
    server.send(Notification::new(
        "$/progress".into(),
        json!({ "token": "rustAnalyzer/Indexing", "value": { "kind": "begin", "title": "Indexing", "percentage": 0 } }),
    ));
    server.send(Notification::new(
        "$/progress".into(),
        json!({ "token": "rustAnalyzer/Indexing", "value": { "kind": "end" } }),
    ));
    server.send(Notification::new(
        "experimental/serverStatus".into(),
        json!({ "health": "ok", "quiescent": true }),
    ));
    server.send(Request::new(
        101.into(),
        "workspace/configuration".into(),
        json!({ "items": [{ "section": "rust-analyzer" }, { "section": "rust-analyzer.files.watcher" }, { "section": "editor" }] }),
    ));
    server.send(Request::new(
        102.into(),
        "workspace/semanticTokens/refresh".into(),
        Value::Null,
    ));
    server.send(Request::new(
        103.into(),
        "rust-analyzer/somethingNew".into(),
        Value::Null,
    ));
    server.send(Response::new_ok(
        hover.id,
        json!({ "contents": { "kind": "markdown", "value": "```rust\nlet s: &str\n```" } }),
    ));

    let events = poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Response { .. }))
    });
    let diag = events.iter().find_map(|e| match e {
        LspEvent::Diagnostics {
            path,
            version,
            diagnostics,
        } => Some((path, version, diagnostics)),
        _ => None,
    });
    let (path, version, diagnostics) = diag.expect("diagnostics");
    assert!(same_path(path, file));
    assert_eq!((*version, diagnostics.len()), (Some(2), 1));
    // The emoji is two UTF-16 units: LSP column 18 is char column 17 (`s` in `s.len()`).
    assert_eq!(
        client.from_lsp_range(file, diagnostics[0].range).start,
        CharPos::new(1, 17)
    );
    assert_eq!(
        client.to_lsp(file, CharPos::new(1, 17)),
        Position::new(1, 18)
    );
    assert!(events.iter().any(
        |e| matches!(e, LspEvent::Progress { title: Some(t), done: true, .. } if t == "Indexing")
    ));
    assert!(events.iter().any(|e| matches!(
        e,
        LspEvent::Status {
            quiescent: true,
            ..
        }
    )));
    assert!(events.iter().any(|e| matches!(e, LspEvent::Refresh { method } if method == "workspace/semanticTokens/refresh")));
    let LspEvent::Response { id, method, result } = events
        .into_iter()
        .find(|e| matches!(e, LspEvent::Response { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    assert_eq!((id, method.as_str()), (hover_id, "textDocument/hover"));
    let hover = LspClient::parse::<req::HoverRequest>(result.unwrap())
        .unwrap()
        .unwrap();
    assert!(
        matches!(hover.contents, lsp_types::HoverContents::Markup(m) if m.value.contains("&str"))
    );

    // The client answered the server requests in order.
    let mut answers = HashMap::new();
    for _ in 0..4 {
        match server.recv() {
            Message::Response(r) => {
                answers.insert(r.id.to_string(), r.response_result);
            }
            other => panic!("expected a response, got {other:?}"),
        }
    }
    assert_eq!(answers["100"].as_ref().unwrap(), &Value::Null);
    let config = answers["101"].as_ref().unwrap();
    assert_eq!(config[0]["procMacro"]["enable"], true);
    assert_eq!(config[1], "server");
    assert_eq!(config[2], Value::Null);
    assert_eq!(answers["102"].as_ref().unwrap(), &Value::Null);
    assert_eq!(answers["103"].as_ref().unwrap_err().code, -32601);

    // Incremental sync: only the edited region, in UTF-16 columns.
    let edited = text
        .replace("main", "start")
        .replace("s.len()", "s.chars()");
    client.did_change(file, &edited);
    let change: lsp_types::DidChangeTextDocumentParams =
        serde_json::from_value(server.recv_notification("textDocument/didChange").params).unwrap();
    assert_eq!(change.text_document.version, 3);
    let c = &change.content_changes[0];
    assert_eq!(
        c.range,
        Some(Range::new(Position::new(1, 20), Position::new(1, 23)))
    );
    assert_eq!(c.text, "chars");

    // Canceled requests: `$/cancelRequest` is sent and the answer dropped.
    let a = client.hover(file, CharPos::new(1, 4));
    let b = client.document_symbols(file);
    client.cancel(a);
    let ra = server.recv_request("textDocument/hover");
    let rb = server.recv_request("textDocument/documentSymbol");
    let cancel = server.recv_notification("$/cancelRequest");
    assert_eq!(cancel.params["id"], a);
    server.send(Response::new_err(
        ra.id,
        REQUEST_CANCELLED,
        "cancelled".into(),
    ));
    server.send(Response::new_ok(rb.id, json!([])));
    let events = poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Response { .. }))
    });
    let responses: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let LspEvent::Response { id, .. } = e {
                Some(*id)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(responses, vec![b]);

    client.did_close(file);
    assert!(!client.is_open(file));
    server.recv_notification("textDocument/didClose");

    // A request left pending when the server dies fails; then Exited.
    let orphan = client.workspace_symbols("x");
    server.recv_request("workspace/symbol");
    server.writer = None;
    let events = poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Exited(_)))
    });
    assert!(
        events
            .iter()
            .any(|e| matches!(e, LspEvent::Response { id, result: Err(_), .. } if *id == orphan))
    );
    assert!(!client.is_running());
    // Requests after exit fail locally instead of hanging.
    let late = client.hover(file, CharPos::default());
    assert!(
        matches!(&client.poll()[..], [LspEvent::Response { id, result: Err(_), .. }] if *id == late)
    );
}

#[test]
fn shutdown_sends_shutdown_then_exit() {
    let (mut client, mut server, _) = fake_pair();
    initialize(&mut server);
    poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Ready))
    });
    server.recv_notification("initialized");
    let handle = std::thread::spawn(move || {
        let r = server.recv_request("shutdown");
        server.send(Response::new_ok(r.id, Value::Null));
        server.recv_notification("exit");
    });
    client.shutdown();
    assert!(!client.is_running());
    handle.join().unwrap();
}

#[test]
fn files_changed_outside_reach_the_server_but_open_ones_do_not() {
    let (mut client, mut server, _) = fake_pair();
    initialize(&mut server);
    poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Ready))
    });
    server.recv_notification("initialized");
    let open = Path::new("C:/work/demo proj/src/main.rs");
    let other = Path::new("C:/work/demo proj/src/other.rs");
    client.did_open(open, "rust", "fn main() {}\n");
    server.recv_notification("textDocument/didOpen");
    client.did_change_watched_files(&[
        (open.to_path_buf(), lsp_types::FileChangeType::CHANGED),
        (other.to_path_buf(), lsp_types::FileChangeType::CREATED),
    ]);
    let p: lsp_types::DidChangeWatchedFilesParams = serde_json::from_value(
        server
            .recv_notification("workspace/didChangeWatchedFiles")
            .params,
    )
    .unwrap();
    assert_eq!(p.changes.len(), 1, "{p:?}");
    assert!(p.changes[0].uri.as_str().ends_with("/src/other.rs"));
    assert_eq!(p.changes[0].typ, lsp_types::FileChangeType::CREATED);
}

#[test]
fn html_requests_carry_their_positions() {
    let (mut client, mut server, _) = fake_pair();
    let file = Path::new("C:/work/demo proj/index.html");
    // A UTF-16 server: the emoji is two units before the tag.
    client.did_open(file, "html", "<p>\u{1F600}<div>\n");
    initialize(&mut server);
    poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Ready))
    });
    server.recv_notification("initialized");
    server.recv_notification("textDocument/didOpen");

    // The editor and linked-editing capabilities are announced.
    let caps =
        serde_json::to_value(client.initialize_params()).unwrap()["capabilities"]["textDocument"]
            .clone();
    assert!(
        caps["linkedEditingRange"].is_object()
            && caps["documentLink"].is_object()
            && caps["colorProvider"].is_object()
    );

    let id = client.html_auto_insert(file, CharPos::new(0, 9), "autoClose");
    let r = server.recv_request("html/autoInsert");
    assert_eq!(r.params["kind"], "autoClose");
    assert_eq!(r.params["position"], json!({ "line": 0, "character": 10 }));
    assert!(
        r.params["textDocument"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("index.html")
    );
    server.send(Response::new_ok(r.id, json!("$0</div>")));
    let ev = poll_until(&mut client, |e| {
        e.iter().any(|e| matches!(e, LspEvent::Response { .. }))
    });
    assert!(ev.iter().any(|e| matches!(e, LspEvent::Response { id: i, method, result: Ok(v) } if *i == id && method == "html/autoInsert" && v == "$0</div>")));

    client.linked_editing_range(file, CharPos::new(0, 6));
    let r = server.recv_request("textDocument/linkedEditingRange");
    assert_eq!(r.params["position"], json!({ "line": 0, "character": 7 }));
    client.selection_range(file, CharPos::new(0, 6));
    let r = server.recv_request("textDocument/selectionRange");
    assert_eq!(
        r.params["positions"][0],
        json!({ "line": 0, "character": 7 })
    );
    client.range_formatting(
        file,
        CharRange::new(CharPos::new(0, 0), CharPos::new(1, 0)),
        2,
        true,
    );
    let r = server.recv_request("textDocument/rangeFormatting");
    assert_eq!(r.params["options"]["tabSize"], 2);
    client.document_links(file);
    server.recv_request("textDocument/documentLink");
    client.document_colors(file);
    server.recv_request("textDocument/documentColor");
}

/// What tower-lsp (`craw lsp`) writes on Windows: CRLF line ends, and the optional Content-Type header.
#[test]
fn messages_are_read_with_crlf_framing_and_extra_headers() {
    let body = r#"{"jsonrpc":"2.0","id":1,"result":null}"#;
    let note = r#"{"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"Craw LSP initialized!"}}"#;
    let wire = format!(
        "Content-Length: {}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{body}Content-Length: {}\r\n\r\n{note}",
        body.len(),
        note.len()
    );
    let mut r = BufReader::new(wire.as_bytes());
    assert!(matches!(
        read_message(&mut r),
        Ok(Some(Message::Response(_)))
    ));
    assert!(
        matches!(read_message(&mut r), Ok(Some(Message::Notification(n))) if n.method == "window/logMessage")
    );
    assert!(matches!(read_message(&mut r), Ok(None)));
    // Lower-case header names and a length counted in bytes (multi-byte text).
    let text = r#"{"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"d\u00e9j\u00e0 vu \u65e5"}}"#;
    let raw = text.replace("\\u00e9", "\u{e9}");
    let wire = format!("content-length: {}\r\n\r\n{raw}", raw.len());
    assert!(matches!(
        read_message(&mut BufReader::new(wire.as_bytes())),
        Ok(Some(Message::Notification(_)))
    ));
}

/// Settings of the kind a language server is configured with: procMacro enabled in the options and in the `workspace/configuration` section.
fn test_settings() -> crate::lsp::ServerSettings {
    let config =
        serde_json::json!({ "procMacro": { "enable": true }, "files": { "watcher": "server" } });
    crate::lsp::ServerSettings {
        initialization_options: config.clone(),
        section: "rust-analyzer".into(),
        configuration: config,
    }
}

#[test]
fn disk_cache_keeps_more_than_64_files() {
    // LSPDBG-09
    let (client, _server, _) = fake_pair();
    let dir = std::env::temp_dir().join(format!("forge-disk-cache-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files: Vec<PathBuf> = (0..70)
        .map(|i| {
            let p = dir.join(format!("f{i}.txt"));
            std::fs::write(&p, "a\u{1F600}b\n").unwrap();
            p
        })
        .collect();
    let bad = dir.join("latin1.txt");
    std::fs::write(&bad, b"caf\xe9 \xf0\x9f\x98\x80x\n").unwrap();
    for _ in 0..2 {
        for p in files.iter().chain(std::iter::once(&bad)) {
            client.from_lsp(p, Position::new(0, 1));
        }
        if client.disk_reads.load(Ordering::Relaxed) == 0 {
            panic!("the files were not read at all");
        }
    }
    assert_eq!(client.disk_reads.load(Ordering::Relaxed), 71);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_clients_of_one_server_get_distinct_logs() {
    // LSPDBG-10
    let a = log_file_path(Path::new("rust-analyzer"), &[]).unwrap();
    let b = log_file_path(Path::new("rust-analyzer"), &[]).unwrap();
    assert_ne!(a, b);
    assert!(!a.starts_with(std::env::temp_dir().join("final-forge")));
}

#[cfg(unix)]
#[test]
fn abort_returns_quickly_and_kills_grandchildren() {
    // LSPDBG-17: the kill is off the calling thread and ends the whole tree.
    let dir = std::env::temp_dir().join(format!("lsp-abort-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let marker = dir.join("late.txt");
    let script = format!("(sleep 3; echo x > {}) & sleep 60", marker.display());
    let mut client = LspClient::start(
        Path::new("sh"),
        &["-c", &script],
        &dir,
        test_settings(),
        Box::new(|| {}),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    client.abort();
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "{:?}",
        t.elapsed()
    );
    std::thread::sleep(Duration::from_secs(4));
    assert!(!marker.exists(), "the grandchild outlived the server");
    let _ = std::fs::remove_dir_all(&dir);
}

fn borrow_diagnostic_json() -> lsp_types::Diagnostic {
    serde_json::from_value(json!({
        "range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 2}},
        "message": "borrow of moved value: `v`",
        "relatedInformation": [
            {"location": {"uri": "file:///C:/p/src/main.rs",
                "range": {"start": {"line": 2, "character": 8}, "end": {"line": 2, "character": 10}}},
             "message": "value moved here"},
            {"location": {"uri": "untitled:Untitled-1",
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}},
             "message": "x"},
            {"location": {"uri": "file:///C:/p/src/lib.rs",
                "range": {"start": {"line": 5, "character": 0}, "end": {"line": 5, "character": 3}}},
             "message": "defined here"}
        ]
    }))
    .unwrap()
}

#[test]
fn related_locations_keep_file_locations_in_order() {
    let d = borrow_diagnostic_json();
    let r = related_locations(&d);
    let path = |u: &str| uri_to_path(&u.parse::<Uri>().unwrap()).unwrap();
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].path, path("file:///C:/p/src/main.rs"));
    assert_eq!(r[0].message, "value moved here");
    assert_eq!((r[0].range.start.line, r[0].range.start.character), (2, 8));
    assert_eq!(r[1].path, path("file:///C:/p/src/lib.rs"));
    assert_eq!(r[1].message, "defined here");
    let mut plain = d.clone();
    plain.related_information = None;
    assert!(related_locations(&plain).is_empty());
}

/// A client with `text` open in `file`, connected to nothing, whose server takes changes as `sync` says.
fn client_with(file: &Path, text: &str, sync: TextDocumentSyncKind, enc: Encoding) -> LspClient {
    let (mut client, _server, _) = fake_pair();
    client.caps = Some(ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(sync)),
        ..Default::default()
    });
    client.encoding = enc;
    client.did_open(file, "rust", text);
    client
}

/// Where a diagnostic on `range` (line, from, to) of the text `version` is now.
fn moved(
    client: &LspClient,
    file: &Path,
    version: i32,
    (line, from, to): (u32, u32, u32),
) -> (Position, Position) {
    let range = Range::new(Position::new(line, from), Position::new(line, to));
    let mut d = [Diagnostic {
        range,
        ..Default::default()
    }];
    client.move_to_current(file, version, &mut d);
    (d[0].range.start, d[0].range.end)
}

fn at(line: u32, from: u32, to: u32) -> (Position, Position) {
    (Position::new(line, from), Position::new(line, to))
}

#[test]
fn diagnostics_of_an_older_text_move_through_the_changes_sent_since() {
    let file = Path::new("C:/p/src/main.rs");
    let text = "fn main() {\n    let b = 1;\n    let c = 2;\n}\n";
    let mut c = client_with(
        file,
        text,
        TextDocumentSyncKind::INCREMENTAL,
        Encoding::Utf16,
    );
    // A line that begins like the one it is put before.
    let v2 = text.replace("    let b", "    let a = 0;\n    let b");
    c.did_change(file, &v2);
    assert_eq!(moved(&c, file, 1, (1, 4, 7)), at(2, 4, 7));
    assert_eq!(
        moved(&c, file, 1, (0, 3, 7)),
        at(0, 3, 7),
        "above the change"
    );
    assert_eq!(
        moved(&c, file, 2, (1, 4, 7)),
        at(1, 4, 7),
        "of this very text"
    );
    // Taken out again.
    c.did_change(file, text);
    assert_eq!(moved(&c, file, 1, (1, 4, 7)), at(1, 4, 7));
    assert_eq!(moved(&c, file, 2, (2, 4, 7)), at(1, 4, 7));
    // On its line, in the server's columns; text that is gone leaves an empty range.
    c.did_change(file, &text.replace("b = 1", "b = '\u{1F600}' + 1"));
    assert_eq!(moved(&c, file, 3, (1, 12, 13)), at(1, 19, 20));
    c.did_change(file, "fn main() {\n}\n");
    assert_eq!(moved(&c, file, 4, (2, 8, 9)), at(1, 0, 0));
}

#[test]
fn only_the_places_in_the_changed_file_move() {
    let d = borrow_diagnostic_json();
    let file = uri_to_path(&"file:///C:/p/src/main.rs".parse::<Uri>().unwrap()).unwrap();
    let mut c = client_with(
        &file,
        "a\nb\nc\n",
        TextDocumentSyncKind::INCREMENTAL,
        Encoding::Utf8,
    );
    c.did_change(&file, "new\na\nb\nc\n");
    let mut late = [d.clone()];
    c.move_to_current(&file, 1, &mut late);
    let lines = |d: &Diagnostic| {
        let related = related_locations(d);
        related
            .iter()
            .map(|r| r.range.start.line)
            .collect::<Vec<_>>()
    };
    assert_eq!((lines(&d), lines(&late[0])), (vec![2, 5], vec![3, 5]));
}

#[test]
fn diagnostics_stay_when_the_changes_since_are_not_known() {
    let file = Path::new("C:/p/src/main.rs");
    let text = |n: usize| format!("{}x\n", "\n".repeat(n));
    let mut c = client_with(
        file,
        &text(0),
        TextDocumentSyncKind::INCREMENTAL,
        Encoding::Utf16,
    );
    for n in 1..=KEPT_CHANGES + 1 {
        c.did_change(file, &text(n));
    }
    let kept = KEPT_CHANGES as u32;
    assert_eq!(moved(&c, file, 1, (0, 0, 1)), at(0, 0, 1), "too long ago");
    assert_eq!(moved(&c, file, 2, (1, 0, 1)), at(1 + kept, 0, 1));
    assert_eq!(
        moved(&c, file, 1000, (0, 0, 1)),
        at(0, 0, 1),
        "no such text yet"
    );

    let mut c = client_with(file, &text(0), TextDocumentSyncKind::FULL, Encoding::Utf16);
    c.did_change(file, &text(1));
    assert_eq!(moved(&c, file, 1, (0, 0, 1)), at(0, 0, 1));
}

#[test]
fn an_older_set_than_the_last_is_not_accepted() {
    let file = Path::new("C:/p/src/main.rs");
    let mut c = client_with(
        file,
        "a\n",
        TextDocumentSyncKind::INCREMENTAL,
        Encoding::Utf16,
    );
    c.did_change(file, "b\n");
    assert!(
        c.accept_published(file, 1, &mut []),
        "late, but the newest there is"
    );
    assert!(c.accept_published(file, 2, &mut []));
    assert!(!c.accept_published(file, 1, &mut []));
    // Opened again: its versions start again.
    c.did_close(file);
    c.did_open(file, "rust", "a\n");
    assert!(c.accept_published(file, 1, &mut []));
}
