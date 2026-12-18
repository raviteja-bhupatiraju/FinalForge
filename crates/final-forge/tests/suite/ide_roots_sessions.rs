//! Language sessions of a workspace (docs/multi-root-design.md, step 6): two roots of the same language have a
//! session each, started when a file of that root opens; a session goes with its root.  The server is a script that
//! logs the root it is started for.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ccl::comctrls::StatusBar;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, features};

const FAKE: &str = r#"#!/usr/bin/env python3
import sys, json, os
if "--version" in sys.argv:
    print("rust-analyzer 1.0.0 (fake)"); sys.exit(0)
log = os.path.join(os.path.dirname(os.path.abspath(__file__)), "starts.log")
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
while True:
    m = read()
    if m is None: break
    method = m.get("method")
    if method == "initialize":
        open(log, "a").write((m["params"].get("rootUri") or "none") + "\n")
        send({"jsonrpc": "2.0", "id": m["id"], "result": {"capabilities": {}}})
    elif method == "shutdown": send({"jsonrpc": "2.0", "id": m["id"], "result": None})
    elif method == "exit": break
    elif "id" in m and method: send({"jsonrpc": "2.0", "id": m["id"], "result": None})
"#;

fn crate_dir(parent: &Path, name: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("src/util.rs"), "pub fn hello() {}\n").unwrap();
    dir
}

fn starts(b: &Path) -> Vec<String> {
    std::fs::read_to_string(b.join("starts.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| l.rsplit('/').next().unwrap_or("").to_string())
        .collect()
}

fn panels(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let status: Handle<StatusBar> = app[ide].status.unwrap();
    app[status]
        .panels()
        .iter()
        .map(|p| p.text.clone())
        .collect()
}

fn pump_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while !done(app) {
        assert!(
            std::time::Instant::now() < end,
            "timed out waiting for {what}"
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn each_root_of_a_language_gets_its_own_session_started_when_its_file_opens() {
    final_forge::register_languages();
    features::set_extra_features(None);
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootssess_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    std::fs::create_dir_all(&b).unwrap();
    let fake = b.join("fake-ra");
    std::fs::write(&fake, FAKE).unwrap();
    // Windows does not run a script by its shebang: a .cmd runs it with the interpreter on PATH.
    #[cfg(windows)]
    let fake = {
        let cmd = b.join("fake-ra.cmd");
        std::fs::write(&cmd, "@python \"%~dp0fake-ra\" %*\r\n").unwrap();
        cmd
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let settings = b.join("settings.txt");
    std::fs::write(&settings, format!("lang.rust.server={}\n", fake.display())).unwrap();
    let (a, c, d) = (
        crate_dir(&b, "alpha"),
        crate_dir(&b, "beta"),
        crate_dir(&b, "gamma"),
    );

    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    // One root: nothing is qualified, and no second session exists.
    assert!(
        !panels(&app, ide).iter().any(|p| p.contains("(alpha)")),
        "{:?}",
        panels(&app, ide)
    );
    for x in [&c, &d] {
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, x))
                .unwrap()
        );
    }
    // A file of the second root: its own session, started for that root.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &c.join("src/util.rs"), None));
    pump_until(&mut app, "beta's server", |_| {
        starts(&b).contains(&"beta".to_string())
    });
    assert_eq!(starts(&b).iter().filter(|s| *s == "beta").count(), 1);
    assert!(
        panels(&app, ide).iter().any(|p| p.contains("(beta)")),
        "the panel names the root: {:?}",
        panels(&app, ide)
    );
    // Another file of the same root: no new server.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &c.join("src/main.rs"), None));
    app.pump(5);
    assert_eq!(
        starts(&b).iter().filter(|s| *s == "beta").count(),
        1,
        "{:?}",
        starts(&b)
    );
    // The third root has its own.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &d.join("src/util.rs"), None));
    pump_until(&mut app, "gamma's server", |_| {
        starts(&b).contains(&"gamma".to_string())
    });
    assert!(
        !starts(&b).contains(&"alpha".to_string()),
        "the primary root's server starts by itself, not for another root's file: {:?}",
        starts(&b)
    );

    // A root leaves: its session and panel go; the others stay.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.remove_root_folder(app, &c))
            .unwrap()
    );
    let p = panels(&app, ide);
    assert!(!p.iter().any(|t| t.contains("(beta)")), "{p:?}");
    assert!(p.iter().any(|t| t.contains("(gamma)")), "{p:?}");
    // Its file opens again as a plain file: no server for it any more beyond the project's.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}
