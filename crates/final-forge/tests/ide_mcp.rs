//! The IDE as an MCP server: every command is listed and reachable, every
//! tool has a valid schema and annotations, the real HTTP endpoint serves
//! tools, resources and prompts, the user's switches (read-only mode, the
//! token, confirmations) hold, and a whole scenario runs through MCP alone:
//! a new project from a template, a Button, its handler, a dialog an agent
//! has to answer, a screenshot.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::assistant::Confirm;
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::tools::{self, ToolReply};
use final_forge::designer::mcp;
use serde_json::{Value, json};

/// The settings folder of these tests (the token and the audit log land there).
fn settings_dir() -> PathBuf {
    final_forge::designer::shared::default_settings_file()
        .expect("a settings folder")
        .parent()
        .unwrap()
        .to_path_buf()
}

fn new_ide() -> (App, Handle<Ide>) {
    new_ide_with(Vec::new())
}

/// An IDE whose modal dialogs stay open for a while (the text widgetset quits
/// when its script ends: this one waits 20 ms, 2500 times).
fn new_ide_waiting() -> (App, Handle<Ide>) {
    new_ide_with(vec!["wait 20".to_string(); 2500])
}

fn new_ide_with(script: Vec<String>) -> (App, Handle<Ide>) {
    static HOME: std::sync::Once = std::sync::Once::new();
    HOME.call_once(|| {
        let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("mcp_home_{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        // SAFETY: before any test thread reads it; every test here calls new_ide first.
        unsafe { std::env::set_var("HOME", &home) };
        // Windows keeps the settings under %APPDATA%: point it at the same private folder.
        #[cfg(windows)]
        unsafe {
            std::env::set_var("APPDATA", &home)
        };
    });
    features::set_extra_features(None);
    let mut app = App::new(Box::new(TextWidgetset::scripted(script).silent()));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_mcp_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs tool `name` on the IDE directly (no server), as the assistant does.
fn call(app: &mut App, ide: Handle<Ide>, name: &str, args: Value) -> Result<String, String> {
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    let reply: ToolReply = Box::new(move |_, r| *o.lock().unwrap() = Some(r));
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

/// A tiny MCP client over the real endpoint.
struct Client {
    port: u16,
    token: Option<String>,
    id: u64,
}

impl Client {
    fn rpc(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        let body = json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params })
            .to_string();
        let a = mcp::post_with(self.port, &body, self.token.as_deref())
            .map_err(|e| e.to_string())?
            .ok_or("no answer")?;
        let v: Value = serde_json::from_str(&a).map_err(|e| e.to_string())?;
        match v.get("error") {
            Some(e) => Err(e["message"].as_str().unwrap_or("error").to_string()),
            None => Ok(v["result"].clone()),
        }
    }

    /// The result of a tool call: (text, is_error, whole result).
    fn tool(&mut self, name: &str, args: Value) -> (String, bool, Value) {
        let r = self
            .rpc("tools/call", json!({ "name": name, "arguments": args }))
            .unwrap();
        (
            r["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            r["isError"] == true,
            r,
        )
    }
}

/// Starts the IDE's MCP server on a free port; the client for it.
fn serve(app: &mut App, ide: Handle<Ide>) -> Client {
    let port = {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.assistant.config.mcp_port = port;
        i.start_mcp_server_for_tests(app);
    });
    // The server asks for its token by default (MCP-02): the file the IDE made.
    let token = i_token(app, ide);
    Client { port, token, id: 0 }
}

/// The token the IDE's MCP server wants (`None`: none required).
fn i_token(app: &App, ide: Handle<Ide>) -> Option<String> {
    app[ide].assistant.config.mcp.require_token.then(|| {
        std::fs::read_to_string(settings_dir().join("mcp-token.txt"))
            .expect("the token file")
            .trim()
            .to_string()
    })
}

/// Runs `f` (a client, on its own thread) while the IDE keeps pumping.
/// Polls `get_dialog` until a dialog is open (the app thread opens it while the client runs).
fn wait_for_dialog(c: &mut Client) {
    let end = Instant::now() + Duration::from_secs(30);
    while !c.tool("get_dialog", json!({})).0.contains("\"open\":true") {
        assert!(Instant::now() < end, "no dialog opened within 30 s");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn with_client<R: Send + 'static>(
    app: &mut App,
    c: &Client,
    f: impl FnOnce(Client) -> R + Send + 'static,
) -> R {
    let client = Client {
        port: c.port,
        token: c.token.clone(),
        id: c.id,
    };
    let h = std::thread::spawn(move || f(client));
    let t0 = Instant::now();
    while !h.is_finished() {
        assert!(
            t0.elapsed() < Duration::from_secs(90),
            "the client did not finish"
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(3));
    }
    h.join().unwrap()
}

#[test]
fn every_command_is_listed_and_reachable_through_run_command() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let listed: Value =
        serde_json::from_str(&call(&mut app, ide, "list_commands", json!({})).unwrap()).unwrap();
    let ids: Vec<String> = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    let registered = app[ide].command_ids();
    assert!(registered.len() > 300, "{} commands", registered.len());
    // The stay-complete guard: a command added without being listable fails here.
    for id in &registered {
        assert!(ids.contains(id), "list_commands misses {id}");
    }
    assert_eq!(
        ids.len(),
        registered.len(),
        "list_commands lists commands twice or invents some"
    );
    let mut seen = std::collections::HashSet::new();
    for id in &ids {
        assert!(seen.insert(id.clone()), "command id {id} is not unique");
    }
    for c in listed["commands"].as_array().unwrap() {
        assert!(c["name"].as_str().is_some_and(|n| !n.is_empty()), "{c}");
    }
    // Each one resolves by its id; a disabled one says why (never "no command").
    for id in &ids {
        match call(
            &mut app,
            ide,
            "run_command",
            json!({ "id": id, "dry_run": true }),
        ) {
            Ok(a) => assert!(a.contains("\"dry_run\":true"), "{id}: {a}"),
            Err(e) => assert!(e.contains("disabled"), "{id} is not reachable: {e}"),
        }
    }
    // A name and a unique part of one work too; nonsense says how to look.
    assert!(
        call(
            &mut app,
            ide,
            "run_command",
            json!({ "name": "File: Save All", "dry_run": true })
        )
        .is_ok()
    );
    let e = call(
        &mut app,
        ide,
        "run_command",
        json!({ "id": "No.Such.Command" }),
    )
    .unwrap_err();
    assert!(e.contains("list_commands"), "{e}");
    assert!(
        call(&mut app, ide, "run_command", json!({ "dry_run": true }))
            .unwrap_err()
            .contains("id")
    );
    let filtered: Value = serde_json::from_str(
        &call(&mut app, ide, "list_commands", json!({ "filter": "debug" })).unwrap(),
    )
    .unwrap();
    assert!(
        filtered["count"].as_u64().unwrap() > 5
            && (filtered["count"].as_u64().unwrap() as usize) < ids.len()
    );
}

#[test]
fn every_tool_has_a_valid_schema_annotations_and_a_unique_title() {
    final_forge::register_languages();
    let (app, ide) = new_ide();
    let list = app[ide].mcp_tool_list();
    assert!(list.len() > 40, "{} tools", list.len());
    let (mut names, mut titles) = (
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
    );
    for t in &list {
        let name = t["name"].as_str().expect("a name");
        assert!(names.insert(name.to_string()), "{name} twice");
        assert!(
            name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{name}"
        );
        let title = t["title"]
            .as_str()
            .unwrap_or_else(|| panic!("{name} has no title"));
        assert!(
            titles.insert(title.to_string()),
            "title {title} is not unique ({name})"
        );
        assert!(
            t["description"].as_str().is_some_and(|d| d.len() > 15),
            "{name} needs a description"
        );
        let schema = &t["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        let props = schema["properties"]
            .as_object()
            .unwrap_or_else(|| panic!("{name} has no properties object"));
        for (p, def) in props {
            assert!(
                ["string", "integer", "boolean", "number", "array", "object"]
                    .contains(&def["type"].as_str().unwrap_or_default()),
                "{name}.{p}: {def}"
            );
            assert!(
                def["description"].as_str().is_some_and(|d| !d.is_empty()),
                "{name}.{p} needs a description"
            );
        }
        for r in schema["required"].as_array().expect("required is a list") {
            assert!(
                props.contains_key(r.as_str().unwrap()),
                "{name}: required {r} is not a property"
            );
        }
        let a = &t["annotations"];
        for hint in [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ] {
            assert!(a[hint].is_boolean(), "{name} lacks {hint}");
        }
        assert!(a["title"].is_string(), "{name}");
        if a["readOnlyHint"] == true {
            assert_eq!(
                a["destructiveHint"], false,
                "{name} is read-only and destructive"
            );
        }
        if t.get("outputSchema").is_some() {
            assert_eq!(t["outputSchema"]["type"], "object", "{name}");
        }
        // The argument checker knows it too.
        assert!(tools::tool_names().contains(&name), "{name}");
    }
    for must in [
        "list_commands",
        "run_command",
        "get_ui_tree",
        "screenshot",
        "ui_click",
        "ui_type",
        "ui_key",
        "get_dialog",
        "answer_dialog",
        "list_templates",
        "get_selection",
    ] {
        assert!(names.contains(must), "{must} is missing");
    }
    let by = |n: &str| list.iter().find(|t| t["name"] == n).unwrap();
    assert_eq!(by("read_file")["annotations"]["readOnlyHint"], true);
    assert_eq!(by("delete_path")["annotations"]["destructiveHint"], true);
    assert_eq!(by("run_command")["annotations"]["destructiveHint"], true);
    assert_eq!(by("terminal_run")["annotations"]["openWorldHint"], true);
    assert_eq!(by("edit_file")["annotations"]["readOnlyHint"], false);
    assert_eq!(by("edit_file")["annotations"]["destructiveHint"], false);
}

#[test]
fn the_endpoint_serves_tools_resources_prompts_and_the_users_switches() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("endpoint");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("gone.txt"), "x").unwrap();
    let d = dir.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(d)));
    app[ide].assistant.permissions =
        final_forge::ai::permissions::Permissions::load(dir.join("perm.txt"));
    let c = serve(&mut app, ide);

    // Initialize, list, a read-only tool, resources, prompts.
    let out = with_client(&mut app, &c, |mut c| {
        let init = c
            .rpc(
                "initialize",
                json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "test-client" } }),
            )
            .unwrap();
        let list = c.rpc("tools/list", json!({})).unwrap();
        let (state, err, whole) = c.tool("get_ide_state", json!({}));
        let (cmds, _, cmds_whole) = c.tool("list_commands", json!({ "filter": "save" }));
        let state_res = c
            .rpc("resources/read", json!({ "uri": "ide://state" }))
            .unwrap();
        let files_res = c
            .rpc(
                "resources/read",
                json!({ "uri": "ide://document/src/main.rs" }),
            )
            .unwrap();
        let bad_res = c
            .rpc("resources/read", json!({ "uri": "ide://nope" }))
            .unwrap_err();
        let prompts = c.rpc("prompts/list", json!({})).unwrap();
        let unknown = c.tool("no_such_tool", json!({}));
        let missing = c.tool("read_file", json!({}));
        (
            init, list, state, err, whole, cmds, cmds_whole, state_res, files_res, bad_res,
            prompts, unknown, missing,
        )
    });
    let (
        init,
        list,
        state,
        err,
        whole,
        cmds,
        cmds_whole,
        state_res,
        files_res,
        bad_res,
        prompts,
        unknown,
        missing,
    ) = out;
    assert!(
        init["capabilities"]["resources"].is_object()
            && init["capabilities"]["prompts"].is_object()
    );
    assert!(
        init["instructions"]
            .as_str()
            .unwrap()
            .contains("list_commands")
    );
    assert!(list["tools"].as_array().unwrap().len() > 40);
    assert!(!err && state.contains("Project:"), "{state}");
    assert!(whole["content"][0]["type"] == "text");
    assert!(
        cmds.contains("File: Save")
            && cmds_whole["structuredContent"]["count"].as_u64().unwrap() >= 2,
        "{cmds}"
    );
    let st: Value =
        serde_json::from_str(state_res["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(st["project"], dir.display().to_string());
    assert!(st["panes"].as_array().unwrap().len() > 3);
    assert!(
        files_res["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("fn main")
    );
    assert!(bad_res.contains("resources"), "{bad_res}");
    assert!(
        prompts["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "debug_failing_test")
    );
    assert!(
        unknown.1 && unknown.0.contains("get_ide_state"),
        "{:?}",
        unknown
    );
    assert!(missing.1 && missing.0.contains("path"), "{:?}", missing);

    // Read-only mode: reads run, changes are refused with the reason.
    app[ide].assistant.config.mcp.read_only = true;
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_assistant_config(app));
    let (ro_read, ro_write) = with_client(&mut app, &c, |mut c| {
        (
            c.tool("read_file", json!({ "path": "src/main.rs" })),
            c.tool("write_file", json!({ "path": "x.txt", "content": "y" })),
        )
    });
    assert!(!ro_read.1);
    assert!(
        ro_write.1 && ro_write.0.contains("read-only"),
        "{ro_write:?}"
    );
    assert!(!dir.join("x.txt").exists());
    app[ide].assistant.config.mcp.read_only = false;

    // The deny list and the allow list.
    app[ide].assistant.config.mcp.deny = "write_file, edit_file".into();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_assistant_config(app));
    let denied = with_client(&mut app, &c, |mut c| {
        c.tool("write_file", json!({ "path": "x.txt", "content": "y" }))
    });
    assert!(denied.1 && denied.0.contains("deny list"), "{denied:?}");
    app[ide].assistant.config.mcp.deny.clear();
    app[ide].assistant.config.mcp.allow = "read_file".into();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_assistant_config(app));
    let (allowed, other) = with_client(&mut app, &c, |mut c| {
        (
            c.tool("read_file", json!({ "path": "src/main.rs" })),
            c.tool("list_files", json!({})),
        )
    });
    assert!(
        !allowed.1 && other.1 && other.0.contains("allow list"),
        "{other:?}"
    );
    app[ide].assistant.config.mcp.allow.clear();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_assistant_config(app));

    // A destructive tool asks the user: denied, nothing happens.
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    let asked = with_client(&mut app, &c, |mut c| {
        c.tool("delete_path", json!({ "path": "gone.txt" }))
    });
    assert!(
        asked.1 && asked.0.contains("did not allow") && dir.join("gone.txt").exists(),
        "{asked:?}"
    );
    // Allowed once: it runs.
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    let done = with_client(&mut app, &c, |mut c| {
        c.tool("delete_path", json!({ "path": "gone.txt" }))
    });
    assert!(!done.1 && !dir.join("gone.txt").exists(), "{done:?}");

    // run_command of a command that only shows things needs no question;
    // one that changes things asks.
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    let (shown, asked_cmd) = with_client(&mut app, &c, |mut c| {
        (
            c.tool(
                "run_command",
                json!({ "name": "View: Focus: Editor", "dry_run": true }),
            ),
            c.tool("run_command", json!({ "name": "File: Save All" })),
        )
    });
    assert!(!shown.1, "{shown:?}");
    assert!(
        asked_cmd.1 && asked_cmd.0.contains("did not allow"),
        "{asked_cmd:?}"
    );
    app[ide].assistant.confirm_answer = None;

    // Paused: everything is refused with the way back.
    app[ide]
        .assistant
        .gate
        .paused
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let paused = with_client(&mut app, &c, |mut c| c.tool("get_ide_state", json!({})));
    assert!(paused.1 && paused.0.contains("paused"), "{paused:?}");
    app[ide]
        .assistant
        .gate
        .paused
        .store(false, std::sync::atomic::Ordering::Relaxed);

    // The token: required once on, and the file it lives in is private.
    app[ide].assistant.config.mcp.require_token = true;
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_assistant_config(app));
    let token = std::fs::read_to_string(settings_dir().join("mcp-token.txt"))
        .expect("the token file")
        .trim()
        .to_string();
    assert_eq!(token.len(), 64, "{token}");
    let (no_token, wrong, right) = with_client(&mut app, &c, {
        let token = token.clone();
        move |c| {
            let mut a = Client {
                port: c.port,
                token: None,
                id: 0,
            };
            let mut b = Client {
                port: c.port,
                token: Some("0".repeat(64)),
                id: 0,
            };
            let mut r = Client {
                port: c.port,
                token: Some(token),
                id: 0,
            };
            (
                a.rpc("tools/list", json!({})),
                b.rpc("tools/list", json!({})),
                r.rpc("tools/list", json!({})),
            )
        }
    });
    assert!(no_token.unwrap_err().contains("401") && wrong.is_err() && right.is_ok());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(settings_dir().join("mcp-token.txt"))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0,
            "only the user reads the token"
        );
    }
    app[ide].assistant.config.mcp.require_token = false;
    app.with_taken_as::<Ide, _>(ide, |app, i| i.save_assistant_config(app));

    // The audit file shows the calls and refusals.
    let log = std::fs::read_to_string(settings_dir().join("mcp-audit.log")).expect("the audit log");
    assert!(
        log.contains("call get_ide_state")
            && log.contains("REFUSED write_file")
            && log.contains("test-client")
            && log.contains("REFUSED get_ide_state"),
        "{log}"
    );
}

