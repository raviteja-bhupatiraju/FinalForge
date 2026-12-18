//! The AI Assistant against a local mock server that serves canned
//! Server-Sent Events: streaming assembly, a tool call's round trip, the
//! OpenAI and Anthropic wire formats, mentions and project instructions,
//! the review of proposed edits (accept and reject per hunk), inline
//! completions (Tab accepts, Esc dismisses), chats kept on disk, the
//! MCP tool list with the features' tools, confirmations of destructive
//! tools, and keys that never reach a command line, a file or the
//! transcript.  One live smoke test with the configured provider
//! (Gemini) is ignored by default.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::assistant::{self, AssistantConfig};
use final_forge::designer::ide::features::assistant::{AssistantFeature, Caller, Confirm};
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use serde_json::{Value, json};

// ---- the mock server ----------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Req {
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Req {
    fn header(&self, k: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.as_str())
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

struct Mock {
    port: u16,
    requests: Arc<Mutex<Vec<Req>>>,
}

impl Mock {
    /// Serves `responses` (SSE bodies) in order, one per request.
    fn new(responses: Vec<String>) -> Mock {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
        let reqs = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (reqs, queue) = (reqs.clone(), queue.clone());
                std::thread::spawn(move || {
                    let mut out = stream.try_clone().unwrap();
                    let mut r = BufReader::new(stream);
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let path = line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .to_string();
                    let mut headers = Vec::new();
                    loop {
                        let mut h = String::new();
                        if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                            break;
                        }
                        if let Some((k, v)) = h.split_once(':') {
                            headers.push((k.trim().to_string(), v.trim().to_string()));
                        }
                    }
                    let len = headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    let mut body = vec![0; len];
                    let _ = r.read_exact(&mut body);
                    reqs.lock().unwrap().push(Req {
                        path,
                        headers,
                        body: String::from_utf8_lossy(&body).to_string(),
                    });
                    let resp = queue
                        .lock()
                        .unwrap()
                        .pop_front()
                        .unwrap_or_else(|| oa_text(&["(no more canned answers)"]));
                    // `HTTP 429\n{body}`: an error status with a JSON body.
                    if let Some(rest) = resp.strip_prefix("HTTP ") {
                        let (code, body) = rest.split_once('\n').unwrap_or((rest, ""));
                        let _ = write!(
                            out,
                            "HTTP/1.1 {code} Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        return;
                    }
                    let _ = write!(
                        out,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
                    );
                    // In pieces, as a real stream comes.
                    for chunk in resp.split_inclusive("\n\n") {
                        let _ = out.write_all(chunk.as_bytes());
                        let _ = out.flush();
                        std::thread::sleep(Duration::from_millis(5));
                    }
                });
            }
        });
        Mock { port, requests }
    }

    fn requests(&self) -> Vec<Req> {
        self.requests.lock().unwrap().clone()
    }

    fn config(&self, api: &str, key_env: &str) -> AssistantConfig {
        AssistantConfig {
            provider: if api == "anthropic" {
                "anthropic".into()
            } else {
                "custom".into()
            },
            base_url: format!("http://127.0.0.1:{}/v1", self.port),
            model: if api == "anthropic" {
                "claude-haiku-5-5".into()
            } else {
                "mock-model".into()
            },
            key_env: key_env.into(),
            api_key: String::new(),
            auto_approve: true,
            mcp_port: 0,
            api: api.into(),
            max_tokens: 1000,
            mode: assistant::ApprovalMode::Ask,
            mcp: Default::default(),
            plain_http_host: String::new(),
        }
    }
}

/// An OpenAI-style stream of text pieces (and usage).
fn oa_text(pieces: &[&str]) -> String {
    let mut s = String::new();
    for p in pieces {
        s.push_str(&format!(
            "data: {}\n\n",
            json!({"choices": [{"index": 0, "delta": {"content": p}}]})
        ));
    }
    s.push_str(&format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 1200, "completion_tokens": 34}})));
    s.push_str("data: [DONE]\n\n");
    s
}

/// An OpenAI-style stream asking for one tool call (its arguments in two
/// pieces).
fn oa_tool(id: &str, name: &str, args: Value) -> String {
    let a = args.to_string();
    let (x, y) = a.split_at(a.len() / 2);
    let mut s = String::new();
    s.push_str(&format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {"role": "assistant", "tool_calls": [{"index": 0, "id": id, "type": "function", "function": {"name": name, "arguments": x}}]}}]})));
    s.push_str(&format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "function": {"arguments": y}}]}, "finish_reason": "tool_calls"}]})));
    s.push_str("data: [DONE]\n\n");
    s
}

fn an_event(v: Value) -> String {
    format!("event: {}\ndata: {v}\n\n", v["type"].as_str().unwrap())
}

/// An Anthropic stream: optional text, optional tool use.
fn an_stream(text: &str, tool: Option<(&str, &str, Value)>) -> String {
    let mut s = an_event(
        json!({"type": "message_start", "message": {"id": "m1", "role": "assistant", "content": [], "usage": {"input_tokens": 50, "cache_read_input_tokens": 4000, "cache_creation_input_tokens": 0, "output_tokens": 1}}}),
    );
    let mut i = 0;
    if !text.is_empty() {
        s += &an_event(
            json!({"type": "content_block_start", "index": i, "content_block": {"type": "text", "text": ""}}),
        );
        for w in text.split_inclusive(' ') {
            s += &an_event(
                json!({"type": "content_block_delta", "index": i, "delta": {"type": "text_delta", "text": w}}),
            );
        }
        s += &an_event(json!({"type": "content_block_stop", "index": i}));
        i += 1;
    }
    let stop = if let Some((id, name, input)) = tool {
        s += &an_event(
            json!({"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}}),
        );
        let a = input.to_string();
        let (x, y) = a.split_at(a.len() / 2);
        s += &an_event(
            json!({"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": x}}),
        );
        s += &an_event(
            json!({"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": y}}),
        );
        s += &an_event(json!({"type": "content_block_stop", "index": i}));
        "tool_use"
    } else {
        "end_turn"
    };
    s += &an_event(
        json!({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 25}}),
    );
    s += &an_event(json!({"type": "message_stop"}));
    s
}

