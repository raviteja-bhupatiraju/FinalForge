# Workspaces: several folders in one window

A **workspace** shows several project folders ("roots") in one window. It is
for work that spans languages: a Rust crate, a C++ library and a Nim tool that
belong together, each with its own manifest. With one folder the IDE behaves as
it always did; a workspace only appears when you add a second folder.

## Adding folders

* **File > Workspace > Add Folder to Workspace...** adds a folder. On a window
  with one project this turns it into a workspace of two roots (not saved yet).
* **File > Workspace > Remove Folder from Workspace...** takes a folder out of the
  window. Its files stay on disk. Removing the last folder closes the project.
* **File > Open Project...** and **File > Open Folder...** still open one root and
  replace the workspace.

The **Projects** pane shows a node for every root: its name, its language's
glyph, then its files. With one root the pane is unchanged.

## The active root

One root is *active*: Build, Run, Test, Debug, the terminal, source control and
the toolbox of tools that act on "the project" use it. It follows you:

* opening or switching to a tab of a file selects the root that contains it;
* a click in another root of the Projects pane selects that root;
* **Workspace: Set Active Root...** (the command palette), or a click on the root
  name in the status bar, picks one by name.

The status bar names the active root while the window has two or more roots.
Switching the active root closes nothing: the other roots' tabs stay open.

## Saving a workspace

**File > Workspace > Save Workspace As...** writes a `.code-workspace` file, the
format Visual Studio Code uses, so the same file opens in both:

```json
{
  "folders": [
    { "path": "service" },
    { "path": "../native/lib", "name": "Native library" }
  ],
  "settings": { "editor.tabSize": 2 },
  "finalForge": { "version": 1, "active": "service" }
}
```

* Paths are relative to the file when they can be, and use `/`.
* `settings` and any other key Visual Studio Code wrote are kept when Final
  Forge saves the file again (comments are not kept).
* Final Forge's own additions live under `finalForge`, which Visual Studio Code
  ignores. A folder that no longer exists stays in the file and shows as
  "(missing)" in the Projects pane.

**File > Workspace > Open Workspace...** opens a workspace file. Recent
workspaces are listed in **File > Reopen**, after the projects.
**File > Workspace > Close Workspace** closes every root.

## When you start again

Final Forge reopens what was open last: the workspace (saved or not), the
active root and the tabs of every root.

## Language servers

Each root has its own language servers, started when you first open one of its files, so
rust-analyzer for a Rust root and clangd for a C++ root run at the same time, and two Rust roots get one
rust-analyzer each. The status bar shows one panel per server, with the root's name when there are several
(`rust-analyzer (service): ready`). The root of the project you opened keeps its server; the server of a root you
remove stops with it.

## Searching the workspace

With two or more roots, Find in Files, the command bar (<kbd>Ctrl</kbd>+<kbd>P</kbd> files, `%text`, `#symbols`) and the
TODO window look in every root. Results show `root name/path`. Problems do the same.

## Source control, terminal, run

* The Source Control pane, the branch in the status bar and commit and branch actions use the active root's repository.
  **Git: Switch Repository...** lists the repositories of the roots (roots in one repository count once).
* **Terminal: New Terminal in Root...** starts a terminal in the root you pick; a new terminal otherwise starts in the active root.
* **Run > Select Run Configuration** lists `Run: root / configuration` for every root; each root keeps its own configurations.
* **File > Workspace > New Project in Workspace...** makes a project from a template in a folder and adds it as a root.

## Settings per workspace

The `settings` of the `.code-workspace` file apply to the whole workspace, and a root can have its own under
`finalForge.roots.<folder path>.settings`:

```json
{
  "folders": [ { "path": "service" }, { "path": "native" } ],
  "settings": { "editor.tabSize": 4 },
  "finalForge": { "roots": { "native": { "settings": { "editor.tabSize": 2, "editor.formatOnSave": true,
                                                       "finalForge.server.cpp": "/opt/clangd/bin/clangd" } } } }
}
```

Understood: `editor.tabSize`, `editor.formatOnSave`, `finalForge.server.<language id>` and
`finalForge.toolchain.<language id>`. Other settings stay the user's.

## MCP

`list_workspace_roots` lists the roots; the file tools (`list_files`, `read_file`, `write_file`, `edit_file`, `delete_path`,
`rename_path`, `open_file`, `search`, `build`) take an optional `root` (a name or a path); `list_files` and `search` also take
`"*"` for every root; `get_ide_state` names the roots.

## Commands

| Command | Where |
|---|---|
| Add Folder to Workspace... | File > Workspace |
| Remove Folder from Workspace... | File > Workspace |
| Open Workspace... | File > Workspace |
| Save Workspace As... | File > Workspace |
| Close Workspace | File > Workspace |
| New Project in Workspace... | File > Workspace |
| Workspace: Set Active Root... | command palette, status bar |
| Git: Switch Repository... | command palette |
| Terminal: New Terminal in Root... | command palette |
