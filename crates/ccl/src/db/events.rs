//! `EventAlerter` (FireDAC's `TFDEventAlerter`): the server's events
//! (PostgreSQL's `LISTEN`/`NOTIFY`) as an `OnAlert` event of the program.
//! `Names` are the channels, `Active := True` (`Register`) listens on a
//! connection of the alerter's own, and a timer polls it every `Interval`
//! milliseconds; `Signal` sends an event.  CCL's `db-events` feature.

use super::{engine, transaction};
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::extctrls::Timer;

/// What arrived: the event (channel) and its payload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventAlertArgs {
    pub name: String,
    pub payload: String,
}

/// `EventAlerter`: see the module docs.
#[derive(Debug)]
pub struct EventAlerter {
    pub(crate) base: ComponentBase,
    /// `Connection`: the database whose events are listened to.
    pub connection: Option<ComponentId>,
    /// `Names`: the events (PostgreSQL channels).
    pub names: Vec<String>,
    /// `Interval`: how often the server is asked, in milliseconds.
    pub interval: u32,
    want_active: bool,
    /// `Active = True` streamed in: registered on the next idle cycle.
    pending: bool,
    /// The engine listening, while active.
    listening: Option<&'static str>,
    key: String,
    timer: Option<ComponentId>,
    /// `OnAlert`: an event arrived.
    pub on_alert: Event<EventAlertArgs>,
}

impl Default for EventAlerter {
    fn default() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        EventAlerter {
            base: ComponentBase::default(),
            connection: None,
            names: Vec::new(),
            interval: 250,
            want_active: false,
            pending: false,
            listening: None,
            key: format!("alerter{}", NEXT.fetch_add(1, Ordering::Relaxed)),
            timer: None,
            on_alert: Event::new(),
        }
    }
}

impl EventAlerter {
    /// Whether it listens now.
    pub fn active(&self) -> bool {
        self.listening.is_some()
    }

    /// `Register` (`Active := True`): listens to `Names` (a connection of
    /// its own) and polls every `Interval` ms.
    pub fn register(&mut self, app: &mut App) -> Result<(), String> {
        self.want_active = true;
        if self.listening.is_some() {
            return Ok(());
        }
        let id = self.connection.ok_or("Connection is not set")?;
        if self.names.iter().all(|n| n.trim().is_empty()) {
            return Err("Names is empty".into());
        }
        let c = transaction::connection(app, id).ok_or("Connection is not a connection")?;
        let (eng, params) = (c.engine(), c.engine_params()?);
        let names: Vec<String> = self
            .names
            .iter()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect();
        engine::listen(eng, &params, &self.key, &names)?;
        self.listening = Some(eng);
        self.start_timer(app);
        Ok(())
    }

    /// `Unregister` (`Active := False`).
    pub fn unregister(&mut self, app: &mut App) {
        self.want_active = false;
        if let Some(eng) = self.listening.take() {
            engine::unlisten(eng, &self.key);
        }
        if let Some(t) = self.timer.and_then(|t| app.get_mut::<Timer>(t)) {
            t.set_enabled(false);
        }
    }

    /// `Active := v`.
    pub fn set_active(&mut self, app: &mut App, v: bool) -> Result<(), String> {
        if v {
            self.register(app)
        } else {
            self.unregister(app);
            Ok(())
        }
    }

    /// `Signal`: sends event `name` with `payload` through the
    /// connection (PostgreSQL `NOTIFY`).
    pub fn signal(&self, app: &mut App, name: &str, payload: &str) -> Result<(), String> {
        let id = self.connection.ok_or("Connection is not set")?;
        let eng = transaction::connection(app, id)
            .ok_or("Connection is not a connection")?
            .engine();
        if eng != "postgres" {
            return Err(format!(
                "the {eng} engine has no events (PostgreSQL's LISTEN/NOTIFY has)"
            ));
        }
        let sql = format!(
            "NOTIFY {}, '{}'",
            super::ident(name.trim()),
            payload.replace('\'', "''")
        );
        transaction::exec_sql(app, id, &sql).map(drop)
    }

