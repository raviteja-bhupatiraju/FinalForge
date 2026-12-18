//! Two WebSocket clients talk through a real server on a free port.

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

#[tokio::test]
async fn a_message_reaches_every_client() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, $ID::app()).await.unwrap() });

    let url = format!("ws://{addr}/ws");
    let (mut alice, _) = connect_async(url.as_str()).await.unwrap();
    let (mut bob, _) = connect_async(url.as_str()).await.unwrap();
    alice.send(Message::text("hello")).await.unwrap();
    for client in [&mut alice, &mut bob] {
        let message = client.next().await.unwrap().unwrap();
        assert_eq!(message.to_text().unwrap(), "hello");
    }
}
