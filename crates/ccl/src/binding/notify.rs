//! Change notification for bindings: instead of every binding reading its
//! source and its target on every idle cycle, the components bindings
//! watch report that they may have changed, and only the bindings of those
//! run.
//!
//! * A component handed out mutably by the registry (`get_mut`,
//!   `control_mut`, `app[h]`, `with_taken`: every message a control
//!   handles, every property set through reflection or in code) is marked
//!   *touched* when a binding watches it: one flag test per access.
//! * Sources with a change counter (a `BindingSource` and its list, a
//!   dataset, a view model's `Notifier`) are compared by a stamp, a few
//!   integers per binding.
//! * The pass runs at the start of every [`App::sync`] (after each input
//!   event, so `TrackBar.Position` reaches a label's `Caption` before the
//!   screen is painted) and on idle; a full pass of every binding runs at
//!   most every [`poll_interval`] as a safety net for sources changed
//!   behind the registry's back (`None` turns it off).
//!
//! A program without the `binding` feature has none of this; with it but
//! without bindings, the cost is one `bool` test per mutable access.

use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{Component, ComponentId};

/// What the pass drives: a [`Binding`](super::Binding) or a
/// [`ListBinding`](super::ListBinding).
pub(crate) trait Link {
    /// The components whose changes this link follows (its target, and
    /// its source when that is a plain component).
    fn watches(&self, app: &App, out: &mut Vec<ComponentId>);
    /// Whether the link must run although nothing it watches was touched:
    /// it has not shown its source yet, or its source's stamp moved.
    fn due(&self, app: &App) -> bool;
    /// Whether [`Link::due`] needs asking on every pass (a source with a
    /// stamp, or a link not run yet); `false`: only touches start it.
    fn polled(&self, _app: &App) -> bool {
        true
    }
    /// Brings target and source in step.
    fn run(&mut self, app: &mut App);
    /// The control it shows its source in.
    fn target(&self) -> Option<ComponentId>;
    /// Its source (a dataset, a data source, a `BindingSource`, ...).
    fn source(&self) -> Option<ComponentId>;
    /// Shows the source in the target without ever writing back (a form
    /// being designed showing live data, [`crate::livedata`]).
    fn show(&mut self, app: &mut App) {
        self.run(app);
    }
    /// Forgets what it showed: the next run shows the source again.
    fn reset(&mut self);
}

/// Whether `src` is an open dataset or the data source of one: what a
/// designed form's links show ([`crate::livedata`]).
fn open_data(app: &App, src: Option<ComponentId>) -> bool {
    #[cfg(feature = "db")]
    {
        let Some(src) = src else { return false };
        let ds = if app.get::<crate::db::DataSource>(src).is_some() {
            crate::db::source_data_set(app, src)
        } else {
            Some(src)
        };
        ds.and_then(|d| crate::db::data_set(app, d))
            .is_some_and(|c| c.active())
    }
    #[cfg(not(feature = "db"))]
    {
        let _ = (app, src);
        false
    }
}

/// The links of designed forms show their sources again from scratch (live
/// data was turned on or off).
pub(crate) fn reset_designing(app: &mut App) {
    let ids: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.base().is_designing() && as_link(*c).is_some())
        .map(|(id, _)| id)
        .collect();
    for id in ids {
        app.with_taken(id, |_, c| {
            if let Some(l) = as_link_mut(c) {
                l.reset();
            }
        });
    }
    links_changed();
}

/// The link behind a component, if it is one.
pub(crate) fn as_link(c: &dyn Component) -> Option<&dyn Link> {
    let any = c.as_any();
    if let Some(b) = any.downcast_ref::<super::Binding>() {
        return Some(b);
    }
    any.downcast_ref::<super::ListBinding>()
        .map(|l| l as &dyn Link)
}

fn as_link_mut(c: &mut dyn Component) -> Option<&mut dyn Link> {
    if c.as_any().is::<super::Binding>() {
        return c
            .as_any_mut()
            .downcast_mut::<super::Binding>()
            .map(|b| b as &mut dyn Link);
    }
    c.as_any_mut()
        .downcast_mut::<super::ListBinding>()
        .map(|l| l as &mut dyn Link)
}

thread_local! {
    /// Bumped when a link is made or its source or target changes: the
    /// watch lists are made again on the next pass.
    static GENERATION: Cell<u64> = const { Cell::new(1) };
    static IN_PASS: Cell<bool> = const { Cell::new(false) };
    static POLL: Cell<Option<Duration>> = const { Cell::new(Some(Duration::from_secs(1))) };
}

/// A link was made, or what it watches changed.
pub(crate) fn links_changed() {
    GENERATION.with(|g| g.set(g.get() + 1));
}

/// How often idle runs every binding regardless of change notification
/// (`None`: never).  Default: once a second.
pub fn poll_interval() -> Option<Duration> {
    POLL.with(Cell::get)
}
pub fn set_poll_interval(d: Option<Duration>) {
    POLL.with(|p| p.set(d));
}

/// The registry's side: which slots are watched, which were touched.
#[derive(Default)]
pub struct Watch {
    /// By slot index.
    watched: Vec<bool>,
    touched_flag: Vec<bool>,
    touched: Vec<ComponentId>,
    /// Anything watched at all (the fast way out).
    any: bool,
    links: Vec<ComponentId>,
    /// Beside `links`: whether its `due` is asked on every pass.
    polled: Vec<bool>,
    seen_generation: u64,
    last_poll: Option<Instant>,
}

