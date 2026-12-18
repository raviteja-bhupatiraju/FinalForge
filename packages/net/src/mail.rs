//! Building and sending one mail over SMTP, with no component or UI in it.

use std::time::Duration;

use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};

/// How the connection is secured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Security {
    /// Plain text (port 25; only for a server on your own network).
    None,
    /// STARTTLS (port 587): upgraded before the credentials are sent.
    #[default]
    StartTls,
    /// TLS from the first byte (port 465).
    Tls,
}

#[derive(Clone, Default)]
pub struct Server {
    pub host: String,
    /// 0: the usual port of `security`.
    pub port: u16,
    pub security: Security,
    pub user: String,
    pub password: String,
    pub timeout_ms: u64,
    /// Send `user`/`password` over a connection without TLS to a host that
    /// is not this computer (EXT-18).
    pub allow_insecure_auth: bool,
}

/// Everything but the password.
impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("security", &self.security)
            .field("user", &self.user)
            .field("timeout_ms", &self.timeout_ms)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mail {
    pub from: String,
    /// Addresses separated by `,` or `;`; `Name <a@b.c>` is fine.
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub html: bool,
    /// Files to attach.
    pub attachments: Vec<String>,
}

fn addresses(list: &str) -> Result<Vec<Mailbox>, String> {
    list.split([',', ';'])
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|a| a.parse::<Mailbox>().map_err(|e| format!("'{a}': {e}")))
        .collect()
}

/// The message as it will be sent.
pub fn build(mail: &Mail) -> Result<Message, String> {
    let mut b = Message::builder()
        .from(
            mail.from
                .trim()
                .parse::<Mailbox>()
                .map_err(|e| format!("From '{}': {e}", mail.from))?,
        )
        .subject(mail.subject.as_str());
    let to = addresses(&mail.to)?;
    if to.is_empty() {
        return Err("To is empty".into());
    }
    for a in to {
        b = b.to(a);
    }
    for a in addresses(&mail.cc)? {
        b = b.cc(a);
    }
    for a in addresses(&mail.bcc)? {
        b = b.bcc(a);
    }
    let kind = if mail.html {
        ContentType::TEXT_HTML
    } else {
        ContentType::TEXT_PLAIN
    };
    if mail.attachments.is_empty() {
        return b
            .header(kind)
            .body(mail.body.clone())
            .map_err(|e| e.to_string());
    }
    let mut parts =
        MultiPart::mixed().singlepart(SinglePart::builder().header(kind).body(mail.body.clone()));
    for path in &mail.attachments {
        let data = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
        let octets = ContentType::parse("application/octet-stream").map_err(|e| e.to_string())?;
        parts = parts.singlepart(Attachment::new(name).body(data, octets));
    }
    b.multipart(parts).map_err(|e| e.to_string())
}

