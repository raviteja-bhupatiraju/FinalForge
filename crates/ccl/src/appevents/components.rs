//! The components that publish the application events on a form:
//! `ApplicationEvents` and `ApplicationProperties` (feature `app-events`).

use std::any::Any;

use super::*;
use crate::actnlist::ActionArgs;
use crate::app::{App, ExceptionArgs, IdleArgs};
use crate::component::{ClassRegistry, Component, ComponentBase};
use crate::event::Event;

/// The published events of [`ApplicationEvents`] and
/// [`ApplicationProperties`].
#[derive(Debug, Default)]
pub struct AppEventSet {
    pub base: ComponentBase,
    pub on_activate: Event<()>,
    pub on_deactivate: Event<()>,
    pub on_minimize: Event<()>,
    pub on_restore: Event<()>,
    pub on_short_cut: Event<ShortCutArgs>,
    pub on_hint: Event<()>,
    pub on_show_hint: Event<ShowHintArgs>,
    pub on_idle: Event<IdleArgs>,
    pub on_exception: Event<ExceptionArgs>,
    pub on_modal_begin: Event<()>,
    pub on_modal_end: Event<()>,
    pub on_action_execute: Event<ActionArgs>,
    pub on_action_update: Event<ActionArgs>,
    pub on_setting_change: Event<SettingChangeArgs>,
    pub on_query_end_session: Event<QueryEndSessionArgs>,
    pub on_end_session: Event<()>,
    pub on_drop_files: Event<DropFilesArgs>,
    pub on_help: Event<HelpArgs>,
    pub on_active_control_change: Event<()>,
    pub on_active_form_change: Event<()>,
}

crate::published! {
    impl AppEventSet {
        @base base;
        OnActivate: Event (on_activate);
        OnDeactivate: Event (on_deactivate);
        OnMinimize: Event (on_minimize);
        OnRestore: Event (on_restore);
        OnShortCut: Event (on_short_cut);
        OnHint: Event (on_hint);
        OnShowHint: Event (on_show_hint);
        OnIdle: Event (on_idle);
        OnException: Event (on_exception);
        OnModalBegin: Event (on_modal_begin);
        OnModalEnd: Event (on_modal_end);
        OnActionExecute: Event (on_action_execute);
        OnActionUpdate: Event (on_action_update);
        OnSettingChange: Event (on_setting_change);
        OnQueryEndSession: Event (on_query_end_session);
        OnEndSession: Event (on_end_session);
        OnDropFiles: Event (on_drop_files);
        OnHelp: Event (on_help);
        OnActiveControlChange: Event (on_active_control_change);
        OnActiveFormChange: Event (on_active_form_change);
    }
}

/// Fires the event of the component's [`AppEventSet`] (found by `set`)
/// that `kind` names, with `args` cast to its argument type; `c` is out
/// of the registry and is the sender.
fn relay_set(
    c: &mut dyn Component,
    set: fn(&mut dyn Component) -> Option<&mut AppEventSet>,
    app: &mut App,
    kind: AppEventKind,
    args: &mut dyn Any,
) {
    macro_rules! go {
        ($f:ident, $t:ty) => {{
            if let Some(a) = args.downcast_mut::<$t>() {
                let Some(s) = set(c) else { return };
                let taken = std::mem::take(&mut s.$f);
                if taken.is_assigned() {
                    taken.fire(app, c, a);
                }
                if let Some(s) = set(c) {
                    s.$f.restore(taken);
                }
            }
        }};
    }
    match kind {
        AppEventKind::Activate => go!(on_activate, ()),
        AppEventKind::Deactivate => go!(on_deactivate, ()),
        AppEventKind::Minimize => go!(on_minimize, ()),
        AppEventKind::Restore => go!(on_restore, ()),
        AppEventKind::ShortCut => go!(on_short_cut, ShortCutArgs),
        AppEventKind::Hint => go!(on_hint, ()),
        AppEventKind::ShowHint => go!(on_show_hint, ShowHintArgs),
        AppEventKind::Idle => go!(on_idle, IdleArgs),
        AppEventKind::Exception => go!(on_exception, ExceptionArgs),
        AppEventKind::ModalBegin => go!(on_modal_begin, ()),
        AppEventKind::ModalEnd => go!(on_modal_end, ()),
        AppEventKind::ActionExecute => go!(on_action_execute, ActionArgs),
        AppEventKind::ActionUpdate => go!(on_action_update, ActionArgs),
        AppEventKind::SettingChange => go!(on_setting_change, SettingChangeArgs),
        AppEventKind::QueryEndSession => go!(on_query_end_session, QueryEndSessionArgs),
        AppEventKind::EndSession => go!(on_end_session, ()),
        AppEventKind::DropFiles => go!(on_drop_files, DropFilesArgs),
        AppEventKind::Help => go!(on_help, HelpArgs),
        AppEventKind::ActiveControlChange => go!(on_active_control_change, ()),
        AppEventKind::ActiveFormChange => go!(on_active_form_change, ()),
        AppEventKind::ClipboardChange => {}
    }
}

