//! A small static HTTP server for F9 on a web project: it serves one
//! folder on `127.0.0.1` (a port the system picks) to the browser, so
//! ES modules, `fetch` and the like work as they do on a real server
//! (they do not from `file://`).  GET and HEAD only, a thread per
//! connection, nothing cached (`Cache-Control: no-store`: a reload shows
//! the files as saved); a folder answers with its `index.html`, else a
//! listing.  Paths cannot leave the folder, and only requests addressed
//! to this machine (`Host: localhost`, `127.0.0.1` or `[::1]`) are answered,
//! so a page whose name is rebound to `127.0.0.1` cannot read the folder.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// A folder served over HTTP until dropped.
#[derive(Debug)]
pub struct StaticServer {
    root: PathBuf,
    port: u16,
    stop: Arc<AtomicBool>,
}

impl StaticServer {
    /// Serves `root` on a free port of `127.0.0.1`.
    pub fn start(root: &Path) -> std::io::Result<StaticServer> {
        let root = std::fs::canonicalize(root)?;
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let (r, s) = (root.clone(), stop.clone());
        std::thread::Builder::new()
            .name("web-serve".into())
            .spawn(move || {
                for conn in listener.incoming() {
                    if s.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(conn) = conn else { continue };
                    let r = r.clone();
                    let _ = std::thread::Builder::new()
                        .name("web-serve-conn".into())
                        .spawn(move || {
                            let _ = handle(conn, &r, port);
                        });
                }
            })?;
        Ok(StaticServer { root, port, stop })
    }

    /// The folder served.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Whether it serves `dir`.
    pub fn serves(&self, dir: &Path) -> bool {
        std::fs::canonicalize(dir).is_ok_and(|d| d == self.root)
    }

    /// The address of `file` (in the folder; else the folder's own).
    pub fn url_of(&self, file: &Path) -> String {
        let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        let rel = file
            .strip_prefix(&self.root)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let parts: Vec<String> = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(encode(&s.to_string_lossy())),
                _ => None,
            })
            .collect();
        format!("http://127.0.0.1:{}/{}", self.port, parts.join("/"))
    }
}

impl Drop for StaticServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wakes the accepting thread, which then sees `stop`.
        let _ = TcpStream::connect_timeout(
            &([127, 0, 0, 1], self.port).into(),
            Duration::from_millis(200),
        );
    }
}