/// Builds and sends `mail` through `server`.
pub fn send(server: &Server, mail: &Mail) -> Result<(), String> {
    if server.host.trim().is_empty() {
        return Err("Host is empty".into());
    }
    let message = build(mail)?;
    let host = server.host.trim();
    if server.security == Security::None && !server.user.is_empty() && !server.allow_insecure_auth {
        let h = host.to_ascii_lowercase();
        if !(h == "localhost" || h == "127.0.0.1" || h == "::1" || h == "[::1]") {
            return Err("refusing to send UserName/Password without TLS (Security = msNone); use msStartTls or msTls, clear UserName for an open relay, or set AllowInsecureAuth".into());
        }
    }
    let mut t = match server.security {
        Security::None => SmtpTransport::builder_dangerous(host),
        Security::StartTls => SmtpTransport::starttls_relay(host).map_err(|e| e.to_string())?,
        Security::Tls => SmtpTransport::relay(host).map_err(|e| e.to_string())?,
    };
    if server.port != 0 {
        t = t.port(server.port);
    }
    if !server.user.is_empty() {
        t = t.credentials(Credentials::new(
            server.user.clone(),
            server.password.clone(),
        ));
    }
    if server.timeout_ms > 0 {
        t = t.timeout(Some(Duration::from_millis(server.timeout_ms)));
    }
    t.build()
        .send(&message)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn mail() -> Mail {
        Mail {
            from: "Ada <ada@example.org>".into(),
            to: "bo@example.org; Cy <cy@example.org>".into(),
            subject: "Hi".into(),
            body: "Hello".into(),
            ..Mail::default()
        }
    }

    #[test]
    fn message_has_its_headers() {
        let text = String::from_utf8(
            build(&Mail {
                cc: "di@example.org".into(),
                bcc: "ed@example.org".into(),
                ..mail()
            })
            .unwrap()
            .formatted(),
        )
        .unwrap();
        for want in [
            "From: Ada <ada@example.org>",
            "Subject: Hi",
            "bo@example.org",
            "Cy <cy@example.org>",
            "Cc: di@example.org",
            "Hello",
        ] {
            assert!(text.contains(want), "{want} in {text}");
        }
        assert!(
            !text.contains("ed@example.org"),
            "Bcc is not in the headers"
        );
    }

    #[test]
    fn credentials_are_not_sent_without_tls() {
        // EXT-18
        let e = send(
            &Server {
                host: "mail.example.org".into(),
                security: Security::None,
                user: "u".into(),
                password: "p".into(),
                ..Server::default()
            },
            &mail(),
        )
        .unwrap_err();
        assert!(e.contains("refusing to send"), "{e}");
    }

    #[test]
    fn bad_addresses_and_missing_parts_are_errors() {
        assert!(
            build(&Mail {
                to: String::new(),
                ..mail()
            })
            .is_err()
        );
        assert!(
            build(&Mail {
                from: "nope".into(),
                ..mail()
            })
            .is_err()
        );
        assert!(
            build(&Mail {
                to: "a@b.c, not an address".into(),
                ..mail()
            })
            .is_err()
        );
        assert!(
            build(&Mail {
                attachments: vec!["/no/such/file".into()],
                ..mail()
            })
            .is_err()
        );
        assert!(send(&Server::default(), &mail()).is_err());
    }

    #[test]
    fn html_and_attachment() {
        let dir = std::env::temp_dir().join(format!("ccl-net-mail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("note.txt");
        std::fs::write(&file, "attached").unwrap();
        let m = build(&Mail {
            html: true,
            body: "<b>x</b>".into(),
            attachments: vec![file.to_string_lossy().into_owned()],
            ..mail()
        })
        .unwrap();
        let text = String::from_utf8_lossy(&m.formatted()).into_owned();
        assert!(
            text.contains("multipart/mixed")
                && text.contains("text/html")
                && text.contains("note.txt"),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A one-mail SMTP server (no TLS, no auth) that returns the DATA it got.
    fn smtp_server() -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut out = s.try_clone().unwrap();
            let mut input = BufReader::new(s);
            out.write_all(b"220 test ESMTP\r\n").unwrap();
            let (mut data, mut in_data) = (String::new(), false);
            let mut line = String::new();
            loop {
                line.clear();
                if input.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                if in_data {
                    if line == ".\r\n" {
                        in_data = false;
                        out.write_all(b"250 queued\r\n").unwrap();
                    } else {
                        data.push_str(&line);
                    }
                    continue;
                }
                let cmd = line.trim_end().to_ascii_uppercase();
                let reply: &[u8] = if cmd.starts_with("EHLO") {
                    b"250 test\r\n"
                } else if cmd == "DATA" {
                    in_data = true;
                    b"354 go\r\n"
                } else if cmd == "QUIT" {
                    out.write_all(b"221 bye\r\n").unwrap();
                    break;
                } else {
                    b"250 ok\r\n"
                };
                out.write_all(reply).unwrap();
            }
            data
        });
        (port, h)
    }

    #[test]
    fn a_mail_reaches_an_smtp_server() {
        let (port, h) = smtp_server();
        send(
            &Server {
                host: "127.0.0.1".into(),
                port,
                security: Security::None,
                timeout_ms: 5000,
                ..Server::default()
            },
            &mail(),
        )
        .unwrap();
        let data = h.join().unwrap();
        assert!(
            data.contains("Subject: Hi") && data.contains("Hello"),
            "{data}"
        );
    }
}
