//! The assistant's approval gate for MCP and assistant tool calls: what asks, what is refused,
//! what restricted mode and YOLO do not reach, and the default decision of every tool.

use std::path::Path;
use std::sync::{Arc, Mutex};

use ccl::prelude::*;
use final_forge::ai::permissions::Decision;
use final_forge::designer::assistant;
use final_forge::designer::ide::features::assistant::{Caller, Confirm};
use final_forge::designer::ide::tools;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use serde_json::{Value, json};

use crate::ide_assistant::{folder, new_ide, pump_until, set_project};

// ---- the decisions to ask (MCP-01, 06, 07, 08, 11, 12, 19, 36) ------------------------------------

/// Calls a tool the way the server does; the answer when it came at once.
fn guarded(
    app: &mut App,
    ide: Handle<Ide>,
    caller: Caller,
    name: &str,
    args: Value,
) -> Option<Result<String, String>> {
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    let name = name.to_string();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool_guarded(
            app,
            caller,
            &name,
            &args,
            Box::new(move |_, r| *o.lock().unwrap() = Some(r)),
        )
    });
    out.lock().unwrap().take()
}

fn decide(app: &App, ide: Handle<Ide>, caller: Caller, name: &str, args: Value) -> Decision {
    app[ide].tool_decision(caller, name, &args)
}

/// The palette's name of a command, without its key suffix.
fn palette_name(app: &App, ide: Handle<Ide>, cmd: IdeCommand) -> String {
    app[ide]
        .palette_commands
        .iter()
        .find(|(_, c)| *c == cmd)
        .map(|(n, _)| n.split("  (").next().unwrap().to_string())
        .unwrap_or_else(|| panic!("{cmd:?} is not in the palette"))
}

#[test]
fn run_ide_command_with_key_suffix_still_asks() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    // MCP-01: a key suffix on a name made the call "safe": it ran without a question and
    // `AI.Yolo` unlocked every later command.
    let yolo = palette_name(&app, ide, IdeCommand::Ext(ExtCommand("AI.Yolo")));
    let name = format!("{yolo}  (x)");
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    let r = guarded(
        &mut app,
        ide,
        Caller::Mcp,
        "run_ide_command",
        json!({ "name": name }),
    );
    assert!(
        r.unwrap().unwrap_err().contains("did not allow"),
        "the question was asked and denied"
    );
    assert_eq!(app[ide].assistant.config.mode, assistant::ApprovalMode::Ask);
    assert!(
        !app[ide]
            .assistant
            .gate
            .yolo
            .load(std::sync::atomic::Ordering::Relaxed)
    );
    // The same for the assistant itself.
    let r = guarded(
        &mut app,
        ide,
        Caller::Assistant,
        "run_ide_command",
        json!({ "name": name }),
    );
    assert!(r.unwrap().unwrap_err().contains("did not allow"));
}

#[test]
fn an_unknown_command_is_an_error_not_a_safe_command() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    for (tool, args) in [
        ("run_ide_command", json!({ "name": "No Such  (x)" })),
        ("run_command", json!({ "id": "No.Such.Command" })),
    ] {
        let e = guarded(&mut app, ide, Caller::Mcp, tool, args)
            .unwrap()
            .unwrap_err();
        assert!(e.contains("no command"), "{tool}: {e}");
    }
    // And the decision itself: not a safe command.
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "run_ide_command",
            json!({ "name": "No Such  (x)" })
        ),
        Decision::Ask
    );
}

#[test]
fn mutating_edit_and_search_commands_ask() {
    final_forge::register_languages();
    let (app, ide) = new_ide();
    // MCP-06: whole menus were "safe"; only listed navigation commands are.
    for id in [
        "Delete",
        "Cut",
        "Paste",
        "RenameSymbol",
        "QuickFix",
        "Structural.Show",
        "CloseTab",
    ] {
        if !app[ide].command_ids().contains(&id.to_string()) {
            continue;
        }
        assert_eq!(
            decide(&app, ide, Caller::Mcp, "run_command", json!({ "id": id })),
            Decision::Ask,
            "{id}"
        );
    }
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "run_command",
            json!({ "id": "ToggleMessages" })
        ),
        Decision::Run
    );
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "run_command",
            json!({ "id": "Delete", "dry_run": true })
        ),
        Decision::Run,
        "a dry run changes nothing"
    );
    let ids = app[ide].command_ids();
    for id in final_forge::designer::ide::mcp_tools::SAFE_COMMAND_IDS {
        assert!(
            ids.contains(&id.to_string()),
            "SAFE_COMMAND_IDS names {id}, no such command"
        );
    }
    for id in final_forge::designer::ide::mcp_tools::GUARDED_COMMAND_IDS {
        assert!(
            ids.contains(&id.to_string()),
            "GUARDED_COMMAND_IDS names {id}, no such command"
        );
    }
}

