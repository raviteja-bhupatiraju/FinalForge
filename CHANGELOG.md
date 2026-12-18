# Changelog

All notable changes to Final Forge are listed here, newest first.  The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).  `changes.md` is the engineering log behind it.

## [Unreleased]

### Changed
- The component library is renamed from RCL (Rust Component Library) to **CCL, the Common Component Library**: it
  serves every language Final Forge supports.  The crate is `ccl`, the C library `ccl.dll` / `libccl.so` / `libccl.a`
  with `ccl_*` functions and `ccl.h`, the binding modules are `ccl` in every language, environment variables start with
  `CCL_` (`CCL_PATH`, `CCL_WIDGETSET`, Craw's `CRAW_CCL_LIB`) and style files end in `.ccls`.  The old names are gone,
  with no aliases.
- **Existing projects:** when Final Forge opens a project made with 0.1.0 it asks once whether to update it, lists the
  files and keeps a copy of each in the project's `.forge/rcl-to-ccl-backup`.  Answer **Yes**: the project builds with
  this version.  Projects updated by hand need `rcl` replaced by `ccl` in the manifest and the code, `RCL_` by `CCL_` in
  scripts and settings, `.rcls` files renamed to `.ccls`, and on Android `android/rcl-host.dex` replaced by the new
  `android/ccl-host.dex`.
- The Windows installer removes the 0.1.0 files with the old name (`rcl`, `rcl-runtime`, `rcl*.dll`) when it upgrades.
- All Rust code is formatted with rustfmt, and the CI checks it.

## [0.1.0] - 2026-12-15

First public release.

### Added
- A ribbon, opt-in (**View > Appearance > Ribbon**, or a right click on the menu bar; the classic menu bar stays the
  default): tabs of grouped commands made from the menus, key tips on <kbd>Alt</kbd>, <kbd>Ctrl</kbd>+<kbd>F1</kbd> to
  collapse it, and an **All commands** group on each tab that fills the free width with the remaining menu commands.
- A terminal version of the IDE: `final-forge --widgetset=tui`, or the `final-forge-tui` launcher (a Start Menu entry
  on Windows), runs the whole IDE in a terminal window with the mouse and the keyboard.  Menus that do not fit
  collapse under a `»` menu, side panes shrink or hide on a narrow terminal, and dialogs are fitted to the screen.
- On the terminal the form designer works too: the form, its frame and menu, a cell grid with selection handles,
  non-visual components in a strip, and the Object Inspector with drop-down lists.
- Terminal keys: Alt+K then a key stands for Ctrl+Shift+that key, Alt+PageDown and Alt+PageUp switch tabs,
  Shift+F10 or the menu key opens the context menu, and a paste goes in as one paste.  Menus and the command palette
  show the keys that work.
- Icons on the terminal as one-cell symbols: tool bars, the tool palette, the command palette, menus, tabs, trees,
  lists, the status bar, the editor gutter, Outline and Databases.  Files and folders show their kind (66 kinds) by
  icon in the Projects tree, editor tabs, file lists and file browsers, in the window and in the terminal.
- View > Toolbar shows or hides the tool bar (window and terminal); the choice is remembered.
- Open, save and folder dialogs on the terminal browse folders, with a filter and completion.
- The form designer and code editor for RCL applications, with rust-analyzer, builds, debugging, source control,
  a database workbench and an AI assistant with an MCP server.
- Projects in Rust, C++, Go, Zig, Nim, Python, Haskell, OCaml, web and Craw.
- Windows installer (per-user by default) and Linux packages (deb, rpm, Arch, AppImage, portable archive).
- `final-forge --version` and `--help`; every file named on the command line opens in a tab.
- The MIT license text and the third-party notices travel with every build; Help > About has a
  Licenses button.

### Fixed
- Rust errors found by `cargo check` no longer disappear from the editor and Problems, so the borrow explainer's `?`
  markers stay, and the marker is no longer hidden under the line's error dot.
- Forms and source files: a file that cannot be read (locked, badly encoded) is reported and never overwritten by a
  new template; a property value that cannot be loaded is kept when the form is saved; anchored controls return to their
  designed size; renaming an event handler changes only that handler; Craw and Rust units keep their line endings.
- The form designer: unsaved forms come back after a crash, saves are in Local History, a form changed on disk asks
  before it is overwritten, and Undo of a handler rename or removal restores its code.
- Auto Save never opens a dialog; Replace All can be undone (**Search: Undo the Last Replace All**); files ignored by
  git are reloaded again when they change; an unreadable breakpoints file is kept as `.bad`; two windows no longer
  overwrite each other's settings; switching the workspace root no longer stops a test run.
- Databases: reserved names are quoted for each database; a PostgreSQL COMMIT that was rolled back says so; on SQLite a
  Commit that fails keeps the transaction open; every way to close a script asks about its open transaction; editing a
  row that someone else changed reports a conflict; SQLite table changes that would orphan rows are undone; BatchMove
  can skip errors on PostgreSQL; pages keep a stable order; scripts may hold trigger and routine bodies.
- Terminal: resizing rewraps long lines, large output is not lost, accents and joined emoji are shown.
- Builds and tests: Stop works while a build waits for another, a leftover process no longer holds up a test run, and
  stopping a remote command also ends what it started.  On Windows a build that is silent and idle past the limit is
  stopped, as on Linux.
- The debugger says why a breakpoint was refused.
- Options: Fetch Models, the editor font boxes and the Key Mappings list no longer fail.
- Screen readers read long trees, database grids, terminals and rich text.

- Source Control: the Commit button no longer raises "Internal error (recovered)".
- Escape closes a dialog that has no Cancel button (Query Plan, Generate Test Data); a Yes/No question still needs an answer.
- Switch Profile and Delete Profile fit their list; Options opens on the Editor page the first time; the user's home
  folder shows as `~` in Check Environment, Options, Output, Messages and the Uninstall Package list.
- The borrow explainer also works from `cargo check` results (Problems: Analyze Whole Project); a long status message
  no longer pushes the encoding and line-ending items out of the status bar; `analyzer_start=manual` holds for files
  opened later; `mcp_audit_log=false` keeps the audit lines out of Messages; first-run tips are not error toasts.
- Check Environment and the install dialog could close an unrelated form when it opened after they started.
- The form designer's anchor pins could crash the window version while painting (`widgetset is in use`).
- On the terminal: squiggles under errors are plain underlines where curly ones are missing, the editor no longer
  drops a line under a code lens, the Find bar replaces the seeded word when you type, and panels, trees and git
  colors are readable on dark and light terminals.

### Security
- Agents cannot change which folders are trusted; their git tools are refused in an untrusted folder, where git runs
  nothing the repository's configuration names; they ask before evaluating more than a variable and before creating
  files that run code.
- The MCP server answers no web page unless its origin is listed in Options, and shows a command that holds no token.
- An API key is not sent over plain HTTP to another computer without confirmation; appimagetool is pinned and checked.
- Updated libraries with known advisories (the mail component's `lettre`, `serde_json`, `url`, `cookie`,
  `pulldown-cmark`, `parquet`).
