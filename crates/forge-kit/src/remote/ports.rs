//! Ports: which ones a remote machine is listening on, and the forwards
//! that make them reachable on `localhost` (an `ssh -N -L` process each).

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use super::transport::Transport;

/// A port something listens on, on the target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listening {
    pub port: u16,
    /// The address it is bound to (`127.0.0.1`, `0.0.0.0`, `::`).
    pub address: String,
    /// The program, when `ss` could tell.
    pub process: String,
}

/// The script that lists listening TCP sockets: `ss`, else the kernel's table.
pub fn listening_script() -> String {
    "ss -H -ltnp 2>/dev/null || ss -ltn 2>/dev/null || { echo '@proc'; cat /proc/net/tcp /proc/net/tcp6 2>/dev/null; }".into()
}

/// `ss -ltnp` output (or the `/proc/net/tcp` fallback), as ports, sorted.
pub fn parse_listening(text: &str) -> Vec<Listening> {
    let mut out: Vec<Listening> = Vec::new();
    let proc_mode = text.lines().next().is_some_and(|l| l.trim() == "@proc");
    for line in text.lines().skip(usize::from(proc_mode)) {
        let l = if proc_mode {
            parse_proc_line(line)
        } else {
            parse_ss_line(line)
        };
        if let Some(l) = l
            && !out.iter().any(|o| o.port == l.port)
        {
            out.push(l);
        }
    }
    out.sort_by_key(|l| l.port);
    out
}

fn parse_ss_line(line: &str) -> Option<Listening> {
    let cols: Vec<&str> = line.split_whitespace().collect();
    // `LISTEN 0 4096 127.0.0.1:3000 0.0.0.0:* users:(("node",pid=7,fd=3))`
    // (without -H the header line starts with `State`).
    if cols
        .first()
        .is_some_and(|c| c.eq_ignore_ascii_case("state"))
        || cols.len() < 4
    {
        return None;
    }
    let local = if cols[0] == "LISTEN" {
        cols[3]
    } else {
        cols.get(3)?
    };
    let (addr, port) = local.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    let process = line
        .split("((\"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .unwrap_or_default()
        .to_string();
    Some(Listening {
        port,
        address: addr.trim_matches(['[', ']']).to_string(),
        process,
    })
}

fn parse_proc_line(line: &str) -> Option<Listening> {
    // `  0: 0100007F:0BB8 00000000:0000 0A ...`: state 0A is LISTEN.
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 4 || cols[3] != "0A" {
        return None;
    }
    let (ip, port) = cols[1].split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let address = if ip.len() == 8 {
        let n = u32::from_str_radix(ip, 16).ok()?.to_le_bytes();
        format!("{}.{}.{}.{}", n[0], n[1], n[2], n[3])
    } else {
        "::".to_string()
    };
    Some(Listening {
        port,
        address,
        process: String::new(),
    })
}

/// A free local port, `preferred` if it is free.
pub fn free_local_port(preferred: u16) -> Option<u16> {
    if preferred != 0 && std::net::TcpListener::bind(("127.0.0.1", preferred)).is_ok() {
        return Some(preferred);
    }
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
}

/// A forward in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forward {
    pub local: u16,
    pub remote_host: String,
    pub remote: u16,
    pub label: String,
}

impl Forward {
    pub fn text(&self) -> String {
        let l = if self.label.is_empty() {
            String::new()
        } else {
            format!("    {}", self.label)
        };
        format!(
            "localhost:{}  ->  {}:{}{l}",
            self.local, self.remote_host, self.remote
        )
    }
}

/// A program and its arguments.
type Cmd = (PathBuf, Vec<String>);

/// What keeps a forward open.
enum Holder {
    /// Nothing of ours: WSL shares localhost, a container published the port at start.
    Nothing,
    /// An `ssh -N -L` process.  `cancel` is the `ssh -O cancel` of the same forward, for when the
    /// process hands it to a control master (REMOTE-12).
    Ssh { child: Child, cancel: Option<Cmd> },
    /// A control master holds the forward: the `ssh` that asked for it ended at once with
    /// status 0 (`ControlMaster=auto`).  Stopping it runs this `ssh -O cancel`.
    Master(Cmd),
}

/// The forwards of a session, each an `ssh -N -L` process (or held by the ssh control master),
/// stopped with it.
#[derive(Default)]
pub struct Forwards {
    items: Vec<(Forward, Holder)>,
    /// What each `ssh` forward is doing while it starts (local port, state): see [`Forwards::poll_start`].
    starting: Vec<(u16, std::sync::Arc<Start>)>,
}