#[test]
fn the_ui_tools_see_click_type_and_answer_dialogs() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide_waiting();
    app[ide].assistant.config.mcp.auto_ui = true;
    app[ide].assistant.config.mcp.mode = final_forge::ai::permissions::ApprovalMode::Yolo;
    // Tools > Options changes the agent's own limits: it asks even in YOLO.
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    let c = serve(&mut app, ide);
    let (tree, shot, state) = with_client(&mut app, &c, |mut c| {
        (
            c.tool("get_ui_tree", json!({ "depth": 6 })),
            c.tool("screenshot", json!({})),
            c.tool("get_dialog", json!({})),
        )
    });
    assert!(!tree.1, "{}", tree.0);
    let t = &tree.2["structuredContent"];
    assert!(
        t["total_nodes"].as_u64().unwrap() > 20,
        "{}",
        tree.0.chars().take(400).collect::<String>()
    );
    assert!(t["tree"]["id"].as_str().unwrap().starts_with('n'));
    assert_eq!(shot.2["content"][0]["type"], "image");
    let png = shot.2["content"][0]["data"].as_str().unwrap();
    assert!(
        png.starts_with("iVBOR"),
        "a PNG: {}",
        &png[..20.min(png.len())]
    );
    assert_eq!(shot.2["content"][0]["mimeType"], "image/png");
    assert!(state.0.contains("\"open\":false"), "{}", state.0);

    // A command that opens a modal dialog (Tools > Options): the call says
    // what waits, the agent reads the dialog and answers it.
    let c3 = Client {
        port: c.port,
        token: c.token.clone(),
        id: 200,
    };
    let h = std::thread::spawn(move || {
        let mut c = c3;
        let waiting = c.tool("run_command", json!({ "id": "Options" }));
        let dialog = c.tool("get_dialog", json!({}));
        let tree = c.tool(
            "get_ui_tree",
            json!({ "root": "dialog", "interactive_only": true, "depth": 8 }),
        );
        let answered = c.tool("answer_dialog", json!({ "button": "Cancel" }));
        (waiting, dialog, tree, answered)
    });
    let t0 = Instant::now();
    while !h.is_finished() {
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "the Options scenario hung"
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(3));
    }
    let (waiting, dialog, tree, answered) = h.join().unwrap();
    assert!(
        waiting.1 && waiting.0.contains("IDE is waiting on dialog \"Options\""),
        "{waiting:?}"
    );
    assert!(waiting.0.contains("Cancel"), "{}", waiting.0);
    let d: Value = serde_json::from_str(&dialog.0).unwrap();
    assert_eq!(d["open"], true);
    assert!(
        d["buttons"].as_array().unwrap().len() >= 2 && !d["fields"].as_array().unwrap().is_empty(),
        "{}",
        dialog.0
    );
    assert!(
        tree.2["structuredContent"]["total_nodes"].as_u64().unwrap() > 10,
        "{}",
        tree.0.chars().take(300).collect::<String>()
    );
    assert!(!answered.1, "{answered:?}");
    app.pump(5);
    let closed = with_client(&mut app, &c, |mut c| c.tool("get_dialog", json!({})));
    assert!(
        closed.0.contains("\"open\":false"),
        "Options closed: {}",
        closed.0
    );

    // Code of the IDE holds a modal dialog open (as a command that asks a
    // question does): calls say what waits, and the agent answers it.
    let result = Arc::new(Mutex::new(None));
    let r = result.clone();
    let c2 = Client {
        port: c.port,
        token: c.token.clone(),
        id: 100,
    };
    let h = std::thread::spawn(move || {
        let mut c = c2;
        wait_for_dialog(&mut c);
        let busy = c.tool("get_ide_state", json!({}));
        let dialog = c.tool("get_dialog", json!({}));
        let tree = c.tool(
            "get_ui_tree",
            json!({ "root": "dialog", "interactive_only": true }),
        );
        let shot = c.tool("screenshot", json!({ "root": "dialog" }));
        let answered = c.tool("answer_dialog", json!({ "button": "No" }));
        (busy, dialog, tree, shot, answered)
    });
    app.sender().queue(move |app| {
        app.with_taken_as::<Ide, _>(ide, |app, _| {
            let f = ccl::dialogs::create_message_dialog(
                app,
                "Delete table?",
                "Really delete the table?",
                MsgDlgType::Confirmation,
                &[
                    ("&Yes".to_string(), ModalResult::Yes),
                    ("&No".to_string(), ModalResult::No),
                ],
                None,
            );
            let answer = app.show_modal(f);
            app.destroy(f);
            *r.lock().unwrap() = Some(answer);
        });
    });
    let t0 = Instant::now();
    while !h.is_finished() {
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "the dialog scenario hung"
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(3));
    }
    let (busy, dialog, tree, shot, answered) = h.join().unwrap();
    assert!(
        busy.1 && busy.0.contains("waiting on dialog \"Delete table?\""),
        "{busy:?}"
    );
    let d: Value = serde_json::from_str(&dialog.0).unwrap();
    assert_eq!(d["open"], true, "{}", dialog.0);
    assert!(
        d["message"].as_str().unwrap().contains("Really delete"),
        "{}",
        dialog.0
    );
    let names: Vec<String> = d["buttons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_lowercase())
        .collect();
    assert!(
        names.contains(&"yes".to_string()) && names.contains(&"no".to_string()),
        "{names:?}"
    );
    assert!(tree.0.contains("\"No\""), "{}", tree.0);
    assert_eq!(shot.2["content"][0]["type"], "image");
    assert!(!answered.1, "{answered:?}");
    app.pump(3);
    assert_eq!(
        *result.lock().unwrap(),
        Some(ModalResult::No),
        "the dialog closed with the agent's answer"
    );
    let after = with_client(&mut app, &c, |mut c| c.tool("get_dialog", json!({})));
    assert!(after.0.contains("\"open\":false"), "{}", after.0);
}

