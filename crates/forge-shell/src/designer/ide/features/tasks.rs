//! The Tasks view, after Eclipse Mylyn's task-focused interface (without any tracker connector).
//!
//! * **Tasks** (`crate::tasks`): a small list per project (title, notes, due date, done/open, time
//!   spent), kept as JSON in the settings folder, never in the project.
//! * **Context**: one task can be active.  Its context is the files that were open while it was
//!   active, with the caret of each and the tab in front.  Activating a task saves the old one's
//!   context, closes the clean tabs that are not in the new one's, and opens the new one's files.
//!   A modified document is never closed.  Files opened or edited meanwhile join the context.
//! * **Time**: seconds of activity (some input in the last five minutes) count for the active task.
//! * **Window**: a table (Status, Title, Due, Time, Files) in the bottom dock with a filter box,
//!   a tool bar and a context menu; the active task and its time show in the status bar.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::*;
use crate::designer::ide::iconbar::{self, IconBar, tool};
use crate::tasks::{self, Status as TaskStatus, TaskStore};
use ccl::comctrls::ListView;
use ccl::controls::ControlAccess;
use ccl::extra::TextPos;
use ccl::searchbox::SearchBox;
use ccl::stdctrls::Label;
use ccl::styles::tokens;

pub const PAGE: &str = "tasks";
pub const SHOW: &str = "Tasks.Show";
pub const NEW: &str = "Tasks.New";
pub const ACTIVATE: &str = "Tasks.Activate";
pub const DEACTIVATE: &str = "Tasks.Deactivate";
pub const DONE: &str = "Tasks.DoneActive";
pub const FROM_TODO: &str = "Tasks.FromTodo";
const STATUS: &str = "tasks";

/// Input older than this does not count as activity.
const ACTIVE_WINDOW: Duration = Duration::from_secs(5 * 60);
/// The idle tick.
const TICK: Duration = Duration::from_millis(250);
/// The context is read this long after the tabs changed.
const CONTEXT_DELAY: Duration = Duration::from_secs(3);
/// The file is written at most this often.
const SAVE_EVERY: Duration = Duration::from_secs(20);

const MENU_ACTIVATE: usize = 0;
const MENU_DEACTIVATE: usize = 1;
const MENU_DONE: usize = 2;
const MENU_REOPEN: usize = 3;
const MENU_NOTES: usize = 4;
const MENU_DUE: usize = 5;
const MENU_RENAME: usize = 6;
const MENU_DELETE: usize = 7;

/// A row of the table.
#[derive(Clone, Debug, Default)]
struct Row {
    id: u64,
    status: String,
    title: String,
    due: String,
    time: String,
    files: String,
}

#[derive(Default)]
struct View {
    rows: Vec<Row>,
}

struct Ui {
    filter: Handle<SearchBox>,
    choice: Handle<ComboBox>,
    list: Handle<ListView>,
    status: Handle<Label>,
    tools: IconBar,
}

#[derive(Default)]
pub struct TasksFeature {
    store: Option<TaskStore>,
    /// Where the store files live (tests set it; else beside the settings file).
    pub store_dir: Option<PathBuf>,
    view: Rc<RefCell<View>>,
    ui: Option<Ui>,
    last_tick: Option<Instant>,
    carry: Duration,
    last_input: Option<Instant>,
    sample: (Option<ComponentId>, Option<TextPos>, usize),
    /// The tabs changed at this moment (the context is read later).
    context_dirty: Option<Instant>,
    store_dirty: bool,
    /// The last save failed with this (TRUST-32); shown once per session.
    save_failed: Option<String>,
    told_save_failed: bool,
    last_save: Option<Instant>,
    /// Activating: the events of the tabs closing and opening are not the user's.
    switching: bool,
    last_checked: Option<PathBuf>,
    status_text: String,
    shown_minute: u64,
    /// How many modified files the last activation left open.
    pub last_unsaved: usize,
}

