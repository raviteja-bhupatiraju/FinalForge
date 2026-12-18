//! `ProgressDialog` (`TJvProgressDialog`, `TJvThreadSimpleDialog`): a
//! small window with a text, a progress bar and Cancel.
//!
//! Three ways to use it:
//! - `show` / `set_position` / `hide` around work done on the UI thread
//!   (call `app.process_messages()` now and then so Cancel can be pressed);
//! - `execute`: modal, `OnProgress` every `Interval` milliseconds moves it
//!   on until a handler clears `continue_`;
//! - `run`: modal while a closure works on another thread and reports
//!   through a [`ProgressContext`].
//!
//! A `Thread` component with `ThreadDialog` set shows the dialog while its
//! workers run (Cancel terminates them; `ThreadContext::progress` moves the
//! bar).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Handle};
use crate::event::Event;
use crate::extctrls::{ProgressBar, Timer};
use crate::forms::Form;
use crate::stdctrls::{Button, Label};
use crate::types::*;

/// `OnProgress`: the position to show; clear `continue_` to end
/// `execute`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressArgs {
    pub position: i32,
    pub continue_: bool,
}

/// What a worker of [`ProgressDialog::run`] reports (any thread).
#[derive(Clone, Default)]
pub struct ProgressContext {
    state: Arc<Mutex<(i32, Option<String>)>>,
    cancel: Arc<AtomicBool>,
}

