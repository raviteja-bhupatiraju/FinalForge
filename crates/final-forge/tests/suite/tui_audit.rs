//! An audit of the IDE on the terminal widgetset: it boots headless at three screen sizes, is driven through
//! the common actions and, after each, reports what looks wrong (see `docs/reports/tui-baseline.md`).  It fixes
//! nothing and does not fail on findings: it fails only when the IDE panics or the audit cannot run.
//!
//! The checks (each yields `Finding`s whose `what` starts with the kind, then a colon):
//! - `panic`: the action panicked (the message follows).
//! - `outside`: a visible control whose rectangle (in cells, 8 x 24 logical px each) is not inside the screen.
//!   Descendants of a control that is wholly outside are not listed again.
//! - `small`: a visible pane (a container of other visible controls: Panel, TabSheet, PageControl, GroupBox,
//!   ScrollBox, Frame) with a dimension of 1 or 2 cells, other than thin bars (every visible child a button) and
//!   strips (one cell high or wide and 20 or more cells the other way: a status bar, a search row).  A zero-sized
//!   control counts as hidden.
//! - `empty-center`: the central 50% of the screen holds no letter or digit.
//! - `no-effect`: the action showed no frame different from the screen before it (not checked for dialogs or boot).
//! - `menu-unreachable`: a main menu caption that is missing from the screen's top row (or only partly shown: cut by
//!   the edge), where `click_text` would find it
//!   (not checked while a dialog covers the menu bar).
//!
//! The ignored test `write_baseline_report` writes the report (below its marker line, keeping the hand-written summary):
//! into docs/reports/tui-baseline.md with `FF_WRITE_TUI_BASELINE=1`, else into the temp directory.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::menus::MenuItem;
use ccl::prelude::*;
use ccl::widgetsets::tui::{Grid, HeadlessHandle};
use final_forge::designer::ide::Ide;

use super::tui_boot::boot_headless;

const CELL_W: i32 = 8;
const CELL_H: i32 = 24;
const SIZES: [(usize, usize); 3] = [(80, 24), (120, 36), (160, 48)];
const MARK: &str = "<!-- generated below by FORGE_WRITE_TUI_BASELINE=1 -->";

pub(crate) struct Finding {
    pub size: (usize, usize),
    pub what: String,
}

fn finding(term: &HeadlessHandle, what: String) -> Finding {
    Finding {
        size: term.size(),
        what,
    }
}

/// Containers that make up the panes of the IDE.
fn is_pane_class(class: &str) -> bool {
    matches!(
        class,
        "Panel" | "TabSheet" | "PageControl" | "GroupBox" | "ScrollBox" | "Frame"
    )
}

fn is_button(class: &str) -> bool {
    class.contains("Button")
}

/// A button, or a panel holding nothing but those (a dialog's button bar, its rule included).
fn only_buttons(app: &App, id: ComponentId) -> bool {
    app.control(id).is_none_or(|c| {
        is_button(c.class_name())
            || (c.class_name() == "Panel"
                && c.ctl().children().iter().all(|k| only_buttons(app, *k)))
    })
}

fn cells(px: i32, cell: i32) -> i32 {
    (px + cell - 1).div_euclid(cell)
}

/// `id` and the visible controls under it, with their screen rectangles in px.  What a scroll box has scrolled out
/// of sight (wholly above or below it) is left out: it is reachable by scrolling.
fn visible_controls(app: &App, id: ComponentId, out: &mut Vec<(ComponentId, Rect)>) {
    collect(app, id, None, out);
}