impl IdeFeature for TasksFeature {
    fn id(&self) -> &'static str {
        "tasks"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        // Palette-only (the pane is in View > Tool Windows already).
        vec![
            CommandSpec::new(SHOW, "Tasks: Show Task List").key("Shift+Alt+J"),
            CommandSpec::new(NEW, "Tasks: New Task..."),
            CommandSpec::new(ACTIVATE, "Tasks: Activate Task...").key("Shift+Ctrl+Alt+J"),
            CommandSpec::new(DEACTIVATE, "Tasks: Deactivate Task"),
            CommandSpec::new(DONE, "Tasks: Mark Active Task Done"),
            CommandSpec::new(FROM_TODO, "Tasks: Create Task from TODO Comment"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Tasks",
            place: PagePlace::Bottom,
        }]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 60,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.build_ui(ide, app);
        self.open_store(ide);
        self.refresh(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                ide.show_page(app, PAGE);
                if let Some(u) = &self.ui {
                    app.set_focus(u.list.id());
                }
            }
            NEW => self.new_task_dialog(ide, app),
            ACTIVATE => self.activate_dialog(ide, app),
            DEACTIVATE => self.deactivate(ide, app),
            DONE => match self.store.as_ref().and_then(|s| s.active_id()) {
                Some(id) => self.mark_done(ide, app, id),
                None => ide.set_status(app, "No task is active."),
            },
            FROM_TODO => {
                let found = ide
                    .with_feature::<super::todo::TodoFeature, _>(app, |f, _, app| {
                        f.selected_todo_info(app)
                    })
                    .flatten();
                match found {
                    Some((path, line, col, message)) => {
                        self.create_from_todo(ide, app, &message, &path, line, col);
                    }
                    None => ide.set_status(app, "Select a TODO in the TODO window first."),
                }
            }
            _ => {}
        }
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.execute(ide, app, SHOW);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let now = Instant::now();
        let dt = match self.last_tick {
            Some(t) if now.duration_since(t) < TICK => return,
            Some(t) => now.duration_since(t).min(Duration::from_secs(2)),
            None => Duration::ZERO,
        };
        self.last_tick = Some(now);
        if self.store.is_none() {
            return;
        }
        // User input: the focus moved, the caret moved, a tab came or went.
        let caret = ide.active_editor(app).map(|e| app[e].caret());
        let sample = (app.screen.focused, caret, ide.docs.len());
        if sample != self.sample {
            self.sample = sample;
            self.last_input = Some(now);
        }
        if self
            .last_input
            .is_some_and(|t| now.duration_since(t) < ACTIVE_WINDOW)
        {
            self.add_active_time(dt);
        }
        if self
            .context_dirty
            .is_some_and(|t| now.duration_since(t) >= CONTEXT_DELAY)
        {
            self.context_dirty = None;
            self.save_context(ide, app);
        }
        if self.store_dirty
            && self
                .last_save
                .is_none_or(|t| now.duration_since(t) >= SAVE_EVERY)
        {
            self.save_store();
            if let Some(e) = &self.save_failed
                && !std::mem::replace(&mut self.told_save_failed, true)
            {
                ide.set_status(app, format!("Could not save the task list: {e}"));
            }
        }
        let minute = self
            .store
            .as_ref()
            .and_then(|s| s.active())
            .map_or(0, |t| t.time_spent_secs / 60 + 1);
        if minute != self.shown_minute {
            self.shown_minute = minute;
            self.refresh(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::SettingsFileAttached => {
                self.close_store(ide, app);
                self.open_store(ide);
                self.refresh(ide, app);
            }
            IdeEvent::ProjectClosed(_) | IdeEvent::Shutdown => {
                self.close_store(ide, app);
                self.refresh(ide, app);
            }
            IdeEvent::FileOpened { path, .. } | IdeEvent::FileSaved(path) => {
                self.note_input();
                self.join_context(ide, app, path);
                self.context_dirty.get_or_insert_with(Instant::now);
            }
            IdeEvent::FileEdited(path) => {
                self.note_input();
                if self.last_checked.as_deref() != Some(*path) {
                    self.last_checked = Some(path.to_path_buf());
                    self.join_context(ide, app, path);
                }
            }
            IdeEvent::FileClosed(_) | IdeEvent::ActiveFileChanged(_) => {
                self.note_input();
                if !self.switching && self.store.as_ref().is_some_and(|s| s.active_id().is_some()) {
                    self.context_dirty.get_or_insert_with(Instant::now);
                }
            }
            _ => {}
        }
    }

    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, change: ProjectChange) {
        if change == ProjectChange::Switched {
            self.close_store(ide, app);
            self.refresh(ide, app);
        }
    }
}

pub fn queue(
    app: &mut App,
    me: ComponentId,
    sid: ComponentId,
    f: fn(&mut TasksFeature, &mut Ide, &mut App),
) {
    app.defer_until_back(sid, move |app| {
        with_feature::<TasksFeature, _>(app, me, f);
    });
}

// ---- the window --------------------------------------------------------------------------------