    /// Asks the server for the events that arrived and fires `OnAlert`
    /// for each; how many.
    pub fn poll(&mut self, app: &mut App) -> Result<usize, String> {
        let Some(eng) = self.listening else {
            return Ok(0);
        };
        let events = engine::poll_events(eng, &self.key)?;
        for (name, payload) in &events {
            let mut a = EventAlertArgs {
                name: name.clone(),
                payload: payload.clone(),
            };
            crate::fire!(self.on_alert, app, self, &mut a);
        }
        Ok(events.len())
    }

    fn start_timer(&mut self, app: &mut App) {
        let me = self.base.id();
        if !self.timer.is_some_and(|t| app.exists(t)) {
            let t = app.create::<Timer>(Some(me)).id();
            if let Some(tm) = app.get_mut::<Timer>(t) {
                tm.on_timer.set(move |app, _, _| {
                    app.with_taken_as::<EventAlerter, _>(me, |app, a| {
                        if let Err(e) = a.poll(app) {
                            app.handle_exception(format!("EventAlerter: {e}"));
                        }
                    });
                });
            }
            self.timer = Some(t);
        }
        let interval = self.interval.max(10);
        if let Some(tm) = self.timer.and_then(|t| app.get_mut::<Timer>(t)) {
            tm.set_interval(interval);
            tm.set_enabled(true);
        }
    }
}

crate::impl_component!(EventAlerter, class = "EventAlerter", base = base);

impl Component for EventAlerter {
    fn wants_idle(&self) -> bool {
        self.pending && self.connection.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        // `Active = True` in the form: registered once the connection is
        // there (not while it is designed).
        self.pending = false;
        if !self.base.is_designing()
            && let Err(e) = self.register(app)
        {
            app.handle_exception(format!("EventAlerter: {e}"));
        }
    }
    fn before_destruction(&mut self, app: &mut App) {
        self.unregister(app);
    }
    fn notification(&mut self, app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.connection == Some(component) {
            self.unregister(app);
            self.connection = None;
        }
    }
}

crate::published! {
    impl EventAlerter {
        @base base;
        Connection: Ref { get(s) s.connection; set(s, v) s.connection = v; }
        Names: Strings { get(s) s.names.clone(); set(s, v) s.names = v; }
        Interval: Int { get(s) s.interval as i64; set(s, v) { let v: i64 = v; s.interval = v.clamp(10, 3_600_000) as u32; }; }
        Active: Bool { get(s) s.want_active; set(s, v) { s.want_active = v; s.pending = v; }; }
        OnAlert: Event (on_alert);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(feature = "db-sqlite", feature = "db-classes"))]
    #[test]
    fn an_alerter_needs_a_server_with_events() {
        let mut app = App::headless();
        let c = app
            .create::<super::super::sqlite::SQLiteConnection>(None)
            .id();
        let a = app.create::<EventAlerter>(None).id();
        app.with_taken_as::<EventAlerter, _>(a, |app, al| {
            assert_eq!(al.register(app).unwrap_err(), "Connection is not set");
            al.connection = Some(c);
            assert_eq!(al.register(app).unwrap_err(), "Names is empty");
            al.names = vec!["orders".into()];
            let e = al.register(app).unwrap_err();
            assert!(
                e.contains("no events") || e.contains("no sqlite engine"),
                "{e}"
            );
            assert!(!al.active());
            assert!(
                al.signal(app, "orders", "x")
                    .unwrap_err()
                    .contains("no events")
            );
        });
        // Streamed: `Active = True` waits for the idle cycle.
        let al = app.get_mut::<EventAlerter>(a).unwrap();
        crate::reflect::Reflect::set_prop(al, "Active", crate::reflect::Value::Bool(true)).unwrap();
        assert!(al.wants_idle());
    }
}
