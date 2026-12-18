//! Notification history: the bell in the status bar and the Notifications tool window.
//!
//! Every message `Ide::set_status` shows (and the failures workers used to print only to stderr)
//! is also kept in `Ide::notifications`, the last 200, with time, severity and source (see
//! `notifications.rs`, which holds the logic and its tests).  This feature shows them:
//!
//! * the **bell** (status bar, after the other panels) reads `\u{1F514} 3`; its accessible
//!   name is `Notifications, 3 unread`;
//! * **View > Tool Windows > Notifications: Show** opens the list (newest first; Time, Level,
//!   Source, Message, Action) and marks everything read.  Enter runs the entry's action ("Open
//!   Messages", "Open Output"), Delete dismisses, the tool bar has Mark All Read, Clear All, Copy,
//!   Dismiss and Run Action; the two choices filter by severity and source;
//! * an error that needs attention also shows as a **toast** in a corner of the screen (repeats
//!   are coalesced for two seconds and at most three toasts appear within ten seconds; the
//!   `notifications.toasts=off` setting turns them off).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::*;
use crate::designer::ide::iconbar::{self, IconBar, tool};
use crate::designer::ide::notifications::{self as notif, Action, ActionKind, Filter, Severity};
use ccl::comctrls::ListView;
use ccl::controls::{ControlAccess, ControlBase};
use ccl::notifier::DesktopAlert;
use ccl::stdctrls::Label;
use ccl::styles::tokens;

pub const PAGE: &str = "notifications";
pub const SHOW: &str = "Notifications.Show";
pub const MARK_READ: &str = "Notifications.MarkAllRead";
pub const CLEAR: &str = "Notifications.ClearAll";
pub const DISMISS: &str = "Notifications.Dismiss";
pub const COPY: &str = "Notifications.Copy";
pub const RUN_ACTION: &str = "Notifications.RunAction";
const STATUS: &str = "bell";
/// The idle tick.
const TICK: Duration = Duration::from_millis(150);

/// A row of the list.
#[derive(Clone, Debug, Default)]
struct Row {
    id: u64,
    clock: String,
    level: String,
    source: String,
    text: String,
    action: String,
}

#[derive(Default)]
struct View {
    rows: Vec<Row>,
}

struct Ui {
    severity: Handle<ComboBox>,
    source: Handle<ComboBox>,
    list: Handle<ListView>,
    status: Handle<Label>,
    tools: IconBar,
}

#[derive(Default)]
pub struct NotificationsFeature {
    ui: Option<Ui>,
    view: Rc<RefCell<View>>,
    /// The sources the source choice lists (after "All sources").
    sources: Vec<String>,
    seen_revision: u64,
    last_tick: Option<Instant>,
}

