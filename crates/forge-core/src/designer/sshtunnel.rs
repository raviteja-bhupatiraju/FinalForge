//! SSH tunnels for connection definitions (`SshHost`...): a database behind a bastion host is
//! reached through a local port that the operating system's own OpenSSH client forwards
//! (`ssh -N -L`), so the IDE needs no SSH library (Windows 10 and later, Linux and macOS ship
//! `ssh`).  A tunnel starts the first time a definition is used and ends with the IDE
//! ([`close_all`]); one tunnel serves every use of the same definition.  The client runs with
//! `BatchMode`: a key (or the agent) logs in, it never asks for a password the IDE could not show.
//!
//! The server's identity is checked before the tunnel opens: a host the user's `known_hosts` knows is
//! connected with `StrictHostKeyChecking=yes` (a changed key is refused); an unknown one is looked up
//! with `ssh-keyscan`, its fingerprint shown ([`confirm_pending`]) and, if the user trusts it, added to
//! `known_hosts` ([`trust`]).  Nothing is trusted silently.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Where a tunnel goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TunnelSpec {
    pub ssh_host: String,
    /// 0: the client's own (22).
    pub ssh_port: u16,
    pub ssh_user: String,
    pub ssh_key: String,
    /// The database server as the SSH host sees it.
    pub target_host: String,
    pub target_port: u16,
}

impl TunnelSpec {
    /// The key a running tunnel is found by.
    fn key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.ssh_host,
            self.ssh_port,
            self.ssh_user,
            self.ssh_key,
            self.target_host,
            self.target_port
        )
    }
}

/// The `ssh` arguments that forward local port `local` to the target.
pub fn ssh_args(s: &TunnelSpec, local: u16) -> Vec<String> {
    let target = if s.target_host.trim().is_empty() {
        "localhost"
    } else {
        s.target_host.trim()
    };
    let mut a: Vec<String> = vec![
        "-N".into(),
        "-L".into(),
        format!("127.0.0.1:{local}:{target}:{}", s.target_port),
    ];
    if s.ssh_port > 0 {
        a.extend(["-p".into(), s.ssh_port.to_string()]);
    }
    if !s.ssh_key.trim().is_empty() {
        a.extend(["-i".into(), s.ssh_key.trim().to_string()]);
    }
    for o in [
        "ExitOnForwardFailure=yes",
        "ServerAliveInterval=30",
        "BatchMode=yes",
        "StrictHostKeyChecking=yes",
        "ConnectTimeout=15",
    ] {
        a.extend(["-o".into(), o.into()]);
    }
    let host = s.ssh_host.trim();
    a.push(if s.ssh_user.trim().is_empty() {
        host.to_string()
    } else {
        format!("{}@{host}", s.ssh_user.trim())
    });
    a
}

struct Running {
    key: String,
    local: u16,
    child: Child,
}

static TUNNELS: Mutex<Vec<Running>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

/// A free local port.
pub fn free_port() -> Option<u16> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .ok()?
        .local_addr()
        .ok()
        .map(|a| a.port())
}

fn accepts(port: u16) -> bool {
    TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_millis(200),
    )
    .is_ok()
}

/// The local port forwarded to `spec`'s target, the tunnel started when none is running.
pub fn ensure(spec: &TunnelSpec) -> Result<u16, String> {
    ensure_checked(spec, "ssh", true, || false)
}

/// Starts a tunnel for a disposable connection unless its owner has dismissed the request.
pub fn ensure_while(spec: &TunnelSpec, dismissed: impl Fn() -> bool) -> Result<u16, String> {
    ensure_checked(spec, "ssh", true, dismissed)
}

/// [`ensure`] with the client program named, and no host key check (tests use a stand-in).
pub fn ensure_with(spec: &TunnelSpec, program: &str) -> Result<u16, String> {
    ensure_checked(spec, program, false, || false)
}

/// The running tunnel of `key` (dead ones are dropped first).
fn running_port(key: &str) -> Result<Option<u16>, String> {
    let mut list = TUNNELS
        .lock()
        .map_err(|_| "the tunnel list is locked".to_string())?;
    list.retain_mut(|t| !matches!(t.child.try_wait(), Ok(Some(_))));
    Ok(list.iter().find(|t| t.key == key).map(|t| t.local))
}

