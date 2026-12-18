//! The HTTP side of the package registries: GET/POST with an on-disk cache
//! (TTL and `ETag` / `If-None-Match`), timeouts, retries with backoff, `429`
//! handling, an offline mode that serves stale answers without errors, and a
//! polite `User-Agent`.  Requests go through the IDE's own HTTP client (ureq, rustls;
//! it reads `HTTPS_PROXY` / `NO_PROXY`): no curl.
//! Tests replace the [`Transport`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

pub const USER_AGENT: &str = concat!(
    "final-forge/",
    env!("CARGO_PKG_VERSION"),
    " (Final Forge IDE; package hints)"
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PkgError {
    /// Offline mode (or no network) and nothing cached.
    Offline,
    /// The server answered with this status.
    Status(u16),
    Network(String),
    Parse(String),
}

impl std::fmt::Display for PkgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PkgError::Offline => write!(f, "offline and not cached"),
            PkgError::Status(404) => write!(f, "not found"),
            PkgError::Status(s) => write!(f, "the server answered {s}"),
            PkgError::Network(e) => write!(f, "network: {e}"),
            PkgError::Parse(e) => write!(f, "unexpected answer: {e}"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub url: String,
    /// A JSON body makes it a POST.
    pub body: Option<String>,
    pub accept: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Response {
    pub status: u16,
    pub body: String,
    pub etag: Option<String>,
    /// Seconds from `Retry-After`.
    pub retry_after: Option<u64>,
}

pub trait Transport: Send + Sync {
    fn send(
        &self,
        req: &Request,
        if_none_match: Option<&str>,
        timeout: Duration,
    ) -> Result<Response, String>;
}

/// The IDE's own HTTP client (ureq, rustls): in this process, honoring `HTTPS_PROXY` / `NO_PROXY`.
pub struct NetTransport;

/// PKG-13: a certificate problem is named as such (a proxy or antivirus may inspect HTTPS).
fn tls_hint(text: String) -> String {
    let l = text.to_ascii_lowercase();
    if l.contains("certificate") || l.contains("unknownissuer") {
        format!("TLS certificate not trusted (a proxy or antivirus that inspects HTTPS?): {text}")
    } else {
        text
    }
}

impl Transport for NetTransport {
    fn send(
        &self,
        req: &Request,
        if_none_match: Option<&str>,
        timeout: Duration,
    ) -> Result<Response, String> {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .https_only(true)
            .max_redirects(10)
            .timeout_global(Some(timeout.max(Duration::from_secs(1))))
            .timeout_connect(Some(Duration::from_secs(8)))
            .user_agent(USER_AGENT)
            // PKG-13: the system trust store, so a TLS-inspecting proxy's CA is honored.
            // Twin: forge-kit/src/httpcompat.rs `fetch`.
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let result = match &req.body {
            Some(b) => {
                let mut r = agent
                    .post(&req.url)
                    .header("Content-Type", "application/json");
                if let Some(a) = &req.accept {
                    r = r.header("Accept", a);
                }
                if let Some(e) = if_none_match {
                    r = r.header("If-None-Match", e);
                }
                r.send(b.as_str())
            }
            None => {
                let mut r = agent.get(&req.url);
                if let Some(a) = &req.accept {
                    r = r.header("Accept", a);
                }
                if let Some(e) = if_none_match {
                    r = r.header("If-None-Match", e);
                }
                r.call()
            }
        };
        let resp = result.map_err(|e| tls_hint(e.to_string()))?;
        let status = resp.status().as_u16();
        let header = |name: &str| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let (etag, retry_after) = (
            header("etag"),
            header("retry-after").and_then(|v| v.parse().ok()),
        );
        let bytes = resp
            .into_body()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        Ok(Response {
            status,
            body: String::from_utf8_lossy(&bytes).into_owned(),
            etag,
            retry_after,
        })
    }
}

#[derive(Clone, Debug)]
pub struct HttpConfig {
    /// How long a cached answer is used without asking the server.
    pub ttl: Duration,
    /// Never touch the network; serve whatever is cached.
    pub offline: bool,
    pub retries: u32,
    pub backoff: Duration,
    pub timeout: Duration,
    pub cache_dir: Option<PathBuf>,
}

impl Default for HttpConfig {
    fn default() -> Self {
        HttpConfig {
            ttl: Duration::from_secs(6 * 3600),
            offline: false,
            retries: 2,
            backoff: Duration::from_millis(600),
            timeout: Duration::from_secs(20),
            cache_dir: default_cache_dir(),
        }
    }
}

/// Where answers are cached: beside the IDE's other per-user data.
pub fn default_cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("final-forge").join("pkg"))
}

