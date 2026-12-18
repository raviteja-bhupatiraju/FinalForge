//! Path and URI translation for a language server (or debug adapter) that
//! runs somewhere else.  The IDE keeps its files at a local path (a mirror
//! of the remote folder, a `\\wsl.localhost\...` share, a bind-mounted
//! folder); the server sees the same files at another path.  [`Mapper`]
//! rewrites every `file:` URI and every path under the root in a JSON
//! message, in both directions, and [`RewriteReader`] / [`RewriteWriter`]
//! apply it to a stream of `Content-Length` framed messages, so the LSP
//! client needs no idea that its server is remote.
//!
//! Paths outside the root (the standard library's sources, the crates in
//! the registry) exist only on the remote side.  When the mapper has an
//! [`External`] folder, such a file is fetched into it the first time a
//! message mentions it, and mapped there, so go-to-definition works.

use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value};

/// Which way a message travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// From the IDE to the server: local paths become remote ones.
    ToRemote,
    /// From the server to the IDE.
    ToLocal,
}

/// Gets a remote file into the local external folder: `(remote path, local path)`;
/// whether the file is there afterwards.
pub type Fetch = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// Where files outside the remote root are kept locally.
#[derive(Clone)]
pub struct External {
    /// A local folder (native spelling).
    pub dir: String,
    pub fetch: Fetch,
}

/// Translates between a local root and a remote root.
#[derive(Clone)]
pub struct Mapper {
    /// The local root, `/`-separated, no trailing slash.
    local: String,
    /// The remote root (POSIX), no trailing slash.
    remote: String,
    /// Windows spelling: case-insensitive compares, `\` in plain paths.
    windows: bool,
    external: Option<External>,
}

impl std::fmt::Debug for Mapper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mapper")
            .field("local", &self.local)
            .field("remote", &self.remote)
            .finish()
    }
}

