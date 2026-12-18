//! A reader for OpenSSH's client configuration (`~/.ssh/config`): the
//! hosts a person has named there, so the connection manager can offer
//! them.  It follows ssh's own rules where they matter for a list of
//! hosts: the first value obtained for a keyword wins (so a `Host *`
//! block at the end only supplies defaults), `IdentityFile` accumulates,
//! patterns (`*`, `?`, `!negation`) pick the blocks that apply to a host,
//! and `Include` pulls in other files.  `Match` blocks are skipped (they
//! depend on the connection, not on a name).

use std::path::{Path, PathBuf};

/// One concrete host of the configuration (an alias without wildcards).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshHost {
    /// What `ssh <alias>` takes.
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_files: Vec<String>,
    pub proxy_jump: Option<String>,
    pub proxy_command: Option<String>,
}

impl SshHost {
    /// The name to connect to: `HostName` when given, else the alias.
    pub fn address(&self) -> &str {
        self.hostname.as_deref().unwrap_or(&self.alias)
    }
}

#[derive(Debug, Default)]
struct Block {
    /// `None`: a `Match` block (never applies).
    patterns: Option<Vec<String>>,
    options: Vec<(String, String)>,
}

/// `text` split into blocks.  Options before the first `Host` belong to a
/// block that matches every host.
fn blocks(text: &str) -> Vec<Block> {
    let mut out = vec![Block {
        patterns: Some(vec!["*".into()]),
        options: Vec::new(),
    }];
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = split_option(line);
        let key = key.to_ascii_lowercase();
        match key.as_str() {
            "host" => out.push(Block {
                patterns: Some(words(&value)),
                options: Vec::new(),
            }),
            "match" => out.push(Block {
                patterns: None,
                options: Vec::new(),
            }),
            _ => {
                if let Some(b) = out.last_mut() {
                    b.options.push((key, unquote(&value)));
                }
            }
        }
    }
    out
}

/// `Key value` or `Key=value` (ssh takes both).
fn split_option(line: &str) -> (String, String) {
    let at = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let key = line[..at].to_string();
    let rest = line[at..]
        .trim_start_matches(|c: char| c.is_whitespace() || c == '=')
        .trim();
    (key, rest.to_string())
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    }
}

/// The whitespace-separated words of `v`, a quoted word kept whole.
fn words(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in v.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether `text` matches the glob `pattern` (`*` any run, `?` any one
/// character), case-insensitively as ssh does for host names.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    // Greedy with one backtrack point (the last `*`): linear-ish, where
    // plain recursion is exponential on patterns like `*a*a*a*b`.
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        match p.get(pi) {
            Some('*') => {
                star = Some((pi, ti));
                pi += 1;
            }
            Some(c) if *c == '?' || c.eq_ignore_ascii_case(&t[ti]) => {
                pi += 1;
                ti += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    pi = sp + 1;
                    ti = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

/// Whether a `Host` line's patterns select `alias`: some positive pattern
/// matches and no negated one does.
fn selects(patterns: &[String], alias: &str) -> bool {
    let mut hit = false;
    for p in patterns {
        if let Some(neg) = p.strip_prefix('!') {
            if glob_match(neg, alias) {
                return false;
            }
        } else if glob_match(p, alias) {
            hit = true;
        }
    }
    hit
}

fn is_concrete(p: &str) -> bool {
    !p.starts_with('!') && !p.contains(['*', '?'])
}

/// The hosts named in `text` (config text with its `Include`s expanded
/// already), with ssh's first-value-wins resolution.
pub fn parse(text: &str) -> Vec<SshHost> {
    let blocks = blocks(text);
    let mut aliases: Vec<String> = Vec::new();
    for b in &blocks {
        for p in b.patterns.iter().flatten().filter(|p| is_concrete(p)) {
            if !aliases.contains(p) {
                aliases.push(p.clone());
            }
        }
    }
    aliases
        .into_iter()
        .map(|alias| resolve(&blocks, &alias))
        .collect()
}

fn resolve(blocks: &[Block], alias: &str) -> SshHost {
    let mut h = SshHost {
        alias: alias.to_string(),
        ..SshHost::default()
    };
    for b in blocks {
        let Some(patterns) = &b.patterns else {
            continue;
        };
        if !selects(patterns, alias) {
            continue;
        }
        for (k, v) in &b.options {
            match k.as_str() {
                "hostname" if h.hostname.is_none() => h.hostname = Some(v.replace("%h", alias)),
                "user" if h.user.is_none() => h.user = Some(v.clone()),
                "port" if h.port.is_none() => h.port = v.parse().ok(),
                "identityfile" => h.identity_files.push(v.clone()),
                "proxyjump" if h.proxy_jump.is_none() && !v.eq_ignore_ascii_case("none") => {
                    h.proxy_jump = Some(v.clone())
                }
                "proxycommand" if h.proxy_command.is_none() && !v.eq_ignore_ascii_case("none") => {
                    h.proxy_command = Some(v.clone())
                }
                _ => {}
            }
        }
    }
    h
}

/// `text` with each `Include` line replaced by the files it names
/// (`read` gives a file's text; `base` is the folder relative names are
/// taken from, `~/.ssh`).  Nested includes go four levels deep.
pub fn expand_includes(
    text: &str,
    base: &Path,
    read: &dyn Fn(&Path) -> Vec<String>,
    depth: usize,
) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim();
        let (key, value) = split_option(t);
        if key.eq_ignore_ascii_case("include") && depth < 4 {
            for pattern in words(&value) {
                let path = expand_tilde(&pattern);
                let path = if Path::new(&path).is_absolute() {
                    PathBuf::from(path)
                } else {
                    base.join(path)
                };
                for body in read(&path) {
                    out.push_str(&expand_includes(&body, base, read, depth + 1));
                    out.push('\n');
                }
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn expand_tilde(p: &str) -> String {
    match (p.strip_prefix("~/"), home_dir()) {
        (Some(rest), Some(h)) => h.join(rest).to_string_lossy().into_owned(),
        _ => p.to_string(),
    }
}

pub fn home_dir() -> Option<PathBuf> {
    home_from(&|k| std::env::var_os(k), cfg!(windows))
}

/// The home folder from the environment: the Windows OpenSSH client always uses
/// `%USERPROFILE%`, whatever `HOME` (Git for Windows, MSYS2) says (REMOTE-19).
fn home_from(env: &dyn Fn(&str) -> Option<std::ffi::OsString>, windows: bool) -> Option<PathBuf> {
    let (first, second) = if windows {
        ("USERPROFILE", "HOME")
    } else {
        ("HOME", "USERPROFILE")
    };
    env(first).or_else(|| env(second)).map(PathBuf::from)
}

/// `~/.ssh`.
pub fn ssh_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".ssh"))
}

/// The files a path (with `*`/`?` in its last part) names, read.
fn read_glob(path: &Path) -> Vec<String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !name.contains(['*', '?']) {
        return std::fs::read_to_string(path).into_iter().collect();
    }
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| glob_match(&name, n)))
        .map(|e| e.path())
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect()
}