// ---- the IDE ---------------------------------------------------------------------------------

pub(crate) fn new_ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

pub(crate) fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_ai_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn set_key(var: &str, value: &str) {
    // SAFETY: a variable only these tests read, each test its own.
    unsafe { std::env::set_var(var, value) };
}

pub(crate) fn pump_until(
    app: &mut App,
    what: &str,
    secs: u64,
    mut done: impl FnMut(&mut App) -> bool,
) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        if done(app) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(secs),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_idle(app: &mut App, ide: Handle<Ide>) {
    pump_until(app, "the assistant's answer", 60, |app| {
        !app[ide].assistant.busy
    });
}

fn ask(app: &mut App, ide: Handle<Ide>, text: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_send(app, text));
}

fn exec(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
}

pub(crate) fn set_project(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    let d = dir.to_path_buf();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(d)));
}

// ---- tests ----------------------------------------------------------------------------------

#[test]
fn a_streamed_answer_assembles_shows_usage_and_attaches_mentions() {
    final_forge::register_languages();
    let mock = Mock::new(vec![oa_text(&["The file ", "says ", "**hello**."])]);
    set_key("RS_AI_TEST_KEY_STREAM", "sk-stream-123");
    let (mut app, ide) = new_ide();
    let dir = folder("stream");
    std::fs::write(dir.join("a.txt"), "hello from a\n").unwrap();
    std::fs::write(dir.join("CLAUDE.md"), "Always answer in haiku.").unwrap();
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config = mock.config("openai", "RS_AI_TEST_KEY_STREAM");
    // The empty chat explains mentions and shortcuts.
    let help = app[ide].assistant_transcript(&app);
    assert!(
        help.contains("#selection")
            && help.contains("@src/main.rs")
            && help.contains("Tab accepts")
            && help.contains("CLAUDE.md"),
        "{help}"
    );
    ask(&mut app, ide, "What does @a.txt say? #problems");
    assert!(app[ide].assistant.busy);
    wait_idle(&mut app, ide);
    let t = app[ide].assistant_transcript(&app);
    assert!(
        t.contains("You\nWhat does @a.txt say?")
            && t.contains("Assistant\nThe file says **hello**."),
        "{t}"
    );
    assert!(
        app[ide].assistant.deltas_shown >= 3,
        "streamed token by token"
    );
    assert!(
        app[ide]
            .assistant_usage_text(&app)
            .contains("1.2k in · 34 out"),
        "{}",
        app[ide].assistant_usage_text(&app)
    );
    let reqs = mock.requests();
    assert_eq!(reqs.len(), 1);
    let r = &reqs[0];
    assert_eq!(r.path, "/v1/chat/completions");
    assert_eq!(r.header("authorization"), Some("Bearer sk-stream-123"));
    let b = r.json();
    assert_eq!(b["stream"], true);
    assert_eq!(b["model"], "mock-model");
    // The project's instructions, the mentions' context.
    assert!(
        b["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("Always answer in haiku.")
    );
    let user = b["messages"][1]["content"].as_str().unwrap();
    assert!(
        user.contains("<context what=\"file a.txt\">\nhello from a"),
        "{user}"
    );
    assert!(user.contains("<context what=\"problems\">"), "{user}");
    // The new features' tools go with it.
    let names: Vec<&str> = b["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    for n in [
        "read_file",
        "run_tests",
        "git_status",
        "lsp_definition",
        "debug_evaluate",
        "terminal_run",
    ] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
}

#[test]
fn a_tool_call_round_trips() {
    final_forge::register_languages();
    let mock = Mock::new(vec![
        oa_tool("call_7", "read_file", json!({"path": "notes.txt"})),
        oa_text(&["It says ", "42."]),
    ]);
    let (mut app, ide) = new_ide();
    let dir = folder("tool");
    std::fs::write(dir.join("notes.txt"), "the answer is 42\n").unwrap();
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config = mock.config("openai", "");
    ask(&mut app, ide, "What is in notes.txt?");
    wait_idle(&mut app, ide);
    let t = app[ide].assistant_transcript(&app);
    assert!(
        t.contains("\u{25b8} read_file  notes.txt") && t.contains("It says 42."),
        "{t}"
    );
    let reqs = mock.requests();
    assert_eq!(reqs.len(), 2);
    let m = reqs[1].json()["messages"].as_array().unwrap().clone();
    let call = m.iter().find(|x| x["role"] == "assistant").unwrap();
    assert_eq!(call["tool_calls"][0]["id"], "call_7");
    assert_eq!(
        call["tool_calls"][0]["function"]["arguments"],
        "{\"path\":\"notes.txt\"}"
    );
    let result = m.iter().find(|x| x["role"] == "tool").unwrap();
    assert_eq!(result["tool_call_id"], "call_7");
    assert!(
        result["content"]
            .as_str()
            .unwrap()
            .contains("the answer is 42")
    );
    // No key: no Authorization header.
    assert_eq!(reqs[0].header("authorization"), None);
}

#[test]
fn the_anthropic_wire_format_streams_tools_and_caches() {
    final_forge::register_languages();
    let mock = Mock::new(vec![
        an_stream(
            "Let me look.",
            Some(("toolu_1", "get_ide_state", json!({}))),
        ),
        an_stream("Nothing is open.", None),
    ]);
    set_key("RS_AI_TEST_KEY_ANT", "sk-ant-test-456");
    let (mut app, ide) = new_ide();
    app[ide].assistant.config = mock.config("anthropic", "RS_AI_TEST_KEY_ANT");
    ask(&mut app, ide, "What is open?");
    wait_idle(&mut app, ide);
    let t = app[ide].assistant_transcript(&app);
    assert!(
        t.contains("Let me look.") && t.contains("get_ide_state") && t.contains("Nothing is open."),
        "{t}"
    );
    let reqs = mock.requests();
    assert_eq!(reqs.len(), 2);
    let r = &reqs[0];
    assert_eq!(r.path, "/v1/messages");
    assert_eq!(r.header("x-api-key"), Some("sk-ant-test-456"));
    assert_eq!(r.header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(r.header("authorization"), None);
    let b = r.json();
    assert_eq!(b["stream"], true);
    assert_eq!(b["model"], "claude-haiku-5-5");
    assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
    let tools = b["tools"].as_array().unwrap();
    assert!(
        tools
            .iter()
            .any(|t| t["name"] == "read_file" && t["input_schema"]["type"] == "object")
    );
    assert_eq!(tools.last().unwrap()["cache_control"]["type"], "ephemeral");
    // The tool's result goes back as a tool_result block.
    let b2 = reqs[1].json();
    let msgs = b2["messages"].as_array().unwrap();
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(msgs[1]["content"][1]["type"], "tool_use");
    assert_eq!(msgs[1]["content"][1]["id"], "toolu_1");
    let last = msgs.last().unwrap();
    assert_eq!(last["role"], "user");
    assert_eq!(last["content"][0]["type"], "tool_result");
    assert_eq!(last["content"][0]["tool_use_id"], "toolu_1");
    // Usage: cached input counted (and Haiku's price known).
    let u = app[ide].assistant_usage_text(&app);
    assert!(u.contains("cached") && u.contains('$'), "{u}");
}

#[test]
fn proposed_edits_are_reviewed_hunk_by_hunk() {
    final_forge::register_languages();
    let new = "one\nTWO\nthree\nfour\nFIVE\n";
    let mock = Mock::new(vec![
        oa_tool("c1", "write_file", json!({"path": "a.txt", "content": new})),
        oa_text(&["Done."]),
        oa_tool(
            "c2",
            "edit_file",
            json!({"path": "a.txt", "old_text": "three", "new_text": "3"}),
        ),
        oa_text(&["OK."]),
    ]);
    let (mut app, ide) = new_ide();
    let dir = folder("review");
    let a = dir.join("a.txt");
    std::fs::write(&a, "one\ntwo\nthree\nfour\nfive\n").unwrap();
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config = mock.config("openai", "");
    ask(&mut app, ide, "Capitalize two and five.");
    pump_until(&mut app, "the review tab", 60, |app| {
        !app[ide].assistant_reviews().is_empty()
    });
    let (_, hunks, decided) = app[ide].assistant_reviews()[0].clone();
    assert_eq!((hunks, decided), (2, 0));
    // Nothing is written before the review.
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "one\ntwo\nthree\nfour\nfive\n"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_review_decide(app, Some(0), true));
    assert_eq!(app[ide].assistant_reviews()[0].2, 1);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_review_decide(app, Some(1), false));
    assert!(app[ide].assistant_reviews().is_empty());
    wait_idle(&mut app, ide);
    assert_eq!(
        std::fs::read_to_string(&a).unwrap().replace("\r\n", "\n"),
        "one\nTWO\nthree\nfour\nfive\n"
    );
    let tool = mock.requests()[1].json()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m["role"] == "tool")
        .cloned()
        .unwrap();
    assert!(
        tool["content"].as_str().unwrap().contains("1 of 2 hunks"),
        "{tool}"
    );

    // A rejected edit leaves the file alone and tells the model.
    ask(&mut app, ide, "Make three a digit.");
    pump_until(&mut app, "the second review", 60, |app| {
        !app[ide].assistant_reviews().is_empty()
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_review_decide(app, None, false));
    wait_idle(&mut app, ide);
    assert!(std::fs::read_to_string(&a).unwrap().contains("three"));
    let tool = mock.requests()[3].json()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m["role"] == "tool")
        .cloned()
        .unwrap();
    assert!(
        tool["content"].as_str().unwrap().contains("rejected"),
        "{tool}"
    );
}