#[test]
fn password_fields_are_not_read_by_agents() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide_waiting();
    app[ide].assistant.config.mcp.auto_ui = true;
    let c = serve(&mut app, ide);
    // MCP-03: a dialog with a masked field holding a secret.
    app.sender().queue(|app| {
        let mut v = vec!["s3cret".to_string()];
        ccl::dialogs::input_query_multi(app, "Log in", &["\u{1}Password:"], &mut v);
    });
    let (dialog, tree, closed) = with_client(&mut app, &c, |mut c| {
        wait_for_dialog(&mut c);
        let dialog = c.tool("get_dialog", json!({}));
        let tree = c.tool("get_ui_tree", json!({ "root": "dialog" }));
        let closed = c.tool("answer_dialog", json!({ "button": "Cancel" }));
        (dialog, tree, closed)
    });
    assert!(!dialog.1 && !tree.1, "{dialog:?} {tree:?}");
    for (what, out) in [("get_dialog", &dialog.0), ("get_ui_tree", &tree.0)] {
        assert!(
            !out.contains("s3cret"),
            "{what} gave the password away: {out}"
        );
        assert!(out.contains("\"protected\":true"), "{what}: {out}");
    }
    assert!(!closed.1, "{closed:?}");
}

#[test]
fn a_dialog_the_user_opened_is_not_answered_without_asking() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide_waiting();
    let c = serve(&mut app, ide);
    let gate = app[ide].assistant.gate.clone();
    // MCP-05: the user's own dialog, an agent in the default configuration.
    *gate.ui_test_answer.lock().unwrap() = Some(false);
    app.sender().queue(move |app| {
        let f = ccl::dialogs::create_message_dialog(
            app,
            "Discard changes?",
            "Discard all changes?",
            MsgDlgType::Confirmation,
            &[
                ("&Yes".to_string(), ModalResult::Yes),
                ("&No".to_string(), ModalResult::No),
            ],
            None,
        );
        let _ = app.show_modal(f);
        app.destroy(f);
    });
    let g2 = gate.clone();
    let (denied, still_open, allowed) = with_client(&mut app, &c, move |mut c| {
        wait_for_dialog(&mut c);
        let denied = c.tool("answer_dialog", json!({ "button": "Yes" }));
        let still_open = c.tool("get_dialog", json!({}));
        // Allowed by the user's answer: it goes through (and closes the dialog).
        *g2.ui_test_answer.lock().unwrap() = Some(true);
        let allowed = c.tool("answer_dialog", json!({ "button": "No" }));
        (denied, still_open, allowed)
    });
    assert!(denied.1 && denied.0.contains("did not allow"), "{denied:?}");
    assert!(still_open.0.contains("\"open\":true"), "{}", still_open.0);
    assert!(!allowed.1, "{allowed:?}");
}

