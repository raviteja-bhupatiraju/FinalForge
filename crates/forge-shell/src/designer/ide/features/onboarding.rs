//! First run and in-IDE help (`crate::onboarding` has the logic):
//!
//! * **Help > Check Environment** (`Onboarding.CheckEnvironment`): a dialog
//!   with every tool the IDE works with (rustc, cargo, rust-analyzer, Nim,
//!   Zig, Python, Craw, git, Docker, ssh), found or missing, and a wrench
//!   button on each one that can be fixed (an install recipe after the
//!   commands are shown, or the download page).  The report can be copied.
//! * **Help > Product Tour** and **Help > Sample Database Walkthrough**:
//!   guided tours.  A small window with Back, Next and Stop icon buttons
//!   moves from one part of the IDE to the next and a frame marks the part
//!   it talks about.  They can be played again at any time.
//! * **Getting Started** checklist: the first steps, ticked by doing them
//!   (opening a project, building, the tour, F1...), shown on the Start
//!   page; its progress is the feature setting `onboarding.done`.
//! * **Help > Search Help...** (`Help.Search`, in `help.rs`) searches the full text of the built help
//!   (`assets/search-index.js`) in a list of its own and opens the page.
//! * **Help > Print Keyboard Shortcuts**: the cheat sheet made from the
//!   live key mappings, opened in the browser with its print dialog.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::*;
use crate::discover::help::{self as h, Topic};
use crate::lang::install;
use crate::onboarding::checklist::{self, Action, Progress, cmd};
use crate::onboarding::doctor::{self, Finding, Fix, State};
use crate::onboarding::guided::{self, Run, Target, Tour};
use crate::onboarding::helpindex::FullText;
use ccl::stdctrls::{Label, ListBox};

thread_local! {
    /// The last environment check (the dialog's rows, the report).
    static LAST_CHECK: RefCell<Vec<Finding>> = const { RefCell::new(Vec::new()) };
    /// The tour window and the frame panels now on the screen, kept outside the feature so Stop
    /// can take them away even when the IDE or the feature is busy (a click is never lost).
    static LIVE: RefCell<(Option<ComponentId>, Vec<ComponentId>)> = const { RefCell::new((None, Vec::new())) };
    /// Stop was asked and the feature has not yet seen it.
    static STOP_ASKED: Cell<bool> = const { Cell::new(false) };
}

/// Stop, from the button, the close box or a key: the tour's window and frame go at once; the
/// feature's state follows through its command, or at its next idle when the IDE is busy (the
/// command used to be dropped silently then, and the tour stayed).
pub fn ask_stop(app: &mut App, ide: ComponentId) {
    STOP_ASKED.with(|c| c.set(true));
    teardown_live(app);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd::TOUR_STOP)))
    });
}

/// Hides and destroys what [`LIVE`] names.
pub fn teardown_live(app: &mut App) {
    let (form, frame) = LIVE.with(|l| std::mem::take(&mut *l.borrow_mut()));
    for f in frame {
        if app.exists(f) {
            app.destroy(f);
        }
    }
    if let Some(form) = form.filter(|f| app.exists(*f)) {
        if let Some(f) = app.get_mut::<Form>(form) {
            f.form.ctl.set_visible(false);
        }
        app.defer_until_back(form, move |app| {
            if app.exists(form) {
                app.destroy(form);
            }
        });
    }
}

#[derive(Default)]
pub struct OnboardingFeature {
    run: Option<Run>,
    /// The tour window and its labels.
    window: Option<TourWindow>,
    /// The frame around the target: four thin panels.
    frame: Vec<ComponentId>,
    /// The tours started (tests).
    pub started: Vec<&'static str>,
    /// Windows made so far: component names are unique per window.
    serial: u32,
}

#[derive(Clone)]
struct TourWindow {
    form: ComponentId,
    counter: ComponentId,
    title: ComponentId,
    text: ComponentId,
    /// What went wrong when the step's command failed (empty otherwise).
    note: ComponentId,
    bar: crate::designer::ide::iconbar::IconBar,
}

impl IdeFeature for OnboardingFeature {
    fn id(&self) -> &'static str {
        "onboarding"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(cmd::CHECK_ENVIRONMENT, "Check &Environment...")
                .menu("&Help")
                .group(15),
            CommandSpec::new(cmd::PRODUCT_TOUR, "&Product Tour")
                .menu("&Help")
                .group(15),
            CommandSpec::new(cmd::SAMPLE_DB_TOUR, "Sample &Database Walkthrough")
                .menu("&Help")
                .group(15),
            CommandSpec::new(cmd::CHECKLIST, "Getting Started &Checklist")
                .menu("&Help")
                .group(15),
            CommandSpec::new(cmd::PRINT_KEYS, "&Print Keyboard Shortcuts")
                .menu("&Help")
                .group(20),
            CommandSpec::new(cmd::TOUR_NEXT, "Tour: Next Step"),
            CommandSpec::new(cmd::TOUR_BACK, "Tour: Previous Step"),
            CommandSpec::new(cmd::TOUR_STOP, "Tour: Stop"),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        match id {
            cmd::CHECK_ENVIRONMENT => {
                ide.onboarding_mark(app, "environment");
                ide.environment_dialog(app);
            }
            cmd::PRODUCT_TOUR => self.start(ide, app, &guided::PRODUCT),
            cmd::SAMPLE_DB_TOUR => self.start(ide, app, &guided::HARBOR_FOODS),
            cmd::CHECKLIST => ide.execute(app, IdeCommand::Ext(ExtCommand(super::welcome::SHOW))),
            cmd::PRINT_KEYS => ide.open_keyboard_reference_with(app, true),
            cmd::TOUR_NEXT => self.step(ide, app, true),
            cmd::TOUR_BACK => self.step(ide, app, false),
            cmd::TOUR_STOP => self.stop(ide, app, false),
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(root) | IdeEvent::ActiveRootChanged(root) => {
                ide.onboarding_mark(app, "project");
                if crate::lang::tours::load(root).is_some() {
                    ide.onboarding_mark(app, "lesson");
                }
            }
            IdeEvent::BuildFinished { success: true } => ide.onboarding_mark(app, "run"),
            IdeEvent::Shutdown => self.remove_ui(app),
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        // A Stop that arrived while the IDE or this feature was busy.
        if STOP_ASKED.with(|c| c.get()) {
            self.stop(ide, app, false);
        }
    }
}