#[test]
fn inline_completions_accept_with_tab_and_dismiss_with_esc() {
    final_forge::register_languages();
    let mock = Mock::new(vec![oa_text(&["40 ", "+ 2;"]), oa_text(&["0;"])]);
    let (mut app, ide) = new_ide();
    let dir = folder("inline");
    let f = dir.join("main.rs");
    std::fs::write(&f, "fn main() {\n    let x = \n}\n").unwrap();
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config = mock.config("openai", "");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &f, None));
    let editor = app[ide].editor_of(&f).unwrap();
    app[editor].set_caret(ccl::extra::TextPos::new(1, 12), false);
    app.set_focus(editor.id());
    let shown = |app: &App| {
        app[ide]
            .feature::<AssistantFeature>()
            .and_then(|a| a.inline.shown())
    };
    // Alt+\ asks at once (inline completions are off by default).
    exec(&mut app, ide, "AI.TriggerInline");
    pump_until(&mut app, "the suggestion", 30, |app| shown(app).is_some());
    assert_eq!(shown(&app).as_deref(), Some("40 + 2;"));
    let d = app[ide].decorations_of(&app, &f, "ai").expect("ghost text");
    assert!(d.ghost.iter().any(|g| g.text.starts_with("40 + 2;")));
    // The FIM prompt: the text around the caret.
    let user = mock.requests()[0].json()["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(user.contains("let x = <|cursor|>\n}"), "{user}");
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    app.pump(1);
    assert_eq!(app[editor].line_text(1), "    let x = 40 + 2;");
    assert!(shown(&app).is_none());
    // Esc dismisses the next one.
    app[editor].set_text("fn main() {\n    let y = \n}\n");
    app[editor].set_caret(ccl::extra::TextPos::new(1, 12), false);
    exec(&mut app, ide, "AI.TriggerInline");
    pump_until(&mut app, "another suggestion", 30, |app| {
        shown(app).is_some()
    });
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.pump(1);
    assert!(shown(&app).is_none());
    assert_eq!(app[editor].line_text(1), "    let y = ");
    assert!(
        app[ide]
            .decorations_of(&app, &f, "ai")
            .is_none_or(|d| d.is_empty())
    );
    // The toggle is a checked menu item and a status item.
    assert!(!app[ide].command_checked(&app, IdeCommand::Ext(ExtCommand("AI.ToggleInline"))));
    exec(&mut app, ide, "AI.ToggleInline");
    assert!(app[ide].command_checked(&app, IdeCommand::Ext(ExtCommand("AI.ToggleInline"))));
}

