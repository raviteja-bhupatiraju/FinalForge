//! Dev containers: `.devcontainer/devcontainer.json` read (JSON with
//! comments, as the Dev Containers specification allows), and the
//! `docker` / `podman` command lines that build the image, start a
//! container with the project folder bind-mounted, find it again, and run
//! the lifecycle commands in it.  Pure text in, command lines out; the
//! feature runs them.
//!
//! Supported: `image`, `build` (`dockerfile`, `context`, `args`, `target`),
//! `workspaceFolder`, `workspaceMount`, `mounts`, `forwardPorts`,
//! `containerUser`, `remoteUser`, `containerEnv`, `remoteEnv`, `runArgs`,
//! `init`, `privileged`, `capAdd`, `securityOpt` and the `onCreateCommand`,
//! `postCreateCommand`, `postStartCommand` and `postAttachCommand`
//! lifecycle commands.  Not supported (reported, not ignored silently):
//! Docker Compose configurations and Dev Container Features.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::transport::{Engine, Transport};
use super::wsl::{sh_line, sh_quote};

/// `text` as JSON: `//` and `/* */` comments dropped (not inside strings)
/// and trailing commas removed.
pub fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_str = false;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                out.push(c);
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            ',' => {
                // A trailing comma: the next significant character closes a list or object.
                let mut j = i + 1;
                loop {
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'/') {
                        while j < chars.len() && chars[j] != '\n' {
                            j += 1;
                        }
                    } else if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'*') {
                        j += 2;
                        while j + 1 < chars.len() && !(chars[j] == '*' && chars[j + 1] == '/') {
                            j += 1;
                        }
                        j += 2;
                    } else {
                        break;
                    }
                }
                if !matches!(chars.get(j), Some('}') | Some(']')) {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

/// A lifecycle command: a shell line, an argument list, or named commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    Shell(String),
    Args(Vec<String>),
    Named(Vec<(String, Cmd)>),
}

impl Cmd {
    fn from_json(v: &Value) -> Option<Cmd> {
        match v {
            Value::String(s) if !s.trim().is_empty() => Some(Cmd::Shell(s.clone())),
            Value::Array(a) => {
                let args: Vec<String> = a
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect();
                (!args.is_empty()).then_some(Cmd::Args(args))
            }
            Value::Object(o) => {
                let named: Vec<(String, Cmd)> = o
                    .iter()
                    .filter_map(|(k, v)| Cmd::from_json(v).map(|c| (k.clone(), c)))
                    .collect();
                (!named.is_empty()).then_some(Cmd::Named(named))
            }
            _ => None,
        }
    }

    /// The shell lines to run, in order.
    pub fn lines(&self) -> Vec<String> {
        match self {
            Cmd::Shell(s) => vec![s.clone()],
            Cmd::Args(a) => vec![sh_line(&a[0], &a[1..])],
            Cmd::Named(n) => n.iter().flat_map(|(_, c)| c.lines()).collect(),
        }
    }
}