/// Whether a host, user or target read from a connection definition is safe to pass to `ssh`:
/// a leading `-` would be read as an option (`-oProxyCommand=...` runs a command).
fn check_ssh_word(what: &str, s: &str) -> Result<(), String> {
    let s = s.trim();
    if s.starts_with('-') || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(remember(format!("the SSH {what} \"{s}\" is not valid")));
    }
    Ok(())
}

fn ensure_checked(
    spec: &TunnelSpec,
    program: &str,
    verify: bool,
    dismissed: impl Fn() -> bool,
) -> Result<u16, String> {
    let key = spec.key();
    // The list is not locked while the host is checked and the client starts (seconds): the
    // tunnels window and other connections must not wait for it.
    if let Some(local) = running_port(&key)? {
        return Ok(local);
    }
    if spec.ssh_host.trim().is_empty() || spec.target_port == 0 {
        return Err("a tunnel needs the SSH host and the database's port".into());
    }
    check_ssh_word("host", &spec.ssh_host)?;
    check_ssh_word("user", &spec.ssh_user)?;
    check_ssh_word("target host", &spec.target_host)?;
    if verify {
        match host_key_status(spec) {
            HostKey::Known => {}
            HostKey::Unknown(q) => {
                let msg = format!(
                    "the SSH host {} is not known yet: confirm its key fingerprint ({})",
                    spec.ssh_host.trim(),
                    q.fingerprints.first().map_or("none read", String::as_str)
                );
                if let Ok(mut p) = PENDING.lock()
                    && !dismissed()
                {
                    *p = Some(q);
                }
                return Err(remember(msg));
            }
            HostKey::Unverifiable(why) => {
                return Err(remember(format!(
                    "the identity of the SSH host {} could not be checked: {why}",
                    spec.ssh_host.trim()
                )));
            }
        }
    }
    if dismissed() {
        return Err("the connection test was canceled".into());
    }
    let local = free_port().ok_or("no free local port for the tunnel")?;
    let mut cmd = Command::new(program);
    cmd.args(ssh_args(spec, local))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    forge_kit::workflow::hide_console(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| {
        remember(format!(
            "could not start {program}: {e} (the SSH client is the operating system's OpenSSH)"
        ))
    })?;
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                let _ = e.read_to_string(&mut err);
            }
            let err = err.trim();
            return Err(remember(format!(
                "the SSH tunnel to {} ended ({status}){}",
                spec.ssh_host.trim(),
                if err.is_empty() {
                    String::new()
                } else {
                    format!(": {err}")
                }
            )));
        }
        if dismissed() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the connection test was canceled".into());
        }
        if accepts(local) {
            break;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(remember(format!(
                "the SSH tunnel to {} did not open within 20 seconds",
                spec.ssh_host.trim()
            )));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    // Its messages are read away, or a full pipe would stall the client one day.
    if let Some(mut e) = child.stderr.take() {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut e, &mut std::io::sink());
        });
    }
    let mut list = TUNNELS
        .lock()
        .map_err(|_| "the tunnel list is locked".to_string())?;
    if dismissed() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("the connection test was canceled".into());
    }
    // Another use of the definition opened one meanwhile: that one serves, this one ends.
    if let Some(t) = list.iter_mut().find(|t| t.key == key)
        && !matches!(t.child.try_wait(), Ok(Some(_)))
    {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(t.local);
    }
    list.retain(|t| t.key != key);
    list.push(Running { key, local, child });
    Ok(local)
}

// ---- host keys ------------------------------------------------------------------------------

/// A host key the user has not seen yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostKeyQuery {
    pub host: String,
    pub port: u16,
    /// `SHA256:... (ED25519)`, one per key the server offers.
    pub fingerprints: Vec<String>,
    /// The `known_hosts` lines to add when the user trusts the host.
    pub keys: String,
}

/// What `known_hosts` says about a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostKey {
    Known,
    Unknown(HostKeyQuery),
    Unverifiable(String),
}

static PENDING: Mutex<Option<HostKeyQuery>> = Mutex::new(None);

/// How `known_hosts` writes a host: the name, or `[name]:port` off the standard port.
pub fn known_hosts_pattern(host: &str, port: u16) -> String {
    if port == 0 || port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// The fingerprints in the output of `ssh-keygen -lf -`: `256 SHA256:abc host (ED25519)` gives `SHA256:abc (ED25519)`.
pub fn parse_fingerprints(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            let _bits = parts.next()?;
            let fp = parts
                .next()
                .filter(|f| f.starts_with("SHA256:") || f.starts_with("MD5:"))?;
            let kind = l
                .rsplit_once('(')
                .and_then(|(_, k)| k.strip_suffix(')'))
                .unwrap_or("");
            Some(if kind.is_empty() {
                fp.to_string()
            } else {
                format!("{fp} ({kind})")
            })
        })
        .collect()
}

