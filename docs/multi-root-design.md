# Multi-root workspaces: design

Status: STEP 0 (study and design). Written against the tree of 2026-10-27. Line numbers are
`ide/src/designer/...` unless a path says otherwise and will drift; grep the symbol.

## 1. Goal and constraints

A window with several project folders ("roots"), each possibly in another language (a Rust crate,
a Go service, a C++ library). Constraints, in priority order:

1. A single-root session behaves exactly as today. `ide/tests/suite/ide_roots_baseline.rs` pins it
   and stays green after every step.
2. `Ide::project_root` (199 uses in 65 files) keeps its meaning: it is the ACTIVE root. The
   single-root code paths keep working unchanged; multi-root awareness is added only where it matters.
3. Small, reversible steps, cheapest and safest first; the riskiest (language sessions) is
   isolated and keeps the primary path identical.
4. Platform independent paths (`std::path`, `workspace::same_path`, no literal separators).

## 2. What exists today (the facts the design stands on)

* One `Ide::project_root: Option<PathBuf>` (`ide.rs:388`), written in ONE place,
  `Ide::set_project_root` (`ide/code.rs:836`), plus three direct writes in tests/uml
  (`ide/uml_ui.rs:1759`). It is the "project switch": it calls `project_scope_closed` (closes the old
  project's tabs, builds, windows, query builders: `ide/project_scope.rs`), refreshes the tree,
  watcher, languages, language server (`project_changed`, `ide/lsp.rs:612`) and every feature
  (`features_project_changed(old)`, `ide/features.rs:1320`).
  **A root switch is destructive by design.** Multi-root cannot reuse it for "the active root
  changed": that would close the other roots' tabs. See 4.3.
* Language sessions: `Ide::lsp` (the primary, language of the open project) plus
  `Ide::lsp_parked: Vec<LspState>` (`ide.rs:414-417`), one per LANGUAGE, swapped into `lsp` while a file
  of that language is handled (`with_session`, `ide/lsp.rs:541`). A session remembers the folder its
  server started for (`LspState::root`, `ide/lsp.rs:193`); `start_session_for` (`ide/lsp.rs:569`)
  already roots a non-primary server at the FILE's own project of that language
  (`langs::find_project`) and falls back to `project_root` only for servers that take any folder.
  Therefore Rust root + C++ root already works today when the C++ file is opened (C++ parks). What does
  not work: two roots of the SAME language (one slot per language), and `project_changed` shuts every
  parked session down.
* The file index (`perf/index.rs`) is already keyed by root and keeps several entries
  (`files(root)`, `peek(root)`, `seed(root, ..)`); `workspace::project_files(root)` takes a root.
  Quick Open and Find in Files take their root from `project_root` at the call site only.
* `lang::find_project(file)` finds the file's own project (nearest manifest) independent of
  `project_root`; `lang::of_project(dir)`, `project_langs::project_languages/components` take a dir.
* The Projects tree is built by `refresh_explorer` (`ide/code.rs:874`): one root node
  (`data = u64::MAX`), entries `explorer_entries` indexed by node `data`. Selection helpers
  fall back to `project_root` (`ide/project_tree.rs:102`).
* Session restore (`features/files.rs:667 restore_session`) re-opens `recent_projects().first()` and
  the tabs saved under `session.<hash of root>`. Recent list: `Settings::recent_projects`
  (`ide/settings.rs:24`, `note_project`:399, `rebuild_reopen_menu`).
* MCP/assistant paths: `tool_path` resolves against `project_root`; `list_files` (`ide/tools.rs:319`),
  `get_ide_state` (`ide/mcp_tools.rs:536`, `ide/tools.rs:560`).

## 3. The model

```rust
// ide/src/designer/ide/roots.rs   (pure data + file formats; no App, no widgets)
pub struct Root {
    pub path: PathBuf,              // absolute, as given (display) ; compare with workspace::same_path
    pub name: String,               // display name; default = folder name; VS Code "name"
    // languages: computed on demand (project_langs::project_languages(path)); not cached, so never stale
    pub settings: BTreeMap<String, Value>, // per-root overrides (kept as JSON)
}
pub struct Workspace {
    pub roots: Vec<Root>,           // order = order in the Projects tree
    pub active: usize,              // index into roots (0 when empty)
    pub file: Option<PathBuf>,      // the saved .code-workspace; None = unsaved / implicit
    pub implicit: bool,             // one root opened with Open Project/Folder: not a "workspace" to the user
    pub settings: BTreeMap<String, Value>, // workspace-level overrides
}
```

`Ide` gets `workspace: Workspace` next to `project_root`. Invariant, kept by one function
(`Ide::set_active_root`): `project_root == workspace.roots[active].path` whenever a root exists, `None`
otherwise. A single-root session has `roots.len() == 1`, `implicit = true`, `file = None`.

`Ide::roots() -> &[Root]` (so the TODO window's `scan_roots()` can switch from "the project root" to
`ide.roots()`), `Ide::active_root() -> Option<&Root>`, `Ide::root_of(path) -> Option<&Root>`
(longest containing root, `same_path` semantics; nested roots resolve to the innermost).

### 3.1 Active-root rules (decided, in this order)

1. A click/selection in the Projects tree on a root node or anything below it: that root.
2. The active editor tab's file: the root that contains it (changes when the user switches tabs).
   A file in no root (an external file) keeps the previous active root.
3. Otherwise the last used (unchanged).
Rule 1 is overwritten by rule 2 on the next tab switch (the user is "in" the file they are editing);
the tree selection wins only until then. Nothing else changes the active root (no timers, no LSP events).
Single root: no rule ever fires a change.

### 3.2 File format (decided)

PRIMARY: VS Code's `.code-workspace` (JSON with comments and trailing commas tolerated, as VS Code
writes it): `{"folders":[{"path":"rust-svc","name":"Service"},{"path":"../cpp-lib"}],"settings":{...}}`.
Reasons: an existing convention many users already have; the same file works in VS Code; unknown
keys are ignored by VS Code, so the IDE's own extras live under `"finalForge"` in the SAME file:
`{"finalForge":{"version":1,"active":"Service","roots":{"Service":{"settings":{..}}}}}`. No second
`.rust-studio/` folder to sync or lose. Folder paths are written relative to the workspace file's
folder when inside or beside it, absolute otherwise, always with `/` (VS Code does the same);
read accepts both separators and relative `..`. The product name is under review, so no
product-named extension is introduced: `.code-workspace` is the only extension; `File > Open
Workspace...` filters `*.code-workspace`. Missing folders are kept in the model and shown as
"(missing)" in the tree (never silently dropped, so saving does not lose them).
Import = Open Workspace; export = Save Workspace As (it is the same format, so there is no
separate import/export).

