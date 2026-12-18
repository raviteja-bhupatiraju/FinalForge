//! `Thread`: run work on background threads with `OnBegin`/`OnFinish`
//! events and `Synchronize`.
//!
//! Rust's ownership rules make the classic Delphi pattern (a thread that
//! pokes at form controls) impossible by construction: the worker gets a
//! [`ThreadContext`] with a cancel flag and an [`AppSender`], and the only
//! way back to the UI is to queue a closure that runs on the UI thread with
//! `&mut App` – exactly what `Thread.Synchronize`/`Queue` promise, now
//! enforced by the compiler.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;

use crate::app::{App, AppSender};
use crate::component::{Component, ComponentBase, ComponentId};
use crate::event::Event;

/// Handed to the worker closure.
#[derive(Clone)]
pub struct ThreadContext {
    pub thread_id: u64,
    cancel: Arc<AtomicBool>,
    sender: AppSender,
    /// The component's `ThreadDialog`.
    #[cfg_attr(not(feature = "ext-dialogs"), allow(dead_code))]
    dialog: Option<ComponentId>,
}

impl ThreadContext {
    /// `Terminated`: the component asked the worker to stop.
    pub fn is_terminated(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// `Thread.Queue`: runs `f` on the UI thread, without waiting.
    pub fn queue<F: FnOnce(&mut App) + Send + 'static>(&self, f: F) -> bool {
        self.sender.queue(f)
    }
    /// `Thread.Synchronize`: runs `f` on the UI thread and waits for it.
    /// The UI thread must be pumping messages, or this blocks forever.
    pub fn synchronize<R: Send + 'static, F: FnOnce(&mut App) -> R + Send + 'static>(
        &self,
        f: F,
    ) -> Option<R> {
        let (tx, rx) = channel();
        if !self.sender.queue(move |app| {
            let _ = tx.send(f(app));
        }) {
            return None;
        }
        rx.recv().ok()
    }
    /// Moves the bar of the component's `ThreadDialog` (and changes its
    /// text when `text` is given); nothing without one.
    #[cfg(feature = "ext-dialogs")]
    pub fn progress(&self, position: i32, text: Option<&str>) -> bool {
        let Some(d) = self.dialog else { return false };
        let text = text.map(str::to_string);
        self.sender.queue(move |app| {
            app.with_taken_as::<super::progressdlg::ProgressDialog, _>(d, |app, dlg| {
                dlg.position = position;
                if let Some(t) = text {
                    dlg.text = t;
                }
                dlg.update(app);
            });
        })
    }
}

#[derive(Clone, Debug)]
pub struct ThreadExceptionArgs {
    pub thread_id: u64,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct ThreadArgs {
    pub thread_id: u64,
}

struct Running {
    id: u64,
    cancel: Arc<AtomicBool>,
}

/// `Thread`.
pub struct ThreadComponent {
    pub(crate) base: ComponentBase,
    /// Refuse to start a second worker while one runs (`Exclusive`).
    pub(crate) exclusive: bool,
    /// `ThreadDialog`: a `ProgressDialog` shown while workers run (its
    /// Cancel terminates them).
    pub(crate) thread_dialog: Option<ComponentId>,
    running: Vec<Running>,
    next_id: u64,
    pub on_begin: Event<ThreadArgs>,
    pub on_finish: Event<ThreadArgs>,
    pub on_finish_all: Event<()>,
    pub on_exception: Event<ThreadExceptionArgs>,
}

impl std::fmt::Debug for ThreadComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ThreadComponent(running={})", self.running.len())
    }
}

impl Default for ThreadComponent {
    fn default() -> Self {
        ThreadComponent {
            base: ComponentBase::default(),
            exclusive: false,
            thread_dialog: None,
            running: Vec::new(),
            next_id: 1,
            on_begin: Event::new(),
            on_finish: Event::new(),
            on_finish_all: Event::new(),
            on_exception: Event::new(),
        }
    }
}

