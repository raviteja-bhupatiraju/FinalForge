//! The hosts a person keeps: saved by name (SSH hosts and WSL
//! distributions), imported from `~/.ssh/config`, remembered as one line
//! of JSON in the IDE's settings.

use serde_json::{Value, json};

use super::ssh_config::SshHost;
use super::transport::{SshTarget, Transport};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HostKind {
    #[default]
    Ssh,
    Wsl,
}

/// One saved host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedHost {
    /// What the list shows.
    pub name: String,
    pub kind: HostKind,
    /// The ssh alias or address, or the WSL distribution.
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity: Option<String>,
    pub jump: Option<String>,
    /// The folder opened last (or by default) on the host.
    pub folder: String,
    /// Set on a temporary copy only: the next connection accepts the host's new key
    /// (`StrictHostKeyChecking=accept-new`), used when a jump host stops the key from
    /// being shown first.  Never saved or loaded: a confirmed key lives in `known_hosts`.
    pub trusted: bool,
}

impl SavedHost {
    pub fn ssh(name: &str, host: &str) -> SavedHost {
        SavedHost {
            name: name.into(),
            kind: HostKind::Ssh,
            host: host.into(),
            ..SavedHost::default()
        }
    }

    pub fn wsl(distro: &str) -> SavedHost {
        SavedHost {
            name: format!("WSL: {distro}"),
            kind: HostKind::Wsl,
            host: distro.into(),
            ..SavedHost::default()
        }
    }

    /// An entry of `~/.ssh/config`: only the alias is kept, so ssh keeps
    /// resolving its options from the file.
    pub fn from_config(h: &SshHost) -> SavedHost {
        SavedHost {
            name: h.alias.clone(),
            kind: HostKind::Ssh,
            host: h.alias.clone(),
            ..SavedHost::default()
        }
    }

    pub fn transport(&self) -> Transport {
        match self.kind {
            HostKind::Wsl => Transport::Wsl(self.host.clone()),
            HostKind::Ssh => Transport::Ssh(SshTarget {
                host: self.host.clone(),
                user: self.user.clone().filter(|u| !u.is_empty()),
                port: self.port,
                identity: self.identity.clone().filter(|i| !i.is_empty()),
                jump: self.jump.clone().filter(|j| !j.is_empty()),
                accept_new_key: self.trusted,
                control_dir: None,
                options: Vec::new(),
            }),
        }
    }

    /// One line for the list: `dev  alice@dev.example.com:2222`.
    pub fn summary(&self, config: &[SshHost]) -> String {
        match self.kind {
            HostKind::Wsl => format!("{}    WSL distribution", self.name),
            HostKind::Ssh => {
                let c = config.iter().find(|c| c.alias == self.host);
                let user = self.user.clone().or_else(|| c.and_then(|c| c.user.clone()));
                let addr = c.map_or(self.host.as_str(), |c| c.address());
                let port = self.port.or_else(|| c.and_then(|c| c.port));
                let mut s = format!("{}    ", self.name);
                if let Some(u) = user {
                    s.push_str(&format!("{u}@"));
                }
                s.push_str(addr);
                if let Some(p) = port.filter(|p| *p != 22) {
                    s.push_str(&format!(":{p}"));
                }
                s
            }
        }
    }
}

pub fn to_json(hosts: &[SavedHost]) -> String {
    let list: Vec<Value> = hosts
        .iter()
        .map(|h| {
            json!({
                "name": h.name, "kind": if h.kind == HostKind::Wsl { "wsl" } else { "ssh" }, "host": h.host,
                "user": h.user, "port": h.port, "identity": h.identity, "jump": h.jump, "folder": h.folder, "trusted": h.trusted,
            })
        })
        .collect();
    Value::Array(list).to_string()
}

