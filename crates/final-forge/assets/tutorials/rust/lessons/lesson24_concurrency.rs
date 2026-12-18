// Lesson 24: Concurrency: threads, channels, Mutex, Arc, scoped threads,
// atomics
//
// Rust's slogan here is "fearless concurrency": the same ownership and
// borrowing rules that prevent dangling pointers also prevent DATA RACES
// (two threads touching the same memory, at least one writing, without
// synchronization).  A program with a data race does not compile.
//
// The magic is two marker traits that the compiler implements automatically:
//
//   Send  a value of this type may be MOVED to another thread.
//         Almost everything is Send.  Rc is not (its counter is not atomic).
//   Sync  a value may be SHARED between threads by reference (&T is Send).
//         i32, String, Mutex<T> are Sync; Cell and RefCell are not.
//
// `thread::spawn` requires its closure to be `Send + 'static`; put an Rc or
// a RefCell where it does not belong and you get a compile error, not a bug
// at 3 a.m.  What Rust does NOT prevent: deadlocks, and logic races (e.g.
// two threads each reading then writing a value under separate locks).
//
// Tools in this lesson, from simplest to most specialized:
//   thread::spawn + join          run work on OS threads, get results back
//   mpsc channels                 send messages between threads
//   Arc<Mutex<T>>, RwLock         shared mutable state
//   thread::scope                 threads that borrow local data
//   atomics                       lock-free counters and flags
//   Condvar, Barrier              waiting for conditions
//
// Thread scheduling is not deterministic, so the examples below collect
// results and print them in a fixed order AFTER the threads finish.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Barrier, Condvar, Mutex, RwLock};
use std::thread;
use std::time::Duration;

// ---------------------------------------------------------------------------
// spawn and join
// ---------------------------------------------------------------------------

fn spawn_and_join() -> Vec<u64> {
    let mut handles = Vec::new();
    for id in 0..4u64 {
        // `move` gives each thread its own copy of `id`.  Without `move` the
        // closure would borrow `id`, which may not live long enough: spawned
        // threads can outlive the function that started them.
        handles.push(thread::spawn(move || (1..=id * 10).sum::<u64>()));
    }
    // `join` waits for the thread and returns its result (Err if it panicked).
    let results: Vec<u64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    println!("sums computed on 4 threads: {results:?}");
    results
}

// ---------------------------------------------------------------------------
// Channels: message passing
// ---------------------------------------------------------------------------

// mpsc = "multiple producer, single consumer".  Clone the Sender for each
// producer; the Receiver's iterator ends when ALL senders are dropped.
// "Do not communicate by sharing memory; share memory by communicating."
fn channels() -> Vec<String> {
    let (tx, rx) = mpsc::channel();
    for worker in 0..3 {
        let tx = tx.clone();
        thread::spawn(move || {
            for job in 0..2 {
                // Sending moves the String into the channel: ownership travels.
                tx.send(format!("worker {worker} finished job {job}")).unwrap();
            }
        });
    }
    drop(tx); // drop the original, or the loop below would wait forever
    let mut messages: Vec<String> = rx.iter().collect();
    messages.sort(); // arrival order varies between runs
    for m in &messages {
        println!("  {m}");
    }
    // `mpsc::sync_channel(n)` is the bounded variant: send blocks when full.
    messages
}

// ---------------------------------------------------------------------------
// Shared state: Arc<Mutex<T>>
// ---------------------------------------------------------------------------