impl IdeFeature for NotificationsFeature {
    fn id(&self) -> &'static str {
        "notifications"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "&Notifications: Show")
                .menu("&View/Tool &Windows")
                .group(60)
                .key("Shift+Ctrl+Alt+N"),
            CommandSpec::new(MARK_READ, "Notifications: Mark All Read"),
            CommandSpec::new(CLEAR, "Notifications: Clear All"),
            CommandSpec::new(DISMISS, "Notifications: Dismiss Selected"),
            CommandSpec::new(COPY, "Notifications: Copy Selected"),
            CommandSpec::new(RUN_ACTION, "Notifications: Run Action of Selected"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Notifications",
            place: PagePlace::Bottom,
        }]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 36,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.build_ui(ide, app);
        ide.sync_notification_bell(app);
        self.refresh(ide, app);
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.execute(ide, app, SHOW);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                ide.show_page(app, PAGE);
                ide.notifications.mark_all_read();
                ide.sync_notification_bell(app);
                self.refresh(ide, app);
                if let Some(u) = &self.ui {
                    app.set_focus(u.list.id());
                }
            }
            MARK_READ => {
                ide.notifications.mark_all_read();
                ide.sync_notification_bell(app);
                self.refresh(ide, app);
                self.say(app, "Everything is marked read.");
            }
            CLEAR => {
                ide.notifications.clear();
                ide.sync_notification_bell(app);
                self.refresh(ide, app);
                self.say(app, "Notifications cleared.");
            }
            DISMISS => match self.selected_id(app) {
                Some(id) => {
                    let at = self.ui.as_ref().and_then(|u| app[u.list].selected());
                    ide.notifications.dismiss(id);
                    ide.sync_notification_bell(app);
                    self.refresh(ide, app);
                    // The next row takes the place of the dismissed one.
                    if let (Some(u), Some(at)) = (&self.ui, at) {
                        let n = self.view.borrow().rows.len();
                        if n > 0 {
                            app[u.list].set_selected(Some(at.min(n - 1)));
                        }
                    }
                    self.say(app, "Notification dismissed.");
                }
                None => self.say(app, "Select a notification first."),
            },
            COPY => match self
                .selected_id(app)
                .and_then(|id| ide.notifications.get(id))
            {
                Some(n) => {
                    let text = n.copy_text(&clock_text(n.time_ms));
                    app.set_clipboard_text(&text);
                    self.say(app, "Notification copied.");
                }
                None => self.say(app, "Select a notification first."),
            },
            RUN_ACTION => match self
                .selected_id(app)
                .and_then(|id| ide.notifications.get(id))
                .map(|n| n.action)
            {
                Some(Some(action)) => run_action(ide, app, action),
                Some(None) => self.say(app, "This notification has no action."),
                None => self.say(app, "Select a notification first."),
            },
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let now = Instant::now();
        if self.last_tick.is_some_and(|t| now.duration_since(t) < TICK) {
            return;
        }
        self.last_tick = Some(now);
        // Failures from worker threads.
        for (severity, source, text) in notif::take_worker_posts() {
            ide.notify(app, severity, &source, None, &text);
        }
        // Failures reported by code below the IDE (XCUT-11): files not saved, settings not kept.
        let below = crate::workflow::take_problems()
            .into_iter()
            .chain(crate::sqlrun::history::take_problems());
        for (source, text) in below {
            ide.notify(app, notif::Severity::Error, &source, None, &text);
        }
        // The window is in front: what arrives is read as it arrives.
        if self.front(ide, app) && ide.notifications.unread() > 0 {
            ide.notifications.mark_all_read();
            ide.sync_notification_bell(app);
        }
        if ide.notifications.revision() != self.seen_revision {
            self.refresh(ide, app);
        }
    }
}

fn run_action(ide: &mut Ide, app: &mut App, action: Action) {
    match action.kind {
        ActionKind::Pane(id) => {
            if !ide.show_pane(app, id) {
                ide.show_page(app, id);
            }
        }
        ActionKind::Command(cmd) => ide.execute(app, cmd),
    }
}

/// The local time of day of a notification.
fn clock_text(time_ms: u64) -> String {
    let age = notif::now_ms().saturating_sub(time_ms) as f64 / 1000.0;
    let at = ccl::datetime::DateTime::from_delphi(
        ccl::datetime::DateTime::now().to_delphi() - age / 86_400.0,
    );
    ccl::datetime::format("hh:nn:ss", at)
}

fn queue(
    app: &mut App,
    me: ComponentId,
    sid: ComponentId,
    f: fn(&mut NotificationsFeature, &mut Ide, &mut App),
) {
    app.defer_until_back(sid, move |app| {
        with_feature::<NotificationsFeature, _>(app, me, f);
    });
}

fn ctl(app: &mut App, id: ComponentId) -> Option<&mut ControlBase> {
    app.control_mut(id).map(|c| c.ctl_mut())
}