fn collect(app: &App, id: ComponentId, clip: Option<Rect>, out: &mut Vec<(ComponentId, Rect)>) {
    let Some(c) = app.control(id) else { return };
    if !c.ctl().visible() {
        return;
    }
    let rect = ccl::notifier::screen_rect_of(app, id);
    if let (Some(r), Some(k)) = (rect, clip)
        && (r.top >= k.bottom || r.bottom <= k.top)
    {
        return;
    }
    if let Some(r) = rect {
        // The part of it a scroll box shows.
        out.push((
            id,
            clip.map_or(r, |k| {
                Rect::new(r.left, r.top.max(k.top), r.right, r.bottom.min(k.bottom))
            }),
        ));
    }
    let clip = if c.class_name() == "ScrollBox" {
        rect
    } else {
        clip
    };
    for ch in c.ctl().children().to_vec() {
        collect(app, ch, clip, out);
    }
}

fn describe(app: &App, id: ComponentId, r: Rect) -> String {
    let class = app.control(id).map_or("?", |c| c.class_name());
    format!(
        "{class} {} at cells {},{} size {}x{}",
        app.debug_name(id),
        r.left.div_euclid(CELL_W),
        r.top.div_euclid(CELL_H),
        cells(r.width(), CELL_W),
        cells(r.height(), CELL_H)
    )
}

/// Whether the rectangle (px) is not inside a screen of `w` x `h` px: `Some(true)` when wholly off the screen.
fn off_screen(r: Rect, w: i32, h: i32) -> Option<bool> {
    (r.left < 0 || r.top < 0 || r.right > w || r.bottom > h)
        .then_some(r.right <= 0 || r.bottom <= 0 || r.left >= w || r.top >= h)
}

/// A pane of `cw` x `ch` cells that is too small to use: under 3 cells in a dimension, strips excepted.
fn too_small(cw: i32, ch: i32) -> bool {
    let strip = (ch == 1 && cw >= 20) || (cw == 1 && ch >= 20);
    (cw < 3 || ch < 3) && !strip
}

/// Whether the central 50% of a screen of `cols` x `rows` (the rows' text) holds no letter or digit.
fn center_is_empty(lines: &[String], cols: usize, rows: usize) -> bool {
    !(rows / 4..rows - rows / 4).any(|r| {
        lines.get(r).is_some_and(|l| {
            l.chars()
                .skip(cols / 4)
                .take(cols / 2)
                .any(|c| c.is_alphanumeric())
        })
    })
}

#[derive(Debug, PartialEq)]
enum MenuState {
    Shown,
    /// Cut by the screen's edge: the bar ends with the first letters of the caption.
    Partial,
    Missing,
}

fn menu_state(bar: &str, caption: &str) -> MenuState {
    // The menus that did not fit are under the bar's "»".
    if bar.contains(caption) || bar.contains('»') {
        return MenuState::Shown;
    }
    let bar = bar.trim_end();
    let chars: Vec<char> = caption.chars().collect();
    let cut = (1..chars.len())
        .rev()
        .any(|n| bar.ends_with(&chars[..n].iter().collect::<String>()));
    if cut {
        MenuState::Partial
    } else {
        MenuState::Missing
    }
}

fn outside(app: &App, term: &HeadlessHandle, forms: &[ComponentId]) -> Vec<Finding> {
    let (cols, rows) = term.size();
    let (w, h) = (cols as i32 * CELL_W, rows as i32 * CELL_H);
    let mut found = Vec::new();
    for &form in forms {
        let mut all = Vec::new();
        visible_controls(app, form, &mut all);
        let mut gone: Vec<Rect> = Vec::new();
        for (id, r) in all {
            let inside_gone = gone.iter().any(|g| {
                r.left >= g.left && r.top >= g.top && r.right <= g.right && r.bottom <= g.bottom
            });
            if r.width() <= 0 || r.height() <= 0 || inside_gone {
                continue;
            }
            if let Some(whole) = off_screen(r, w, h) {
                let note = if whole { " (wholly off screen)" } else { "" };
                found.push(finding(
                    term,
                    format!("outside: {}{note}", describe(app, id, r)),
                ));
                if whole {
                    gone.push(r);
                }
            }
        }
    }
    found
}