/// A forwarded port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortSpec {
    pub port: u16,
    /// `db:5432` names a service of a Compose setup; shown as given.
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildSpec {
    pub dockerfile: String,
    pub context: String,
    pub args: Vec<(String, String)>,
    pub target: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DevContainer {
    pub name: Option<String>,
    pub image: Option<String>,
    pub build: Option<BuildSpec>,
    pub workspace_folder: Option<String>,
    pub workspace_mount: Option<String>,
    pub mounts: Vec<String>,
    pub forward_ports: Vec<PortSpec>,
    pub container_user: Option<String>,
    pub remote_user: Option<String>,
    pub container_env: Vec<(String, String)>,
    pub remote_env: Vec<(String, String)>,
    pub run_args: Vec<String>,
    pub init: bool,
    pub privileged: bool,
    pub cap_add: Vec<String>,
    pub security_opt: Vec<String>,
    pub on_create: Option<Cmd>,
    pub post_create: Option<Cmd>,
    pub post_start: Option<Cmd>,
    pub post_attach: Option<Cmd>,
    /// Things in the file this IDE does not apply (shown to the person).
    pub warnings: Vec<String>,
    /// A Docker Compose configuration (not supported).
    pub compose: bool,
    /// The container stops when the IDE leaves it (`shutdownAction`: `stopContainer`, the
    /// default; `none` leaves it running).
    pub stop_on_exit: bool,
}

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

fn strings_of(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn pairs_of(v: &Value, key: &str) -> Vec<(String, String)> {
    v.get(key)
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// `devcontainer.json`'s text as a configuration.
pub fn parse(text: &str) -> Result<DevContainer, String> {
    // A byte order mark (Windows editors write one) is not JSON.
    let v: Value = serde_json::from_str(&strip_jsonc(text.trim_start_matches('\u{feff}')))
        .map_err(|e| format!("devcontainer.json is not valid JSON: {e}"))?;
    if !v.is_object() {
        return Err("devcontainer.json must hold a JSON object.".into());
    }
    let mut d = DevContainer {
        name: str_of(&v, "name"),
        image: str_of(&v, "image"),
        workspace_folder: str_of(&v, "workspaceFolder"),
        workspace_mount: str_of(&v, "workspaceMount"),
        container_user: str_of(&v, "containerUser"),
        remote_user: str_of(&v, "remoteUser"),
        container_env: pairs_of(&v, "containerEnv"),
        remote_env: pairs_of(&v, "remoteEnv"),
        run_args: strings_of(&v, "runArgs"),
        init: v.get("init").and_then(Value::as_bool).unwrap_or(false),
        privileged: v
            .get("privileged")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        cap_add: strings_of(&v, "capAdd"),
        security_opt: strings_of(&v, "securityOpt"),
        on_create: v.get("onCreateCommand").and_then(Cmd::from_json),
        post_create: v.get("postCreateCommand").and_then(Cmd::from_json),
        post_start: v.get("postStartCommand").and_then(Cmd::from_json),
        post_attach: v.get("postAttachCommand").and_then(Cmd::from_json),
        stop_on_exit: str_of(&v, "shutdownAction").is_none_or(|a| a != "none"),
        ..DevContainer::default()
    };
    if let Some(b) = v.get("build").filter(|b| b.is_object()) {
        d.build = Some(BuildSpec {
            dockerfile: str_of(b, "dockerfile").unwrap_or_else(|| "Dockerfile".into()),
            context: str_of(b, "context").unwrap_or_else(|| ".".into()),
            args: pairs_of(b, "args"),
            target: str_of(b, "target"),
        });
    } else if let Some(df) = str_of(&v, "dockerFile") {
        // The older spelling.
        d.build = Some(BuildSpec {
            dockerfile: df,
            context: str_of(&v, "context").unwrap_or_else(|| ".".into()),
            args: Vec::new(),
            target: None,
        });
    }
    for m in v
        .get("mounts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match m {
            Value::String(s) => d.mounts.push(s.clone()),
            Value::Object(o) => {
                let get = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default();
                d.mounts.push(format!(
                    "type={},source={},target={}",
                    if get("type").is_empty() {
                        "bind"
                    } else {
                        get("type")
                    },
                    get("source"),
                    get("target")
                ));
            }
            _ => {}
        }
    }
    for p in v
        .get("forwardPorts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match p {
            Value::Number(n) => {
                if let Some(port) = n.as_u64().and_then(|n| u16::try_from(n).ok()) {
                    d.forward_ports.push(PortSpec {
                        port,
                        label: port.to_string(),
                    });
                }
            }
            Value::String(s) => {
                if let Some(port) = s.rsplit(':').next().and_then(|x| x.parse().ok()) {
                    d.forward_ports.push(PortSpec {
                        port,
                        label: s.clone(),
                    });
                }
            }
            _ => {}
        }
    }
    if v.get("dockerComposeFile").is_some() {
        d.compose = true;
    }
    if v.get("features")
        .and_then(Value::as_object)
        .is_some_and(|f| !f.is_empty())
    {
        d.warnings.push("The \"features\" are not installed by Final Forge: put what they add into the image or the Dockerfile.".into());
    }
    if v.get("initializeCommand").is_some() {
        d.warnings
            .push("\"initializeCommand\" runs on the host and is skipped.".into());
    }
    Ok(d)
}

/// Reads and parses a file.
pub fn load(path: &Path) -> Result<DevContainer, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    parse(&text)
}

