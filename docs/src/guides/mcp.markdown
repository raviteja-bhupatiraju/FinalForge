# Driving Final Forge from an AI agent (MCP)

Final Forge is an MCP server. A coding agent (Claude Code, or any client that
speaks the Model Context Protocol) connects to the running IDE and works in the
window you see: files change through the editor (and can be undone there), forms
appear in the designer, builds show in the Messages pane. Everything a person
can do in the IDE can be done by an agent, through one of three routes:

1. a **typed tool** for the common jobs (read and edit files, build, run tests,
   debugger, git, language server, form designer, installers),
2. the **command route**: `list_commands` lists every menu item and palette
   command, `run_command` runs one exactly as the menu does,
3. the **UI route**: `get_ui_tree` (every control, with a stable id), `screenshot`,
   `ui_click`, `ui_type`, `ui_key`, `get_dialog` and `answer_dialog`. Anything a
   user can click, an agent can click.

## Connecting

The server starts with the IDE on `http://127.0.0.1:7457/mcp` (Tools > Options >
AI Assistant > MCP server sets the port; 0 turns it off). Only this computer can
connect, and requests that come from web pages are refused.

Claude Code, over HTTP:

    claude mcp add --transport http final-forge http://127.0.0.1:7457/mcp

Claude Code, over standard input and output (starts the IDE if it is not
running):

    claude mcp add final-forge -- "C:\Program Files\Final Forge\final-forge.exe" --mcp-stdio

Any other client, as JSON (`.mcp.json`):

    {
      "mcpServers": {
        "final-forge": { "type": "http", "url": "http://127.0.0.1:7457/mcp" }
      }
    }

or, for a client that only starts programs:

    {
      "mcpServers": {
        "final-forge": { "command": "final-forge", "args": ["--mcp-stdio"] }
      }
    }

### The token

Tools > Options > AI Assistant > MCP server > "Require a bearer token" makes the
server refuse every request that does not carry `Authorization: Bearer <token>`.
The token is a random 64-digit string in `mcp-token.txt` in the settings folder
(beside `settings.txt`). Give it to an HTTP client:

    claude mcp add --transport http final-forge http://127.0.0.1:7457/mcp --header "Authorization: Bearer <token>"

The stdio bridge reads the token file by itself.

Tools > Options > AI Assistant > MCP server shows the commands ready to
copy: **Copy HTTP Command with Token** puts the `claude mcp add --transport
http ...` line on the clipboard, with the port in the box and, while the token
is required, the `Authorization` header with the token in it. The read-only
rows below it show the stdio command for Claude Code and for other agents.

## What an agent sees

**Observation**

| Tool | Answers |
| --- | --- |
| `get_ide_state` | project, open files, caret and selection, form, layout, panes shown, status bar texts, running build or program, an open dialog |
| `get_selection` | the editor's caret, every selection and the selected text |
| `get_diagnostics` | rust-analyzer's and the build's errors and warnings |
| `list_workspace_roots` | the folders of the window (a workspace has several): name, path, languages, the active one. The file tools (`list_files`, `read_file`, `write_file`, `edit_file`, `delete_path`, `rename_path`, `open_file`, `search`, `build`) take an optional `root` (name or path); `list_files` and `search` also `*` for every root |
| `list_todos` | the TODO, FIXME... comments of the project (in comments only): path, line, tag, author, priority, message; filter by `scope`, `tags`, `file` |
| `get_output` | what the program printed |
| `get_form` | the form as `.rfm` text |
| `get_ui_tree` | the accessibility tree of the window or dialog: id, role, name, value, states, bounds |
| `screenshot` | a PNG of the window, the dialog or one element |
| `get_dialog` | the open modal dialog: title, message, buttons, fields |
| `list_commands` | every command: id, name (menu path: caption), key, checked, enabled |
| `list_templates` | the New Items templates (filter by a language word) |
| `list_files`, `read_file`, `search` | the project's files |
| `get_class_model`, `ccl_reference`, `list_component_classes` | the code model, the GUI library's reference |

