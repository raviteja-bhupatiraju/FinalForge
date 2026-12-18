//! Tests against a real `sshd` (skipped unless `RS_SSH_TEST_DIR` names a
//! folder prepared by `scripts/ssh-test.sh`: a throwaway unprivileged
//! sshd on a high port, its own host key, a key pair and a known_hosts
//! file; nothing in `~/.ssh` is touched).  They prove the parts a fake
//! cannot: the real command lines through `ssh` and the remote login
//! shell (fish on the build server), host-key handling, the stdio of a
//! remote process, a mirror synced over ssh, and reconnecting after the
//! server goes away and comes back.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::sync::{self, Base};
use super::transport::{Failure, SshTarget, Transport, classify};
use super::workspace::{Health, Mode, Monitor, Workspace};

struct Sshd(Option<Child>);

impl Sshd {
    fn start(dir: &Path, port: u16) -> Sshd {
        let child = Command::new("/usr/sbin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(dir.join("sshd_config"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start sshd");
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline
            && std::net::TcpStream::connect(("127.0.0.1", port)).is_err()
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        Sshd(Some(child))
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        self.stop();
    }
}

fn target(dir: &Path, port: u16, trust: bool) -> SshTarget {
    SshTarget {
        host: "127.0.0.1".into(),
        port: Some(port),
        identity: Some(dir.join("id_test").to_string_lossy().into_owned()),
        accept_new_key: trust,
        options: vec![format!(
            "UserKnownHostsFile={}",
            dir.join("known_hosts").display()
        )],
        ..SshTarget::default()
    }
}

fn wait_for(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

#[test]
#[ignore = "needs sshd and RS_SSH_TEST_DIR (scripts/ssh-test.sh)"]
fn real_ssh_end_to_end() {
    let dir = PathBuf::from(std::env::var_os("RS_SSH_TEST_DIR").expect("RS_SSH_TEST_DIR"));
    let port: u16 = std::fs::read_to_string(dir.join("port"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let mut sshd = Sshd::start(&dir, port);
    let secs = Duration::from_secs(30);

    // --- host keys: unknown first, then trusted ---------------------------------------------
    std::fs::write(dir.join("known_hosts"), "").unwrap();
    let strict = Transport::Ssh(target(&dir, port, false));
    let err = strict.run(None, "echo hi", None, secs).unwrap().err_text();
    assert_eq!(classify(&err), Failure::HostKeyUnknown, "{err}");
    let fingerprints = super::hostkey::fingerprints(&target(&dir, port, false));
    assert!(
        fingerprints
            .as_ref()
            .is_ok_and(|f| !f.is_empty() && f[0].contains("SHA256:")),
        "{fingerprints:?}"
    );
    let t = Transport::Ssh(target(&dir, port, true));
    let out = t.run(None, "echo hi; uname -s", None, secs).unwrap();
    assert!(out.ok, "{}", out.err_text());
    assert_eq!(out.text(), "hi\nLinux\n");
    // The key is saved now: a strict connection works.
    assert!(strict.run(None, "true", None, secs).unwrap().ok);

    // --- failures are classified ------------------------------------------------------------
    let closed = super::ports::free_local_port(0).unwrap();
    let refused = Transport::Ssh(target(&dir, closed, true))
        .run(None, "true", None, secs)
        .unwrap()
        .err_text();
    assert_eq!(classify(&refused), Failure::Refused, "{refused}");
    let mut wrong_key = target(&dir, port, true);
    wrong_key.identity = Some(dir.join("no-such-key").to_string_lossy().into_owned());
    let denied = Transport::Ssh(wrong_key)
        .run(None, "true", None, secs)
        .unwrap()
        .err_text();
    assert_eq!(classify(&denied), Failure::AuthFailed, "{denied}");

    // --- quoting through the remote login shell ----------------------------------------------
    let tricky = "it's a \"test\" $HOME `x` ; && | \\n";
    let out = t
        .run(
            Some("/tmp"),
            &format!("printf %s {}", crate::remote::wsl::sh_quote(tricky)),
            None,
            secs,
        )
        .unwrap();
    assert_eq!(out.text(), tricky);

    // --- files -----------------------------------------------------------------------------
    let work = dir.join("remote work");
    let _ = std::fs::remove_dir_all(&work);
    let file = format!("{}/sub dir/my file.txt", work.display());
    t.write_file(&file, "héllo\nworld".as_bytes(), secs)
        .unwrap();
    assert_eq!(t.read_file(&file, secs).unwrap(), "héllo\nworld".as_bytes());
    assert!(
        t.read_file(&format!("{}/nope", work.display()), secs)
            .is_err()
    );

    // --- the stdio of a remote process (what a language server needs) -------------------------
    let (prog, args) = t.exec_command(Some("/tmp"), "cat", &[], &[], false);
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        use std::io::{BufRead, BufReader, Write};
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        stdin.write_all(b"Content-Length: 2\r\n\r\n{}\n").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        assert_eq!(line, "Content-Length: 2\r\n");
        drop(stdin);
    }
    let _ = child.wait();

    // --- what the remote has ------------------------------------------------------------------
    let probe = super::transport::parse_probe(
        &t.run(None, &super::transport::probe_script(), None, secs)
            .unwrap()
            .text(),
    );
    assert_eq!(probe.os, "Linux");
    assert!(probe.has("tar"), "{probe:?}");
    let listening = super::ports::parse_listening(
        &t.run(None, &super::ports::listening_script(), None, secs)
            .unwrap()
            .text(),
    );
    assert!(
        listening.iter().any(|l| l.port == port),
        "sshd's own port is listening: {listening:?}"
    );

    // --- a mirror over ssh -------------------------------------------------------------------
    let project = dir.join("remote proj");
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\nname = \"p\"\n").unwrap();
    let root = project.to_string_lossy().into_owned();
    let mirror = dir.join("mirror");
    let _ = std::fs::remove_dir_all(&mirror);
    let mut base = Base::default();
    let r = sync::sync_once(&t, &root, &mirror, &mut base).unwrap();
    assert_eq!((r.pulled, r.pushed), (2, 0), "{r:?}");
    std::fs::write(mirror.join("src/lib.rs"), "pub fn x() {}\n").unwrap();
    let r = sync::sync_once(&t, &root, &mirror, &mut base).unwrap();
    assert_eq!(r.pushed, 1, "{r:?}");
    assert_eq!(
        std::fs::read_to_string(project.join("src/lib.rs")).unwrap(),
        "pub fn x() {}\n"
    );
    std::fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"changed\"\n",
    )
    .unwrap();
    assert_eq!(
        sync::sync_once(&t, &root, &mirror, &mut base)
            .unwrap()
            .pulled,
        1
    );
    assert!(
        std::fs::read_to_string(mirror.join("Cargo.toml"))
            .unwrap()
            .contains("changed")
    );

    // --- the monitor reconnects after the server goes away and returns ------------------------
    let ws = Arc::new(Workspace {
        name: "it".into(),
        transport: t.clone(),
        remote_root: root.clone(),
        local_root: mirror.clone(),
        mode: Mode::Mirror,
    });
    let m = Monitor::start(ws, Duration::from_millis(100));
    wait_for("connected", 60, || m.health().is_connected());
    sshd.stop();
    wait_for("reconnecting", 60, || {
        matches!(m.health(), Health::Reconnecting { .. })
    });
    let mut sshd = Sshd::start(&dir, port);
    wait_for("connected again", 90, || m.health().is_connected());
    assert!(m.shared.lock().unwrap().reconnects >= 1);
    // And it still syncs.
    std::fs::write(mirror.join("src/after.rs"), "// after reconnect\n").unwrap();
    wait_for("a push after reconnecting", 60, || {
        project.join("src/after.rs").is_file()
    });
    drop(m);
    sshd.stop();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_dir_all(&project);
    let _ = std::fs::remove_dir_all(&mirror);
}

