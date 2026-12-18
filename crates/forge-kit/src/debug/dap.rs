//! The Debug Adapter Protocol's wire: `Content-Length` framed JSON over a
//! debug adapter's stdin and stdout (or any reader and writer, for tests
//! and sockets).
//!
//! Like the language-server client, it is thread based and never blocks
//! the UI: a reader thread decodes the adapter's messages, a writer thread
//! drains an outgoing channel, a third keeps a tail of the adapter's
//! stderr.  [`DapClient::poll`] hands what arrived to the caller's thread;
//! the `notify` callback says when there is something to poll.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use serde_json::{Value, json};

/// Lines of the adapter's stderr kept for the exit report.
const STDERR_TAIL: usize = 30;

/// The largest message accepted (a bad `Content-Length` must not make the
/// IDE allocate gigabytes).
const MAX_MESSAGE: usize = 64 << 20;

/// How long a TCP adapter (CodeLLDB) gets to start listening.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// A message from the adapter.
#[derive(Clone, Debug, PartialEq)]
pub enum DapMessage {
    /// The answer to the request with sequence number `request_seq`.
    Response {
        request_seq: i64,
        command: String,
        success: bool,
        message: Option<String>,
        body: Value,
    },
    Event {
        event: String,
        body: Value,
    },
    /// A reverse request (`runInTerminal`, `startDebugging`): answer it
    /// with [`DapClient::respond`].
    Request {
        seq: i64,
        command: String,
        arguments: Value,
    },
    /// The connection closed (the adapter exited): why, with the tail of
    /// its stderr.
    Closed(String),
}

impl DapMessage {
    /// Decodes one protocol message.
    pub fn from_value(v: &Value) -> Option<DapMessage> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        match v.get("type")?.as_str()? {
            "response" => Some(DapMessage::Response {
                request_seq: v.get("request_seq")?.as_i64()?,
                command: s("command").unwrap_or_default(),
                success: v.get("success").and_then(Value::as_bool).unwrap_or(false),
                message: s("message"),
                body: v.get("body").cloned().unwrap_or(Value::Null),
            }),
            "event" => Some(DapMessage::Event {
                event: s("event")?,
                body: v.get("body").cloned().unwrap_or(Value::Null),
            }),
            "request" => Some(DapMessage::Request {
                seq: v.get("seq")?.as_i64()?,
                command: s("command")?,
                arguments: v.get("arguments").cloned().unwrap_or(Value::Null),
            }),
            _ => None,
        }
    }
}

/// Appends `dir` and the message to the file `FINAL_FORGE_DAP_LOG` names
/// (a log of the protocol for finding adapter problems).
fn log(dir: &str, v: &Value) {
    if let Some(path) = std::env::var_os("FINAL_FORGE_DAP_LOG")
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(f, "{dir} {v}");
    }
}

/// Frames `v` for the wire.
pub fn encode(v: &Value) -> Vec<u8> {
    let body = v.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// The longest header line read in one piece (a debuggee that shares the
/// adapter's stdout may write megabytes without a newline).
const MAX_HEADER: u64 = 8 << 10;

/// What the adapter's output held.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    /// A protocol message (`Null` for a body that is not JSON).
    Message(Value),
    /// Text that is not part of the protocol (the debuggee's output).
    Stray(String),
}

/// Where a stray line hides a header: the byte index of `Content-Length:`.
fn embedded_header(text: &str) -> Option<usize> {
    const KEY: &[u8] = b"content-length:";
    text.as_bytes()
        .windows(KEY.len())
        .position(|w| w.eq_ignore_ascii_case(KEY))
}

