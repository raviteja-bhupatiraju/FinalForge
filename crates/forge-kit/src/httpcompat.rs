//! The IDE's own HTTP client, and a `curl` made of it.  The IDE never runs the system's curl: that one may
//! be missing, old or broken on a machine, and what it does is the machine's business, not the IDE's.
//!
//! * The IDE's own downloads (the debugger, the GTK runtime) call [`get_bytes`] and [`download`]: ureq with
//!   rustls and the bundled web roots, in this process (no OpenSSL, no PowerShell).
//! * The assistant streams its answers through [`parse`] and [`fetch`] on a thread: curl's options, in this process.
//! * The build script of skia-bindings (the Skia widgetset's prebuilt binaries) runs `curl` itself and cannot be
//!   changed: [`path_with_shim`] is the `PATH` for that build only (a folder first that holds a copy of this
//!   executable named `curl`).  The shim is never on the IDE's own `PATH`: terminals, tasks, installers and the
//!   user's programs keep the system's curl (KIT-08, PKG-01).  What the shim cannot serve it hands to the real
//!   curl when there is one.
//!
//! Started under the name `curl` the executable opens no window: it reads curl's command line (the options the
//! IDE and skia-bindings use, and `-K -` configuration on standard input) and makes the request in-process.
//! Exit codes follow curl's (`22` an HTTP error with `-f`, `6` unknown host, `7` no connection, `28` timeout,
//! `3` bad URL, `35` TLS) so callers that read them see the same thing.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The environment variable that makes this executable act as curl whatever it is called (when the shim
/// could not be made, [`program`] is the executable itself).
pub const AS_CURL_VAR: &str = "FINAL_FORGE_AS_CURL";

/// The environment variable that names the executable to make the shim of, instead of the running one.
pub const CURL_EXE_VAR: &str = "FINAL_FORGE_CURL_EXE";

/// Whether this process was started as `curl` (the shim's name, or [`AS_CURL_VAR`]).
pub fn invoked_as_curl() -> bool {
    std::env::var_os(AS_CURL_VAR).is_some_and(|v| v == "1")
        || std::env::current_exe()
            .ok()
            .and_then(|e| {
                e.file_stem()
                    .map(|s| s.to_string_lossy().eq_ignore_ascii_case("curl"))
            })
            .unwrap_or(false)
}

/// The folder that holds the shim.
fn shim_dir() -> PathBuf {
    crate::remote::workspace::cache_dir().join("bin")
}

fn shim_path() -> PathBuf {
    shim_dir().join(if cfg!(windows) { "curl.exe" } else { "curl" })
}

/// The executable the shim is made of: this one, or [`CURL_EXE_VAR`]'s (a test binary cannot act as curl, the
/// `final-forge` program can).
fn shim_source() -> std::io::Result<PathBuf> {
    std::env::var_os(CURL_EXE_VAR)
        .map(PathBuf::from)
        .map_or_else(std::env::current_exe, Ok)
}

/// This executable under the name `curl` (made when it is not there): what the IDE starts to have a request
/// made, and what a child finds as `curl`.
pub fn program() -> PathBuf {
    let shim = shim_path();
    match shim_source() {
        Ok(exe) if install_shim(&exe, &shim).is_ok() => shim,
        // Not made (a read-only cache): this executable itself, told to act as curl.
        Ok(exe) => exe,
        Err(_) => shim,
    }
}

/// Formerly put the shim first on this process's `PATH`; that changed what every child process runs as `curl`
/// (KIT-08, PKG-01), so it does nothing now.  Builds that need the shim take [`path_with_shim`].
pub fn install_on_path() {}

/// The folder that holds the shim, made on the way (`None`: it could not be made, or a real `curl` is on the
/// `PATH` of a platform that has one: the shim is a copy of this executable, which a test binary or a library
/// host cannot act as, and Skia's build script would fail downloading its binaries).
fn shim_folder() -> Option<PathBuf> {
    if !cfg!(windows) && real_curl().is_some() {
        return None;
    }
    let shim = program();
    shim.parent()
        .filter(|_| {
            shim.file_stem()
                .is_some_and(|s| s.eq_ignore_ascii_case("curl"))
        })
        .map(Path::to_path_buf)
}

