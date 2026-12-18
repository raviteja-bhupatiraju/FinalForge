//! The HTTP call itself, with no component or UI in it: a request in, a
//! response out.  `RestClient` runs it on a worker thread.

use std::time::Duration;

/// What to send.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub method: String,
    pub url: String,
    /// `(name, value)` pairs.
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub timeout_ms: u64,
    pub user_agent: String,
    /// Further tries after a transport error or a 5xx answer.
    pub retries: u32,
    pub retry_delay_ms: u64,
    /// Credentials added to every try (an OAuth token is fetched here, on the worker).
    pub auth: Option<crate::auth::AuthResolver>,
}

/// What came back.  An HTTP error status (404, 500...) is still a
/// response; only a failure to get any answer is an `Err`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: String,
    pub headers: Vec<(String, String)>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Splits `Name: Value` lines (blank and malformed lines are dropped).
pub fn parse_headers(lines: &[String]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            let k = k.trim();
            (!k.is_empty()).then(|| (k.to_string(), v.trim().to_string()))
        })
        .collect()
}

/// `base` and `path` joined with exactly one `/` (a `path` that is a full
/// URL is used as it is).
pub fn join_url(base: &str, path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.to_string();
    }
    match (base.trim_end_matches('/'), path.trim_start_matches('/')) {
        (b, "") => b.to_string(),
        ("", p) => p.to_string(),
        (b, p) => format!("{b}/{p}"),
    }
}

/// Performs the request, trying again as `retries` says.
pub fn perform(req: &Request) -> Result<Response, String> {
    let mut last = String::new();
    // EXT-21: only requests that are safe to repeat are tried again.
    let method = req.method.to_ascii_uppercase();
    let idempotent = matches!(
        method.as_str(),
        "" | "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS"
    );
    let retries = if idempotent { req.retries } else { 0 };
    for attempt in 0..=retries {
        if attempt > 0 && req.retry_delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(req.retry_delay_ms));
        }
        match once(req) {
            Ok(r) if r.status >= 500 && attempt < retries => last = format!("HTTP {}", r.status),
            Ok(r) => return Ok(r),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn once(req: &Request) -> Result<Response, String> {
    let mut builder = ureq::AgentBuilder::new();
    if req.timeout_ms > 0 {
        builder = builder.timeout(Duration::from_millis(req.timeout_ms));
    } else {
        // EXT-24: 0 still ends: 30 s to connect, 5 minutes per read.
        builder = builder
            .timeout_connect(Duration::from_secs(30))
            .timeout_read(Duration::from_secs(300));
    }
    if !req.user_agent.is_empty() {
        builder = builder.user_agent(&req.user_agent);
    }
    // EXT-22: https is never downgraded by a redirect, and a key header is not forwarded.
    if req.url.to_ascii_lowercase().starts_with("https://") {
        builder = builder.https_only(true);
    }
    if req.auth.as_ref().is_some_and(|a| a.is_api_key()) {
        builder = builder.redirects(0);
    }
    let agent = builder.build();
    let method = if req.method.is_empty() {
        "GET"
    } else {
        req.method.as_str()
    };
    let mut call = agent.request(method, &req.url);
    for (k, v) in &req.headers {
        call = call.set(k, v);
    }
    if let Some(auth) = &req.auth {
        for (k, v) in auth.headers()? {
            call = call.set(&k, &v);
        }
    }
    let sent = if req.body.is_empty() {
        call.call()
    } else {
        call.send_string(&req.body)
    };
    let resp = match sent {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) => return Err(t.to_string()),
    };
    let status = resp.status();
    let headers = resp
        .headers_names()
        .into_iter()
        .filter_map(|n| resp.header(&n).map(|v| (n.clone(), v.to_string())))
        .collect();
    let body = resp.into_string().map_err(|e| e.to_string())?;
    Ok(Response {
        status,
        body,
        headers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A one-thread HTTP server that answers each connection with the next
    /// canned reply and reports the request text it read.
    fn serve(replies: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in replies {
                let (mut s, _) = listener.accept().unwrap();
                // Headers and then the body `Content-Length` names (they may arrive in two packets).
                let mut got = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = s.read(&mut buf).unwrap();
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let done = match text.find("\r\n\r\n") {
                        Some(end) => {
                            let len = text
                                .lines()
                                .find_map(|l| {
                                    l.to_ascii_lowercase()
                                        .strip_prefix("content-length:")
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                })
                                .unwrap_or(0);
                            got.len() >= end + 4 + len
                        }
                        None => false,
                    };
                    if done || n == 0 {
                        break;
                    }
                }
                seen.push(String::from_utf8_lossy(&got).into_owned());
                s.write_all(reply.as_bytes()).unwrap();
            }
            seen
        });
        (url, h)
    }

    const OK: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi";
    const BUSY: &str = "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    const GONE: &str =
        "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnone";

    #[test]
    fn get_returns_status_and_body() {
        let (url, h) = serve(vec![OK]);
        let r = perform(&Request {
            url: format!("{url}/a"),
            headers: vec![("X-Test".into(), "1".into())],
            ..Request::default()
        })
        .unwrap();
        assert_eq!((r.status, r.body.as_str()), (200, "hi"));
        let seen = h.join().unwrap();
        assert!(seen[0].starts_with("GET /a "));
        assert!(seen[0].to_ascii_lowercase().contains("x-test: 1"));
    }

    #[test]
    fn error_status_is_a_response() {
        let (url, h) = serve(vec![GONE]);
        let r = perform(&Request {
            url,
            ..Request::default()
        })
        .unwrap();
        assert_eq!((r.status, r.ok(), r.body.as_str()), (404, false, "none"));
        h.join().unwrap();
    }

    #[test]
    fn retries_after_5xx() {
        let (url, h) = serve(vec![BUSY, OK]);
        let r = perform(&Request {
            url,
            retries: 1,
            ..Request::default()
        })
        .unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(h.join().unwrap().len(), 2);
    }

    #[test]
    fn a_post_is_not_retried_by_default() {
        let (url, h) = serve(vec![BUSY]);
        let r = perform(&Request {
            method: "POST".into(),
            url,
            retries: 1,
            ..Request::default()
        })
        .unwrap();
        assert_eq!(r.status, 503);
        assert_eq!(h.join().unwrap().len(), 1);
    }

    #[test]
    fn post_sends_the_body() {
        let (url, h) = serve(vec![OK]);
        perform(&Request {
            method: "POST".into(),
            url,
            body: "{\"a\":1}".into(),
            ..Request::default()
        })
        .unwrap();
        let seen = h.join().unwrap();
        assert!(seen[0].starts_with("POST / "));
        assert!(seen[0].ends_with("{\"a\":1}"));
    }

    #[test]
    fn refused_connection_is_an_error() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        drop(l);
        assert!(
            perform(&Request {
                url,
                timeout_ms: 2000,
                ..Request::default()
            })
            .is_err()
        );
    }

    #[test]
    fn url_parts_and_header_lines_are_split_and_validated() {
        assert_eq!(join_url("http://h/api/", "/users"), "http://h/api/users");
        assert_eq!(join_url("http://h", ""), "http://h");
        assert_eq!(join_url("http://h", "https://o/x"), "https://o/x");
        assert_eq!(
            parse_headers(&["A: b".into(), "bad".into(), " : x".into(), "C:d:e".into()]),
            vec![
                ("A".to_string(), "b".to_string()),
                ("C".to_string(), "d:e".to_string())
            ]
        );
    }
}
