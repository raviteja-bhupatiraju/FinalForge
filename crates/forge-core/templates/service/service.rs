//! $NAME: a long-running service.  Workers run on tokio, log with
//! tracing, and stop cleanly on Ctrl+C (or after the seconds given as
//! the argument).

use std::time::Duration;

use tokio::signal;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{MissedTickBehavior, interval};
use tracing::{error, info, instrument, warn};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    // RUST_LOG sets what is logged (`RUST_LOG=debug`); info by default.
    tracing_subscriber::fmt().with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))).init();
    let limit = std::env::args().nth(1).and_then(|s| s.parse::<u64>().ok());

    let (stop, stopped) = watch::channel(false);
    let mut workers = JoinSet::new();
    for id in 1..=3 {
        workers.spawn(worker(id, Duration::from_millis(700 * id), stopped.clone()));
    }
    info!(workers = workers.len(), "started; Ctrl+C stops");

    let time_up = async {
        match limit {
            Some(s) => tokio::time::sleep(Duration::from_secs(s)).await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        result = signal::ctrl_c() => match result {
            Ok(()) => info!("Ctrl+C: stopping"),
            Err(e) => error!(%e, "cannot listen for Ctrl+C"),
        },
        () = time_up => info!("time is up: stopping"),
    }

    let _ = stop.send(true);
    let mut jobs = 0;
    while let Some(result) = workers.join_next().await {
        match result {
            Ok(n) => jobs += n,
            Err(e) => warn!(%e, "a worker failed"),
        }
    }
    info!(jobs, "stopped");
}

/// Does a job every `every` until told to stop: how many it did.
#[instrument(skip(stop))]
async fn worker(id: u64, every: Duration, mut stop: watch::Receiver<bool>) -> u64 {
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut jobs = 0;
    loop {
        tokio::select! {
            _ = ticks.tick() => {
                jobs += 1;
                info!(jobs, "working");
            }
            _ = stop.changed() => break,
        }
    }
    info!(jobs, "finished");
    jobs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_worker_stops_when_told() {
        let (stop, stopped) = watch::channel(false);
        let worker = tokio::spawn(worker(1, Duration::from_millis(100), stopped));
        tokio::time::sleep(Duration::from_millis(350)).await;
        stop.send(true).unwrap();
        assert_eq!(worker.await.unwrap(), 4, "at 0, 100, 200 and 300 ms");
    }
}