impl NotificationsFeature {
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
            "Notifications",
            vec![
                tool(
                    "markread",
                    "check-check",
                    "Mark All Read",
                    "",
                    "mark every notification read",
                )
                .cmd(MARK_READ),
                tool(
                    "action",
                    "play",
                    "Run Action",
                    "Enter",
                    "do what the selected notification offers (open the log, retry)",
                )
                .cmd(RUN_ACTION),
                tool(
                    "copy",
                    "copy",
                    "Copy",
                    "",
                    "copy the selected notification's text",
                )
                .cmd(COPY),
                tool(
                    "dismiss",
                    "x",
                    "Dismiss",
                    "Delete",
                    "remove the selected notification",
                )
                .cmd(DISMISS),
                iconbar::SEP,
                tool(
                    "clear",
                    "trash-2",
                    "Clear All",
                    "",
                    "remove every notification",
                )
                .cmd(CLEAR),
            ],
        );
        {
            let t = &mut app[tools.bar.typed::<ccl::comctrls::ToolBar>()];
            t.ctl.set_align(Align::Right);
            t.ctl.set_width(tools.width);
        }
        let severity = app.create_control::<ComboBox>(Some(me), row1.id());
        {
            let c = &mut app[severity];
            c.set_style(ComboBoxStyle::DropDownList);
            c.items_mut().set_from_vec(vec![
                "All severities".into(),
                "Errors".into(),
                "Warnings".into(),
                "Info".into(),
            ]);
            c.set_item_index(0);
            c.ctl.set_align(Align::Left);
            c.ctl.set_width(130);
            c.ctl.set_hint("Show only notifications of one severity");
            c.ctl.set_show_hint(true);
            c.ctl.set_accessible_name("Filter by severity");
        }
        let source = app.create_control::<ComboBox>(Some(me), row1.id());
        {
            let c = &mut app[source];
            c.set_style(ComboBoxStyle::DropDownList);
            c.items_mut().set_from_vec(vec!["All sources".into()]);
            c.set_item_index(0);
            c.ctl.set_align(Align::Left);
            c.ctl.set_width(150);
            c.ctl.set_hint("Show only notifications of one feature");
            c.ctl.set_show_hint(true);
            c.ctl.set_accessible_name("Filter by source");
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
            let fixed = fixed_columns(true);
            l.add_column("Time", fixed[0]);
            l.add_column("Level", fixed[1]);
            l.add_column("Source", fixed[2]);
            l.add_column("Message", 520);
            l.add_column("Action", fixed[3]);
            if let Some(c) = l.columns_mut().get_mut(3) {
                c.auto_size = true;
                c.min_width = 160;
            }
        }
        if let Some(c) = ctl(app, list.id()) {
            c.set_accessible_name("Notifications");
        }
        let view = self.view.clone();
        app[list].on_data.set(move |_app, _s, _c, a| {
            if let Some(r) = view.borrow().rows.get(a.index) {
                a.item.caption = r.clock.clone();
                a.item.sub_items = vec![
                    r.level.clone(),
                    r.source.clone(),
                    r.text.clone(),
                    r.action.clone(),
                ];
            }
        });
        app[list].on_dbl_click.set(move |app, sender, _| {
            queue(app, me, sender.base().id(), |s, ide, app| {
                s.execute(ide, app, RUN_ACTION)
            })
        });
        app[list].on_key_down.set(move |app, sender, a| {
            let act: Option<fn(&mut NotificationsFeature, &mut Ide, &mut App)> = match a.key {
                Some(VirtualKey::RETURN) => Some(|s, ide, app| s.execute(ide, app, RUN_ACTION)),
                Some(VirtualKey::DELETE) => Some(|s, ide, app| s.execute(ide, app, DISMISS)),
                _ => None,
            };
            if let Some(f) = act {
                a.key = None;
                queue(app, me, sender.base().id(), f);
            }
        });
        for combo in [severity, source] {
            app[combo].on_change.set(move |app, sender, _| {
                queue(app, me, sender.base().id(), |s, ide, app| {
                    s.refresh(ide, app)
                })
            });
        }
        let m = tokens::current().metrics;
        app[list].set_item_height(crate::a11y::scale::px(m.row_height));
        self.ui = Some(Ui {
            severity,
            source,
            list,
            status,
            tools,
        });
    }

    /// The rows the list shows: `(level, source, message, action)` (tests).
    pub fn rows(&self) -> Vec<(String, String, String, String)> {
        self.view
            .borrow()
            .rows
            .iter()
            .map(|r| {
                (
                    r.level.clone(),
                    r.source.clone(),
                    r.text.clone(),
                    r.action.clone(),
                )
            })
            .collect()
    }

    /// Selects row `i` of the list (tests).
    pub fn select_row(&self, app: &mut App, i: usize) {
        if let Some(u) = &self.ui {
            app[u.list].set_selected(Some(i));
        }
    }

    /// Picks the severity choice (0 all, 1 errors, 2 warnings, 3 info) and refreshes (tests).
    pub fn set_severity_filter(&mut self, ide: &mut Ide, app: &mut App, index: i32) {
        if let Some(u) = &self.ui {
            app[u.severity].set_item_index(index);
        }
        self.refresh(ide, app);
    }

    /// The text of the line under the list (tests).
    pub fn summary(&self, app: &App) -> String {
        self.ui
            .as_ref()
            .map(|u| app[u.status].caption().trim().to_string())
            .unwrap_or_default()
    }

    fn say(&self, app: &mut App, text: &str) {
        if let Some(u) = &self.ui {
            app[u.status].set_caption(format!("  {text}"));
        }
    }

    /// The notifications window is in front (its tab shown, the bottom pane open).
    fn front(&self, ide: &Ide, app: &App) -> bool {
        let Some(sheet) = ide.page(PAGE) else {
            return false;
        };
        ide.page_visible(app, PAGE)
            && app
                .get::<TabSheet>(sheet.id())
                .and_then(|s| s.ctl.parent())
                .and_then(|pc| app.get::<PageControl>(pc))
                .is_some_and(|pc| pc.active_page() == Some(sheet.id()))
            && app.control(sheet.id()).is_some_and(|c| c.ctl().visible())
            && ide
                .messages_pane
                .and_then(|p| app.control(p.id()))
                .is_none_or(|c| c.ctl().visible())
    }

    fn selected_id(&self, app: &App) -> Option<u64> {
        let u = self.ui.as_ref()?;
        let at = app[u.list].selected()?;
        self.view.borrow().rows.get(at).map(|r| r.id)
    }

    /// Rebuilds the list, the choices and the tab caption from the history.
    fn refresh(&mut self, ide: &mut Ide, app: &mut App) {
        self.seen_revision = ide.notifications.revision();
        let Some(u) = &self.ui else { return };
        let (severity, source, list, status) = (u.severity, u.source, u.list, u.status);
        // The source choice lists the sources there are (the chosen one stays chosen).
        let sources = ide.notifications.sources();
        if sources != self.sources {
            let chosen = usize::try_from(app[source].item_index())
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| self.sources.get(i).cloned());
            let mut items = vec!["All sources".to_string()];
            items.extend(sources.iter().cloned());
            let at = chosen
                .and_then(|c| sources.iter().position(|s| *s == c))
                .map_or(0, |i| i + 1);
            app[source].items_mut().set_from_vec(items);
            app[source].set_item_index(at as i32);
            self.sources = sources;
        }
        let filter = Filter {
            severity: match app[severity].item_index() {
                1 => Some(Severity::Error),
                2 => Some(Severity::Warning),
                3 => Some(Severity::Info),
                _ => None,
            },
            source: usize::try_from(app[source].item_index())
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| self.sources.get(i).cloned()),
        };
        let picked = self.selected_id(app);
        let rows: Vec<Row> = ide
            .notifications
            .filtered(&filter)
            .into_iter()
            .map(|n| Row {
                id: n.id,
                clock: clock_text(n.time_ms),
                level: n.severity.label().to_string(),
                source: n.source.clone(),
                text: {
                    let flat: String = n
                        .text
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect();
                    if n.count > 1 {
                        format!("{flat} (x{})", n.count)
                    } else {
                        flat
                    }
                },
                action: n.action.map(|a| a.label.to_string()).unwrap_or_default(),
            })
            .collect();
        let n = rows.len();
        let at = picked.and_then(|id| rows.iter().position(|r| r.id == id));
        // The Message column takes what the others leave: the Action column only has width
        // while an entry has an action.
        let fixed = fixed_columns(rows.iter().any(|r| !r.action.is_empty()));
        for (col, w) in [(0, fixed[0]), (1, fixed[1]), (2, fixed[2]), (4, fixed[3])] {
            if let Some(c) = app[list].columns_mut().get_mut(col) {
                c.width = w;
            }
        }
        self.view.borrow_mut().rows = rows;
        app[list].set_items_count(n);
        if let Some(at) = at {
            app[list].set_selected(Some(at));
        }
        app[list].ctl_mut().invalidate();
        let total = ide.notifications.len();
        let line = if total == 0 {
            "  No notifications.".to_string()
        } else if n == total {
            format!(
                "  {total} notifications, {} unread",
                ide.notifications.unread()
            )
        } else {
            format!("  {n} of {total} notifications shown")
        };
        if app[status].caption() != line {
            app[status].set_caption(line);
        }
        let _ = &self.ui.as_ref().map(|u| &u.tools);
        let unread = ide.notifications.unread();
        if let Some(sheet) = ide.page(PAGE) {
            let caption = if unread == 0 {
                "Notifications".to_string()
            } else {
                format!("Notifications ({unread})")
            };
            if app[sheet].caption() != caption {
                app[sheet].set_caption(caption);
            }
        }
        // Without an entry the action buttons rest.
        let on = at.is_some() || picked.is_none() && n > 0;
        if let Some(u) = &self.ui {
            for name in ["action", "copy", "dismiss"] {
                u.tools.set_enabled(app, name, on);
            }
            u.tools.set_enabled(app, "clear", total > 0);
            u.tools.set_enabled(app, "markread", unread > 0);
        }
    }
}