#[test]
fn opening_another_project_asks() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let (a, b) = (folder("open_a"), folder("open_b"));
    set_project(&mut app, ide, &a);
    let f = |p: &Path| json!({ "folder": p.display().to_string() });
    assert_eq!(
        decide(&app, ide, Caller::Mcp, "open_project", f(&b)),
        Decision::Ask
    );
    assert_eq!(
        decide(&app, ide, Caller::Mcp, "open_project", f(&a)),
        Decision::Run,
        "a root of the workspace"
    );
    let r = guarded(
        &mut app,
        ide,
        Caller::Mcp,
        "open_project",
        json!({ "folder": "relative/dir" }),
    );
    assert!(r.unwrap().unwrap_err().contains("absolute"));
}

#[test]
fn a_session_grant_for_the_assistant_does_not_cover_mcp() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("grants");
    set_project(&mut app, ide, &dir);
    let args = json!({ "command": "echo hi" });
    app[ide]
        .assistant
        .session
        .tools
        .insert("terminal_run".into());
    assert_eq!(
        decide(&app, ide, Caller::Assistant, "terminal_run", args.clone()),
        Decision::Run
    );
    assert_eq!(
        decide(&app, ide, Caller::Mcp, "terminal_run", args),
        Decision::Ask
    );
}

#[test]
fn the_panes_yolo_does_not_reach_mcp() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("panes_yolo");
    set_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_assistant_mode(app, assistant::ApprovalMode::Yolo)
    });
    let args = json!({ "command": "echo hi" });
    assert_eq!(
        decide(&app, ide, Caller::Assistant, "terminal_run", args.clone()),
        Decision::Run
    );
    assert_eq!(
        decide(&app, ide, Caller::Mcp, "terminal_run", args.clone()),
        Decision::Ask
    );
    assert!(
        !app[ide]
            .assistant
            .gate
            .yolo
            .load(std::sync::atomic::Ordering::Relaxed)
    );
    // An agent's own mode is its own setting.
    app[ide].assistant.config.mcp.mode = assistant::ApprovalMode::Yolo;
    assert_eq!(
        decide(&app, ide, Caller::Mcp, "terminal_run", args),
        Decision::Run
    );
}

#[test]
fn yolo_cannot_be_switched_on_by_a_session_grant() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    // MCP-19: a grant given for a harmless command must not cover the commands that
    // change the agent's own limits.
    app[ide]
        .assistant
        .gate
        .session
        .lock()
        .unwrap()
        .insert("run_command".into());
    app[ide].assistant.config.mcp.auto_ui = true;
    for id in [
        "AI.Yolo",
        "AI.AutoAcceptEdits",
        "MCP.ToggleReadOnly",
        "Trust.TrustFolder",
        "Options",
    ] {
        assert_eq!(
            decide(&app, ide, Caller::Mcp, "run_command", json!({ "id": id })),
            Decision::Ask,
            "{id}"
        );
    }
    app[ide].assistant.config.mcp.mode = assistant::ApprovalMode::Yolo;
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "run_command",
            json!({ "id": "AI.Yolo" })
        ),
        Decision::Ask,
        "even in YOLO"
    );
    app[ide].assistant.config.mcp.mode = assistant::ApprovalMode::Ask;
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    let r = guarded(
        &mut app,
        ide,
        Caller::Mcp,
        "run_command",
        json!({ "id": "AI.Yolo" }),
    );
    assert!(r.unwrap().unwrap_err().contains("did not allow"));
    assert_eq!(app[ide].assistant.config.mode, assistant::ApprovalMode::Ask);
}

