//! `WebSocketClient`: `ws://` and `wss://` text messages.

use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, TryRecvError, channel};
use std::time::Duration;

use ccl::component::ComponentBase;
use ccl::prelude::*;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeError;
use tungstenite::handshake::client::Request;
use tungstenite::http::Uri;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::socket::{MessageArgs, SocketErrorArgs, UiJob};

enum Out {
    Text(String),
    Close,
}

/// `WebSocketClient`: `Url`; `Connect`, `Send`, `Close`; `OnConnect`,
/// `OnMessage`, `OnClose`, `OnError`.
pub struct WebSocketClient {
    base: ComponentBase,
    pub url: String,
    link: Option<(Sender<Out>, Arc<AtomicBool>)>,
    generation: u64,
    pub on_connect: Event<()>,
    pub on_message: Event<MessageArgs>,
    pub on_close: Event<()>,
    pub on_error: Event<SocketErrorArgs>,
}

impl std::fmt::Debug for WebSocketClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WebSocketClient({})", self.url)
    }
}

impl Default for WebSocketClient {
    fn default() -> Self {
        WebSocketClient {
            base: ComponentBase::default(),
            url: String::new(),
            link: None,
            generation: 0,
            on_connect: Event::new(),
            on_message: Event::new(),
            on_close: Event::new(),
            on_error: Event::new(),
        }
    }
}

ccl::impl_component!(WebSocketClient, class = "WebSocketClient", base = base);

impl Component for WebSocketClient {
    fn before_destruction(&mut self, _app: &mut App) {
        self.close();
    }
}

/// How long connecting and the handshake may each take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The redirects followed, as `tungstenite::connect` does.
const MAX_REDIRECTS: u8 = 3;

/// `tungstenite::connect` has no timeout, so an unreachable host would hang
/// the worker: connect to each resolved address with one, and bound the
/// (TLS and WebSocket) handshake by read/write timeouts.  An HTTP redirect
/// is followed (up to [`MAX_REDIRECTS`]), relative locations included.
fn open(url: &str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    let (parts, _) = url
        .into_client_request()
        .map_err(|e| e.to_string())?
        .into_parts();
    let mut uri = parts.uri.clone();
    for attempt in 0..=MAX_REDIRECTS {
        let mut builder = Request::builder()
            .uri(uri.clone())
            .method(parts.method.clone())
            .version(parts.version);
        if let Some(h) = builder.headers_mut() {
            *h = parts.headers.clone();
        }
        let request = builder.body(()).map_err(|e| e.to_string())?;
        match open_once(request) {
            Ok(ws) => return Ok(ws),
            Err(Failed::Redirect(location)) if attempt < MAX_REDIRECTS => {
                let target = redirect_target(&uri, &location)?;
                if !allowed_redirect(&uri, &target) {
                    return Err(format!("refusing a redirect from wss to {location}"));
                }
                uri = target;
            }
            Err(Failed::Redirect(location)) => {
                return Err(format!("too many redirects (the last to {location})"));
            }
            Err(Failed::Other(e)) => return Err(e),
        }
    }
    unreachable!("the last attempt returns")
}

/// Why one connection attempt failed.
enum Failed {
    /// The server answered with a redirect to this location.
    Redirect(String),
    Other(String),
}

fn open_once(request: Request) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, Failed> {
    let other = |e: String| Failed::Other(e);
    let uri = request.uri();
    let host = uri
        .host()
        .ok_or_else(|| other("the URL has no host".into()))?;
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let mut error = format!("cannot resolve {host}");
    let mut stream = None;
    for addr in (host, port)
        .to_socket_addrs()
        .map_err(|e| other(format!("{host}: {e}")))?
    {
        match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => error = format!("{addr}: {e}"),
        }
    }
    let stream = stream.ok_or(Failed::Other(error))?;
    let _ = stream.set_nodelay(true);
    stream
        .set_read_timeout(Some(CONNECT_TIMEOUT))
        .map_err(|e| other(e.to_string()))?;
    stream
        .set_write_timeout(Some(CONNECT_TIMEOUT))
        .map_err(|e| other(e.to_string()))?;
    match tungstenite::client_tls(request, stream) {
        Ok((ws, _)) => Ok(ws),
        Err(HandshakeError::Failure(tungstenite::Error::Http(res)))
            if res.status().is_redirection() =>
        {
            match res.headers().get("Location").and_then(|l| l.to_str().ok()) {
                Some(l) => Err(Failed::Redirect(l.to_string())),
                None => Err(other(format!(
                    "the server redirected ({}) without a Location",
                    res.status()
                ))),
            }
        }
        // A read timeout surfaces as `WouldBlock` mid-handshake.
        Err(HandshakeError::Interrupted(_)) => Err(other("the handshake timed out".into())),
        Err(HandshakeError::Failure(e)) => Err(other(e.to_string())),
    }
}

/// Where a redirect from `from` to `location` goes: an absolute URL, or a path on the same server.
fn redirect_target(from: &Uri, location: &str) -> Result<Uri, String> {
    let bad = |e: &dyn std::fmt::Display| format!("bad redirect location {location}: {e}");
    let target: Uri = location.parse().map_err(|e| bad(&e))?;
    if target.host().is_some() {
        return Ok(target);
    }
    let mut parts = target.into_parts();
    parts.scheme = from.scheme().cloned();
    parts.authority = from.authority().cloned();
    Uri::from_parts(parts).map_err(|e| bad(&e))
}

