//! `Scheduler`: named jobs on an interval or a cron line; `OnRun` fires
//! for each one that is due.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ccl::collection::{Collection, CollectionItem};
use ccl::component::ComponentBase;
use ccl::datetime::DateTime;
use ccl::prelude::*;

use crate::schedule::Schedule;

/// One job of a `Scheduler`.
#[derive(Clone, Debug)]
pub struct Job {
    pub name: String,
    /// `every 30s`, `every 5m`, `every 1h`, or a cron line (`30 3 * * *`).
    pub schedule: String,
    pub enabled: bool,
    last_run: Option<Instant>,
    last_minute: i64,
}

impl Default for Job {
    fn default() -> Self {
        Job {
            name: String::new(),
            schedule: "every 1m".into(),
            enabled: true,
            last_run: None,
            last_minute: i64::MIN,
        }
    }
}

impl CollectionItem for Job {
    fn display_name(&self) -> String {
        if self.name.is_empty() {
            "Job".into()
        } else {
            self.name.clone()
        }
    }
}

ccl::published! {
    impl Job {
        Name: Str (name);
        Schedule: Str (schedule);
        Enabled: Bool (enabled);
    }
}

/// `OnRun`: the job that is due.
#[derive(Clone, Debug, Default)]
pub struct JobArgs {
    pub name: String,
    pub index: i64,
}

/// `OnError`: a job's schedule text that is not valid (once per start).
#[derive(Clone, Debug, Default)]
pub struct JobErrorArgs {
    pub name: String,
    pub message: String,
}

/// `Scheduler`: fill `Jobs`, set `Active` (or call `Start`); `OnRun` fires
/// on the UI thread for each due job, so a handler that takes long should
/// hand the work to a `Thread` or a `RestClient`.  A job fires at most once
/// per second, and a cron job once per matching minute.
pub struct Scheduler {
    base: ComponentBase,
    pub jobs: Collection<Job>,
    /// Starts when the form loads.
    pub active: bool,
    running: Option<Arc<AtomicBool>>,
    pub on_run: Event<JobArgs>,
    pub on_error: Event<JobErrorArgs>,
}

impl std::fmt::Debug for Scheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Scheduler({} jobs)", self.jobs.len())
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Scheduler {
            base: ComponentBase::default(),
            jobs: Collection::new(),
            active: false,
            running: None,
            on_run: Event::new(),
            on_error: Event::new(),
        }
    }
}

ccl::impl_component!(Scheduler, class = "Scheduler", base = base);

impl Component for Scheduler {
    fn loaded(&mut self, app: &mut App) {
        if self.active && !self.base.is_designing() {
            self.start(app);
        }
    }
    fn before_destruction(&mut self, _app: &mut App) {
        self.stop();
    }
}

impl Scheduler {
    /// Adds a job (code instead of the designer).
    pub fn add_job(&mut self, name: &str, schedule: &str) {
        self.jobs.push(Job {
            name: name.into(),
            schedule: schedule.into(),
            ..Job::default()
        });
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Starts checking the jobs once a second.  A job whose schedule does not
    /// parse fires `OnError` and is skipped.
    pub fn start(&mut self, app: &mut App) {
        if self.running.is_some() {
            return;
        }
        let now = Instant::now();
        let mut bad = Vec::new();
        for j in self.jobs.iter_mut() {
            j.last_run = Some(now);
            j.last_minute = i64::MIN;
            if j.enabled
                && let Err(message) = Schedule::parse(&j.schedule)
            {
                bad.push(JobErrorArgs {
                    name: j.name.clone(),
                    message,
                });
            }
        }
        for mut e in bad {
            ccl::fire!(self.on_error, app, self, &mut e);
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(stop.clone());
        let (me, sender) = (self.base.id(), app.sender());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(1));
                if stop.load(Ordering::Relaxed)
                    || !sender.queue(move |app| {
                        app.with_taken_as::<Scheduler, _>(me, |app, s| s.tick(app));
                    })
                {
                    break;
                }
            }
        });
    }

    pub fn stop(&mut self) {
        if let Some(flag) = self.running.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Fires `OnRun` for every job due now (what each second does).
    pub fn tick(&mut self, app: &mut App) {
        if self.running.is_none() {
            return;
        }
        let now = DateTime::now();
        let minute = now.date.days() * 1440 + (now.time.hour * 60 + now.time.minute) as i64;
        let mut due = Vec::new();
        for (i, j) in self.jobs.iter_mut().enumerate() {
            if !j.enabled {
                continue;
            }
            let fire = match Schedule::parse(&j.schedule) {
                Ok(Schedule::Every(secs)) => j
                    .last_run
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(secs)),
                Ok(cron) => cron.matches_minute(&now) && j.last_minute != minute,
                Err(_) => false,
            };
            if fire {
                j.last_run = Some(Instant::now());
                j.last_minute = minute;
                due.push(JobArgs {
                    name: j.name.clone(),
                    index: i as i64,
                });
            }
        }
        for mut args in due {
            ccl::fire!(self.on_run, app, self, &mut args);
        }
    }
}

ccl::published! {
    impl Scheduler {
        @base base;
        Jobs: Collection (jobs);
        Active: Bool (active);
        OnRun: Event (on_run);
        OnError: Event (on_error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn due_jobs_fire_on_tick_and_disabled_or_bad_ones_do_not() {
        let mut app = App::headless();
        let s = app.create::<Scheduler>(None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let errors = Rc::new(RefCell::new(Vec::new()));
        app.with_taken_as::<Scheduler, _>(s, |app, sc| {
            sc.add_job("every-second", "every 1s");
            sc.add_job("never", "every 1d");
            sc.add_job("bad", "whenever");
            sc.add_job("off", "every 1s");
            sc.jobs.get_mut(3).unwrap().enabled = false;
            let (a, b) = (seen.clone(), errors.clone());
            sc.on_run
                .add(move |_app, _s, args| a.borrow_mut().push(args.name.clone()));
            sc.on_error
                .add(move |_app, _s, args| b.borrow_mut().push(args.name.clone()));
            sc.start(app);
            sc.tick(app);
            assert!(
                seen.borrow().is_empty(),
                "nothing is due right after the start"
            );
            for j in sc.jobs.iter_mut() {
                j.last_run = Some(Instant::now() - Duration::from_secs(5));
            }
            sc.tick(app);
            sc.stop();
            sc.tick(app);
        });
        assert_eq!(*seen.borrow(), vec!["every-second".to_string()]);
        assert_eq!(*errors.borrow(), vec!["bad".to_string()]);
    }
}
