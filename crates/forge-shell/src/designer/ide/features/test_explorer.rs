//! The Test Explorer: the project's tests in a tree (crate › target ›
//! module › test) with their status, run all / failed / selected / one,
//! debug one (through the debugger feature), each result's message and
//! output with a jump to where it failed, run marks in the editor's
//! gutter and "Run Test | Debug" code lens above each test, re-run on
//! save, and the failures counted on the page's tab.
//!
//! The language's [`TestSupport`](crate::lang::testing::TestSupport)
//! finds the tests (its source scan at once, the runner's list on
//! Refresh), runs them and reads their output ([`crate::testing`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;
use crate::lang::testing::{DEBUG_LAUNCH_COMMAND, DebugLaunch, TestSupport};
use crate::testing::runner::{self, RunReport, TestRun};
use crate::testing::{TestEvent, TestItem, TestKind, TestStatus, TestTree, TreeNode as TNode};
use ccl::extra::{CodeLanguage, TextPos};
use ccl::graphics::Image;
use ccl::stdctrls::{CheckBox, Label};

/// The page id.
pub const PAGE: &str = "tests";
/// The decorations layer.
pub const LAYER: &str = "tests";
/// Code lens tags: the test (`k + 1`) shifted, and what the part does.
const LENS_SHIFT: u32 = 3;
const LENS_MASK: u64 = 7;
const LENS_RUN: u64 = 1;
const LENS_DEBUG: u64 = 2;
const LENS_REVEAL: u64 = 3;
const LENS_MENU: u64 = 4;

const RUN_ALL: &str = "Test.RunAll";
const RUN_FAILED: &str = "Test.RunFailed";
const RUN_SELECTED: &str = "Test.RunSelected";
const RUN_AT_CURSOR: &str = "Test.RunAtCursor";
const DEBUG_AT_CURSOR: &str = "Test.DebugAtCursor";
const RUN_FILE: &str = "Test.RunFile";
const DEBUG_SELECTED: &str = "Test.DebugSelected";
const STOP: &str = "Test.Stop";
const REFRESH: &str = "Test.Refresh";
const RERUN_ON_SAVE: &str = "Test.RerunOnSave";
const CODE_LENS: &str = "Test.CodeLens";
const SHOW: &str = "Test.ShowExplorer";
const SHOW_VIEW: &str = "Test.ShowExplorerView";
const GO_TO_FAILURE: &str = "Test.GoToFailure";

/// Feature settings.
const SET_RERUN: &str = "tests.rerun_on_save";
const SET_LENS: &str = "tests.code_lens";

const GREY: Color = Color::Rgb(0x8a, 0x8a, 0x8a);
const GREEN: Color = Color::Rgb(0x2e, 0x9e, 0x44);
const RED: Color = Color::Rgb(0xd0, 0x3a, 0x2f);
const AMBER: Color = Color::Rgb(0xc8, 0x8a, 0x10);
const BLUE: Color = Color::Rgb(0x2b, 0x6c, 0xc4);

pub fn status_color(s: TestStatus) -> Color {
    match s {
        TestStatus::NotRun => ccl::styles::adapt(GREY),
        TestStatus::Queued | TestStatus::Running => ccl::styles::adapt(BLUE),
        TestStatus::Passed => ccl::styles::adapt(GREEN),
        TestStatus::Ignored => ccl::styles::adapt(AMBER),
        TestStatus::Failed => ccl::styles::adapt(RED),
    }
}

/// The status glyphs of the tree (16×16), in [`TestStatus`] order.
pub fn status_images() -> Vec<Image> {
    const P: &[(char, u32)] = &[
        ('g', 0xFF9A_9A9A),
        ('b', 0xFF2B_6CC4),
        ('G', 0xFF2E_9E44),
        ('r', 0xFFD0_3A2F),
        ('y', 0xFFC8_8A10),
        ('w', 0xFFFF_FFFF),
    ];
    let ring = |c: char| -> Vec<String> {
        [
            "................",
            "................",
            ".....xxxxxx.....",
            "....x......x....",
            "...x........x...",
            "...x........x...",
            "...x........x...",
            "...x........x...",
            "...x........x...",
            "...x........x...",
            "....x......x....",
            ".....xxxxxx.....",
            "................",
            "................",
            "................",
            "................",
        ]
        .iter()
        .map(|r| r.replace('x', &c.to_string()))
        .collect()
    };
    let disc = |c: char, mark: &[&str]| -> Vec<String> {
        let base = [
            "................",
            "................",
            ".....xxxxxx.....",
            "....xxxxxxxx....",
            "...xxxxxxxxxx...",
            "...xxxxxxxxxx...",
            "...xxxxxxxxxx...",
            "...xxxxxxxxxx...",
            "...xxxxxxxxxx...",
            "...xxxxxxxxxx...",
            "....xxxxxxxx....",
            ".....xxxxxx.....",
            "................",
            "................",
            "................",
            "................",
        ];
        base.iter()
            .enumerate()
            .map(|(y, r)| {
                let row: Vec<char> = r.chars().collect();
                let m: Vec<char> = mark.get(y).map(|s| s.chars().collect()).unwrap_or_default();
                row.iter()
                    .enumerate()
                    .map(|(x, ch)| {
                        if m.get(x) == Some(&'w') {
                            'w'
                        } else if *ch == 'x' {
                            c
                        } else {
                            '.'
                        }
                    })
                    .collect()
            })
            .collect()
    };
    let check: &[&str] = &[
        "",
        "",
        "",
        "",
        "",
        "..........w.....",
        ".........w......",
        "...w....w.......",
        "....w..w........",
        ".....ww.........",
        "",
        "",
    ];
    let cross: &[&str] = &[
        "",
        "",
        "",
        "",
        "....w....w......",
        ".....w..w.......",
        "......ww........",
        "......ww........",
        ".....w..w.......",
        "....w....w......",
        "",
        "",
    ];
    let dash: &[&str] = &[
        "",
        "",
        "",
        "",
        "",
        "",
        "....wwwwww......",
        "....wwwwww......",
        "",
        "",
        "",
        "",
    ];
    let rows: Vec<Vec<String>> = vec![
        ring('g'),
        ring('b'),
        disc('b', &[]),
        disc('G', check),
        disc('y', dash),
        disc('r', cross),
    ];
    rows.iter()
        .map(|r| {
            let refs: Vec<&str> = r.iter().map(String::as_str).collect();
            Image::from_art(&refs, P)
        })
        .collect()
}

pub fn status_image(s: TestStatus) -> i32 {
    match s {
        TestStatus::NotRun => 0,
        TestStatus::Queued => 1,
        TestStatus::Running => 2,
        TestStatus::Passed => 3,
        TestStatus::Ignored => 4,
        TestStatus::Failed => 5,
    }
}

/// What a tree node stands for.
#[derive(Clone, Debug, PartialEq)]
enum NodeInfo {
    Test(usize),
    Group { path: String, tests: Vec<usize> },
}

/// The controls of the page.
#[derive(Clone, Copy)]
struct Ui {
    tree: Handle<TreeView>,
    /// 'No tests found' with Run discovery, in the tree's place while it is empty.
    empty: Handle<ccl::emptystate::EmptyState>,
    details: Handle<CodeEdit>,
    filter: Handle<ccl::searchbox::SearchBox>,
    show: Handle<ComboBox>,
    summary: Handle<Label>,
    rerun: Handle<CheckBox>,
    lens_popup: ComponentId,
}

/// The test explorer feature.
#[derive(Default)]
pub struct TestsFeature {
    ui: Option<Ui>,
    /// The page's icon bar (Stop follows the run).
    bar: Option<crate::designer::ide::iconbar::IconBar>,
    root: Option<PathBuf>,
    lang: Option<&'static str>,
    pub tree: TestTree,
    nodes: Vec<NodeInfo>,
    /// Groups the user collapsed (by path).
    collapsed: std::collections::HashSet<String>,
    run: Option<TestRun>,
    /// The ids of the tests the running (or last) run started with
    /// (`None`: all).
    last_run: Option<Option<Vec<String>>>,
    /// The raw output of the latest run.
    pub log: String,
    run_started: Option<Instant>,
    /// When Stop was asked of the running run (FEATB-02: it is abandoned if it does not end).
    stop_asked: Option<Instant>,
    /// What the latest run ended with: `(elapsed, any test reported)`.
    last_summary: String,
    /// Each run reports under its own generation.
    generation: u64,
    find_generation: u64,
    find_run: Option<TestRun>,
    discovering: bool,
    /// The lens or gutter mark clicked last (an item index).
    lens_target: Option<usize>,
    /// A save asked for a re-run (at this time).
    rerun_due: Option<Instant>,
    /// The test selected in the tree.
    selected: Option<usize>,
    /// The ids of the tests a debug build is for.
    debugging: bool,
    /// Runs that ended (their reports all handled).
    pub runs_done: usize,
    /// FEATB-07: the first command that could not start, and the first non-zero exit.
    start_error: Option<String>,
    last_exit: Option<i32>,
    /// FEATB-16: the run and the test listing are on the Background Tasks list while they go.
    task: Option<super::bgtasks::TaskGuard>,
    find_task: Option<super::bgtasks::TaskGuard>,
    /// FEATB-09: test events changed the model; the tree is repainted in `idle`.
    dirty: bool,
    needs_rebuild: bool,
    last_paint: Option<Instant>,
    /// How often the tree images were repainted (tests read it).
    pub paints: usize,
}

