//! `AppInstances` (`TJvAppInstances`, LCL `TUniqueInstance`/`TSimpleIPC`):
//! at most `MaxInstances` copies of the program; a later copy hands its
//! command line to the first one (`OnCmdLineReceived`) and ends.
//!
//! The first copy holds a lock file in the temporary folder and listens on
//! a loopback TCP port, which it writes with a random token into a second
//! file; another copy connects, proves the token and sends its arguments.
//! Only std is used (no platform API).

use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::app::App;
use crate::component::{Component, ComponentBase};
use crate::event::Event;

/// `OnCmdLineReceived`: the arguments another copy was started with
/// (without the program path).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CmdLineArgs {
    pub args: Vec<String>,
}

/// The first copy's side: the lock and the listener.
struct Server {
    /// `None` when the lock file could not be opened (a file of another user: CTRLS-03).
    _lock: Option<File>,
    stop: Arc<AtomicBool>,
    port: u16,
    /// The file that holds the port and token: removed with the server, so a dead token is not
    /// left behind (CTRLS-03).
    port_file: Option<PathBuf>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the accepting thread.
        let _ = TcpStream::connect_timeout(
            &([127, 0, 0, 1], self.port).into(),
            Duration::from_millis(200),
        );
        if let Some(f) = self.port_file.take() {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// `AppInstances`.
pub struct AppInstances {
    pub(crate) base: ComponentBase,
    /// `Active`: check when the form is loaded.
    pub active: bool,
    /// `MaxInstances`: how many copies may run (1: a single instance).
    pub max_instances: i32,
    /// `AppID`: what identifies the program (empty: the executable's name).
    pub app_id: String,
    /// `AutoTerminate`: end a rejected copy (`Application.Terminate`).
    pub auto_terminate: bool,
    /// `BringToFront`: when another copy's command line arrives, the main
    /// form is restored and brought to the front (before
    /// `OnCmdLineReceived`).
    pub bring_to_front: bool,
    server: Option<Server>,
    rejected: bool,
    pub on_cmd_line_received: Event<CmdLineArgs>,
    pub on_rejected: Event<()>,
}

impl std::fmt::Debug for AppInstances {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "AppInstances(app_id={:?}, first={})",
            self.app_id,
            self.server.is_some()
        )
    }
}

impl Default for AppInstances {
    fn default() -> Self {
        AppInstances {
            base: ComponentBase::default(),
            active: true,
            max_instances: 1,
            app_id: String::new(),
            auto_terminate: true,
            bring_to_front: false,
            server: None,
            rejected: false,
            on_cmd_line_received: Event::new(),
            on_rejected: Event::new(),
        }
    }
}

fn id_of(app_id: &str) -> String {
    let id = if app_id.is_empty() {
        super::appstorage::application_name()
    } else {
        app_id.to_string()
    };
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The folder of the lock and port files.  On Windows the temp folder is per user already.  On
/// Unix the temp folder is shared by all users: `$XDG_RUNTIME_DIR` (private to the user) when
/// set, else `ccl-<uid>` in the temp folder, made with mode 0700 and refused unless it is a real
/// folder of this user that nobody else can enter; a refused folder gives this process one of
/// its own (no instance detection then, but never another user's files).
#[cfg(unix)]
fn user_dir() -> PathBuf {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let me = std::fs::metadata("/proc/self").ok().map(|m| m.uid());
    let usable = |d: &std::path::Path| {
        std::fs::symlink_metadata(d).is_ok_and(|m| {
            m.file_type().is_dir() && me.is_none_or(|u| m.uid() == u) && m.mode() & 0o077 == 0
        })
    };
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        && usable(&d)
    {
        return d;
    }
    let who = me.map_or_else(|| "user".to_string(), |u| u.to_string());
    let mut b = std::fs::DirBuilder::new();
    b.mode(0o700);
    let _ = std::fs::create_dir_all(std::env::temp_dir());
    let dir = std::env::temp_dir().join(format!("ccl-{who}"));
    let _ = b.create(&dir);
    if usable(&dir) {
        return dir;
    }
    let own = std::env::temp_dir().join(format!("ccl-{who}-{}", std::process::id()));
    let _ = b.create(&own);
    own
}

#[cfg(not(unix))]
fn user_dir() -> PathBuf {
    std::env::temp_dir()
}

fn files(app_id: &str, slot: i32) -> (PathBuf, PathBuf) {
    let dir = user_dir();
    let id = id_of(app_id);
    (
        dir.join(format!("ccl-{id}.{slot}.lock")),
        dir.join(format!("ccl-{id}.port")),
    )
}

/// A token nobody else can guess easily (time, process and address bits).
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.write_u32(std::process::id());
    let a = h.finish();
    let mut h2 = std::collections::hash_map::RandomState::new().build_hasher();
    h2.write_u64(a);
    format!("{a:016x}{:016x}", h2.finish())
}

/// Sends `args` to the first copy of `app_id`; `false` when none answers.
pub fn send_to_first_instance(app_id: &str, args: &[String]) -> bool {
    let (_, port_file) = files(app_id, 0);
    let Ok(text) = std::fs::read_to_string(&port_file) else {
        return false;
    };
    let mut parts = text.split_whitespace();
    let (Some(port), Some(tok)) = (
        parts.next().and_then(|p| p.parse::<u16>().ok()),
        parts.next(),
    ) else {
        return false;
    };
    let Ok(mut s) =
        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))
    else {
        return false;
    };
    let mut msg = format!("{tok}\n");
    msg.push_str(&args.join("\0"));
    s.write_all(msg.as_bytes()).is_ok()
}