/// The configuration of the project in `root`: `.devcontainer/devcontainer.json`,
/// `.devcontainer.json`, or the first `.devcontainer/<name>/devcontainer.json`.
pub fn find_config(root: &Path) -> Option<PathBuf> {
    let a = root.join(".devcontainer").join("devcontainer.json");
    if a.is_file() {
        return Some(a);
    }
    let b = root.join(".devcontainer.json");
    if b.is_file() {
        return Some(b);
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(root.join(".devcontainer"))
        .ok()?
        .flatten()
        .map(|e| e.path().join("devcontainer.json"))
        .filter(|p| p.is_file())
        .collect();
    subs.sort();
    subs.into_iter().next()
}

/// FNV-1a of `s`, 8 hex digits: a stable short name part.
fn short_hash(s: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    format!("{h:08x}")
}

fn basename(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "workspace".into())
}

fn slug(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    t.trim_matches('-').to_string()
}

impl DevContainer {
    /// Whether this configuration can be started here.
    pub fn check(&self) -> Result<(), String> {
        if self.compose {
            return Err("This dev container uses Docker Compose (dockerComposeFile), which Final Forge cannot start yet. Use \"image\" or \"build\" instead, or start the services yourself.".into());
        }
        if self.image.is_none() && self.build.is_none() {
            return Err("devcontainer.json needs an \"image\" or a \"build\" section.".into());
        }
        Ok(())
    }

    /// Where the project is inside the container.
    pub fn workspace_target(&self, local_root: &Path) -> String {
        let default = format!("/workspaces/{}", basename(local_root));
        match &self.workspace_folder {
            Some(w) => self.expand(w, local_root, &default),
            None => default,
        }
    }

    /// `${localWorkspaceFolder}` and its relatives expanded in `s`.
    pub fn expand(&self, s: &str, local_root: &Path, container_ws: &str) -> String {
        let local = local_root.to_string_lossy();
        let mut out = String::new();
        let mut rest = s;
        while let Some(start) = rest.find("${") {
            out.push_str(&rest[..start]);
            let Some(end) = rest[start..].find('}') else {
                out.push_str(&rest[start..]);
                rest = "";
                break;
            };
            let var = &rest[start + 2..start + end];
            let value = match var {
                "localWorkspaceFolder" => local.to_string(),
                "localWorkspaceFolderBasename" => basename(local_root),
                "containerWorkspaceFolder" => container_ws.to_string(),
                "containerWorkspaceFolderBasename" => container_ws
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_string(),
                v if v.starts_with("localEnv:") || v.starts_with("env:") => {
                    let spec = v.split_once(':').map_or("", |x| x.1);
                    let (name, default) = spec.split_once(':').unwrap_or((spec, ""));
                    std::env::var(name).unwrap_or_else(|_| default.to_string())
                }
                // Resolved inside the container: left for its shell.
                other => format!("${{{other}}}"),
            };
            out.push_str(&value);
            rest = &rest[start + end + 1..];
        }
        out.push_str(rest);
        out
    }

    /// The container's name: the same for the same folder, so it is found again.
    pub fn container_name(&self, local_root: &Path) -> String {
        format!(
            "final-forge-{}-{}",
            slug(&basename(local_root)),
            short_hash(&local_root.to_string_lossy())
        )
    }

    /// The tag of the image built from the `build` section.
    pub fn image_tag(&self, local_root: &Path) -> String {
        format!(
            "final-forge-dev/{}:{}",
            slug(&basename(local_root)),
            short_hash(&local_root.to_string_lossy())
        )
    }

