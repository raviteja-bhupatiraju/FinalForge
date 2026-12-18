//! Search across the roots of a workspace: the command bar's file list and `%text`, Find in Files
//! (docs/multi-root-design.md, step 7).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, features};

fn crate_dir(parent: &Path, name: &str, marker: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        format!("fn main() {{}}\n// {marker}\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/{name}_only.rs".replace("{name}", name)),
        "pub fn f() {}\n",
    )
    .unwrap();
    dir
}

fn wait_rows(
    app: &mut App,
    ide: Handle<Ide>,
    what: &str,
    ok: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        app.pump(1);
        let rows: Vec<String> = app[ide]
            .command_bar_rows()
            .into_iter()
            .map(|r| format!("{} | {}", r.label, r.detail))
            .collect();
        if ok(&rows) {
            return rows;
        }
        assert!(
            Instant::now() < end,
            "timed out waiting for {what}: {rows:?} {}",
            app[ide].command_bar_status(app)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_command_bar_finds_files_and_text_in_every_root() {
    final_forge::register_languages();
    features::set_extra_features(None);
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootssearch_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let (a, c) = (
        crate_dir(&b, "alpha", "needle_in_alpha"),
        crate_dir(&b, "beta", "needle_in_beta"),
    );
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap()
    );
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    assert!(app.key_down(VirtualKey::from_char('P'), ctrl));
    app.type_text("only");
    // Files of both roots, shown with their root's name.
    let rows = wait_rows(&mut app, ide, "both roots' files", |r| {
        r.iter().any(|l| l.starts_with("alpha_only.rs"))
            && r.iter().any(|l| l.starts_with("beta_only.rs"))
    });
    assert!(rows.iter().any(|l| l.contains("beta/src")), "{rows:?}");
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());

    // `%text` looks in every root.
    app.key_down(VirtualKey::from_char('P'), ctrl);
    app.type_text("%needle_in");
    let rows = wait_rows(&mut app, ide, "text hits of both roots", |r| {
        r.iter().any(|l| l.contains("alpha/")) && r.iter().any(|l| l.contains("beta/"))
    });
    assert_eq!(rows.len(), 2, "{rows:?}");
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn find_in_files_searches_every_root_and_names_the_root() {
    final_forge::register_languages();
    use final_forge::designer::workspace::FindOptions;
    features::set_extra_features(None);
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootsfif_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let (a, c) = (
        crate_dir(&b, "alpha", "needle_in_alpha"),
        crate_dir(&b, "beta", "needle_in_beta"),
    );
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    let run = |app: &mut App| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.search_view_search(app, "needle_in", FindOptions::default(), "", "", "")
        });
        for _ in 0..400 {
            app.pump(1);
            let rows = app[ide].search_view_rows(app);
            if app[ide].search_view_done()
                && rows
                    .first()
                    .is_some_and(|h| !h.contains("searching") && !h.starts_with("0 results"))
            {
                app.pump(2);
                return app[ide].search_view_rows(app);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the search never finished");
    };
    // One root: as ever (paths relative to the project).
    let one = run(&mut app);
    assert!(one[0].contains("1 result in 1 file"), "{one:?}");
    assert!(
        one.iter()
            .any(|r| r.contains("src/main.rs") || r.contains("src\\main.rs"))
            && !one.iter().any(|r| r.contains("beta")),
        "{one:?}"
    );
    // Two roots: both, each file under its root's name.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap()
    );
    let two = run(&mut app);
    assert!(two[0].contains("2 results in 2 files"), "{two:?}");
    assert!(
        two.iter().any(|r| r.contains("alpha/src/main.rs"))
            && two.iter().any(|r| r.contains("beta/src/main.rs")),
        "{two:?}"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}

fn call(
    app: &mut App,
    ide: Handle<Ide>,
    name: &str,
    args: serde_json::Value,
) -> Result<String, String> {
    use std::sync::{Arc, Mutex};
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    let reply: final_forge::designer::ide::tools::ToolReply =
        Box::new(move |_, r| *o.lock().unwrap() = Some(r));
    let name = name.to_string();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool_guarded(
            app,
            final_forge::designer::ide::features::assistant::Caller::Mcp,
            &name,
            &args,
            reply,
        )
    });
    let t0 = Instant::now();
    while out.lock().unwrap().is_none() && t0.elapsed() < Duration::from_secs(20) {
        app.pump(1);
    }
    out.lock().unwrap().take().expect("the tool answered")
}

#[test]
fn mcp_tools_take_a_root_and_list_the_roots() {
    final_forge::register_languages();
    use serde_json::json;
    features::set_extra_features(None);
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootsmcp_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let (a, c) = (
        crate_dir(&b, "alpha", "needle_in_alpha"),
        crate_dir(&b, "beta", "needle_in_beta"),
    );
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    let one = call(&mut app, ide, "list_workspace_roots", json!({})).unwrap();
    assert!(
        one.contains("alpha (active)") && one.lines().count() == 1,
        "{one}"
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap()
    );
    let two = call(&mut app, ide, "list_workspace_roots", json!({})).unwrap();
    assert!(
        two.lines().count() == 2 && two.contains("beta |") && two.contains("Rust"),
        "{two}"
    );
    // Default: the active root.
    let files = call(&mut app, ide, "list_files", json!({})).unwrap();
    assert!(
        files.contains("src/main.rs") && !files.contains("beta"),
        "{files}"
    );
    // `root`: another one, by name or by path; * lists them all.
    let beta = call(&mut app, ide, "list_files", json!({ "root": "beta" })).unwrap();
    assert!(
        beta.contains("src/beta_only.rs") && !beta.contains("alpha_only"),
        "{beta}"
    );
    let by_path = call(
        &mut app,
        ide,
        "read_file",
        json!({ "root": c.display().to_string(), "path": "src/main.rs" }),
    )
    .unwrap();
    assert!(by_path.contains("needle_in_beta"), "{by_path}");
    let all = call(&mut app, ide, "list_files", json!({ "root": "*" })).unwrap();
    assert!(
        all.contains("alpha/src/main.rs") && all.contains("beta/src/main.rs"),
        "{all}"
    );
    let found = call(
        &mut app,
        ide,
        "search",
        json!({ "root": "*", "query": "needle_in" }),
    )
    .unwrap();
    assert!(
        found.contains("alpha/src/main.rs:2") && found.contains("beta/src/main.rs:2"),
        "{found}"
    );
    assert!(
        call(&mut app, ide, "list_files", json!({ "root": "nobody" }))
            .unwrap_err()
            .contains("no root")
    );
    // The root of one call does not stick.
    assert!(
        call(&mut app, ide, "list_files", json!({}))
            .unwrap()
            .contains("alpha_only")
    );
    let state = call(&mut app, ide, "get_ide_state", json!({})).unwrap();
    assert!(state.contains("Workspace roots"), "{state}");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}
