//! Host keys and the key agent: what a person needs to see to decide
//! whether to trust a new SSH host (its fingerprints, from `ssh-keyscan`),
//! and whether `ssh-agent` holds keys for the login.  Final Forge never
//! asks for a password or passphrase itself: the connections are
//! non-interactive, so a key in the agent (or an unprotected key) is
//! what makes them work.

use std::path::PathBuf;
use std::time::Duration;

use super::transport::{Failure, SshTarget, run_local};

/// The `hostname` and `port` of `ssh -G <alias>` (ssh's resolved configuration).
pub fn parse_ssh_g(text: &str) -> Option<(String, u16)> {
    let mut host = None;
    let mut port = 22;
    for line in text.lines() {
        match line.split_once(' ') {
            Some(("hostname", v)) => host = Some(v.trim().to_string()),
            Some(("port", v)) => port = v.trim().parse().unwrap_or(22),
            _ => {}
        }
    }
    host.map(|h| (h, port))
}

/// The fingerprints in `ssh-keygen -lf -` output: `256 SHA256:abc host (ED25519)`.
pub fn parse_fingerprints(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (_bits, fp) = (it.next()?, it.next()?);
            let kind = l
                .rsplit_once('(')
                .and_then(|(_, k)| k.strip_suffix(')'))
                .unwrap_or("?");
            fp.starts_with("SHA256:").then(|| format!("{kind}  {fp}"))
        })
        .collect()
}

/// The fingerprints of the keys a host offers (call from a worker).
pub fn fingerprints(t: &SshTarget) -> Result<Vec<String>, Failure> {
    scan(t).map(|(_, prints)| prints)
}

/// What `ssh-keyscan` printed for a host (the `known_hosts` lines) and the
/// fingerprints of those keys (call from a worker).
pub fn scan(t: &SshTarget) -> Result<(Vec<u8>, Vec<String>), Failure> {
    let (host, port) = {
        // Only reads the configuration, but a `Match exec` in it can hang.
        let args = ["-G".into(), "--".into(), t.host.clone()];
        let resolved = run_local(
            &PathBuf::from("ssh"),
            &args,
            None,
            Duration::from_secs(10),
            "ssh",
        )
        .ok()
        .and_then(|o| parse_ssh_g(&o.text()));
        resolved.unwrap_or_else(|| (t.host.clone(), t.port.unwrap_or(22)))
    };
    let port = t.port.unwrap_or(port);
    let scan = run_local(
        &PathBuf::from("ssh-keyscan"),
        &[
            "-T".into(),
            "8".into(),
            "-p".into(),
            port.to_string(),
            "--".into(),
            host,
        ],
        None,
        Duration::from_secs(20),
        "ssh-keyscan",
    )?;
    if scan.stdout.is_empty() {
        return Err(Failure::Unreachable);
    }
    let out = run_local(
        &PathBuf::from("ssh-keygen"),
        &["-lf".into(), "-".into()],
        Some(&scan.stdout),
        Duration::from_secs(10),
        "ssh-keygen",
    )?;
    Ok((scan.stdout, parse_fingerprints(&out.text())))
}

/// Appends the scanned `known_hosts` lines to `~/.ssh/known_hosts`, so the
/// connection that follows accepts exactly the keys the person was shown.
pub fn remember(scan_output: &[u8]) -> Result<(), String> {
    let dir = super::ssh_config::ssh_dir().ok_or("there is no home folder")?;
    remember_in(&dir, scan_output)
}

/// [`remember`] into the ssh folder `dir`.  Lines already there are not
/// added again; the file is made (owner-only on Unix) when missing, and a
/// last line without a newline is finished first.
pub fn remember_in(dir: &std::path::Path, scan_output: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let path = dir.join("known_hosts");
    let err = |e: std::io::Error| format!("could not save {}: {e}", path.display());
    std::fs::create_dir_all(dir).map_err(err)?;
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let add: Vec<&str> = std::str::from_utf8(scan_output)
        .map_err(|_| "the host key list is not text".to_string())?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !existing.lines().any(|e| e == *l))
        .collect();
    if add.is_empty() {
        return Ok(());
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&path).map_err(err)?;
    let mut text = String::new();
    if !existing.is_empty() && !existing.ends_with('\n') {
        text.push('\n');
    }
    for l in add {
        text.push_str(l);
        text.push('\n');
    }
    f.write_all(text.as_bytes()).map_err(err)
}

/// Whether the agent holds keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Agent {
    Keys(usize),
    NoKeys,
    NotRunning,
}

/// `ssh-add -l` result: exit code 0 lists keys, 1 means none, 2 no agent.
pub fn parse_agent(code: Option<i32>, stdout: &str) -> Agent {
    match code {
        Some(0) => Agent::Keys(stdout.lines().filter(|l| !l.trim().is_empty()).count()),
        Some(1) => Agent::NoKeys,
        _ => Agent::NotRunning,
    }
}