#[test]
fn mcp_file_edits_wait_for_the_review_too() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("mcp_review");
    let a = dir.join("a.txt");
    std::fs::write(&a, "one\ntwo\nthree\n").unwrap();
    set_project(&mut app, ide, &dir);
    assert!(app[ide].assistant.config.review_edits(), "on by default");
    let result: Arc<Mutex<Option<Result<String, String>>>> = Arc::new(Mutex::new(None));
    let r = result.clone();
    // An agent over MCP edits a file: a review tab, nothing written yet.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool_guarded(
            app,
            Caller::Mcp,
            "edit_file",
            &json!({"path": "a.txt", "old_text": "two", "new_text": "TWO"}),
            Box::new(move |_, x| *r.lock().unwrap() = Some(x)),
        )
    });
    app.pump(2);
    assert_eq!(app[ide].assistant_reviews().len(), 1, "a review tab");
    assert!(
        result.lock().unwrap().is_none(),
        "the agent waits for the user"
    );
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\ntwo\nthree\n");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_review_decide(app, None, true));
    pump_until(&mut app, "the answer", 30, |_| {
        result.lock().unwrap().is_some()
    });
    assert!(result.lock().unwrap().take().unwrap().is_ok());
    assert_eq!(
        std::fs::read_to_string(&a).unwrap().replace("\r\n", "\n"),
        "one\nTWO\nthree\n"
    );
    // Rejected: the file stays and the agent hears it.
    let r = result.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool_guarded(
            app,
            Caller::Mcp,
            "write_file",
            &json!({"path": "a.txt", "content": "gone\n"}),
            Box::new(move |_, x| *r.lock().unwrap() = Some(x)),
        )
    });
    app.pump(2);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_review_decide(app, None, false));
    pump_until(&mut app, "the rejection", 30, |_| {
        result.lock().unwrap().is_some()
    });
    let answer = result.lock().unwrap().take().unwrap();
    assert!(format!("{answer:?}").contains("rejected"), "{answer:?}");
    assert!(std::fs::read_to_string(&a).unwrap().contains("TWO"));
}

#[test]
fn inline_completions_work_in_the_middle_of_a_line() {
    final_forge::register_languages();
    // The model repeats what follows the caret: it is left out.
    let mock = Mock::new(vec![oa_text(&["&config, ", "&data);"])]);
    let (mut app, ide) = new_ide();
    let dir = folder("inline_mid");
    let f = dir.join("main.rs");
    std::fs::write(&f, "fn main() {\n    let v = compute(&data);\n}\n").unwrap();
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config = mock.config("openai", "");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &f, None));
    let editor = app[ide].editor_of(&f).unwrap();
    // After `compute(`, before `&data);`.
    app[editor].set_caret(ccl::extra::TextPos::new(1, 20), false);
    app.set_focus(editor.id());
    let shown = |app: &App| {
        app[ide]
            .feature::<AssistantFeature>()
            .and_then(|a| a.inline.shown())
    };
    exec(&mut app, ide, "AI.TriggerInline");
    pump_until(&mut app, "the suggestion", 30, |app| shown(app).is_some());
    assert_eq!(shown(&app).as_deref(), Some("&config, "));
    let user = mock.requests()[0].json()["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        user.contains("let v = compute(<|cursor|>&data);\n}"),
        "{user}"
    );
    // Shown inline at the caret, the rest of the line after it.
    let d = app[ide].decorations_of(&app, &f, "ai").expect("ghost text");
    let g = d
        .ghost
        .iter()
        .find(|g| g.text == "&config, ")
        .expect("the ghost text");
    assert_eq!((g.line, g.col), (1, Some(20)));
    // Tab inserts it before the rest of the line.
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    app.pump(1);
    assert_eq!(
        app[editor].line_text(1),
        "    let v = compute(&config, &data);"
    );
    // Inside a word (`com|pute`) nothing is asked.
    app[editor].set_caret(ccl::extra::TextPos::new(1, 15), false);
    exec(&mut app, ide, "AI.TriggerInline");
    app.pump(2);
    assert_eq!(mock.requests().len(), 1);
}