// ---- the tours ----------------------------------------------------------------------

impl OnboardingFeature {
    fn start(&mut self, ide: &mut Ide, app: &mut App, tour: &'static Tour) {
        self.started.push(tour.id);
        STOP_ASKED.with(|c| c.set(false));
        self.remove_ui(app);
        self.run = Some(Run::start(tour));
        self.show_step(ide, app);
    }

    fn step(&mut self, ide: &mut Ide, app: &mut App, forward: bool) {
        if STOP_ASKED.with(|c| c.get()) {
            self.stop(ide, app, false);
            return;
        }
        let Some(run) = self.run.as_mut() else { return };
        let moved = if forward { run.forward() } else { run.back() };
        if !moved && forward {
            // Past the last step: the tour is over.
            self.stop(ide, app, true);
            return;
        }
        self.show_step(ide, app);
    }

    /// Ends the tour; `finished` when it was played to its last step.
    fn stop(&mut self, ide: &mut Ide, app: &mut App, finished: bool) {
        STOP_ASKED.with(|c| c.set(false));
        // Even with no run left (a second Stop, a stale window) whatever is on the screen goes.
        let run = self.run.take();
        self.remove_ui(app);
        let Some(run) = run else { return };
        if finished {
            ide.onboarding_mark(app, run.tour.ticks);
            ide.set_status(
                app,
                format!(
                    "{} finished. Help > {} plays it again.",
                    run.tour.title,
                    if run.tour.id == "product" {
                        "Product Tour"
                    } else {
                        "Sample Database Walkthrough"
                    }
                ),
            );
        } else {
            ide.set_status(app, format!("{} stopped.", run.tour.title));
        }
    }

    fn remove_ui(&mut self, app: &mut App) {
        for f in self.frame.drain(..) {
            if app.exists(f) {
                app.destroy(f);
            }
        }
        self.drop_window(app);
        teardown_live(app);
    }

    /// Takes the tour window away: hidden now, destroyed once the event
    /// that asked (a click on one of its own buttons) is over.
    fn drop_window(&mut self, app: &mut App) {
        let Some(w) = self.window.take().filter(|w| app.exists(w.form)) else {
            return;
        };
        let form = w.form;
        if let Some(f) = app.get_mut::<Form>(form) {
            f.form.ctl.set_visible(false);
        }
        app.defer_until_back(form, move |app| {
            if app.exists(form) {
                app.destroy(form);
            }
        });
    }

    /// `id`'s rectangle in the IDE form's coordinates.
    fn form_rect(app: &App, id: ComponentId) -> Option<Rect> {
        let c = app.control(id)?;
        let b = c.ctl().bounds();
        if b.width() < 4 || b.height() < 4 {
            return None;
        }
        let parent = c.ctl().parent()?;
        let tl = app.client_to_form(parent, b.top_left());
        Some(Rect::bounds(tl.x, tl.y, b.width(), b.height()))
    }

    /// The control a target is, if the window has it now.
    fn control_of(ide: &Ide, app: &App, t: Target) -> Option<ComponentId> {
        let button = |cmd: IdeCommand| {
            ide.tool_buttons
                .iter()
                .find(|(c, _, _)| *c == cmd)
                .map(|(_, id, _)| *id)
        };
        match t {
            Target::Menu | Target::None => None,
            Target::Toolbar => ide.toolbar.map(|c| c.id()),
            Target::Palette => ide.palette.map(|c| c.id()),
            Target::Structure => ide.structure.map(|c| c.id()),
            Target::Inspector => ide.inspector_pages.map(|c| c.id()),
            Target::Editor => ide.editor_pages.map(|c| c.id()),
            Target::Designer => ide.design_scroll.map(|c| c.id()),
            Target::Messages => ide.bottom_pages.map(|c| c.id()),
            Target::StatusBar => ide.status.map(|c| c.id()),
            Target::Page(id) => {
                let sheet = ide.page(id)?.id();
                // A tab page is as big as its page control.
                app.control(sheet)
                    .and_then(|c| c.ctl().parent())
                    .or(Some(sheet))
            }
            Target::Run => button(IdeCommand::RunApp),
            Target::Stop => button(IdeCommand::ProgramReset),
        }
    }

