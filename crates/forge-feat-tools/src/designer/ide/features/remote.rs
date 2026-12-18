//! Remote and container development.  The IDE's windows stay on this
//! computer; the project's files, language servers, builds, programs,
//! terminal and debugger run on a host reached over SSH, in a WSL
//! distribution, or in a dev container (Docker or Podman), with nothing
//! installed on the other side but what the project needs anyway.
//!
//! * **Remote Hosts** (Tools > Remote > Show Remote Hosts): the saved hosts (add, edit,
//!   import from `~/.ssh/config`), Connect / Disconnect, Reopen in
//!   Container, a remote terminal, toolchains and SSH keys.  The status
//!   bar shows the connection (`SSH: dev ●`, `reconnecting (2)`).
//! * **Forwarded Ports**: the ports the target listens on, and the
//!   forwards to `localhost`.
//! * While connected, F9 / Compile build and run on the target, the
//!   Test Explorer and the debugger run there, and rust-analyzer,
//!   nimlangserver, zls and craw lsp are started there when found.
//!
//! The logic is `crate::remote`; this file is the UI and the glue.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::designer::build::BuildStep;
use crate::designer::ide::iconbar::{self, tool};
use crate::lang::Language;
use crate::remote::devcontainer::{self, DevContainer};
use crate::remote::hosts::{self, HostKind, SavedHost};
use crate::remote::ports::{self, Forwards, Listening};
use crate::remote::transport::{self, Engine, Failure, Transport};
use crate::remote::workspace::{self, Health, Mode, Monitor, Workspace};
use crate::remote::wsl::Caught;
use crate::remote::{hostkey, ssh_config};
use crate::workflow::runconfig::{Console, RunConfig};
use ccl::stdctrls::{Label, ListBox};

pub const SHOW: &str = "Remote.Show";
pub const SHOW_PORTS: &str = "Remote.ShowPorts";
pub const CONNECT: &str = "Remote.Connect";
pub const DISCONNECT: &str = "Remote.Disconnect";
pub const RECONNECT: &str = "Remote.Reconnect";
pub const ADD_HOST: &str = "Remote.AddHost";
pub const EDIT_HOST: &str = "Remote.EditHost";
pub const REMOVE_HOST: &str = "Remote.RemoveHost";
pub const IMPORT: &str = "Remote.ImportSshConfig";
pub const REOPEN_CONTAINER: &str = "Remote.ReopenInContainer";
pub const REBUILD_CONTAINER: &str = "Remote.RebuildContainer";
pub const REOPEN_LOCAL: &str = "Remote.ReopenLocally";
pub const TERMINAL: &str = "Remote.Terminal";
pub const TOOLCHAINS: &str = "Remote.Toolchains";
pub const KEYS: &str = "Remote.SshKeys";
pub const BUILD: &str = "Remote.Build";
pub const RUN: &str = "Remote.Run";
pub const DEBUG: &str = "Remote.Debug";
pub const DETECT_PORTS: &str = "Remote.DetectPorts";
pub const FORWARD_PORT: &str = "Remote.ForwardPort";
pub const STOP_FORWARD: &str = "Remote.StopForward";
pub const OPEN_PORT: &str = "Remote.OpenPort";
pub const SHOW_CONFLICTS: &str = "Remote.ShowConflicts";

const PAGE: &str = "remote";
const PORTS_PAGE: &str = "remote.ports";
const STATUS: &str = "remote";
const SET_HOSTS: &str = "remote.hosts";
/// Seconds between polls of an SSH host (see [`poll_interval`]).
const SET_POLL: &str = "remote.poll_seconds";

/// What follows a build on the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Nothing,
    Run,
    Debug,
}

struct Pending {
    ws: Arc<Workspace>,
    config: RunConfig,
    dir: PathBuf,
    language: &'static dyn Language,
    caught: Caught,
    after: After,
}

/// A row of the ports list.
#[derive(Clone, Debug)]
enum PortRow {
    Forward(ports::Forward),
    Listening(Listening),
    Note,
}

#[derive(Default)]
pub struct RemoteFeature {
    hosts: Vec<SavedHost>,
    config: Vec<ssh_config::SshHost>,
    list: Option<Handle<ListBox>>,
    info: Option<Handle<Label>>,
    bar: Option<iconbar::IconBar>,
    ports_list: Option<Handle<ListBox>>,
    ports_info: Option<Handle<Label>>,
    ports_bar: Option<iconbar::IconBar>,
    rows: Vec<PortRow>,
    listening: Vec<Listening>,
    forwards: Forwards,
    monitor: Option<Monitor>,
    /// The project of the workspace was opened in the IDE.
    opened: bool,
    /// A connection attempt or a container start is running.
    busy: bool,
    shown: String,
    /// The text of the info line last shown on the Remote page.
    shown_info: String,
    last_tick: Option<Instant>,
    reconnects_seen: u32,
    failure_shown: bool,
    pending: Option<Pending>,
    /// The folder a container workspace was opened from (for Reopen Locally).
    container_root: Option<PathBuf>,
    /// The engine command that stops the dev container the IDE works in, when the IDE leaves it.
    container_stop: Option<ContainerStop>,
}

/// An engine program and its arguments (`docker stop <name>`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct ContainerStop {
    program: String,
    args: Vec<String>,
}