#[test]
fn mcp_lists_the_features_tools_and_destructive_tools_ask() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let list = app[ide].mcp_tool_list();
    let names: Vec<&str> = list.iter().filter_map(|t| t["name"].as_str()).collect();
    for n in [
        "run_tests",
        "test_results",
        "debug_set_breakpoint",
        "debug_evaluate",
        "debug_stack",
        "git_status",
        "git_diff",
        "git_commit",
        "lsp_definition",
        "lsp_references",
        "lsp_hover",
        "lsp_rename",
        "terminal_run",
        "run_clippy",
        "deps_list",
        "read_file",
    ] {
        assert!(names.contains(&n), "{n} missing from {names:?}");
    }
    let commit = list.iter().find(|t| t["name"] == "git_commit").unwrap();
    assert_eq!(commit["annotations"]["destructiveHint"], true);
    // Over the wire too.
    let run: final_forge::designer::mcp::ToolRunner = Arc::new(|_, _, tx| {
        let _ = tx.send(Ok("ok".into()));
    });
    let port = final_forge::designer::mcp::serve(0, list.clone(), run).unwrap();
    let answer =
        final_forge::designer::mcp::post(port, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap()
            .unwrap();
    assert!(answer.contains("\"lsp_hover\"") && answer.contains("\"terminal_run\""));

    // A destructive tool asks: denied, then always allowed in this project.
    let dir = folder("perm");
    std::fs::write(dir.join("gone.txt"), "x").unwrap();
    set_project(&mut app, ide, &dir);
    let perm_file = dir.join("perm.txt");
    app[ide].assistant.permissions =
        final_forge::ai::permissions::Permissions::load(perm_file.clone());
    let result = Arc::new(Mutex::new(None));
    let call = |app: &mut App, r: Arc<Mutex<Option<Result<String, String>>>>| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.call_tool_guarded(
                app,
                Caller::Mcp,
                "delete_path",
                &json!({"path": "gone.txt"}),
                Box::new(move |_, x| *r.lock().unwrap() = Some(x)),
            )
        });
    };
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    call(&mut app, result.clone());
    assert!(
        result
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .unwrap_err()
            .contains("did not allow")
    );
    assert!(dir.join("gone.txt").exists());
    app[ide].assistant.confirm_answer = Some(Confirm::AlwaysAllow);
    call(&mut app, result.clone());
    assert!(result.lock().unwrap().take().unwrap().is_ok());
    assert!(!dir.join("gone.txt").exists());
    assert!(
        std::fs::read_to_string(&perm_file)
            .unwrap()
            .contains("delete_path")
    );
    // Allowed now without asking (a denial would not be consulted).
    std::fs::write(dir.join("gone.txt"), "x").unwrap();
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    call(&mut app, result.clone());
    assert!(result.lock().unwrap().take().unwrap().is_ok());

    // A tool that waits (a shell command) answers from the idle loop.
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    let r2 = result.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool_guarded(
            app,
            Caller::Mcp,
            "terminal_run",
            &json!({"command": "echo from-the-shell"}),
            Box::new(move |_, x| *r2.lock().unwrap() = Some(x)),
        )
    });
    pump_until(&mut app, "the command", 60, |_| {
        result.lock().unwrap().is_some()
    });
    let out = result.lock().unwrap().take().unwrap().unwrap();
    assert!(
        out.contains("Exit code 0") && out.contains("from-the-shell"),
        "{out}"
    );
    // Feature tools answer plainly when they cannot work.
    let r3 = result.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool(
            app,
            "git_status",
            &json!({}),
            Box::new(move |_, x| *r3.lock().unwrap() = Some(x)),
        )
    });
    let st = result.lock().unwrap().take().unwrap();
    assert!(
        st.as_ref()
            .is_err_and(|e| e.contains("not in a git repository"))
            || st.is_ok(),
        "{st:?}"
    );
}

#[test]
fn chats_are_kept_and_keys_never_leave_the_environment() {
    final_forge::register_languages();
    let secret = "sk-NEVER-LOG-ME-789";
    set_key("RS_AI_TEST_KEY_SECRET", secret);
    let mock = Mock::new(vec![
        oa_text(&["First answer."]),
        oa_text(&["Second answer."]),
    ]);
    let settings = folder("settings");
    let file = settings.join("assistant.txt");
    let mut c = mock.config("openai", "RS_AI_TEST_KEY_SECRET");
    c.mcp_port = 0;
    c.save(&file).unwrap();
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_assistant_file(app, file.clone()));
    ask(&mut app, ide, "First question about parsing");
    wait_idle(&mut app, ide);
    exec(&mut app, ide, "AI.NewChat");
    ask(&mut app, ide, "Second question");
    wait_idle(&mut app, ide);
    let titles = app[ide].assistant_chat_titles(&app);
    assert!(
        titles.contains(&"First question about parsing".to_string())
            && titles.contains(&"Second question".to_string()),
        "{titles:?}"
    );
    let chats = final_forge::ai::chats::ChatStore::new(settings.join("assistant-chats")).list();
    assert_eq!(chats.len(), 2);
    // A new IDE brings the newest chat back.
    let (mut app2, ide2) = new_ide();
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_assistant_file(app, file.clone()));
    assert!(
        app2[ide2]
            .assistant_transcript(&app2)
            .contains("Second answer.")
    );
    // The key went to the server in a header...
    assert!(
        mock.requests()
            .iter()
            .all(|r| r.header("authorization") == Some(&format!("Bearer {secret}")))
    );
    // ...and nowhere else: not curl's command line, not a file, not the
    // transcript or the status.
    assert!(
        !assistant::curl_args("http://x/v1/chat/completions", true)
            .concat()
            .contains(secret)
    );
    for f in std::fs::read_dir(&settings)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .chain(
            std::fs::read_dir(settings.join("assistant-chats"))
                .unwrap()
                .flatten()
                .map(|e| e.path()),
        )
    {
        if f.is_file() {
            assert!(
                !std::fs::read_to_string(&f)
                    .unwrap_or_default()
                    .contains(secret),
                "{} holds the key",
                f.display()
            );
        }
    }
    assert!(!app[ide].assistant_transcript(&app).contains(secret));
    assert!(!app[ide].last_message.contains(secret));
    // No request body is left behind in the temporary folder.
    // (The other tests of this process may have a request in flight: its
    // body goes when it ends, a leaked one never does.)
    let leftovers = || -> Vec<PathBuf> {
        // A temporary folder that does not exist holds no leftovers.
        std::fs::read_dir(std::env::temp_dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().is_some_and(|n| {
                    n.to_string_lossy()
                        .starts_with(&format!("final-forge-ai-{}-", std::process::id()))
                })
            })
            .collect()
    };
    let started = std::time::Instant::now();
    while !leftovers().is_empty() && started.elapsed() < std::time::Duration::from_secs(10) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        leftovers().is_empty(),
        "{:?}",
        leftovers()
            .iter()
            .map(|p| std::fs::read_to_string(p)
                .unwrap_or_default()
                .chars()
                .take(400)
                .collect::<String>())
            .collect::<Vec<_>>()
    );
}

