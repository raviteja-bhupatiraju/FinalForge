//! What an agent needs beyond the file, build and language tools of
//! `tools.rs`: every command (`list_commands`, `run_command`), the IDE's
//! state as data, project templates, debugger control, and the universal
//! fallback for anything a user can click: the accessibility tree of the
//! window (`get_ui_tree`), a picture of it (`screenshot`), synthetic input
//! (`ui_click`, `ui_type`, `ui_key`) and answers for modal dialogs
//! (`get_dialog`, `answer_dialog`).
//!
//! The UI tools need only the [`App`], not the IDE: a command that opens a
//! modal dialog keeps the IDE's own code on the stack, and the agent must
//! still be able to see and answer the dialog ([`app_tool`] runs while the
//! IDE is busy).
//!
//! Every tool has a [`Class`] (read-only, reversible, destructive,
//! external, or UI input): it fills the MCP annotations and decides what
//! asks the user first.

use std::sync::atomic::{AtomicUsize, Ordering};

use ccl::access::AccessibleRole;
use ccl::access::tree::{self, AccessAction, AccessNode, AccessTree};

use serde_json::{Value, json};

use super::tools::{arg_bool, arg_str, arg_usize};
use super::*;
use crate::designer::mcp::McpGate;

/// What a tool may do to the user's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Reads only.
    Read,
    /// Changes things the IDE can undo (editor edits, form edits, files in
    /// the Projects tree), or starts what the user can stop.
    Reversible,
    /// Deletes, commits, runs arbitrary commands or drives the UI.
    Destructive,
    /// Reaches outside this machine, or installs.
    External,
}

/// The class of tool `name`.
pub fn class_of(name: &str) -> Class {
    match name {
        "delete_path" | "rename_path" | "git_commit" | "lsp_rename" | "new_project"
        | "open_project" | "run_command" | "run_ide_command" | "ui_click" | "ui_type"
        | "ui_key" | "answer_dialog" => Class::Destructive,
        "terminal_run" | "build_installer" => Class::External,
        // Opening a tab only navigates; these start or change things the
        // tool list's `changes` flag does not say.
        "open_file" => Class::Read,
        "stop" | "debug_set_breakpoint" | "debug_evaluate" => Class::Reversible,
        _ if super::tools::tool_changes(name) => Class::Reversible,
        _ => Class::Read,
    }
}

/// A title for tool `name` (the annotations' `title`).
pub fn title_of(name: &str) -> String {
    let special = match name {
        "get_ide_state" => "IDE State",
        "lsp_definition" => "Go to Definition",
        "lsp_references" => "Find References",
        "lsp_hover" => "Hover",
        "lsp_rename" => "Rename Symbol",
        "ui_click" => "Click a Control",
        "ui_type" => "Type Text",
        "ui_key" => "Press a Key",
        "get_ui_tree" => "UI Tree",
        "ccl_reference" => "CCL Reference",
        "list_ide_commands" => "List Menu Commands",
        "run_ide_command" => "Run Menu Command",
        "deps_list" => "List Dependencies",
        "run_clippy" => "Run Linter",
        "list_todos" => "List TODO Comments",
        "list_tasks" => "List Tasks",
        "create_task" => "Create a Task",
        _ => "",
    };
    if !special.is_empty() {
        return special.into();
    }
    name.split('_')
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the tool changes nothing when repeated with the same arguments.
pub fn idempotent(name: &str) -> bool {
    class_of(name) == Class::Read
        || matches!(
            name,
            "open_file"
                | "open_project"
                | "set_form"
                | "write_file"
                | "set_installer_settings"
                | "debug_set_breakpoint"
                | "stop"
                | "answer_dialog"
        )
}

/// Tools that need only the App (they run while a dialog is open).
pub const APP_TOOLS: &[&str] = &[
    "get_ui_tree",
    "screenshot",
    "ui_click",
    "ui_type",
    "ui_key",
    "get_dialog",
    "answer_dialog",
];

/// Tools for agents only (the assistant has no use for a picture).
pub const MCP_ONLY: &[&str] = &["screenshot"];

/// Tools whose answer is a JSON object (served as `structuredContent`).
pub const STRUCTURED: &[&str] = &[
    "list_todos",
    "list_tasks",
    "list_commands",
    "get_ui_tree",
    "get_dialog",
    "list_templates",
    "get_selection",
];

/// How many confirmation questions to the user are open: agents cannot
/// answer them (a counter: a nested question closing must not clear the
/// outer one, MCP-26).
static CONFIRMING: AtomicUsize = AtomicUsize::new(0);

/// Tools > Options is open: agents cannot type into or click its controls
/// (it holds the switches that limit them, MCP-19).
static OPTIONS_OPEN: AtomicUsize = AtomicUsize::new(0);

/// Marks the user's confirmation question open until dropped.
pub struct ConfirmGuard;

impl ConfirmGuard {
    // Not `Default`: making one has an effect (the flag), which `default()` would hide.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        CONFIRMING.fetch_add(1, Ordering::SeqCst);
        ConfirmGuard
    }
}

