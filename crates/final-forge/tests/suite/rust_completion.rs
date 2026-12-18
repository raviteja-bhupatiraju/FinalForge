//! Rust code completion (and the rest rust-analyzer gives) as the IDE asks for it: the server the
//! IDE starts for Rust, with the IDE's own settings, opened on projects made the way New Items
//! makes them (a console program, a form application with a Button, a Memo and a DBGrid on a
//! SQLite table), asked at the places a programmer types.
//!
//! The tests do nothing where cargo or rust-analyzer is not installed (the component can be
//! missing from a toolchain); they need no display and, but for the last, no window.  They take
//! minutes the first time: rust-analyzer builds the project's dependencies for itself, in the
//! project's `target/rust-analyzer`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use final_forge::lang::{self, ToolPaths};
use final_forge::lsp::{CharPos, CharRange, LspClient, LspEvent};
use lsp_types as lt;
use lsp_types::request as req;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("rs-rc-{name}-{}", std::process::id()))
        .join("project1");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The CCL folder these tests build projects against: the repository this crate is in.
fn ccl_root() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// A running rust-analyzer on a project, the way the IDE starts and asks it.
struct Ra {
    client: LspClient,
    /// Read only by the process scan on Linux.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    dir: PathBuf,
    diagnostics: HashMap<PathBuf, Vec<lt::Diagnostic>>,
    /// What the server said (`window/showMessage`, error logs).
    messages: Vec<String>,
    /// The progress titles and messages the IDE would put in the status bar.
    progress: Vec<String>,
    /// `experimental/serverStatus`: whether it has loaded the workspace, and its health.
    quiescent: bool,
    health: String,
    status_message: Option<String>,
    /// From the start to `initialized`, and to the first quiescent status.
    ready_after: Duration,
    loaded_after: Option<Duration>,
    began: Instant,
}

impl Ra {
    /// `None` (with the reason printed) where there is no cargo or no rust-analyzer in the toolchain.
    fn start(dir: &Path) -> Option<Ra> {
        let rust = lang::by_id("rust").unwrap();
        let paths = ToolPaths::default();
        rust.toolchain().unwrap().locate("")?;
        let server = rust.server().unwrap();
        let Some((program, args)) = server.command(&paths) else {
            eprintln!("rust-analyzer is not installed: skipped");
            return None;
        };
        if let Err(e) = server.check(&program, &paths) {
            eprintln!("rust completion skipped: {e}");
            return None;
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        // For measuring a cold start: the server (and the cargo it runs) builds in an empty target dir.
        if let Some(target) = std::env::var_os("RS_RC_RA_TARGET") {
            // SAFETY: set before the server starts, by the one test run this is meant for.
            unsafe { std::env::set_var("CARGO_TARGET_DIR", target) };
        }
        let began = Instant::now();
        let client =
            LspClient::start(&program, &args, dir, server.settings(), Box::new(|| {})).unwrap();
        let mut ra = Ra {
            client,
            dir: dir.to_path_buf(),
            diagnostics: HashMap::new(),
            messages: Vec::new(),
            progress: Vec::new(),
            quiescent: false,
            health: String::new(),
            status_message: None,
            ready_after: Duration::ZERO,
            loaded_after: None,
            began,
        };
        let deadline = Instant::now() + Duration::from_secs(120);
        while !ra.client.is_ready() {
            assert!(
                Instant::now() < deadline,
                "rust-analyzer did not become ready"
            );
            ra.pump();
            std::thread::sleep(Duration::from_millis(20));
        }
        ra.ready_after = began.elapsed();
        Some(ra)
    }

    /// Takes in what the server sent (diagnostics, status and progress are kept).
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
                LspEvent::Status {
                    health,
                    quiescent,
                    message,
                } => {
                    if quiescent && self.loaded_after.is_none() {
                        self.loaded_after = Some(self.began.elapsed());
                    }
                    self.quiescent = quiescent;
                    self.health = health;
                    self.status_message = message;
                }
                LspEvent::Progress {
                    title,
                    message,
                    done,
                    ..
                } => {
                    if !done {
                        let text = format!(
                            "{} {}",
                            title.unwrap_or_default(),
                            message.unwrap_or_default()
                        )
                        .trim()
                        .to_string();
                        if self.progress.last() != Some(&text) {
                            self.progress.push(text);
                        }
                    }
                }
                other => others.push(other),
            }
        }
        others
    }

    /// Waits until rust-analyzer has loaded the workspace and has no pending background work (the
    /// IDE's status bar says `rust-analyzer: ready` then): the seconds it took.
    fn load(&mut self, limit: Duration) -> Duration {
        let began = Instant::now();
        while !self.quiescent {
            assert!(
                began.elapsed() < limit,
                "rust-analyzer did not finish loading in {limit:?}: health {:?} {:?}, progress {:?}, messages {:?}",
                self.health,
                self.status_message,
                self.progress.last(),
                self.messages
            );
            self.pump();
            std::thread::sleep(Duration::from_millis(50));
        }
        self.began.elapsed()
    }

    /// The server's answer to request `id`.
    fn answer(&mut self, id: final_forge::lsp::RequestId) -> Result<serde_json::Value, String> {
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            for e in self.pump() {
                if let LspEvent::Response { id: i, result, .. } = e
                    && i == id
                {
                    return result.map_err(|e| format!("{e:?}"));
                }
            }
            assert!(Instant::now() < deadline, "no answer from rust-analyzer");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn open(&mut self, file: &Path, text: &str) {
        self.client.did_open(file, "rust", text);
    }

    /// The editor changed (the whole text, as the IDE sends it).
    fn change(&mut self, file: &Path, text: &str) {
        self.client.did_change(file, text);
    }

    /// Completion at `pos` with the typed `trigger`: the items, and how long the server took.  A
    /// "content modified" error (the text changed under the request) is asked again.
    fn complete(
        &mut self,
        file: &Path,
        pos: CharPos,
        trigger: Option<char>,
    ) -> (Vec<lt::CompletionItem>, Duration) {
        let began = Instant::now();
        for _ in 0..20 {
            let id = self.client.completion(file, pos, trigger);
            match self.answer(id) {
                Ok(v) => {
                    let items = match LspClient::parse::<req::Completion>(v).ok().flatten() {
                        Some(lt::CompletionResponse::Array(a)) => a,
                        Some(lt::CompletionResponse::List(l)) => l.items,
                        None => Vec::new(),
                    };
                    return (items, began.elapsed());
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        (Vec::new(), began.elapsed())
    }

    /// `complete`, asked again while the list is empty (a server still starting answers nothing).
    fn complete_warm(
        &mut self,
        file: &Path,
        pos: CharPos,
        trigger: Option<char>,
    ) -> (Vec<lt::CompletionItem>, Duration) {
        let began = Instant::now();
        let (mut items, mut took) = self.complete(file, pos, trigger);
        while items.is_empty() && began.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(250));
            (items, took) = self.complete(file, pos, trigger);
        }
        (items, took)
    }

    /// The resident memory of the server for this project, in MB (Linux; 0 elsewhere).
    fn rss_mb(&self) -> u64 {
        #[cfg(target_os = "linux")]
        {
            let mut total = 0;
            for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
                let p = e.path();
                let is_ra = std::fs::read_to_string(p.join("comm"))
                    .is_ok_and(|c| c.trim() == "rust-analyzer");
                if is_ra && std::fs::read_link(p.join("cwd")).is_ok_and(|c| c == self.dir) {
                    let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
                    total += status
                        .lines()
                        .find_map(|l| l.strip_prefix("VmRSS:"))
                        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
                        .unwrap_or(0)
                        / 1024;
                }
            }
            total
        }
        #[cfg(not(target_os = "linux"))]
        0
    }
}