### 3.3 Settings overrides (decided)

Precedence: per-root `settings` > workspace `settings` > user settings > defaults, on the keys the IDE
already reads through `feature_setting` / `Settings`. Only a small whitelist is overridable at first
(tab size/indent, formatting on save, rust-analyzer start mode and extra args, build profile, terminal
shell). Unknown VS Code keys are preserved verbatim on save (round trip), never interpreted.

## 4. Subsystem table (coupling, change, risk, test)

Risk: L = additive/no change when single root; M = touches shared flow, guarded by `roots().len() > 1`;
H = changes a session/lifetime mechanism.

### 4.1 Core

| # | Subsystem | Single-root coupling | Change | Risk | Test |
|---|---|---|---|---|---|
| a0 | Model | `ide.rs:388` field; `ide/code.rs:830 project_root()` | `roots.rs` + `Ide::roots/active_root/root_of`; implicit single root kept in sync inside `set_project_root` | L | model unit tests; baseline suite unchanged |
| a1 | `.code-workspace` | none | reader/writer in `roots.rs`; comments/trailing commas tolerated; unknown keys preserved | L | round trip, relative paths, `..`, backslashes, missing folder, `finalForge` extras |
| a2 | Root switch vs active change | `set_project_root` is destructive (`ide/code.rs:836`, `project_scope.rs`) | add `set_active_root` that only re-binds ("active root changed" = new `ProjectChange::ActiveRoot`, features get `project_changed(old)` with that kind and must not close windows) | H | baseline + project_switch suite; a test per feature that binds `self.root` |