impl TasksFeature {
    fn build_ui(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(sheet) = ide.page(PAGE) else { return };
        let row1 = app.create_control::<Panel>(Some(me), sheet.id());
        app[row1].ctl.set_align(Align::Top);
        app[row1].ctl.set_height(crate::a11y::scale::px(
            tokens::current().metrics.control_height + 6,
        ));
        app[row1].bevel_outer = BevelKind::None;
        let tools = iconbar::icon_bar(
            app,
            me,
            row1.id(),
            "Tasks",
            vec![
                tool("new", "plus", "New Task", "", "add a task").cmd(NEW),
                iconbar::SEP,
                tool(
                    "activate",
                    "play",
                    "Activate",
                    "",
                    "work on the selected task: its files open, the others close",
                ),
                tool(
                    "deactivate",
                    "pause",
                    "Deactivate",
                    "",
                    "stop working on the active task (its files stay open)",
                ),
                tool(
                    "done",
                    "check",
                    "Done / Reopen",
                    "",
                    "mark the selected task done, or open it again",
                ),
                tool(
                    "delete",
                    "trash-2",
                    "Delete",
                    "",
                    "remove the selected task",
                ),
            ],
        );
        {
            let t = &mut app[tools.bar.typed::<ccl::comctrls::ToolBar>()];
            t.ctl.set_align(Align::Right);
            t.ctl.set_width(tools.width);
        }
        let choice = app.create_control::<ComboBox>(Some(me), row1.id());
        {
            let c = &mut app[choice];
            c.set_style(ComboBoxStyle::DropDownList);
            c.items_mut()
                .set_from_vec(vec!["Open".into(), "Done".into(), "All".into()]);
            c.set_item_index(0);
            c.ctl.set_align(Align::Left);
            c.ctl.set_width(90);
            c.ctl.set_hint("Which tasks the list shows");
            c.ctl.set_show_hint(true);
        }
        let filter = app.create_control::<SearchBox>(Some(me), row1.id());
        {
            let f = &mut app[filter];
            f.set_show_search_button(false);
            f.set_text_hint("Filter tasks");
            f.ctl.set_align(Align::Client);
        }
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
            l.add_column("Status", 80);
            l.add_column("Title", 420);
            l.add_column("Due", 96);
            l.add_column("Time", 72);
            l.add_column("Files", 48);
            if let Some(c) = l.columns_mut().get_mut(1) {
                c.auto_size = true;
                c.min_width = 120;
            }
            if let Some(c) = l.columns_mut().get_mut(4) {
                c.alignment = Alignment::RightJustify;
            }
        }
        let view = self.view.clone();
        app[list].on_data.set(move |_app, _s, _c, a| {
            if let Some(r) = view.borrow().rows.get(a.index) {
                a.item.caption = r.status.clone();
                a.item.sub_items = vec![
                    r.title.clone(),
                    r.due.clone(),
                    r.time.clone(),
                    r.files.clone(),
                ];
            }
        });
        app[list].on_dbl_click.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.activate_selected(ide, app)
            })
        });
        app[list].on_key_down.set(move |app, sender, a| {
            let act: Option<fn(&mut TasksFeature, &mut Ide, &mut App)> = match a.key {
                Some(VirtualKey::RETURN) => Some(|s, ide, app| s.activate_selected(ide, app)),
                Some(VirtualKey::DELETE) => Some(|s, ide, app| s.menu(ide, app, MENU_DELETE)),
                _ => None,
            };
            if let Some(f) = act {
                a.key = None;
                queue(app, me, sender.base().id(), f);
            }
        });
        app[filter].on_change.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.refresh(ide, app)
            })
        });
        app[choice].on_change.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.refresh(ide, app)
            })
        });
        for (name, what) in [
            ("activate", MENU_ACTIVATE),
            ("deactivate", MENU_DEACTIVATE),
            ("done", usize::MAX),
            ("delete", MENU_DELETE),
        ] {
            let Some(bid) = tools.button(app, name) else {
                continue;
            };
            tools.on(app, name, move |app| {
                app.defer_until_back(bid, move |app| {
                    with_feature::<TasksFeature, _>(app, me, |s, ide, app| {
                        if what == usize::MAX {
                            s.toggle_done_selected(ide, app)
                        } else {
                            s.menu(ide, app, what)
                        }
                    });
                });
            });
        }
        let popup = app.create::<PopupMenu>(Some(me));
        for (caption, what) in [
            ("&Activate\tEnter", MENU_ACTIVATE),
            ("&Deactivate", MENU_DEACTIVATE),
            ("-", usize::MAX),
            ("Mark &Done", MENU_DONE),
            ("&Reopen", MENU_REOPEN),
            ("-", usize::MAX),
            ("Edit &Notes...", MENU_NOTES),
            ("Set Due D&ate...", MENU_DUE),
            ("Re&name...", MENU_RENAME),
            ("-", usize::MAX),
            ("De&lete\tDelete", MENU_DELETE),
        ] {
            let mi = app.create_menu_item(Some(me), popup.id(), caption);
            if what != usize::MAX {
                app[mi].on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.with_feature::<TasksFeature, _>(app, |f, ide, app| {
                            f.menu(ide, app, what)
                        });
                    });
                });
            }
        }
        app[list].popup_menu = Some(popup.id());
        self.ui = Some(Ui {
            filter,
            choice,
            list,
            status,
            tools,
        });
        let m = tokens::current().metrics;
        app[list].set_item_height(crate::a11y::scale::px(m.row_height));
    }

    /// Rebuilds the table, the tab text and the status bar.
    pub fn refresh(&mut self, ide: &mut Ide, app: &mut App) {
        let (open, caption) = match &self.store {
            Some(s) => (
                s.open_count(),
                if s.open_count() == 0 {
                    "Tasks".to_string()
                } else {
                    format!("Tasks ({} open)", s.open_count())
                },
            ),
            None => (0, "Tasks".to_string()),
        };
        let _ = open;
        if let Some(sheet) = ide.page(PAGE)
            && app[sheet].caption() != caption
        {
            app[sheet].set_caption(caption);
        }
        // The status bar.
        let text = match self.store.as_ref().and_then(|s| s.active()) {
            Some(t) => {
                let title: String = if t.title.chars().count() > 36 {
                    t.title.chars().take(35).collect::<String>() + "..."
                } else {
                    t.title.clone()
                };
                let time = tasks::format_duration(t.time_spent_secs);
                if time.is_empty() {
                    format!("Task: {title}")
                } else {
                    format!("Task: {title}  {time}")
                }
            }
            None => String::new(),
        };
        if text != self.status_text {
            self.status_text = text.clone();
            ide.set_status_item(app, STATUS, text);
        }
        let Some(u) = &self.ui else { return };
        let (list, filter, choice, status) = (u.list, u.filter, u.choice, u.status);
        let query = app[filter].text().trim().to_lowercase();
        let which = app[choice].item_index();
        let picked = app[list]
            .selected()
            .and_then(|i| self.view.borrow().rows.get(i).map(|r| r.id));
        let today = tasks::today();
        let mut rows: Vec<(bool, bool, String, u64, Row)> = Vec::new();
        if let Some(s) = &self.store {
            for t in s.tasks() {
                let done = t.status == TaskStatus::Done;
                if (which == 0 && done) || (which == 1 && !done) {
                    continue;
                }
                if !query.is_empty()
                    && !t.title.to_lowercase().contains(&query)
                    && !t.notes.to_lowercase().contains(&query)
                {
                    continue;
                }
                let active = s.active_id() == Some(t.id);
                let due = match &t.due {
                    Some(d) if !done && *d < today => format!("{d} !"),
                    Some(d) => d.clone(),
                    None => String::new(),
                };
                rows.push((
                    !active,
                    done,
                    t.due.clone().unwrap_or_else(|| "9999-99-99".into()),
                    t.id,
                    Row {
                        id: t.id,
                        status: if active {
                            "Active".into()
                        } else if done {
                            "Done".into()
                        } else {
                            "Open".into()
                        },
                        title: t.title.clone(),
                        due,
                        time: tasks::format_duration(t.time_spent_secs),
                        files: t.context.len().to_string(),
                    },
                ));
            }
        }
        rows.sort_by(|a, b| (a.0, a.1, &a.2, a.3).cmp(&(b.0, b.1, &b.2, b.3)));
        let rows: Vec<Row> = rows.into_iter().map(|r| r.4).collect();
        let n = rows.len();
        let at = picked.and_then(|id| rows.iter().position(|r| r.id == id));
        self.view.borrow_mut().rows = rows;
        app[list].set_items_count(n);
        if let Some(at) = at {
            app[list].set_selected(Some(at));
        }
        app[list].ctl_mut().invalidate();
        let line = match &self.store {
            None => "  Open a folder to keep tasks for it.".to_string(),
            Some(s) if s.tasks().is_empty() => {
                "  No tasks yet: Tasks: New Task... adds one.".to_string()
            }
            Some(s) => format!(
                "  {} open, {} done",
                s.open_count(),
                s.tasks().len() - s.open_count()
            ),
        };
        if app[status].caption() != line {
            app[status].set_caption(line);
        }
        let _ = &u.tools;
    }

    fn selected_id(&self, app: &App) -> Option<u64> {
        let u = self.ui.as_ref()?;
        let at = app[u.list].selected()?;
        self.view.borrow().rows.get(at).map(|r| r.id)
    }

    fn activate_selected(&mut self, ide: &mut Ide, app: &mut App) {
        match self.selected_id(app) {
            Some(id) => {
                self.activate(ide, app, id);
            }
            None => ide.set_status(app, "Select a task first."),
        }
    }

    fn toggle_done_selected(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(id) = self.selected_id(app) else {
            return ide.set_status(app, "Select a task first.");
        };
        let done = self
            .store
            .as_ref()
            .and_then(|s| s.get(id))
            .is_some_and(|t| t.status == TaskStatus::Done);
        if done {
            self.reopen(ide, app, id);
        } else {
            self.mark_done(ide, app, id);
        }
    }

    fn menu(&mut self, ide: &mut Ide, app: &mut App, what: usize) {
        if what == MENU_DEACTIVATE {
            return self.deactivate(ide, app);
        }
        let Some(id) = self.selected_id(app) else {
            return ide.set_status(app, "Select a task first.");
        };
        match what {
            MENU_ACTIVATE => {
                self.activate(ide, app, id);
            }
            MENU_DONE => self.mark_done(ide, app, id),
            MENU_REOPEN => self.reopen(ide, app, id),
            MENU_NOTES => self.notes_dialog(ide, app, id),
            MENU_DUE => self.due_dialog(ide, app, id),
            MENU_RENAME => self.rename_dialog(ide, app, id),
            MENU_DELETE => {
                let title = self
                    .store
                    .as_ref()
                    .and_then(|s| s.get(id))
                    .map(|t| t.title.clone())
                    .unwrap_or_default();
                let ask = format!("Delete the task \"{title}\" and its saved context?");
                if app.message_dlg(
                    "Final Forge",
                    &ask,
                    MsgDlgType::Confirmation,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                ) == ModalResult::Yes
                {
                    self.delete(ide, app, id);
                }
            }
            _ => {}
        }
    }

    // ---- the dialogs (never used by the tests: they call the operations below) ----

    fn new_task_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        if self.store.is_none() {
            return ide.set_status(app, "Open a folder first: tasks belong to a project.");
        }
        if let Some(t) = input_dialog(app, "New Task", "Title of the task:", "")
            && !t.trim().is_empty()
        {
            self.new_task(ide, app, &t);
        }
    }

    fn activate_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(s) = &self.store else {
            return ide.set_status(app, "Open a folder first: tasks belong to a project.");
        };
        let open: Vec<(u64, String)> = s
            .tasks()
            .iter()
            .filter(|t| t.status == TaskStatus::Open && s.active_id() != Some(t.id))
            .map(|t| (t.id, t.title.clone()))
            .collect();
        if open.is_empty() {
            return ide.set_status(app, "No other open task: Tasks: New Task... adds one.");
        }
        let items: Vec<String> = open.iter().map(|(_, t)| t.clone()).collect();
        if let Some(i) = quick_pick_dialog(
            app,
            "Activate Task",
            "Pick the task to work on; its files open and the others close.",
            items,
            false,
        ) {
            self.activate(ide, app, open[i].0);
        }
    }

    fn rename_dialog(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        let old = self
            .store
            .as_ref()
            .and_then(|s| s.get(id))
            .map(|t| t.title.clone())
            .unwrap_or_default();
        if let Some(t) = input_dialog(app, "Rename Task", "Title:", &old) {
            self.rename(ide, app, id, &t);
        }
    }

    fn notes_dialog(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        let old = self
            .store
            .as_ref()
            .and_then(|s| s.get(id))
            .map(|t| t.notes.replace('\n', "\\n"))
            .unwrap_or_default();
        if let Some(t) = input_dialog(app, "Task Notes", "Notes (write \\n for a new line):", &old)
        {
            self.set_notes(ide, app, id, &t.replace("\\n", "\n"));
        }
    }

    fn due_dialog(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        let old = self
            .store
            .as_ref()
            .and_then(|s| s.get(id))
            .and_then(|t| t.due.clone())
            .unwrap_or_default();
        if let Some(t) = input_dialog(
            app,
            "Due Date",
            "Due date as YYYY-MM-DD, today, tomorrow or +N days (empty: none):",
            &old,
        ) {
            let t = t.trim().to_lowercase();
            let date = match t.as_str() {
                "today" => tasks::today(),
                "tomorrow" => tasks::today_plus(1),
                x if x.starts_with('+') => x[1..]
                    .trim()
                    .parse::<i64>()
                    .map(tasks::today_plus)
                    .unwrap_or_else(|_| x.to_string()),
                x => x.to_string(),
            };
            if !self.set_due(ide, app, id, &date) {
                ide.set_status(app, "That is not a date: use YYYY-MM-DD.");
            }
        }
    }
}

