//! End-to-end check of `final_forge::lsp` against a real rust-analyzer.
//!
//! `cargo run --example lsp_smoke -- [project dir] [file] [line] [col]`
//! (zero-based line/col in chars). Defaults to this crate and a method call
//! in `src/app.rs`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use final_forge::lsp::{self, CharPos, CharRange, LspClient, LspEvent};
use lsp_types::request::{
    Completion, DocumentSymbolRequest, GotoDefinition, HoverRequest, InlayHintRequest,
    SemanticTokensFullRequest,
};
use serde_json::Value;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(args.first().map_or(r"C:\code\CCL", String::as_str));
    let file = root.join(args.get(1).map_or("src/app.rs", String::as_str));
    let line: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(310);
    let col: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(22);
    let pos = CharPos::new(line, col);

    let ra = lsp::rust_analyzer_path().expect("rust-analyzer not found");
    println!("rust-analyzer: {}", ra.display());
    let text = std::fs::read_to_string(&file).expect("read file");
    println!(
        "file: {} @ {}:{} -> {:?}",
        file.display(),
        line,
        col,
        text.lines().nth(line as usize).unwrap_or("")
    );

    let t0 = Instant::now();
    let mut client = LspClient::start(
        &ra,
        &[],
        &root,
        final_forge::lang::rust::analyzer_settings(),
        Box::new(|| {}),
    )
    .expect("spawn rust-analyzer");
    // Opened before initialization: exercises the queue.
    client.did_open(&file, "rust", &text);

    let ready = wait(
        &mut client,
        Duration::from_secs(30),
        |client, ev| match ev {
            LspEvent::Ready => {
                println!(
                    "[{:6.2}s] ready, position encoding {:?}",
                    t0.elapsed().as_secs_f32(),
                    client.position_encoding()
                );
                true
            }
            other => {
                report(t0, other);
                false
            }
        },
    );
    assert!(ready, "initialize timed out");
    // Requests sent while rust-analyzer is still loading the workspace.
    let early = [
        client.hover(&file, pos),
        client.semantic_tokens_full(&file),
        client.completion(&file, pos, None),
    ];

    let mut last_progress = Instant::now() - Duration::from_secs(10);
    let quiescent = wait(&mut client, Duration::from_secs(180), |_, ev| match ev {
        LspEvent::Response { id, method, result } if early.contains(id) => {
            let what = match result {
                Ok(Value::Null) => "null".to_string(),
                Ok(Value::Array(a)) => format!("{} items", a.len()),
                Ok(Value::Object(o)) if o.contains_key("data") => format!(
                    "{} token ints",
                    o["data"].as_array().map_or(0, std::vec::Vec::len)
                ),
                Ok(Value::Object(o)) if o.contains_key("items") => format!(
                    "{} items",
                    o["items"].as_array().map_or(0, std::vec::Vec::len)
                ),
                Ok(_) => "a result".to_string(),
                Err(e) => format!("error {} {}", e.code, e.message),
            };
            println!(
                "[{:6.2}s] early {method}: {what}",
                t0.elapsed().as_secs_f32()
            );
            false
        }
        LspEvent::Progress {
            title,
            message,
            percentage,
            done,
            ..
        } => {
            if *done || last_progress.elapsed() > Duration::from_millis(1500) {
                last_progress = Instant::now();
                println!(
                    "[{:6.2}s] progress {}{}{}{}",
                    t0.elapsed().as_secs_f32(),
                    title.as_deref().unwrap_or("?"),
                    message
                        .as_deref()
                        .map(|m| format!(": {m}"))
                        .unwrap_or_default(),
                    percentage.map(|p| format!(" {p}%")).unwrap_or_default(),
                    if *done { " (done)" } else { "" }
                );
            }
            false
        }
        LspEvent::Status {
            health,
            quiescent,
            message,
        } => {
            println!(
                "[{:6.2}s] status {health} quiescent={quiescent} {}",
                t0.elapsed().as_secs_f32(),
                message.as_deref().unwrap_or("")
            );
            *quiescent
        }
        other => {
            report(t0, other);
            false
        }
    });
    if !quiescent {
        println!("did not become quiescent; continuing anyway");
    }
    println!("[{:6.2}s] quiescent", t0.elapsed().as_secs_f32());

    // Hover.
    if let Some(v) = ask(&mut client, t0, |c| c.hover(&file, pos)) {
        match LspClient::parse::<HoverRequest>(v) {
            Ok(Some(h)) => {
                let text = match h.contents {
                    lsp_types::HoverContents::Markup(m) => m.value,
                    other => format!("{other:?}"),
                };
                println!(
                    "hover:\n    {}",
                    text.lines().take(8).collect::<Vec<_>>().join("\n    ")
                );
            }
            other => println!("hover: {other:?}"),
        }
    }

    // Completion.
    if let Some(v) = ask(&mut client, t0, |c| c.completion(&file, pos, Some('.'))) {
        let items = match LspClient::parse::<Completion>(v) {
            Ok(Some(lsp_types::CompletionResponse::Array(a))) => a,
            Ok(Some(lsp_types::CompletionResponse::List(l))) => l.items,
            _ => vec![],
        };
        let mut sorted: Vec<_> = items.iter().collect();
        sorted.sort_by(|a, b| {
            a.sort_text
                .as_ref()
                .unwrap_or(&a.label)
                .cmp(b.sort_text.as_ref().unwrap_or(&b.label))
        });
        println!(
            "completion: {} items; first: {}",
            items.len(),
            sorted
                .iter()
                .take(8)
                .map(|i| i.label.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    // Definition.
    if let Some(v) = ask(&mut client, t0, |c| c.goto_definition(&file, pos)) {
        let locs: Vec<(lsp_types::Uri, lsp_types::Range)> =
            match LspClient::parse::<GotoDefinition>(v) {
                Ok(Some(lsp_types::GotoDefinitionResponse::Scalar(l))) => vec![(l.uri, l.range)],
                Ok(Some(lsp_types::GotoDefinitionResponse::Array(a))) => {
                    a.into_iter().map(|l| (l.uri, l.range)).collect()
                }
                Ok(Some(lsp_types::GotoDefinitionResponse::Link(a))) => a
                    .into_iter()
                    .map(|l| (l.target_uri, l.target_selection_range))
                    .collect(),
                _ => vec![],
            };
        for (uri, range) in locs {
            let path = lsp::uri_to_path(&uri).unwrap_or_default();
            let r = client.from_lsp_range(&path, range);
            println!(
                "definition: {}:{}:{} ({})",
                path.display(),
                r.start.line + 1,
                r.start.col + 1,
                uri.as_str()
            );
        }
    }

    // Document symbols.
    if let Some(v) = ask(&mut client, t0, |c| c.document_symbols(&file)) {
        let n = match LspClient::parse::<DocumentSymbolRequest>(v) {
            Ok(Some(lsp_types::DocumentSymbolResponse::Nested(s))) => count_symbols(&s),
            Ok(Some(lsp_types::DocumentSymbolResponse::Flat(s))) => s.len(),
            _ => 0,
        };
        println!("document symbols: {n} (nested, counted recursively)");
    }

    // Semantic tokens.
    if let Some(v) = ask(&mut client, t0, |c| c.semantic_tokens_full(&file))
        && let Ok(Some(lsp_types::SemanticTokensResult::Tokens(t))) =
            LspClient::parse::<SemanticTokensFullRequest>(v)
    {
        let decoded = client.decode_semantic_tokens(&file, &t);
        println!("semantic tokens: {}", decoded.tokens.len());
        for d in decoded.tokens.iter().filter(|d| d.line == line).take(6) {
            let s: String = text
                .lines()
                .nth(d.line as usize)
                .unwrap_or("")
                .chars()
                .skip(d.start_col as usize)
                .take(d.len as usize)
                .collect();
            println!(
                "    {s:?} {} {:?}",
                decoded.type_name(d),
                decoded.modifier_names(d)
            );
        }
    }

    // Inlay hints for the whole file.
    let lines = text.split('\n').count() as u32;
    if let Some(v) = ask(&mut client, t0, |c| {
        c.inlay_hints(
            &file,
            CharRange::new(CharPos::new(0, 0), CharPos::new(lines, 0)),
        )
    }) {
        let hints = LspClient::parse::<InlayHintRequest>(v)
            .ok()
            .flatten()
            .unwrap_or_default();
        println!("inlay hints: {}", hints.len());
        for h in hints.iter().take(4) {
            let label = match &h.label {
                lsp_types::InlayHintLabel::String(s) => s.clone(),
                lsp_types::InlayHintLabel::LabelParts(p) => {
                    p.iter().map(|p| p.value.as_str()).collect()
                }
            };
            let at = client.from_lsp(&file, h.position);
            println!("    {}:{} {label:?}", at.line + 1, at.col + 1);
        }
    }

    // Incremental sync: insert a line above and hover the shifted position.
    let edited = format!("// é😀 inserted by lsp_smoke\n{text}");
    client.did_change(&file, &edited);
    println!("edited, version {:?}", client.version(&file));
    if let Some(v) = ask(&mut client, t0, |c| {
        c.hover(&file, CharPos::new(line + 1, col))
    }) && let Ok(Some(lsp_types::Hover {
        contents: lsp_types::HoverContents::Markup(m),
        ..
    })) = LspClient::parse::<HoverRequest>(v)
    {
        let sig = m
            .value
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with("```"))
            .nth(1)
            .unwrap_or("");
        println!("hover after edit: {sig}");
    }

    let t = Instant::now();
    client.shutdown();
    println!(
        "shutdown took {:.2}s; total {:.2}s",
        t.elapsed().as_secs_f32(),
        t0.elapsed().as_secs_f32()
    );
}

fn count_symbols(s: &[lsp_types::DocumentSymbol]) -> usize {
    s.iter()
        .map(|d| 1 + d.children.as_deref().map_or(0, count_symbols))
        .sum()
}

fn report(t0: Instant, ev: &LspEvent) {
    match ev {
        LspEvent::Diagnostics {
            path, diagnostics, ..
        } => {
            if !diagnostics.is_empty() {
                println!(
                    "[{:6.2}s] {} diagnostics in {}",
                    t0.elapsed().as_secs_f32(),
                    diagnostics.len(),
                    path.display()
                );
            }
        }
        LspEvent::Message { typ, text } => println!(
            "[{:6.2}s] message {typ:?}: {text}",
            t0.elapsed().as_secs_f32()
        ),
        LspEvent::Refresh { method } => {
            println!("[{:6.2}s] refresh: {method}", t0.elapsed().as_secs_f32())
        }
        LspEvent::Exited(why) => {
            println!("[{:6.2}s] server exited: {why}", t0.elapsed().as_secs_f32());
            std::process::exit(1);
        }
        _ => {}
    }
}

/// Polls until `f` returns true or `timeout` passes; returns whether `f` did.
fn wait(
    client: &mut LspClient,
    timeout: Duration,
    mut f: impl FnMut(&LspClient, &LspEvent) -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        for ev in client.poll() {
            if f(client, &ev) {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Sends a request and waits for its answer, retrying on ContentModified.
fn ask(
    client: &mut LspClient,
    t0: Instant,
    send: impl Fn(&mut LspClient) -> lsp::RequestId,
) -> Option<Value> {
    for _attempt in 0..5 {
        let started = Instant::now();
        let id = send(client);
        let mut answer = None;
        wait(client, Duration::from_secs(60), |_, ev| match ev {
            LspEvent::Response {
                id: rid,
                method,
                result,
            } if *rid == id => {
                answer = Some((method.clone(), result.clone()));
                true
            }
            other => {
                report(t0, other);
                false
            }
        });
        let Some((method, result)) = answer else {
            println!("request {id}: timed out");
            return None;
        };
        let ms = started.elapsed().as_millis();
        match result {
            Ok(v) => {
                println!(
                    "[{:6.2}s] {method} answered in {ms} ms",
                    t0.elapsed().as_secs_f32()
                );
                return Some(v);
            }
            Err(e) if e.code == lsp::CONTENT_MODIFIED => {
                println!(
                    "[{:6.2}s] {method}: ContentModified after {ms} ms, retrying",
                    t0.elapsed().as_secs_f32()
                );
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                println!(
                    "[{:6.2}s] {method} failed ({}): {}",
                    t0.elapsed().as_secs_f32(),
                    e.code,
                    e.message
                );
                return None;
            }
        }
    }
    None
}
