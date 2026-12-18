//! The Craw panel's "ready" against inline Rust in main.craw of "Craw: Rust Interop": `craw lsp` answers
//! `initialize` at once, but completion inside a `rust:` block needs its own rust-analyzer to load.

use std::time::{Duration, Instant};

use final_forge::lang::{Language, LanguageServer};
use final_forge::lsp::{CharPos, LspClient, LspEvent, StatusView};

fn main() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("craw-inline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    final_forge::lang::craw::Craw
        .create_from_template("craw_rust_interop", &dir)
        .unwrap();
    let main = dir.join("main.craw");
    let text = std::fs::read_to_string(&main).unwrap();
    let (program, args) =
        final_forge::lang::craw::find_mode(final_forge::lang::craw_tools::Mode::Lsp, "")
            .expect("craw lsp");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut settings = final_forge::lang::craw::CrawLsp.settings();
    let ra = final_forge::lsp::rust_analyzer_path()
        .unwrap()
        .to_string_lossy()
        .to_string();
    settings.initialization_options["rust"]["analyzerPath"] = serde_json::json!(ra);
    settings.configuration["rust"]["analyzerPath"] = serde_json::json!(ra);
    let mut client = LspClient::start(&program, &args, &dir, settings, Box::new(|| {})).unwrap();
    client.did_open(&main, "craw", &text);
    let t0 = Instant::now();
    let mut view = StatusView::default();
    view.restart(t0);
    let mut last = view.text("Craw", t0);
    println!("[{:6.2}s] panel: {last}", 0.0);
    let (l, line) = text
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("std::thread::available_parallelism"))
        .unwrap();
    let col = line.find("std::thread::").unwrap() + "std::thread::".len();
    let mut pending = None;
    let mut next = Instant::now();
    while t0.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(10));
        for ev in client.poll() {
            view.apply(&ev, false);
            if let LspEvent::Response { id, result, .. } = &ev
                && Some(format!("{id:?}")) == pending
            {
                pending = None;
                let n = result
                    .as_ref()
                    .ok()
                    .and_then(|v| {
                        v.get("items")
                            .and_then(|i| i.as_array())
                            .or_else(|| v.as_array())
                    })
                    .map(|a| {
                        a.iter()
                            .filter(|i| i["label"] == "available_parallelism")
                            .count()
                    })
                    .unwrap_or(0);
                if n > 0 {
                    println!(
                        "[{:6.2}s] INLINE RUST COMPLETION COMPLETE",
                        t0.elapsed().as_secs_f32()
                    );
                    return;
                }
            }
            let t = view.text("Craw", Instant::now());
            if t != last {
                println!("[{:6.2}s] panel: {t}", t0.elapsed().as_secs_f32());
                last = t;
            }
        }
        if view.ready && pending.is_none() && Instant::now() >= next {
            next = Instant::now() + Duration::from_millis(500);
            pending = Some(format!(
                "{:?}",
                client.completion(&main, CharPos::new(l as u32, col as u32), Some(':'))
            ));
        }
    }
    println!("never complete in 120 s");
}
