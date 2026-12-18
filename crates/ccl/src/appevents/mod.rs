//! Application events: `Application.OnHint`, `OnActivate`, `OnShortCut`,
//! ... on [`App::events`], and the components that publish them on a form,
//! [`ApplicationEvents`] (VCL `TApplicationEvents`, JVCL `TJvAppEvents`)
//! and [`ApplicationProperties`] (LCL `TApplicationProperties`, which also
//! sets `Title`, `ShowHint`, `HintPause`...).
//!
//! Every application event fires the handlers in `app.events` first, then
//! each live `ApplicationEvents` / `ApplicationProperties` component, in
//! creation order.  Handlers with a `handled` flag stop the rest when they
//! set it.
//!
//! Also here: the hint pipeline (`Short|Long` hints, `OnShowHint` with a
//! [`HintInfo`], `HintShortCuts`, the [`App::set_hint_presenter`] hook a
//! custom hint window uses) and `QueueAsyncCall`.

use std::any::Any;
use std::time::Instant;

use crate::actnlist::ActionArgs;
use crate::app::{App, AppEvent};
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::types::*;
use crate::widgetset::InputEvent;

// ---------------------------------------------------------------------------
// Argument types
// ---------------------------------------------------------------------------

/// `OnShortCut` (application and form): a key before anything else sees
/// it; `handled` swallows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ShortCutArgs {
    pub key: VirtualKey,
    pub shift: ShiftState,
    pub handled: bool,
}

/// A key hook of a component class (the command palette's shortcut): runs
/// after `Application.OnShortCut` and the form's `OnShortCut`, before the
/// focused control; `true` swallows the key.  Gets the active (or modal)
/// form.
pub type ShortCutHook = fn(&mut App, Option<ComponentId>, VirtualKey, ShiftState) -> bool;

thread_local! {
    static SHORT_CUT_HOOKS: std::cell::RefCell<Vec<ShortCutHook>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Adds a [`ShortCutHook`] (once: adding it again does nothing).
pub fn add_short_cut_hook(f: ShortCutHook) {
    SHORT_CUT_HOOKS.with(|h| {
        let mut h = h.borrow_mut();
        if !h.iter().any(|g| std::ptr::fn_addr_eq(*g, f)) {
            h.push(f);
        }
    });
}

/// `THintInfo`: what the hint about to show is and where.
#[derive(Clone, Debug, PartialEq)]
pub struct HintInfo {
    /// The control the hint is for.
    pub hint_control: ComponentId,
    /// The form and the mouse position in its client coordinates.
    pub form: ComponentId,
    pub hint_pos: Point,
    /// The hint text (the short part of `Short|Long`).
    pub hint_str: String,
    /// The widest the hint window may be (0: no limit).
    pub hint_max_width: i32,
    /// `None`: `Application.HintColor`.
    pub hint_color: Option<Color>,
    /// How long it stays (`HintHidePause`).
    pub hide_timeout: std::time::Duration,
    /// Shows again when the mouse leaves this rectangle of the control
    /// (client coordinates; empty: the whole control).
    pub cursor_rect: Rect,
}

/// `OnShowHint` (`CM_HINTSHOW`): change the text or the [`HintInfo`], or
/// clear `can_show`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShowHintArgs {
    pub hint_str: String,
    pub can_show: bool,
    pub info: HintInfo,
}

/// `OnSettingChange`: a system setting changed (`section` is `"Theme"`
/// when the color theme did); `dark_mode` is the desktop's now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingChangeArgs {
    pub section: String,
    pub dark_mode: bool,
}

/// `OnQueryEndSession`: clear `can_end` to ask the system to wait.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryEndSessionArgs {
    pub can_end: bool,
}

/// `OnHelp` (F1, `Application.HelpContext/HelpKeyword`): the topic asked
/// for; set `handled` when shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HelpArgs {
    pub help_type: Option<crate::controls::HelpType>,
    pub context: i32,
    pub keyword: String,
    /// The control F1 was pressed on.
    pub control: Option<ComponentId>,
    pub handled: bool,
}