pub fn from_json(text: &str) -> Vec<SavedHost> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| {
            let s = |k: &str| {
                v.get(k)
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .filter(|x| !x.is_empty())
            };
            let host = s("host")?;
            Some(SavedHost {
                name: s("name").unwrap_or_else(|| host.clone()),
                kind: if s("kind").as_deref() == Some("wsl") {
                    HostKind::Wsl
                } else {
                    HostKind::Ssh
                },
                host,
                user: s("user"),
                port: v
                    .get("port")
                    .and_then(Value::as_u64)
                    .and_then(|p| u16::try_from(p).ok()),
                identity: s("identity"),
                jump: s("jump"),
                folder: s("folder").unwrap_or_default(),
                // Old settings may say "trusted": the key the person confirmed is now saved in
                // known_hosts instead, so the flag is never read back.
                trusted: false,
            })
        })
        .collect()
}

/// Adds the hosts of the ssh config that are not saved yet; how many.
pub fn import_config(saved: &mut Vec<SavedHost>, config: &[SshHost]) -> usize {
    let mut added = 0;
    for h in config {
        if saved
            .iter()
            .any(|s| s.kind == HostKind::Ssh && (s.host == h.alias || s.name == h.alias))
        {
            continue;
        }
        saved.push(SavedHost::from_config(h));
        added += 1;
    }
    added
}

/// Adds the WSL distributions that are not saved yet.
pub fn import_distros(saved: &mut Vec<SavedHost>, distros: &[String]) -> usize {
    let mut added = 0;
    for d in distros {
        if !saved
            .iter()
            .any(|s| s.kind == HostKind::Wsl && s.host == *d)
        {
            saved.push(SavedHost::wsl(d));
            added += 1;
        }
    }
    added
}

/// `user@host:port` typed by a person as a host, split.
pub fn parse_destination(text: &str) -> (Option<String>, String, Option<u16>) {
    let t = text.trim();
    let (user, rest) = match t.split_once('@') {
        Some((u, r)) if !u.is_empty() => (Some(u.to_string()), r),
        _ => (None, t),
    };
    match rest.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && p.parse::<u16>().is_ok() => {
            (user, h.to_string(), p.parse().ok())
        }
        _ => (user, rest.to_string(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_round_trip_through_json() {
        let mut h = SavedHost::ssh("dev", "dev.example.com");
        h.user = Some("alice".into());
        h.port = Some(2222);
        h.folder = "/home/alice/proj".into();
        let list = vec![h.clone(), SavedHost::wsl("Arch")];
        assert_eq!(from_json(&to_json(&list)), list);
        assert!(from_json("nonsense").is_empty());
        assert!(from_json(r#"[{"name":"x"}]"#).is_empty());
    }

    #[test]
    fn an_imported_config_host_keeps_only_its_alias() {
        let cfg = super::super::ssh_config::parse(
            "Host dev\n  HostName dev.example.com\n  User alice\n  Port 2222\n",
        );
        let mut saved = Vec::new();
        assert_eq!(import_config(&mut saved, &cfg), 1);
        assert_eq!(import_config(&mut saved, &cfg), 0);
        assert_eq!(saved[0].host, "dev");
        assert_eq!(saved[0].summary(&cfg), "dev    alice@dev.example.com:2222");
        match saved[0].transport() {
            Transport::Ssh(t) => assert_eq!((t.host.as_str(), t.user, t.port), ("dev", None, None)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn wsl_hosts_are_imported_once() {
        let mut saved = Vec::new();
        assert_eq!(
            import_distros(&mut saved, &["Arch".into(), "Ubuntu".into()]),
            2
        );
        assert_eq!(import_distros(&mut saved, &["Arch".into()]), 0);
        assert_eq!(saved[0].transport(), Transport::Wsl("Arch".into()));
    }

    #[test]
    fn destinations_are_split() {
        assert_eq!(
            parse_destination("alice@host:2200"),
            (Some("alice".into()), "host".into(), Some(2200))
        );
        assert_eq!(parse_destination("host"), (None, "host".into(), None));
        assert_eq!(
            parse_destination(" bob@10.0.0.1 "),
            (Some("bob".into()), "10.0.0.1".into(), None)
        );
        assert_eq!(parse_destination("::1"), (None, "::1".into(), None));
    }
}
