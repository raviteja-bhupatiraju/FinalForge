# MCP coverage matrix

Can an AI agent do, over MCP, what a user does in the IDE? This table answers
it per area. The areas were enumerated from the IDE itself, not from memory:
the command registry (`Ide::commands`: 721 distinct commands; a few appear in two
menus and are listed once, under the first), the feature
list (`features.rs`), the panes (`layout.rs`), and the dialogs and designers
the commands open.

## The three routes

| Route | Tools | Reaches |
| --- | --- | --- |
| **T**yped tool | `read_file`, `edit_file`, `build`, `run_tests`, `debug_*`, `git_*`, `lsp_*`, `designer_command`, `new_project`, ... | one job, with arguments and a structured answer |
| **C**ommand | `list_commands`, `run_command {id}` | every menu item and palette command (721), run exactly as the menu runs it |
| **U**I | `get_ui_tree`, `screenshot`, `ui_click`, `ui_type`, `ui_key`, `get_dialog`, `answer_dialog` | every visible control and every modal dialog: the universal fallback |

A command that opens a modal dialog answers `IDE is waiting on dialog "..."`
after two seconds; `get_dialog` and `answer_dialog` (or the UI tools on the
dialog's controls) finish it, so an agent never hangs. Observation of state:
`get_ide_state` (text), `ide://state` (JSON), resources, `get_diagnostics`,
`get_output`, `get_form`, `get_selection`.

Legend: **T** typed tool, **C** command, **U** UI route, **-** no route, and a
reason. "Before" is what existed when this work began (typed tools and
`run_ide_command` by name); "now" adds the routes above.

## Matrix

| Area | Typed tools | Read | Write | Before | Now / gap |
| --- | --- | --- | --- | --- | --- |
| **Project** | | | | | |
| Open, close, new from a template | `new_project`, `open_project`, `list_templates` | `get_ide_state`, `ide://templates` | same | T partly (`new_project` w/o list) | T. Close: C (`File: Close Project` style commands). Template *by language*: `list_templates {filter}` matches key, title and description (the template list has no language field of its own). |
| Project settings, C/C++ settings, Project > Deployment | `get_installer_settings`, `set_installer_settings`, `build_installer` | same | same | T for deployment | T for deployment/installers; settings dialogs (C/C++ project settings, targets) C + U. |
| Dependencies | `deps_list` | yes | - | read only | read T; add/remove: C (`Project: Add Package`, `Pkg.Add`) + U (Add Package dialog). No typed `add_package`/`search_package` (the dialog is a registry search UI; typing is possible with `answer_dialog`). |
| Component packages (install, rebuild) | - | - | - | C by name | C (`InstallPackage`, `RebuildPackages`, ...) + U for the file picker. |
| Language package managers, update hints | - | `Packages.*` status in the status bar via `get_ide_state` | C (`Pkg.Check`, `Pkg.UpdateAll`) | C | C. No typed `check_updates`: the answer is a notice, read via `get_ui_tree` / Messages. |
| **Files and editors** | | | | | |
| Open, read, write, edit, rename, delete | `open_file`, `read_file`, `write_file`, `edit_file`, `rename_path`, `delete_path`, `list_files` | yes | yes (through the editor, undoable) | T | T |
| Caret, selection, multi-cursor | `get_selection`, `get_ide_state` | yes | C (select commands), U (`ui_key`) | none typed | read T; write C + U. No typed `select_range`: `edit_file` replaces by text, which is what agents need. |
| Save, Save All, close tabs, reopen | - | `get_ide_state` | C (`Save`, `SaveAll`, `File: Close ...`) | C by name | C |
| Find, replace in file | `search` (project-wide, read) | yes | C (`Search: Replace`...) + U | read only | read T; replace in files: `edit_file` per file, or C + U for the dialog. |
| Folding, split groups, tabs | - | `ide://state` panes | C (`Files.SplitRight`, `View: Editor Groups: ...`) | C | C |
| Snippets, multi-line edits | `edit_file` | | | T | T |
| **Language services (LSP)** | | | | | |
| Diagnostics | `get_diagnostics` | yes | - | T | T |
| TODO comments (TODO window) | `list_todos {scope, tags, file}` | yes (comments only; includes unsaved editor text) | - | none | T read-only; the window's other actions (mark done, ignore, export): C (`TODO: Export to Markdown`, ...) + U |
| Workspace roots (File > Workspace) | `list_workspace_roots`; optional `root` on the path tools; `get_ide_state.roots` | yes | - | none | T read-only; add/remove/open/save workspace: C (`Workspace: ...` commands, dialogs) + U |
| Hover, definition, references | `lsp_hover`, `lsp_definition`, `lsp_references` | yes | - | T | T |
| Rename | `lsp_rename` (preview, then apply) | | apply asks the user | T | T |
| Completion, signature help, code actions / quick fix, format, symbols, call hierarchy, inlay hints, semantic tokens | - | - | C (`Format Document`, `Problems: Quick Fix the Selected Problem`, `Nav.*`, `View: Inlay Type Hints`) | C | C + U. No typed *list of completions / code actions*: they are interactive popups; U reads them (`get_ui_tree`). Gap by design: an agent edits text directly and reads diagnostics instead. |
| **Build, run, debug** | | | | | |
| Build, run, stop, clippy | `build {run}`, `stop`, `run_clippy` | `get_diagnostics`, `get_output` | | T | T |
| Run configurations, parameters | - | - | C (`Run: Parameters`, run configuration commands) + U (dialog) | C | C + U |
| Breakpoints (conditions, logpoints) | `debug_set_breakpoint` | `debug_stack` lists them | C (`Debug: Breakpoints: Properties`...) + U for conditions | T (plain) | T plain; conditions/logpoints C + U. |
| Step over/in/out, continue, pause, start, stop, run to cursor | `debug_control` | `debug_stack` | | C | T (new) |
| Stack, evaluate | `debug_stack`, `debug_evaluate` | yes | | T | T |
| Locals, watches, threads, modules, disassembly, memory, attach | - | U (`get_ui_tree` of the pane) | C (`Debug: Windows: ...`, `Debug.Attach`, `Debug.AddWatch`) | C | C + U. No typed read of locals/threads yet: they live in tree/grid panes the UI tree already lists. |
| **Tests and coverage** | | | | | |
| Discover, run all/one/failed, results | `run_tests {filter}`, `test_results` | yes | | T | T. Run one at the cursor, debug a test, rerun on save: C (`Test.RunAtCursor`, `Test.DebugAtCursor`, ...). |
| Coverage | - | U | C (`Test.RunWithCoverage`, `Test.ShowCoverage`) | C | C |
| **Source control** | | | | | |
| Status, diff, commit | `git_status`, `git_diff`, `git_commit` | yes | commit asks the user | T | T |
| Stage/unstage, branches, stash, history, blame, push, pull, fetch | - | C | C (`Git.StageAll`, `Git.SwitchBranch`, `Git.Push`, `Git.Pull`, `Git.Log`, `Git.ToggleBlame`...) | C | C (+ U for dialogs). Push/pull/force-push have no typed tool by design: network and history rewrite should be a visible, asked step; `terminal_run` asks the user too. |
| **Terminal** | | | | | |
| Run a command and read its output | `terminal_run` (asks) | yes | | T | T |
| Interactive terminal (new, send text, read) | - | U | C (`Terminal.*`) + `ui_type` | C | C + U |
| **Forms and designers** | | | | | |
| Form designer: components, properties, events | `get_form`, `set_form`, `designer_command` (new, select, set, rename, move, size, delete, align, handler, undo, redo, tree, props, events) | yes (`rfm`, JSON via `ide://form/current`) | yes | T | T. |
| Craw form designer, data module, Data Diagram, style designer, UML / class diagram / call hierarchy, bindings designer and manager, items / collection / menu / toolbar / action list editors, image list and icon picker, i18n, accessibility checker, property grid | `get_class_model` (UML data), `ccl_reference` | | | C (open) | C (open) + U (edit). Each is a custom-drawn canvas or a dialog: U drives the dialogs and the property grid; canvas editing by coordinates (`ui_click {x,y}`, screenshot to see). Their *file* form (`.rfm`, `.rcss`) is T through `read_file`/`write_file`. Gap: no typed per-designer verbs (dozens of editors, rarely scripted). |
| **Databases** | | | | | |
| Connections (list, add, edit, test), schema browsing, run SQL, results, export/import, data editing, explain, ERD, QBE, generators, schema diff/doc/migrate | - | U | C (59 `Database:`, 32 `Query Builder:`, 38 `Data Viewer:`, 24 `SQL:` commands) + U | C by name | **C + U only.** No typed `db_*` tools: the SQL Query Editor and its helpers (`features/qbe.rs`, `data_editors.rs`, `sql_assist.rs`, `sqltools`) are being consolidated by another lane, and typed tools should be written against that API, not the one being replaced. `terminal_run` + a database CLI is the typed stopgap (asks the user). DDL stays an explicit user confirmation through `run_command`'s question. |
| **Settings and appearance** | | | | | |
| Options pages (Environment, Editor, Keyboard, Languages, AI, ...) | - | U (`get_dialog`/`get_ui_tree` read every field) | C (`Options`) + `answer_dialog {text, button}` | none | C + U. No `get_option(key)`/`set_option(key)`: options are dialog fields persisted by their pages; a key-based API would duplicate every page. |
| Themes | - | `get_ui_tree` (status) | C (`View.Theme.Light`, `.Dark`, `.Choose`, `.Import`, ...) | C | C |
| Keymaps | - | `list_commands` (key per command) | C (`Preferences: Open Keyboard Shortcuts`) + U | C | read T (`list_commands`); write C + U |
| Layout: panes, groups, reset, zen | - | `get_ide_state` (layout, panes shown), `ide://state` | C (`View: Tool Windows: ...`, `Window: ...`, `ResetLayout`, zen) | C | C |
| **Search and navigation** | | | | | |
| Find in files | `search` | yes | | T | T (replace: see Files) |
| Quick open, command palette, symbols, go to | - | | C (`Command Bar: Go to File`, `Nav.*`, `View: Command Palette`) + U | C | C + U |
| **Refactoring** | | | | | |
| Rename with preview/apply | `lsp_rename` | yes | asks | T | T |
| Extract, move, organize imports, rename/move file, previews | - | U (Refactor Preview pane) | C (`Refactor: ...` 18, `Refactor Preview: Apply / Reject`) | C | C + U |
| **Help, tours, docs** | `ccl_reference`, `ide://docs/*` | yes | C (`Help: ...`, `Tour: ...`) | partly | T for the docs agents need (CCL, MCP); the help site and tours C. |
| **Profiler, perf** | - | U | C (`Profiler.*`, `Coverage.*`) | C | C |
| **Remote, WSL, SSH** | - | `get_ide_state` status bar (`Remote: local`) | C (`Remote: ...` 7, `WSL: ...` 4) + U (host dialogs) | C | C + U |
| **Installers, deployment** | `get_installer_settings`, `set_installer_settings`, `build_installer` | yes | yes | T | T |
| **The assistant itself** (chat history, context) | - | U | C (`AI: Open Chat`, `AI: New Chat`...) | C | C. An agent driving the IDE does not need the in-IDE chat; the chat is for the user. |
| **Agent access itself** | - | status bar (`Agent: ...`), `mcp-audit.log` | C (`MCP: Pause Agent Access`, `MCP: Read-Only Mode for Agents`, `MCP: Show Agent Audit Log`) | none | Users control it. A paused agent gets no calls through, so it cannot resume itself; read-only mode blocks `run_command` (a changing tool), so an agent cannot turn it off. |

## Summary

* **Before:** 41 typed tools, and `run_ide_command` by exact name (which asked
  the user each time); no way to read the UI, answer a dialog or click.
* **Added:** 12 tools (53 now): `list_commands`, `run_command`,
  `list_templates`, `get_selection`, `debug_control`, `get_ui_tree`,
  `screenshot`, `ui_click`, `ui_type`, `ui_key`, `get_dialog`, `answer_dialog`;
  9 resources, 2 resource templates, 4 prompts.
* **Now:** every command (721) is listed with its id, caption, menu path, key,
  checked and enabled state, and runs through `run_command`; every control
  and dialog is readable (`get_ui_tree`, `screenshot`, `get_dialog`) and
  drivable (`ui_click`, `ui_type`, `ui_key`, `answer_dialog`). Every GUI
  capability therefore has an MCP route; the typed tools cover the jobs
  agents do all day.
* **No typed tool, route C/U only (by choice, with reasons above):** databases
  (another lane owns that code), options by key, package search/add, the
  per-designer editors, completion popups, git push/pull.
* **Not done:** resource subscriptions and server-sent change notifications
  (the endpoint answers requests; it keeps no stream open); real percentages
  in progress notifications (a heartbeat every five seconds says the tool is
  alive); `get_ui_tree` shows controls CCL paints or wraps; a native child
  window the widgetset embeds (a web view, a media player) is one node
  without inner structure; `screenshot` paints with CCL's software painter,
  so it can differ in detail from the native window.

## Stay complete

`ide/tests/ide_mcp.rs::every_command_is_listed_and_reachable_through_run_command`
fails when a command is registered without being listed by `list_commands` or
without resolving in `run_command` (it dry-runs all of them), and
`every_tool_has_a_valid_schema_annotations_and_a_unique_title` fails when a tool
lacks a schema, a title or an annotation. A new command or tool needs nothing
else to be reachable.

## Commands by menu (generated from `list_commands`)

File 52 - Edit 67 - View 87 - Search 27 - Refactor 18 - Run 24 - Debug 40 -
Test 16 - Project 16 - Git 18 - Model 8 - Component 4 - AI 15 - Tools 53 -
Terminal 9 - Window 10 - Help 26 - Database 59 - Query Builder 32 -
Data Viewer 38 - SQL 24 - Editor 36 - Remote 7 - WSL 4 - Accessibility 4 -
Refactor Preview 4 - Localization 2 - Packages 3 - Preferences 2 - Timeline 2 -
Tour 3 - Command Bar 2 - MCP 3 - Problems, Search Editor, Profiler, Coverage 1
each - 2 host commands without a menu.