    fn show_step(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(run) = self.run else { return };
        if STOP_ASKED.with(|c| c.get()) {
            self.stop(ide, app, false);
            return;
        }
        let step = run.step();
        if let Target::Page(id) = step.target {
            ide.show_page(app, id);
        }
        app.sync();
        let me = ide.component_id();
        let control = Self::control_of(ide, app, step.target);
        let local = control.and_then(|c| Self::form_rect(app, c));
        // On the screen: the IDE window's place plus the control's in it.  (`notifier::screen_rect_of`
        // needs the IDE form in the app, and it is taken while a command runs.)
        // The window system's origin of the client area (below the title and menu bars); the form's
        // bounds when it cannot say.
        let origin = app
            .native_client_origin(me)
            .unwrap_or_else(|| ide.form.ctl.bounds().top_left());
        let screen =
            local.map(|r| Rect::bounds(r.left + origin.x, r.top + origin.y, r.width(), r.height()));
        // The frame.
        for f in self.frame.drain(..) {
            if app.exists(f) {
                app.destroy(f);
            }
        }
        if let Some(r) = local {
            const W: i32 = 3;
            for (l, t, w, h) in [
                (r.left, r.top, r.width(), W),
                (r.left, r.bottom - W, r.width(), W),
                (r.left, r.top, W, r.height()),
                (r.right - W, r.top, W, r.height()),
            ] {
                let p = app.create_control::<Panel>(Some(me), me);
                let panel = &mut app[p];
                panel.bevel_outer = BevelKind::None;
                panel.ctl.set_caption("");
                panel.ctl.set_bounds(l, t, w, h);
                panel.ctl.set_color(Color::ACCENT);
                self.frame.push(p.id());
            }
        }
        // The window: a new one at each step (a window that is shown does
        // not follow a change of its bounds here), the old one goes.
        LIVE.with(|l| l.borrow_mut().1 = self.frame.clone());
        self.drop_window(app);
        self.serial += 1;
        let w = Self::make_window(app, me, self.serial);
        self.window = Some(w.clone());
        LIVE.with(|l| l.borrow_mut().0 = Some(w.form));
        let set = |app: &mut App, id: ComponentId, text: String| {
            if let Some(l) = app.get_mut::<Label>(id) {
                l.set_caption(text);
            }
        };
        // The tour's own strings (`tour|...` in the catalogs), not what the walk would make of a
        // title such as "Run": the labels are the code's to translate.
        for l in [w.counter, w.title, w.text, w.note] {
            crate::l10n::mark_own(l);
        }
        let counter = crate::l10n::tr_own_args(
            "Step {n} of {total}",
            &[
                ("n", (run.index + 1).to_string()),
                ("total", run.tour.steps.len().to_string()),
            ],
        );
        let (tour_title, step_title, step_text) = (
            crate::l10n::tr_own(run.tour.title),
            crate::l10n::tr_own(step.title),
            crate::l10n::tr_own(step.text),
        );
        set(app, w.counter, format!("{tour_title}  -  {counter}"));
        set(app, w.title, step_title.clone());
        set(app, w.text, step_text.clone());
        w.bar.set_enabled(app, "back", !run.is_first());
        if run.is_last() {
            w.bar
                .retarget(app, "next", "check", "Finish", "", "End the tour");
        } else {
            w.bar.retarget(
                app,
                "next",
                "chevron-right",
                "Next",
                "",
                "Go to the next step",
            );
        }
        let (fw, fh) = (TOUR_W, TOUR_H);
        // At a UI size above 100% the window is scaled once it is shown: place the size it will have,
        // or it hangs off the screen's right and bottom edges (Back / Next out of reach).
        let at = Self::place(
            app,
            crate::a11y::scale::px(fw),
            crate::a11y::scale::px(fh),
            screen,
        );
        if let Some(f) = app.get_mut::<Form>(w.form) {
            f.form.ctl.set_bounds(at.x, at.y, fw, fh);
            f.form.ctl.set_visible(true);
        }
        app.show_form(w.form);
        ide.set_status(app, format!("{tour_title}: {step_title}"));
        // What the step does comes after the window is up; a failure is told in the step (and the
        // status line), never in a dialog that holds the window back.
        if let Some(c) = step.run {
            let failed = super::quietly(|| ide.execute(app, IdeCommand::Ext(ExtCommand(c))));
            if let Some(why) = failed {
                set(app, w.note, crate::l10n::tr(&why));
                ide.set_status(app, why);
            }
        }
    }

    /// Where the tour window goes: beside the target, not over it.
    fn place(app: &App, w: i32, h: i32, target: Option<Rect>) -> Point {
        // The monitor the target is on (the first one when it is on none or there is no target): a
        // window put on another monitor than the IDE's is out of the user's sight.
        let areas = app.work_areas();
        let work = target
            .and_then(|t| {
                areas.iter().copied().find(|a| {
                    (t.left + t.right) / 2 >= a.left
                        && (t.left + t.right) / 2 < a.right
                        && (t.top + t.bottom) / 2 >= a.top
                        && (t.top + t.bottom) / 2 < a.bottom
                })
            })
            .or_else(|| areas.first().copied())
            .unwrap_or(Rect::bounds(0, 0, 1280, 800));
        place_in(work, w, h, target)
    }
}