// ---- the operations (no dialogs) ----------------------------------------------------------------

impl TasksFeature {
    fn store_folder(&self, ide: &Ide) -> Option<PathBuf> {
        self.store_dir.clone().or_else(|| {
            ide.settings_file
                .as_ref()
                .and_then(|f| f.parent())
                .map(|d| d.join("tasks"))
        })
    }

    fn open_store(&mut self, ide: &Ide) {
        self.store = ide.session_root().map(|root| match self.store_folder(ide) {
            Some(dir) => TaskStore::load(&root, &tasks::store_file(&dir, &root)),
            None => TaskStore::new(&root),
        });
        self.last_tick = None;
        self.carry = Duration::ZERO;
        self.last_input = Some(Instant::now());
        self.context_dirty = None;
        self.store_dirty = false;
        self.last_checked = None;
        self.shown_minute = 0;
    }

    /// Saves the active task's context and everything, then lets the store go.
    fn close_store(&mut self, ide: &mut Ide, app: &mut App) {
        if self.store.is_some() {
            // The tabs of a closing project may be gone already: then the last read context stays.
            if !ide.docs.is_empty() {
                self.save_context(ide, app);
            }
            self.save_store();
        }
        self.store = None;
        self.context_dirty = None;
    }

    /// The store of the open project (`None`: no project).
    pub fn store(&self) -> Option<&TaskStore> {
        self.store.as_ref()
    }