impl ProgressContext {
    /// Moves the bar.
    pub fn set_position(&self, position: i32) {
        if let Ok(mut s) = self.state.lock() {
            s.0 = position;
        }
    }
    /// Changes the text.
    pub fn set_text(&self, text: impl Into<String>) {
        if let Ok(mut s) = self.state.lock() {
            s.1 = Some(text.into());
        }
    }
    /// Whether Cancel was pressed.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// The dialog's controls while it is shown.
#[derive(Clone, Copy, Debug)]
struct Shown {
    form: ComponentId,
    text: Handle<Label>,
    bar: Handle<ProgressBar>,
}

/// `ProgressDialog`.
#[derive(Debug)]
pub struct ProgressDialog {
    pub(crate) base: ComponentBase,
    pub caption: String,
    pub text: String,
    pub min: i32,
    pub max: i32,
    pub position: i32,
    /// `ShowCancel`: the Cancel button.
    pub show_cancel: bool,
    pub cancel_caption: String,
    /// `Interval`: milliseconds between `OnProgress` calls of `execute`.
    pub interval: u32,
    /// `TaskbarProgress`: the main form's task bar button shows the bar
    /// too while the dialog is up (`App::set_taskbar_progress`).
    pub taskbar_progress: bool,
    /// `Cancelled`: Cancel was pressed (since `show`).
    pub cancelled: bool,
    /// What Cancel stops besides setting `Cancelled` (a `Thread`).
    pub(crate) cancel_target: Option<ComponentId>,
    shown: Option<Shown>,
    cancel_flag: Rc<Cell<bool>>,
    pub on_show: Event<()>,
    pub on_progress: Event<ProgressArgs>,
    pub on_cancel: Event<()>,
    pub on_close: Event<()>,
}

impl Default for ProgressDialog {
    fn default() -> Self {
        ProgressDialog {
            base: ComponentBase::default(),
            caption: "Please wait".into(),
            text: String::new(),
            min: 0,
            max: 100,
            position: 0,
            show_cancel: true,
            cancel_caption: "Cancel".into(),
            interval: 200,
            taskbar_progress: false,
            cancelled: false,
            cancel_target: None,
            shown: None,
            cancel_flag: Rc::new(Cell::new(false)),
            on_show: Event::new(),
            on_progress: Event::new(),
            on_cancel: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl ProgressDialog {
    /// Whether the dialog is showing.
    pub fn visible(&self) -> bool {
        self.shown.is_some()
    }
    /// The dialog's form while shown.
    pub fn form(&self) -> Option<ComponentId> {
        self.shown.map(|s| s.form)
    }

    fn build(&mut self, app: &mut App) -> Shown {
        let f = app.create::<Form>(None);
        let fid = f.id();
        {
            let form = &mut app[f];
            form.form.set_caption(self.caption.as_str());
            form.form.set_border_style(FormBorderStyle::Dialog);
            form.form.set_position(Position::MainFormCenter);
            form.form
                .ctl
                .set_size(360, if self.show_cancel { 130 } else { 96 });
        }
        let text = app.create_control::<Label>(Some(fid), fid);
        app[text].set_caption(self.text.as_str());
        app[text].ctl.set_position(12, 12);
        let bar = app.create_control::<ProgressBar>(Some(fid), fid);
        app[bar].ctl.set_bounds(12, 36, 336, 18);
        if self.show_cancel {
            let b = app.create_named::<Button>(Some(fid), "Cancel");
            app.set_parent(b.id(), Some(fid));
            app[b].set_caption(self.cancel_caption.as_str());
            app[b].cancel = true;
            app[b].modal_result = ModalResult::Cancel;
            app[b].ctl.set_bounds(272, 66, 76, 25);
            let me = self.base.try_id();
            let flag = self.cancel_flag.clone();
            app[b].ctl.on_click.set(move |app, _, _| {
                flag.set(true);
                if let Some(me) = me {
                    app.defer_until_back(me, move |app| {
                        app.with_taken_as::<ProgressDialog, _>(me, |app, d| d.cancel(app));
                    });
                }
            });
        }
        // Closing the window is Cancel (a modeless one stays until `hide`).
        let flag = self.cancel_flag.clone();
        app[f].form.on_close_query.set(
            move |_, sender, a: &mut crate::messages::CloseQueryArgs| {
                flag.set(true);
                if !sender
                    .as_any()
                    .downcast_ref::<Form>()
                    .is_some_and(|f| f.form.is_modal())
                {
                    a.can_close = false;
                }
            },
        );
        let s = Shown {
            form: fid,
            text,
            bar,
        };
        self.shown = Some(s);
        self.update(app);
        s
    }

    /// Shows what the properties say now.
    pub fn update(&mut self, app: &mut App) {
        if self.cancel_flag.get() {
            self.cancelled = true;
        }
        let Some(s) = self.shown.filter(|s| app.exists(s.form)) else {
            return;
        };
        if app[s.text].caption() != self.text {
            app[s.text].set_caption(self.text.as_str());
        }
        let bar = &mut app[s.bar];
        bar.set_min(self.min);
        bar.set_max(self.max.max(self.min));
        bar.set_position(self.position);
        if let Some(fm) = app.form_mut(s.form) {
            fm.form_mut().set_caption(self.caption.as_str());
        }
        if self.taskbar_progress {
            let range = (self.max - self.min).max(0) as u64;
            let done =
                (self.position - self.min).clamp(0, self.max.max(self.min) - self.min) as u64;
            let p = crate::taskbar::TaskbarProgress::normal(done, range.max(1));
            let p = if self.cancelled {
                p.with_state(crate::taskbar::TaskbarState::Paused)
            } else {
                p
            };
            app.set_taskbar_progress(app.main_form().unwrap_or(s.form), p);
        }
    }

    /// `Show`: shows the dialog without waiting.
    pub fn show(&mut self, app: &mut App) {
        self.cancelled = false;
        self.cancel_flag.set(false);
        if self.shown.is_none() {
            let s = self.build(app);
            crate::fire!(self.on_show, app, self, &mut ());
            app.show_form(s.form);
        }
        app.sync();
    }
    /// `Position`: moves the bar (and shows it at once).
    pub fn set_position(&mut self, app: &mut App, position: i32) {
        self.position = position;
        self.update(app);
        app.sync();
    }
    /// `Text`: changes the text.
    pub fn set_text(&mut self, app: &mut App, text: &str) {
        self.text = text.to_string();
        self.update(app);
        app.sync();
    }
    /// `Hide`: closes the dialog.
    pub fn hide(&mut self, app: &mut App) {
        if let Some(s) = self.shown.take() {
            if self.taskbar_progress {
                app.set_taskbar_progress(
                    app.main_form().unwrap_or(s.form),
                    crate::taskbar::TaskbarProgress::NONE,
                );
            }
            app.destroy(s.form);
            crate::fire!(self.on_close, app, self, &mut ());
        }
    }
    /// Cancel was pressed: `Cancelled`, `OnCancel`, and the thread told.
    pub fn cancel(&mut self, app: &mut App) {
        self.cancelled = true;
        self.cancel_flag.set(true);
        crate::fire!(self.on_cancel, app, self, &mut ());
        if let Some(t) = self.cancel_target {
            app.with_taken_as::<super::thread::ThreadComponent, _>(t, |_, t| t.terminate());
        }
    }

    /// Runs the dialog modally until `tick` (run every `Interval`) returns
    /// `false` (`true`: finished) or Cancel is pressed (`false`).
    fn modal(
        &mut self,
        app: &mut App,
        tick: impl FnMut(&mut ProgressDialog, &mut App) -> bool + 'static,
    ) -> bool {
        self.cancelled = false;
        self.cancel_flag.set(false);
        let s = self.build(app);
        crate::fire!(self.on_show, app, self, &mut ());
        // The timer's handler needs the dialog while the form runs: it
        // moves into a cell for that time.
        let cell = Rc::new(RefCell::new(std::mem::take(self)));
        let t = app.create::<Timer>(Some(s.form));
        app[t].set_interval(cell.borrow().interval.max(10));
        let finished = Rc::new(Cell::new(false));
        {
            let (cell, finished, tick) = (cell.clone(), finished.clone(), RefCell::new(tick));
            app[t].on_timer.set(move |app, _, _| {
                let Ok(mut d) = cell.try_borrow_mut() else {
                    return;
                };
                if d.cancel_flag.get() || finished.get() {
                    return;
                }
                let go_on = (tick.borrow_mut())(&mut d, app);
                d.update(app);
                if !go_on {
                    finished.set(true);
                    if let Some(fm) = app.form_mut(s.form) {
                        fm.set_modal_result(ModalResult::Ok);
                    }
                }
            });
        }
        app.show_modal(s.form);
        std::mem::swap(self, &mut cell.borrow_mut());
        if self.cancel_flag.get() && !finished.get() {
            self.cancelled = true;
            if self.base.try_id().is_none() {
                crate::fire!(self.on_cancel, app, self, &mut ());
            }
        }
        self.shown = None;
        app.destroy(s.form);
        crate::fire!(self.on_close, app, self, &mut ());
        finished.get() && !self.cancelled
    }

    /// `Execute`: modal; `OnProgress` every `Interval` until a handler
    /// clears `continue_` (`true`) or Cancel is pressed (`false`).
    pub fn execute(&mut self, app: &mut App) -> bool {
        self.modal(app, |d, app| {
            let mut a = ProgressArgs {
                position: d.position,
                continue_: true,
            };
            crate::fire!(d.on_progress, app, d, &mut a);
            d.position = a.position;
            a.continue_
        })
    }

    /// Runs `work` on another thread while the dialog shows its progress.
    /// `Ok(true)`: finished; `Ok(false)`: canceled (the worker should
    /// stop when `ctx.cancelled()`); `Err`: the worker failed.
    pub fn run<F>(&mut self, app: &mut App, work: F) -> Result<bool, String>
    where
        F: FnOnce(&ProgressContext) -> Result<(), String> + Send + 'static,
    {
        let ctx = ProgressContext::default();
        let done: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        {
            let (ctx, done) = (ctx.clone(), done.clone());
            std::thread::spawn(move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx)))
                    .unwrap_or_else(|_| Err("worker thread panicked".into()));
                if let Ok(mut d) = done.lock() {
                    *d = Some(r);
                }
            });
        }
        let (c2, d2) = (ctx.clone(), done.clone());
        let finished = self.modal(app, move |dlg, _| {
            if let Ok(mut s) = c2.state.lock() {
                dlg.position = s.0;
                if let Some(t) = s.1.take() {
                    dlg.text = t;
                }
            }
            d2.lock().map_or(true, |d| d.is_none())
        });
        if !finished {
            ctx.cancel.store(true, Ordering::Relaxed);
            return Ok(false);
        }
        let r = done.lock().ok().and_then(|mut d| d.take());
        match r {
            Some(Err(e)) => Err(e),
            _ => Ok(true),
        }
    }
}