#[test]
fn a_whole_scenario_runs_through_mcp_alone() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    app[ide].assistant.config.mcp.auto_ui = true;
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    let c = serve(&mut app, ide);
    let dir = folder("scenario").join("calc");
    let d = dir.display().to_string();
    let out = with_client(&mut app, &c, move |mut c| {
        let templates = c.tool("list_templates", json!({ "filter": "application" }));
        let created = c.tool(
            "new_project",
            json!({ "template": "application", "folder": d }),
        );
        let form1 = c.tool("get_form", json!({}));
        let added = c.tool(
            "designer_command",
            json!({ "command": "new Button 40 120" }),
        );
        let caption = c.tool("designer_command", json!({ "command": "set Caption Sum" }));
        let handler = c.tool("designer_command", json!({ "command": "handler OnClick" }));
        let form2 = c.tool("get_form", json!({}));
        let diag = c.tool("get_diagnostics", json!({}));
        let command = c.tool("run_command", json!({ "name": "View: Focus: Editor" }));
        let shot = c.tool("screenshot", json!({}));
        let sel = c.tool("get_selection", json!({}));
        (
            templates, created, form1, added, caption, handler, form2, diag, command, shot, sel,
        )
    });
    let (templates, created, form1, added, caption, handler, form2, diag, command, shot, sel) = out;
    assert!(
        templates.0.contains("\"key\":\"application\""),
        "{}",
        templates.0
    );
    assert!(!created.1, "{}", created.0);
    assert!(dir.join("Cargo.toml").exists());
    assert!(form1.0.contains("object"), "{}", form1.0);
    assert!(
        !added.1 && !caption.1 && !handler.1,
        "{} / {} / {}",
        added.0,
        caption.0,
        handler.0
    );
    // A Rust project's forms name components as values (`button1`, see Designer::unique_name).
    assert!(
        form2.0.contains("object button1: Button")
            && form2.0.contains("Sum")
            && form2.0.contains("OnClick"),
        "{}",
        form2.0
    );
    assert!(!diag.1);
    assert!(!command.1, "{}", command.0);
    assert_eq!(shot.2["content"][0]["type"], "image");
    assert!(sel.1 || sel.0.contains("caret"), "{}", sel.0);
}