/// An `ssh -L` forward that was started and is being watched on a thread of its own (REMOTE-12).
#[derive(Default)]
struct Start {
    state: std::sync::atomic::AtomicU8,
    /// The last line `ssh` wrote to its standard error.
    error: std::sync::Mutex<String>,
    /// When [`Forwards::poll_start`] first found `ssh` still running after it closed its standard error.
    closed_at: std::sync::Mutex<Option<std::time::Instant>>,
}

// 0: still starting (the default).
const START_READY: u8 = 1;
/// `ssh` closed its standard error before it listened: it ended (how is told by its status).
const START_ENDED: u8 = 2;
/// Reported by [`Forwards::poll_start`] once, then no more.
const START_DONE: u8 = 3;

/// A forward that finished starting.
#[derive(Debug, PartialEq, Eq)]
pub enum StartEvent {
    /// `localhost:<local>` listens.
    Ready(Forward),
    /// `ssh` ended before it listened (the message is its last line); the forward is gone.
    Failed(Forward, String),
}

/// Something listens on `127.0.0.1:<port>` (a bind of our own fails).
fn listening(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_err()
}

/// `ssh -N -L` ends with status 0 only when it handed the forward to a control master, which
/// then listens on the local port.
fn handed_to_master(status: std::process::ExitStatus, cancel: &Option<Cmd>, local: u16) -> bool {
    status.success() && cancel.is_some() && listening(local)
}

/// Runs `ssh -O cancel` on a thread (it talks to the local master, which answers at once).
fn cancel_in_master((prog, args): Cmd) {
    let _ = std::thread::Builder::new()
        .name("forward-cancel".into())
        .spawn(move || {
            let _ = super::transport::run_local(
                &prog,
                &args,
                None,
                std::time::Duration::from_secs(5),
                "ssh",
            );
        });
}

/// Ends what keeps a forward open.
fn stop(holder: Holder) {
    match holder {
        Holder::Nothing => {}
        Holder::Ssh { mut child, cancel } => {
            let _ = child.kill();
            // Status 0: it ended by itself, handing the forward to a master (not yet seen by `reap`).
            if let (Ok(s), Some(c)) = (child.wait(), cancel)
                && s.success()
            {
                cancel_in_master(c);
            }
        }
        Holder::Master(c) => cancel_in_master(c),
    }
}

impl Forwards {
    pub fn list(&self) -> Vec<Forward> {
        self.items.iter().map(|(f, _)| f.clone()).collect()
    }

