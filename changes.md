# Changes

## 2026-12-17 (fixes4): Ribbon drop-downs stay below the ribbon; no white buttons when the theme changes; the IDE exits cleanly on SIGTERM

* **Ribbon All commands drop-down (`ccl::ribbon`, `ccl::App::drop_down`, `Widgetset::show_drop_down_menu`):** the fixes3 anchor was not enough: a list taller than the room below the ribbon (Home at 1366x768) was slid up over the ribbon by GTK's default anchor hints. A group's menu is now a drop-down of the group: GTK pops it at the group rectangle with `anchor-hints` FLIP_X|SLIDE_X|RESIZE_Y, so it stays below the ribbon, is cut to the room there and scrolls (arrows, wheel, arrow keys); Win32 uses `TrackPopupMenuEx` with the ribbon as `rcExclude`, `TPM_VERTICAL` and a `MIM_MAXHEIGHT` of the room below. Qt and skia keep the popup at the group's bottom-left (the trait's default). The menu also runs after the ribbon's handler returns (`defer_until_back`), so the ribbon stays painted while it is open. Checked on GTK (Xvnc, GDK_SCALE=2) on every tab at 1366x768, 1600x900 and 1920x1080, with key tips and keyboard scrolling. Test: `ccl` suite `ribbon_a_group_menu_is_a_drop_down_of_the_group_so_a_long_list_stays_below_the_ribbon`. Manual: `ide-tour`.
* **Blank white buttons in a theme change (`ccl` GTK `theme.rs`):** for about 250 ms after a switch to Dark (chapter 07), the native GTK buttons of the Projects pane showed white labels on white faces: the palette CSS changes label colors at once, while Adwaita fades button faces with a transition. The CSS rules that color native widgets now set `transition: none`, so every color switches in the same frame. Test: `css_tests::every_rule_that_colors_a_native_widget_switches_at_once_without_a_transition`; a 30 fps recording of the switch before and after.
* **SIGTERM, SIGHUP and logoff run the exit sequence (`final-forge` `main.rs`, `forge-shell` `session_end.rs`, `ccl::lifecycle`):** the IDE never installed CCL's signal handler, so SIGTERM killed it at once and the dev container kept running; and an ended session (logoff, `WM_ENDSESSION`) terminated without the exit sequence. The IDE now installs `handle_term_signals`, and the end of the session runs `Ide::shutdown` (layout, features' Shutdown: the dev container stop) as closing the window does. A second SIGTERM or SIGHUP ends the process at once (`_exit(128+signal)`). Stopping the container waits at most 5 s at exit (`STOP_WAIT`), and the stop command runs in its own process group. Tests: `ide_settingsio::the_end_of_the_session_runs_the_exit_sequence_as_closing_the_window_does`, `remote::tests::the_ide_exit_waits_for_the_dev_container_to_stop_but_not_longer_than_its_limit`; by hand on dn1 with a real Podman dev container (SIGTERM: the IDE exited with 0 in 0.4 s and the container was Exited; before, it was killed and the container stayed Up). Manual: `remote-development`.
* **Screencast `cast.py` `stop()`:** SIGTERM, then a wait on the process's exit (10 s for the IDE, 2 s for the display and window manager), then SIGKILL, so the IDE's exit sequence runs and a hung IDE still ends.

## 2026-12-17: Bugs found while recording the videos; four flaky tests

