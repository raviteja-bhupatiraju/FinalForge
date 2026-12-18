//! $NAME: a chat over WebSockets on axum.  `GET /` is the page
//! (static/index.html), `GET /ws` the WebSocket: every text message a
//! client sends goes to every client.

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{Html, Response};
use axum::routing::get;
use axum::Router;
use tokio::sync::broadcast::{self, error::RecvError};

/// The chat's routes, with a channel of their own.
pub fn app() -> Router {
    let (tx, _) = broadcast::channel::<String>(100);
    Router::new().route("/", get(page)).route("/ws", get(socket)).with_state(tx)
}

async fn page() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

async fn socket(upgrade: WebSocketUpgrade, State(tx): State<broadcast::Sender<String>>) -> Response {
    // Subscribed before the answer, so no message is missed.
    let rx = tx.subscribe();
    upgrade.on_upgrade(move |socket| client(socket, tx, rx))
}

/// One client: its messages go to the channel, the channel's to it.
async fn client(mut socket: WebSocket, tx: broadcast::Sender<String>, mut rx: broadcast::Receiver<String>) {
    loop {
        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) => {
                    let _ = tx.send(text.to_string());
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            text = rx.recv() => match text {
                Ok(text) => {
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
        }
    }
}