    /// Forwards remote port `remote` to a local port (the same number when free).
    /// `published`: the port was published when the container started (a
    /// running container cannot publish another one).
    pub fn add(
        &mut self,
        t: &Transport,
        remote: u16,
        label: &str,
        published: bool,
    ) -> Result<Forward, String> {
        if let Some((f, _)) = self.items.iter().find(|(f, _)| f.remote == remote) {
            return Ok(f.clone());
        }
        // WSL shares localhost and a container publishes `-p 127.0.0.1:P:P` at start:
        // the local port is the remote number, and nothing can be started for it.
        let local = if matches!(t, Transport::Ssh(_)) {
            free_local_port(remote).ok_or("no free local port")?
        } else if matches!(t, Transport::Container { .. }) && !published {
            return Err("A running container cannot publish another port: add it to \"forwardPorts\" in devcontainer.json and use Rebuild and Reopen in Container.".into());
        } else {
            remote
        };
        let fwd = Forward {
            local,
            remote_host: "localhost".into(),
            remote,
            label: label.into(),
        };
        match t.forward_command(local, "localhost", remote) {
            Some((prog, args)) => {
                let mut cmd = Command::new(prog);
                cmd.args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped());
                crate::workflow::hide_console(&mut cmd);
                let child = cmd
                    .spawn()
                    .map_err(|e| super::transport::spawn_failure(&e, "ssh").help(""))?;
                let cancel = t.forward_cancel_command(local, "localhost", remote);
                self.track(fwd.clone(), child, cancel);
            }
            // WSL shares localhost; a container publishes at start: nothing to run.
            None => self.items.push((fwd.clone(), Holder::Nothing)),
        }
        Ok(fwd)
    }

    /// Keeps `child` (an `ssh -N -L` for `fwd`; `cancel` its `ssh -O cancel`) and watches it on a
    /// thread: the port is bound when it listens (nothing connects to it, so the remote end sees
    /// no stray connection), and `ssh` ended when it closes its standard error first.
    /// `poll_start` reports which.
    pub(super) fn track(&mut self, fwd: Forward, mut child: Child, cancel: Option<Cmd>) {
        let start = std::sync::Arc::new(Start::default());
        let stderr = child.stderr.take();
        let local = fwd.local;
        let st = start.clone();
        let spawned = std::thread::Builder::new()
            .name("forward-watch".into())
            .spawn(move || watch_start(local, stderr, st));
        if spawned.is_ok() {
            self.starting.push((local, start));
        }
        self.items.push((fwd, Holder::Ssh { child, cancel }));
    }

    /// The forwards that finished starting since the last call: listening (also when a control
    /// master took the forward over), or failed (then removed and `ssh` ended).  Cheap; the idle
    /// timer asks.
    pub fn poll_start(&mut self) -> Vec<StartEvent> {
        use std::sync::atomic::Ordering::SeqCst;
        let mut out = Vec::new();
        let mut failed: Vec<u16> = Vec::new();
        for (local, st) in &self.starting {
            let state = st.state.load(SeqCst);
            if state != START_READY && state != START_ENDED {
                continue;
            }
            let Some((f, holder)) = self.items.iter_mut().find(|(f, _)| f.local == *local) else {
                st.state.store(START_DONE, SeqCst);
                continue;
            };
            if state == START_ENDED
                && let Holder::Ssh { child, cancel } = holder
            {
                match child.try_wait() {
                    Ok(Some(s)) if handed_to_master(s, cancel, *local) => {
                        *holder = Holder::Master(cancel.take().expect("checked"));
                        st.state.store(START_DONE, SeqCst);
                        out.push(StartEvent::Ready(f.clone()));
                        continue;
                    }
                    // Closing its standard error is how it ends: its status comes at once.
                    Ok(None)
                        if st
                            .closed_at
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .get_or_insert_with(std::time::Instant::now)
                            .elapsed()
                            < std::time::Duration::from_secs(2) =>
                    {
                        continue;
                    }
                    _ => {}
                }
            }
            st.state.store(START_DONE, SeqCst);
            if state == START_READY {
                out.push(StartEvent::Ready(f.clone()));
            } else {
                let mut why = st.error.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if why.is_empty() {
                    why = "ssh ended without a message".into();
                }
                failed.push(*local);
                out.push(StartEvent::Failed(f.clone(), why));
            }
        }
        self.starting
            .retain(|(_, st)| st.state.load(SeqCst) != START_DONE);
        for local in failed {
            self.remove(local);
        }
        out
    }

    pub fn remove(&mut self, local: u16) {
        self.starting.retain(|(l, _)| *l != local);
        if let Some(i) = self.items.iter().position(|(f, _)| f.local == local) {
            stop(self.items.remove(i).1);
        }
    }

    /// Forgets forwards that ended (the link dropped): their process ended, or the control master
    /// that held them no longer listens.  A process that handed its forward to a master is not
    /// an end: the master holds it from then on.  Starting forwards are left to `poll_start`.
    pub fn reap(&mut self) -> Vec<Forward> {
        let mut dead = Vec::new();
        let starting = &self.starting;
        self.items.retain_mut(|(f, holder)| {
            if starting.iter().any(|(l, _)| *l == f.local) {
                return true;
            }
            let ended = match holder {
                Holder::Nothing => false,
                Holder::Ssh { child, cancel } => match child.try_wait() {
                    Ok(Some(s)) if handed_to_master(s, cancel, f.local) => {
                        *holder = Holder::Master(cancel.take().expect("checked"));
                        false
                    }
                    Ok(Some(_)) => true,
                    _ => false,
                },
                Holder::Master(_) => !listening(f.local),
            };
            if ended {
                dead.push(f.clone());
            }
            !ended
        });
        dead
    }

    pub fn clear(&mut self) {
        self.starting.clear();
        for (_, holder) in self.items.drain(..) {
            stop(holder);
        }
    }

    /// A control master holds the forward on `local`.
    #[cfg(test)]
    pub(super) fn held_by_master(&self, local: u16) -> bool {
        self.items
            .iter()
            .any(|(f, h)| f.local == local && matches!(h, Holder::Master(_)))
    }
}