impl IdeFeature for RemoteFeature {
    fn id(&self) -> &'static str {
        "remote"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "Show Remote &Hosts")
                .menu("&Tools/&Remote")
                .group(5),
            CommandSpec::new(SHOW_PORTS, "Show Forwarded &Ports")
                .menu("&Tools/&Remote")
                .group(5),
            CommandSpec::new(CONNECT, "&Connect to Host...")
                .menu("&Tools/&Remote")
                .group(10),
            CommandSpec::new(DISCONNECT, "&Disconnect")
                .menu("&Tools/&Remote")
                .group(10),
            CommandSpec::new(RECONNECT, "Reconnect &Now")
                .menu("&Tools/&Remote")
                .group(10),
            CommandSpec::new(REOPEN_CONTAINER, "&Reopen in Container")
                .menu("&Tools/&Remote")
                .group(20),
            CommandSpec::new(REBUILD_CONTAINER, "Rebuild and Reopen in Container")
                .menu("&Tools/&Remote")
                .group(20),
            CommandSpec::new(REOPEN_LOCAL, "Reopen Folder &Locally")
                .menu("&Tools/&Remote")
                .group(20),
            CommandSpec::new(TERMINAL, "Open a &Terminal on the Remote")
                .menu("&Tools/&Remote")
                .group(30),
            CommandSpec::new(TOOLCHAINS, "Remote Tool&chains...")
                .menu("&Tools/&Remote")
                .group(30),
            CommandSpec::new(KEYS, "SSH &Keys and Agent...")
                .menu("&Tools/&Remote")
                .group(30),
            CommandSpec::new(ADD_HOST, "&Add Host...")
                .menu("&Tools/&Remote")
                .group(40),
            CommandSpec::new(EDIT_HOST, "&Edit Host..."),
            CommandSpec::new(REMOVE_HOST, "&Remove Host"),
            CommandSpec::new(IMPORT, "&Import Hosts from ~/.ssh/config")
                .menu("&Tools/&Remote")
                .group(40),
            CommandSpec::new(BUILD, "Remote: Build on the Remote"),
            CommandSpec::new(RUN, "Remote: Build and Run on the Remote"),
            CommandSpec::new(DEBUG, "Remote: Build and Debug on the Remote"),
            CommandSpec::new(DETECT_PORTS, "Remote: Detect Listening Ports"),
            CommandSpec::new(FORWARD_PORT, "Remote: Forward a Port..."),
            CommandSpec::new(STOP_FORWARD, "Remote: Stop Forwarding the Selected Port"),
            CommandSpec::new(OPEN_PORT, "Remote: Open the Selected Port in the Browser"),
            CommandSpec::new(SHOW_CONFLICTS, "Remote: Show Sync Conflicts..."),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![
            PageSpec {
                id: PAGE,
                caption: "Remote",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PORTS_PAGE,
                caption: "Ports",
                place: PagePlace::Bottom,
            },
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 130,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.load_hosts(ide);
        self.config = ssh_config::load();
        let me = ide.component_id();
        if let Some(sheet) = ide.page(PAGE) {
            let bar = app.create_control::<Panel>(Some(me), sheet.id());
            {
                let p = &mut app[bar];
                p.ctl.set_bounds(0, 0, 800, 28);
                p.ctl.set_align(Align::Top);
                p.bevel_outer = BevelKind::None;
            }
            let tbar = iconbar::icon_bar(
                app,
                me,
                bar.id(),
                "Rm",
                vec![
                    tool("connect", "plug", "Connect", "Enter", "connect to the selected host and open a folder on it").cmd(CONNECT),
                    tool("disconnect", "unplug", "Disconnect", "", "close the remote workspace and stop its servers").cmd(DISCONNECT),
                    tool("reconnect", "refresh-cw", "Reconnect", "", "try the connection again now").cmd(RECONNECT),
                    iconbar::SEP,
                    tool("add", "plus", "Add Host", "", "save a new SSH host").cmd(ADD_HOST),
                    tool("edit", "pencil", "Edit Host", "", "change the selected host's user, port, key or jump host").cmd(EDIT_HOST),
                    tool("remove", "trash", "Remove Host", "", "forget the selected saved host").cmd(REMOVE_HOST),
                    tool("import", "import", "Import ~/.ssh/config", "", "add the hosts named in your ssh config").cmd(IMPORT),
                    iconbar::SEP,
                    tool("container", "container", "Reopen in Container", "", "start the project's dev container (.devcontainer/devcontainer.json) and work inside it").cmd(REOPEN_CONTAINER),
                    tool("local", "house", "Reopen Locally", "", "leave the container or remote and work on the local folder").cmd(REOPEN_LOCAL),
                    iconbar::SEP,
                    tool("terminal", "square-terminal", "Terminal", "", "open a shell on the remote").cmd(TERMINAL),
                    tool("toolchains", "server", "Remote Toolchains", "", "what the remote has: cargo, rust-analyzer, zls, gdb...").cmd(TOOLCHAINS),
                    tool("keys", "key-round", "SSH Keys", "", "the key agent and your keys").cmd(KEYS),
                ],
            );
            tbar.place(app, Rect::bounds(2, 0, tbar.width, 28));
            let info = app.create_control::<Label>(Some(me), bar.id());
            app[info].set_caption("Not connected.");
            app[info].ctl.set_position(tbar.width + 14, 7);
            self.info = Some(info);
            self.bar = Some(tbar);
            let list = app.create_control::<ListBox>(Some(me), sheet.id());
            app[list].ctl.set_align(Align::Client);
            app[list].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.execute(app, IdeCommand::Ext(ExtCommand(CONNECT)))
                    });
                });
            });
            self.list = Some(list);
        }
        if let Some(sheet) = ide.page(PORTS_PAGE) {
            let bar = app.create_control::<Panel>(Some(me), sheet.id());
            {
                let p = &mut app[bar];
                p.ctl.set_bounds(0, 0, 800, 28);
                p.ctl.set_align(Align::Top);
                p.bevel_outer = BevelKind::None;
            }
            let tbar = iconbar::icon_bar(
                app,
                me,
                bar.id(),
                "Rp",
                vec![
                    tool(
                        "detect",
                        "radio",
                        "Detect Ports",
                        "",
                        "list the ports the remote is listening on",
                    )
                    .cmd(DETECT_PORTS),
                    tool(
                        "forward",
                        "cable",
                        "Forward",
                        "",
                        "forward a remote port to localhost",
                    )
                    .cmd(FORWARD_PORT),
                    tool(
                        "stop",
                        "unplug",
                        "Stop Forwarding",
                        "",
                        "stop forwarding the selected port",
                    )
                    .cmd(STOP_FORWARD),
                    tool(
                        "open",
                        "external-link",
                        "Open in Browser",
                        "",
                        "open http://localhost:<port> of the selected forward",
                    )
                    .cmd(OPEN_PORT),
                ],
            );
            tbar.place(app, Rect::bounds(2, 0, tbar.width, 28));
            let info = app.create_control::<Label>(Some(me), bar.id());
            app[info].set_caption("Connect to a host to forward its ports.");
            app[info].ctl.set_position(tbar.width + 14, 7);
            self.ports_info = Some(info);
            self.ports_bar = Some(tbar);
            let list = app.create_control::<ListBox>(Some(me), sheet.id());
            app[list].ctl.set_align(Align::Client);
            self.ports_list = Some(list);
        }
        self.refresh(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                self.refresh(ide, app);
                ide.show_page(app, PAGE);
            }
            SHOW_PORTS => {
                self.refresh_ports(app);
                ide.show_page(app, PORTS_PAGE);
            }
            CONNECT => self.connect_selected(ide, app),
            DISCONNECT => self.disconnect(ide, app, "Disconnected."),
            RECONNECT => match &self.monitor {
                Some(m) => {
                    m.kick();
                    ide.set_status(app, "Reconnecting...");
                }
                None => ide.set_status(app, "Not connected: choose a host and Connect."),
            },
            ADD_HOST => self.add_host(ide, app),
            EDIT_HOST => self.edit_host(ide, app),
            REMOVE_HOST => self.remove_host(ide, app),
            IMPORT => self.import_config(ide, app),
            REOPEN_CONTAINER => self.reopen_in_container(ide, app, false),
            REBUILD_CONTAINER => self.reopen_in_container(ide, app, true),
            REOPEN_LOCAL => self.reopen_locally(ide, app),
            TERMINAL => self.open_terminal(ide, app),
            TOOLCHAINS => self.show_toolchains(ide, app),
            KEYS => self.show_keys(ide, app),
            BUILD => self.build(ide, app, After::Nothing),
            RUN => self.build(ide, app, After::Run),
            DEBUG => self.build(ide, app, After::Debug),
            DETECT_PORTS => self.detect_ports(ide, app),
            FORWARD_PORT => self.forward_port(ide, app),
            STOP_FORWARD => self.stop_forward(ide, app),
            OPEN_PORT => self.open_port(ide, app),
            SHOW_CONFLICTS => self.show_conflicts(ide, app),
            _ => {}
        }
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.refresh(ide, app);
        ide.show_page(app, PAGE);
        if self.conflict_paths().is_some_and(|c| !c.is_empty()) {
            self.show_conflicts(ide, app);
        }
    }

    /// F9 and Compile go to the target while a workspace is connected.
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        let after = match cmd {
            IdeCommand::RunApp => After::Run,
            IdeCommand::Compile => After::Nothing,
            _ => return false,
        };
        let Some(root) = ide.project_root.clone() else {
            return false;
        };
        if workspace::for_path(&root).is_none() {
            return false;
        }
        self.build(ide, app, after);
        true
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .last_tick
            .is_some_and(|t| t.elapsed().as_millis() < 500)
        {
            return;
        }
        self.last_tick = Some(Instant::now());
        self.tick(ide, app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::BuildFinished { success } => self.build_finished(ide, app, *success),
            // A save reaches the target at once, not at the next poll.
            IdeEvent::FileSaved(p) if workspace::for_path(p).is_some() => {
                if let Some(m) = &self.monitor {
                    m.kick();
                }
            }
            IdeEvent::SettingsFileAttached | IdeEvent::SettingsChanged => {
                self.load_hosts(ide);
                self.refresh(ide, app);
            }
            IdeEvent::Shutdown => self.shutdown(),
            _ => {}
        }
    }
}

impl RemoteFeature {
    /// The IDE exits: forwards, transfers and the shared connection end.
    fn shutdown(&mut self) {
        self.forwards.clear();
        // Dropping the monitor stops its transfers (their children are killed).
        self.monitor = None;
        // The shared connection would otherwise stay for ten minutes.
        if let Some(ws) = workspace::active() {
            close_control(&ws, true);
        }
        self.stop_container(Some(STOP_WAIT));
    }

    /// Stops the dev container the IDE leaves (`shutdownAction`, VS Code's default).  With
    /// `wait` (the IDE exits) it waits at most that long; an engine still stopping then
    /// finishes after the IDE has gone, in a process group of its own, so that what ends the
    /// IDE's group (a closed terminal, the end of the session) does not end it.
    fn stop_container(&mut self, wait: Option<Duration>) {
        let Some(s) = self.container_stop.take() else {
            return;
        };
        let mut cmd = std::process::Command::new(&s.program);
        cmd.args(&s.args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        crate::workflow::hide_console(&mut cmd);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let Ok(mut child) = cmd.spawn() else {
            return;
        };
        let end = wait.map(|w| Instant::now() + w);
        while end.is_some_and(|e| Instant::now() < e) {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Reaped while the IDE runs on (Reopen Folder Locally).
        std::thread::spawn(move || child.wait());
    }
}

/// How long the IDE's exit waits for its dev container to stop (`docker stop` gives the
/// container 10 s before it kills it).
const STOP_WAIT: Duration = Duration::from_secs(5);

// ---- pure helpers (tested below) ------------------------------------------------------------

/// The script that resolves a folder the person typed (`~`, `~/src`, absolute) to an
/// absolute path on the target, or fails with a message.
pub fn resolve_script(folder: &str) -> String {
    format!(
        r#"d={q}; case "$d" in "~") d="$HOME";; "~/"*) d="$HOME/${{d#\~/}}";; esac; cd "$d" 2>/dev/null || {{ echo "remote folder not found: $d" >&2; exit 4; }}; pwd"#,
        q = crate::remote::wsl::sh_quote(folder.trim())
    )
}

/// A starting `devcontainer.json` for a project of `language`.
/// Applies the text typed for `field` of the Edit Host dialog (0 name, 1 host, 3 port) to `h`;
/// bad input leaves the old value and says why (REMOTE-31).
pub fn apply_host_edit(
    h: &mut hosts::SavedHost,
    others: &[String],
    field: usize,
    text: &str,
) -> Result<(), String> {
    let t = text.trim();
    match field {
        0 if t.is_empty() => Ok(()),
        0 if others.iter().any(|o| o == t) => Err(format!("A host named {t} exists already.")),
        0 => {
            h.name = t.to_string();
            Ok(())
        }
        1 if t.is_empty() => Ok(()),
        1 if t.contains(char::is_whitespace) || t.starts_with('-') => {
            Err("That is not a valid host (no spaces, no leading dash).".into())
        }
        1 => {
            h.host = t.to_string();
            Ok(())
        }
        3 if t.is_empty() => {
            h.port = None;
            Ok(())
        }
        3 => match t.parse::<u16>() {
            Ok(p) if p > 0 => {
                h.port = Some(p);
                Ok(())
            }
            _ => Err("That is not a port number (1-65535).".into()),
        },
        _ => Ok(()),
    }
}

pub fn devcontainer_template(language: &str, name: &str) -> String {
    let (image, ports, post) = match language {
        "nim" => (
            "mcr.microsoft.com/devcontainers/base:bookworm",
            "[]",
            "curl https://nim-lang.org/choosenim/init.sh -sSf | sh -s -- -y && ~/.nimble/bin/nimble install -y nimlangserver",
        ),
        "zig" => (
            "mcr.microsoft.com/devcontainers/base:bookworm",
            "[]",
            "echo 'Install Zig and zls: see https://ziglang.org/download/'",
        ),
        _ => (
            "mcr.microsoft.com/devcontainers/rust:1-bookworm",
            "[]",
            "rustup component add rust-analyzer && cargo fetch",
        ),
    };
    // The name is a folder name: quoted and escaped as JSON (REMOTE-29).
    let name = serde_json::to_string(name).unwrap_or_else(|_| "\"project\"".into());
    format!(
        "{{\n  // Opened by Final Forge: Tools > Remote > Reopen in Container.\n  \"name\": {name},\n  \"image\": \"{image}\",\n  \"forwardPorts\": {ports},\n  \"remoteUser\": \"vscode\",\n  \"capAdd\": [\"SYS_PTRACE\"],\n  \"securityOpt\": [\"seccomp=unconfined\"],\n  \"postCreateCommand\": \"{post}\"\n}}\n"
    )
}

/// One step of starting a dev container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub label: String,
    pub args: Vec<String>,
}

/// The engine commands that bring the container up: build the image when
/// the configuration builds one, then run a new container, start a stopped
/// one, or nothing for a running one.  `existing` is `None` when there is
/// no container yet, else whether it is running.
pub fn container_steps(
    dc: &DevContainer,
    engine: Engine,
    config_dir: &Path,
    root: &Path,
    existing: Option<bool>,
    rebuild: bool,
) -> Vec<Step> {
    let mut steps = Vec::new();
    let name = dc.container_name(root);
    let existing = if rebuild {
        if existing.is_some() {
            steps.push(Step {
                label: "Removing the old container".into(),
                args: vec!["rm".into(), "-f".into(), name.clone()],
            });
        }
        None
    } else {
        existing
    };
    if existing.is_none() {
        if let Some(b) = dc.build_args(config_dir, root) {
            steps.push(Step {
                label: "Building the image".into(),
                args: b,
            });
        } else if let Some(image) = &dc.image {
            steps.push(Step {
                label: format!("Pulling {image}"),
                args: vec!["pull".into(), image.clone()],
            });
        }
        steps.push(Step {
            label: "Starting the container".into(),
            args: dc.run_args(engine, root),
        });
    } else if existing == Some(false) {
        steps.push(Step {
            label: "Starting the container".into(),
            args: vec!["start".into(), name],
        });
    }
    steps
}

/// The line under the Remote tool bar when nothing is connected: what is
/// missing on this computer, so the first attempt is not a surprise.
pub fn first_run_notes(has_ssh: bool, has_engine: bool) -> String {
    let mut s = String::from("Not connected.");
    if !has_ssh {
        s.push_str(" The OpenSSH client (ssh) was not found: SSH hosts need it (SSH Keys has the install steps).");
    }
    if !has_engine {
        s.push_str(" Docker or Podman was not found: Reopen in Container needs one.");
    }
    s
}

/// Whether the local program that carries a transport is installed.
fn tool_available(t: &Transport) -> bool {
    match t {
        Transport::Wsl(_) => crate::remote::wsl::wsl_exe().is_some(),
        Transport::Local => true,
        other => crate::lang::find_on_path(&other.local_program()).is_some(),
    }
}

/// Runs `program args`, sending each line of its output to `emit`; the
/// output's tail on failure.
fn run_streaming(
    program: &str,
    args: &[String],
    emit: &(dyn Fn(String) + Send + Sync),
) -> Result<(), (Failure, String)> {
    use std::io::{BufRead, BufReader};
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    crate::workflow::hide_console(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| (transport::spawn_failure(&e, program), String::new()))?;
    let tail = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    std::thread::scope(|s| {
        for stream in [
            child
                .stdout
                .take()
                .map(|x| Box::new(x) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|x| Box::new(x) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let tail = tail.clone();
            s.spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    emit(line.clone());
                    let mut t = tail.lock().unwrap_or_else(|e| e.into_inner());
                    t.push(line);
                    if t.len() > 30 {
                        t.remove(0);
                    }
                }
            });
        }
    });
    let status = child
        .wait()
        .map_err(|e| (Failure::Other(e.to_string()), String::new()))?;
    if status.success() {
        return Ok(());
    }
    let text = tail.lock().unwrap_or_else(|e| e.into_inner()).join("\n");
    Err((transport::classify(&text), text))
}