    /// The image the container runs: `image`, or the tag of the build.
    pub fn image_name(&self, local_root: &Path) -> String {
        match (&self.image, &self.build) {
            (_, Some(_)) => self.image_tag(local_root),
            (Some(i), None) => i.clone(),
            (None, None) => String::new(),
        }
    }

    /// `docker build ...` for the `build` section (`config_dir` holds devcontainer.json).
    pub fn build_args(&self, config_dir: &Path, local_root: &Path) -> Option<Vec<String>> {
        let b = self.build.as_ref()?;
        let context = config_dir.join(&b.context);
        let dockerfile = config_dir.join(&b.dockerfile);
        let mut a = vec![
            "build".to_string(),
            "-t".into(),
            self.image_tag(local_root),
            "-f".into(),
            dockerfile.to_string_lossy().into_owned(),
        ];
        for (k, v) in &b.args {
            a.extend(["--build-arg".into(), format!("{k}={v}")]);
        }
        if let Some(t) = &b.target {
            a.extend(["--target".into(), t.clone()]);
        }
        a.push(context.to_string_lossy().into_owned());
        Some(a)
    }

    /// `docker run -d ...`: a container that stays up with the project
    /// folder mounted, the forwarded ports published on localhost.
    pub fn run_args(&self, engine: Engine, local_root: &Path) -> Vec<String> {
        let ws = self.workspace_target(local_root);
        let local = local_root.to_string_lossy().into_owned();
        let mut a: Vec<String> = vec![
            "run".into(),
            "-d".into(),
            "--name".into(),
            self.container_name(local_root),
        ];
        a.extend([
            "--label".into(),
            format!("devcontainer.local_folder={local}"),
        ]);
        a.extend(["--label".into(), "final-forge.devcontainer=1".into()]);
        if self.init {
            a.push("--init".into());
        }
        if self.privileged {
            a.push("--privileged".into());
        }
        for c in &self.cap_add {
            a.extend(["--cap-add".into(), c.clone()]);
        }
        for s in &self.security_opt {
            a.extend(["--security-opt".into(), s.clone()]);
        }
        let user = self.container_user.clone();
        if let Some(u) = &user {
            a.extend(["-u".into(), u.clone()]);
        }
        if engine == Engine::Podman
            && user.is_none()
            && self.remote_user.as_deref().is_some_and(|u| u != "root")
        {
            // The files of the mounted folder stay the person's own.
            a.push("--userns=keep-id".into());
        }
        let mount = match &self.workspace_mount {
            Some(m) => self.expand(m, local_root, &ws),
            None => {
                // A comma or quote in a path would split the option (REMOTE-29); Docker
                // reads CSV fields, Podman does not support the quoting.
                let field = |k: &str, v: &str| {
                    if engine != Engine::Podman && v.contains([',', '"']) {
                        format!("\"{k}={}\"", v.replace('"', "\"\""))
                    } else {
                        format!("{k}={v}")
                    }
                };
                format!(
                    "type=bind,{},{}",
                    field("source", &local),
                    field("target", &ws)
                )
            }
        };
        a.extend(["--mount".into(), mount]);
        for m in &self.mounts {
            a.extend(["--mount".into(), self.expand(m, local_root, &ws)]);
        }
        for (k, v) in &self.container_env {
            a.extend([
                "-e".into(),
                format!("{k}={}", self.expand(v, local_root, &ws)),
            ]);
        }
        for p in &self.forward_ports {
            a.extend(["-p".into(), format!("127.0.0.1:{0}:{0}", p.port)]);
        }
        a.extend(
            self.run_args
                .iter()
                .map(|r| self.expand(r, local_root, &ws)),
        );
        a.push(self.image_name(local_root));
        a.extend([
            "/bin/sh".into(),
            "-c".into(),
            "trap 'exit 0' TERM; while sleep 1000 & wait $!; do :; done".into(),
        ]);
        a
    }

