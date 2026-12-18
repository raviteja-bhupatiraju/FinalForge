//! The IDE as tools: what the AI Assistant and, over MCP, other coding
//! agents can do in Final Forge.  Reading and changing the project's files
//! (through the editor, so every change shows and can be undone), making
//! and opening projects from the New Items templates, designing the form,
//! building and running, the diagnostics, and any menu command.
//!
//! A tool answers with text.  File paths are relative to the open project
//! (absolute ones must be inside it), so a tool cannot touch other files.

use std::path::{Component as PathPart, Path, PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::designer::wizards::Wizard;
use ccl::extra::TextPos;

/// Where a tool's answer goes (it may come later: a build).
pub type ToolReply = Box<dyn FnOnce(&mut App, Result<String, String>)>;

/// The New Items projects by the names the tools use.
pub fn project_templates() -> Vec<(&'static str, Wizard)> {
    Wizard::all()
        .into_iter()
        .filter_map(|w| Some((w.key()?, w)))
        .collect()
}

/// One tool: its name, what it does, its parameters (JSON Schema
/// properties) and which are required.
pub struct ToolDef {
    name: &'static str,
    description: &'static str,
    params: &'static [(&'static str, &'static str, &'static str)],
    required: &'static [&'static str],
    /// Changes files or runs programs.
    changes: bool,
    /// The IDE feature it needs (its id; empty: none): listed only when
    /// the feature is installed.
    feature: &'static str,
}