/// A path with `/` separators and no trailing slash (a `\\?\` prefix dropped).
pub fn norm(p: &str) -> String {
    let mut s = p.replace('\\', "/");
    if let Some(r) = s.strip_prefix("//?/UNC/") {
        s = format!("//{r}");
    } else if let Some(r) = s.strip_prefix("//?/") {
        s = r.to_string();
    }
    while s.len() > 1 && s.ends_with('/') && !s.ends_with(":/") {
        s.pop();
    }
    s
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (
                (b[i + 1] as char).to_digit(16),
                (b[i + 2] as char).to_digit(16),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The path a `file:` URI names, `/`-separated: `file:///c%3A/x` is
/// `c:/x`, `file://host/share/x` is `//host/share/x`, `file:///home/x` is
/// `/home/x`.
pub fn uri_to_norm(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let (auth, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let path = percent_decode(path);
    if auth.is_empty() || auth.eq_ignore_ascii_case("localhost") {
        let b = path.as_bytes();
        if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
            return Some(path[1..].to_string());
        }
        Some(path)
    } else {
        Some(format!("//{auth}{path}"))
    }
}

/// The `file:` URI of a `/`-separated path (see [`uri_to_norm`]).
pub fn norm_to_uri(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("//") {
        let (auth, path) = rest.split_once('/').unwrap_or((rest, ""));
        return format!("file://{auth}/{}", percent_encode(path));
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return format!("file:///{}", percent_encode(p));
    }
    format!("file://{}", percent_encode(p))
}

/// Whether a remote path outside the project may be mapped into (and
/// fetched to) the local external folder: absolute, no NUL, and no segment
/// that is empty, `.` or `..` (the path is joined to a local folder by text,
/// so `..` would leave it).  For a Windows mirror also nothing a Windows
/// file system treats specially (`:` addresses a stream).
fn safe_external(remote_path: &str, windows: bool) -> bool {
    let p = norm(remote_path);
    let Some(rest) = p.strip_prefix('/') else {
        return false;
    };
    !p.contains('\0')
        && !rest.is_empty()
        && rest
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
        && !(windows && (rest.contains(':') || super::windows_unsafe(rest)))
}

/// `path` re-rooted from `from` to `to` (`None`: it is not under `from`).
fn reroot(path: &str, from: &str, to: &str, ci: bool) -> Option<String> {
    if path.len() < from.len() || !path.is_char_boundary(from.len()) {
        return None;
    }
    let head = &path[..from.len()];
    let same = if ci {
        head.eq_ignore_ascii_case(from)
    } else {
        head == from
    };
    if !same {
        return None;
    }
    let tail = &path[from.len()..];
    if tail.is_empty() || tail.starts_with('/') || from.ends_with('/') {
        Some(format!("{to}{tail}"))
    } else {
        None
    }
}

impl Mapper {
    /// `local` and `remote` are the two spellings of the same folder.
    pub fn new(local: &Path, remote: &str) -> Mapper {
        let l = local.to_string_lossy();
        let windows = l.contains('\\') || l.as_bytes().get(1) == Some(&b':') || l.starts_with("//");
        Mapper {
            local: norm(&l),
            remote: norm(remote),
            windows,
            external: None,
        }
    }

    pub fn with_external(mut self, e: External) -> Mapper {
        self.external = Some(e);
        self
    }

    pub fn local_root(&self) -> &str {
        &self.local
    }

    pub fn remote_root(&self) -> &str {
        &self.remote
    }

    /// A local path in the spelling the IDE uses.
    fn native(&self, p: String) -> String {
        if self.windows {
            p.replace('/', "\\")
        } else {
            p
        }
    }

    /// The remote path of a local one (`None`: outside the root).
    pub fn to_remote(&self, local_path: &str) -> Option<String> {
        let n = norm(local_path);
        if let Some(r) = reroot(&n, &self.local, &self.remote, self.windows) {
            return Some(r);
        }
        let e = self.external.as_ref()?;
        reroot(&n, &norm(&e.dir), "", self.windows)
            .filter(|p| p.starts_with('/') && safe_external(p, self.windows))
    }

    /// The local path of a remote one, in the IDE's spelling (`None`:
    /// outside the root, and no external folder).
    pub fn to_local(&self, remote_path: &str) -> Option<String> {
        if let Some(r) = reroot(&norm(remote_path), &self.remote, &self.local, false) {
            return Some(self.native(r));
        }
        let e = self.external.as_ref()?;
        let rp = norm(remote_path);
        safe_external(&rp, self.windows).then(|| self.native(format!("{}{rp}", norm(&e.dir))))
    }

    /// Whether `remote_path` is outside the root (so it is an external file).
    fn is_external(&self, remote_path: &str) -> bool {
        reroot(&norm(remote_path), &self.remote, &self.local, false).is_none()
    }

    fn map_string(&self, s: &str, dir: Dir, budget: &mut usize) -> Option<String> {
        if s.starts_with("file://") {
            let n = uri_to_norm(s)?;
            return match dir {
                Dir::ToRemote => self.to_remote(&n).map(|r| norm_to_uri(&r)),
                Dir::ToLocal => {
                    let local = self.to_local(&n)?;
                    if self.external.is_some() && self.is_external(&n) {
                        self.fetch_external(&n, &local, budget);
                    }
                    Some(norm_to_uri(&norm(&local)))
                }
            };
        }
        // A plain path (rootPath, a cwd): only whole paths under the root.
        match dir {
            Dir::ToRemote if s.len() >= self.local.len() => self
                .to_remote(s)
                .filter(|_| reroot(&norm(s), &self.local, "", self.windows).is_some()),
            Dir::ToLocal if s.starts_with('/') && s.len() >= self.remote.len() => {
                reroot(&norm(s), &self.remote, &self.local, false).map(|r| self.native(r))
            }
            _ => None,
        }
    }

    fn fetch_external(&self, remote: &str, local: &str, budget: &mut usize) {
        let Some(e) = &self.external else { return };
        if *budget == 0 || remote.ends_with('/') || Path::new(local).exists() {
            return;
        }
        *budget -= 1;
        (e.fetch)(remote, local);
    }

    /// Rewrites the paths in `v` (and nulls the client's process id on the
    /// way out: it names a process on this machine).
    pub fn rewrite_value(&self, v: &mut Value, dir: Dir, budget: &mut usize) {
        match v {
            Value::String(s) => {
                if let Some(m) = self.map_string(s, dir, budget) {
                    *s = m;
                }
            }
            Value::Array(a) => a
                .iter_mut()
                .for_each(|x| self.rewrite_value(x, dir, budget)),
            Value::Object(o) => {
                let mut out = Map::with_capacity(o.len());
                for (k, mut val) in std::mem::take(o) {
                    if dir == Dir::ToRemote && k == "processId" && val.is_number() {
                        val = Value::Null;
                    } else {
                        self.rewrite_value(&mut val, dir, budget);
                    }
                    // `WorkspaceEdit.changes` is keyed by URI.
                    let key = if k.starts_with("file://") {
                        self.map_string(&k, dir, budget).unwrap_or(k)
                    } else {
                        k
                    };
                    out.insert(key, val);
                }
                *o = out;
            }
            _ => {}
        }
    }

    /// The body of a message with its paths translated (unchanged when it
    /// holds none or is not JSON).
    pub fn rewrite_body(&self, body: &[u8], dir: Dir) -> Vec<u8> {
        let from = match dir {
            Dir::ToRemote => &self.local,
            Dir::ToLocal => &self.remote,
        };
        let text = String::from_utf8_lossy(body);
        let json_from = from.replace('\\', "\\\\");
        if !(text.contains("file:")
            || text.contains("processId")
            || text.contains(from.as_str())
            || text.contains(json_from.as_str()))
        {
            return body.to_vec();
        }
        let Ok(mut v) = serde_json::from_slice::<Value>(body) else {
            return body.to_vec();
        };
        let mut budget = 6;
        self.rewrite_value(&mut v, dir, &mut budget);
        serde_json::to_vec(&v).unwrap_or_else(|_| body.to_vec())
    }
}

// ---- framed streams -----------------------------------------------------------------------

/// The largest message body accepted: a corrupt or hostile length must not
/// make the IDE allocate gigabytes (or overflow) before reading it.
pub(crate) const MAX_BODY: usize = 256 << 20;

/// The `Content-Length` in a header block.
pub(crate) fn content_length(headers: &str) -> Option<usize> {
    headers.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| v.trim().parse().ok())
            .flatten()
    })
}

