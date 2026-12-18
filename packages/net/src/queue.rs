//! `MessageQueue`: publish and subscribe inside the program.  Components
//! with the same `Channel` share one bus (across forms and threads);
//! `OnMessage` fires on the UI thread of the subscriber.
//!
//! Topics are words separated by `/` (`orders/new`).  A subscription may
//! use `+` for one word (`orders/+/paid`) and a final `#` for the rest
//! (`orders/#`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ccl::component::ComponentBase;
use ccl::prelude::*;

/// Whether `topic` is covered by the subscription `pattern`.
pub fn topic_matches(pattern: &str, topic: &str) -> bool {
    let (mut p, mut t) = (pattern.split('/'), topic.split('/'));
    loop {
        match (p.next(), t.next()) {
            (Some("#"), _) => return true,
            (Some("+"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

struct Subscriber {
    component: ComponentId,
    patterns: Vec<String>,
    sender: ccl::AppSender,
}

type Bus = Arc<Mutex<Vec<Subscriber>>>;

fn bus(channel: &str) -> Bus {
    static BUSES: OnceLock<Mutex<HashMap<String, Bus>>> = OnceLock::new();
    let mut all = BUSES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    all.entry(channel.to_string()).or_default().clone()
}

/// `OnMessage`: a message on a topic this component subscribed to.
#[derive(Clone, Debug, Default)]
pub struct QueueMessageArgs {
    pub topic: String,
    pub payload: String,
}

/// `MessageQueue`: `Channel`; `Subscribe(pattern)`, `Unsubscribe`,
/// `Publish(topic, payload)`.
pub struct MessageQueue {
    base: ComponentBase,
    pub channel: String,
    patterns: Vec<String>,
    joined: Option<Bus>,
    pub on_message: Event<QueueMessageArgs>,
}

impl std::fmt::Debug for MessageQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MessageQueue({})", self.channel)
    }
}

impl Default for MessageQueue {
    fn default() -> Self {
        MessageQueue {
            base: ComponentBase::default(),
            channel: "default".into(),
            patterns: Vec::new(),
            joined: None,
            on_message: Event::new(),
        }
    }
}

ccl::impl_component!(MessageQueue, class = "MessageQueue", base = base);

impl Component for MessageQueue {
    fn before_destruction(&mut self, _app: &mut App) {
        self.leave();
    }
}

impl MessageQueue {
    fn leave(&mut self) {
        if let Some(b) = self.joined.take() {
            let me = self.base.id();
            b.lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|s| s.component != me);
        }
    }

    fn sync_bus(&mut self, app: &App) {
        self.leave();
        if self.patterns.is_empty() {
            return;
        }
        let b = bus(&self.channel);
        b.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Subscriber {
                component: self.base.id(),
                patterns: self.patterns.clone(),
                sender: app.sender(),
            });
        self.joined = Some(b);
    }

    /// Receives messages whose topic `pattern` covers.
    pub fn subscribe(&mut self, app: &mut App, pattern: &str) {
        if !self.patterns.iter().any(|p| p == pattern) {
            self.patterns.push(pattern.to_string());
        }
        self.sync_bus(app);
    }

    pub fn unsubscribe(&mut self, app: &mut App, pattern: &str) {
        self.patterns.retain(|p| p != pattern);
        self.sync_bus(app);
    }

    /// Sends `payload` to every subscriber on this `Channel` (this
    /// component too, if it subscribed): how many it was queued for.
    pub fn publish(&self, topic: &str, payload: &str) -> usize {
        let b = bus(&self.channel);
        let subs = b.lock().unwrap_or_else(|e| e.into_inner());
        let mut n = 0;
        for s in subs
            .iter()
            .filter(|s| s.patterns.iter().any(|p| topic_matches(p, topic)))
        {
            let (id, topic, payload) = (s.component, topic.to_string(), payload.to_string());
            if s.sender.queue(move |app| {
                app.with_taken_as::<MessageQueue, _>(id, |app, q| {
                    ccl::fire!(
                        q.on_message,
                        app,
                        q,
                        &mut QueueMessageArgs { topic, payload }
                    )
                });
            }) {
                n += 1;
            }
        }
        n
    }
}

ccl::published! {
    impl MessageQueue {
        @base base;
        Channel: Str (channel);
        OnMessage: Event (on_message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn topic_names_match_their_subscribers() {
        assert!(topic_matches("orders/new", "orders/new"));
        assert!(!topic_matches("orders/new", "orders/old"));
        assert!(topic_matches("orders/#", "orders/new/eu") && topic_matches("orders/#", "orders"));
        assert!(
            topic_matches("orders/+/paid", "orders/7/paid")
                && !topic_matches("orders/+/paid", "orders/7/8/paid")
        );
        assert!(topic_matches("#", "anything/at/all"));
        assert!(!topic_matches("a/b", "a"));
    }

    #[test]
    fn publish_reaches_subscribers_of_the_channel() {
        let mut app = App::headless();
        let (a, b, other) = (
            app.create::<MessageQueue>(None),
            app.create::<MessageQueue>(None),
            app.create::<MessageQueue>(None),
        );
        let log = Rc::new(RefCell::new(Vec::new()));
        for (id, who, chan) in [
            (a, "a", "t-chan"),
            (b, "b", "t-chan"),
            (other, "other", "t-other"),
        ] {
            let l = log.clone();
            app.with_taken_as::<MessageQueue, _>(id, |app, q| {
                q.channel = chan.into();
                q.on_message.add(move |_app, _s, m| {
                    l.borrow_mut()
                        .push(format!("{who}:{}={}", m.topic, m.payload))
                });
                q.subscribe(app, "orders/#");
            });
        }
        let n = app
            .with_taken_as::<MessageQueue, _>(a, |_app, q| q.publish("orders/new", "7"))
            .unwrap();
        assert_eq!(n, 2);
        app.pump(3);
        let mut got = log.borrow().clone();
        got.sort();
        assert_eq!(
            got,
            vec!["a:orders/new=7".to_string(), "b:orders/new=7".to_string()]
        );
    }
}