/// `OnDropFiles` (form and application): files dropped from the desktop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DropFilesArgs {
    pub files: Vec<String>,
    /// Where, in the form's client coordinates.
    pub pos: Point,
    /// The form they were dropped on.
    pub form: Option<ComponentId>,
}

/// `Hint` text before the `|` (`GetShortHint`): what the hint window
/// shows.
pub fn get_short_hint(hint: &str) -> &str {
    hint.split_once('|').map_or(hint, |(s, _)| s)
}

/// `Hint` text after the `|` (`GetLongHint`), or all of it: what
/// `Application.Hint` (a status bar) shows.
pub fn get_long_hint(hint: &str) -> &str {
    hint.split_once('|').map_or(hint, |(_, l)| l)
}

// ---------------------------------------------------------------------------
// The application's events and state
// ---------------------------------------------------------------------------

/// The application events (`app.events`), beside `on_idle`,
/// `on_exception` and `on_command`, which are on [`App`] itself.
#[derive(Default)]
pub struct AppEvents {
    /// The application became active / inactive (another program's window
    /// took over).
    pub on_activate: AppEvent<()>,
    pub on_deactivate: AppEvent<()>,
    pub on_minimize: AppEvent<()>,
    pub on_restore: AppEvent<()>,
    /// Every key first (`Application.OnShortCut`).
    pub on_short_cut: AppEvent<ShortCutArgs>,
    /// A key was released (`key`, the shift state then).
    pub on_key_up: AppEvent<(VirtualKey, ShiftState)>,
    /// A mouse button went down: the control under the pointer, if any (before it takes the focus).
    pub on_pointer_down: AppEvent<Option<ComponentId>>,
    /// `Application.Hint` changed (a status bar shows it).
    pub on_hint: AppEvent<()>,
    pub on_show_hint: AppEvent<ShowHintArgs>,
    /// Any keyboard or mouse input (`OnUserInput`).
    pub on_user_input: AppEvent<InputEvent>,
    pub on_modal_begin: AppEvent<()>,
    pub on_modal_end: AppEvent<()>,
    /// Before an action without `OnExecute` runs (`handled` stops it).
    pub on_action_execute: AppEvent<ActionArgs>,
    pub on_action_update: AppEvent<ActionArgs>,
    pub on_setting_change: AppEvent<SettingChangeArgs>,
    pub on_query_end_session: AppEvent<QueryEndSessionArgs>,
    pub on_end_session: AppEvent<()>,
    pub on_drop_files: AppEvent<DropFilesArgs>,
    pub on_help: AppEvent<HelpArgs>,
    /// `Screen.OnActiveControlChange` / `OnActiveFormChange`.
    pub on_active_control_change: AppEvent<()>,
    pub on_active_form_change: AppEvent<()>,
    /// The system clipboard changed (`TJvClipboardMonitor`).
    pub on_clipboard_change: AppEvent<()>,
}

/// A custom hint window: shows `Some(info)` (return `true` when it did) or
/// hides (`None`).  See [`App::set_hint_presenter`].
pub type HintPresenter = Box<dyn FnMut(&mut App, Option<&HintInfo>) -> bool>;

/// Package F's part of the application's state.
#[derive(Default)]
pub(crate) struct Framework {
    /// `Application.Hint`.
    pub hint: String,
    /// `Application.Icon`.
    pub icon: Option<crate::graphics::Image>,
    /// Whether the application is active (`Application.Active`).
    pub inactive: bool,
    /// `QueueAsyncCall`.
    pub async_calls: Vec<crate::app::DeferredJob>,
    /// Live `ApplicationEvents` / `ApplicationProperties` / clipboard
    /// monitors, in creation order, with what hands them an event (a
    /// function of their own module, so that a program links a listener
    /// class only when it uses it).
    pub listeners: Vec<(ComponentId, Relay)>,
    pub presenter: Option<HintPresenter>,
    /// The application's own clipboard (widgetsets without one).
    pub clipboard: Vec<(String, Vec<u8>)>,
    pub clipboard_seq: u64,
    pub clipboard_seen: Option<u64>,
    /// Hands a notification-area event to its `TrayIcon` (installed by the
    /// first tray icon shown, so that only programs with one link the
    /// class).
    pub tray: Option<fn(&mut App, ComponentId, crate::trayicon::TrayEvent)>,
    /// DPI handlers by form and phase (`crate::dpi`): per application, not
    /// per thread, as ids are only unique inside one registry (CCLCORE-12).
    pub dpi_handlers: Vec<(ComponentId, bool, crate::dpi::DpiHandler)>,
    /// The busy tests of bound actions (`crate::commands`).
    #[cfg(feature = "commands")]
    pub busy_tests: Vec<(ComponentId, std::rc::Rc<dyn Fn() -> bool>)>,
}

