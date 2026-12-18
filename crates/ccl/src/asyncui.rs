//! `async` on the UI thread and typed progress reports (feature `async-ui`;
//! the WinForms/WPF `async`/`await` + `IProgress<T>` model).
//!
//! * [`App::spawn_local`] runs a future on the UI thread: it starts at
//!   once (up to its first `.await`, as a .NET `async` handler does) and is
//!   resumed through the message loop whenever its waker fires, from any
//!   thread.  No runtime: the waker queues the next poll with an
//!   [`AppSender`], which also wakes the loop.
//! * [`run_blocking`] runs a closure on a new thread and is awaited on the
//!   UI thread (`await Task.Run(..)`); [`delay`] and [`yield_now`] too.
//!   The work itself may use std threads, rayon or tokio: only the
//!   resumption is CCL's.
//! * Inside the future, [`with_app`] reaches the application between
//!   awaits (component handles are `Copy`, so capture them).
//! * [`Progress<T>`] is a cloneable `Send` reporter: worker threads call
//!   [`Progress::report`] as often as they like and the UI-thread handler
//!   gets the latest value at most once per message cycle.
//!
//! ```ignore
//! fn button1_click(&mut self, _sender: &mut Button) {
//!     let label = self.controls().Label1;
//!     self.spawn_local(async move {
//!         let sum = ccl::asyncui::run_blocking(|| (1..=10_000_000u64).sum::<u64>()).await;
//!         ccl::asyncui::with_app(|app| app[label].set_caption(format!("{sum}")));
//!     });
//! }
//! ```

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use crate::app::{App, AppSender};

type Task = Pin<Box<dyn Future<Output = ()>>>;

/// A task's slot: its generation (a stale waker of an earlier task in the
/// slot does nothing) and the future, out while it is polled.
struct Slot {
    generation: u64,
    task: Option<Task>,
    live: bool,
    /// Woken while it was being polled (the poll pumped messages, say a
    /// modal dialog): polled again afterwards.
    woken: bool,
    /// The task's waker, made at its first poll.
    waker: Option<Waker>,
}

/// A [`Progress`] handler's place in the table.
enum HandlerSlot {
    Free,
    /// Out of the table while it runs (not reused meanwhile).
    Busy,
    Handler(Box<dyn std::any::Any>),
}

thread_local! {
    static TASKS: RefCell<Vec<Slot>> = const { RefCell::new(Vec::new()) };
    static NEXT_GENERATION: Cell<u64> = const { Cell::new(1) };
    /// The application while a task is polled (for [`with_app`]).
    static CURRENT: Cell<*mut App> = const { Cell::new(std::ptr::null_mut()) };
    /// Inside a [`with_app`] call (no nested access).
    static IN_WITH: Cell<bool> = const { Cell::new(false) };
    /// The sender of the application that spawned last (for [`spawn`]).
    static SENDER: RefCell<Option<AppSender>> = const { RefCell::new(None) };
    /// [`Progress`] handlers by id.
    static HANDLERS: RefCell<Vec<HandlerSlot>> = const { RefCell::new(Vec::new()) };
}

/// Identifies a spawned task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId {
    index: usize,
    generation: u64,
}

struct TaskWaker {
    sender: AppSender,
    id: TaskId,
    queued: AtomicBool,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        if !self.queued.swap(true, Ordering::AcqRel) {
            let me = self.clone();
            self.sender.queue(move |app| {
                me.queued.store(false, Ordering::Release);
                poll_task(app, me.id);
            });
        }
    }
}