/// `path` (default: the current `PATH`) with `dir` first.
fn prepend(dir: PathBuf, path: Option<std::ffi::OsString>) -> Option<std::ffi::OsString> {
    let mut paths = vec![dir];
    paths.extend(
        path.or_else(|| std::env::var_os("PATH"))
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    std::env::join_paths(paths).ok()
}

/// The current `PATH` with the shim's folder first, for the one child that needs it (a cargo build of the
/// Skia widgetset, whose build script runs `curl`).  `None`: the shim could not be made.
pub fn path_with_shim() -> Option<std::ffi::OsString> {
    prepend(shim_folder()?, None)
}

/// The `PATH` for a cargo build: the toolchain's folder where one was installed since the IDE started
/// (`None`: nothing to add), and the shim's folder first when `skia` (see [`path_with_shim`]).
pub fn build_path(skia: bool) -> Option<std::ffi::OsString> {
    let cargo = crate::toolchain::path_with_cargo_bin();
    if !skia {
        return cargo;
    }
    match shim_folder() {
        Some(dir) => prepend(dir, cargo),
        None => cargo,
    }
}

/// The first real `curl` on `PATH` (not the shim's own folder), `None` when there is none.
fn real_curl() -> Option<PathBuf> {
    let own = shim_dir().canonicalize().ok();
    let name = if cfg!(windows) { "curl.exe" } else { "curl" };
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        dirs.push(PathBuf::from(root).join("System32"));
    }
    dirs.into_iter()
        .filter(|d| own.is_none() || d.canonicalize().ok() != own)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// `shim` as a copy of `exe` (a hard link when the folders allow it), unless it already is one.
fn install_shim(exe: &Path, shim: &Path) -> std::io::Result<()> {
    let (a, b) = (std::fs::metadata(exe)?, std::fs::metadata(shim));
    if let Ok(b) = b
        && a.len() == b.len()
        && a.modified().ok() == b.modified().ok()
    {
        return Ok(());
    }
    if let Some(p) = shim.parent() {
        std::fs::create_dir_all(p)?;
    }
    let _ = std::fs::remove_file(shim);
    if std::fs::hard_link(exe, shim).is_ok() {
        return Ok(());
    }
    std::fs::copy(exe, shim)?;
    // A copy gets "now" as its time on Unix: give it the executable's, or the comparison above never
    // succeeds and the whole executable is copied again at every start (REL-24).
    if let Ok(t) = a.modified()
        && let Ok(f) = std::fs::File::options().write(true).open(shim)
    {
        let _ = f.set_modified(t);
    }
    Ok(())
}

/// What the command line asks for.
#[derive(Default, Debug, PartialEq)]
pub struct Opts {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub output: Option<PathBuf>,
    pub create_dirs: bool,
    pub fail: bool,
    pub silent: bool,
    pub show_error: bool,
    pub follow: bool,
    pub https_only: bool,
    pub max_time: Option<u64>,
    pub connect_timeout: Option<u64>,
    pub max_filesize: Option<u64>,
    pub data_file: Option<PathBuf>,
    pub write_out: Option<String>,
    pub config_from_stdin: bool,
    /// Set by the caller to end the transfer at the next chunk (the assistant's Stop, MCP-27).
    pub stop: Option<StopFlag>,
}

/// A shared flag a caller sets to cut a transfer; every flag equals every other for `Opts`.
#[derive(Clone, Default)]
pub struct StopFlag(pub std::sync::Arc<std::sync::atomic::AtomicBool>);

impl StopFlag {
    pub fn set(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    pub fn is_set(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl std::fmt::Debug for StopFlag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StopFlag({})", self.is_set())
    }
}

impl PartialEq for StopFlag {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The arguments of a curl configuration file (`key = "value"` lines, `#` comments, bare keys), as
/// command-line arguments.
pub fn config_args(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = match line.find(['=', ':', ' ', '\t']) {
            Some(i) => (
                &line[..i],
                line[i..].trim_start_matches(['=', ':', ' ', '\t']),
            ),
            None => (line, ""),
        };
        let key = key.trim_start_matches('-');
        out.push(format!("--{key}"));
        if !value.is_empty() {
            out.push(unquote(value));
        }
    }
    out
}

/// A configuration value without its quotes, with curl's escapes (`\\`, `\"`, `\t`, `\n`, `\r`, `\v`) read.
fn unquote(v: &str) -> String {
    let Some(inner) = v.strip_prefix('"') else {
        return v.to_string();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('v') => out.push('\u{b}'),
                Some(o) => out.push(o),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Reads the arguments (and, for `-K -`, `config`, called once for the text of standard input).
pub fn parse(args: &[String], config: &mut dyn FnMut() -> String) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut method: Option<String> = None;
    let mut queue: std::collections::VecDeque<String> = args.iter().cloned().collect();
    while let Some(a) = queue.pop_front() {
        let value = |name: &str, q: &mut std::collections::VecDeque<String>| {
            q.pop_front()
                .ok_or_else(|| format!("option {name}: requires parameter"))
        };
        if let Some(long) = a.strip_prefix("--") {
            match long {
                "location" => o.follow = true,
                "fail" => o.fail = true,
                "silent" => o.silent = true,
                "show-error" => o.show_error = true,
                "create-dirs" => o.create_dirs = true,
                "no-buffer" | "compressed" | "insecure-ignore" | "globoff" | "fail-early" => {}
                // Options installer scripts pass that change nothing here (PKG-01).
                "tlsv1.2" | "tlsv1.3" | "tlsv1" | "http1.1" | "no-progress-meter"
                | "progress-bar" | "retry-connrefused" => {}
                "fail-with-body" => o.fail = true,
                "tls-max" | "ciphers" | "retry-max-time" | "cacert" => {
                    value(&a, &mut queue)?;
                }
                "request" => method = Some(value(&a, &mut queue)?),
                "output" => o.output = Some(PathBuf::from(value(&a, &mut queue)?)),
                "header" => {
                    let h = value(&a, &mut queue)?;
                    if let Some((k, v)) = h.split_once(':') {
                        o.headers.push((k.trim().to_string(), v.trim().to_string()));
                    }
                }
                "proto" | "proto-redir" => {
                    let p = value(&a, &mut queue)?;
                    if long == "proto" && p.trim_start_matches('=') == "https" {
                        o.https_only = true;
                    }
                }
                "max-time" => {
                    o.max_time = value(&a, &mut queue)?
                        .parse::<f64>()
                        .ok()
                        .map(|f| f.ceil() as u64)
                }
                "connect-timeout" => {
                    o.connect_timeout = value(&a, &mut queue)?
                        .parse::<f64>()
                        .ok()
                        .map(|f| f.ceil() as u64)
                }
                "max-filesize" => o.max_filesize = value(&a, &mut queue)?.parse().ok(),
                "data-binary" | "data" => {
                    let d = value(&a, &mut queue)?;
                    o.data_file = d.strip_prefix('@').map(PathBuf::from);
                    if o.data_file.is_none() {
                        return Err(format!("option --{long}: only @file is supported"));
                    }
                }
                "write-out" => o.write_out = Some(value(&a, &mut queue)?),
                "retry" | "retry-delay" | "continue-at" | "user-agent" => {
                    value(&a, &mut queue)?;
                }
                "config" => {
                    let f = value(&a, &mut queue)?;
                    if f != "-" {
                        return Err("option --config: only - (standard input) is supported".into());
                    }
                    o.config_from_stdin = true;
                    for x in config_args(&config()).into_iter().rev() {
                        queue.push_front(x);
                    }
                }
                _ => return Err(format!("option {a}: is unknown")),
            }
        } else if a.len() > 1 && a.starts_with('-') {
            // Short flags, possibly joined (`-sSfL`), as their long forms; the one that takes a value is last
            // (`-o file`), and its value is the next argument.
            let chars: Vec<char> = a[1..].chars().collect();
            let mut expanded: Vec<String> = Vec::new();
            for (i, c) in chars.iter().enumerate() {
                let long = match c {
                    's' => "--silent",
                    'S' => "--show-error",
                    'f' => "--fail",
                    'L' => "--location",
                    'N' | 'k' | 'v' | 'g' | '#' => "--no-buffer",
                    'o' => "--output",
                    'H' => "--header",
                    'm' => "--max-time",
                    'C' => "--continue-at",
                    'K' => "--config",
                    'w' => "--write-out",
                    'X' => "--request",
                    'A' => "--user-agent",
                    _ => return Err(format!("option {a}: is unknown")),
                };
                let takes = matches!(
                    long,
                    "--output"
                        | "--header"
                        | "--max-time"
                        | "--continue-at"
                        | "--config"
                        | "--write-out"
                        | "--request"
                        | "--user-agent"
                );
                if takes && i + 1 != chars.len() {
                    return Err(format!(
                        "option {a}: a flag that takes a value must be last"
                    ));
                }
                expanded.push(long.to_string());
            }
            for x in expanded.into_iter().rev() {
                queue.push_front(x);
            }
        } else if o.url.is_empty() {
            o.url = a;
        } else {
            return Err(format!("only one URL is supported (got {a})"));
        }
    }
    if o.url.is_empty() {
        return Err("no URL specified".into());
    }
    // Never silently change the method: only what is done is accepted (KIT-08).
    if let Some(m) = method
        && !(m.eq_ignore_ascii_case("GET")
            || m.eq_ignore_ascii_case("POST") && o.data_file.is_some())
    {
        return Err(format!(
            "option -X: only GET (and POST with --data-binary @file) is supported, not {m}"
        ));
    }
    Ok(o)
}

/// `--write-out` text with `%{http_code}` filled in (and `\n` read).
pub fn expand_write_out(template: &str, status: u16) -> String {
    expand_write_out_url(template, status, "")
}

/// [`expand_write_out`] with `%{url_effective}` (the last URL after redirects) filled in too.
pub fn expand_write_out_url(template: &str, status: u16, url_effective: &str) -> String {
    template
        .replace("%{http_code}", &format!("{status:03}"))
        .replace("%{url_effective}", url_effective)
        .replace("\\n", "\n")
}

/// Whether `template` uses a variable this shim cannot fill in.
fn needs_real_curl(template: &str) -> bool {
    let mut rest = template;
    while let Some(i) = rest.find("%{") {
        rest = &rest[i + 2..];
        let name = rest.split('}').next().unwrap_or("");
        if name != "http_code" && name != "url_effective" {
            return true;
        }
    }
    false
}

/// curl's exit code and message for a failed request.
fn failure(e: &ureq::Error, url: &str) -> (i32, String) {
    use ureq::Error as E;
    match e {
        E::BadUri(_) | E::Http(_) => (3, "URL rejected: bad URL".into()),
        E::HostNotFound => (6, format!("Could not resolve host: {}", host_of(url))),
        E::ConnectionFailed => (7, format!("Failed to connect to {}", host_of(url))),
        E::Timeout(_) => (28, "Operation timed out".into()),
        E::BodyExceedsLimit(_) => (63, "Maximum file size exceeded".into()),
        E::RedirectFailed => (47, "Maximum (or invalid) redirects followed".into()),
        E::Io(io)
            if matches!(
                io.kind(),
                std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::AddrNotAvailable
                    | std::io::ErrorKind::NetworkUnreachable
                    | std::io::ErrorKind::HostUnreachable
            ) =>
        {
            (7, format!("Failed to connect to {}: {io}", host_of(url)))
        }
        E::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => {
            (28, "Operation timed out".into())
        }
        E::Io(io) => (56, format!("Recv failure: {io}")),
        other => {
            let text = other.to_string();
            if text.to_ascii_lowercase().contains("tls")
                || text.to_ascii_lowercase().contains("certificate")
            {
                (
                    35,
                    format!(
                        "SSL connect error: TLS certificate not trusted (a proxy or antivirus that inspects HTTPS?): {text}"
                    ),
                )
            } else {
                (1, text)
            }
        }
    }
}

fn host_of(url: &str) -> &str {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(url)
}

pub use ureq::Agent;

/// An HTTP client for [`fetch_with`] that keeps a finished connection for `idle`, for the next
/// request to the same server.
pub fn agent(idle: Duration) -> Agent {
    agent_config()
        .max_idle_connections(2)
        .max_idle_age(idle)
        .build()
        .new_agent()
}

fn agent_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .user_agent("curl/8.0 (final-forge)")
        // PKG-13: the system trust store, so a TLS-inspecting proxy's CA is honored.
        // Twin: forge-pkg/src/http.rs `NetTransport::send`.
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
}

/// What `o` says about how to make the request `req`.
fn configured<B>(req: ureq::RequestBuilder<B>, o: &Opts) -> ureq::RequestBuilder<B> {
    let req = req
        .config()
        .http_status_as_error(false)
        .https_only(o.https_only)
        .max_redirects(if o.follow { 10 } else { 0 })
        .max_redirects_will_error(false)
        .timeout_global(o.max_time.map(Duration::from_secs))
        .timeout_connect(Some(Duration::from_secs(o.connect_timeout.unwrap_or(30))))
        .build();
    o.headers.iter().fold(req, |req, (k, v)| req.header(k, v))
}

/// Makes the request and writes the body where it goes; curl's exit code.
pub fn fetch(o: &Opts, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    fetch_with(&agent_config().build().new_agent(), None, o, out, err)
}

/// [`fetch`] with the caller's client; `body` is posted (else what `o` names).
pub fn fetch_with(
    agent: &Agent,
    body: Option<&[u8]>,
    o: &Opts,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let report = |err: &mut dyn Write, code: i32, msg: &str| {
        if !o.silent || o.show_error {
            let _ = writeln!(err, "curl: ({code}) {msg}");
        }
    };
    let effective = std::cell::RefCell::new(o.url.clone());
    let write_out = |out: &mut dyn Write, status: u16| {
        if let Some(t) = &o.write_out {
            let url = effective.borrow();
            let _ = out.write_all(expand_write_out_url(t, status, &url).as_bytes());
        }
    };
    if o.https_only && !o.url.to_ascii_lowercase().starts_with("https://") {
        report(err, 1, "Protocol \"http\" disabled (only https is allowed)");
        write_out(out, 0);
        return 1;
    }
    let post = |data: &[u8]| configured(agent.post(&o.url), o).send(data);
    let result = match (body, &o.data_file) {
        (Some(data), _) => post(data),
        (None, Some(f)) => match std::fs::read(f) {
            Ok(data) => post(&data),
            Err(e) => {
                report(
                    err,
                    26,
                    &format!(
                        "Failed to open/read local data from file {}: {e}",
                        f.display()
                    ),
                );
                write_out(out, 0);
                return 26;
            }
        },
        (None, None) => configured(agent.get(&o.url), o).call(),
    };
    let resp = match result {
        Ok(r) => r,
        Err(e) => {
            let (code, msg) = failure(&e, &o.url);
            report(err, code, &msg);
            write_out(out, 0);
            return code;
        }
    };
    let status = resp.status().as_u16();
    {
        use ureq::ResponseExt;
        *effective.borrow_mut() = resp.get_uri().to_string();
    }
    // ureq hands back the last 3xx after too many redirects; curl fails (PKG-29).
    if o.follow && [301, 302, 303, 307, 308].contains(&status) {
        report(err, 47, "Maximum (50) redirects followed");
        write_out(out, status);
        return 47;
    }
    if o.fail && status >= 400 {
        report(
            err,
            22,
            &format!("The requested URL returned error: {status}"),
        );
        write_out(out, status);
        return 22;
    }
    let mut reader = resp.into_body().into_reader();
    let mut file = match &o.output {
        Some(p) => {
            if o.create_dirs
                && let Some(d) = p.parent()
            {
                let _ = std::fs::create_dir_all(d);
            }
            match std::fs::File::create(p) {
                Ok(f) => Some(f),
                Err(e) => {
                    report(
                        err,
                        23,
                        &format!(
                            "Failure writing output to destination: {}: {e}",
                            p.display()
                        ),
                    );
                    write_out(out, status);
                    return 23;
                }
            }
        }
        None => None,
    };
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        if o.stop.as_ref().is_some_and(StopFlag::is_set) {
            report(err, 42, "Callback aborted");
            write_out(out, status);
            return 42;
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let code = if e.kind() == std::io::ErrorKind::TimedOut {
                    28
                } else {
                    56
                };
                report(err, code, &format!("Recv failure: {e}"));
                write_out(out, status);
                return code;
            }
        };
        total += n as u64;
        if o.max_filesize.is_some_and(|m| total > m) {
            report(err, 63, "Maximum file size exceeded");
            write_out(out, status);
            return 63;
        }
        let wrote = match &mut file {
            Some(f) => f.write_all(&buf[..n]),
            // A streamed answer (the assistant's) is passed on as it comes.
            None => out.write_all(&buf[..n]).and_then(|_| out.flush()),
        };
        if let Err(e) = wrote {
            // A closed pipe: the reader stopped listening (the assistant's Stop).
            if e.kind() != std::io::ErrorKind::BrokenPipe {
                report(err, 23, &format!("Failure writing output: {e}"));
            }
            return 23;
        }
    }
    write_out(out, status);
    0
}