/// Reads one framed message or one piece of stray text; `Ok(None)` at the
/// end of the stream.  `carry` holds a header found at the end of a stray
/// line until the next call (start it empty).
pub fn read_frame(r: &mut impl BufRead, carry: &mut String) -> std::io::Result<Option<Frame>> {
    let mut len: Option<usize> = None;
    let mut buf = Vec::new();
    loop {
        let text = if carry.is_empty() {
            buf.clear();
            let n = (&mut *r).take(MAX_HEADER + 1).read_until(b'\n', &mut buf)?;
            if n == 0 {
                return Ok(None);
            }
            let ended = buf.last() == Some(&b'\n');
            let text = String::from_utf8_lossy(&buf).into_owned();
            if !ended && buf.len() as u64 > MAX_HEADER {
                // Too long for a header: stray text, in pieces.
                if len.is_none() {
                    return Ok(Some(Frame::Stray(text)));
                }
                continue;
            }
            text
        } else {
            std::mem::take(carry)
        };
        let t = text.trim();
        if t.is_empty() {
            if len.is_some() {
                break;
            }
            // Blank lines before a header (some adapters print one).
            continue;
        }
        if len.is_none()
            && let Some(at) = embedded_header(&text)
            && at > 0
        {
            // Text that ended without a newline, then a header.
            *carry = text[at..].to_string();
            return Ok(Some(Frame::Stray(text[..at].to_string())));
        }
        if let Some((k, v)) = t.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            len = v.trim().parse().ok();
        } else if len.is_none() {
            return Ok(Some(Frame::Stray(t.to_string())));
        }
    }
    let len = len.unwrap_or(0);
    if len > MAX_MESSAGE {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a message of {len} bytes"),
        ));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    // A body that is not JSON is one bad message, not a dead adapter: it is
    // skipped (`Null` decodes to no message) and the stream goes on.
    Ok(Some(Frame::Message(
        serde_json::from_slice(&body).unwrap_or(Value::Null),
    )))
}

/// Reads one framed message, skipping stray text; `Ok(None)` at the end of
/// the stream.
pub fn read_message(r: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    let mut carry = String::new();
    loop {
        match read_frame(r, &mut carry)? {
            None => return Ok(None),
            Some(Frame::Message(v)) => return Ok(Some(v)),
            Some(Frame::Stray(_)) => {}
        }
    }
}

/// A connection to a debug adapter.  See the module docs.
pub struct DapClient {
    out: Option<mpsc::Sender<Vec<u8>>>,
    incoming: mpsc::Receiver<DapMessage>,
    /// For messages made here (the program's output over TCP).
    output_tx: mpsc::Sender<DapMessage>,
    poll_pending: Arc<AtomicBool>,
    /// The adapter process (shared with the thread that connects to a TCP
    /// adapter, which watches it start).
    child: Option<Arc<Mutex<Child>>>,
    /// What the adapter started (the debuggee, helpers), ended with it (LSPDBG-18).
    tree: Option<crate::workflow::process_tree::ProcessTree>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    next_seq: i64,
    /// Requests in flight: sequence number to command.
    pending: HashMap<i64, String>,
    closed: bool,
}