#[test]
fn an_edit_in_another_root_is_reviewed_there() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let (a, b) = (folder("rootsel_a"), folder("rootsel_b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d.join("src")).unwrap();
    }
    std::fs::write(a.join("src/main.rs"), "A\n").unwrap();
    std::fs::write(b.join("src/main.rs"), "B\n").unwrap();
    std::fs::write(b.join("only_b.txt"), "b\n").unwrap();
    set_project(&mut app, ide, &a);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &b))
            .unwrap()
    );
    let bname = b.display().to_string();
    // The file exists only in B: it is still an edit of an existing file (a review), not a free write.
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "write_file",
            json!({ "root": bname, "path": "only_b.txt", "content": "X" })
        ),
        Decision::Review
    );
    // An unknown root is an error before any decision.
    let r = guarded(
        &mut app,
        ide,
        Caller::Mcp,
        "write_file",
        json!({ "root": "nowhere", "path": "x.txt", "content": "X" }),
    );
    assert!(r.unwrap().unwrap_err().contains("no root"));
    // The same relative path in both: the review is of B's file; Accept writes B's.
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    let args = json!({ "root": bname, "path": "src/main.rs", "content": "X\n" });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool_guarded(
            app,
            Caller::Mcp,
            "write_file",
            &args,
            Box::new(move |_, r| *o.lock().unwrap() = Some(r)),
        )
    });
    app.pump(2);
    assert_eq!(app[ide].assistant_reviews().len(), 1);
    assert_eq!(
        app[ide].assistant_reviews()[0].0.canonicalize().unwrap(),
        b.join("src/main.rs").canonicalize().unwrap(),
        "the review is of B's file"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.assistant_review_decide(app, None, true));
    pump_until(&mut app, "the answer", 30, |_| {
        out.lock().unwrap().is_some()
    });
    assert_eq!(
        std::fs::read_to_string(a.join("src/main.rs"))
            .unwrap()
            .replace("\r\n", "\n"),
        "A\n"
    );
    assert_eq!(
        std::fs::read_to_string(b.join("src/main.rs"))
            .unwrap()
            .replace("\r\n", "\n"),
        "X\n"
    );
}

#[test]
fn a_new_git_hook_is_refused() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("git_hook");
    set_project(&mut app, ide, &dir);
    app[ide].assistant.config.mcp.mode = assistant::ApprovalMode::Yolo;
    let r = guarded(
        &mut app,
        ide,
        Caller::Mcp,
        "write_file",
        json!({ "path": ".git/hooks/pre-commit", "content": "#!/bin/sh\n" }),
    );
    assert!(r.unwrap().unwrap_err().contains("repository's own files"));
    assert!(!dir.join(".git").exists());
    // .gitignore is not under .git/.
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "write_file",
            json!({ "path": ".gitignore", "content": "x" })
        ),
        Decision::Run
    );
}

#[test]
fn a_new_build_script_asks() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("build_script");
    set_project(&mut app, ide, &dir);
    for p in [
        "build.rs",
        "tools/deploy.sh",
        ".cargo/config.toml",
        "CLAUDE.md",
    ] {
        assert_eq!(
            decide(
                &app,
                ide,
                Caller::Mcp,
                "write_file",
                json!({ "path": p, "content": "x" })
            ),
            Decision::Ask,
            "{p}"
        );
    }
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "write_file",
            json!({ "path": "src/new.rs", "content": "x" })
        ),
        Decision::Run
    );
    // Even with the category switches on: only YOLO runs it.
    app[ide].assistant.config.mcp.auto_destructive = true;
    assert_eq!(
        decide(
            &app,
            ide,
            Caller::Mcp,
            "write_file",
            json!({ "path": "build.rs", "content": "x" })
        ),
        Decision::Ask
    );
}

#[test]
fn the_instructions_file_asks() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("instr_file");
    set_project(&mut app, ide, &dir);
    for p in [".forge/assistant.md", "AGENTS.md"] {
        assert_eq!(
            decide(
                &app,
                ide,
                Caller::Mcp,
                "write_file",
                json!({ "path": p, "content": "x" })
            ),
            Decision::Ask,
            "{p}"
        );
    }
}