pub fn agent_status() -> Result<Agent, Failure> {
    let out = run_local(
        &PathBuf::from("ssh-add"),
        &["-l".to_string()],
        None,
        Duration::from_secs(10),
        "ssh-add",
    )?;
    Ok(parse_agent(out.code, &out.text()))
}

/// The private keys in `~/.ssh` (files with a `.pub` beside them).
pub fn default_keys() -> Vec<PathBuf> {
    let Some(dir) = super::ssh_config::ssh_dir() else {
        return Vec::new();
    };
    let mut keys: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "pub"))
        .map(|p| p.with_extension(""))
        .filter(|p| p.is_file())
        .collect();
    keys.sort();
    keys
}

/// A report for the "SSH keys" dialog.
pub fn report(agent: &Result<Agent, Failure>, keys: &[PathBuf]) -> String {
    let mut s = String::new();
    match agent {
        Ok(Agent::Keys(n)) => s.push_str(&format!("ssh-agent is running and holds {n} key{}.\n", if *n == 1 { "" } else { "s" })),
        Ok(Agent::NoKeys) => s.push_str("ssh-agent is running but holds no keys. Load one with:\n    ssh-add\n(ssh-add ~/.ssh/<key> for a particular one; it asks for the passphrase once).\n"),
        Ok(Agent::NotRunning) => s.push_str(if cfg!(windows) {
            "ssh-agent is not running. In an administrator PowerShell:\n    Set-Service ssh-agent -StartupType Automatic\n    Start-Service ssh-agent\nthen: ssh-add\n"
        } else {
            "ssh-agent is not running. Start one for this session:\n    eval \"$(ssh-agent -s)\" && ssh-add\n(most desktops start it at login).\n"
        }),
        Err(f) => s.push_str(&format!("{}\n{}\n", f.title(), f.help(""))),
    }
    s.push('\n');
    if keys.is_empty() {
        s.push_str("No key pairs in ~/.ssh. Make one:\n    ssh-keygen -t ed25519\nand install it on a host:\n    ssh-copy-id user@host\n");
    } else {
        s.push_str("Keys in ~/.ssh:\n");
        for k in keys {
            s.push_str(&format!("    {}\n", k.display()));
        }
    }
    s.push_str("\nFinal Forge connects without prompting (BatchMode), so a passphrase-protected key must be in the agent.");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_g_gives_the_real_address() {
        let out = "user alice\nhostname dev.example.com\nport 2222\nidentityfile ~/.ssh/id\n";
        assert_eq!(parse_ssh_g(out), Some(("dev.example.com".into(), 2222)));
        assert_eq!(parse_ssh_g("hostname h\n"), Some(("h".into(), 22)));
        assert_eq!(parse_ssh_g("nothing"), None);
    }

    #[test]
    fn fingerprints_are_listed_with_their_type() {
        let out = "256 SHA256:AbC123 dev.example.com (ED25519)\n3072 SHA256:Zzz9 dev.example.com (RSA)\nnoise\n";
        assert_eq!(
            parse_fingerprints(out),
            ["ED25519  SHA256:AbC123", "RSA  SHA256:Zzz9"]
        );
    }

    #[test]
    fn the_agent_exit_codes_mean_what_ssh_add_says() {
        assert_eq!(
            parse_agent(
                Some(0),
                "256 SHA256:a k (ED25519)\n3072 SHA256:b k2 (RSA)\n"
            ),
            Agent::Keys(2)
        );
        assert_eq!(
            parse_agent(Some(1), "The agent has no identities.\n"),
            Agent::NoKeys
        );
        assert_eq!(parse_agent(Some(2), ""), Agent::NotRunning);
        assert_eq!(parse_agent(None, ""), Agent::NotRunning);
    }

    #[test]
    fn the_key_report_tells_what_to_do() {
        let r = report(&Ok(Agent::NoKeys), &[]);
        assert!(r.contains("ssh-add") && r.contains("ssh-keygen -t ed25519"));
        let r = report(&Ok(Agent::Keys(1)), &[PathBuf::from("/h/.ssh/id_ed25519")]);
        assert!(r.contains("holds 1 key.") && r.contains("id_ed25519"));
        let r = report(&Err(Failure::ToolMissing("ssh-add".into())), &[]);
        assert!(r.contains("ssh-add is not installed"));
    }

    #[test]
    fn remembered_keys_are_appended_once_with_a_newline() {
        let dir = std::env::temp_dir().join(format!("rs-known-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("known_hosts"), "other ssh-ed25519 AAAA").unwrap();
        let scan = b"# dev:22 SSH-2.0\ndev ssh-ed25519 BBBB\n";
        remember_in(&dir, scan).unwrap();
        remember_in(&dir, scan).unwrap();
        let text = std::fs::read_to_string(dir.join("known_hosts")).unwrap();
        assert_eq!(text, "other ssh-ed25519 AAAA\ndev ssh-ed25519 BBBB\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