const TOOLS: &[ToolDef] = &[
    ToolDef {
        name: "get_ide_state",
        description: "What is open in Final Forge: the project folder, the open files and the active one with its caret and selection, the form being designed, whether a build or program runs.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "list_files",
        description: "The project's files (relative paths; build output and ignored files are left out).",
        params: &[(
            "dir",
            "string",
            "A folder of the project to list (default: all of it).",
        )],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "list_workspace_roots",
        description: "The folders of the window (a workspace has several, each possibly in another language): name, path, languages, and which one is active. The path tools take an optional root (a name from this list, or a path) to act on another root than the active one.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "read_file",
        description: "A file of the project, with line numbers. Open files are read as the editor has them (unsaved changes included).",
        params: &[
            ("path", "string", "The file, relative to the project."),
            ("offset", "integer", "The first line (1-based)."),
            ("limit", "integer", "How many lines (default 400)."),
        ],
        required: &["path"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "write_file",
        description: "Creates a file, or replaces a file's whole text. The change shows in the editor, is saved, and can be undone there (or, for a new file, in the Projects tree).",
        params: &[
            ("path", "string", "The file, relative to the project."),
            ("content", "string", "The complete new text."),
        ],
        required: &["path", "content"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "edit_file",
        description: "Replaces an exact piece of a file's text (it must occur once, unless replace_all) in the editor, saved and undoable. Prefer it to write_file for changes to existing files. Works on a .rfm form too (as the designer has it).",
        params: &[
            ("path", "string", "The file, relative to the project."),
            (
                "old_text",
                "string",
                "The exact text to replace, with enough context to be unique.",
            ),
            ("new_text", "string", "Its replacement."),
            ("replace_all", "boolean", "Replace every occurrence."),
        ],
        required: &["path", "old_text", "new_text"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "delete_path",
        description: "Deletes a file or folder of the project (undoable in the Projects tree).",
        params: &[("path", "string", "Relative to the project.")],
        required: &["path"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "rename_path",
        description: "Renames or moves a file or folder within the project (undoable in the Projects tree).",
        params: &[
            ("path", "string", "Relative to the project."),
            (
                "new_path",
                "string",
                "The new path, relative to the project.",
            ),
        ],
        required: &["path", "new_path"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "open_file",
        description: "Opens a file in an editor tab (a .rfm form in the designer), at a line.",
        params: &[
            ("path", "string", "Relative to the project."),
            ("line", "integer", "1-based line."),
        ],
        required: &["path"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "search",
        description: "Searches the project's files: matching lines as path:line: text.",
        params: &[
            (
                "query",
                "string",
                "The text (or regular expression) to find.",
            ),
            ("regex", "boolean", "The query is a regular expression."),
            ("match_case", "boolean", "Case-sensitive."),
        ],
        required: &["query"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "new_project",
        description: "Makes a new project from a template in an empty (or new) folder and opens it. Templates: application (a GUI program with a form), mdi_application, GUI programs to start from (text_editor_app, calculator_app, paint_app and more: names ending in _app), console, library, pyo3_extension, wasm_library and other Rust projects, component_package, todo_sample, python_lab_sample, gallery_sample, polyglot_sample; Nim and Zig projects (nim_application, zig_console, nim_python_extension, zig_node_addon, zig_lua_module and more); Python applications managed by uv or Pixi (python_uv_app, python_pixi_app); the language tours, tutorial projects of lessons (rust_tour, nim_tour, zig_tour, craw_tour, go_tour); an unknown name answers with the full list.",
        params: &[
            ("template", "string", "One of the templates."),
            (
                "folder",
                "string",
                "The absolute path of the folder to make it in.",
            ),
        ],
        required: &["template", "folder"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "open_project",
        description: "Opens the Cargo project in a folder.",
        params: &[("folder", "string", "Absolute path of the project's folder.")],
        required: &["folder"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "build",
        description: "Saves everything and builds the project with cargo (the build configuration chosen in the IDE); with run, runs it after a good build. Answers when the build ends, with the errors and warnings.",
        params: &[("run", "boolean", "Run the program when it built.")],
        required: &[],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "stop",
        description: "Stops the running build or program.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "get_diagnostics",
        description: "rust-analyzer's errors and warnings for the project, and the last build's messages.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "get_output",
        description: "What the running (or last) program printed.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "get_form",
        description: "The form being designed, as .rfm text (Delphi DFM style: objects, properties, events naming handlers), and its file.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "set_form",
        description: "Replaces the designed form with .rfm text (undoable in the designer). Event properties name handler methods; build adds their stubs to the unit.",
        params: &[("rfm", "string", "The complete form text.")],
        required: &["rfm"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "designer_command",
        description: "A designer command: new <Class> [x y] | select <Name> | set <Prop> <value> | rename <Name> | move dx dy | size w h | delete | undo | redo | align lefts|tops|rights|bottoms | handler <Event> | tree | props | events | rfm. Answers with the IDE's status.",
        params: &[("command", "string", "The command line.")],
        required: &["command"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "get_class_model",
        description: "The project's code model, read from the source (as the UML diagrams show it): without arguments its modules and their dependencies (cycles marked); with module, that module's types; with type, that type: kind, generics, derives, fields, variants, methods, trait implementations, relations (composition, aggregation, association, realization) with roles and multiplicities, and where each is (path:line).",
        params: &[
            (
                "module",
                "string",
                "A module path as the module list gives it (crate::a::b).",
            ),
            ("type", "string", "A type's name or full id."),
        ],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "ccl_reference",
        description: "CCL (the GUI library of Final Forge's form designer) reference: topic guide explains how to write a GUI program (the .rfm syntax, the unit's handlers) with a cheat sheet of the calls most forms need (text, grids, lists, messages, input, file dialogs, timers, menus, app state); topic set to a component class (StringGrid, Edit, ComboBox, SaveDialog...) lists its .rfm properties with defaults, its events and its method names (in an OCaml project the bindings' functions with their labeled arguments, otherwise Rust methods); add methods for the signatures of just those (a name that is an event or property is reported as such). The guide is in the project's language. Read the guide before writing a GUI program; use this instead of searching CCL's source.",
        params: &[
            ("topic", "string", "guide, or a component class name."),
            (
                "methods",
                "string",
                "Optional, with a class topic: method names (comma separated) or a prefix such as set_, for their full signatures.",
            ),
        ],
        required: &["topic"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "list_component_classes",
        description: "The component classes on the palette, by page.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "list_ide_commands",
        description: "Every menu command of the IDE with its key.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "get_installer_settings",
        description: "The project's installer settings (Project > Deployment) as TOML, the defaults the empty ones take from the project (name, version, publisher, package...), problems, and for each output (inno: Windows setup, msi, zip, deb, rpm, app-image, apk) whether it can be made here and how.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "set_installer_settings",
        description: "Changes the project's installer settings: a JSON object merged into them, keys as in the TOML (app-name, version, publisher, website, description, icon, icon-png, license-file, install-dir, start-menu, desktop-shortcut, run-after-install, scope: per-user|per-machine|ask, architecture: x64|arm64|x86, targets: [inno, msi, zip, deb, rpm, app-image, apk], files: [{source, dest}], associations: [{extension, description, mime-type}], signing: {windows, linux} with {file}, build: {windows, linux, windows-output, linux-output}, windows: {app-guid, gtk-runtime}, linux: {package-name, maintainer, categories, section, depends: {deb, rpm, apk}, no-default-depends, desktop-entry, terminal, appstream, wsl-distro, apk-rust-target}). Saved in the project (Cargo.toml's [package.metadata.rust-studio.installer], pyproject.toml, or rust-studio-installer.toml) when valid; answers with the problems.",
        params: &[("settings", "object", "The keys to change.")],
        required: &["settings"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "build_installer",
        description: "Builds the project's installers (release build first; the Linux ones in WSL on Windows). Answers when done with each output's path and size, failures and skipped outputs (missing tools and how to get them).",
        params: &[(
            "targets",
            "string",
            "Outputs separated by commas (inno, msi, zip, deb, rpm, app-image, apk); default: the settings' targets.",
        )],
        required: &[],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "run_ide_command",
        description: "Runs a menu command by its name as list_ide_commands gives it (\"File: Save All\").",
        params: &[("name", "string", "The command's name.")],
        required: &["name"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "run_tests",
        description: "Runs the project's tests in the Test Explorer (all, or those whose name contains filter) and answers when they end: counts, and each failure's message and output.",
        params: &[(
            "filter",
            "string",
            "Run only the tests whose full name contains this.",
        )],
        required: &[],
        changes: true,
        feature: "tests",
    },
    ToolDef {
        name: "test_results",
        description: "The Test Explorer's latest results: counts, and each failed test's message, location and output.",
        params: &[],
        required: &[],
        changes: false,
        feature: "tests",
    },
    ToolDef {
        name: "debug_set_breakpoint",
        description: "Sets (or with remove, clears) a breakpoint in the debugger at a line of a file.",
        params: &[
            ("path", "string", "The file, relative to the project."),
            ("line", "integer", "1-based line."),
            ("remove", "boolean", "Clear it instead."),
        ],
        required: &["path", "line"],
        changes: false,
        feature: "debug",
    },
    ToolDef {
        name: "debug_evaluate",
        description: "Evaluates an expression in the paused program's selected stack frame (debugging must be paused at a breakpoint).",
        params: &[(
            "expression",
            "string",
            "The expression (a variable, a field, a call the debugger allows).",
        )],
        required: &["expression"],
        changes: false,
        feature: "debug",
    },
    ToolDef {
        name: "debug_stack",
        description: "The debugger's state: running or paused (and why), the paused thread's call stack with file:line, and the breakpoints.",
        params: &[],
        required: &[],
        changes: false,
        feature: "debug",
    },
    ToolDef {
        name: "git_status",
        description: "The repository's branch, and its staged, unstaged, untracked and conflicted files.",
        params: &[],
        required: &[],
        changes: false,
        feature: "scm",
    },
    ToolDef {
        name: "git_diff",
        description: "The uncommitted changes as a unified diff (unstaged by default; staged with staged), of one file or all.",
        params: &[
            ("path", "string", "One file, relative to the project."),
            ("staged", "boolean", "The staged changes instead."),
        ],
        required: &[],
        changes: false,
        feature: "scm",
    },
    ToolDef {
        name: "git_commit",
        description: "Commits the staged changes (with all, stages every change first) with a message. Asks the user first.",
        params: &[
            ("message", "string", "The commit message."),
            ("all", "boolean", "Stage all changes (git add -A) first."),
        ],
        required: &["message"],
        changes: true,
        feature: "scm",
    },
    ToolDef {
        name: "lsp_definition",
        description: "Where a symbol is defined, from the language server: give the file and line and either the column or the symbol's name on that line.",
        params: &[
            ("path", "string", "The file, relative to the project."),
            ("line", "integer", "1-based line."),
            ("column", "integer", "1-based column."),
            (
                "symbol",
                "string",
                "The symbol's name on that line (instead of column).",
            ),
        ],
        required: &["path", "line"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "lsp_references",
        description: "Every reference to a symbol in the project, from the language server (path:line: text).",
        params: &[
            ("path", "string", "The file, relative to the project."),
            ("line", "integer", "1-based line."),
            ("column", "integer", "1-based column."),
            (
                "symbol",
                "string",
                "The symbol's name on that line (instead of column).",
            ),
        ],
        required: &["path", "line"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "lsp_hover",
        description: "The language server's hover for a symbol: its type or signature and documentation.",
        params: &[
            ("path", "string", "The file, relative to the project."),
            ("line", "integer", "1-based line."),
            ("column", "integer", "1-based column."),
            (
                "symbol",
                "string",
                "The symbol's name on that line (instead of column).",
            ),
        ],
        required: &["path", "line"],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "lsp_rename",
        description: "Renames a symbol everywhere through the language server. Without apply, previews the edits; with apply, makes them (asks the user first; undoable in each editor).",
        params: &[
            ("path", "string", "The file, relative to the project."),
            ("line", "integer", "1-based line."),
            ("column", "integer", "1-based column."),
            (
                "symbol",
                "string",
                "The symbol's name on that line (instead of column).",
            ),
            ("new_name", "string", "The new name."),
            (
                "apply",
                "boolean",
                "Make the edits (default: preview only).",
            ),
        ],
        required: &["path", "line", "new_name"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "terminal_run",
        description: "Runs a shell command in the project folder (PowerShell on Windows, sh elsewhere) and answers with its exit code and output. Asks the user first.",
        params: &[
            ("command", "string", "The command line."),
            (
                "timeout_seconds",
                "integer",
                "Stop it after this long (default 120, at most 600).",
            ),
        ],
        required: &["command"],
        changes: true,
        feature: "terminal",
    },
    ToolDef {
        name: "run_clippy",
        description: "Runs the project's linter (cargo clippy for Rust, nim check, zig build check) and answers with its warnings and errors.",
        params: &[],
        required: &[],
        changes: true,
        feature: "lint",
    },
    ToolDef {
        name: "list_todos",
        description: "The TODO comments (TODO, FIXME, HACK, XXX, BUG, NOTE... in comments only, not strings) of the project: path, line, column, tag, author, priority and message, sorted by file and line. Reads the TODO window's index, which includes the unsaved text of open editors.",
        params: &[
            (
                "scope",
                "string",
                "file (the active file) | open (the open files) | project (default) | workspace.",
            ),
            (
                "tags",
                "string",
                "Only these tags, comma separated (TODO,FIXME).",
            ),
            ("file", "string", "Only files whose path contains this."),
        ],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "list_tasks",
        description: "The project's tasks (Tasks window): id, title, notes, status, active flag, due date, time spent and the files of the task's context.",
        params: &[("status", "string", "open (default) | done | all.")],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "create_task",
        description: "Adds a task to the project's Tasks list (it is not activated).",
        params: &[
            ("title", "string", "The task's title."),
            ("notes", "string", "Notes."),
            ("due", "string", "Due date, YYYY-MM-DD."),
        ],
        required: &["title"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "deps_list",
        description: "The project's dependencies from its manifest (Cargo.toml, .nimble, build.zig.zon, pyproject.toml, pixi.toml): name, version requirement, kind and features.",
        params: &[],
        required: &[],
        changes: false,
        feature: "deps",
    },
    ToolDef {
        name: "list_commands",
        description: "Every IDE command (each menu item and palette command): id, name (menu path: caption), key, checked, enabled, whether it only shows things. Filter by a word. run_command runs one.",
        params: &[(
            "filter",
            "string",
            "Only commands whose id or name contains this (case-insensitive).",
        )],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "run_command",
        description: "Runs an IDE command exactly as its menu item does (id or name from list_commands). Answers with the IDE's status text. A command may open a modal dialog: the call then answers 'IDE is waiting on dialog ...'; use get_dialog and answer_dialog.",
        params: &[
            (
                "id",
                "string",
                "The command's id (Debug.StepOver, Save, ...).",
            ),
            (
                "name",
                "string",
                "Or its name (File: Save All) or a unique part of it.",
            ),
            (
                "dry_run",
                "boolean",
                "Only check that the command exists and is enabled.",
            ),
        ],
        required: &[],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "list_templates",
        description: "The New Items project templates (key, title, description) for new_project; filter by a word such as a language (python, nim, zig, craw, cpp...).",
        params: &[(
            "filter",
            "string",
            "Only templates whose key, title or description contains this.",
        )],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "get_selection",
        description: "The active editor's caret, selections (several with multiple cursors) and selected text.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "debug_control",
        description: "Controls the debugger: start, continue, pause, stop, restart, step_over, step_into, step_out, run_to_cursor. debug_stack shows the result.",
        params: &[(
            "action",
            "string",
            "start | continue | pause | stop | restart | step_over | step_into | step_out | run_to_cursor",
        )],
        required: &["action"],
        changes: true,
        feature: "debug",
    },
    ToolDef {
        name: "get_ui_tree",
        description: "The accessibility tree of the IDE window (or the open dialog): every visible control with a stable id, role, name, value, states and bounds. The universal view of the UI: use ids with ui_click and ui_type.",
        params: &[
            (
                "root",
                "string",
                "window (default; the dialog when one is open) | main | dialog | an element id.",
            ),
            ("depth", "integer", "How deep (default 40)."),
            (
                "max_nodes",
                "integer",
                "At most this many nodes (default 1500).",
            ),
            (
                "interactive_only",
                "boolean",
                "Leave out plain containers and labels.",
            ),
        ],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "screenshot",
        description: "A PNG of the IDE window, the open dialog, or one element (coordinates in it are those ui_click x,y take).",
        params: &[(
            "root",
            "string",
            "window (default) | main | dialog | an element id from get_ui_tree.",
        )],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "ui_click",
        description: "Clicks a control by element id (get_ui_tree), or at x,y in the window (as in screenshot). The universal fallback when no tool or command does what a user can click.",
        params: &[
            ("id", "string", "Element id from get_ui_tree."),
            ("x", "integer", "Window x, when no id."),
            ("y", "integer", "Window y, when no id."),
            (
                "button",
                "string",
                "left (default) or right (context menu).",
            ),
            ("double", "boolean", "Double-click."),
        ],
        required: &[],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "ui_type",
        description: "Types text into the focused control, or into element id (focused first); with replace, sets the field's whole value.",
        params: &[
            ("text", "string", "The text."),
            ("id", "string", "Element id from get_ui_tree."),
            ("replace", "boolean", "Set the value instead of typing."),
        ],
        required: &["text"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "ui_key",
        description: "Presses a key or shortcut (Ctrl+S, Shift+Ctrl+B, F5, Escape, Return, Tab, Down) in the window.",
        params: &[("key", "string", "The key.")],
        required: &["key"],
        changes: true,
        feature: "",
    },
    ToolDef {
        name: "get_dialog",
        description: "The open modal dialog, if any: title, message, buttons, fields, options. A command or click that opens one leaves the IDE waiting on it.",
        params: &[],
        required: &[],
        changes: false,
        feature: "",
    },
    ToolDef {
        name: "answer_dialog",
        description: "Answers the open modal dialog: type text into its input field and/or press a button (by its name, 'OK', 'Yes', 'Cancel'...).",
        params: &[
            ("button", "string", "The button to press."),
            ("text", "string", "Text for the dialog's input field."),
            (
                "field",
                "string",
                "Which field, by (part of) its name, when several.",
            ),
        ],
        required: &[],
        changes: true,
        feature: "",
    },
];

/// Every tool as OpenAI function definitions.
pub fn openai_tools() -> Vec<Value> {
    TOOLS
        .iter()
        .filter(|t| !super::mcp_tools::APP_TOOLS.contains(&t.name))
        .map(openai_def)
        .collect()
}

/// Every tool as MCP `tools/list` entries.
pub fn mcp_tools() -> Vec<Value> {
    TOOLS.iter().map(mcp_def).collect()
}

pub fn openai_def(t: &ToolDef) -> Value {
    json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": schema(t) } })
}

pub fn mcp_def(t: &ToolDef) -> Value {
    use super::mcp_tools::{Class, class_of, idempotent, title_of};
    let class = class_of(t.name);
    let title = title_of(t.name);
    let mut v = json!({
        "name": t.name, "title": title, "description": t.description, "inputSchema": schema(t),
        "annotations": { "title": title, "readOnlyHint": class == Class::Read, "destructiveHint": matches!(class, Class::Destructive | Class::External), "idempotentHint": idempotent(t.name), "openWorldHint": class == Class::External },
    });
    if super::mcp_tools::STRUCTURED.contains(&t.name) {
        v["outputSchema"] = json!({ "type": "object" });
    }
    v
}

pub fn has_feature(t: &ToolDef, features: &[&str]) -> bool {
    t.feature.is_empty() || features.contains(&t.feature)
}

/// The tools of an IDE with the features `features` (their ids), as
/// OpenAI function definitions.
pub fn openai_tools_for(features: &[&str]) -> Vec<Value> {
    TOOLS
        .iter()
        .filter(|t| has_feature(t, features) && !super::mcp_tools::APP_TOOLS.contains(&t.name))
        .map(openai_def)
        .collect()
}

/// The tools of an IDE with the features `features`, as MCP entries.
pub fn mcp_tools_for(features: &[&str]) -> Vec<Value> {
    TOOLS
        .iter()
        .filter(|t| has_feature(t, features))
        .map(mcp_def)
        .collect()
}

/// The names of every tool.
pub fn tool_names() -> Vec<&'static str> {
    TOOLS.iter().map(|t| t.name).collect()
}

/// Whether the tool changes things (the assistant asks first unless
/// auto-approve is on).
pub fn tool_changes(name: &str) -> bool {
    TOOLS
        .iter()
        .find(|t| t.name == name)
        .is_none_or(|t| t.changes)
}

/// The arguments a model sent, checked before the tool runs: an object
/// with every required parameter and no unknown one, of the right type (a
/// number or boolean sent as a string is fine).  The error says what to send.
pub fn check_args(name: &str, args: &Value) -> Result<(), String> {
    let Some(t) = TOOLS.iter().find(|t| t.name == name) else {
        return Err(format!(
            "no tool {name}; the tools are: {}",
            tool_names().join(", ")
        ));
    };
    let expect = || {
        t.params
            .iter()
            .map(|(n, ty, _)| {
                format!(
                    "{n} ({ty}{})",
                    if t.required.contains(n) {
                        ", required"
                    } else {
                        ""
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let Some(o) = args.as_object() else {
        let what = match args {
            Value::String(s) => match serde_json::from_str::<Value>(s) {
                Err(e) => format!("not valid JSON ({e})"),
                Ok(_) => "a string, not an object".into(),
            },
            _ => "not a JSON object".into(),
        };
        return Err(format!(
            "the arguments of {name} were {what}; send one JSON object with: {}",
            expect()
        ));
    };
    if let Some(bad) = o.get("_invalid_json").and_then(Value::as_str) {
        return Err(format!(
            "the arguments of {name} were not valid JSON ({}...); send one JSON object with: {}",
            bad.chars().take(80).collect::<String>(),
            expect()
        ));
    }
    let missing: Vec<&str> = t
        .required
        .iter()
        .copied()
        .filter(|r| o.get(*r).is_none_or(Value::is_null))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "{name} needs {} (missing: {}); its parameters: {}",
            t.required.join(", "),
            missing.join(", "),
            expect()
        ));
    }
    let takes_root = ROOT_TOOLS.contains(&t.name);
    let unknown: Vec<&str> = o
        .iter()
        .filter(|(k, v)| {
            !v.is_null() && !(takes_root && *k == "root") && !t.params.iter().any(|(n, ..)| n == k)
        })
        .map(|(k, _)| k.as_str())
        .collect();
    if !unknown.is_empty() {
        let root = if unknown.contains(&"root") {
            " (it acts in the active root of the workspace)"
        } else {
            ""
        };
        let takes = match expect() {
            p if p.is_empty() => "none".to_string(),
            p => p,
        };
        return Err(format!(
            "{name} does not take {}{root}; its parameters: {takes}",
            unknown.join(", ")
        ));
    }
    for (n, ty, _) in t.params {
        let Some(v) = o.get(*n).filter(|v| !v.is_null()) else {
            continue;
        };
        let ok = match *ty {
            "string" => v.is_string(),
            "integer" => {
                v.is_i64()
                    || v.is_u64()
                    || v.as_str().is_some_and(|s| s.trim().parse::<i64>().is_ok())
            }
            "boolean" => v.is_boolean() || v.as_str().is_some_and(|s| s == "true" || s == "false"),
            _ => true,
        };
        if !ok {
            return Err(format!("{name}'s {n} must be a {ty}, not {v}"));
        }
    }
    Ok(())
}

/// The tools that take paths: they also take an optional `root`.
const ROOT_TOOLS: &[&str] = &[
    "list_files",
    "read_file",
    "write_file",
    "edit_file",
    "delete_path",
    "rename_path",
    "open_file",
    "search",
    "build",
];

pub fn schema(t: &ToolDef) -> Value {
    let mut props = serde_json::Map::new();
    for (n, ty, d) in t.params {
        props.insert(n.to_string(), json!({ "type": ty, "description": d }));
    }
    if ROOT_TOOLS.contains(&t.name) {
        props.insert("root".into(), json!({ "type": "string", "description": "Which root of the workspace to act on: its name or path (see list_workspace_roots). Default: the active root. list_files and search also take * for every root." }));
    }
    json!({ "type": "object", "properties": props, "required": t.required })
}

pub fn arg_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing the string argument {key}"))
}

pub fn arg_bool(args: &Value, key: &str) -> bool {
    args.get(key)
        .and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s == "true")))
        .unwrap_or(false)
}

pub fn arg_usize(args: &Value, key: &str) -> Option<usize> {
    args.get(key)
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .map(|n| n as usize)
}

/// `p` without `.` and `..` (lexically).
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            PathPart::CurDir => {}
            PathPart::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// `p` without `base` at its front (component by component; ignoring case on Windows), or `None`.
fn strip_prefix_folded(p: &Path, base: &Path) -> Option<PathBuf> {
    if !cfg!(windows) {
        return p.strip_prefix(base).ok().map(Path::to_path_buf);
    }
    let fold = |c: PathPart<'_>| c.as_os_str().to_string_lossy().to_lowercase();
    let mut rest = p.components();
    for b in base.components() {
        if fold(rest.next()?) != fold(b) {
            return None;
        }
    }
    Some(rest.as_path().to_path_buf())
}

/// A tool's `path` (relative to the project `root`, or absolute) made
/// absolute, when it stays inside the project with every link (symbolic
/// link, junction) on its way followed: the part of it that exists is
/// resolved and must lie under the resolved root (what does not exist yet,
/// a file to create, can be no link).  A link that leads out, or nowhere
/// (a dangling one), is refused.
pub fn confine(root: &Path, path: &str) -> Result<PathBuf, String> {
    let outside = || format!("{path} is outside the project ({})", root.display());
    let p = Path::new(path.trim());
    let full = normalize(&if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    });
    // Windows compares names without regard to case (`c:\proj` is `C:\Proj`): the check folds case
    // there, and the path goes on in the root's own spelling so later `same_path` checks agree.
    let nroot = normalize(root);
    let Some(rel) = strip_prefix_folded(&full, &nroot) else {
        return Err(outside());
    };
    let full = nroot.join(rel);
    let real_root = std::fs::canonicalize(root).map_err(|e| super::io_message("open", root, &e))?;
    let mut existing = full.as_path();
    loop {
        match std::fs::symlink_metadata(existing) {
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                existing = existing.parent().ok_or_else(outside)?
            }
            Err(e) => return Err(format!("{path}: {e}")),
        }
    }
    match std::fs::canonicalize(existing) {
        Ok(real) if real.starts_with(&real_root) => Ok(full),
        _ => Err(outside()),
    }
}

/// A palette command name without its key suffix (`  (Ctrl+S)`), trimmed and lowercased.
pub fn palette_base_name(name: &str) -> String {
    name.to_lowercase()
        .split("  (")
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Whether `path` (absolute, inside `root`) is a file that runs code or steers the agent
/// when it is made: repository hooks, tool configuration, build scripts, the instruction
/// files (MCP-12).  Such files are never made without a question; a manifest that exists
/// already (`Cargo.toml`) is edited like any other file.
pub fn sensitive_new_path(root: &Path, path: &Path) -> bool {
    use crate::workflow::trust::{RunsCode, runs_code};
    let rel = path
        .strip_prefix(normalize(root))
        .or_else(|_| path.strip_prefix(root))
        .unwrap_or(path);
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let tool_folder = parts.iter().any(|c| {
        matches!(
            c.as_str(),
            ".git" | ".forge" | ".cargo" | ".vscode" | ".github" | ".idea"
        )
    });
    let name = parts.last().map_or("", String::as_str);
    tool_folder
        || matches!(name, "agents.md" | "claude.md")
        || [".bat", ".cmd", ".ps1", ".sh"]
            .iter()
            .any(|e| name.ends_with(e))
        || match runs_code(rel) {
            Some(RunsCode::Script) => true,
            Some(RunsCode::Manifest) => !path.is_file(),
            None => false,
        }
}

/// Whether `path` (absolute, inside `root`) is in the repository's own `.git` folder.
pub fn in_git_dir(root: &Path, path: &Path) -> bool {
    let rel = path
        .strip_prefix(normalize(root))
        .or_else(|_| path.strip_prefix(root))
        .unwrap_or(path);
    rel.components()
        .next()
        .is_some_and(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(".git"))
}

impl Ide {
    /// The palette command a `run_ide_command` name means (its key suffix `  (Ctrl+S)` is
    /// ignored): what the tool runs and what the decision to ask looks at (MCP-01).
    pub fn resolve_palette_command(&self, name: &str) -> Option<IdeCommand> {
        let want = palette_base_name(name);
        self.palette_commands
            .iter()
            .find(|(n, _)| palette_base_name(n) == want)
            .map(|(_, c)| *c)
    }

    /// The root a call's `root` argument names (`None`: no such argument), or why it is no root.
    pub fn tool_root_of(&self, args: &Value) -> Result<Option<PathBuf>, String> {
        match args
            .get("root")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty() && *r != "*")
        {
            Some(r) => self.resolve_root_arg(r).map(Some),
            None => Ok(None),
        }
    }

    /// The folder the running call acts in: the one [`Ide::call_tool_guarded`] checked, else the
    /// active project.
    pub fn tool_dir(&self) -> Option<PathBuf> {
        self.tool_root.clone().or_else(|| self.project_root.clone())
    }

    /// A tool's path: inside the project ([`confine`]).
    pub fn tool_path(&self, path: &str) -> Result<PathBuf, String> {
        let root = self
            .tool_dir()
            .ok_or("no project is open: new_project or open_project first")?;
        confine(&root, path)
    }

    /// The text of `path` as the IDE has it (an open tab's, else the disk's).
    pub fn tool_text(&self, app: &App, path: &Path) -> Result<String, String> {
        if let Some(i) = self.doc_index(path) {
            return Ok(app[self.docs[i].editor].text());
        }
        std::fs::read_to_string(path).map_err(|e| super::io_message("read", path, &e))
    }

    /// The text of the form being designed when `path` is its file, as the
    /// designer has it (what `get_form` shows: it can be ahead of the
    /// disk's); `None` for any other file.
    pub fn designed_form_text(&self, app: &mut App, path: &Path) -> Option<String> {
        let file = self
            .design_root
            .filter(|_| !self.form_closed)
            .and_then(|_| {
                self.with_surface(app, |_, s| s.designer.file_name.clone())
                    .flatten()
            })?;
        if !crate::designer::workspace::same_path(Path::new(&file), path) {
            return None;
        }
        self.with_surface(app, |app, s| s.snapshot(app))
    }

    /// Replaces the designed form with `.rfm` text (one undoable step).
    fn apply_form_text(&mut self, app: &mut App, text: &str) -> Result<(), String> {
        let r = self.with_surface(app, |app, s| {
            s.checkpoint(app);
            let r = s.restore(app, text).map(|_| ());
            if r.is_err() {
                s.drop_checkpoint();
            }
            r
        });
        self.rfm_shown = None;
        self.refresh(app);
        self.refresh_rfm_page(app);
        match r {
            Some(Ok(())) => Ok(()),
            Some(Err(e)) => Err(format!("the form text does not load: {e}")),
            None => Err("no designer".into()),
        }
    }

    /// `edit_file` / `write_file` on a `.rfm`: the form is loaded in the
    /// designer when it is not, gets the text, and is saved.
    fn tool_set_form_file(&mut self, app: &mut App, path: &Path, text: &str) -> Result<(), String> {
        if self.designed_form_text(app, path).is_none() {
            let focus = app.focused();
            let opened = self.open_file(app, path, None);
            if let Some(f) = focus.filter(|f| app.exists(*f)) {
                app.set_focus(f);
            }
            if !opened || self.designed_form_text(app, path).is_none() {
                return Err(format!(
                    "{} could not be opened in the designer (its text may not parse): fix it with set_form after get_form",
                    path.display()
                ));
            }
        }
        self.apply_form_text(app, text)?;
        if !self.save(app, &path.to_string_lossy()) {
            return Err(format!("could not save {}", path.display()));
        }
        Ok(())
    }

    /// Puts `text` in the file through its editor tab (opened when it is
    /// not), as one undoable edit, and saves it.
    pub fn tool_set_text(&mut self, app: &mut App, path: &Path, text: &str) -> Result<(), String> {
        // A form has no text tab (the designer owns it): the text goes in as set_form does.
        if super::rfm_edit::is_rfm(path) {
            return self.tool_set_form_file(app, path, text);
        }
        if self.doc_index(path).is_none() {
            let focus = app.focused();
            if !self.open_file(app, path, None) {
                return Err(format!("could not open {}", path.display()));
            }
            if let Some(f) = focus {
                app.set_focus(f);
            }
        }
        let i = self.doc_index(path).ok_or("the file did not open")?;
        let editor = self.docs[i].editor;
        app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, ed| {
            code::replace_text_undoably(ed, app, text)
        });
        if !self.save_doc(app, i) {
            return Err(format!("could not save {}", path.display()));
        }
        Ok(())
    }

    /// Runs tool `name` with `args`; `reply` gets the answer (now, or when
    /// a build ends).
    pub fn call_tool(&mut self, app: &mut App, name: &str, args: &Value, reply: ToolReply) {
        if let Err(e) = check_args(name, args) {
            reply(app, Err(e));
            return;
        }
        // The optional `root`: the call acts on that root of the workspace (a build makes it the active one).
        if let Some(r) = args
            .get("root")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty() && *r != "*")
        {
            match self.resolve_root_arg(r) {
                Ok(dir) if name == "build" => {
                    self.set_active_root(app, &dir);
                }
                Ok(dir) => {
                    let before = self.tool_root.replace(dir);
                    self.call_tool_inner(app, name, args, reply);
                    self.tool_root = before;
                    return;
                }
                Err(e) => return reply(app, Err(e)),
            }
        }
        self.call_tool_inner(app, name, args, reply);
    }

    pub fn call_tool_inner(&mut self, app: &mut App, name: &str, args: &Value, reply: ToolReply) {
        if super::mcp_tools::APP_TOOLS.contains(&name) {
            reply(
                app,
                Err(format!(
                    "{name} drives the IDE window and is for MCP agents (it needs no project)"
                )),
            );
            return;
        }
        if name == "build" {
            self.tool_build(app, arg_bool(args, "run"), reply);
            return;
        }
        if name == "build_installer" {
            self.tool_build_installer(app, args, reply);
            return;
        }
        // The tools of the features (tests, debugger, git, language
        // server, terminal, lint, dependencies): `features/assistant/`.
        if TOOLS
            .iter()
            .any(|t| t.name == name && (!t.feature.is_empty() || t.name.starts_with("lsp_")))
        {
            self.call_feature_tool(app, name, args, reply);
            return;
        }
        // A walk or search of the whole project runs on a worker: the window stays alive meanwhile.
        if matches!(name, "list_files" | "search") {
            let job = if name == "search" {
                self.search_job(app, args)
            } else {
                self.list_files_job(args)
            };
            match job {
                Ok(job) => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(job());
                    });
                    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    self.wait_tool(reply, super::assistant_ui::WaitKind::Process(rx, flag), 120);
                }
                Err(e) => reply(app, Err(e)),
            }
            return;
        }
        let r = self.call_tool_now(app, name, args);
        reply(app, r);
    }

    /// `list_files`: what it needs is read here (cheap); the returned job walks the files and may run on any thread.
    fn list_files_job(
        &self,
        args: &Value,
    ) -> Result<Box<dyn FnOnce() -> Result<String, String> + Send>, String> {
        let none = |files: Vec<String>| {
            if files.is_empty() {
                "(no files)".to_string()
            } else {
                files.join("\n")
            }
        };
        if args.get("root").and_then(Value::as_str) == Some("*") && self.workspace.is_multi() {
            // Every root, each file as `root name/relative path`.
            let roots: Vec<(PathBuf, String)> = self
                .workspace
                .roots
                .iter()
                .filter(|r| !r.is_missing())
                .map(|r| (r.path.clone(), r.display_name()))
                .collect();
            return Ok(Box::new(move || {
                let files: Vec<String> = roots
                    .iter()
                    .flat_map(|(path, name)| {
                        crate::designer::workspace::project_files(path)
                            .into_iter()
                            .map(move |f| {
                                format!(
                                    "{name}/{}",
                                    crate::designer::workspace::relative(path, &f)
                                        .replace('\\', "/")
                                )
                            })
                    })
                    .collect();
                Ok(none(files))
            }));
        }
        let root = self
            .tool_root
            .clone()
            .or_else(|| self.project_root.clone())
            .ok_or("no project is open")?;
        let dir = match args
            .get("dir")
            .and_then(Value::as_str)
            .filter(|d| !d.is_empty())
        {
            Some(d) => self.tool_path(d)?,
            None => root.clone(),
        };
        Ok(Box::new(move || {
            Ok(none(
                crate::designer::workspace::project_files(&dir)
                    .iter()
                    .map(|f| crate::designer::workspace::relative(&root, f).replace('\\', "/"))
                    .collect(),
            ))
        }))
    }

    /// `search`: the query and the open documents' text are read here; the returned job reads the files and may run on any thread.
    fn search_job(
        &self,
        app: &App,
        args: &Value,
    ) -> Result<Box<dyn FnOnce() -> Result<String, String> + Send>, String> {
        let all =
            args.get("root").and_then(Value::as_str) == Some("*") && self.workspace.is_multi();
        let roots: Vec<(PathBuf, Option<String>)> = if all {
            self.workspace
                .roots
                .iter()
                .filter(|r| !r.is_missing())
                .map(|r| (r.path.clone(), Some(r.display_name())))
                .collect()
        } else {
            vec![(
                self.tool_root
                    .clone()
                    .or_else(|| self.project_root.clone())
                    .ok_or("no project is open")?,
                None,
            )]
        };
        let opts = crate::designer::workspace::FindOptions {
            match_case: arg_bool(args, "match_case"),
            whole_word: false,
            regex: arg_bool(args, "regex"),
            ..Default::default()
        };
        let re = crate::designer::workspace::search_regex(arg_str(args, "query")?, opts)?;
        let open: Vec<(PathBuf, String)> = self
            .docs
            .iter()
            .map(|d| (d.path.clone(), app[d.editor].text()))
            .collect();
        Ok(Box::new(move || {
            let mut lines: Vec<String> = Vec::new();
            for (root, name) in &roots {
                let hits = crate::designer::workspace::find_in_files(
                    root,
                    &re,
                    200usize.saturating_sub(lines.len()),
                    &|p| open.iter().find(|(q, _)| q == p).map(|(_, t)| t.clone()),
                );
                lines.extend(hits.iter().map(|h| {
                    let rel =
                        crate::designer::workspace::relative(root, &h.path).replace('\\', "/");
                    format!(
                        "{}:{}: {}",
                        name.as_ref().map_or(rel.clone(), |n| format!("{n}/{rel}")),
                        h.line,
                        h.line_text.trim()
                    )
                }));
            }
            Ok(if lines.is_empty() {
                "No matches.".into()
            } else {
                lines.join("\n")
            })
        }))
    }

    pub fn call_tool_now(
        &mut self,
        app: &mut App,
        name: &str,
        args: &Value,
    ) -> Result<String, String> {
        match name {
            "get_ide_state" => Ok(self.tool_state(app)),
            "list_workspace_roots" => Ok(self.tool_roots()),
            "list_files" => self.list_files_job(args)?(),
            "read_file" => {
                let path = self.tool_path(arg_str(args, "path")?)?;
                // The form being designed reads as the designer has it
                // (set_form's text before it is saved).
                let text = match self.designed_form_text(app, &path) {
                    Some(t) => t,
                    None => self.tool_text(app, &path)?,
                };
                let offset = arg_usize(args, "offset").unwrap_or(1).max(1);
                let limit = arg_usize(args, "limit").unwrap_or(400).max(1);
                let lines: Vec<&str> = text.lines().collect();
                let shown: Vec<String> = lines
                    .iter()
                    .enumerate()
                    .skip(offset - 1)
                    .take(limit)
                    .map(|(i, l)| format!("{:>5}\t{l}", i + 1))
                    .collect();
                let more = if offset - 1 + limit < lines.len() {
                    format!(
                        "\n({} more lines: read on with offset {})",
                        lines.len() - (offset - 1 + limit),
                        offset + limit
                    )
                } else {
                    String::new()
                };
                Ok(format!("{}{more}", shown.join("\n")))
            }
            "write_file" => {
                let path = self.tool_path(arg_str(args, "path")?)?;
                let content = arg_str(args, "content")?.to_string();
                if path.exists() {
                    self.tool_set_text(app, &path, &content)?;
                    return Ok(format!(
                        "Wrote {} ({} lines).",
                        self.relative_to_project(&path),
                        content.lines().count()
                    ));
                }
                if let Some(d) = path.parent() {
                    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                std::fs::write(&path, &content)
                    .map_err(|e| super::io_message("write", &path, &e))?;
                let label = format!("New file {}", self.relative_to_project(&path));
                self.project_op(app, project_tree::FileOp::created(label, &path), true);
                let focus = app.focused();
                self.open_file(app, &path, None);
                if let Some(f) = focus {
                    app.set_focus(f);
                }
                Ok(format!(
                    "Created {} ({} lines).",
                    self.relative_to_project(&path),
                    content.lines().count()
                ))
            }
            "edit_file" => {
                let path = self.tool_path(arg_str(args, "path")?)?;
                let (old, new) = (arg_str(args, "old_text")?, arg_str(args, "new_text")?);
                // The form being designed is edited as the designer has it (what read_file showed), not as the disk has it.
                let text = match self.designed_form_text(app, &path) {
                    Some(t) => t,
                    None => self.tool_text(app, &path)?,
                };
                let rel = self.relative_to_project(&path);
                let done =
                    crate::ai::edits::apply(&text, old, new, arg_bool(args, "replace_all"), &rel)?;
                self.tool_set_text(app, &path, &done.text)?;
                let how = done
                    .how
                    .map(|h| format!(" (matched {h})"))
                    .unwrap_or_default();
                Ok(format!(
                    "Edited {rel} ({} replacement{}){how}.",
                    done.count,
                    if done.count > 1 { "s" } else { "" }
                ))
            }
            "delete_path" => {
                let path = self.tool_path(arg_str(args, "path")?)?;
                if !path.exists() || Some(&path) == self.project_root.as_ref() {
                    return Err(format!("{} cannot be deleted", path.display()));
                }
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let rel = self.relative_to_project(&path);
                let op = project_tree::FileOp {
                    label: format!("Delete {rel}"),
                    moves: vec![(
                        path,
                        project_tree::trash_dir()
                            .join(format!("ai-{}", std::process::id()))
                            .join(format!("{}-{name}", self.project_undo.len())),
                    )],
                };
                if self.project_op(app, op, false) {
                    Ok(format!("Deleted {rel} (undoable in the Projects tree)."))
                } else {
                    Err(self.last_message.clone())
                }
            }
            "rename_path" => {
                let (from, to) = (
                    self.tool_path(arg_str(args, "path")?)?,
                    self.tool_path(arg_str(args, "new_path")?)?,
                );
                let label = format!(
                    "Rename {} to {}",
                    self.relative_to_project(&from),
                    self.relative_to_project(&to)
                );
                if self.project_op(
                    app,
                    project_tree::FileOp {
                        label: label.clone(),
                        moves: vec![(from, to)],
                    },
                    false,
                ) {
                    Ok(format!("{label}."))
                } else {
                    Err(self.last_message.clone())
                }
            }
            "open_file" => {
                let path = self.tool_path(arg_str(args, "path")?)?;
                let at = arg_usize(args, "line").map(|l| TextPos::new(l.saturating_sub(1), 0));
                if self.open_file(app, &path, at) {
                    Ok(format!("Opened {}.", self.relative_to_project(&path)))
                } else {
                    Err(format!("could not open {}", path.display()))
                }
            }
            "search" => self.search_job(app, args)?(),
            "new_project" => {
                let t = arg_str(args, "template")?;
                let templates = project_templates();
                let kind = templates
                    .iter()
                    .find(|(n, _)| *n == t)
                    .map(|(_, k)| *k)
                    .ok_or_else(|| {
                        format!(
                            "no template {t}; templates: {}",
                            templates
                                .iter()
                                .map(|(n, _)| *n)
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    })?;
                let dir = PathBuf::from(arg_str(args, "folder")?);
                if !dir.is_absolute() {
                    return Err("folder must be an absolute path".into());
                }
                if dir.exists()
                    && std::fs::read_dir(&dir)
                        .map(|mut d| d.next().is_some())
                        .unwrap_or(false)
                    && dir.join("Cargo.toml").exists()
                {
                    return Err(format!(
                        "{} already holds a project: open_project opens it",
                        dir.display()
                    ));
                }
                std::fs::create_dir_all(&dir)
                    .map_err(|e| super::io_message("create the folder", &dir, &e))?;
                if !self.confirm_close_docs(app) {
                    return Err("the user kept the open files".into());
                }
                self.make_project(app, kind, &dir)
            }
            "open_project" => {
                let dir = PathBuf::from(arg_str(args, "folder")?);
                if !dir.is_absolute() {
                    return Err("folder must be an absolute path".into());
                }
                if self.open_project_dir(app, &dir) {
                    Ok(self.last_message.clone())
                } else {
                    Err(self.last_message.clone())
                }
            }
            "stop" => {
                self.program_reset(app);
                Ok(self.last_message.clone())
            }
            "get_diagnostics" => Ok(self.tool_diagnostics(app)),
            "list_todos" => self.tool_todos(app, args),
            "list_tasks" => self.tool_list_tasks(app, args),
            "create_task" => self.tool_create_task(app, args),
            "get_output" => {
                // The last 300 lines, without copying the whole pane.
                let text = self.output.map(|o| {
                    let all = app[o].items().as_slice();
                    all[all.len().saturating_sub(300)..].join("\n")
                });
                Ok(text
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| "(no output)".into()))
            }
            "get_form" => {
                let root = self
                    .design_root
                    .filter(|_| !self.form_closed)
                    .ok_or("no form is being designed")?;
                let file = self
                    .with_surface(app, |_, s| s.designer.file_name.clone())
                    .flatten()
                    .unwrap_or_else(|| "(not saved yet)".into());
                Ok(format!(
                    "File: {file}\n\n{}",
                    self.with_surface(app, |app, s| s.snapshot(app))
                        .unwrap_or_else(|| ccl::rfm::write(app, root))
                ))
            }
            "set_form" => {
                if self.form_closed {
                    return Err("no form is being designed".into());
                }
                let text = arg_str(args, "rfm")?.to_string();
                self.apply_form_text(app, &text)?;
                // The designer keeps what it knows and may add or drop lines (an event it names, a size it recomputes): say which, so the next call need not fetch the form to see.
                let kept = self
                    .with_surface(app, |app, s| s.snapshot(app))
                    .unwrap_or_default();
                let note = crate::ai::edits::normalization_note(&text, &kept);
                Ok(format!(
                    "The form is replaced (Edit > Undo in the designer brings the old one back).{note}"
                ))
            }
            "designer_command" => {
                if self.form_closed {
                    return Err("no form is being designed".into());
                }
                let cmd = arg_str(args, "command")?;
                Ok(self.command(app, cmd))
            }
            "list_component_classes" => {
                let pal = self
                    .palette
                    .and_then(|p| app.get::<ComponentPalette>(p))
                    .map(|p| {
                        p.categories()
                            .iter()
                            .map(|c| format!("{}: {}", c.name, c.classes.join(", ")))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                Ok(pal.join("\n"))
            }
            "get_class_model" => {
                let module = args
                    .get("module")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                let ty = args
                    .get("type")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                self.uml_tool_model(module, ty)
            }
            "ccl_reference" => self.tool_ccl_reference(
                app,
                args.get("topic").and_then(Value::as_str).unwrap_or("guide"),
                args.get("methods")
                    .and_then(Value::as_str)
                    .filter(|m| !m.trim().is_empty()),
            ),
            "get_installer_settings" => self.tool_installer_settings(app),
            "set_installer_settings" => {
                let (project, current) = self.deployment_settings(app)?;
                let patch = args.get("settings").ok_or("settings is required")?;
                let s = super::installer_ui::merge_settings(&current, patch)?;
                let problems = crate::deploy::settings::validate(&project, &s);
                let errors: Vec<String> = problems
                    .iter()
                    .filter(|p| p.error)
                    .map(|p| format!("{} > {}: {}", p.tab, p.field, p.message))
                    .collect();
                if !errors.is_empty() {
                    return Err(format!(
                        "Not saved, the settings have errors:
{}",
                        errors.join(
                            "
"
                        )
                    ));
                }
                let file = crate::deploy::settings::save(&project.dir, &project.language, &s)?;
                let warnings: Vec<String> = problems
                    .iter()
                    .map(|p| format!("{} > {}: {}", p.tab, p.field, p.message))
                    .collect();
                Ok(format!(
                    "Saved in {}.{}",
                    self.relative_to_project(&file),
                    if warnings.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "
Warnings:
{}",
                            warnings.join(
                                "
"
                            )
                        )
                    }
                ))
            }
            "list_ide_commands" => Ok(self
                .palette_commands
                .iter()
                .map(|(n, _)| n.clone())
                .collect::<Vec<_>>()
                .join("\n")),
            "run_ide_command" => {
                let given = arg_str(args, "name")?;
                let cmd = self.resolve_palette_command(given).ok_or_else(|| {
                    format!(
                        "no command {}; list_ide_commands has them",
                        palette_base_name(given)
                    )
                })?;
                self.execute(app, cmd);
                Ok(self.last_message.clone())
            }
            _ => self.call_mcp_tool(app, name, args).unwrap_or_else(|| {
                Err(format!(
                    "no tool {name}; the tools are: {}",
                    tool_names().join(", ")
                ))
            }),
        }
    }

    /// The CCL guide, or a component class's API (`methods`: the
    /// signatures of just those methods).
    pub fn tool_ccl_reference(
        &self,
        app: &App,
        topic: &str,
        methods: Option<&str>,
    ) -> Result<String, String> {
        use crate::ai::ccl_reference as rr;
        // An OCaml project gets the OCaml bindings' names and labels, not Rust's methods.
        let ocaml = self
            .project_root
            .as_ref()
            .or(self.tool_root.as_ref())
            .is_some_and(|r| r.join("dune-project").exists());
        let topic = topic.trim();
        if topic.is_empty() || topic.eq_ignore_ascii_case("guide") {
            return Ok(if ocaml { rr::OCAML_GUIDE } else { rr::GUIDE }.to_string());
        }
        let class = topic
            .strip_prefix("ccl::")
            .unwrap_or(topic)
            .rsplit("::")
            .next()
            .unwrap_or(topic);
        let (mut props, mut events) = (Vec::new(), Vec::new());
        let known = app.classes.construct(class);
        let name = known
            .as_ref()
            .map_or(class.to_string(), |c| c.class_name().to_string());
        let ccl = PathBuf::from(crate::designer::codegen::ccl_path());
        let ml_dir = ccl.join("bindings").join("ocaml").join("ccl");
        let (lang, found) = if ocaml && ml_dir.is_dir() {
            (rr::Lang::OCaml, rr::ocaml_methods_of(&ml_dir, &name))
        } else {
            (
                rr::Lang::Rust,
                rr::methods_of(&ccl.join("crates").join("ccl").join("src"), &name),
            )
        };
        if known.is_none() && found.is_empty() {
            let all: Vec<String> = self
                .palette
                .and_then(|p| app.get::<ComponentPalette>(p))
                .map(|p| {
                    p.categories()
                        .iter()
                        .flat_map(|c| c.classes.iter().cloned())
                        .collect()
                })
                .unwrap_or_default();
            let near = rr::nearest(class, &all, 6);
            let maybe = if near.is_empty() {
                String::new()
            } else {
                format!(" Similar classes: {}.", near.join(", "))
            };
            return Err(format!(
                "{topic} is not a CCL component class.{maybe} (list_component_classes lists them; topic guide explains how to write a GUI program)"
            ));
        }
        if let Some(c) = &known {
            let mut infos = Vec::new();
            c.props(&mut infos);
            // What every control has is said once, not per class.
            const COMMON: &[&str] = &[
                "Name",
                "Tag",
                "DesignInfo",
                "Left",
                "Top",
                "Width",
                "Height",
                "Align",
                "Anchors",
                "AnchorSideLeft",
                "AnchorSideTop",
                "AnchorSideRight",
                "AnchorSideBottom",
                "AutoSize",
                "BorderSpacing",
                "Constraints",
                "ChildSizing",
                "Visible",
                "Enabled",
                "Hint",
                "ShowHint",
                "ParentShowHint",
                "TabOrder",
                "TabStop",
                "Cursor",
                "HelpContext",
                "HelpKeyword",
                "HelpType",
                "DragCursor",
                "DragKind",
                "DragMode",
                "BiDiMode",
                "ParentBiDiMode",
                "DoubleBuffered",
                "ParentDoubleBuffered",
                "AccessibleName",
                "AccessibleDescription",
                "AccessibleRole",
                "OnMouseDown",
                "OnMouseUp",
                "OnMouseMove",
                "OnMouseEnter",
                "OnMouseLeave",
                "OnMouseWheel",
                "OnDragDrop",
                "OnDragOver",
                "OnEndDrag",
                "OnStartDrag",
                "OnContextPopup",
                "OnResize",
                "OnEnter",
                "OnExit",
                "OnKeyDown",
                "OnKeyUp",
                "OnKeyPress",
            ];
            for p in infos {
                if COMMON.contains(&p.name) {
                    continue;
                }
                match p.kind {
                    ccl::reflect::PropKind::Event => events.push(p.name.to_string()),
                    ccl::reflect::PropKind::Object
                    | ccl::reflect::PropKind::Collection
                    | ccl::reflect::PropKind::Picture => {
                        props.push((p.name.to_string(), String::new()))
                    }
                    _ => {
                        let d = c.get_prop(p.name).map(|v| v.to_text()).unwrap_or_default();
                        let d = if d.chars().count() > 40 {
                            String::new()
                        } else {
                            d
                        };
                        props.push((p.name.to_string(), d));
                    }
                }
            }
        }
        if let Some(m) = methods {
            let mut out = rr::details_from(&found, &name, m);
            // "No method matches" alone sent the assistant guessing names for what was an event or a property.
            if out.starts_with("No method of") {
                out.push('\n');
                out.push_str(&rr::miss_hint(&name, m, &props, &events, &found));
            }
            return Ok(out);
        }
        Ok(rr::class_api_from(&found, lang, &name, &props, &events))
    }

    /// `list_workspace_roots`: one line per root.
    pub fn tool_roots(&self) -> String {
        if self.workspace.is_empty() {
            return "(no folder is open)".into();
        }
        self.workspace
            .roots
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let langs: Vec<String> = crate::lang::project_langs::project_languages(&r.path)
                    .iter()
                    .map(|l| crate::lang::project_langs::display_name(l))
                    .collect();
                format!(
                    "{}{} | {} | {}{}",
                    r.display_name(),
                    if i == self.workspace.active {
                        " (active)"
                    } else {
                        ""
                    },
                    r.path.display(),
                    if langs.is_empty() {
                        "no project".to_string()
                    } else {
                        langs.join(", ")
                    },
                    if r.is_missing() { " | missing" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The root a tool's `root` argument names: a root's display name or its folder.
    pub fn resolve_root_arg(&self, text: &str) -> Result<PathBuf, String> {
        let t = text.trim();
        self.workspace
            .roots
            .iter()
            .find(|r| {
                r.display_name() == t
                    || crate::designer::workspace::same_path(&r.path, Path::new(t))
            })
            .map(|r| r.path.clone())
            .ok_or_else(|| {
                format!(
                    "no root {t:?}: the roots are {}",
                    self.workspace
                        .roots
                        .iter()
                        .map(|r| r.display_name())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
    }

    pub fn tool_state(&self, app: &mut App) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "Project: {}\n",
            self.project_root
                .as_ref()
                .map_or("(none)".into(), |p| p.display().to_string())
        ));
        if self.workspace.is_multi() {
            s.push_str(&format!(
                "Workspace roots (the project above is the active one):\n{}\n",
                self.tool_roots()
            ));
        }
        if self.in_scratch_project(app) {
            s.push_str("(the project is in a temporary folder: File > Save puts it elsewhere)\n");
        }
        for d in &self.docs {
            let e = &app[d.editor];
            s.push_str(&format!(
                "Open: {}{}\n",
                d.path.display(),
                if e.modified() { " (modified)" } else { "" }
            ));
        }
        if let Some(i) = self.active_doc(app) {
            let e = &app[self.docs[i].editor];
            let c = e.caret();
            s.push_str(&format!(
                "Active file: {} at line {}, column {}\n",
                self.docs[i].path.display(),
                c.line + 1,
                c.col + 1
            ));
            let sel = e.selected_text();
            if !sel.is_empty() {
                s.push_str(&format!(
                    "Selection:\n{}\n",
                    sel.chars().take(4000).collect::<String>()
                ));
            }
        }
        match self.design_root.filter(|_| !self.form_closed) {
            Some(r) => {
                let file = self
                    .with_surface(app, |_, s| s.designer.file_name.clone())
                    .flatten()
                    .unwrap_or_else(|| "not saved".into());
                let name = app
                    .get_dyn(r)
                    .map(|c| format!("{}: {}", c.name(), c.class_name()))
                    .unwrap_or_default();
                s.push_str(&format!("Designing: {name} ({file})\n"));
            }
            None => s.push_str("Designing: no form\n"),
        }
        s.push_str(&format!("Build configuration: {}\n", self.build_profile()));
        s.push_str(&format!(
            "Building: {}; program running: {}\n",
            self.building,
            self.run_job.as_ref().is_some_and(|j| j.is_running())
        ));
        s.push_str(&self.state_extra(app));
        s
    }

    pub fn tool_diagnostics(&self, app: &App) -> String {
        let mut out = Vec::new();
        for m in self.build_messages.iter().flatten() {
            let at = m
                .file
                .as_ref()
                .map(|f| format!("{}:{}:{}: ", self.relative_to_project(f), m.line, m.column))
                .unwrap_or_default();
            out.push(format!("[build {}] {at}{}", m.level, m.text));
        }
        if let Some(p) = self.problems {
            for l in app[p].items().iter().take(200) {
                out.push(format!("[rust-analyzer] {l}"));
            }
        }
        if out.is_empty() {
            "No errors or warnings.".into()
        } else {
            out.join("\n")
        }
    }

    /// The installer settings, their defaults and what can be made here.
    pub fn tool_installer_settings(&self, app: &mut App) -> Result<String, String> {
        let (project, s) = self.deployment_settings(app)?;
        let loc = crate::deploy::settings::location(&project.dir, &project.language);
        let toml = crate::deploy::settings::with_settings("", &[], &s)?;
        let r = crate::deploy::settings::resolve(&project, &s);
        let mut out = format!(
            "Settings ({} [{}]):
{toml}
",
            self.relative_to_project(&loc.file),
            loc.table.join(".")
        );
        out.push_str(&format!("Defaults in effect: app name {}, version {}, publisher {}, executable {}, package {}, app id {}, maintainer {}, install dir {}, website {}
", r.app_name, r.version, r.publisher, r.exe, r.package, r.app_id, r.maintainer, r.install_dir, if r.website.is_empty() { "(none)" } else { &r.website }));
        let problems = crate::deploy::settings::validate(&project, &s);
        if !problems.is_empty() {
            out.push_str(
                "Problems:
",
            );
            for p in problems {
                out.push_str(&format!(
                    "  {} {} > {}: {}
",
                    if p.error { "error" } else { "warning" },
                    p.tab,
                    p.field,
                    p.message
                ));
            }
        }
        out.push_str(
            "Outputs (WSL's tools as last found):
",
        );
        for l in crate::deploy::status_lines(
            &project,
            &s,
            &super::installer_ui::quick_environment(&s.linux.wsl_distro),
        ) {
            out.push_str(&format!(
                "  {l}
"
            ));
        }
        Ok(out)
    }

    /// The installers tool: answers when the deployment ends.
    pub fn tool_build_installer(&mut self, app: &mut App, args: &Value, reply: ToolReply) {
        let (project, s) = match self.deployment_settings(app) {
            Ok(x) => x,
            Err(e) => return reply(app, Err(e)),
        };
        let targets = match args
            .get("targets")
            .and_then(Value::as_str)
            .filter(|t| !t.trim().is_empty())
        {
            None => s.targets.clone(),
            Some(list) => {
                let mut v = Vec::new();
                for k in list.split([',', ' ']).filter(|k| !k.is_empty()) {
                    match crate::deploy::Target::from_key(k) {
                        Some(t) if !v.contains(&t) => v.push(t),
                        Some(_) => {}
                        None => {
                            return reply(
                                app,
                                Err(format!(
                                    "no output {k}: inno, msi, zip, deb, rpm, app-image, apk"
                                )),
                            );
                        }
                    }
                }
                v
            }
        };
        if targets.is_empty() {
            return reply(
                app,
                Err("no output chosen (targets, or the settings' targets)".into()),
            );
        }
        self.start_deployment(app, project, s, targets, Some(reply));
    }

    /// The build tool: answers when the build ends.
    pub fn tool_build(&mut self, app: &mut App, run: bool, reply: ToolReply) {
        if self.building {
            reply(app, Err("a build is running already".into()));
            return;
        }
        self.start_build(app, run);
        if !self.building {
            let msg = self.last_message.clone();
            reply(app, Err(format!("the build did not start: {msg}")));
            return;
        }
        self.build_waiters.push(reply);
    }

    /// The build ended: the tools waiting on it hear how.
    pub fn build_finished_for_tools(&mut self, app: &mut App, success: bool) {
        let waiters = std::mem::take(&mut self.build_waiters);
        if waiters.is_empty() {
            return;
        }
        let mut text = format!(
            "{}\n",
            if success {
                "The build succeeded."
            } else {
                "The build failed."
            }
        );
        let msgs: Vec<String> = self
            .build_messages
            .iter()
            .flatten()
            .filter(|m| m.is_error() || m.level.starts_with("warning"))
            .take(40)
            .map(|m| {
                let at = m
                    .file
                    .as_ref()
                    .map(|f| format!("{}:{}:{}: ", self.relative_to_project(f), m.line, m.column))
                    .unwrap_or_default();
                let detail = if m.is_error() && !m.detail.is_empty() {
                    format!(
                        "\n{}",
                        m.detail.lines().take(12).collect::<Vec<_>>().join("\n")
                    )
                } else {
                    String::new()
                };
                format!("{} {at}{}{detail}", m.level, m.text)
            })
            .collect();
        text.push_str(&msgs.join("\n"));
        if !success && msgs.is_empty() {
            // A failure no message names (a manifest or workspace error, a
            // linker's): the build's last lines say why.
            let tail = self.output_tail(app, 30);
            text.push_str(&format!(
                "No compiler message names a file; the build's last output lines:\n{tail}"
            ));
        }
        if success && self.run_job.is_some() {
            text.push_str(
                "\nThe program is running (get_output shows what it prints; stop ends it).",
            );
        }
        for w in waiters {
            w(
                app,
                if success {
                    Ok(text.clone())
                } else {
                    Err(text.clone())
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_run_code_or_steer_the_agent_are_sensitive() {
        // MCP-12
        let root = Path::new("/p");
        for p in [
            ".git/hooks/pre-commit",
            "build.rs",
            "crates/a/build.rs",
            ".cargo/config.toml",
            ".github/workflows/x.yml",
            "AGENTS.md",
            "claude.md",
            "scripts/run.SH",
            "Makefile",
            ".forge/assistant.md",
        ] {
            assert!(sensitive_new_path(root, &root.join(p)), "{p}");
        }
        for p in [
            "src/main.rs",
            ".gitignore",
            ".gitattributes",
            "README.md",
            "src/gitlike/mod.rs",
        ] {
            assert!(!sensitive_new_path(root, &root.join(p)), "{p}");
        }
        assert!(in_git_dir(root, &root.join(".git/config")));
        assert!(!in_git_dir(root, &root.join(".gitignore")));
    }

    // Ticket id of the original fix: xcut 14
    #[test]
    fn confine_ignores_case_only_where_the_file_system_does() {
        // The prefix check is by component; on Windows it also ignores case and goes on in the
        // root's own spelling.
        let tmp = crate::designer::ide::test_dirs::TempDir::new("confine_case");
        let base = tmp.path().to_path_buf();
        let root = base.join("Proj");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let ok = confine(&root, &root.join("src").join("a.rs").to_string_lossy()).unwrap();
        assert!(ok.starts_with(&root));
        assert!(confine(&root, &base.join("Other").join("a.rs").to_string_lossy()).is_err());
        assert!(confine(&root, "../outside.rs").is_err());
        if cfg!(windows) {
            let lower = root.to_string_lossy().to_lowercase();
            let got = confine(&root, &format!("{lower}\\src\\a.rs")).unwrap();
            assert!(got.starts_with(&root), "{}", got.display());
            assert!(confine(&root, &base.to_string_lossy().to_lowercase()).is_err());
        } else {
            let lower = root.to_string_lossy().to_lowercase();
            if lower != root.to_string_lossy() {
                assert!(confine(&root, &format!("{lower}/src/a.rs")).is_err());
            }
        }
    }

    #[test]
    fn assistant_tool_list_hides_app_only_tools_and_offers_all_others() {
        // The assistant's tool list leaves out exactly the app-only tools (those only the MCP endpoint serves).
        let offered: Vec<String> = openai_tools()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap().to_string())
            .collect();
        assert!(
            super::mcp_tools::APP_TOOLS
                .iter()
                .all(|a| !offered.iter().any(|o| o == a)),
            "an app-only tool is offered to the assistant: {offered:?}"
        );
        assert!(
            TOOLS
                .iter()
                .filter(|t| !super::mcp_tools::APP_TOOLS.contains(&t.name))
                .all(|t| offered.iter().any(|o| o == t.name))
        );
        assert_eq!(
            offered.len() + super::mcp_tools::APP_TOOLS.len(),
            TOOLS.len()
        );
    }

    #[test]
    fn every_mcp_tool_has_an_object_input_schema() {
        assert!(
            mcp_tools()
                .iter()
                .all(|t| t["inputSchema"]["type"] == "object")
        );
    }

    #[test]
    fn only_write_tools_are_marked_as_changing_files() {
        assert!(!tool_changes("read_file") && tool_changes("write_file"));
    }

    #[test]
    fn paths_normalize_lexically_without_dot_segments() {
        assert_eq!(
            normalize(Path::new("C:/p/src/../src/./a.rs")),
            PathBuf::from("C:/p/src/a.rs")
        );
    }

    /// A link to `target` at `link` (a junction on Windows, which needs no
    /// privilege): whether it could be made.
    fn link_dir(target: &Path, link: &Path) -> bool {
        #[cfg(windows)]
        {
            let mut c = std::process::Command::new("cmd");
            c.arg("/c")
                .arg("mklink")
                .arg("/J")
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            crate::workflow::hide_console(&mut c);
            c.status().is_ok_and(|s| s.success()) && link.exists()
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
    }

    #[test]
    fn tool_paths_stay_in_the_project_through_links() {
        let base = std::env::temp_dir().join(format!("rs-confine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, outside) = (base.join("project"), base.join("outside"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(outside.join("secret.txt"), "x").unwrap();

        assert_eq!(
            confine(&root, "src/main.rs").unwrap(),
            root.join("src").join("main.rs")
        );
        assert!(
            confine(&root, "src/new/deeper/file.rs").is_ok(),
            "a file to create"
        );
        assert!(confine(&root, "").is_ok());
        assert!(confine(&root, "../outside/secret.txt").is_err());
        assert!(confine(&root, &outside.join("secret.txt").display().to_string()).is_err());
        assert!(confine(&root, "src/../../outside/new.txt").is_err());

        if link_dir(&outside, &root.join("link")) {
            assert!(confine(&root, "link").is_err());
            assert!(
                confine(&root, "link/secret.txt").is_err(),
                "an existing file through the link"
            );
            assert!(
                confine(&root, "link/new/file.txt").is_err(),
                "a new file through the link"
            );
        } else {
            // Windows without the right to make a link cannot run these cases; Unix always can.
            if cfg!(unix) {
                panic!("a symlink could not be made");
            }
        }
        if link_dir(&root.join("src"), &root.join("inner")) {
            assert!(
                confine(&root, "inner/main.rs").is_ok(),
                "a link that stays inside"
            );
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("not-yet"), root.join("dangling")).unwrap();
            assert!(confine(&root, "dangling").is_err(), "a dangling link");
        }
        // A project reached through a link of its own works as usual.
        if link_dir(&root, &base.join("alias")) {
            assert!(confine(&base.join("alias"), "src/main.rs").is_ok());
            assert!(confine(&base.join("alias"), "link/secret.txt").is_err());
        }
        // Junctions go first: removing the folders must not follow them.
        for l in ["link", "inner", "dangling"] {
            let p = root.join(l);
            let _ = std::fs::remove_dir(&p).or_else(|_| std::fs::remove_file(&p));
        }
        let _ = std::fs::remove_dir(base.join("alias"))
            .or_else(|_| std::fs::remove_file(base.join("alias")));
        let _ = std::fs::remove_dir_all(&base);
    }
}