/// Hands application event `kind` (with its arguments) to a listening
/// component.
pub(crate) type Relay = fn(&mut dyn Component, &mut App, AppEventKind, &mut dyn Any);

/// Which application event fires (what the relay to the components
/// dispatches on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppEventKind {
    Activate,
    Deactivate,
    Minimize,
    Restore,
    ShortCut,
    Hint,
    ShowHint,
    Idle,
    Exception,
    ModalBegin,
    ModalEnd,
    ActionExecute,
    ActionUpdate,
    SettingChange,
    QueryEndSession,
    EndSession,
    DropFiles,
    Help,
    ActiveControlChange,
    ActiveFormChange,
    ClipboardChange,
}

impl App {
    /// Fires the argument-less application event `kind`.
    pub(crate) fn notify_app(&mut self, kind: AppEventKind) {
        let field: fn(&mut App) -> &mut AppEvent<()> = match kind {
            AppEventKind::Activate => |a| &mut a.events.on_activate,
            AppEventKind::Deactivate => |a| &mut a.events.on_deactivate,
            AppEventKind::Minimize => |a| &mut a.events.on_minimize,
            AppEventKind::Restore => |a| &mut a.events.on_restore,
            AppEventKind::Hint => |a| &mut a.events.on_hint,
            AppEventKind::ModalBegin => |a| &mut a.events.on_modal_begin,
            AppEventKind::ModalEnd => |a| &mut a.events.on_modal_end,
            AppEventKind::EndSession => |a| &mut a.events.on_end_session,
            AppEventKind::ActiveControlChange => |a| &mut a.events.on_active_control_change,
            AppEventKind::ActiveFormChange => |a| &mut a.events.on_active_form_change,
            AppEventKind::ClipboardChange => |a| &mut a.events.on_clipboard_change,
            _ => return,
        };
        AppEvent::fire(self, field, &mut ());
        self.relay(kind, &mut ());
    }

