//! rust-analyzer accepts the IDE's settings: no "invalid config" health or message for a plain Cargo project.
//! Ignored (external) where rust-analyzer is not installed: run it with --run-ignored.

use std::time::{Duration, Instant};

use final_forge::lsp::{LspClient, LspEvent};

#[test]
#[ignore = "external: rust-analyzer"]
fn rust_analyzer_reports_no_invalid_config() {
    final_forge::register_languages();
    check_variant("default");
    final_forge::workflow::lint::configure(true, "-W clippy::pedantic");
    check_variant("clippy");
    final_forge::workflow::lint::configure(false, "");
    final_forge::workflow::trust::set_restricted(true);
    check_variant("restricted");
    final_forge::workflow::trust::set_restricted(false);
    // A mixed Cargo + Craw project: Craw's shadow crate sits inside the Cargo workspace with its own rust-analyzer.toml.
    check_variant("mixed");
}

fn check_variant(name: &str) {
    let ra = final_forge::lsp::rust_analyzer_path().expect("rust-analyzer is installed");
    let root = std::env::temp_dir().join(format!("ra-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    if name == "mixed" {
        let shadow = root.join(".craw/shadow");
        std::fs::create_dir_all(&shadow).unwrap();
        std::fs::write(
            shadow.join("rust-analyzer.toml"),
            "[check]\noverrideCommand = [\"rustc\", \"--emit=metadata\", \"src/main.rs\"]\n",
        )
        .unwrap();
    }
    let file = root.join("src/main.rs");
    let text = "fn main() { let v = vec![1]; println!(\"{:?}\", v); }\n";
    std::fs::write(&file, text).unwrap();

    let mut client = LspClient::start(
        &ra,
        &[],
        &root,
        final_forge::lang::rust::analyzer_settings(),
        Box::new(|| {}),
    )
    .expect("spawn");
    client.did_open(&file, "rust", text);
    let mut bad = Vec::new();
    let t0 = Instant::now();
    let mut quiet_since: Option<Instant> = None;
    while t0.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(20));
        for ev in client.poll() {
            match ev {
                LspEvent::Status {
                    quiescent, message, ..
                } => {
                    if let Some(m) = message.filter(|m| m.to_lowercase().contains("invalid config"))
                    {
                        bad.push(m);
                    }
                    if quiescent {
                        quiet_since.get_or_insert_with(Instant::now);
                    }
                }
                LspEvent::Message { text, .. }
                    if text.to_lowercase().contains("invalid config") =>
                {
                    bad.push(text)
                }
                _ => {}
            }
        }
        if quiet_since.is_some_and(|q| q.elapsed() > Duration::from_secs(3)) || !bad.is_empty() {
            break;
        }
    }
    client.shutdown();
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        bad.is_empty(),
        "rust-analyzer rejected the {name} settings: {bad:?}"
    );
}