/// An answer, and whether it came from the cache past its time (the network failed or is off).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub body: String,
    pub stale: bool,
    pub from_cache: bool,
}

#[derive(Clone)]
pub struct Http {
    transport: Arc<dyn Transport>,
    pub cfg: HttpConfig,
}

/// Hosts that said "slow down": no request before the instant.
static BLOCKED: LazyLock<Mutex<HashMap<String, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn host_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("")
        .to_string()
}

/// `<pid>-<n>`: a temporary file name part that no other thread or process shares (PKG-14).
fn unique_suffix() -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!(
        "{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Removes cached answers older than `max_age`, then the oldest until the folder holds at
/// most `max_bytes`; stray temporary files older than an hour go too (PKG-15).
pub fn prune(dir: &Path, max_age: Duration, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let now = now_secs();
    // (stamp, key, bytes) per entry with a readable meta.
    let mut entries: Vec<(u64, String, u64)> = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if let Some((_, ext)) = name.rsplit_once('.')
            && ext.starts_with("tmp")
        {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .is_some_and(|m| now.saturating_sub(m.as_secs()) > 3600);
            if old {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        let Some(key) = name.strip_suffix(".meta") else {
            continue;
        };
        let at = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| t.lines().next().and_then(|l| l.parse::<u64>().ok()))
            .unwrap_or(0);
        let size =
            |ext: &str| std::fs::metadata(dir.join(format!("{key}.{ext}"))).map_or(0, |m| m.len());
        entries.push((at, key.to_string(), size("body") + size("meta")));
    }
    let remove = |key: &str| {
        let _ = std::fs::remove_file(dir.join(format!("{key}.body")));
        let _ = std::fs::remove_file(dir.join(format!("{key}.meta")));
    };
    entries.retain(|(at, key, _)| {
        let old = now.saturating_sub(*at) > max_age.as_secs();
        if old {
            remove(key);
        }
        !old
    });
    entries.sort();
    let mut total: u64 = entries.iter().map(|e| e.2).sum();
    for (_, key, size) in &entries {
        if total <= max_bytes {
            break;
        }
        remove(key);
        total = total.saturating_sub(*size);
    }
}

impl Http {
    pub fn new(transport: Arc<dyn Transport>, cfg: HttpConfig) -> Http {
        Http { transport, cfg }
    }

    pub fn curl(cfg: HttpConfig) -> Http {
        // Once per session, off the calling thread; never while offline (PKG-15).
        static PRUNED: std::sync::Once = std::sync::Once::new();
        if !cfg.offline
            && let Some(dir) = cfg.cache_dir.clone()
        {
            PRUNED.call_once(|| {
                std::thread::spawn(move || {
                    prune(&dir, Duration::from_secs(30 * 86_400), 200 * 1024 * 1024);
                });
            });
        }
        Http::new(Arc::new(NetTransport), cfg)
    }

    fn key(req: &Request) -> String {
        let mut h = Sha256::new();
        h.update(if req.body.is_some() {
            b"POST\0".as_slice()
        } else {
            b"GET\0".as_slice()
        });
        h.update(req.url.as_bytes());
        h.update(b"\0");
        h.update(req.accept.as_deref().unwrap_or("").as_bytes());
        h.update(b"\0");
        h.update(req.body.as_deref().unwrap_or("").as_bytes());
        h.finalize()
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// `(body, etag, fetched-at seconds)`.
    fn read_cache(&self, key: &str) -> Option<(String, Option<String>, u64)> {
        let dir = self.cfg.cache_dir.as_ref()?;
        let meta = std::fs::read_to_string(dir.join(format!("{key}.meta"))).ok()?;
        let body = std::fs::read(dir.join(format!("{key}.body"))).ok()?;
        let mut lines = meta.lines();
        let at = lines.next()?.parse().ok()?;
        let etag = lines.next().filter(|e| !e.is_empty()).map(str::to_string);
        Some((String::from_utf8_lossy(&body).into_owned(), etag, at))
    }

    fn write_cache(&self, key: &str, body: Option<&str>, etag: Option<&str>) {
        let Some(dir) = self.cfg.cache_dir.as_ref() else {
            return;
        };
        if !dir.exists() {
            let mut b = std::fs::DirBuilder::new();
            b.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            let _ = b.create(dir);
        }
        if let Some(b) = body {
            // Written beside, then renamed: a reader never sees half a file.
            let tmp = dir.join(format!("{key}.tmp{}", unique_suffix()));
            // When the body cannot be saved, neither is the meta: a new ETag
            // beside the old body would make a later 304 serve the old body.
            if std::fs::write(&tmp, b)
                .and_then(|_| std::fs::rename(&tmp, dir.join(format!("{key}.body"))))
                .is_err()
            {
                let _ = std::fs::remove_file(&tmp);
                return;
            }
        }
        let meta_tmp = dir.join(format!("{key}.tmp{}", unique_suffix()));
        let meta = format!("{}\n{}\n", now_secs(), etag.unwrap_or(""));
        if std::fs::write(&meta_tmp, meta)
            .and_then(|_| std::fs::rename(&meta_tmp, dir.join(format!("{key}.meta"))))
            .is_err()
        {
            let _ = std::fs::remove_file(&meta_tmp);
        }
    }

    pub fn get(&self, url: &str) -> Result<Answer, PkgError> {
        self.fetch(&Request {
            url: url.to_string(),
            ..Default::default()
        })
    }

    pub fn get_accept(&self, url: &str, accept: &str) -> Result<Answer, PkgError> {
        self.fetch(&Request {
            url: url.to_string(),
            accept: Some(accept.to_string()),
            ..Default::default()
        })
    }

    pub fn post_json(&self, url: &str, body: &str) -> Result<Answer, PkgError> {
        self.fetch(&Request {
            url: url.to_string(),
            body: Some(body.to_string()),
            ..Default::default()
        })
    }

    pub fn fetch(&self, req: &Request) -> Result<Answer, PkgError> {
        let key = Self::key(req);
        let cached = self.read_cache(&key);
        if let Some((body, _, at)) = &cached {
            // A stamp from the future (the clock was ahead when it was written)
            // is not fresh (PKG-15).
            let fresh =
                *at <= now_secs() + 300 && now_secs().saturating_sub(*at) < self.cfg.ttl.as_secs();
            if fresh || self.cfg.offline {
                return Ok(Answer {
                    body: body.clone(),
                    stale: !fresh,
                    from_cache: true,
                });
            }
        }
        if self.cfg.offline {
            return Err(PkgError::Offline);
        }
        let stale_or = |e: PkgError| match &cached {
            Some((body, _, _)) => Ok(Answer {
                body: body.clone(),
                stale: true,
                from_cache: true,
            }),
            None => Err(e),
        };
        let host = host_of(&req.url);
        let blocked = BLOCKED.lock().ok().and_then(|m| m.get(&host).copied());
        if blocked.is_some_and(|t| t > Instant::now()) {
            return stale_or(PkgError::Status(429));
        }
        let etag = cached.as_ref().and_then(|c| c.1.clone());
        let mut last = PkgError::Network("no attempt".into());
        for attempt in 0..=self.cfg.retries {
            if attempt > 0 {
                std::thread::sleep(self.cfg.backoff * 2u32.pow(attempt - 1));
            }
            match self.transport.send(req, etag.as_deref(), self.cfg.timeout) {
                Ok(r) if r.status == 304 => {
                    if let Some((body, etag, _)) = &cached {
                        self.write_cache(&key, None, etag.as_deref());
                        return Ok(Answer {
                            body: body.clone(),
                            stale: false,
                            from_cache: true,
                        });
                    }
                    last = PkgError::Status(304);
                }
                Ok(r) if (200..300).contains(&r.status) => {
                    self.write_cache(&key, Some(&r.body), r.etag.as_deref());
                    return Ok(Answer {
                        body: r.body,
                        stale: false,
                        from_cache: false,
                    });
                }
                Ok(r) if r.status == 429 || r.status == 403 && r.retry_after.is_some() => {
                    // Rate limited: back off this host for a while, and stop asking now.
                    let wait = r.retry_after.unwrap_or(30).min(300);
                    if let Ok(mut m) = BLOCKED.lock() {
                        m.insert(host.clone(), Instant::now() + Duration::from_secs(wait));
                    }
                    return stale_or(PkgError::Status(429));
                }
                // Gone or never there: not retried, not served from an old answer.
                Ok(r) if (400..500).contains(&r.status) => return Err(PkgError::Status(r.status)),
                Ok(r) => last = PkgError::Status(r.status),
                Err(e) => last = PkgError::Network(e),
            }
        }
        stale_or(last)
    }
}

/// A transport answering from a table, for tests.
#[cfg(test)]
pub struct FakeTransport {
    pub answers: Mutex<HashMap<String, Vec<Response>>>,
    pub calls: Mutex<Vec<(String, Option<String>)>>,
}

#[cfg(test)]
impl FakeTransport {
    pub fn new(pairs: &[(&str, &str)]) -> Arc<FakeTransport> {
        let mut m: HashMap<String, Vec<Response>> = HashMap::new();
        for (u, b) in pairs {
            m.entry(u.to_string()).or_default().push(Response {
                status: 200,
                body: b.to_string(),
                ..Default::default()
            });
        }
        Arc::new(FakeTransport {
            answers: Mutex::new(m),
            calls: Mutex::new(Vec::new()),
        })
    }
    pub fn push(&self, url: &str, r: Response) {
        self.answers
            .lock()
            .unwrap()
            .entry(url.to_string())
            .or_default()
            .push(r);
    }
    pub fn http(self: &Arc<Self>) -> Http {
        Http::new(
            self.clone(),
            HttpConfig {
                cache_dir: None,
                retries: 0,
                backoff: Duration::ZERO,
                ..Default::default()
            },
        )
    }
}

#[cfg(test)]
impl Transport for FakeTransport {
    fn send(&self, req: &Request, inm: Option<&str>, _t: Duration) -> Result<Response, String> {
        self.calls
            .lock()
            .unwrap()
            .push((req.url.clone(), inm.map(str::to_string)));
        let mut m = self.answers.lock().unwrap();
        match m.get_mut(&req.url) {
            // The last answer repeats.
            Some(v) if v.len() > 1 => Ok(v.remove(0)),
            Some(v) => Ok(v[0].clone()),
            None => Ok(Response {
                status: 404,
                ..Default::default()
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-pkg-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn prune_removes_old_entries_and_respects_the_size_cap() {
        // PKG-15
        let d = temp("prune");
        std::fs::create_dir_all(&d).unwrap();
        let put = |key: &str, at: u64, len: usize| {
            std::fs::write(d.join(format!("{key}.body")), vec![b'x'; len]).unwrap();
            std::fs::write(d.join(format!("{key}.meta")), format!("{at}\n\n")).unwrap();
        };
        let now = now_secs();
        put("old", now - 40 * 86_400, 10);
        put("mid", now - 2000, 100);
        put("new", now - 10, 100);
        prune(&d, Duration::from_secs(30 * 86_400), 150);
        assert!(!d.join("old.meta").exists() && !d.join("old.body").exists());
        assert!(
            !d.join("mid.body").exists(),
            "the oldest goes first for the size cap"
        );
        assert!(d.join("new.body").exists() && d.join("new.meta").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn empty_post_does_not_reuse_get_cache() {
        let transport = FakeTransport::new(&[("https://method.test/value", "get answer")]);
        transport.push(
            "https://method.test/value",
            Response {
                status: 200,
                body: "post answer".into(),
                ..Default::default()
            },
        );
        let dir = temp("method");
        let mut http = transport.http();
        http.cfg.cache_dir = Some(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();

        let get = http.get("https://method.test/value").unwrap();
        let post = http.post_json("https://method.test/value", "").unwrap();

        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(get.body, "get answer");
        assert_eq!(post.body, "post answer");
        assert!(!post.from_cache);
    }

    #[test]
    fn concurrent_writes_keep_a_whole_body() {
        // PKG-14: eight threads write one key; the body is exactly one of them.
        let t = FakeTransport::new(&[]);
        let dir = temp("concurrent");
        let mut http = t.http();
        http.cfg.cache_dir = Some(dir.clone());
        let http = std::sync::Arc::new(http);
        let bodies: Vec<String> = (0..8u8)
            .map(|i| ((b'a' + i) as char).to_string().repeat(1 << 20))
            .collect();
        let threads: Vec<_> = bodies
            .iter()
            .cloned()
            .map(|b| {
                let http = http.clone();
                std::thread::spawn(move || http.write_cache("k", Some(&b), Some("e")))
            })
            .collect();
        for th in threads {
            th.join().unwrap();
        }
        let body = std::fs::read_to_string(dir.join("k.body")).unwrap();
        assert!(bodies.contains(&body));
        let tmp = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .count();
        assert_eq!(tmp, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_ttl_etag_and_offline() {
        let t = FakeTransport::new(&[("https://x.test/a", "one")]);
        let dir = temp("ttl");
        let mut http = t.http();
        http.cfg.cache_dir = Some(dir.clone());
        assert_eq!(http.get("https://x.test/a").unwrap().body, "one");
        assert_eq!(t.calls.lock().unwrap().len(), 1);
        // Fresh: no second request.
        let a = http.get("https://x.test/a").unwrap();
        assert!(a.from_cache && !a.stale);
        assert_eq!(t.calls.lock().unwrap().len(), 1);
        // Past its time: asks again with the ETag; a 304 keeps the body.
        std::fs::write(
            dir.join(format!(
                "{}.meta",
                Http::key(&Request {
                    url: "https://x.test/a".into(),
                    ..Default::default()
                })
            )),
            "1\n\"v1\"\n",
        )
        .unwrap();
        t.push(
            "https://x.test/a",
            Response {
                status: 304,
                ..Default::default()
            },
        );
        t.answers
            .lock()
            .unwrap()
            .get_mut("https://x.test/a")
            .unwrap()
            .remove(0);
        let a = http.get("https://x.test/a").unwrap();
        assert_eq!(a.body, "one");
        let calls = t.calls.lock().unwrap().clone();
        assert_eq!(calls.last().unwrap().1.as_deref(), Some("\"v1\""));
        // Offline: stale answers without errors, an error only for the unknown.
        std::fs::write(
            dir.join(format!(
                "{}.meta",
                Http::key(&Request {
                    url: "https://x.test/a".into(),
                    ..Default::default()
                })
            )),
            "1\n\n",
        )
        .unwrap();
        http.cfg.offline = true;
        let n = t.calls.lock().unwrap().len();
        let a = http.get("https://x.test/a").unwrap();
        assert!(a.stale && a.body == "one");
        assert_eq!(http.get("https://x.test/b"), Err(PkgError::Offline));
        assert_eq!(t.calls.lock().unwrap().len(), n);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn retries_and_stale_on_failure() {
        let t = FakeTransport::new(&[]);
        t.push(
            "https://y.test/r",
            Response {
                status: 503,
                ..Default::default()
            },
        );
        t.push(
            "https://y.test/r",
            Response {
                status: 200,
                body: "ok".into(),
                ..Default::default()
            },
        );
        let mut http = t.http();
        http.cfg.retries = 2;
        assert_eq!(http.get("https://y.test/r").unwrap().body, "ok");
        assert_eq!(t.calls.lock().unwrap().len(), 2);
        // A 404 is final.
        assert_eq!(http.get("https://y.test/none"), Err(PkgError::Status(404)));
        // Rate limiting stops further requests to the host for a while.
        t.push(
            "https://z.test/limited",
            Response {
                status: 429,
                retry_after: Some(60),
                ..Default::default()
            },
        );
        assert_eq!(
            http.get("https://z.test/limited"),
            Err(PkgError::Status(429))
        );
        let n = t.calls.lock().unwrap().len();
        assert_eq!(http.get("https://z.test/other"), Err(PkgError::Status(429)));
        assert_eq!(t.calls.lock().unwrap().len(), n);
    }
}