/// Seconds between polls of an SSH host.  Without a shared connection
/// (Windows: its OpenSSH has no ControlMaster) every poll is a full login,
/// so the default is 15 s instead of 3 s; saves still sync at once.
/// `setting` (`remote.poll_seconds`) overrides it, at least 2 s.
pub fn poll_interval(shared_connection: bool, setting: Option<u64>) -> Duration {
    let default = if shared_connection { 3 } else { 15 };
    Duration::from_secs(setting.unwrap_or(default).max(2))
}

/// Closes the shared ssh connection of `ws` (`ssh -O exit`).  A worker unless
/// `wait`, which waits at most 2 s (shutdown).
fn close_control(ws: &Workspace, wait: bool) {
    let Transport::Ssh(t) = &ws.transport else {
        return;
    };
    if t.control_dir.is_none() {
        return;
    }
    let mut a = t.option_args(false);
    a.extend(["-O".into(), "exit".into(), "--".into(), t.destination()]);
    let run = move |secs| {
        let _ = transport::run_local(
            &PathBuf::from("ssh"),
            &a,
            None,
            Duration::from_secs(secs),
            "ssh",
        );
    };
    if wait {
        run(2);
    } else {
        std::thread::spawn(move || run(5));
    }
}

// ---- the feature ----------------------------------------------------------------------------

impl RemoteFeature {
    fn load_hosts(&mut self, ide: &Ide) {
        self.hosts = ide
            .feature_setting(SET_HOSTS)
            .map(hosts::from_json)
            .unwrap_or_default();
    }

    fn save_hosts(&mut self, ide: &mut Ide, app: &mut App) {
        ide.set_feature_setting(app, SET_HOSTS, hosts::to_json(&self.hosts));
    }

    fn selected_host(&self, app: &App) -> Option<usize> {
        let i = usize::try_from(app[self.list?].item_index()).ok()?;
        (i < self.hosts.len()).then_some(i)
    }

    /// The hosts list, the status line and the buttons.
    fn refresh(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some(list) = self.list else { return };
        let selected = app[list].item_index();
        let active = workspace::active();
        let rows: Vec<String> = self
            .hosts
            .iter()
            .map(|h| {
                let mark = if active
                    .as_ref()
                    .is_some_and(|w| w.transport.id() == h.transport().id() || w.name == h.name)
                {
                    "    \u{25CF} connected"
                } else {
                    ""
                };
                format!("{}{mark}", h.summary(&self.config))
            })
            .collect();
        let lb = &mut app[list];
        lb.items_mut().clear();
        if rows.is_empty() {
            lb.items_mut().add("No hosts yet: Add Host, or Import ~/.ssh/config (the buttons above). Reopen in Container needs none.");
        }
        for r in rows {
            lb.items_mut().add(r);
        }
        if selected >= 0 && (selected as usize) < self.hosts.len() {
            lb.set_item_index(selected);
        }
        let connected = active.is_some();
        if !connected {
            let notes = first_run_notes(
                crate::lang::find_on_path("ssh").is_some(),
                Engine::detect().is_some(),
            );
            self.set_info(app, &notes);
        }
        if let Some(bar) = &self.bar {
            bar.set_enabled(app, "disconnect", connected);
            bar.set_enabled(app, "reconnect", connected);
            bar.set_enabled(app, "local", connected);
            bar.set_enabled(app, "terminal", connected);
            bar.set_enabled(app, "toolchains", connected);
        }
        self.refresh_ports(app);
    }

    fn refresh_ports(&mut self, app: &mut App) {
        let Some(list) = self.ports_list else { return };
        let forwards = self.forwards.list();
        self.rows.clear();
        let mut lines: Vec<String> = Vec::new();
        for f in forwards {
            lines.push(format!("\u{2192} {}", f.text()));
            self.rows.push(PortRow::Forward(f));
        }
        let forwarded: Vec<u16> = self.forwards.list().iter().map(|f| f.remote).collect();
        for l in self
            .listening
            .iter()
            .filter(|l| !forwarded.contains(&l.port))
        {
            lines.push(format!(
                "   {} {}  ({}{})",
                crate::l10n::tr("listening on the remote:"),
                l.port,
                l.address,
                if l.process.is_empty() {
                    String::new()
                } else {
                    format!(", {}", l.process)
                }
            ));
            self.rows.push(PortRow::Listening(l.clone()));
        }
        if lines.is_empty() {
            lines.push(if workspace::active().is_some() { crate::l10n::tr("No forwards. Detect Ports lists what the remote listens on; Forward makes one.") } else { crate::l10n::tr("Connect to a host first.") });
            self.rows.push(PortRow::Note);
        }
        let lb = &mut app[list];
        lb.items_mut().clear();
        for l in lines {
            lb.items_mut().add(l);
        }
    }

    fn set_info(&mut self, app: &mut App, text: &str) {
        if let Some(l) = self.info {
            app[l].set_caption(text);
        }
    }

    /// The periodic look: status bar, health, a project to open, reconnects.
    fn tick(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ws) = workspace::active() else {
            self.set_idle_status(ide, app);
            return;
        };
        let Some(health) = self.monitor.as_ref().map(Monitor::health) else {
            return;
        };
        let mut text = health.text(&ws.label());
        let mut notes: Vec<String> = Vec::new();
        if let Some(m) = &self.monitor {
            let s = m.shared.lock().unwrap_or_else(|e| e.into_inner());
            let n = s.conflicts.len();
            if n > 0 {
                text.push_str(&format!(
                    "  ({n} conflict{}: changed on both sides, left alone; click for details)",
                    if n == 1 { "" } else { "s" }
                ));
            }
            if let Some(e) = &s.sync_error {
                let e: String = e.chars().take(80).collect();
                text.push_str(&format!(" (sync problem: {e})"));
            }
            notes.extend(s.warnings.iter().cloned());
            if let Some(r) = &s.last {
                let first = |v: &[String]| v.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                if !r.too_large.is_empty() {
                    notes.push(format!(
                        "{} files over 5 MB are not mirrored: {}...",
                        r.too_large.len(),
                        first(&r.too_large)
                    ));
                }
                if !r.unsupported.is_empty() {
                    notes.push(format!(
                        "{} remote files cannot exist on Windows and are not mirrored: {}...",
                        r.unsupported.len(),
                        first(&r.unsupported)
                    ));
                }
            }
        }
        let info = if notes.is_empty() {
            text.clone()
        } else {
            format!("{text}   {}", notes.join("  "))
        };
        if text != self.shown {
            ide.set_status_item(app, STATUS, text.clone());
            self.shown = text;
        }
        if info != self.shown_info {
            self.set_info(app, &info);
            self.shown_info = info;
        }
        match &health {
            Health::Connected if !self.opened => {
                let rounds = self.monitor.as_ref().map_or(0, |m| {
                    m.shared.lock().unwrap_or_else(|e| e.into_inner()).rounds
                });
                if rounds >= 1 {
                    self.opened = true;
                    self.open_workspace_project(ide, app, &ws);
                }
            }
            Health::Failed { reason, help } if !self.failure_shown => {
                self.failure_shown = true;
                let (reason, help) = (reason.clone(), help.clone());
                app.message_dlg(
                    "Remote connection",
                    &format!("{reason}\n\n{help}"),
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                self.disconnect(ide, app, &format!("Disconnected: {reason}"));
                return;
            }
            _ => {}
        }
        if let Some(m) = &self.monitor {
            let reconnects = m
                .shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reconnects;
            if reconnects != self.reconnects_seen {
                self.reconnects_seen = reconnects;
                self.on_reconnected(ide, app, &ws);
            }
        }
        for ev in self.forwards.poll_start() {
            match ev {
                ports::StartEvent::Ready(f) => ide.set_status(
                    app,
                    format!("localhost:{} now reaches port {}.", f.local, f.remote),
                ),
                ports::StartEvent::Failed(f, why) => {
                    ide.set_status(app, format!("Could not forward port {}: {why}", f.remote))
                }
            }
            self.refresh_ports(app);
        }
        for dead in self.forwards.reap() {
            ide.set_status(
                app,
                format!(
                    "The forward of port {} ended; Forward starts it again.",
                    dead.remote
                ),
            );
            self.refresh_ports(app);
        }
    }