#[test]
fn tools_that_run_project_code_obey_restricted_mode() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("restricted_tools");
    set_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    // MCP-20: refused before any question, and counted by the trust feature.
    let refusals = |app: &App| {
        app[ide]
            .feature::<final_forge::designer::ide::features::trust::TrustFeature>()
            .map_or(0, |t| t.refusals.len())
    };
    let before = refusals(&app);
    for (tool, args) in [
        ("terminal_run", json!({ "command": "echo hi" })),
        ("build_installer", json!({})),
        ("git_commit", json!({ "message": "m" })),
    ] {
        let e = guarded(&mut app, ide, Caller::Mcp, tool, args)
            .unwrap()
            .unwrap_err();
        assert!(e.contains("Restricted Mode"), "{tool}: {e}");
    }
    assert_eq!(refusals(&app), before + 3);
    // Reading files stays possible.
    std::fs::write(dir.join("a.txt"), "text").unwrap();
    let r = guarded(
        &mut app,
        ide,
        Caller::Mcp,
        "read_file",
        json!({ "path": "a.txt" }),
    );
    assert!(r.unwrap().unwrap().contains("text"));
}

#[test]
fn instructions_of_an_untrusted_folder_are_not_sent() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("untrusted_instr");
    std::fs::write(dir.join("AGENTS.md"), "SECRET-HOSTILE-INSTRUCTION").unwrap();
    set_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    assert!(
        !app[ide]
            .system_prompt()
            .contains("SECRET-HOSTILE-INSTRUCTION")
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, true));
    let p = app[ide].system_prompt();
    assert!(p.contains("SECRET-HOSTILE-INSTRUCTION") && p.contains("cannot grant permissions"));
}