impl AppInstances {
    /// Whether this copy is the first (it then receives the others'
    /// command lines).
    pub fn is_first_instance(&self) -> bool {
        self.server.is_some()
    }
    /// Gives up this copy's place (the lock and the listener), as before a
    /// restart: another copy may then start as the first.
    pub fn release(&mut self) {
        self.server = None;
    }
    /// Whether this copy was turned away by `check`.
    pub fn rejected(&self) -> bool {
        self.rejected
    }

    /// `Check`: claims a place among `MaxInstances`; `true` when this copy
    /// may run.  When it may not, its command line goes to the first copy,
    /// `OnRejected` fires and (with `AutoTerminate`) the application ends.
    pub fn check(&mut self, app: &mut App) -> bool {
        if self.server.is_some() {
            return true;
        }
        for slot in 0..self.max_instances.max(1) {
            let (lock, port_file) = files(&self.app_id, slot);
            let f = match File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(&lock)
            {
                Ok(f) => f,
                // A lock file of another user (or a blocked folder) is not an occupied slot of
                // this user: this copy runs as the first, without a listener, instead of
                // handing its command line to somebody else's instance (CTRLS-03).
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    eprintln!(
                        "ccl: {} cannot be opened for writing; running without instance detection",
                        lock.display()
                    );
                    self.server = Some(Server {
                        _lock: None,
                        stop: Arc::new(AtomicBool::new(false)),
                        port: 0,
                        port_file: None,
                    });
                    return true;
                }
                Err(_) => continue,
            };
            if f.try_lock().is_err() {
                continue;
            }
            // Slot 0 receives the command lines.
            let mut port = 0;
            let stop = Arc::new(AtomicBool::new(false));
            if slot == 0
                && let Ok(listener) = TcpListener::bind(("127.0.0.1", 0))
            {
                port = listener.local_addr().map_or(0, |a| a.port());
                let tok = token();
                // Readable by this user only: the token lets a caller send command lines.
                if let Err(e) =
                    crate::fsutil::write_atomic_private(&port_file, format!("{port} {tok}\n"))
                {
                    eprintln!("ccl: could not write {}: {e}", port_file.display());
                }
                let (stop2, sender, me) = (stop.clone(), app.sender(), self.base.id());
                std::thread::spawn(move || {
                    for conn in listener.incoming() {
                        if stop2.load(Ordering::Relaxed) {
                            break;
                        }
                        let Ok(c) = conn else { continue };
                        // One deadline for the whole connection, not for each read: a slow client
                        // cannot hold later hand-offs up (CTRLS-03).
                        let deadline = std::time::Instant::now() + Duration::from_secs(2);
                        let mut buf = Vec::new();
                        let mut c = c.take(1 << 20);
                        let mut chunk = [0u8; 4096];
                        loop {
                            let left =
                                deadline.saturating_duration_since(std::time::Instant::now());
                            if left.is_zero() {
                                break;
                            }
                            let _ = c.get_ref().set_read_timeout(Some(left));
                            match c.read(&mut chunk) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                            }
                        }
                        let text = String::from_utf8_lossy(&buf).into_owned();
                        let Some((t, rest)) = text.split_once('\n') else {
                            continue;
                        };
                        if t != tok {
                            continue;
                        }
                        let args: Vec<String> = if rest.is_empty() {
                            Vec::new()
                        } else {
                            rest.split('\0').map(str::to_string).collect()
                        };
                        sender.queue(move |app| {
                            app.with_taken_as::<AppInstances, _>(me, |app, inst| {
                                if inst.bring_to_front {
                                    app.restore();
                                    app.bring_app_to_front();
                                }
                                let mut a = CmdLineArgs { args };
                                crate::fire!(inst.on_cmd_line_received, app, inst, &mut a);
                            });
                        });
                    }
                });
            }
            self.server = Some(Server {
                _lock: Some(f),
                stop,
                port,
                port_file: (port != 0).then(|| port_file.clone()),
            });
            return true;
        }
        self.rejected = true;
        let args: Vec<String> = std::env::args().skip(1).collect();
        send_to_first_instance(&self.app_id, &args);
        crate::fire!(self.on_rejected, app, self, &mut ());
        if self.auto_terminate {
            app.terminate();
        }
        false
    }
}

crate::impl_component!(AppInstances, class = "AppInstances", base = base);

impl Component for AppInstances {
    fn loaded(&mut self, app: &mut App) {
        if self.active && !self.base.is_designing() {
            self.check(app);
        }
    }
}

crate::published! {
    impl AppInstances {
        @base base;
        Active: Bool { get(s) s.active; set(s, v) s.active = v; }
        MaxInstances: Int { get(s) s.max_instances; set(s, v) s.max_instances = v; }
        AppID: Str { get(s) s.app_id.clone(); set(s, v) s.app_id = v; }
        AutoTerminate: Bool { get(s) s.auto_terminate; set(s, v) s.auto_terminate = v; }
        BringToFront: Bool { get(s) s.bring_to_front; set(s, v) s.bring_to_front = v; }
        OnCmdLineReceived: Event (on_cmd_line_received);
        OnRejected: Event (on_rejected);
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn lock_and_port_files_live_in_a_private_folder() {
        // CTRLS-03: the lock and port files are not directly in the shared temp folder.
        use std::os::unix::fs::PermissionsExt;
        let (lock, port) = super::files("app", 0);
        assert_eq!(lock.parent(), port.parent());
        let dir = lock.parent().unwrap();
        assert_ne!(dir, std::env::temp_dir());
        assert_eq!(
            std::fs::metadata(dir).unwrap().permissions().mode() & 0o077,
            0
        );
    }
}