    fn set_idle_status(&mut self, ide: &mut Ide, app: &mut App) {
        let text = "Remote: local".to_string();
        if self.shown != text {
            ide.set_status_item(app, STATUS, text.clone());
            self.shown = text;
        }
    }

    fn on_reconnected(&mut self, ide: &mut Ide, app: &mut App, ws: &Arc<Workspace>) {
        ide.set_status(app, format!("Reconnected to {}.", ws.label()));
        // The language server died with the link: start it again.
        ide.project_changed(app);
    }

    fn open_workspace_project(&mut self, ide: &mut Ide, app: &mut App, ws: &Arc<Workspace>) {
        let dir = ws.local_root.clone();
        let opened = if crate::lang::of_project(&dir).is_some() {
            ide.open_project_dir(app, &dir)
        } else {
            ide.set_project_root(app, Some(dir.clone()));
            true
        };
        if opened {
            ide.set_status(app, format!("Opened {} on {}.", ws.remote_root, ws.label()));
        }
        ide.show_page(app, PAGE);
        self.refresh(ide, app);
    }

    // ---- hosts ------------------------------------------------------------------------------

    fn add_host(&mut self, ide: &mut Ide, app: &mut App) {
        if self.config.is_empty() {
            self.config = ssh_config::load();
        }
        let hint = if self.config.is_empty() {
            ""
        } else {
            "\n(An alias from ~/.ssh/config keeps its settings from that file.)"
        };
        let Some(text) = crate::designer::ide::code::input_dialog(
            app,
            "Add Host",
            &format!("Host as user@host or user@host:port{hint}"),
            "",
        ) else {
            return;
        };
        let (user, host, port) = hosts::parse_destination(&text);
        if host.is_empty() {
            return;
        }
        let name = host.clone();
        if self.hosts.iter().any(|h| h.name == name) {
            ide.set_status(app, format!("{name} is saved already."));
            return;
        }
        let mut h = SavedHost::ssh(&name, &host);
        h.user = user;
        h.port = port;
        self.hosts.push(h);
        self.save_hosts(ide, app);
        self.refresh(ide, app);
        ide.set_status(app, format!("Saved {name}. Connect opens a folder on it."));
    }

