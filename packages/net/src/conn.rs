//! One TCP connection's read/write loop, shared by `SocketClient` and
//! `SocketServer`.  No component or UI in it.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

/// What the UI side asks a connection to do.
pub enum Out {
    Data(Vec<u8>),
    Close,
}

/// `\n`, `\r`, `\t` and `\\` written out in a property, as the bytes.
pub fn delimiter_bytes(text: &str) -> Vec<u8> {
    text.replace("\\r", "\r")
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\\", "\\")
        .into_bytes()
}

/// The most a message may grow to while its delimiter has not come: a peer
/// that never sends one would otherwise fill memory.
pub const MAX_MESSAGE: usize = 16 * 1024 * 1024;

/// Cuts complete messages off `buf` (all of it, as one, when `delim` is empty).
pub fn split_messages(buf: &mut Vec<u8>, delim: &[u8]) -> Vec<Vec<u8>> {
    split_from(buf, delim, 0)
}

/// `split_messages`, knowing no delimiter starts before `scanned` (what was
/// searched before the last read), so each byte is searched about once.
fn split_from(buf: &mut Vec<u8>, delim: &[u8], scanned: usize) -> Vec<Vec<u8>> {
    if delim.is_empty() {
        return if buf.is_empty() {
            Vec::new()
        } else {
            vec![std::mem::take(buf)]
        };
    }
    let mut out = Vec::new();
    let (mut start, mut from) = (0, scanned.min(buf.len()));
    while let Some(at) = buf[from..]
        .windows(delim.len())
        .position(|w| w == delim)
        .map(|i| from + i)
    {
        out.push(buf[start..at].to_vec());
        start = at + delim.len();
        from = start;
    }
    // One drain for all the messages, not one per message.
    buf.drain(..start);
    out
}

/// Writes what the UI side queued (EXT-19); whether a close (or the end of
/// the queue's sender) came, or the error that ended the write.
fn drain(stream: &mut TcpStream, rx: &Receiver<Out>) -> Result<bool, String> {
    loop {
        match rx.try_recv() {
            Ok(Out::Data(d)) => stream.write_all(&d).map_err(|e| e.to_string())?,
            Ok(Out::Close) | Err(TryRecvError::Disconnected) => return Ok(true),
            Err(TryRecvError::Empty) => return Ok(false),
        }
    }
}

/// Runs the connection until it closes, `stop` is set, `Out::Close` arrives
/// or `on_message` returns false (the program is going away).  The error
/// that ended it, if one did.
pub fn pump(
    mut stream: TcpStream,
    rx: Receiver<Out>,
    delim: &[u8],
    stop: &AtomicBool,
    mut on_message: impl FnMut(Vec<u8>) -> bool,
) -> Option<String> {
    let _ = stream.set_nodelay(true);
    if let Err(e) = stream.set_read_timeout(Some(Duration::from_millis(50))) {
        return Some(e.to_string());
    }
    // A peer that stops reading must not block this loop (and `stop`) forever.
    if let Err(e) = stream.set_write_timeout(Some(Duration::from_secs(30))) {
        return Some(e.to_string());
    }
    let (mut buf, mut chunk) = (Vec::new(), [0u8; 8192]);
    loop {
        if stop.load(Ordering::Relaxed) {
            // What was sent just before the close still goes out (the write
            // timeout bounds it).
            return drain(&mut stream, &rx).err();
        }
        match stream.read(&mut chunk) {
            Ok(0) => {
                if !buf.is_empty() {
                    on_message(std::mem::take(&mut buf));
                }
                return None;
            }
            Ok(n) => {
                // A delimiter split across reads starts at most `len - 1` bytes back.
                let scanned = buf.len().saturating_sub(delim.len().saturating_sub(1));
                buf.extend_from_slice(&chunk[..n]);
                for m in split_from(&mut buf, delim, scanned) {
                    if !on_message(m) {
                        return None;
                    }
                }
                if buf.len() > MAX_MESSAGE {
                    return Some(format!(
                        "a message is longer than {MAX_MESSAGE} bytes (no delimiter)"
                    ));
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Some(e.to_string()),
        }
        match drain(&mut stream, &rx) {
            Ok(true) => return None,
            Ok(false) => {}
            Err(e) => return Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn received_bytes_are_framed_by_the_delimiter() {
        assert_eq!(delimiter_bytes("\\r\\n"), b"\r\n");
        assert_eq!(delimiter_bytes(""), b"");
        let mut buf = b"one\ntwo\nthr".to_vec();
        assert_eq!(
            split_messages(&mut buf, b"\n"),
            vec![b"one".to_vec(), b"two".to_vec()]
        );
        assert_eq!(buf, b"thr");
        assert_eq!(split_messages(&mut buf, b""), vec![b"thr".to_vec()]);
        assert!(buf.is_empty());
        let mut crlf = b"a\r\nb\r\n".to_vec();
        assert_eq!(
            split_messages(&mut crlf, b"\r\n"),
            vec![b"a".to_vec(), b"b".to_vec()]
        );
        // A delimiter split across two reads.
        let mut part = b"x\r".to_vec();
        let scanned = part.len() - 1;
        assert!(split_from(&mut part, b"\r\n", 0).is_empty());
        part.extend_from_slice(b"\ny");
        assert_eq!(split_from(&mut part, b"\r\n", scanned), vec![b"x".to_vec()]);
        assert_eq!(part, b"y");
    }
}