impl Drop for ConfirmGuard {
    fn drop(&mut self) {
        CONFIRMING.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn confirming() -> bool {
    CONFIRMING.load(Ordering::SeqCst) > 0
}

/// Marks Tools > Options open until dropped.
pub struct OptionsGuard;

impl OptionsGuard {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        OPTIONS_OPEN.fetch_add(1, Ordering::SeqCst);
        OptionsGuard
    }
}

impl Drop for OptionsGuard {
    fn drop(&mut self) {
        OPTIONS_OPEN.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn options_open() -> bool {
    OPTIONS_OPEN.load(Ordering::SeqCst) > 0
}

pub fn clean(s: &str) -> String {
    s.replace('&', "").trim().to_string()
}

// ---- tools on the App alone ---------------------------------------------------

/// The form an agent sees: the innermost modal dialog, else the IDE.
pub fn top_form(app: &App, ide: ComponentId) -> ComponentId {
    app.modal_forms().last().copied().unwrap_or(ide)
}

pub fn node_name(n: &str) -> Result<u64, String> {
    n.trim().trim_start_matches('n').parse::<u64>().map_err(|_| format!("id {n:?} is not an element id: use the \"id\" of a get_ui_tree node (like n4294967297)"))
}

pub fn bounds_of(n: &AccessNode) -> [i32; 4] {
    let b = n.info.bounds;
    [b.left, b.top, b.right, b.bottom]
}

pub fn state_words(n: &AccessNode) -> Vec<&'static str> {
    let s = &n.info.states;
    let mut v = Vec::new();
    if s.focused {
        v.push("focused");
    }
    if s.unavailable {
        v.push("disabled");
    }
    if s.read_only {
        v.push("read-only");
    }
    match s.checked {
        Some(true) => v.push("checked"),
        Some(false) => v.push("unchecked"),
        None => {}
    }
    match s.expanded {
        Some(true) => v.push("expanded"),
        Some(false) => v.push("collapsed"),
        None => {}
    }
    if s.selected {
        v.push("selected");
    }
    if s.protected {
        v.push("protected");
    }
    v
}

pub fn interactive(role: AccessibleRole) -> bool {
    use AccessibleRole as R;
    matches!(
        role,
        R::PushButton
            | R::CheckButton
            | R::RadioButton
            | R::ComboBox
            | R::DropList
            | R::Text
            | R::Slider
            | R::SpinButton
            | R::MenuItem
            | R::PageTab
            | R::Link
            | R::ListItem
            | R::OutlineItem
            | R::Cell
            | R::ButtonDropDown
            | R::ButtonMenu
            | R::SplitButton
    )
}

pub fn node_json(
    t: &AccessTree,
    n: &AccessNode,
    depth: usize,
    budget: &mut usize,
    only_interactive: bool,
    truncated: &mut bool,
) -> Value {
    *budget = budget.saturating_sub(1);
    let mut o = json!({ "id": format!("n{}", n.node), "role": format!("{:?}", n.info.role), "name": clean(&n.info.name), "bounds": bounds_of(n) });
    // The text of a password field is never given out (MCP-03).
    if n.info.states.protected {
        o["protected"] = json!(true);
    } else if let Some(v) = &n.info.value {
        o["value"] = json!(v.chars().take(300).collect::<String>());
    }
    if let Some(v) = n.numeric {
        o["number"] = json!({ "value": v.value, "min": v.min, "max": v.max });
    }
    let st = state_words(n);
    if !st.is_empty() {
        o["states"] = json!(st);
    }
    if !n.info.description.is_empty() {
        o["description"] = json!(n.info.description.chars().take(200).collect::<String>());
    }
    if !n.info.keyboard_shortcut.is_empty() {
        o["key"] = json!(n.info.keyboard_shortcut);
    }
    if depth == 0 {
        if !n.children.is_empty() {
            *truncated = true;
        }
        return o;
    }
    let mut kids = Vec::new();
    for c in &n.children {
        let Some(c) = t.get(*c) else { continue };
        if *budget == 0 {
            *truncated = true;
            break;
        }
        let v = node_json(t, c, depth - 1, budget, only_interactive, truncated);
        // With only_interactive, plain containers are flattened away unless
        // something worth clicking is inside.
        if only_interactive && !interactive(c.info.role) && v.get("children").is_none() {
            continue;
        }
        kids.push(v);
    }
    if !kids.is_empty() {
        o["children"] = Value::Array(kids);
    }
    o
}

/// A description of the open modal dialog (`{"open":false}` when none).
pub fn dialog_json(app: &App) -> Value {
    if confirming() {
        let title = app
            .modal_forms()
            .last()
            .and_then(|f| app.form(*f))
            .map(|f| clean(f.ctl().caption()))
            .unwrap_or_default();
        return json!({ "open": true, "awaiting_user": true, "title": title, "message": "The IDE asks the USER to confirm a tool call. Agents cannot answer this dialog." });
    }
    let Some(form) = app.modal_forms().last().copied() else {
        return json!({ "open": false });
    };
    let title = app
        .form(form)
        .map(|f| clean(f.ctl().caption()))
        .unwrap_or_default();
    let Some(t) = tree::build_tree(app, form) else {
        return json!({ "open": true, "title": title });
    };
    let mut message = Vec::new();
    let (mut buttons, mut fields, mut options) = (Vec::new(), Vec::new(), Vec::new());
    for n in &t.nodes {
        if n.node == t.root
            || n.info.states.unavailable && n.info.role != AccessibleRole::PushButton
        {
            continue;
        }
        let name = clean(&n.info.name);
        match n.info.role {
            AccessibleRole::StaticText if !name.is_empty() => message.push(name),
            AccessibleRole::PushButton | AccessibleRole::SplitButton => buttons.push(json!({ "id": format!("n{}", n.node), "name": name, "disabled": n.info.states.unavailable })),
            AccessibleRole::Text | AccessibleRole::ComboBox | AccessibleRole::DropList | AccessibleRole::SpinButton => {
                let protected = n.info.states.protected;
                let value = if protected { String::new() } else { n.info.value.clone().unwrap_or_default() };
                let mut f = json!({ "id": format!("n{}", n.node), "role": format!("{:?}", n.info.role), "name": name, "value": value });
                if protected {
                    f["protected"] = json!(true);
                }
                fields.push(f)
            }
            AccessibleRole::CheckButton | AccessibleRole::RadioButton => options.push(json!({ "id": format!("n{}", n.node), "name": name, "checked": n.info.states.checked })),
            _ => {}
        }
    }
    json!({ "open": true, "title": title, "message": message.join(" "), "buttons": buttons, "fields": fields, "options": options, "hint": "answer_dialog {button, text}, or ui_click on an id; get_ui_tree {root: \"dialog\"} shows everything in it" })
}

pub fn pick_root(
    app: &App,
    ide: ComponentId,
    args: &Value,
) -> Result<(ComponentId, Option<u64>), String> {
    let top = top_form(app, ide);
    match args
        .get("root")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        None | Some("window") => Ok((top, None)),
        Some("main") => Ok((ide, None)),
        Some("dialog") => app
            .modal_forms()
            .last()
            .map(|f| (*f, None))
            .ok_or_else(|| "no dialog is open".to_string()),
        Some(id) => {
            let node = node_name(id)?;
            let t = tree::build_tree(app, top).ok_or("the window has no accessibility tree")?;
            let n = t.get(node).ok_or_else(|| format!("no element {id} in the window now (ids change when controls are made or destroyed): get_ui_tree again"))?;
            Ok((n.control, Some(node)))
        }
    }
}

/// A key like `Ctrl+S`, `F5`, `Shift+Ctrl+B`, `Enter`, `Esc`.
pub fn parse_key(s: &str) -> Result<ShortCut, String> {
    let fixed = s
        .trim()
        .replace("Enter", "Return")
        .replace("enter", "Return")
        .replace("Esc", "Escape")
        .replace("esc", "Escape");
    ShortCut::parse(&fixed).filter(|k| k.key.is_some()).or_else(|| ShortCut::parse(s.trim())).filter(|k| k.key.is_some()).ok_or_else(|| format!("{s:?} is not a key: use names like Ctrl+S, Shift+Ctrl+B, F5, Escape, Return, Tab, Down"))
}

/// Runs the tools that need only the App.
pub fn app_tool(
    app: &mut App,
    ide: ComponentId,
    gate: &McpGate,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    // Closing it without changes (a button named Cancel or Close) stays possible.
    let closes = name == "answer_dialog"
        && args.get("text").is_none()
        && args
            .get("button")
            .and_then(Value::as_str)
            .is_some_and(|b| matches!(clean(b).to_lowercase().as_str(), "cancel" | "close"));
    if options_open()
        && !closes
        && matches!(name, "ui_click" | "ui_type" | "ui_key" | "answer_dialog")
    {
        return Err("Tools > Options is open: it holds the switches that limit agents, so agents cannot use it. Ask the user to change settings in Final Forge.".into());
    }
    if confirming() && !matches!(name, "get_dialog" | "get_ui_tree" | "screenshot") {
        return Err("The IDE is waiting for the USER to confirm a tool call in its own dialog; agents cannot answer it. Ask the user to answer it in Final Forge, then retry.".into());
    }
    match name {
        "get_dialog" => Ok(dialog_json(app).to_string()),
        "get_ui_tree" => {
            let (root, node) = pick_root(app, ide, args)?;
            let t = tree::build_tree(app, root).ok_or("the window has no accessibility tree")?;
            let start = node.unwrap_or(t.root);
            let start = t.get(start).ok_or("no such element")?;
            let depth = arg_usize(args, "depth").unwrap_or(40).clamp(0, 60);
            let mut budget = arg_usize(args, "max_nodes").unwrap_or(1500).clamp(1, 20000);
            let (total, mut truncated) = (t.nodes.len(), false);
            let tree = node_json(
                &t,
                start,
                depth,
                &mut budget,
                arg_bool(args, "interactive_only"),
                &mut truncated,
            );
            Ok(json!({ "window": clean(&app.form(root).map(|f| f.ctl().caption().to_string()).unwrap_or_default()), "dialog_open": !app.modal_forms().is_empty(), "focus": format!("n{}", t.focus), "total_nodes": total, "truncated": truncated, "tree": tree }).to_string())
        }
        "screenshot" => {
            let (root, _) = pick_root(app, ide, args)?;
            app.sync();
            let img = ccl::bitmap::control_image(app, root);
            if img.width <= 0 || img.height <= 0 {
                return Err("nothing to draw: the window has no size".into());
            }
            let png = ccl::picture::encode(&img, ccl::picture::ImageFormat::Png)?;
            Ok(format!(
                "{}{}",
                crate::designer::mcp::IMAGE_PREFIX,
                crate::debug::session::base64_encode(&png)
            ))
        }
        "ui_click" | "ui_type" | "ui_key" | "answer_dialog" => {
            super::tools::check_args(name, args)?;
            allow_ui(app, gate, name, args)?;
            gate.trust_refused.store(false, Ordering::SeqCst);
            let r = as_agent_input(app, gate, |app| ui_action(app, ide, name, args));
            if gate.trust_refused.swap(false, Ordering::SeqCst) {
                return Err(super::features::trust::USER_ONLY.into());
            }
            r
        }
        _ => Err(format!("no UI tool {name}")),
    }
}

/// Runs `f` as an agent's input: what it sets off, also after it returned and until the user's
/// next own input, is not the user's doing ([`is_agent_input`]).
pub fn as_agent_input<R>(app: &mut App, gate: &McpGate, f: impl FnOnce(&mut App) -> R) -> R {
    struct Depth<'a>(&'a AtomicUsize);
    impl Drop for Depth<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    gate.agent_input.fetch_add(1, Ordering::SeqCst);
    let depth = Depth(&gate.agent_input);
    let r = f(app);
    drop(depth);
    gate.agent_input_serial
        .store(app.user_input_serial(), Ordering::SeqCst);
    r
}

