//! Background work helpers for applications built with CCL: a bounded set of
//! worker threads for pure data work, a cancellation token, a generation
//! counter for dropping stale results, and [`spawn_ui`] to deliver a result on
//! the UI thread.
//!
//! The rules (the same the IDE follows):
//!
//! * Controls, components and [`App`] are single-threaded (`Rc`, not `Send`).
//!   Worker threads get plain data (clone what you need first) and never touch
//!   them; the result comes back through [`spawn_ui`] / [`AppSender::queue`].
//! * Use [`workers`] (cores minus one, so the UI keeps a core) as the thread
//!   bound.  Small inputs run on the calling thread: threads are spawned
//!   only past the thresholds each function names, so the serial path is the
//!   one with one core too.
//! * Start a [`Generation`] job per request and check [`Generation::is_current`]
//!   in the apply closure; hand workers a [`CancelToken`] so a superseded job
//!   stops early.
//!
//! ```ignore
//! let gen = self.generation.next();
//! let g = self.generation.clone();
//! ccl::par::spawn_ui(app, "sort-rows", move || rows_sorted(data), move |app, rows| {
//!     if g.is_current(gen) { show(app, rows) }
//! });
//! ```
//!
//! Everything here is `std` only (no rayon), portable to Windows.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::app::{App, AppSender};

/// Upper bound on worker threads whatever the machine has.
const MAX_WORKERS: usize = 16;

static LIMIT: AtomicUsize = AtomicUsize::new(0);

/// Caps [`workers`] (`0`: no cap beyond the default).  `1` forces every helper
/// to run serially (tests, `--single-thread`).
pub fn set_worker_limit(n: usize) {
    LIMIT.store(n, AtomicOrdering::Relaxed);
}

/// How many threads bulk data work may use: the cores minus one (the UI keeps
/// one), at least 1, at most 16, and at most [`set_worker_limit`].
pub fn workers() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    let cores = *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    let n = cores.saturating_sub(1).clamp(1, MAX_WORKERS);
    match LIMIT.load(AtomicOrdering::Relaxed) {
        0 => n,
        l => n.min(l),
    }
}

/// A shared "stop" flag for a background job.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, AtomicOrdering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(AtomicOrdering::Relaxed)
    }
}

/// A counter that numbers requests: only the latest result is applied.
#[derive(Clone, Debug, Default)]
pub struct Generation(Arc<AtomicU64>);

impl Generation {
    pub fn new() -> Self {
        Self::default()
    }
    /// Starts a new request; every earlier one is stale from now on.
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, AtomicOrdering::SeqCst) + 1
    }
    /// Whether `g` (from [`Generation::next`]) is still the latest request.
    pub fn is_current(&self, g: u64) -> bool {
        self.0.load(AtomicOrdering::SeqCst) == g
    }
}

/// Runs `work` on a new named thread and `apply` with its result on the UI
/// thread (through the message queue).  `apply` is dropped unrun if the
/// application is gone, or if `work` panics: the panic is reported through
/// `App::handle_exception` on the UI thread.
pub fn spawn_ui<R, W, A>(app: &App, name: &str, work: W, apply: A)
where
    R: Send + 'static,
    W: FnOnce() -> R + Send + 'static,
    A: FnOnce(&mut App, R) + Send + 'static,
{
    spawn_ui_with(app.sender(), name, work, apply)
}

/// [`spawn_ui`] with a sender already in hand (from a worker thread, say).
/// When no thread can be started the work runs on the calling thread (it
/// is not lost); `apply` still comes through the queue.
pub fn spawn_ui_with<R, W, A>(sender: AppSender, name: &str, work: W, apply: A)
where
    R: Send + 'static,
    W: FnOnce() -> R + Send + 'static,
    A: FnOnce(&mut App, R) + Send + 'static,
{
    let job = name.to_string();
    let run = move || {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
            Ok(r) => {
                sender.queue(move |app| apply(app, r));
            }
            Err(p) => {
                // The thread would die silently: the UI is told (CCLCORE-02).
                let msg = crate::fault::panic_message(&*p);
                sender.queue(move |app| {
                    app.handle_exception(format!("Background job '{job}' failed: {msg}"));
                });
            }
        }
    };
    // Shared with the thread, so a failed spawn (which drops its closure)
    // leaves the work here.
    let slot = Arc::new(Mutex::new(Some(run)));
    let theirs = slot.clone();
    let spawned = std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            let run = theirs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(run) = run {
                run();
            }
        });
    if spawned.is_err() {
        let run = slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(run) = run {
            run();
        }
    }
}

/// `f` over `items` on up to [`workers`] threads, results in `items` order.
/// Fewer than `min_len` items (or one worker) run on the calling thread.
pub fn par_map_min<T: Sync, R: Send>(
    items: &[T],
    min_len: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let threads = workers().min(items.len().div_ceil(min_len.max(1)));
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    // Small blocks taken from a shared queue: uneven items balance themselves.
    let block = (items.len() / (threads * 8)).max(1);
    // Reversed: the queue pops from the end, so blocks go out in order.
    let blocks: Vec<usize> = (0..items.len()).step_by(block).rev().collect();
    let parts: Mutex<Vec<(usize, Vec<R>)>> = Mutex::new(Vec::with_capacity(blocks.len()));
    run_jobs(blocks, threads, "par-map", |lo| {
        let hi = (lo + block).min(items.len());
        let out: Vec<R> = items[lo..hi].iter().map(&f).collect();
        parts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((lo, out));
    });
    let mut parts = parts
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    parts.sort_by_key(|p| p.0);
    parts.into_iter().flat_map(|p| p.1).collect()
}