/// [`OnboardingFeature::place`] on work area `work`: a `w` x `h` window beside `target` (screen
/// coordinates), never over it when the screen has room.
pub fn place_in(work: Rect, w: i32, h: i32, target: Option<Rect>) -> Point {
    {
        let clamp = |x: i32, y: i32| {
            Point::new(
                x.clamp(work.left, (work.right - w).max(work.left)),
                y.clamp(work.top, (work.bottom - h).max(work.top)),
            )
        };
        let Some(t) = target else {
            // Nothing to point at: the upper middle of the screen, under the menu.
            return clamp(work.left + (work.right - work.left - w) / 2, work.top + 90);
        };
        let gap = 12;
        // How much of the target a window at `p` would cover.
        let overlap = |p: Point| {
            let (w0, h0) = (
                (p.x + w).min(t.right) - p.x.max(t.left),
                (p.y + h).min(t.bottom) - p.y.max(t.top),
            );
            if w0 > 0 && h0 > 0 {
                i64::from(w0) * i64::from(h0)
            } else {
                0
            }
        };
        let candidates = [
            clamp(t.left, t.bottom + gap),
            clamp(t.left, t.top - h - gap),
            clamp(t.right + gap, t.top),
            clamp(t.left - w - gap, t.top),
            clamp(work.right - w - 20, work.bottom - h - 60),
            clamp(work.left + 20, work.bottom - h - 60),
            clamp(work.right - w - 20, work.top + 90),
            clamp(work.left + 20, work.top + 90),
        ];
        // The first place that leaves the target uncovered; else the one that covers least.
        candidates
            .into_iter()
            .min_by_key(|p| (overlap(*p) > 0, overlap(*p)))
            .unwrap_or(candidates[4])
    }
}

impl OnboardingFeature {
    fn make_window(app: &mut App, ide: ComponentId, serial: u32) -> TourWindow {
        let f = app.create_form::<Form>();
        let me = f.id();
        {
            let form = &mut app[f];
            form.form.set_caption("Tour");
            form.form.ctl.set_size(TOUR_W, TOUR_H);
            form.form.set_border_style(FormBorderStyle::ToolWindow);
            form.form.set_form_style(FormStyle::StayOnTop);
            form.form.set_position(Position::Designed);
        }
        let label = |app: &mut App, x: i32, y: i32, w: i32, h: i32, font: Font| {
            let l = app.create_control::<Label>(Some(me), me);
            let lab = &mut app[l];
            lab.ctl.set_auto_size(false);
            lab.set_word_wrap(true);
            lab.set_show_accel_char(false);
            lab.ctl.set_bounds(x, y, w, h);
            lab.ctl.set_font(font);
            l.id()
        };
        let counter = label(
            app,
            14,
            8,
            TOUR_W - 28,
            16,
            Font {
                size: 8,
                color: Color::GRAY_TEXT,
                ..Font::default()
            },
        );
        let title = label(
            app,
            14,
            28,
            TOUR_W - 28,
            22,
            Font {
                size: 12,
                ..Font::default().with_style(FontStyle::Bold)
            },
        );
        let text = label(app, 14, 56, TOUR_W - 28, 88, Font::default());
        let note = label(
            app,
            14,
            148,
            TOUR_W - 28,
            32,
            Font {
                size: 8,
                color: Color::Rgb(160, 40, 40),
                ..Font::default()
            },
        );
        let bar = crate::designer::ide::iconbar::icon_bar(
            app,
            ide,
            me,
            &format!("Tour{serial}"),
            vec![
                crate::designer::ide::iconbar::tool(
                    "back",
                    "chevron-left",
                    "Back",
                    "",
                    "Go to the previous step",
                )
                .cmd(cmd::TOUR_BACK),
                crate::designer::ide::iconbar::tool(
                    "next",
                    "chevron-right",
                    "Next",
                    "",
                    "Go to the next step",
                )
                .cmd(cmd::TOUR_NEXT)
                .reserve("Finish"),
                crate::designer::ide::iconbar::SEP,
                crate::designer::ide::iconbar::tool(
                    "stop",
                    "x",
                    "Stop",
                    "Esc, Alt+S",
                    "Stop the tour",
                )
                .cmd(cmd::TOUR_STOP),
            ],
        );
        bar.place(
            app,
            Rect::bounds(
                10,
                TOUR_H - 64,
                bar.width + 8,
                crate::designer::ide::iconbar::HEIGHT,
            ),
        );
        // Stop never goes through the IDE's busy check: see `ask_stop`.
        bar.on(app, "stop", move |app| ask_stop(app, ide));
        // The close box stops the tour too.
        app[f].form.on_close.add(move |app, _, a| {
            a.action = CloseAction::Hide;
            ask_stop(app, ide);
        });
        // Esc and Alt+S stop it, whichever control of the window has the focus.
        app[f].form.set_key_preview(true);
        app[f].on_key_down.set(move |app, _, a| {
            let Some(key) = a.key else { return };
            if key == VirtualKey::ESCAPE
                || (key == VirtualKey::from_char('S') && a.shift.contains(ShiftKey::Alt))
            {
                a.key = None;
                ask_stop(app, ide);
            }
        });
        TourWindow {
            form: me,
            counter,
            title,
            text,
            note,
            bar,
        }
    }
}