/// Whether what runs now was set off by an agent's click, key or command.
pub fn is_agent_input(app: &App, gate: &McpGate) -> bool {
    gate.agent_input.load(Ordering::SeqCst) > 0
        || gate.agent_input_serial.load(Ordering::SeqCst) == app.user_input_serial()
}

/// Whether `expr` only reads a variable, its fields and its elements (`self.rows[i].name`,
/// `a->b`, `m::X`) or is a number: no call, no assignment, no command of the debugger.
pub fn is_plain_path(expr: &str) -> bool {
    /// The length of the name or number at the start of `s`.
    fn word(s: &str) -> usize {
        s.find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(s.len())
    }
    /// The length of the field or index at the start of `s` (0: neither).
    fn step(s: &str) -> usize {
        if let Some(index) = s.strip_prefix('[') {
            let sign = usize::from(index.starts_with('-'));
            let len = path(&index[sign..]);
            let closed = len > 0 && index[sign + len..].starts_with(']');
            return if closed { sign + len + 2 } else { 0 };
        }
        [".", "->", "::"]
            .iter()
            .find_map(|sep| Some(sep.len()).zip(s.strip_prefix(sep).map(word)))
            .filter(|(_, name)| *name > 0)
            .map_or(0, |(sep, name)| sep + name)
    }
    /// The length of the plain path at the start of `s` (0: none).
    fn path(s: &str) -> usize {
        let mut at = word(s);
        while at > 0 {
            match step(&s[at..]) {
                0 => break,
                n => at += n,
            }
        }
        at
    }
    let expr = expr.trim();
    !expr.is_empty() && path(expr) == expr.len()
}