/// One report for [`ProgressDialog::progress`]: what to change (`None`
/// keeps it).  Made from an `i32` (position), an `f64` (fraction of
/// `Min..Max`), a `String`/`&'static str` (text) or `(position, text)`.
#[cfg(feature = "async-ui")]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgressReport {
    pub position: Option<i32>,
    /// 0.0 to 1.0 of `Min..Max` (used when `position` is `None`).
    pub fraction: Option<f64>,
    pub max: Option<i32>,
    pub text: Option<String>,
}

#[cfg(feature = "async-ui")]
impl From<i32> for ProgressReport {
    fn from(position: i32) -> Self {
        ProgressReport {
            position: Some(position),
            ..Default::default()
        }
    }
}
#[cfg(feature = "async-ui")]
impl From<f64> for ProgressReport {
    fn from(f: f64) -> Self {
        ProgressReport {
            fraction: Some(f),
            ..Default::default()
        }
    }
}
#[cfg(feature = "async-ui")]
impl From<String> for ProgressReport {
    fn from(text: String) -> Self {
        ProgressReport {
            text: Some(text),
            ..Default::default()
        }
    }
}
#[cfg(feature = "async-ui")]
impl From<&'static str> for ProgressReport {
    fn from(text: &'static str) -> Self {
        ProgressReport {
            text: Some(text.to_string()),
            ..Default::default()
        }
    }
}
#[cfg(feature = "async-ui")]
impl<S: Into<String>> From<(i32, S)> for ProgressReport {
    fn from((position, text): (i32, S)) -> Self {
        ProgressReport {
            position: Some(position),
            text: Some(text.into()),
            ..Default::default()
        }
    }
}