/// The hosts of `~/.ssh/config` (none when it does not exist).
pub fn load() -> Vec<SshHost> {
    let Some(dir) = ssh_dir() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(dir.join("config")) else {
        return Vec::new();
    };
    parse(&expand_includes(&text, &dir, &read_glob, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
# comment
Host dev
    HostName dev.example.com
    User alice
    Port 2222
    IdentityFile ~/.ssh/id_dev

Host build box
    HostName=10.0.0.5
    ProxyJump bastion

Host *.internal
    User corp

Host bastion
    HostName bastion.example.com

Host *
    User fallback
    IdentityFile ~/.ssh/id_default
    Port 22
"#;

    #[test]
    fn hosts_are_listed_with_their_options() {
        let hosts = parse(CONFIG);
        let names: Vec<&str> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, ["dev", "build", "box", "bastion"]);
        let dev = &hosts[0];
        assert_eq!(dev.address(), "dev.example.com");
        assert_eq!(dev.user.as_deref(), Some("alice"));
        assert_eq!(dev.port, Some(2222));
        assert_eq!(dev.identity_files, ["~/.ssh/id_dev", "~/.ssh/id_default"]);
    }

    #[test]
    fn the_first_value_wins_and_star_blocks_give_defaults() {
        let hosts = parse(CONFIG);
        let build = hosts.iter().find(|h| h.alias == "build").unwrap();
        assert_eq!(build.hostname.as_deref(), Some("10.0.0.5"));
        assert_eq!(build.user.as_deref(), Some("fallback"));
        assert_eq!(build.port, Some(22));
        assert_eq!(build.proxy_jump.as_deref(), Some("bastion"));
        // `Host dev` set Port 2222 before `Host *` did.
        assert_eq!(hosts[0].port, Some(2222));
    }

    #[test]
    fn wildcard_blocks_apply_by_pattern() {
        let text = "Host db.internal\n  HostName 1.2.3.4\nHost *.internal\n  User corp\nHost !db.internal *\n  User other\n";
        let hosts = parse(text);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].user.as_deref(), Some("corp"));
    }

    #[test]
    fn globs_match_like_ssh() {
        assert!(glob_match("*.example.com", "a.example.com"));
        assert!(glob_match("web?", "web1"));
        assert!(!glob_match("web?", "web12"));
        assert!(glob_match("DEV", "dev"));
        assert!(!glob_match("a*b", "ac"));
        assert!(glob_match("*", "") && glob_match("a**", "a") && !glob_match("?", ""));
        assert!(glob_match("*b*c", "abxbc") && !glob_match("*b*c", "abxbd"));
        // Many stars against a long name: fast, not exponential.
        assert!(!glob_match("*a*a*a*a*a*a*a*a*a*b", &"a".repeat(60)));
    }

    #[test]
    fn match_blocks_and_quotes_are_handled() {
        let text = "Host a\n  HostName \"a.example.com\"\nMatch host b\n  User nobody\nHost c\n  HostName c.example.com\n";
        let hosts = parse(text);
        assert_eq!(hosts[0].hostname.as_deref(), Some("a.example.com"));
        assert_eq!(hosts[1].user, None);
    }

    #[test]
    fn includes_are_expanded_in_place() {
        let read = |p: &Path| -> Vec<String> {
            if p.ends_with("conf.d/work") {
                vec!["Host work\n  HostName work.example.com\n".to_string()]
            } else {
                Vec::new()
            }
        };
        let text = "Include conf.d/work\nHost home\n  HostName h\n";
        let expanded = expand_includes(text, Path::new("/home/me/.ssh"), &read, 0);
        let hosts = parse(&expanded);
        assert_eq!(
            hosts.iter().map(|h| h.alias.as_str()).collect::<Vec<_>>(),
            ["work", "home"]
        );
    }

    #[test]
    // Ticket: remote19.
    fn the_windows_ssh_folder_comes_from_userprofile_first() {
        let env = |k: &str| match k {
            "HOME" => Some(std::ffi::OsString::from("/msys/home")),
            "USERPROFILE" => Some(std::ffi::OsString::from("C:\\Users\\me")),
            _ => None,
        };
        assert_eq!(home_from(&env, true), Some(PathBuf::from("C:\\Users\\me")));
        assert_eq!(home_from(&env, false), Some(PathBuf::from("/msys/home")));
    }
}
