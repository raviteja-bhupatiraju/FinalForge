# Contributing to Final Forge

## Building

Final Forge is a Cargo workspace (Rust, edition 2024).  From the repository root:

    cargo check --workspace --all-targets
    cargo run -p final-forge

On Linux the GTK widgetset needs the GTK 3 development files.  Windows installers are built with
`scripts/build-installer.ps1` (native) or `scripts/build-windows-on-dn1.sh` (cross build on a Linux server); Linux
packages with `scripts/package-linux.sh`.  Release builds use `--locked`: commit `Cargo.lock` with the manifest change.

On Windows, `scripts\run.ps1` builds and then starts the IDE in one step: by default on the machine with
`scripts\build-release.ps1`, with `-Server` the cross build on the build server (`dn1-build release`, through WSL),
`-NoBuild` starts the newest build already on disk, `-NoRun` only builds, `-Tui` starts the terminal IDE, and `-List` shows the
builds it finds.  Other arguments go to Final Forge (`.\scripts\run.ps1 C:\Code\MyProject` opens that project).

## Tests

- `cargo nextest run -p <crate> [filter]` (or `cargo test`) runs one crate's tests.
- The IDE's own suite is `crates/final-forge/tests/suite` (one binary, one module per file).  It is large, so it runs
  on the project's build server; the CI workflow only checks formatting, `cargo check` and Clippy.
- The guards in `tests/suite/rename_guard.rs` and `tests/suite/release_guard.rs` keep the product name, the license
  files, the version number and the installer's safety rules in step.  Run them before a release.

## Licenses

Every crate declares `license = "MIT"`.  When `Cargo.lock` changes, regenerate
`THIRD-PARTY-NOTICES.txt` with `scripts/third-party-notices.sh` (it needs `cargo-about`; `deny.toml` holds the
license allow-list).

## Working on the terminal front end

The terminal widgetset is `crates/ccl/src/widgetsets/tui`; the IDE-side pieces (dock widths, toolbar, icons, designer) are
in `crates/forge-shell` and `crates/forge-core`.  The guide for users and widgetset authors is
`docs/src/ccl/guides/tui.markdown`; the history is in `changes.md`, the status in `docs/reports/2026-11-20-terminal-ide-polish.md`.

**Run it.**  `cargo run -p final-forge --features tui -- --widgetset=tui` (or `CCL_WIDGETSET=tui`; `final-forge-tui` is the
launcher the installer ships).  `CCL_TUI_THEME=classic` picks the classic skin, `CCL_TUI_ASCII=1` ASCII frames.  Use a
terminal of at least 100x30; the IDE is audited at 160x48 and 100x30.

**Headless tests.**  Every `tui_` module of `crates/final-forge/tests/suite` drives the real IDE on
`TuiWidgetset::headless(cols, rows)` and reads the screen as text: `tui_boot`, `tui_layout` (docks, menu bar overflow,
toolbars), `tui_designer`, `tui_dialogs` and `tui_forms` (every form a command opens), `tui_sweep` (splitters, find bar,
icons, toolbar toggle, file kinds), `tui_cursor_ide` and `tui_audit`.  Run them with
`cargo nextest run -p final-forge --features tui --test suite tui_`; the widgetset's own tests are
`cargo nextest run -p ccl --features tui --lib widgetsets::tui`.  Tests that sweep many forms run on several worker threads.

**Audit.**  `tui_audit` boots the IDE at three sizes, drives it through common actions and reports controls outside the
screen, panes one or two cells high, an empty center, unreachable menus and actions with no effect.  It fails only on a
panic.  `FF_WRITE_TUI_BASELINE=1 cargo nextest run -p final-forge --features tui --test suite --run-ignored only
tui_audit::write_baseline_report` rewrites the data in `docs/reports/tui-baseline.md`.  `tui_forms` fails when a form
outside its `GAPS` list has a control off screen or a cut caption; the ignored dump tests write each screen to
`$TUI_DIALOG_DUMP` (`TUI_DIALOG_ONLY` narrows them to one command).

**Screenshots.**  What exists in the repo is a JSON snapshot and a renderer: `cargo run -p ccl --example tui_snapshot --features tui
-- OUTDIR [--size 110x34] [--light] [--depth 256|16|none] [--ascii] [--only NAME] [--hover COL,ROW [--press]]` writes every
cell (character, colors, attributes) of the example forms as JSON, and `scripts/tui-shot.py OUTDIR` (needs Pillow) turns the
JSON files into PNGs, drawing block and box characters as rectangles.  The renderer reads that JSON only; it does not read
`tmux capture-pane` output.  To look at the IDE itself, read the text from a test (`screen()`, `grid()`) or the dump tests above.

**One symbol per icon group.**  On a terminal an icon is one cell wide.  `crates/ccl/src/comctrls/cell_icons.rs` lists groups
of Lucide icon names that share one symbol (`("save printer", '◘')`); `cell_kinds.rs` does the same for IDE kinds (outline,
completion, severity), and `ccl::filekind` for file types.  A symbol belongs to exactly one group (the test
`every_symbol_names_one_kind_of_icon` fails otherwise), so two different things never look alike.  To add an icon: use it by
name in the IDE as usual; if `every_icon_name_in_the_ide_has_a_terminal_symbol` (in `tui_sweep`) fails, add the name to the
group it means (similar meaning, same symbol) or add a new group with a symbol no other group uses, and prefer symbols the
Windows console fonts draw (Consolas, Cascadia): plain Unicode of width 1, no nerd font.  A new file type goes into the
`KINDS` table of `filekind.rs` (icon, tint, symbol) and the name matching below it.

**The cell rule for controls.**  A cell is 8 x 24 logical pixels; a control on the terminal covers whole cells.  A control under
one and a half rows is one cell row; text sits on the middle row of its box; an auto-sized control grows about its middle.
A form designed in pixels is fitted by `ccl::cellfit` (captions that do not fit grow their control and push what sits to the
right; modal forms are clamped to `Widgetset::max_modal_size`).  When you design a form or lay out a pane in code, use sizes
that are multiples of the cell, make heights one row for single-line controls, and give a dialog's captions room (a test in
`tui_forms` reports a cut caption).  Do not size things by pixel measurements of proportional text.