impl DapClient {
    /// Starts the adapter `program args` in `cwd` (no console window on
    /// Windows) and connects to its stdio.
    pub fn spawn(
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        notify: Box<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<DapClient> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = cwd {
            cmd.current_dir(d);
        }
        crate::workflow::hide_console(&mut cmd);
        crate::workflow::process_tree::prepare(&mut cmd);
        let mut child = cmd.spawn()?;
        let tree = crate::workflow::process_tree::ProcessTree::attach(&child);
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other(
                "the debug adapter's pipes could not be opened",
            ));
        };
        let mut c = DapClient::connect(stdout, stdin, notify);
        let tail = c.stderr_tail.clone();
        std::thread::spawn(move || {
            for line in crate::workflow::lossy_lines(stderr) {
                let Ok(mut t) = tail.lock() else { break };
                if t.len() == STDERR_TAIL {
                    t.pop_front();
                }
                t.push_back(line);
            }
        });
        c.child = Some(Arc::new(Mutex::new(child)));
        c.tree = Some(tree);
        Ok(c)
    }

    /// Starts the adapter `program args --port <port>` and connects to it
    /// over TCP (CodeLLDB: the program it debugs then has the adapter's
    /// stdout and stderr to itself, which come back as `output` events).
    /// The connection is made on a worker thread (the adapter takes a
    /// moment to listen): requests wait for it, and when it cannot be made
    /// the client closes with why.
    pub fn spawn_tcp(
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        notify: Box<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<DapClient> {
        DapClient::spawn_tcp_with(program, args, cwd, notify, &|port| {
            vec!["--port".to_string(), port.to_string()]
        })
    }

    /// [`spawn_tcp`](Self::spawn_tcp) for an adapter that is told its port
    /// another way (`listen`: the arguments for port `p`; Delve's is
    /// `--listen=127.0.0.1:p`).
    pub fn spawn_tcp_with(
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        notify: Box<dyn Fn() + Send + Sync>,
        listen: &dyn Fn(u16) -> Vec<String>,
    ) -> std::io::Result<DapClient> {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))?
            .local_addr()?
            .port();
        let mut cmd = Command::new(program);
        cmd.args(args)
            .args(listen(port))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = cwd {
            cmd.current_dir(d);
        }
        crate::workflow::hide_console(&mut cmd);
        crate::workflow::process_tree::prepare(&mut cmd);
        let mut child = cmd.spawn()?;
        let tree = crate::workflow::process_tree::ProcessTree::attach(&child);
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other(
                "the debug adapter's pipes could not be opened",
            ));
        };
        let child = Arc::new(Mutex::new(child));
        let (read_tx, read_rx) = mpsc::channel();
        let (write_tx, write_rx) = mpsc::channel();
        let watched = child.clone();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let r = loop {
                match std::net::TcpStream::connect(("127.0.0.1", port)) {
                    Ok(s) => break s.try_clone().map(|w| (s, w)),
                    Err(e) => {
                        let exited = watched
                            .lock()
                            .map(|mut c| c.try_wait().ok().flatten().is_some())
                            .unwrap_or(true);
                        if exited || started.elapsed() > CONNECT_TIMEOUT {
                            if let Ok(mut c) = watched.lock() {
                                let _ = c.kill();
                            }
                            break Err(std::io::Error::new(
                                e.kind(),
                                format!("the debug adapter did not listen on port {port}: {e}"),
                            ));
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
            };
            match r {
                Ok((s, w)) => {
                    let _ = s.set_nodelay(true);
                    let _ = read_tx.send(Ok(s));
                    let _ = write_tx.send(Ok(w));
                }
                Err(e) => {
                    let _ = write_tx.send(Err(std::io::Error::new(e.kind(), e.to_string())));
                    let _ = read_tx.send(Err(e));
                }
            }
        });
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::from(notify);
        let n = notify.clone();
        let mut c = DapClient::connect(
            Deferred::new(read_rx),
            Deferred::new(write_rx),
            Box::new(move || n()),
        );
        // The program's output (it shares the adapter's stdout and stderr).
        for (pipe, category) in [
            (Box::new(stdout) as Box<dyn Read + Send>, "stdout"),
            (Box::new(stderr), "stderr"),
        ] {
            let (tx, pending, notify) =
                (c.output_tx.clone(), c.poll_pending.clone(), notify.clone());
            std::thread::spawn(move || {
                forward_output(pipe, |text| {
                    let sent = tx
                        .send(DapMessage::Event {
                            event: "output".into(),
                            body: json!({ "category": category, "output": text }),
                        })
                        .is_ok();
                    if sent {
                        pending.store(true, Ordering::Release);
                        notify();
                    }
                    sent
                });
            });
        }
        c.child = Some(child);
        c.tree = Some(tree);
        Ok(c)
    }

    /// Speaks DAP over `reader` and `writer` (a socket, a test's pipes).
    pub fn connect(
        reader: impl Read + Send + 'static,
        mut writer: impl Write + Send + 'static,
        notify: Box<dyn Fn() + Send + Sync>,
    ) -> DapClient {
        let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for frame in out_rx {
                if writer
                    .write_all(&frame)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        let (in_tx, in_rx) = mpsc::channel();
        let output_tx = in_tx.clone();
        let poll_pending = Arc::new(AtomicBool::new(false));
        let stderr_tail: Arc<Mutex<VecDeque<String>>> = Arc::default();
        let (pending, tail) = (poll_pending.clone(), stderr_tail.clone());
        std::thread::spawn(move || {
            let mut r = BufReader::new(reader);
            let mut carry = String::new();
            let why = loop {
                match read_frame(&mut r, &mut carry) {
                    Ok(Some(Frame::Stray(text))) => {
                        let m = DapMessage::Event {
                            event: "output".into(),
                            body: json!({ "category": "stdout", "output": format!("{text}\n") }),
                        };
                        if in_tx.send(m).is_err() {
                            return;
                        }
                        pending.store(true, Ordering::Release);
                        notify();
                    }
                    Ok(Some(Frame::Message(v))) => {
                        log("<<", &v);
                        if let Some(m) = DapMessage::from_value(&v) {
                            if in_tx.send(m).is_err() {
                                return;
                            }
                            pending.store(true, Ordering::Release);
                            notify();
                        }
                    }
                    Ok(None) => break "the debug adapter exited".to_string(),
                    Err(e) => break format!("the debug adapter's output could not be read: {e}"),
                }
            };
            // Let the stderr thread catch up with the last lines.
            std::thread::sleep(std::time::Duration::from_millis(50));
            let tail: Vec<String> = tail
                .lock()
                .map(|t| t.iter().cloned().collect())
                .unwrap_or_default();
            let why = if tail.is_empty() {
                why
            } else {
                format!("{why}:\n{}", tail.join("\n"))
            };
            let _ = in_tx.send(DapMessage::Closed(why));
            pending.store(true, Ordering::Release);
            notify();
        });
        DapClient {
            out: Some(out_tx),
            incoming: in_rx,
            output_tx,
            poll_pending,
            child: None,
            tree: None,
            stderr_tail,
            next_seq: 1,
            pending: HashMap::new(),
            closed: false,
        }
    }

    /// Sends request `command`; returns its sequence number.
    pub fn request(&mut self, command: &str, arguments: Value) -> i64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        let mut msg = json!({ "seq": seq, "type": "request", "command": command });
        if !arguments.is_null() {
            msg["arguments"] = arguments;
        }
        self.pending.insert(seq, command.to_string());
        self.send(&msg);
        seq
    }

    /// Answers reverse request `request_seq`.
    pub fn respond(&mut self, request_seq: i64, command: &str, success: bool, body: Value) {
        let seq = self.next_seq;
        self.next_seq += 1;
        let msg = json!({ "seq": seq, "type": "response", "request_seq": request_seq, "command": command, "success": success, "body": body });
        self.send(&msg);
    }

    fn send(&mut self, msg: &Value) {
        log(">>", msg);
        if let Some(out) = &self.out
            && out.send(encode(msg)).is_err()
        {
            self.out = None;
        }
    }

    /// What arrived since the last poll.
    pub fn poll(&mut self) -> Vec<DapMessage> {
        self.poll_pending.store(false, Ordering::Release);
        let mut out = Vec::new();
        while let Ok(m) = self.incoming.try_recv() {
            match &m {
                DapMessage::Response { request_seq, .. } => {
                    self.pending.remove(request_seq);
                }
                DapMessage::Closed(_) => {
                    self.closed = true;
                    self.out = None;
                }
                _ => {}
            }
            out.push(m);
        }
        out
    }

    /// Whether a poll is due (messages came since the last one).
    pub fn poll_pending(&self) -> bool {
        self.poll_pending.load(Ordering::Acquire)
    }

    /// The command of request `seq` while it is in flight.
    pub fn pending_command(&self, seq: i64) -> Option<&str> {
        self.pending.get(&seq).map(String::as_str)
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The last lines the adapter wrote to stderr.
    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .map(|t| t.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Sends `disconnect` with `arguments` and waits up to `timeout` for the
    /// adapter's answer (or for it to close); other messages are discarded.
    /// Whether the answer arrived (LSPDBG-03).
    pub fn disconnect_and_wait(&mut self, arguments: Value, timeout: std::time::Duration) -> bool {
        if self.closed || self.out.is_none() {
            return false;
        }
        let seq = self.request("disconnect", arguments);
        let end = std::time::Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            match self.incoming.recv_timeout(left) {
                Ok(DapMessage::Response { request_seq, .. }) if request_seq == seq => {
                    return true;
                }
                Ok(DapMessage::Closed(_)) => {
                    self.closed = true;
                    return false;
                }
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    }

    /// Sends `disconnect` (so the adapter ends or detaches what it started) and kills the adapter
    /// and its tree after `grace` on a thread of its own, so the UI thread does not wait
    /// (LSPDBG-18).  Without a live adapter it is a plain `kill`.
    pub fn kill_after_disconnect(&mut self, arguments: Value, grace: std::time::Duration) {
        if self.closed || self.out.is_none() {
            self.kill();
            return;
        }
        self.request("disconnect", arguments);
        let (tree, child) = (self.tree.take(), self.child.take());
        self.out = None;
        let spawned = std::thread::Builder::new()
            .name("dap-kill".into())
            .spawn(move || {
                std::thread::sleep(grace);
                if let Some(tree) = tree {
                    tree.kill();
                }
                if let Some(c) = child
                    && let Ok(mut c) = c.lock()
                {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            });
        let _ = spawned;
    }

    /// Stops the adapter process (and so the program it debugs).
    pub fn kill(&mut self) {
        self.out = None;
        if let Some(tree) = self.tree.take() {
            tree.kill();
        }
        if let Some(c) = self.child.take()
            && let Ok(mut c) = c.lock()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// What Delve prints on stdout to say where it listens: not the program's output.
const LISTENING: &str = "DAP server listening at";

/// Hands `emit` what `pipe` yields as it comes (a prompt without a newline
/// too), as text; a character split between two reads is held back.  The
/// adapter's announcement of its port is left out.  `emit` returns false to
/// stop (LSPDBG-12).
fn forward_output(mut pipe: impl Read, mut emit: impl FnMut(String) -> bool) {
    let mut buf = [0u8; 8 << 10];
    let mut carry: Vec<u8> = Vec::new();
    let mut held = String::new();
    loop {
        let n = pipe.read(&mut buf).unwrap_or(0);
        let eof = n == 0;
        carry.extend_from_slice(&buf[..n]);
        let text = match std::str::from_utf8(&carry) {
            Ok(t) => {
                let t = t.to_string();
                carry.clear();
                t
            }
            Err(e) if e.error_len().is_none() && !eof => {
                let v = e.valid_up_to();
                let t = String::from_utf8_lossy(&carry[..v]).into_owned();
                carry.drain(..v);
                t
            }
            Err(_) => {
                let t = String::from_utf8_lossy(&carry).into_owned();
                carry.clear();
                t
            }
        };
        held.push_str(&text);
        while let Some(i) = held.find('\n') {
            let line: String = held.drain(..=i).collect();
            if !line.starts_with(LISTENING) && !emit(line) {
                return;
            }
        }
        // A partial line is shown now, unless it may become the announcement.
        let may_announce = LISTENING.starts_with(held.as_str()) || held.starts_with(LISTENING);
        if !held.is_empty() && (eof || !may_announce) {
            let rest = std::mem::take(&mut held);
            if !rest.starts_with(LISTENING) && !emit(rest) {
                return;
            }
        }
        if eof {
            return;
        }
    }
}

/// One end of a TCP connection still being made: reads and writes wait for
/// it, and fail with why when it could not be made.
struct Deferred {
    rx: mpsc::Receiver<std::io::Result<std::net::TcpStream>>,
    stream: Option<std::net::TcpStream>,
}

impl Deferred {
    fn new(rx: mpsc::Receiver<std::io::Result<std::net::TcpStream>>) -> Deferred {
        Deferred { rx, stream: None }
    }

    fn stream(&mut self) -> std::io::Result<&mut std::net::TcpStream> {
        if self.stream.is_none() {
            let s = self.rx.recv().map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    "the debug adapter could not be reached",
                )
            })??;
            self.stream = Some(s);
        }
        Ok(self.stream.as_mut().expect("connected above"))
    }
}

impl Read for Deferred {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.stream()?.read(buf)
    }
}

impl Write for Deferred {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream()?.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.stream()?.flush()
    }
}