/// Reads the messages of a server's output and yields them with the paths
/// translated; a line before a header that is not a header (a login banner
/// the remote shell printed) is skipped.
pub struct RewriteReader<R: BufRead> {
    inner: R,
    mapper: Arc<Mapper>,
    dir: Dir,
    buf: Vec<u8>,
    pos: usize,
}

impl<R: BufRead> RewriteReader<R> {
    pub fn new(inner: R, mapper: Arc<Mapper>, dir: Dir) -> Self {
        RewriteReader {
            inner,
            mapper,
            dir,
            buf: Vec::new(),
            pos: 0,
        }
    }

    /// The next message into `buf`; false at the end of the stream.
    fn next_frame(&mut self) -> std::io::Result<bool> {
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            if self.inner.read_line(&mut line)? == 0 {
                return Ok(false);
            }
            let t = line.trim_end_matches(['\r', '\n']);
            if t.is_empty() {
                if headers.is_empty() {
                    continue;
                }
                break;
            }
            if t.contains(':') {
                headers.push_str(t);
                headers.push('\n');
            }
            // else: noise before the first header
        }
        let Some(len) = content_length(&headers) else {
            // Headers without a length: nothing to pass on; read the next message.
            self.buf.clear();
            self.pos = 0;
            return Ok(true);
        };
        if len > MAX_BODY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("message of {len} bytes is too large"),
            ));
        }
        let mut body = vec![0u8; len];
        self.inner.read_exact(&mut body)?;
        let body = self.mapper.rewrite_body(&body, self.dir);
        self.buf = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
        self.buf.extend_from_slice(&body);
        self.pos = 0;
        Ok(true)
    }
}

impl<R: BufRead> Read for RewriteReader<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = {
            let avail = self.fill_buf()?;
            let n = avail.len().min(out.len());
            out[..n].copy_from_slice(&avail[..n]);
            n
        };
        self.consume(n);
        Ok(n)
    }
}