/// Runs `run` on every job, on the calling thread and up to `threads - 1`
/// helpers.  The caller works too, so every job runs even when no thread
/// could be started (a failed spawn must not lose work).
fn run_jobs<J: Send>(jobs: Vec<J>, threads: usize, name: &str, run: impl Fn(J) + Sync) {
    let queue = Mutex::new(jobs);
    // The lock is never held while a job runs, so it is not poisoned.
    let next = || {
        queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop()
    };
    let work = || {
        while let Some(j) = next() {
            run(j);
        }
    };
    std::thread::scope(|sc| {
        for t in 1..threads {
            let _ = std::thread::Builder::new()
                .name(format!("{name}-{t}"))
                .spawn_scoped(sc, work);
        }
        work();
    });
}

/// [`par_map_min`] with a default threshold of 256 items per thread.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    par_map_min(items, 256, f)
}

/// [`par_map_min`] that stops claiming work once `cancel` is set: `None` for
/// the items never reached (and `None` everywhere is a canceled run).
pub fn par_map_cancel<T: Sync, R: Send>(
    items: &[T],
    min_len: usize,
    cancel: &CancelToken,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<Option<R>> {
    par_map_min(items, min_len, |x| {
        if cancel.is_cancelled() {
            None
        } else {
            Some(f(x))
        }
    })
}

/// Below this many elements a sort stays on one thread.
const PAR_SORT_FROM: usize = 32 * 1024;

/// A stable sort of `v` by `cmp` on up to [`workers`] threads: the result is
/// exactly `v.sort_by(cmp)`'s.  (`Copy` elements: sort indices or keys, and
/// apply the permutation.)
pub fn par_sort_by<T: Copy + Send + Sync>(v: &mut [T], cmp: impl Fn(&T, &T) -> Ordering + Sync) {
    let threads = workers();
    if threads <= 1 || v.len() < PAR_SORT_FROM {
        v.sort_by(cmp);
        return;
    }
    let n = v.len();
    let chunk = n.div_ceil(threads);
    run_jobs(v.chunks_mut(chunk).collect(), threads, "par-sort", |part| {
        part.sort_by(&cmp)
    });
    // Merge neighboring runs, pairs in parallel, until one run is left.
    let mut run = chunk;
    let mut scratch: Vec<T> = v.to_vec();
    let mut in_v = true;
    while run < n {
        {
            let (src, dst): (&[T], &mut [T]) = if in_v {
                (&*v, &mut scratch[..])
            } else {
                (&scratch[..], &mut *v)
            };
            let mut jobs: Vec<(&[T], &[T], &mut [T])> = Vec::new();
            let mut rest = dst;
            let mut lo = 0;
            while lo < n {
                let mid = (lo + run).min(n);
                let hi = (lo + 2 * run).min(n);
                let (head, tail) = rest.split_at_mut(hi - lo);
                rest = tail;
                jobs.push((&src[lo..mid], &src[mid..hi], head));
                lo = hi;
            }
            run_jobs(jobs, threads, "par-merge", |(a, b, out)| {
                merge(a, b, out, &cmp)
            });
        }
        in_v = !in_v;
        run *= 2;
    }
    if !in_v {
        v.copy_from_slice(&scratch);
    }
}

/// Stable merge: an element of `b` goes first only when strictly less.
fn merge<T: Copy>(a: &[T], b: &[T], out: &mut [T], cmp: &impl Fn(&T, &T) -> Ordering) {
    let (mut i, mut j) = (0, 0);
    for slot in out.iter_mut() {
        if j >= b.len() || (i < a.len() && cmp(&b[j], &a[i]) != Ordering::Less) {
            *slot = a[i];
            i += 1;
        } else {
            *slot = b[j];
            j += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn par_map_keeps_order_and_matches_serial() {
        let v: Vec<u32> = (0..10_000).collect();
        assert_eq!(
            par_map_min(&v, 1, |x| x * 3),
            v.iter().map(|x| x * 3).collect::<Vec<_>>()
        );
        assert_eq!(par_map(&v[..10], |x| *x), v[..10].to_vec());
        assert!(par_map::<u32, u32>(&[], |x| *x).is_empty());
    }

    #[test]
    fn par_sort_is_the_stable_serial_sort() {
        // Many equal keys, so stability shows: (key, original position).
        let mut x = 12345u64;
        let v: Vec<(u32, u32)> = (0..200_000u32)
            .map(|i| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (((x >> 33) % 100) as u32, i)
            })
            .collect();
        let mut a = v.clone();
        let mut b = v;
        a.sort_by_key(|p| p.0);
        par_sort_by(&mut b, |p, q| p.0.cmp(&q.0));
        assert_eq!(a, b);
        let mut tiny = vec![3, 1, 2];
        par_sort_by(&mut tiny, |a, b| a.cmp(b));
        assert_eq!(tiny, [1, 2, 3]);
    }

    #[test]
    fn cancel_skips_the_rest_and_generations_go_stale() {
        let c = CancelToken::new();
        c.cancel();
        assert!(
            par_map_cancel(&[1, 2, 3], 1, &c, |x| *x)
                .iter()
                .all(Option::is_none)
        );
        let g = Generation::new();
        let a = g.next();
        assert!(g.is_current(a));
        let b = g.next();
        assert!(!g.is_current(a) && g.is_current(b));
    }

    #[test]
    fn workers_leave_a_core() {
        assert!(workers() >= 1 && workers() <= MAX_WORKERS);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        if cores > 1 {
            assert!(workers() < cores, "{} workers on {cores} cores", workers());
        }
    }
}