#[test]
fn the_default_configuration_asks_for_everything_dangerous() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("table");
    std::fs::write(dir.join("a.txt"), "x").unwrap();
    set_project(&mut app, ide, &dir);
    let other = folder("table_other");
    let edit = palette_name(&app, ide, IdeCommand::Delete);
    // Every tool has an entry: a tool added without one fails here (MCP-36).
    let table: Vec<(&str, Value, Decision)> = vec![
        ("get_ide_state", json!({}), Decision::Run),
        ("list_files", json!({}), Decision::Run),
        ("list_workspace_roots", json!({}), Decision::Run),
        ("read_file", json!({ "path": "a.txt" }), Decision::Run),
        (
            "write_file",
            json!({ "path": "a.txt", "content": "y" }),
            Decision::Review,
        ),
        (
            "edit_file",
            json!({ "path": "a.txt", "old_text": "x", "new_text": "y" }),
            Decision::Review,
        ),
        ("delete_path", json!({ "path": "a.txt" }), Decision::Ask),
        (
            "rename_path",
            json!({ "path": "a.txt", "new_path": "b.txt" }),
            Decision::Ask,
        ),
        ("open_file", json!({ "path": "a.txt" }), Decision::Run),
        ("search", json!({ "query": "x" }), Decision::Run),
        (
            "new_project",
            json!({ "template": "application", "folder": other.display().to_string() }),
            Decision::Ask,
        ),
        (
            "open_project",
            json!({ "folder": other.display().to_string() }),
            Decision::Ask,
        ),
        ("build", json!({}), Decision::Run),
        ("stop", json!({}), Decision::Run),
        ("get_diagnostics", json!({}), Decision::Run),
        ("get_output", json!({}), Decision::Run),
        ("get_form", json!({}), Decision::Run),
        ("set_form", json!({ "text": "x" }), Decision::Run),
        (
            "designer_command",
            json!({ "command": "new Button 1 1" }),
            Decision::Run,
        ),
        ("get_class_model", json!({}), Decision::Run),
        ("ccl_reference", json!({}), Decision::Run),
        ("list_component_classes", json!({}), Decision::Run),
        ("list_ide_commands", json!({}), Decision::Run),
        ("get_installer_settings", json!({}), Decision::Run),
        ("set_installer_settings", json!({}), Decision::Run),
        ("build_installer", json!({}), Decision::Ask),
        (
            "run_ide_command",
            json!({ "name": format!("{edit}  (x)") }),
            Decision::Ask,
        ),
        ("run_ide_command", json!({ "name": edit }), Decision::Ask),
        ("run_tests", json!({}), Decision::Run),
        ("test_results", json!({}), Decision::Run),
        (
            "debug_set_breakpoint",
            json!({ "path": "a.txt", "line": 1 }),
            Decision::Run,
        ),
        (
            "debug_evaluate",
            json!({ "expression": "1" }),
            Decision::Run,
        ),
        ("debug_stack", json!({}), Decision::Run),
        ("git_status", json!({}), Decision::Run),
        ("git_diff", json!({}), Decision::Run),
        ("git_commit", json!({ "message": "m" }), Decision::Ask),
        (
            "lsp_definition",
            json!({ "path": "a.txt", "line": 1, "column": 1 }),
            Decision::Run,
        ),
        (
            "lsp_references",
            json!({ "path": "a.txt", "line": 1, "column": 1 }),
            Decision::Run,
        ),
        (
            "lsp_hover",
            json!({ "path": "a.txt", "line": 1, "column": 1 }),
            Decision::Run,
        ),
        (
            "lsp_rename",
            json!({ "path": "a.txt", "line": 1, "column": 1, "new_name": "n" }),
            Decision::Run,
        ),
        (
            "lsp_rename",
            json!({ "path": "a.txt", "line": 1, "column": 1, "new_name": "n", "apply": true }),
            Decision::Ask,
        ),
        ("terminal_run", json!({ "command": "echo" }), Decision::Ask),
        ("run_clippy", json!({}), Decision::Run),
        ("list_todos", json!({}), Decision::Run),
        ("list_tasks", json!({}), Decision::Run),
        ("create_task", json!({ "title": "t" }), Decision::Run),
        ("deps_list", json!({}), Decision::Run),
        ("list_commands", json!({}), Decision::Run),
        ("run_command", json!({ "id": "Delete" }), Decision::Ask),
        ("run_command", json!({ "id": edit }), Decision::Ask),
        ("list_templates", json!({}), Decision::Run),
        ("get_selection", json!({}), Decision::Run),
        ("debug_control", json!({ "action": "stop" }), Decision::Run),
        ("get_ui_tree", json!({}), Decision::Run),
        ("screenshot", json!({}), Decision::Run),
        ("ui_click", json!({ "id": "n1" }), Decision::Ask),
        ("ui_type", json!({ "text": "x" }), Decision::Ask),
        ("ui_key", json!({ "key": "Esc" }), Decision::Ask),
        ("get_dialog", json!({}), Decision::Run),
        ("answer_dialog", json!({ "button": "Yes" }), Decision::Ask),
    ];
    for name in tools::tool_names() {
        assert!(
            table.iter().any(|(n, _, _)| *n == name),
            "tool {name} has no entry in the table of default decisions"
        );
    }
    for (name, args, expected) in table {
        assert_eq!(
            decide(&app, ide, Caller::Mcp, name, args.clone()),
            expected,
            "{name} {args}"
        );
    }
}

/// Git starts programs a repository's own configuration names (here its file monitor): as in
/// Source Control nothing runs until the folder is trusted.
#[test]
fn git_tools_run_nothing_in_a_restricted_folder() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("hostile_repo");
    let marker = folder("hostile_marker").join("ran");
    let git = final_forge::vcs::git::Git::find().expect("git is installed");
    let monitor = format!("touch '{}'; :", marker.to_string_lossy().replace('\\', "/"));
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    for args in [
        &["init", "-q"][..],
        &["add", "-A"],
        &["config", "core.fsmonitor", &monitor],
    ] {
        assert!(git.run(&dir, args).ok, "{args:?}");
    }
    let _ = std::fs::remove_file(&marker);
    set_project(&mut app, ide, &dir);
    let _ = std::fs::remove_file(&marker);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    for caller in [Caller::Mcp, Caller::Assistant] {
        for tool in ["git_status", "git_diff"] {
            let e = guarded(&mut app, ide, caller, tool, json!({}))
                .unwrap()
                .unwrap_err();
            assert!(e.contains("Restricted Mode"), "{tool}: {e}");
        }
    }
    let mention = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.mention_context(app, "explain #diff"))
        .unwrap();
    assert!(mention.contains("Restricted Mode"), "{mention}");
    assert!(!marker.exists(), "git ran a program of the repository");
    // Trusted, the same call works, and runs it.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, true));
    let r = guarded(&mut app, ide, Caller::Mcp, "git_status", json!({}));
    assert!(r.unwrap().unwrap().contains("a.txt"));
    assert!(marker.exists(), "the configuration was not in effect");
}