### 4.2 Subsystems asked for

(a) **Projects tree**: `refresh_explorer` `ide/code.rs:874-950` builds ONE root node plus entries; selection
fallback `ide/project_tree.rs:102`, rename/delete exclude the root `project_tree.rs:278,298`, root label
`project_tree.rs:321`. Change: with `roots().len() > 1` one top-level node per root (name, language glyph
via `project_langs::glyph`, git branch/dirty marker from SCM, expanded flag kept), entries get a root
index (`explorer_entries[i].root`), `data == u64::MAX - k` marks root node k. Single root: the code path is
the existing one (the root node IS the project node). Actions per root (context menu): Set as active,
Add Folder..., Remove from Workspace, New Terminal Here, Find in Folder, Reveal. Risk M. Test: tree labels with
two roots; single root identical (baseline); remove root keeps the other's expansion.

(b) **Language sessions** (`ide/lsp.rs`): keyed by `(language, root)`. Extend `LspState` (already holds
`lang` and `root`); `lsp_parked` lookups `position(|s| s.lang == ..)` (`lsp.rs:543,559,591,601,1125`) become
`position(|s| s.lang == .. && same_root(s.root, root))`; `with_session` gets the root of the path
(`find_project(path)` / `root_of(path)`). The primary `lsp` stays "the active root's project language"
and its path (`project_changed`, `analyzer_may_start`, `analyzer_idle`, `toggle_analyzer`) is unchanged.
Secondary sessions start lazily on the first file of that (language, root) and honor the per-root
rust-analyzer start mode; `analyzer_paused` becomes per root only for secondary sessions
(primary keeps the flag). `project_changed` shuts parked sessions down: with multi-root, a root
switch via `set_project_root` still does, but `set_active_root` does not touch them. Status bar: one
panel per session already (`lsp_panel_base + panel`); the label gains the root name when two sessions
share a language ("rust-analyzer (svc): ready"). Diagnostics (`problem_list`, `lsp.rs:2328-2351`) already
iterate all sessions. Poll routing `poll_session(lang)` (`lsp.rs:578`) must pass the key, not the lang.
Haskell/OCaml lanes add LSP client features in `ide/src/lsp/*`, which this does not touch; the change is
confined to `lsp.rs` session lookup. Risk H. Test: fake LSP servers (two roots, same language, two
sessions; closing a root's last file keeps the other's server), real rust-analyzer + clangd on two roots
on dn1 (ignored tests), baseline LSP panel test.

(c) **Active root and run/build/debug/test**: reading `project_root` at `features/runcfg.rs:175,485,509,529`,
`designer/build.rs`, `features/debug.rs:501,799,1121,1149,1969`, `features/test_explorer.rs:709,1193,1296`,
`features/cpp.rs`, `go.rs`, `craw.rs`, `nimcc.rs`, `toolchain.rs:97,142,297`, `coverage.rs`, `profiler.rs`,
`web.rs`, `wsl.rs`, `remote.rs`. These already mean "the active root" if `project_root` is the active root,
so nothing changes in them except features that CACHE the root (`self.root`/`self.project` in runcfg, debug,
test_explorer, profiler, scm, dbexplorer): they compare `ide.project_root != self.root` and re-bind, which
is the `ActiveRoot` kind of 4.1/a2. Status bar: a root indicator panel (`workspace.roots` name; clickable =
picker), hidden with one root. Run configurations list prefixes the root with two or more roots
("Run: svc / main"). Risk M (stale caches). Test: switch active root, assert test explorer/run configs/
SCM rebind and nothing closed.

