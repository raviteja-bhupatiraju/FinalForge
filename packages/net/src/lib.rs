//! The Net package: high-level, non-visual service components for CCL
//! programs.  Drop one on a form or data module, set a few published
//! properties, call a few methods, handle the events.
//!
//! - `RestClient`: HTTP requests with headers, timeout, retries and a
//!   small GET cache; the answer arrives as `OnResponse` or `OnError` on
//!   the UI thread.
//!
//! - `AuthProvider`: Basic, Bearer, API key or OAuth 2 client credentials for
//!   a `RestClient` (`Auth`).
//! - `Scheduler`: named jobs on an interval (`every 5m`) or a cron line;
//!   `OnRun` fires for each due job.
//!
//! - `MailSender`: SMTP mail (STARTTLS or TLS), HTML, attachments;
//!   `OnSent` or `OnError`.
//!
//! - `SocketClient`, `SocketServer`: TCP with messages cut at a delimiter.
//! - `WebSocketClient`: `ws://` and `wss://` text messages.
//! - `MessageQueue`: publish and subscribe inside the program, by topic.
//!
//! Each is its own Cargo feature; see `docs/superpowers/specs/2026-10-26-net-package-design.md`.

#[cfg(feature = "rest")]
pub mod auth;
#[cfg(feature = "rest")]
pub mod http;
#[cfg(feature = "rest")]
pub mod rest;

#[cfg(feature = "sockets")]
pub mod conn;
#[cfg(feature = "queue")]
pub mod queue;
#[cfg(feature = "scheduler")]
pub mod schedule;
#[cfg(feature = "scheduler")]
pub mod scheduler;
#[cfg(feature = "sockets")]
pub mod socket;
#[cfg(feature = "websocket")]
pub mod websocket;

#[cfg(feature = "mail")]
pub mod mail;
#[cfg(feature = "mail")]
pub mod mailsender;

#[cfg(feature = "rest")]
pub use auth::AuthProvider;
#[cfg(feature = "mail")]
pub use mailsender::MailSender;
#[cfg(feature = "queue")]
pub use queue::MessageQueue;
#[cfg(feature = "rest")]
pub use rest::RestClient;
#[cfg(feature = "scheduler")]
pub use scheduler::Scheduler;
#[cfg(feature = "sockets")]
pub use socket::{SocketClient, SocketServer};
#[cfg(feature = "websocket")]
pub use websocket::WebSocketClient;

/// The package's classes (what Final Forge and programs register).
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    #[cfg(feature = "rest")]
    {
        classes.register::<RestClient>();
        classes.register::<AuthProvider>();
    }
    #[cfg(feature = "scheduler")]
    classes.register::<Scheduler>();
    #[cfg(feature = "mail")]
    classes.register::<MailSender>();
    #[cfg(feature = "sockets")]
    {
        classes.register::<SocketClient>();
        classes.register::<SocketServer>();
    }
    #[cfg(feature = "websocket")]
    classes.register::<WebSocketClient>();
    #[cfg(feature = "queue")]
    classes.register::<MessageQueue>();
    #[cfg(not(any(
        feature = "rest",
        feature = "scheduler",
        feature = "mail",
        feature = "sockets",
        feature = "websocket",
        feature = "queue"
    )))]
    let _ = classes;
}

#[cfg(test)]
mod class_list_tests {
    /// The Net palette page: eight classes (the handoff document lists them by name).
    #[test]
    fn the_package_registers_its_eight_classes() {
        let mut classes = ccl::component::ClassRegistry::new();
        super::register_classes(&mut classes);
        assert_eq!(classes.names().len(), 8, "{:?}", classes.names());
        for n in [
            "AuthProvider",
            "MailSender",
            "MessageQueue",
            "RestClient",
            "Scheduler",
            "SocketClient",
            "SocketServer",
            "WebSocketClient",
        ] {
            assert!(classes.contains(n), "{n}");
        }
    }
}