    fn edit_host(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(i) = self.selected_host(app) else {
            ide.set_status(app, "Select a host in the Remote list first.");
            return;
        };
        let h = self.hosts[i].clone();
        let fields = vec![
            format!("Name    {}", h.name),
            format!("Host    {}", h.host),
            format!("User    {}", h.user.clone().unwrap_or_default()),
            format!(
                "Port    {}",
                h.port.map(|p| p.to_string()).unwrap_or_default()
            ),
            format!(
                "Identity file    {}",
                h.identity.clone().unwrap_or_default()
            ),
            format!(
                "Jump host (ProxyJump)    {}",
                h.jump.clone().unwrap_or_default()
            ),
            format!("Folder    {}", h.folder),
        ];
        let Some(field) =
            quick_pick_dialog(app, "Edit Host", "Choose what to change", fields, false)
        else {
            return;
        };
        let ask = |app: &mut App, what: &str, cur: &str| {
            crate::designer::ide::code::input_dialog(app, "Edit Host", what, cur)
        };
        let others: Vec<String> = self
            .hosts
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, o)| o.name.clone())
            .collect();
        let h = &mut self.hosts[i];
        let none_if_empty = |s: String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
        match field {
            0 => {
                if let Some(v) = ask(app, "Name shown in the list:", &h.name)
                    && let Err(e) = apply_host_edit(h, &others, 0, &v)
                {
                    ide.set_status(app, e);
                }
            }
            1 => {
                if let Some(v) = ask(app, "Host name, address or ssh config alias:", &h.host)
                    && let Err(e) = apply_host_edit(h, &others, 1, &v)
                {
                    ide.set_status(app, e);
                }
            }
            2 => {
                if let Some(v) = ask(
                    app,
                    "User (empty: from ssh config or your own name):",
                    h.user.as_deref().unwrap_or(""),
                ) {
                    h.user = none_if_empty(v);
                }
            }
            3 => {
                if let Some(v) = ask(
                    app,
                    "Port (empty: 22 or from ssh config):",
                    &h.port.map(|p| p.to_string()).unwrap_or_default(),
                ) && let Err(e) = apply_host_edit(h, &others, 3, &v)
                {
                    ide.set_status(app, e);
                }
            }
            4 => {
                if let Some(v) = ask(
                    app,
                    "Identity file (a private key; empty: ssh's defaults and the agent):",
                    h.identity.as_deref().unwrap_or(""),
                ) {
                    h.identity = none_if_empty(v);
                }
            }
            5 => {
                if let Some(v) = ask(
                    app,
                    "Jump host (user@bastion[:port]; empty: none):",
                    h.jump.as_deref().unwrap_or(""),
                ) {
                    h.jump = none_if_empty(v);
                }
            }
            6 => {
                if let Some(v) = ask(app, "Folder opened by default on the host:", &h.folder) {
                    h.folder = v.trim().to_string();
                }
            }
            _ => {}
        }
        self.save_hosts(ide, app);
        self.refresh(ide, app);
    }

    fn remove_host(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(i) = self.selected_host(app) else {
            ide.set_status(app, "Select a host in the Remote list first.");
            return;
        };
        let name = self.hosts[i].name.clone();
        let r = app.message_dlg(
            "Remove Host",
            &format!("Forget the saved host {name}?\n(~/.ssh/config is not changed.)"),
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r != ModalResult::Yes {
            return;
        }
        self.hosts.remove(i);
        self.save_hosts(ide, app);
        self.refresh(ide, app);
    }

    fn import_config(&mut self, ide: &mut Ide, app: &mut App) {
        self.config = ssh_config::load();
        let mut added = hosts::import_config(&mut self.hosts, &self.config);
        if let Some(d) = crate::remote::wsl::distros_known() {
            added += hosts::import_distros(&mut self.hosts, &d);
        } else if crate::remote::wsl::wsl_exe().is_some() {
            // `wsl -l` can wait seconds for a distribution to start: a worker lists them.
            let (sender, me) = (app.sender(), ide.component_id());
            std::thread::spawn(move || {
                let found = crate::remote::wsl::distros();
                sender.queue(move |app| {
                    with_feature::<RemoteFeature, _>(app, me, |f, ide, app| {
                        f.add_distros(ide, app, found)
                    });
                });
            });
        }
        self.save_hosts(ide, app);
        self.refresh(ide, app);
        if self.config.is_empty() {
            let dir = ssh_config::ssh_dir()
                .map(|d| d.join("config").display().to_string())
                .unwrap_or_else(|| "~/.ssh/config".into());
            ide.set_status(
                app,
                format!("No hosts found in {dir}. Add Host saves one by hand."),
            );
        } else {
            ide.set_status(
                app,
                format!(
                    "Imported {added} host{} from ~/.ssh/config.",
                    if added == 1 { "" } else { "s" }
                ),
            );
        }
    }

    fn add_distros(&mut self, ide: &mut Ide, app: &mut App, found: Vec<String>) {
        let n = hosts::import_distros(&mut self.hosts, &found);
        if n > 0 {
            self.save_hosts(ide, app);
            self.refresh(ide, app);
            ide.set_status(
                app,
                format!(
                    "Added {n} WSL distribution{}.",
                    if n == 1 { "" } else { "s" }
                ),
            );
        }
    }

    // ---- connecting ---------------------------------------------------------------------------

    fn connect_selected(&mut self, ide: &mut Ide, app: &mut App) {
        // WSL distributions are offered even before they are saved.
        if self.hosts.is_empty() {
            self.import_config(ide, app);
        }
        let Some(i) = self
            .selected_host(app)
            .or_else(|| (self.hosts.len() == 1).then_some(0))
        else {
            ide.set_status(app, "Select a host in the Remote list, then Connect.");
            ide.show_page(app, PAGE);
            return;
        };
        let host = self.hosts[i].clone();
        self.connect(ide, app, host, None);
    }

    fn connect(&mut self, ide: &mut Ide, app: &mut App, host: SavedHost, folder: Option<String>) {
        if self.busy {
            ide.set_status(app, "A connection is being made; wait for it.");
            return;
        }
        let t = host.transport();
        if !tool_available(&t) {
            let tool = t.local_program();
            app.message_dlg(
                &format!("{} is missing", tool),
                &transport::missing_tool_help(&tool),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        if host.kind == HostKind::Wsl && !cfg!(windows) {
            ide.set_status(app, "WSL workspaces exist on Windows only.");
            return;
        }
        let folder = match folder {
            Some(f) => f,
            None => {
                let default = if host.folder.is_empty() {
                    "~".to_string()
                } else {
                    host.folder.clone()
                };
                let Some(f) = crate::designer::ide::code::input_dialog(
                    app,
                    "Open Remote Folder",
                    &format!(
                        "Folder on {} (absolute, or ~ for the home folder):",
                        host.name
                    ),
                    &default,
                ) else {
                    return;
                };
                f
            }
        };
        if self.monitor.is_some() {
            self.disconnect(ide, app, "Switching hosts.");
        }
        self.busy = true;
        ide.set_status(app, format!("Connecting to {}...", host.name));
        let (sender, me) = (app.sender(), ide.component_id());
        let transport = self.with_control(t);
        let script = resolve_script(&folder);
        let (h2, folder2) = (host.clone(), folder.clone());
        std::thread::spawn(move || {
            let result = transport
                .run(None, &script, None, Duration::from_secs(40))
                .and_then(|o| {
                    if o.ok {
                        Ok(o.text().trim().to_string())
                    } else {
                        Err(transport::classify_output(&transport, &o))
                    }
                });
            sender.queue(move |app| {
                with_feature::<RemoteFeature, _>(app, me, |f, ide, app| {
                    f.connected(ide, app, h2, folder2, transport, result)
                });
            });
        });
    }

    /// The ssh transport with a shared-connection socket folder (OpenSSH
    /// on Unix keeps one connection for all of a session's commands).
    fn with_control(&self, t: Transport) -> Transport {
        match t {
            Transport::Ssh(mut s) if cfg!(unix) && s.control_dir.is_none() => {
                let dir = workspace::cache_dir().join("ssh");
                if std::fs::create_dir_all(&dir).is_ok() {
                    s.control_dir = Some(dir.to_string_lossy().into_owned());
                }
                Transport::Ssh(s)
            }
            other => other,
        }
    }

    fn connected(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        host: SavedHost,
        folder: String,
        t: Transport,
        result: Result<String, Failure>,
    ) {
        self.busy = false;
        let root = match result {
            Ok(r) if r.starts_with('/') => r,
            Ok(other) => {
                app.message_dlg(
                    "Connect",
                    &format!("{} answered with something unexpected:\n{other}", host.name),
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                return;
            }
            Err(Failure::HostKeyUnknown) => {
                self.ask_trust(ide, app, host, folder);
                return;
            }
            Err(f) => {
                ide.set_status(app, format!("{}: {}", host.name, f.title()));
                app.message_dlg(
                    &format!("Could not connect to {}", host.name),
                    &f.help(&host.name),
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                return;
            }
        };
        // Remember the folder for next time.
        if let Some(h) = self.hosts.iter_mut().find(|h| h.name == host.name) {
            h.folder = folder;
        }
        self.save_hosts(ide, app);
        let ws = match &t {
            Transport::Wsl(d) => {
                let local = crate::remote::wsl::to_windows(&root, d);
                Workspace::shared(&host.name, t.clone(), &root, &local)
            }
            _ => Workspace::mirrored(&host.name, t.clone(), &root),
        };
        let interval = match &t {
            Transport::Ssh(s) => poll_interval(
                s.control_dir.is_some(),
                ide.feature_setting(SET_POLL)
                    .and_then(|v| v.trim().parse().ok()),
            ),
            _ => Duration::from_secs(3),
        };
        self.start_workspace(ide, app, ws, interval);
        ide.set_status(
            app,
            if t.kind() == "ssh" {
                format!(
                    "Connected to {}. Copying {root} for the first time...",
                    host.name
                )
            } else {
                format!("Connected to {}.", host.name)
            },
        );
    }

    fn start_workspace(&mut self, ide: &mut Ide, app: &mut App, ws: Workspace, interval: Duration) {
        workspace::set_active(Some(ws));
        let Some(ws) = workspace::active() else {
            return;
        };
        self.monitor = Some(Monitor::start(ws, interval));
        self.opened = false;
        self.failure_shown = false;
        self.reconnects_seen = 0;
        self.shown.clear();
        self.refresh(ide, app);
    }

    /// An unknown host key: show the fingerprints and ask.  A yes saves the
    /// scanned keys in `known_hosts` and connects normally, so the key the
    /// person saw is the only one the connection accepts.
    fn ask_trust(&mut self, ide: &mut Ide, app: &mut App, host: SavedHost, folder: String) {
        let Transport::Ssh(target) = host.transport() else {
            return;
        };
        let proxied = target.jump.as_deref().is_some_and(|j| !j.is_empty())
            || self.config.iter().any(|c| {
                (c.alias == target.host || c.address() == target.host)
                    && (c.proxy_jump.is_some() || c.proxy_command.is_some())
            });
        if proxied {
            // ssh-keyscan would talk to a different machine than ssh does.
            let text = format!(
                "{} is not in your known_hosts yet.\n\nThe host is reached through a jump host, so its fingerprint cannot be shown first; the key ssh receives will be saved.\nTrust this host and connect?",
                host.name
            );
            let r = app.message_dlg(
                "Unknown host key",
                &text,
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r == ModalResult::Yes {
                // Only this connection accepts the new key (never saved with the host).
                let mut h = host.clone();
                h.trusted = true;
                self.connect(ide, app, h, Some(folder));
            }
            return;
        }
        self.busy = true;
        ide.set_status(app, format!("Reading the host key of {}...", host.name));
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let scanned = hostkey::scan(&target);
            sender.queue(move |app| {
                with_feature::<RemoteFeature, _>(app, me, |f, ide, app| {
                    f.busy = false;
                    match scanned {
                        Ok((lines, p)) if !p.is_empty() => {
                            let text = format!("{} is not in your known_hosts yet.\n\nIts key fingerprints:\n    {}\n\nCompare them with what the host's administrator gave you (or `ssh-keygen -lf /etc/ssh/ssh_host_*_key.pub` on the host).\nTrust this host and connect?", host.name, p.join("\n    "));
                            let r = app.message_dlg("Unknown host key", &text, MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
                            if r == ModalResult::Yes {
                                match hostkey::remember(&lines) {
                                    Ok(()) => f.connect(ide, app, host, Some(folder)),
                                    Err(e) => {
                                        app.message_dlg("Unknown host key", &e, MsgDlgType::Warning, MsgDlgButtons::of(&[MsgDlgBtn::Ok]));
                                    }
                                }
                            }
                        }
                        Ok(_) => {
                            app.message_dlg("Unknown host key", "The host did not show a key. Check the address and that sshd is running.", MsgDlgType::Warning, MsgDlgButtons::of(&[MsgDlgBtn::Ok]));
                        }
                        Err(e) => {
                            app.message_dlg("Unknown host key", &format!("{}\n\n{}", e.title(), e.help(&host.name)), MsgDlgType::Warning, MsgDlgButtons::of(&[MsgDlgBtn::Ok]));
                        }
                    }
                });
            });
        });
    }

    fn disconnect(&mut self, ide: &mut Ide, app: &mut App, why: &str) {
        let had = self.monitor.take().is_some();
        let ws = workspace::active();
        self.forwards.clear();
        self.listening.clear();
        workspace::set_active(None);
        if let Some(ws) = &ws {
            // A worker: closing can wait on a dead link.
            close_control(ws, false);
        }
        if had {
            if ws.as_ref().is_some_and(|w| w.mode == Mode::Mirror) {
                ide.set_project_root(app, None);
            } else {
                ide.project_changed(app);
            }
        }
        self.opened = false;
        self.pending = None;
        self.container_root = None;
        self.shown.clear();
        self.refresh(ide, app);
        ide.set_status(app, why.to_string());
    }

    // ---- dev containers -----------------------------------------------------------------------

    fn reopen_in_container(&mut self, ide: &mut Ide, app: &mut App, rebuild: bool) {
        if self.busy {
            ide.set_status(app, "Something is starting; wait for it.");
            return;
        }
        let root = match self
            .container_root
            .clone()
            .or_else(|| ide.project_root.clone())
        {
            Some(r) if workspace::for_path(&r).is_none() || self.container_root.is_some() => r,
            _ => {
                ide.set_status(app, "Open a local project folder first (File > Open Project), then Reopen in Container.");
                return;
            }
        };
        let Some(engine) = Engine::detect() else {
            app.message_dlg(
                "Reopen in Container",
                &transport::missing_tool_help("docker"),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        };
        let config_path = match devcontainer::find_config(&root) {
            Some(p) => p,
            None => {
                let r = app.message_dlg("Reopen in Container", &format!("{} has no .devcontainer/devcontainer.json.\n\nMake one for this project (a {} image with the tools preinstalled)?", root.display(), crate::lang::of_project(&root).map_or("Rust", |l| l.name())), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
                if r != ModalResult::Yes {
                    return;
                }
                let lang = crate::lang::of_project(&root).map_or("rust", |l| l.id());
                let p = root.join(".devcontainer").join("devcontainer.json");
                let name = crate::designer::codegen::package_name(&root);
                if let Err(e) = std::fs::create_dir_all(root.join(".devcontainer"))
                    .and_then(|_| std::fs::write(&p, devcontainer_template(lang, &name)))
                {
                    ide.set_status(app, format!("Could not write {}: {e}", p.display()));
                    return;
                }
                ide.open_file(app, &p, None);
                p
            }
        };
        let dc = match devcontainer::load(&config_path) {
            Ok(d) => d,
            Err(e) => {
                app.message_dlg(
                    "devcontainer.json",
                    &e,
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                return;
            }
        };
        if let Err(e) = dc.check() {
            app.message_dlg(
                "devcontainer.json",
                &e,
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        if !dc.warnings.is_empty() {
            ide.add_output(app, dc.warnings.join("\n"));
        }
        self.busy = true;
        self.container_root = Some(root.clone());
        ide.show_bottom_page(app, ide.output_page);
        ide.add_output(
            app,
            format!(
                "Reopening {} in a {} container...",
                root.display(),
                engine.program()
            ),
        );
        ide.set_status(
            app,
            "Starting the dev container (the first time pulls or builds the image: minutes)...",
        );
        let (sender, me) = (app.sender(), ide.component_id());
        let config_dir = config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| root.clone());
        std::thread::spawn(move || {
            let emit_sender = std::sync::Mutex::new(sender.clone());
            let emit = move |line: String| {
                emit_sender
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .queue(move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.add_output(app, line));
                    });
            };
            let result = bring_up(&dc, engine, &config_dir, &root, rebuild, &emit);
            sender.queue(move |app| {
                with_feature::<RemoteFeature, _>(app, me, |f, ide, app| {
                    f.container_ready(ide, app, dc, engine, root, result)
                });
            });
        });
    }

    fn container_ready(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        dc: DevContainer,
        engine: Engine,
        root: PathBuf,
        result: Result<(), (Failure, String)>,
    ) {
        self.busy = false;
        if let Err((f, text)) = result {
            self.container_root = None;
            ide.set_status(
                app,
                format!("The dev container did not start: {}", f.title()),
            );
            app.message_dlg(
                "Reopen in Container",
                &format!("{}\n\n{}\n{}", f.title(), f.help("the container"), text),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        if self.monitor.is_some() {
            self.disconnect(ide, app, "Switching to the container.");
            self.container_root = Some(root.clone());
        }
        let target = dc.workspace_target(&root);
        let name = dc.name.clone().unwrap_or_else(|| {
            root.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "container".into())
        });
        self.container_stop = dc.stop_args(&root).map(|args| ContainerStop {
            program: engine.program().to_string(),
            args,
        });
        let ws = Workspace::shared(&name, dc.transport(engine, &root), &target, &root);
        self.start_workspace(ide, app, ws, Duration::from_secs(5));
        let t = dc.transport(engine, &root);
        for p in &dc.forward_ports {
            let _ = self.forwards.add(&t, p.port, &p.label, true);
        }
        self.refresh_ports(app);
        // The project is open already (it is the same folder): restart its servers inside.
        self.opened = true;
        ide.project_changed(app);
        ide.set_status(app, format!("Working inside the dev container {name} ({}). Tools > Remote > Reopen Folder Locally leaves it.", engine.program()));
    }

    fn reopen_locally(&mut self, ide: &mut Ide, app: &mut App) {
        if self.monitor.is_none() {
            ide.set_status(app, "Already working locally.");
            return;
        }
        let container_root = self.container_root.clone();
        let mirrored = workspace::active().is_some_and(|w| w.mode == Mode::Mirror);
        self.disconnect(ide, app, "Working locally again.");
        self.stop_container(None);
        if let (Some(r), false) = (container_root, mirrored) {
            ide.set_project_root(app, Some(r));
        }
    }

    // ---- terminal, tools, keys ----------------------------------------------------------------

    fn open_terminal(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ws) = workspace::active() else {
            ide.set_status(app, "Connect to a host or reopen in a container first.");
            return;
        };
        let (prog, args) = ws.transport.shell_command(&ws.remote_root);
        let dir = ws.local_root.clone();
        let label = ws.label();
        let done = ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
            t.run_program_trusted(ide, app, &label, &prog, args, (&dir, &[]))
        });
        if done.is_none() {
            ide.set_status(app, "The terminal is not available.");
        }
    }

    fn show_toolchains(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ws) = workspace::active() else {
            ide.set_status(app, "Connect to a host first.");
            return;
        };
        let Some(probe) = workspace::probe() else {
            ide.set_status(
                app,
                "Still looking at the remote's tools; try again in a moment.",
            );
            return;
        };
        let mut text = format!("{}\n{}\n\n", ws.label(), probe.summary());
        for want in [
            "cargo",
            "rust-analyzer",
            "nim",
            "nimlangserver",
            "zig",
            "zls",
            "craw",
            "gdb",
            "git",
            "tar",
        ] {
            match probe.tools.iter().find(|t| t.name == want) {
                Some(t) => text.push_str(&format!(
                    "   \u{2714} {want}: {}  ({})\n",
                    t.version, t.path
                )),
                None => text.push_str(&format!(
                    "   \u{2716} {want}: not found. {}\n",
                    transport::install_hint(want)
                )),
            }
        }
        text.push_str("\nLanguage servers start on the remote when their program is found there; otherwise the editor is highlighting-only.");
        app.message_dlg(
            "Remote Toolchains",
            &text,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
    }

    fn show_keys(&mut self, ide: &mut Ide, app: &mut App) {
        // `ssh-add -l` can take its whole timeout when the agent socket does not answer.
        ide.set_status(app, "Asking the SSH agent...");
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let agent = hostkey::agent_status();
            let text = hostkey::report(&agent, &hostkey::default_keys());
            sender.queue(move |app| {
                with_feature::<RemoteFeature, _>(app, me, |_f, ide, app| {
                    ide.set_status(app, "SSH agent checked.");
                    app.message_dlg(
                        "SSH Keys and Agent",
                        &text,
                        MsgDlgType::Information,
                        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                    );
                });
            });
        });
    }

    // ---- sync conflicts ---------------------------------------------------------------------

    fn conflict_paths(&self) -> Option<Vec<String>> {
        let m = self.monitor.as_ref()?;
        let s = m.shared.lock().unwrap_or_else(|e| e.into_inner());
        Some(s.conflicts.clone())
    }

    /// Lists the files changed on both sides and settles one the person chooses
    /// (nothing is ever resolved automatically).
    fn show_conflicts(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(paths) = self.conflict_paths() else {
            ide.set_status(app, "Not connected: choose a host and Connect.");
            return;
        };
        if paths.is_empty() {
            ide.set_status(app, "No sync conflicts.");
            return;
        }
        let Some(i) = quick_pick_dialog(
            app,
            "Sync Conflicts",
            "These files changed on both sides and were left alone. Choose one",
            paths.clone(),
            true,
        ) else {
            return;
        };
        let Some(path) = paths.get(i).cloned() else {
            return;
        };
        let Some(ws) = workspace::active() else {
            return;
        };
        let options = vec![
            "Keep my version (overwrite the remote file)".to_string(),
            "Take the remote version (overwrite my file)".to_string(),
            "Open my version".to_string(),
        ];
        let Some(choice) = quick_pick_dialog(app, "Sync Conflict", &path, options, false) else {
            return;
        };
        let local = ws.local_root.join(&path);
        if choice == 2 {
            ide.open_file(app, &local, None);
            return;
        }
        let keep_local = choice == 0;
        if !keep_local
            && ide
                .docs
                .iter()
                .any(|d| d.path == local && !d.view && app[d.editor].modified())
        {
            ide.set_status(
                app,
                format!("{path} has unsaved changes here: save or close it first."),
            );
            return;
        }
        let Some(handle) = self.monitor.as_ref().map(|m| m.handle.clone()) else {
            return;
        };
        ide.set_status(app, format!("Resolving {path}..."));
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let result = handle.resolve(&path, keep_local);
            sender.queue(move |app| {
                with_feature::<RemoteFeature, _>(app, me, |f, ide, app| {
                    match result {
                        Ok(()) => ide.set_status(
                            app,
                            format!(
                                "{path}: {} version kept.",
                                if keep_local { "your" } else { "the remote" }
                            ),
                        ),
                        Err(e) => {
                            ide.set_status(app, format!("Could not resolve {path}: {}", e.title()))
                        }
                    }
                    if let Some(m) = &f.monitor {
                        m.kick();
                    }
                });
            });
        });
    }

    // ---- ports --------------------------------------------------------------------------------

    fn detect_ports(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ws) = workspace::active() else {
            ide.set_status(app, "Connect to a host first.");
            return;
        };
        ide.show_page(app, PORTS_PAGE);
        let (sender, me, t) = (app.sender(), ide.component_id(), ws.transport.clone());
        std::thread::spawn(move || {
            let found = t
                .run(
                    None,
                    &ports::listening_script(),
                    None,
                    Duration::from_secs(15),
                )
                .map(|o| ports::parse_listening(&o.text()));
            sender.queue(move |app| {
                with_feature::<RemoteFeature, _>(app, me, |f, ide, app| match found {
                    Ok(l) => {
                        ide.set_status(
                            app,
                            format!(
                                "{} listening port{} on the remote.",
                                l.len(),
                                if l.len() == 1 { "" } else { "s" }
                            ),
                        );
                        f.listening = l;
                        f.refresh_ports(app);
                    }
                    Err(e) => {
                        ide.set_status(app, format!("Could not list the ports: {}", e.title()))
                    }
                });
            });
        });
    }

    fn selected_port(&self, app: &App) -> Option<PortRow> {
        let i = usize::try_from(app[self.ports_list?].item_index()).ok()?;
        self.rows.get(i).cloned()
    }

    fn forward_port(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ws) = workspace::active() else {
            ide.set_status(app, "Connect to a host first.");
            return;
        };
        let preset = match self.selected_port(app) {
            Some(PortRow::Listening(l)) => l.port.to_string(),
            _ => String::new(),
        };
        let Some(text) = crate::designer::ide::code::input_dialog(
            app,
            "Forward a Port",
            "Remote port to forward to localhost:",
            &preset,
        ) else {
            return;
        };
        let Ok(port) = text.trim().parse::<u16>() else {
            ide.set_status(app, "That is not a port number.");
            return;
        };
        let label = self
            .listening
            .iter()
            .find(|l| l.port == port)
            .map(|l| l.process.clone())
            .unwrap_or_default();
        match self.forwards.add(&ws.transport, port, &label, false) {
            // An `ssh` forward is watched on a thread: the idle poll tells when it listens or failed.
            Ok(f) if matches!(ws.transport, Transport::Ssh(_)) => ide.set_status(
                app,
                format!(
                    "Forwarding port {} on {} to localhost:{}...",
                    f.remote,
                    ws.label(),
                    f.local
                ),
            ),
            Ok(f) => ide.set_status(
                app,
                format!(
                    "localhost:{} now reaches port {} on {}.",
                    f.local,
                    f.remote,
                    ws.label()
                ),
            ),
            Err(e) => ide.set_status(app, format!("Could not forward port {port}: {e}")),
        }
        self.refresh_ports(app);
    }

    fn stop_forward(&mut self, ide: &mut Ide, app: &mut App) {
        match self.selected_port(app) {
            Some(PortRow::Forward(f)) => {
                self.forwards.remove(f.local);
                ide.set_status(app, format!("Stopped forwarding port {}.", f.remote));
            }
            _ => ide.set_status(app, "Select a forwarded port (a line with an arrow) first."),
        }
        self.refresh_ports(app);
    }

    fn open_port(&mut self, ide: &mut Ide, app: &mut App) {
        match self.selected_port(app) {
            Some(PortRow::Forward(f)) => {
                ccl::utils::open_url(&format!("http://localhost:{}", f.local));
            }
            _ => ide.set_status(app, "Select a forwarded port (a line with an arrow) first."),
        }
    }

    // ---- building and running on the target ------------------------------------------------------

    fn build(&mut self, ide: &mut Ide, app: &mut App, after: After) {
        let Some(dir) = ide.project_root.clone() else {
            ide.set_status(app, "Open a project to build it.");
            return;
        };
        let Some(ws) = workspace::for_path(&dir) else {
            ide.set_status(app, "The open project is not a remote workspace: connect to a host or reopen in a container first.");
            return;
        };
        if !self
            .monitor
            .as_ref()
            .is_some_and(|m| m.health().is_connected())
        {
            ide.set_status(
                app,
                "The remote connection is down; Tools > Remote > Reconnect Now.",
            );
            return;
        }
        let Some(language) = crate::lang::of_project(&dir) else {
            ide.set_status(
                app,
                format!("{} is not a Rust, Nim or Zig project.", dir.display()),
            );
            return;
        };
        if ide.building {
            ide.set_status(
                app,
                "A build is running; try again when it is done (Ctrl+F2 stops it).",
            );
            return;
        }
        if !ide.save_modified_docs(app) {
            return;
        }
        let build_tool = transport::build_program(language.id());
        if let Some(probe) = workspace::probe()
            && !probe.has(build_tool)
        {
            let text = format!(
                "{build_tool} was not found on {}.\n\n{}\n\nInstall it there (Tools > Remote > Open a Terminal on the Remote), then Reconnect Now.",
                ws.label(),
                transport::install_hint(build_tool)
            );
            app.message_dlg(
                "Build on the remote",
                &text,
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        let config = ide
            .active_run_config()
            .unwrap_or_else(|| RunConfig::new("Remote"));
        let profile = config.effective_profile(&ide.build_profile()).to_string();
        let cargo_args = config.cargo_build_args(&profile);
        let tool_line = language.build_command_line(&profile);
        let caught = Caught::default();
        let mut steps: Vec<BuildStep> = Vec::new();
        if ws.mode == Mode::Mirror
            && let Some(m) = &self.monitor
        {
            // Saved edits reach the target before it compiles them.
            let handle = m.handle.clone();
            let name = ws.label();
            steps.push(BuildStep::Work {
                status: format!("Sending changed files to {name}"),
                work: Box::new(move || {
                    handle
                        .sync_now()
                        .map(|_| ())
                        .map_err(|f| format!("{}: {}", f.title(), f.help(&name)))
                }),
            });
        }
        steps.push(crate::remote::build::build_step(
            &ws,
            &dir,
            crate::remote::wsl::BuildCommand {
                language: language.id(),
                cargo_args: cargo_args.clone(),
                tool_line: &tool_line,
                wanted: config.wanted(),
                caught: &caught,
                extra_env: &[],
            },
        ));
        let shown = if language.id() == "rust" {
            crate::workflow::command_line(
                "cargo",
                &cargo_args[..1]
                    .iter()
                    .cloned()
                    .chain(cargo_args[3..].iter().cloned())
                    .collect::<Vec<_>>(),
            )
        } else {
            tool_line.clone()
        };
        let what = format!("the build on {}", ws.label());
        if ide.run_steps_in_messages(app, &dir, &what, &shown, steps) {
            ide.build_tool = build_tool;
            self.pending = Some(Pending {
                ws,
                config,
                dir,
                language,
                caught,
                after,
            });
        }
    }

    fn build_finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        let Some(p) = self.pending.take() else { return };
        if !success {
            ide.set_status(
                app,
                format!(
                    "The build on {} failed: Problems lists the errors at their files.",
                    p.ws.label()
                ),
            );
            return;
        }
        let exe = p
            .caught
            .executable()
            .or_else(|| crate::remote::build::guess_executable(&p.ws, p.language.id()));
        match p.after {
            After::Nothing => ide.set_status(
                app,
                format!(
                    "Built on {}{}.",
                    p.ws.label(),
                    exe.as_deref().map(|e| format!(": {e}")).unwrap_or_default()
                ),
            ),
            _ if exe.is_none() => ide.set_status(
                app,
                format!(
                    "Built on {}, but there is no program to run (a library?).",
                    p.ws.label()
                ),
            ),
            After::Run => self.launch(ide, app, &p, exe.as_deref().unwrap_or_default()),
            After::Debug => {
                let (ws, e, dir, l) = (
                    p.ws.clone(),
                    exe.clone().unwrap_or_default(),
                    p.dir.clone(),
                    p.language,
                );
                if ide
                    .with_feature::<super::debug::DebugFeature, _>(app, |f, ide, app| {
                        f.launch_in_workspace(ide, app, &ws, &e, &dir, l)
                    })
                    .is_none()
                {
                    ide.set_status(app, "The debugger is busy.");
                }
            }
        }
    }

    fn launch(&mut self, ide: &mut Ide, app: &mut App, p: &Pending, exe: &str) {
        let map = p.ws.path_map();
        let l = p.config.launch(&p.dir);
        let program = l
            .program
            .as_deref()
            .map(|x| map.remote(x))
            .unwrap_or_else(|| exe.to_string());
        let cwd = map.remote(&l.cwd);
        let tty = p.config.console == Console::Terminal;
        let (prog, args) =
            crate::remote::build::run_command(&p.ws, &cwd, &program, &l.args, &l.env, tty);
        let label = program.rsplit('/').next().unwrap_or(&program).to_string();
        if tty {
            let (dir, a) = (p.dir.clone(), args.clone());
            let name = format!("{label} ({})", p.ws.label());
            let done = ide
                .with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                    t.run_program(ide, app, &name, &prog, a, (&dir, &[]))
                });
            if done.is_some() {
                ide.set_status(
                    app,
                    format!("Running {label} on {} in the terminal.", p.ws.label()),
                );
                return;
            }
        }
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        ide.add_output(
            app,
            format!(
                "Running {} on {} ({}) in {cwd}",
                p.config.name,
                p.ws.label(),
                crate::remote::wsl::sh_line(&program, &l.args)
            ),
        );
        ide.show_bottom_page(app, ide.output_page);
        let (sender, me) = (app.sender(), ide.me());
        ide.run_job = Some(crate::designer::build::start_run_with_env(
            &prog,
            &p.dir,
            &args,
            &[("MSYS_NO_PATHCONV".into(), "1".into())],
            move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_event(app, ev));
                });
            },
        ));
        ide.set_status(
            app,
            format!("Running {label} on {}. Ctrl+F2 stops it.", p.ws.label()),
        );
    }
}