    pub fn note_input(&mut self) {
        self.last_input = Some(Instant::now());
    }

    /// Counts `dt` of activity for the active task.
    pub fn add_active_time(&mut self, dt: Duration) {
        let Some(id) = self.store.as_ref().and_then(|s| s.active_id()) else {
            return;
        };
        self.carry += dt;
        if self.carry >= Duration::from_secs(1) {
            let secs = self.carry.as_secs();
            self.carry -= Duration::from_secs(secs);
            if let Some(s) = &mut self.store {
                s.add_time(id, secs);
            }
            self.store_dirty = true;
        }
    }

    /// Adds `secs` to the active task's time at once (tests, imports).
    pub fn add_active_time_secs(&mut self, ide: &mut Ide, app: &mut App, secs: u64) {
        if let Some(s) = &mut self.store
            && let Some(id) = s.active_id()
        {
            s.add_time(id, secs);
        }
        self.changed(ide, app);
    }

    fn save_store(&mut self) {
        self.save_failed = None;
        if let Some(s) = &self.store
            && let Err(e) = s.save()
        {
            self.save_failed = Some(e.to_string());
        }
        // A failed save stays dirty: it is tried again at the next SAVE_EVERY.
        self.store_dirty = self.save_failed.is_some();
        self.last_save = Some(Instant::now());
    }