/// Polls task `id` once with `app` as the current application.
fn poll_task(app: &mut App, id: TaskId) {
    let Some((mut task, waker)) = TASKS.with(|t| {
        let mut t = t.borrow_mut();
        let s = t.get_mut(id.index)?;
        if !s.live || s.generation != id.generation {
            return None;
        }
        let Some(task) = s.task.take() else {
            // Being polled further up the stack: poll again after it.
            s.woken = true;
            return None;
        };
        let waker = s
            .waker
            .get_or_insert_with(|| {
                Waker::from(Arc::new(TaskWaker {
                    sender: app.sender(),
                    id,
                    queued: AtomicBool::new(false),
                }))
            })
            .clone();
        Some((task, waker))
    }) else {
        return;
    };
    let mut cx = Context::from_waker(&waker);
    // CCLCORE-01: the guard restores `CURRENT`/`IN_WITH` also when the
    // future panics, so no stale `*mut App` stays behind.
    struct Restore {
        prev: *mut App,
        prev_with: bool,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            IN_WITH.with(|w| w.set(self.prev_with));
            CURRENT.with(|c| c.set(self.prev));
        }
    }
    let polled = {
        let _restore = Restore {
            prev: CURRENT.with(|c| c.replace(app as *mut App)),
            prev_with: IN_WITH.with(|w| w.replace(false)),
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            task.as_mut().poll(&mut cx).is_ready()
        }))
    };
    let done = match polled {
        Ok(done) => done,
        Err(payload) => {
            // The task is dead: retire its slot, drop the future outside the
            // table's borrow (its `Drop` may panic too), and let the message
            // loop report the panic as before.
            TASKS.with(|t| {
                let mut t = t.borrow_mut();
                if let Some(s) = t.get_mut(id.index)
                    && s.live
                    && s.generation == id.generation
                {
                    s.live = false;
                    s.waker = None;
                    s.woken = false;
                }
            });
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(task)));
            std::panic::resume_unwind(payload);
        }
    };
    // A finished or canceled task is dropped here, outside the table's
    // borrow (its captures' `Drop` may use this module).
    let (_finished, again) = TASKS.with(|t| {
        let mut t = t.borrow_mut();
        match t.get_mut(id.index) {
            Some(s) if s.live && s.generation == id.generation => {
                if done {
                    s.live = false;
                    s.waker = None;
                    (Some(task), false)
                } else {
                    s.task = Some(task);
                    (None, std::mem::take(&mut s.woken))
                }
            }
            _ => (Some(task), false),
        }
    });
    if again {
        waker.wake_by_ref();
    }
}

fn insert(task: Task) -> TaskId {
    let generation = NEXT_GENERATION.with(|g| {
        let v = g.get();
        g.set(v + 1);
        v
    });
    TASKS.with(|t| {
        let mut t = t.borrow_mut();
        let slot = Slot {
            generation,
            task: Some(task),
            live: true,
            woken: false,
            waker: None,
        };
        // A dead slot holds no future (it is dropped when the task ends or
        // is canceled), so reusing one drops nothing under the borrow.
        let index = match t.iter().position(|s| !s.live && s.task.is_none()) {
            Some(i) => {
                t[i] = slot;
                i
            }
            None => {
                t.push(slot);
                t.len() - 1
            }
        };
        TaskId { index, generation }
    })
}

impl App {
    /// Runs `fut` on the UI thread: polled now, up to its first pending
    /// `.await`, then again each time it is woken (from any thread).
    pub fn spawn_local(&mut self, fut: impl Future<Output = ()> + 'static) -> TaskId {
        SENDER.with(|s| *s.borrow_mut() = Some(self.sender()));
        let id = insert(Box::pin(fut));
        poll_task(self, id);
        id
    }
}

/// Queues `fut` to start on the UI thread of the application that last
/// called [`App::spawn_local`] or [`install`] (for code without the `App`
/// at hand); `None` when there is none (or it has ended).
pub fn spawn(fut: impl Future<Output = ()> + 'static) -> Option<TaskId> {
    let sender = SENDER.with(|s| s.borrow().clone())?;
    let id = insert(Box::pin(fut));
    if sender.queue(move |app| poll_task(app, id)) {
        Some(id)
    } else {
        cancel(id);
        None
    }
}

/// Makes [`spawn`] work before the first [`App::spawn_local`].
pub fn install(app: &App) {
    SENDER.with(|s| *s.borrow_mut() = Some(app.sender()));
}