    /// `docker ps -a -q --filter label=...`: the container of this folder, if made.
    /// The engine arguments that stop the container when the IDE leaves it (none: `shutdownAction`
    /// is `none`).
    pub fn stop_args(&self, local_root: &Path) -> Option<Vec<String>> {
        self.stop_on_exit
            .then(|| vec!["stop".into(), self.container_name(local_root)])
    }

    pub fn find_args(local_root: &Path) -> Vec<String> {
        vec![
            "ps".into(),
            "-a".into(),
            "-q".into(),
            "--filter".into(),
            format!(
                "label=devcontainer.local_folder={}",
                local_root.to_string_lossy()
            ),
        ]
    }

    /// Where programs run once the container is up.
    pub fn transport(&self, engine: Engine, local_root: &Path) -> Transport {
        Transport::Container {
            engine,
            container: self.container_name(local_root),
            user: self
                .remote_user
                .clone()
                .or_else(|| self.container_user.clone()),
        }
    }

    /// `(label, script)` of the lifecycle commands to run after the first
    /// create (`first`) or after every start.
    pub fn lifecycle(&self, first: bool) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let mut add = |label: &'static str, c: &Option<Cmd>| {
            if let Some(c) = c {
                out.push((label, c.lines().join(" && ")));
            }
        };
        if first {
            add("onCreateCommand", &self.on_create);
            add("postCreateCommand", &self.post_create);
        }
        add("postStartCommand", &self.post_start);
        add("postAttachCommand", &self.post_attach);
        out
    }

    /// The `remoteEnv` as a script prefix (`export A=1; `).
    pub fn remote_env_script(&self, local_root: &Path) -> String {
        let ws = self.workspace_target(local_root);
        let env: Vec<(String, String)> = self
            .remote_env
            .iter()
            .map(|(k, v)| (k.clone(), self.expand(v, local_root, &ws)))
            .collect();
        let mut s = String::new();
        super::wsl::export_env(&mut s, &env);
        s
    }
}