    /// Why the last save of the task list failed (`None`: it did not).
    pub fn last_error(&self) -> Option<&str> {
        self.save_failed.as_deref()
    }

    /// The open files of the project with their carets and the tab in front.
    pub fn capture_context(&self, ide: &Ide, app: &App) -> Vec<(PathBuf, usize, usize, bool)> {
        let Some(store) = &self.store else {
            return Vec::new();
        };
        let front = ide.active_doc(app).map(|i| ide.docs[i].path.clone());
        let mut out: Vec<(PathBuf, usize, usize, bool)> = Vec::new();
        for d in ide.docs.iter().filter(|d| !d.view) {
            if !store.contains(&d.path) || out.iter().any(|o| o.0 == d.path) {
                continue;
            }
            let at = app[d.editor].caret();
            out.push((
                d.path.clone(),
                at.line,
                at.col,
                front.as_ref() == Some(&d.path),
            ));
        }
        out
    }

    /// Stores the open files as the active task's context.
    pub fn save_context(&mut self, ide: &Ide, app: &App) {
        let files = self.capture_context(ide, app);
        if let Some(s) = &mut self.store
            && let Some(id) = s.active_id()
        {
            s.set_context(id, &files);
            self.store_dirty = true;
        }
    }

    /// A file opened or edited while a task is active joins its context.
    fn join_context(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        if self.switching {
            return;
        }
        let Some(s) = &mut self.store else { return };
        let Some(id) = s.active_id() else { return };
        if s.contains(path) && s.add_context(id, path, 0, 0) {
            self.store_dirty = true;
            let _ = ide;
            let _ = app;
        }
    }

    pub fn new_task(&mut self, ide: &mut Ide, app: &mut App, title: &str) -> Option<u64> {
        let id = self.store.as_mut()?.create(title);
        self.changed(ide, app);
        ide.set_status(app, format!("Task added: {}", title.trim()));
        Some(id)
    }