/// A GET in this process: the answer's body (an error for any status of 400 or more).  `headers` are
/// `(name, value)`; https only.
pub fn get_bytes(
    url: &str,
    headers: &[(&str, &str)],
    max_bytes: u64,
    max_seconds: u64,
) -> Result<Vec<u8>, String> {
    let o = Opts {
        url: url.to_string(),
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        fail: true,
        follow: true,
        https_only: true,
        max_time: Some(max_seconds),
        max_filesize: Some(max_bytes),
        silent: true,
        show_error: true,
        ..Default::default()
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    match fetch(&o, &mut out, &mut err) {
        0 => Ok(out),
        code => Err(failure_text(code, &err)),
    }
}

/// A download in this process: `url` to the file `dest` (its folder made).  `max_bytes` stops one that is
/// larger than it should be.
pub fn download(url: &str, dest: &Path, max_bytes: u64, max_seconds: u64) -> Result<(), String> {
    let o = Opts {
        url: url.to_string(),
        output: Some(dest.to_path_buf()),
        create_dirs: true,
        fail: true,
        follow: true,
        https_only: true,
        max_time: Some(max_seconds),
        max_filesize: Some(max_bytes),
        silent: true,
        show_error: true,
        ..Default::default()
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    match fetch(&o, &mut out, &mut err) {
        0 => Ok(()),
        code => {
            let _ = std::fs::remove_file(dest);
            Err(failure_text(code, &err))
        }
    }
}

/// What went wrong, from curl's one-line error (`curl: (6) Could not resolve host: x`).
fn failure_text(code: i32, err: &[u8]) -> String {
    let text = String::from_utf8_lossy(err);
    let line = text
        .lines()
        .find(|l| l.starts_with("curl:"))
        .unwrap_or_default();
    let msg = line
        .rsplit_once(") ")
        .map(|(_, m)| m)
        .unwrap_or(line.trim_start_matches("curl:").trim());
    if msg.is_empty() {
        format!("the request failed (code {code})")
    } else {
        msg.to_string()
    }
}

/// Runs the real curl with `args` (standard streams inherited); its exit code, `None` when there is none.
fn delegate(args: &[String]) -> Option<i32> {
    let real = real_curl()?;
    let status = std::process::Command::new(real).args(args).status().ok()?;
    Some(status.code().unwrap_or(1))
}

/// The shim's `main`: curl's exit code.
pub fn run(args: &[String]) -> i32 {
    let mut stdin_text = None;
    let mut read_stdin = || {
        stdin_text
            .get_or_insert_with(|| {
                let mut s = String::new();
                let _ = std::io::stdin().read_to_string(&mut s);
                s
            })
            .clone()
    };
    let opts = match parse(args, &mut read_stdin) {
        Ok(o) if o.write_out.as_deref().is_some_and(needs_real_curl) && !o.config_from_stdin => {
            match delegate(args) {
                Some(code) => return code,
                None => o,
            }
        }
        Ok(o) => o,
        Err(e) => {
            // What this shim cannot serve goes to the real curl when there is one and standard input is
            // still unread (PKG-01).
            if stdin_text.is_none()
                && let Some(code) = delegate(args)
            {
                return code;
            }
            eprintln!("curl: {e}");
            return 2;
        }
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let stderr = std::io::stderr();
    let mut err = stderr.lock();
    fetch(&opts, &mut out, &mut err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str], stdin: &str) -> Result<Opts, String> {
        let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        parse(&a, &mut || stdin.to_string())
    }

    #[test]
    fn installer_script_curl_options_parse() {
        // ghcup's, rustup-init's and uv's command lines.
        let o = parse_args(
            &[
                "--proto",
                "=https",
                "--tlsv1.2",
                "-sSf",
                "https://get-ghcup.haskell.org",
            ],
            "",
        )
        .unwrap();
        assert!(o.https_only && o.fail && o.silent);
        assert!(
            parse_args(
                &[
                    "--retry",
                    "3",
                    "--ciphers",
                    "x",
                    "--fail-with-body",
                    "-#",
                    "https://h"
                ],
                ""
            )
            .is_ok()
        );
    }

    #[test]
    fn a_request_method_is_never_silently_changed() {
        assert!(parse_args(&["-X", "DELETE", "https://x"], "").is_err());
        assert!(parse_args(&["-X", "POST", "https://x"], "").is_err());
        assert!(parse_args(&["-X", "GET", "https://x"], "").is_ok());
        assert!(parse_args(&["-X", "POST", "--data-binary", "@f", "https://x"], "").is_ok());
        assert!(parse_args(&["--data-binary", "@f", "-X", "POST", "https://x"], "").is_ok());
    }

    #[test]
    fn write_out_expands_url_effective_and_flags_unsupported_variables() {
        assert_eq!(
            expand_write_out_url("%{url_effective}|%{http_code}", 200, "https://h/v1"),
            "https://h/v1|200"
        );
        assert!(needs_real_curl("%{size_download}"));
        assert!(!needs_real_curl("%{http_code}%{url_effective}"));
    }

    #[test]
    fn the_shim_is_not_copied_again_after_a_copy() {
        let dir = std::env::temp_dir().join(format!("ff-shim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, shim) = (dir.join("exe"), dir.join("sub").join("curl"));
        std::fs::write(&exe, b"binary").unwrap();
        // REL-24: a copy gets "now" as its time on Unix; the shim must carry the executable's time, or every start copies again.
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(&exe)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let mtime = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        install_shim(&exe, &shim).unwrap();
        assert_eq!(mtime(&shim), mtime(&exe));
        install_shim(&exe, &shim).unwrap();
        assert_eq!(mtime(&shim), mtime(&exe));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skia_bindings_command_line() {
        let o = parse_args(
            &[
                "-L",
                "-f",
                "-sS",
                "-C",
                "-",
                "--create-dirs",
                "--output",
                "/o/x.tar.gz",
                "https://h/x.tar.gz",
            ],
            "",
        )
        .unwrap();
        assert!(o.follow && o.fail && o.silent && o.show_error && o.create_dirs);
        assert_eq!(o.output, Some(PathBuf::from("/o/x.tar.gz")));
        assert_eq!(o.url, "https://h/x.tar.gz");
    }

    #[test]
    fn the_ides_download_command_line() {
        let o = parse_args(
            &[
                "-sSfL",
                "--proto",
                "=https",
                "--max-filesize",
                "100",
                "--max-time",
                "1800",
                "-o",
                "f.bin",
                "https://h/f",
            ],
            "",
        )
        .unwrap();
        assert!(o.fail && o.follow && o.https_only);
        assert_eq!((o.max_filesize, o.max_time), (Some(100), Some(1800)));
        let o = parse_args(&["-H", "Accept: application/json", "https://h/api"], "").unwrap();
        assert_eq!(
            o.headers,
            vec![("Accept".to_string(), "application/json".to_string())]
        );
    }

    #[test]
    fn the_assistants_configuration_on_standard_input() {
        let cfg = "silent\nshow-error\nconnect-timeout = 20\nmax-time = 900\nheader = \"Authorization: Bearer k\"\nheader = \"Content-Type: application/json\"\ndata-binary = \"@C:/t/b.json\"\nwrite-out = \"\\n:rs-http-status %{http_code}\\n\"\n";
        let o = parse_args(&["-K", "-", "-N", "https://api/x"], cfg).unwrap();
        assert!(o.silent && o.show_error && o.config_from_stdin);
        assert_eq!((o.connect_timeout, o.max_time), (Some(20), Some(900)));
        assert_eq!(o.headers.len(), 2);
        assert_eq!(o.data_file, Some(PathBuf::from("C:/t/b.json")));
        assert_eq!(
            expand_write_out(o.write_out.as_deref().unwrap(), 200),
            "\n:rs-http-status 200\n"
        );
    }

    #[test]
    fn unknown_options_and_missing_urls_are_refused() {
        assert!(parse_args(&["--frobnicate", "https://h"], "").is_err());
        assert!(parse_args(&["-s"], "").is_err());
    }

    #[test]
    fn a_refused_connection_and_a_bad_url_have_curls_exit_codes() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let mut o = Opts {
            url: format!("http://{address}/"),
            silent: true,
            ..Default::default()
        };
        o.connect_timeout = Some(5);
        assert_eq!(fetch(&o, &mut Vec::new(), &mut Vec::new()), 7);
        let o = Opts {
            url: "http://x/".into(),
            https_only: true,
            silent: true,
            ..Default::default()
        };
        assert_eq!(fetch(&o, &mut Vec::new(), &mut Vec::new()), 1);
    }

    /// Real HTTPS (the bundled web roots, redirects): `cargo test -p forge-core --lib httpcompat -- --ignored`.
    #[test]
    #[ignore = "needs the internet"]
    fn https_downloads_follow_redirects_and_check_certificates() {
        let dir = std::env::temp_dir().join(format!("ff-http-{}", std::process::id()));
        // sh.rustup.rs redirects to a file on static.rust-lang.org.
        let file = dir.join("deep").join("rustup-init.sh");
        download("https://sh.rustup.rs", &file, 4 * 1024 * 1024, 60).unwrap();
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .starts_with("#!/bin/sh")
        );
        let json = get_bytes(
            "https://api.github.com/repos/rust-lang/rust/releases/latest",
            &[
                ("Accept", "application/vnd.github+json"),
                ("User-Agent", "final-forge-test"),
            ],
            8 << 20,
            60,
        )
        .unwrap();
        assert!(
            serde_json::from_slice::<serde_json::Value>(&json)
                .unwrap()
                .get("tag_name")
                .is_some()
        );
        // A certificate for another name is refused, and an HTTP error with -f is 22.
        assert!(get_bytes("https://wrong.host.badssl.com/", &[], 1 << 20, 30).is_err());
        assert!(
            get_bytes(
                "https://api.github.com/definitely-not-here-xyz",
                &[("User-Agent", "final-forge-test")],
                1 << 20,
                30
            )
            .unwrap_err()
            .contains("404")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_local_server_is_fetched_with_its_status_and_body() {
        use std::net::TcpListener;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = l.accept().unwrap();
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let first = String::from_utf8_lossy(&buf).to_string();
                let (code, body) = if first.contains("/missing") {
                    ("404 Not Found", "nope")
                } else {
                    ("200 OK", "hello")
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let ok = Opts {
            url: format!("http://127.0.0.1:{port}/a"),
            write_out: Some("|%{http_code}".into()),
            ..Default::default()
        };
        let mut out = Vec::new();
        assert_eq!(fetch(&ok, &mut out, &mut Vec::new()), 0);
        assert_eq!(String::from_utf8_lossy(&out), "hello|200");
        let missing = Opts {
            url: format!("http://127.0.0.1:{port}/missing"),
            fail: true,
            silent: true,
            ..Default::default()
        };
        assert_eq!(fetch(&missing, &mut Vec::new(), &mut Vec::new()), 22);
    }

    #[test]
    fn an_endless_redirect_exits_with_curl_code_47() {
        use std::net::TcpListener;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            while let Ok((mut s, _)) = l.accept() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = write!(
                    s,
                    "HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        });
        let o = Opts {
            url: format!("http://127.0.0.1:{port}/a"),
            follow: true,
            silent: true,
            ..Default::default()
        };
        assert_eq!(fetch(&o, &mut Vec::new(), &mut Vec::new()), 47);
    }
}
