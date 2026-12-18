//! The faint tint of the caret's line while the language server still computes a completion list: the IDE
//! with a fake server that holds its answer back (shown after the delay, gone when the answer comes, in the
//! text terminal's cells too).  The state machine itself is tested in `ccl::extra::codeedit`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, PENDING_TINT_DELAY, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, features};

/// A server whose completion answers wait for the file `release` (which it then deletes): it answers one item, or an empty list
/// once the file `empty` exists.  `asked.log` gets a line for each request.
const FAKE: &str = r#"#!/usr/bin/env python3
import sys, json, os, time
if "--version" in sys.argv:
    print("rust-analyzer 1.0.0 (fake)"); sys.exit(0)
here = os.path.dirname(os.path.abspath(__file__))
def read():
    n = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line: return None
        line = line.strip()
        if not line: break
        if line.lower().startswith(b"content-length:"): n = int(line.split(b":")[1])
    return json.loads(sys.stdin.buffer.read(n))
def send(o):
    b = json.dumps(o).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(b) + b); sys.stdout.buffer.flush()
asked = 0
while True:
    m = read()
    if m is None: break
    method = m.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": m["id"], "result": {"capabilities": {"completionProvider": {}, "textDocumentSync": 1}}})
    elif method == "initialized":
        open(os.path.join(here, "ready.log"), "w").write("ready")
    elif method == "textDocument/completion":
        asked += 1
        open(os.path.join(here, "asked.log"), "a").write("%d\n" % asked)
        gate = os.path.join(here, "release")
        while not os.path.exists(gate): time.sleep(0.01)
        os.remove(gate)
        items = [] if os.path.exists(os.path.join(here, "empty")) else [{"label": "alpha_item", "kind": 3}]
        send({"jsonrpc": "2.0", "id": m["id"], "result": {"isIncomplete": False, "items": items}})
    elif method == "shutdown": send({"jsonrpc": "2.0", "id": m["id"], "result": None})
    elif method == "exit": break
    elif "id" in m and method: send({"jsonrpc": "2.0", "id": m["id"], "result": None})
"#;

fn pump_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn asked(b: &Path) -> usize {
    std::fs::read_to_string(b.join("asked.log")).map_or(0, |t| t.lines().count())
}

fn fake_server(b: &Path) -> PathBuf {
    let fake = b.join("fake-ra");
    std::fs::write(&fake, FAKE).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fake
}

#[cfg(unix)]
#[test]
fn the_line_is_tinted_after_the_delay_while_the_server_is_slow_and_clear_when_it_answers() {
    final_forge::register_languages();
    features::set_extra_features(None);
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tint_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let project = b.join("proj");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"proj\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    let main = project.join("src/main.rs");
    std::fs::write(&main, "fn main() {\n    \n}\n").unwrap();
    let fake = fake_server(&b);
    let settings = b.join("settings.txt");
    std::fs::write(&settings, format!("lang.rust.server={}\n", fake.display())).unwrap();

    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &project))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == main)
        .unwrap()
        .editor;
    app.pump(3);
    app.set_focus(editor.id());
    assert_eq!(
        app.focused(),
        Some(editor.id()),
        "the editor takes the focus"
    );
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.set_caret(TextPos::new(1, 4), false));
    // One word typed once the server is up: the request is made again by itself should it come too early.
    pump_until(&mut app, "the server to be ready", |_| {
        b.join("ready.log").exists()
    });
    app.pump(5);
    app.type_text("a");
    pump_until(&mut app, "the server to be asked", |_| asked(&b) > 0);
    // Asked, not answered: no tint at first, the tint on the caret's line once the delay has passed.
    pump_until(&mut app, "the request to be pending", |app| {
        app[editor].completion_pending()
    });
    let before = Instant::now();
    assert_eq!(
        app[editor].completion_pending_tint_at(before),
        None,
        "a fresh request shows nothing"
    );
    pump_until(&mut app, "the tint", |app| {
        app[editor].completion_pending_line().is_some()
    });
    assert_eq!(app[editor].completion_pending_line(), Some(1));
    assert!(
        before.elapsed() + Duration::from_millis(60) >= PENDING_TINT_DELAY,
        "shown after the delay"
    );
    assert!(!app[editor].completion_visible());
    // The answer: the list shows and the tint is gone.
    std::fs::write(b.join("release"), "").unwrap();
    pump_until(&mut app, "the list", |app| app[editor].completion_visible());
    assert_eq!(app[editor].completion_pending_line(), None);
    assert!(!app[editor].completion_pending());

    // An empty answer ends it too (Esc first closes the list).
    std::fs::write(b.join("empty"), "").unwrap();
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    assert!(!app[editor].completion_visible());
    let n = asked(&b);
    app.type_text("b");
    pump_until(&mut app, "the second request", |_| asked(&b) > n);
    pump_until(&mut app, "the second tint", |app| {
        app[editor].completion_pending_line().is_some()
    });
    std::fs::write(b.join("release"), "").unwrap();
    pump_until(&mut app, "the tint to go", |app| {
        !app[editor].completion_pending()
    });
    assert!(
        !app[editor].completion_visible(),
        "an empty list shows nothing"
    );

    // Esc ends a pending request's tint.
    let n = asked(&b);
    app.type_text("c");
    pump_until(&mut app, "the third request", |_| asked(&b) > n);
    pump_until(&mut app, "the third tint", |app| {
        app[editor].completion_pending_line().is_some()
    });
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    assert_eq!(app[editor].completion_pending_line(), None);
    std::fs::write(b.join("release"), "").unwrap();

    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}