const TOUR_W: i32 = 400;
const TOUR_H: i32 = 245;

// ---- the checklist ---------------------------------------------------------------------

impl Ide {
    /// The Getting Started ticks.
    pub fn onboarding_progress(&self) -> Progress {
        Progress::parse(self.feature_setting(checklist::SETTING).unwrap_or(""))
    }

    /// Ticks Getting Started item `key` (once).
    pub fn onboarding_mark(&mut self, app: &mut App, key: &str) {
        let mut p = self.onboarding_progress();
        if !p.mark(key) {
            return;
        }
        self.settings
            .features
            .set(checklist::SETTING, p.to_setting());
        if self.settings_file.is_some() {
            self.save_settings(app);
        }
        if p.complete() {
            self.set_status(
                app,
                "Getting Started: all done. Help > Getting Started Checklist shows it again.",
            );
        }
        self.refresh_start_page(app);
    }

    /// What a Getting Started card does.
    pub fn onboarding_do(&mut self, app: &mut App, key: &str) {
        let Some(item) = checklist::ITEMS.iter().find(|i| i.key == key) else {
            return;
        };
        match item.action {
            Action::NewProject => self.execute(app, IdeCommand::NewItems),
            Action::OpenProject => self.execute(app, IdeCommand::OpenProject),
            Action::Ext(id) => {
                self.execute(app, IdeCommand::Ext(ExtCommand(id)));
                if id == super::setup::SET_UP {
                    self.onboarding_mark(app, "toolchains");
                }
            }
            Action::Options(page) => {
                self.show_options(app, page);
                self.onboarding_mark(app, "keys");
            }
            Action::Run => self.execute(app, IdeCommand::RunApp),
        }
    }
}

// ---- the environment check -------------------------------------------------------------

/// How the environment dialog ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Again,
    Fix(usize),
    Languages,
}

/// Finds the programs as the IDE does.
struct SystemEnv {
    /// Tools > Options > Languages: `(language id, configured toolchain)`.
    configured: Vec<(&'static str, String)>,
}

impl doctor::Env for SystemEnv {
    fn locate(&self, spec: &doctor::Spec) -> Option<PathBuf> {
        let language = match spec.id {
            "cargo" => Some("rust"),
            "nim" => Some("nim"),
            "zig" => Some("zig"),
            "python" => Some("python"),
            "craw" => Some("craw"),
            "go" => Some("go"),
            _ => None,
        };
        if let Some(l) = language
            .and_then(crate::lang::by_id)
            .and_then(|l| l.toolchain().map(|t| (l.id(), t)))
        {
            let configured = self
                .configured
                .iter()
                .find(|(id, _)| *id == l.0)
                .map(|(_, c)| c.as_str())
                .unwrap_or("");
            // Python's toolchain is the interpreter; the others are the program of the spec.
            // Python's toolchain is uv or Pixi when no interpreter is set: the check wants the interpreter.
            let wanted = if spec.id == "python" {
                !configured.is_empty()
            } else {
                l.1.program() == spec.programs[0]
            };
            if wanted && let Some(p) = l.1.locate(configured) {
                return Some(p);
            }
        }
        if spec.id == "rust-analyzer"
            && let Some(p) = crate::lsp::rust_analyzer_path()
        {
            return Some(p);
        }
        for l in crate::lang::all() {
            let configured = self
                .configured
                .iter()
                .find(|(id, _)| *id == l.id())
                .map(|(_, c)| c.as_str())
                .unwrap_or("");
            if let Some(p) = l.extra_tool(spec.id, configured) {
                return Some(p);
            }
            if l.is_library_tool(spec.id) {
                return None;
            }
        }
        spec.programs
            .iter()
            .find_map(|p| install::resolve_program(p))
    }

    fn version(&self, spec: &doctor::Spec, path: &Path) -> Option<String> {
        // A library, not a program: nothing to run for its version.
        if crate::lang::all()
            .iter()
            .any(|l| l.is_library_tool(spec.id))
        {
            return Some("found".to_string());
        }
        crate::lang::program_version(path, spec.version_args)
    }

    fn problem(&self, spec: &doctor::Spec, path: &Path) -> Option<String> {
        match spec.id {
            // rustup's proxy exists even when the component is not installed.
            "rust-analyzer" => crate::designer::toolchain::analyzer_problem(path)
                .map(|_| "rustup does not have the component installed".to_string()),
            "nim" if !crate::lang::nim_cc::available() => {
                Some("Nim found no C compiler to build with".to_string())
            }
            _ => None,
        }
    }
}

impl Ide {
    /// Help > Check Environment.
    pub fn environment_dialog(&mut self, app: &mut App) {
        loop {
            match self.environment_dialog_once(app) {
                Some(Outcome::Again) => continue,
                Some(Outcome::Fix(i)) => {
                    let Some(f) = LAST_CHECK.with(|l| l.borrow().get(i).cloned()) else {
                        return;
                    };
                    self.fix_finding(app, &f);
                    return;
                }
                Some(Outcome::Languages) => {
                    self.execute(app, IdeCommand::Ext(ExtCommand(super::setup::SET_UP)));
                    return;
                }
                None => return,
            }
        }
    }