impl Ide {
    /// Records a message in the notification history without touching the status bar (a failure
    /// that today only goes to the Output pane or stderr).
    pub fn notify(
        &mut self,
        app: &mut App,
        severity: Severity,
        source: &str,
        action: Option<Action>,
        text: &str,
    ) {
        self.record_notification(app, severity, source, text, action);
    }

    /// The one place the history grows: updates the bell and shows a toast for an error that
    /// needs attention.
    pub(crate) fn record_notification(
        &mut self,
        app: &mut App,
        severity: Severity,
        source: &str,
        text: &str,
        action: Option<Action>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let pushed = self
            .notifications
            .push(notif::now_ms(), severity, source, text, action);
        self.sync_notification_bell(app);
        if pushed.toast {
            self.show_toast(app, pushed.id);
        }
    }

    /// The bell: its text and accessible name.
    pub fn sync_notification_bell(&mut self, app: &mut App) {
        let unread = self.notifications.unread();
        let text = notif::bell_text(unread);
        let name = notif::bell_name(unread);
        let (Some(status), Some(panel)) = (self.status, self.status_item_index(STATUS)) else {
            return;
        };
        if app.get::<StatusBar>(status).is_none() {
            return;
        }
        if app[status].panel_text(panel) != text {
            self.set_status_item(app, STATUS, text);
            app[status].set_panel_tip(panel, name);
            // A screen reader hears the new name.
            app.notify_accessibility(status.id(), ccl::access::AccessibilityEvent::NameChange);
        }
        app[status].set_panel_clickable(panel, true);
        // A pixel canvas draws the bell as an icon (the text keeps the emoji for a grid of
        // character cells and for the accessible name): the panel keeps room for icon and count.
        app[status].set_panel_icon(panel, Some("bell"));
        let least = if app.metrics().character_cell().is_some() {
            36
        } else {
            52
        };
        if app[status]
            .panels()
            .get(panel)
            .is_some_and(|p| p.width != least)
            && let Some(p) = app[status].panels_mut().get_mut(panel)
        {
            p.width = least;
        }
    }