/// Whether the user lets this UI input run: the category switch, YOLO, a
/// session grant, or the user's answer to a question.
pub fn allow_ui(app: &mut App, gate: &McpGate, name: &str, args: &Value) -> Result<(), String> {
    use std::sync::atomic::Ordering::Relaxed;
    if gate.yolo.load(Relaxed)
        || gate.auto_ui.load(Relaxed)
        || gate.session.lock().is_ok_and(|s| s.contains(name))
    {
        return Ok(());
    }
    // Answering a dialog the agent itself caused (through a command the user
    // approved) asks nothing new; any other open dialog is the user's (MCP-05).
    if name == "answer_dialog" && gate.agent_dialog.load(Relaxed) && !app.modal_forms().is_empty() {
        return Ok(());
    }
    if let Some(a) = gate.ui_test_answer.lock().ok().and_then(|a| *a) {
        return if a {
            Ok(())
        } else {
            Err(super::assistant_ui::DENIED.to_string())
        };
    }
    // One question at a time: while the user answers one, another call is refused.
    if confirming() {
        return Err("The IDE is waiting for the USER to confirm another call in its own dialog; try again after that.".into());
    }
    let what = if name == "answer_dialog" {
        let d = dialog_json(app);
        format!(
            "The open dialog is \"{}\": {}\n\n{}",
            d["title"].as_str().unwrap_or_default(),
            d["message"].as_str().unwrap_or_default(),
            super::assistant_ui::confirm_args(name, args)
        )
    } else {
        super::assistant_ui::confirm_args(name, args)
    };
    let who = gate.client.lock().map(|c| c.clone()).unwrap_or_default();
    let who = super::assistant_ui::client_label(&who);
    let tail = "It drives the IDE like a user (it can press any button).\n\nTip: Tools > Options > AI Assistant > MCP can allow agent UI input without asking.";
    let msg = format!("{who} wants to use {name}:\n\n{what}\n\n{tail}");
    let buttons = [
        ("&Allow".to_string(), ModalResult::Yes),
        ("Allow for This &Session".to_string(), ModalResult::All),
        ("&Deny".to_string(), ModalResult::No),
    ];
    let _guard = ConfirmGuard::new();
    let f = ccl::dialogs::create_message_dialog(
        app,
        "AI Assistant",
        &msg,
        MsgDlgType::Confirmation,
        &buttons,
        Some(ModalResult::No),
    );
    let r = app.show_modal(f);
    app.destroy(f);
    match r {
        ModalResult::Yes => Ok(()),
        ModalResult::All => {
            if let Ok(mut s) = gate.session.lock() {
                s.insert(name.to_string());
            }
            Ok(())
        }
        _ => Err(super::assistant_ui::DENIED.to_string()),
    }
}

