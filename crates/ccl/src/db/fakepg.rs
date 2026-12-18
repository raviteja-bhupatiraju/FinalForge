//! A PostgreSQL server for tests: it speaks the wire protocol on a local port and follows
//! transactions and savepoints as the server does, over one table of text rows.
//!
//! A statement with the word `FAIL`, or a row with the value `bad`, is an error; `HANGUP` closes
//! the connection.

use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

type Rows = Vec<Vec<Option<String>>>;

/// The server's port, the rows it keeps and the statements it ran (`connection: statement`).
#[derive(Clone)]
pub struct FakePg {
    pub port: u16,
    rows: Arc<Mutex<Rows>>,
    log: Arc<Mutex<Vec<String>>>,
}

impl FakePg {
    pub fn start() -> FakePg {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = FakePg {
            port: listener.local_addr().unwrap().port(),
            rows: Arc::default(),
            log: Arc::default(),
        };
        let s = server.clone();
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let (Ok(stream), s) = (stream, s.clone()) else {
                    return;
                };
                std::thread::spawn(move || {
                    Conn {
                        server: s,
                        number: n + 1,
                        status: b'I',
                        begun: Vec::new(),
                        savepoints: Vec::new(),
                    }
                    .serve(stream)
                });
            }
        });
        server
    }

    /// The engine parameters of connection `key` to it.
    pub fn params(&self, key: &str) -> Vec<(String, String)> {
        [
            ("connection", key),
            ("host", "127.0.0.1"),
            ("port", &self.port.to_string()),
            ("user", "u"),
            ("sslmode", "disable"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .to_vec()
    }

    /// The rows, `NULL` as `-`.
    pub fn rows(&self) -> Vec<String> {
        let show = |r: &Vec<Option<String>>| {
            r.iter()
                .map(|v| v.as_deref().unwrap_or("-"))
                .collect::<Vec<_>>()
                .join(",")
        };
        self.rows.lock().unwrap().iter().map(show).collect()
    }

    /// The statements run since the last call.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

struct Conn {
    server: FakePg,
    number: usize,
    /// `I` idle, `T` in a transaction, `E` in a failed one.
    status: u8,
    /// The rows when the transaction began.
    begun: Rows,
    savepoints: Vec<(String, Rows)>,
}

fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    [&[kind][..], &(body.len() as i32 + 4).to_be_bytes(), body].concat()
}

/// The zero-terminated text at `at`, which moves past it.
fn text(body: &[u8], at: &mut usize) -> String {
    let end = *at + body[*at..].iter().position(|b| *b == 0).unwrap();
    let s = String::from_utf8(body[*at..end].to_vec()).unwrap();
    *at = end + 1;
    s
}

fn int16(body: &[u8], at: &mut usize) -> i16 {
    *at += 2;
    i16::from_be_bytes(body[*at - 2..*at].try_into().unwrap())
}

fn int32(body: &[u8], at: &mut usize) -> i32 {
    *at += 4;
    i32::from_be_bytes(body[*at - 4..*at].try_into().unwrap())
}

/// The columns a statement returns: none, unless it is a `SELECT`.
fn columns(sql: &str) -> &'static [&'static str] {
    match sql.to_ascii_lowercase() {
        s if s.starts_with("select *") => &["id", "name"],
        s if s.starts_with("select") => &["value"],
        _ => &[],
    }
}

fn row_description(names: &[&str]) -> Vec<u8> {
    if names.is_empty() {
        return message(b'n', &[]);
    }
    let mut b = (names.len() as i16).to_be_bytes().to_vec();
    for n in names {
        b.extend(n.as_bytes());
        // The name's end, no table and column; type text (25), any length, text format.
        b.extend([0; 7]);
        b.extend(25i32.to_be_bytes());
        b.extend((-1i16).to_be_bytes());
        b.extend((-1i32).to_be_bytes());
        b.extend(0i16.to_be_bytes());
    }
    message(b'T', &b)
}