#[test]
fn editor_entry_points_and_commit_messages_ask_the_model() {
    final_forge::register_languages();
    let mock = Mock::new(vec![
        oa_text(&["It adds."]),
        oa_text(&["Tests written."]),
        oa_text(&["Add the area function\n\nIt computes a circle's area."]),
    ]);
    let (mut app, ide) = new_ide();
    let dir = folder("entry");
    let f = dir.join("lib.rs");
    std::fs::write(&f, "pub fn area(r: f64) -> f64 {\n    3.14 * r * r\n}\n").unwrap();
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config = mock.config("openai", "");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &f, None));
    // The editor's context menu has the AI's items.
    let popup = app[ide].code_popup().unwrap();
    // (In the AI Assistant submenu.)
    let items: Vec<String> = app
        .menu_entries(popup)
        .into_iter()
        .map(|e| e.path)
        .collect();
    for c in ["Explain with AI", "Fix with AI", "Generate Tests with AI"] {
        assert!(
            items.iter().any(|i| i == &format!("AI Assistant/{c}")),
            "{c} in {items:?}"
        );
    }
    let editor = app[ide].editor_of(&f).unwrap();
    app[editor].set_caret(ccl::extra::TextPos::new(1, 4), false);
    exec(&mut app, ide, "AI.Explain");
    wait_idle(&mut app, ide);
    let user = mock.requests()[0].json()["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        user.starts_with("Explain fn area in lib.rs") && user.contains("3.14 * r * r"),
        "{user}"
    );
    exec(&mut app, ide, "AI.GenerateTests");
    wait_idle(&mut app, ide);
    let msgs = mock.requests()[1].json()["messages"]
        .as_array()
        .unwrap()
        .clone();
    let last_user = msgs.iter().rev().find(|m| m["role"] == "user").unwrap()["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        last_user.contains("#[cfg(test)] mod tests") && last_user.contains("run_tests"),
        "{last_user}"
    );

    // Source Control's Generate: a message from the diff.
    let git = final_forge::vcs::git::Git::find().expect("git is installed");
    for args in [
        &["init"][..],
        &["config", "user.name", "Ada"],
        &["config", "user.email", "ada@example.com"],
        &["add", "-A"],
        &["commit", "-m", "start"],
    ] {
        assert!(git.run(&dir, args).ok);
    }
    std::fs::write(
        &f,
        "pub fn area(r: f64) -> f64 {\n    std::f64::consts::PI * r * r\n}\n",
    )
    .unwrap();
    exec(&mut app, ide, "AI.GenerateCommitMessage");
    pump_until(&mut app, "the commit message", 60, |app| {
        app[ide]
            .feature::<AssistantFeature>()
            .is_some_and(|a| a.commit_messages == 1)
    });
    let body = mock.requests()[2].json();
    assert!(
        body["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("+    std::f64::consts::PI * r * r")
    );
    assert!(body.get("tools").is_none());
}

/// One tiny request to the configured provider (Gemini on the
/// developer's machine), streamed: `cargo test -p final-forge --test
/// suite live_provider_smoke -- --ignored`.
#[test]
#[ignore = "needs the internet"]
fn live_provider_smoke() {
    final_forge::register_languages();
    // RS_AI_LIVE_PROVIDER (anthropic, openai...) and RS_AI_LIVE_MODEL try
    // another preset.
    let mut c = match std::env::var("RS_AI_LIVE_PROVIDER") {
        Ok(p) => AssistantConfig::for_provider(assistant::provider(&p).expect("a preset id")),
        Err(_) => AssistantConfig::default_file()
            .map(|f| AssistantConfig::load(&f))
            .unwrap_or_default(),
    };
    if let Ok(m) = std::env::var("RS_AI_LIVE_MODEL") {
        c.model = m;
    }
    c.max_tokens = 2000;
    assert!(c.key().is_some(), "no key in {}", c.key_env);
    let mut deltas = 0;
    let messages = vec![json!({"role": "user", "content": "Reply with exactly the word: pong"})];
    let r = assistant::stream(
        &c,
        &messages,
        &[],
        &std::sync::atomic::AtomicBool::new(false),
        &mut |_| deltas += 1,
    )
    .unwrap();
    eprintln!(
        "{}: {:?} ({deltas} deltas, usage {:?})",
        c.describe(),
        r.text,
        r.usage
    );
    assert!(r.text.to_lowercase().contains("pong"));
    assert!(deltas > 0);
}

#[test]
fn the_at_list_is_scanned_on_a_worker_and_kept() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("mentions");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn area(r: f64) -> f64 {\n    r * r\n}\n",
    )
    .unwrap();
    set_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.refresh_mention_index(app));
    pump_until(&mut app, "the @ list", 30, |app| {
        !app[ide].assistant.mentions.scanning && app[ide].assistant.mentions.list.is_some()
    });
    let (root, list) = app[ide].assistant.mentions.list.clone().unwrap();
    assert_eq!(root, dir);
    assert!(
        list.iter()
            .any(|(row, token)| row == "src/lib.rs" && token == "@src/lib.rs"),
        "{list:?}"
    );
    assert!(
        list.iter()
            .any(|(row, token)| row.starts_with("fn area") && token == "@area"),
        "{list:?}"
    );
}