    /// Runs the fix of a finding: an install after the commands are shown, or the download page.
    pub fn fix_finding(&mut self, app: &mut App, f: &Finding) {
        match f.fix() {
            Fix::Recipe(key) => {
                if !self.install_recipe(
                    app,
                    key,
                    &format!(
                        "{} is {}.",
                        f.spec.name,
                        if matches!(f.state, State::Broken { .. }) {
                            "not working"
                        } else {
                            "not installed"
                        }
                    ),
                    None,
                ) {
                    self.set_status(app, f.spec.hint);
                }
            }
            Fix::Page(url) => {
                if std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none() {
                    ccl::utils::open_url(url);
                }
                self.set_status(app, format!("{} Opened {url}", f.spec.hint));
            }
            Fix::None => self.set_status(app, f.spec.hint),
        }
    }

    /// One showing of the dialog: how it ended (`None`: closed).
    pub fn environment_dialog_once(&mut self, app: &mut App) -> Option<Outcome> {
        use crate::designer::ide::iconbar;
        LAST_CHECK.with(|l| l.borrow_mut().clear());
        let rows = doctor::SPECS.len();
        let row_h = 46;
        let f = app.create_form::<Form>();
        let me = f.id();
        {
            let form = &mut app[f];
            form.form.set_caption("Check Environment");
            form.form.ctl.set_size(700, 110 + rows as i32 * row_h + 50);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let ide_id = self.component_id();
        let chosen: Rc<Cell<Option<Outcome>>> = Rc::new(Cell::new(None));
        let summary = app.create_control::<Label>(Some(me), me);
        app[summary].ctl.set_auto_size(false);
        app[summary].ctl.set_bounds(14, 44, 660, 20);
        app[summary].set_caption("Checking the tools...");
        app[summary]
            .ctl
            .set_font(Font::default().with_style(FontStyle::Bold));
        // The icon bar: check again, copy the report, set up languages, help.
        let bar = iconbar::icon_bar(
            app,
            ide_id,
            me,
            "EnvCheck",
            vec![
                iconbar::tool(
                    "again",
                    "refresh-cw",
                    "Check Again",
                    "",
                    "Look for the tools again (after installing one)",
                ),
                iconbar::tool(
                    "copy",
                    "copy",
                    "Copy Report",
                    "",
                    "Copy the result as text, to paste in an issue report",
                ),
                iconbar::SEP,
                iconbar::tool(
                    "languages",
                    "wrench",
                    "Set Up Languages",
                    "",
                    "Tools > Set Up Languages: install the build tools and language servers",
                ),
                iconbar::tool(
                    "help",
                    "circle-question-mark",
                    "Help",
                    "F1",
                    "Open the troubleshooting chapter of the help",
                ),
            ],
        );
        bar.place(app, Rect::bounds(10, 8, 700 - 20, iconbar::HEIGHT));
        {
            let c1 = chosen.clone();
            bar.on(app, "again", move |app| {
                c1.set(Some(Outcome::Again));
                app[f].set_modal_result(ModalResult::Retry);
            });
            bar.on(app, "copy", move |app| {
                // FEATB-30: before the worker has answered there is no report yet.
                let text = LAST_CHECK.with(|l| {
                    if l.borrow().is_empty() {
                        "The check is still running.".to_string()
                    } else {
                        doctor::report_text(&l.borrow())
                    }
                });
                app.set_clipboard_text(&text);
            });
            let c2 = chosen.clone();
            bar.on(app, "languages", move |app| {
                c2.set(Some(Outcome::Languages));
                app[f].set_modal_result(ModalResult::Cancel);
            });
            // The IDE is busy showing this dialog: the help is opened without it.
            bar.on(app, "help", move |_| {
                super::help::open_dialog_help("Check Environment")
            });
        }
        let mut labels: Vec<(ComponentId, ComponentId, ComponentId, iconbar::IconBar)> = Vec::new();
        for (i, spec) in doctor::SPECS.iter().enumerate() {
            let y = 74 + i as i32 * row_h;
            let mk = |app: &mut App, x: i32, y: i32, w: i32, h: i32, font: Font, text: &str| {
                let l = app.create_control::<Label>(Some(me), me);
                let lab = &mut app[l];
                lab.ctl.set_auto_size(false);
                lab.set_show_accel_char(false);
                lab.ctl.set_bounds(x, y, w, h);
                lab.ctl.set_font(font);
                lab.set_caption(text.to_string());
                l.id()
            };
            let mark = mk(
                app,
                14,
                y,
                20,
                20,
                Font::default().with_style(FontStyle::Bold),
                "...",
            );
            let line = mk(app, 38, y, 590, 20, Font::default(), spec.name);
            let detail = mk(
                app,
                38,
                y + 20,
                590,
                20,
                Font {
                    size: 8,
                    color: Color::GRAY_TEXT,
                    ..Font::default()
                },
                spec.purpose,
            );
            let fix = iconbar::icon_bar(
                app,
                ide_id,
                me,
                &format!("EnvFix{i}"),
                vec![iconbar::tool(
                    "fix",
                    "wrench",
                    "Fix",
                    "",
                    format!("Fix {}: install it, or open its download page", spec.name),
                )],
            );
            fix.place(app, Rect::bounds(640, y, 40, iconbar::HEIGHT));
            fix.show(app, false);
            let chosen = chosen.clone();
            fix.on(app, "fix", move |app| {
                chosen.set(Some(Outcome::Fix(i)));
                app[f].set_modal_result(ModalResult::Ok);
            });
            labels.push((mark, line, detail, fix));
        }
        let close = app.create_control::<Button>(Some(me), me);
        app[close].ctl.set_caption("Close");
        app[close]
            .ctl
            .set_bounds(700 - 110, 110 + rows as i32 * row_h + 4, 88, 28);
        app[close].modal_result = ModalResult::Cancel;
        app[close].cancel = true;
        // The checks, on a worker (each answers its version).
        let env = SystemEnv {
            configured: crate::lang::all()
                .iter()
                .map(|l| (l.id(), self.settings.tool_paths(l.id()).toolchain.clone()))
                .collect(),
        };
        let sender = app.sender();
        // The worker may answer after the dialog closed, when its ids belong to another form.
        let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let still_open = open.clone();
        let ids: Vec<(ComponentId, ComponentId, ComponentId, ComponentId)> = labels
            .iter()
            .map(|(a, b, c, d)| (*a, *b, *c, d.bar))
            .collect();
        std::thread::spawn(move || {
            let findings = doctor::check(&env);
            sender.queue(move |app| {
                if !still_open.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let summary_text = doctor::summary(&findings);
                if let Some(l) = app.get_mut::<Label>(summary.id()) {
                    l.set_caption(summary_text);
                }
                for (finding, (mark, line, detail, fixbar)) in findings.iter().zip(&ids) {
                    let (glyph, color) = match finding.state {
                        State::Found { .. } => ("\u{2714}", Color::Rgb(26, 127, 55)),
                        State::Skipped => ("-", Color::GRAY_TEXT),
                        State::Missing if finding.spec.optional => ("-", Color::GRAY_TEXT),
                        _ => ("\u{2716}", Color::Rgb(207, 34, 46)),
                    };
                    if let Some(l) = app.get_mut::<Label>(*mark) {
                        l.set_caption(glyph);
                        l.ctl.set_font(Font {
                            color,
                            ..l.ctl.font().clone()
                        });
                    }
                    if let Some(l) = app.get_mut::<Label>(*line) {
                        l.set_caption(crate::lang::shorten_home(&finding.line()));
                    }
                    if let Some(l) = app.get_mut::<Label>(*detail) {
                        l.set_caption(crate::lang::shorten_home(&finding.detail()));
                    }
                    if finding.fixable()
                        && let Some(b) = app.get_mut::<ccl::comctrls::ToolBar>(*fixbar)
                    {
                        b.ctl.set_visible(true);
                    }
                }
                LAST_CHECK.with(|l| *l.borrow_mut() = findings);
            });
        });
        app.sync();
        let r = app.show_modal(me);
        let _ = r;
        open.store(false, std::sync::atomic::Ordering::SeqCst);
        app.destroy(f);
        chosen.get()
    }
}

/// What Search Help's dialog chose: the page of the selected hit, else a browser search of the words.
pub(crate) fn picked_topic(
    r: ModalResult,
    row: i32,
    urls: &[String],
    query: String,
) -> Option<Topic> {
    if r != ModalResult::Ok {
        return None;
    }
    match usize::try_from(row).ok().and_then(|i| urls.get(i)) {
        Some(url) => Some(Topic::Path(url.clone())),
        None => Some(query)
            .filter(|q| !q.trim().is_empty())
            .map(Topic::Search),
    }
}

// ---- searching the help --------------------------------------------------------------------

impl Ide {
    pub fn help_folder(&self) -> Option<PathBuf> {
        let configured = self.feature_setting("help.dir").map(PathBuf::from);
        let exe = std::env::current_exe().ok();
        let cwd = std::env::current_dir().ok();
        h::find_help_dir(configured.as_deref(), exe.as_deref(), cwd.as_deref())
    }