/// `text` with the cursor marked `|`: the text without it, and the position.
fn at(marked: &str) -> (String, CharPos) {
    at_mark(marked, '|')
}

/// [`at`] with another mark, for a text with `|` of its own (a real source file's closures).
fn at_mark(marked: &str, mark: char) -> (String, CharPos) {
    let i = marked
        .find(mark)
        .unwrap_or_else(|| panic!("a {mark} marks the cursor"));
    let before = &marked[..i];
    let line = before.matches('\n').count() as u32;
    let col = before.rsplit('\n').next().unwrap().chars().count() as u32;
    (marked.replacen(mark, "", 1), CharPos::new(line, col))
}

fn labels(items: &[lt::CompletionItem]) -> Vec<&str> {
    items.iter().map(|i| i.label.as_str()).collect()
}

/// An item whose label is `want` (rust-analyzer's labels carry the arguments of a function and
/// the like: `deposit(…)`, `println!`, so a label counts when it starts with `want`).
fn item<'a>(items: &'a [lt::CompletionItem], want: &str) -> Option<&'a lt::CompletionItem> {
    items.iter().find(|i| i.label == want).or_else(|| {
        items.iter().find(|i| {
            i.label.starts_with(want)
                && i.label[want.len()..].starts_with(['(', '!', ' ', '<', ':'])
        })
    })
}

fn has(items: &[lt::CompletionItem], want: &str) -> bool {
    item(items, want).is_some()
}

/// The labels in the order the editor lists them: by `sortText`, else by label.
fn ranked<'a>(items: &'a [lt::CompletionItem], file: &Path) -> Vec<&'a str> {
    let key = |i: &lt::CompletionItem| {
        final_forge::designer::ide::component_first(file, i)
            .or_else(|| i.sort_text.clone())
            .unwrap_or_else(|| i.label.clone())
    };
    let mut v: Vec<(String, &lt::CompletionItem)> = items.iter().map(|i| (key(i), i)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().map(|(_, i)| i.label.as_str()).collect()
}

fn top(items: &[lt::CompletionItem]) -> Vec<&str> {
    labels(items).into_iter().take(6).collect()
}