/// Percent-encodes a path segment (UTF-8; unreserved characters stay).
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Decodes `%XX` escapes (`None`: not UTF-8 or a bad escape).
fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn is_device_name(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

/// The file under `root` that request target `target` names (`None`:
/// outside it, or malformed).
pub fn resolve(root: &Path, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next()?;
    let path = decode(path)?;
    let mut out = root.to_path_buf();
    for part in path
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
    {
        // No `..`, no drive letters or stream names.
        if part == ".." || part.contains(':') || part.contains('\0') {
            return None;
        }
        // LANG-28: no Windows device names (`NUL`, `com1.txt`), no trailing dot or space.
        if part.ends_with('.') || part.ends_with(' ') || is_device_name(part) {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

/// The `Content-Type` of `path`.
pub fn content_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" | "xhtml" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "json" | "map" | "webmanifest" => "application/json; charset=utf-8",
        "txt" | "md" => "text/plain; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Whether a request's `Host` header names this machine (with no port or the server's `port`).
pub fn host_allowed(host: &str, port: u16) -> bool {
    let host = host.trim().to_ascii_lowercase();
    let (name, port_text) = match host.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((addr, rest)) => (format!("[{addr}]"), rest.to_string()),
            None => return false,
        },
        None => match host.split_once(':') {
            Some((name, p)) => (name.to_string(), format!(":{p}")),
            None => (host.clone(), String::new()),
        },
    };
    let port_ok = port_text.is_empty()
        || port_text
            .strip_prefix(':')
            .is_some_and(|p| p.parse::<u16>() == Ok(port));
    port_ok && matches!(name.as_str(), "localhost" | "127.0.0.1" | "[::1]")
}

fn handle(conn: TcpStream, root: &Path, port: u16) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(conn.try_clone()?);
    let mut line = String::new();
    reader.by_ref().take(8192).read_line(&mut line)?;
    // The headers are read (bounded); only `Host` is kept.
    let mut header = String::new();
    let mut host = None;
    let mut total = 0;
    loop {
        header.clear();
        let n = reader.by_ref().take(8192).read_line(&mut header)?;
        total += n;
        if n == 0 || header == "\r\n" || header == "\n" || total > 65536 {
            break;
        }
        if let Some((k, v)) = header.split_once(':')
            && k.trim().eq_ignore_ascii_case("host")
        {
            host = Some(v.trim().to_string());
        }
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let mut conn = conn;
    let head = method == "HEAD";
    // DNS rebinding: a page of another site whose name now resolves to 127.0.0.1 sends its own name.
    // (No `Host` at all is an HTTP/1.0 client, not a browser.)
    if host.as_deref().is_some_and(|h| !host_allowed(h, port)) {
        return respond(
            &mut conn,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"Forbidden host.\n",
            head,
        );
    }
    if method != "GET" && !head {
        return respond(
            &mut conn,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            b"Only GET and HEAD.\n",
            head,
        );
    }
    let Some(mut path) = resolve(root, target) else {
        return respond(
            &mut conn,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Bad path.\n",
            head,
        );
    };
    if path.is_dir() {
        if !target
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .ends_with('/')
        {
            // `/sub` to `/sub/`, so the page's relative links work.
            let to = format!("{}/", target.split(['?', '#']).next().unwrap_or_default());
            let msg = format!(
                "HTTP/1.1 301 Moved Permanently\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            conn.write_all(msg.as_bytes())?;
            return conn.flush();
        }
        let index = path.join("index.html");
        if index.is_file() {
            path = index;
        } else {
            let body = listing(&path, target);
            return respond(
                &mut conn,
                "200 OK",
                "text/html; charset=utf-8",
                body.as_bytes(),
                head,
            );
        }
    }
    match std::fs::read(&path) {
        Ok(body) => respond(&mut conn, "200 OK", content_type(&path), &body, head),
        Err(_) => respond(
            &mut conn,
            "404 Not Found",
            "text/plain; charset=utf-8",
            format!("Not found: {target}\n").as_bytes(),
            head,
        ),
    }
}

fn respond(
    conn: &mut TcpStream,
    status: &str,
    ty: &str,
    body: &[u8],
    head: bool,
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    conn.write_all(header.as_bytes())?;
    if !head {
        conn.write_all(body)?;
    }
    conn.flush()?;
    let _ = conn.shutdown(Shutdown::Write);
    Ok(())
}

/// A folder's listing page.
fn listing(dir: &Path, target: &str) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut names: Vec<(bool, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            (
                e.path().is_dir(),
                e.file_name().to_string_lossy().into_owned(),
            )
        })
        .collect();
    names.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    let mut html = format!(
        "<!DOCTYPE html><meta charset=\"utf-8\"><title>{0}</title><h1>{0}</h1><ul>",
        esc(target)
    );
    for (is_dir, n) in names {
        let slash = if is_dir { "/" } else { "" };
        html.push_str(&format!(
            "<li><a href=\"{}{slash}\">{}{slash}</a></li>",
            encode(&n),
            esc(&n)
        ));
    }
    html.push_str("</ul>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(port: u16, target: &str) -> (String, String) {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(c, "GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut s = String::new();
        c.read_to_string(&mut s).unwrap();
        let (head, body) = s.split_once("\r\n\r\n").unwrap();
        (head.to_string(), body.to_string())
    }

    #[test]
    fn targets_stay_in_the_folder() {
        crate::register();
        let root = Path::new("/srv/site");
        assert_eq!(
            resolve(root, "/a/b.js?x=1#y"),
            Some(root.join("a").join("b.js"))
        );
        assert_eq!(
            resolve(root, "/my%20page.html"),
            Some(root.join("my page.html"))
        );
        assert_eq!(resolve(root, "/"), Some(root.to_path_buf()));
        assert!(resolve(root, "/../secret").is_none());
        assert!(resolve(root, "/a/%2e%2e/%2e%2e/x").is_none());
        assert!(resolve(root, "/C:/Windows").is_none());
        assert!(resolve(root, "/%zz").is_none());
        for bad in ["/NUL", "/com1.txt", "/a/aux", "/x."] {
            assert!(resolve(root, bad).is_none(), "{bad}");
        }
        assert_eq!(
            content_type(Path::new("app.MJS")),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(encode("my page é.html"), "my%20page%20%C3%A9.html");
    }

    #[test]
    fn only_this_machine_is_a_host() {
        for ok in [
            "localhost",
            "localhost:8080",
            "127.0.0.1:8080",
            "[::1]:8080",
            "[::1]",
            "LocalHost:8080",
        ] {
            assert!(host_allowed(ok, 8080), "{ok}");
        }
        for bad in [
            "evil.example",
            "evil.example:8080",
            "localhost:8081",
            "127.0.0.1:x",
            "localhost.evil.example:8080",
            "[::1",
            "127.0.0.2:8080",
            "",
        ] {
            assert!(!host_allowed(bad, 8080), "{bad}");
        }
    }

    #[test]
    fn a_folder_is_served() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-web-serve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("index.html"), "<h1>hi</h1>").unwrap();
        std::fs::write(dir.join("app.js"), "export {}").unwrap();
        std::fs::write(dir.join("sub").join("a b.txt"), "x").unwrap();
        let server = StaticServer::start(&dir).unwrap();
        assert!(server.serves(&dir));
        let port = server.port();
        let (head, body) = get(port, "/");
        assert!(
            head.starts_with("HTTP/1.1 200") && head.contains("text/html"),
            "{head}"
        );
        assert_eq!(body, "<h1>hi</h1>");
        let (head, _) = get(port, "/app.js");
        assert!(head.contains("text/javascript"), "{head}");
        let (head, _) = get(port, "/sub");
        assert!(
            head.starts_with("HTTP/1.1 301") && head.contains("Location: /sub/"),
            "{head}"
        );
        let (_, body) = get(port, "/sub/");
        assert!(body.contains("a%20b.txt"), "{body}");
        assert!(get(port, "/nope.css").0.starts_with("HTTP/1.1 404"));
        assert!(get(port, "/../x").0.starts_with("HTTP/1.1 400"));
        // Another site's name rebound to 127.0.0.1 is refused.
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(c, "GET / HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n").unwrap();
        let mut s = String::new();
        c.read_to_string(&mut s).unwrap();
        assert!(s.starts_with("HTTP/1.1 403"), "{s}");
        assert_eq!(
            server.url_of(&dir.join("sub").join("a b.txt")),
            format!("http://127.0.0.1:{port}/sub/a%20b.txt")
        );
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