/// The host name and port `ssh` really connects to (its `-G` output: `hostname`, `port`).
pub fn parse_ssh_config(out: &str) -> (Option<String>, Option<u16>) {
    let get = |key: &str| {
        out.lines()
            .find_map(|l| l.strip_prefix(key).map(|v| v.trim().to_string()))
    };
    (
        get("hostname ").filter(|h| !h.is_empty()),
        get("port ").and_then(|p| p.parse().ok()),
    )
}

fn capture(program: &str, args: &[&str], input: &str) -> Result<(i32, String, String), String> {
    use forge_kit::remote::transport::{Failure, run_local};
    // ssh-keyscan waits up to 10 s per address (`-T 10`); nothing here may hang the caller for good.
    const TIMEOUT: Duration = Duration::from_secs(30);
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let stdin = (!input.is_empty()).then_some(input.as_bytes());
    match run_local(
        &std::path::PathBuf::from(program),
        &args,
        stdin,
        TIMEOUT,
        program,
    ) {
        Ok(o) => Ok((o.code.unwrap_or(-1), o.text(), o.err_text())),
        Err(Failure::Timeout) => Err(format!(
            "{program} did not answer within {} seconds",
            TIMEOUT.as_secs()
        )),
        Err(e) => Err(format!("could not start {program}: {}", e.title())),
    }
}

/// Whether the user's `known_hosts` has the server of `spec` (asks `ssh-keygen -F`); if not, reads the
/// keys it offers (`ssh-keyscan`) so the user can compare the fingerprint.
pub fn host_key_status(spec: &TunnelSpec) -> HostKey {
    let mut host = spec.ssh_host.trim().to_string();
    let mut port = spec.ssh_port;
    // The user's ssh config may name another host or port behind the alias.
    let p = port.to_string();
    let mut g = vec!["-G"];
    if port > 0 {
        g.extend(["-p", &p]);
    }
    g.push(&host);
    if let Ok((0, out, _)) = capture("ssh", &g, "") {
        let (h, pt) = parse_ssh_config(&out);
        host = h.unwrap_or(host);
        port = pt.unwrap_or(port);
    }
    let pattern = known_hosts_pattern(&host, port);
    match capture("ssh-keygen", &["-F", &pattern], "") {
        Ok((0, out, _)) if !out.trim().is_empty() => return HostKey::Known,
        Ok(_) => {}
        Err(e) => return HostKey::Unverifiable(e),
    }
    let p = port.to_string();
    let mut scan = vec!["-T", "10"];
    if port > 0 && port != 22 {
        scan.extend(["-p", &p]);
    }
    scan.push(&host);
    let keys = match capture("ssh-keyscan", &scan, "") {
        Ok((_, out, _))
            if out
                .lines()
                .any(|l| !l.starts_with('#') && !l.trim().is_empty()) =>
        {
            out.lines()
                .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
                .map(|l| format!("{l}\n"))
                .collect::<String>()
        }
        Ok((_, _, err)) => {
            return HostKey::Unverifiable(format!(
                "the server sent no key ({})",
                err.trim().lines().next().unwrap_or("no answer")
            ));
        }
        Err(e) => return HostKey::Unverifiable(e),
    };
    let fingerprints = capture("ssh-keygen", &["-lf", "-"], &keys)
        .map(|(_, out, _)| parse_fingerprints(&out))
        .unwrap_or_default();
    HostKey::Unknown(HostKeyQuery {
        host,
        port,
        fingerprints,
        keys,
    })
}

fn known_hosts_file() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(
        std::path::PathBuf::from(home)
            .join(".ssh")
            .join("known_hosts"),
    )
}

/// Adds the keys of `q` to the user's `known_hosts`: call it only after the user trusted them.
pub fn trust(q: &HostKeyQuery) -> Result<(), String> {
    let file = known_hosts_file().ok_or("no home folder for known_hosts")?;
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
        }
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let mut text = q.keys.clone();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    f.write_all(text.as_bytes())
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// The host key waiting for the user's decision (a tunnel could not open for it), taken.
pub fn take_pending_host_key() -> Option<HostKeyQuery> {
    PENDING.lock().ok().and_then(|mut p| p.take())
}

