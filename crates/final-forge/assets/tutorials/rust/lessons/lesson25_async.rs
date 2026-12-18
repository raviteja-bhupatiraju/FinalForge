// Lesson 25: async/await and a tiny executor
//
// Threads (lesson 24) let the OS run code in parallel, but each thread costs
// memory (a stack of megabytes) and a context switch.  A server holding
// 100 000 mostly idle network connections cannot afford 100 000 threads.
// `async` code solves this: many tasks share a few threads, and a task that
// is waiting (for a socket, a timer) steps aside so others can run.
//
// The pieces:
//
//   Future     a value that will be ready LATER.  A trait with one method:
//                  fn poll(self: Pin<&mut Self>, cx: &mut Context) -> Poll<Output>
//              `poll` returns `Poll::Ready(value)` when done, or
//              `Poll::Pending` ("not yet; I will tell you when to try
//              again").
//   async fn   a function that returns a Future instead of running its body.
//   async { } an async block: an expression whose value is a Future.
//   .await     inside async code: poll that future; if it is Pending, pause
//              THIS task (return Pending to whoever polls us) and resume
//              here later.
//   Waker      the "tell you when to try again" part.  A pending future
//              stores the waker from the Context; when the event happens
//              (data arrived), it calls `waker.wake()`, and the executor
//              polls the task again.
//   executor   the loop that polls futures: tokio, smol, async-std,
//              embassy (embedded)...  The standard library has NONE, on
//              purpose: different programs want different executors.
//
// Crucially, futures are LAZY (like iterators): calling an async fn does
// nothing until something polls the future.  Forgetting `.await` is a
// common bug; the compiler warns "unused implementer of Future".
//
// Compared to JavaScript: JS promises start running as soon as they are
// created and the runtime is built in.  Rust futures are inert state
// machines, compiled to a struct holding the local variables live across
// each `.await`; no heap allocation per future unless you box it.
//
// Pin, simply: the state machine of an async fn may contain references to
// its own fields (a local variable borrowed across an `.await`).  Moving the
// struct in memory would break those references.  `Pin<&mut F>` is a
// pointer that PROMISES the future will not be moved again once polling has
// started.  You mostly meet it in two places: `poll`'s signature, and
// `Box::pin(fut)` / `std::pin::pin!(fut)` when you need to poll a future
// by hand.  Types that do not care (most normal types) are `Unpin`, and pin
// has no effect on them.
//
// In real programs use an executor crate (tokio for servers, smol for a
// small runtime): they bring timers, async sockets, files, task spawning
// and multi-threaded scheduling.  This tour has no dependencies, so we
// build a tiny single-threaded executor from std alone, to see how the
// machinery works.

use std::cell::Cell;
use std::future::Future;
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::Duration;

// ---------------------------------------------------------------------------
// A minimal executor: block_on
// ---------------------------------------------------------------------------

// The waker for our executor: waking means "unpark the thread that is
// blocked in block_on".  `std::task::Wake` turns an Arc<ThreadWaker> into a
// `Waker` with no unsafe code.
struct ThreadWaker {
    thread: Thread,
}

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.thread.unpark();
    }
}

/// Runs a future to completion on the current thread and returns its output.
fn block_on<F: Future>(fut: F) -> F::Output {
    let mut fut = pin!(fut); // pin it on the stack so we can poll it
    let tw = Arc::new(ThreadWaker { thread: thread::current() });
    let waker = Waker::from(Arc::clone(&tw));
    let mut cx = Context::from_waker(&waker);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            // Sleep until some future calls wake().  (park can also return
            // spuriously; then we simply poll again, which is always allowed.)
            Poll::Pending => thread::park(),
        }
    }
}

// ---------------------------------------------------------------------------
// Hand-written futures
// ---------------------------------------------------------------------------

/// A future that is Pending the first time it is polled and Ready the second
/// time.  It wakes itself immediately: "poll me again right away".  This is
/// how a task politely gives other tasks a turn (tokio::task::yield_now).
struct YieldNow {
    yielded: bool,
}

impl Future for YieldNow {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.yielded {
            Poll::Ready(())
        } else {
            self.yielded = true;
            cx.waker().wake_by_ref(); // without this, nobody would poll us again
            Poll::Pending
        }
    }
}