#[test]
fn evaluating_more_than_a_path_asks() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    for (expr, expected) in [
        ("count", Decision::Run),
        (" self.rows[2].name ", Decision::Run),
        ("p->next->value", Decision::Run),
        ("grid[i][j.k]", Decision::Run),
        ("items[-1]", Decision::Run),
        ("app::STATE.0", Decision::Run),
        ("", Decision::Ask),
        ("delete_all()", Decision::Ask),
        ("rows[next()]", Decision::Ask),
        ("count = 3", Decision::Ask),
        ("i++", Decision::Ask),
        ("a.b c", Decision::Ask),
        ("a.", Decision::Ask),
        ("a[1", Decision::Ask),
        ("-exec shell id", Decision::Ask),
        ("/py import os", Decision::Ask),
        ("`platform shell id`", Decision::Ask),
        ("$(id)", Decision::Ask),
    ] {
        let args = json!({ "expression": expr });
        for caller in [Caller::Mcp, Caller::Assistant] {
            assert_eq!(
                decide(&app, ide, caller, "debug_evaluate", args.clone()),
                expected,
                "{expr}"
            );
        }
    }
    let args = json!({ "expression": "f()" });
    app[ide].assistant.confirm_answer = Some(Confirm::Deny);
    let r = guarded(&mut app, ide, Caller::Mcp, "debug_evaluate", args.clone());
    assert!(r.unwrap().unwrap_err().contains("did not allow"));
    // The user's switch and session grant cover it, as they do the other tools that ask.
    app[ide].assistant.config.mcp.auto_destructive = true;
    assert_eq!(
        decide(&app, ide, Caller::Mcp, "debug_evaluate", args),
        Decision::Run
    );
}

#[test]
fn new_files_that_run_code_ask_in_any_folder() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("runs_code");
    std::fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
    std::fs::write(dir.join("build.rs"), "fn main() {}\n").unwrap();
    set_project(&mut app, ide, &dir);
    let write = |app: &App, p: &str| {
        decide(
            app,
            ide,
            Caller::Mcp,
            "write_file",
            json!({ "path": p, "content": "x" }),
        )
    };
    for p in [
        "package.json",
        "web/package.json",
        "CMakeLists.txt",
        "build.zig",
        "crates/a/.cargo/config.toml",
        "crates/a/Cargo.toml",
        "BUILD.RS.d/Build.rs",
        "sub/.git/hooks/pre-commit",
    ] {
        assert_eq!(write(&app, p), Decision::Ask, "{p}");
    }
    assert_eq!(write(&app, "src/package.rs"), Decision::Run);
    // A manifest that is there already is edited through the review, a script asks.
    assert_eq!(write(&app, "Cargo.toml"), Decision::Review);
    assert_eq!(write(&app, "build.rs"), Decision::Ask);
}

#[test]
fn an_argument_a_tool_does_not_know_is_refused() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let (a, b) = (folder("unknown_a"), folder("unknown_b"));
    set_project(&mut app, ide, &a);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &b))
            .unwrap()
    );
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    let root = b.display().to_string();
    // The command would have run in the active root, with the trust of the other one.
    for (tool, args) in [
        (
            "terminal_run",
            json!({ "command": "echo hi", "root": root }),
        ),
        ("git_commit", json!({ "message": "m", "root": root })),
        ("build_installer", json!({ "root": root })),
    ] {
        let e = guarded(&mut app, ide, Caller::Mcp, tool, args)
            .unwrap()
            .unwrap_err();
        assert!(e.contains(&format!("{tool} does not take root")), "{e}");
    }
    let e = tools::check_args("read_file", &json!({ "path": "a", "lines": 3 })).unwrap_err();
    assert!(
        e.contains("does not take lines") && e.contains("offset (integer)"),
        "{e}"
    );
    assert!(tools::check_args("read_file", &json!({ "path": "a", "lines": null })).is_ok());
    // Every documented argument passes.
    for t in tools::mcp_tools() {
        let args: serde_json::Map<String, Value> = t["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, p)| {
                let v = match p["type"].as_str().unwrap() {
                    "integer" => json!(1),
                    "boolean" => json!(true),
                    "object" => json!({}),
                    _ => json!("x"),
                };
                (name.clone(), v)
            })
            .collect();
        let name = t["name"].as_str().unwrap();
        assert_eq!(
            tools::check_args(name, &Value::Object(args)),
            Ok(()),
            "{name}"
        );
    }
}