// Arc = atomically reference counted Rc, safe to share between threads.
// Mutex = only one thread at a time may access the data.  `lock()` returns a
// guard; the lock is released when the guard is dropped.  In Rust the data
// lives INSIDE the mutex, so you cannot forget to lock before touching it.
fn shared_counter() -> usize {
    let counter = Arc::new(Mutex::new(0));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let counter = Arc::clone(&counter);
            thread::spawn(move || {
                for _ in 0..1000 {
                    *counter.lock().unwrap() += 1;
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let total = *counter.lock().unwrap();
    println!("8 threads x 1000 increments = {total}");
    total
}

// Poisoning: if a thread panics while holding the lock, the Mutex is marked
// poisoned, because the data might be half-updated.  Later `lock()` calls
// return Err; you can still get the data with `into_inner()` on the error
// if you know how to repair it.
fn poisoning() -> (bool, i32) {
    let data = Arc::new(Mutex::new(41));
    // Silence the default panic message for this deliberate panic, then put
    // the default hook back.  (Normal programs leave the hook alone.)
    std::panic::set_hook(Box::new(|_| {}));
    let d = Arc::clone(&data);
    let result = thread::spawn(move || {
        let mut guard = d.lock().unwrap();
        *guard += 1;
        panic!("oops while holding the lock");
    })
    .join();
    let _ = std::panic::take_hook(); // restores the default hook
    println!("thread panicked: {}", result.is_err());
    let poisoned = data.is_poisoned();
    let value = match data.lock() {
        Ok(g) => *g,
        Err(poison) => *poison.into_inner(), // recover the data anyway
    };
    println!("mutex poisoned: {poisoned}, value recovered: {value}");
    (poisoned, value)
}

// RwLock: many readers OR one writer.  Good for read-mostly data.
fn rwlock_demo() -> Vec<String> {
    let config = Arc::new(RwLock::new(vec![String::from("dark mode")]));
    {
        let mut w = config.write().unwrap();
        w.push(String::from("font 12pt"));
    }
    let readers: Vec<_> = (0..3)
        .map(|i| {
            let c = Arc::clone(&config);
            thread::spawn(move || format!("reader {i} sees {} settings", c.read().unwrap().len()))
        })
        .collect();
    let lines: Vec<String> = readers.into_iter().map(|h| h.join().unwrap()).collect();
    for l in &lines {
        println!("  {l}");
    }
    lines
}

// ---------------------------------------------------------------------------
// Scoped threads: borrowing local data
// ---------------------------------------------------------------------------

// `thread::scope` guarantees every thread spawned inside it finishes before
// the scope returns, so the threads may BORROW local variables: no Arc, no
// 'static, no move needed.
fn scoped_threads(data: &[u32]) -> (u32, u32) {
    let mid = data.len() / 2;
    let (left, right) = data.split_at(mid);
    let mut max_seen = 0;
    let (a, b) = thread::scope(|s| {
        let h1 = s.spawn(|| left.iter().sum::<u32>());
        let h2 = s.spawn(|| right.iter().sum::<u32>());
        // A scoped thread can even borrow mutably (exclusively):
        s.spawn(|| max_seen = *data.iter().max().unwrap_or(&0));
        (h1.join().unwrap(), h2.join().unwrap())
    }); // all threads joined here
    println!("halves summed in parallel: {a} + {b} = {}; max {max_seen}", a + b);
    (a + b, max_seen)
}

// ---------------------------------------------------------------------------
// Atomics
// ---------------------------------------------------------------------------

// Atomic integers and booleans are updated with single CPU instructions, no
// lock.  Every operation takes an `Ordering` that says how it synchronizes
// with other memory accesses:
//   Relaxed  only the atomic itself is consistent; fine for counters
//   Release  (on a store) everything written before is visible to...
//   Acquire  (on a load) ...a thread that reads this value
//   AcqRel / SeqCst  both / one global order for all SeqCst operations
// When unsure, SeqCst is the safe default; Relaxed is right for pure counts.
static REQUESTS: AtomicUsize = AtomicUsize::new(0);

fn atomics() -> usize {
    REQUESTS.store(0, Ordering::Relaxed);
    let ready = Arc::new(AtomicBool::new(false));
    thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..250 {
                    REQUESTS.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        let r = Arc::clone(&ready);
        s.spawn(move || r.store(true, Ordering::Release));
    });
    let n = REQUESTS.load(Ordering::Relaxed);
    println!("atomic counter: {n}, flag: {}", ready.load(Ordering::Acquire));
    n
}

// ---------------------------------------------------------------------------
// Condvar and Barrier
// ---------------------------------------------------------------------------

// A Condvar lets a thread sleep until another thread says "something
// changed".  Always wait in a loop (or with `wait_while`): wakeups can be
// spurious.
fn condvar_demo() -> Vec<u32> {
    let pair = Arc::new((Mutex::new(Vec::new()), Condvar::new()));
    let producer = {
        let pair = Arc::clone(&pair);
        thread::spawn(move || {
            for i in 1..=3 {
                thread::sleep(Duration::from_millis(5));
                let (lock, cvar) = &*pair;
                lock.lock().unwrap().push(i * 100);
                cvar.notify_one();
            }
        })
    };
    let (lock, cvar) = &*pair;
    let guard = cvar.wait_while(lock.lock().unwrap(), |items| items.len() < 3).unwrap();
    let got = guard.clone();
    drop(guard);
    producer.join().unwrap();
    println!("consumer woke up with {got:?}");
    got
}

// A Barrier makes N threads wait until all of them reach the same point.
fn barrier_demo() -> Vec<String> {
    let barrier = Barrier::new(3);
    let log = Mutex::new(Vec::new());
    thread::scope(|s| {
        for i in 0..3 {
            let (barrier, log) = (&barrier, &log);
            s.spawn(move || {
                log.lock().unwrap().push(format!("phase 1 by {i}"));
                barrier.wait(); // nobody starts phase 2 before all finish phase 1
                log.lock().unwrap().push(format!("phase 2 by {i}"));
            });
        }
    });
    let log = log.into_inner().unwrap();
    // Within a phase the order varies; but every "phase 1" precedes every
    // "phase 2".  Check that, then print a sorted copy.
    let last_p1 = log.iter().rposition(|l| l.starts_with("phase 1")).unwrap();
    let first_p2 = log.iter().position(|l| l.starts_with("phase 2")).unwrap();
    println!("all phase 1 entries before phase 2: {}", last_p1 < first_p2);
    let mut sorted = log.clone();
    sorted.sort();
    println!("{sorted:?}");
    sorted
}

fn main() {
    println!("== spawn and join ==");
    spawn_and_join();
    println!("\n== Channels with several producers ==");
    channels();
    println!("\n== Arc<Mutex<T>> ==");
    shared_counter();
    println!("\n== Mutex poisoning ==");
    poisoning();
    println!("\n== RwLock ==");
    rwlock_demo();
    println!("\n== Scoped threads ==");
    scoped_threads(&[3, 9, 4, 1, 7, 2]);
    println!("\n== Atomics ==");
    atomics();
    println!("\n== Condvar ==");
    condvar_demo();
    println!("\n== Barrier ==");
    barrier_demo();
    println!("\n== Send and Sync ==");
    println!("Rc is not Send, so `thread::spawn(move || rc.clone())` is a compile error;");
    println!("use Arc.  RefCell is not Sync; use Mutex or RwLock across threads.");
    // `thread::available_parallelism()` tells how many threads can truly run
    // at once on this machine; use it to size a pool of workers.
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    println!("available parallelism is at least 1: {}", cores >= 1);
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]
    use std::sync::{Arc, Mutex};

    // TODO 1: sum `data` using `threads` scoped threads, each summing one
    // chunk.  parallel_sum(&[1, 2, 3, 4, 5], 2) == 15.  Assume threads >= 1.
    // Hint: chunk size = data.len().div_ceil(threads) (at least 1);
    // `thread::scope`, `data.chunks(size)`, spawn per chunk, join and sum.
    pub fn parallel_sum(data: &[u64], threads: usize) -> u64 {
        todo!("split into chunks, sum each on a thread")
    }

    // TODO 2: start `n` threads; thread i sends `i * i` over a channel.
    // Return all received values sorted ascending.
    // squares_via_channel(4) == [0, 1, 4, 9].
    // Hint: mpsc::channel, clone the sender per thread, drop the original,
    // collect from rx.iter(), sort.
    pub fn squares_via_channel(n: u64) -> Vec<u64> {
        todo!("threads send, main receives")
    }

    // TODO 3: append `word` to the shared log from `n` threads (each thread
    // pushes it once), wait for them, and return the log length.
    // Hint: clone the Arc per thread, `log.lock().unwrap().push(...)`.
    pub fn log_from_threads(log: Arc<Mutex<Vec<String>>>, word: &str, n: usize) -> usize {
        todo!("spawn n threads that push word")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn threads_return_results_in_spawn_order() {
        assert_eq!(spawn_and_join(), vec![0, 55, 210, 465]);
    }

    #[test]
    fn channel_collects_every_message() {
        let m = channels();
        assert_eq!(m.len(), 6);
        assert_eq!(m[0], "worker 0 finished job 0");
    }

    #[test]
    fn mutex_counter_is_exact() {
        assert_eq!(shared_counter(), 8000);
    }

    #[test]
    fn poisoned_mutex_still_holds_data() {
        assert_eq!(poisoning(), (true, 42));
    }

    #[test]
    fn rwlock_scope_atomics() {
        assert_eq!(rwlock_demo().len(), 3);
        assert_eq!(scoped_threads(&[1, 2, 3, 10]), (16, 10));
        assert_eq!(atomics(), 1000);
    }

    #[test]
    fn condvar_and_barrier() {
        assert_eq!(condvar_demo(), [100, 200, 300]);
        assert_eq!(barrier_demo().len(), 6);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_parallel_sum() {
        assert_eq!(parallel_sum(&[1, 2, 3, 4, 5], 2), 15);
        let big: Vec<u64> = (1..=1000).collect();
        assert_eq!(parallel_sum(&big, 7), 500_500);
        assert_eq!(parallel_sum(&[], 3), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_squares_via_channel() {
        assert_eq!(squares_via_channel(4), [0, 1, 4, 9]);
        assert_eq!(squares_via_channel(0), Vec::<u64>::new());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_log_from_threads() {
        let log = Arc::new(Mutex::new(vec!["start".to_string()]));
        assert_eq!(log_from_threads(Arc::clone(&log), "hi", 5), 6);
        assert_eq!(log.lock().unwrap().iter().filter(|w| *w == "hi").count(), 5);
    }
}