const CONSOLE_CARGO: &str =
    "[package]\nname = \"console1\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n";

/// The console program's source: a struct with fields, a method and a trait, then `main` with `body`.
fn program(top_level: &str, body: &str) -> String {
    format!(
        "use std::collections::HashMap;\n\n\
         #[derive(Debug, Clone)]\n\
         struct Account {{\n    owner: String,\n    balance: i64,\n}}\n\n\
         impl Account {{\n    /// Adds money to the account.\n    fn deposit(&mut self, amount: i64) -> i64 {{\n        self.balance += amount;\n        self.balance\n    }}\n}}\n\n\
         {top_level}\n\
         fn main() {{\n{body}\n}}\n"
    )
}

/// Marks a failure as it is found and reports everything at the end, as the Zig test does.
struct Report(Vec<String>);

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: String) -> bool {
        self.0.push(format!(
            "{} {name}: {detail}",
            if ok { "ok  " } else { "FAIL" }
        ));
        ok
    }

    fn finish(self) {
        for line in &self.0 {
            eprintln!("{line}");
        }
        let failed: Vec<&String> = self.0.iter().filter(|l| l.starts_with("FAIL")).collect();
        assert!(failed.is_empty(), "{failed:#?}");
    }
}

#[test]
#[ignore = "external: rust-analyzer+cargo"]
fn rust_analyzer_completes_what_a_programmer_types_in_a_console_program() {
    final_forge::register_languages();
    let dir = scratch("console");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), CONSOLE_CARGO).unwrap();
    let main = dir.join("src").join("main.rs");
    std::fs::write(&main, program("", "    ")).unwrap();
    let mut ra = Ra::start(&dir).expect("rust-analyzer starts");
    let initial = std::fs::read_to_string(&main).unwrap();
    ra.open(&main, &initial);
    let caps = ra.client.capabilities().cloned().unwrap();
    eprintln!(
        "rust-analyzer ready after {:?}; completion triggers {:?}",
        ra.ready_after,
        caps.completion_provider
            .as_ref()
            .and_then(|p| p.trigger_characters.clone())
    );
    let loaded = ra.load(Duration::from_secs(300));
    let mut r = Report(Vec::new());
    r.check(
        "loads the project",
        ra.health == "ok" || ra.health.is_empty(),
        format!(
            "loaded after {loaded:?}, health {:?} {:?}, {} MB resident, progress {:?}",
            ra.health,
            ra.status_message,
            ra.rss_mb(),
            ra.progress
        ),
    );

    // Path completion after `std::`, and in a `use` line.
    let (text, pos) = at(&program("", "    let _ = std::|"));
    ra.change(&main, &text);
    let (items, took) = ra.complete_warm(&main, pos, Some(':'));
    r.check(
        "std::",
        has(&items, "collections") && has(&items, "fmt") && has(&items, "io"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );

    let (text, pos) = at(&program("use std::coll|\n", "    "));
    ra.change(&main, &text);
    let (items, took) = ra.complete(&main, pos, None);
    r.check(
        "use path",
        has(&items, "collections"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );

    // Associated functions, with the arguments of a call as a snippet.
    let (text, pos) = at(&program(
        "",
        "    let _m: HashMap<String, i32> = HashMap::|",
    ));
    ra.change(&main, &text);
    let (items, took) = ra.complete(&main, pos, Some(':'));
    r.check(
        "HashMap::",
        has(&items, "new") && has(&items, "with_capacity"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );

    // A struct instance: its fields and its method (with the placeholder for `amount`).
    let (text, pos) = at(&program(
        "",
        "    let mut a = Account { owner: String::new(), balance: 0 };\n    a.|",
    ));
    ra.change(&main, &text);
    let (items, took) = ra.complete(&main, pos, Some('.'));
    let method = item(&items, "deposit");
    r.check(
        "a. fields and method",
        has(&items, "owner") && has(&items, "balance") && method.is_some(),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );
    let order = ranked(&items, &main);
    r.check(
        "a. own members rank first",
        order.iter().take(4).any(|l| *l == "owner")
            && order.iter().take(4).any(|l| *l == "balance")
            && order.iter().take(4).any(|l| l.starts_with("deposit")),
        format!("{:?}", &order[..order.len().min(6)]),
    );
    if let Some(m) = method {
        let insert = m.text_edit.as_ref().map(|e| match e {
            lt::CompletionTextEdit::Edit(e) => e.new_text.clone(),
            lt::CompletionTextEdit::InsertAndReplace(e) => e.new_text.clone(),
        });
        eprintln!(
            "deposit item: insert_text={:?} text_edit={insert:?} format={:?} detail={:?} label_details={:?}",
            m.insert_text, m.insert_text_format, m.detail, m.label_details
        );
        let snippet = insert.or_else(|| m.insert_text.clone()).unwrap_or_default();
        r.check(
            "method snippet",
            snippet.contains("deposit(")
                && snippet.contains("amount")
                && m.insert_text_format == Some(lt::InsertTextFormat::SNIPPET),
            format!("{snippet:?} {:?}", m.insert_text_format),
        );
    }

    // Derive and attribute completion at an item position.
    let (text, pos) = at(&program("#[derive(De|)]\nstruct Marker;\n", "    "));
    ra.change(&main, &text);
    let (items, took) = ra.complete(&main, pos, None);
    r.check(
        "derive",
        has(&items, "Debug") && has(&items, "Default"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );
    let (text, pos) = at(&program("#[al|]\nstruct Marker;\n", "    "));
    ra.change(&main, &text);
    let (items, _) = ra.complete(&main, pos, None);
    r.check(
        "attribute",
        has(&items, "allow"),
        format!("{:?}", top(&items)),
    );

    // Macros by their first letters.
    let (text, pos) = at(&program("", "    prin|"));
    ra.change(&main, &text);
    let (items, _) = ra.complete(&main, pos, None);
    r.check(
        "macro",
        has(&items, "println!") || has(&items, "println"),
        format!("{:?}", top(&items)),
    );

    // Postfix completion.
    let (text, pos) = at(&program("", "    let ready = true;\n    ready.|"));
    ra.change(&main, &text);
    let (items, _) = ra.complete(&main, pos, Some('.'));
    r.check(
        "postfix .if",
        has(&items, "if"),
        format!("{} items: {:?}", items.len(), top(&items)),
    );
    let (text, pos) = at(&program("", "    let found = Some(1);\n    found.|"));
    ra.change(&main, &text);
    let (items, _) = ra.complete(&main, pos, Some('.'));
    r.check(
        "postfix .match and .dbg",
        has(&items, "match") && has(&items, "dbg"),
        format!("{} items: {:?}", items.len(), top(&items)),
    );

    // Auto-import: a type that is not imported yet comes with its `use` line (after the resolve
    // the IDE asks for when an item is picked).
    let (text, pos) = at(&program("", "    let _ = HashSe|"));
    ra.change(&main, &text);
    let (items, _) = ra.complete(&main, pos, None);
    let set = items.iter().find(|i| i.label == "HashSet").cloned();
    eprintln!(
        "HashSet item: {:?}",
        set.as_ref().map(|s| (
            &s.kind,
            &s.detail,
            &s.label_details,
            s.additional_text_edits.is_some(),
            &s.data
        ))
    );
    r.check(
        "auto-import offered",
        set.is_some(),
        format!("{:?}", top(&items)),
    );
    if let Some(set) = set {
        let edits = if set.additional_text_edits.is_some() {
            set.additional_text_edits.clone()
        } else {
            let id = ra.client.request::<req::ResolveCompletionItem>(set);
            ra.answer(id)
                .ok()
                .and_then(|v| serde_json::from_value::<lt::CompletionItem>(v).ok())
                .and_then(|i| i.additional_text_edits)
        };
        let edits = edits.unwrap_or_default();
        // The program already imports `HashMap` from the same module: rust-analyzer merges the new
        // name into that line (`collections::{HashMap, HashSet}`) instead of adding a second one.
        let joined: String = edits
            .iter()
            .map(|e| e.new_text.as_str())
            .collect::<Vec<_>>()
            .join("");
        let uses = joined.contains("HashSet") && joined.contains("collections");
        r.check(
            "auto-import adds the use line",
            uses,
            format!(
                "{:?}",
                edits
                    .iter()
                    .map(|e| (e.range.start.line, e.new_text.clone()))
                    .collect::<Vec<_>>()
            ),
        );
    }

    // A local by its prefix.
    let (text, pos) = at(&program(
        "",
        "    let alpha_value = 1;\n    let r = alpha_|",
    ));
    ra.change(&main, &text);
    let (items, _) = ra.complete(&main, pos, None);
    r.check(
        "local by prefix",
        has(&items, "alpha_value"),
        format!("{:?}", top(&items)),
    );

    // Signature help, hover and inlay hints.
    let (text, pos) = at(&program(
        "",
        "    let mut a = Account { owner: String::new(), balance: 0 };\n    a.deposit(|",
    ));
    ra.change(&main, &text);
    let id = ra.client.signature_help(&main, pos);
    let sig = ra.answer(id).ok().and_then(|v| {
        LspClient::parse::<req::SignatureHelpRequest>(v)
            .ok()
            .flatten()
    });
    let sig_label = sig
        .as_ref()
        .and_then(|s| s.signatures.first())
        .map(|s| s.label.clone())
        .unwrap_or_default();
    r.check(
        "signature help",
        sig_label.contains("deposit") && sig_label.contains("amount"),
        format!("{sig_label:?}"),
    );

    let (text, pos) = at(&program(
        "",
        "    let mut a = Account { owner: String::new(), balance: 0 };\n    a.depo|sit(1);",
    ));
    ra.change(&main, &text);
    let id = ra.client.hover(&main, pos);
    let hover = ra
        .answer(id)
        .ok()
        .and_then(|v| LspClient::parse::<req::HoverRequest>(v).ok().flatten());
    let hover_text = hover
        .map(|h| format!("{:?}", h.contents))
        .unwrap_or_default();
    r.check(
        "hover",
        hover_text.contains("deposit") && hover_text.contains("Adds money"),
        hover_text.chars().take(140).collect(),
    );

    let text = program(
        "",
        "    let x = 5;\n    let name = String::new();\n    let _ = (x, name);",
    );
    ra.change(&main, &text);
    let last = text.matches('\n').count() as u32;
    let id = ra.client.inlay_hints(
        &main,
        CharRange {
            start: CharPos::new(0, 0),
            end: CharPos::new(last, 0),
        },
    );
    let hints = ra
        .answer(id)
        .ok()
        .and_then(|v| LspClient::parse::<req::InlayHintRequest>(v).ok().flatten())
        .unwrap_or_default();
    let hint_labels: Vec<String> = hints
        .iter()
        .map(|h| match &h.label {
            lt::InlayHintLabel::String(s) => s.clone(),
            lt::InlayHintLabel::LabelParts(p) => {
                p.iter().map(|x| x.value.as_str()).collect::<String>()
            }
        })
        .collect();
    r.check(
        "inlay hints",
        hint_labels.iter().any(|h| h.contains("i32"))
            && hint_labels.iter().any(|h| h.contains("String")),
        format!("{hint_labels:?}"),
    );

    // Diagnostics: a syntax error as the text changes, a type error from `cargo check` on save.
    let broken = program("", "    let x: i32 = ;");
    ra.change(&main, &broken);
    let deadline = Instant::now() + Duration::from_secs(30);
    while ra.diagnostics.get(&main).is_none_or(|d| d.is_empty()) && Instant::now() < deadline {
        ra.pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    r.check(
        "syntax diagnostics",
        ra.diagnostics.get(&main).is_some_and(|d| !d.is_empty()),
        format!(
            "{:?}",
            ra.diagnostics
                .get(&main)
                .map(|d| d.iter().map(|x| x.message.clone()).collect::<Vec<_>>())
        ),
    );

    let mistyped = program("", "    let x: i32 = \"text\";\n    let _ = x;");
    std::fs::write(&main, &mistyped).unwrap();
    ra.change(&main, &mistyped);
    ra.client.did_save(&main, &mistyped);
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut type_error = false;
    while !type_error && Instant::now() < deadline {
        ra.pump();
        type_error = ra
            .diagnostics
            .get(&main)
            .is_some_and(|d| d.iter().any(|x| x.message.contains("mismatched types")));
        std::thread::sleep(Duration::from_millis(100));
    }
    r.check(
        "type error on save (cargo check)",
        type_error,
        format!(
            "{:?}",
            ra.diagnostics
                .get(&main)
                .map(|d| d.iter().map(|x| x.message.clone()).collect::<Vec<_>>())
        ),
    );
    eprintln!(
        "resident at the end: {} MB; server messages: {:?}",
        ra.rss_mb(),
        ra.messages
    );
    // rust-analyzer's `cargo check` has a target dir of its own: the IDE's builds (`target/debug`)
    // and the server's checks do not wait for each other's lock.
    // (A `CARGO_TARGET_DIR` in the environment moves every target dir, `rust-analyzer` included.)
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| dir.join("target"), PathBuf::from);
    let held: Vec<String> = std::fs::read_dir(&target)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    r.check(
        "own target dir",
        held.iter().any(|n| n == "rust-analyzer"),
        format!(
            "{} holds {} entries, among them {:?}",
            target.display(),
            held.len(),
            held.iter()
                .filter(|n| n.starts_with("rust"))
                .collect::<Vec<_>>()
        ),
    );

    ra.client.shutdown();
    if std::env::var_os("RS_RC_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
    r.finish();
}

/// A form application the way the IDE makes it: `create_project`, a form with a Button, a Memo and
/// a DBGrid on a SQLite table, its components listed in the unit, and the CCL features the form
/// needs on the dependency.  `ccl` is the folder the dependency names.
fn form_project(dir: &Path, ccl: &str) -> (PathBuf, PathBuf) {
    use final_forge::designer::codegen;
    let rfm = codegen::create_project(dir, "Form1").unwrap();
    let text = "object Form1: Form\n  Caption = 'Accounts'\n  ClientWidth = 480\n  ClientHeight = 360\n  OnCreate = form_create\n  object Button1: Button\n    Left = 8\n    Top = 8\n    Caption = '&Load'\n    OnClick = button1_click\n  end\n  object Memo1: Memo\n    Left = 8\n    Top = 40\n    Width = 460\n    Height = 80\n  end\n  object DBGrid1: DBGrid\n    Left = 8\n    Top = 130\n    Width = 460\n    Height = 200\n    DataSource = PeopleSource\n  end\n  object Conn: SQLiteConnection\n    DatabaseName = 'people.db'\n  end\n  object People: SQLiteTable\n    Connection = Conn\n    TableName = 'people'\n  end\n  object PeopleSource: DataSource\n    DataSet = People\n  end\nend\n";
    std::fs::write(&rfm, text).unwrap();
    let unit = lang::form_units_for(&rfm).unit_path(&rfm);
    let fields: Vec<(String, String)> = [
        ("Button1", "Button"),
        ("Memo1", "Memo"),
        ("DBGrid1", "DBGrid"),
        ("Conn", "SQLiteConnection"),
        ("People", "SQLiteTable"),
        ("PeopleSource", "DataSource"),
    ]
    .into_iter()
    .map(|(n, t)| (n.to_string(), t.to_string()))
    .collect();
    lang::form_units_for(&rfm)
        .sync_components(&unit, "Form1", &fields)
        .unwrap();
    let features = codegen::features_for_form(text);
    let cargo = codegen::cargo_toml("accounts")
        .replace(&codegen::ccl_path(), ccl)
        .replace(
            "default-features = false }",
            &format!(
                "default-features = false, features = [{}] }}",
                features
                    .iter()
                    .map(|f| format!("\"{f}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    std::fs::write(dir.join("Cargo.toml"), cargo).unwrap();
    (rfm, unit)
}

/// The form unit with `body` as a method of the form, and the position of the `|` in it.
fn form_probe(unit_text: &str, body: &str) -> (String, CharPos) {
    at(&format!(
        "{unit_text}\nimpl Form1 {{\n    fn probe(&mut self) {{\n{body}\n    }}\n}}\n"
    ))
}

fn form_unit_run(ccl: &str, tag: &str) {
    let dir = scratch(tag);
    let (_rfm, unit) = form_project(&dir, ccl);
    let mut ra = Ra::start(&dir).expect("rust-analyzer starts");
    let unit_text = std::fs::read_to_string(&unit).unwrap();
    ra.open(&unit, &unit_text);
    let loaded = ra.load(Duration::from_secs(600));
    let mut r = Report(Vec::new());
    r.check(
        "loads the form project",
        ra.health == "ok" || ra.health.is_empty(),
        format!(
            "loaded after {loaded:?}, health {:?} {:?}, {} MB resident",
            ra.health,
            ra.status_message,
            ra.rss_mb()
        ),
    );

    // The form's components through its accessors (`self.Button1()`): `ccl::form!` is a proc macro
    // of the `ccl` path dependency, so this is also the proof that its expansion reaches the editor.
    let (text, pos) = form_probe(&unit_text, "        self.|");
    ra.change(&unit, &text);
    let (items, took) = ra.complete_warm(&unit, pos, Some('.'));
    r.check(
        "self. components",
        has(&items, "Button1") && has(&items, "Memo1") && has(&items, "DBGrid1"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );
    eprintln!(
        "self. items with sort_text: {:?}",
        items
            .iter()
            .filter(|i| i.label.starts_with("Button1")
                || i.label.starts_with("create")
                || i.label == "__app"
                || i.label.starts_with("with_taken"))
            .map(|i| (i.label.clone(), i.sort_text.clone(), i.kind))
            .collect::<Vec<_>>()
    );
    let order = ranked(&items, &unit);
    r.check(
        "self. components rank first",
        order.iter().take(8).any(|l| l.starts_with("Button1"))
            && order.iter().take(8).any(|l| l.starts_with("Memo1")),
        format!(
            "{:?}; Button1 at {:?}, Memo1 at {:?}",
            &order[..order.len().min(10)],
            order.iter().position(|l| l.starts_with("Button1")),
            order.iter().position(|l| l.starts_with("Memo1"))
        ),
    );

    let (text, pos) = form_probe(&unit_text, "        self.Memo1().|");
    ra.change(&unit, &text);
    let (items, took) = ra.complete_warm(&unit, pos, Some('.'));
    r.check(
        "self.Memo1(). members",
        has(&items, "append") && has(&items, "lines_mut"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );

    let (text, pos) = form_probe(&unit_text, "        self.Button1().|");
    ra.change(&unit, &text);
    let (items, took) = ra.complete_warm(&unit, pos, Some('.'));
    r.check(
        "self.Button1(). members",
        has(&items, "set_caption") || has(&items, "caption"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );

    // CCL's own paths, macros and the prelude.
    let (text, pos) = form_probe(&unit_text, "        let _ = ccl::|");
    ra.change(&unit, &text);
    let (items, took) = ra.complete_warm(&unit, pos, Some(':'));
    r.check(
        "ccl::",
        has(&items, "prelude") && has(&items, "app"),
        format!("{} items in {took:?}: {:?}", items.len(), top(&items)),
    );

    let (text, pos) = form_probe(&unit_text, "        let app = App::|");
    ra.change(&unit, &text);
    let (items, _) = ra.complete(&unit, pos, Some(':'));
    r.check(
        "App:: from the prelude",
        has(&items, "new") && has(&items, "lean"),
        format!("{:?}", top(&items)),
    );

    // The event handler: its signature and the sender's members.
    let (text, pos) = form_probe(
        &unit_text,
        "        let sender: &mut Button = self.Button1();\n        sender.|",
    );
    ra.change(&unit, &text);
    let (items, _) = ra.complete(&unit, pos, Some('.'));
    r.check(
        "a Button's members",
        !items.is_empty() && has(&items, "ctl"),
        format!("{:?}", top(&items)),
    );

    let (text, pos) = at(&format!(
        "{unit_text}\n#[ccl::handlers]\nimpl Form1 {{\n    /// Handles `OnClick`.\n    fn button1_click(&mut self, sender: &mut Button, |) {{}}\n}}\n"
    ));
    ra.change(&unit, &text);
    let id = ra.client.hover(&unit, CharPos::new(pos.line, 14));
    let hover = ra
        .answer(id)
        .ok()
        .and_then(|v| LspClient::parse::<req::HoverRequest>(v).ok().flatten());
    r.check(
        "hover on a handler",
        hover.is_some(),
        format!(
            "{:?}",
            hover.map(|h| format!("{:?}", h.contents)
                .chars()
                .take(100)
                .collect::<String>())
        ),
    );

    // Signature help on a CCL method.
    let (text, pos) = form_probe(&unit_text, "        self.Memo1().append(|");
    ra.change(&unit, &text);
    let id = ra.client.signature_help(&unit, pos);
    let sig = ra.answer(id).ok().and_then(|v| {
        LspClient::parse::<req::SignatureHelpRequest>(v)
            .ok()
            .flatten()
    });
    let sig_label = sig
        .as_ref()
        .and_then(|s| s.signatures.first())
        .map(|s| s.label.clone())
        .unwrap_or_default();
    r.check(
        "signature help on append",
        sig_label.contains("append") && sig_label.contains("line"),
        format!("{sig_label:?}"),
    );

    // While the IDE builds the program (cargo holds `target/debug`'s lock), completion still
    // answers: rust-analyzer's own target dir keeps them apart.
    // The IDE's own build job (it ends cargo's compilers with it when stopped).
    let cargo = final_forge::designer::toolchain::cargo().unwrap_or_else(|| "cargo".into());
    // XCUT-17: wait for the build's first event (30 s at most) instead of a fixed 2 s.
    let started = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = started.clone();
    let job = final_forge::designer::build::start_cargo_build(&cargo, &dir, "debug", move |_| {
        flag.store(true, std::sync::atomic::Ordering::SeqCst)
    });
    let began_wait = Instant::now();
    while !started.load(std::sync::atomic::Ordering::SeqCst)
        && job.is_running()
        && began_wait.elapsed() < Duration::from_secs(30)
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    let (text, pos) = form_probe(&unit_text, "        self.Memo1().|");
    ra.change(&unit, &text);
    let (items, took) = ra.complete(&unit, pos, Some('.'));
    r.check(
        "completes while cargo build runs",
        has(&items, "append") && took < Duration::from_secs(10),
        format!(
            "{} items in {took:?}; the build was still running: {}",
            items.len(),
            job.is_running()
        ),
    );
    job.kill();
    let deadline = Instant::now() + Duration::from_secs(20);
    while job.is_running() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    r.check(
        "stopping the build ends it",
        !job.is_running(),
        String::new(),
    );
    eprintln!(
        "resident at the end: {} MB; rust-analyzer's progress titles: {:?}",
        ra.rss_mb(),
        ra.progress.iter().take(8).collect::<Vec<_>>()
    );

    ra.client.shutdown();
    if std::env::var_os("RS_RC_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
    r.finish();
}

#[test]
#[ignore = "external: rust-analyzer+cargo"]
fn rust_analyzer_completes_the_form_unit_through_the_ccl_path_dependency() {
    final_forge::register_languages();
    form_unit_run(&ccl_root(), "form");
}

/// The installed layout: CCL is a folder beside the program (`<install>\ccl`), not the development
/// tree.  `RS_RC_BUNDLE` names a copy of CCL's source (the installer's `ccl` folder); the test
/// does nothing without it.
#[test]
#[ignore = "needs RS_RC_BUNDLE (a copy of the CCL source)"]
fn rust_analyzer_loads_ccl_from_a_bundled_copy() {
    final_forge::register_languages();
    let bundle = std::env::var("RS_RC_BUNDLE")
        .ok()
        .filter(|b| Path::new(b).join("Cargo.toml").is_file())
        .expect("RS_RC_BUNDLE names a copy of CCL");
    form_unit_run(&bundle.replace('\\', "/"), "bundle");
}

/// A big project: rust-analyzer on this repository's own `ide` crate (CCL and every dependency it
/// has, DuckDB's build script included).  A cold start builds all that for the server, so it is
/// slow and big: the test does nothing unless `RS_RC_BIG` is set.
#[test]
#[ignore = "needs rust-analyzer; cold start up to 30 min"]
fn rust_analyzer_works_on_the_ide_crate_itself() {
    final_forge::register_languages();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let file = dir.join("src").join("designer").join("ide").join("lsp.rs");
    let mut ra = Ra::start(&dir).expect("rust-analyzer starts");
    let original = std::fs::read_to_string(&file).unwrap();
    ra.open(&file, &original);
    let loaded = ra.load(Duration::from_secs(1800));
    let mut r = Report(Vec::new());
    r.check(
        "loads the ide crate",
        ra.health == "ok" || ra.health.is_empty(),
        format!(
            "loaded after {loaded:?}, health {:?} {:?}, {} MB resident",
            ra.health,
            ra.status_message,
            ra.rss_mb()
        ),
    );
    let probe = format!(
        "{original}\nimpl Ide {{\n    fn probe_completion(&mut self) {{\n        self.lsp.§\n    }}\n}}\n"
    );
    let (text, pos) = at_mark(&probe, '§');
    ra.change(&file, &text);
    let (items, took) = ra.complete_warm(&file, pos, Some('.'));
    r.check(
        "self.lsp. in a 2,600-line file",
        has(&items, "client") && has(&items, "diagnostics"),
        format!("{} items in {took:?}", items.len()),
    );
    let (text, pos) = at_mark(
        &format!(
            "{original}\nimpl Ide {{\n    fn probe_completion(&mut self, app: &mut App) {{\n        app.§\n    }}\n}}\n"
        ),
        '§',
    );
    ra.change(&file, &text);
    let (items, took) = ra.complete_warm(&file, pos, Some('.'));
    r.check(
        "app. (CCL's App)",
        !items.is_empty() && has(&items, "with_taken_as"),
        format!("{} items in {took:?}", items.len()),
    );
    eprintln!("resident at the end: {} MB", ra.rss_mb());
    ra.client.shutdown();
    r.finish();
}

/// The IDE with a real rust-analyzer: typing in the editor pops the lists up.
#[test]
#[ignore = "external: rust-analyzer+cargo"]
fn typing_in_a_rust_editor_pops_the_lists_up() {
    final_forge::register_languages();
    use ccl::extra::{CodeEdit, TextPos};
    use ccl::prelude::*;
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;

    let rust = lang::by_id("rust").unwrap();
    assert!(
        rust.toolchain().unwrap().locate("").is_some(),
        "cargo is installed"
    );
    let paths = ToolPaths::default();
    let server = rust.server().unwrap();
    assert!(
        server
            .command(&paths)
            .is_some_and(|(p, _)| server.check(&p, &paths).is_ok()),
        "rust-analyzer is installed"
    );
    let dir = scratch("typing");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), CONSOLE_CARGO).unwrap();
    let main = dir.join("src").join("main.rs");
    std::fs::write(&main, program("", "    ")).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide].docs[0].editor;
    let pump_until =
        |app: &mut App, secs: u64, what: &str, mut done: Box<dyn FnMut(&mut App) -> bool>| {
            let end = Instant::now() + Duration::from_secs(secs);
            while !done(app) {
                assert!(Instant::now() < end, "timed out waiting for {what}");
                app.pump(1);
                std::thread::sleep(Duration::from_millis(30));
            }
        };
    // Rust keeps the editor's own triggers (`.` and `::`); the server's `'` and `(` are not used.
    assert!(app[editor].completion_triggers().is_empty());
    // The status bar says `loading` until the project is loaded.
    pump_until(
        &mut app,
        300,
        "the project to load",
        Box::new(move |app| {
            let (panel, status) = (app[ide].lsp_status_panel(), app[ide].status.unwrap());
            app[status].panel_text(panel).ends_with("ready")
        }),
    );

    let at_line = program("", "    ")
        .lines()
        .position(|l| l == "    ")
        .unwrap();
    app.set_focus(editor.id());
    let select_line = move |app: &mut App| {
        let n = app[editor].line_text(at_line).chars().count();
        app[editor].set_selections(&[(TextPos::new(at_line, 0), TextPos::new(at_line, n))]);
    };
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.set_caret(TextPos::new(at_line, 4), false));
    app.type_text("let a = std::");
    pump_until(
        &mut app,
        60,
        "std:: members",
        Box::new(move |app| app[editor].completion_visible()),
    );
    assert!(
        app[editor]
            .completion_labels()
            .iter()
            .any(|l| l.starts_with("collections")),
        "{:?}",
        app[editor].completion_labels()
    );
    app[editor].hide_completions();

    select_line(&mut app);
    app.type_text("let s = String::new(); s.");
    pump_until(
        &mut app,
        60,
        "String members",
        Box::new(move |app| app[editor].completion_visible()),
    );
    assert!(
        app[editor]
            .completion_labels()
            .iter()
            .any(|l| l.starts_with("push_str")),
        "{:?}",
        app[editor].completion_labels()
    );
    app[editor].hide_completions();
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