    pub fn rename(&mut self, ide: &mut Ide, app: &mut App, id: u64, title: &str) -> bool {
        let ok = self.store.as_mut().is_some_and(|s| s.rename(id, title));
        self.changed(ide, app);
        ok
    }

    pub fn set_notes(&mut self, ide: &mut Ide, app: &mut App, id: u64, notes: &str) -> bool {
        let ok = self.store.as_mut().is_some_and(|s| s.set_notes(id, notes));
        self.changed(ide, app);
        ok
    }

    pub fn set_due(&mut self, ide: &mut Ide, app: &mut App, id: u64, due: &str) -> bool {
        let ok = self
            .store
            .as_mut()
            .is_some_and(|s| s.set_due(id, Some(due)));
        self.changed(ide, app);
        ok
    }

    pub fn delete(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        if self.store.as_ref().and_then(|s| s.active_id()) == Some(id) {
            self.deactivate(ide, app);
        }
        if let Some(s) = &mut self.store {
            s.delete(id);
        }
        self.changed(ide, app);
    }

    /// Done: the active task is deactivated first (its context and time are kept).
    pub fn mark_done(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        if self.store.as_ref().and_then(|s| s.active_id()) == Some(id) {
            self.deactivate(ide, app);
        }
        if let Some(s) = &mut self.store {
            s.set_done(id);
        }
        self.changed(ide, app);
        ide.set_status(app, "Task marked as done.");
    }

    pub fn reopen(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        if let Some(s) = &mut self.store {
            s.reopen(id);
        }
        self.changed(ide, app);
        ide.set_status(app, "Task opened again.");
    }

    fn changed(&mut self, ide: &mut Ide, app: &mut App) {
        self.save_store();
        self.refresh(ide, app);
    }

    pub fn deactivate(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(id) = self.store.as_ref().and_then(|s| s.active_id()) else {
            return;
        };
        let files = self.capture_context(ide, app);
        if let Some(s) = &mut self.store {
            s.set_context(id, &files);
            s.deactivate();
        }
        self.carry = Duration::ZERO;
        self.changed(ide, app);
        ide.set_status(app, "Task deactivated.");
    }

