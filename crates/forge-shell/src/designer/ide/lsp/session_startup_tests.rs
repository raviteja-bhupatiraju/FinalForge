use super::*;
use std::sync::mpsc;

#[path = "session_startup_fixture.rs"]
mod fixture;
use fixture::Fixture;

#[test]
fn gated_preparation_leaves_ui_live_and_coalesces_second_request() {
    let mut f = Fixture::new("responsive");
    f.start();
    f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let project_lock = preparation_lock(&f.path);
    assert!(project_lock.try_lock().is_err());
    let ticket = f.app[f.ide].lsp.root_preparation.clone().unwrap();
    f.start();
    assert!(Arc::ptr_eq(
        &ticket,
        f.app[f.ide].lsp.root_preparation.as_ref().unwrap()
    ));
    let handle = f.ide;
    f.app.sender().queue(move |app| {
        app.with_taken_as::<Ide, _>(handle, |app, ide| ide.set_status(app, "UI barrier passed"));
    });
    f.pump_until(|ide| ide.last_message == "UI barrier passed");
    assert!(f.app[f.ide].lsp.root_preparation.is_some());
    let mut same_project = Fixture::new("responsive/other");
    same_project.start();
    let mut independent = Fixture::new("independent");
    independent.start();
    independent
        .entered
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert!(matches!(
        same_project.entered.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    independent.release.send(None).unwrap();
    independent.pump_until(|ide| ide.lsp.root_preparation.is_none());
    f.release.send(None).unwrap();
    f.pump_until(|ide| ide.lsp.root_preparation.is_none());
    assert_eq!(f.app[f.ide].lsp.shown, "rust-analyzer: no analysis project");
    same_project
        .entered
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    same_project.release.send(None).unwrap();
    same_project.pump_until(|ide| ide.lsp.root_preparation.is_none());
}

#[test]
fn manual_mode_never_dispatches_preparation() {
    let mut f = Fixture::new("manual");
    f.app[f.ide].settings.analyzer_start = "manual".into();
    f.start();
    assert!(f.app[f.ide].lsp.root_preparation.is_none());
    assert!(matches!(
        f.entered.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    assert_eq!(
        f.app[f.ide].lsp.shown,
        "rust-analyzer: not started (click to start)"
    );
}

#[test]
fn canceled_queued_preparation_does_not_run_the_language_hook() {
    let mut first = Fixture::new("queued/first");
    first.start();
    first.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let lock = preparation_lock(&first.path);
    let mut canceled = Fixture::new("queued/canceled");
    canceled.start();
    first.pump_until(|_| Arc::strong_count(&lock) == 3);
    canceled.app[canceled.ide].lsp.shutdown();
    first.release.send(None).unwrap();
    first.pump_until(|_| Arc::strong_count(&lock) == 1);
    assert!(matches!(
        canceled.entered.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
}

#[test]
fn prepared_root_reaches_server_startup() {
    let mut f = Fixture::new("success");
    fixture::register_server();
    f.app[f.ide].lsp.lang = "startup-test-server";
    f.start();
    f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    f.release
        .send(Some(f.path.with_extension("shadow")))
        .unwrap();
    f.pump_until(|ide| ide.lsp.root_preparation.is_none());
    assert_eq!(f.app[f.ide].lsp.shown, "test analyzer: not found");
    assert!(
        f.app[f.ide]
            .last_message
            .contains("test analyzer was not found")
    );
}

#[test]
fn pending_completion_obeys_manual_switch_and_closed_editor() {
    for (name, manual) in [("switch-manual", true), ("close-editor", false)] {
        let mut f = Fixture::new(name);
        f.start();
        f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
        if manual {
            f.app[f.ide].settings.analyzer_start = "manual".into();
        } else {
            f.app
                .with_taken_as::<Ide, _>(f.ide, |app, ide| {
                    assert!(ide.close_doc(app, 0, false));
                })
                .unwrap();
        }
        f.release.send(None).unwrap();
        f.pump_until(|ide| ide.lsp.root_preparation.is_none());
        assert!(!f.app[f.ide].lsp.tried);
        assert_ne!(f.app[f.ide].lsp.shown, "rust-analyzer: no analysis project");
    }
}

#[test]
fn stopping_session_invalidates_pending_completion() {
    for (name, abort) in [("shutdown", false), ("abort", true)] {
        let mut f = Fixture::new(name);
        f.start();
        f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
        let old = f.app[f.ide].lsp.root_preparation.clone().unwrap();
        if abort {
            f.app[f.ide].lsp.abort();
        } else {
            f.app[f.ide].lsp.shutdown();
        }
        f.app[f.ide].lsp.shown = "stopped session".into();
        f.release.send(None).unwrap();
        f.pump_until(|_| Arc::strong_count(&old) == 1);
        assert_eq!(f.app[f.ide].lsp.shown, "stopped session");
    }
}

#[test]
fn replaced_session_rejects_completion_even_with_reused_panel() {
    let mut f = Fixture::new("replace");
    f.start();
    f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let old = f.app[f.ide].lsp.root_preparation.clone().unwrap();
    f.app[f.ide].lsp = LspState::new("rust", 0);
    f.app[f.ide].lsp.shown = "replacement session".into();
    let mut replacement = Fixture::new("replace/other");
    replacement.start();
    assert!(preparation_lock(&replacement.path).try_lock().is_err());
    f.release.send(None).unwrap();
    f.pump_until(|_| Arc::strong_count(&old) == 1);
    assert_eq!(f.app[f.ide].lsp.shown, "replacement session");
    replacement
        .entered
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    replacement.release.send(None).unwrap();
    replacement.pump_until(|ide| ide.lsp.root_preparation.is_none());
}

#[test]
fn completion_targets_parked_session_without_changing_primary() {
    let mut f = Fixture::new("parked");
    f.start();
    f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let parked = std::mem::replace(&mut f.app[f.ide].lsp, LspState::new("none", 0));
    f.app[f.ide].lsp_parked.push(parked);
    f.app[f.ide].lsp.shown = "primary session".into();
    f.release.send(None).unwrap();
    f.pump_until(|ide| ide.lsp_parked[0].root_preparation.is_none());
    assert_eq!(f.app[f.ide].lsp.shown, "primary session");
    assert_eq!(
        f.app[f.ide].lsp_parked[0].shown,
        "rust-analyzer: no analysis project"
    );
}

fn restricted_ide(tag: &str) -> (App, Handle<Ide>, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "forge-root-preparation-trust-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    let mut app = App::new(Box::new(
        ccl::widgetsets::text::TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = Ide::open(&mut app, None);
    app[ide].trust_all = Some(false);
    (app, ide, dir)
}

/// TRUST-01, TRUST-02, LSPDBG-01, LANG-02 (D2): a project server does not start in a folder
/// that is not trusted, whatever the open project is.
#[test]
fn restricted_folder_starts_no_language_server() {
    let (mut app, ide, dir) = restricted_ide("none");
    assert!(!app[ide].path_trusted(&dir));
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        fixture::register_server();
        ide.lsp = LspState::new("startup-test-server", 0);
        ide.start_server(app, &dir);
    })
    .unwrap();
    assert!(app[ide].lsp.client.is_none());
    assert!(
        app[ide].lsp.shown.contains("Restricted Mode"),
        "{}",
        app[ide].lsp.shown
    );
    // The path spelled through a trusted folder is not trusted either (TRUST-24).
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.trust_created_folder(app, &dir.join("src"));
    })
    .unwrap();
    assert!(!app[ide].path_trusted(&dir.join("src/../../elsewhere")));
    assert!(app[ide].path_trusted(&dir.join("src/a/../b")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// TRUST-03, LSPDBG-01: the server and toolchain a workspace file names are used only in a
/// trusted folder.
#[test]
fn untrusted_workspace_server_override_is_ignored() {
    let (mut app, ide, dir) = restricted_ide("paths");
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.set_project_root(app, Some(dir.clone()));
        ide.workspace.settings.insert(
            "finalForge.server.rust".into(),
            serde_json::json!("/tmp/workspace_tool_paths_need_trust"),
        );
    })
    .unwrap();
    let user = app[ide].settings.tool_paths("rust").server;
    assert_eq!(app[ide].tool_paths_for("rust", &dir).server, user);
    app[ide].trust_all = Some(true);
    assert_eq!(
        app[ide].tool_paths_for("rust", &dir).server,
        "/tmp/workspace_tool_paths_need_trust"
    );
    assert!(app[ide].workspace_names_tool_paths());
    let _ = std::fs::remove_dir_all(&dir);
}

/// TRUST-26: when the trust of a root changes, only the parked sessions of that root stop.
#[test]
fn a_trust_change_stops_only_the_parked_sessions_of_that_root() {
    let (mut app, ide, dir) = restricted_ide("parked-trust");
    let other = dir.join("other-root");
    let mut mine = LspState::new("rust", 1);
    mine.home = Some(dir.clone());
    mine.tried = true;
    let mut theirs = LspState::new("rust", 2);
    theirs.home = Some(other.clone());
    theirs.tried = true;
    app[ide].lsp_parked.push(mine);
    app[ide].lsp_parked.push(theirs);
    app[ide].lsp_roots_trust_changed(std::slice::from_ref(&other));
    assert!(
        app[ide].lsp_parked[0].tried,
        "the session of the other root keeps running"
    );
    assert!(
        !app[ide].lsp_parked[1].tried,
        "the changed root's session starts again when needed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// LSPDBG-23: stopping a session hands back the callbacks of its unanswered requests.
// Ticket id of the original fix: lspdbg 23
#[test]
fn stopping_a_session_returns_the_waiting_replies() {
    for abort in [false, true] {
        let mut s = LspState::new("rust", 1);
        let reply: LspReply = Box::new(|_, _, _| {});
        s.pending.insert(7, Pending::Reply(reply));
        let back = if abort { s.abort() } else { s.shutdown() };
        assert_eq!(back.len(), 1);
        assert!(s.pending.is_empty());
    }
}

#[derive(Clone, Copy)]
enum Survivor {
    Helper,
    Split,
    Reopened,
}

#[test]
fn surviving_helper_or_view_gets_a_fresh_preparation_without_an_editor_event() {
    for (name, survivor) in [
        ("handoff-helper", Survivor::Helper),
        ("handoff-split", Survivor::Split),
        ("handoff-reopened", Survivor::Reopened),
    ] {
        let mut f = Fixture::new(name);
        fixture::register_server();
        f.app[f.ide].lsp.lang = "startup-test-server";
        f.app.show_form(f.ide);
        f.app.sync();
        f.start();
        f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
        let old = f.app[f.ide].lsp.root_preparation.clone().unwrap();
        let path = match survivor {
            Survivor::Helper => f.path.with_file_name("survivor.rs"),
            Survivor::Split | Survivor::Reopened => f.path.clone(),
        };
        let fresh = fixture::gate(&path);
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| {
                match survivor {
                    Survivor::Helper => {
                        ide.new_doc(
                            app,
                            &path,
                            crate::designer::textfile::decode(b"surviving helper\n"),
                        );
                        ide.prepare_rust_root(app, &path);
                    }
                    Survivor::Split => ide.split_editor(app, 0, true),
                    Survivor::Reopened => {}
                }
                assert!(ide.close_doc(app, 0, false));
                if matches!(survivor, Survivor::Reopened) {
                    ide.new_doc(
                        app,
                        &path,
                        crate::designer::textfile::decode(b"reopened buffer\n"),
                    );
                }
                assert_eq!(ide.docs.len(), 1);
            })
            .unwrap();
        let before_completion = f.app[f.ide].last_message.clone();
        f.release
            .send(Some(f.path.with_extension("stale-root")))
            .unwrap();
        f.pump_until(|ide| {
            ide.lsp
                .root_preparation
                .as_ref()
                .is_some_and(|job| !Arc::ptr_eq(job, &old))
        });
        fresh.entered.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            f.app[f.ide].lsp.shown,
            "rust-analyzer: preparing project..."
        );
        assert_eq!(f.app[f.ide].last_message, before_completion);
        let successor = f.app[f.ide].lsp.root_preparation.as_ref().unwrap();
        assert_eq!(successor.editor, f.app[f.ide].docs[0].editor.id());
        assert_ne!(successor.editor, old.editor);
        fresh
            .release
            .send(Some(path.with_extension("fresh-root")))
            .unwrap();
        f.pump_until(|ide| ide.lsp.root_preparation.is_none());
        assert_eq!(f.app[f.ide].lsp.shown, "test analyzer: not found");
    }
}

#[derive(Clone, Copy)]
enum Block {
    Manual,
    Paused,
    NoSurvivor,
    OtherProject,
    NonRust,
    Shutdown,
}

#[test]
fn handoff_rejects_ineligible_survivors_or_stopped_sessions() {
    for (name, block) in [
        ("handoff-manual", Block::Manual),
        ("handoff-paused", Block::Paused),
        ("handoff-empty", Block::NoSurvivor),
        ("handoff-other", Block::OtherProject),
        ("handoff-text", Block::NonRust),
        ("handoff-stop", Block::Shutdown),
    ] {
        let mut f = Fixture::new(name);
        fixture::register_server();
        f.app[f.ide].lsp.lang = "startup-test-server";
        f.start();
        f.entered.recv_timeout(Duration::from_secs(5)).unwrap();
        let old = f.app[f.ide].lsp.root_preparation.clone().unwrap();
        let path = match block {
            Block::OtherProject => f
                .path
                .parent()
                .unwrap()
                .with_file_name("unrelated-project")
                .join("other.rs"),
            Block::NonRust => f.path.with_extension("txt"),
            Block::Manual | Block::Paused | Block::NoSurvivor | Block::Shutdown => {
                f.path.with_file_name("survivor.rs")
            }
        };
        let fresh = fixture::gate(&path);
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| {
                if !matches!(block, Block::NoSurvivor) {
                    ide.new_doc(app, &path, crate::designer::textfile::decode(b"survivor\n"));
                }
                assert!(ide.close_doc(app, 0, false));
                match block {
                    Block::Manual => ide.settings.analyzer_start = "manual".into(),
                    Block::Paused => ide.analyzer_paused = true,
                    Block::Shutdown => drop(ide.lsp.shutdown()),
                    Block::NoSurvivor | Block::OtherProject | Block::NonRust => {}
                }
            })
            .unwrap();
        f.release
            .send(Some(f.path.with_extension("stale-root")))
            .unwrap();
        f.pump_until(|_| Arc::strong_count(&old) == 1);
        assert!(f.app[f.ide].lsp.root_preparation.is_none());
        assert!(matches!(
            fresh.entered.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert_ne!(f.app[f.ide].lsp.shown, "test analyzer: not found");
    }
}