/// Shows the fingerprint of the host a tunnel waited for and asks whether to trust it; `true`: it
/// was trusted (and added to `known_hosts`), so the connection can be tried again.
pub fn confirm_pending(app: &mut ccl::app::App) -> bool {
    use ccl::types::{ModalResult, MsgDlgBtn, MsgDlgButtons, MsgDlgType};
    let Some(q) = take_pending_host_key() else {
        return false;
    };
    let shown = if q.fingerprints.is_empty() {
        "(the fingerprint could not be computed)".to_string()
    } else {
        q.fingerprints.join("\n")
    };
    let text = format!(
        "The authenticity of the SSH host {} (port {}) cannot be established.\n\nThe server's key fingerprint is:\n{shown}\n\nCompare it with the one your administrator gave you. Trust this host and remember its key?",
        q.host,
        if q.port == 0 { 22 } else { q.port }
    );
    if app.message_dlg(
        "SSH Host Key",
        &text,
        MsgDlgType::Warning,
        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
    ) != ModalResult::Yes
    {
        return false;
    }
    match trust(&q) {
        Ok(()) => true,
        Err(e) => {
            app.show_message(&format!("The host key could not be saved: {e}"));
            false
        }
    }
}

// ---- lifecycle ----------------------------------------------------------------------------

/// A tunnel that is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelInfo {
    pub ssh_host: String,
    pub target: String,
    pub local_port: u16,
}

/// The tunnels running now (dead ones are dropped first).
pub fn list() -> Vec<TunnelInfo> {
    let Ok(mut l) = TUNNELS.lock() else {
        return Vec::new();
    };
    l.retain_mut(|t| !matches!(t.child.try_wait(), Ok(Some(_))));
    l.iter()
        .map(|t| {
            let p: Vec<&str> = t.key.split('|').collect();
            TunnelInfo {
                ssh_host: p.first().copied().unwrap_or("").to_string(),
                target: format!(
                    "{}:{}",
                    p.get(4).copied().unwrap_or(""),
                    p.get(5).copied().unwrap_or("")
                ),
                local_port: t.local,
            }
        })
        .collect()
}

/// Ends the tunnel of `spec` (a connection was deleted or changed); `true`: one was running.
pub fn close(spec: &TunnelSpec) -> bool {
    let key = spec.key();
    let Ok(mut l) = TUNNELS.lock() else {
        return false;
    };
    match l.iter().position(|t| t.key == key) {
        Some(i) => {
            let mut t = l.remove(i);
            let _ = t.child.kill();
            let _ = t.child.wait();
            true
        }
        None => false,
    }
}

fn remember(e: String) -> String {
    if let Ok(mut l) = LAST_ERROR.lock() {
        *l = e.clone();
    }
    e
}

/// Why the last tunnel could not open (empty: none failed).
pub fn last_error() -> String {
    LAST_ERROR.lock().map(|l| l.clone()).unwrap_or_default()
}

/// Ends every tunnel (the IDE is closing).
pub fn close_all() {
    if let Ok(mut list) = TUNNELS.lock() {
        for mut t in list.drain(..) {
            let _ = t.child.kill();
            let _ = t.child.wait();
        }
    }
}