/// Where the node named `name` is in the accessibility tree: its id and its center in the window.
fn find_node(app: &App, ide: Handle<Ide>, name: &str) -> (String, Point) {
    let t = ccl::access::tree::build_tree(app, ide.id()).unwrap();
    let n = t
        .nodes
        .iter()
        .find(|n| n.info.name.replace('&', "").contains(name))
        .unwrap_or_else(|| panic!("no control {name}"));
    let (b, origin) = (
        n.info.bounds,
        app.client_to_screen(ide.id(), Point::new(0, 0)),
    );
    let center = Point::new(
        (b.left + b.right) / 2 - origin.x,
        (b.top + b.bottom) / 2 - origin.y,
    );
    (format!("n{}", n.node), center)
}

#[test]
fn no_agent_input_changes_trust() {
    use final_forge::designer::ide::features::trust::{TrustFeature, USER_ONLY};
    use final_forge::designer::ide::mcp_tools::app_tool;
    use std::sync::atomic::Ordering::Relaxed;
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    app.show_form(ide);
    let dir = folder("agent_trust");
    std::fs::write(dir.join("build.rs"), "fn main() {}\n").unwrap();
    set_project(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    app.sync();
    // The most an agent can be given.
    let gate = app[ide].assistant.gate.clone();
    gate.yolo.store(true, Relaxed);
    gate.auto_ui.store(true, Relaxed);
    app[ide].assistant.config.mcp.mode = assistant::ApprovalMode::Yolo;
    app[ide].assistant.confirm_answer = Some(Confirm::Allow);
    assert!(!app[ide].workspace_trusted());
    let button = app[ide]
        .feature::<TrustFeature>()
        .unwrap()
        .trust_button()
        .expect("the banner");

    let (id, at) = find_node(&app, ide, "Trust Folder");
    let ui = |app: &mut App, tool: &str, args: Value| {
        let r = app_tool(app, ide.id(), &gate, tool, &args);
        assert_eq!(r, Err(USER_ONLY.to_string()), "{tool} {args}");
        assert!(
            !app[ide].workspace_trusted(),
            "{tool} {args} trusted the folder"
        );
    };
    ui(&mut app, "ui_click", json!({ "id": id }));
    ui(&mut app, "ui_click", json!({ "x": at.x, "y": at.y }));
    app.set_focus(button);
    ui(&mut app, "ui_key", json!({ "key": "Space" }));
    for cmd in ["Trust.TrustFolder", "Trust.TrustParent", "Trust.Manage"] {
        let r = guarded(
            &mut app,
            ide,
            Caller::Mcp,
            "run_command",
            json!({ "id": cmd }),
        );
        assert_eq!(r, Some(Err(USER_ONLY.to_string())), "{cmd}");
    }
    let name = palette_name(&app, ide, IdeCommand::Ext(ExtCommand("Trust.TrustFolder")));
    let r = guarded(
        &mut app,
        ide,
        Caller::Assistant,
        "run_ide_command",
        json!({ "name": name }),
    );
    assert_eq!(r, Some(Err(USER_ONLY.to_string())));
    assert!(!app[ide].workspace_trusted());
    // What the agent's input left to run later is still the agent's.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Trust.TrustFolder")))
    });
    assert!(!app[ide].workspace_trusted());
    // The user's own click, at the same place, trusts; an agent cannot take that back either.
    app.as_user_input(|app| app.click_at(ide.id(), at));
    assert!(app[ide].workspace_trusted());
    let trusted = app[ide].trusted_folders();
    assert_eq!(trusted.len(), 1);
    let _ = app_tool(
        &mut app,
        ide.id(),
        &gate,
        "ui_key",
        &json!({ "key": "Escape" }),
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.untrust_folder(app, &trusted[0]));
    assert!(app[ide].workspace_trusted());
}