fn yield_now() -> YieldNow {
    YieldNow { yielded: false }
}

/// A timer future: a helper thread sleeps, sets `done`, and calls the waker.
/// Real runtimes use one timer wheel for all timers, not a thread each.
struct Sleep {
    state: Arc<Mutex<(bool, Option<Waker>)>>, // (done, waker to call)
    started: bool,
    dur: Duration,
}

fn sleep(ms: u64) -> Sleep {
    Sleep { state: Arc::new(Mutex::new((false, None))), started: false, dur: Duration::from_millis(ms) }
}

impl Future for Sleep {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut st = self.state.lock().unwrap();
        if st.0 {
            return Poll::Ready(());
        }
        st.1 = Some(cx.waker().clone()); // always store the LATEST waker
        drop(st);
        if !self.started {
            self.started = true;
            let (state, dur) = (Arc::clone(&self.state), self.dur);
            thread::spawn(move || {
                thread::sleep(dur);
                let mut st = state.lock().unwrap();
                st.0 = true;
                if let Some(w) = st.1.take() {
                    w.wake();
                }
            });
        }
        Poll::Pending
    }
}

// ---------------------------------------------------------------------------
// async fn, async blocks and .await
// ---------------------------------------------------------------------------

async fn add_slowly(a: u32, b: u32) -> u32 {
    yield_now().await; // pretend to wait for something
    a + b
}

async fn pipeline(log: &Cell<u32>) -> u32 {
    let x = add_slowly(1, 2).await;
    log.set(log.get() + 1);
    let y = add_slowly(x, 10).await;
    log.set(log.get() + 1);
    y
}

// ---------------------------------------------------------------------------
// Running two futures concurrently: a tiny join
// ---------------------------------------------------------------------------

// `.await` runs futures one after another.  To run two at the same time on
// ONE thread, poll both until both are ready.  `std::future::poll_fn` builds
// a future from a closure, so no struct is needed.  (Crates offer `join!`,
// `select!` and `join_all`.)
async fn join2<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let mut a = pin!(a);
    let mut b = pin!(b);
    let mut out_a = None;
    let mut out_b = None;
    std::future::poll_fn(move |cx| {
        if out_a.is_none() {
            if let Poll::Ready(v) = a.as_mut().poll(cx) {
                out_a = Some(v);
            }
        }
        if out_b.is_none() {
            if let Poll::Ready(v) = b.as_mut().poll(cx) {
                out_b = Some(v);
            }
        }
        if out_a.is_some() && out_b.is_some() {
            Poll::Ready((out_a.take().unwrap(), out_b.take().unwrap()))
        } else {
            Poll::Pending
        }
    })
    .await
}

// Two tasks that take turns: each yields between steps, so with join2 their
// steps interleave on one thread.  The log shows the order.
async fn worker(name: &'static str, steps: u32, log: &Mutex<Vec<String>>) -> u32 {
    for i in 1..=steps {
        log.lock().unwrap().push(format!("{name}{i}"));
        yield_now().await;
    }
    steps
}

