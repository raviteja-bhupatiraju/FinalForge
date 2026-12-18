//! `SocketClient` and `SocketServer`: TCP with messages cut at a
//! `Delimiter` (text, `\n` by default; empty: whatever arrives).

use std::collections::HashMap;
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use ccl::component::ComponentBase;
use ccl::prelude::*;

use crate::conn::{Out, delimiter_bytes, pump};

/// Work a connection thread hands to the UI thread for component `T`.
pub(crate) type UiJob<T> = Box<dyn FnOnce(&mut App, &mut T) + Send>;

/// `OnMessage` of a client: one message.
#[derive(Clone, Debug, Default)]
pub struct MessageArgs {
    pub text: String,
}

/// `OnError`: why a connection failed or ended.
#[derive(Clone, Debug, Default)]
pub struct SocketErrorArgs {
    pub message: String,
}

/// A client of a `SocketServer`.
#[derive(Clone, Debug, Default)]
pub struct ClientArgs {
    pub id: i64,
    pub address: String,
}

/// `OnMessage` of a server: a message of client `id`.
#[derive(Clone, Debug, Default)]
pub struct ClientMessageArgs {
    pub id: i64,
    pub text: String,
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

// ---------------------------------------------------------------------------
// SocketClient
// ---------------------------------------------------------------------------

/// `SocketClient`: `Host`, `Port`, `Delimiter`; `Connect`, `Send`, `Close`.
pub struct SocketClient {
    base: ComponentBase,
    pub host: String,
    pub port: i64,
    /// Ends a message: `\n` (default), `\r\n`, or empty for raw chunks.
    pub delimiter: String,
    pub timeout_ms: i64,
    link: Option<(Sender<Out>, Arc<AtomicBool>)>,
    /// Bumped by every connect and close: events of an older connection are dropped.
    generation: u64,
    pub on_connect: Event<()>,
    pub on_message: Event<MessageArgs>,
    pub on_close: Event<()>,
    pub on_error: Event<SocketErrorArgs>,
}

impl std::fmt::Debug for SocketClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SocketClient({}:{})", self.host, self.port)
    }
}

impl Default for SocketClient {
    fn default() -> Self {
        SocketClient {
            base: ComponentBase::default(),
            host: String::new(),
            port: 0,
            delimiter: "\\n".into(),
            timeout_ms: 10_000,
            link: None,
            generation: 0,
            on_connect: Event::new(),
            on_message: Event::new(),
            on_close: Event::new(),
            on_error: Event::new(),
        }
    }
}

ccl::impl_component!(SocketClient, class = "SocketClient", base = base);

impl Component for SocketClient {
    fn before_destruction(&mut self, _app: &mut App) {
        self.close_link();
    }
}

impl SocketClient {
    pub fn is_connected(&self) -> bool {
        self.link.is_some()
    }

    /// Connects in the background: `OnConnect`, then `OnMessage` for each
    /// message, then `OnClose` (and `OnError` first, if it ended badly).
    pub fn connect(&mut self, app: &mut App) {
        self.close_link();
        self.generation += 1;
        let generation = self.generation;
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.link = Some((tx, stop.clone()));
        let (host, port, delim, timeout) = (
            self.host.clone(),
            self.port.clamp(0, 65535) as u16,
            delimiter_bytes(&self.delimiter),
            Duration::from_millis(self.timeout_ms.max(1) as u64),
        );
        let (me, sender) = (self.base.id(), app.sender());
        std::thread::spawn(move || {
            let to_ui = |f: UiJob<SocketClient>| {
                sender.queue(move |app| {
                    app.with_taken_as::<SocketClient, _>(me, |app, c| {
                        if c.generation == generation {
                            f(app, c)
                        }
                    });
                })
            };
            let stream = (host.as_str(), port)
                .to_socket_addrs()
                .map_err(|e| e.to_string())
                .and_then(|mut addrs| {
                    addrs
                        .find_map(|a| TcpStream::connect_timeout(&a, timeout).ok())
                        .ok_or_else(|| format!("could not connect to {host}:{port}"))
                });
            let stream = match stream {
                Ok(s) => s,
                Err(message) => {
                    to_ui(Box::new(move |app, c| {
                        c.link = None;
                        ccl::fire!(c.on_error, app, c, &mut SocketErrorArgs { message });
                    }));
                    return;
                }
            };
            to_ui(Box::new(|app, c| ccl::fire!(c.on_connect, app, c, &mut ())));
            let err = pump(stream, rx, &delim, &stop, |m| {
                to_ui(Box::new(move |app, c| {
                    ccl::fire!(c.on_message, app, c, &mut MessageArgs { text: text(m) })
                }))
            });
            to_ui(Box::new(move |app, c| {
                c.link = None;
                if let Some(message) = err {
                    ccl::fire!(c.on_error, app, c, &mut SocketErrorArgs { message });
                }
                ccl::fire!(c.on_close, app, c, &mut ());
            }));
        });
    }