/// Brings the dev container up (on a worker thread): the engine commands of
/// [`container_steps`], then the lifecycle commands inside.
fn bring_up(
    dc: &DevContainer,
    engine: Engine,
    config_dir: &Path,
    root: &Path,
    rebuild: bool,
    emit: &(dyn Fn(String) + Send + Sync),
) -> Result<(), (Failure, String)> {
    let name = dc.container_name(root);
    // Is there a container for this folder, and is it running?
    let ps = transport::run_local(
        &PathBuf::from(engine.program()),
        &DevContainer::find_args(root),
        None,
        Duration::from_secs(30),
        engine.program(),
    )
    .map_err(|f| (f, String::new()))?;
    if !ps.ok {
        let text = ps.err_text();
        return Err((transport::classify(&text), text));
    }
    let existing = if ps.text().trim().is_empty() {
        None
    } else {
        let args = vec![
            "inspect".to_string(),
            "-f".into(),
            "{{.State.Running}}".into(),
            name.clone(),
        ];
        let running = transport::run_local(
            &PathBuf::from(engine.program()),
            &args,
            None,
            Duration::from_secs(30),
            engine.program(),
        )
        .map(|o| o.text().trim() == "true")
        .unwrap_or(false);
        Some(running)
    };
    let steps = container_steps(dc, engine, config_dir, root, existing, rebuild);
    let created = steps
        .iter()
        .any(|s| s.args.first().is_some_and(|a| a == "run"));
    for s in &steps {
        emit(format!("== {}", s.label));
        run_streaming(engine.program(), &s.args, emit)?;
    }
    let t = dc.transport(engine, root);
    let env = dc.remote_env_script(root);
    let ws = dc.workspace_target(root);
    for (label, script) in dc.lifecycle(created) {
        emit(format!("== {label}: {script}"));
        let (prog, args) = t.script_command(Some(&ws), &format!("{env}{script}"), false);
        run_streaming(&prog.to_string_lossy(), &args, emit)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_is_slower_without_a_shared_connection() {
        // REMOTE-11
        assert_eq!(poll_interval(true, None), Duration::from_secs(3));
        assert_eq!(poll_interval(false, None), Duration::from_secs(15));
        assert_eq!(poll_interval(false, Some(30)), Duration::from_secs(30));
        assert_eq!(poll_interval(true, Some(0)), Duration::from_secs(2));
    }

    #[test]
    fn missing_tools_are_named_before_the_first_attempt() {
        assert_eq!(first_run_notes(true, true), "Not connected.");
        assert!(first_run_notes(false, true).contains("ssh"));
        let both = first_run_notes(false, false);
        assert!(both.contains("OpenSSH") && both.contains("Docker or Podman"));
    }

    #[test]
    fn folder_scripts_expand_the_home_folder() {
        let s = resolve_script("~/src/my proj");
        assert!(s.starts_with("d='~/src/my proj';"), "{s}");
        assert!(s.contains("pwd"));
        assert!(s.contains("remote folder not found"));
    }

    #[cfg(unix)]
    #[test]
    fn folder_scripts_run_on_a_real_shell() {
        let home = std::env::var("HOME").unwrap_or_default();
        let out = Transport::Local
            .run(None, &resolve_script("~"), None, Duration::from_secs(20))
            .unwrap();
        assert!(out.ok, "{}", out.err_text());
        assert_eq!(out.text().trim(), home);
        let out = Transport::Local
            .run(
                None,
                &resolve_script("/definitely/not/there"),
                None,
                Duration::from_secs(20),
            )
            .unwrap();
        assert!(!out.ok && out.err_text().contains("remote folder not found"));
        let out = Transport::Local
            .run(None, &resolve_script("/tmp"), None, Duration::from_secs(20))
            .unwrap();
        assert!(out.text().trim().ends_with("tmp"));
    }

    #[test]
    fn the_template_is_valid_devcontainer_json_for_each_language() {
        for lang in ["rust", "nim", "zig"] {
            let dc = devcontainer::parse(&devcontainer_template(lang, "demo"))
                .unwrap_or_else(|e| panic!("{lang}: {e}"));
            assert!(dc.check().is_ok());
            assert_eq!(dc.name.as_deref(), Some("demo"));
            assert!(dc.post_create.is_some());
        }
    }

    #[test]
    fn a_new_container_pulls_and_runs_an_existing_one_starts() {
        let dc = devcontainer::parse(r#"{"image": "img:1", "forwardPorts": [3000]}"#).unwrap();
        let root = Path::new("/p/app");
        let new = container_steps(
            &dc,
            Engine::Docker,
            Path::new("/p/app/.devcontainer"),
            root,
            None,
            false,
        );
        assert_eq!(
            new.iter().map(|s| s.args[0].as_str()).collect::<Vec<_>>(),
            ["pull", "run"]
        );
        let stopped = container_steps(
            &dc,
            Engine::Docker,
            Path::new("/p/app/.devcontainer"),
            root,
            Some(false),
            false,
        );
        assert_eq!(
            stopped
                .iter()
                .map(|s| s.args[0].as_str())
                .collect::<Vec<_>>(),
            ["start"]
        );
        assert!(
            container_steps(
                &dc,
                Engine::Docker,
                Path::new("/x"),
                root,
                Some(true),
                false
            )
            .is_empty()
        );
        let rebuilt = container_steps(&dc, Engine::Docker, Path::new("/x"), root, Some(true), true);
        assert_eq!(
            rebuilt
                .iter()
                .map(|s| s.args[0].as_str())
                .collect::<Vec<_>>(),
            ["rm", "pull", "run"]
        );
    }

    #[test]
    fn a_build_section_builds_before_running() {
        let dc = devcontainer::parse(r#"{"build": {"dockerfile": "Dockerfile"}}"#).unwrap();
        let steps = container_steps(
            &dc,
            Engine::Podman,
            Path::new("/p/app/.devcontainer"),
            Path::new("/p/app"),
            None,
            false,
        );
        assert_eq!(
            steps.iter().map(|s| s.args[0].as_str()).collect::<Vec<_>>(),
            ["build", "run"]
        );
    }

    #[test]
    fn streaming_runs_a_program_and_reports_a_failure() {
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l = lines.clone();
        let emit = move |s: String| l.lock().unwrap().push(s);
        #[cfg(unix)]
        {
            run_streaming("sh", &["-c".into(), "echo one; echo two >&2".into()], &emit).unwrap();
            let mut got = lines.lock().unwrap().clone();
            got.sort();
            assert_eq!(got, ["one", "two"]);
            let err = run_streaming(
                "sh",
                &[
                    "-c".into(),
                    "echo 'Cannot connect to the Docker daemon at x' >&2; exit 3".into(),
                ],
                &emit,
            )
            .unwrap_err();
            assert_eq!(err.0, Failure::EngineDown);
        }
        let missing = run_streaming("definitely-not-a-program-xyz", &[], &emit).unwrap_err();
        assert!(matches!(missing.0, Failure::ToolMissing(_)));
    }

    #[cfg(unix)]
    #[test]
    fn the_dev_container_is_stopped_when_the_ide_exits() {
        let marker = std::env::temp_dir().join(format!("ff-devc-stop-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let mut f = RemoteFeature {
            container_stop: Some(ContainerStop {
                program: "sh".into(),
                args: vec![
                    "-c".into(),
                    format!("echo \"$0 $1\" > '{}'", marker.display()),
                    "stop".into(),
                    "rs-devc-x".into(),
                ],
            }),
            ..RemoteFeature::default()
        };
        f.shutdown();
        let ran = || std::fs::read_to_string(&marker).unwrap_or_default();
        let end = Instant::now() + Duration::from_secs(10);
        while ran().trim() != "stop rs-devc-x" && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let ran = ran();
        let _ = std::fs::remove_file(&marker);
        assert_eq!(ran.trim(), "stop rs-devc-x", "the stop command ran");
        assert_eq!(f.container_stop, None, "it is not stopped twice");
    }

    #[test]
    fn the_ide_exit_waits_for_the_dev_container_to_stop_but_not_longer_than_its_limit() {
        let marker = std::env::temp_dir().join(format!("ff-devc-wait-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let stop = |script: String| RemoteFeature {
            container_stop: Some(ContainerStop {
                program: "sh".into(),
                args: vec!["-c".into(), script],
            }),
            ..RemoteFeature::default()
        };
        // A stop that takes a moment is over when the exit goes on (the recorder ends the IDE
        // and looks at the container at once).
        let mut f = stop(format!("sleep 0.3; echo stopped > '{}'", marker.display()));
        f.shutdown();
        let ran = std::fs::read_to_string(&marker).unwrap_or_default();
        let _ = std::fs::remove_file(&marker);
        assert_eq!(ran.trim(), "stopped", "the exit waited for the stop");
        // One that hangs does not keep the IDE.
        let mut f = stop("sleep 30".into());
        let t = Instant::now();
        f.stop_container(Some(Duration::from_millis(300)));
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "the wait is bounded ({:?})",
            t.elapsed()
        );
    }

    /// A real dev container (set `RS_CONTAINER_TEST=podman` or `docker`):
    /// `devcontainer.json` read, the image pulled, the container started with
    /// the project mounted, the lifecycle command run inside, programs run
    /// through the exec transport (an image without bash too), the container
    /// found again, and removed.
    #[test]
    #[ignore = "external: docker or podman; set RS_CONTAINER_TEST to the engine name"]
    fn a_real_dev_container_comes_up_and_runs_programs() {
        let engine = std::env::var("RS_CONTAINER_TEST")
            .ok()
            .and_then(|e| Engine::parse(&e))
            .expect("RS_CONTAINER_TEST must name a container engine (docker or podman)");
        let root = std::env::temp_dir().join(format!("rs-devc-it-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".devcontainer")).unwrap();
        std::fs::write(root.join("hello.txt"), "from the host\n").unwrap();
        let cfg = root.join(".devcontainer/devcontainer.json");
        std::fs::write(
            &cfg,
            r#"{
  // alpine has no bash: the exec transport falls back to sh
  "name": "it",
  "image": "docker.io/library/alpine:3.20",
  "remoteUser": "root",
  "containerEnv": { "GREETING": "hi from ${localWorkspaceFolderBasename}" },
  "postCreateCommand": "echo created > /workspaces/created-here.txt && cp hello.txt copied.txt",
}"#,
        )
        .unwrap();
        let dc = devcontainer::load(&cfg).unwrap();
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l = lines.clone();
        let emit = move |s: String| l.lock().unwrap().push(s);
        let config_dir = cfg.parent().unwrap();
        let name = dc.container_name(&root);
        let cleanup = || {
            let _ = std::process::Command::new(engine.program())
                .args(["rm", "-f", &name])
                .output();
            let _ = std::fs::remove_dir_all(&root);
        };
        cleanup_first(&engine, &name);
        let up = bring_up(&dc, engine, config_dir, &root, false, &emit);
        if let Err((f, text)) = &up {
            cleanup();
            panic!(
                "bring_up failed: {f:?}\n{text}\n{:?}",
                lines.lock().unwrap()
            );
        }
        let t = dc.transport(engine, &root);
        let target = dc.workspace_target(&root);
        let out = t
            .run(
                Some(&target),
                "cat hello.txt; echo $GREETING; cat copied.txt; id -un",
                None,
                Duration::from_secs(60),
            )
            .unwrap();
        let text = out.text();
        // The mounted folder is the host's: what the lifecycle command copied is on the host.
        let copied = std::fs::read_to_string(root.join("copied.txt")).unwrap_or_default();
        // Stop it, then bring it up again: the same container starts (no new run).
        let _ = std::process::Command::new(engine.program())
            .args(["stop", "-t", "1", &name])
            .output();
        let again = bring_up(&dc, engine, config_dir, &root, false, &emit);
        let after = t
            .run(
                Some(&target),
                "echo still-here",
                None,
                Duration::from_secs(60),
            )
            .map(|o| o.text())
            .unwrap_or_default();
        let steps = container_steps(&dc, engine, config_dir, &root, Some(false), false);
        cleanup();
        assert!(out.ok, "{}", out.err_text());
        assert!(
            text.contains("from the host")
                && text.contains("hi from rs-devc-it-")
                && text.contains("root"),
            "{text}"
        );
        assert_eq!(copied, "from the host\n");
        assert!(again.is_ok(), "{again:?}");
        assert_eq!(after.trim(), "still-here");
        assert_eq!(
            steps.iter().map(|s| s.args[0].as_str()).collect::<Vec<_>>(),
            ["start"]
        );
    }

    fn cleanup_first(engine: &Engine, name: &str) {
        let _ = std::process::Command::new(engine.program())
            .args(["rm", "-f", name])
            .output();
    }

    #[test]
    // REMOTE-31
    fn a_bad_port_keeps_the_old_one() {
        let mut h = hosts::SavedHost {
            port: Some(2200),
            ..Default::default()
        };
        assert!(apply_host_edit(&mut h, &[], 3, "abc").is_err());
        assert!(apply_host_edit(&mut h, &[], 3, "70000").is_err());
        assert_eq!(h.port, Some(2200));
        assert!(apply_host_edit(&mut h, &[], 3, "").is_ok() && h.port.is_none());
    }

    #[test]
    // REMOTE-31
    fn a_duplicate_host_name_is_refused() {
        let mut h = hosts::SavedHost {
            name: "a".into(),
            ..Default::default()
        };
        assert!(apply_host_edit(&mut h, &["b".to_string()], 0, "b").is_err());
        assert_eq!(h.name, "a");
    }

    #[test]
    // REMOTE-29
    fn the_devcontainer_template_escapes_the_project_name() {
        let t = devcontainer_template("rust", "my \"app\"");
        assert!(devcontainer::parse(&t).is_ok(), "{t}");
    }
}