/// Whether task `id` has not finished.
pub fn is_running(id: TaskId) -> bool {
    TASKS.with(|t| {
        t.borrow()
            .get(id.index)
            .is_some_and(|s| s.live && s.generation == id.generation)
    })
}

/// Stops task `id` (it is dropped where it waits; `CancellationToken`'s
/// effect for a UI task).
pub fn cancel(id: TaskId) -> bool {
    let (found, task) = TASKS.with(|t| {
        let mut t = t.borrow_mut();
        match t.get_mut(id.index) {
            Some(s) if s.live && s.generation == id.generation => {
                s.live = false;
                s.waker = None;
                (true, s.task.take())
            }
            _ => (false, None),
        }
    });
    // Dropped outside the table's borrow (a task canceling itself while
    // polled is dropped by `poll_task` when its poll returns).
    drop(task);
    found
}

/// Runs `f` with the application, from inside a task spawned with
/// [`App::spawn_local`] (between its awaits).  Panics elsewhere, and when
/// nested.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    let p = CURRENT.with(|c| c.get());
    assert!(
        !p.is_null(),
        "ccl::asyncui::with_app: not inside a task polled by the UI thread"
    );
    assert!(
        !IN_WITH.with(|w| w.replace(true)),
        "ccl::asyncui::with_app: nested call"
    );
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            IN_WITH.with(|w| w.set(false));
        }
    }
    let _reset = Reset;
    // SAFETY: `p` is the `&mut App` `poll_task` was called with, which is
    // not used while the task is polled; `IN_WITH` keeps it unique.
    f(unsafe { &mut *p })
}

/// The shared state of a value computed elsewhere.
struct Shared<T> {
    value: Option<T>,
    waker: Option<Waker>,
    /// The [`Completer`] was dropped without completing (its thread panicked, say).
    dropped: bool,
}

/// Completes when another thread calls [`Completer::complete`].
pub(crate) struct Pending<T> {
    shared: Arc<Mutex<Shared<T>>>,
}

/// The sending half of a [`Pending`].
pub(crate) struct Completer<T> {
    shared: Arc<Mutex<Shared<T>>>,
}

impl<T> Completer<T> {
    /// Makes the future ready with `v` and wakes its task.
    pub(crate) fn complete(&self, v: T) {
        let w = {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.value = Some(v);
            s.waker.take()
        };
        if let Some(w) = w {
            w.wake();
        }
    }
}

impl<T> Drop for Completer<T> {
    fn drop(&mut self) {
        let w = {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if s.value.is_some() {
                return;
            }
            s.dropped = true;
            s.waker.take()
        };
        // The awaiting task is woken to find out (CCLCORE-02).
        if let Some(w) = w {
            w.wake();
        }
    }
}

/// A future completed from another thread, and its completer.
pub(crate) fn pending<T>() -> (Completer<T>, Pending<T>) {
    let shared = Arc::new(Mutex::new(Shared {
        value: None,
        waker: None,
        dropped: false,
    }));
    (
        Completer {
            shared: shared.clone(),
        },
        Pending { shared },
    )
}