    fn show_toast(&mut self, app: &mut App, id: u64) {
        if self.feature_setting("notifications.toasts") == Some("off") {
            return;
        }
        // A terminal is too short to stack toasts: they would climb over the menu bar (the bell keeps the rest).
        if app.metrics().character_cell().is_some() && !ccl::notifier::stacked_rects(app).is_empty()
        {
            return;
        }
        let Some(n) = self.notifications.get(id).cloned() else {
            return;
        };
        let me: ComponentId = self.me();
        let alert = app.create::<DesktopAlert>(Some(me));
        {
            let a = &mut app[alert];
            a.set_header_text(format!("{}: {}", n.severity.label(), n.source));
            let text: String = n.text.chars().take(240).collect();
            a.set_message_text(text);
            a.set_icon(ccl::trayicon::BalloonFlags::Error);
            a.set_display_duration(6_000);
            a.set_auto_free(true);
            a.on_message_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_feature_command(app, SHOW));
            });
        }
        app.with_taken_as::<DesktopAlert, _>(alert.id(), |app, a| a.execute(app));
    }
}

/// The widths of the fixed columns (Time, Level, Source, Action); the Message column takes the
/// rest of the list.  Action has no width while no entry has an action.
fn fixed_columns(any_action: bool) -> [i32; 4] {
    [72, 56, 90, if any_action { 100 } else { 0 }]
}

#[cfg(test)]
mod column_tests {
    use super::*;

    #[test]
    fn the_message_column_gets_the_room_the_fixed_columns_leave() {
        let with = fixed_columns(true);
        let without = fixed_columns(false);
        assert_eq!(without[3], 0, "no action column without actions");
        assert!(
            with.iter().sum::<i32>() <= 320,
            "fixed columns stay compact"
        );
        assert!(without.iter().sum::<i32>() < with.iter().sum::<i32>());
    }
}
