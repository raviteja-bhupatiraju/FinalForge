//! Background Tasks: one list of the long jobs that run, with Cancel.
//!
//! Features register a job with [`register`] (a label and a cancel callback) and keep the returned
//! [`TaskGuard`] while it runs; the guard's drop takes the row off the list.  [`register_command`]
//! registers a job whose cancel is an IDE command (`Test.Stop`, say); the command runs on the UI
//! thread at the next idle tick.  Any thread may register, report progress and drop the guard.
//!
//! The status bar shows `Tasks (n)` while n > 0 (`bgtasks.chip=false` hides it); a click, or the
//! command **Background Tasks: Show**, opens the list (task, elapsed time, progress, state).
//! Enter on a row asks, then cancels; Delete cancels without asking; **Cancel Selected** and
//! **Cancel All** are commands of the palette.  A canceled job stays on the list as `Canceling...`
//! until its guard is dropped (`Not responding` after 30 seconds).  These features register: the
//! test run and test discovery, coverage runs, structural search, the profiler's recording and
//! the help build and manual making; Problems > Analyze Project too.  The others (builds, SQL
//! statements, Git operations, package installs, Find in Files) keep their own cancel commands.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use ccl::comctrls::ListView;
use ccl::controls::ControlAccess;
use ccl::stdctrls::Label;
use ccl::styles::tokens;

pub const SHOW: &str = "BackgroundTasks.Show";
pub const CANCEL_SELECTED: &str = "BackgroundTasks.CancelSelected";
pub const CANCEL_ALL: &str = "BackgroundTasks.CancelAll";
pub const PAGE: &str = "bgtasks";
pub const SET_CHIP: &str = "bgtasks.chip";
const STATUS: &str = "bgtasks";
const TICK: Duration = Duration::from_millis(500);

type CancelFn = Arc<dyn Fn() + Send + Sync>;

struct Entry {
    id: u64,
    label: String,
    started: Instant,
    progress: Option<u8>,
    cancel: Option<CancelFn>,
    /// Since when a cancel was asked (the row stays until the job drops its guard).
    cancelling: Option<Instant>,
}

/// How long a canceled job may take before the list says it does not respond.
const NOT_RESPONDING: Duration = Duration::from_secs(30);

/// A running job, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskInfo {
    pub id: u64,
    pub label: String,
    pub elapsed: Duration,
    /// 0 to 100; `None`: no measure (indeterminate).
    pub progress: Option<u8>,
    pub cancellable: bool,
    /// How long ago a cancel was asked (`None`: not asked).
    pub cancelling: Option<Duration>,
}

#[derive(Default)]
struct Registry {
    next: u64,
    revision: u64,
    entries: Vec<Entry>,
    /// Commands waiting for the UI thread (a cancel that is an IDE command).
    /// With the IDE window that asked, so another window does not run them.
    commands: Vec<(ComponentId, &'static str)>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    next: 0,
    revision: 0,
    entries: Vec::new(),
    commands: Vec::new(),
});

fn reg() -> std::sync::MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps a job on the list; dropping it (the job ended) removes the row.
#[must_use = "the task leaves the list when the guard is dropped"]
pub struct TaskGuard {
    id: u64,
}

impl TaskGuard {
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Reports progress, 0 to 100 (more is clamped); `None` goes back to indeterminate.
    pub fn set_progress(&self, percent: Option<u8>) {
        let mut r = reg();
        if let Some(e) = r.entries.iter_mut().find(|e| e.id == self.id) {
            e.progress = percent.map(|p| p.min(100));
            r.revision += 1;
        }
    }
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        remove(self.id);
    }
}

fn remove(id: u64) {
    let mut r = reg();
    let n = r.entries.len();
    r.entries.retain(|e| e.id != id);
    if r.entries.len() != n {
        r.revision += 1;
    }
}

fn add(label: &str, cancel: Option<CancelFn>) -> TaskGuard {
    let mut r = reg();
    r.next += 1;
    let id = r.next;
    r.entries.push(Entry {
        id,
        label: label.to_string(),
        started: Instant::now(),
        progress: None,
        cancel,
        cancelling: None,
    });
    r.revision += 1;
    TaskGuard { id }
}