impl<T> Future for Pending<T> {
    type Output = T;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        match s.value.take() {
            Some(v) => Poll::Ready(v),
            None if s.dropped => {
                drop(s);
                // The task unwinds on the UI thread, where the message loop reports it.
                panic!("ccl::asyncui: the background job panicked or was dropped before completing")
            }
            None => {
                s.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Runs `f` on a new thread; awaiting it resumes the task on the UI thread
/// with the result (`await Task.Run(f)`).  A panic in `f` panics the awaiting
/// task on the UI thread ("background job panicked: ..."), which the message
/// loop reports like any other task failure.
pub fn run_blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = T> {
    let (done, fut) = pending::<Result<T, String>>();
    // CCLCORE-14: a thread the OS refuses runs the work here instead of
    // panicking (the closure is kept in a slot to get it back).
    let job = Arc::new(Mutex::new(Some((f, done))));
    #[allow(clippy::type_complexity)]
    let run = |job: &Mutex<Option<(_, Completer<Result<T, String>>)>>| {
        let taken = job.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((f, done)) = taken {
            let f: Box<dyn FnOnce() -> T> = Box::new(f);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .map_err(|p| crate::fault::panic_message(&*p));
            done.complete(r);
        }
    };
    let j = job.clone();
    let spawned = std::thread::Builder::new()
        .name("ccl-blocking".into())
        .spawn(move || run(&j));
    if spawned.is_err() {
        run(&job);
    }
    async move {
        match fut.await {
            Ok(v) => v,
            Err(msg) => panic!("background job panicked: {msg}"),
        }
    }
}

/// One timer thread serves every [`delay`] (CCLCORE-14).
struct TimerEntry {
    deadline: std::time::Instant,
    seq: u64,
    waker: Waker,
}
impl PartialEq for TimerEntry {
    fn eq(&self, o: &Self) -> bool {
        (self.deadline, self.seq) == (o.deadline, o.seq)
    }
}
impl Eq for TimerEntry {}
impl PartialOrd for TimerEntry {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for TimerEntry {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        // A min-heap on the deadline.
        (o.deadline, o.seq).cmp(&(self.deadline, self.seq))
    }
}

#[derive(Default)]
struct TimerState {
    heap: std::collections::BinaryHeap<TimerEntry>,
    seq: u64,
    started: bool,
}

struct Timer {
    state: Mutex<TimerState>,
    wake: std::sync::Condvar,
}

static TIMER: std::sync::OnceLock<Timer> = std::sync::OnceLock::new();

fn timer() -> &'static Timer {
    TIMER.get_or_init(|| Timer {
        state: Mutex::new(TimerState::default()),
        wake: std::sync::Condvar::new(),
    })
}

fn timer_thread() {
    let t = timer();
    let mut st = t.state.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let now = std::time::Instant::now();
        match st.heap.peek().map(|e| e.deadline) {
            Some(d) if d <= now => {
                if let Some(e) = st.heap.pop() {
                    // Woken outside the lock (a waker may run arbitrary code).
                    drop(st);
                    e.waker.wake();
                    st = t.state.lock().unwrap_or_else(|e| e.into_inner());
                }
            }
            Some(d) => {
                st = t
                    .wake
                    .wait_timeout(st, d - now)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            None => st = t.wake.wait(st).unwrap_or_else(|e| e.into_inner()),
        }
    }
}

/// Completes after `d` (`await Task.Delay(d)`).
pub fn delay(d: Duration) -> impl Future<Output = ()> {
    struct Delay {
        deadline: std::time::Instant,
    }
    impl Future for Delay {
        type Output = ();
        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            if std::time::Instant::now() >= self.deadline {
                return Poll::Ready(());
            }
            let t = timer();
            let mut st = t.state.lock().unwrap_or_else(|e| e.into_inner());
            if !st.started {
                let ok = std::thread::Builder::new()
                    .name("ccl-delay".into())
                    .spawn(timer_thread)
                    .is_ok();
                if !ok {
                    // No thread to wait on: the delay ends early rather than
                    // never.
                    return Poll::Ready(());
                }
                st.started = true;
            }
            st.seq += 1;
            let seq = st.seq;
            st.heap.push(TimerEntry {
                deadline: self.deadline,
                seq,
                waker: cx.waker().clone(),
            });
            drop(st);
            t.wake.notify_one();
            Poll::Pending
        }
    }
    Delay {
        deadline: std::time::Instant::now() + d,
    }
}

/// Gives the message loop a turn (`await Task.Yield()`).
pub fn yield_now() -> impl Future<Output = ()> {
    struct Yield(bool);
    impl Future for Yield {
        type Output = ();
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            if self.0 {
                return Poll::Ready(());
            }
            self.0 = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
    Yield(false)
}

// ---------------------------------------------------------------------------
// Progress<T>
// ---------------------------------------------------------------------------

struct ProgressInner<T> {
    latest: Mutex<Option<T>>,
    scheduled: AtomicBool,
    sender: AppSender,
    id: usize,
}

impl<T> Drop for ProgressInner<T> {
    fn drop(&mut self) {
        let id = self.id;
        // Freed even while its handler runs (`deliver` then drops it); the
        // handler is dropped outside the table's borrow.
        self.sender.queue(move |_| {
            let old = HANDLERS.with(|h| {
                h.borrow_mut()
                    .get_mut(id)
                    .map(|slot| std::mem::replace(slot, HandlerSlot::Free))
            });
            drop(old);
        });
    }
}

/// `IProgress<T>` / `Progress<T>`: report from any thread, handled on the
/// UI thread.  Reports are coalesced: the handler gets the latest value,
/// at most once per message cycle, so a worker may report every item.
pub struct Progress<T: Send + 'static> {
    inner: Arc<ProgressInner<T>>,
}

impl<T: Send + 'static> Clone for Progress<T> {
    fn clone(&self) -> Self {
        Progress {
            inner: self.inner.clone(),
        }
    }
}

