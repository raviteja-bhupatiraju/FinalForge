//! Where a project builds, runs, tests and is debugged: here, or inside a
//! WSL distribution ([`wsl`]) from a Windows host.  A run configuration
//! names it (`host = "wsl:Arch"` in `.rust-studio/run.toml`); everything
//! that spawns a program for that configuration goes through
//! [`Target::command`] and maps paths with [`PathMap`].
//!
//! Remote *workspaces* (SSH hosts, WSL distributions as a whole, dev
//! containers) are the other half: the IDE's UI stays local while the
//! language servers, builds, terminal and debugger run on the target, and
//! the files are mirrored or shared.  The pieces, all agent-less (only
//! `ssh`, `wsl.exe`, `docker`/`podman`, `find` and `tar` are needed):
//!
//! * [`transport`]: the command lines (`ssh host cmd`, `wsl -d X -- cmd`,
//!   `docker exec -i`), failures with help, and what the target has;
//! * [`ssh_config`] and [`hosts`]: `~/.ssh/config` and the saved hosts;
//! * [`devcontainer`]: `devcontainer.json` and the engine commands;
//! * [`bridge`]: the path and URI translation for LSP and DAP streams;
//! * [`sync`]: the local mirror of a remote folder, both ways;
//! * [`ports`]: listening ports and `ssh -L` forwards;
//! * [`workspace`]: the open workspace and its health monitor;
//! * [`build`]: builds, runs and tests on the target.

pub mod bridge;
pub mod build;
pub mod devcontainer;
pub mod hostkey;
pub mod hosts;
pub mod ports;
pub mod ssh_config;
#[cfg(test)]
mod ssh_it;
pub mod sync;
pub mod transport;
pub mod workspace;
pub mod wsl;

use std::path::{Path, PathBuf};

/// Whether a `/`-separated relative path has a segment a Windows file
/// system cannot hold: one of `< > : " \ | ? *` or a control character,
/// a trailing dot or space, or a reserved device name (`con`, `aux`,
/// `com1`..., with or without an extension).  Pure, so it is testable on
/// every platform.
pub fn windows_unsafe(path: &str) -> bool {
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    path.split('/').any(|seg| {
        let stem = seg.split('.').next().unwrap_or("");
        seg.chars()
            .any(|c| matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*') || c.is_control())
            || seg.ends_with(['.', ' '])
            || RESERVED.iter().any(|r| stem.eq_ignore_ascii_case(r))
    })
}

/// Where a configuration's programs run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Target {
    /// This machine.
    #[default]
    Local,
    /// A WSL distribution (Windows only).
    Wsl(String),
}

impl Target {
    /// `""` or `local`: here; `wsl:<distro>`: that distribution.
    pub fn parse(s: &str) -> Target {
        let s = s.trim();
        match s
            .strip_prefix("wsl:")
            .or_else(|| s.strip_prefix("WSL:"))
            .map(str::trim)
        {
            Some(d) if !d.is_empty() => Target::Wsl(d.to_string()),
            _ => Target::Local,
        }
    }

    /// The text [`Target::parse`] reads (`""` for here).
    pub fn id(&self) -> String {
        match self {
            Target::Local => String::new(),
            Target::Wsl(d) => format!("wsl:{d}"),
        }
    }

    /// What people read (`Local`, `WSL: Arch`).
    pub fn label(&self) -> String {
        match self {
            Target::Local => "Local".into(),
            Target::Wsl(d) => format!("WSL: {d}"),
        }
    }

    pub fn distro(&self) -> Option<&str> {
        match self {
            Target::Wsl(d) => Some(d),
            Target::Local => None,
        }
    }

    /// The path mapping of this target (`None`: none needed).
    pub fn path_map(&self) -> Option<PathMap> {
        self.distro().map(PathMap::new)
    }
}

/// Maps paths between Windows and a WSL distribution: `C:\code\x` is
/// `/mnt/c/code/x` there, and `/home/me/x` is `\\wsl.localhost\<distro>\home\me\x`
/// here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathMap {
    pub distro: String,
    /// A remote workspace's folders `(local, remote)`: when set, paths map
    /// by re-rooting instead of the `/mnt/<drive>` rules.
    pub roots: Option<(String, String)>,
}