/// EXT-22: a secure connection is never redirected to a plain one.
fn allowed_redirect(from: &Uri, to: &Uri) -> bool {
    !(from.scheme_str() == Some("wss") && to.scheme_str() != Some("wss"))
}

/// The read loop polls `stop` between reads; writes block as before.
fn set_timeout(stream: &mut MaybeTlsStream<TcpStream>) {
    let t = Some(Duration::from_millis(50));
    let s = match stream {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::Rustls(s) => &mut s.sock,
        _ => return,
    };
    let _ = s.set_read_timeout(t);
    let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
}

impl WebSocketClient {
    pub fn is_connected(&self) -> bool {
        self.link.is_some()
    }

    pub fn connect(&mut self, app: &mut App) {
        self.close();
        self.generation += 1;
        let generation = self.generation;
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.link = Some((tx, stop.clone()));
        let (url, me, sender) = (self.url.clone(), self.base.id(), app.sender());
        std::thread::spawn(move || {
            let to_ui = |f: UiJob<WebSocketClient>| {
                sender.queue(move |app| {
                    app.with_taken_as::<WebSocketClient, _>(me, |app, c| {
                        if c.generation == generation {
                            f(app, c)
                        }
                    });
                })
            };
            let mut ws = match open(&url) {
                Ok(ws) => ws,
                Err(message) => {
                    to_ui(Box::new(move |app, c| {
                        c.link = None;
                        ccl::fire!(c.on_error, app, c, &mut SocketErrorArgs { message });
                    }));
                    return;
                }
            };
            set_timeout(ws.get_mut());
            to_ui(Box::new(|app, c| ccl::fire!(c.on_connect, app, c, &mut ())));
            let mut error = None;
            'run: while !stop.load(Ordering::Relaxed) {
                match ws.read() {
                    Ok(Message::Text(t)) => {
                        if !to_ui(Box::new(move |app, c| {
                            ccl::fire!(c.on_message, app, c, &mut MessageArgs { text: t })
                        })) {
                            break;
                        }
                    }
                    Ok(Message::Binary(b)) => {
                        let t = String::from_utf8_lossy(&b).into_owned();
                        if !to_ui(Box::new(move |app, c| {
                            ccl::fire!(c.on_message, app, c, &mut MessageArgs { text: t })
                        })) {
                            break;
                        }
                    }
                    Ok(Message::Close(_))
                    | Err(tungstenite::Error::ConnectionClosed)
                    | Err(tungstenite::Error::AlreadyClosed) => break,
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(e) => {
                        error = Some(e.to_string());
                        break;
                    }
                }
                loop {
                    match rx.try_recv() {
                        Ok(Out::Text(t)) => {
                            if let Err(e) = ws.send(Message::Text(t)) {
                                error = Some(e.to_string());
                                break 'run;
                            }
                        }
                        Ok(Out::Close) | Err(TryRecvError::Disconnected) => {
                            let _ = ws.close(None);
                            break 'run;
                        }
                        Err(TryRecvError::Empty) => break,
                    }
                }
            }
            // `Close` sets `stop` too, which may end the loop before it reads
            // `Out::Close`: say goodbye to the server either way.
            if stop.load(Ordering::Relaxed) {
                // What was sent just before the close goes out first (EXT-19).
                while let Ok(Out::Text(t)) = rx.try_recv() {
                    if ws.send(Message::Text(t)).is_err() {
                        break;
                    }
                }
                let _ = ws.close(None);
                let _ = ws.flush();
            }
            to_ui(Box::new(move |app, c| {
                c.link = None;
                if let Some(message) = error {
                    ccl::fire!(c.on_error, app, c, &mut SocketErrorArgs { message });
                }
                ccl::fire!(c.on_close, app, c, &mut ());
            }));
        });
    }

    /// Sends a text message.
    pub fn send(&mut self, text: &str) -> bool {
        self.link
            .as_ref()
            .is_some_and(|(tx, _)| tx.send(Out::Text(text.to_string())).is_ok())
    }

    /// Closes the connection (no `OnClose`: you asked for it).
    pub fn close(&mut self) {
        if let Some((tx, stop)) = self.link.take() {
            let _ = tx.send(Out::Close);
            stop.store(true, Ordering::Relaxed);
            self.generation += 1;
        }
    }
}

ccl::published! {
    impl WebSocketClient {
        @base base;
        #[meta(key = true)] Url: Str (url);
        OnConnect: Event (on_connect);
        OnMessage: Event (on_message);
        OnClose: Event (on_close);
        OnError: Event (on_error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_redirects_stay_on_the_server() {
        let from: Uri = "wss://example.com:8443/old?x=1".parse().unwrap();
        assert_eq!(
            redirect_target(&from, "/new/ws").unwrap().to_string(),
            "wss://example.com:8443/new/ws"
        );
        assert_eq!(
            redirect_target(&from, "ws://other.org/ws")
                .unwrap()
                .to_string(),
            "ws://other.org/ws"
        );
    }

    #[test]
    fn a_wss_redirect_to_ws_is_refused() {
        let from: Uri = "wss://example.com/old".parse().unwrap();
        assert!(!allowed_redirect(
            &from,
            &"ws://other.org/ws".parse().unwrap()
        ));
        assert!(allowed_redirect(
            &from,
            &"wss://other.org/ws".parse().unwrap()
        ));
        let plain: Uri = "ws://example.com/old".parse().unwrap();
        assert!(allowed_redirect(
            &plain,
            &"ws://other.org/ws".parse().unwrap()
        ));
    }
}