/// How many tunnels are running (tests).
pub fn running() -> usize {
    TUNNELS.lock().map(|l| l.len()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> TunnelSpec {
        TunnelSpec {
            ssh_host: "bastion.example.com".into(),
            ssh_port: 2222,
            ssh_user: "deploy".into(),
            ssh_key: "/home/me/.ssh/id_ed25519".into(),
            target_host: "db.internal".into(),
            target_port: 5432,
        }
    }

    #[test]
    fn the_client_gets_the_forward_the_key_and_the_login() {
        let a = ssh_args(&spec(), 40123);
        let text = a.join(" ");
        assert!(
            text.starts_with(
                "-N -L 127.0.0.1:40123:db.internal:5432 -p 2222 -i /home/me/.ssh/id_ed25519 "
            ),
            "{text}"
        );
        assert!(
            text.contains("-o BatchMode=yes") && text.contains("-o ExitOnForwardFailure=yes"),
            "{text}"
        );
        assert_eq!(a.last().unwrap(), "deploy@bastion.example.com");
        let plain = TunnelSpec {
            ssh_host: "gw".into(),
            target_port: 3306,
            ..Default::default()
        };
        let a = ssh_args(&plain, 1);
        assert_eq!(
            &a[..3],
            ["-N", "-L", "127.0.0.1:1:localhost:3306"],
            "no target host: the SSH host's own localhost"
        );
        assert!(!a.iter().any(|x| x == "-p" || x == "-i"));
        assert_eq!(a.last().unwrap(), "gw");
    }

    #[test]
    fn host_keys_are_named_and_read_the_way_openssh_prints_them() {
        assert_eq!(known_hosts_pattern("db.example.com", 0), "db.example.com");
        assert_eq!(known_hosts_pattern("db.example.com", 22), "db.example.com");
        assert_eq!(
            known_hosts_pattern("db.example.com", 2222),
            "[db.example.com]:2222"
        );
        let out = "256 SHA256:AbC+123/xyz db.example.com (ED25519)\n3072 SHA256:Q9 db.example.com (RSA)\n";
        assert_eq!(
            parse_fingerprints(out),
            ["SHA256:AbC+123/xyz (ED25519)", "SHA256:Q9 (RSA)"]
        );
        assert!(parse_fingerprints("garbage\n\n").is_empty());
        let g = "user alice\nhostname 10.0.0.5\nport 2200\nidentityfile ~/.ssh/id\n";
        assert_eq!(
            parse_ssh_config(g),
            (Some("10.0.0.5".to_string()), Some(2200))
        );
        assert_eq!(parse_ssh_config("nothing"), (None, None));
    }

    #[test]
    fn unknown_hosts_are_never_trusted_without_asking() {
        let a = ssh_args(&spec(), 1).join(" ");
        assert!(
            a.contains("StrictHostKeyChecking=yes") && !a.contains("accept-new"),
            "{a}"
        );
    }

    #[test]
    fn a_missing_client_or_host_says_so() {
        let e = ensure(&TunnelSpec {
            ssh_host: String::new(),
            target_port: 5432,
            ..Default::default()
        })
        .unwrap_err();
        assert!(e.contains("SSH host"), "{e}");
        let e = ensure_with(
            &TunnelSpec {
                ssh_host: "gw".into(),
                ssh_user: "u".into(),
                target_port: 5432,
                ..Default::default()
            },
            "no-such-ssh-client-here",
        )
        .unwrap_err();
        assert!(e.contains("could not start"), "{e}");
        assert!(last_error().contains("could not start"));
        assert!(free_port().is_some());
        // A definition cannot smuggle an option into the client's command line.
        let e = ensure_with(
            &TunnelSpec {
                ssh_host: "-oProxyCommand=calc".into(),
                target_port: 5432,
                ..Default::default()
            },
            "no-such-ssh-client-here",
        )
        .unwrap_err();
        assert!(e.contains("not valid"), "{e}");
        let e = ensure_with(
            &TunnelSpec {
                ssh_host: "gw".into(),
                ssh_user: "-oX=y".into(),
                target_port: 5432,
                ..Default::default()
            },
            "no-such-ssh-client-here",
        )
        .unwrap_err();
        assert!(e.contains("not valid"), "{e}");
    }

    /// A stand-in client that listens on the forwarded port (a one-line script), as `ssh` would.
    #[cfg(unix)]
    #[test]
    #[ignore = "external: python3"]
    fn a_tunnel_opens_is_shared_and_ends() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rs-ssh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-ssh");
        // Listens like the real forward would: needs python3.
        std::fs::write(&script, "#!/bin/sh\nPORT=$(echo \"$3\" | cut -d: -f2)\nexec python3 -c \"import socket,time,sys; s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(('127.0.0.1',$PORT)); s.listen(5); time.sleep(60)\"\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        Command::new("python3")
            .arg("--version")
            .output()
            .expect("python3 on PATH");
        let s = TunnelSpec {
            ssh_host: "gw".into(),
            target_port: 5432,
            ..Default::default()
        };
        let p1 = ensure_with(&s, script.to_str().unwrap()).unwrap();
        let p2 = ensure_with(&s, script.to_str().unwrap()).unwrap();
        assert_eq!(p1, p2, "one tunnel serves every use");
        assert!(accepts(p1));
        close_all();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!accepts(p1), "the tunnel ended");
        assert_eq!(running(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
