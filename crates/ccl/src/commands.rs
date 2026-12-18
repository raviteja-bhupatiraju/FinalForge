//! Commands (WPF `ICommand`, `RelayCommand`, `AsyncRelayCommand`) on top
//! of CCL's actions (feature `commands`).
//!
//! An [`Action`] already is a command: buttons, menu items and tool
//! buttons link to it (`Action = Action1`), it has a shortcut, and its
//! `OnUpdate` decides `Enabled` (`CanExecute`).  This module adds:
//!
//! - [`CommandAction`], a standard action class (`object Save1:
//!   CommandAction` in an `.rfm`) with a `Parameter` property
//!   (`CommandParameter`): [`parameter`], [`set_parameter`],
//!   [`execute_with`].
//! - Code sugar: [`relay`] / [`bind`] (execute + can-execute closures),
//!   [`can_execute`] (an `OnUpdate` that sets `Enabled`), and commands
//!   that disable themselves while their work runs: [`bind_async`] (a
//!   future on the UI thread, feature `async-ui`) and [`bind_thread`] (a
//!   [`ThreadComponent`] job).
//!
//! Key bindings without a menu item need nothing new: any action's
//! `ShortCut`/`SecondaryShortCuts` fire it from anywhere in the program
//! ([`App::is_shortcut`]); give a `CommandAction` per key a different
//! `Parameter` for WPF's `KeyBinding.CommandParameter`.

#[cfg(feature = "async-ui")]
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::actnlist::{Action, StandardAction, register_standard_action};
use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId, Handle};
use crate::extra::thread::{ThreadComponent, ThreadContext};
use crate::reflect::Value;

/// The properties a `CommandAction` adds to an [`Action`].
#[derive(Debug, Default)]
pub struct CommandExt {
    /// `Parameter` (WPF `CommandParameter`): handed to the command's
    /// closures; streamed as a string.
    pub parameter: String,
}

crate::published! {
    impl CommandExt {
        Parameter: Str (parameter);
    }
}

/// The `CommandAction` class: a plain action with a `Parameter`.  It has
/// no target of its own; its `OnExecute`/`OnUpdate` (or the closures of
/// [`bind`]) are the command.
pub struct CommandActionClass;

/// The `CommandAction` standard action class.
pub static COMMAND_ACTION: CommandActionClass = CommandActionClass;

impl StandardAction for CommandActionClass {
    fn class_name(&self) -> &'static str {
        "CommandAction"
    }
    fn category(&self) -> &'static str {
        "Commands"
    }
    fn init(&self, action: &mut Action) {
        action.set_disable_if_no_handler(false);
    }
    fn handles_target(&self, _app: &App, _target: ComponentId) -> bool {
        false
    }
    fn execute_target(&self, _app: &mut App, _action: &mut Action, _target: ComponentId) {}
    fn extension(&self) -> Option<Box<dyn crate::actnlist::ActionExt>> {
        Some(Box::new(CommandExt::default()))
    }
}

/// Registers `CommandAction` (an `.rfm` with `object X: CommandAction`
/// loads into an [`App::lean`] program after this call).
pub fn register_classes(classes: &mut ClassRegistry) {
    register_standard_action(classes, &COMMAND_ACTION);
}

/// A new `CommandAction` owned by `owner`.
pub fn create_command(app: &mut App, owner: Option<ComponentId>, name: &str) -> Handle<Action> {
    let mut a: Box<dyn Component> = Box::new(Action::standard(&COMMAND_ACTION));
    a.base_mut().name = name.to_string();
    app.insert_boxed(a, owner).typed()
}

/// An action's `Parameter`: a `CommandAction`'s, else `Value::Nil`.
pub fn parameter(action: &Action) -> Value {
    action
        .ext::<CommandExt>()
        .map_or(Value::Nil, |x| Value::Str(x.parameter.clone()))
}