(d) **Search**: Find in Files `features/searchview.rs:764` (root), Quick Open and file lists `nav.rs:431,516,609`,
command bar `features/cmdbar.rs:392,688,889`, symbols `nav` + `lsp` workspace symbols, TODO window
(`scan_roots()`), `palette.rs:177`. Change: scope selector "Workspace | Current root" (default
Workspace only when 2+ roots; hidden otherwise); the search runs `find_in_files_stream` per root and
merges, hits carry the root (path shown as `root-name/rel` only when ambiguous). Quick Open merges
`perf::index::files(root)` of each root (already per root). Workspace symbols query every live session.
Risk M. Test: hit counts across roots, scope switch, single root identical.

(e) **SCM** `features/scm.rs:1447` (`self.project`), `3821`, `3931`: one repo. Change: `Vec<RepoState>`
keyed by repo top-level (roots sharing a repo count once; a root inside a repo uses that repo); the pane
gets one section per repo (collapsible, repo name + branch); status bar branch = the active root's repo.
Biggest internal refactor of the lot, because `ScmFeature` has many single-repo fields; PLAN: step 6 shows the
active root's repo only, plus a one-line section header per other repo, before real multi-repo state.
Risk H for the full version, L for the first. Test: two repos, shared repo counted once, branch label.

(f) **Problems/messages** `features/problems.rs:287` (relative to `project_root`), build messages
`build.rs`, `msgview.rs`: show `workspace::relative(root_of(file), file)`, prefixed with the root name
only when two roots contain a same relative path (ambiguity check on the shown set). Risk L.

(g) **Terminal** `features/terminal.rs:148,620,704`: new terminal in the active root; "New Terminal in
Root..." quick pick; the terminal title carries the root name with 2+ roots. Risk L.

(h) **Settings overrides**: see 3.3. Read through one helper `Ide::setting_for(root, key)`; call sites
migrate gradually (indent, format on save first). Stored in the workspace file only; a single-root
session has no file and no overrides. Risk L.

(i) **Persistence**: workspace file 3.2. Recents: `Settings::recent_projects` stays the project list;
add `recent_workspaces: Vec<PathBuf>` (`recent_ws=` lines, ignored by old versions), File > Reopen lists
both (workspaces first with a glyph). Session: `session.<hash>` is keyed by root today; a workspace uses
the hash of the workspace file path and stores all roots' tabs (tab paths are absolute so no format
change), plus `workspace.last=<file or roots joined by tab>` so an unsaved workspace restores. Restore
reopens the roots (`restore_session`, `files.rs:667`) then the tabs. (Existing quirk, pinned in the baseline:
`open_project_dir` opens `main.rs`, which rewrites the saved session before `restore_session` reads
it, so a project with a main file restores only that tab; read the session first when this is touched.)
Risk M. Test: save/open round trip, recent list, restore of 2 roots.

(j) **File menu**: `ide.rs:651` File items (`Reopen` at 651). Add `Add Folder to Workspace...`,
`Remove Folder from Workspace`, `Save Workspace As...`, `Open Workspace...`, `Close Workspace` as
palette commands and in a `File > Workspace` SUBMENU (keeps `every_ide_menu_has_unique_access_keys` and the
editor-menu review green; no new top-level item; access keys picked against the existing File set).
Open Project / Open Folder keep opening a single root (replace). Add Folder on a single-root session
makes `implicit = false` with 2 roots and no file. `Close Workspace` = close all roots (today's Close
Project). Risk M (menus + a11y suites). Test: command effects; a11y/ui_review suites.