/// `truncated`: a caption wider than its control (button, label, check box ...), which the terminal cuts off.
fn truncated(app: &App, term: &HeadlessHandle, forms: &[ComponentId]) -> Vec<Finding> {
    let mut found = Vec::new();
    for &form in forms {
        let mut all = Vec::new();
        visible_controls(app, form, &mut all);
        for (id, r) in all {
            let Some(c) = app.control(id) else { continue };
            let text = [
                "Label",
                "Button",
                "BitBtn",
                "CheckBox",
                "RadioButton",
                "ToggleBox",
                "StaticText",
            ]
            .contains(&c.class_name());
            let need = c.preferred_size(app.metrics()).map_or(0, |s| s.cx);
            if text
                && !c.ctl().caption().is_empty()
                && r.width() > 0
                && need > r.width() + CELL_W / 2
            {
                found.push(finding(
                    term,
                    format!(
                        "truncated: {} \"{}\" needs {} cells",
                        describe(app, id, r),
                        c.ctl().caption(),
                        cells(need, CELL_W)
                    ),
                ));
            }
        }
    }
    found
}

fn small(app: &App, term: &HeadlessHandle, forms: &[ComponentId]) -> Vec<Finding> {
    let mut found = Vec::new();
    for &form in forms {
        let mut all = Vec::new();
        visible_controls(app, form, &mut all);
        for (id, r) in all {
            let Some(c) = app.control(id) else { continue };
            if !is_pane_class(c.class_name()) || r.width() <= 0 || r.height() <= 0 {
                continue;
            }
            let kids: Vec<_> = c
                .ctl()
                .children()
                .iter()
                .filter(|k| app.control(**k).is_some_and(|k| k.ctl().visible()))
                .collect();
            if kids.iter().all(|k| only_buttons(app, **k)) {
                continue;
            }
            let (cw, ch) = (cells(r.width(), CELL_W), cells(r.height(), CELL_H));
            if too_small(cw, ch) {
                found.push(finding(term, format!("small: {}", describe(app, id, r))));
            }
        }
    }
    found
}

fn empty_center(term: &HeadlessHandle) -> Option<Finding> {
    let (cols, rows) = term.size();
    let lines: Vec<String> = (0..rows).map(|r| term.row(r)).collect();
    center_is_empty(&lines, cols, rows).then(|| {
        finding(
            term,
            "empty-center: no visible text in the central 50% of the screen".into(),
        )
    })
}

fn menu_unreachable(app: &App, term: &HeadlessHandle, forms: &[ComponentId]) -> Vec<Finding> {
    if !app.modal_forms().is_empty() {
        return Vec::new();
    }
    let bar = term.row(0);
    let main = app.main_form();
    forms
        .iter()
        .filter(|f| main.is_none_or(|m| m == **f))
        .filter_map(|f| app.form(*f)?.form().menu())
        .flat_map(|m| app.menu_own_items(m))
        .filter_map(|id| app.get::<MenuItem>(id))
        .filter(|i| !i.is_separator())
        .map(|i| i.plain_caption().replace('&', ""))
        .filter_map(|c| match menu_state(&bar, &c) {
            MenuState::Shown => None,
            MenuState::Partial => Some(format!(
                "menu-unreachable: \"{c}\" is cut by the screen's edge (only its first letters show)"
            )),
            MenuState::Missing => Some(format!(
                "menu-unreachable: \"{c}\" is not in the menu bar row"
            )),
        })
        .map(|what| finding(term, what))
        .collect()
}

/// What looks wrong on the screen and in the control tree right now.
pub(crate) fn audit(app: &App, term: &HeadlessHandle) -> Vec<Finding> {
    let forms: Vec<ComponentId> = app
        .screen
        .forms()
        .iter()
        .copied()
        .filter(|f| app.control(*f).is_some_and(|c| c.ctl().visible()))
        .collect();
    let mut found = outside(app, term, &forms);
    found.extend(small(app, term, &forms));
    found.extend(truncated(app, term, &forms));
    found.extend(empty_center(term));
    found.extend(menu_unreachable(app, term, &forms));
    found
}

