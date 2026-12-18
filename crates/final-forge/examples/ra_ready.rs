//! When does the status-bar panel say "ready", and when does rust-analyzer really serve the editor?
//!
//! `cargo run --example ra_ready -- template`           the "Craw: Rust Interop" project (its Rust file, in the shadow crate)
//! `cargo run --example ra_ready -- cargo <dir> <file>`  a Cargo project and one of its files
//!
//! Starts the real rust-analyzer with the IDE's settings, logs a timeline of `experimental/serverStatus`,
//! `$/progress`, the panel text ([`StatusView`]) and, every half second, whether each feature request has
//! returned a complete answer.  At the end it prints the first time each feature was complete next to the
//! first time the panel said "ready".

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use final_forge::lsp::{self, CharPos, CharRange, LspClient, LspEvent, StatusView};
use serde_json::Value;

struct Probe {
    name: &'static str,
    kind: Kind,
    needle: &'static str,
    /// Offset of the cursor inside the needle's first match.
    offset: usize,
    expect: &'static str,
}

#[derive(Clone, Copy)]
enum Kind {
    Symbols,
    Hover,
    Completion,
    Definition,
    Inlay,
    Semantic,
}

fn probes(template: bool) -> Vec<Probe> {
    use Kind::*;
    let p = |name, kind, needle, offset, expect| Probe {
        name,
        kind,
        needle,
        offset,
        expect,
    };
    if template {
        vec![
            p("documentSymbol", Symbols, "", 0, "8"),
            p(
                "hover(field type)",
                Hover,
                "self.samples.iter().sum",
                6,
                "samples",
            ),
            p(
                "completion(member)",
                Completion,
                "self.samples.push(sample)",
                13,
                "iter",
            ),
            p(
                "definition(local fn)",
                Definition,
                "word_counts(text).into_iter()",
                2,
                "helpers.rs",
            ),
            p("inlayHint", Inlay, "", 0, "1"),
            p("semanticTokens(method)", Semantic, "", 0, "method"),
            p("hover(in macro)", Hover, "gauge.samples.len()", 14, "len"),
            p(
                "definition(in macro)",
                Definition,
                "gauge.samples.len()",
                8,
                "helpers.rs",
            ),
        ]
    } else {
        vec![
            p("documentSymbol", Symbols, "", 0, "8"),
            p(
                "hover(fn)",
                Hover,
                "let entry = entry_of(project)?",
                15,
                "fn entry_of",
            ),
            p(
                "completion(member)",
                Completion,
                "let entry_dir = entry.parent()?;",
                22,
                "parent",
            ),
            p(
                "definition(fn)",
                Definition,
                "let entry = entry_of(project)?",
                15,
                "craw.rs",
            ),
            p("inlayHint", Inlay, "", 0, "1"),
            p("semanticTokens(method)", Semantic, "", 0, "method"),
            p(
                "hover(method)",
                Hover,
                "let shadow = entry_dir.join(\".craw\")",
                28,
                "join",
            ),
        ]
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let template = args.first().is_none_or(|a| a == "template");
    final_forge::register_languages();
    let limit = Duration::from_secs(
        std::env::var("RA_LIMIT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300),
    );

    let (root, file, text);
    if template {
        let dir = std::env::temp_dir().join(format!("ra-ready-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        {
            use final_forge::lang::Language;
            final_forge::lang::craw::Craw
                .create_from_template("craw_rust_interop", &dir)
                .expect("template");
        }
        file = dir.join("src/rust/helpers.rs");
        let t = Instant::now();
        let shadow = final_forge::lang::craw::rust_root_of(&file).expect("craw shadow");
        println!("project {}", dir.display());
        println!(
            "craw shadow took {:.2}s -> {}",
            t.elapsed().as_secs_f32(),
            shadow.display()
        );
        for e in std::fs::read_dir(&shadow).unwrap().flatten() {
            println!("  shadow/{}", e.file_name().to_string_lossy());
        }
        root = shadow;
    } else {
        root = PathBuf::from(args.get(1).expect("dir"));
        file = root.join(args.get(2).expect("file"));
    }
    text = std::fs::read_to_string(&file).expect("read");

    let ra = lsp::rust_analyzer_path().expect("rust-analyzer");
    println!("rust-analyzer {} root {}", ra.display(), root.display());
    let t0 = Instant::now();
    let stamp = || t0.elapsed().as_secs_f32();
    let mut client = LspClient::start(
        &ra,
        &[],
        &root,
        final_forge::lang::rust::analyzer_settings(),
        Box::new(|| {}),
    )
    .expect("spawn");
    client.did_open(&file, "rust", &text);

    let mut view = StatusView::default();
    view.restart(t0);
    let mut last_text = view.text("rust-analyzer", Instant::now());
    println!("[{:7.2}s] panel: {last_text}", stamp());
    let mut first_ready_panel: Option<f32> = None;
    let mut first_quiescent: Option<f32> = None;
    let probes = probes(template);
    let mut first_complete: Vec<Option<f32>> = vec![None; probes.len()];
    let mut first_answer: Vec<Option<(f32, String)>> = vec![None; probes.len()];
    let mut pending: HashMap<String, (usize, f32)> = HashMap::new();
    let mut next_round = Instant::now();
    let mut diag_first: Option<f32> = None;
    let mut ready_at: Option<Instant> = None;
    let lines = text.split('\n').count() as u32;
    let mut running_prog: HashMap<String, String> = HashMap::new();
    let mut last_progress_print: HashMap<String, Instant> = HashMap::new();

    while t0.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(10));
        for ev in client.poll() {
            view.apply(&ev, true);
            match &ev {
                LspEvent::Ready => println!("[{:7.2}s] initialized", stamp()),
                LspEvent::Status {
                    health,
                    quiescent,
                    message,
                } => {
                    println!(
                        "[{:7.2}s] serverStatus health={health} quiescent={quiescent} {}",
                        stamp(),
                        message
                            .as_deref()
                            .unwrap_or("")
                            .lines()
                            .next()
                            .unwrap_or("")
                    );
                    if *quiescent && first_quiescent.is_none() {
                        first_quiescent = Some(stamp());
                    }
                }
                LspEvent::Progress {
                    token,
                    title,
                    message,
                    percentage,
                    done,
                } => {
                    let begin = !running_prog.contains_key(token) && !done;
                    if *done {
                        running_prog.remove(token);
                    } else {
                        running_prog.insert(token.clone(), title.clone().unwrap_or_default());
                    }
                    let throttle = last_progress_print
                        .get(token)
                        .is_none_or(|t| t.elapsed() > Duration::from_secs(2));
                    if begin || *done || throttle {
                        last_progress_print.insert(token.clone(), Instant::now());
                        println!(
                            "[{:7.2}s] progress {} [{token}] {}{}{}",
                            stamp(),
                            if begin {
                                "BEGIN"
                            } else if *done {
                                "END  "
                            } else {
                                "..."
                            },
                            title.as_deref().unwrap_or("?"),
                            message
                                .as_deref()
                                .map(|m| format!(" {m}"))
                                .unwrap_or_default(),
                            percentage.map(|p| format!(" {p}%")).unwrap_or_default(),
                        );
                    }
                }
                LspEvent::Diagnostics {
                    path, diagnostics, ..
                } => {
                    if path == &file && diag_first.is_none() {
                        diag_first = Some(stamp());
                        println!(
                            "[{:7.2}s] diagnostics for the file: {}",
                            stamp(),
                            diagnostics.len()
                        );
                    }
                }
                LspEvent::Message { typ, text } => {
                    println!(
                        "[{:7.2}s] message {typ:?}: {}",
                        stamp(),
                        text.lines().next().unwrap_or("")
                    );
                }
                LspEvent::Response { id, method, result } => {
                    if let Some((i, sent)) = pending.remove(&format!("{id:?}")) {
                        let (ok, what) =
                            judge(&client, &file, probes[i].kind, probes[i].expect, result);
                        if first_answer[i].is_none() {
                            first_answer[i] = Some((stamp(), what.clone()));
                        }
                        if ok && first_complete[i].is_none() {
                            first_complete[i] = Some(stamp());
                            println!(
                                "[{:7.2}s] FEATURE complete: {} (asked {:.2}s, took {:.2}s) {what}",
                                stamp(),
                                probes[i].name,
                                sent,
                                stamp() - sent
                            );
                        }
                        let _ = method;
                    }
                }
                LspEvent::Exited(why) => {
                    println!("[{:7.2}s] exited: {why}", stamp());
                    return;
                }
                _ => {}
            }
            let t = view.text("rust-analyzer", Instant::now());
            if t != last_text {
                println!("[{:7.2}s] panel: {t}", stamp());
                if t.ends_with(": ready") && first_ready_panel.is_none() {
                    first_ready_panel = Some(stamp());
                    ready_at = Some(Instant::now());
                    println!("[{:7.2}s] >>> PANEL FIRST SAYS READY", stamp());
                }
                last_text = t;
            }
        }
        // Probe round every half second once initialized.
        if view.ready && Instant::now() >= next_round {
            next_round = Instant::now() + Duration::from_millis(500);
            for (i, p) in probes.iter().enumerate() {
                if first_complete[i].is_some() || pending.values().any(|(j, _)| *j == i) {
                    continue;
                }
                let pos = locate(&text, p.needle, p.offset);
                let id = match p.kind {
                    Kind::Symbols => client.document_symbols(&file),
                    Kind::Hover => client.hover(&file, pos),
                    Kind::Completion => client.completion(&file, pos, Some('.')),
                    Kind::Definition => client.goto_definition(&file, pos),
                    Kind::Inlay => client.inlay_hints(
                        &file,
                        CharRange::new(CharPos::new(0, 0), CharPos::new(lines, 0)),
                    ),
                    Kind::Semantic => client.semantic_tokens_full(&file),
                };
                pending.insert(format!("{id:?}"), (i, stamp()));
            }
        }
        if first_complete.iter().all(Option::is_some)
            && ready_at.is_some_and(|t| t.elapsed() > Duration::from_secs(10))
        {
            break;
        }
    }

    println!("\n==== SUMMARY (seconds since spawn) ====");
    println!("panel first 'ready'      : {first_ready_panel:?}");
    println!("first quiescent=true     : {first_quiescent:?}");
    println!("first diagnostics (file) : {diag_first:?}");
    for (i, p) in probes.iter().enumerate() {
        println!(
            "{:<26} first answer {:<28} complete {:?}",
            p.name,
            first_answer[i]
                .as_ref()
                .map(|(t, w)| format!("{t:.2}s {w}"))
                .unwrap_or_else(|| "never".into()),
            first_complete[i]
        );
    }
    client.shutdown();
}

fn locate(text: &str, needle: &str, offset: usize) -> CharPos {
    if needle.is_empty() {
        return CharPos::new(0, 0);
    }
    for (l, line) in text.lines().enumerate() {
        if let Some(b) = line.find(needle) {
            let col = line[..b].chars().count() + offset;
            return CharPos::new(l as u32, col as u32);
        }
    }
    panic!("needle {needle:?} not found");
}

/// Whether the answer is the complete one, and a short description.
fn judge(
    client: &LspClient,
    file: &std::path::Path,
    kind: Kind,
    expect: &str,
    result: &Result<Value, lsp_server::ResponseError>,
) -> (bool, String) {
    let v = match result {
        Ok(v) => v,
        Err(e) => {
            return (
                false,
                format!("error {}", e.message.chars().take(40).collect::<String>()),
            );
        }
    };
    match kind {
        Kind::Symbols => {
            let n = count_json_symbols(v);
            (n >= expect.parse().unwrap_or(1), format!("{n} symbols"))
        }
        Kind::Hover => {
            let s = v.to_string();
            (
                !v.is_null() && s.contains(expect),
                if v.is_null() {
                    "null".into()
                } else {
                    "text".into()
                },
            )
        }
        Kind::Completion => {
            let items = v
                .get("items")
                .and_then(Value::as_array)
                .or_else(|| v.as_array());
            let n = items.map_or(0, Vec::len);
            let has = items.is_some_and(|a| a.iter().any(|i| i["label"].as_str() == Some(expect)));
            (has, format!("{n} items"))
        }
        Kind::Definition => {
            let s = v.to_string();
            (
                !v.is_null() && s.contains(expect),
                if v.is_null() {
                    "null".into()
                } else {
                    "location".into()
                },
            )
        }
        Kind::Inlay => {
            let n = v.as_array().map_or(0, Vec::len);
            (n >= expect.parse().unwrap_or(1), format!("{n} hints"))
        }
        Kind::Semantic => {
            let tokens = serde_json::from_value::<lsp_types::SemanticTokens>(v.clone()).ok();
            let Some(t) = tokens else {
                return (false, "none".into());
            };
            let decoded = client.decode_semantic_tokens(file, &t);
            let has = decoded
                .tokens
                .iter()
                .any(|d| decoded.type_name(d) == expect);
            (has, format!("{} tokens", decoded.tokens.len()))
        }
    }
}

fn count_json_symbols(v: &Value) -> usize {
    v.as_array().map_or(0, |a| {
        a.iter()
            .map(|s| 1 + s.get("children").map_or(0, count_json_symbols))
            .sum()
    })
}