pub fn find_button<'a>(t: &'a AccessTree, want: &str) -> Option<&'a AccessNode> {
    let want = clean(want).to_lowercase();
    let buttons: Vec<&AccessNode> = t
        .nodes
        .iter()
        .filter(|n| {
            matches!(
                n.info.role,
                AccessibleRole::PushButton
                    | AccessibleRole::SplitButton
                    | AccessibleRole::CheckButton
                    | AccessibleRole::RadioButton
            ) && !n.info.states.unavailable
        })
        .collect();
    buttons
        .iter()
        .find(|n| clean(&n.info.name).to_lowercase() == want)
        .or_else(|| {
            buttons
                .iter()
                .find(|n| clean(&n.info.name).to_lowercase().starts_with(&want))
        })
        .or_else(|| {
            buttons
                .iter()
                .find(|n| clean(&n.info.name).to_lowercase().contains(&want))
        })
        .copied()
}

pub fn ui_action(
    app: &mut App,
    ide: ComponentId,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    let top = top_form(app, ide);
    match name {
        "answer_dialog" => {
            let Some(form) = app.modal_forms().last().copied() else {
                return Err("no dialog is open".into());
            };
            let t = tree::build_tree(app, form).ok_or("the dialog has no accessibility tree")?;
            let (button, text) = (
                args.get("button").and_then(Value::as_str),
                args.get("text").and_then(Value::as_str),
            );
            if button.is_none() && text.is_none() {
                return Err(format!(
                    "say what to press and type: button and/or text. The dialog: {}",
                    dialog_json(app)
                ));
            }
            if let Some(text) = text {
                let field = args.get("field").and_then(Value::as_str).map(clean);
                let n = t
                    .nodes
                    .iter()
                    .find(|n| {
                        matches!(
                            n.info.role,
                            AccessibleRole::Text
                                | AccessibleRole::ComboBox
                                | AccessibleRole::SpinButton
                        ) && !n.info.states.read_only
                            && !n.info.states.unavailable
                            && field.as_ref().is_none_or(|f| {
                                clean(&n.info.name)
                                    .to_lowercase()
                                    .contains(&f.to_lowercase())
                            })
                    })
                    .ok_or_else(|| {
                        format!(
                            "the dialog has no input field{}: {}",
                            field.map(|f| format!(" named {f}")).unwrap_or_default(),
                            dialog_json(app)
                        )
                    })?;
                if !tree::perform_action(
                    app,
                    n.control,
                    n.item,
                    &AccessAction::SetValue(text.to_string()),
                ) {
                    return Err(format!("could not set the field {:?}", clean(&n.info.name)));
                }
            }
            if let Some(b) = button {
                let t = tree::build_tree(app, form).unwrap_or(t);
                let n = find_button(&t, b).ok_or_else(|| {
                    format!("no button {b:?} in the dialog: {}", dialog_json(app))
                })?;
                let label = clean(&n.info.name);
                tree::perform_action(app, n.control, n.item, &AccessAction::Click);
                return Ok(format!(
                    "Pressed {label}. The IDE goes on; get_dialog shows whether another dialog follows."
                ));
            }
            Ok(
                "Typed into the dialog's field; press a button next (answer_dialog {button})."
                    .into(),
            )
        }
        "ui_click" => {
            let origin = app.client_to_screen(top, Point::new(0, 0));
            if let Some(id) = args.get("id").and_then(Value::as_str) {
                let node = node_name(id)?;
                let t = tree::build_tree(app, top).ok_or("the window has no accessibility tree")?;
                let n = t.get(node).ok_or_else(|| format!("no element {id} in the window now (ids change when controls are made or destroyed): get_ui_tree again"))?.clone();
                if n.info.states.unavailable {
                    return Err(format!("{:?} is disabled", clean(&n.info.name)));
                }
                let label = format!("{:?} {:?}", n.info.role, clean(&n.info.name));
                let double = arg_bool(args, "double");
                if !double
                    && n.actions.supports(&AccessAction::Click)
                    && tree::perform_action(app, n.control, n.item, &AccessAction::Click)
                {
                    return Ok(format!("Clicked {label}."));
                }
                let b = n.info.bounds;
                let p = Point::new(
                    (b.left + b.right) / 2 - origin.x,
                    (b.top + b.bottom) / 2 - origin.y,
                );
                app.click_at(top, p);
                if double {
                    app.click_at(top, p);
                }
                return Ok(format!("Clicked {label} at {},{}.", p.x, p.y));
            }
            let (Some(x), Some(y)) = (
                args.get("x").and_then(Value::as_i64),
                args.get("y").and_then(Value::as_i64),
            ) else {
                return Err("ui_click needs id (from get_ui_tree) or x and y (pixels in a screenshot of the window)".into());
            };
            let p = Point::new(x as i32, y as i32);
            if args.get("button").and_then(Value::as_str) == Some("right") {
                app.mouse_down(top, MouseButton::Right, ShiftState::empty(), p);
                app.mouse_up(top, MouseButton::Right, ShiftState::empty(), p);
            } else {
                app.click_at(top, p);
                if arg_bool(args, "double") {
                    app.click_at(top, p);
                }
            }
            Ok(format!("Clicked at {x},{y}."))
        }
        "ui_type" => {
            let text = arg_str(args, "text")?;
            if let Some(id) = args.get("id").and_then(Value::as_str) {
                let node = node_name(id)?;
                let t = tree::build_tree(app, top).ok_or("the window has no accessibility tree")?;
                let n = t
                    .get(node)
                    .ok_or_else(|| format!("no element {id} in the window now: get_ui_tree again"))?
                    .clone();
                if arg_bool(args, "replace") {
                    return if tree::perform_action(
                        app,
                        n.control,
                        n.item,
                        &AccessAction::SetValue(text.to_string()),
                    ) {
                        Ok(format!("Set {:?} to the text.", clean(&n.info.name)))
                    } else {
                        Err(format!(
                            "{:?} does not take a value (read-only or not a field): ui_click it, then ui_type without replace",
                            clean(&n.info.name)
                        ))
                    };
                }
                tree::perform_action(app, n.control, n.item, &AccessAction::Focus);
            }
            app.type_text(text);
            app.sync();
            Ok(format!("Typed {} characters.", text.chars().count()))
        }
        "ui_key" => {
            let k = parse_key(arg_str(args, "key")?)?;
            let strokes: Vec<ShortCut> = if k.is_chord() {
                vec![k.first()].into_iter().chain(k.second()).collect()
            } else {
                vec![k]
            };
            for s in strokes {
                if let Some(key) = s.key {
                    app.key_down(key, s.shift);
                    app.key_up(key, s.shift);
                }
            }
            app.sync();
            Ok(format!("Pressed {k}."))
        }
        _ => Err(format!("no UI tool {name}")),
    }
}