/// `docker volume`-style quoting helper for messages: the command a person
/// could run by hand.
pub fn shown(engine: Engine, args: &[String]) -> String {
    format!(
        "{} {}",
        engine.program(),
        args.iter()
            .map(|a| sh_quote(a))
            .collect::<Vec<_>>()
            .join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
// Rust development
{
  "name": "Rust Dev", /* the title */
  "image": "mcr.microsoft.com/devcontainers/rust:1-bookworm",
  "forwardPorts": [3000, "db:5432",],
  "remoteUser": "vscode",
  "containerEnv": { "RUST_LOG": "debug", "SRC": "${localWorkspaceFolderBasename}" },
  "mounts": [ "source=cargo-cache,target=/usr/local/cargo/registry,type=volume",
              { "type": "bind", "source": "${localEnv:HOME}/.ssh", "target": "/home/vscode/.ssh" } ],
  "postCreateCommand": ["cargo", "fetch"],
  "postStartCommand": { "a": "echo a", "b": "echo b" },
  "runArgs": ["--cap-add=SYS_PTRACE"],
  "capAdd": ["SYS_PTRACE"],
  "features": { "ghcr.io/devcontainers/features/git:1": {} },
  "customizations": { "vscode": { "extensions": ["rust-lang.rust-analyzer"] } },
}
"#;

    #[test]
    fn comments_and_trailing_commas_go_but_strings_stay() {
        let s = strip_jsonc(
            "{ \"u\": \"http://x//y\", /* c */ \"a\": [1, 2,], // end\n \"b\": \"/* not */\",\n}",
        );
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["u"], "http://x//y");
        assert_eq!(v["a"].as_array().unwrap().len(), 2);
        assert_eq!(v["b"], "/* not */");
    }

    #[test]
    fn the_sample_is_read() {
        let d = parse(SAMPLE).unwrap();
        assert_eq!(d.name.as_deref(), Some("Rust Dev"));
        assert_eq!(
            d.image.as_deref(),
            Some("mcr.microsoft.com/devcontainers/rust:1-bookworm")
        );
        assert_eq!(
            d.forward_ports,
            vec![
                PortSpec {
                    port: 3000,
                    label: "3000".into()
                },
                PortSpec {
                    port: 5432,
                    label: "db:5432".into()
                }
            ]
        );
        assert_eq!(d.remote_user.as_deref(), Some("vscode"));
        assert_eq!(d.mounts.len(), 2);
        assert!(d.mounts[1].starts_with("type=bind,source="));
        assert_eq!(
            d.post_create,
            Some(Cmd::Args(vec!["cargo".into(), "fetch".into()]))
        );
        assert_eq!(d.warnings.len(), 1);
        assert!(d.check().is_ok());
    }

    #[test]
    fn compose_and_empty_configurations_are_refused() {
        assert!(
            parse(r#"{"dockerComposeFile": "docker-compose.yml", "service": "app"}"#)
                .unwrap()
                .check()
                .unwrap_err()
                .contains("Compose")
        );
        assert!(parse("{}").unwrap().check().unwrap_err().contains("image"));
        assert!(parse("[1]").is_err());
        assert!(parse("{ nope").is_err());
    }

    #[test]
    fn variables_expand() {
        let d = parse(SAMPLE).unwrap();
        let root = Path::new("/home/me/projects/app");
        assert_eq!(d.workspace_target(root), "/workspaces/app");
        assert_eq!(
            d.expand(
                "${localWorkspaceFolder}/x:${containerWorkspaceFolder}:${containerEnv:Q}",
                root,
                "/workspaces/app"
            ),
            "/home/me/projects/app/x:/workspaces/app:${containerEnv:Q}"
        );
        let d2 =
            parse(r#"{"image":"a","workspaceFolder":"/work/${localWorkspaceFolderBasename}"}"#)
                .unwrap();
        assert_eq!(d2.workspace_target(root), "/work/app");
    }

    #[test]
    // Ticket: remote29.
    fn a_project_path_with_a_comma_is_mounted_whole() {
        let d = parse(SAMPLE).unwrap();
        let root = Path::new("/home/me/Acme, Inc/app");
        let a = d.run_args(Engine::Docker, root);
        assert!(a.windows(2).any(|w| w[0] == "--mount"
            && w[1].starts_with("type=bind,\"source=/home/me/Acme, Inc/app\",")));
    }

    #[test]
    fn docker_run_mounts_the_folder_and_publishes_ports() {
        let d = parse(SAMPLE).unwrap();
        let root = Path::new("/home/me/projects/app");
        let a = d.run_args(Engine::Docker, root);
        let name = d.container_name(root);
        assert_eq!(&a[..4], ["run", "-d", "--name", name.as_str()]);
        assert!(a.windows(2).any(|w| w[0] == "--mount"
            && w[1] == "type=bind,source=/home/me/projects/app,target=/workspaces/app"));
        assert!(a.windows(2).any(|w| w == ["-p", "127.0.0.1:3000:3000"]));
        assert!(a.windows(2).any(|w| w == ["-e", "SRC=app"]));
        assert!(a.windows(2).any(|w| w == ["--cap-add", "SYS_PTRACE"]));
        assert!(a.contains(&"--cap-add=SYS_PTRACE".to_string()));
        let image_at = a
            .iter()
            .position(|x| x == "mcr.microsoft.com/devcontainers/rust:1-bookworm")
            .unwrap();
        assert_eq!(a[image_at + 1], "/bin/sh");
        assert!(!a.contains(&"--userns=keep-id".to_string()));
        assert!(
            d.run_args(Engine::Podman, root)
                .contains(&"--userns=keep-id".to_string())
        );
    }

    #[test]
    fn container_names_are_stable_and_distinct() {
        let d = DevContainer::default();
        let a = d.container_name(Path::new("/a/app"));
        assert_eq!(a, d.container_name(Path::new("/a/app")));
        assert_ne!(a, d.container_name(Path::new("/b/app")));
        assert!(a.starts_with("final-forge-app-"));
        assert!(
            DevContainer::find_args(Path::new("/a/app"))
                .contains(&"label=devcontainer.local_folder=/a/app".to_string())
        );
    }

    #[test]
    fn builds_use_the_config_folder() {
        let d = parse(r#"{"build": {"dockerfile": "Dockerfile", "context": "..", "args": {"V": "1"}, "target": "dev"}}"#).unwrap();
        let root = Path::new("/p/app");
        let a = d
            .build_args(Path::new("/p/app/.devcontainer"), root)
            .unwrap();
        assert_eq!(a[0], "build");
        // Paths are joined the host's way (`\` on Windows).
        let dockerfile = Path::new("/p/app/.devcontainer")
            .join("Dockerfile")
            .to_string_lossy()
            .into_owned();
        assert!(a.windows(2).any(|w| w[0] == "-f" && w[1] == dockerfile));
        assert!(a.windows(2).any(|w| w == ["--build-arg", "V=1"]));
        assert!(a.windows(2).any(|w| w == ["--target", "dev"]));
        assert_eq!(
            a.last().unwrap(),
            &Path::new("/p/app/.devcontainer")
                .join("..")
                .to_string_lossy()
                .into_owned()
        );
        assert_eq!(d.image_name(root), d.image_tag(root));
        assert!(
            parse(r#"{"image":"x"}"#)
                .unwrap()
                .build_args(Path::new("/"), root)
                .is_none()
        );
    }

    #[test]
    fn the_container_stops_when_the_ide_leaves_it_unless_told_otherwise() {
        let root = Path::new("/p/app");
        let dc = parse(r#"{"image": "alpine"}"#).unwrap();
        assert_eq!(
            dc.stop_args(root),
            Some(vec!["stop".to_string(), dc.container_name(root)]),
            "stopContainer is the default"
        );
        let stop = parse(r#"{"image": "alpine", "shutdownAction": "stopContainer"}"#).unwrap();
        assert!(stop.stop_args(root).is_some());
        let keep = parse(r#"{"image": "alpine", "shutdownAction": "none"}"#).unwrap();
        assert_eq!(keep.stop_args(root), None);
    }

    #[test]
    fn lifecycle_commands_run_in_order() {
        let d = parse(SAMPLE).unwrap();
        let first = d.lifecycle(true);
        assert_eq!(
            first.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
            ["postCreateCommand", "postStartCommand"]
        );
        assert_eq!(first[0].1, "cargo fetch");
        assert_eq!(first[1].1, "echo a && echo b");
        assert_eq!(d.lifecycle(false).len(), 1);
    }

    #[test]
    fn the_exec_transport_runs_as_the_remote_user() {
        let d = parse(SAMPLE).unwrap();
        let t = d.transport(Engine::Docker, Path::new("/p/app"));
        assert_eq!(
            t,
            Transport::Container {
                engine: Engine::Docker,
                container: d.container_name(Path::new("/p/app")),
                user: Some("vscode".into())
            }
        );
    }

    #[test]
    fn the_configuration_is_found_in_its_usual_places() {
        let dir = std::env::temp_dir().join(format!("rs-devc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".devcontainer/two")).unwrap();
        assert!(find_config(&dir).is_none());
        std::fs::write(dir.join(".devcontainer/two/devcontainer.json"), "{}").unwrap();
        assert_eq!(
            find_config(&dir),
            Some(dir.join(".devcontainer/two/devcontainer.json"))
        );
        std::fs::write(dir.join(".devcontainer.json"), "{}").unwrap();
        assert_eq!(find_config(&dir), Some(dir.join(".devcontainer.json")));
        std::fs::write(dir.join(".devcontainer/devcontainer.json"), "{}").unwrap();
        assert_eq!(
            find_config(&dir),
            Some(dir.join(".devcontainer/devcontainer.json"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