    /// Sends `text` and the delimiter.
    pub fn send(&mut self, text: &str) -> bool {
        let mut d = text.as_bytes().to_vec();
        d.extend(delimiter_bytes(&self.delimiter));
        self.send_bytes(d)
    }

    /// Sends `data` as it is.
    pub fn send_bytes(&mut self, data: Vec<u8>) -> bool {
        self.link
            .as_ref()
            .is_some_and(|(tx, _)| tx.send(Out::Data(data)).is_ok())
    }

    /// Closes the connection (no `OnClose`: you asked for it).
    pub fn close(&mut self) {
        self.close_link();
    }

    fn close_link(&mut self) {
        if let Some((tx, stop)) = self.link.take() {
            let _ = tx.send(Out::Close);
            stop.store(true, Ordering::Relaxed);
            self.generation += 1;
        }
    }
}

ccl::published! {
    impl SocketClient {
        @base base;
        #[meta(key = true)] Host: Str (host);
        #[meta(key = true)] Port: Int (port);
        Delimiter: Str (delimiter);
        TimeoutMs: Int (timeout_ms);
        OnConnect: Event (on_connect);
        OnMessage: Event (on_message);
        OnClose: Event (on_close);
        OnError: Event (on_error);
    }
}

// ---------------------------------------------------------------------------
// SocketServer
// ---------------------------------------------------------------------------

/// `SocketServer`: `Port`, `BindAddress`, `Delimiter`; `Listen`, `Stop`,
/// `Broadcast`, `SendTo`, `Disconnect`.
pub struct SocketServer {
    base: ComponentBase,
    pub port: i64,
    /// `127.0.0.1` (this computer only); `0.0.0.0` for the network.
    pub bind_address: String,
    pub delimiter: String,
    clients: HashMap<u64, Sender<Out>>,
    stop: Option<Arc<AtomicBool>>,
    generation: u64,
    bound_port: u16,
    pub on_client_connect: Event<ClientArgs>,
    pub on_message: Event<ClientMessageArgs>,
    pub on_client_close: Event<ClientArgs>,
    pub on_error: Event<SocketErrorArgs>,
}

impl std::fmt::Debug for SocketServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SocketServer({})", self.port)
    }
}

impl Default for SocketServer {
    fn default() -> Self {
        SocketServer {
            base: ComponentBase::default(),
            port: 0,
            bind_address: "127.0.0.1".into(),
            delimiter: "\\n".into(),
            clients: HashMap::new(),
            stop: None,
            generation: 0,
            bound_port: 0,
            on_client_connect: Event::new(),
            on_message: Event::new(),
            on_client_close: Event::new(),
            on_error: Event::new(),
        }
    }
}

ccl::impl_component!(SocketServer, class = "SocketServer", base = base);

impl Component for SocketServer {
    fn before_destruction(&mut self, _app: &mut App) {
        self.stop();
    }
}

impl SocketServer {
    pub fn is_listening(&self) -> bool {
        self.stop.is_some()
    }
    /// The port it listens on (the real one when `Port` is 0).
    pub fn local_port(&self) -> u16 {
        self.bound_port
    }
    pub fn client_count(&self) -> usize {
        self.clients.len()
    }