/// Per-test output kept in memory (FEATB-09).
const OUTPUT_CAP: usize = 256 * 1024;

/// Appends `text` to `out` unless it is already past `cap`; the first time
/// it is, the `note` line ends it.
fn push_capped(out: &mut String, text: &str, cap: usize, note: &str) {
    if out.len() > cap {
        return;
    }
    out.push_str(text);
    if out.len() > cap {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(note);
        out.push('\n');
    }
}

/// FEATB-07: what a finished run says.
fn done_message(
    stopped: bool,
    start_error: Option<&str>,
    last_exit: Option<i32>,
    c: crate::testing::Counts,
    not_run: usize,
) -> String {
    let nothing = c.passed + c.failed + c.ignored == 0;
    if stopped {
        format!("Test run stopped: {}.", c.text())
    } else if let Some(e) = start_error {
        e.to_string()
    } else if not_run > 0
        && nothing
        && let Some(code) = last_exit
    {
        format!(
            "No test reported a result: the build failed or the test program ended early (exit code {code}). The details pane shows the output."
        )
    } else if not_run > 0
        && let Some(code) = last_exit
    {
        format!(
            "Tests: {}. The test program ended early (exit code {code}); {not_run} test(s) did not finish.",
            c.text()
        )
    } else if not_run > 0 && nothing {
        "No test ran: the selection matched no test (Refresh lists them again).".to_string()
    } else if c.failed > 0 {
        format!(
            "Tests: {}. Double-click a failed test to go to where it failed.",
            c.text()
        )
    } else {
        format!("Tests: {}.", c.text())
    }
}