impl Watch {
    /// Component `id` is handed out mutably.
    #[inline]
    pub(crate) fn touch(&mut self, id: ComponentId) {
        if self.any {
            self.touch_slow(id);
        }
    }
    #[inline(never)]
    fn touch_slow(&mut self, id: ComponentId) {
        let i = id.index() as usize;
        if self.watched.get(i).copied().unwrap_or(false) && !self.touched_flag[i] {
            self.touched_flag[i] = true;
            self.touched.push(id);
        }
    }
    pub(crate) fn has_touched(&self) -> bool {
        !self.touched.is_empty()
    }
    fn take_touched(&mut self) -> Vec<ComponentId> {
        let t = std::mem::take(&mut self.touched);
        for id in &t {
            if let Some(f) = self.touched_flag.get_mut(id.index() as usize) {
                *f = false;
            }
        }
        t
    }
}

/// Whether [`App::sync`] has links to run: a watched component was
/// touched, or a link was made, loaded or retargeted since the last pass
/// (a form just loaded shows its bound values without waiting for idle).
#[inline]
pub(crate) fn pending(app: &App) -> bool {
    app.registry.watch.has_touched()
        || app.registry.watch.seen_generation != GENERATION.with(Cell::get)
}

/// The number of bindings the last pass knew.
pub fn link_count(app: &App) -> usize {
    app.registry.watch.links.len()
}

/// Makes the watch lists again (a link was made, removed or retargeted).
fn rebuild(app: &mut App) {
    let mut links = Vec::new();
    let mut polled = Vec::new();
    let mut watched_ids = Vec::new();
    for (id, c) in app.registry.iter() {
        if let Some(l) = as_link(c) {
            links.push(id);
            polled.push(l.polled(app));
            l.watches(app, &mut watched_ids);
        }
    }
    let w = &mut app.registry.watch;
    w.watched.iter_mut().for_each(|f| *f = false);
    for id in &watched_ids {
        let i = id.index() as usize;
        if w.watched.len() <= i {
            w.watched.resize(i + 1, false);
            w.touched_flag.resize(i + 1, false);
        }
        w.watched[i] = true;
    }
    w.any = !watched_ids.is_empty();
    w.links = links;
    w.polled = polled;
}

/// Runs the links that are due: those whose watched components were
/// touched, whose source's stamp moved, or (`full`) all of them.  Changes
/// made by one link that another watches run in the same pass (a few
/// rounds at most).
pub fn pass(app: &mut App, full: bool) {
    if IN_PASS.with(Cell::get) {
        return;
    }
    let generation = GENERATION.with(Cell::get);
    if app.registry.watch.seen_generation != generation {
        app.registry.watch.seen_generation = generation;
        rebuild(app);
    }
    if app.registry.watch.links.is_empty() {
        app.registry.watch.take_touched();
        return;
    }
    IN_PASS.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_rounds(app, full)));
    IN_PASS.with(|p| p.set(false));
    if let Err(p) = r {
        std::panic::resume_unwind(p);
    }
}

fn run_rounds(app: &mut App, full: bool) {
    let mut ids = Vec::new();
    for round in 0..8 {
        let touched = app.registry.watch.take_touched();
        let links = app.registry.watch.links.clone();
        let polled = app.registry.watch.polled.clone();
        let mut ran = false;
        for (i, (id, polled)) in links.into_iter().zip(polled).enumerate() {
            if !(polled || (full && round == 0) || !touched.is_empty()) {
                continue;
            }
            // A form being designed keeps its streamed values: its links
            // neither show their sources nor write back, unless it shows
            // live data (`crate::livedata`): then those of open datasets
            // show them, one way.
            let Some(c) = app.registry.get_dyn(id) else {
                continue;
            };
            // (Its owner's flag too: a form loading into the designer marks
            // its components once they are all made.)
            let designing = c.base().is_designing()
                || c.base()
                    .owner()
                    .and_then(|o| app.registry.get_dyn(o))
                    .is_some_and(|o| o.base().is_designing());
            let Some(l) = as_link(c) else { continue };
            if designing && !crate::livedata::enabled() {
                continue;
            }
            if designing && !open_data(app, l.source()) {
                // Its dataset closed: the designed values back.
                if let Some(t) = l.target().filter(|t| crate::livedata::is_shadowed(*t)) {
                    crate::livedata::restore(app, t);
                    app.with_taken(id, |_, c| {
                        if let Some(l) = as_link_mut(c) {
                            l.reset();
                        }
                    });
                }
                continue;
            }
            let mut run = (full && round == 0) || (polled && l.due(app));
            if !run && !touched.is_empty() {
                ids.clear();
                l.watches(app, &mut ids);
                run = ids.iter().any(|w| touched.contains(w));
            }
            if run {
                ran = true;
                let still = app.with_taken(id, |app, c| {
                    let l = as_link_mut(c)?;
                    if designing {
                        let t = l.target();
                        crate::livedata::show(app, t, |app| l.show(app));
                    } else {
                        l.run(app);
                    }
                    Some(l.polled(app))
                });
                // A link that has run once is left to touches, unless its
                // source has a stamp.
                if let Some(Some(p)) = still
                    && let Some(slot) = app.registry.watch.polled.get_mut(i)
                {
                    *slot = p;
                }
            }
        }
        if !ran || !app.registry.watch.has_touched() {
            break;
        }
    }
    // A generation bump made by a link (its source set by a handler) is
    // seen on the next pass.
}

/// The idle pass: what changed, and every link now and then.
pub fn idle_pass(app: &mut App) {
    let now = Instant::now();
    let full = match poll_interval() {
        Some(d) => app
            .registry
            .watch
            .last_poll
            .is_none_or(|t| now.duration_since(t) >= d),
        None => false,
    };
    if full {
        app.registry.watch.last_poll = Some(now);
    }
    pass(app, full);
}