fn main() {
    println!("== Futures are lazy ==");
    let fut = add_slowly(2, 3); // nothing has run yet
    println!("created a future of {} bytes; now block_on runs it...", size_of_val(&fut));
    println!("result: {}", block_on(fut));

    println!("\n== async fn calling async fn ==");
    let log = Cell::new(0);
    let y = block_on(pipeline(&log));
    println!("pipeline -> {y} after {} awaited steps", log.get());

    println!("\n== async blocks ==");
    let name = String::from("Ferris");
    // An async block captures variables like a closure (`async move` moves).
    let greeting = async move { format!("hello, {name}") };
    println!("{}", block_on(greeting));

    println!("\n== A timer future and the Waker ==");
    let start = std::time::Instant::now();
    block_on(async {
        sleep(30).await;
        sleep(20).await;
    });
    println!("two sleeps awaited in sequence took at least 50 ms: {}", start.elapsed() >= Duration::from_millis(50));

    println!("\n== Concurrency on one thread: join2 ==");
    let log = Mutex::new(Vec::new());
    let (a, b) = block_on(join2(worker("a", 3, &log), worker("b", 2, &log)));
    println!("results ({a}, {b}), interleaved steps: {:?}", log.lock().unwrap());
    let t = std::time::Instant::now();
    block_on(join2(sleep(40), sleep(40)));
    println!("two 40 ms sleeps joined took less than 80 ms: {}", t.elapsed() < Duration::from_millis(80));

    println!("\n== Async closures (Rust 1.85+) ==");
    // `async |x| ...` is a closure whose call returns a future.  Generic code
    // accepts it with the AsyncFn / AsyncFnMut / AsyncFnOnce traits.
    async fn apply_twice(f: impl AsyncFn(u32) -> u32, x: u32) -> u32 {
        f(f(x).await).await
    }
    let offset = 5;
    let add_offset = async |x: u32| {
        yield_now().await;
        x + offset
    };
    println!("apply_twice(async +5, 1) = {}", block_on(apply_twice(add_offset, 1)));

    println!("\n== Why real programs use tokio or smol ==");
    println!("they add async I/O (sockets, files), timers, task spawning, channels");
    println!("and multi-threaded work stealing; our block_on is 15 lines of the idea.");
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    // (`unused_mut`: the stub does not modify `self` yet; your solution will.)
    #![allow(dead_code, unused_variables, unused_mut)]
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    // TODO 1: write an async fn that awaits `super::add_slowly` three times
    // to compute a + b + c.  sum3(1, 2, 3) resolves to 6.
    // Hint: `let ab = super::add_slowly(a, b).await;` and so on.
    pub async fn sum3(a: u32, b: u32, c: u32) -> u32 {
        todo!("await add_slowly twice")
    }

    // TODO 2: a hand-written future that is Pending `remaining` times (waking
    // itself each time, like YieldNow) and then Ready with the number of
    // times it was polled in total.
    // Countdown { remaining: 2, polls: 0 } resolves to 3.
    // Hint: count every poll in `self.polls`; `cx.waker().wake_by_ref()`
    // before returning Pending.
    pub struct Countdown {
        pub remaining: u32,
        pub polls: u32,
    }

    impl Future for Countdown {
        type Output = u32;
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u32> {
            todo!("Pending `remaining` times, then Ready(polls)")
        }
    }

    // TODO 3: run all futures in `tasks` one after another (sequentially)
    // and return their outputs in order.  Each is boxed and pinned so they
    // can sit in one Vec.
    // Hint: `for t in tasks { out.push(t.await); }`.
    pub async fn run_all(tasks: Vec<Pin<Box<dyn Future<Output = u32>>>>) -> Vec<u32> {
        todo!("await each task in order")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn block_on_runs_async_code() {
        assert_eq!(block_on(add_slowly(20, 22)), 42);
        let log = Cell::new(0);
        assert_eq!(block_on(pipeline(&log)), 13);
        assert_eq!(log.get(), 2);
    }

    #[test]
    fn join2_interleaves() {
        let log = Mutex::new(Vec::new());
        let out = block_on(join2(worker("a", 2, &log), worker("b", 2, &log)));
        assert_eq!(out, (2, 2));
        assert_eq!(*log.lock().unwrap(), ["a1", "b1", "a2", "b2"]);
    }

    #[test]
    fn timer_wakes_the_executor() {
        block_on(sleep(5)); // returns only if the waker unparks us
    }

    #[test]
    fn async_closure_runs() {
        let double = async |x: u32| x * 2;
        assert_eq!(block_on(double(21)), 42);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_sum3() {
        assert_eq!(block_on(sum3(1, 2, 3)), 6);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_countdown_future() {
        assert_eq!(block_on(Countdown { remaining: 2, polls: 0 }), 3);
        assert_eq!(block_on(Countdown { remaining: 0, polls: 0 }), 1);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_run_all() {
        let tasks: Vec<Pin<Box<dyn Future<Output = u32>>>> =
            vec![Box::pin(add_slowly(1, 1)), Box::pin(async { 7 }), Box::pin(add_slowly(0, 3))];
        assert_eq!(block_on(run_all(tasks)), [2, 7, 3]);
    }
}