impl<R: BufRead> BufRead for RewriteReader<R> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        while self.pos >= self.buf.len() {
            self.buf.clear();
            self.pos = 0;
            if !self.next_frame()? {
                return Ok(&[]);
            }
        }
        Ok(&self.buf[self.pos..])
    }

    fn consume(&mut self, amt: usize) {
        self.pos = (self.pos + amt).min(self.buf.len());
    }
}

/// Collects what the client writes, and passes each whole message on with
/// its paths translated.
pub struct RewriteWriter<W: Write> {
    inner: W,
    mapper: Arc<Mapper>,
    dir: Dir,
    pending: Vec<u8>,
}

impl<W: Write> RewriteWriter<W> {
    pub fn new(inner: W, mapper: Arc<Mapper>, dir: Dir) -> Self {
        RewriteWriter {
            inner,
            mapper,
            dir,
            pending: Vec::new(),
        }
    }
}

impl<W: Write> Write for RewriteWriter<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.pending.extend_from_slice(data);
        while let Some(end) = self.pending.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&self.pending[..end]).into_owned();
            let Some(len) = content_length(&head).filter(|&l| l <= MAX_BODY) else {
                // Not a framed message: pass it through untouched.
                self.inner.write_all(&self.pending)?;
                self.pending.clear();
                break;
            };
            let total = end + 4 + len;
            if self.pending.len() < total {
                break;
            }
            let body = self
                .mapper
                .rewrite_body(&self.pending[end + 4..total], self.dir);
            self.inner
                .write_all(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes())?;
            self.inner.write_all(&body)?;
            self.pending.drain(..total);
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::Mutex;
    #[cfg(unix)]
    use std::time::Duration;

    fn posix() -> Mapper {
        Mapper::new(Path::new("/home/me/.cache/rs/mirror/dev/proj"), "/srv/proj")
    }

    fn windows() -> Mapper {
        Mapper::new(Path::new(r"C:\Users\Me\mirror"), "/home/me/proj")
    }

    #[test]
    fn uris_and_paths_convert_both_ways() {
        assert_eq!(
            uri_to_norm("file:///c%3A/Users/x/a%20b.rs").as_deref(),
            Some("c:/Users/x/a b.rs")
        );
        assert_eq!(uri_to_norm("file:///C:/x").as_deref(), Some("C:/x"));
        assert_eq!(
            uri_to_norm("file://wsl.localhost/Arch/home/me").as_deref(),
            Some("//wsl.localhost/Arch/home/me")
        );
        assert_eq!(
            uri_to_norm("file:///home/me/x").as_deref(),
            Some("/home/me/x")
        );
        assert_eq!(uri_to_norm("http://x"), None);
        assert_eq!(
            norm_to_uri("C:/Users/x/a b.rs"),
            "file:///C:/Users/x/a%20b.rs"
        );
        assert_eq!(
            norm_to_uri("//wsl.localhost/Arch/home/me"),
            "file://wsl.localhost/Arch/home/me"
        );
        assert_eq!(norm_to_uri("/home/me/ü.rs"), "file:///home/me/%C3%BC.rs");
        assert_eq!(
            uri_to_norm(&norm_to_uri("/home/me/ü x.rs")).as_deref(),
            Some("/home/me/ü x.rs")
        );
    }

    #[test]
    fn paths_map_under_the_root_only() {
        let m = posix();
        assert_eq!(
            m.to_remote("/home/me/.cache/rs/mirror/dev/proj/src/lib.rs")
                .as_deref(),
            Some("/srv/proj/src/lib.rs")
        );
        assert_eq!(
            m.to_remote("/home/me/.cache/rs/mirror/dev/proj").as_deref(),
            Some("/srv/proj")
        );
        assert_eq!(
            m.to_remote("/home/me/.cache/rs/mirror/dev/project2/x"),
            None
        );
        assert_eq!(
            m.to_local("/srv/proj/Cargo.toml").as_deref(),
            Some("/home/me/.cache/rs/mirror/dev/proj/Cargo.toml")
        );
        assert_eq!(m.to_local("/srv/other/x"), None);
    }

    #[test]
    fn windows_paths_compare_without_case_and_come_back_with_backslashes() {
        let m = windows();
        assert_eq!(
            m.to_remote(r"c:\users\me\mirror\src\a.rs").as_deref(),
            Some("/home/me/proj/src/a.rs")
        );
        assert_eq!(
            m.to_local("/home/me/proj/src/a.rs").as_deref(),
            Some(r"C:\Users\Me\mirror\src\a.rs")
        );
        let mut v = serde_json::json!({"uri": "file:///c%3A/users/me/mirror/src/a.rs", "other": "file:///c%3A/elsewhere/x.rs"});
        let mut budget = 0;
        m.rewrite_value(&mut v, Dir::ToRemote, &mut budget);
        assert_eq!(v["uri"], "file:///home/me/proj/src/a.rs");
        assert_eq!(v["other"], "file:///c%3A/elsewhere/x.rs");
        m.rewrite_value(&mut v, Dir::ToLocal, &mut budget);
        assert_eq!(v["uri"], "file:///C:/Users/Me/mirror/src/a.rs");
    }

    #[test]
    fn a_wsl_share_maps_to_the_linux_path() {
        let m = Mapper::new(
            Path::new(r"\\wsl.localhost\Arch\home\me\proj"),
            "/home/me/proj",
        );
        let mut v = serde_json::json!({"rootUri": "file://wsl.localhost/Arch/home/me/proj", "rootPath": r"\\wsl.localhost\Arch\home\me\proj"});
        let mut b = 0;
        m.rewrite_value(&mut v, Dir::ToRemote, &mut b);
        assert_eq!(v["rootUri"], "file:///home/me/proj");
        assert_eq!(v["rootPath"], "/home/me/proj");
        m.rewrite_value(&mut v, Dir::ToLocal, &mut b);
        assert_eq!(v["rootUri"], "file://wsl.localhost/Arch/home/me/proj");
    }

    #[test]
    fn initialize_and_workspace_edits_are_translated() {
        let m = posix();
        let mut v = serde_json::json!({
            "method": "initialize",
            "params": {
                "processId": 4242,
                "rootPath": "/home/me/.cache/rs/mirror/dev/proj",
                "rootUri": "file:///home/me/.cache/rs/mirror/dev/proj",
                "workspaceFolders": [{"uri": "file:///home/me/.cache/rs/mirror/dev/proj", "name": "proj"}],
                "text": "mentions /home/me/.cache/rs/mirror/dev/proj/x in prose",
            }
        });
        let mut b = 0;
        m.rewrite_value(&mut v, Dir::ToRemote, &mut b);
        assert!(v["params"]["processId"].is_null());
        assert_eq!(v["params"]["rootPath"], "/srv/proj");
        assert_eq!(
            v["params"]["workspaceFolders"][0]["uri"],
            "file:///srv/proj"
        );
        // Only whole path values change; prose stays.
        assert_eq!(
            v["params"]["text"],
            "mentions /home/me/.cache/rs/mirror/dev/proj/x in prose"
        );

        let mut edit =
            serde_json::json!({"changes": {"file:///srv/proj/src/a.rs": [{"newText": "x"}]}});
        m.rewrite_value(&mut edit, Dir::ToLocal, &mut b);
        assert!(
            edit["changes"]
                .get("file:///home/me/.cache/rs/mirror/dev/proj/src/a.rs")
                .is_some()
        );
    }

    #[test]
    fn bodies_without_paths_are_passed_byte_for_byte() {
        let m = posix();
        let body = br#"{"jsonrpc":"2.0","id":1,"result":null}"#;
        assert_eq!(m.rewrite_body(body, Dir::ToRemote), body.to_vec());
        assert_eq!(
            m.rewrite_body(b"not json file:", Dir::ToLocal),
            b"not json file:".to_vec()
        );
    }

    #[test]
    fn external_paths_cannot_leave_the_cache_folder() {
        // REMOTE-10
        let calls: Arc<Mutex<Vec<String>>> = Arc::default();
        let c = calls.clone();
        let fetch: Fetch = Arc::new(move |remote, _| {
            c.lock().unwrap().push(remote.to_string());
            true
        });
        let m = Mapper::new(Path::new("/l/proj"), "/srv/proj").with_external(External {
            dir: "/cache/ext".into(),
            fetch,
        });
        let mut v = serde_json::json!({"uri": "file:///a/../../etc/x"});
        let mut b = 6;
        m.rewrite_value(&mut v, Dir::ToLocal, &mut b);
        assert_eq!(v["uri"], "file:///a/../../etc/x", "left unmapped");
        assert!(calls.lock().unwrap().is_empty());
        assert!(m.to_local("/a/./b").is_none() && m.to_local("/a//b").is_none());
        assert!(m.to_remote("/cache/ext/a/../../x").is_none());
        let win = Mapper::new(Path::new("C:/l/proj"), "/srv/proj").with_external(External {
            dir: "C:/cache/ext".into(),
            fetch: Arc::new(|_, _| true),
        });
        assert!(win.to_local("/x/a:stream").is_none());
        assert!(win.to_local("/x/aux.c").is_none());
        assert!(win.to_local("/x/ok.rs").is_some());
    }

    #[test]
    fn an_ordinary_external_path_is_still_fetched() {
        // REMOTE-10
        let m = Mapper::new(Path::new("/l/proj"), "/srv/proj").with_external(External {
            dir: "/cache/ext".into(),
            fetch: Arc::new(|_, _| true),
        });
        assert_eq!(
            m.to_local("/usr/lib/rustlib/src/lib.rs").as_deref(),
            Some("/cache/ext/usr/lib/rustlib/src/lib.rs")
        );
    }

    #[test]
    fn files_outside_the_root_are_fetched_once_into_the_external_folder() {
        let dir = std::env::temp_dir().join(format!("rs-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let calls: Arc<Mutex<Vec<String>>> = Arc::default();
        let c = calls.clone();
        let fetch: Fetch = Arc::new(move |remote, local| {
            c.lock().unwrap().push(remote.to_string());
            let _ = std::fs::create_dir_all(Path::new(local).parent().unwrap());
            std::fs::write(local, "fn main() {}").is_ok()
        });
        let m = Mapper::new(Path::new("/l/proj"), "/srv/proj").with_external(External {
            dir: dir.to_string_lossy().into_owned(),
            fetch,
        });
        let mut v = serde_json::json!({"uri": "file:///usr/lib/rustlib/src/lib.rs"});
        let mut b = 6;
        m.rewrite_value(&mut v, Dir::ToLocal, &mut b);
        let local = uri_to_norm(v["uri"].as_str().unwrap()).unwrap();
        assert!(local.ends_with("/usr/lib/rustlib/src/lib.rs"), "{local}");
        assert!(Path::new(&local).is_file());
        // Again: the file is there, no second fetch.
        let mut again = serde_json::json!({"uri": "file:///usr/lib/rustlib/src/lib.rs"});
        m.rewrite_value(&mut again, Dir::ToLocal, &mut b);
        assert_eq!(calls.lock().unwrap().len(), 1);
        // Back to the server: the external file is its own path again.
        m.rewrite_value(&mut v, Dir::ToRemote, &mut b);
        assert_eq!(v["uri"], "file:///usr/lib/rustlib/src/lib.rs");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn frame(body: &str) -> Vec<u8> {
        format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    }

    #[test]
    fn the_reader_translates_each_message_and_fixes_the_length() {
        let a = r#"{"uri":"file:///srv/proj/src/a.rs"}"#;
        let b = r#"{"id":2}"#;
        let mut stream = b"Welcome to the server\n".to_vec();
        stream.extend(frame(a));
        stream.extend(frame(b));
        let mut r = RewriteReader::new(Cursor::new(stream), Arc::new(posix()), Dir::ToLocal);
        let mut out = String::new();
        r.read_to_string(&mut out).unwrap();
        let want_a = r#"{"uri":"file:///home/me/.cache/rs/mirror/dev/proj/src/a.rs"}"#;
        let expected = format!(
            "Content-Length: {}\r\n\r\n{want_a}Content-Length: {}\r\n\r\n{b}",
            want_a.len(),
            b.len()
        );
        assert_eq!(out, expected);
    }

    #[test]
    fn a_huge_length_is_an_error_not_an_allocation() {
        let stream = format!("Content-Length: {}\r\n\r\n{{}}", usize::MAX).into_bytes();
        let mut r = RewriteReader::new(Cursor::new(stream), Arc::new(posix()), Dir::ToLocal);
        let mut out = String::new();
        assert!(r.read_to_string(&mut out).is_err());
    }

    #[test]
    fn the_writer_handles_split_writes_and_several_messages() {
        let m = Arc::new(posix());
        let mut sink: Vec<u8> = Vec::new();
        {
            let mut w = RewriteWriter::new(&mut sink, m, Dir::ToRemote);
            let one = frame(r#"{"uri":"file:///home/me/.cache/rs/mirror/dev/proj/Cargo.toml"}"#);
            let two = frame(r#"{"id":3}"#);
            let all: Vec<u8> = one.iter().chain(two.iter()).copied().collect();
            for chunk in all.chunks(7) {
                w.write_all(chunk).unwrap();
            }
            w.flush().unwrap();
        }
        let text = String::from_utf8(sink).unwrap();
        let first = r#"{"uri":"file:///srv/proj/Cargo.toml"}"#;
        assert!(
            text.starts_with(&format!("Content-Length: {}\r\n\r\n{first}", first.len())),
            "{text}"
        );
        assert!(text.ends_with(r#"{"id":3}"#));
    }

    /// The real LSP client against a fake server that only knows the
    /// remote paths: the client's folder and file URIs reach it as remote
    /// ones, and its diagnostics come back at the local file.
    #[cfg(unix)]
    #[test]
    fn an_lsp_client_works_through_the_bridge_with_a_server_that_knows_only_remote_paths() {
        use crate::lsp::{LspClient, LspEvent};
        use lsp_server::{Message, Notification, Response};
        use std::io::{BufReader, BufWriter};
        let (client_in, server_out) = std::io::pipe().unwrap();
        let (server_in, client_out) = std::io::pipe().unwrap();
        let m = Arc::new(Mapper::new(Path::new("/mirror/proj"), "/srv/proj"));
        let reader = RewriteReader::new(BufReader::new(client_in), m.clone(), Dir::ToLocal);
        let writer = RewriteWriter::new(BufWriter::new(client_out), m, Dir::ToRemote);
        let mut client = LspClient::with_streams(
            Box::new(reader),
            Box::new(writer),
            Path::new("/mirror/proj"),
            crate::lsp::ServerSettings {
                initialization_options: Default::default(),
                section: "server".into(),
                configuration: Default::default(),
            },
            Box::new(|| {}),
        );
        let server = std::thread::spawn(move || {
            let mut r = BufReader::new(server_in);
            let mut w = BufWriter::new(server_out);
            let Ok(Some(Message::Request(init))) = Message::read(&mut r) else {
                panic!("no initialize")
            };
            let seen = init.params.clone();
            Message::from(Response::new_ok(
                init.id,
                serde_json::json!({"capabilities": {"textDocumentSync": 1}}),
            ))
            .write(&mut w)
            .unwrap();
            // Wait for `initialized`, then publish a diagnostic for the *remote* file.
            let Ok(Some(Message::Notification(n))) = Message::read(&mut r) else {
                panic!("no initialized")
            };
            assert_eq!(n.method, "initialized");
            let diag = serde_json::json!({"uri": "file:///srv/proj/src/lib.rs", "diagnostics": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "message": "remote says hi"}]});
            Message::from(Notification::new(
                "textDocument/publishDiagnostics".into(),
                diag,
            ))
            .write(&mut w)
            .unwrap();
            use std::io::Write;
            w.flush().unwrap();
            // Keep the pipe open until the client is done.
            let _ = Message::read(&mut r);
            seen
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut got = None;
        while std::time::Instant::now() < deadline && got.is_none() {
            for e in client.poll() {
                if let LspEvent::Diagnostics {
                    path, diagnostics, ..
                } = e
                {
                    got = Some((path, diagnostics));
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let (path, diags) = got.expect("diagnostics through the bridge");
        assert_eq!(path, std::path::PathBuf::from("/mirror/proj/src/lib.rs"));
        assert_eq!(diags[0].message, "remote says hi");
        drop(client);
        let seen = server.join().unwrap();
        assert_eq!(seen["rootUri"], "file:///srv/proj");
        assert_eq!(seen["rootPath"], "/srv/proj");
        assert!(seen["processId"].is_null());
    }
}
