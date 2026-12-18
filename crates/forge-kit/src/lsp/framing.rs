//! Reading server messages with bounded sizes: `lsp-server`'s
//! `Message::read` trusts any `Content-Length` and header line, so a broken
//! or hostile server could make the IDE allocate without limit.

use std::io::{self, BufRead, Read};

use lsp_server::Message;

use crate::remote::bridge::{MAX_BODY, content_length};

/// The most header bytes in one message (lines and terminators together).
const MAX_HEADER: usize = 8 << 10;

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

/// Reads one framed message; `Ok(None)` at the end of the stream (also in
/// the middle of a header, as `lsp-server` does). A body that is not
/// JSON-RPC is consumed and reported as an `InvalidData` error naming the
/// "payload", so the caller can skip it.
pub(crate) fn read_message(r: &mut impl BufRead) -> io::Result<Option<Message>> {
    let mut headers = String::new();
    let mut total = 0usize;
    let mut line = Vec::new();
    loop {
        line.clear();
        let room = (MAX_HEADER - total) as u64 + 1;
        let n = (&mut *r).take(room).read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(None);
        }
        total += n;
        if total > MAX_HEADER {
            return Err(invalid(format!(
                "message headers longer than {MAX_HEADER} bytes"
            )));
        }
        if line.last() != Some(&b'\n') {
            return Ok(None);
        }
        let text = std::str::from_utf8(&line)
            .map_err(|_| invalid("malformed header: not UTF-8".into()))?;
        let text = text.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            break;
        }
        if !text.contains(':') {
            return Err(invalid(format!("malformed header: {text:?}")));
        }
        headers.push_str(text);
        headers.push('\n');
    }
    let len = content_length(&headers).ok_or_else(|| invalid("no Content-Length".into()))?;
    if len > MAX_BODY {
        return Err(invalid(format!("a message of {len} bytes is too large")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| invalid(format!("malformed LSP payload: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn frame(body: &str) -> String {
        format!("Content-Length: {}\r\n\r\n{body}", body.len())
    }

    #[test]
    fn reads_messages_until_the_end() {
        let a = r#"{"jsonrpc":"2.0","id":1,"result":null}"#;
        let b = r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#;
        let wire = format!("{}{}", frame(a), frame(b));
        let mut r = BufReader::new(wire.as_bytes());
        assert!(matches!(
            read_message(&mut r),
            Ok(Some(Message::Response(_)))
        ));
        assert!(
            matches!(read_message(&mut r), Ok(Some(Message::Notification(n))) if n.method == "initialized")
        );
        assert!(matches!(read_message(&mut r), Ok(None)));
    }

    #[test]
    fn rejects_an_oversized_length_without_allocating_it() {
        let wire = format!("Content-Length: {}\r\n\r\n{{}}", MAX_BODY + 1);
        let e = read_message(&mut BufReader::new(wire.as_bytes())).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        assert!(!e.to_string().contains("payload"), "{e}");
        let wire = format!("Content-Length: {}\r\n\r\n", usize::MAX);
        assert!(read_message(&mut BufReader::new(wire.as_bytes())).is_err());
    }

    #[test]
    fn rejects_an_endless_header() {
        let wire = "X".repeat(MAX_HEADER * 4);
        let e = read_message(&mut BufReader::new(wire.as_bytes())).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        let many = "X-Pad: 1234567890\r\n".repeat(MAX_HEADER);
        assert!(read_message(&mut BufReader::new(many.as_bytes())).is_err());
    }

    #[test]
    fn a_truncated_body_is_an_error_and_a_bad_one_is_skippable() {
        let wire = "Content-Length: 100\r\n\r\n{\"jsonrpc\":";
        let e = read_message(&mut BufReader::new(wire.as_bytes())).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
        // A truncated header is the end of the stream.
        assert!(matches!(
            read_message(&mut BufReader::new("Content-Len".as_bytes())),
            Ok(None)
        ));
        let wire = format!(
            "{}{}",
            frame("[1,2]"),
            frame(r#"{"jsonrpc":"2.0","id":2,"result":1}"#)
        );
        let mut r = BufReader::new(wire.as_bytes());
        let e = read_message(&mut r).unwrap_err();
        assert!(
            e.kind() == io::ErrorKind::InvalidData && e.to_string().contains("payload"),
            "{e}"
        );
        assert!(matches!(
            read_message(&mut r),
            Ok(Some(Message::Response(_)))
        ));
    }
}
