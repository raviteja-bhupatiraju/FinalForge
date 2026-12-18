//! $NAME: a chat server on tokio.  Each client is a task; what one sends
//! goes to the others through a broadcast channel.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;

/// A message, and the client that sent it (who does not get it back).
type Message = (usize, String);

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:7878".into());
    let listener = TcpListener::bind(&addr).await?;
    println!("Chat server on {addr}: connect with `telnet {}` or `nc {}`", addr.replace(':', " "), addr.replace(':', " "));
    serve(listener).await
}

/// Accepts clients for ever.
async fn serve(listener: TcpListener) -> std::io::Result<()> {
    let (tx, _) = broadcast::channel::<Message>(100);
    let mut count = 0;
    loop {
        let (stream, peer) = listener.accept().await?;
        count += 1;
        let (id, tx, rx) = (count, tx.clone(), tx.subscribe());
        println!("{peer} connected");
        tokio::spawn(async move {
            if let Err(e) = client(stream, id, tx, rx).await {
                eprintln!("{peer}: {e}");
            }
            println!("{peer} left");
        });
    }
}

/// Talks with one client: its lines go out, the others' come in.
async fn client(stream: TcpStream, id: usize, tx: broadcast::Sender<Message>, mut rx: broadcast::Receiver<Message>) -> std::io::Result<()> {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let mut name = format!("guest{id}");
    write.write_all(format!("Welcome, {name}! /name NEW renames you, /quit leaves.\n").as_bytes()).await?;
    let _ = tx.send((id, format!("* {name} joined")));
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Some(line) = line? else { break };
                let line = line.trim();
                if line == "/quit" {
                    break;
                } else if let Some(new) = line.strip_prefix("/name ") {
                    let new = new.trim().to_string();
                    let _ = tx.send((id, format!("* {name} is now {new}")));
                    name = new;
                } else if !line.is_empty() {
                    let _ = tx.send((id, format!("[{name}] {line}")));
                }
            }
            message = rx.recv() => match message {
                Ok((from, text)) if from != id => write.write_all(format!("{text}\n").as_bytes()).await?,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            },
        }
    }
    let _ = tx.send((id, format!("* {name} left")));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn read_line(lines: &mut tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>) -> String {
        lines.next_line().await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn a_message_reaches_the_other_client() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve(listener));

        let (a_read, _a_write) = TcpStream::connect(addr).await.unwrap().into_split();
        let mut a = BufReader::new(a_read).lines();
        assert!(read_line(&mut a).await.starts_with("Welcome, guest1"));

        let (b_read, mut b_write) = TcpStream::connect(addr).await.unwrap().into_split();
        let mut b = BufReader::new(b_read).lines();
        assert!(read_line(&mut b).await.starts_with("Welcome, guest2"));
        assert_eq!(read_line(&mut a).await, "* guest2 joined");

        b_write.write_all(b"/name bob\nhello\n").await.unwrap();
        assert_eq!(read_line(&mut a).await, "* guest2 is now bob");
        assert_eq!(read_line(&mut a).await, "[bob] hello");
    }
}