// ---- driving the IDE ----------------------------------------------------------------------------------

pub(crate) struct Ctx {
    pub(crate) app: App,
    pub(crate) ide: Handle<Ide>,
    pub(crate) term: HeadlessHandle,
}

impl Ctx {
    pub(crate) fn settle(&mut self) {
        for _ in 0..4 {
            self.app.process_messages();
            self.app.sync();
        }
    }
    pub(crate) fn on_ide(&mut self, f: impl FnOnce(&mut App, &mut Ide)) {
        let ide = self.ide;
        self.app.with_taken_as::<Ide, _>(ide, |app, i| f(app, i));
        self.settle();
    }
    /// A text command of the IDE (`exec`, `edit`, ...).
    pub(crate) fn command(&mut self, line: &str) {
        self.on_ide(|app, i| {
            i.command(app, line);
        });
    }
    /// A text command that opens a dialog with its own loop.  An unattended modal loop never ends by itself, so
    /// Esc is queued behind a few idle events; a job queued before them audits the dialog while it is open.
    pub(crate) fn modal_command(&mut self, line: &str) -> Option<Captured> {
        let slot: Arc<Mutex<Option<Captured>>> = Arc::default();
        let (out, term) = (slot.clone(), self.term.clone());
        // (One round later, so that the dialog has been drawn as it was laid out.)
        self.app.sender().queue(move |app| {
            if app.modal_forms().is_empty() {
                return;
            }
            app.sender().queue(move |app| {
                let findings = audit(app, &term);
                *out.lock().unwrap() = Some((findings, term.screen()));
            });
        });
        (0..3).for_each(|_| self.term.mouse_move(0, 0));
        (0..2).for_each(|_| self.term.key(VirtualKey::ESCAPE, ShiftState::empty()));
        self.command(line);
        // Whatever the dialog did not take (it did not open) must not reach the next step.
        for _ in 0..20 {
            if self.term.pending() == 0 {
                break;
            }
            self.settle();
        }
        slot.lock().unwrap().take()
    }
}

/// What a step saw while its dialog was open: the findings and the screen.
pub(crate) type Captured = (Vec<Finding>, String);

type StepFn = Box<dyn Fn(&mut Ctx) -> Option<Captured>>;

struct Step {
    name: String,
    route: &'static str,
    run: StepFn,
}