    /// Starts listening.  Returns the error at once when the port is taken.
    pub fn listen(&mut self, app: &mut App) -> Result<(), String> {
        self.stop();
        let listener =
            TcpListener::bind((self.bind_address.as_str(), self.port.clamp(0, 65535) as u16))
                .map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        self.bound_port = listener.local_addr().map_err(|e| e.to_string())?.port();
        self.generation += 1;
        let generation = self.generation;
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let (me, sender, delim) = (
            self.base.id(),
            app.sender(),
            delimiter_bytes(&self.delimiter),
        );
        std::thread::spawn(move || {
            let next = Arc::new(AtomicU64::new(1));
            let mut failures = 0u32;
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, addr)) => {
                        failures = 0;
                        let _ = stream.set_nonblocking(false);
                        let id = next.fetch_add(1, Ordering::Relaxed);
                        let (tx, rx) = channel();
                        let (sender, stop, delim) = (sender.clone(), stop.clone(), delim.clone());
                        let to_ui = move |sender: &ccl::AppSender, f: UiJob<SocketServer>| {
                            sender.queue(move |app| {
                                app.with_taken_as::<SocketServer, _>(me, |app, s| {
                                    if s.generation == generation {
                                        f(app, s)
                                    }
                                });
                            })
                        };
                        let address = addr.to_string();
                        let a2 = address.clone();
                        to_ui(
                            &sender,
                            Box::new(move |app, s| {
                                s.clients.insert(id, tx);
                                ccl::fire!(
                                    s.on_client_connect,
                                    app,
                                    s,
                                    &mut ClientArgs {
                                        id: id as i64,
                                        address: a2
                                    }
                                );
                            }),
                        );
                        std::thread::spawn(move || {
                            let s2 = sender.clone();
                            let err = pump(stream, rx, &delim, &stop, |m| {
                                to_ui(
                                    &s2,
                                    Box::new(move |app, s| {
                                        ccl::fire!(
                                            s.on_message,
                                            app,
                                            s,
                                            &mut ClientMessageArgs {
                                                id: id as i64,
                                                text: text(m)
                                            }
                                        )
                                    }),
                                )
                            });
                            to_ui(
                                &sender,
                                Box::new(move |app, s| {
                                    s.clients.remove(&id);
                                    if let Some(message) = err {
                                        ccl::fire!(
                                            s.on_error,
                                            app,
                                            s,
                                            &mut SocketErrorArgs { message }
                                        );
                                    }
                                    ccl::fire!(
                                        s.on_client_close,
                                        app,
                                        s,
                                        &mut ClientArgs {
                                            id: id as i64,
                                            address
                                        }
                                    );
                                }),
                            );
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20))
                    }
                    // EXT-25: transient accept errors do not end the listener.
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::ConnectionAborted
                                | std::io::ErrorKind::ConnectionReset
                                | std::io::ErrorKind::Interrupted
                        ) =>
                    {
                        continue;
                    }
                    Err(e) => {
                        failures += 1;
                        let message = e.to_string();
                        if failures >= 20 {
                            sender.queue(move |app| {
                                app.with_taken_as::<SocketServer, _>(me, |app, s| {
                                    if s.generation == generation {
                                        s.stop();
                                        let message =
                                            format!("the server stopped listening: {message}");
                                        ccl::fire!(
                                            s.on_error,
                                            app,
                                            s,
                                            &mut SocketErrorArgs { message }
                                        );
                                    }
                                });
                            });
                            break;
                        }
                        let m2 = message.clone();
                        sender.queue(move |app| {
                            app.with_taken_as::<SocketServer, _>(me, |app, s| {
                                if s.generation == generation {
                                    ccl::fire!(
                                        s.on_error,
                                        app,
                                        s,
                                        &mut SocketErrorArgs { message: m2 }
                                    );
                                }
                            });
                        });
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
        });
        Ok(())
    }

    /// Stops listening and disconnects every client.
    pub fn stop(&mut self) {
        if let Some(flag) = self.stop.take() {
            flag.store(true, Ordering::Relaxed);
            self.generation += 1;
        }
        for (_, tx) in self.clients.drain() {
            let _ = tx.send(Out::Close);
        }
    }

    /// Sends `text` and the delimiter to client `id`.
    pub fn send_to(&mut self, id: i64, text: &str) -> bool {
        let mut d = text.as_bytes().to_vec();
        d.extend(delimiter_bytes(&self.delimiter));
        self.clients
            .get(&(id as u64))
            .is_some_and(|tx| tx.send(Out::Data(d)).is_ok())
    }

    /// Sends `text` to every client: how many it reached.
    pub fn broadcast(&mut self, text: &str) -> usize {
        let mut d = text.as_bytes().to_vec();
        d.extend(delimiter_bytes(&self.delimiter));
        self.clients
            .values()
            .filter(|tx| tx.send(Out::Data(d.clone())).is_ok())
            .count()
    }

    pub fn disconnect(&mut self, id: i64) {
        if let Some(tx) = self.clients.get(&(id as u64)) {
            let _ = tx.send(Out::Close);
        }
    }
}