    /// Fires application event `kind` with arguments: `app.events` first,
    /// then the components.
    pub(crate) fn fire_app<A: 'static>(
        &mut self,
        kind: AppEventKind,
        field: fn(&mut App) -> &mut AppEvent<A>,
        args: &mut A,
    ) {
        AppEvent::fire(self, field, args);
        self.relay(kind, args);
    }

    /// Hands event `kind` to every listening component.
    pub(crate) fn relay(&mut self, kind: AppEventKind, args: &mut dyn Any) {
        if self.fw.listeners.is_empty() {
            return;
        }
        for (id, relay) in self.fw.listeners.clone() {
            if handled(args) {
                break;
            }
            self.with_taken(id, |app, c| {
                if !c.base().is_designing() {
                    relay(c, app, kind, args);
                }
            });
        }
    }

    /// `QueueAsyncCall`: runs `f` once the current handler and the queued
    /// messages are done (in the next `process_messages`).
    pub fn queue_async_call(&mut self, f: impl FnOnce(&mut App) + 'static) {
        self.fw.async_calls.push(Box::new(f));
    }

    pub(crate) fn run_async_calls(&mut self) {
        for _ in 0..64 {
            if self.fw.async_calls.is_empty() {
                return;
            }
            for f in std::mem::take(&mut self.fw.async_calls) {
                f(self);
            }
        }
    }

    /// `Application.OnShortCut`, then the form's `OnShortCut`: whether one
    /// took the key.
    pub(crate) fn short_cut(
        &mut self,
        form: Option<ComponentId>,
        key: VirtualKey,
        shift: ShiftState,
    ) -> bool {
        let mut args = ShortCutArgs {
            key,
            shift,
            handled: false,
        };
        self.fire_app(
            AppEventKind::ShortCut,
            |a| &mut a.events.on_short_cut,
            &mut args,
        );
        if args.handled {
            return true;
        }
        if let Some(f) = form.filter(|f| {
            self.form(*f)
                .is_some_and(|x| x.form().on_short_cut.is_assigned())
        }) {
            self.with_taken(f, |app, c| {
                if let Some(fc) = c.as_form_mut() {
                    fc.short_cut(app, &mut args);
                }
            });
        }
        if args.handled {
            return true;
        }
        let hooks: Vec<ShortCutHook> = SHORT_CUT_HOOKS.with(|h| h.borrow().clone());
        hooks.into_iter().any(|f| f(self, form, key, shift))
    }

    // ---- hints ----------------------------------------------------------

    /// `Application.Hint`: the long hint of the control under the mouse
    /// (a status bar shows it from `OnHint`).
    pub fn hint(&self) -> &str {
        &self.fw.hint
    }

    /// Sets `Application.Hint`; `OnHint` fires when it changes.
    pub fn set_hint(&mut self, hint: &str) {
        if self.fw.hint != hint {
            self.fw.hint = hint.to_string();
            self.notify_app(AppEventKind::Hint);
        }
    }

    /// `CancelHint`: hides the hint and shows none until the mouse moves
    /// to another control.
    pub fn cancel_hint(&mut self) {
        self.hide_hint();
        self.screen.hint_done = true;
    }

    /// `ActivateHint`: shows the hint of the control under `pos` (client
    /// coordinates of `form`) now.
    pub fn activate_hint(&mut self, form: ComponentId, pos: Point) {
        self.hide_hint();
        let Some((c, _)) = self.control_at_pos(form, pos) else {
            return;
        };
        if let Some((control, text)) = self.hint_control(c) {
            self.show_hint_for(control, &text, form, pos);
        }
    }

    /// Installs a custom hint window (`HintWindowClass`, E12's
    /// `CustomHint`): it is asked to show each hint and to hide it; when it
    /// returns `false` the widgetset's hint window is used.
    pub fn set_hint_presenter(&mut self, presenter: Option<HintPresenter>) {
        self.fw.presenter = presenter;
    }

    /// Gives a hint to the presenter; whether it took it.
    pub(crate) fn present_hint(&mut self, info: Option<&HintInfo>) -> bool {
        let Some(mut p) = self.fw.presenter.take() else {
            return false;
        };
        let r = p(self, info);
        if self.fw.presenter.is_none() {
            self.fw.presenter = Some(p);
        }
        r
    }

    /// Where the hint of `control` is anchored: the control's rectangle in `info.form`'s client coordinates
    /// (a hint of a place in it: `info.cursor_rect`, or the pointer alone; a tall control is a surface and
    /// gets the pointer alone too).
    fn hint_anchor_of(
        &self,
        control: ComponentId,
        drop_down: bool,
        info: &HintInfo,
    ) -> crate::hintplace::HintAnchor {
        use crate::hintplace::{HintAnchor, MAX_OWNER_HEIGHT};
        let follows = self
            .control(control)
            .is_some_and(|c| c.hint_follows_pointer());
        let owner = self.control(control).and_then(|c| {
            // The control's top-left, not its client area's (a frame of its own is part of it).
            let o = c.client_origin();
            let origin = self.client_to_form(control, Point::new(-o.x, -o.y));
            let whole = Rect::bounds(origin.x, origin.y, c.ctl().width(), c.ctl().height());
            let part = info.cursor_rect;
            if !part.is_empty() {
                Some(part.offset(origin.x, origin.y))
            } else if follows {
                None
            } else {
                Some(whole)
            }
        });
        HintAnchor {
            owner: owner.filter(|r| !r.is_empty() && r.height() <= MAX_OWNER_HEIGHT),
            pointer: info.hint_pos,
            drop_down,
        }
    }

    /// Shows the hint `text` of `control`: the short part, with the
    /// action's shortcut (`HintShortCuts`), after `OnShowHint` and the
    /// control's `hint_show` had their say.
    pub(crate) fn show_hint_for(
        &mut self,
        control: ComponentId,
        text: &str,
        form: ComponentId,
        pos: Point,
    ) {
        let mut short = get_short_hint(text).to_string();
        let action = self.control(control).and_then(|c| c.ctl().action());
        if let Some(a) = action {
            let mut args = crate::actnlist::ActionHintArgs {
                hint: short.clone(),
                can_show: true,
            };
            self.with_taken_as::<crate::actnlist::Action, _>(a, |app, act| {
                crate::fire!(act.on_hint, app, act, &mut args)
            });
            if !args.can_show {
                self.screen.hint_done = true;
                return;
            }
            short = args.hint;
            if self.screen.hint_short_cuts
                && let Some(sc) = self
                    .get::<crate::actnlist::Action>(a)
                    .map(|a| a.shortcut())
                    .filter(|s| s.key.is_some())
            {
                short = format!("{short} ({sc})");
            }
        }
        let info = HintInfo {
            hint_control: control,
            form,
            hint_pos: pos,
            hint_str: short.clone(),
            hint_max_width: 0,
            hint_color: self.screen.hint_color,
            hide_timeout: self.screen.hint_hide_pause,
            cursor_rect: Rect::default(),
        };
        let mut args = ShowHintArgs {
            hint_str: short,
            can_show: true,
            info,
        };
        self.with_taken(control, |app, c| {
            if let Some(c) = c.as_control_mut() {
                c.hint_show(app, &mut args);
            }
        });
        if args.can_show {
            self.fire_app(
                AppEventKind::ShowHint,
                |a| &mut a.events.on_show_hint,
                &mut args,
            );
        }
        if !args.can_show || args.hint_str.is_empty() {
            self.screen.hint_done = true;
            return;
        }
        args.info.hint_str = args.hint_str.clone();
        let state = self.control(control).and_then(|c| c.drop_down_state());
        if state == Some(true) {
            // The list is open: a hint would cover it.
            self.screen.hint_done = true;
            return;
        }
        self.screen.hint_anchor = Some(self.hint_anchor_of(control, state.is_some(), &args.info));
        self.screen.hint = Some((args.hint_str.clone(), Instant::now()));
        if !self.present_hint(Some(&args.info)) {
            let (text, form, p) = (args.hint_str, args.info.form, args.info.hint_pos);
            self.with_ws(|app, ws| ws.show_hint(app, Some(&text), form, p));
        }
    }

    // ---- window and session events ------------------------------------

    /// A form's window state changed: `OnWindowStateChange`, and for the
    /// main form `Application.OnMinimize` / `OnRestore`.
    pub(crate) fn window_state_changed(
        &mut self,
        form: ComponentId,
        old: WindowState,
        new: WindowState,
    ) {
        self.with_taken(form, |app, c| {
            if let Some(f) = c.as_form_mut() {
                f.window_state_change(app);
            }
        });
        if self.main_form() == Some(form) {
            if new == WindowState::Minimized {
                self.notify_app(AppEventKind::Minimize);
            } else if old == WindowState::Minimized {
                self.notify_app(AppEventKind::Restore);
            }
        }
        self.sync();
    }

    /// `Application.Minimize`: the main form goes to the task bar.
    pub fn minimize(&mut self) {
        let Some(m) = self.main_form() else { return };
        let old = self.form(m).map(|f| f.form().window_state());
        if old == Some(WindowState::Minimized) {
            return;
        }
        if let Some(f) = self.form_mut(m) {
            f.form_mut().set_window_state(WindowState::Minimized);
        }
        self.window_state_changed(
            m,
            old.unwrap_or(WindowState::Normal),
            WindowState::Minimized,
        );
    }

    /// `Application.Restore`: the main form comes back from the task bar.
    pub fn restore(&mut self) {
        let Some(m) = self.main_form() else { return };
        if self.form(m).map(|f| f.form().window_state()) != Some(WindowState::Minimized) {
            return;
        }
        if let Some(f) = self.form_mut(m) {
            f.form_mut().set_window_state(WindowState::Normal);
        }
        self.window_state_changed(m, WindowState::Minimized, WindowState::Normal);
    }

    /// `Application.BringToFront`: the active (or main) form to the front.
    pub fn bring_app_to_front(&mut self) {
        let Some(f) = self.screen.active_form().or(self.main_form()) else {
            return;
        };
        self.with_ws(|app, ws| ws.bring_to_front(app, f));
    }

    /// `Application.Active`.
    pub fn active(&self) -> bool {
        !self.fw.inactive
    }

    pub(crate) fn app_activated(&mut self, active: bool) {
        if self.fw.inactive != active {
            return;
        }
        self.fw.inactive = !active;
        if !active {
            self.cancel_hint();
        }
        self.notify_app(if active {
            AppEventKind::Activate
        } else {
            AppEventKind::Deactivate
        });
        self.sync();
    }

    pub(crate) fn setting_changed(&mut self, section: String) {
        if matches!(section.as_str(), "Accent" | "Theme") {
            // `clAccent` asks the widgetset (or the system) again.
            let accent = self.ws_ref().and_then(|ws| ws.accent_color()).map(|c| {
                let (r, g, b) = c.to_rgb_default();
                u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
            });
            crate::types::set_accent_rgb(accent);
        }
        crate::visuals::settings_changed();
        crate::styles::setting_changed(self, &section);
        #[cfg(feature = "material")]
        crate::material::setting_changed(self, &section);
        // Forms with chrome of their own follow the desktop (`tbSystem`,
        // `clAccent`, high contrast).
        let forms: Vec<ComponentId> = self
            .screen
            .forms()
            .iter()
            .copied()
            .filter(|f| self.form(*f).is_some_and(|f| f.form().has_custom_chrome()))
            .collect();
        for f in forms {
            if let Some(c) = self.control_mut(f) {
                c.ctl_mut()
                    .mark_dirty(crate::controls::Dirty::CONTENT | crate::controls::Dirty::PAINT);
            }
        }
        let mut args = SettingChangeArgs {
            section,
            dark_mode: self.dark_mode(),
        };
        self.fire_app(
            AppEventKind::SettingChange,
            |a| &mut a.events.on_setting_change,
            &mut args,
        );
        self.request_paint();
        self.sync();
        #[cfg(feature = "layout-core")]
        for form in self.screen.forms().to_vec() {
            self.refresh_form_configuration(form);
        }
    }

    /// `OnQueryEndSession`: whether the application lets the session end.
    pub(crate) fn query_end_session(&mut self) -> bool {
        let mut args = QueryEndSessionArgs { can_end: true };
        self.fire_app(
            AppEventKind::QueryEndSession,
            |a| &mut a.events.on_query_end_session,
            &mut args,
        );
        args.can_end
    }

    pub(crate) fn end_session(&mut self) {
        self.notify_app(AppEventKind::EndSession);
        self.terminate();
    }

    /// Files dropped on `form`: its `OnDropFiles` (when `AllowDropFiles`),
    /// then `Application.OnDropFiles`.
    pub(crate) fn drop_files(&mut self, form: ComponentId, files: Vec<String>, pos: Point) {
        let mut args = DropFilesArgs {
            files,
            pos,
            form: Some(form),
        };
        let allowed = self.form(form).is_some_and(|f| f.form().allow_drop_files());
        if allowed {
            self.with_taken(form, |app, c| {
                if let Some(f) = c.as_form_mut() {
                    f.drop_files(app, &mut args);
                }
            });
        }
        self.fire_app(
            AppEventKind::DropFiles,
            |a| &mut a.events.on_drop_files,
            &mut args,
        );
        self.sync();
    }

    /// A right click on `form`'s menu bar: its `OnMenuBarContext`.
    pub(crate) fn menu_bar_context(&mut self, form: ComponentId, pos: Point) {
        let mut args = crate::forms::MenuBarContextArgs { pos };
        self.with_taken(form, |app, c| {
            if let Some(f) = c.as_form_mut() {
                f.menu_bar_context(app, &mut args);
            }
        });
        self.sync();
    }

    /// F1 on `near`: the `HelpContext`/`HelpKeyword` of it or the nearest
    /// parent with one goes to `Application.OnHelp`.  Whether a handler
    /// showed it.
    pub(crate) fn help_for(&mut self, near: Option<ComponentId>) -> bool {
        let mut cur = near;
        let mut args = HelpArgs {
            control: near,
            ..Default::default()
        };
        while let Some(c) = cur.and_then(|i| self.control(i)) {
            let b = c.ctl();
            if b.help_context() != 0 || !b.help_keyword().is_empty() {
                args.help_type = Some(b.help_type());
                args.context = b.help_context();
                args.keyword = b.help_keyword().to_string();
                break;
            }
            cur = b.parent();
        }
        if args.help_type.is_none() {
            return false;
        }
        self.fire_app(AppEventKind::Help, |a| &mut a.events.on_help, &mut args);
        args.handled
    }

    /// `Application.HelpContext`: asks `OnHelp` for topic `context`.
    pub fn help_context(&mut self, context: i32) -> bool {
        let mut args = HelpArgs {
            help_type: Some(crate::controls::HelpType::Context),
            context,
            ..Default::default()
        };
        self.fire_app(AppEventKind::Help, |a| &mut a.events.on_help, &mut args);
        args.handled
    }

    /// `Application.HelpKeyword`: asks `OnHelp` for topic `keyword`.
    pub fn help_keyword(&mut self, keyword: &str) -> bool {
        let mut args = HelpArgs {
            help_type: Some(crate::controls::HelpType::Keyword),
            keyword: keyword.to_string(),
            ..Default::default()
        };
        self.fire_app(AppEventKind::Help, |a| &mut a.events.on_help, &mut args);
        args.handled
    }

    // ---- application properties ---------------------------------------

    /// `Application.Icon`.
    pub fn icon(&self) -> Option<&crate::graphics::Image> {
        self.fw.icon.as_ref()
    }

    /// Sets `Application.Icon` (the icon of forms without their own).
    pub fn set_icon(&mut self, icon: Option<crate::graphics::Image>) {
        self.fw.icon = icon;
        self.with_ws(|app, ws| ws.set_app_icon(app, app.fw.icon.as_ref()));
    }

    /// `Application.ExeName`: the program's path.
    pub fn exe_name(&self) -> String {
        std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// `Application.MessageBox`: `text` under `caption` with `buttons`.
    pub fn message_box(
        &mut self,
        text: &str,
        caption: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
    ) -> ModalResult {
        let caption = if caption.is_empty() {
            self.title.clone()
        } else {
            caption.to_string()
        };
        self.message_dlg(&caption, text, dlg_type, buttons)
    }
}