impl TestsFeature {
    /// Tests are running (their last report may still be on its way:
    /// [`Self::runs_done`] counts the runs fully reported).
    pub fn is_running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.is_running())
    }

    /// Tests are being looked for.
    pub fn is_discovering(&self) -> bool {
        self.discovering
    }

    fn support(&self) -> Option<&'static dyn TestSupport> {
        self.lang
            .and_then(crate::lang::by_id)
            .and_then(|l| l.tests())
    }

    /// The runner program (cargo, zig, nimble) as set in Options or found.
    fn tool(&self, ide: &Ide) -> Result<PathBuf, String> {
        let l = self
            .lang
            .and_then(crate::lang::by_id)
            .ok_or("No project is open.")?;
        // A language whose tests run with a program of their own (C/C++ with CTest, whatever the compiler).
        if let Some(runner) = l.test_runner() {
            return Ok(runner);
        }
        let t = l
            .toolchain()
            .ok_or_else(|| format!("{} has no toolchain to run tests with.", l.name()))?;
        t.locate(&ide.settings.tool_paths(l.id()).toolchain)
            .ok_or_else(|| format!("{} was not found. {}", t.program(), t.install_hint()))
    }

    /// Whether the debugger feature takes launches.
    fn debugger_present(ide: &Ide) -> bool {
        ide.command_list()
            .iter()
            .any(|c| c.cmd == IdeCommand::Ext(ExtCommand(DEBUG_LAUNCH_COMMAND)))
    }

    // ---- the page ---------------------------------------------------------------

    fn build_page(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(sheet) = ide.page(PAGE) else { return };
        let me = ide.component_id();
        let top = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[top];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(30);
            p.bevel_outer = BevelKind::None;
        }
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let debug_ok = Self::debugger_present(ide);
        let tbar = iconbar::icon_bar(
            app,
            me,
            top.id(),
            "Tests",
            vec![
                tool(
                    "run_all",
                    "play",
                    "Run All Tests",
                    "Shift+Alt+T",
                    "run every test of the project",
                )
                .cmd(RUN_ALL),
                tool(
                    "run_failed",
                    "rotate-ccw",
                    "Run Failed Tests",
                    "",
                    "run the tests that failed last time",
                )
                .cmd(RUN_FAILED),
                tool(
                    "run_selected",
                    "list-checks",
                    "Run Selected Tests",
                    "",
                    "run the tests selected in the tree",
                )
                .cmd(RUN_SELECTED),
                tool(
                    "debug",
                    "bug-play",
                    "Debug Selected Test",
                    "",
                    "debug the selected test (needs the debugger)",
                )
                .cmd(DEBUG_SELECTED),
                tool("stop", "square", "Stop", "", "stop the test run").cmd(STOP),
                SEP,
                tool(
                    "refresh",
                    "refresh-cw",
                    "Refresh",
                    "",
                    "find the tests again (builds them to list them exactly)",
                )
                .cmd(REFRESH),
            ],
        );
        tbar.place(app, Rect::bounds(2, 1, tbar.width, 28));
        if !debug_ok {
            tbar.set_enabled(app, "debug", false);
            if let Some(b) = tbar
                .button(app, "debug")
                .and_then(|b| app.get_mut::<ccl::comctrls::ToolButton>(b))
            {
                b.ctl.set_hint("Debug Selected Test: debugging needs the debugger (Debug menu); it is not installed");
            }
        }
        tbar.set_enabled(app, "stop", false);
        self.bar = Some(tbar.clone());
        let mut x = 4 + tbar.width;
        x += 8;
        let filter = crate::designer::filterbox::filter_box(
            app,
            me,
            top.id(),
            "Filter tests (name, module)",
        );
        app[filter].ctl.set_bounds(x, 4, 170, 22);
        app[filter].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    f.rebuild_tree(ide, app)
                });
            });
        });
        x += 176;
        let show = app.create_control::<ComboBox>(Some(me), top.id());
        {
            let c = &mut app[show];
            c.ctl.set_bounds(x, 4, 96, 22);
            c.set_style(ComboBoxStyle::DropDownList);
            for s in ["All", "Failed", "Passed", "Skipped", "Not run"] {
                c.items_mut().add(s);
            }
            c.set_item_index(0);
        }
        app[show].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    f.rebuild_tree(ide, app)
                });
            });
        });
        x += 104;
        let rerun = app.create_control::<CheckBox>(Some(me), top.id());
        app[rerun].ctl.set_caption("Re-run on save");
        app[rerun].ctl.set_bounds(x, 6, 110, 20);
        app[rerun].set_checked(ide.feature_setting(SET_RERUN) == Some("true"));
        app[rerun].ctl.on_click.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(RERUN_ON_SAVE)))
            });
        });
        x += 116;
        let summary = app.create_control::<Label>(Some(me), top.id());
        app[summary].ctl.set_position(x, 8);

        let tree = app.create_control::<TreeView>(Some(me), sheet.id());
        let images = app.create::<ImageList>(Some(me));
        for img in status_images() {
            app[images].add(img);
        }
        {
            let t = &mut app[tree];
            t.ctl.set_align(Align::Left);
            t.ctl.set_width(380);
            t.images = Some(images.id());
            t.set_multi_select(true);
        }
        app[tree].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    f.selection_changed(ide, app)
                });
            });
        });
        app[tree].ctl.on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    f.open_selected(ide, app)
                });
            });
        });
        app[tree].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::RETURN) {
                a.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                        f.open_selected(ide, app)
                    });
                });
            }
        });
        let empty = empty_state::empty_state(
            app,
            me,
            sheet.id(),
            "flask-conical",
            "No tests found",
            Some(("Run discovery", IdeCommand::Ext(ExtCommand(REFRESH)))),
        );
        app[empty].ctl.set_align(Align::Left);
        app[empty].ctl.set_width(380);
        app[empty].ctl.set_visible(false);
        let split = app.create_control::<Splitter>(Some(me), sheet.id());
        app.control_mut(split)
            .unwrap()
            .ctl_mut()
            .set_align(Align::Left);
        let details = app.create_control::<CodeEdit>(Some(me), sheet.id());
        {
            let d = &mut app[details];
            d.ctl.set_align(Align::Client);
            d.set_language(CodeLanguage::None);
            d.set_read_only(true);
            d.set_show_line_numbers(false);
            d.set_show_folding(false);
        }
        // The tree's context menu.
        let popup = app.create::<PopupMenu>(Some(me)).id();
        for (caption, cmd) in [
            ("&Run", Some(RUN_SELECTED)),
            ("&Debug", Some(DEBUG_SELECTED)),
            ("-", None),
            ("&Go to Test", Some("open")),
            ("Go to &Failure", Some(GO_TO_FAILURE)),
            ("Fix with &AI", Some("ai")),
            ("-", None),
            ("Run &All Tests", Some(RUN_ALL)),
            ("Run Fai&led Tests", Some(RUN_FAILED)),
            ("R&efresh", Some(REFRESH)),
        ] {
            let item = app.create_menu_item(Some(me), popup, caption);
            if let Some(cmd) = cmd {
                app[item].on_click.set(move |app, _, _| {
                    if cmd == "open" {
                        features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                            f.open_selected(ide, app)
                        });
                    } else if cmd == "ai" {
                        // The AI assistant fixes the selected failure
                        // (features/assistant.rs).
                        let ask =
                            features::with_feature::<TestsFeature, _>(app, me, |f, ide, _| {
                                f.ai_fix_request(ide)
                            })
                            .flatten();
                        if let Some((shown, ctx)) = ask {
                            app.with_taken_as::<Ide, _>(me, |app, ide| {
                                ide.assistant_ask(app, &shown, &ctx)
                            });
                        }
                    } else {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
                        });
                    }
                });
            }
            if cmd == Some(DEBUG_SELECTED) && !debug_ok {
                app[item].set_enabled(false);
            }
        }
        app[tree].ctl.popup_menu = Some(popup);
        // The code lens's menu.
        let lens_popup = app.create::<PopupMenu>(Some(me)).id();
        for (caption, what) in [
            ("&Run Test", 0u8),
            ("&Debug Test", 1),
            ("Show in Test &Explorer", 2),
        ] {
            let item = app.create_menu_item(Some(me), lens_popup, caption);
            app[item].on_click.set(move |app, _, _| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    f.lens_action(ide, app, what)
                });
            });
            if what == 1 && !debug_ok {
                app[item].set_enabled(false);
            }
        }
        self.ui = Some(Ui {
            tree,
            empty,
            details,
            filter,
            show,
            summary,
            rerun,
            lens_popup,
        });
        if !debug_ok {
            for c in [DEBUG_AT_CURSOR, DEBUG_SELECTED] {
                ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(c)), false);
            }
        }
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(RERUN_ON_SAVE)),
            ide.feature_setting(SET_RERUN) == Some("true"),
        );
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(CODE_LENS)),
            self.lens_on(ide),
        );
        self.show_details(ide, app);
    }

    /// Fix with AI on the selected test: the question and its context
    /// (`None`: no test selected).
    fn ai_fix_request(&self, ide: &Ide) -> Option<(String, String)> {
        let item = self.tree.items.get(self.selected?)?;
        let r = self.tree.result(&item.id);
        let at = item
            .file
            .as_ref()
            .map(|f| format!(" ({}:{})", ide.relative_to_project(f), item.line + 1))
            .unwrap_or_default();
        let mut ctx = format!(
            "<context what=\"test {}\">\nstatus: {}\n",
            item.full_name(),
            self.tree.status(&item.id).label()
        );
        if let Some(r) = r {
            ctx.push_str(&format!(
                "message: {}\noutput:\n{}\n",
                r.message.trim(),
                r.output.lines().take(60).collect::<Vec<_>>().join("\n")
            ));
        }
        ctx.push_str("</context>\n");
        Some((
            format!(
                "The test {}{at} fails: find the cause (in the code or the test), fix it with edit_file, then run_tests to check.",
                item.full_name()
            ),
            ctx,
        ))
    }

    fn lens_on(&self, ide: &Ide) -> bool {
        ide.feature_setting(SET_LENS) != Some("false")
    }

    /// The status the Show combo keeps.
    fn shown_status(&self, app: &App) -> Option<TestStatus> {
        let ui = self.ui?;
        match app[ui.show].item_index() {
            1 => Some(TestStatus::Failed),
            2 => Some(TestStatus::Passed),
            3 => Some(TestStatus::Ignored),
            4 => Some(TestStatus::NotRun),
            _ => None,
        }
    }

    /// Makes the tree again (the tests or the filter changed).
    pub fn rebuild_tree(&mut self, ide: &mut Ide, app: &mut App) {
        self.dirty = false;
        self.needs_rebuild = false;
        let Some(ui) = self.ui else { return };
        // Remember what was collapsed and selected.
        let (prev_sel, collapsed): (Option<String>, Vec<String>) = {
            let t = &app[ui.tree];
            let sel = t
                .selected()
                .and_then(|n| t.items().get(n))
                .and_then(|n| self.nodes.get((n.data as usize).wrapping_sub(1)))
                .map(|i| match i {
                    NodeInfo::Test(k) => self
                        .tree
                        .items
                        .get(*k)
                        .map(|t| t.id.clone())
                        .unwrap_or_default(),
                    NodeInfo::Group { path, .. } => format!("group:{path}"),
                });
            let mut c = Vec::new();
            for (id, _) in t.items().iter_depth_first() {
                if let Some(n) = t.items().get(id)
                    && n.has_children()
                    && !n.expanded
                    && let Some(NodeInfo::Group { path, .. }) =
                        self.nodes.get((n.data as usize).wrapping_sub(1))
                {
                    c.push(path.clone());
                }
            }
            (sel, c)
        };
        if !self.nodes.is_empty() {
            self.collapsed = collapsed.into_iter().collect();
        }
        let filter = app[ui.filter].text().to_string();
        let roots = self.tree.tree(&filter, self.shown_status(app));
        self.nodes.clear();
        let mut select = None;
        {
            let t = &mut app[ui.tree];
            t.begin_update();
            t.items_mut().clear();
        }
        // Adds `node` under `parent` (`None`: at the top) of tree `tv`.
        fn add(
            f: &mut TestsFeature,
            app: &mut App,
            (tv, parent): (Handle<TreeView>, Option<NodeId>),
            node: &TNode,
            path: &str,
            prev: &Option<String>,
            select: &mut Option<NodeId>,
        ) {
            match node {
                TNode::Test(k) => {
                    let item = &f.tree.items[*k];
                    let st = f.tree.status(&item.id);
                    let mut text = item.label.clone();
                    if item.ignored && st == TestStatus::NotRun {
                        text.push_str("  (ignored)");
                    }
                    if let Some(d) = f.tree.result(&item.id).and_then(|r| r.duration) {
                        text.push_str(&format!("  {}", crate::designer::build::elapsed_text(d)));
                    }
                    let id = app[tv].items_mut().add(parent, text);
                    f.nodes.push(NodeInfo::Test(*k));
                    let data = f.nodes.len() as u64;
                    if let Some(n) = app[tv].items_mut().get_mut(id) {
                        n.data = data;
                        n.image_index = status_image(st);
                        n.selected_index = n.image_index;
                    }
                    if prev.as_deref() == Some(item.id.as_str()) {
                        *select = Some(id);
                    }
                }
                TNode::Group { name, children } => {
                    let path = if path.is_empty() {
                        name.clone()
                    } else {
                        format!("{path}/{name}")
                    };
                    let mut tests = Vec::new();
                    TestTree::node_tests(node, &mut tests);
                    let st = f.tree.node_status(node);
                    let failed = tests
                        .iter()
                        .filter(|k| f.tree.status(&f.tree.items[**k].id) == TestStatus::Failed)
                        .count();
                    let text = if failed > 0 {
                        format!("{name}  ({} tests, {failed} failed)", tests.len())
                    } else {
                        format!("{name}  ({} tests)", tests.len())
                    };
                    let id = app[tv].items_mut().add(parent, text);
                    f.nodes.push(NodeInfo::Group {
                        path: path.clone(),
                        tests,
                    });
                    let data = f.nodes.len() as u64;
                    let expanded = !f.collapsed.contains(&path);
                    if let Some(n) = app[tv].items_mut().get_mut(id) {
                        n.data = data;
                        n.image_index = status_image(st);
                        n.selected_index = n.image_index;
                    }
                    if prev.as_deref() == Some(format!("group:{path}").as_str()) {
                        *select = Some(id);
                    }
                    for c in children {
                        add(f, app, (tv, Some(id)), c, &path, prev, select);
                    }
                    if let Some(n) = app[tv].items_mut().get_mut(id) {
                        n.expanded = expanded;
                    }
                }
            }
        }
        for r in &roots {
            add(self, app, (ui.tree, None), r, "", &prev_sel, &mut select);
        }
        {
            let t = &mut app[ui.tree];
            t.end_update();
            if let Some(s) = select {
                t.set_selected(Some(s));
            }
        }
        self.update_summary(ide, app);
    }

    /// Updates the status images (the tests did not change).
    /// FEATB-09: repaints the tree after test events, at most every 150 ms.
    fn repaint_if_due(&mut self, ide: &mut Ide, app: &mut App) {
        if !self.dirty {
            return;
        }
        let due = self
            .last_paint
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(150));
        if !due {
            return;
        }
        self.last_paint = Some(Instant::now());
        if self.needs_rebuild {
            self.rebuild_tree(ide, app);
        } else {
            self.refresh_images(app);
        }
        self.dirty = false;
        self.needs_rebuild = false;
        self.update_summary(ide, app);
    }

    fn refresh_images(&mut self, app: &mut App) {
        self.paints += 1;
        let Some(ui) = self.ui else { return };
        let ids: Vec<NodeId> = app[ui.tree]
            .items()
            .iter_depth_first()
            .map(|(id, _)| id)
            .collect();
        // Each test's status once; the groups index it.
        let status: Vec<TestStatus> = self
            .tree
            .items
            .iter()
            .map(|i| self.tree.status(&i.id))
            .collect();
        for id in ids {
            let Some(data) = app[ui.tree].items().get(id).map(|n| n.data) else {
                continue;
            };
            let st = match self.nodes.get((data as usize).wrapping_sub(1)) {
                Some(NodeInfo::Test(k)) => status.get(*k).copied().unwrap_or(TestStatus::NotRun),
                Some(NodeInfo::Group { tests, .. }) => {
                    let all: Vec<TestStatus> = tests
                        .iter()
                        .filter_map(|k| status.get(*k).copied())
                        .collect();
                    group_status(&all)
                }
                None => continue,
            };
            if let Some(n) = app[ui.tree].items_mut().get_mut(id) {
                n.image_index = status_image(st);
                n.selected_index = n.image_index;
            }
        }
        app[ui.tree].ctl.invalidate();
    }

    fn update_summary(&mut self, ide: &mut Ide, app: &mut App) {
        let c = self.tree.counts();
        let text = if self.run.as_ref().is_some_and(|r| r.is_running()) {
            let done = c.passed + c.failed + c.ignored;
            format!("Running... {done} done ({})", c.text())
        } else if self.discovering {
            "Finding tests...".to_string()
        } else if self.tree.items.is_empty() {
            String::new()
        } else if c.passed + c.failed + c.ignored == 0 {
            format!("{} tests", self.tree.items.len())
        } else {
            format!("{}{}", c.text(), self.last_summary)
        };
        if let Some(ui) = self.ui {
            app[ui.summary].ctl.set_caption(text);
        }
        if let Some(bar) = &self.bar {
            bar.set_enabled(
                app,
                "stop",
                self.run.as_ref().is_some_and(|r| r.is_running()),
            );
        }
        ide.set_page_badge(app, PAGE, (c.failed > 0).then_some(c.failed));
    }

    fn selected_nodes(&self, app: &App) -> Vec<NodeInfo> {
        let Some(ui) = self.ui else { return Vec::new() };
        let t = &app[ui.tree];
        let mut sel = t.selections();
        if sel.is_empty()
            && let Some(s) = t.selected()
        {
            sel.push(s);
        }
        sel.iter()
            .filter_map(|n| t.items().get(*n))
            .filter_map(|n| self.nodes.get((n.data as usize).wrapping_sub(1)).cloned())
            .collect()
    }

    /// The tests selected in the tree (a group: all its tests).
    pub fn selected_tests(&self, app: &App) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for n in self.selected_nodes(app) {
            match n {
                NodeInfo::Test(k) => out.push(k),
                NodeInfo::Group { tests, .. } => out.extend(tests),
            }
        }
        out.sort();
        out.dedup();
        out
    }

    fn selection_changed(&mut self, ide: &mut Ide, app: &mut App) {
        self.selected = match self.selected_nodes(app).first() {
            Some(NodeInfo::Test(k)) => Some(*k),
            _ => None,
        };
        self.show_details(ide, app);
    }

    /// The details pane: the selected test's result, else the run's
    /// summary and output, else how to add a test.
    fn show_details(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some(ui) = self.ui else { return };
        let text = self.details_text(app);
        app[ui.details].set_text(&text);
        // An empty tree: the glyph, what is going on and (when nothing is) Run discovery.
        let none = self.tree.items.is_empty();
        if none {
            let (line, button) = if self.root.is_none() {
                ("Open a project to see its tests", None)
            } else if self.support().is_none() {
                ("No test runner for this language yet", None)
            } else if self.discovering {
                ("Finding tests...", None)
            } else {
                ("No tests found", Some("Run discovery"))
            };
            empty_state::set_empty_state(app, ui.empty, line, button);
        }
        if app[ui.empty].ctl.visible() != none {
            app[ui.empty].ctl.set_visible(none);
            app[ui.tree].ctl.set_visible(!none);
        }
    }

    pub fn details_text(&self, _app: &App) -> String {
        if self.root.is_none() {
            return "Open a project (File > Open Project) to see its tests here.\n\nThe Test menu runs them; the editor marks each test with a Run glyph in the gutter and a \"Run Test | Debug\" line above it.".into();
        }
        let Some(support) = self.support() else {
            let name = self
                .lang
                .and_then(crate::lang::by_id)
                .map_or("This project's language", |l| l.name());
            return format!("{name} has no test runner in Final Forge yet.");
        };
        if self.tree.items.is_empty() {
            if self.discovering {
                return format!("Finding tests ({})...", support.runner_name());
            }
            return support.empty_hint().to_string();
        }
        if let Some(k) = self.selected
            && let Some(item) = self.tree.items.get(k)
        {
            let mut s = String::new();
            let st = self.tree.status(&item.id);
            let mark = match st {
                TestStatus::Passed => "\u{2714}",
                TestStatus::Failed => "\u{2716}",
                TestStatus::Ignored => "\u{2013}",
                _ => "\u{25cb}",
            };
            let name = if item.filter.is_empty() {
                &item.label
            } else {
                &item.filter
            };
            s.push_str(&format!("{mark} {name}  ({})\n", st.label()));
            if let Some(f) = &item.file {
                s.push_str(&format!("Defined in {}:{}\n", f.display(), item.line + 1));
            }
            if item.kind == TestKind::Doc {
                s.push_str("A documentation test.\n");
            }
            if let Some(r) = self.tree.result(&item.id) {
                if !r.message.is_empty() {
                    s.push_str(&format!("\n{}\n", r.message));
                }
                if let Some((p, l)) = &r.location {
                    s.push_str(&format!(
                        "\nFailed at {}:{} (double-click the test to go there)\n",
                        p.display(),
                        l + 1
                    ));
                }
                if !r.output.trim().is_empty() {
                    s.push_str("\nOutput:\n");
                    s.push_str(r.output.trim_end());
                    s.push('\n');
                }
            }
            if st == TestStatus::NotRun {
                s.push_str("\nNot run yet: press Run Selected, or click the Run glyph beside the test in the editor.\n");
            }
            return s;
        }
        if !self.log.is_empty() {
            return format!("{}\n\n{}", self.tree.counts().text(), self.log.trim_end());
        }
        format!(
            "{} tests found ({}). Run All runs them; select a test to see its result here.",
            self.tree.items.len(),
            support.runner_name()
        )
    }

    /// Opens the selected test: where it failed, else where it is.
    fn open_selected(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(k) = self.selected_tests(app).first().copied() else {
            return;
        };
        if self
            .selected_nodes(app)
            .iter()
            .any(|n| matches!(n, NodeInfo::Group { .. }))
        {
            return;
        }
        self.open_test(ide, app, k, true);
    }

    fn open_test(&mut self, ide: &mut Ide, app: &mut App, k: usize, failure_first: bool) {
        let Some(item) = self.tree.items.get(k).cloned() else {
            return;
        };
        let failure = self
            .tree
            .result(&item.id)
            .and_then(|r| r.location.clone())
            .filter(|(p, _)| p.is_file());
        let target = match (failure_first, failure) {
            (true, Some((p, l))) => Some((p, l)),
            _ => item.file.clone().map(|f| (f, item.line)),
        };
        match target {
            Some((p, l)) => {
                ide.open_file(app, &p, Some(TextPos { line: l, col: 0 }));
            }
            None => ide.set_status(
                app,
                format!(
                    "Where {} is defined is not known yet (Refresh finds it).",
                    item.label
                ),
            ),
        }
    }

    // ---- finding tests ---------------------------------------------------------

    fn project_changed(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(r) = self.run.take() {
            r.stop();
        }
        self.task = None;
        ide.clear_decoration_layer(app, LAYER);
        self.generation += 1;
        self.root = ide.project_root.clone();
        self.lang = self
            .root
            .as_deref()
            .and_then(crate::lang::of_project)
            .map(|l| l.id());
        self.tree = TestTree::default();
        self.log.clear();
        self.last_summary.clear();
        self.selected = None;
        self.rebuild_tree(ide, app);
        self.discover(ide, app, false);
    }

    /// Shows the tests of the active root when those of another one are shown; a run that goes on (or a
    /// test being built for the debugger) keeps its tests.  Whether they changed.
    fn follow_root(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let changes = ide.project_root != self.root && !self.is_running() && !self.debugging;
        if changes {
            self.project_changed(ide, app);
        }
        changes
    }

    /// Finds the tests: the scan at once; with `list`, then the runner's
    /// exact list (it builds them).
    pub fn discover(&mut self, ide: &mut Ide, app: &mut App, list: bool) {
        self.stop_discovery();
        let (Some(root), Some(support)) = (self.root.clone(), self.support()) else {
            // A scan still running for the former project is dropped as stale: nothing else
            // would ever clear the flag.
            self.update_summary(ide, app);
            self.show_details(ide, app);
            return;
        };
        // Listing builds the project and runs its test binaries: only a trusted folder is listed
        // that way; an untrusted one is read from its sources (TRUST-05).
        let list = if list && !ide.path_trusted(&root) {
            ide.set_status(
                app,
                "Restricted Mode: tests are listed from the source only.",
            );
            false
        } else {
            list
        };
        let tool = if list { self.tool(ide).ok() } else { None };
        let operation = TestRun::default();
        if tool.is_some() {
            let stop = operation.clone();
            let label = format!("Finding tests ({})", root.display());
            self.find_task = Some(super::bgtasks::register(&label, move || stop.stop()));
        }
        self.find_run = Some(operation.clone());
        let generation = self.find_generation;
        self.discovering = true;
        self.update_summary(ide, app);
        self.show_details(ide, app);
        let sender = app.sender();
        let me = ide.component_id();
        std::thread::spawn(move || {
            let scanned = support.scan(&root);
            let s2 = scanned.clone();
            let only_scan = tool.is_none();
            let send = sender.clone();
            send.queue(move |app| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    f.discovered(ide, app, generation, s2, None, only_scan)
                });
            });
            let Some(tool) = tool else { return };
            let Some(cmd) = (!operation.is_stopped())
                .then(|| support.list_command(&root, &tool))
                .flatten()
            else {
                sender.queue(move |app| {
                    features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                        f.discovered(ide, app, generation, scanned, None, true)
                    });
                });
                return;
            };
            let (out, code) = runner::output_with_cancel(&cmd, &operation);
            let listed = if code == Some(0) || out.contains(": test") {
                Some(support.parse_list(&root, &out, &scanned))
            } else {
                None
            };
            let error = (code != Some(0)).then(|| format!("{} failed:\n{}", cmd.display(), out));
            let items = listed.unwrap_or(scanned);
            sender.queue(move |app| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    if operation.is_stopped() {
                        f.finish_discovery(ide, app, generation);
                    } else {
                        f.discovered(ide, app, generation, items, error, true);
                    }
                });
            });
        });
    }

    fn stop_discovery(&mut self) {
        if let Some(run) = self.find_run.take() {
            run.stop();
        }
        self.find_generation += 1;
        self.find_task = None;
        self.discovering = false;
    }

    fn finish_discovery(&mut self, ide: &mut Ide, app: &mut App, generation: u64) {
        if generation == self.find_generation {
            self.find_task = None;
            self.find_run = None;
            self.discovering = false;
            self.update_summary(ide, app);
            self.show_details(ide, app);
        }
    }

    /// The ids of the selected test and the lens target (FEATB-21): indexes
    /// shift when the item list is replaced.
    fn ids_of_indexes(&self) -> (Option<String>, Option<String>) {
        let id = |k: Option<usize>| k.and_then(|k| self.tree.items.get(k)).map(|i| i.id.clone());
        (id(self.selected), id(self.lens_target))
    }

    /// Maps the ids from [`Self::ids_of_indexes`] back to indexes of the new list.
    fn reindex(&mut self, (selected, lens): (Option<String>, Option<String>)) {
        self.selected = selected.and_then(|id| self.tree.index_of(&id));
        self.lens_target = lens.and_then(|id| self.tree.index_of(&id));
    }

    fn discovered(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        generation: u64,
        items: Vec<TestItem>,
        error: Option<String>,
        last: bool,
    ) {
        if generation != self.find_generation {
            return;
        }
        if last {
            self.discovering = false;
            self.find_task = None;
            self.find_run = None;
        }
        let ids = self.ids_of_indexes();
        self.tree.set_items(items);
        self.reindex(ids);
        if let Some(e) = error {
            self.log = format!(
                "Listing the tests did not work; the tests found in the sources are shown.\n\n{e}"
            );
        }
        self.rebuild_tree(ide, app);
        self.update_decorations(ide, app);
        self.show_details(ide, app);
    }

    /// The tests of a file saved: scanned again (their lines moved).
    fn file_saved(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        let (Some(root), Some(support), Some(lang)) =
            (self.root.clone(), self.support(), self.lang)
        else {
            return;
        };
        if !crate::lang::for_path(path).is_some_and(|l| l.id() == lang)
            || !path
                .ancestors()
                .any(|a| crate::designer::workspace::same_path(a, &root))
        {
            return;
        }
        let text = match ide.editor_of(path) {
            Some(e) => app[e].text(),
            None => std::fs::read_to_string(path).unwrap_or_default(),
        };
        let fresh = support.scan_file(&root, path, &text);
        let mut items: Vec<TestItem> = self
            .tree
            .items
            .iter()
            .filter(|i| {
                !i.file
                    .as_deref()
                    .is_some_and(|f| crate::designer::workspace::same_path(f, path))
            })
            .cloned()
            .collect();
        // Listed tests keep their kind and target; the scan gives the lines.
        for f in fresh {
            items.push(f);
        }
        let old_lines: std::collections::HashMap<&str, usize> = self
            .tree
            .items
            .iter()
            .map(|i| (i.id.as_str(), i.line))
            .collect();
        let changed = items.len() != self.tree.items.len()
            || items
                .iter()
                .any(|i| old_lines.get(i.id.as_str()).is_none_or(|l| *l != i.line));
        if changed {
            let ids = self.ids_of_indexes();
            self.tree.set_items(items);
            self.reindex(ids);
            self.rebuild_tree(ide, app);
            self.update_decorations(ide, app);
        }
        if ide.feature_setting(SET_RERUN) == Some("true") {
            self.rerun_due = Some(Instant::now());
        }
    }

    // ---- editor marks ----------------------------------------------------------

    /// The Run marks in the gutter, the code lens above each test, the
    /// failure messages at their lines.
    pub fn update_decorations(&mut self, ide: &mut Ide, app: &mut App) {
        let lens = self.lens_on(ide);
        let debug = Self::debugger_present(ide);
        let mut files: Vec<PathBuf> = Vec::new();
        for i in &self.tree.items {
            if let Some(f) = &i.file
                && !files
                    .iter()
                    .any(|x| crate::designer::workspace::same_path(x, f))
            {
                files.push(f.clone());
            }
        }
        for r in self.tree.results.values() {
            if let Some((f, _)) = &r.location
                && !files
                    .iter()
                    .any(|x| crate::designer::workspace::same_path(x, f))
            {
                files.push(f.clone());
            }
        }
        // Files no longer holding tests lose their marks.
        for old in ide.decorated_files(app, LAYER) {
            if !files
                .iter()
                .any(|f| crate::designer::workspace::same_path(f, &old))
            {
                ide.set_decorations(app, &old, LAYER, Decorations::default());
            }
        }
        for file in files {
            let mut d = Decorations::default();
            for (k, item) in self.tree.in_file(&file) {
                let st = self.tree.status(&item.id);
                let tip = if debug {
                    format!(
                        "Test {} ({}): run it from the line above or the context menu",
                        item.label,
                        st.label()
                    )
                } else {
                    format!(
                        "Test {} ({}): click to run, right-click for more",
                        item.label,
                        st.label()
                    )
                };
                d.gutter.push(
                    GutterMark::new(item.line, GutterGlyph::Run, status_color(st))
                        .with_tooltip(tip)
                        .with_tag(k as u64 + 1),
                );
                if lens && item.kind != TestKind::Doc {
                    // One click per part: Run Test | Debug (the status shows
                    // the test in the explorer).
                    let base = (k as u64 + 1) << LENS_SHIFT;
                    let mut parts: Vec<(String, u64)> = Vec::new();
                    match st {
                        TestStatus::Passed => {
                            parts.push(("\u{2714} passed".to_string(), base | LENS_REVEAL))
                        }
                        TestStatus::Failed => {
                            parts.push(("\u{2716} failed".to_string(), base | LENS_REVEAL))
                        }
                        TestStatus::Ignored => {
                            parts.push(("\u{2013} skipped".to_string(), base | LENS_REVEAL))
                        }
                        TestStatus::Running | TestStatus::Queued => {
                            parts.push(("\u{25cf} running...".to_string(), base | LENS_REVEAL))
                        }
                        _ => {}
                    }
                    if !matches!(st, TestStatus::Running | TestStatus::Queued) {
                        parts.push(("\u{25b6} Run Test".to_string(), base | LENS_RUN));
                        if debug {
                            parts.push(("Debug".to_string(), base | LENS_DEBUG));
                        }
                    }
                    let mut v =
                        VirtualLine::from_parts(item.lens_line, &parts).with_tag(base | LENS_MENU);
                    v.color = Some(if st == TestStatus::Failed { RED } else { GREY });
                    d.virtual_lines.push(v);
                }
                if st == TestStatus::Failed {
                    d.overview.push(OverviewMark {
                        line: item.line,
                        color: ccl::styles::adapt(RED),
                        lane: OverviewLane::Left,
                    });
                }
            }
            for item in &self.tree.items {
                if let Some(r) = self.tree.result(&item.id)
                    && r.status == TestStatus::Failed
                    && let Some((p, l)) = &r.location
                    && crate::designer::workspace::same_path(p, &file)
                {
                    let msg = r.message.lines().next().unwrap_or("failed").to_string();
                    let mut g = GhostText::new(*l, format!("  \u{2716} {}: {msg}", item.label));
                    g.color = Some(RED);
                    d.ghost.push(g);
                    d.backgrounds.push(LineBackground {
                        line: *l,
                        color: ccl::styles::adapt(Color::Rgb(0xfb, 0xe3, 0xe1)),
                    });
                }
            }
            ide.set_decorations(app, &file, LAYER, d);
        }
    }

    // ---- running -----------------------------------------------------------------

    /// Runs `items` (indexes; `None`: all).
    pub fn run_tests(&mut self, ide: &mut Ide, app: &mut App, items: Option<Vec<usize>>) {
        if !ide.require_workspace_trust(app, "Running tests") {
            return;
        }
        if self.run.as_ref().is_some_and(|r| r.is_running()) {
            ide.set_status(app, "Tests are running (Test > Stop Test Run stops them).");
            return;
        }
        let (Some(root), Some(support)) = (self.root.clone(), self.support()) else {
            ide.set_status(app, "Open a project to run its tests.");
            return;
        };
        let tool = match self.tool(ide) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e.clone());
                self.log = e;
                self.show_details(ide, app);
                return;
            }
        };
        if let Some(v) = &items
            && v.is_empty()
        {
            ide.set_status(app, "No tests to run.");
            return;
        }
        // The runner reads the files: save the editors first.
        if !ide.save_modified_docs(app) {
            return;
        }
        let selected: Option<Vec<TestItem>> = items.as_ref().map(|v| {
            v.iter()
                .filter_map(|k| self.tree.items.get(*k).cloned())
                .collect()
        });
        // Everything selected is the whole suite: one command, not every test name on a command line that
        // Windows would refuse past 32,767 characters (FEATB-08).
        let everything = selected.as_ref().is_some_and(|v| {
            let ids: std::collections::HashSet<&str> = v.iter().map(|i| i.id.as_str()).collect();
            ids.len() == self.tree.items.len()
                && self.tree.items.iter().all(|i| ids.contains(i.id.as_str()))
        });
        let cmds = support.run_commands(&root, &tool, selected.as_deref().filter(|_| !everything));
        // A run configuration in WSL: the tests run there too.
        let cmds = super::wsl::wrap_test_commands(ide, cmds);
        self.last_run = Some(
            selected
                .as_ref()
                .map(|v| v.iter().map(|i| i.id.clone()).collect()),
        );
        let ids: Vec<String> = match &selected {
            Some(v) => v.iter().map(|i| i.id.clone()).collect(),
            None => self.tree.items.iter().map(|i| i.id.clone()).collect(),
        };
        for id in &ids {
            let r = self.tree.results.entry(id.clone()).or_default();
            *r = crate::testing::TestResult {
                status: TestStatus::Running,
                ..Default::default()
            };
        }
        self.stop_discovery();
        self.log = String::new();
        self.start_error = None;
        self.last_exit = None;
        self.last_summary.clear();
        self.generation += 1;
        let generation = self.generation;
        self.run_started = Some(Instant::now());
        self.stop_asked = None;
        let known = self.tree.items.clone();
        let sender = app.sender();
        let me = ide.component_id();
        let root2 = root.clone();
        self.run = Some(runner::start(
            cmds,
            move || support.parser(&root2, &known),
            move |r| {
                sender.queue(move |app| {
                    features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                        f.report(ide, app, generation, r)
                    });
                });
            },
        ));
        self.task = Some(super::bgtasks::register_command(
            &format!("Tests ({})", support.runner_name()),
            ide.component_id(),
            STOP,
        ));
        self.refresh_images(app);
        self.update_summary(ide, app);
        self.update_decorations(ide, app);
        self.show_details(ide, app);
        ide.show_page(app, PAGE);
        ide.set_status(
            app,
            format!(
                "Running {} ({})...",
                if ids.len() == 1 {
                    "1 test".to_string()
                } else {
                    format!("{} tests", ids.len())
                },
                support.runner_name()
            ),
        );
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), true);
    }

    /// One report of the running tests.
    pub fn report(&mut self, ide: &mut Ide, app: &mut App, generation: u64, r: RunReport) {
        if generation != self.generation {
            return;
        }
        match r {
            RunReport::Command(c) => {
                self.log.push_str(&format!("> {c}\n"));
            }
            RunReport::Line(l) => {
                // Keep the log to a size an editor shows at once.
                if self.log.len() < 2_000_000 {
                    self.log.push_str(&l);
                    self.log.push('\n');
                    if self.log.len() >= 2_000_000 {
                        self.log
                            .push_str("[log truncated at 2 MB; the rest was not kept]\n");
                    }
                }
            }
            RunReport::Event(ev) => {
                match *ev {
                    TestEvent::Started(id) => self.tree.set_status(&id, TestStatus::Running),
                    TestEvent::Finished(id, res) => {
                        let old_output = self
                            .tree
                            .result(&id)
                            .map(|r| r.output.clone())
                            .unwrap_or_default();
                        let mut res = res;
                        if res.output.is_empty() {
                            res.output = old_output.trim().to_string();
                        }
                        self.tree.set_result(&id, res);
                    }
                    TestEvent::Output(id, text) => {
                        let r = self.tree.results.entry(id).or_default();
                        push_capped(&mut r.output, &text, OUTPUT_CAP, "[output truncated]");
                    }
                    TestEvent::Discovered(item, res) => {
                        let id = item.id.clone();
                        if self.tree.index_of(&id).is_none() {
                            let mut items = std::mem::take(&mut self.tree.items);
                            items.push(item);
                            self.tree.items = items;
                            self.nodes.clear();
                            self.needs_rebuild = true;
                        }
                        self.tree.set_result(&id, res);
                    }
                }
                // FEATB-09: the repaint is batched (`idle`, at most every 150 ms).
                self.dirty = true;
                if self.nodes.is_empty() || self.nodes.len() < self.tree.items.len() {
                    self.needs_rebuild = true;
                }
                self.repaint_if_due(ide, app);
            }
            RunReport::CommandEnded { exit, error } => {
                if let Some(e) = error {
                    self.log.push_str(&format!("{e}\n"));
                    ide.set_status(app, e.clone());
                    if self.start_error.is_none() {
                        self.start_error = Some(e);
                    }
                } else if let Some(code) = exit {
                    self.log.push_str(&format!("(exit code {code})\n\n"));
                    if code != 0 && self.last_exit.is_none() {
                        self.last_exit = Some(code);
                    }
                } else if self.last_exit.is_none() {
                    // Killed by a signal (a crash) or lost: no exit code.
                    self.last_exit = Some(-1);
                }
            }
            RunReport::Done { elapsed, stopped } => {
                self.runs_done += 1;
                // Tests still running did not run (a build failed, a stop).
                let mut not_run = 0;
                for r in self.tree.results.values_mut() {
                    if matches!(r.status, TestStatus::Running | TestStatus::Queued) {
                        r.status = TestStatus::NotRun;
                        not_run += 1;
                    }
                }
                self.last_summary =
                    format!(" in {}", crate::designer::build::elapsed_text(elapsed));
                let c = self.tree.counts();
                self.task = None;
                let msg = done_message(
                    stopped,
                    self.start_error.as_deref(),
                    self.last_exit,
                    c,
                    not_run,
                );
                // The raw log explains a crash best.
                if !stopped && not_run > 0 && self.start_error.is_none() && self.last_exit.is_some()
                {
                    self.selected = None;
                }
                ide.set_status(app, msg);
                ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
                self.rebuild_tree(ide, app);
                self.update_decorations(ide, app);
                self.show_details(ide, app);
            }
        }
    }

    /// A run that did not end 5 s after Stop (FEATB-02): its late reports are dropped and the
    /// explorer is free again.
    fn abandon_run(&mut self, ide: &mut Ide, app: &mut App) {
        self.generation += 1;
        self.run = None;
        self.task = None;
        for r in self.tree.results.values_mut() {
            if matches!(r.status, TestStatus::Running | TestStatus::Queued) {
                r.status = TestStatus::NotRun;
            }
        }
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
        self.rebuild_tree(ide, app);
        self.update_summary(ide, app);
        self.update_decorations(ide, app);
        ide.set_status(app, "The test programs did not stop; they were abandoned.");
    }

    fn stop(&mut self, ide: &mut Ide, app: &mut App) {
        match &self.run {
            Some(r) if r.is_running() => {
                r.stop();
                self.stop_asked.get_or_insert_with(Instant::now);
                ide.set_status(app, "Stopping the tests...");
            }
            _ => ide.set_status(app, "No tests are running."),
        }
    }

    /// The test at the caret of the active editor (else the file's
    /// tests when the caret is above them).
    fn at_cursor(&self, ide: &Ide, app: &App) -> Option<usize> {
        let path = ide.active_path(app)?;
        let ed = ide.editor_of(&path)?;
        let line = app[ed].caret().line;
        let item = self.tree.at_line(&path, line)?;
        self.tree.index_of(&item.id)
    }

    // ---- debugging -----------------------------------------------------------------

    /// Whether a debug build of a test is under way.
    pub fn is_debugging(&self) -> bool {
        self.debugging
    }

    fn debug_test(&mut self, ide: &mut Ide, app: &mut App, k: usize) {
        // FEATB-03: the lens does not go through a command, so check here.
        if !ide.require_workspace_trust(app, "Debugging") {
            return;
        }
        if !Self::debugger_present(ide) {
            ide.set_status(
                app,
                "Debugging a test needs the debugger, which is not installed in this Final Forge.",
            );
            return;
        }
        if self.debugging {
            ide.set_status(app, "A test is being built for the debugger already.");
            return;
        }
        let (Some(root), Some(support), Some(item)) = (
            self.root.clone(),
            self.support(),
            self.tree.items.get(k).cloned(),
        ) else {
            return;
        };
        let tool = match self.tool(ide) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        if !ide.save_modified_docs(app) {
            return;
        }
        self.debugging = true;
        ide.set_status(app, format!("Building {} for the debugger...", item.label));
        let sender = app.sender();
        let me = ide.component_id();
        std::thread::spawn(move || {
            let r = support.debug_target(&root, &tool, &item);
            sender.queue(move |app| {
                features::with_feature::<TestsFeature, _>(app, me, |f, ide, app| {
                    f.debug_ready(ide, app, r)
                });
            });
        });
    }

    fn debug_ready(&mut self, ide: &mut Ide, app: &mut App, r: Result<DebugLaunch, String>) {
        self.debugging = false;
        match r {
            Ok(launch) => {
                ide.set_status(app, format!("{}...", launch.name));
                crate::lang::testing::request_debug_launch(launch);
                ide.execute(app, IdeCommand::Ext(ExtCommand(DEBUG_LAUNCH_COMMAND)));
            }
            Err(e) => {
                self.log = e.clone();
                self.selected = None;
                self.show_details(ide, app);
                ide.set_status(app, e.lines().next().unwrap_or("").to_string());
            }
        }
    }

    // ---- gutter and lens -------------------------------------------------------------

    /// What a code lens part does: its tag is `(test + 1) << LENS_SHIFT | action`.
    fn lens_action(&mut self, ide: &mut Ide, app: &mut App, what: u8) {
        let Some(k) = self.lens_target else { return };
        match what {
            0 => self.run_tests(ide, app, Some(vec![k])),
            1 => self.debug_test(ide, app, k),
            _ => self.reveal(ide, app, k),
        }
    }

    /// Selects test `k` in the explorer.
    fn reveal(&mut self, ide: &mut Ide, app: &mut App, k: usize) {
        ide.show_page(app, PAGE);
        let Some(ui) = self.ui else { return };
        let node = {
            let t = &app[ui.tree];
            t.items().iter_depth_first().map(|(id, _)| id).find(|id| {
                t.items().get(*id).is_some_and(|n| {
                    self.nodes.get((n.data as usize).wrapping_sub(1)) == Some(&NodeInfo::Test(k))
                })
            })
        };
        if let Some(n) = node {
            app.with_taken_as::<TreeView, _>(ui.tree.id(), |app, t| t.select(app, Some(n)));
        }
        self.selected = Some(k);
        self.show_details(ide, app);
    }

    fn popup_lens(&mut self, app: &mut App, k: usize) {
        self.lens_target = Some(k);
        if let Some(ui) = self.ui {
            let pos = app.cursor_pos();
            app.popup_at_screen(ui.lens_popup, pos);
        }
    }
}