    /// Makes task `id` the active one: the old task's context and time are saved, the clean tabs
    /// outside the new context close (modified ones stay), the new context's files open.
    pub fn activate(&mut self, ide: &mut Ide, app: &mut App, id: u64) -> bool {
        let Some(store) = &self.store else {
            ide.set_status(app, "Open a folder first: tasks belong to a project.");
            return false;
        };
        let Some(task) = store.get(id).cloned() else {
            return false;
        };
        if task.status != TaskStatus::Open {
            ide.set_status(app, "That task is done: reopen it first.");
            return false;
        }
        let previous = store.active_id();
        if previous == Some(id) {
            return true;
        }
        self.switching = true;
        // (a) the old task's context.
        if previous.is_some() {
            let files = self.capture_context(ide, app);
            if let (Some(s), Some(p)) = (&mut self.store, previous) {
                s.set_context(p, &files);
            }
        }
        let wanted: Vec<(PathBuf, usize, usize, bool)> = self
            .store
            .as_ref()
            .map(|s| s.context_files(id))
            .unwrap_or_default()
            .into_iter()
            .filter(|f| f.0.is_file())
            .collect();
        let mut unsaved = 0;
        if previous.is_none() && wanted.is_empty() {
            // Nothing recorded yet: the tabs now are the context.
            let files = self.capture_context(ide, app);
            if let Some(s) = &mut self.store {
                s.set_context(id, &files);
            }
        } else {
            // (b) the clean tabs that are not in the new context.
            if previous.is_some() {
                let same = |a: &Path, b: &Path| crate::designer::workspace::same_path(a, b);
                let mut i = ide.docs.len();
                while i > 0 {
                    i -= 1;
                    let (path, pinned, editor) = {
                        let d = &ide.docs[i];
                        (d.path.clone(), d.pinned, d.editor)
                    };
                    if pinned
                        || !self.store.as_ref().is_some_and(|s| s.contains(&path))
                        || wanted.iter().any(|w| same(&w.0, &path))
                    {
                        continue;
                    }
                    if app[editor].modified() {
                        unsaved += 1;
                    } else {
                        ide.close_doc(app, i, false);
                    }
                }
            }
            // (c) the new context, the tab in front last.
            let front = wanted
                .iter()
                .position(|w| w.3)
                .unwrap_or(wanted.len().saturating_sub(1));
            let order = wanted
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != front)
                .chain(wanted.iter().enumerate().filter(|(i, _)| *i == front));
            for (_, (path, line, col, _)) in order {
                if super::super::rfm_edit::is_rfm(path) {
                    continue;
                }
                let at = if ide.doc_index(path).is_some() {
                    None
                } else {
                    Some(TextPos::new(*line, *col))
                };
                ide.open_file(app, path, at);
            }
        }
        self.switching = false;
        if let Some(s) = &mut self.store {
            s.activate(id);
        }
        self.carry = Duration::ZERO;
        self.last_unsaved = unsaved;
        self.context_dirty = None;
        self.last_checked = None;
        self.changed(ide, app);
        let mut msg = format!("Task \"{}\" is active.", task.title);
        if unsaved > 0 {
            msg.push_str(&format!(
                " {unsaved} unsaved file{} left open.",
                if unsaved == 1 { " was" } else { "s were" }
            ));
        }
        ide.set_status(app, msg);
        true
    }

    /// A task from a TODO comment: its message as the title, the comment's place as the first file.
    pub fn create_from_todo(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        message: &str,
        path: &Path,
        line: usize,
        col: usize,
    ) -> Option<u64> {
        if self.store.is_none() {
            ide.set_status(app, "Open a folder first: tasks belong to a project.");
            return None;
        }
        let title = if message.trim().is_empty() {
            format!(
                "TODO in {}",
                path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            )
        } else {
            message.trim().to_string()
        };
        let s = self.store.as_mut()?;
        let id = s.create(&title);
        s.set_context(id, &[(path.to_path_buf(), line, col, true)]);
        self.changed(ide, app);
        ide.set_status(app, format!("Task added from the TODO: {title}"));
        Some(id)
    }

    /// The text of the status bar item and the tab, for tests.
    pub fn status_text(&self) -> &str {
        &self.status_text
    }

    /// The rows of the table as `status|title|due|time|files`, for tests.
    pub fn rows_text(&self) -> Vec<String> {
        self.view
            .borrow()
            .rows
            .iter()
            .map(|r| format!("{}|{}|{}|{}|{}", r.status, r.title, r.due, r.time, r.files))
            .collect()
    }

    /// Selects the row of task `id`.
    pub fn select(&mut self, app: &mut App, id: u64) {
        let at = self.view.borrow().rows.iter().position(|r| r.id == id);
        if let (Some(at), Some(u)) = (at, &self.ui) {
            app[u.list].set_selected(Some(at));
        }
    }
}

// ---- the MCP tools -------------------------------------------------------------------------------

impl Ide {
    /// `list_tasks`: the project's tasks as JSON (`status`: open (default), done, all).
    pub fn tool_list_tasks(
        &mut self,
        app: &mut App,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let which = args
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("open")
            .to_lowercase();
        let found = self.with_feature::<TasksFeature, _>(app, |f, _, _| {
            f.store().map(|s| {
                let active = s.active_id();
                s.tasks()
                    .iter()
                    .filter(|t| which == "all" || (which == "done") == (t.status == TaskStatus::Done))
                    .map(|t| {
                        serde_json::json!({
                            "id": t.id, "title": t.title, "notes": t.notes, "status": if t.status == TaskStatus::Done { "done" } else { "open" },
                            "active": active == Some(t.id), "due": t.due, "time_spent_secs": t.time_spent_secs,
                            "files": t.context.iter().map(|e| e.path.clone()).collect::<Vec<_>>(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
        });
        match found {
            None => Err("The Tasks feature is not available.".into()),
            Some(None) => Err("No project is open.".into()),
            Some(Some(list)) => {
                Ok(serde_json::json!({ "count": list.len(), "tasks": list }).to_string())
            }
        }
    }

    /// `create_task`: adds a task (not activated).
    pub fn tool_create_task(
        &mut self,
        app: &mut App,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let title = args
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            return Err("title is required".into());
        }
        let notes = args
            .get("notes")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let due = args
            .get("due")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !due.is_empty() && !tasks::valid_date(&due) {
            return Err("due must be YYYY-MM-DD".into());
        }
        let made = self.with_feature::<TasksFeature, _>(app, |f, ide, app| {
            let id = f.new_task(ide, app, &title)?;
            if !notes.is_empty() {
                f.set_notes(ide, app, id, &notes);
            }
            if !due.is_empty() {
                f.set_due(ide, app, id, &due);
            }
            Some(id)
        });
        match made {
            Some(Some(id)) => Ok(serde_json::json!({ "id": id, "title": title }).to_string()),
            Some(None) => Err("No project is open.".into()),
            None => Err("The Tasks feature is not available.".into()),
        }
    }
}