/// Lists a job; `cancel` stops it (it runs on the thread that cancels, normally the UI thread).
pub fn register(label: &str, cancel: impl Fn() + Send + Sync + 'static) -> TaskGuard {
    add(label, Some(Arc::new(cancel)))
}

/// Lists a job that cannot be canceled.
pub fn register_uncancellable(label: &str) -> TaskGuard {
    add(label, None)
}

/// Lists a job whose cancel is the IDE command `command` of the window `owner` (run by that
/// window at its next idle tick).
pub fn register_command(label: &str, owner: ComponentId, command: &'static str) -> TaskGuard {
    register(label, move || reg().commands.push((owner, command)))
}

/// The jobs now, oldest first.
pub fn snapshot() -> Vec<TaskInfo> {
    reg()
        .entries
        .iter()
        .map(|e| TaskInfo {
            id: e.id,
            label: e.label.clone(),
            elapsed: e.started.elapsed(),
            progress: e.progress,
            cancellable: e.cancel.is_some(),
            cancelling: e.cancelling.map(|t| t.elapsed()),
        })
        .collect()
}

pub fn count() -> usize {
    reg().entries.len()
}

fn revision() -> u64 {
    reg().revision
}

/// Cancels job `id`: its callback runs and its row says `Canceling...` until the job drops its
/// guard.  False when it is gone or cannot be canceled.
pub fn cancel(id: u64) -> bool {
    let callback = {
        let mut r = reg();
        let found = r.entries.iter_mut().find(|e| e.id == id).and_then(|e| {
            let f = e.cancel.clone()?;
            if e.cancelling.is_none() {
                e.cancelling = Some(Instant::now());
            }
            Some(f)
        });
        if found.is_some() {
            r.revision += 1;
        }
        found
    };
    let Some(f) = callback else { return false };
    f();
    true
}

/// Cancels every job that can be; how many.
pub fn cancel_all() -> usize {
    let ids: Vec<u64> = snapshot()
        .into_iter()
        .filter(|t| t.cancellable && t.cancelling.is_none())
        .map(|t| t.id)
        .collect();
    ids.into_iter().filter(|id| cancel(*id)).count()
}

/// The queued cancel commands of window `owner` (the others stay queued).
fn take_commands_for(owner: ComponentId) -> Vec<&'static str> {
    let mut r = reg();
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut r.commands)
        .into_iter()
        .partition(|(o, _)| *o == owner);
    r.commands = rest;
    mine.into_iter().map(|(_, c)| c).collect()
}

/// `1:05`, `1:02:03`.
pub fn format_elapsed(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The chip text: `Tasks (2)`, empty for none.
pub fn chip_text(n: usize) -> String {
    if n == 0 {
        String::new()
    } else {
        format!("Tasks ({n})")
    }
}

#[derive(Clone, Debug, Default)]
struct Row {
    id: u64,
    label: String,
    elapsed: String,
    progress: String,
    state: String,
}

struct Ui {
    list: Handle<ListView>,
    status: Handle<Label>,
}

#[derive(Default)]
pub struct BackgroundTasksFeature {
    ui: Option<Ui>,
    rows: Rc<RefCell<Vec<Row>>>,
    seen: u64,
    chip: Option<usize>,
    last_tick: Option<Instant>,
    /// Refresh at the next idle tick whatever the registry says (a setting changed).
    force: bool,
}

fn queue(
    app: &mut App,
    me: ComponentId,
    sid: ComponentId,
    f: fn(&mut BackgroundTasksFeature, &mut Ide, &mut App),
) {
    app.defer_until_back(sid, move |app| {
        features::with_feature::<BackgroundTasksFeature, _>(app, me, f);
    });
}

impl IdeFeature for BackgroundTasksFeature {
    fn id(&self) -> &'static str {
        "bgtasks"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "Background Tasks: Show"),
            CommandSpec::new(CANCEL_SELECTED, "Background Tasks: Cancel Selected"),
            CommandSpec::new(CANCEL_ALL, "Background Tasks: Cancel All"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Background Tasks",
            place: PagePlace::Bottom,
        }]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 80,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.build_ui(ide, app);
        self.refresh(ide, app);
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.execute(ide, app, SHOW);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                ide.show_page(app, PAGE);
                self.refresh(ide, app);
                if let Some(u) = &self.ui {
                    app.set_focus(u.list.id());
                }
            }
            CANCEL_SELECTED => match self.selected_id(app) {
                Some(id) => {
                    let said = if cancel(id) {
                        "Task canceled."
                    } else {
                        "This task cannot be canceled."
                    };
                    self.run_pending(ide, app);
                    self.refresh(ide, app);
                    self.say(app, said);
                }
                None => self.say(app, "Select a task first."),
            },
            CANCEL_ALL => {
                let n = cancel_all();
                self.run_pending(ide, app);
                self.refresh(ide, app);
                self.say(app, &format!("{n} task(s) canceled."));
            }
            _ => {}
        }
    }

    fn on_event(&mut self, _ide: &mut Ide, _app: &mut App, ev: &IdeEvent) {
        if matches!(
            ev,
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached
        ) {
            // The chip setting may have changed: show it again at the next tick.
            self.chip = None;
            self.last_tick = None;
            self.force = true;
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let now = Instant::now();
        self.run_pending(ide, app);
        // Nothing runs and nothing changed: no work (the 500 ms tick is only for the elapsed column).
        let ticked = self.last_tick.is_some_and(|t| now.duration_since(t) < TICK);
        if !self.force && revision() == self.seen && (count() == 0 || ticked) {
            return;
        }
        self.force = false;
        self.last_tick = Some(now);
        self.refresh(ide, app);
    }
}