/// Whether `args` is an event argument whose `handled` flag is set (the
/// relay stops then).
fn handled(args: &dyn Any) -> bool {
    if let Some(a) = args.downcast_ref::<ShortCutArgs>() {
        return a.handled;
    }
    if let Some(a) = args.downcast_ref::<ActionArgs>() {
        return a.handled;
    }
    if let Some(a) = args.downcast_ref::<HelpArgs>() {
        return a.handled;
    }
    false
}

// ---------------------------------------------------------------------------

#[cfg(feature = "app-events")]
pub mod components;
#[cfg(feature = "app-events")]
pub use components::*;

/// The argument types of the events every control and form publishes
/// (for the IDE's handler stubs), and the components with the feature.
pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    #[cfg(feature = "app-events")]
    components::register_classes(classes);
    let _ = classes;
    crate::event::register_args_type::<ShortCutArgs>("ccl::appevents::ShortCutArgs");
    crate::event::register_args_type::<DropFilesArgs>("ccl::appevents::DropFilesArgs");
    crate::event::register_args_type::<crate::controls::ContextPopupArgs>(
        "ccl::controls::ContextPopupArgs",
    );
    crate::event::register_args_type::<crate::dragdrop::StartDragArgs>(
        "ccl::dragdrop::StartDragArgs",
    );
    crate::event::register_args_type::<crate::dragdrop::DragOverArgs>(
        "ccl::dragdrop::DragOverArgs",
    );
    crate::event::register_args_type::<crate::dragdrop::DragDropArgs>(
        "ccl::dragdrop::DragDropArgs",
    );
    crate::event::register_args_type::<crate::dragdrop::EndDragArgs>("ccl::dragdrop::EndDragArgs");
    crate::event::register_args_type::<crate::actnlist::ActionHintArgs>(
        "ccl::actnlist::ActionHintArgs",
    );
}