/// The real agent with the configured provider builds a GUI program end
/// to end in a headless IDE (the same loop and tools as the pane), in
/// YOLO mode: `cargo test -p final-forge --test suite live_agent_builds_an_app
/// -- --ignored --nocapture`.  RS_AI_LIVE_TASK replaces the task (`{dir}`
/// is the project folder), RS_AI_LIVE_FOLLOWUP adds a second request,
/// RS_AI_LIVE_LOG names a folder for the transcript and the messages,
/// RS_AI_LIVE_SECS limits the time (default 1800), RS_AI_LIVE_MODE
/// (ask, auto_edits, yolo) the approval mode.
#[test]
#[ignore = "needs the internet"]
fn live_agent_builds_an_app() {
    final_forge::register_languages();
    let mut c = AssistantConfig::default_file()
        .map(|f| AssistantConfig::load(&f))
        .unwrap_or_default();
    if let Ok(m) = std::env::var("RS_AI_LIVE_MODEL") {
        c.model = m;
    }
    c.mode = std::env::var("RS_AI_LIVE_MODE")
        .ok()
        .and_then(|m| assistant::ApprovalMode::from_id(&m))
        .unwrap_or(assistant::ApprovalMode::Yolo);
    c.mcp_port = 0;
    assert!(c.key().is_some(), "no key in {}", c.key_env);
    let (mut app, ide) = new_ide();
    // Outside any Cargo workspace (the target folder is in Final Forge's).
    let base = std::env::var("RS_AI_LIVE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::temp_dir().join(format!("rs_ai_live_{}", std::process::id()))
        });
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let dir = base.join("expenses");
    let log = std::env::var("RS_AI_LIVE_LOG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| base.join("log"));
    std::fs::create_dir_all(&log).unwrap();
    app[ide].assistant.config = c;
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    let task = std::env::var("RS_AI_LIVE_TASK").unwrap_or_else(|_| {
        "Make a new GUI application (a CCL form) in the folder {dir}: an expense tracker. \
The form has Edit boxes for the description and the amount, a ComboBox for the category (Food, Rent, Travel, Other), \
an Add button, a StringGrid listing the expenses (description, category, amount), a label with the total, \
and a main menu with File > Open..., File > Save..., File > Exit. \
Adding checks the input: the description must not be empty and the amount must be a positive number; otherwise show a message and add nothing. \
Save writes the expenses to a CSV file chosen in a save dialog; Open reads one back into the grid and updates the total. \
Build it and fix every error until it builds cleanly (do not run it)."
            .to_string()
    });
    let task = task.replace("{dir}", &dir.display().to_string());
    let secs: u64 = std::env::var("RS_AI_LIVE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1800);
    let mut requests = vec![task];
    if let Ok(f) = std::env::var("RS_AI_LIVE_FOLLOWUP") {
        requests.push(f);
    }
    let t0 = Instant::now();
    let mut seen = 0;
    for (n, req) in requests.iter().enumerate() {
        eprintln!(
            "=== request {}: {}",
            n + 1,
            req.chars().take(120).collect::<String>()
        );
        ask(&mut app, ide, req);
        loop {
            app.pump(1);
            // Each message as it comes: the calls, and the tools' answers.
            let msgs = app[ide].assistant.chat.messages.clone();
            for m in &msgs[seen..] {
                let t = (t0.elapsed().as_secs_f32() / 60.0 * 10.0).round() / 10.0;
                match m["role"].as_str().unwrap_or_default() {
                    "assistant" => {
                        let text = m["content"].as_str().unwrap_or_default();
                        if !text.trim().is_empty() {
                            eprintln!(
                                "[{t}m] assistant: {}",
                                text.trim()
                                    .replace('\n', " ")
                                    .chars()
                                    .take(300)
                                    .collect::<String>()
                            );
                        }
                        for call in m["tool_calls"].as_array().into_iter().flatten() {
                            let args = call["function"]["arguments"].as_str().unwrap_or_default();
                            eprintln!(
                                "[{t}m] call {} {}",
                                call["function"]["name"].as_str().unwrap_or_default(),
                                args.replace('\n', " ")
                                    .chars()
                                    .take(200)
                                    .collect::<String>()
                            );
                        }
                    }
                    "tool" => {
                        let text = m["content"].as_str().unwrap_or_default();
                        eprintln!(
                            "[{t}m]   -> {}",
                            text.replace('\n', " | ")
                                .chars()
                                .take(400)
                                .collect::<String>()
                        );
                    }
                    _ => {}
                }
            }
            seen = msgs.len();
            // In Ask mode the user accepts each proposed edit.
            if !app[ide].assistant_reviews().is_empty() {
                eprintln!(
                    "    (review: accepting {:?})",
                    app[ide]
                        .assistant_reviews()
                        .iter()
                        .map(|r| r
                            .0
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string())
                        .collect::<Vec<_>>()
                );
                app.with_taken_as::<Ide, _>(ide, |app, i| {
                    i.assistant_review_decide(app, None, true)
                });
            }
            if !app[ide].assistant.busy {
                break;
            }
            if t0.elapsed() > Duration::from_secs(secs) {
                eprintln!("=== timed out after {secs} s");
                app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_stop(app));
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let msgs = app[ide].assistant.chat.messages.clone();
    std::fs::write(
        log.join("messages.json"),
        serde_json::to_string_pretty(&msgs).unwrap(),
    )
    .unwrap();
    std::fs::write(
        log.join("transcript.md"),
        app[ide].assistant_transcript(&app),
    )
    .unwrap();
    let calls = msgs
        .iter()
        .flat_map(|m| m["tool_calls"].as_array().cloned().unwrap_or_default())
        .count();
    let errors: Vec<String> = msgs
        .iter()
        .filter(|m| m["role"] == "tool")
        .filter_map(|m| m["content"].as_str())
        .filter(|t| t.starts_with("Error:"))
        .map(|t| t.lines().next().unwrap_or_default().to_string())
        .collect();
    eprintln!(
        "=== {} min, {} rounds, {calls} tool calls, {} failed; usage {}",
        t0.elapsed().as_secs() / 60,
        msgs.iter().filter(|m| m["role"] == "assistant").count(),
        errors.len(),
        app[ide].assistant_usage_text(&app)
    );
    for e in &errors {
        eprintln!("  failed: {}", e.chars().take(200).collect::<String>());
    }
    eprintln!(
        "=== last error: {:?}; project {}; log {}",
        app[ide].assistant.last_error,
        dir.display(),
        log.display()
    );
}

#[test]
fn rate_limits_are_retried_and_errors_offer_a_retry() {
    final_forge::register_languages();
    let mock = Mock::new(vec![
        "HTTP 429\n{\"error\":{\"code\":429,\"message\":\"Resource has been exhausted. Please retry in 1s.\",\"status\":\"RESOURCE_EXHAUSTED\"}}".to_string(),
        oa_text(&["Fine ", "now."]),
        "HTTP 401\n{\"error\":{\"code\":401,\"message\":\"API key not valid. Please pass a valid API key.\"}}".to_string(),
        oa_text(&["Back."]),
    ]);
    let (mut app, ide) = new_ide();
    app[ide].assistant.config = mock.config("openai", "");
    ask(&mut app, ide, "Hello?");
    wait_idle(&mut app, ide);
    let t = app[ide].assistant_transcript(&app);
    assert!(t.contains("Fine now.") && !t.contains("\u{26a0}"), "{t}");
    assert_eq!(mock.requests().len(), 2, "tried again after the 429");
    // A refused key is not retried: a kind error with Try again.
    ask(&mut app, ide, "Again?");
    wait_idle(&mut app, ide);
    let t = app[ide].assistant_transcript(&app);
    assert!(t.contains("refused") && t.contains("Try again"), "{t}");
    assert_eq!(mock.requests().len(), 3);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_retry(app));
    wait_idle(&mut app, ide);
    let t = app[ide].assistant_transcript(&app);
    assert!(t.contains("Back.") && !t.contains("refused"), "{t}");
    // The retried request held the question once.
    let users = mock.requests()[3].json()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "user")
        .count();
    assert_eq!(users, 2);
}

#[test]
fn the_modes_decide_what_waits_and_cards_open_on_click() {
    final_forge::register_languages();
    let mock = Mock::new(vec![
        oa_tool(
            "c1",
            "edit_file",
            json!({"path": "a.txt", "old_text": "two  ", "new_text": "TWO"}),
        ),
        oa_text(&["Edited."]),
        oa_tool("c2", "terminal_run", json!({"command": "echo yolo-ran"})),
        oa_text(&["Ran."]),
    ]);
    let (mut app, ide) = new_ide();
    let dir = folder("modes");
    let a = dir.join("a.txt");
    std::fs::write(&a, "one\n  two\nthree\n").unwrap();
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config = mock.config("openai", "");
    assert_eq!(app[ide].assistant_badge(&app), "ASK");
    // Auto-accept edits: no review tab; the edit matched despite the spaces.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_assistant_mode(app, assistant::ApprovalMode::AutoEdits)
    });
    assert_eq!(app[ide].assistant_badge(&app), "AUTO");
    ask(&mut app, ide, "Capitalize two");
    wait_idle(&mut app, ide);
    assert!(app[ide].assistant_reviews().is_empty());
    assert_eq!(
        std::fs::read_to_string(&a).unwrap().replace("\r\n", "\n"),
        "one\n  TWO\nthree\n"
    );
    // The card is collapsed; a click opens it with the diff.
    let t = app[ide].assistant_transcript(&app);
    let card = t
        .lines()
        .position(|l| l.starts_with("\u{25b8} edit_file  a.txt"))
        .expect(&t);
    assert!(!t.contains("    + TWO"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_line_clicked(app, card));
    let t = app[ide].assistant_transcript(&app);
    assert!(
        t.contains("\u{25be} edit_file") && t.contains("    + TWO"),
        "{t}"
    );
    // YOLO: a command runs without asking (a refusal would be the answer).
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_assistant_mode(app, assistant::ApprovalMode::Yolo)
    });
    assert_eq!(app[ide].assistant_badge(&app), "YOLO");
    ask(&mut app, ide, "Run echo");
    pump_until(&mut app, "the command", 60, |app| !app[ide].assistant.busy);
    let tool = mock.requests()[3].json()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m["role"] == "tool")
        .cloned()
        .unwrap();
    assert!(
        tool["content"].as_str().unwrap().contains("yolo-ran"),
        "{tool}"
    );
}