/// Forwards through a real `ssh` (REMOTE-12): a process of its own without a control master;
/// with the IDE's master (`ControlMaster=auto`) `ssh -N -L` hands the forward over and ends at
/// once, the forward is kept and stopping it cancels it in the master, which stays.  Real failures
/// are still reported on both paths.
#[test]
#[ignore = "needs sshd and RS_SSH_TEST_DIR (scripts/ssh-test.sh)"]
fn real_ssh_forwards_with_and_without_a_control_master() {
    use super::ports::{Forward, Forwards, StartEvent};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    let dir = PathBuf::from(std::env::var_os("RS_SSH_TEST_DIR").expect("RS_SSH_TEST_DIR"));
    let port: u16 = std::fs::read_to_string(dir.join("port"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let mut sshd = Sshd::start(&dir, port);
    // The service on the "remote" (this machine, through sshd): answers `pong`.
    let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let remote = service.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in service.incoming().map_while(Result::ok) {
            let _ = s.write_all(b"pong");
        }
    });
    let reaches = |local: u16| {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", local)) else {
            return false;
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
        let mut got = String::new();
        let _ = s.read_to_string(&mut got);
        got == "pong"
    };
    let listening = |local: u16| TcpListener::bind(("127.0.0.1", local)).is_err();
    let started = |set: &mut Forwards| {
        let mut ev = Vec::new();
        wait_for("the forward to start", 30, || {
            ev = set.poll_start();
            !ev.is_empty()
        });
        ev
    };
    // A forward to `remote` from a local port something already holds: `ssh` cannot bind it.
    let fails_on_a_taken_port = |t: &Transport, set: &mut Forwards| {
        let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let local = taken.local_addr().unwrap().port();
        let (prog, args) = t.forward_command(local, "localhost", remote).unwrap();
        let child = Command::new(prog)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let f = Forward {
            local,
            remote_host: "localhost".into(),
            remote,
            label: String::new(),
        };
        set.track(
            f,
            child,
            t.forward_cancel_command(local, "localhost", remote),
        );
        // The taken port reads as bound until `ssh` gave up: the failure comes from
        // `poll_start` or, after a `Ready`, from `reap`.  Either way the forward goes.
        let mut ev = Vec::new();
        wait_for("the failure", 30, || {
            ev.extend(set.poll_start());
            assert!(!set.held_by_master(local), "a failed forward is not held");
            let gone = set.reap();
            assert!(gone.is_empty() || ev.iter().all(|e| !matches!(e, StartEvent::Failed(..))));
            !gone.is_empty() || set.list().is_empty()
        });
        assert!(set.list().is_empty());
        ev
    };

    // --- no master: an `ssh -N -L` process of its own ------------------------------------------
    let plain = Transport::Ssh(target(&dir, port, true));
    let mut set = Forwards::default();
    let f = set.add(&plain, remote, "", false).unwrap();
    let ev = started(&mut set);
    assert!(
        matches!(&ev[..], [StartEvent::Ready(r)] if *r == f),
        "{ev:?}"
    );
    assert!(reaches(f.local));
    assert!(set.reap().is_empty());
    assert!(!set.held_by_master(f.local));
    set.remove(f.local);
    wait_for("the plain forward to close", 10, || !listening(f.local));
    fails_on_a_taken_port(&plain, &mut set);
    // A login that fails is reported with ssh's message.
    let mut wrong_key = target(&dir, port, true);
    wrong_key.identity = Some(dir.join("no-such-key").to_string_lossy().into_owned());
    let f = set
        .add(&Transport::Ssh(wrong_key), remote, "", false)
        .unwrap();
    let ev = started(&mut set);
    assert!(
        matches!(&ev[..], [StartEvent::Failed(r, why)] if *r == f && why.contains("Permission denied")),
        "{ev:?}"
    );
    assert!(set.list().is_empty());

    // --- the IDE's control master --------------------------------------------------------------
    let cm = dir.join("cm");
    std::fs::create_dir_all(&cm).unwrap();
    let mut st = target(&dir, port, true);
    st.control_dir = Some(cm.to_string_lossy().into_owned());
    let check = {
        let st = st.clone();
        move |op: &str| {
            let mut a = st.option_args(false);
            a.extend(["-O".into(), op.into(), "--".into(), st.destination()]);
            super::transport::run_local(
                &PathBuf::from("ssh"),
                &a,
                None,
                Duration::from_secs(10),
                "ssh",
            )
            .is_ok_and(|o| o.ok)
        }
    };
    let mt = Transport::Ssh(st.clone());
    assert!(
        mt.run(None, "true", None, Duration::from_secs(30))
            .unwrap()
            .ok
    );
    assert!(check("check"), "the master runs");
    for round in 0..2 {
        let f = set.add(&mt, remote, "", false).unwrap();
        let ev = started(&mut set);
        assert!(
            matches!(&ev[..], [StartEvent::Ready(r)] if *r == f),
            "{ev:?}"
        );
        assert!(reaches(f.local));
        wait_for("the master to hold the forward", 10, || {
            assert!(set.reap().is_empty(), "a held forward is not an end");
            set.held_by_master(f.local)
        });
        assert!(reaches(f.local));
        // Stop it by hand, then through `clear` (a disconnect).
        if round == 0 {
            set.remove(f.local);
        } else {
            set.clear();
        }
        wait_for("ssh -O cancel to close the port", 10, || {
            !listening(f.local)
        });
        assert!(check("check"), "the master stays");
    }
    // The master cannot bind a taken port: the `ssh` that asked ends with status 255.
    fails_on_a_taken_port(&mt, &mut set);
    assert!(check("check"), "the master stays");

    // --- no master yet: the forward's own `ssh` becomes it (ControlPersist) --------------------
    assert!(check("exit"));
    wait_for("the master to end", 10, || !check("check"));
    let f = set.add(&mt, remote, "", false).unwrap();
    let ev = started(&mut set);
    assert!(
        matches!(&ev[..], [StartEvent::Ready(r)] if *r == f),
        "{ev:?}"
    );
    wait_for("the master to hold the forward", 10, || {
        assert!(set.reap().is_empty());
        set.held_by_master(f.local)
    });
    assert!(reaches(f.local));
    set.remove(f.local);
    wait_for("ssh -O cancel to close the port", 10, || {
        !listening(f.local)
    });
    assert!(check("check"));
    assert!(check("exit"));
    sshd.stop();
}