**Acting**

| Area | Tools |
| --- | --- |
| Files | `write_file`, `edit_file`, `delete_path`, `rename_path`, `open_file` |
| Projects | `new_project` (template from `list_templates`), `open_project` |
| Build and run | `build` (with `run`), `stop`, `run_clippy`, `build_installer`, `get_installer_settings`, `set_installer_settings` |
| Form designer | `get_form`, `set_form`, `designer_command` (new, select, set, move, size, handler, align, delete, undo, redo) |
| Language server | `lsp_definition`, `lsp_references`, `lsp_hover`, `lsp_rename` (preview, then apply) |
| Tests | `run_tests`, `test_results` |
| Debugger | `debug_set_breakpoint`, `debug_control` (start, continue, pause, step_over, step_into, step_out, ...), `debug_stack`, `debug_evaluate` |
| Source control | `git_status`, `git_diff`, `git_commit` |
| Terminal, packages | `terminal_run`, `deps_list` |
| Everything else | `run_command {id}`, then `get_ui_tree`, `ui_click`, `ui_type`, `ui_key` |

Packages (`Tools > Add Package`), settings pages, themes, layouts, database
explorer, query editor, diagrams, refactorings and the other dialogs are reached
by the command route and the UI route: `run_command` opens them, `get_dialog` or
`get_ui_tree` shows what they hold, `answer_dialog` or `ui_type` and `ui_click`
fill them in. `docs/mcp-coverage.md` lists every area and its route.

### Dialogs

A command or click that opens a modal dialog does not return until the dialog is
closed, and an agent cannot wait for ever. So after two seconds the call answers
`IDE is waiting on dialog "..." ...` with the dialog's buttons. The agent then
calls `get_dialog` to see its fields and `answer_dialog` (a `button`, a `text`
for the input field) to answer it. A dialog that asks the **user** to confirm a
tool call is the one thing agents cannot answer.

## Resources and prompts

Resources (`resources/list`, `resources/read`): `ide://state`,
`ide://project/files`, `ide://form/current`, `ide://problems`, `ide://output`,
`ide://commands`, `ide://templates`, `ide://docs/mcp`, `ide://docs/ccl`, and the
templates `ide://document/{path}` and `ide://docs/{component class}`.

Prompts: `new_form_app`, `debug_failing_test`, `add_database_connection`,
`review_my_changes`.

## Safety

Every tool has a class, shown in its MCP annotations (`readOnlyHint`,
`destructiveHint`, `idempotentHint`, `openWorldHint`) and a title.

| Class | Examples | What happens |
| --- | --- | --- |
| Read-only | `get_*`, `list_*`, `read_file`, `search`, `screenshot` | runs |
| Reversible | `write_file`, `edit_file`, `set_form`, `designer_command`, `build`, `debug_control` | runs; edits of existing files wait in a diff tab for Accept or Reject in Ask mode (Auto-accept edits applies them at once; each is one undo step) |
| Destructive | `delete_path`, `rename_path`, `git_commit`, `new_project`, `lsp_rename` (apply), `run_command`, `ui_click`, `ui_type`, `ui_key`, `answer_dialog` | asks you in the IDE: Allow, Allow for This Session, Deny |
| External | `terminal_run`, `build_installer` | asks you in the IDE |

`run_command` of a command that only shows things (menus View, Search, Help,
Edit) runs without asking.

Tools > Options > AI Assistant > MCP server:

* **Read-only mode**: only read-only tools run; the rest answer with the reason.
* **Allowed tools / Refused tools**: an allow list (empty: all) and a deny list.
* **Run without asking**, per class: destructive tools, external tools, commands
  and UI input. YOLO mode allows everything.
* **Calls per minute** (default 600), and results are cut at 200,000 characters.
* **Bearer token** (above).
* **Web origins**: the web pages that may connect, separated by commas
  (`http://localhost:3000`). Empty, the default: no web page may connect,
  even one served from this computer. Agents send no origin and are not
  affected. Saved as `mcp_origins` in `assistant.txt`.