/// The thread of one starting forward: until `ssh` binds `local` (a bind of our own fails) or
/// closes its standard error (it ended: [`Forwards::poll_start`] tells how), at most 20 s.
fn watch_start(local: u16, stderr: Option<std::process::ChildStderr>, st: std::sync::Arc<Start>) {
    use std::sync::atomic::Ordering::SeqCst;
    let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Some(e) = stderr {
        let ended = ended.clone();
        let error = std::thread::Builder::new().name("forward-stderr".into());
        let st_err = st.clone();
        let _ = error.spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(e).lines().map_while(Result::ok) {
                let line = line.trim().to_string();
                if !line.is_empty() {
                    *st_err.error.lock().unwrap_or_else(|e| e.into_inner()) = line;
                }
            }
            ended.store(true, SeqCst);
        });
    } else {
        ended.store(true, SeqCst);
    }
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < end {
        if ended.load(SeqCst) {
            st.state.store(START_ENDED, SeqCst);
            return;
        }
        // Bound by `ssh` (we could take it before).
        if std::net::TcpListener::bind(("127.0.0.1", local)).is_err() {
            st.state.store(START_READY, SeqCst);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // Slow, but `ssh` is still running: not a failure.
    st.state.store(START_READY, SeqCst);
}

impl Drop for Forwards {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ss_output_is_read() {
        let text = "LISTEN 0      4096       127.0.0.1:3000       0.0.0.0:*    users:((\"node\",pid=7,fd=3))\nLISTEN 0      128          0.0.0.0:22         0.0.0.0:*\nLISTEN 0      128             [::]:22            [::]:*\nLISTEN 0 5 *:8080 *:*\n";
        let l = parse_listening(text);
        assert_eq!(
            l.iter().map(|x| x.port).collect::<Vec<_>>(),
            [22, 3000, 8080]
        );
        assert_eq!(l[1].process, "node");
        assert_eq!(l[1].address, "127.0.0.1");
        assert_eq!(l[0].process, "");
    }

    #[test]
    fn the_proc_table_is_the_fallback() {
        let text = "@proc\n  sl  local_address rem_address   st tx_queue\n   0: 0100007F:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1\n   1: 00000000:0016 00000000:0000 01 00000000:00000000\n";
        let l = parse_listening(text);
        assert_eq!(
            l,
            vec![Listening {
                port: 3000,
                address: "127.0.0.1".into(),
                process: String::new()
            }]
        );
    }

    #[test]
    fn a_free_port_is_found() {
        let p = free_local_port(0).unwrap();
        assert!(p > 0);
        let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let busy = held.local_addr().unwrap().port();
        assert_ne!(free_local_port(busy), Some(busy));
    }

    #[test]
    fn forwards_read_well() {
        let f = Forward {
            local: 8080,
            remote_host: "localhost".into(),
            remote: 3000,
            label: "web".into(),
        };
        assert_eq!(f.text(), "localhost:8080  ->  localhost:3000    web");
        let mut set = Forwards::default();
        // WSL needs no process.
        let got = set
            .add(&Transport::Wsl("Arch".into()), 3000, "", false)
            .unwrap();
        assert_eq!(got.remote, 3000);
        assert_eq!(
            set.add(&Transport::Wsl("Arch".into()), 3000, "", false)
                .unwrap(),
            got
        );
        assert_eq!(set.list().len(), 1);
        set.remove(got.local);
        assert!(set.list().is_empty());
    }

    fn container() -> Transport {
        Transport::Container {
            engine: super::super::transport::Engine::Docker,
            container: "c".into(),
            user: None,
        }
    }

    #[test]
    fn a_published_container_port_keeps_its_number() {
        // REMOTE-12: Docker already holds the port on localhost.
        let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        let mut set = Forwards::default();
        let f = set.add(&container(), port, "", true).unwrap();
        assert_eq!((f.local, f.remote), (port, port));
    }

    #[test]
    fn a_container_cannot_forward_an_unpublished_port() {
        // REMOTE-12
        let mut set = Forwards::default();
        let e = set.add(&container(), 9999, "", false).unwrap_err();
        assert!(e.contains("forwardPorts"), "{e}");
        assert!(set.list().is_empty());
    }

    #[cfg(unix)]
    fn fwd(local: u16) -> Forward {
        Forward {
            local,
            remote_host: "localhost".into(),
            remote: 80,
            label: String::new(),
        }
    }

    #[cfg(unix)]
    fn wait_for(set: &mut Forwards) -> Vec<StartEvent> {
        for _ in 0..100 {
            let e = set.poll_start();
            if !e.is_empty() {
                return e;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Vec::new()
    }

    /// REMOTE-12: an `ssh -L` that ends at once is reported as failed, with its message.
    #[cfg(unix)]
    #[test]
    fn a_forward_that_fails_at_once_is_reported() {
        let child = Command::new("sh")
            .args(["-c", "echo 'bind: Address already in use' >&2; exit 255"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut set = Forwards::default();
        let port = free_local_port(40_000).unwrap();
        set.track(fwd(port), child, None);
        let ev = wait_for(&mut set);
        assert!(
            matches!(&ev[..], [StartEvent::Failed(f, why)] if f.local == port && why.contains("Address already in use")),
            "{ev:?}"
        );
        assert!(set.list().is_empty(), "a failed forward is dropped");
    }

    /// REMOTE-12: with a control master (`ControlMaster=auto`), `ssh -N -L` hands the forward to the
    /// master and ends at once with status 0 and no message; the master listens on the port.
    /// That forward is in place: it is kept, and stopping it runs `ssh -O cancel`.
    #[cfg(unix)]
    #[test]
    fn a_forward_handed_to_a_control_master_is_kept() {
        let master = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = master.local_addr().unwrap().port();
        let child = Command::new("sh")
            .args(["-c", "exit 0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let marker = std::env::temp_dir().join(format!("ff-cancel-{}-{port}", std::process::id()));
        let cancel = (
            PathBuf::from("sh"),
            vec![
                "-c".into(),
                format!("echo \"$*\" > '{}'", marker.display()),
                "sh".into(),
                "-O".into(),
                "cancel".into(),
            ],
        );
        let mut set = Forwards::default();
        set.track(fwd(port), child, Some(cancel));
        let ev = wait_for(&mut set);
        assert!(
            matches!(&ev[..], [StartEvent::Ready(f)] if f.local == port),
            "{ev:?}"
        );
        // The port may be seen bound before `ssh` ended: `reap` then finds the master's hold.
        for _ in 0..100 {
            assert!(set.reap().is_empty(), "the master still holds it");
            if set.held_by_master(port) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(set.list(), vec![fwd(port)]);
        assert!(set.held_by_master(port));
        set.remove(port);
        assert!(set.list().is_empty());
        let mut ran = String::new();
        for _ in 0..100 {
            ran = std::fs::read_to_string(&marker).unwrap_or_default();
            if !ran.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = std::fs::remove_file(&marker);
        assert_eq!(ran.trim(), "-O cancel");
    }

    /// REMOTE-12: a forward the master held ends when the master stops listening (the link dropped).
    #[cfg(unix)]
    #[test]
    fn a_master_forward_that_stops_listening_is_reaped() {
        let master = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = master.local_addr().unwrap().port();
        let child = Command::new("true").stderr(Stdio::piped()).spawn().unwrap();
        let mut set = Forwards::default();
        set.track(fwd(port), child, Some((PathBuf::from("true"), Vec::new())));
        assert!(matches!(&wait_for(&mut set)[..], [StartEvent::Ready(_)]));
        for _ in 0..100 {
            assert!(set.reap().is_empty());
            if set.held_by_master(port) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        drop(master);
        assert_eq!(set.reap(), vec![fwd(port)]);
        assert!(set.list().is_empty());
    }

    /// REMOTE-12: status 0 with nothing listening is no master forward: still a failure.
    #[cfg(unix)]
    #[test]
    fn a_forward_that_ends_with_nothing_listening_failed() {
        let port = free_local_port(42_000).unwrap();
        let child = Command::new("true").stderr(Stdio::piped()).spawn().unwrap();
        let mut set = Forwards::default();
        set.track(fwd(port), child, Some((PathBuf::from("true"), Vec::new())));
        let ev = wait_for(&mut set);
        assert!(
            matches!(&ev[..], [StartEvent::Failed(f, why)] if f.local == port && why == "ssh ended without a message"),
            "{ev:?}"
        );
        assert!(set.list().is_empty());
    }

    /// REMOTE-12: a forward is ready once its local port is bound.
    #[cfg(unix)]
    #[test]
    fn a_forward_is_ready_when_its_port_is_bound() {
        let child = Command::new("sleep")
            .arg("30")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut set = Forwards::default();
        let port = free_local_port(41_000).unwrap();
        set.track(fwd(port), child, None);
        assert!(set.poll_start().is_empty());
        let _listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        let ev = wait_for(&mut set);
        assert!(
            matches!(&ev[..], [StartEvent::Ready(f)] if f.local == port),
            "{ev:?}"
        );
        set.clear();
    }
}