type ProgressHandler<T> = Box<dyn FnMut(&mut App, T)>;

impl<T: Send + 'static> Progress<T> {
    /// A reporter whose values go to `handler` on `app`'s UI thread.
    pub fn new(app: &App, handler: impl FnMut(&mut App, T) + 'static) -> Self {
        let boxed: ProgressHandler<T> = Box::new(handler);
        let id = HANDLERS.with(|h| {
            let mut h = h.borrow_mut();
            let slot = HandlerSlot::Handler(Box::new(boxed));
            match h.iter().position(|s| matches!(s, HandlerSlot::Free)) {
                Some(i) => {
                    h[i] = slot;
                    i
                }
                None => {
                    h.push(slot);
                    h.len() - 1
                }
            }
        });
        Progress {
            inner: Arc::new(ProgressInner {
                latest: Mutex::new(None),
                scheduled: AtomicBool::new(false),
                sender: app.sender(),
                id,
            }),
        }
    }

    /// `Report`: `value` replaces any value not handled yet.
    pub fn report(&self, value: T) {
        *self.inner.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(value);
        if !self.inner.scheduled.swap(true, Ordering::AcqRel) {
            let inner = self.inner.clone();
            self.inner.sender.queue(move |app| deliver(app, &inner));
        }
    }
}

fn deliver<T: Send + 'static>(app: &mut App, inner: &ProgressInner<T>) {
    inner.scheduled.store(false, Ordering::Release);
    let Some(v) = inner
        .latest
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    else {
        return;
    };
    // Out of the table while it runs (it may make another `Progress`,
    // which does not take this slot meanwhile).
    let Some(mut h) = HANDLERS.with(|hs| {
        let mut hs = hs.borrow_mut();
        let slot = hs.get_mut(inner.id)?;
        match std::mem::replace(slot, HandlerSlot::Busy) {
            HandlerSlot::Handler(h) => Some(h),
            other => {
                *slot = other;
                None
            }
        }
    }) else {
        return;
    };
    if let Some(f) = h.downcast_mut::<ProgressHandler<T>>() {
        f(app, v);
    }
    // Back, unless its `Progress` was dropped meanwhile (slot freed).
    let dropped = HANDLERS.with(|hs| match hs.borrow_mut().get_mut(inner.id) {
        Some(slot @ HandlerSlot::Busy) => {
            *slot = HandlerSlot::Handler(h);
            None
        }
        _ => Some(h),
    });
    drop(dropped);
}

impl Progress<crate::taskbar::TaskbarProgress> {
    /// A reporter that shows its values on `form`'s task bar button.
    pub fn taskbar(app: &App, form: crate::component::ComponentId) -> Self {
        Progress::new(app, move |app, p| app.set_taskbar_progress(form, p))
    }
}