fn step(
    name: &str,
    route: &'static str,
    run: impl Fn(&mut Ctx) -> Option<Captured> + 'static,
) -> Step {
    Step {
        name: name.to_string(),
        route,
        run: Box::new(run),
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

/// A scratch copy of `samples/todo`, so that opening it leaves the repository clean.
pub(crate) fn sample_project(cols: usize) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/todo");
    let to = std::env::temp_dir()
        .join(format!("tui_audit_{}_{cols}", std::process::id()))
        .join("todo");
    let _ = std::fs::remove_dir_all(&to);
    copy_dir(&from, &to);
    to
}

fn pane_ids(ide: &Ide) -> Vec<(String, String)> {
    ide.layout
        .panes
        .iter()
        .map(|p| (p.id.clone(), p.caption.clone()))
        .collect()
}

/// A step that only drives the IDE.
fn plain(name: &str, route: &'static str, run: impl Fn(&mut Ctx) + 'static) -> Step {
    step(name, route, move |c| {
        run(c);
        None
    })
}

fn steps(project: PathBuf, panes: Vec<(String, String)>) -> Vec<Step> {
    let mut v = vec![plain("boot", "none", |_| {})];
    v.push(plain(
        "open the sample project (samples/todo)",
        "Ide::open_project_dir",
        move |c| {
            let dir = project.clone();
            c.on_ide(|app, i| {
                i.open_project_dir(app, &dir);
            });
        },
    ));
    v.push(plain(
        "open a source file (src/main.rs)",
        "text command `edit`",
        |c| c.command("edit src/main.rs"),
    ));
    v.push(plain(
        "click View in the menu bar",
        "term.click_text",
        |c| {
            c.term.click_text("View");
            c.settle();
        },
    ));
    for (id, caption) in panes {
        let name = format!("show pane {caption} ({id})");
        v.push(plain(
            &name,
            "Ide::show_pane (what View > Tool Windows calls)",
            move |c| {
                c.on_ide(|app, i| {
                    i.show_pane(app, &id);
                });
            },
        ));
    }
    v.push(step(
        "open Options",
        "text command `exec Tools: Options` (audited inside the dialog)",
        |c| c.modal_command("exec Tools: Options"),
    ));
    v.push(plain(
        "open the command palette with Ctrl+Shift+P",
        "term.key (the key the IDE binds)",
        |c| {
            c.term.key(
                VirtualKey::from_char('P'),
                ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
            );
            c.settle();
        },
    ));
    v.push(plain(
        "open the command palette",
        "text command `exec Command Palette`",
        |c| c.command("exec Command Palette"),
    ));
    v.push(plain(
        "start a build",
        "text command `exec Run: Compile` in Restricted Mode (refused, so no build tool runs)",
        |c| {
            c.on_ide(|app, i| i.set_trust_all(app, false));
            c.command("exec Run: Compile");
            c.on_ide(|app, i| i.set_trust_all(app, true));
        },
    ));
    v
}

fn ink(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

/// The screen to show for a step: the frame that differs most from `before` among those that are not mostly
/// blank (what a menu or message box showed on its way), or the screen as it ended.
fn most_changed(before: &str, frames: &[Grid], last: String) -> String {
    let rows: Vec<&str> = before.lines().collect();
    let changed = |t: &String| {
        t.lines()
            .enumerate()
            .filter(|(i, l)| rows.get(*i) != Some(l))
            .count()
    };
    frames
        .iter()
        .map(Grid::text)
        .filter(|t| ink(t) * 2 >= ink(&last))
        .max_by_key(changed)
        .unwrap_or(last)
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "(no message)".into())
}

struct Row {
    action: String,
    route: &'static str,
    size: (usize, usize),
    findings: Vec<Finding>,
    top: Vec<String>,
    full: String,
}

/// Every step at one screen size, on one IDE, in order.  A panic in a step is a finding of that step.
fn run_size(size: (usize, usize)) -> Vec<Row> {
    let _guard = Watchdog::start(Duration::from_secs(120));
    let (app, ide, term) = boot_headless(size.0, size.1);
    let mut ctx = Ctx { app, ide, term };
    ctx.settle();
    let project = sample_project(size.0);
    let steps = steps(project.clone(), pane_ids(&ctx.app[ide]));
    let rows = steps
        .iter()
        .map(|s| {
            _guard.at(&format!("{}x{} {}", size.0, size.1, s.name));
            let before = ctx.term.screen();
            ctx.term.record();
            let (findings, inside) = match catch_unwind(AssertUnwindSafe(|| (s.run)(&mut ctx))) {
                Ok(Some((f, screen))) => (f, Some(screen)),
                Ok(None) => (
                    catch_unwind(AssertUnwindSafe(|| audit(&ctx.app, &ctx.term))).unwrap_or_else(
                        |p| {
                            vec![finding(
                                &ctx.term,
                                format!("panic: in the audit: {}", panic_text(p)),
                            )]
                        },
                    ),
                    None,
                ),
                Err(p) => (
                    vec![finding(&ctx.term, format!("panic: {}", panic_text(p)))],
                    None,
                ),
            };
            let mut findings = findings;
            if inside.is_none()
                && s.name != "boot"
                && ctx.term.recorded().iter().all(|g| g.text() == before)
            {
                findings.push(finding(
                    &ctx.term,
                    "no-effect: no frame differed from the screen before the action".into(),
                ));
            }
            let shown = inside
                .unwrap_or_else(|| most_changed(&before, &ctx.term.recorded(), ctx.term.screen()));
            Row {
                action: s.name.clone(),
                route: s.route,
                size,
                findings,
                top: shown.lines().take(15).map(str::to_string).collect(),
                full: shown,
            }
        })
        .collect();
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
    rows
}

fn kind(f: &Finding) -> &str {
    f.what.split(':').next().unwrap_or("")
}

/// The finding without its position and size: controls of one class and name count as one shape.
fn shape(f: &Finding) -> String {
    f.what
        .split(" at cells ")
        .next()
        .unwrap_or(&f.what)
        .to_string()
}

fn report(rows: &[Row], total: Duration) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "{MARK}\n\n## Generated audit data\n");
    let _ = writeln!(
        s,
        "Produced by `crates/final-forge/tests/suite/tui_audit.rs` (the whole audit took {:.1} s). Sizes are columns x rows; a cell is 8 x 24 logical px.\n",
        total.as_secs_f32()
    );
    let _ = writeln!(s, "### Findings by kind and size (all actions together)\n");
    let _ = writeln!(s, "| kind | 80x24 | 120x36 | 160x48 |\n|---|---|---|---|");
    let kinds: std::collections::BTreeSet<&str> = rows
        .iter()
        .flat_map(|r| r.findings.iter().map(kind))
        .collect();
    for k in &kinds {
        let n = |size| {
            rows.iter()
                .filter(|r| r.size == size)
                .flat_map(|r| &r.findings)
                .filter(|f| kind(f) == *k)
                .count()
        };
        let _ = writeln!(
            s,
            "| {k} | {} | {} | {} |",
            n(SIZES[0]),
            n(SIZES[1]),
            n(SIZES[2])
        );
    }
    let _ = writeln!(
        s,
        "\n### Distinct findings (shape; number of action-and-size screens it appears on)\n"
    );
    let mut shapes: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows {
        let mut here: Vec<String> = r.findings.iter().map(shape).collect();
        here.sort();
        here.dedup();
        here.into_iter()
            .for_each(|h| *shapes.entry(h).or_default() += 1);
    }
    let mut shapes: Vec<_> = shapes.into_iter().collect();
    shapes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (what, n) in &shapes {
        let _ = writeln!(s, "- {n} x {what}");
    }
    let _ = writeln!(s, "\n### Per action: findings per size\n");
    let _ = writeln!(
        s,
        "| action | route | 80x24 | 120x36 | 160x48 |\n|---|---|---|---|---|"
    );
    for a in rows.iter().filter(|r| r.size == SIZES[0]) {
        let cell = |size| {
            rows.iter()
                .find(|r| r.size == size && r.action == a.action)
                .map_or("-".into(), |r| r.findings.len().to_string())
        };
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} |",
            a.action,
            a.route,
            cell(SIZES[0]),
            cell(SIZES[1]),
            cell(SIZES[2])
        );
    }
    let _ = writeln!(
        s,
        "\n### Screens (top 15 rows after the action; for a menu or dialog, the frame it showed)\n"
    );
    let shown = |a: &str| {
        !a.starts_with("show pane ")
            || ["(output)", "(messages)", "(terminal)", "(git)"]
                .iter()
                .any(|p| a.contains(p))
    };
    for r in rows.iter().filter(|r| shown(&r.action)) {
        let _ = writeln!(
            s,
            "#### {} at {}x{} ({} findings)\n\n```",
            r.action,
            r.size.0,
            r.size.1,
            r.findings.len()
        );
        r.top.iter().for_each(|l| {
            let _ = writeln!(s, "{}", l.trim_end());
        });
        let _ = writeln!(s, "```\n");
    }
    let _ = writeln!(s, "### Actions that left the screen unchanged\n");
    for r in rows
        .iter()
        .filter(|r| r.findings.iter().any(|f| kind(f) == "no-effect"))
    {
        let _ = writeln!(s, "- {} at {}x{}", r.action, r.size.0, r.size.1);
    }
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "### Every finding on the boot, project and Options screens\n"
    );
    for r in rows.iter().filter(|r| {
        r.action == "boot"
            || r.action == "open Options"
            || r.action.starts_with("open the sample project")
    }) {
        let _ = writeln!(s, "#### {} at {}x{}\n", r.action, r.size.0, r.size.1);
        r.findings.iter().for_each(|f| {
            let _ = writeln!(s, "- {}", f.what);
        });
        let _ = writeln!(s);
    }
    let _ = writeln!(s, "### Complete screens\n");
    let whole = |a: &str| {
        [
            "open the sample project",
            "open Options",
            "open the command palette",
            "start a build",
            "show pane Terminal",
        ]
        .iter()
        .any(|p| a.starts_with(p))
    };
    for r in rows
        .iter()
        .filter(|r| whole(&r.action) && r.size != SIZES[1])
    {
        let _ = writeln!(s, "#### {} at {}x{}\n\n```", r.action, r.size.0, r.size.1);
        r.full.lines().for_each(|l| {
            let _ = writeln!(s, "{}", l.trim_end());
        });
        let _ = writeln!(s, "```\n");
    }
    s
}