#[test]
fn markdown_replies_render_and_their_links_and_code_blocks_act() {
    final_forge::register_languages();
    use ccl::extra::ButtonArgs;
    use ccl::extra::markdownview::{Action, classify_link};
    use final_forge::ai::transcript::Entry;
    let (mut app, ide) = new_ide();
    let dir = folder("markdown");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.rs"), "fn a() {}\nfn b() {}\nfn c() {}\n").unwrap();
    set_project(&mut app, ide, &dir);
    let reply = "# Plan\n\nSee [a](src/a.rs:2) and **bold**.\n\n```rust src/a.rs\nfn a() { 1 }\n```\n\n| x | y |\n|--|--|\n| 1 | 2 |";
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.assistant_show_entries(
            app,
            vec![
                Entry::User {
                    text: "plan".into(),
                },
                Entry::Assistant { text: reply.into() },
            ],
        )
    });
    app.sync();
    // The text of the chat keeps the Markdown (history, MCP, tests read it).
    let t = app[ide].assistant_transcript(&app);
    assert!(
        t.contains("Assistant\n# Plan\n\nSee [a](src/a.rs:2) and **bold**."),
        "{t}"
    );
    // The view shows it rendered.
    let view = app[ide].assistant_view().expect("the transcript view");
    let plain = app[view].plain_text(&app);
    assert!(
        plain.contains("Plan")
            && plain.contains("See a and bold.")
            && !plain.contains("**")
            && !plain.contains("```"),
        "{plain}"
    );
    assert!(plain.contains("x\ty\n1\t2"), "{plain}");
    assert!(app[view].markdown_source().contains("**bold**"));
    assert!(app[view].markdown_source().contains("```rust src/a.rs"));
    // A project file link opens the file at its line; a script link does not run.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.assistant_open_link(app, "src/a.rs:2", classify_link("src/a.rs:2"))
    });
    let ed = app[ide].active_editor(&app).expect("the file opened");
    assert_eq!(app[ed].caret().line, 1);
    let before = app[ed].text();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.assistant_open_link(
            app,
            "javascript:alert(1)",
            classify_link("javascript:alert(1)"),
        )
    });
    assert_eq!(app[ed].text(), before);
    // Insert puts the block at the cursor.
    let button = |action, code: &str| ButtonArgs {
        action,
        item: 1,
        block: 2,
        code: code.into(),
        lang: "rust".into(),
        path: Some("src/a.rs".into()),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.assistant_code_button(app, button(Action::Insert, "// inserted\n"))
    });
    assert!(app[ed].text().contains("// inserted"), "{}", app[ed].text());
    // Apply goes through the review of edits: a diff tab, nothing written yet.
    let disk = std::fs::read_to_string(dir.join("src/a.rs")).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.assistant_code_button(app, button(Action::Apply, "fn a() { 1 }\n"))
    });
    pump_until(&mut app, "the review tab", 30, |app| {
        !app[ide].assistant_reviews().is_empty()
    });
    assert_eq!(std::fs::read_to_string(dir.join("src/a.rs")).unwrap(), disk);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_review_decide(app, None, false));
    // The chat exports as Markdown.
    let md = app[ide].assistant_export_markdown();
    assert!(
        md.contains("## You\n\nplan") && md.contains("## Assistant\n\n# Plan"),
        "{md}"
    );
}