// ---- tools on the IDE ----------------------------------------------------------

/// The commands that run without asking: they only navigate or show things
/// (command ids, `keymap::command_key`).  Everything not listed asks; palette-only and
/// newly added commands are never safe by default (MCP-06).
pub const SAFE_COMMAND_IDS: &[&str] = &[
    "ToggleMessages",
    "NextTab",
    "PreviousTab",
    "QuickOpen",
    "NavigateBack",
    "NavigateForward",
    "FindReferences",
    "GotoImplementation",
    "GotoSymbol",
    "WorkspaceSymbol",
    "ToggleInspector",
    "FocusEditor",
    "FocusProjects",
    "FocusStructure",
    "FocusPalette",
    "FocusMessages",
    "FocusOutput",
    "NextPane",
    "PreviousPane",
    "FindNext",
    "FindPrevious",
    "About",
    "ShowAssistant",
    "AI.OpenChat",
    "View.ZenMode",
    "View.StartPage",
    "View.MaximizeEditor",
    "View.MaximizeToolWindow",
    "Palette.Commands",
    "Palette.SearchEverywhere",
    "Palette.ShowView",
    "Help.KeyAssist",
    "Notifications.Show",
    "Tasks.Show",
    "Bookmarks.Next",
    "Bookmarks.Previous",
];

/// Commands that change the agent's own limits or the folder's trust: they always ask, even
/// in YOLO or with a grant, and offer only Allow and Deny (MCP-19).  Every `Trust.*` id is
/// guarded too ([`command_is_guarded`]).
pub const GUARDED_COMMAND_IDS: &[&str] = &[
    "AI.Yolo",
    "AI.AutoAcceptEdits",
    "AI.Settings",
    "MCP.TogglePause",
    "MCP.ToggleReadOnly",
    "Options",
    "Settings.Import",
];

impl Ide {
    /// Every command as data: id, name, caption, key, checked, enabled.
    pub fn commands_json(&self, app: &App, filter: &str) -> Vec<Value> {
        let filter = filter.trim().to_lowercase();
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for c in &self.commands {
            let id = keymap::command_key(c.cmd);
            // A command in two menus is listed once (under its first).
            if !seen.insert(id.clone()) {
                continue;
            }
            let name = c.name.clone();
            if !filter.is_empty()
                && !id.to_lowercase().contains(&filter)
                && !name.to_lowercase().contains(&filter)
            {
                continue;
            }
            let item = c.item.and_then(|i| app.get::<MenuItem>(i));
            let key = self.shortcut_of(c.cmd).to_string();
            let menu = name
                .rsplit_once(": ")
                .map(|(m, _)| m.to_string())
                .unwrap_or_default();
            out.push(json!({
                "id": id,
                "name": name,
                "caption": clean(&c.caption),
                "menu": menu,
                "key": key,
                "checked": item.map(|m| m.checked()),
                "enabled": item.map(|m| m.enabled()).unwrap_or(true),
                "in_menu": c.item.is_some(),
                "safe": command_is_safe(&id),
            }));
        }
        out
    }

    /// The ids of every registered command.
    pub fn command_ids(&self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        self.commands
            .iter()
            .map(|c| keymap::command_key(c.cmd))
            .filter(|id| seen.insert(id.clone()))
            .collect()
    }

    /// The command named by an id, a name ("File: Save All") or a unique part of one.
    pub fn resolve_command(&self, want: &str) -> Result<&keymap::CommandInfo, String> {
        let w = want.trim();
        let w_l = w.to_lowercase();
        let bare = |n: &str| {
            n.split("  (")
                .next()
                .unwrap_or_default()
                .trim()
                .to_lowercase()
        };
        if let Some(c) = self
            .commands
            .iter()
            .find(|c| keymap::command_key(c.cmd) == w)
        {
            return Ok(c);
        }
        if let Some(c) = self
            .commands
            .iter()
            .find(|c| keymap::command_key(c.cmd).to_lowercase() == w_l || bare(&c.name) == w_l)
        {
            return Ok(c);
        }
        let mut seen = std::collections::HashSet::new();
        let hits: Vec<&keymap::CommandInfo> = self
            .commands
            .iter()
            .filter(|c| {
                c.name.to_lowercase().contains(&w_l)
                    || keymap::command_key(c.cmd).to_lowercase().contains(&w_l)
            })
            .filter(|c| seen.insert(keymap::command_key(c.cmd)))
            .collect();
        match hits.len() {
            0 => Err(format!(
                "no command {want:?}; list_commands {{filter}} finds them"
            )),
            1 => Ok(hits[0]),
            n => Err(format!(
                "{n} commands match {want:?}; use one id: {}",
                hits.iter()
                    .take(12)
                    .map(|c| format!("{} ({})", keymap::command_key(c.cmd), c.name))
                    .collect::<Vec<_>>()
                    .join("; ")
            )),
        }
    }