impl BackgroundTasksFeature {
    fn build_ui(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(sheet) = ide.page(PAGE) else { return };
        let status = app.create_control::<Label>(Some(me), sheet.id());
        app[status].set_align(Align::Bottom);
        app[status].set_caption("");
        let list = app.create_control::<ListView>(Some(me), sheet.id());
        {
            let l = &mut app[list];
            l.set_align(Align::Client);
            l.set_owner_data(true);
            l.set_row_select(true);
            l.set_border_style(BorderStyle::None);
            l.set_auto_sort(false);
            l.add_column("Task", 420);
            l.add_column("Elapsed", 80);
            l.add_column("Progress", 90);
            l.add_column("State", 120);
            // The task name takes what the others leave (a narrow panel must still show State).
            if let Some(c) = l.columns_mut().get_mut(0) {
                c.auto_size = true;
                c.min_width = 140;
            }
        }
        let rows = self.rows.clone();
        app[list].on_data.set(move |_app, _s, _c, a| {
            if let Some(r) = rows.borrow().get(a.index) {
                a.item.caption = r.label.clone();
                a.item.sub_items = vec![r.elapsed.clone(), r.progress.clone(), r.state.clone()];
            }
        });
        app[list].on_key_down.set(move |app, sender, a| {
            let act: Option<fn(&mut BackgroundTasksFeature, &mut Ide, &mut App)> = match a.key {
                Some(VirtualKey::RETURN) => Some(|s, ide, app| s.confirm_cancel(ide, app)),
                Some(VirtualKey::DELETE) => {
                    Some(|s, ide, app| s.execute(ide, app, CANCEL_SELECTED))
                }
                _ => None,
            };
            if let Some(f) = act {
                a.key = None;
                queue(app, me, sender.base().id(), f);
            }
        });
        if let Some(c) = app.control_mut(list.id()) {
            c.ctl_mut().set_accessible_name("Background tasks");
        }
        app[list].set_item_height(crate::a11y::scale::px(tokens::current().metrics.row_height));
        self.ui = Some(Ui { list, status });
    }

    /// Enter: ask, then cancel the selected task.
    fn confirm_cancel(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(id) = self.selected_id(app) else {
            self.say(app, "Select a task first.");
            return;
        };
        let name = self
            .rows
            .borrow()
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.label.clone())
            .unwrap_or_default();
        let r = app.message_dlg(
            "Final Forge",
            &format!("Cancel \"{name}\"?"),
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r == ModalResult::Yes {
            self.execute(ide, app, CANCEL_SELECTED);
        }
    }