fn events_of(c: &mut dyn Component) -> Option<&mut AppEventSet> {
    if c.downcast_ref::<ApplicationEvents>().is_some() {
        return c.downcast_mut::<ApplicationEvents>().map(|e| &mut e.events);
    }
    c.downcast_mut::<ApplicationProperties>()
        .map(|p| &mut p.events)
}

/// `ApplicationEvents` (`TApplicationEvents`): the application's events
/// on a form, bindable in the designer.
#[derive(Debug, Default)]
pub struct ApplicationEvents {
    pub events: AppEventSet,
}

/// `ApplicationProperties` (LCL `TApplicationProperties`): the
/// application's events plus `Title`, `ShowHint`, `HintColor`,
/// `HintPause`, `HintShortPause`, `HintHidePause` and `HintShortCuts`,
/// applied when the form loads (and on each change at run time).
#[derive(Debug)]
pub struct ApplicationProperties {
    pub events: AppEventSet,
    pub(crate) title: String,
    pub(crate) show_hint: bool,
    pub(crate) hint_color: Color,
    pub(crate) hint_pause: i32,
    pub(crate) hint_short_pause: i32,
    pub(crate) hint_hide_pause: i32,
    pub(crate) hint_short_cuts: bool,
}

impl Default for ApplicationProperties {
    fn default() -> Self {
        ApplicationProperties {
            events: AppEventSet::default(),
            title: String::new(),
            show_hint: true,
            hint_color: Color::DEFAULT,
            hint_pause: 500,
            hint_short_pause: 50,
            hint_hide_pause: 2500,
            hint_short_cuts: true,
        }
    }
}

crate::impl_component!(
    ApplicationEvents,
    class = "ApplicationEvents",
    base = events.base
);

fn relay_events(c: &mut dyn Component, app: &mut App, kind: AppEventKind, args: &mut dyn Any) {
    relay_set(c, events_of, app, kind, args);
}

impl Component for ApplicationEvents {
    fn after_construction(&mut self, app: &mut App) {
        app.fw.listeners.push((self.events.base.id(), relay_events));
    }
}

crate::published! {
    impl ApplicationEvents {
        @base events;
    }
}

impl ApplicationProperties {
    crate::property! {
        /// `Title`: `Application.Title` (empty: left as it is).
        title, set_title: String;
        /// `ShowHint`: whether the application shows hints at all.
        show_hint, set_show_hint: bool;
        /// `HintColor` (`clDefault`: the system's).
        hint_color, set_hint_color: Color;
        /// `HintPause` in milliseconds.
        hint_pause, set_hint_pause: i32;
        /// `HintShortPause` in milliseconds.
        hint_short_pause, set_hint_short_pause: i32;
        /// `HintHidePause` in milliseconds.
        hint_hide_pause, set_hint_hide_pause: i32;
        /// `HintShortCuts`: hints name the action's shortcut.
        hint_short_cuts, set_hint_short_cuts: bool;
    }

    /// Applies the properties to the application.
    pub fn apply(&self, app: &mut App) {
        if !self.title.is_empty() {
            app.title = self.title.clone();
            let t = self.title.clone();
            app.with_ws(|_, ws| ws.set_app_title(&t));
        }
        let ms = |v: i32| std::time::Duration::from_millis(v.max(0) as u64);
        app.screen.hints_off = !self.show_hint;
        app.screen.hint_color = (self.hint_color != Color::DEFAULT).then_some(self.hint_color);
        app.screen.hint_pause = ms(self.hint_pause);
        app.screen.hint_short_pause = ms(self.hint_short_pause);
        app.screen.hint_hide_pause = ms(self.hint_hide_pause);
        app.screen.hint_short_cuts = self.hint_short_cuts;
    }
}

crate::impl_component!(
    ApplicationProperties,
    class = "ApplicationProperties",
    base = events.base
);

impl Component for ApplicationProperties {
    fn after_construction(&mut self, app: &mut App) {
        app.fw.listeners.push((self.events.base.id(), relay_events));
    }
    fn loaded(&mut self, app: &mut App) {
        if !self.events.base.is_designing() {
            self.apply(app);
        }
    }
}

crate::published! {
    impl ApplicationProperties {
        @base events;
        Title: Str (title, set_title);
        ShowHint: Bool (show_hint, set_show_hint);
        HintColor: Color (hint_color, set_hint_color);
        HintPause: Int (hint_pause, set_hint_pause);
        HintShortPause: Int (hint_short_pause, set_hint_short_pause);
        HintHidePause: Int (hint_hide_pause, set_hint_hide_pause);
        HintShortCuts: Bool (hint_short_cuts, set_hint_short_cuts);
    }
}

pub(super) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<ApplicationEvents>();
    classes.register::<ApplicationProperties>();
    crate::event::register_args_type::<ShowHintArgs>("ccl::appevents::ShowHintArgs");
    crate::event::register_args_type::<SettingChangeArgs>("ccl::appevents::SettingChangeArgs");
    crate::event::register_args_type::<QueryEndSessionArgs>("ccl::appevents::QueryEndSessionArgs");
    crate::event::register_args_type::<HelpArgs>("ccl::appevents::HelpArgs");
    crate::event::register_args_type::<IdleArgs>("ccl::app::IdleArgs");
    crate::event::register_args_type::<ExceptionArgs>("ccl::app::ExceptionArgs");
}