pub fn group_status(all: &[TestStatus]) -> TestStatus {
    if all.contains(&TestStatus::Failed) {
        TestStatus::Failed
    } else if all.contains(&TestStatus::Running) {
        TestStatus::Running
    } else if all.contains(&TestStatus::Queued) {
        TestStatus::Queued
    } else if all.is_empty() || all.contains(&TestStatus::NotRun) {
        TestStatus::NotRun
    } else if all.iter().all(|s| *s == TestStatus::Ignored) {
        TestStatus::Ignored
    } else {
        TestStatus::Passed
    }
}

impl IdeFeature for TestsFeature {
    fn id(&self) -> &'static str {
        "tests"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        const M: &str = "Te&st";
        vec![
            CommandSpec::new(RUN_ALL, "Run &All Tests")
                .menu(M)
                .group(10)
                .key("Shift+Alt+T"),
            CommandSpec::new(RUN_FAILED, "Run &Failed Tests")
                .menu(M)
                .group(10),
            CommandSpec::new(RUN_SELECTED, "Run &Selected Tests")
                .menu(M)
                .group(10),
            CommandSpec::new(RUN_FILE, "Run Tests in &File")
                .menu(M)
                .group(10),
            CommandSpec::new(RUN_AT_CURSOR, "&Run Test at Cursor")
                .menu(M)
                .group(20)
                .key("Shift+Ctrl+F8")
                .context("&Run Test"),
            CommandSpec::new(DEBUG_AT_CURSOR, "&Debug Test at Cursor")
                .menu(M)
                .group(20)
                .context("De&bug Test"),
            CommandSpec::new(DEBUG_SELECTED, "Debug Selected &Test")
                .menu(M)
                .group(20),
            CommandSpec::new(STOP, "S&top Test Run").menu(M).group(30),
            CommandSpec::new(REFRESH, "R&efresh Tests")
                .menu(M)
                .group(30),
            CommandSpec::new(RERUN_ON_SAVE, "Re-run Tests on Sa&ve")
                .menu(M)
                .group(40)
                .check(),
            CommandSpec::new(CODE_LENS, "Show Test &Code Lens")
                .menu(M)
                .group(40)
                .check(),
            CommandSpec::new(SHOW, "Test &Explorer").menu(M).group(50),
            CommandSpec::new(SHOW_VIEW, "&Test Explorer").menu("&View/Tool &Windows"),
            CommandSpec::new(GO_TO_FAILURE, "Test: Go to Failure"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Test Explorer",
            place: PagePlace::Bottom,
        }]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(TestingOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.build_page(ide, app);
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(STOP)), false);
        if ide.project_root.is_some() {
            self.project_changed(ide, app);
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        // After a run that outlived a change of the active root, the other root's results still show.
        let of_file = matches!(cmd, RUN_FILE | RUN_AT_CURSOR | DEBUG_AT_CURSOR);
        if (of_file || matches!(cmd, RUN_ALL | REFRESH)) && self.follow_root(ide, app) && of_file {
            ide.set_status(
                app,
                "Looking for the tests of this folder: run the command again in a moment.",
            );
            return;
        }
        match cmd {
            RUN_ALL => self.run_tests(ide, app, None),
            RUN_FAILED => {
                let failed: Vec<usize> = self
                    .tree
                    .failed()
                    .iter()
                    .filter_map(|i| self.tree.index_of(&i.id))
                    .collect();
                if failed.is_empty() {
                    ide.set_status(app, "No test failed in the last run.");
                } else {
                    self.run_tests(ide, app, Some(failed));
                }
            }
            RUN_SELECTED => {
                let sel = self.selected_tests(app);
                if sel.is_empty() {
                    ide.show_page(app, PAGE);
                    ide.set_status(
                        app,
                        "Select tests in the Test Explorer first (Ctrl+click selects several).",
                    );
                } else {
                    self.run_tests(ide, app, Some(sel));
                }
            }
            RUN_FILE => {
                let Some(path) = ide.active_path(app) else {
                    ide.set_status(app, "Open a file with tests first.");
                    return;
                };
                let ks: Vec<usize> = self.tree.in_file(&path).map(|(k, _)| k).collect();
                if ks.is_empty() {
                    ide.set_status(app, "This file has no tests.");
                } else {
                    self.run_tests(ide, app, Some(ks));
                }
            }
            RUN_AT_CURSOR => match self.at_cursor(ide, app) {
                Some(k) => self.run_tests(ide, app, Some(vec![k])),
                None => ide.set_status(app, "Put the caret in a test function first."),
            },
            DEBUG_AT_CURSOR => match self.at_cursor(ide, app) {
                Some(k) => self.debug_test(ide, app, k),
                None => ide.set_status(app, "Put the caret in a test function first."),
            },
            DEBUG_SELECTED => match self.selected_tests(app).as_slice() {
                [k] => self.debug_test(ide, app, *k),
                [] => ide.set_status(app, "Select the test to debug in the Test Explorer."),
                _ => ide.set_status(app, "Select one test to debug."),
            },
            STOP => self.stop(ide, app),
            REFRESH => {
                ide.show_page(app, PAGE);
                // FEATB-03: listing builds and runs project code; the source scan stays.
                if !ide.require_workspace_trust(app, "Listing the tests (it builds them)") {
                    self.discover(ide, app, false);
                    return;
                }
                self.discover(ide, app, true);
            }
            RERUN_ON_SAVE => {
                let on = ide.feature_setting(SET_RERUN) != Some("true");
                ide.set_feature_setting(app, SET_RERUN, if on { "true" } else { "" });
                ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(RERUN_ON_SAVE)), on);
                if let Some(ui) = self.ui {
                    app[ui.rerun].set_checked(on);
                }
                ide.set_status(
                    app,
                    if on {
                        "Tests run again whenever a file is saved."
                    } else {
                        "Tests no longer run on save."
                    },
                );
            }
            CODE_LENS => {
                let on = !self.lens_on(ide);
                ide.set_feature_setting(app, SET_LENS, if on { "" } else { "false" });
                ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(CODE_LENS)), on);
                self.update_decorations(ide, app);
            }
            SHOW | SHOW_VIEW => {
                ide.show_page(app, PAGE);
                if self.tree.items.is_empty() && !self.discovering {
                    self.discover(ide, app, false);
                }
            }
            GO_TO_FAILURE => {
                let k = self.selected.or_else(|| {
                    self.tree
                        .failed()
                        .first()
                        .and_then(|i| self.tree.index_of(&i.id))
                });
                match k {
                    Some(k) => self.open_test(ide, app, k, true),
                    None => ide.set_status(app, "No test failed."),
                }
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.dirty {
            self.repaint_if_due(ide, app);
        }
        if let Some(t) = self.stop_asked
            && t.elapsed() > Duration::from_secs(5)
        {
            self.stop_asked = None;
            if self.run.as_ref().is_some_and(|r| r.is_running()) {
                self.abandon_run(ide, app);
            }
        }
        if let Some(t) = self.rerun_due
            && t.elapsed() > Duration::from_millis(400)
        {
            self.rerun_due = None;
            if self.run.as_ref().is_some_and(|r| r.is_running()) {
                return;
            }
            let items = self
                .last_run
                .clone()
                .flatten()
                .map(|ids| ids.iter().filter_map(|id| self.tree.index_of(id)).collect());
            self.run_tests(ide, app, items);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) | IdeEvent::ProjectClosed(_) => {
                if ide.project_root != self.root {
                    self.project_changed(ide, app);
                }
            }
            IdeEvent::ActiveRootChanged(_) | IdeEvent::ActiveFileChanged(Some(_)) => {
                self.follow_root(ide, app);
            }
            IdeEvent::TrustChanged if self.find_run.is_some() && !ide.workspace_trusted() => {
                self.discover(ide, app, false);
            }
            IdeEvent::FileSaved(p) => self.file_saved(ide, app, p),
            // A CMake configure or build changes the CTest list (gtest_discover_tests lists at build time).
            IdeEvent::BuildFinished { .. } if self.lang == Some("cpp") && !self.is_running() => {
                self.discover(ide, app, false)
            }
            // The debugger owns the glyph margin's clicks (breakpoints) when
            // it is installed; the code lens runs tests then.
            IdeEvent::GutterClicked {
                path,
                line,
                button,
                area: GutterArea::Glyph,
                marks,
            } if !Self::debugger_present(ide) => {
                let Some(tag) = marks.iter().find(|(l, _)| l == LAYER).map(|(_, t)| *t) else {
                    return;
                };
                self.lens_target = None;
                let Some(k) = (tag as usize).checked_sub(1) else {
                    return;
                };
                if self.tree.items.get(k).is_none_or(|i| {
                    i.file
                        .as_deref()
                        .is_none_or(|f| !crate::designer::workspace::same_path(f, path))
                        || i.line != *line
                }) {
                    // The mark moved with edits: find the test by its line.
                    if let Some(item) = self.tree.at_line(path, *line)
                        && let Some(k2) = self.tree.index_of(&item.id)
                    {
                        self.lens_target = Some(k2);
                    }
                } else {
                    self.lens_target = Some(k);
                }
                match button {
                    MouseButton::Right => {
                        if let Some(k) = self.lens_target {
                            self.popup_lens(app, k);
                        }
                    }
                    _ => {
                        if let Some(k) = self.lens_target {
                            self.run_tests(ide, app, Some(vec![k]));
                        }
                    }
                }
            }
            IdeEvent::VirtualLineClicked {
                layer, tag, part, ..
            } if *layer == LAYER => {
                let k = (*tag >> LENS_SHIFT) as usize;
                if k == 0 || k > self.tree.items.len() {
                    return;
                }
                let k = k - 1;
                self.lens_target = Some(k);
                match (part, *tag & LENS_MASK) {
                    (Some(_), LENS_RUN) => self.lens_action(ide, app, 0),
                    (Some(_), LENS_DEBUG) => self.lens_action(ide, app, 1),
                    (Some(_), LENS_REVEAL) => self.lens_action(ide, app, 2),
                    // Between the parts: the menu of what can be done.
                    _ => self.popup_lens(app, k),
                }
            }
            IdeEvent::SettingsChanged => {
                let on = ide.feature_setting(SET_RERUN) == Some("true");
                ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(RERUN_ON_SAVE)), on);
                ide.set_command_checked(
                    app,
                    IdeCommand::Ext(ExtCommand(CODE_LENS)),
                    self.lens_on(ide),
                );
                if let Some(ui) = self.ui {
                    app[ui.rerun].set_checked(on);
                }
                self.update_decorations(ide, app);
            }
            IdeEvent::Shutdown => {
                self.task = None;
                self.stop_discovery();
                if let Some(r) = self.run.take() {
                    r.stop();
                }
            }
            _ => {}
        }
    }
}