ccl::published! {
    impl SocketServer {
        @base base;
        Port: Int (port);
        BindAddress: Str (bind_address);
        Delimiter: Str (delimiter);
        OnClientConnect: Event (on_client_connect);
        OnMessage: Event (on_message);
        OnClientClose: Event (on_client_close);
        OnError: Event (on_error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Instant;

    #[test]
    fn a_client_and_a_server_talk() {
        let mut app = App::headless();
        let srv = app.create::<SocketServer>(None);
        let cli = app.create::<SocketClient>(None);
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let port = app
            .with_taken_as::<SocketServer, _>(srv, |app, s| {
                let l = log.clone();
                s.on_message.add(move |app, sender, a| {
                    l.borrow_mut().push(format!("server got {}", a.text));
                    if let Some(s) = sender.as_any_mut().downcast_mut::<SocketServer>() {
                        s.send_to(a.id, &format!("echo {}", a.text));
                    }
                    let _ = app;
                });
                s.listen(app).unwrap();
                s.local_port()
            })
            .unwrap();
        app.with_taken_as::<SocketClient, _>(cli, |app, c| {
            c.host = "127.0.0.1".into();
            c.port = port as i64;
            let (l1, l2) = (log.clone(), log.clone());
            c.on_connect.add(move |_app, sender, _| {
                if let Some(c) = sender.as_any_mut().downcast_mut::<SocketClient>() {
                    c.send("hello");
                }
                l1.borrow_mut().push("connected".into());
            });
            c.on_message
                .add(move |_app, _s, a| l2.borrow_mut().push(format!("client got {}", a.text)));
            c.connect(app);
        });
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && !log.borrow().iter().any(|l| l == "client got echo hello") {
            app.pump(1);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            *log.borrow(),
            vec![
                "connected".to_string(),
                "server got hello".to_string(),
                "client got echo hello".to_string()
            ]
        );
        app.with_taken_as::<SocketServer, _>(srv, |_a, s| s.stop());
    }

    #[test]
    fn a_message_sent_just_before_close_arrives() {
        // EXT-19
        let mut app = App::headless();
        let srv = app.create::<SocketServer>(None);
        let cli = app.create::<SocketClient>(None);
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let port = app
            .with_taken_as::<SocketServer, _>(srv, |app, s| {
                let l = log.clone();
                s.on_message.add(move |_app, _sender, a| {
                    l.borrow_mut().push(format!("server got {}", a.text))
                });
                s.listen(app).unwrap();
                s.local_port()
            })
            .unwrap();
        app.with_taken_as::<SocketClient, _>(cli, |app, c| {
            c.host = "127.0.0.1".into();
            c.port = port as i64;
            c.on_connect.add(move |_app, sender, _| {
                if let Some(c) = sender.as_any_mut().downcast_mut::<SocketClient>() {
                    c.send("bye");
                    c.close();
                }
            });
            c.connect(app);
        });
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && !log.borrow().iter().any(|l| l == "server got bye") {
            app.pump(1);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*log.borrow(), vec!["server got bye".to_string()]);
        app.with_taken_as::<SocketServer, _>(srv, |_a, s| s.stop());
    }
}