impl PathMap {
    pub fn new(distro: &str) -> PathMap {
        PathMap {
            distro: distro.to_string(),
            roots: None,
        }
    }

    /// The mapping of a remote workspace (SSH mirror, shared folder).
    pub fn for_workspace(ws: &workspace::Workspace) -> PathMap {
        PathMap {
            distro: ws.transport.id(),
            roots: Some((
                ws.local_root.to_string_lossy().into_owned(),
                ws.remote_root.clone(),
            )),
        }
    }

    fn mapper(&self) -> Option<bridge::Mapper> {
        self.roots
            .as_ref()
            .map(|(l, r)| bridge::Mapper::new(Path::new(l), r))
    }

    /// `path` as the target sees it.
    pub fn remote(&self, path: &Path) -> String {
        if let Some(m) = self.mapper() {
            return m
                .to_remote(&path.to_string_lossy())
                .unwrap_or_else(|| path.to_string_lossy().replace('\\', "/"));
        }
        wsl::to_linux(path).unwrap_or_else(|| path.to_string_lossy().replace('\\', "/"))
    }

    /// A path the target printed, as it is here.
    pub fn local(&self, path: &str) -> PathBuf {
        if let Some(m) = self.mapper() {
            return PathBuf::from(
                m.to_local(path.trim())
                    .unwrap_or_else(|| path.trim().to_string()),
            );
        }
        wsl::to_windows(path, &self.distro)
    }

    /// A line of output with its remote paths made local ones (a
    /// compiler message's `file:line:col`).
    pub fn local_text(&self, line: &str) -> String {
        match self.mapper() {
            Some(m) => {
                let local = m
                    .to_local(m.remote_root())
                    .unwrap_or_else(|| m.remote_root().to_string());
                replace_root(line, m.remote_root(), &local)
            }
            None => wsl::map_text_paths(line),
        }
    }
}

/// `line` with the remote workspace root `root` replaced by `local`, only where it
/// is a whole path start: a sibling `/home/me/app2` or a root of `/` stays (REMOTE-20).
fn replace_root(line: &str, root: &str, local: &str) -> String {
    if root.is_empty() || root == "/" {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    let mut before: Option<char> = None;
    while let Some(i) = rest.find(root) {
        let (head, tail) = rest.split_at(i);
        let prev = head.chars().last().or(before);
        let after = &tail[root.len()..];
        let start_ok = prev.is_none_or(|c| c.is_whitespace() || "\"'(<[=:".contains(c));
        let end_ok = root.ends_with('/')
            || after
                .chars()
                .next()
                .is_none_or(|c| c == '/' || c.is_whitespace() || ":\"')".contains(c));
        out.push_str(head);
        if start_ok && end_ok {
            out.push_str(local);
            if cfg!(windows) {
                let end = after
                    .find(|c: char| c == ':' || c.is_whitespace() || "\"'()<>[],".contains(c))
                    .unwrap_or(after.len());
                out.push_str(&after[..end].replace('/', "\\"));
                rest = &after[end..];
                before = Some('x');
                continue;
            }
        } else {
            out.push_str(root);
        }
        before = root.chars().last();
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod root_tests {
    use super::replace_root;

    #[test]
    // Ticket: remote20.
    fn a_sibling_folder_is_not_mapped() {
        assert_eq!(
            replace_root("see /home/me/app2/src/x.rs", "/home/me/app", "/m"),
            "see /home/me/app2/src/x.rs"
        );
    }

    #[test]
    // Ticket: remote20.
    fn the_root_folder_as_workspace_leaves_text_alone() {
        assert_eq!(replace_root("a/b /usr/lib", "/", "/m"), "a/b /usr/lib");
    }

    #[cfg(not(windows))]
    #[test]
    // Ticket: remote20.
    fn a_message_location_is_mapped_to_the_mirror() {
        assert_eq!(
            replace_root(
                "error: /home/me/app/src/x.rs:3:5 here",
                "/home/me/app",
                "/m/app"
            ),
            "error: /m/app/src/x.rs:3:5 here"
        );
    }
}