#[cfg(feature = "async-ui")]
impl ProgressDialog {
    /// An `IProgress<T>` for this dialog (shown modelessly with `show`):
    /// worker threads report positions, fractions or texts, and the dialog
    /// shows the latest once per message cycle.  Pair it with
    /// `ThreadComponent::execute_with_progress` or `asyncui::run_blocking`;
    /// `Cancelled` tells the worker to stop (pass a flag or check it on
    /// the UI side).
    pub fn progress<T: Into<ProgressReport> + Send + 'static>(
        &self,
        app: &App,
    ) -> crate::asyncui::Progress<T> {
        let me = self.base.id();
        crate::asyncui::Progress::new(app, move |app, v: T| {
            let r: ProgressReport = v.into();
            app.with_taken_as::<ProgressDialog, _>(me, |app, d| d.apply_report(app, r));
        })
    }

    /// Applies one report (what [`ProgressDialog::progress`] does on the
    /// UI thread).
    pub fn apply_report(&mut self, app: &mut App, r: ProgressReport) {
        if let Some(m) = r.max {
            self.max = m;
        }
        if let Some(p) = r.position {
            self.position = p;
        } else if let Some(f) = r.fraction {
            self.position =
                self.min + ((self.max - self.min) as f64 * f.clamp(0.0, 1.0)).round() as i32;
        }
        if let Some(t) = r.text {
            self.text = t;
        }
        self.update(app);
    }
}

crate::impl_component!(ProgressDialog, class = "ProgressDialog", base = base);

impl Component for ProgressDialog {
    fn before_destruction(&mut self, app: &mut App) {
        if let Some(s) = self.shown.take()
            && app.exists(s.form)
        {
            app.destroy(s.form);
        }
    }
    fn wants_idle(&self) -> bool {
        self.shown.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        // Cancel pressed while shown modeless.
        if self.cancel_flag.get() && !self.cancelled {
            self.cancel(app);
        }
    }
}

crate::published! {
    impl ProgressDialog {
        @base base;
        Caption: Str { get(s) s.caption.clone(); set(s, v) s.caption = v; }
        Text: Str { get(s) s.text.clone(); set(s, v) s.text = v; }
        Min: Int { get(s) s.min; set(s, v) s.min = v; }
        Max: Int { get(s) s.max; set(s, v) s.max = v; }
        Position: Int { get(s) s.position; set(s, v) s.position = v; }
        ShowCancel: Bool { get(s) s.show_cancel; set(s, v) s.show_cancel = v; }
        CancelCaption: Str { get(s) s.cancel_caption.clone(); set(s, v) s.cancel_caption = v; }
        Interval: Int { get(s) s.interval; set(s, v) s.interval = v; }
        TaskbarProgress: Bool { get(s) s.taskbar_progress; set(s, v) s.taskbar_progress = v; }
        OnShow: Event (on_show);
        OnProgress: Event (on_progress);
        OnCancel: Event (on_cancel);
        OnClose: Event (on_close);
    }
}