/// Sets a `CommandAction`'s `Parameter` (`false`: not a `CommandAction`).
pub fn set_parameter(action: &mut Action, value: impl Into<String>) -> bool {
    match action.ext_mut::<CommandExt>() {
        Some(x) => {
            x.parameter = value.into();
            true
        }
        None => false,
    }
}

/// `Command.Execute(parameter)`: sets the action's `Parameter` (when it
/// is a `CommandAction`) and executes it.  Whether anything handled it.
pub fn execute_with(
    app: &mut App,
    action: impl Into<ComponentId>,
    parameter: impl Into<String>,
) -> bool {
    let p = parameter.into();
    app.with_taken_as::<Action, _>(action, |app, a| {
        set_parameter(a, p);
        a.update(app);
        a.execute(app)
    })
    .unwrap_or(false)
}

/// Runs `f` on action `id` if it is in the registry.
fn with_action(app: &mut App, id: ComponentId, f: impl FnOnce(&mut Action)) {
    if let Some(a) = app.get_mut::<Action>(id) {
        f(a);
    }
}

/// `CanExecute`: action `id`'s `OnUpdate` becomes `Enabled := f(app,
/// parameter)` (replacing any `OnUpdate`).
pub fn can_execute(
    app: &mut App,
    action: impl Into<ComponentId>,
    f: impl Fn(&App, &Value) -> bool + 'static,
) {
    let id = action.into();
    with_action(app, id, |a| {
        a.on_update.set(move |app, sender, _| {
            if let Some(a) = sender.downcast_mut::<Action>() {
                let ok = f(app, &parameter(a));
                a.set_enabled(ok);
            }
        });
    });
}

/// A command's can-execute test: `can(app, parameter)`.
pub type CanExecute = Box<dyn Fn(&App, &Value) -> bool>;

/// `RelayCommand`: action `id` runs `execute(app, parameter)`; with
/// `can`, it is enabled while `can(app, parameter)` holds.
pub fn bind(
    app: &mut App,
    action: impl Into<ComponentId>,
    execute: impl FnMut(&mut App, &Value) + 'static,
    can: Option<CanExecute>,
) {
    let id = action.into();
    let mut execute = execute;
    with_action(app, id, |a| {
        a.on_execute.set(move |app, sender, _| {
            let p = sender
                .downcast_ref::<Action>()
                .map_or(Value::Nil, parameter);
            execute(app, &p);
        });
    });
    if let Some(can) = can {
        can_execute(app, id, can);
    }
}

/// A new `CommandAction` whose execute and can-execute are closures
/// (`new RelayCommand(execute, canExecute)`).
pub fn relay(
    app: &mut App,
    owner: Option<ComponentId>,
    caption: &str,
    execute: impl FnMut(&mut App, &Value) + 'static,
    can: Option<CanExecute>,
) -> Handle<Action> {
    let h = create_command(app, owner, "");
    if let Some(a) = app.get_mut::<Action>(h) {
        a.set_caption(caption);
    }
    bind(app, h, execute, can);
    h
}

/// `AsyncRelayCommand`: action `id` starts the future `f(app, parameter)`
/// on the UI thread ([`App::spawn_local`]) and stays disabled until it
/// completes (and while `can`, if given, is false).
#[cfg(feature = "async-ui")]
pub fn bind_async<F, Fut>(
    app: &mut App,
    action: impl Into<ComponentId>,
    f: F,
    can: Option<CanExecute>,
) where
    F: Fn(&mut App, Value) -> Fut + 'static,
    Fut: std::future::Future<Output = ()> + 'static,
{
    let id = action.into();
    let task: Rc<Cell<Option<crate::asyncui::TaskId>>> = Rc::new(Cell::new(None));
    let busy = move |t: &Cell<Option<crate::asyncui::TaskId>>| {
        t.get().is_some_and(crate::asyncui::is_running)
    };
    let t3 = task.clone();
    set_busy_test(app, id, Rc::new(move || busy(&t3)));
    let t2 = task.clone();
    with_action(app, id, |a| {
        a.on_execute.set(move |app, sender, _| {
            if busy(&t2) {
                return;
            }
            let p = sender
                .downcast_ref::<Action>()
                .map_or(Value::Nil, parameter);
            if let Some(a) = sender.downcast_mut::<Action>() {
                a.set_enabled(false);
            }
            let fut = f(app, p);
            t2.set(Some(app.spawn_local(fut)));
        });
        a.on_update.set(move |app, sender, _| {
            if let Some(a) = sender.downcast_mut::<Action>() {
                let ok = !busy(&task) && can.as_ref().is_none_or(|c| c(app, &parameter(a)));
                a.set_enabled(ok);
            }
        });
    });
}