impl Drop for DapClient {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_output_is_forwarded_and_the_announcement_left_out() {
        // LSPDBG-12
        let input = "DAP server listening at: 127.0.0.1:5\nname: ".as_bytes();
        let mut got = Vec::new();
        forward_output(std::io::Cursor::new(input), |t| {
            got.push(t);
            true
        });
        assert_eq!(got, ["name: "]);
        let mut got = Vec::new();
        forward_output(std::io::Cursor::new("a\nb\u{e9}".as_bytes()), |t| {
            got.push(t);
            true
        });
        assert_eq!(got, ["a\n", "b\u{e9}"]);
    }

    #[test]
    fn frames_round_trip() {
        let v =
            json!({"seq": 1, "type": "event", "event": "output", "body": {"output": "héllo\n"}});
        let mut bytes = b"\r\n".to_vec();
        bytes.extend(encode(&v));
        bytes.extend(encode(&json!({"seq": 2, "type": "response", "request_seq": 7, "command": "next", "success": true})));
        let mut r = std::io::Cursor::new(bytes);
        let a = read_message(&mut r).unwrap().unwrap();
        assert_eq!(a, v);
        let b = DapMessage::from_value(&read_message(&mut r).unwrap().unwrap()).unwrap();
        assert_eq!(
            b,
            DapMessage::Response {
                request_seq: 7,
                command: "next".into(),
                success: true,
                message: None,
                body: Value::Null
            }
        );
        assert!(read_message(&mut r).unwrap().is_none());
        // A body that is not JSON is skipped, and the next message is read.
        let mut bad = b"Content-Length: 3\r\n\r\n{{{".to_vec();
        bad.extend(encode(&json!({"type": "event", "event": "x"})));
        let mut r = std::io::Cursor::new(bad);
        assert!(DapMessage::from_value(&read_message(&mut r).unwrap().unwrap()).is_none());
        assert!(DapMessage::from_value(&read_message(&mut r).unwrap().unwrap()).is_some());
        // Stray text is returned, even with a header glued to its end, and
        // a long line without a newline is read in capped pieces (LSPDBG-11).
        let mut raw = b"hello\xff world\nprompt> Content-Length: 2\r\n\r\n{}".to_vec();
        let mut r = std::io::Cursor::new(raw.clone());
        let mut carry = String::new();
        assert_eq!(
            read_frame(&mut r, &mut carry).unwrap(),
            Some(Frame::Stray("hello\u{fffd} world".into()))
        );
        assert_eq!(
            read_frame(&mut r, &mut carry).unwrap(),
            Some(Frame::Stray("prompt> ".into()))
        );
        assert_eq!(
            read_frame(&mut r, &mut carry).unwrap(),
            Some(Frame::Message(json!({})))
        );
        raw = vec![b'x'; 1 << 20];
        let mut r = std::io::Cursor::new(raw);
        let mut carry = String::new();
        let mut total = 0;
        while let Some(Frame::Stray(t)) = read_frame(&mut r, &mut carry).unwrap() {
            assert!(t.len() as u64 <= MAX_HEADER + 1);
            total += t.len();
        }
        assert_eq!(total, 1 << 20);
        assert_eq!(
            DapMessage::from_value(
                &json!({"seq": 3, "type": "request", "command": "runInTerminal", "arguments": {"args": ["a"]}})
            ),
            Some(DapMessage::Request {
                seq: 3,
                command: "runInTerminal".into(),
                arguments: json!({"args": ["a"]})
            })
        );
    }
}