/// Writes every command (`RS_DUMP_COMMANDS=<file>`) and every tool, for docs/mcp-coverage.md.
#[test]
#[ignore = "tool: writes the lists docs/mcp-coverage.md is made from (RS_DUMP_COMMANDS=<file>)"]
fn dump_commands_and_tools() {
    final_forge::register_languages();
    let file = std::env::var_os("RS_DUMP_COMMANDS").expect("set RS_DUMP_COMMANDS=<file>");
    let (mut app, ide) = new_ide();
    let listed: Value =
        serde_json::from_str(&call(&mut app, ide, "list_commands", json!({})).unwrap()).unwrap();
    let mut out = String::new();
    for c in listed["commands"].as_array().unwrap() {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            c["id"].as_str().unwrap(),
            c["name"].as_str().unwrap(),
            c["key"].as_str().unwrap(),
            c["checked"],
            c["in_menu"]
        ));
    }
    out.push_str("--tools--\n");
    for t in app[ide].mcp_tool_list() {
        let a = &t["annotations"];
        out.push_str(&format!(
            "{}\t{}\tro={} destructive={} open={}\n",
            t["name"].as_str().unwrap(),
            t["title"].as_str().unwrap(),
            a["readOnlyHint"],
            a["destructiveHint"],
            a["openWorldHint"]
        ));
    }
    std::fs::write(file, out).unwrap();
}