/// Whether an action's work still runs.
type BusyTest = Rc<dyn Fn() -> bool>;

/// Records `id`'s busy test, dropping those of destroyed actions (which
/// would otherwise pile up with every binding).
///
/// Kept in the application (`app.fw`), not per thread: ids are only unique
/// inside one registry (CCLCORE-12).  The latest binding of an action wins.
fn set_busy_test(app: &mut App, id: ComponentId, test: BusyTest) {
    let mut b = std::mem::take(&mut app.fw.busy_tests);
    b.retain(|(i, _)| app.exists(*i));
    match b.iter_mut().find(|(i, _)| *i == id) {
        Some(e) => e.1 = test,
        None => b.push((id, test)),
    }
    app.fw.busy_tests = b;
}

/// Whether the async command or thread job last started by action `id`
/// (through [`bind_async`] / [`bind_thread`]) still runs (an action
/// disabled only by its `can` is not busy).
pub fn is_busy(app: &App, action: impl Into<ComponentId>) -> bool {
    let id = action.into();
    let test = app
        .fw
        .busy_tests
        .iter()
        .find(|(i, _)| *i == id && app.exists(*i))
        .map(|(_, t)| t.clone());
    app.get::<Action>(id).is_some() && test.is_some_and(|t| t())
}

/// A command whose work runs on a [`ThreadComponent`]: executing action
/// `id` starts `job(parameter)` on `thread` and the action stays disabled
/// until that job returns (and while `can`, if given, is false).
pub fn bind_thread<J, W>(
    app: &mut App,
    action: impl Into<ComponentId>,
    thread: impl Into<ComponentId>,
    job: J,
    can: Option<CanExecute>,
) where
    J: Fn(Value) -> W + 'static,
    W: FnOnce(&ThreadContext) -> Result<(), String> + Send + 'static,
{
    let id = action.into();
    let thread = thread.into();
    let running = Arc::new(AtomicBool::new(false));
    let r3 = running.clone();
    set_busy_test(app, id, Rc::new(move || r3.load(Ordering::Acquire)));
    let r2 = running.clone();
    with_action(app, id, |a| {
        a.on_execute.set(move |app, sender, _| {
            if r2.load(Ordering::Acquire) {
                return;
            }
            let p = sender
                .downcast_ref::<Action>()
                .map_or(Value::Nil, parameter);
            let work = job(p);
            let flag = r2.clone();
            flag.store(true, Ordering::Release);
            let started = app.with_taken_as::<ThreadComponent, _>(thread, |app, t| {
                let f2 = flag.clone();
                t.execute(app, move |ctx| {
                    // Cleared even when the job panics.
                    struct Done(Arc<AtomicBool>);
                    impl Drop for Done {
                        fn drop(&mut self) {
                            self.0.store(false, Ordering::Release);
                        }
                    }
                    let _done = Done(f2);
                    work(ctx)
                })
            });
            if started.flatten().is_none() {
                flag.store(false, Ordering::Release);
            } else if let Some(a) = sender.downcast_mut::<Action>() {
                a.set_enabled(false);
            }
        });
        a.on_update.set(move |app, sender, _| {
            if let Some(a) = sender.downcast_mut::<Action>() {
                let ok = !running.load(Ordering::Acquire)
                    && can.as_ref().is_none_or(|c| c(app, &parameter(a)));
                a.set_enabled(ok);
            }
        });
    });
}