/// `self.` asks the server as `self.l` does: the dot is a trigger character of its own.
#[cfg(unix)]
#[test]
fn a_typed_dot_asks_the_server_for_members() {
    final_forge::register_languages();
    features::set_extra_features(None);
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("dot_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let project = b.join("proj");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"proj\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    let main = project.join("src/main.rs");
    std::fs::write(&main, "fn main() {\n    self\n}\n").unwrap();
    let fake = fake_server(&b);
    let settings = b.join("settings.txt");
    std::fs::write(&settings, format!("lang.rust.server={}\n", fake.display())).unwrap();
    std::fs::write(b.join("release"), "").unwrap();

    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &project))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == main)
        .unwrap()
        .editor;
    app.pump(3);
    app.set_focus(editor.id());
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.set_caret(TextPos::new(1, 8), false));
    pump_until(&mut app, "the server to be ready", |_| {
        b.join("ready.log").exists()
    });
    app.pump(5);
    let _ = std::fs::remove_file(b.join("release"));
    app.type_text(".");
    pump_until(&mut app, "the server to be asked after the dot", |_| {
        asked(&b) > 0
    });
    std::fs::write(b.join("release"), "").unwrap();
    pump_until(&mut app, "the members", |app| {
        app[editor].completion_visible()
    });
    assert_eq!(app[editor].completion_labels(), ["alpha_item"]);
    assert_eq!(asked(&b), 1, "one request for the dot");

    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}

#[cfg(feature = "tui")]
mod tui {
    use std::time::{Duration, Instant};

    use ccl::extra::{CodeEdit, TextPos};
    use ccl::prelude::*;
    use ccl::widgetsets::tui::{HeadlessHandle, Rgb};
    use final_forge::designer::ide::Ide;

    use super::super::tui_boot::boot_headless;

    /// The cell colors of the text row showing `needle`, at `col`.
    fn bg_at(term: &HeadlessHandle, needle: &str, col: usize) -> Rgb {
        let screen = term.screen();
        let row = screen
            .lines()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} not on the screen:\n{screen}"));
        term.cell(col, row).unwrap().bg
    }

    fn settle(app: &mut App) {
        for _ in 0..5 {
            app.pump(1);
        }
    }

    #[test]
    fn the_terminal_paints_the_pending_line_with_a_tinted_background() {
        let dir = std::env::temp_dir().join(format!("tui_tint_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.rs");
        std::fs::write(
            &file,
            "fn main() {\n    let first = 1;\n    let second = 2;\n}\n",
        )
        .unwrap();
        let (mut app, ide, term) = boot_headless(120, 40);
        settle(&mut app);
        let line = format!("edit {}", file.display());
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.command(app, &line);
        });
        settle(&mut app);
        let editor = app[ide]
            .docs
            .iter()
            .find(|d| d.path == file)
            .unwrap()
            .editor;
        app.set_focus(editor.id());
        app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.set_caret(TextPos::new(1, 9), false));
        settle(&mut app);
        let at = term
            .screen()
            .lines()
            .find_map(|l| l.find("let first"))
            .unwrap();
        let col = at + 30;
        let (caret_before, other_before) = (
            bg_at(&term, "let first", col),
            bg_at(&term, "let second", col),
        );
        // A request pending for long enough to show in full (the clock is the editor's own, back-dated).
        app[editor].begin_completion_pending_at(Instant::now() - Duration::from_secs(1));
        settle(&mut app);
        let (caret_tinted, other_tinted) = (
            bg_at(&term, "let first", col),
            bg_at(&term, "let second", col),
        );
        assert_ne!(caret_tinted, caret_before, "the caret's line is tinted");
        assert_eq!(other_tinted, other_before, "other lines are not");
        app[editor].end_completion_pending();
        settle(&mut app);
        assert_eq!(
            bg_at(&term, "let first", col),
            caret_before,
            "and the tint is gone"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