(k) **MCP**: `tool_path` (`ide/tools.rs`) resolves relative paths against the active root; add optional `root`
(name or path) on `list_files`, `read_file`, `search`, `run_*` tools; `get_ide_state` gains `"roots":
[{"name","path","languages","active"}]` and keeps `"project"` = active root path (compatible).
`list_files` without `root` lists the active root (today's behavior; with `root:"*"` all roots, prefixed).
Risk L. Test: baseline `list_files`/`get_ide_state`; new `root` argument; schema validity (ide_mcp suite).

(l) **Templates**: `wizards_ui.rs:240,248` (`set_project_root` after New Project), `templates_pro.rs`: an
"Add to workspace" checkbox: the new folder is added as a root instead of replacing. Risk L, last.

### 4.3 Other `project_root` readers (all keep working; listed so none is forgotten)

* Follow the active root unchanged: `assistant_ui.rs` (permissions per root, `project_instructions`: the active
  root's), `uml_ui.rs`, `vscode_ui.rs`, `erd_ui.rs`/`db_wizard_ui.rs`/`qbe.rs` (`.forge` files live in the root
  of the active form's project; they use `erd_path(project_root, file)`, correct once the active root follows
  the tab), `dbexplorer.rs` (caches root; rebind), `installer_ui.rs:1019`, `uses_ui.rs:167`, `livedata_ui.rs:102`,
  `settings.rs:658`, `theme.rs:262,374`, `style_designer.rs:18`, `lint.rs:135,158,368`, `deps.rs:88`,
  `python_env.rs:37,134`, `files.rs:197,591`, `history.rs:98`, `i18n.rs:350`, `setup.rs:425`, `refactor_ui.rs:876,997`,
  `welcome.rs:155`, `tour.rs:110`, `help.rs:397`, `tools.rs:254,320,377,396,560`.
* Need per-file root (not the active one) once multi-root: `refactor_ui.rs` (edits across roots: refuse
  cross-root renames at first), `inline.rs:182` (display path), `terminal.rs:620` link resolution
  (try every root), `md.rs:178` (relative links: the file's root), `lsp.rs:580`.
* File watcher `disk_watch.rs:66 watch_project_folder`: one recursive watch of `project_root` today; becomes
  one per root (watchers are cheap objects keyed by root, started with the tree; dropping a root drops its
  watch). Risk M (platform watcher limits on Windows/Linux inotify budgets).
* Craw/Go/Nim/Zig/C++ (`craw.rs:131,140,197`, `go.rs:187,256,322`, `cpp.rs:219,350,471,487,518,676,771`,
  `nimcc.rs:115,220`): each starts with `project_root`+`of_project`; with the active root they just work; the
  `sync(ide)`-style re-binding on project change is the same `ActiveRoot` hook as (c).
* Recent/`remember_project` and the scratch project: the scratch dir is never a root of a saved workspace.

## 5. Risks, top five

1. `set_project_root` is destructive; confusing "active root changed" with "project changed" would close
   other roots' tabs. Mitigation: separate `set_active_root` + `ProjectChange::ActiveRoot`, tested first.
2. Language sessions keyed by lang only; `project_changed` kills parked sessions. Mitigation: key change
   isolated to step 4; primary path byte-for-byte unchanged.
3. Feature caches (`self.root`/`self.project` in scm, runcfg, debug, test explorer, profiler, dbexplorer).
4. SCM single-repo state.
5. Watcher count and the file index memory for large roots (the index already evicts; N roots multiply).

## 6. Step order (lowest to highest risk) and gate

Gate after every step: `ide_roots_baseline`, layout, groups, a11y, ui_review, cmdbar, mcp, project_switch
suites green; `cargo check --workspace --all-targets`.

0. Study + design (this file). 1. Baseline characterization tests. 2. Model, `Ide::roots()/active_root()`,
   `.code-workspace` reader/writer, implicit single root kept in sync (L). 3. Projects tree with several root
   nodes, only when 2+ roots (M). 4. File menu commands (submenu/palette), recent workspaces, session restore
   (M). 5. `set_active_root` + `ProjectChange::ActiveRoot` + status bar indicator + run/test/debug on the active
   root (M->H, before 6 because it must not drop sessions). 6. Language sessions keyed by (language, root)
   (H). 7. Search scope, Quick Open, command bar, SCM sections, terminal root, problems paths (M). 8. MCP `root`
   argument and docs (L). 9. Workspace settings overrides (L). 10. Templates checkbox (L).
   (The brief lists LSP as 4 and active root as 5. Reason to swap: the session keying is only needed once
   several roots are open, and the active-root machinery is what creates that situation safely; either order
   is fine as long as `set_active_root` never calls `project_changed` for sessions.)

## 7. Status

Steps 0 to 5 are described in the earlier revision of this section (baseline tests, model and `.code-workspace` file,
tree with root nodes, File > Workspace, recent workspaces and session restore, active root). The second round:

* **Language sessions keyed by (language, root)** (`designer/ide/lsp.rs`). `LspState` gained `home` (the workspace root it
  belongs to); `other_session`, `with_session`, the three capability lookups and the status label use
  `session_matches(language, home)`. With ONE root every `home` is `None` and the match is by language alone, so a single-root
  window is unchanged (baseline suite green). The primary session keeps serving the project root it was made for;
  a file of another root of the same language gets a parked session, started lazily by `start_session_for` (rust-analyzer's
  paused/manual start modes hold for it too); each client wake-up now names its session by status panel (two sessions of one
  language), `drop_root_sessions` stops a removed root's sessions and empties their panels; the panel reads
  `rust-analyzer (beta): ready`; per-root tool paths (`finalForge.server.<lang>`). Test: `ide_roots_sessions.rs` with a fake
  server that logs the root it is started for. The Nim failure in the 3-root run ("nimsuggest could not start") also happens
  with the Nim folder opened alone: the environment, not multi-root.
* **Search across roots**: Find in Files (one stream per root, files shown as `root/rel`), the command bar's files (merged
  indexes, `perf::index` keeps 24 roots now) and `%text`, `#symbols` (asks every session and merges). The Search > Go to Symbol in
  Workspace palette dialog still asks the primary session only. The TODO window already scans `ide.roots()`.
* **SCM**: not split into one section per repository: `ScmFeature` is one repository by construction (about 4000 lines of
  state). The pane, the status bar branch, commit and branch actions follow the ACTIVE root; "Git: Switch Repository..." lists
  the distinct repositories of the roots (roots in one repository once) with their branch and switches to one.
* **Terminal**: new terminals start in the active root; "Terminal: New Terminal in Root..." picks a root.
* **Problems**: paths read `root/rel` with two or more roots (`Ide::root_qualified`).
* **MCP**: `list_workspace_roots`; an optional `root` (name or path) on list_files, read_file, write_file, edit_file,
  delete_path, rename_path, open_file, search and build (build makes it the active root); `root: "*"` lists or searches every
  root; `get_ide_state` carries `roots`. The tool count grew by one (`list_workspace_roots`).
* **Run**: run configurations were already per root (each root's `.rust-studio/run.toml` and active choice) and reload when
  the active root changes; with two or more roots Run > Select Run Configuration lists "Run: root / configuration".
* **New project**: File > Workspace > New Project in Workspace... (template, then the folder: it joins the window). Not a checkbox
  in the New Items gallery: that gallery makes projects in the scratch folder, which has no place in a workspace.
* **Settings**: `editor.tabSize` and `editor.formatOnSave` from the `.code-workspace` `settings` (or a root's own under
  `finalForge.roots.<path>.settings`), and `finalForge.server.<lang>` / `finalForge.toolchain.<lang>` for a root's own
  language server / toolchain. Not hooked up: other settings (they keep the user's).

Left out on purpose: SCM sections per repository (above); a merged workspace-symbol dialog in the palette; settings UI for the
overrides (edit the file). Windows: compile-checked only.