/// Tools > Options > Testing.
#[derive(Default)]
struct TestingOptions {
    lens: Option<Handle<CheckBox>>,
    rerun: Option<Handle<CheckBox>>,
}

impl OptionsPage for TestingOptions {
    fn caption(&self) -> &str {
        "Testing"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Tests");
        self.lens = Some(page.check(
            app,
            "Show \"Run Test | Debug\" above each test in the editor",
            values.get(SET_LENS) != Some("false"),
        ));
        self.rerun = Some(page.check(
            app,
            "Run the tests again when a file is saved",
            values.get_bool(SET_RERUN, false),
        ));
        page.text(
            app,
            "Tests run with the language's own runner: cargo test, nimble test, zig build test.",
        );
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.lens {
            values.set(SET_LENS, if app[c].checked() { "" } else { "false" });
        }
        if let Some(c) = self.rerun {
            values.set(SET_RERUN, if app[c].checked() { "true" } else { "" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Counts;

    fn counts(passed: usize, failed: usize) -> Counts {
        Counts {
            passed,
            failed,
            ignored: 0,
            not_run: 0,
        }
    }

    // Ticket id of the original fix: featb 07
    #[test]
    fn the_done_message_names_the_real_cause() {
        let none = counts(0, 0);
        assert!(done_message(true, None, None, none, 3).starts_with("Test run stopped"));
        assert_eq!(
            done_message(false, Some("Could not start cargo"), Some(1), none, 3),
            "Could not start cargo"
        );
        let m = done_message(false, None, Some(101), none, 3);
        assert!(
            m.contains("exit code 101") && m.contains("No test reported a result"),
            "{m}"
        );
        let m = done_message(false, None, Some(-1), counts(4, 0), 96);
        assert!(
            m.contains("ended early") && m.contains("96 test(s) did not finish"),
            "{m}"
        );
        let m = done_message(false, None, None, none, 2);
        assert!(m.contains("matched no test"), "{m}");
        assert!(done_message(false, None, None, counts(3, 1), 0).contains("Double-click"));
        assert!(done_message(false, None, None, counts(3, 0), 0).starts_with("Tests: "));
    }

    // Ticket id of the original fix: featb 09
    #[test]
    fn test_output_is_capped_with_one_truncation_marker() {
        let mut out = String::new();
        for _ in 0..100 {
            push_capped(&mut out, "0123456789\n", 50, "[output truncated]");
        }
        assert_eq!(out.matches("[output truncated]").count(), 1);
        assert!(out.len() < 120, "{}", out.len());
    }
}