    /// Cancels that are IDE commands run here, on the UI thread.
    fn run_pending(&mut self, ide: &mut Ide, app: &mut App) {
        for cmd in take_commands_for(ide.component_id()) {
            ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)));
        }
    }

    fn selected_id(&self, app: &App) -> Option<u64> {
        let u = self.ui.as_ref()?;
        let at = app[u.list].selected()?;
        self.rows.borrow().get(at).map(|r| r.id)
    }

    fn say(&self, app: &mut App, text: &str) {
        if let Some(u) = &self.ui {
            app[u.status].set_caption(format!("  {text}"));
        }
    }

    /// The rows the list shows: `(task, progress, state)` (tests).
    pub fn rows(&self) -> Vec<(String, String, String)> {
        self.rows
            .borrow()
            .iter()
            .map(|r| (r.label.clone(), r.progress.clone(), r.state.clone()))
            .collect()
    }

    /// Selects row `i` (tests).
    pub fn select_row(&self, app: &mut App, i: usize) {
        if let Some(u) = &self.ui {
            app[u.list].set_selected(Some(i));
        }
    }

    /// The line under the list (tests).
    pub fn summary(&self, app: &App) -> String {
        self.ui
            .as_ref()
            .map(|u| app[u.status].caption().trim().to_string())
            .unwrap_or_default()
    }

    fn refresh(&mut self, ide: &mut Ide, app: &mut App) {
        self.seen = revision();
        let tasks = snapshot();
        let n = tasks.len();
        // The chip.
        if self.chip != Some(n) {
            self.chip = Some(n);
            let show = ide.feature_setting(SET_CHIP) != Some("false");
            ide.set_status_item(app, STATUS, if show { chip_text(n) } else { String::new() });
        }
        let Some(list) = self.ui.as_ref().map(|u| u.list) else {
            return;
        };
        let picked = self.selected_id(app);
        let rows: Vec<Row> = tasks
            .iter()
            .map(|t| Row {
                id: t.id,
                label: t.label.clone(),
                elapsed: format_elapsed(t.elapsed),
                progress: t.progress.map_or("...".to_string(), |p| format!("{p}%")),
                state: match t.cancelling {
                    Some(d) if d >= NOT_RESPONDING => "Not responding",
                    Some(_) => "Canceling...",
                    None if t.cancellable => "Running",
                    None => "Running (no cancel)",
                }
                .to_string(),
            })
            .collect();
        let at = picked.and_then(|id| rows.iter().position(|r| r.id == id));
        *self.rows.borrow_mut() = rows;
        app[list].set_items_count(n);
        if let Some(at) = at {
            app[list].set_selected(Some(at));
        }
        app[list].ctl_mut().invalidate();
        if let Some(sheet) = ide.page(PAGE) {
            let caption = if n == 0 {
                "Background Tasks".to_string()
            } else {
                format!("Background Tasks ({n})")
            };
            if app[sheet].caption() != caption {
                app[sheet].set_caption(caption);
            }
        }
        if let Some(u) = &self.ui {
            let line = "  No background tasks.";
            let shown = app[u.status].caption().trim() == line.trim();
            if n == 0 && app[u.status].caption().trim().is_empty() {
                app[u.status].set_caption(line);
            } else if n > 0 && shown {
                // A task started since: the note would contradict the list above it.
                app[u.status].set_caption("");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_wait_for_their_window() {
        let (a, b) = (ComponentId::from_bits(9001), ComponentId::from_bits(9002));
        let ga = register_command("job a", a, "A.Stop");
        let gb = register_command("job b", b, "B.Stop");
        assert!(cancel(ga.id()) && cancel(gb.id()));
        assert_eq!(take_commands_for(a), ["A.Stop"]);
        assert_eq!(take_commands_for(a), Vec::<&str>::new());
        assert_eq!(take_commands_for(b), ["B.Stop"]);
        // The rows stay, canceling, until the guards drop.
        assert!(
            snapshot()
                .iter()
                .any(|t| t.id == ga.id() && t.cancelling.is_some())
        );
        let id = ga.id();
        drop(ga);
        drop(gb);
        assert!(snapshot().iter().all(|t| t.id != id));
    }
}
