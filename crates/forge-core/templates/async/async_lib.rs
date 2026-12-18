//! Async building blocks on tokio: run many tasks with at most N at a
//! time, retry with exponential backoff, and give up after a timeout.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// Runs `f` on every item, at most `limit` at a time: the results in
/// the items' order.
pub async fn map_concurrent<T, R, F, Fut>(items: Vec<T>, limit: usize, f: F) -> Vec<R>
where
    F: Fn(T) -> Fut,
    Fut: Future<Output = R> + Send + 'static,
    R: Send + 'static,
{
    let permits = Arc::new(Semaphore::new(limit.max(1)));
    let mut tasks = JoinSet::new();
    for (i, item) in items.into_iter().enumerate() {
        let (permits, work) = (permits.clone(), f(item));
        tasks.spawn(async move {
            let _permit = permits.acquire_owned().await.expect("the semaphore is never closed");
            (i, work.await)
        });
    }
    let mut results: Vec<Option<R>> = (0..tasks.len()).map(|_| None).collect();
    while let Some(done) = tasks.join_next().await {
        match done {
            Ok((i, r)) => results[i] = Some(r),
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        }
    }
    results.into_iter().map(|r| r.expect("every task finished")).collect()
}

/// How `retry` waits between attempts.
#[derive(Debug, Clone, Copy)]
pub struct Backoff {
    /// The first wait.
    pub first: Duration,
    /// Each wait is the last times this ...
    pub factor: u32,
    /// ... up to this.
    pub max: Duration,
    /// How many attempts in all.
    pub attempts: u32,
}

impl Default for Backoff {
    fn default() -> Self {
        Backoff { first: Duration::from_millis(100), factor: 2, max: Duration::from_secs(5), attempts: 5 }
    }
}

/// Calls `op` (given the attempt's number, from 1) until it succeeds or
/// has failed `backoff.attempts` times: then its last error.
pub async fn retry<T, E, F, Fut>(backoff: Backoff, mut op: F) -> Result<T, E>
where
    F: FnMut(u32) -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let mut wait = backoff.first;
    let mut attempt = 1;
    loop {
        match op(attempt).await {
            Ok(v) => return Ok(v),
            Err(e) if attempt >= backoff.attempts => return Err(e),
            Err(_) => {
                tokio::time::sleep(wait).await;
                wait = (wait * backoff.factor).min(backoff.max);
                attempt += 1;
            }
        }
    }
}

/// What `work` gives, or None when it takes longer than `limit`.
pub async fn with_timeout<F: Future>(limit: Duration, work: F) -> Option<F::Output> {
    tokio::time::timeout(limit, work).await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use tokio::time::{Instant, sleep};

    // The paused clock jumps ahead when every task waits: sleeps take no
    // real time, and the times are exact.

    #[tokio::test(start_paused = true)]
    async fn keeps_order_and_the_limit() {
        let (running, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let start = Instant::now();
        let out = map_concurrent((0..10u64).collect(), 3, |i| {
            let (running, peak) = (running.clone(), peak.clone());
            async move {
                peak.fetch_max(running.fetch_add(1, SeqCst) + 1, SeqCst);
                sleep(Duration::from_millis(100)).await;
                running.fetch_sub(1, SeqCst);
                i * 2
            }
        })
        .await;
        assert_eq!(out, (0..10).map(|i| i * 2).collect::<Vec<_>>());
        assert_eq!(peak.load(SeqCst), 3);
        assert_eq!(start.elapsed(), Duration::from_millis(400), "4 rounds of 3, 3, 3 and 1");
    }

    #[tokio::test(start_paused = true)]
    async fn retries_with_growing_waits() {
        let start = Instant::now();
        let backoff = Backoff { first: Duration::from_millis(10), ..Backoff::default() };
        let result: Result<u32, &str> = retry(backoff, |n| async move { if n < 3 { Err("not yet") } else { Ok(n) } }).await;
        assert_eq!(result, Ok(3));
        assert_eq!(start.elapsed(), Duration::from_millis(30), "10 then 20 ms");
    }

    #[tokio::test(start_paused = true)]
    async fn gives_the_last_error() {
        let backoff = Backoff { attempts: 2, ..Backoff::default() };
        let result: Result<(), String> = retry(backoff, |n| async move { Err(format!("failure {n}")) }).await;
        assert_eq!(result.unwrap_err(), "failure 2");
    }

    #[tokio::test(start_paused = true)]
    async fn times_out() {
        assert_eq!(with_timeout(Duration::from_secs(1), sleep(Duration::from_secs(2))).await, None);
        assert_eq!(with_timeout(Duration::from_secs(1), async { 7 }).await, Some(7));
    }
}