    /// `run_command`: runs a command as its menu item would.
    pub fn tool_run_command(&mut self, app: &mut App, args: &Value) -> Result<String, String> {
        let want = args
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| args.get("name").and_then(Value::as_str))
            .ok_or("run_command needs id (from list_commands) or name")?;
        let (cmd, id, name, item) = {
            let c = self.resolve_command(want)?;
            (c.cmd, keymap::command_key(c.cmd), c.name.clone(), c.item)
        };
        if let Some(m) = item.and_then(|i| app.get::<MenuItem>(i))
            && !m.enabled()
        {
            return Err(format!(
                "{name} ({id}) is disabled now (it needs something it does not have: a project, an open file, a selection, a running program...). get_ide_state shows what is open."
            ));
        }
        if arg_bool(args, "dry_run") {
            return Ok(json!({ "ok": true, "dry_run": true, "id": id, "name": name }).to_string());
        }
        self.last_message.clear();
        self.execute(app, cmd);
        let checked = item
            .and_then(|i| app.get::<MenuItem>(i))
            .map(|m| m.checked());
        Ok(json!({ "ok": true, "id": id, "name": name, "status": self.last_message, "checked": checked, "dialog": dialog_json(app)["open"] }).to_string())
    }

    /// The IDE's state as data.
    pub fn state_json(&self, app: &mut App) -> Value {
        let docs: Vec<Value> = self.docs.iter().map(|d| json!({ "path": self.relative_to_project(&d.path), "modified": app[d.editor].modified() })).collect();
        let active = self.active_doc(app).map(|i| {
            let e = &app[self.docs[i].editor];
            let (c, sel) = (e.caret(), e.selection());
            json!({ "path": self.relative_to_project(&self.docs[i].path), "caret": { "line": c.line + 1, "column": c.col + 1 }, "selection": { "from": { "line": sel.start.line + 1, "column": sel.start.col + 1 }, "to": { "line": sel.end.line + 1, "column": sel.end.col + 1 } }, "cursors": e.cursor_count(), "selected_text": e.selected_text().chars().take(2000).collect::<String>() })
        });
        let panes: Vec<Value> = self.layout.panes.iter().map(|p| json!({ "id": p.id, "caption": p.caption, "visible": self.pane_visible(app, &p.id) })).collect();
        let status: Vec<String> = match self.status {
            Some(s) => (0..app[s].panels().len())
                .map(|i| app[s].panel_text(i).to_string())
                .filter(|t| !t.is_empty())
                .collect(),
            None => Vec::new(),
        };
        let form = self.design_root.filter(|_| !self.form_closed).map(|r| {
            app.get_dyn(r)
                .map(|c| format!("{}: {}", c.name(), c.class_name()))
                .unwrap_or_default()
        });
        json!({
            "project": self.project_root.as_ref().map(|p| p.display().to_string()),
            "roots": self.workspace.roots.iter().enumerate().map(|(i, r)| json!({ "name": r.display_name(), "path": r.path.display().to_string(), "active": i == self.workspace.active, "missing": r.is_missing() })).collect::<Vec<_>>(),
            "open_files": docs,
            "active_file": active,
            "form": form,
            "layout_mode": format!("{:?}", self.layout_mode()),
            "panes": panes,
            "build_configuration": self.build_profile(),
            "building": self.building,
            "program_running": self.run_job.as_ref().is_some_and(|j| j.is_running()),
            "status_bar": status,
            "last_message": self.last_message,
            "dialog": dialog_json(app),
            "features": self.feature_ids(),
        })
    }

    /// More of get_ide_state: layout, panes, status bar, a waiting dialog.
    pub fn state_extra(&self, app: &mut App) -> String {
        let mut s = format!("Layout: {:?}\n", self.layout_mode());
        let shown: Vec<String> = self
            .layout
            .panes
            .iter()
            .filter(|p| self.pane_visible(app, &p.id))
            .map(|p| p.id.clone())
            .collect();
        s.push_str(&format!("Panes shown: {}\n", shown.join(", ")));
        if let Some(st) = self.status {
            let texts: Vec<String> = (0..app[st].panels().len())
                .map(|i| app[st].panel_text(i).to_string())
                .filter(|t| !t.is_empty())
                .collect();
            s.push_str(&format!("Status bar: {}\n", texts.join(" | ")));
        }
        if !self.last_message.is_empty() {
            s.push_str(&format!("Last message: {}\n", self.last_message));
        }
        let d = dialog_json(app);
        if d["open"] == true {
            s.push_str(&format!(
                "A dialog is open: {} (get_dialog, answer_dialog)\n",
                d["title"].as_str().unwrap_or_default()
            ));
        }
        s.push_str("(ide://state has all of this as JSON; list_commands, get_ui_tree and screenshot reach everything else)\n");
        s
    }

    /// A resource (`resources/read`).
    pub fn tool_resource(&mut self, app: &mut App, args: &Value) -> Result<String, String> {
        let uri = arg_str(args, "uri")?.to_string();
        let rest = uri
            .strip_prefix("ide://")
            .ok_or_else(|| format!("{uri}: resources are ide://..."))?;
        match rest {
            "state" => Ok(self.state_json(app).to_string()),
            "project/files" => self.call_tool_now(app, "list_files", &json!({})),
            "form/current" => self.call_tool_now(app, "get_form", &json!({})),
            "problems" => self.call_tool_now(app, "get_diagnostics", &json!({})),
            "output" => self.call_tool_now(app, "get_output", &json!({})),
            "commands" => Ok(json!({ "commands": self.commands_json(app, "") }).to_string()),
            "templates" => Ok(self.templates_json("").to_string()),
            "docs/ccl" => self.call_tool_now(app, "ccl_reference", &json!({})),
            r if r.starts_with("docs/") => {
                self.call_tool_now(app, "ccl_reference", &json!({ "topic": &r[5..] }))
            }
            r if r.starts_with("document/") => {
                let path = self.tool_path(&r[9..])?;
                self.tool_text(app, &path)
            }
            _ => Err("unknown resource: resources/list names them".into()),
        }
    }

    pub fn templates_json(&self, filter: &str) -> Value {
        let f = filter.trim().to_lowercase();
        let list: Vec<Value> = super::tools::project_templates()
            .into_iter()
            .filter(|(k, w)| f.is_empty() || k.to_lowercase().contains(&f) || w.title().to_lowercase().contains(&f) || w.description().to_lowercase().contains(&f))
            .map(|(k, w)| json!({ "key": k, "title": clean(w.title()), "description": w.description(), "category_page": w.page() }))
            .collect();
        json!({ "count": list.len(), "templates": list, "use": "new_project {template: key, folder: absolute path}" })
    }

    pub fn tool_selection(&self, app: &App) -> Result<String, String> {
        let i = self
            .active_doc(app)
            .ok_or("no file is open in the editor (open_file)")?;
        let e = &app[self.docs[i].editor];
        let sels: Vec<Value> = e.selections().iter().map(|r| json!({ "from": { "line": r.start.line + 1, "column": r.start.col + 1 }, "to": { "line": r.end.line + 1, "column": r.end.col + 1 } })).collect();
        let c = e.caret();
        Ok(json!({ "path": self.relative_to_project(&self.docs[i].path), "caret": { "line": c.line + 1, "column": c.col + 1 }, "selections": sels, "text": e.selected_text().chars().take(20000).collect::<String>(), "cursors": e.cursor_count(), "modified": e.modified() }).to_string())
    }

    /// The tools of this module that run on the IDE.
    pub fn call_mcp_tool(
        &mut self,
        app: &mut App,
        name: &str,
        args: &Value,
    ) -> Option<Result<String, String>> {
        Some(match name {
            "list_commands" => {
                let list = self.commands_json(
                    app,
                    args.get("filter")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );
                Ok(
                    json!({ "count": list.len(), "commands": list, "use": "run_command {id}" })
                        .to_string(),
                )
            }
            "run_command" => self.tool_run_command(app, args),
            "list_templates" => Ok(self
                .templates_json(
                    args.get("filter")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                )
                .to_string()),
            "get_selection" => self.tool_selection(app),
            "debug_control" => {
                let action = arg_str(args, "action").map(str::to_lowercase);
                let id = match action.as_deref() {
                    Ok("start") => super::features::debug::START,
                    Ok("continue") => super::features::debug::CONTINUE,
                    Ok("pause") => super::features::debug::PAUSE,
                    Ok("stop") => super::features::debug::STOP,
                    Ok("restart") => super::features::debug::RESTART,
                    Ok("step_over") => super::features::debug::STEP_OVER,
                    Ok("step_into") => super::features::debug::STEP_INTO,
                    Ok("step_out") => super::features::debug::STEP_OUT,
                    Ok("run_to_cursor") => super::features::debug::RUN_TO_CURSOR,
                    _ => return Some(Err("action is one of: start, continue, pause, stop, restart, step_over, step_into, step_out, run_to_cursor".into())),
                };
                self.last_message.clear();
                self.execute_command_key(app, id);
                Ok(format!(
                    "{}\n{}",
                    if self.last_message.is_empty() {
                        format!("Debug {}.", action.unwrap_or_default())
                    } else {
                        self.last_message.clone()
                    },
                    "debug_stack shows where the program is."
                ))
            }
            _ => return None,
        })
    }
}

/// Whether the command with id `id` only navigates or shows things (it is in
/// [`SAFE_COMMAND_IDS`]).
pub fn command_is_safe(id: &str) -> bool {
    SAFE_COMMAND_IDS.contains(&id)
}

/// Whether the command with id `id` changes what agents may do ([`GUARDED_COMMAND_IDS`], `Trust.*`).
pub fn command_is_guarded(id: &str) -> bool {
    GUARDED_COMMAND_IDS.contains(&id) || id.starts_with("Trust.")
}

#[cfg(test)]
mod tests {
    use super::title_of;

    #[test]
    fn tool_titles_accept_empty_segments_and_unicode() {
        for (name, expected) in [
            ("", ""),
            ("custom__tool", "Custom  Tool"),
            ("\u{e9}dit_tool", "\u{c9}dit Tool"),
        ] {
            assert_eq!(title_of(name), expected);
        }
    }
}