impl Conn {
    fn serve(mut self, mut out: TcpStream) {
        out.set_nodelay(true).unwrap();
        let mut input = BufReader::new(out.try_clone().unwrap());
        let mut read = move |typed: bool| -> Option<(u8, Vec<u8>)> {
            let mut kind = [0u8; 1];
            if typed {
                input.read_exact(&mut kind).ok()?;
            }
            let mut len = [0u8; 4];
            input.read_exact(&mut len).ok()?;
            let mut body = vec![0; i32::from_be_bytes(len) as usize - 4];
            input.read_exact(&mut body).ok()?;
            Some((kind[0], body))
        };
        if read(false).is_none() {
            return;
        }
        let hello = [
            message(b'R', &0i32.to_be_bytes()),
            message(b'K', &[0; 8]),
            message(b'Z', b"I"),
        ];
        if out.write_all(&hello.concat()).is_err() {
            return;
        }
        let mut prepared: Vec<(String, String)> = Vec::new();
        let mut portal = (String::new(), Vec::new());
        // After an error everything up to the next Sync is skipped.
        let mut skipping = false;
        while let Some((kind, body)) = read(true) {
            let mut at = 0;
            let reply = match kind {
                b'X' => return,
                b'S' => {
                    skipping = false;
                    message(b'Z', &[self.status])
                }
                _ if skipping => continue,
                b'Q' => {
                    let sql = text(&body, &mut at);
                    if sql.contains("HANGUP") {
                        return;
                    }
                    self.simple(&sql)
                }
                b'P' => {
                    let name = text(&body, &mut at);
                    let sql = text(&body, &mut at);
                    if self.status == b'E' {
                        skipping = true;
                        self.aborted()
                    } else {
                        prepared.retain(|(n, _)| *n != name);
                        prepared.push((name, sql));
                        message(b'1', &[])
                    }
                }
                b'D' => {
                    at = 1;
                    let name = text(&body, &mut at);
                    let sql = &prepared.iter().find(|(n, _)| *n == name).unwrap().1;
                    let n = sql.matches('$').count();
                    let mut p = (n as i16).to_be_bytes().to_vec();
                    p.extend(25i32.to_be_bytes().repeat(n));
                    [message(b't', &p), row_description(columns(sql))].concat()
                }
                b'B' => {
                    text(&body, &mut at);
                    let name = text(&body, &mut at);
                    let formats = int16(&body, &mut at) as usize;
                    at += 2 * formats;
                    let values = (0..int16(&body, &mut at))
                        .map(|_| {
                            let len = usize::try_from(int32(&body, &mut at)).ok()?;
                            at += len;
                            Some(String::from_utf8(body[at - len..at].to_vec()).unwrap())
                        })
                        .collect();
                    let sql = prepared.iter().find(|(n, _)| *n == name).unwrap().1.clone();
                    portal = (sql, values);
                    message(b'2', &[])
                }
                b'E' => self.run(&portal.0, &portal.1).unwrap_or_else(|e| {
                    skipping = true;
                    e
                }),
                b'C' => message(b'3', &[]),
                _ => continue,
            };
            if out.write_all(&reply).is_err() {
                return;
            }
        }
    }

    /// The reply to a simple query: its statements up to the first that fails.
    fn simple(&mut self, sql: &str) -> Vec<u8> {
        let mut reply = Vec::new();
        for s in sql.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            match self.run(s, &[]) {
                Ok(r) => {
                    if !columns(s).is_empty() {
                        reply.extend(row_description(columns(s)));
                    }
                    reply.extend(r);
                }
                Err(e) => {
                    reply.extend(e);
                    break;
                }
            }
        }
        if reply.is_empty() {
            reply = message(b'I', &[]);
        }
        reply.extend(message(b'Z', &[self.status]));
        reply
    }

    fn failure(&mut self, state: &str, text: &str) -> Vec<u8> {
        if self.status == b'T' {
            self.status = b'E';
        }
        message(
            b'E',
            format!("SERROR\0VERROR\0C{state}\0M{text}\0\0").as_bytes(),
        )
    }

    fn aborted(&mut self) -> Vec<u8> {
        self.failure("25P02", "current transaction is aborted")
    }

    /// The reply to one statement, or its error.
    fn run(&mut self, sql: &str, values: &[Option<String>]) -> Result<Vec<u8>, Vec<u8>> {
        let entry = format!("{}: {sql}", self.number);
        self.server.log.lock().unwrap().push(entry);
        let lower = sql.to_ascii_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let ends = matches!(words[0], "commit" | "end" | "rollback");
        if self.status == b'E' && !ends {
            return Err(self.aborted());
        }
        let table = self.server.rows.clone();
        let mut rows = table.lock().unwrap();
        let mut reply = Vec::new();
        let tag: String = match words[..] {
            ["begin" | "start", ..] => {
                self.status = b'T';
                self.begun = rows.clone();
                "BEGIN".into()
            }
            ["savepoint", name] => {
                if self.status != b'T' {
                    return Err(self.failure("25P01", "SAVEPOINT outside a transaction"));
                }
                self.savepoints.push((name.into(), rows.clone()));
                "SAVEPOINT".into()
            }
            ["release", "savepoint", name] | ["rollback", "to", "savepoint", name] => {
                let Some(i) = self.savepoints.iter().rposition(|(n, _)| n == name) else {
                    return Err(self.failure("3B001", "no such savepoint"));
                };
                if words[0] == "release" {
                    self.savepoints.truncate(i);
                } else {
                    *rows = self.savepoints[i].1.clone();
                    self.savepoints.truncate(i + 1);
                    self.status = b'T';
                }
                words[0].to_ascii_uppercase()
            }
            [word, ..] if ends => {
                let keep = word != "rollback" && self.status != b'E';
                if !keep && self.status != b'I' {
                    *rows = std::mem::take(&mut self.begun);
                }
                self.status = b'I';
                self.savepoints.clear();
                if keep { "COMMIT" } else { "ROLLBACK" }.into()
            }
            _ if sql.contains("FAIL") => return Err(self.failure("42601", "syntax error")),
            ["insert", ..] => {
                if values.iter().flatten().any(|v| v == "bad") {
                    return Err(self.failure("22P02", "invalid input"));
                }
                let columns = lower[..lower.find(" values").unwrap()].matches(',').count() + 1;
                rows.extend(values.chunks(columns).map(<[_]>::to_vec));
                format!("INSERT 0 {}", values.len() / columns)
            }
            ["delete", "from", ..] => format!("DELETE {}", std::mem::take(&mut *rows).len()),
            ["select", "*", ..] => "SELECT 0".into(),
            ["select", ..] => {
                let row = [&1i16.to_be_bytes()[..], &1i32.to_be_bytes(), b"1"].concat();
                reply = message(b'D', &row);
                "SELECT 1".into()
            }
            _ => "SET".into(),
        };
        reply.extend(message(b'C', format!("{tag}\0").as_bytes()));
        Ok(reply)
    }
}