/// Writes the report: into docs/reports/tui-baseline.md only with `FF_WRITE_TUI_BASELINE=1`, else into the temp
/// directory (a run of all ignored tests must not change the repository).
fn write_report(text: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reports/tui-baseline.md");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let path = if std::env::var("FF_WRITE_TUI_BASELINE").as_deref() == Ok("1") {
        path
    } else {
        // A folder of this run's own: two runs at once must not write one file.
        let dir = std::env::temp_dir().join(format!("tui-baseline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("tui-baseline.md")
    };
    let head = old.split(MARK).next().unwrap_or("");
    // The machine's own paths stay out of the committed report.
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let home = std::env::var("HOME").unwrap_or_default();
    let text = text
        .replace(&repo.display().to_string(), "<repo>")
        .replace(&home, "~");
    std::fs::write(&path, format!("{head}{text}")).unwrap();
    println!("wrote {}", path.display());
}

/// A step that never returns would hang the suite: the process ends instead, naming the step.  Dropping the guard
/// (the test finished) cancels it; only the timeout ends the process.
struct Watchdog {
    done: std::sync::mpsc::Sender<()>,
    step: Arc<Mutex<String>>,
}

impl Watchdog {
    fn start(limit: Duration) -> Watchdog {
        let (done, rx) = std::sync::mpsc::channel();
        let step = Arc::new(Mutex::new(String::new()));
        let seen = step.clone();
        std::thread::spawn(move || {
            if rx.recv_timeout(limit) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                eprintln!(
                    "tui audit: step \"{}\" still running after {limit:?}; ending the process",
                    seen.lock().map(|s| s.clone()).unwrap_or_default()
                );
                std::process::exit(3);
            }
        });
        Watchdog { done, step }
    }
    fn at(&self, step: &str) {
        eprintln!("[tui audit] {step}");
        if let Ok(mut s) = self.step.lock() {
            *s = step.to_string();
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        let _ = self.done.send(());
    }
}

/// One size through the whole action sequence.  Findings never fail the test; the 80x24 boot must not panic
/// (Review Focus 1) and every size must have drawn something at boot.
fn audit_size(size: (usize, usize)) -> Vec<Row> {
    let rows = run_size(size);
    let boot = &rows[0];
    assert!(
        ink(&boot.full) > 100,
        "{size:?} boot screen is blank:\n{}",
        boot.full
    );
    if size == (80, 24) {
        let panics: Vec<&str> = boot
            .findings
            .iter()
            .filter(|f| kind(f) == "panic")
            .map(|f| f.what.as_str())
            .collect();
        assert!(panics.is_empty(), "80x24 boot panicked: {panics:?}");
    }
    rows
}

#[test]
fn the_ide_draws_its_boot_screen_and_does_not_panic_at_80x24() {
    audit_size((80, 24));
}

#[test]
fn the_ide_draws_its_boot_screen_at_120x36() {
    audit_size((120, 36));
}

#[test]
fn the_ide_draws_its_boot_screen_at_160x48() {
    audit_size((160, 48));
}

/// Writes the report from one run of all three sizes, in turn (the default run is the three parallel tests above):
/// `FF_WRITE_TUI_BASELINE=1 cargo nextest run -p final-forge --features tui --test suite --run-ignored only
/// tui_audit::write_baseline_report` writes docs/reports/tui-baseline.md; without the variable it goes to the temp
/// directory.
#[test]
#[ignore = "tool: writes the TUI baseline report (docs/reports/tui-baseline.md with FF_WRITE_TUI_BASELINE=1)"]
fn write_baseline_report() {
    let started = Instant::now();
    let rows: Vec<Row> = SIZES.iter().flat_map(|s| audit_size(*s)).collect();
    write_report(&report(&rows, started.elapsed()));
}

#[test]
fn audit_survives_a_tiny_resize() {
    let (mut app, _ide, term) = boot_headless(160, 48);
    app.process_messages();
    term.resize(20, 5);
    app.process_messages();
    app.sync();
    assert!(audit(&app, &term).iter().all(|f| f.size == (20, 5)));
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect::new(l, t, r, b)
}

#[test]
fn outside_check_sees_a_control_wider_than_the_screen() {
    let (w, h) = (80 * CELL_W, 24 * CELL_H);
    assert_eq!(off_screen(rect(0, 0, w + 8, 48), w, h), Some(false));
    assert_eq!(off_screen(rect(w, 0, w + 64, 24), w, h), Some(true));
    assert_eq!(off_screen(rect(-8, 0, 40, 24), w, h), Some(false));
    assert_eq!(off_screen(rect(0, 0, w, h), w, h), None);
    assert_eq!(off_screen(rect(8, 24, 100, 100), w, h), None);
}

#[test]
fn small_check_sees_a_two_row_pane_but_not_a_status_strip() {
    assert!(too_small(55, 2));
    assert!(too_small(2, 10));
    assert!(!too_small(55, 3));
    assert!(!too_small(80, 1), "a one-row strip is a bar");
    assert!(too_small(10, 1), "a short one-row control is not a strip");
    assert_eq!(cells(24, CELL_H), 1);
    assert_eq!(cells(48, CELL_H), 2);
    assert_eq!(cells(49, CELL_H), 3);
}

#[test]
fn empty_center_check_tells_a_blank_screen_from_one_with_text_in_the_middle() {
    let (cols, rows) = (40, 12);
    let blank = vec![" ".repeat(cols); rows];
    assert!(center_is_empty(&blank, cols, rows));
    let mut edge = blank.clone();
    edge[0] = format!("File Edit{}", " ".repeat(cols - 9));
    edge[rows - 1] = "x".repeat(cols);
    edge[5] = format!("{}text", " ".repeat(2));
    assert!(
        center_is_empty(&edge, cols, rows),
        "text at the edges or left of the center does not count"
    );
    let mut middle = blank;
    middle[6] = format!("{}hello{}", " ".repeat(15), " ".repeat(20));
    assert!(!center_is_empty(&middle, cols, rows));
}

#[test]
fn menu_check_tells_shown_cut_and_missing_captions() {
    let bar = "  File  Edit  View  Search  Refactor  Run  Debug  Test  Project  Git  Model  Com";
    assert_eq!(menu_state(bar, "Edit"), MenuState::Shown);
    assert_eq!(menu_state(bar, "Component"), MenuState::Partial);
    assert_eq!(menu_state(bar, "Help"), MenuState::Missing);
    assert_eq!(menu_state("", "File"), MenuState::Missing);
}