* **Audit log**: every call, answer and refusal is written to the Messages pane
  and to `mcp-audit.log` in the settings folder (`MCP: Show Agent Audit Log`).

The status bar shows who is connected (`Agent: claude-code`, `MCP :7457`,
`Agent: PAUSED`, `(read-only)`). Click the panel, or run `MCP: Pause Agent
Access`, to refuse every call until you click again.

Errors say what was wrong and what to do: a tool that needs a project says so,
a disabled command says what it needs, an unknown tool lists the tools.

## Long operations

`build`, `run_tests`, `run_clippy`, `terminal_run` and `build_installer` answer
when they end (up to 30 minutes). A client that sends a `progressToken` gets
`notifications/progress` every five seconds on an event stream. A client can
cancel with `notifications/cancelled`; the call returns at once (the IDE may
still finish what it started; `stop` stops a build or program).

## Example sessions

**A calculator.** The agent is asked for a form with a Button that sums two
numbers.

1. `get_ide_state`: no project is open.
2. `list_templates {filter: "application"}`, then
   `new_project {template: "application", folder: "C:\\work\\calc"}`.
3. `designer_command {command: "new Button 40 120"}`, then
   `designer_command {command: "set Caption Sum"}` and
   `designer_command {command: "handler OnClick"}`; `get_form` shows the result.
4. `edit_file` on `src/unit1.rs` to fill in the handler.
5. `build`, then `get_diagnostics` until it is clean; `build {run: true}`.
6. `screenshot` shows the IDE (form designer, handler, Messages pane).

**Debugging a failing test.** `run_tests`, `test_results`, `read_file`,
`debug_set_breakpoint`, `run_command {id: "Test.DebugAtCursor"}`, `debug_stack`,
`debug_evaluate`, `debug_control {action: "step_over"}`, `edit_file`,
`run_tests`.

**A database connection.** `list_commands {filter: "database"}`,
`run_command {id: "DbExplorer.NewConnection"}` (answers
`IDE is waiting on dialog ...`), `get_dialog`, `answer_dialog {text: "...",
button: "..."}` (or `get_ui_tree {root: "dialog"}` and `ui_type`/`ui_click` on
the fields), `screenshot` to check.

**Anything else.** `list_commands {filter: "theme"}` finds
`View.Theme.Dark`; `run_command {id: "View.Theme.Dark"}` switches it. For a
control no command reaches: `get_ui_tree {interactive_only: true}`, then
`ui_click {id: "n..."}`.

## Trust

`run_command`, `ui_click`, `ui_type`, `ui_key` and `answer_dialog` act like a
user at the keyboard: with "run without asking" on for commands and UI input, an
agent can change any setting, including these. Leave it off unless you trust the
agent as you trust yourself; the question the IDE asks shows exactly what the
agent wants to do, and "Allow for This Session" grants it until Final Forge
closes.

Some limits hold even then:

* **Trusted folders are yours.** An agent cannot trust a folder or change the
  list of trusted folders, also not by clicking the banner or File > Workspace
  Trust through `ui_click`. The call is refused and the agent is told to ask
  you.
* **Git in a folder you have not trusted** runs without the repository's own
  programs (hooks, filters, `core.fsmonitor`, the pager). When git cannot be
  kept from running them, the git tool is refused.
* **`debug_evaluate`** runs at once only for a plain name or path
  (`total`, `order.lines[0]`). A call, an assignment or a debugger command
  asks first, like a destructive tool.
* **Files that run code.** Making a new file that runs code or steers the
  agent asks first: build scripts (`build.rs`), repository hooks, tool folders
  (`.git`, `.forge`, `.cargo`, `.vscode`, `.github`, `.idea`), shell scripts
  (`.sh`, `.ps1`, `.bat`, `.cmd`), `AGENTS.md`, `CLAUDE.md`, and a manifest
  such as `Cargo.toml` that does not exist yet. A manifest that already exists
  is edited like any other file.