impl ThreadComponent {
    crate::property! {
        /// `Exclusive`: refuse to start a second worker while one runs.
        exclusive, set_exclusive: bool;
        /// `ThreadDialog`: a `ProgressDialog` shown while workers run.
        thread_dialog, set_thread_dialog: Option<ComponentId>;
    }
    /// Number of running workers (`Count`).
    pub fn count(&self) -> usize {
        self.running.len()
    }
    /// `OneThreadIsRunning`.
    pub fn one_thread_is_running(&self) -> bool {
        !self.running.is_empty()
    }
    /// `Terminate`: asks every worker to stop.
    pub fn terminate(&mut self) {
        for r in &self.running {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// `Execute`: starts `work` on a new thread.  Returns the thread id, or
    /// `None` if `exclusive` and a worker is already running.  `work`
    /// returns `Err(message)` to raise `OnException`.
    pub fn execute<F>(&mut self, app: &mut App, work: F) -> Option<u64>
    where
        F: FnOnce(&ThreadContext) -> Result<(), String> + Send + 'static,
    {
        if self.exclusive && !self.running.is_empty() {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        #[cfg(feature = "ext-dialogs")]
        let dialog = self
            .thread_dialog
            .filter(|d| app.get::<super::progressdlg::ProgressDialog>(*d).is_some());
        #[cfg(not(feature = "ext-dialogs"))]
        let dialog: Option<ComponentId> = None;
        let ctx = ThreadContext {
            thread_id: id,
            cancel: cancel.clone(),
            sender: app.sender(),
            dialog,
        };
        #[cfg_attr(not(feature = "ext-dialogs"), allow(unused_variables))]
        let first = self.running.is_empty();
        self.running.push(Running { id, cancel });
        let me = self.base.id();
        #[cfg(feature = "ext-dialogs")]
        if first && let Some(d) = dialog {
            app.with_taken_as::<super::progressdlg::ProgressDialog, _>(d, |app, dlg| {
                dlg.cancel_target = Some(me);
                dlg.show(app);
            });
        }
        crate::fire!(self.on_begin, app, self, &mut ThreadArgs { thread_id: id });
        let sender = app.sender();
        std::thread::spawn(move || {
            // A panicking worker raises OnException like an Err, so the
            // finish events still run and the worker leaves `running`.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx)))
                .unwrap_or_else(|p| {
                    let msg = p
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| p.downcast_ref::<String>().cloned());
                    Err(msg.unwrap_or_else(|| "worker thread panicked".to_string()))
                });
            sender.queue(move |app| {
                app.with_taken_as::<ThreadComponent, _>(me, |app, t| t.finished(app, id, result));
            });
        });
        Some(id)
    }

    fn finished(&mut self, app: &mut App, id: u64, result: Result<(), String>) {
        self.running.retain(|r| r.id != id);
        if let Err(message) = result {
            crate::fire!(
                self.on_exception,
                app,
                self,
                &mut ThreadExceptionArgs {
                    thread_id: id,
                    message
                }
            );
        }
        crate::fire!(self.on_finish, app, self, &mut ThreadArgs { thread_id: id });
        if self.running.is_empty() {
            #[cfg(feature = "ext-dialogs")]
            if let Some(d) = self.thread_dialog {
                app.with_taken_as::<super::progressdlg::ProgressDialog, _>(d, |app, dlg| {
                    dlg.hide(app)
                });
            }
            crate::fire!(self.on_finish_all, app, self, &mut ());
        }
    }
}

crate::impl_component!(ThreadComponent, class = "Thread", base = base);

impl Component for ThreadComponent {
    fn before_destruction(&mut self, _app: &mut App) {
        self.terminate();
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.thread_dialog == Some(component) {
            self.thread_dialog = None;
        }
    }
}

crate::published! {
    impl ThreadComponent {
        @base base;
        Exclusive: Bool (exclusive, set_exclusive);
        ThreadDialog: Ref (thread_dialog, set_thread_dialog);
        OnBegin: Event (on_begin);
        OnFinish: Event (on_finish);
        OnFinishAll: Event (on_finish_all);
        OnException: Event (on_exception);
    }
}

// ---------------------------------------------------------------------------
// N6: `Progress<T>` and `async` (feature `async-ui`)
// ---------------------------------------------------------------------------

#[cfg(feature = "async-ui")]
impl ThreadComponent {
    /// `Execute` with a typed reporter: `work` gets `progress` (a
    /// [`crate::asyncui::Progress`], made with `Progress::new`, or a
    /// `ProgressDialog::progress` / `Progress::taskbar` one) and reports
    /// as often as it likes; the UI thread sees the latest value once per
    /// message cycle.
    pub fn execute_with_progress<T, F>(
        &mut self,
        app: &mut App,
        progress: crate::asyncui::Progress<T>,
        work: F,
    ) -> Option<u64>
    where
        T: Send + 'static,
        F: FnOnce(&ThreadContext, &crate::asyncui::Progress<T>) -> Result<(), String>
            + Send
            + 'static,
    {
        self.execute(app, move |ctx| work(ctx, &progress))
    }

    /// `Execute` awaited from an `async` handler (`App::spawn_local`):
    /// `None` when `Exclusive` refused it, else a future that is ready
    /// with the worker's result when it returns (`OnFinish` fires right
    /// after).  The component's events, `ThreadDialog` and `Terminate`
    /// work as with `execute`.
    pub fn execute_async<F>(
        &mut self,
        app: &mut App,
        work: F,
    ) -> Option<impl std::future::Future<Output = Result<(), String>> + 'static + use<F>>
    where
        F: FnOnce(&ThreadContext) -> Result<(), String> + Send + 'static,
    {
        let (done, fut) = crate::asyncui::pending();
        self.execute(app, move |ctx| {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(ctx)))
                .unwrap_or_else(|_| Err("worker thread panicked".to_string()));
            done.complete(r.clone());
            r
        })?;
        Some(fut)
    }
}