* **Port forwarding with an ssh control master (`forge-kit` `remote/ports.rs`, `remote/transport.rs`):** on Linux and macOS the IDE's own connection uses `ControlMaster=auto`, so `ssh -N -L` hands the forward to the master and exits at once with code 0. The start watcher read that as "Could not forward port 8088: ssh ended without a message" (and `reap` as "the forward ended") while the master kept the port open, and Stop Forwarding never removed it. A forward now records what holds it (nothing, its own `ssh`, or the control master): exit 0 with the port listening means the master holds it; such a forward is reaped when its port stops listening, and stopping it runs `ssh -O cancel -L <same spec>` with the forward's own options (`forward_cancel_command`). Unit tests for the handover, reaping and the cancel command; `ssh_it::real_ssh_forwards_with_and_without_a_control_master` (ignored like `real_ssh_end_to_end`; `scripts/ssh-test.sh --ignored`) runs a real sshd with and without a master, connects through, stops, and checks that the port closes and the master stays. Manual: `remote-development` (Ports).
* **Ribbon key tips (`ccl::ribbon`, `ccl::App::consume_key`):** the key that runs a key tip (or Space on a ribbon button) was handled on key-down, but its character and its release still reached the control the command had just focused: Alt, H, M opened the Command Palette with `>m`. The ribbon now consumes the key (its character through the existing `swallow_char`, its release through a new `swallow_key_up`), on every widgetset since all of them go through `App`. Tests: `ide_ribbon::a_key_tip_is_not_typed_into_the_box_its_command_opens_nor_into_the_editor` (full key-down/char/key-up sequence), `ccl` suite `ribbon_a_key_that_runs_a_button_is_neither_typed_nor_released_into_what_the_button_focuses`.
* **Ribbon All commands drop-down:** a group's menu was anchored under its button; for an overflow group that is only the small chevron, so the menu opened over the ribbon. Group menus now open at the group's bottom edge, below the ribbon (collapsed groups' menus move 4 px down with them). Test: `ribbon_the_overflow_drop_down_opens_below_the_ribbon_as_a_collapsed_group_does`.
* **Borrow explainer (`designer/ide/borrowviz.rs`, `ccl` `codeedit`):** the story was one virtual line, which the editor draws as one row that never wraps, so at 1600 px (GTK, GDK_SCALE=2) the tip was cut off; the width of the smaller virtual-line font was estimated, not measured. The story is now word-wrapped to the editor's room (`CodeEdit::virtual_line_room`, measured `small_wf`), each piece keeping its jump tag; clicks on the parts use the measured width. Tests in `borrowviz_tests` and `codeedit::tests_decorations`. Manual: `code-editor` (Borrow errors).
* **Profiles and themes (`features/settingsio.rs`, `features/theme.rs`):** switching to (or importing) settings with another `theme.mode` reloaded the settings and updated the theme combo and menu, but only `ThemeFeature::select` applies a style, so the window stayed light under "Dark". A changed theme is now applied after the reload. The "(active)" mark in Switch Profile was right in every run (API, scripted quick pick, GTK); the window staying light made the switch look as if it had not happened. Test: `ide_settingsio::switching_to_a_profile_with_another_theme_applies_it_and_marks_it_active`.
* **Menu check marks after a command (`ccl::menus`):** a command run from the palette or `exec` refreshes the IDE while its form is out of the registry; `flush_menu_changes` then cleared the changed item's flag without marking the form for a rebuild, so the native menu kept old check marks (Density, Theme and others; the Density submenu could also be drawn too small). Such a change is now flagged again once the form is back. Tests: `menus::tests::a_menu_change_made_while_the_form_is_taken_reaches_the_form`, `ide_theme::the_density_menu_check_mark_follows_every_way_of_changing_it`. The density default stays Compact (`ccl` tokens and `appearance.density`); the manual (`settings`) and the chapter 08 narration already say so, and nothing in the docs or history says Comfortable.
* **Local History for forms (`features/history.rs`):** saves of a form were recorded, but Compare with a Version and Restore a Version began with "Open a code file first." because only code tabs count as documents. From a form's Design or text page they now compare the chosen version with the form as a save would write it, and Restore loads it into the designer (unsaved, one Undo takes it back), as `form-designer` says. Test: `ide_shell_core::local_history_compares_and_restores_a_form`. Manual: `form-designer` and `code-editor` now say that the changed-on-disk question comes from the file watcher (a form without unsaved changes reloads silently; with changes it asks; No keeps them and the next save overwrites), with the check at save only as a backstop.
* **Dev containers (`forge-kit` `remote/devcontainer.rs`, `features/remote.rs`):** the container kept running after the IDE exited. Nothing in the docs or the design meant that, and the Dev Containers spec's `shutdownAction` defaults to `stopContainer` (VS Code stops it too). The IDE now runs `docker stop` / `podman stop` (stopped, not removed) on exit and on Reopen Folder Locally, unless `devcontainer.json` says `"shutdownAction": "none"`. Tests: `devcontainer::tests::the_container_stops_when_the_ide_leaves_it_unless_told_otherwise`, `remote::tests::the_dev_container_is_stopped_when_the_ide_exits`. Manual: `remote-development` (Dev containers).
* **Craw tour (`assets/tutorials/craw`):** Final Forge's copy of the tour had drifted from Craw's: lesson 5 called `greet(name="Ann")` (Craw dropped keyword arguments on purpose: its README, `docs/ebnf.md`, the parser's error) and lesson 8 assigned to a record field (records are immutable). Lessons 5, 8 and 17 (lesson and solution) and the README's known limits now match Craw's. New ignored test `tours::every_craw_lesson_runs_and_its_solution_prints_the_expected_output` (needs craw; fails, not skips, without it). `ComboBox.add_item` (`lib/ui.craw:847`, `self.items + [text]`) already works with the current Craw (list + list concatenates since 2026-12-16); the error came from the older build; Final Forge has no copy of `lib/ui.craw`.
* **Manual, Craw:** `craw` says what F9 does (Debug runs the interpreter, `craw repl`; Release or run mode Compiled runs `craw build`); `craw-language` and Craw's README no longer say backtick-defined custom operators are transpiler-only. Screencast rows `ops.interpreter-limit` and `tmpl.arity-error` in `docs/tools/screencast/craw/features.toml` describe today's behavior (text only).
* **Flaky tests:** `ide_tasks::the_active_task_and_contexts_come_back_after_a_restart` found a product bug: `format_duration` gave "" for 0 s but "0m" for 1 to 59 s, and the status refreshes only at minute boundaries, so "Task: Alpha  0m" depended on timing; no time is shown under a minute now (manual: `tasks`). `ide_searchview::the_toggles_change_what_matches_and_a_bad_regex_says_so` found another: setting the search boxes from code and searching at once let the deferred change events re-arm search-as-you-type, and 350 ms later the same search ran again and cleared the results; a change that matches the texts of the last search no longer re-arms. `ide_sqleditor::a_long_statement_keeps_the_window_alive_and_cancel_stops_it_within_a_second` and `erd_paint::drag_steps_on_a_big_diagram_are_cheap` timed with wall time, which on a loaded machine measures waiting for a core: they now measure the thread's CPU time (`CLOCK_THREAD_CPUTIME_ID`), the SQL test also counts turns that blocked (voluntary context switches) and checks Cancel in process CPU time, with a 30 s wall limit only against a statement that never stops. Under `stress-ng` with 112 CPU, 4 I/O and 4 memory workers, 20 runs each: before 14, 2, 8 and 4 failures; after 0. (With 24 CPU workers none of the four failed on dn1, before or after.)

## 2026-12-16: Haskell's build folder under .forge; temporary files in folders of their own

* **Haskell (`forge-lang-haskell`, `features/haskell.rs`):** a lone `.hs` file is built into `.forge/ghc/` (was `.rust-studio-ghc/`), beside the IDE's other per-project state in `.forge/`. No migration: an old `.rust-studio-ghc/` is left behind and the next run builds again. The folder is now made before `ghc` runs: `ghc` makes its `-outputdir` but stops ("directory portion ... does not exist") when the folder of `-o` is missing, so the first run of a lone file failed before (checked with ghc 9.6.7). Manual: `haskell`. No `.gitignore` template and no rename-guard entry named the old folder (the guard's `.rust-studio` entry stays for the names the entry below still keeps).
* **A temporary folder that does not exist yet:** the cause of today's BatchMove flake was in more places. These tests now write into a folder of their own (`<name>-<pid>`, made first, removed at the end): ccl `folder_picker`, `printers` (`a_document_becomes_a_pdf`), suite `printing`, `db_connections` (the trace file), `graphics` (the image strip), `lists/grids` (CSV); forge-core `assistant` (two tests), `ai::permissions`; forge-sql `dbspec` (its "creates nothing" test passed only because the folder was missing), `sqltools::reserved`; the forge-feat-tools `refactor_checked_tests` and `structural` fixtures; suite `ide_layout` (two), `ide_toolgroups`, `ide_inspect`, `ide_empty_and_status`, `tui_audit` (its fixed `tui-baseline.md` name); and the SQLite project template's own test (`templates/sqlite/sqlite_db.rs`). Tests that only run a program in the temporary folder use the new `forge_kit::tempdirs::system_temp_dir()` (the folder, made when missing): `build::tests`, `testing::runner`, `ext_tools`, `settingsio::transaction`, `ide_terminal_editor`; `ide_assistant` reads a missing folder as empty.
* **Programs:** the same helper (`create_dir_all` in `ccl`, which does not depend on forge-kit) where Final Forge writes to or runs in the temporary folder: PDF printing (`ccl::printers`), the single-instance folder (`ccl::extra::instances`), `toolchain`'s private folders, the fallback of `tempdirs::private_temp_dir`, the MSVC include probe (`forge-lang-cpp`), the profiler's `perf` data, `git --version`, Nim's `dump` and the run-target probe (`runtarget`). The Control Gallery (`designer/gallery.rs` and `samples/gallery`) wrote fixed `ccl-gallery-people.csv` and `ccl-gallery-orders.db` and removed the database at start, so a second gallery broke the first one's: each run now has `ccl-gallery-<pid>/`.
* **Proof:** the 60 affected tests, 10 runs each with a `TMPDIR` that did not exist yet, under `stress-ng` (24 CPU, 4 I/O and 4 memory workers): before, 6 of 10 runs failed (17 failures, all tests that run a program in the folder); after, 0 of 10. With an existing folder 0 of 5 both times. The dn1 lane script `ccl-work/env.sh` now makes the `TMPDIR` it sets.

## 2026-12-16: Ribbon gaps; the menu reference from the real menus; a flaky BatchMove test; the old name in the manual

* **Ribbon (`designer/ide/ribbon_ui.rs`):** the Data tab gained a Bindings group (Bindings Manager, Bindings Designer, Data Diagram, moved from Design, where they showed only as icons at 1600 px) and an All commands group: a `Database` submenu (`File > Database > ...`) now goes to Data, and a tab can take the command palette's own commands of its prefixes (`Tab::palette`: Data takes `Database:` and `SQL:`, Help takes `Help:` and `Tour:`). File: the VS Code group went to All commands, which now shows buttons instead of only its drop-down. Help: What's New joined the Help group; a Language Tours group has all six lesson commands; All commands holds Rebuild the Help and the product tour's steps. 79 new captions in `de.po` and `es.po`. Tests (`ide_ribbon`): the routing test covers Database submenus and palette prefixes; `every_tab_but_the_contextual_ones_ends_with_all_commands`; `the_data_and_help_tabs_are_translated`. Pictures before and after: `DN1Build/ribbon-space-2026-12-16/after2/{before,after}` (outside the repository). At 1920 px the Help, Design and Code tabs still end at about three quarters of the row: they have no more commands to show.
* **Menu reference (`docs/gen`):** the generator read the menus from `ide.rs`, where they no longer are (the built-in table and the features' commands are planned into menus at run time), so the page was nearly empty. The new suite test `docs_menus` writes `docs/gen/menus.tsv` from the IDE's real menu bar (menu, caption, default key, command id; 611 commands in 17 menus and their submenus) and fails when the file is out of date (`FF_UPDATE_MENUS=1` writes it again); the generator reads that file for the menu reference and the keyboard shortcut tables. A submenu has its own heading (`File > Workspace`); keys are written as the IDE shows them (`Ctrl+Shift+N`). The old source parsers and their tests are gone.
* **Flaky test (`ccl db::batchmove::tests::datasets_append_update_delete_and_count_errors`):** it wrote its CSV straight into the temporary folder, which need not exist: a suite run with a fresh `TMPDIR` creates it only when the first test that makes a folder there runs, and this test is one of the first (`No such file or directory` on the write). It now makes a folder of its own. Under `stress-ng`, the ccl unit tests with a not-yet-created `TMPDIR`: 6 of 10 runs failed before, 0 of 10 after; with an existing one 0 of 10 both times.
* **`ide::tool_message`:** its comment and the unit test claimed `[cabal Warning]`; the label is the program of the language's toolchain, so a Haskell build labels every row `[ghc ...]`, cabal's own lines too. The test now checks that and that Haskell's toolchain program is `ghc`. This corrects the entry of 2026-12-15 below, which says `[cabal ...]`.
* **`ccl::db::server::exact_wide`:** only the MySQL and ODBC engines use it, so it is built only with `db-mysql` or `db-odbc` (the screencast release build has neither and warned it was unused).
* **Manual:** `ai-assistant` named `%APPDATA%\Rust Studio\assistant.txt` and `...\assistant-permissions.txt`; the code keeps both beside `settings.txt` in `%APPDATA%\Final Forge`. "Rust Studio" wrapped over two lines was left in `workspaces`, `polyglot`, `go`, `getting-started`, `building-running`, `linux`, `cpp`, `debugging`, `python`, `nim-zig` (twice), `haskell` and the CCL guides `data-access` and `net`. Kept on purpose, because the code still uses them: the `.rust-studio` project folder, the `rust-studio:` region markers, `[package.metadata.rust-studio...]`, `rust-studio-installer.toml` and `.rust-studio-ghc/` (Haskell's single-file builds; renaming it would orphan existing output unless it is migrated).

## 2026-12-16: The ribbon uses its space; manual gaps after 0.1.0; a flaky settings test

* **Ribbon tabs (`designer/ide/ribbon_ui.rs`, the `TABS` table):** thin tabs gained groups of existing registry commands: File > Workspace; Code > Explain (was "Borrow checker" and "Docs"), Extract, Restructure, and more in Navigate and Refactor; Debug > Test, Threads, exception settings, inline values; Data > Database, SQL, Form data (was "Connection" and "Data modules"); Tools > Git, Terminal (Accessibility merged into Settings); View > Appearance (theme, density); Help > Keyboard and About with the environment checks. Project's Platform group merged into Project; View's Tabs, Focus and Notices groups went to its All commands (each tab has at most 36 curated stops). Large buttons stay for the main command only. `tab_of_menu`: the Test menu goes to Debug, the Window menu to View. A one-word button caption keeps the name before it (`Background Tasks: Show`), and in All commands names its submenu (`Theme: Light`). New captions in `de.po` and `es.po`.
* **Key tips (`ccl::ribbon`, `tip_keys`):** a stop whose caption letters are all taken gets another free letter or digit (drop-downs first), so every curated button has a tip at 1366, 1600 and 1920 px.
* **Tests:** `ide_ribbon`: every curated button and group drop-down has a unique tip in every context at the three widths; no tab leaves more than 40% of its row empty. `ribbon_ui`: no curated group has fewer than three buttons; caption rules. `ccl` suite: `ribbon_a_button_whose_letters_are_all_taken_gets_a_free_key`. Pictures before and after: `DN1Build/ribbon-space-2026-12-16/{before,after}` (outside the repository).
* **Manual:** the ribbon's tabs and groups (`ide-tour`, `keyboard-shortcuts`), the full menu list, `ribbon_collapsed` and `appearance.density` (`settings`), Undo the Last Replace All (`code-editor`), saving and recovering forms and handler Undo (`form-designer`, `object-inspector`), build tool labels and the "did not build." notice and where CCL comes from (`building-running`), the `ghc` label and `cabal update` (`haskell`), Web origins, Copy HTTP Command with Token and the agent limits (`mcp`), the plain-HTTP key question (`ai-assistant`), two December sections in `whats-new`. A real Haskell build labels every row `[ghc ...]`, cabal's own lines too (not `[cabal ...]` as the entry of 2026-12-15 says). Screencast rows: `docs/tools/screencast/ide/features.toml` (the five rows of the delta report and the two new headings).
* **Flaky test (`ide_settingsio`):** opening a settings file in a new folder started cargo builds of the data and default packages into `<folder>/packages`; under load they were still writing there when the test removed the folder (`Directory not empty`). The test's settings now turn the packages off, so no cargo starts.

## 2026-12-16: RCL is now CCL, the Common Component Library; all Rust code is formatted

The library is used from Python, Go, Nim, Zig, OCaml, Haskell and Craw as much as from Rust, so "Rust Component Library" described it badly. Every name changed in one pass, with no aliases for the old ones: crates and packages (`ccl`, `ccl-macros`, `ccl-capi`, ...), the C library (`ccl.dll`, `libccl.so`, `libccl.a`, `ccl_data.dll`, `ccl_design_ccl_*.dll`), the C names (`ccl_*`, `CCL_*`, `Ccl*`), `ccl-bindgen` and `ccl.h`, the binding modules of every language, environment variables (`CCL_PATH`, `CCL_WIDGETSET`, `CRAW_CCL_LIB`, ...), style files (`.ccls`), the Android host (`dev.finalforge.ccl.CclActivity`, `CclInput`, `ccl-host.dex`, rebuilt), `CCL.md`, `docs/src/ccl` and the `/ccl/` part of the online help, the installed `{app}\ccl` and `{app}\ccl-runtime` and the runtime cache (`<cache>/FinalForge/ccl-runtime`, so runtimes compiled under the old name are never picked up). Entries below this one name the old paths.

* **Formatting:** `cargo fmt` over the workspace, `bindings/capi`, `packages/*`, the samples, `docs/gen` and `examples/android-hello` (a separate commit before the rename on the build server), and again after it. `.github/workflows/ci.yml` checks it again (`cargo fmt --all -- --check`, also for `bindings/capi` and the packages). No test depended on the old line breaks; the old-product guard (`rename_guard`) now allows this task's prompt in `docs/superpowers`, which names the earlier rename.
* **The rename:** `scripts/rename/ccl.py` (dry run, token report, apply) with the word rules: `circle`, `superclass`, `srcline`, `rclick` and `ErrorClick` stay; `librcl`, `-lrcl`, `-Drcl`, `uses_rcl`, `dllrcl_stubs`, `\nrcl` change. `scripts/rename/ccl-allow.txt` lists what keeps the old name and why (history, the upgrade code, the installer's cleanup, the ids inside saved data `RCLI`, `RCLR`, `RCLDLT1` and `RCLMEM1`, which old forms and files need). `crates/final-forge/tests/suite/ccl_guard.rs` fails on the old name anywhere else and checks the list. Lockfiles were updated by cargo (`cargo update --workspace`; no version changed; `samples/{charts,todo,python_lab}` and `samples/polyglot/showcase` gained the `cc` entries their stale locks lacked).
* **Projects made with 0.1.0 (`forge_kit::ccl_upgrade`, `designer/ide/ccl_upgrade_ui.rs`):** opening one asks once, lists the files (manifest, sources, forms, `.rcls`, settings, Android files, any language), copies each into `.forge/rcl-to-ccl-backup` and rewrites them with the same word rules; the Android `rcl-host.dex` is replaced by the new one. No changes nothing and is not asked again in that session. Tests: `forge-kit ccl_upgrade::tests` (accept, decline, already on CCL, never used the library) and `final-forge::suite ide_ccl_upgrade`.
* **Installer:** `[InstallDelete]` removes what 0.1.0 installed under the old name: `{app}\rcl`, `{app}\rcl-runtime`, `rcl_data.dll`, `rcl_design_rcl_net.dll`, `rcl_design_rcl_charts.dll` and `{app}\craw\rcl.dll`; the AppId is the same. Test: `ccl_guard::the_installer_removes_only_what_v0_1_0_installed_under_the_old_name`.
* **Documentation:** README, `CCL.md`, the help's index and CCL pages, the FAQ and the Craw guides explain the name and that every supported language uses the library; What's New says what happens to old projects. The screencast scripts got the same mechanical rename (the narration's pronunciation is now "C C L"); the videos are not made again yet.
* **Not regenerated:** the checked-in bindings are generated on Windows, so they got the text rename instead of a new run of `ccl-bindgen`. The help's CHM/PDF/EPUB output and the screenshots and videos that show the old name are made again with the next release build.
* **Craw** (`/mnt/c/Code/Craw`, not committed): `src/cclcache.rs`, `lib/ui.craw`, the Android templates, `CRAW_CCL_LIB`/`CRAW_CCL_DIR`, the container test and the docs, only the changed lines.

## 2026-12-15: All scripts are in `scripts/`

`tools/` is gone and `installer/` holds only `FinalForge.iss` and the stage: their scripts moved to `scripts/` under the same names (`tools/linux`, `split`, `rename`, `perf` and `skia-gallery` as subfolders). `docs/build.ps1` and `docs/build.sh` are `scripts/build-docs.ps1` and `scripts/build-docs.sh`. The helpers of the help and the screencasts stay in `docs/tools`. Older entries below name the old paths. `scripts/perf/run.sh` started in the wrong folder, so `--real` measured only the tools folder; it measures the repository now.

## 2026-12-15: First wave of the enhancement list: data loss, wrong results, trust

Items are numbered as in `docs/superpowers/2026-12-15-rust-enhancement-list.md`, which marks what is done and what is left.

* **Form units (1, 2, 16-18, 146 in part):** `forge_kit::lang::forms` has `read_if_exists`, `unit_or_new`, `save_unit` and the rename helpers; every language uses them. Only a missing file makes a new unit. A rename touches the definition, its registrations and calls on the form.
* **RCL (5, 6, 25, 27-31, 111):** `ControlBase::anchor_base` keeps the design bounds apart from the placed ones; `ComponentBase::rejected` keeps values a load could not apply; `App::rename`; a method name can have a handler per event type; `rcl_run_background_ex` in the C ABI. A handler that uses a destroyed control now fails by itself, the form's others go on.
* **Terminal and trees (32-34, 35 in part, 49, 58, 60, 98):** reflow, sparse marks, a reader that waits at 1 MB, trimmed history rows (1,960 to 586 bytes a row in the test's sample). `NodeId` holds a reuse count above bit 24: it is not a position.
* **Databases (3, 7-12, 22-24, 44-47, 69, 94 in part):** `sqltools::reserved` has the word lists; savepoints in BatchMove; PostgreSQL session settings are replayed on a new connection. `IdeFeature::may_close_file` is asked on every way a file closes. SQL Server and MariaDB statements were not run against servers.
* **IDE (4, 13-15, 19-21, 26, 36, 40, 41, 62, 75):** designer edits have step numbers that renames and handler code follow; `IdeEvent::ActiveRootChanged`; diagnostics of an older text move with the edits since (rust-analyzer does not send unchanged ones again); settings merge key by key.
* **Builds, tests, debugger (37-39, 42, 43, 48, 64, 65, 126, 137):** `workflow::capped_lines` is the one line reader; `ProcessTree::cpu_ms` on Windows (compiled, not run there); packages honor `SOURCE_DATE_EPOCH`.
* **Assistant and MCP (80, 82, 84-87, 90-92, 132):** `Git::restricted`, one table of files that run code (`workflow::trust`), trust changes refused while agent input runs, `mcp_origins`.
* **Dependencies (143, 152):** unused declarations removed from 16 crates (the resolved features are the same); libraries with advisories updated in every lockfile; `.github/workflows/advisories.yml` checks weekly. `THIRD-PARTY-NOTICES.txt` is to be generated again before a release.

## 2026-12-15: The borrow explainer works with rust-analyzer

* **Lost errors (`lsp/handlers.rs`, `lsp/decorations.rs`, `LspState::published`):** rust-analyzer offers pulled diagnostics (`textDocument/diagnostic`) without being asked to, and its answers leave out `cargo check`'s errors. The IDE asked after every load, save, edit and scroll and replaced the file's diagnostics with the answer, so borrow errors lost their squiggles, Problems rows and `?` markers. A file the server publishes diagnostics for is no longer asked about, and an answer already under way is dropped. Servers that only answer (TypeScript 7's) work as before.
* **Hidden marker (`codeedit/render.rs`):** the `?` was drawn in the error color on the line's error dot and could not be seen. A character mark in the dot's own color now replaces the dot.
* **Tests:** `ide_borrowviz_real` (ignored: needs rust-analyzer) runs the explainer and the ownership view against the real server; `a_character_mark_in_the_error_color_replaces_the_error_dot`.

## 2026-12-15: Haskell builds: no relative-repository warning; messages name their tool

* **cabal.project (`haskell_cache::repository_url`):** the RCL no-index repository's `url:` is absolute in cabal's documented forms (`file+noindex:C:/...` on Windows, `file+noindex:///...` elsewhere) when the project's path is plain ASCII without a space, `%` or `#`; otherwise it stays relative (`file+noindex:./.forge/rcl-repo/<key>`), since cabal does not URI-decode these paths. Removes cabal's "repository path is not absolute; this is fragile" warning for ordinary folders. Projects still share one build of `rcl-ffi` in cabal's store (the block differs only in the folder). Tests: `the_repository_url_is_absolute_when_the_path_is_plain`; the two-projects test compares the blocks with the folder masked.
* **Messages pane labels (`ide::tool_message`):** a build's messages are labeled with its build tool (`[cabal Warning]`, `[nimble Error]`) instead of always `[rustc ...]`; Rust builds (cargo, rustup, Android) keep `rustc`. Test: `messages_name_the_tool_that_reported_them`.
* Not changed: cabal's "The package list for 'hackage.haskell.org' does not exist. Run 'cabal update'" stays: the IDE does not download the Hackage index on its own.

## 2026-12-15: A build without a bundled RCL finds the checkout it sits in

* **RCL location (`forge_kit::codegen`):** `install_root_with(exe_dir, source_dir)`: the RCL bundled beside the executable, else the compiled-in folder when it is an RCL folder on this machine, else an RCL checkout up to five folders above the executable (`checkout_rcl_dir_above`), else the compiled-in path as before. A Windows build cross-compiled on a Linux server and run from `dist/<server>/windows-release` in the repository used to give new projects the server's path (`rcl = { path = "/home/.../crates/rcl" }`: "no matching package named `rcl` found" from rust-analyzer and the build); it now uses the repository. `rcl_missing_in` follows the same order. Test: `a_build_without_a_bundle_finds_the_rcl_checkout_above_it`.
* **Build notice:** a build that fails before the compiler reports anything (a manifest or dependency error) said "did not build: 0 error(s)."; it now says "did not build." followed by cargo's last `error` line from Messages.
* **Sample data:** a real Windows user name in comments and a debugger test became `A12345678` / `A12345~1`; `examples/android-hello` no longer names a home folder for its release keystore (the environment variables are in a comment).

## 2026-12-15: The ribbon fills its width

* **Overflow groups (`rcl::ribbon`):** new `RibbonGroup::overflow` (builder `.overflow()`). Such a group takes the width the other groups leave after they are planned (it asks for only its caption while they shrink): whole columns of small buttons from its first button while they fit, then the start of a column, then, with at least 96 px left, one column of captions cut with "..."; the buttons that do not fit are in a narrow drop-down button (18 px, a framed chevron) at its end, whose menu holds only them. With no room for a column it is a collapsed drop-down group as before. `GroupLayout::more_from` is the first button in the drop-down; a group can now have both buttons and a `button`, and keyboard stops, hit tests and painting take both.
* **IDE:** each tab's "All commands" group is an overflow group, so the space right of the curated groups shows commands instead of staying empty (Home, Tools and View at 1400 px now show 3 to 9 of them).
* **Small buttons without an icon** no longer leave an empty icon slot; ribbon captions that are cut end in "..." (`label::ellipsize`) instead of being clipped.
* **Tests:** `rcl` suite `ribbon_an_overflow_group_*` (fills the width and keeps the rest in its drop-down; no drop-down when all fit; collapses with no room; the drop-down is a stop and its buttons are not drawn). Pictures: `ribbon_shots`.

## 2026-12-14: Classic menu bar is the default

* **Classic menu bar by default:** the ribbon is now opt-in. A fresh start shows the classic menu bar; the ribbon is switched on with View > Appearance > Ribbon, the ribbon's View tab or either right-click menu, or `ribbon=on` in the settings file. The setting is now `Settings::ribbon` (default off, `ribbon=on` written only when on); an old `ribbon=off` line still loads, as off. The ribbon itself, its keys and its right-click menus are unchanged.

## 2026-12-14: Ribbon interface

* **Ribbon:** the graphical IDE (skia, win32, gtk, qt) opens with an `rcl::ribbon::Ribbon` above the tool bar instead of the menu bar. `ide/ribbon_ui.rs` makes it from a curated table (tabs File, Home, Project, Design, Code, Debug, Data, Tools, View, Help; commands named by their stable ids; sizes and icons from `iconbar::command_icon`) and the command registry (`Ide::command_catalog`): captions, hints with keys, enabled and checked state (`Ide::command_state`, the one rule the menus and the catalog share), pushed on idle and after each command and toggle. Every menu command the table does not place is in an "All commands" group on the tab of its menu. Design shows while a form is in front, Code while source text is. Buttons run `Ide::execute`.
* **View > Appearance > Ribbon:** new `IdeCommand::ToggleRibbon` (in the registry, so the command bar and MCP list it) switches live between the ribbon and the menu bar (`FormBase::set_menu_bar_visible`: the menu stays, so shortcuts and access keys work) and saves the choice as the setting `ribbon` (`ribbon=off` is written only when off). The terminal IDE (`tui`, `text`) has no ribbon and ignores the setting.
* **Keys:** an Alt tap (down and up with no other key between) shows the key tips and leaves the keyboard where it is; the tab's letter, then a button's letter run the command, Esc steps back and gives the keyboard back. Alt held with a tab's letter (Alt+F: File) opens that tab. Every other chord with Alt or Ctrl (Shift+Alt+F, Alt+Left, Alt+Enter, AltGr+letter) goes to the shortcuts and the focused control as before. Ctrl+F1 collapses and expands the ribbon (a user's own Ctrl+F1 binding wins) and is saved as `ribbon_collapsed=on`.
* **Ribbon fixes (review):** a click on the ribbon no longer takes the keyboard focus; the groups of a collapsed ribbon close on a click anywhere else (they still push the editor down while open); the form/code switch, the Problems, Tool windows and Editor aids groups moved to the View tab so no command is hidden with its contextual tab; the ribbon's size follows the UI size setting (the metrics grow with the control's font); tab letters are the key tips (Help is `He&lp`); Notices "Show" buttons are captioned apart; a collapsed group's menu keeps the entries of split buttons; accessibility keys take more than 255 buttons per group; on Windows the ribbon no longer lets Alt open the system menu and Alt+letter does not beep (unverified on real Windows), and a snapped or maximized window keeps its size when the menu bar goes.
* **Language:** the tab, group and button captions follow the language live; German and Spanish strings added.
* **Right click to switch (ribbon and menu bar):** a right click anywhere on the ribbon offers "Use Classic Menu Bar" (same path as ToggleRibbon) and "Collapse the Ribbon" / "Expand the Ribbon" (same path as Ctrl+F1); with the ribbon off, a right click on the menu bar offers "Use the Ribbon". New rcl events: `Ribbon::on_context` (`RibbonContextArgs::pos`, form coordinates; the control answers `context_popup`) and `FormBase::on_menu_bar_context` (`MenuBarContextArgs::pos`, fed by `InputEvent::MenuBarContext`). The skia front end hit-tests the bar row (`widgetset::menu_bar_row`); win32 takes `WM_NCRBUTTONUP` with `HTMENU` (`widgetset::is_menu_bar_hit`) and swallows the matching down. GTK and Qt draw a native bar and do not raise it yet; the terminal front ends are unchanged. Unverified on real Windows. `NoGui` records shown popups (`popups`) and can pick an item by index (`popup_pick`). German and Spanish strings added. Tests: `ribbon` (rcl: right click raises the event with the position, bar row hit-test, form event), `ide_ribbon` (items, switch both ways and saved, collapse and expand, translated).
* **Tests:** `ide_ribbon` (default on at the time, setting, live toggle and restart, coverage of every menu command, button runs its command, state and context tabs after a document switch, shortcuts with the menu bar hidden, key tips, collapse, German), `ribbon_ui` unit tests, settings round trip.

## 2026-12-04: Fixes from the tutorial screencast recordings

* **Source Control:** the Commit button's click ran the commit while the button was taken out; the caption update panicked (`app[button]`). The click now waits for the button (`defer_until_back`). Test: `ide_scm::the_commit_button_commits_without_touching_itself_while_it_is_taken_out`.
* **Dialogs:** `App::escape_closes_modal`: Escape in a modal form with no Cancel button closes it like its close request; a form with Yes or No buttons keeps asking. `ide_dialogs_close` drives every command that opens a dialog (scratch HOME, nextest only) and closes it with Escape and with the close request.
* **Command palette:** `CommandPalette::show` drops a popup that a modal hid or destroyed without a deactivation.
* **Quick pick dialogs** (Switch/Delete Profile) are sized to a short list.
* **Paths on screen:** `lang::shorten_home` and `lang::display_path` (`~`; `%USERPROFILE%` on Windows) in Check Environment, Options > Environment, the Output pane's Running line, Messages and Uninstall Package. Copy actions keep real paths.
* **Borrow explainer:** `cargo check` findings (Problems: Analyze Whole Project) carry their spans (`Problem::detail`) and reach the open editors and the explainer through `Ide::set_checker_findings`; an edit of the file drops them.
* **Status bar:** a fit-room message gives room back before other items are hidden (`hidden_for`).
* **Other:** `analyzer_start=manual` also holds `start_session_for`; MCP audit lines in Messages follow `mcp_audit_log`; the first-run tip is `Severity::Info`; `cmd: open` of a non-form file opens an editor tab; `select <FormName>` selects the root; class diagrams include the struct of `rcl::form!`; Show Table in Schema Diagram queues the diagram command after the explorer's (the explorer was taken out) and selects the table; Create Data Module saves a project unit; `Del` on an inherited component says why in the status bar; the Craw designer reads a form again after a timeout instead of a modal failure; a package build quiet for two minutes says what it may wait for; US spellings in the sources and guides.

## 2026-11-25: RCL's C library is named `rcl` (was `rcl_capi`)

* **File names:** the library `bindings/capi` builds is `rcl.dll` (import library `rcl.dll.lib`), `rcl.lib` (static), `librcl.so`, `librcl.a`, `librcl.dylib`; the Zig import library is `rcl_zig.lib`; programs link it with `-lrcl` (Go's `#cgo windows LDFLAGS`, Haskell's `extra-libraries`, Zig's `linkSystemLibrary("rcl")`, Nim's `passL`). On Android the activity is `librcl.so` (`android.app.lib_name` = `rcl`). No fallback to the old names: a runtime cached under them (`rcl-runtime/...`) is rebuilt, because its expected files are missing.
* **Crate:** the package stays `rcl-capi` and the folder `bindings/capi`; its `[lib] name` is `rcl`. Its RCL dependency is renamed `rcl_core` (`rcl_core = { package = "rcl", ... }`, features `rcl_core/...`), so the crate's own name and its dependency's do not clash; `lib.rs`, `rcl-bindgen.rs`, `build.rs` and the code Final Forge writes into a project's runtime crate (`register_packages`) use `rcl_core::`. Headers (`rcl.h`, `rcl_classes.h`), the `rcl_` function prefix and the `RCL_CAPI_LIBRARY` / `CRAW_RCL_LIB` variables are unchanged.
* **Everywhere else:** the language crates (Nim, Zig, Go, Haskell, OCaml, C++, Python, Craw), the bindings (Python `library_name()`, Go, Nim, Zig, OCaml, Haskell), templates and samples, the Android NDK templates, the installer (`build-installer.ps1`, `FinalForge.iss`), `tools/build-windows-on-dn1.sh`, `tools/build-rcl-staticlib.sh`, `tools/craw-charts-runtime.sh`, the third-party-notices generators and the guides. Craw (separate repository) loads `rcl.dll` / `librcl.so` and links the static crate as `--extern rcl=.../librcl.rlib`.

## 2026-11-20: Terminal IDE polish (layout, icons, designer, dialogs, keyboard)

Everything below is on the terminal widgetset (`rcl::widgetsets::tui`) unless it says otherwise; the GUI looks and behaves as before except where named. Report: `docs/reports/2026-11-20-terminal-ide-polish.md`.

* **Layout:** dock columns follow the terminal width and collapse when narrow (`layout::terminal_columns`, `terminal_bottom_rows`, `Ide::fit_terminal`); the bottom pane (Messages, Terminal, debugger) takes a third of the screen height. Splitters grab on any pixel of their cell and drag with the terminal mouse. The menu bar is packed and overflows into a `»` menu; Alt+letter still opens a menu hidden under it. A window opened over the main form (command bar) stays active when the widgetset refits the form. The IDE paints its own panels dark on a dark terminal (`theme::follow_terminal`, `ide_dark`); dialogs keep the IDE visible behind them.
* **Editor:** a squiggle on a terminal without curly underlines is a plain tinted underline (it was a red half-block wall); squiggles sit on the row of their letters, with find, bracket and occurrence highlights, a cell-wide overview ruler and the error lens; underline color follows each curly run. New `Canvas::tint_cells(rect, color)` (default: nothing) paints a tint behind drawn text on a character canvas. Text on a row below a tall clip is cut, not nudged onto the last row (a code lens made the editor drop a line). A `ScrollBox` scrolls by whole cells on a whole-cell screen.
* **Modal fit:** modal forms are fitted to the screen. New `Widgetset::max_modal_size(&App) -> Option<Size>` (default `None`; the terminal returns the screen) and `rcl::cellfit` (`fit_form`, `snap_form`): captions that do not fit grow their control, what sat to the right moves along, a row wider than its parent gives the excess back from its text boxes, a caption past the parent edge is clamped, hidden controls are scrolled to. Controls placed by pixels snap to the grid; options pages use a cell-grid layout.
* **Cell rule for controls:** a control under one and a half rows is one cell row; a one-line `Label` or `StaticText` sits on the middle row of its box; an auto-sized control grows about its middle (a label designed 15 px high stays on its edit's row); a textual button keeps its caption on its row at every height (a two-row button is one bar on the caption row, a default button on a panel of its own color is a bar a step off it); tabs are whole rows; DB navigator buttons, `DBRadioGroup` and `DBLookupComboBox` draw characters; an unchecked box is empty; check boxes at a control's left edge toggle like the rest.
* **Icons, one symbol per icon group (`rcl::comctrls::cell_icons`, `cell_kinds`):** toolbar buttons (distinct symbols for every IDE tool button, tight symbol toolbars), tool palette entries (`class_icons::cell_symbol`), the command palette, completion kinds, outline and database kinds, tab image slots, status bar panels, menu items (`menu_item_cell_glyph`), list boxes and list views (row images), tree rows, header and sort marks, gutter marks, breadcrumb kinds, form tabs, welcome recent symbols, inspector drop-downs and categories, button glyphs; chevrons replace ASCII `v ^ >`. `Name -> symbol` groups share one symbol and no symbol serves two groups (test `every_symbol_names_one_kind_of_icon`); a test checks every icon name the IDE writes has one. New `cell_icons::glyph`, `captioned`, `Button::cell_symbol`, `forge_kit::lang::project_langs::cell_glyph`. `ImageList::set_cell_glyph` / `cell_glyph` / `slot` give an image index a symbol (shared by tabs, page controls and list boxes); `iconhook` draws symbols on a cell canvas.
* **File kinds (`rcl::filekind`):** one table of 66 kinds (`FileKind`, `KINDS`: Lucide icon, tint, terminal symbol; `file_kind`, `folder_kind`, `path_kind`, `kind_of`, `from_reference`, `add_images`) used by the GUI and the terminal: Projects tree (`code::kind_image`, `path_image`, `name_image`), editor tabs (`refresh_doc_image`), Problems, Search Results and Go to File rows, file browser, changes tree, command bar files, recent projects. The command bar's private `file_icon` helper is gone; it uses `filekind`.
* **View > Toolbar (`appearance.toolbar`, `SET_TOOLBAR`, `Ide::set_toolbar_visible`):** shows or hides the tool bar row on the GUI and the terminal, persisted; the GUI inventory fixture records the command.
* **Form designer on the terminal:** the transparent design surface no longer paints over the form; frame, caption and menu row in cells; cell grid with corner handles, rubber band, new controls and key nudges in whole cells; selection tinted with its text kept (ring tint for large selections); non-visual components in a strip under the frame; guides shown; a bright frame and a name for caption-less roots; a click does not nudge the control (no modified flag, no undo step); the inspector refreshes after a palette drop and its drop-down lists open on the first click and pick; the structure tree draws whole rows. **API:** `designer::design_origin()` is now `design_origin(&dyn TextMetrics)` (callers pass `app.metrics()`).
* **File browser (`widgetsets::tui::filebrowser::FileBrowser`):** open, save and folder dialogs browse folders on a terminal (filter, completion, double click); the folder chooser picks the highlighted folder; a name filled from the list goes when the selection moves on.
* **Sweep fixes:** the Find bar's options are cell-aligned and typing replaces the seeded word; Restricted Mode banner buttons and Problems filter boxes fit their captions; breadcrumb labels keep their size; popup menus put a caption's tabbed shortcut in the shortcut column; Projects and Structure trees select the whole row; font dialog preview waits for its sender; popup lists open after the mouse release; the footer says when Alt+K waits for a key; one toast at a time and a shorter status message; git tree colors are legible on any skin; Generate Message is icon-only on the grid (no longer overlaps).
* **Keyboard (`widgetsets::tui::keyfall`; `rcl::widgetset::set_shortcut_display`, `display_shortcut`):** keys a terminal cannot send have stand-ins: Alt+K then a key is Ctrl+Shift+that key (Esc cancels), Alt+PageDown / Alt+PageUp are Ctrl+Tab / Ctrl+Shift+Tab (Alt+Shift+letter is left to the IDE's own bindings), and menus, the footer and the command palette show them (other widgetsets show the shortcut as written). On Windows only the keys Windows Terminal keeps are shown as stand-ins (`keyfall::set_lacking`). Ctrl+Alt+letter keeps its modifiers; Shift+F10 and the menu key open the context menu.
* **Paste:** a paste (bracketed, or a burst of key events on the Windows console, `keyfall::paste_runs`) is Ctrl+V on the pasted text.
* **Bug fixes outside the terminal:** Check Environment and the install dialog's workers no longer answer into a reused form id (they could close an unrelated form); the GUI design surface's anchor pins no longer ask the busy widgetset for metrics while painting (panic `widgetset is in use` in the GTK draw); `gui-inventory.txt` has the View > Toolbar line; Clippy cleanups in code added since 247642e.
* **Tests:** new suite modules `tui_designer` (15), `tui_layout` (9), `tui_sweep` (16), `tui_dialogs` (8), `tui_forms` (5; sweeps run on 8 workers; `GAPS` lists the forms with known findings), a larger `tui_audit`, and `filekind` unit tests (4) plus cell tests in `widgetsets/tui/tests*.rs`. Headless tui_ suite 62 of 62, `cargo test -p rcl --lib` 826 of 826.

## 2026-11-19: `final-forge-tui`, and the terminal IDE finds its console on Windows

* **Terminal IDE (`final-forge`, new `crates/final-forge-tui`):** `final-forge-tui` is a tiny launcher (std only, no dependencies) that starts the `final-forge` beside it with `--widgetset=tui` and the arguments it was given (on Unix it replaces itself with the IDE; on Windows it waits and returns the IDE's exit code). The installer ships it next to `final-forge.exe` (built with the `tui` feature, so there is still one IDE executable) with a Start Menu entry *Final Forge (terminal)*. On Windows, `--widgetset=tui` or `RCL_WIDGETSET=tui` now attaches a console (`rcl::startup::attach_parent_console`, which also works when a launcher passed its standard handles on; before, the windowed program found no terminal and fell back to the text widgetset), and shows no splash window and no crash dialog; use `final-forge-tui` on Windows, since the shell does not wait for the windowed `final-forge`. New `final_forge::terminal_requested`. All other modes are unchanged.

## 2026-11-19: Terminal pane mouse release in SGR mode

* **Terminal control (`rcl::extra::terminal`):** in SGR mouse mode (`CSI ? 1006 h`) a button release is now reported with the button that was released (0 left, 1 middle, 2 right, final `m`), as xterm does, instead of button 3. A program in the IDE's Terminal pane that relied on button 3 on release in SGR mode now gets 0, 1 or 2. X10 and other modes still send 3 on release. This is visible in the GUI Terminal pane and is a deliberate fix, made while the control was prepared for the terminal widgetset.

## 2026-11-12: Background tasks, related tests, large files, macros, run chains, settings export, step filters, Problems, line staging

* **Background tasks (`ide/features/bgtasks.rs`):** a registry (`bgtasks::register` with a cancel action, dropped when the job ends) feeds a **Background Tasks** tab (Task, Elapsed, Progress, State), a **Tasks (n)** status bar chip (setting `bgtasks.chip=false` hides it) and the commands *Background Tasks: Show / Cancel Selected / Cancel All*. Existing cancel commands (SQL editor, Test Explorer, Profiler) have not moved onto the registry yet. Guide: `background-tasks.markdown`.
* **Go to Related Test or Source (`features/gototest.rs`):** name-based (Rust also uses the `mod tests` block) for Rust, Go, Python, JS/TS, Haskell, OCaml, C and C++; a filterable list for several matches; no default key. Guide: `go-to-test.markdown`.
* **Large File Mode (`features/largefile.rs`):** over `largefile.threshold_mb` (5) a file opens as a plain text tab (no highlighting, minimap, folding, wrap, sticky scroll, bracket colors, inlay hints, no language server), with a **Large file** status item and *Large File Mode: Enable Features for This File*; over `largefile.ceiling_mb` (512) it is refused; `largefile.enabled=false` restores the old 32 MB prompt. The file is still read on the interface thread. Guide: `large-files.markdown`.
* **Hotkey Macros (`features/kbmacros.rs`, Edit > Hotkey Macros):** record, stop, replay, replay N times (up to 10,000), save by name (`macros.saved.<name>`, 30 at most), delete, clear; at most 2,000 events and 256 KB; one replay is one undo step; Undo, Redo and completion stop a recording. Guide: `keyboard-macros.markdown`.
* **Run configurations (`features/runcfg/sequence.rs`):** `before = ["task:<name>", "config:<name>"]` steps and `compound = [...]` configurations; shared steps run once, a failed step stops the launch, loops and nested compounds are reported; *Run: Stop All Launched Configurations* (`Ctrl+F2`) and *Run: Show Launch Steps of the Active Configuration*; refused in an untrusted folder. Guide: `run-configurations.markdown`.
* **Settings export, import and profiles (`features/settingsio.rs`):** `.ffsettings` files (settings, keymaps, snippets, themes; no paths, trust or secrets), an import preview before applying, and named profiles in `profiles/` beside the settings file. Guide: `settings.markdown`.
* **Debugger step filters (`features/stepfilter.rs`):** Step Into out of library and std frames (20 in a row at most), `debug.skip_library_frames`, `skipFiles` globs in `.forge/debug.json`, skipped frames dimmed in the Call Stack. Guide: `debugging.markdown`.
* **Problems (`features/inspect.rs`):** `forge-ignore` and `forge-ignore-next-line` comments, the project's `.forge/problems.json` ignore list, *Show Suppressed Problems*; *Problems: Analyze Whole Project* (`cargo check`, `tsc --noEmit`, `go vet`, `ruff check`, or `problems.analyzeCommand`) as a background task, refused in Restricted Mode. Guide: `problems-inspections.markdown`.
* **Stage selected lines (`features/linestage.rs`):** *Git: Stage / Unstage / Revert Selected Lines* in diffs (Revert keeps a stash copy first). Guide: `source-control.markdown`.

## 2026-11-12: Class and module diagrams for readers of every language

* **Module Dependencies (`uml/modules.rs`, `scene::module_scene`, `ide/uml_ui.rs`):** the default module list was "modules exactly two segments below the root", so every project with a `src/`, `lib/` or `app/` folder (Python, Haskell, OCaml, Zig, Nim, TypeScript, Go, C++) drew an empty diagram and a Rust crate lost its root module. It is now the modules that hold something or take part in an import (the crate root included), at the deepest depth with at most 60 boxes (`MAX_MODULES`), folders standing for what is below them (a synthetic **folder** box, an import to a module not drawn counts as the box standing for it), the shared folders (`proj::src`) left out. The diagram follows the default choice (`DiagramDoc::auto_scope`, chosen again on each refresh); an old file whose list matches no module joins it. Scope line: module and import counts, how many modules were grouped, how many imports are in red.
* **Mutual dependencies:** red edges are the edges inside a strongly connected group of two or more drawn modules; a group bigger than 6 (`SMALL_RING`) marks only the pairs that import each other directly. New option `mark_cycles` (check box **Mark mutual dependencies**), legend page for module diagrams, tooltip sentence on the red line. The old status message "N module dependencies are on cycles" is gone.
* **Module summaries** count every kind by its own name (`union`, `alias`, `error set`, `class`, `typeclass`...) and list up to 6 (3, 0 for large diagrams) type names; "(no items)" only for a module with nothing.
* **Language-aware noise (`uml/notation.rs`):** Haskell (Show, Eq, Ord, Functor...), Python (object, ABC, Generic, Protocol...), Go (error, Stringer), C++ (`std::` bases), Nim (RootObj...), JS/TS (Object, Error...); the check box caption and hint name them; Zig and OCaml have none (the box is disabled with a hint). Outside supertraits of typeclasses, traits and interfaces are written in the box (`extends Num`), the noise filter applies to them too.
* **Notation:** `notation::render_type` writes the model's Rust-like types in Haskell, OCaml, Python, Go, Zig, Nim, TypeScript/JavaScript and C/C++ notation in member rows, enum payloads and alias titles (the model keeps one normalized form, so `Set`/`Vector` read as lists). Module names: the project's name and a repeated file/folder name are dropped for non-Rust languages (`py::shop::models::models` reads `shop.models`), made unique when two would read alike; identities stay full paths.
* **Edges:** relations of one kind between the same two boxes are one `Edge` with `parts` (role, multiplicity) and a label naming up to 22 characters of fields or `N relations`; tooltip lists them. Self-references are one loop with cut corners at the right of the box, labeled beside it, included in the diagram's bounds. Labels that would overlap move down.
* **Method dependencies:** a class diagram with no relation that has dependencies between its types says so in the scope line and shows a button *Draw the N method dependencies*; new Zig, Nim and C class diagrams start with them on.
* **Big diagrams:** `LayoutMode` (Auto, Layered, Compact; check box **Compact layout**): `layout::LayoutOptions::aspect` wraps wide layers and cuts the stack of layers into side-by-side bands to the window's aspect; Auto uses it for a strip worse than 1:3 or when the fit zoom is below 50 % and wrapping gains 25 %. The automatic layout is saved in the diagram file (up to 400 boxes) and made again when fewer than 60 % of the boxes have a saved place. A hint at the bottom (*Showing part of the diagram: press F to fit it all, or click the overview*) and an overview with the window's frame when the window shows only part; <kbd>F</kbd> fits.
* **Docs:** Model views has the Call Hierarchy key per key profile, the notation, Module Dependencies and Big diagrams sections.
* **Limits:** notation is rendered from the model's normalized types (lossy for container kinds and pointers); method rows keep `name(param: T): R` in every language; module summaries of 60+ boxes list no type names; the Compact choice is not remembered per window size (Layout lays out again).

## 2026-11-12: EditorConfig and dropping files onto the IDE

* **EditorConfig (`forge-kit/src/editorconfig/`, `ide/editorconfig_ui.rs`):** a pure, hand-written implementation of the specification: sections with globs (`*`, `**`, `?`, `[seq]`, `[!seq]`, `{a,b}` nested, `{1..5}`, escapes, `/` anchoring), `root = true`, nearest-first merge up the tree, `unset`, the indent defaults of the spec, BOM and CRLF `.editorconfig` files, limits (section 4096, key 1024, value 4096), depth bound of 256 folders. Applied to each file when it opens, when an `.editorconfig` is saved in the IDE, within 0.75 s while the tab is in front and before every save: `indent_style` / `indent_size` / `tab_width`, `end_of_line`, `charset` (`utf-8`, `utf-8-bom`, `latin1`, `utf-16le/be`; a file with a byte order mark keeps what the mark says; a charset the text cannot be written in is skipped with a message), `trim_trailing_whitespace` and `insert_final_newline` (one undo step, skipped for read-only editors and for text with NUL), `max_line_length` (ruler, `off` hides the ruler). Precedence: EditorConfig over the IDE's detected indentation, Options tab width and Tidy on Save, but never over what the user chose for the file in the status bar. Status bar item **EditorConfig** (tooltip *EditorConfig: 4 spaces, LF, utf-8*, a click or *File: Open the .editorconfig of the Active File* opens the governing file); Tools > Options > Editor > *Use .editorconfig files* (`editor.editorconfig`, default on). Glob matching is case sensitive on every system; `/**/` also matches one `/`; a header with a trailing comment is invalid (spec 0.17); inline comments after values are part of the value.
* **Dropping files and folders onto the IDE:** `rcl::fileuri` decodes a `text/uri-list` (percent-escapes, `file://`, `localhost`, Windows drives `file:///C:/x`, UNC hosts); the GTK widgetset accepts `text/uri-list` drops on forms with `AllowDropFiles` (copy and link only, so no source deletes the file) and raises `DropFiles` with the position in client coordinates; Win32 and Qt already did. The IDE form opens dropped files in the editor group under the pointer (more than 20 ask first), asks *open as project / add to workspace* for a folder when a project is open, opens it plainly when none is, and opens `.code-workspace` files. Limits: no drop hint overlay, nothing special on the form designer, the GTK signal path is tested through the handler (`deliver_drop`) and not with a real drag.
## 2026-11-12: Hot exit (unsaved-buffer recovery) and scratch files

* **Hot exit:** modified code tabs are mirrored to recovery files under `recovery/<project>/` beside the settings file (a pause of 2 seconds, at most 15 seconds while typing; a worker thread, temporary file and rename; text, caret, selection, encoding, line ends, the file's disk time and hash). A backup goes on save, close without saving and a normal exit. After a crash, start-up and every project open offer **Restore Unsaved Changes** (Restore Selected, Restore All, Discard All, Decide Later; keyboard and screen reader names); a file that changed on disk is restored modified with the Reload / Keep Mine / Compare bar and never overwritten; untitled buffers and vanished files come back as `recovered-<name>` scratch files. Limits: buffers over 5 MB are skipped with a note, 200 files per project, damaged files ignored with a message, per-window lock files so one window never restores another's live buffers (on systems without `/proc` a window counts as gone 30 seconds after its last sign of life), an unwritable folder warns once. Setting `editor.hot_exit` (File > Tidy on Save > Back Up Unsaved Changes), `editor.hot_exit_delay_ms`.
* **Scratch files (command palette: File: New Scratch File..., `Shift+Ctrl+Alt+Insert`):** pick a language, get `scratch-<n>.<ext>` in `scratches/` beside the settings file, opened with that language's highlighting, no language server, outside every project; File: Open Scratch File..., Rename and Delete (command palette).
## 2026-11-11: Bookmarks, structural search, clipboard history, data visualizers, release audit fixes

* **Workspace trust (Restricted Mode):** a folder the user has not trusted is edited but runs nothing its files define: F9 / Compile / installer builds, run configurations, tasks, debugging, test runs, Clippy runs, `go generate`, Run in Terminal, dev containers and remote or WSL builds are refused with a status message, a Messages line and a banner (**Trust Folder & Continue**, **Trust Parent Folder**, **Stay in Restricted Mode**, **Learn more**) above the editor; a **Restricted Mode** status bar item shows while it lasts. rust-analyzer runs with `cargo.buildScripts.enable` and `procMacro.enable` off in a restricted folder and restarts with them on at trust. **File > Workspace Trust...** lists and removes trusted folders (settings `trust.folder.<hash>`, normalized paths, case-insensitive on Windows, a trusted folder covers what is inside it); the scratch project and projects the IDE makes are trusted; **Tools > Options > Security** (`security.workspace_trust.enabled`) turns it off. Tests open projects trusted (`final_forge::open_ide` in debug builds; `FINAL_FORGE_TRUST_ALL=1`, `0` keeps Restricted Mode). Existing recent projects are not migrated: each asks once.
* **Notification history (bell in the status bar, View > Tool Windows > Notifications: Show, `Shift+Ctrl+Alt+N`):** the last 200 status, error and info messages (every `set_status` call, build and program failures, language server failures and failures of worker threads such as the stale scratch output cleanup) with time, severity, source feature and an optional action (Open Messages, Open Output); the bell (a bell and the count) shows `🔔 3` and the accessible name `Notifications, 3 unread`; opening the window marks everything read; Mark All Read, Clear All, Copy, Dismiss, Run Action (`Enter`), filters by severity and by source. Errors that need attention also show as a toast (repeats within 2 seconds are one entry with a count, at most 3 toasts per 10 seconds; `notifications.toasts` = `off` turns toasts off). Memory only, nothing is saved.
* **Bookmarks (Search > More Search Tools > Bookmarks):** Toggle Bookmark (`Ctrl+Alt+F2`), Next (`Alt+F2`), Previous (`Shift+Alt+F2`), a searchable list (`Ctrl+Shift+F2`), Remove Bookmark and Clear All Bookmarks. Marks show in the gutter, follow edits (Undo restores them exactly), cross files, wrap around and are kept in `.forge/bookmarks.json` (relative path and line; session only with no project). The Visual Studio profile has `Ctrl+K Ctrl+N` / `Ctrl+K Ctrl+P` for Next and Previous.
* **Structural Search and Replace (Search > More Search Tools):** a Structural Search page in the bottom pane runs a tree-sitter query (`@match` is the range) over the active file's unsaved text; the replacement is a template (`${name}` inserts a capture, `$$` a dollar sign) previewed on Refactor Preview and applied as one undo step. Limits: 2 MiB and 100,000 lines of source, 8 KiB of query or template, 500 results (a truncated list cannot be replaced), a 2 second budget; nested matches keep the outermost; Java is refused.
* **Recent Locations (Search > More Search Tools, `Ctrl+Shift+E`; `Ctrl+Alt+J` in the VS Code profile):** a filterable list of up to 100 places the caret has been, with path, line, column and the current text; Back returns to where you were.
* **Clipboard History (Edit > Clipboard, `Shift+Ctrl+Alt+Y` in every profile):** the last 20 copies and cuts of the IDE's code editors (memory only, 1 MiB each), kept as *Selection* or *Whole lines*, pasted as a normal paste (one undo step, the system clipboard untouched); Clear Clipboard History. Whole-line copy, cut and paste with no selection insert the line above the caret's line in any tab. `Ctrl+Shift+V` pastes in a terminal as before.
* **Debugger data visualizers:** the Data Visualizer has Table, Plot, Objects, Image and Comparison modes; Locals and Watches load large collections in ranges of 100 and the visualizer 128 rows at a time (Previous / Next); **Capture**, **Compare** and **Clear** keep a snapshot of a table page and list unchanged, changed, added and removed values; **Copy CSV** prefixes a quote to a text cell that starts with `=`, `+`, `-` or `@` (formula injection); the object graph fits on resize and zooms with the wheel.
* **Status bar:** the bar is tinted during a debug session (the accent) and a remote session (teal), off with the setting `status.tint` = `off`; the message panel grows to its text up to a cap and shares a narrow bar's shortage, its full text stays in the tooltip.
* **Editor:** Enter in Haskell indents after layout keywords and aligns inline `let` / `where` / `do` / `of` blocks; brackets and quotes typed inside strings and comments stay literal; **Duplicate Selection or Line** (`Ctrl+D` in the IntelliJ IDEA profile).
* **Menus regrouped:** new submenus **Edit > Text Selection** (Format, Expand and Shrink Selection, Duplicate Selection or Line, Surround With), **Edit > Clipboard**, **Search > More Search Tools** (Recent Locations, Bookmarks, Structural Search and Replace, Open Search Results in Editor), **Debug > Code and Data Views** (Visualize Data, Set Next Statement, Step Over / Into Instruction, Evaluate, Go To Disassembly, Show Inline Values) and **Debug > Debug Adapters** (Debugger Setup, Download Debug Adapter). The manual's pages name the new paths.
* **Craw: Rust Interop template** also has buttons for Craw's own features (data classes with match, pipes, generators, templates and macros, Ok/Err, components, matrices).
* **Code model and Outline:** types declared by the project's `macro_rules!` macros (also from other files of the crate, up to 8 levels deep, 400 expansions per file) and inside `bitflags!` and `cfg_if!` now appear in the UML diagrams and the Outline. Procedural macros, derive output and other dependencies' macros are not modeled.
* **Fixed (files and projects):** replace in files leaves a file that changed on disk since the search alone; a file over 32 MB asks before opening and one over 512 MB is not opened in a tab; Export TODO to Markdown asks before replacing a hand-written `TODO.md`; moving a folder into itself is refused; the settings file is written through a temporary file and renamed; package names starting with `-` are rejected by Add Package's tool mode.
* **Fixed (AI assistant, vault):** an `@file` mention must resolve inside the project (no `..`, absolute paths or links out of it); the credential vault was hardened (no new surface besides error messages).
* **Fixed (release audit, 2026-11-10):** the package HTTP cache keys include the request method; the localization number and date formats are restored on returning to English; Linux packages point design-library dependencies at `crates/rcl`; the Windows installer's timestamp check covers the feature crates and build inputs; printer discovery is bounded to two seconds; package builds are serialized and canceled when their window closes; the Linux profiler keeps inline frames and full source paths. Details: `docs/release-audit.txt`.
* **Installer:** `installer/build-installer.ps1` refuses to package an `installer/stage` older than the sources it was built from (rebuild with `-From build-ide`, or `-Force`).
* **Developer notes:** `FINAL_FORGE_FAKE_DEBUGGER` (a scripted debug adapter) works in debug builds and in release builds with `--features fake-debugger`; `.config/nextest.toml` runs the tests that share the scratch project folder one at a time. See the Tests section of the README.
* **Known limitations (not verified natively):** the GTK physical-keyboard focus after a modal dialog closes passed in the last native run but an earlier failure was never explained (`.omo/evidence/gtk-modal-focus.md`); native GTK and Windows screenshots of Bookmarks, Recent Locations, Structural Search, Clipboard History and the snapshot controls were not captured, and the order of the Capture, Compare and Clear buttons was not seen in the running IDE; in a compact window the status bar may not show the whole "Clipboard history is empty" message (the tooltip has it); Haskell on Windows (the PATH handling and the shared binding cache's DLL snapshot) and the Cabal store reuse across projects were only type-checked; for Structural Search the evidence records engine tests only, with its page wiring and integration tests not yet run and no native use; the release audit records that the Windows installer, the Linux packages and the full test suite were not completed after its fixes, and the package URL and maintainer address are still placeholders (`example.invalid`).

## 2026-10-31: No curl: the IDE's own HTTP client

* **Downloads never use the machine's `curl`.** The debugger and GTK runtime installs, the Rust and tool installers, the package registries, the update checks and the assistant use Final Forge's own HTTPS client (`ureq` with rustls and the bundled web roots; it reads `HTTPS_PROXY` / `NO_PROXY`). A machine with no curl, an old one or a broken one no longer matters.
* **Programs the IDE starts that run `curl` get the IDE's.** At start-up the IDE puts a folder first on its `PATH` that holds a copy of its executable named `curl` (`%LOCALAPPDATA%\final-forge\bin`); started under that name it opens no window and reads curl's command line (the options the IDE and skia-bindings use, and `-K -` configuration on standard input), with curl's exit codes. This is how the build script of the Skia widgetset (its prebuilt binaries are downloaded with `curl`) works on a machine without one.
* **System Check** no longer lists curl.
* **Craw release builds:** `craw build --release` compiled the generated Rust with `-C lto -C codegen-units=1`, which needed 20 GB or more for a 30-line `import ui` program (the whole `ui` library is inlined into one 12,000-line function); a program of over 8,000 generated lines now builds without optimization (2.6 GB, 15 seconds), a smaller one with `opt-level=3` and 16 codegen units. `CRAW_OPT=0|1|2|3|s|z` chooses (`3` is the old full build).
* **Fixed:** the PDF manuals of one process shared a temporary folder (two builds at once broke each other); two Windows-only tests.

## 2026-10-31: Terminal widgetset: rough spots

* **Language tours:** the Rust tour keeps its lessons in a top-level `lessons/` folder (each a `[[bin]]` in `Cargo.toml`, `autobins = false`) instead of Cargo's `src/bin/`, so a new user finds them at once; `src/` holds only the small library the lessons use. Every tour README now has a short "what is where" section. Tours made earlier keep working (lessons are found through `tour.toml`).
* **ComboBox:** the drop-down list never opened in the terminal (a TUI bug, not a test mistake: only owner-draw boxes used the popup list, the others waited for a native list a cell grid does not have). On a character grid every combo box now uses the popup list: click on the arrow, `Alt+Down` and `F4` open it, a click or Enter in the list picks the item. Other widgetsets are unchanged.
* **Popup menus:** the item under the pointer has its own lighter state, distinct from the item chosen with the keys; keys continue from the hovered item.
* **Material hover:** `MdSegmented` (segment), `MdNavBar` (item), `MdCheck` / `MdRadio` (box), `MdAppBar` (menu icon, each action), `MdTextField` (outline, also over its edit) and `MdFab` react to the pointer and to a press; `MdFab` shows its icon. A pointer move writes tens of bytes.
* **Odd sizes:** a clip owns the cells its fill snaps to (it owned the cells a quarter covered, so a 17 px control painted into a neighbor's cell); tested with random moves replayed through the escape-sequence encoder.
* **ListView and TreeView** have a box-drawing frame like `ListBox` (their client area is inset by a cell on a character grid: `ControlBase::grid_cell`, `client_insets`); the gallery tree starts expanded.

## 2026-10-31: Terminal widgetset: hover and pressed everywhere, cell forms, the Material look

* **Hover, pressed and unfocused selection (`tui/skin.rs`):** after each control paints itself the terminal canvas (through the new `Canvas::control_painted`, called by the tree painter) lifts what is under the pointer: the row of a `ListBox`, `CheckListBox`, `TreeView` or `ListView`, the cell of a `StringGrid` / `DrawGrid` (header cells too), the section of a `HeaderControl` or the column header of a `ListView`, the tab of a `PageControl`, `TabControl`, `TabSet` or `TabBar`, the item of the menu bar, the panel of a `StatusBar`. Pressed reverses the row, cell, section or tab. A classic selection in a list that has not the focus is quieter (mixed with the list's own color). Hover lightens a dark theme and darkens a light one slightly (a white row cannot get lighter). Items of popup menus keep the one selection color for the pointer and the keyboard.
* **Cell forms:** `ScrollBar` (thin `│` / `─` track, `┃` / `━` thumb that is gray, accent-tinted under the pointer and accent while held, `▲▼` / `◀▶` ends), `TrackBar` (`━━━●━━`, the part up to the knob in the accent), `ProgressBar` (a bar ending on an eighth of a cell, a moving segment for the marquee style, the percentage when `BarShowText`), `ActivityIndicator` (a braille spinner), `RadialGauge` (a pie glyph before the title), `Splitter` (a thin rule, heavy with a `┇` / `┅` grip under the pointer or held), `ToggleSwitch` (a `◖●◗` pill), `Chip` and `Badge` (pills), tab strips (the active tab in the accent and bold, the others dim, `×` for the close mark), `ComboBox` (a `▾` arrow), `StatusBar` and `HeaderControl` (rules instead of `|`, a quiet band), a `ListView` header (a band).
* **The Material look on a terminal (`tui/material.rs`):** `MdButton` / `MdFab` are pills with half-block edges (`▐` `▌`) in the fill (filled, tonal, outlined, text, elevated), `MdSwitch` a pill with a knob, `MdCheck` / `MdRadio` glyphs, `MdSlider` and `MdProgress` rules (indeterminate: a running segment), `MdTextField` an outlined rounded frame with its label in the top edge, `MdCard` a rounded frame on a tinted fill, `MdAppBar`, `MdNavBar`, `MdSegmented`, `MdDivider`. With `[design] Look = "material"` (or `rcl::material::install`) frames are rounded and rows are one text row high (`styles::tokens::set_cell_rows`, set by the terminal widgetset, so lists no longer get 40 dp rows).
* **Tests:** `tui/tests.rs` asserts on glyphs, colors and attributes for each of the above, and that moving the pointer to the next list row writes a few hundred bytes (the diff encoder), not the screen. Gallery: a *Bars and switches* page, `--colors`, `--hover COL,ROW [--press]` and `--look material` for `--dump`; `samples/tui` has a `material` feature (on).
* **Not done:** the drop-down list of a `ComboBox` was not seen to open from a click in the headless run (not investigated); `Panel` / `GroupBox` borders and `ToolBar` buttons are the generic ones; `Md*` controls have no hover beyond buttons, switches and the slider knob; the pixel-sized `Md*` and scroll bar controls assume their size is a whole number of cells.

## 2026-10-31: Class diagrams of the whole project, and for every language

* **Model > Project Class Diagram:** the types of every module of the project, grouped by module. Above 150 types it asks which crate or module to draw first (the list filters as you type; the first line draws everything anyway). **Class Diagram** on a file whose module declares no types (a `lib.rs` of `mod` lines) now offers the project's modules instead of an empty diagram; the "Choose a module" list shows crate-qualified paths with their number of types, the active file's crate first, modules without types left out.
* **Rust completeness:** modules are followed through their `mod` declarations from each crate's roots (`lib.rs`, `main.rs`, `src/bin/*`, `[lib]`/`[[bin]]` paths, `examples/*`), so `#[path = "..."]` files (also outside the crate's `src`), nested inline modules and `name.rs` / `mod.rs` layouts get the module the compiler gives them; unreached files of `src` are still read by their folder. Output and other people's code (`target`, `vendor`, `node_modules`, `third_party`, ...) is judged by the path below the project folder (a project under a folder named `target...` lost every file before); placeholder crates of project templates (`name = "$ID"`) are no crates. On this repository: 1087 of 1353 project `.rs` files and 3462 types are read (3459 types in 1082 files before; `tests/` and template files are left out on purpose) against about 3550 declarations by text count in the files read.
* **Scan problems are shown:** the status bar says "N files could not be parsed cleanly" after reading the code model instead of silently giving the types of a damaged file less.
* **Class diagrams for Craw, Python, JavaScript/TypeScript, Go, C/C++, Zig, Nim, Haskell and OCaml:** a shared symbol layer (`model/symbols.rs`) and one extraction per language (`model/langs.rs`, `model/craw.rs`, `model/ocaml.rs`) over the editor's tree-sitter grammars (a line scanner for Craw and OCaml) give classes, interfaces, structs, enums, records, typeclasses and modules with fields, methods (visibility, static, abstract), bases, implemented interfaces and imports; field types give composition, aggregation and association. Boxes show the language's own stereotype (`class`, `interface`, `protocol`, `typeclass`...), abstract members in italics, and a base class from outside the project as `extends X` in the box. Read-only (diagram edits write Rust only). Coverage per language: Guide: Model views.
* `rcl::extra::CodeLanguage::tree_sitter_language()` hands out the grammar of an editor language that is built in.

## 2026-10-31: Run targets for every widgetset; Craw programs with `import ui` run on Windows

* The run-target drop-down (and Run > Run Target) lists *Skia window*, *Windows (Win32)*, *GTK 3 window*, *Qt 6 window* and *Terminal (TUI)* under This computer. A target runs the program with `--widgetset=NAME`, and the build adds the RCL feature itself (`--features rcl/NAME`, from `FINAL_FORGE_RCL_FEATURES`), so a project needs no change in `Cargo.toml`; Skia no longer needs the feature in the manifest either. The terminal target opens a terminal window (`workflow::android::terminal_launch`).
* A Craw Android project (`craw.toml` and the Android files) can use the Skia run target. Builds of other languages see the choice as `FINAL_FORGE_WIDGETSET`.
* Craw: programs that `import ui` overflowed the 1 MB stack of the Windows main thread at start-up (their `main` registers hundreds of classes); `craw build` now links with a 256 MB stack on MSVC.

## 2026-10-31: The terminal widgetset (`tui`)

- **New widgetset `rcl::widgetsets::tui::TuiWidgetset`** (feature `tui`, `prefer-tui`; `--widgetset=tui` / `RCL_WIDGETSET=tui`): a program written with RCL runs unchanged in a modern terminal (Windows Terminal, ConEmu, conhost; Linux and macOS terminals; SSH), with the mouse. RCL paints the real control tree onto a grid of terminal cells (one cell is 8 x 16 logical pixels, a character-cell `Canvas`, so the controls lay out as for the text widgetset) and adds what a terminal can show: 24-bit color (256 and 16 colors by `COLORTERM` / `TERM`, none with `NO_COLOR`), box-drawing frames (rounded for the Material look, `RCL_TUI_BORDER`), half blocks for strips, ellipses and images, bold / italic / underline / strike-out text, wide characters.
- **Windows:** the main form fills the terminal and follows its size (its caption is the terminal's title); other forms are windows with a title bar, frame, shadow and close mark, centered or placed, raised by a click and dragged by their title; the windows behind a modal form are dimmed and refuse clicks. Drop-down menu bar (click, F10, Alt+letter), popup menus, message boxes and one-line prompts for the file, folder and color dialogs are drawn by the widgetset.
- **Input:** mouse press / release / drag / move (any-motion SGR mode) / wheel / double click with modifiers, the full key map (kitty keyboard protocol where the terminal has it, else the legacy keys), bracketed paste, focus events, resize; Ctrl+Q closes the top window. The terminal's own cursor is the caret of the focused text field. Clipboard: internal, and sent to the terminal with `OSC 52`.
- **Output:** a double-buffered cell grid, only the changed cells written, in one synchronized update (`CSI ? 2026`) where supported; alternate screen, hidden cursor, mouse and paste modes given back on exit and from a panic hook. Not a terminal: `TuiWidgetset::new()` is an `Err` and `default_widgetset` falls back to the text widgetset.
- **Tests and demo:** `TuiWidgetset::headless(cols, rows)` with a `HeadlessHandle` that feeds clicks, keys and resizes and reads the screen as text (`src/widgetsets/tui/tests.rs`: controls, click, typing and cursor, drag select, wheel, resize, Tab, windows, modal dialog, menus, popup, message box, paste, clipboard, the encoder replayed through a small VT interpreter, color fallbacks, key map); `cargo run --example tui_demo --features tui` (`-- --dump 100x30 --colors` prints a frame without a terminal). Guide: `docs/src/rcl/guides/tui.markdown`. `bindings/capi` has a `tui` feature and a `"tui"` widgetset name.
- **ListBox:** hit tests (`item_at_pos`, `item_rect`, paging) use the frame the widgetset paints with (a cell on a character grid), so a click on an item in the text and terminal widgetsets selects that item, not the one below.
- **Polish pass:** a cell is 8 x 24 logical pixels (a designed 24 pixel edit or button is one row; a 640 x 480 form is 80 x 20 cells); edges snap to the nearest cell line (neighbors share edges, nothing overlaps, a box less than a cell takes the cell of its middle, a group box's frame sits on its caption's row). Buttons and edits are filled faces (brackets only without colors); the `&` accelerator is not shown and its letter is underlined (`Canvas::underline_span`; a button's cell face now goes through `text_out_accel`); hover lightens, pressed reverses, the focus rectangle tints with the accent and bolds the caption, disabled text is dim; check boxes and radio buttons are `☐ ☑ ◉`; progress bars end on eighth blocks; tooltips are framed boxes with a shadow; the pointer shape follows the control (`OSC 22`); `set_border`, `set_color_depth`; dark and light palettes from the style (`builtin_dark`).
- **Terminal features:** `tui/features.rs`: a table of known terminals (Windows Terminal, kitty, WezTerm, Ghostty, foot, Konsole, iTerm2...) decides which optional sequences are sent (none for an unknown terminal), `RCL_TUI_FEATURES=+name,-name` and `RCL_TUI_IMAGES=` override, `apply_replies` parses DA1 / XTVERSION / DECRPM / kitty replies. Wired: `OSC 8` hyperlinks for addresses in painted text, curly colored underlines for red underlined text, `OSC 9;4` taskbar progress from the first visible `ProgressBar`, notifications (`OSC 9` / `777` / `99`) from `tray_balloon`, pointer shapes only where the terminal has them, an image ladder (kitty graphics, sixel, half blocks; iTerm2 builder only) behind `draw_image`, `?2027`, `COLORFGBG` for the theme. The gallery has a *Terminal features* page with the live table. Not done: kitty keyboard / win32-input-mode negotiation, `OSC 66`, `OSC 5522`, mode 2031, wire queries on the crossterm host.
- **Probing and wiring (terminal widgetset):** one probe string at start (DECRQM 2026 / 2027 / 2031 / 1004 / 9001 / 2004, kitty keyboard, `OSC 11`, `CSI 16 t`, XTVERSION, kitty graphics, DA1 sentinel) read from the console before crossterm's reader (`tui/probe.rs`; Windows `ReadConsoleInputW`, Unix `poll`/`read`, 150 ms), real cell pixel size and the terminal background (theme) used; win32-input-mode record parser; iTerm2 image rung (PNG encoder); unchecked radio `○`; pasted file paths -> `OnDropFiles`; horizontal wheel; gradient bars in true color; hover for check boxes, radio buttons, toggles, chips; Windows key releases from the console; `samples/tui` builds both examples without rcl's dev-dependency feature set (much smaller). Still not done: `OSC 66`, `OSC 5522`, theme change notifications, unicode placeholders, editor squiggles, scroll bar / track bar / tab forms.
- **Editor squiggles on a terminal:** `CodeEdit` paints its diagnostics on a character grid too (hints are skipped there) and the terminal canvas maps each zigzag segment to a curly underline in the severity color (`Cell::ul`, `4:3` + `58`); the gallery's code page shows an error and a warning. Not done in this round: hover/pressed for list rows, tabs, menu items and scroll bar parts, cell forms for scroll bars, track bars and tab strips, theme-change reactions (`OSC 11` polling, `CSI ? 997 n`), `OSC 66`, `OSC 5522`, unicode placeholders, win32-input-mode (needs a raw input reader).
- **Gallery:** `examples/tui_gallery.rs` (feature `tui`, runs on the other widgetsets too): navigation list, pages for the basic, list, container, dialog, Material and code editor controls, and an **All controls** page with a sample of every visible registered class; View menu for the theme, frame style and color depth; status bar with the cell and the last input; `-- --dump COLSxROWS [--page N]`.

## 2026-10-31: Skia on Android, polish pass 2 (checked on the emulator)

- **Focus no longer scrolls on open:** focus placed by the system (a form activating, the focused control hiding) does not scroll the scroll boxes around the control (`Screen.focus_quiet`), so a page opens at its top; a user-driven focus change still scrolls into view.
- **Material look:** `TabBar` / `TabSet` (flat strip, hairline, 3 dp primary indicator, 16 dp tab padding), `HeaderControl` (tonal strip, hairline, bold titles, chevron sort mark), `Shape` (outline tone for the default pen) and a Material tab strip on `Notebook` and `PageList` (not when a `PageListTreeView` drives it).
- **Dates:** on a touch host `DateEdit` and `DateTimePicker` open the Material date picker; a pointer host keeps the drop-down calendar.
- **Font scale 1.3:** the navigation bar's labels and the segmented buttons end in an ellipsis rather than touch their neighbors; segments size to their labels and the check mark and label are centered as one group.
- **MdCard:** `Filled` and `Elevated` use the style's container colors; the gallery's cards no longer carry a fixed light-blue color.
- **Gallery:** the All page has content in the caption panel, cards and category panels, preset check combo, date and time; the sections flow into two columns from 560 dp of stage (a phone in landscape). The AvatarGroup no longer anchors to the right (it sizes itself).
- **Clip:** a control that sets a clip of its own (`ControlList`, `ButtonGroup`, `CategoryButtons`) painted over the app bar and navigation bar when scrolled partly out of its scroller; `Canvas::set_clip_limit` (kept by the Skia canvas, set per control by the tree painter) keeps every clip inside what the parents show. The Win32 (GDI), GTK (cairo), Qt and bitmap canvases keep it too (the GTK and Qt ones are not compiled on Windows). `CategoryPanel` and `CategoryButtons` headers are Material: a tonal strip of 48 dp with the state layer on hover and a chevron expander (up when expanded); the classic headers stay without the look.
- **ButtonPanel:** a panel too narrow for its buttons narrows them in proportion instead of overlapping them.

## 2026-10-31: Skia on Android, polish pass (checked on the emulator)

- **Gallery 'All' page:** the generated form let docked classes (Card, StatusBar, ToolBar, Splitter, SplitView...) fill or hug the section and many controls had nothing in them; `forms/All.rs::arrange` undocks and sizes every control, parts that mean nothing alone (pages, splitters, EmbeddedFormPanel, Image, PaintBox, ErrorControl, HeatMap, SkeletonPanel) are hidden with a comment, and the form now has sample items for the lists, groups, tabs, chips, avatars, categories and panels. The whole page scrolls (about 8000 dp).
- **Bottom navigation bar:** equal slots inside 8 dp of padding, so the first and last pills are no longer clipped; the landscape rail shows icons only when its height is short, so all six destinations fit.
- **Chips:** `Chip` counts the 3 dp the pill is drawn inside each side in its preferred size, and the gallery's chips size themselves (no fixed widths): no truncated captions, also at font size 1.3.
- **SpinEdit:** the arrows sit inside the field's outline at its right end.
- **Focus ring:** none on a touch host until Tab or an arrow key is used (`visuals::set_default_focus_cues`: the widgetset is taken out of the app while it paints, so its `keyboard_cues` answer was never seen).
- **Ripple and idle:** a ripple is ended before a modal overlay freezes the window under it, and a ripple whose finger is gone is released; the frame log (`debug.rcl.frames`) is silent while idle.
- **Selection:** a long press on an edit inside a scroll box now selects the word and shows the bar (the held-back press goes down first); an input method restating the selection no longer collapses it; the handles are teardrops under the ends (text height from the edit's own font), dragging one works (it used to drop the bar as soon as the anchor press collapsed the selection).
- **Dialogs page:** buttons for the snackbar, bottom sheet, date picker, time picker and color dialog next to the message boxes; all opened and looked at on the emulator, light and dark. BitBtn icons take the button's text color in the Material look (they were dark on dark); the Classic page's CheckListBox has items.
- **Not done / not verified:** the document picker on a device, the end stretch on the emulator, `DateEdit`/`DateTimePicker` with the new date picker, the arm64 build on a device; `TabBar`/`TabSet`/`HeaderControl` still look like the classic controls.

## 2026-10-30 (night): Skia on Android, finished: edge to edge, identity, life cycle, Material dialogs and pickers

- **Edge to edge:** with the new Java half of the host (`src/widgetsets/skia/android_host/RclActivity.java`, prebuilt as `rcl-host.dex`, which the templates and the build scripts carry) the window runs under transparent status and navigation bars and display cutouts; `rcl::widgetsets::skia::safe_area()` gives their sizes in dp, the keyboard shortens the form, **`MdAppBar`/`MdNavBar`** pad themselves (`material::apply_safe_area`, called on every `Insets` setting change), and the bar icons turn dark or light after what is painted behind them. Without the helper class the app runs inside the bars as before.
- **Identity:** `android/res` (the build scripts compile it with `aapt2`, or RCL's copy): theme `RclTheme` (Material surface color as window background: no white or black flash, Android 12 splash and recents card follow), an adaptive launcher icon with a monochrome layer, `android:icon` in the manifests.
- **Life cycle:** Back (dialog, form, `app.on_command` `"back"`, then finish), live dark mode (`OnSettingChange` `Theme` re-installs the Material style), system font size (`text_scale_factor`, all fonts), locale/RTL flag, paused app paints nothing, the surface is painted whole when it comes back.
- **Dialogs:** `MessageDlg` and `PopupMenu` in the Material 3 look (28 dp card, headline, text buttons, 32 % scrim, soft shadow, fade-and-grow in, fade out; 48 dp menu rows); `skia::snackbar`, `skia::bottom_sheet`, `skia::date_picker`, `skia::time_picker`; `ColorDialog` (swatch grid); `OpenDialog`/`SaveDialog`/`SelectDirectory` through the Storage Access Framework (copies in the app's cache; a saved file is copied into the document after the program writes it); `open_url`, `share_text`.
- **Rendering:** damage tracking (a control that only repaints damages its rectangle; the frame is painted under that clip and `ANativeWindow_lock` gets the dirty rectangle), hairlines and baselines on whole device pixels, grayscale text on Android; `adb shell setprop debug.rcl.frames 1` logs frame timings every two seconds (`RCL_SKIA_FULL_REPAINT=1` turns the damage off).
- **Tests:** `src/widgetsets/skia/tests_platform.rs` (insets, damage, dialog geometry, calendar, dial, SAF URIs, filters, Back order, an edge-to-edge window over the headless host, the dialogs without a screen).
- **Not done:** an accessibility bridge (TalkBack): the AccessKit tree exists (`access::to_accesskit`), the Android adapter (`accesskit_android`) is not wired; no GPU path (CPU raster with dirty rectangles; see the Skia guide).

## 2026-10-30 (night): Touch feel and text input on Android (Skia)

- **Scrolling:** a drag moves lists, trees, grids, scroll boxes and memos by lines as the finger moves (the wheel handlers of `ScrollBox`, `ListBox`, `TreeView` and `StringGrid` take sub-notch deltas: 40 is one line; whole notches are unchanged); a release at 50 dp/s or more **flings** with the curve of Android's `OverScroller` (velocity of the last 100 ms, friction 0.015, limit 8000 dp/s); a touch stops it and is not a tap. The ends **stretch** and spring back (the widgetset notices the end by comparing the control's pixels before and after a step), and a thin **scroll indicator** is drawn for `ScrollBox`, `ListBox` and `TreeView` while they move.
- **Press feedback:** a **ripple** from the touch point (clipped to the control, rounded for Material classes, black on light and white on dark) on buttons, check boxes, radio buttons, switches, chips, list tiles and FABs, with no change to the controls; a finger that slides off a button cancels the click; a long press (400 ms) pulses the ripple and gives a haptic tick; a second finger cancels the gesture.
- **Gestures:** Android's `ViewConfiguration` numbers (slop 8 dp, tap 100 ms, long press 400 ms, double tap 300 ms / 48 dp, fling 50..8000 dp/s) in `widgetsets/skia/touch.rs`; the glue and effects are in `gestures.rs`. Frames are driven every 16 ms only while something moves.
- **Text input:** the Java helper `RclInput` (in `android_host/rcl-host.dex`, with the system bars and pickers class `RclActivity`) gives the keyboard a real `InputConnection` over a mirror of the focused field, so composition, autocorrect, suggestions, swipe typing, accents, emoji and CJK work; each change reaches the control as key presses (`textinput.rs`). The keyboard type follows the control (password, number, decimal, e-mail, URL, phone; Go / Search / Done); the action key sends Enter and hides the keyboard, as does a tap on a control without text; the focused field is scrolled into view in a `ScrollBox`. Without the dex the keyboard sends plain key events as before.
- **Selection:** `Edit` gets drag selection and double-click word selection (touch and mouse); a long press or double tap on an edit selects the word and shows a Cut / Copy / Paste / Select all bar with teardrop handles you can drag (`selection.rs`). `Memo` gets caret placement and drag selection by touch or mouse, a visible selection, wheel scrolling and caret following (it painted every line from the top before).
- **Build scripts:** the Android templates and samples copy `rcl-host.dex` into the APK as `classes.dex`, the manifest names `dev.finalforge.rcl.RclActivity` with `android:hasCode="true"`, and `-Run` starts that activity; options `-Serial -Abis -Run` are unchanged. A Java compiler is only needed to rebuild the dex (`build-dex.ps1`: JDK 17+, `javac`, `d8`).
- **Tests:** `widgetsets/skia/tests_touch.rs` (thresholds, velocity tracker, fling curve, ripple and stretch geometry, indicator fade, the text diff, and pointer sequences with timestamps over the headless host and a manual clock).

## 2026-10-30 (late night): Rust inside Craw, with rust-analyzer

- **Craw language (Craw repo):** `from rust.NAME import f, g` (or `*`) calls the public functions and constants of `rust/NAME.rs` (or `src/rust/NAME.rs`) beside the entry file or `craw.toml`; the files are `#[path]` modules of the generated crate, so `rustc` and rust-analyzer see one crate, inline Rust names their items (`helpers::checksum(..)`) and they use the runtime (`use crate::CrawValue;`). Arguments and results follow the Rust signature (integers, `f64`, `bool`, `String`/`&str`, `Vec`/slices, `Option`, `Result`, `HashMap<String, _>`, tuples, `CrawValue`, and any other type as an opaque handle passed from one Rust function to the next, `&`/`&mut` borrowed). A top-level `fn` of a Craw file is now callable from Craw (the README's limitation is gone). New `src/rustmods.rs`, `src/shadow.rs`, `src/rust_bridge.rs`, `craw shadow <file> [dir]`, and tests (`tests/rust_interop_test.rs`, `tests/rust_analyzer_real_test.rs`). `craw build` maps a `rustc` error inside inline Rust to the Craw line and column (`main.craw:24:18: error[E0308]`).
- **rust-analyzer for inline Rust:** craw-lsp keeps a shadow crate (`.craw/shadow`: `rust-project.json` with the project's `rust/` folder as local sources, `rust-analyzer.toml` with a rustc or clippy check command, `src/main.rs`) and a source map from every inline Rust line and column to the Craw text, runs one rust-analyzer on it and proxies, for positions inside `rust:` blocks, `®( )` and Rust items: completion (with resolve), hover, signature help, go to definition and implementation, references, document highlight, rename, code actions, inlay hints, semantic tokens (merged into Craw's) and diagnostics (rust-analyzer, rustc, clippy) at the exact Craw range. The "I0300 inline Rust (not analyzed)" note is removed. Craw-side: completion of `from rust.` names, go to definition from an imported name to the Rust function, errors for a missing Rust file or function.
- **IDE:** the `.rs` files of a Craw project open in the Rust session, rooted at the shadow crate (`Language::rust_root_for`, `craw shadow` is run first), so they get rust-analyzer's completion, linting and navigation while belonging to the Craw project; the Craw editor highlights `rust:` blocks, `®( )` and Rust items as Rust (states in `craw_highlight.rs`); the server settings carry `craw.rust.check` (clippy follows *Clippy on save*). New template **Craw: Rust Interop** (a form whose buttons run inline Rust blocks and the functions of `src/rust/helpers.rs`: a checksum, a thread count, a struct with methods, a `HashMap`, Rust-side formatting).
- **Tests:** Craw: interop calls compiled and run with `rustc`, the source map, discovery, the conversions; a real craw-lsp with a real rust-analyzer (completion after `std::thread::` and `helpers::` inside inline Rust, hover with the doc comment, definition into the project's file, a type error mapped to the exact Craw column). IDE: highlighting states, the template, the Rust session root, a real run through the IDE's client.
- **Docs:** *Craw* guide ("Rust inside Craw"), the Craw README (section 9), Craw's `docs/diagnostics.md`.

## 2026-10-30 (night): Linux packages from Windows, and an AppImage

- **`installer\build-linux-packages.ps1`** (+ `build-linux-packages.cmd`): `.deb`, `.rpm` and AppImage (`-Only` also takes `tar` and `arch`) built on the Linux build server (`-BuildHost`, default `dn1`, env `FINAL_FORGE_BUILD_HOST`; `-RemoteDir ~/code/RustStudio`) and copied to `dist\linux` with `SHA256SUMS` and `build-linux-packages.log`. Steps `connect` (ssh `BatchMode`, with the `Host dn1` / key / port help when it fails), `sync`, `build` (`bash -lc 'cd ... && tools/package-linux.sh --only ...'`, output live, the remote exit code is the script's, `CARGO_TARGET_DIR` kept in `target-linux-release`), `fetch` (scp, checked against the server's `sha256sum`), `verify` (sizes, `ar` members of the deb, rpm magic, ELF + `AI` marker of the AppImage). Options: `-NoBuild`, `-NoSync`, `-SshConfig`, `-Port`, `-IdentityFile`, `-SshOptions`, `-SyncMethod auto|rsync|tar`, `-DesignLibs`, `-Jobs`, `-Clean`, `-DryRun`, `-From`.
- **Sync:** rsync when there is one (PATH, or WSL with `/mnt/c` paths), else `tar` over ssh sending only files that changed since the last sync (manifest of sizes and times in `%LOCALAPPDATA%\FinalForge\linux-sync`, a marker file on the server detects a wiped tree; deleted files are removed there). Same exclude list for both (`target*`, `.git`, `node_modules`, `dist`, `docs\out`, `installer\stage`, `.craw`, `.forge`, `*.apk`, `*.log`, ...); the server's build and output folders are never touched.
- **AppImage in `tools/package-linux.sh`** (`appimage` is in the default `--only`): `tools/linux/make-appdir.sh` builds the AppDir from the same tree as the deb (desktop file with `X-AppImage-Version`, icon, `AppRun`, metainfo), `appimagetool` from `$APPIMAGETOOL`, the PATH, or downloaded once into `~/.cache/final-forge` and run with `--appimage-extract-and-run` (no FUSE); a podman retry if the host cannot run it; a message with the `APPIMAGETOOL=` way out when the server has no internet. GTK 3 is not bundled (the IDE loads the host's with dlopen; `AppRun` names the package when it is missing). The Skia widgetset is not a feature of the IDE's build, so there is no `-AppImageWidgetset`.
- **Tests:** `installer\test-build-linux-packages.ps1` (112 checks, stand-in `ssh`, `scp`, `rsync`, `wsl` on the PATH: dry run, command sequence, quoting with spaces, exclude list and tar stream contents, incremental sync, exit codes, error messages), `tools/linux/test-appimage.sh` (AppDir tests under Git-Bash; `--wsl [distro]` or `--docker` runs the real `package-linux.sh` with a stand-in binary: deb + AppImage built, ELF/`AI` magic, `--appimage-extract`, `AppRun`).
- **Docs:** *Final Forge on Linux* (AppImage row, GTK note, "Building Linux packages from Windows"), *Packaging and installers*.

## 2026-10-30 (night): The classic controls in the Material 3 look

- **`[design] Look = "material"`** (set by *Material Light* / *Material Dark*; `tokens::material_look()`, off unless the program opted into the chrome, so Windows, GTK and Qt programs are unchanged) makes the drawn classic controls take the Material 3 look; `tokens::set_touch(true)` (called by the Skia widgetset on hosts without multiple windows) gives 48 dp rows, fields and buttons (40 with a pointer). New painter helpers in `visuals::ml`.
- **Controls:** pill `Button`/`BitBtn`/`SpeedButton`/`ToolButton` (filled default, tonal others); outlined fields for `Edit`, `ComboBox`, the shared edit box (`SpinEdit`, `DateEdit`, search and number boxes, up-down and drop-down chevrons) and `DateTimePicker`; 18 / 20 dp `CheckBox` and `RadioButton` marks (also in lists, trees and grids); slim `ProgressBar`, slider `TrackBar`, thin `ScrollBar` thumb, overlay scroll bar for `TreeView`; 48 dp rows with tonal selection and chevron expanders in `ListBox`, `ListView`, `TreeView` and the grids; outlined-card `GroupBox` and `Panel`; flat tabs with a primary indicator; flat tonal `StatusBar` and `ToolBar`; thin `Splitter` handle; `MonthCalendar` with the round day selection.
- **Tests:** `src/widgetsets/skia/tests_look.rs` (the style switch, the touch and desktop sizes, pixels of the button, edit, check box and radio button, the classic look unchanged, Material Dark).
- **Docs:** "Look" in the Material and Skia guides.

## 2026-10-30 (evening): Skia and Material for the other languages, Android for Nim and C/C++

- **C ABI** (`bindings/capi`): cargo features `skia` and `material`; `rcl_app_new(0, "skia")` (and `--widgetset=skia` / `RCL_WIDGETSET=skia`), `"skia-headless"` (a screen in memory driven by `RCL_SKIA_SCRIPT`, size `RCL_SKIA_SIZE`), `rcl_material_dark`. On Android the library is the NativeActivity: its `android_main` loads `libapp.so` and calls `rcl_app_main`. The 15 `Md*` classes are in `classes.txt`; the Nim, Zig and Go bindings (and `bindings/generated`) were regenerated with `rcl-bindgen` with the full class set (they had drifted); `setMaterialDark` in the Nim and Zig bindings.
- **Runtime builders** (`ide/core/src/lang/capi.rs`): `Runtime::for_project` builds the runtime with Skia and Material in its own cache folder when the project wants Skia (`FINAL_FORGE_WIDGETSET=skia`, a `rcl-widgetset` file, an `android/` folder or a form with an `Md*` control); one choke point for Nim, Zig, Go, OCaml, Haskell and C/C++. Skia's static libraries' folders go to `native-libs.txt` (`/link /LIBPATH:`) and `rcl-runtime.cmake` (`RCL_LINK_DIRS`).
- **Nim binding:** a long form is passed to MSVC in pieces (a string literal over 16380 bytes is error C2026); `rclForm` finds the form beside the source when cross-compiling.
- **Templates:** *Nim: Skia / Material Gallery* and *C++: Skia / Material Gallery*: a designed form (`unit1.rfm`, the Material, Modern, Classic, Data and Dialogs pages of the Rust gallery in one scrolling form, made by `tools/skia-gallery/make_gallery.py`) with handlers in the language, and an Android target (`build-android.ps1` with `-Abis`, `-Run`, `-Serial`; manifest; entry file).
- **Verified:** Nim on Windows in a Skia window and headless; Nim and C++ galleries as APKs on the Android 14 x86_64 emulator, with taps reaching the handlers. **Not done:** Zig and Go Android and their gallery templates; OCaml, Haskell and Python templates and Android (no toolchain or no maintained cross compiler: see `docs/src/rcl/guides/skia-languages.markdown`); Linux, macOS and arm64 devices were not run.

## 2026-10-30 (late night): Craw on Android and Skia

- **Craw runs on Android:** `craw build --target android [--abi A] [--serial S] [--run] [--runtime DIR]` (Craw repo, `ANDROID.md`) writes a Cargo project under `.craw/android/` (the program as a `cdylib` with `rcl_app_main`, the project's `.crawform` files compiled in, a manifest, `build-android.ps1`/`.sh` with the Rust projects' options `-Abis -Serial -Abi -Run` plus `-Runtime`) and builds the APK with cargo-ndk, aapt2, zipalign and apksigner. RCL's C library (`librcl_capi.so`, features `skia,material`) is the activity and loads the Craw program (`libapp.so`). Verified on the emulator (x86_64): a Craw form with Material controls draws and its handlers run.
- **Skia desktop for Craw:** `craw run --widgetset=skia` / `RCL_WIDGETSET=skia` (also `CRAW_UI_WIDGETSET`); the Material controls (`MdButton`, `MdCard`, `MdAppBar`, `MdNavBar`...) are classes of Craw's `ui`, so `.crawform` forms use them and the designer shows the real Material look.
- **Templates:** *Craw: Android App* and *Craw: Android Gallery (all controls)*, designed `.crawform` forms (the gallery is the Rust gallery's forms converted by `rfm_to_crawform.py`: a shell and Material, Modern, Classic, Data, Dialogs and All pages), both with a Rust interop section (inline `rust:` blocks and `rust/helpers.rs`).
- **IDE:** `lang/craw_android.rs`: `CrawTarget` (`windows`, `skia`, `android:<serial>`) and the pure `craw_run_command`; the templates write the `android/AndroidManifest.xml` and `build-android.*` wrappers the Run target feature recognizes; a Craw project whose forms use Material controls gets the Skia runtime.
- **capi:** the Android build of `bindings/capi` compiled (the `gtk` arm of `rcl_app_new` is off on Android).
- **Docs:** the Craw guide (Android and Skia), `skia-languages.markdown` (Craw section).

## 2026-10-30 (night): Designed Android forms, Material in the Form Designer, device preview

- **Material controls in the designer:** `material` is on in the IDE's RCL; the Tool Palette has a **Material** page (`MdButton`, `MdFab`, `MdSwitch`, `MdCheck`, `MdRadio`, `MdSlider`, `MdProgress`, `MdTextField`, `MdCard`, `MdListTile`, `MdAppBar`, `MdNavBar`, `MdSegmented`, `MdText`, `MdDivider`) with icons, default events and a property guide each. `IconName`, `NavIcon` and `LeadingIcon` open the Icon Picker; `Kind`/`Role` are drop-downs. `MdAppBar` publishes `OnNav` and `OnAction`; handlers may take a `usize` argument (`OnSelect`, `OnAction`). A form with Material classes gets the `material` feature in its `Cargo.toml`.
- **Preview as** (right-click the form): Desktop window, Phone portrait 411x891, Phone landscape 891x411, Tablet 1280x800, Small phone 360x640. The form is sized in dp (undoable), the status and navigation bars are dashed guides, the choice is kept per form in `.forge/preview.txt`. **Dark Material style** sets the form's `StyleName` to `Material Dark` / `Material Light`; `rcl::material::register_styles()` registers the styles without activating them.
- **Android templates are designed forms:** *Android App*, *Android List App* and the new *Android Gallery (all controls)* write `forms/MainForm.rfm` + `forms/MainForm.rs` (units made by the same code as the Rust "Application with a Form": handlers generated, the form struct typed with the Material classes) and open in the Form Designer, `StyleName = 'Material Light'`. The gallery has a form per page and a navigation shell; `All.rfm` is made when the project is created from the registered classes.
- **Sample gallery** (`samples/android/gallery`): the page text moved out of `pages.rs` into `forms/*.rfm` with units; `lib.rs` keeps the adaptive flow (rail or bar, one or two columns).
- **Docs:** the Material and Android guides describe the designer workflow; `docs/gen` registers the Material classes.

## 2026-10-30 (evening): Run target selector

- **Run target drop-down** (tool bar, left of Run; `features/runtarget.rs`, `workflow/android.rs`): "This computer" (Windows native, Windows Skia window), "Android devices" (`adb devices -l`: emulators and USB phones as `Pixel 3a API 34 (emulator-5554)`), "Emulators (not running)" (`emulator -list-avds`; picking one starts it, waits for `sys.boot_completed`, then runs), Refresh devices, Manage devices.... The SDK is found from `ANDROID_SDK_ROOT`, `ANDROID_HOME` or `%LOCALAPPDATA%\Android\Sdk`; without it one disabled row says so. Detection runs on a worker thread (start-up, project open, Refresh, every 20 s in an Android project).
- **Remembered per project** (`feature.runtarget.<folder>`), shown in the status bar; Run > Select Run Target..., Run > Run Target, Run > Run on Android Emulator. Android entries are off outside Android projects ("Not an Android project: add Android support").
- **F9 honors the target.** Android: runs `build-android.ps1 -Run -Serial S` (or the `.sh`), build output and compiler errors in Messages and Problems, then `adb logcat` for the app (by process id) in Output; Ctrl+F2 stops the log and runs `am force-stop`. Windows (Skia window): the program starts with `--widgetset=skia` and `RCL_WIDGETSET=skia`.
- **Build scripts** (templates and the contacts and gallery samples): `-Serial`/`--serial` picks the device, its ABI is detected (`-Abi` overrides), cargo errors use `--message-format short`, adb failures stop the script.
- **Tests** (`ide_runtarget`): parsing of `adb devices -l` and `emulator -list-avds`, the rows and their grouping, per-project persistence, enabling rules, the command line of each target, emulator boot; `adb` and `emulator` are fakes.

## 2026-10-30 (later): Material controls, the gallery, and fixes

- **Material controls** (`src/material.rs`, feature `material`): `MdButton`, `MdFab`, `MdSwitch`, `MdCheck`, `MdRadio`, `MdSlider`, `MdProgress`, `MdTextField`, `MdCard`, `MdListTile`, `MdAppBar`, `MdNavBar` (bar or rail), `MdSegmented`, `MdText`, `MdDivider`, with Material light and dark styles (`material::install`). Guide: `docs/src/rcl/guides/material.markdown`.
- **Gallery** (`samples/android/gallery`): every control in a Material look, adaptive (bottom bar and one column in portrait, rail and two columns in landscape or a wide window), light and dark, an "All" page made from the class registry. Run on the Android emulator and in a Windows window. Pages are `.rfm` text; `gallery --shots DIR` renders them.
- **Skia coverage:** a test (`every_registered_control_paints_in_skia`) makes every visible control class RCL registers, places it on a form and paints it with the Skia widgetset.
- **Clipboard:** text uses the system clipboard on Android (JNI) and the desktop (arboard).
- **Skia desktop:** maximizing a window no longer restores it at once (the widgetset handed the window its own bounds back; now it leaves a maximized window alone and reports the state to the form).
- **Search boxes:** dragging in the text selects it (`SearchBox`, `NumberBox`, `CalcEdit`, `DateEdit`: the Object Inspector, tool palette and file search boxes). `FilterEdit` still has no drag selection.
- **Terminal:** a proportional font is replaced by a fixed-width one (`monospace_of`), so words no longer show gaps; Ctrl+wheel zooms the text.
- **Toolbar:** a theme drop-down beside the palette button (the same list, the current theme shown, a pick applies it).
- **Editor tabs:** a test covers reordering a tab within its strip by dragging (it already worked).
- **Tests:** the integration suite compiled again (`hc_black_style` was missing from two files).

## 2026-10-30: Skia widgetset, Android templates, two help sets

- **Skia widgetset** (`src/widgetsets/skia/`, feature `skia`, `prefer-skia` to make it the default, `--widgetset=skia`): RCL paints every control (through `bitmap::paint_to`) onto a Skia canvas (`SkiaCanvas`, `SkiaMetrics`: fonts, fallback for symbols and other scripts, one set of metrics for layout and painting) and a thin `Host` supplies windows and input. Hosts: `DesktopHost` (winit and softbuffer: a window per form, menu bar, cursors), `AndroidHost` (NativeActivity through `android-activity`: touch, keys, the soft keyboard, safe-area insets from the content rect, density, Back, lifecycle) and `HeadlessHost` (frames in memory; `HeadlessHandle` feeds input and reads pixels and PNGs). On a single-surface host the first form fills the screen inside the system bars and follows rotation; later forms float over a scrim. Message boxes, popup menus, the menu bar and hints are drawn by the widgetset. Touch: tap = click, drag on a scrolling control = wheel (press held back), long press = right click.
- **Widgetset trait:** new `native_controls()` (default true). `ListBox` scrolls itself on the wheel when it is false (it left that to a native list box before).
- **Android project templates** (File > New, `Android App (RCL, Skia)` and `Android List App`; sample `samples/android/contacts`): a `cdylib` with `android_main`, a desktop `src/bin`, a NativeActivity manifest (no Java) and `build-android.ps1`/`.sh` (cargo-ndk, aapt2, zipalign, apksigner, adb; no Gradle). Layout is `Align` strips and a client-aligned list, so it fits every size and orientation.
- **Checked:** `cargo test -p rcl --features skia --lib widgetsets::skia` (12 tests: painting, DPI, rotation, tap, typing, touch scroll, dialogs, windows); a real Windows window; the contacts sample and the blank template on an Android 14 x86_64 emulator (Pixel 3a) in portrait and landscape, with taps, typing, adding rows and swiping the list. arm64 builds but was not run on a device. Linux and macOS were not run.
- **Clipboard:** text uses the system clipboard (arboard on the desktop, `ClipboardManager` through JNI on Android; checked on the emulator in both directions).
- **Not done:** system file, folder and color dialogs, input-method composition, complex-script shaping, GPU rendering, accessibility for Skia, IDE designer support for Android forms (a form designed for a phone is laid out by `Align`, not previewed at phone sizes).
- **Help:** the component reference is rewritten (a member is described once where it is introduced; inheritors list names and link back; every palette component has guidance on when to use it) and the RCL documentation is its own set (`docs/out/html/rcl/`, with its own search and CHM project) apart from the Final Forge help. See `docs/README.md`.
- **Windows build note:** Skia's prebuilt libraries need two C++ runtime helpers some MSVC toolsets lack; RCL defines them (`msvc_shims` in the Skia module).

## 2026-10-29: Rust Studio is now Final Forge

The product is renamed (tagline: "The IDE is dead. Long live the IDE."). Entries below this one use the old name Rust Studio as written at the time. RCL keeps its name.

- **What changed:** the window title, About box, help, installer (`FinalForge-Setup-<version>.exe`, install folder `FinalForge`), executable (`final-forge.exe`), cargo packages (`final-forge`, `forge-core`, `forge-shell`, `forge-lang-*`), data folders, the workspace key (`finalForge`) and the environment variables (`FINAL_FORGE_*`). The icon is a hammer striking an anvil (`ide/assets/final-forge.svg`).
- **What still works:** the old `RUST_STUDIO_*` variables (a note in Messages names each one in use), the `rustStudio` key in `.code-workspace` files (read; a save writes `finalForge`), and the old settings: the first start copies them to the new folders and never moves or deletes the old ones. The installer keeps its AppId, so it upgrades an existing install, uninstalls the old folder first and removes the old shortcuts.
- **Unchanged on purpose:** the repository folder `C:\code\RustStudio` and the dn1 folders (tools and notes are keyed by those paths), and the old `RustStudio-Setup-*` installers in `dist/installer`.
- **Checks:** `tools/rename/inventory.py` lists the old name left (only `tools/rename/allow.txt` places); `rename_guard` in `ide/tests/suite` fails on any other.

## 2026-10-28: Document widgets (MarkdownView, RichView)

`MarkdownView` is a designer component and `RichView` is new; `RichEdit` (editable RTF) was already there.

- **MarkdownView** (`src/extra/markdownview/widget.rs`): on the palette (Common Controls), in the gallery (Rich Text and Code > Rendered Documents), the property guide and `bindings/capi/classes.txt`. Properties `Lines` (the inspector's string list), `Markdown` (one string), `BasePath`, `WrapCode`, `Gutter`; events `OnLinkClick` (args `url`, `kind` = web/file/anchor/blocked, `file_path`, `line`), `OnHoverLink`, `OnSelectionChange`; methods `SetMarkdown`, `AppendMarkdown`, `LoadFromFile`, `SaveToFile`, `PlainText`, `SelectedText`, `CopyToClipboard`, `ScrollToAnchor`, `ResolvePath` and more. A document starts at its top (a chat transcript still follows the end). The class needs `code-editor-core`.
- **RichView** (`src/extra/richtext/`, feature `richtext`, in `ext-all`, not in the defaults): a read-only RTF view (word wrap, lists, tables with borders, hyperlinks, pictures, selection, copy as text and RTF, scrolling, dark and light) with an RTF reader (`rtf_read`) and writer (`rtf_write`) over a document model (`model`). Properties `Rtf`, `Text`, `Zoom`, `WordWrap`; event `OnLinkClick`; methods `LoadRtf`, `LoadFromFile`, `SaveToFile`, `LinkCount`/`LinkText`/`LinkUrl`, `Find`, selection and scroll methods.
- **RichEdit** reads RTF with the fuller reader when `richtext` is on (Word's lists, tables as tab-separated rows, hyperlinks, special characters, UTF-8 and Cyrillic code pages).
- **Bindings** (Nim, Zig, Go, OCaml, Haskell, C header) regenerated with `rcl-bindgen`; the Nim, Zig and Go files had drifted from the generator, so they changed beyond the two classes. The C ABI crate now builds `richtext` and `code-editor-core` (the linker drops them from programs that do not register the classes).
- Example: `examples/rich_views.rs` (with `rich_views.rtf` and `rich_views.md`).
- **Not done:** RTF style sheets, list tables beyond the fallback text, nested tables, headers and footers, right-to-left text, code pages other than 1252/1251/UTF-8, metafile pictures (a placeholder shows), an RTF clipboard format that Word reads on Windows (copy puts `text/rtf` beside the text), formatting commands on RichView (it is read-only; use `RichEdit`).

## 2026-10-27: OCaml

OCaml is a language of its own (`ide/src/lang/ocaml*.rs`, `ide/src/designer/ide/features/ocaml.rs`, guide `docs/src/guides/ocaml.markdown`): dune projects built to native code, `ocamllsp` (types, completion, code lenses, inlay hints, Destruct and Construct, typed holes, `.ml`/`.mli` switching and generation), dune's tests in the Test Explorer, lldb/gdb debugging, and an opam-based user-space install (opam binary in `~/.local/bin`, switch in `~/.opam`).

- **Editor.** The tree-sitter grammars of OCaml are about 9 MB of parse tables (implementation and interface): the feature `code-editor-ocaml` builds them in but is **not** part of `code-editor`; by default OCaml is highlighted by a small line-based lexer (`src/extra/codeedit/ocaml_highlight.rs`) and ocamllsp's semantic tokens.
- **Samples.** `ide/src/lang/samples.rs` is a generic sample table (key `<lang>_sample_<name>`, files embedded with `sample_files!`); OCaml's samples are in `samples/ocaml/` and `ocaml_samples.rs`.
- **Not done:** a tour, bytecode debugging (earlybird), a `dune` file grammar.
- **Forms (later the same day).** OCaml has RCL forms like Nim, Zig and Go: `bindings/ocaml/rcl` (hand-written C stubs over `rcl.h` and the core modules `Rcl.App`, `Rcl.Event`, `Rcl.Value`, `Rcl.Consts`) plus the modules `rcl-bindgen classes ocaml DIR` generates (`Rcl.Button`, `Rcl.Args.MouseArgs`, variants for enumerations, labeled method arguments, closures for events), linked statically with the cached RCL runtime (no extra opam package); `ide/src/lang/ocaml_forms.rs` (form units: `unit1.ml` handlers registered by method name, generated `unit1_form.ml`, `rcl/dune` written before each build), the common Application and Button and Event Demo templates, and two Elm-style samples (Counter, To-do List). Inherited forms and frames are not supported for OCaml yet.

## 2026-10-27: Charts are a package

`Chart` and `ChartToolset` left the RCL core (`src/chart.rs`, `src/charttools.rs`, the `chart-tools` feature) for `packages/charts` (crate `rcl-charts`), a default package like Net and Python: installed with the IDE, restored by Component > Reset Packages, built by Rebuild Packages, shipped as `rcl_design_rcl_charts.dll`.

- **Compatible.** Class names, `.rfm` property names and the `Values` format are unchanged: forms saved before load as they were. Programs say `rcl_charts::chart::Chart` (was `rcl::chart::Chart`), add the `rcl-charts` dependency (the IDE does when a form uses the class), and handler stubs name `rcl_charts::chart::ChartPointArgs` and `ChartClickArgs`.
- **New architecture.** Panes with four axes each (linear, log, time, category; SI/engineering/scientific formats, units, minor ticks), series on columnar `f64` data (line with steps and splines, scatter with bubble size and color by value, area, bar, error bars, band, histogram, pie and donut), annotations, themes and palettes (Okabe-Ito, monochrome), min/max and LTTB decimation, ring buffers and a live window, data cursors, rubber-band selection, per-axis zoom, zoom history, keyboard navigation, PNG/SVG/PDF/clipboard export, dataset binding, fit lines.
- **Core changes** that came with it: `rfm::value_text` writes a collection as `<item ... end>` instead of `<>` (a package's collections travel as text); the design library marks its components as designing (a chart shows sample data); Rebuild Packages counts the default packages; `PackageComponent` exposes collection items to the Object Inspector and the collection editors.
- Guide: `docs/src/guides/charts.markdown`; sample: `samples/charts`; tests: `packages/charts/tests/charts.rs` and the unit tests in `packages/charts/src`.

## 2026-10-26: Craw form designer

`.crawform` files open in the visual form designer (Design and text pages, Alt+F12; F12 goes to the paired `.craw`), on the Rust designer's own surface.

- **Architecture.** Each Craw component is a stand-in RCL control (`CrawComponent`, `CrawRoot` in `ide/src/designer/ide/craw_forms.rs`) that carries the Craw class's published properties and events as reflected properties (from `craw/formClasses`) and draws the RCL control the `ui` class stands for (a card for any other class). So selection, drag and resize, grid and guides, alignment, z-order, tab order, copy and paste, the Properties and Events pages, the Structure tree, the palette and undo are the existing designer's. The text stays the server's: after each change the surface is diffed against what it showed before (`lang/craw_forms.rs`, `diff`) into `craw/formEdit` ops (setProperty, removeProperty, bindEvent, addComponent, removeComponent, renameComponent, moveComponent, reorderComponent), and the returned text replaces the form's text, so comments and untouched lines survive. Undo and redo are the designer's snapshots, synced the same way. A refused edit is undone on the surface; text that does not parse leaves the last good surface and an error.
- **Palette** built from the component classes (the `ui` library, then one page per project file); typed Inspector editors (int, float, string, bool, string list, component reference, color, `choices:` drop-down); a double click on an event writes the handler in the paired `.craw` (`CrawUnits`); diagnostics in Messages and the status line; Save writes the server's text (and refreshes an optional generated-code block of the paired file).
- **Projects.** `Craw: Application with a Form` template (`form: true`: opens in the designer; a sign-in window and its handlers, run with `ui.load_form`), File > New Form in a Craw project, Craw projects have form units.
- **Craw server** (additive): `craw/formClasses`, the `reorderComponent` op, and the built-in `ui` classes are part of every form's context.
- Tests: `lang::craw_forms` unit tests (classes, projection, diff to ops, handler stubs); `ide/tests/suite/craw_forms.rs` (also its own test target `craw_forms`) drives the real craw-lsp: open, drop, set a property, bind an event, move, undo, redo, rename, save, text-page edits and a bad text. Craw: `form::tests::reorder_...`.
- Not done: diagnostics as badges on the surface itself (they are in Messages and the status line); the generated-code block is opt-in; Windows is untested.


## 2026-10-26: Use Data Module

A form can now *use* a data module the way a Delphi form uses a unit (File > Use Unit), instead of only typing `Module.Source` into a DataSource property.

- **File > Use Data Module... (Alt+F11)** and the form's context menu: a dialog lists the project's data modules (datasets and data sources shown), tick the ones the form uses. Unticking one that a control still refers to keeps it and names the properties; the dialog's **Locate...** adds the file of a module the project lost.
- **`Uses` property** on forms and data modules, streamed as `Uses.Strings = ( 'ShopData' )`; it shows in the Object Inspector and under a **Uses** node of the Structure view (double-click opens the dialog). A form with references but no list gets it when it opens (not marked modified); saving adds every module a reference names. Forms and data modules of the other languages ignore it (their runtime is the same RCL).
- **Object Inspector:** `DataSource`, `MasterSource`, `ListSource`, `DataSet` and `Connection` lists offer `Module.Component` only for modules the form uses, and **Use <Module>...** last for the others (it uses the module and sets the property when one component fits). A typed qualified name adds the use.
- **Bind to...:** a data control dropped on a form that uses exactly one data source is bound to it; the designer's context menu offers **Bind to Module.Source** for any control with a `DataSource`, and **Use Data Module...**.
- **Renames and deletes:** renaming a data module or one of its components follows into the project's other forms (references and `Uses`) when the module is saved; deleting or removing a data module lists the forms that use it; a used module that is not in the project is told in Messages and the Structure view.
- Generated programs already created data modules before the forms and linked their engines (`db-*` features come from every `.rfm` of the project); a test now builds such a project (form with a DBGrid bound to a module's data source). New: `ide/src/designer/uses.rs` (model), `ide/src/designer/ide/uses_ui.rs`, `ide/tests/suite/ide_use_module.rs`.
- Not done: dragging a table or field from the data module's Structure view onto a form (the module and the form are never open at once; the Bindings Designer's drag target is a diagram, not the form surface); lookup-field editors still list their own datasets.

## 2026-10-26: polish after a GUI run of the new features

Found by driving the real window on dn1 (Harbor Foods) and fixed there.

- **SQL completion list.** Rows have a Lucide icon per kind (table, view, column, key, link for a foreign key, function...; the letters stay where the icon feature is off) and two columns: the name, then the type and detail in a column of their own, cut with an ellipsis; the box is wide enough for a foreign key's target and the selected row's pane shows the whole text. New `CompletionEntryKind::{Table, View, Key}`.
- **Ctrl+Enter runs the statement** in the SQL editor (extra key of SQL > Run; Ctrl+Alt+Enter stays). Profiles that give Ctrl+Enter to Insert Line keep it for the editor.
- **Query Builder grid:** a column is at least as wide as its title ("Group by" was cut at other font sizes).
- **Query plan window:** a plan with no figures at all (SQLite) gets shares guessed from the operators' kinds (full scans weigh most; said so in the box, the outline and the detail pane) instead of 0% everywhere; a share under 1% reads `<1%`; boxes are wider, show as many lines as fit at the zoom and name the operator in a floating tooltip with its full text; the outline is wider.
- **Data Diagram zoomed out:** below 30% the boxes keep their name (at the smallest readable size), and below 50% the box under the pointer is named in a tooltip.
- **Show Diagram** makes the data module a step per idle turn (read, module, tables, panes, diagram) with the step on the status line, and opens the diagram once instead of three or four times; the longest freeze on the sample went from 0.6-1 s to 0.3 s (debug build). Feature commands now tell the stall watchdog their name.
- **Product Tour** window: its target's place is the client area's real origin on the screen (GTK: `Widgetset::client_origin`; the menu bar's height was missing, so the window covered the tool bar); the place chosen is the first that leaves the target free, else the one that covers least.
- **Keyboard audit.** New `Ide::bound_keys` and `App::shortcut_owner`, and tests: no key runs two live commands outside the editors, every key of a command is on a control that is reached by it, new commands keep their keys in the editors. Found and fixed: extra keys of an earlier key profile stayed on their actions after switching profiles (Ctrl+Enter, F9...); Debug.Continue had F9 twice with Start.
- **Popup menus (GTK)** are opened with a synthetic button-press trigger event (no "no trigger event for menu popup" warning). The `gtk_widget_event ... WIDGET_REALIZED_FOR_EVENT` critical could not be reproduced here.
- The Net handoff text says eight palette classes (it listed nine); a test counts them.

## 2026-10-26: the Net package

### What was added
- **The Net package (`packages/net`, palette page "Net"), installed by default like Python4Rust.** `RestClient` is the first component: `BaseUrl`, `Headers`, `TimeoutMs`, `Retries`, `CacheSeconds`, `Async`; `Get`/`Post`/`Put`/`Delete`/`Execute`; `OnResponse` (2xx), `OnError` (no answer, or a non-2xx one with its status and body) and `OnBeforeRequest`. Set `DataSet` (a `MemDataSet`) and `RootPath` and every answer fills the dataset, so `DataSource` and `DBGrid` show a web API with no code. `Scheduler` runs named jobs (`Jobs`: `Name`, `Schedule`, `Enabled`) on an interval (`every 30s`, `every 5m`, `every 1h`) or a cron line (`30 3 * * 1-5`); `OnRun` fires for each due job, `OnError` for a schedule that does not parse. `MailSender` sends SMTP mail (`Host`, `Port`, `Security` None/StartTls/Tls, `UserName`, `Password` or `PasswordEnv`; `From`, `To`, `Cc`, `Bcc`, `Subject`, `Body`, `Html`, `Attachments`; `Send`, `SendTo`; `OnSent`, `OnError`). `AuthProvider` (`Kind`: Basic, Bearer, ApiKey, OAuth2 client credentials with a cached token) is what a `RestClient`'s `Auth` points at. `RestClient.ApplyUpdates` sends a `MemDataSet`'s cached changes to `Resource` (POST for inserted records, PUT to `Resource/<KeyField>` for changed ones, DELETE for deleted ones) and commits them when all went through (`OnApplied`). `SocketClient` and `SocketServer` are TCP with messages cut at a `Delimiter`; `WebSocketClient` does `ws://` and `wss://` text; `MessageQueue` is publish/subscribe by topic (`orders/+/paid`, `orders/#`) between components, forms and threads of the program. Design: `docs/superpowers/specs/2026-10-26-net-package-design.md`.
- **The Go tour (`ide/assets/tutorials/go`, `ide/src/lang/go_tour.rs`) and the Go chapter of the help (`docs/src/guides/go.markdown`).** 18 lessons (hello and printing, types and constants, control flow, functions and defer, slices and maps, strings and runes, structs, interfaces, errors, pointers, goroutines and channels, sync and context, generics, testing, modules and packages, files and JSON, an HTTP server with httptest, a concurrent capstone). The tour is one module (`go.mod`, module `gotour`); a lesson is a package `lessons/lessonNN_topic/` with `lessonNN_topic.go` and `lessonNN_topic_test.go`. F9 runs `go build -o bin/<stem> ./lessons/<stem>` and the program; Check Lesson runs `go test -count=1 ./lessons/<stem>/... -args -tryexercises`. The exercises' tests start with `tour.Exercise(t)` (`internal/tour`), which skips unless the `-tryexercises` flag is given, so a fresh tour is green. `_solutions/` (Go ignores the underscore) holds the finished lessons and `expected/` their output. The failing-test lines of `go test` name a file without its folder: `go_tour::parse_line` finds it under `lessons/`. Every lesson was run with Go 1.27.3 on dn1, unsolved (runs; Check fails) and solved (Check passes, output equals `expected/`); the ignored test `every_go_lesson_fails_its_check_unsolved_and_passes_solved` repeats that.
- **Go forms link on Windows with MinGW (the RCL DLL).** The first real Windows run of a Go form failed to link: the MSVC static library `rcl_capi.lib` cannot be read by MinGW's `ld` (`cannot find /defaultlib:msvcrt`, from `rustc --print native-static-libs`, whose `/defaultlib:` directive was passed through as a file name), and Go put the same library twice on the link line (`CGO_LDFLAGS` reaches every cgo package, `runtime/cgo` and `rcl`), giving `multiple definition of .weak.__udivti3.default`. Reproduced on dn1 with a cross-built `rcl_capi.lib`, Go 1.27.3 and Debian's MinGW gcc 14 (the same two errors), then fixed: on Windows Go programs link `rcl_capi.dll` (the runtime build copies the cdylib to `lib\dll\`, alone in its folder so `-lrcl_capi` cannot find the `.lib`; its export table is read by `go_win::pe_exports` as a check), the build sets `CGO_LDFLAGS=-L<folder>` and the binding (`bindings/go/rcl/rcl.go`) names `#cgo windows LDFLAGS: -lrcl_capi` once, and `rcl_capi.dll` is copied beside the program. `/defaultlib:...` words are dropped from the native libraries. The C compiler is chosen in a fixed order (`CC`, MinGW `gcc` on the PATH, Nim's `dist\mingw64`, w64devkit, MSYS2, scoop, WinLibs, llvm-mingw clang, `zig cc`; `go_win::pick_gcc`), and a missing compiler, or one that is only `cl.exe`, gets an explanation (`go_win::no_compiler_help`). Verified under Wine on dn1: the hello form and a generated form project, built with MinGW gcc and with `zig cc`, run (`--selftest` and the window). Not verified on a real Windows machine.
- **Nim, Zig and Go templates and the polyglot samples build on Windows.** Zig forms failed to link on Windows (`undefined symbol: __declspec(dllimport) fputs`): Rust's static library wants the DLL form of Microsoft's C runtime, which Zig's MSVC target does not link. Zig forms now build for MinGW's ABI (Zig's own libc, no Windows SDK) and link `rcl_capi.dll`, copied to `zig-outin`; projects made before are migrated on their next build. **Nim: Library** failed on F9 (`nimble build` says "Nothing to build" without a program): a library is now compiled with `nimble c --compileOnly`. **Zig: Node.js Addon** failed on F9 (`invalid option: optimize`): its `build.zig` offered `--release` instead of `-Doptimize`. On Windows the Zig Python extension finds `python3.lib` from the Python that runs the tests and reads the Python objects it needs through the DLL's import table (a plain `extern var` read as null and crashed); its pytest run no longer loses the path to the module to a backslash; both Node.js addons (Nim and Zig) make an import library for `node.exe` themselves (`dlltool`) in place of asking for `node.lib` (the module loaded with unresolved Node-API functions and crashed). The `nim-app` and `zig-app` samples got the same Windows settings as the templates (`--cc:vcc`, the DLL, `mainCRTStartup`, `rustkit.dll` beside the program) and run their self-tests there. New tests: every Nim, Zig and Go template without a form builds (in a folder with a space in its name) and its tests pass. Lua modules (no Lua here) and the Zig debugger on the new Windows build are not verified.
- **Default packages are a list.** `packages::DEFAULT_PACKAGES` (`python`, `net`) replaces the Python-only code in `packages.rs`, `packages_ui.rs` and the settings (`no_python_package` became `off_packages`; the settings file keeps `python_package=off` and adds `net_package=off`). A package that ships a prebuilt design-time library beside `rust-studio.exe` (`rcl_design_<crate>`) is loaded from there instead of being built; the Windows installer script (`tools/build-windows-on-dn1.sh`) now builds `rcl_design_rcl_net.dll` for the Net package. The designer keeps a package component's component references (`RestClient.DataSet = MemDataSet1`) itself, since the package's library has none of the form's components.

## 2026-10-25: first-run help, a clearer palette, and a Zig completion fix

Found by installing the build on a second computer and by testing Zig completion with the real ZLS.

### What was added
- **Windows installer from a Linux server.** `tools/build-windows-on-dn1.sh [host]` cross-compiles Rust Studio and the data package for MSVC with cargo-xwin (clang-cl, lld-link, the Microsoft CRT and SDK from xwin), generates the help, stages RCL's source, runs Inno Setup under Wine and brings back only the installer (`dist/installer-dn1`). `--check`, `--fresh`, `--no-help`, `--fallback-gnu` (not exercised), `--chm-back`, `--setup`. `installer/RustStudio.iss` takes `/DCompressionLevel=` (Wine needs `lzma2/ultra`).
- **The SQL tools read more SQL and say more about it.** The parser now reads `ON CONFLICT ... DO UPDATE SET` / `DO NOTHING`, MySQL's `ON DUPLICATE KEY UPDATE` and `INSERT ... SET`, `MERGE`, data-modifying `WITH` entries, `ALTER TABLE` (add, drop, rename and change columns, rename the table), `GROUPING SETS`, `WITH ROLLUP`, PostgreSQL's `ANY (SELECT ...)`, `ARRAY(SELECT ...)`, jsonb's `?`, `TABLESAMPLE`, MySQL index hints and multi-table `DELETE`, `UPDATE ... ORDER BY ... LIMIT`, DuckDB's `* EXCLUDE (...)`, `* REPLACE (...)`, `FROM 'file.parquet'`, `USING SAMPLE` and list comprehensions. Names inside upserts and `MERGE` are checked (`excluded.col` is a column of the target), and the statements after an `ALTER TABLE` see its changes. New inspections: a cross product (`FROM a, b` nothing connects), a column neither grouped nor aggregated, an aggregate in `WHERE`, a table of the `FROM` that is never used, a repeated name in the select list, and comparisons that convert a side. New in completion: values by the column's type inside `VALUES (...)`, snippets (`sel`, `ins`, `cte`, `JOIN ... ON`), and parameter hints for function calls. New refactorings: **Introduce a CTE**, **Change keyword case**, and renaming a column also renames its definition in the script.
- **The table designer and the schema compare go further.** Views and triggers are compared by their definitions and migrated around the table changes (dropped before, created after; `CREATE OR REPLACE VIEW` where the database has it). Columns can be reordered (SQLite and DuckDB rebuild the table, MySQL uses `MODIFY ... AFTER`, PostgreSQL says it cannot). Indexes keep their options through a rebuild: access method, `INCLUDE`, `DESC`, collation, expressions and partial `WHERE`, read from the catalog. The type list offers the database's enum and domain types. A table that is renamed and rebuilt is renamed first, so other tables' foreign keys follow it. New: **Create Script of the Database...** (the whole schema as a script for SQLite, PostgreSQL, MySQL, DuckDB or standard SQL) and **Copy Table to Another Connection...** (structure and rows, with a progress window and Cancel).
- **SQL statements run on a thread of their own and can be canceled.** The SQL editor no longer freezes on a slow query: the info line counts the time, **Cancel** stops the statement within a moment (SQLite, DuckDB, PostgreSQL, MySQL; not ODBC), closing the script cancels it, and a manual transaction is not affected. New `rcl::db::runner::StatementRunner` (feature `db-async`) and `ide/src/sqlrun/session.rs` for other tools; the data package's interface version is 6 (`RunJob`, `CancelJob`) and it is built with `db-async`.
- **The Database Explorer is a navigator (DBeaver's, without JDBC).** Folders of connections, connection types (Development, Test, Production) and colors, read-only / confirm / manual-commit flags and init SQL honored by the SQL editor, an SSH tunnel through the operating system's `ssh`, duplicate / rename / import / export of definitions (and import from DBeaver's `data-sources.json`), sequences / routines / triggers / indexes in the tree, wildcard filter, favorites, link with editor, a Properties view (F4) with References and DDL, Generate SQL, Copy, Compare Tables, Rename / Duplicate / Drop / Truncate / Maintenance through the script preview, Find in Database, a text search across all tables, and server information (sessions, locks, variables, users). See the data-access guide.
- **Editor groups.** Up to four groups in a grid (*View > Editor Groups*): Split Editor Right / Down open the file as another tab of the same file (the text, the modified mark and saves are shared; caret and scrolling are separate), dragging a tab to a group's middle, its strip or its edge moves it or splits the group (an outline shows where), Move Editor to Next / Previous Group, Focus Group 1-4 (Ctrl+1..4 in the VS Code profile), Equal Group Sizes, Join Groups and Close Group; the group with the focus carries an accent bar on its tab; the arrangement and each group's tabs come back with the project. `Files.SplitRight` used to move the tab, `Files.MoveToNextGroup` does that now. Only code tabs move between groups: the Design tab, the form's text and the diagrams stay in the first group.
- **Find in Files is a search view.** The Search Results pane has the query, replace, match case / whole word / regular expression / preserve case boxes (include and exclude behind `...`), searches as you type on a worker thread and streams the matches file by file into a tree: files with match counts, then each match with its line and the match highlighted (old text struck out and the new text after it when a replacement is typed). Replace one match, a file or everything (open files in their editors with one undo step), preview a file's replacement as a diff, dismiss matches, Next / Previous Search Result (F4 / Shift+F4 in the VS Code profile), Up / Down walk the search history, collapse / expand all, and *Open Results in an Editor* (a navigable `.search` document). Folders skipped by name in `search.exclude_folders`; a switch for `.gitignore` files. References use the same tree.
- **The visual query builder reaches the whole of a SELECT.** Its SQL reader is now the parser of `sqltools` (the small reader of its own is gone), so `WITH` / `WITH RECURSIVE`, derived tables, `EXISTS`, `= (SELECT ...)`, `USING`, chains of `UNION` / `INTERSECT` / `EXCEPT` and every `LIMIT` form read into the canvas. New **More...** menu: add a set operation, a derived table or a WITH query (each opens on the canvas with *Back* to the query around it), a subquery condition on the selected field, edit or remove a part, arrange the tables by their joins, show only the joined columns, zoom, copy and paste tables, save the diagram as PNG/SVG, use a result cell as a criterion. **Run** is on a thread of its own with a **Cancel** button; queries with `:name` parameters bind them (not pasted into the SQL). SQL Server through ODBC gets `TOP` and `OFFSET ... FETCH NEXT`. The toolbar has two rows and its message is cut with "..." instead of painting over the panes beside it.
- **A SQL editor.** `.sql` scripts are editor tabs with a SQL tool window: a connection from the Database Explorer, Run (the statement at the caret or the selection) and Run Script with Cancel between statements, Commit and Rollback in manual mode (with a warning for open changes), placeholders asked for, Explain, one result tab per result set with pages (More), sort, filter, copy as CSV, TSV, JSON, Markdown or INSERTs, export to CSV, JSON, Markdown, SQL and Excel (`.xlsx`, written with the `zip` crate the IDE has already), comparing two results, editing a one-table result in the grid and writing it with Apply, a searchable query history and named snippets, and a question to the assistant with the schema as context. Drag a table from the Database Explorer onto the script to insert its name. No new dependency; engine statements cannot be interrupted (the engines live on the window's thread).
- **SQL understanding for the IDE (`ide/src/sqltools`).** A tolerant SQL parser for SQLite, PostgreSQL, MySQL, DuckDB and ODBC text, name resolution against the connection's schema (aliases, CTEs, subqueries, tables a script creates), completion (tables, columns by alias, join conditions from foreign keys, INSERT column lists, dialect functions), inspections with quick fixes (unknown or ambiguous names, joins without ON, UPDATE/DELETE without WHERE, `= NULL`, unused CTEs), a formatter that keeps comments and is idempotent, find usages / go to definition / rename for tables, columns, aliases and CTEs, and token kinds for coloring. It is IDE-only code; programs built with RCL do not contain it.
- **A sample database.** *Database: Add Sample Database (Harbor Foods)...* makes a 13-table SQLite database (foreign keys, composite keys, check constraints, indexes, views, triggers, 250 orders) in the user's data folder and adds its connection, by rule (`$(AppData)/Rust Studio/Samples/harborfoods.db`), to the Database Explorer. *Reset Sample Database*, *Sample Database Tour*, and *Show Sample Database Script...* (PostgreSQL, MySQL, SQLite; never run for you; the PostgreSQL and MySQL scripts have been loaded into real servers: 250 orders, triggers, views and the function or procedure all work).
- **A visual query builder** (*Tools > Database > Visual Query Builder*, or from the Database Explorer): tables dragged onto a canvas join by their foreign keys, a tick shows a column, a grid holds the fields (alias, sort, totals, group by, `AND`/`OR` criteria rows, `HAVING`), and the SQL in the connection's dialect is shown, editable and read back into the canvas when the designer can draw it. Run it, open it in the SQL editor, save it as a `.qbe` file (the connection's name, no path). Model and SQL writer/reader: `ide/src/sqltools/qbe_model.rs`; window: `features/qbe.rs`.
- **Missing rust-analyzer or an old Rust now explain themselves.** The Output pane, the status bar ("rust-analyzer missing - click to install"), the Start page and a one-time prompt say what is wrong and the one action to take, with the manual `rustup` command. New **Tools > Install rust-analyzer** and **Tools > Update Rust Toolchain...** (output streamed to Messages; Stop works). A project that needs a newer Rust than the one installed (`rust-version`, edition, RCL's own minimum, or the compiler's "requires rustc X") gets a message that names both versions.
- **Nim without a C compiler** is detected before a build or a `nimble install`, and after the fact from the compiler's error text. **Tools > Install C Compiler for Nim...** installs WinLibs MinGW-w64 through winget on Windows, runs `xcode-select --install` on macOS, and shows the apt, dnf and pacman commands on Linux. The IDE then finds the compiler for the programs it starts and redoes the failed step.
- **Palette pages have useful names.** *Misc* and *Extra* are gone: *Extended Edits*, *Extended Lists*, *Storage* and *Validation* are new; PrintPreview moved to *Dialogs and Printing*, CodeEdit to *Common Controls*. Pointing at a palette item says what it is, in the status bar and as a tooltip, from the one-sentence description in the component reference.
- **Start-up opens your last project**, unless it is a sample, a language tour or the unsaved scratch project; then it opens the empty Windows application.
- **Builds can no longer hang for ever.** A build tool that prints nothing for 5 minutes (15 for cargo) is stopped with a message (`RS_BUILD_STALL_SECS` changes the limit, 0 turns it off). Stop now ends the whole process tree, and a child that outlives a build no longer keeps it "running".
- **Installer:** the default folder is `...\Programs\RustStudio`, the desktop icon is ticked by default, installed help files are unblocked (a downloaded `.chm` shows blank pages in Windows' HTML Help viewer), and a *Help (in browser)* Start menu entry opens the same help as web pages.
- **Design tables and compare schemas** (Database Explorer): a table designer (columns, indexes, foreign keys, checks) with the DDL shown live, **Compare Schemas** (two databases or a snapshot, a migration script and the one that undoes it), an editable **schema diagram** (drag a column onto another for a foreign key; forward-engineer a script for another database; SVG/PNG and Markdown export). Every change is previewed first, a script that loses data asks twice, and PostgreSQL, SQLite and DuckDB run it in one transaction that a failure rolls back. SQLite and DuckDB rebuild a table for what `ALTER TABLE` cannot do. New: `ide/src/sqltools/{ddl,schemadiff,schemadoc}.rs`, `features/dbdesigner/`.
- **Timeline** (View > Tool Windows): the active file's local history versions and Git commits in one list, with Compare and Restore; **Select for Compare** / **Compare with Selected** in the Projects tree.
- **Format on Type** (View > Editor, on by default): the language server's on-type edits, for the trigger characters it lists. Inlay type hints, inlay parameter hints and semantic colors each have a switch.
- **Surround With...** (Edit), snippet variables (`$TM_FILENAME`, `$CURRENT_YEAR`...).
- **Data tools in the Database Explorer (what DBeaver offers for data, without JDBC).** Double-click a table: a **data viewer** tab pages it on the server (200 rows a page), sorts by a header click, filters with a `WHERE` box or *Filter by This Value* / *Distinct...*, follows foreign keys (and shows the rows that refer to a row), looks at a value (JSON and XML made readable, hex and text, a new UUID), copies rows as CSV, TSV, JSON, JSON lines, XML, HTML, Markdown or SQL, and edits in place: changes are pending until *Apply*, which writes them as one unit; add, duplicate, delete, set NULL and paste rows work too, a read-only connection opens read only, a Production one asks first, and *Manual commit* keeps writes in an open transaction until *Commit*. *Data > Export Data* writes a table, or what the viewer shows, to CSV, TSV, JSON, JSON lines, XML, HTML, Markdown, SQL `INSERT`s (with the `CREATE` if wanted), Excel or (DuckDB) Parquet, in UTF-8, UTF-8 with BOM, UTF-16 or Windows-1252, a page at a time with progress and Cancel. *Import Data* reads CSV, TSV, JSON, JSON lines, Excel, SQL scripts and (DuckDB) Parquet into an existing or a new table (types guessed from the values; modes insert, skip duplicates, upsert, update only, replace; stop-and-undo or skip-and-log). *Transfer Data* copies tables between any two connections (types converted to the target's, foreign-key order, indexes and keys, one transaction a table). *Compare Data* matches two tables by key and writes the `INSERT`/`UPDATE`/`DELETE` script that makes one like the other. *Generate Test Data* fills a table with seeded, repeatable rows (names, e-mails, dates, amounts, patterns; foreign keys pick parent values; unique columns are unique). *Column Statistics* shows distinct values, nulls, extremes, mean, lengths, top values and histograms. The engines of all this are in `ide/src/dbdata` (headless, tested against real SQLite and DuckDB files); no new dependency, and nothing of it is in programs made with RCL.

- **The editor's right-click menu is in submenus.** Go to Definition, Peek Definition, Find All References, Rename Symbol and Quick Fix stay at the top, then Cut, Copy and Paste, then *Go To*, *Source*, *Run and Debug*, *Fold*, *Transform*, *AI Assistant* and *Version Control* (the 33 loose items put the clipboard off the screen). A tab's menu shows the key of Close (Ctrl+F4).
- **Tools > Options > Editor has a Saving group:** auto save (off, after a delay, when the editor loses focus), its delay, and trim trailing whitespace, final newline and trim final newlines on save. They are the settings of File > Auto Save and File > Tidy on Save, and the File menu's checks follow them.
- **Projects without a form have no Design tabs** (console, library, Nim and Zig programs that make no form). **View > Form Designer** holds the grid, snap, guides, anchors, Bindings and Data Diagram items (the View menu had run out of access-key letters). File's feature items (Auto Save, Tidy on Save, New SQL Script) sit above Exit.
- **New Items is resizable and remembers its size.** Its search box has the focus: words find a wizard on any page (titles first), the list shows its page, and the right side has the wizard's name and description.
- **Empty states say what to do.** The Projects pane with no project open has **Open Folder...**, **New Project...** and **Recent...**; the Database pane with no connection has **New Connection...** and **Add Sample Database**, at the top.
- **The Start page follows the theme** (it was a white page in the dark theme).

- **PostgreSQL, MySQL and ODBC were run against real servers for the first time** (PostgreSQL 17, a current MySQL, psqlODBC; user-space installs on the build server, `ide/tests/fixtures/dbservers.sh`). The data-layer tests (`RCL_TEST_PG` / `RCL_TEST_MYSQL` / `RCL_TEST_ODBC`, 100+ tests, with and without `db-decimal` and `db-datetime`) pass, and the new `db_server_features` and `ide_servers` suites check what SQLite cannot: errors classified from SQLSTATE and MySQL error numbers, lock waits and deadlocks, savepoints, the isolation level the server reports, array DML, rowset fetching, `AbortJob` and `CmdExecTimeout` on a running `pg_sleep` / `SLEEP`, stored functions and procedures with OUT and INOUT parameters, the schema reader, the table designer's DDL created, altered, reversed and rolled back, schema compare and migration between two databases, `EXPLAIN`, completion and inspections on the real catalog, and the Harbor Foods scripts. How to run them yourself: *Trying the server engines* in the data-access guide.

### What was fixed
- **Found by the server runs, and fixed:**
  - A PostgreSQL connection owned by a worker thread (`CmdExecMode` other than blocking) aborted the whole program when the thread ended (the driver closes a connection on a runtime that is already gone); a worker now closes its connections before it ends.
  - Array DML on PostgreSQL and MySQL left the rows before a failing row in the table; it is now one transaction (a savepoint inside an open one), all or none, as on SQLite.
  - A canceled MySQL `SELECT SLEEP(...)` ends normally on the server; the canceled job now reports *canceled* instead of handing back rows.
  - A MySQL CHECK violation (`Check constraint 'x' is violated`, MariaDB 4025) and a missing default (1364) were classified as "other"; they are constraint violations.
  - MySQL string and date defaults were read without their quotes, so a script made from them (`DEFAULT new`) did not run.
  - A schema dump, and the migration of a table that is new, named the source database in MySQL (`rcl_test.orders`) and so changed the wrong database.
  - `UpdateSQL` statements were ignored when the dataset was opened normally (the dataset is out of the registry while it opens); a `db_updates` test that had been failing passes again.
- **Nim:** nimlangserver's completion was tested for real (members, UFCS procs, enum values, signature help, hover, definitions, save diagnostics, the form unit). Module names after `import`/`from`/`include`/`export` and `std/` now complete from the file system (nimsuggest has none); a `/` elsewhere asks for nothing. Text typed while the project's nimsuggest is starting was ignored by nimlangserver: it is now sent the open files again once nimsuggest says it is up.

- **Designer: resizing the form from its bottom-right corner.** The handles are drawn centered on the form's right and bottom edges, but the mouse only reached the designer inside the form, so most of each handle (and the whole corner square except 6 by 6 pixels) could not be grabbed and the resize cursor did not show on it. The design host now passes the mouse over a handle outside the form to the designer (press, drag and release), shows the resize cursor there, the corner wins over the edge handles, the form's right and bottom edges can be grabbed along their whole length (6 px outside, 3 px inside), and the "width x height" readout of a form resize is no longer clipped away.
- **Rust:** rust-analyzer's completion was tested for real on a console program and on a form application (Button, Memo, DBGrid on a SQLite table), also against the `rcl` folder copied as the installer lays it out beside the program. A form's components (`self.Button1()`, `self.Memo1()`, ...) now come first in the list after `self.`: the form derefs to the whole `App`, and rust-analyzer ranked that type's methods (`create`, `with_taken`, ...) ahead of them (they were 19th and 20th). A new suite (`rust_completion`, it skips where rust-analyzer is missing) checks `std::` and `use` paths, associated functions, fields and methods with their argument snippet, derive and attribute names, macros, postfix completion, the auto-import's `use` line, hover, signature help, inlay hints, syntax and `cargo check` diagnostics, the server's own target dir, and completion while the IDE builds (stopping that build ends cargo's compilers too). Measured on dn1: the server is ready in 60 ms and has loaded a console project in 5 s (600 MB), a form project in 8 to 18 s cold (930 MB); a list takes 40 to 340 ms, 1.3 s for the first `self.`.
- **Zig:** `rcl.` and `cls.` gave no completions in form projects (ZLS could not read the absolute runtime path in `build.zig`; it is now relative to the project, and older projects are migrated on their next build). `@` and `"` now trigger completion, and the first request after start-up is no longer lost.

## 2026-10-24: the editor, faster builds, a UI review, and the installer

VSCodium 1.140.06880 (the latest release) was run next to Rust Studio on dn1 and compared feature by feature; the gaps that were real are fixed. The IDE's UI was reviewed with screenshots and its clear defects fixed. Build times were measured. The installer is built by one restartable script.

### What was added

#### The editor keeps your files as they are
- **Tabs stay tabs.** Saving a tab-indented file (a Makefile, Go, TSV) used to rewrite its tabs as spaces. They now stay tabs, drawn to the next tab stop, and Tab, Enter and paste follow the file's style.
- **Encodings.** A file that was not UTF-8 was saved with replacement characters. UTF-16, UTF-8 with a BOM and about twenty other encodings (Windows-1252, ISO-8859, Shift JIS, GBK, KOI8...) are now saved byte for byte. Invalid bytes warn before you save. Line ends (LF, CRLF, CR) are kept; mixed ends are flagged.
- **Status bar.** Position (go to line), indentation, encoding, line end and language, all clickable. *Reopen with Encoding*, *Save with Encoding*, *Detect Indentation*, *Convert Indentation to Spaces / Tabs*.
- New dependency: `encoding_rs`.

#### Editing commands
- **Edit > Sort and Join**: sort ascending and descending, delete duplicate lines, reverse, join, transpose, trim trailing whitespace, delete all left and right.
- **Edit > Transform Case**: title, snake, kebab, camel and Pascal case, beside upper and lower.
- Cursor undo and redo (Ctrl+U), select to bracket, move the last selection to the next match.
- Fold by level 1 to 7, fold recursively, toggle a fold, fold all regions or comments, fold all but the block at the caret. The keys are in `vscode.keys` as `Editor.*`.
- **Find**: preserve case, find in selection, Alt+Enter selects every match, Up and Down walk the search history.
- **Find in Files**: include and exclude globs, Replace All with a confirmation, files read in their own encoding.
- **Quick Open**: recent files first; `name:line:col`.
- Rulers (View > Rulers...), and dragging selected text to move it (Ctrl copies).

#### Saving, history, sessions
- **File > Auto Save** (off, after a delay, on focus change) and **File > Tidy on Save** (trim trailing whitespace, final newline, trim final newlines, restore the last project on start).
- **Reopen Closed Editor** (Shift+Ctrl+T) and a tab menu (close others, to the right, saved, copy path, reveal).
- **Local history**: every save keeps a copy (50 versions or 30 days, files up to 4 MB), with compare and restore. Compare the active file with the saved file, the clipboard or another file.

#### Faster builds for the programs you make
- Link time is not the cost: a generated program rebuilds in 0.4 to 0.7 s after the first build, on Linux and Windows alike. The costs are the first build (25 to 50 s), release builds with fat LTO (9 to 18 s per edit) and, for Rust Studio itself, a release build (about 11 minutes).
- New projects get `[profile.dev.package."*"] debug = false` (older ones once, unless they have the section): the dependencies carry no debug information, your own code keeps it. A code-editor + SQLite program went from a 116 MB exe and 2.4 GB `target` to 16.7 MB and 628 MB.
- New and older projects get `[profile.release-fast]` (no LTO, 16 code-generation units, incremental): a small program's release rebuild goes from 18 s to 0.2 s.
- The repository's `Cargo.toml` has `[profile.fastrel]` for iterating on an optimized Rust Studio: 45 s after an edit against 680 s for `--release`.
- Not done, for later: splitting the `rust_studio` crate (its ~10 s dev rebuild), a shared `target` folder for generated programs (a second project's first build 0.4 s instead of 30 s), warming a cache at install, sccache and Windows Defender exclusions (advice only).

#### The installer
- `installer/build-installer.ps1` and `installer/RustStudio.iss`. Four restartable steps (`build-ide`, `build-data`, `stage`, `installer`), each skipped when its output is newer than its inputs. Options: `-Force`, `-From`, `-To`, `-KillRunning`, `-Jobs`, `-Iscc`. It names the failing step and the command to continue. It refuses to build while a Rust Studio is running from the target folder, unless `-KillRunning`.
- Later: two more steps in `build-installer.ps1`, to match `tools/build-windows-on-dn1.sh`: `build-net` (the Net package's `rcl_design_rcl_net.dll`, staged beside the exe) and `build-craw` (the four Craw tools from `$env:CRAW_SRC` or the sibling `Craw` folder, retried up to 3 times on a rustc SIGSEGV, staged under `craw\`). `-NoCraw` leaves Craw out; a missing Craw folder is a warning.
- Output: `dist/installer/RustStudio-Setup-<version>.exe`. It installs per user by default, offers a desktop icon, and does not set `RCL_PATH`. Not signed, so SmartScreen warns.
- **Installed IDEs find RCL.** `install_root()` and `bundled_rcl_dir()` in `ide/src/lang/rust/codegen.rs`: `RCL_PATH`, else the `rcl` folder next to the executable (about 55 MB, RCL's source without `target` folders), else the folder the IDE was built from. The first build of a project in an installed IDE needs crates.io.

### Fixes
- **The Start page overflowed its tab under GTK** and covered the docks, bottom pane and status bar (the scroll box grew to the size of its content).
- **Edits the IDE made itself** (Format, Rename, Quick Fix, Clippy fixes) were never reported to the language server, so the tab dot and inlay hints stayed stale until the next key.
- **Dark theme:** the Projects tree's git colors (dark green on dark) and the AI transcript were unreadable.
- **Keys:** Shift+Ctrl+F10 was bound to three commands. Peek Definition is now Shift+Alt+F12, Run Test at Cursor Shift+Ctrl+F8, and Shift+Ctrl+F10 is Set Next Statement only.
- **Menus:** key hints were not right-aligned in some GTK menus; the editor's right-click menu had Cut, Copy and Paste at the bottom of 33 items, cut off by the screen, and now starts with navigation and the clipboard.
- The window title said "Form1" for a program with no form; it now reads "Rust Studio - project - file".
- *WSL Toolchains...* and *Select Target* are hidden on a PC without `wsl.exe`.
- The editor font defaults to Monospace off Windows (saved settings are untouched).
- The Start page showed a failing `nim --version` with raw color codes; they are stripped.
- Three menu items were renamed so every menu key stays unique.
- Also since the last notes: View > Tool Windows has a *Debug Windows* submenu; `DesignInfo` is saved for non-visual components (undo no longer moves them); tab strips can shrink (`ShrinkTabs`); the status bar's message panel stretches, and empty panels collapse; an input dialog sizes to its text; GTK popup menus and tab menus work; new Zig Debug projects build with the LLVM back end; Nim Locals show the names you wrote.

### Tested
- RCL lib 269 and suite 745; IDE lib 386 and suite 335 (2 timing failures, both pass alone); new `ide_files` (6 tests) and `ide_ui_review` (9 tests) suites.
- A GTK real-display test measures the Start page before and after the fix (1518 px tall against 760).
- Windows: `cargo check` of RCL and the IDE passes, and the release build of the IDE (fat LTO, 3m43s once only linking was left) and of the data package (43 s) completed. The installer built (28.4 MB). Install, uninstall and the Windows test run are still to do.

### To know
- Existing projects get the two new profiles added the next time Rust Studio saves them.
- Not done from VSCodium's list: Zen mode, preview and pinned tabs, the gutter lightbulb, format on paste, color swatches, a search results tree, breadcrumb pickers, split editor groups, a settings UI with search. The full table is in `docs-notes/vscodium-gap.md`.
- The editor right-click menu is long (33 items); grouped submenus are a suggestion.

## 2026-10-23: the debugger's open items, a database workflow, and FireDAC's strengths

The ten open items from the Windows session are done. The work moved off WSL (24 GB) to a build server, dn1 (Debian 13). The debugger was run there for real under all three adapters: CodeLLDB, lldb-dap and GDB. On top of that came a Database Explorer with drag-and-drop data binding, FireDAC's strengths in RCL's data layer, draggable tool panes, and a quieter AI assistant.

### What was added

#### Set Next Statement by dragging
- Drag the yellow execution arrow in the gutter to another line: that line runs next.
- The arrow's tooltip says so. Only the top frame's arrow drags, and only when the adapter can move the program (`gotoTargets`).
- A click on the arrow's line still toggles a breakpoint; Shift+Ctrl+F10 and the right-click menu still work.
- The editor (RCL's `CodeEdit`) has a new event for this: gutter marks can be made draggable, and `on_gutter_drag` fires when one is dropped on another line.

#### Instruction breakpoints
- In the Disassembly tab, click left of an instruction, or press F5 there, to stop when that instruction runs.
- They show as red dots in the Disassembly and as `Instruction: 0x… main.rs:6 fn` in Breakpoints.
- They last for one session, because addresses change from run to run.
- Stepping in the Disassembly now keeps the Disassembly in front. Before, each stop brought the source back, so the next F8 stepped a whole line.

#### Writing memory
- The Memory pane has a Write... button, and a double-click on a row does the same.
- The dialog shows that row's bytes (`0x2000: 48 65 6C …`). Type hex bytes, or a quoted text with `\n`, `\t`, `\0`, `\\`, `\"` and `\xNN` escapes.
- After the write, the view, Locals and the watches are read again.

#### Data breakpoints kept by the project
- Break When Value Changes is saved in `.forge/debug.json`, with the variable and the function it was set in.
- The next session sets it again by itself: a hidden breakpoint stops in that function, the value is watched again, and the program goes on.
- Until then, Breakpoints shows it as "(set when the program stops in fn)".
- Delete removes it from the project. Delete All now removes every kind of breakpoint.

#### View Memory of a Vec, String or Box
- View Memory now shows the heap buffer (the elements), not the struct that points to it.
- This works under CodeLLDB, lldb-dap and GDB. Type `&v` in the address box to see the variable itself.

#### Inline values in format strings
- Variables named inside format strings get inline values too: `println!("{total} {s:?}")`, and Nim's `fmt"{x}"` and `&"{x}"`.

#### Database Explorer
- A Database tab in the left dock, beside Structure and Outline (View > Tool Windows). It lists your connection definitions, and under each its tables and views, columns (with PK and FK marks) and foreign keys. A filter box narrows it.
- Right-click: New Connection, Edit, Test, Refresh, Create Data Module, Show Data Diagram, Preview Rows, Delete.
- Connection definitions (Delphi's ConnectionDefs) are kept per user (`connections.toml` beside the IDE settings) and per project (`.forge/connections.toml`; the project wins). Passwords are never written to the file: a `PasswordEnv` name, or a login prompt.
- Drag and drop, each drop one undo step:
  - a connection onto a data module makes a connection that names its definition; no machine path goes into the form file;
  - a connection onto a form offers to create a data module;
  - a table onto a module makes its dataset and DataSource, with lookups and master-detail links;
  - a table onto a form makes a bound grid;
  - selected columns onto a form make labeled, bound controls.
- The Object Inspector can pick a data module's components from a form (`ShopData.CustomersSource`). A module's right-click menu has Add All Tables from the Database.
- The data diagram opens from the explorer.

#### Where the database is at run time
- New connection properties, working like Delphi's:
  - `ConnectionDefName` takes a connection's parameters from a named definition; anything set on the component wins;
  - `DatabaseLocation` (SQLite, DuckDB) and `FileLocation` (CSV, Parquet) give the file as a path with `$(AppDir)`, `$(AppData)`, `$(Documents)`, `$(Temp)` or `$(Env:NAME)`;
  - `LocationPrompt` (`lpNever`, `lpIfMissing`, `lpAlways`) asks the user for the file with an open dialog at run time and remembers the answer;
  - `ActiveStoredUsage` keeps a connection open at design time only (the designer's live data), not in the shipped program.
- `$(Env:NAME)` works in host, port, database and user of the server engines. A `connections.toml` beside the program, or in the user's config folder, can change a definition after it is shipped.
- A connection made by dropping from the explorer defaults to `$(AppData)\<app>\<file>`. The development file's path stays in the definition, used at design time only.

#### FireDAC's strengths in RCL
Each one is behind its own Cargo feature, off by default: a program that doesn't use it compiles none of its code. Rust Studio switches on the features a form needs.
- **Cached updates, fixed and completed (core `db`).**
  - `ApplyUpdates` is atomic: a failure rolls back and nothing is written twice. Generated keys and defaults come back after an insert.
  - `MaxErrors`, `CommitUpdates`, `UndoLastChange`, `RevertRecord`, `UpdateStatus`, `FilterChanges`, and the events `OnUpdateRecord`, `OnUpdateError` and `OnReconcileError`.
  - `UpdateMode` (key only, changed fields, all fields: optimistic locking), `KeyFields`, `RefreshMode`, `UpdateTableName` (a query becomes writable) and `CheckReadOnly`.
  - `SchemaAdapter` applies master and detail datasets together, in order.
- `db-updatesql`: UpdateSQL, custom insert, update, delete and refresh SQL.
- `db-delta`: pending changes saved to and loaded from a file or stream, as JSON, XML or binary.
- **Transactions and errors (core `db`).**
  - Nested transactions with savepoints, isolation levels, `AutoCommit`, `CmdExecTimeout`, and `UpdateTransaction` for a dataset's writes.
  - Errors carry a kind (duplicate key, foreign key, locked row, deadlock, server gone, timeout, ...), worked out from the database's own codes.
  - SQLite connection `Params` run as PRAGMAs.
- `db-trace`: a hook that sees every statement with timings, and a TraceFile component.
- `db-reconnect`: a lost connection is noticed and restored (`OnLost`, `OnRecover`, `OnRestored`).
- `db-login`: `LoginPrompt` works at run time, with `OnLogin`.
- `db-macros`: SQL macros (`&name`, `!name`) and escapes (`{fn ...}`, `{d ...}`, `{ts ...}`, `{IF engine}...{FI}`) so one query works on every database.
- `RecsMax` and `RecsSkip` on every dataset.
- `db-array-dml`: one prepared statement run for many rows. On SQLite it is all or nothing.
- `db-storedproc`: StoredProc for PostgreSQL, MySQL and ODBC, with in, out and result parameters.
- `db-metainfo`: MetaInfoQuery with FireDAC's kinds, from tables and keys to procedures and sequences.
- `db-events`: EventAlerter for PostgreSQL LISTEN and NOTIFY.
- `db-batchmove`: BatchMove between datasets, CSV text, JSON and tables, with mappings and the modes append, update, append-update, delete and empty-then-append.
- `db-localsql`: SQL over in-memory datasets, joins and grouping included.
- `db-fetch`: FetchOptions: fetch on demand, manual fetch, `RowsetSize`, forward-only datasets, BLOBs only when asked. Sorting, cached updates, Locate and filters read what they need.
- `db-async`: `CmdExecMode` (blocking, non-blocking, cancel dialog, async). Opening, running and connecting can run on a worker thread, with `AfterExecute` and `OnExecuteError`. `abort_job` and a command timeout cancel at the database (not ODBC).
- `db-pool`: connection pools per definition (`Pooled`, `PoolMaximumItems`, expiry), reset on return.
- The classes of each database engine now compile only with that engine's feature (`db-classes` for tools like the IDE that need them all). A SQLite-only program no longer carries the PostgreSQL, MySQL and ODBC classes.
- `db-decimal` and `db-datetime`: exact numbers and typed dates.
  - **Decimals** are exact up to 38 digits (`NUMERIC`, `DECIMAL`, `MONEY`), not floats. A column's scale is kept, and sums and comparisons are exact.
  - **Dates and times** are typed: Date, Time, DateTime, Timestamp with a time zone, and GUID fields. They sort, filter and bind as what they are, not as text.
  - Both features are off by default. With them off, columns read as text and floats as before, and the binary does not grow (the size-check program: 332,808 bytes without, 329,232 with).
  - The data package's interface version is now 5.
  - PostgreSQL and DuckDB timestamps are read at `+00:00` (UTC).

#### Tool panes you can drag
- Drag a pane's tab (Output, Messages, Locals, Watches, Test Explorer, ...) to the left column, the right column, or anywhere in the bottom strip, as in Eclipse. A frame and an insertion bar show where it will land; Escape or a drop elsewhere cancels. A plain click still selects the tab.
- The arrangement is saved separately for editing and debugging, and survives restarts.

#### AI assistant
- While the assistant works, other panes no longer come forward and keyboard focus stays in its input box. A pane with news gets a dot on its tab. Your own clicks, keys and menu commands still work.
- The RCL reference it carries is smaller:
  - a class lookup lists method names, with getters and setters paired; full signatures come only when asked (`methods`);
  - lookups from more than three of your messages back shrink to a one-line note in later requests;
  - the guide has a cheat sheet of the calls nearly every form uses.

#### WSL toolchains
- Tools > WSL Toolchains has a Retry button that looks again, so a toolchain you just installed shows up without restarting the IDE. Refresh now also forgets the list of distributions.

### Fixes
- **The IDE window grew without limit under GTK** (from 3807 to 24601 pixels wide). It now keeps its size, can be maximized and made smaller. GTK drop-down lists no longer get text-box calls (32 assertion warnings).
- **Installer scripts and credits on Linux.** The Inno Setup and WiX scripts took a Windows program path apart with Linux rules; the Project > Deployment credits were empty for a project saved on another machine.
- **StringGrid's reference listed no methods** for the assistant.
- **GDB showed Rust values raw.** `Vec`, `String`, `HashMap` and the rest now look as rustc's printers write them. GDB now gets the printers' folder on its source path, as `rust-gdb` does. This applies to Debug in WSL too.
- **GDB's Disassembly started after the program counter and had no arrow.** It also showed source lines from the wrong file (GDB names files by relative path).
- **Break on Panic didn't stop under lldb-dap 19.** LLDB before version 22 only finds the panic function by its mangled name, which is now read from the program.

### Tested
- **Adapters:**
  - CodeLLDB 1.12.3, downloaded by Debug > Download Debug Adapter (item 9);
  - lldb-dap 19 on dn1 and lldb-dap 22 on sn2;
  - GDB 16.3 on dn1 and GDB 18.1 on sn2.
- **Nim and Zig:** Nim 2.2.12 and Zig 0.17.0, under the same adapters (item 8).
- **Screenshots:** the Windows session's shots of inline values, Disassembly and Memory are now in the help. New ones from dn1 show an instruction breakpoint, the Write Memory dialog and inline values in a format string (item 10).

#### Tests and sizes (final run on dn1)

| Suite | Result |
|---|---|
| RCL lib | 269 pass |
| RCL suite | 745 pass (the two typing-speed tests also pass alone) |
| RCL with `db-decimal,db-datetime`: lib / `db` suite | 64 / 105 pass |
| RCL on a real display (GTK) | 1 pass |
| IDE lib | 386 pass, 12 ignored |
| IDE suite | 335 pass, 20 ignored; 2 failed only in the 24-minute full run and pass alone (`ide_options::options_open_without_waiting…`, `packages::the_ide_installs_a_package…`), put down to timing under load |
| Debugger tests | 11 of 11 under GDB, lldb-dap 19 and CodeLLDB |

Release sizes of the `examples/size-baseline` programs:

| Features | Size |
|---|---|
| `db` | 4.42 MB |
| `db` + SQLite | 6.80 MB |
| `db` + SQLite + PostgreSQL | 7.76 MB |
| `db` + ODBC | 4.91 MB |
| `db` + `db-classes` | 5.02 MB |

PostgreSQL, MySQL and ODBC paths compile but were not run: no servers were available.

### To know
- Behavior changes in RCL's data layer:
  - `UpdatesPending` is true only when something really changed;
  - a failed `ApplyUpdates` writes nothing (before, rows already written stayed written);
  - the error events have a new `kind` field;
  - `Connection::engine_params()` returns a `Result`;
  - the data package's interface version is 5, so the IDE and its data package must be built together.
- Delphi's `FireDAC` parts that need a server (stored procedures, notifications, paging and cancel on PostgreSQL and MySQL, pools) compile but were not run: no PostgreSQL or MySQL server was available.
- Not every adapter has every feature; where one is missing, the IDE says so instead of failing. From the adapters' own `initialize` replies:
  - GDB 16 and 18 have instruction breakpoints and memory writes, but no data breakpoints and no Set Next Statement;
  - lldb-dap 22 has everything except Set Next Statement; lldb-dap 19 also lacks memory writes and instruction breakpoints;
  - only CodeLLDB moves the next statement (by command or by dragging the arrow).
  - The table in Debugging > What each adapter can do lists this.
- lldb-dap's Disassembly can begin with a few garbled rows above the arrow. lldb-dap reads the bytes before the program counter from an arbitrary point, so the first instructions can be decoded wrong.

## 2026-10-22, daytime: your feedback list

Everything on the list is done. The full test runs pass on Windows and on Linux (WSL Arch), and so does the slow template-build test.

### What was added

#### Python with uv and Pixi
- Two new project templates in File > New Items and the AI agent's `new_project` tool:
  - a uv application: `pyproject.toml`, `src/` layout, tests, and basedpyright and pytest as dev dependencies;
  - a Pixi application: `pixi.toml` with `start` and `test` tasks.
- A folder with `pyproject.toml`, `uv.lock`, `pixi.toml` or `pixi.lock` opens as a Python project, and its environment is created automatically.
- Ctrl+F9 runs `uv sync` or `pixi install`, then checks every `.py` file. Errors are clickable file:line messages.
- F9 runs the Pixi `start` task, the `[project.scripts]` entry or `main.py`. A Python traceback becomes clickable rows pointing at your own code.
- The language server runs from the project's own `.venv` or Pixi environment, so imports from installed packages resolve:
  - hover, completion, diagnostics and go to definition all work, including into installed packages;
  - it restarts when the lock file changes;
  - if no server is found, a dialog offers to add one to the project.
- pytest tests appear in the Test Explorer.
- Tools > Options > Python has uv and pixi path boxes.
- Two new commands under Project: Sync Python Environment and Add Python Language Server to Project.

#### HTML, CSS, JavaScript/TypeScript and JSON
- Languages and files:
  - HTML: `.html`, `.htm`, `.xhtml`
  - CSS: `.css`, `.scss`, `.less`
  - JavaScript/TypeScript: `.js`, `.mjs`, `.cjs`, `.jsx`, `.ts`, `.mts`, `.cts`, `.tsx`
  - JSON: `.json`, `.jsonc`
- Each one has highlighting, comment toggling and a language server.
- Diagnostics, hover, go to definition and completion were checked against the real servers.
- TypeScript 7 has no `tsserver`, so typescript-language-server can't start with it. Rust Studio uses TypeScript 7's own built-in language server and falls back to typescript-language-server for older TypeScript.
- Tools > Install Web Language Servers installs the servers with npm in one click. The first time a web file opens with no server, the IDE offers this once.
- Templates: a Web Application (HTML + CSS + JavaScript, with type checking on) and a Node.js console program.
- F9:
  - on an HTML file, serves its folder from a small built-in local web server and opens the page in your browser;
  - on a Node project, runs `npm start`;
  - on a loose `.js` file, runs it with `node`.
- Run > Stop Web Servers stops the server, and so does closing the IDE.
- The Languages page in Options now scrolls.

#### Docs
- Code blocks in the help are highlighted with the editor's own grammars and its Light+/Dark+ colors, in both the HTML help and the CHM.
- Form files and the code examples on the 205 component reference pages are highlighted too.

#### RCL_PATH
- Generated projects no longer point at the folder Rust Studio was built from. Their `rcl` path comes from the RCL_PATH environment variable.
- Inside the IDE you don't need to set anything. It sets RCL_PATH itself, and projects are synced to it when you open, save or build them.
- Cargo can't read environment variables in `Cargo.toml`. A project last saved on another machine needs `rust-studio --sync-rcl <folder>` once before a plain `cargo build`.
- Nim and Zig projects build their RCL runtime from RCL_PATH too.
- Tools > Options > Environment shows the RCL in use, with a button that saves RCL_PATH for your Windows user.

#### Smaller programs: one feature per editor language
- Syntax grammars are now opt-in per language:
  - `code-editor-core` is the editor with no grammars;
  - `code-editor-rust`, `code-editor-python` and so on add one language each;
  - `code-editor` still means all languages, so existing projects build unchanged.
- Projects made by the IDE get only the languages their code editors use. When an older project is next saved or built, it is trimmed the same way.
- A language whose grammar isn't compiled in shows as plain text.
- The release component gallery went from 50.4 MiB to 12.4 MiB. About 40 MiB of the old size was grammars for 35 languages; the gallery only needs Rust.
- The IDE itself still carries all languages (decision 2 of the overnight list).

### Fixes

#### Component gallery
- **Rough edges at 2x:** RCL filled ellipses and polygons one logical row at a time, which gives 2-pixel stair steps at 200%, and drew paths and slanted lines with plain GDI. RCL now has its own small anti-aliasing rasterizer that draws at the real screen resolution. It covers ellipses, pies, polygons, paths and slanted lines, so the pie chart, shapes, switch and activity indicator are smooth. Text and straight edges are unchanged; the exe grew by about 19 KB.
- **ViewBox overlap:** the control scaled its children's boxes but not the text of controls using their parent's font. Fixed in the control, and the demo layout is tidied.
- **"Colour" → "Color"** in all visible text in the gallery, RCL and the IDE. Style files with the old `colours` key still load.

#### Breakpoints
- Clicks landed 2–3 lines below the line clicked at 200%, because mouse clicks were measured with the default font instead of the editor's. Fixed; ordinary clicks in the text place the caret correctly too.
- With sticky scroll on, clicks in the pinned header rows scrolled instead of setting a breakpoint. Fixed.
- The breakpoint column is wider, and a faint dot shows under the mouse.
- A click on a blank, comment, doc-comment or attribute line puts the breakpoint on the next line with code within 5 lines, with a status-bar message. If there is none, nothing is set.

#### AI agent
- **Mode box** at the top of the panel, also in Tools > Options and the AI menu:
  - **Ask:** review each edit;
  - **Auto-accept edits:** edits apply at once and Ctrl+Z undoes them; destructive tools still ask;
  - **YOLO:** nothing asks, shown with a red badge. Paths still stay inside the project.
- **Fewer prompts in Ask mode:** "Accept All for Session" on reviews, and "Allow for This Session" on tool questions.
- **Reliability:** the agent built an expense tracker app with Gemini 5 times. That found 15 failure causes, all fixed. The main ones:
  - the model knew nothing about RCL and spent dozens of rounds searching its source; a new `rcl_reference` tool answers instead;
  - Gemini's parallel tool calls were merged into one, which broke every later request;
  - a failed build reported no error text;
  - there were no retries on rate limits, server errors or broken streams;
  - `edit_file` failed on small spacing differences.
- **Panel:** collapsible tool cards with status icons and diffs, a progress line, a Stop button, friendlier errors with Try again (Ctrl+R), and an empty state with suggestions.

#### About screen
- Now only the logo, name, version, author, license and OK. The RCL text, description box and Copy Info are gone.

### Tests

| | Library unit | Library integration | IDE unit | IDE integration |
|---|---|---|---|---|
| Windows | 189 | 476 | 330 | 196 |
| Linux | 185 | 468 | 329 | 196 |

All pass. Ignored end-to-end tests with real tools also pass: uv and Pixi projects, the web language servers, and the template builds.

### To know
- To test the web support, vscode-langservers-extracted, typescript 7.0.2 and typescript-language-server were installed globally with npm.
- One code-editor timing test (typing into a 5,000-line file) crashed twice early in the integration run, then passed in more than 40 repeat runs. The cause wasn't found, so a rare editor bug may still be there.
- Two release settings would shrink binaries further but change behavior, so they weren't applied:
  - `opt-level="s"`, about 2–3 MB;
  - `panic=abort`, about 0.5–1 MB, but RCL relies on catching panics.

### Not done yet
- The AI chat shows Markdown as raw text (`**F9**`).
- A new project made inside an existing Cargo workspace doesn't build, because the template's `Cargo.toml` has no `[workspace]` table.
- No Python debugger, and Manage Dependencies doesn't handle Python.
- No JSON schemas, no live reload in the browser, and no TypeScript build step or template.
- `dist\RustStudio` is the overnight build; its README is out of date.

### Housekeeping
- Deleted build folders: `target-lane2`, `target-lane3` and `target-agentapps` (about 32 GB).

## 2026-10-22, overnight

Everything planned for the night is done. The final full test runs pass on Windows and on Linux (WSL Arch).

A ready-to-run copy is in `dist\RustStudio`: the IDE, the data package, the HTML help in `help\`, `RustStudio.chm` and the README. It starts in about half a second. It finds templates and samples through the repo, so for now it only runs on this machine.

### What was added

#### Nim and Zig
- Nim and Zig programs with a form can be designed, built, run, debugged and tested like Rust ones, with RCL linked in statically.
- Language servers are used when installed; otherwise the files get syntax highlighting.

#### Polyglot samples
- A showcase program written in Rust, Zig and Nim.
- Seven extension samples for Python, Node and Lua.
- Templates for each.

#### Debugger
- Breakpoints, Locals, Watches, Call Stack and hover values.
- Variable values shown beside the code, and editing values in place.
- Set Next Statement.
- Threads, Modules, Disassembly and Memory views.
- Exception settings.
- Breakpoints on a value change or on a function name.
- Readable Rust values on Windows.
- An opt-in CodeLLDB download, checked against its published checksum.

#### Styles and dark mode
- View > Theme offers Light, Dark or Follow System.
- Programs can use the bundled Windows 11 and Adwaita styles.
- One form or control can keep its own style, so a light form being designed stays light inside the dark IDE.
- Your programs only grow if they turn a style on.

#### IDE
- Start page, F1 help, Search Everywhere (Ctrl+Q), Outline, breadcrumbs, Find References and Peek, and a Problems tree.
- Test Explorer, Source Control, a built-in terminal, run configurations and tasks.
- Clippy fixes.
- Dependency dialogs for crates.io, Nimble and Zig.
- Profiler with a flame graph, and code coverage.
- Building, running and debugging inside a WSL distribution.
- Tool panes can be docked left, right or bottom, with separate layouts for editing and debugging.

#### AI assistant
- Streaming answers, and suggestions as you type, including in the middle of a line.
- `@` mentions of project files, and saved chats.
- Outside AI tools can connect over MCP.
- Every AI file edit goes through the review tab.
- Gemini was tested live. Anthropic was tested only against a mock, because that account has no credit.

#### RCL library
Added after a review of what .NET offers:
- validation and data binding
- undo and commands
- background tasks with progress
- toast notifications
- app settings
- a log view
- printing
- translations
- accessibility
- per-monitor DPI

#### Help
- New guides for tonight's features.
- 19 new screenshots with the title bars removed, including the alignment guides showing while a control is dragged.
- `hhc` wasn't installed, so the CHM is compiled with Free Pascal's `chmcmd` in WSL Arch. The help generator does this automatically.
- The link check found 0 broken links or images.

### Review pass

#### Security fixes
- Opening a Nim or Zig project could run a command through a crafted git URL in its dependency file.
- AI file edits could skip the confirmation prompt.
- AI file tools could follow links out of the project.
- A CodeLLDB package without a published checksum was still installed.
- Names in `run.toml` could run shell code inside WSL.

#### API key behavior change
A key typed into Options used to be saved to `assistant.txt`. It is now kept only for the session, so keys belong in environment variables (as you already do).

#### Crashes fixed
- The terminal, after a resize.
- The C interface, on non-ASCII form text.
- The C interface, when an app was freed from inside a callback.
- Validation patterns that overflowed the stack on long text.
- Deeply nested form files.
- Malformed translation files.

#### Speed and freezes
- Several slowdowns that grew with the square of the input are gone: in the terminal, log view, text diff, AI streaming and tab strip.
- Git, debugger startup, WSL and network calls no longer run on the UI thread.
- Programs started by the IDE now end when it closes.
- Measured: the IDE starts in under a second, uses under 1% CPU when idle, and about 46 MB of memory.

#### Size of the size-check programs

Release builds, sizes in bytes:

| | Start of the night | Now |
|---|---|---|
| Small program | 1,363,456 | 1,262,080 |
| Full program | 4,100,608 | 3,886,592 |

That is about 101 KB smaller for the small program and 209 KB smaller for the full one.

Two features stay off unless a program asks for them, because they cost a lot when on:
- accessibility, about 836 KB
- translations, about 142 KB

#### Tests

| | Library unit | Library integration | IDE unit | IDE integration |
|---|---|---|---|---|
| Windows | 188 | 474 | 305 | 192 |
| Linux | 184 | 466 | 304 | 192 |

All pass. The IDE builds with no warnings.

### Decisions for you
1. **The "Native Forge" name.** Hold it until Nim and Zig pass on Windows. They pass on Linux, 7 of 7 end-to-end checks. Once Nim and Zig are installed on Windows, run `nz_parity.sh`.
2. **IDE size.** The release IDE is 78 MB. About 48 MB of that is syntax tables for the 38 built-in editor languages. They could become a package loaded on demand, as the database engines already are. Your own programs don't carry them either way.
3. **Zig in WSL.** Zig there is now 0.17.0, but its language server, zls, is 0.15.1. The IDE reports the mismatch. The Zig test skips its completion check until a matching zls is installed.

### Not done yet
- **Debugger:**
  - dragging the yellow arrow
  - breakpoints inside the disassembly
  - writing to memory
  - lldb-dap and gdb are untested because they aren't installed here
- **Dark mode:**
  - Switching from the native look to dark while a program runs leaves controls that already exist in the old look.
  - On Linux, one control can't have its own dark setting.
- **Accessibility:** custom-drawn controls on Linux aren't fully exposed to screen readers yet.
- **Help:** no screenshots yet of popup menus or modal dialogs in dark mode.

### Housekeeping
- **Deleted build folders on Windows:** `target-lane2`, `target-lane3` (54 GB) and `target-dpibloat`.
- **Deleted in WSL:** tonight's build folders and source copies. `rcl-target` and older folders from before tonight are kept.
- **WSL crash:** WSL crashed once while linking the IDE tests with 12 parallel jobs (its VM has about 23 GB of memory). It was restarted with `wsl --shutdown`, and builds there now use 6 jobs.
