//! Live data at design time (Delphi's datasets that show their rows in
//! the form designer while `Active = True`).
//!
//! A form being designed (`csDesigning`) keeps its streamed values: its
//! data-aware controls and bindings never write back.  With live data on
//! (the default; [`set_enabled`] is the designer's "Live Data" switch):
//!
//! * a designed dataset with `Active = True` opens (and closes again when
//!   the switch goes off, keeping `Active = True` in the form);
//! * data-aware controls show the current record's field, and bindings
//!   whose source is an open dataset (or its data source) show their
//!   value, list bindings fill their lists, templates render: one way
//!   only, never written back;
//! * what they show never reaches the `.rfm`: before a control first
//!   shows live data its changed properties are remembered (a *shadow*),
//!   and the writer streams the remembered value for every property that
//!   still shows what live data put there.  A property changed by hand
//!   since (the Object Inspector) streams the new value.
//!
//! Off, designed datasets stay closed (still `Active` in the form) and
//! the controls show what the form streams.
//! A program never designs, so none of this runs in it: one `bool` test on
//! the designing paths, and an empty list for the writer to look at.

use std::cell::{Cell, RefCell};

use crate::app::App;
use crate::component::ComponentId;
use crate::reflect::{PropKind, Value};

thread_local! {
    static LIVE: Cell<bool> = const { Cell::new(true) };
    /// The controls showing live data: their streamed and shown values.
    static SHADOWS: RefCell<Vec<Shadow>> = const { RefCell::new(Vec::new()) };
}

/// A control showing live data: per property, the value the form streams
/// and the value live data put there.
struct Shadow {
    id: ComponentId,
    props: Vec<(&'static str, Value, Value)>,
}

/// Whether designed forms show live data.
pub fn enabled() -> bool {
    LIVE.with(Cell::get)
}

/// Turns live data at design time on or off.  Off: every control gets
/// its streamed values back and designed datasets close (on the next
/// idle cycle; `Active` stays as designed).  On: they open and show
/// again.
pub fn set_enabled(app: &mut App, on: bool) {
    if enabled() == on {
        return;
    }
    LIVE.with(|l| l.set(on));
    restore_all(app);
    reset_links(app);
}

/// Whether `id` shows live data (has values the form does not stream).
pub fn is_shadowed(id: ComponentId) -> bool {
    SHADOWS.with(|s| s.borrow().iter().any(|x| x.id == id))
}

/// The controls showing live data.
pub fn shadowed() -> Vec<ComponentId> {
    SHADOWS.with(|s| s.borrow().iter().map(|x| x.id).collect())
}

/// What the writer streams for property `prop` of `id` whose value is
/// `current`: the designed value when live data put `current` there,
/// `None` otherwise (stream `current`).
pub fn streamed(id: ComponentId, prop: &str, current: &Value) -> Option<Value> {
    SHADOWS.with(|s| {
        let s = s.borrow();
        let sh = s.iter().find(|x| x.id == id)?;
        sh.props
            .iter()
            .find(|(p, _, shown)| *p == prop && shown == current)
            .map(|(_, designed, _)| designed.clone())
    })
}

/// The stored, streamable property values of `id` (what live data may
/// change).
fn values(app: &App, id: ComponentId) -> Vec<(&'static str, Value)> {
    let Some(c) = app.get_dyn(id) else {
        return Vec::new();
    };
    c.prop_list()
        .into_iter()
        .filter(|p| {
            p.stored && !matches!(p.kind, PropKind::Event | PropKind::Object) && p.name != "Name"
        })
        .filter_map(|p| c.get_prop(p.name).map(|v| (p.name, v)))
        .collect()
}

/// Runs `show`, which puts live data into `target`, remembering the
/// designed value of every property it changes.
pub fn show<R>(app: &mut App, target: Option<ComponentId>, show: impl FnOnce(&mut App) -> R) -> R {
    let Some(t) = target.filter(|t| app.exists(*t)) else {
        return show(app);
    };
    let before = values(app, t);
    let r = show(app);
    // An `AutoSize` control takes the size of what it shows now, so that
    // the size is remembered with it.
    if app.control(t).is_some_and(|c| c.ctl().auto_size()) {
        crate::layout::auto_size(app, t);
    }
    let after = values(app, t);
    let changed: Vec<(&'static str, Value, Value)> = before
        .into_iter()
        .zip(after)
        .filter(|((a, va), (b, vb))| a == b && va != vb)
        .map(|((name, was), (_, now))| (name, was, now))
        .collect();
    if changed.is_empty() {
        return r;
    }
    SHADOWS.with(|s| {
        let mut s = s.borrow_mut();
        // Shadows of components gone (an undo rebuilds the form).
        s.retain(|x| app.exists(x.id));
        let i = match s.iter().position(|x| x.id == t) {
            Some(i) => i,
            None => {
                s.push(Shadow {
                    id: t,
                    props: Vec::new(),
                });
                s.len() - 1
            }
        };
        let props = &mut s[i].props;
        for (name, was, now) in changed {
            match props.iter_mut().find(|(p, _, _)| *p == name) {
                // Live data showed something else before: the designed
                // value stays, unless the property was set by hand since.
                Some((_, designed, shown)) => {
                    if *shown != was {
                        *designed = was;
                    }
                    *shown = now;
                }
                None => props.push((name, was, now)),
            }
        }
    });
    r
}

/// Puts `id`'s designed values back (those its live data still shows)
/// and forgets its shadow.
pub fn restore(app: &mut App, id: ComponentId) {
    let Some(sh) = SHADOWS.with(|s| {
        let mut s = s.borrow_mut();
        s.iter().position(|x| x.id == id).map(|i| s.remove(i))
    }) else {
        return;
    };
    if let Some(c) = app.get_dyn_mut(id) {
        for (name, designed, shown) in sh.props {
            if c.get_prop(name).as_ref() == Some(&shown) {
                let _ = c.set_prop(name, designed);
            }
        }
    }
    #[cfg(feature = "db")]
    if let Some(l) = app
        .control_mut(id)
        .and_then(|c| c.ctl_mut().data_link_mut())
    {
        (l.seen, l.data_set, l.last) = (0, None, None);
    }
}

/// Every control's designed values back.
pub fn restore_all(app: &mut App) {
    for id in shadowed() {
        restore(app, id);
    }
}

/// Data-aware controls and bindings of designed forms show their sources
/// again from scratch.
fn reset_links(app: &mut App) {
    #[cfg(feature = "db")]
    {
        let ids: Vec<ComponentId> = app
            .registry
            .iter()
            .filter(|(_, c)| {
                c.base().is_designing()
                    && c.as_control()
                        .is_some_and(|c| c.ctl().data_link().is_some())
            })
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            if let Some(l) = app
                .control_mut(id)
                .and_then(|c| c.ctl_mut().data_link_mut())
            {
                (l.seen, l.data_set, l.last) = (0, None, None);
            }
        }
    }
    #[cfg(feature = "binding")]
    crate::binding::notify::reset_designing(app);
    let _ = app;
}