    /// Help > Search Help: the full text of the built help, with the hits
    /// in a list; Enter or a double-click picks the page (the caller opens it).
    pub fn pick_help_topic(&mut self, app: &mut App, initial: &str) -> Option<Topic> {
        let index = self.help_folder().and_then(|d| FullText::load(&d));
        let Some(index) = index.filter(|i| !i.is_empty()) else {
            // No built help to read here: the browser's own search page, or the dialog of old.
            return input_dialog(app, "Search Help", "Words to search the help for:", initial)
                .map(Topic::Search);
        };
        let f = app.create_form::<Form>();
        let me = f.id();
        {
            let form = &mut app[f];
            form.form.set_caption("Search Help");
            form.form.ctl.set_size(720, 460);
            form.form.set_position(Position::MainFormCenter);
        }
        let prompt = app.create_control::<Label>(Some(me), me);
        app[prompt].ctl.set_auto_size(false);
        app[prompt].ctl.set_bounds(12, 10, 690, 18);
        app[prompt]
            .set_caption("Words to look for in every page of the help (all of them must appear):");
        let edit = app.create_control::<Edit>(Some(me), me);
        app[edit].set_text(initial);
        app[edit].ctl.set_bounds(12, 32, 690, 24);
        let list = app.create_control::<ListBox>(Some(me), me);
        app[list].ctl.set_bounds(12, 64, 690, 330);
        let info = app.create_control::<Label>(Some(me), me);
        app[info].ctl.set_auto_size(false);
        app[info].ctl.set_bounds(12, 400, 480, 18);
        app[info].ctl.set_font(Font {
            size: 8,
            color: Color::GRAY_TEXT,
            ..Font::default()
        });
        for (caption, result, x) in [
            ("&Open", ModalResult::Ok, 516),
            ("Close", ModalResult::Cancel, 612),
        ] {
            let b = app.create_control::<Button>(Some(me), me);
            app[b].ctl.set_caption(caption);
            app[b].ctl.set_bounds(x, 396, 90, 28);
            app[b].modal_result = result;
            app[b].default = result == ModalResult::Ok;
            app[b].cancel = result == ModalResult::Cancel;
        }
        let index = Rc::new(index);
        let shown: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let fill = {
            let (index, shown) = (index.clone(), shown.clone());
            move |app: &mut App, q: &str| {
                let hits = index.search(q, 60);
                let rows: Vec<String> = hits
                    .iter()
                    .map(|p| {
                        format!(
                            "{}   ({})   {}",
                            p.title,
                            p.section,
                            p.summary
                                .strip_prefix(p.title.as_str())
                                .unwrap_or(&p.summary)
                                .trim()
                                .chars()
                                .take(70)
                                .collect::<String>()
                        )
                    })
                    .collect();
                *shown.borrow_mut() = hits.iter().map(|p| p.url.clone()).collect();
                let n = rows.len();
                app[list].items_mut().set_from_vec(rows);
                app[list].set_item_index(if n > 0 { 0 } else { -1 });
                let msg = if q.trim().is_empty() {
                    format!("{} pages indexed.", index.pages.len())
                } else {
                    format!("{n} page{} found.", if n == 1 { "" } else { "s" })
                };
                app[info].set_caption(msg);
            }
        };
        fill(app, initial);
        let fill = Rc::new(fill);
        {
            let fill = fill.clone();
            app[edit].on_change.set(move |app, sender, _| {
                let text = sender
                    .downcast_ref::<Edit>()
                    .map(|e| e.text().to_string())
                    .unwrap_or_default();
                let fill = fill.clone();
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| fill(app, &text));
            });
        }
        app[edit].on_key_down.set(move |app, _, a| {
            let Some(key) = a.key else { return };
            let delta = match key {
                VirtualKey::UP => -1,
                VirtualKey::DOWN => 1,
                _ => return,
            };
            a.key = None;
            let n = app[list].count() as i32;
            if n > 0 {
                let i = (app[list].item_index() + delta).clamp(0, n - 1);
                app[list].set_item_index(i);
            }
        });
        app[list]
            .on_dbl_click
            .set(move |app, _, _| app[f].set_modal_result(ModalResult::Ok));
        app.sync();
        app.set_focus(edit.id());
        let r = app.show_modal(me);
        let index_picked = app[list].item_index();
        let query = app[edit].text().to_string();
        app.destroy(f);
        let urls = shown.borrow();
        picked_topic(r, index_picked, &urls, query)
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    #[test]
    fn the_dialog_picks_the_selected_hit_or_searches_the_words() {
        let urls = vec!["a.html".to_string(), "b.html#x".to_string()];
        let pick = |r, row, q: &str| picked_topic(r, row, &urls, q.into());
        assert_eq!(
            pick(ModalResult::Ok, 1, "q"),
            Some(Topic::Path("b.html#x".into()))
        );
        assert_eq!(
            pick(ModalResult::Ok, -1, "q"),
            Some(Topic::Search("q".into()))
        );
        assert_eq!(pick(ModalResult::Ok, -1, " "), None);
        assert_eq!(pick(ModalResult::Cancel, 0, "q"), None);
    }

    fn covers(p: Point, w: i32, h: i32, t: Rect) -> bool {
        p.x < t.right && p.x + w > t.left && p.y < t.bottom && p.y + h > t.top
    }

    /// The tour window never covers what it points at: not the full-width tool bar (the window
    /// went on top of it), not a docked pane, and it stays on the screen.
    #[test]
    fn the_tour_window_leaves_its_target_uncovered() {
        let work = Rect::bounds(0, 0, 1600, 950);
        let (w, h) = (TOUR_W, TOUR_H);
        for t in [
            Rect::bounds(0, 28, 1600, 28),
            Rect::bounds(1380, 360, 220, 565),
            Rect::bounds(0, 80, 280, 200),
            Rect::bounds(0, 920, 1600, 30),
            Rect::bounds(1380, 80, 220, 230),
        ] {
            let p = place_in(work, w, h, Some(t));
            assert!(!covers(p, w, h, t), "{t:?} is covered by a window at {p:?}");
            assert!(
                p.x >= 0 && p.y >= 0 && p.x + w <= 1600 && p.y + h <= 950,
                "{p:?} is off the screen"
            );
        }
        // With nothing to point at: the upper middle.
        assert_eq!(place_in(work, w, h, None).y, 90);
    }
}
