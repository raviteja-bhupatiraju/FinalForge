//! Run configurations: named ways to run a project (program, arguments,
//! working folder, environment, build configuration, cargo features and
//! target, which binary or example), kept in the project's
//! `.rust-studio/run.toml` so they travel with it.  Any language: a Nim
//! or Zig project's configuration runs the program its build makes (or
//! the one named) the same way.
//!
//! ```toml
//! active = "server"
//!
//! [[configuration]]
//! name = "server"
//! args = "--port 8080"
//! env = { RUST_LOG = "debug" }
//! profile = "release"
//! features = "tls"
//! bin = "server"
//! host = "wsl:Arch"     # build and run inside WSL (empty: here)
//! ```
//!
//! Rust projects also get a configuration per binary and example found in
//! the sources ([`discover`]); they are not written to the file until
//! edited.

use std::path::{Path, PathBuf};

use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, value};

/// The file, in the project's `.rust-studio` folder.
pub const FILE: &str = "run.toml";

/// Where the program's output goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Console {
    /// The Output pane (Ctrl+F2 stops the program).
    #[default]
    Output,
    /// A tab of the integrated terminal (the program can read input).
    Terminal,
}

/// A named way to run the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunConfig {
    pub name: String,
    /// The program to run; empty: the one the build makes.
    pub program: String,
    /// Its arguments (quote ones with spaces).
    pub args: String,
    /// The working folder (relative to the project); empty: the project.
    pub cwd: String,
    pub env: Vec<(String, String)>,
    /// The build configuration (`dev`, `release`, a custom profile);
    /// empty: the one chosen in the status bar.
    pub profile: String,
    /// Cargo features, space or comma separated.
    pub features: String,
    pub no_default_features: bool,
    /// A target triple (`x86_64-pc-windows-gnu`); empty: the host.
    pub target: String,
    /// A binary target to build and run; empty: the project's own.
    pub bin: String,
    /// An example to build and run instead of a binary.
    pub example: String,
    /// Build before launching.
    pub build: bool,
    pub console: Console,
    /// Where it builds and runs: empty here, `wsl:<distro>` inside a WSL
    /// distribution ([`crate::remote::Target`]).
    pub host: String,
    /// Steps that run (and must succeed) before the launch: `task:<label>` runs a task,
    /// `config:<name>` builds another configuration (after its own steps).
    pub before: Vec<String>,
    /// Names of configurations this one starts together (a compound); each is built and
    /// launched in order, Stop ends them all.  Empty: an ordinary configuration.
    pub compound: Vec<String>,
    /// Found in the sources, not in the file.
    pub discovered: bool,
}

impl RunConfig {
    pub fn new(name: &str) -> Self {
        RunConfig {
            name: name.to_string(),
            build: true,
            ..Default::default()
        }
    }

    /// Where it builds and runs.
    pub fn target_host(&self) -> crate::remote::Target {
        crate::remote::Target::parse(&self.host)
    }

    /// The WSL distribution it runs in (`None`: here).
    pub fn wsl_distro(&self) -> Option<String> {
        self.target_host().distro().map(str::to_string)
    }

    /// The features as a list.
    pub fn feature_list(&self) -> Vec<String> {
        self.features
            .split([' ', ','])
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// The arguments of `cargo build` (after `build`) for this
    /// configuration, `profile` being the one to use when it names none.
    pub fn cargo_build_args(&self, default_profile: &str) -> Vec<String> {
        let mut args: Vec<String> = vec![
            "build".into(),
            "--message-format=json".into(),
            "--color=never".into(),
        ];
        args.extend(crate::configs::cargo_profile_args(
            self.effective_profile(default_profile),
        ));
        let features = self.feature_list();
        if !features.is_empty() {
            args.push("--features".into());
            args.push(features.join(","));
        }
        if self.no_default_features {
            args.push("--no-default-features".into());
        }
        if !self.target.trim().is_empty() {
            args.push("--target".into());
            args.push(self.target.trim().to_string());
        }
        if !self.example.trim().is_empty() {
            args.push("--example".into());
            args.push(self.example.trim().to_string());
        } else if !self.bin.trim().is_empty() {
            args.push("--bin".into());
            args.push(self.bin.trim().to_string());
        }
        args
    }

    pub fn effective_profile<'a>(&'a self, default: &'a str) -> &'a str {
        if self.profile.trim().is_empty() {
            default
        } else {
            self.profile.trim()
        }
    }

    /// The program the build makes that this configuration wants.
    pub fn wanted(&self) -> super::cargo::Wanted {
        if !self.example.trim().is_empty() {
            super::cargo::Wanted::Example(self.example.trim().to_string())
        } else if !self.bin.trim().is_empty() {
            super::cargo::Wanted::Bin(self.bin.trim().to_string())
        } else {
            super::cargo::Wanted::Main
        }
    }

    /// How it launches in project `root`: the program (`None`: the
    /// build's), its arguments, working folder and environment.  The
    /// debugger launches the same way.
    pub fn launch(&self, root: &Path) -> Launch {
        Launch {
            program: (!self.program.trim().is_empty()).then(|| super::resolve(root, &self.program)),
            args: crate::cmdline::split_args(&self.args),
            cwd: super::resolve(root, &self.cwd),
            env: self.env.clone(),
        }
    }

    /// A one-line summary (the combo's hint, the status bar).
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.example.is_empty() {
            parts.push(format!("example {}", self.example));
        } else if !self.bin.is_empty() {
            parts.push(format!("bin {}", self.bin));
        }
        if !self.program.is_empty() {
            parts.push(self.program.clone());
        }
        if !self.args.is_empty() {
            parts.push(format!("args: {}", self.args));
        }
        if !self.profile.is_empty() {
            parts.push(crate::configs::display_name(&self.profile));
        }
        if !self.features.is_empty() {
            parts.push(format!("features: {}", self.features));
        }
        if !self.target.is_empty() {
            parts.push(self.target.clone());
        }
        if !self.env.is_empty() {
            parts.push(format!("{} env var(s)", self.env.len()));
        }
        if self.console == Console::Terminal {
            parts.push("in the terminal".into());
        }
        if let Some(d) = self.wsl_distro() {
            parts.push(format!("in WSL {d}"));
        }
        if parts.is_empty() {
            "the project's program".into()
        } else {
            parts.join(", ")
        }
    }
}

/// One before-launch step of a configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BeforeStep {
    /// `task:<label>`: run a task (Run > Run Task) and wait for it.
    Task(String),
    /// `config:<name>`: build another configuration (after its own steps) and wait.
    Config(String),
}

impl BeforeStep {
    /// Reads `task:fmt` or `config:server` (`None`: neither form).
    pub fn parse(text: &str) -> Option<BeforeStep> {
        let (kind, name) = text.trim().split_once(':')?;
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        match kind.trim().to_ascii_lowercase().as_str() {
            "task" => Some(BeforeStep::Task(name.to_string())),
            "config" => Some(BeforeStep::Config(name.to_string())),
            _ => None,
        }
    }

    /// The text form (`task:fmt`).
    pub fn text(&self) -> String {
        match self {
            BeforeStep::Task(n) => format!("task:{n}"),
            BeforeStep::Config(n) => format!("config:{n}"),
        }
    }
}

/// One step of a launch plan ([`RunConfigs::plan`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanStep {
    /// Run the task with this label.
    Task(String),
    /// Build the configuration with this name (nothing is launched).
    Build(String),
    /// Build (when it asks) and launch the configuration with this name.
    Launch(String),
}

impl PlanStep {
    /// How a message names the step (`task:fmt`, `config:server`, `launch server`).
    pub fn label(&self) -> String {
        match self {
            PlanStep::Task(n) => format!("task:{n}"),
            PlanStep::Build(n) => format!("config:{n}"),
            PlanStep::Launch(n) => format!("launch {n}"),
        }
    }
}

/// A comma separated list as items (empty ones dropped).
pub fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// How a configuration launches its program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    pub program: Option<PathBuf>,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

/// A project's configurations and the active one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunConfigs {
    pub configs: Vec<RunConfig>,
    /// The active configuration's name (empty: the default run).
    pub active: String,
    /// Why `run.toml` could not be read (set by [`load_reporting`]): the configurations in it
    /// are then not in `configs`.
    pub load_error: Option<String>,
}

impl RunConfigs {
    pub fn active(&self) -> Option<&RunConfig> {
        if self.active.is_empty() {
            return None;
        }
        self.configs.iter().find(|c| c.name == self.active)
    }

    pub fn by_name(&self, name: &str) -> Option<&RunConfig> {
        self.configs.iter().find(|c| c.name == name)
    }

    /// The saved ones (not the discovered).
    pub fn saved(&self) -> Vec<RunConfig> {
        self.configs
            .iter()
            .filter(|c| !c.discovered)
            .cloned()
            .collect()
    }

    /// Adds the discovered configurations whose names are not taken.
    pub fn merge_discovered(&mut self, found: Vec<RunConfig>) {
        for f in found {
            if !self.configs.iter().any(|c| c.name == f.name) {
                self.configs.push(f);
            }
        }
    }

    /// The steps that start `origin`: its before-launch steps (a `config:` step brings its own
    /// steps first), then, for a compound, each member's steps and launch, else its own launch.
    /// A step that appears twice runs once.  Errors name the problem (a cycle, an unknown
    /// configuration, a malformed step, a compound inside a compound).
    pub fn plan(&self, origin: &RunConfig) -> Result<Vec<PlanStep>, String> {
        let mut out: Vec<PlanStep> = Vec::new();
        let mut push = |out: &mut Vec<PlanStep>, s: PlanStep| {
            if !matches!(s, PlanStep::Launch(_)) && out.contains(&s) {
                return;
            }
            out.push(s);
        };
        let mut stack = vec![origin.name.clone()];
        self.before_steps(origin, &mut stack, &mut out, &mut push)?;
        if origin.compound.is_empty() {
            push(&mut out, PlanStep::Launch(origin.name.clone()));
            return Ok(out);
        }
        for m in &origin.compound {
            let cfg = self.lookup(m).ok_or_else(|| {
                format!("compound {} lists {m}, which does not exist", origin.name)
            })?;
            if !cfg.compound.is_empty() {
                return Err(format!(
                    "compound {} lists {m}, which is a compound itself",
                    origin.name
                ));
            }
            if m.eq_ignore_ascii_case(&origin.name) {
                return Err(format!("compound {} lists itself", origin.name));
            }
            stack.push(cfg.name.clone());
            self.before_steps(cfg, &mut stack, &mut out, &mut push)?;
            stack.pop();
            push(&mut out, PlanStep::Launch(cfg.name.clone()));
        }
        Ok(out)
    }

    fn lookup(&self, name: &str) -> Option<&RunConfig> {
        self.by_name(name).or_else(|| {
            self.configs
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(name))
        })
    }

    fn before_steps(
        &self,
        cfg: &RunConfig,
        stack: &mut Vec<String>,
        out: &mut Vec<PlanStep>,
        push: &mut impl FnMut(&mut Vec<PlanStep>, PlanStep),
    ) -> Result<(), String> {
        for raw in &cfg.before {
            match BeforeStep::parse(raw) {
                None => {
                    return Err(format!(
                        "{} has the before-launch step \"{raw}\"; write task:<name> or config:<name>",
                        cfg.name
                    ));
                }
                Some(BeforeStep::Task(t)) => push(out, PlanStep::Task(t)),
                Some(BeforeStep::Config(n)) => {
                    let dep = self.lookup(&n).ok_or_else(|| {
                        format!("{} needs config:{n}, which does not exist", cfg.name)
                    })?;
                    if stack.iter().any(|s| s.eq_ignore_ascii_case(&dep.name)) {
                        return Err(format!(
                            "the before-launch steps loop: {} -> {}",
                            stack.join(" -> "),
                            dep.name
                        ));
                    }
                    stack.push(dep.name.clone());
                    self.before_steps(dep, stack, out, push)?;
                    stack.pop();
                    push(out, PlanStep::Build(dep.name.clone()));
                }
            }
        }
        Ok(())
    }

    /// Why `name` cannot name a new configuration (`None`: it can).
    pub fn invalid_name(&self, name: &str, except: Option<usize>) -> Option<String> {
        let n = name.trim();
        if n.is_empty() {
            return Some("A configuration needs a name.".into());
        }
        if self
            .configs
            .iter()
            .enumerate()
            .any(|(i, c)| Some(i) != except && c.name.eq_ignore_ascii_case(n))
        {
            return Some(format!("There is already a configuration named {n}."));
        }
        None
    }
}

/// The file of project `root`.
pub fn file_of(root: &Path) -> PathBuf {
    super::project_dir(root).join(FILE)
}

/// The configurations in a `run.toml` text.
pub fn parse(text: &str) -> RunConfigs {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return RunConfigs::default();
    };
    let s = |t: &Table, k: &str| {
        t.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let b = |t: &Table, k: &str, d: bool| t.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
    let mut configs = Vec::new();
    if let Some(arr) = doc.get("configuration").and_then(Item::as_array_of_tables) {
        for t in arr.iter() {
            let name = s(t, "name");
            if name.trim().is_empty() {
                continue;
            }
            let env = match t.get("env") {
                Some(Item::Value(v)) => v
                    .as_inline_table()
                    .map(|it| {
                        it.iter()
                            .map(|(k, v)| {
                                (
                                    k.to_string(),
                                    v.as_str().map_or_else(
                                        || v.to_string().trim().to_string(),
                                        str::to_string,
                                    ),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                Some(Item::Table(tt)) => tt
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.as_str().unwrap_or_default().to_string()))
                    .collect(),
                _ => Vec::new(),
            };
            let features = match t.get("features") {
                Some(v) if v.is_array() => v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default(),
                _ => s(t, "features"),
            };
            let list = |k: &str| -> Vec<String> {
                match t.get(k) {
                    Some(v) if v.is_array() => v
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str())
                                .map(|x| x.trim().to_string())
                                .filter(|x| !x.is_empty())
                                .collect()
                        })
                        .unwrap_or_default(),
                    _ => split_list(&s(t, k)),
                }
            };
            configs.push(RunConfig {
                before: list("before"),
                compound: list("compound"),
                name,
                program: s(t, "program"),
                args: s(t, "args"),
                cwd: s(t, "cwd"),
                env,
                profile: s(t, "profile"),
                features,
                no_default_features: b(t, "no_default_features", false),
                target: s(t, "target"),
                bin: s(t, "bin"),
                example: s(t, "example"),
                build: b(t, "build", true),
                console: if s(t, "console") == "terminal" {
                    Console::Terminal
                } else {
                    Console::Output
                },
                host: s(t, "host"),
                discovered: false,
            });
        }
    }
    let active = doc
        .get("active")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    RunConfigs {
        configs,
        active,
        load_error: None,
    }
}

/// The `run.toml` text of `configs` (the saved ones) and `active`.
pub fn to_toml(configs: &RunConfigs) -> String {
    let mut doc = DocumentMut::new();
    doc.decor_mut().set_prefix("# Run configurations of Final Forge (Run > Edit Configurations).\n# The toolbar's box picks the active one; F9 runs it.\n");
    if !configs.active.is_empty() {
        doc["active"] = value(configs.active.clone());
    }
    let mut arr = ArrayOfTables::new();
    for c in configs.configs.iter().filter(|c| !c.discovered) {
        let mut t = Table::new();
        t["name"] = value(c.name.clone());
        let mut put = |k: &str, v: &str| {
            if !v.trim().is_empty() {
                t[k] = value(v.trim().to_string());
            }
        };
        put("program", &c.program);
        put("args", &c.args);
        put("cwd", &c.cwd);
        put("profile", &c.profile);
        put("features", &c.features);
        put("target", &c.target);
        put("bin", &c.bin);
        put("example", &c.example);
        put("host", &c.host);
        for (k, list) in [("before", &c.before), ("compound", &c.compound)] {
            if !list.is_empty() {
                let mut a = toml_edit::Array::new();
                for x in list {
                    a.push(x.as_str());
                }
                t[k] = value(a);
            }
        }
        if c.no_default_features {
            t["no_default_features"] = value(true);
        }
        if !c.build {
            t["build"] = value(false);
        }
        if c.console == Console::Terminal {
            t["console"] = value("terminal");
        }
        if !c.env.is_empty() {
            let mut it = InlineTable::new();
            for (k, v) in &c.env {
                it.insert(k, v.as_str().into());
            }
            t["env"] = value(it);
        }
        arr.push(t);
    }
    if !arr.is_empty() {
        doc["configuration"] = Item::ArrayOfTables(arr);
    }
    doc.to_string()
}

/// Reads project `root`'s configurations (none: an empty set).
pub fn load(root: &Path) -> RunConfigs {
    std::fs::read_to_string(file_of(root))
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// [`load`] that keeps the reason when the file could not be read (KIT-11).
pub fn load_reporting(root: &Path) -> RunConfigs {
    match try_load(root) {
        Ok(c) => c,
        Err(e) => RunConfigs {
            load_error: Some(e),
            ..Default::default()
        },
    }
}

/// Reads project `root`'s configurations: none when there is no file, an error naming the file
/// when it cannot be read or does not parse (KIT-11), so that nobody mistakes it for "empty".
pub fn try_load(root: &Path) -> Result<RunConfigs, String> {
    let f = file_of(root);
    let text = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(RunConfigs::default()),
        Err(e) => return Err(format!("{}: {e}", f.display())),
    };
    text.parse::<DocumentMut>()
        .map_err(|e| format!("{}: {e}", f.display()))?;
    Ok(parse(&text))
}

/// Writes project `root`'s configurations.  A file that is there but does not parse is copied to
/// `run.toml.bak` first (KIT-11), so one typo never costs the user's text; the write goes through
/// a temporary file and a rename.
pub fn save(root: &Path, configs: &RunConfigs) -> std::io::Result<PathBuf> {
    let f = file_of(root);
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    if std::fs::read_to_string(&f).is_ok_and(|t| t.parse::<DocumentMut>().is_err()) {
        let mut bak = f.as_os_str().to_owned();
        bak.push(".bak");
        std::fs::copy(&f, PathBuf::from(bak))?;
    }
    ccl::fsutil::write_atomic(&f, to_toml(configs))?;
    Ok(f)
}

/// The binaries and examples of a Cargo project in `root`, as
/// configurations (`bin: name`, `example: name`).  Other languages: none.
pub fn discover(root: &Path) -> Vec<RunConfig> {
    let manifest = root.join("Cargo.toml");
    let Ok(text) = std::fs::read_to_string(&manifest) else {
        return Vec::new();
    };
    let (bins, examples) = cargo_targets(root, &text);
    // A project with one binary needs no configuration for it: F9 runs it.
    let mut out = Vec::new();
    if bins.len() > 1 {
        for b in bins {
            let mut c = RunConfig::new(&format!("bin: {b}"));
            c.bin = b;
            c.discovered = true;
            out.push(c);
        }
    }
    for e in examples {
        let mut c = RunConfig::new(&format!("example: {e}"));
        c.example = e;
        c.discovered = true;
        out.push(c);
    }
    out
}

/// The binary and example targets of the manifest `text` in `root`:
/// declared ones and the ones cargo finds by itself (`src/main.rs`,
/// `src/bin/*`, `examples/*`), sorted.
pub fn cargo_targets(root: &Path, text: &str) -> (Vec<String>, Vec<String>) {
    let doc = text.parse::<DocumentMut>().ok();
    let package = doc
        .as_ref()
        .and_then(|d| d.get("package"))
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string);
    let declared = |key: &str| -> Vec<String> {
        doc.as_ref()
            .and_then(|d| d.get(key))
            .and_then(Item::as_array_of_tables)
            .map(|a| {
                a.iter()
                    .filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let auto = |dir: PathBuf| -> Vec<String> {
        let mut v = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() && p.extension().is_some_and(|x| x == "rs") {
                    v.extend(p.file_stem().map(|s| s.to_string_lossy().into_owned()));
                } else if p.is_dir() && p.join("main.rs").is_file() {
                    v.extend(p.file_name().map(|s| s.to_string_lossy().into_owned()));
                }
            }
        }
        v
    };
    let mut bins = declared("bin");
    if let Some(p) = &package
        && root.join("src").join("main.rs").is_file()
        && !bins.contains(p)
    {
        bins.push(p.clone());
    }
    for b in auto(root.join("src").join("bin")) {
        if !bins.contains(&b) {
            bins.push(b);
        }
    }
    let mut examples = declared("example");
    for e in auto(root.join("examples")) {
        if !examples.contains(&e) {
            examples.push(e);
        }
    }
    bins.sort();
    examples.sort();
    (bins, examples)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ff-runcfg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_broken_file_is_reported_not_emptied() {
        // KIT-11
        let root = temp_root("broken");
        std::fs::create_dir_all(file_of(&root).parent().unwrap()).unwrap();
        std::fs::write(file_of(&root), "[[configuration]\nname = \"x\"\n").unwrap();
        assert!(try_load(&root).is_err());
        assert!(try_load(&temp_root("none")).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saving_over_a_broken_file_keeps_a_backup() {
        // KIT-11
        let root = temp_root("backup");
        let f = file_of(&root);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "not [ toml").unwrap();
        save(&root, &RunConfigs::default()).unwrap();
        let mut bak = f.as_os_str().to_owned();
        bak.push(".bak");
        assert_eq!(
            std::fs::read_to_string(PathBuf::from(bak)).unwrap(),
            "not [ toml"
        );
        assert!(try_load(&root).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn configurations_round_trip_through_toml() {
        let mut c = RunConfig::new("server");
        c.args = "--port 8080 \"a b\"".into();
        c.env = vec![("RUST_LOG".into(), "debug".into())];
        c.profile = "release".into();
        c.features = "tls, metrics".into();
        c.no_default_features = true;
        c.target = "x86_64-pc-windows-gnu".into();
        c.bin = "server".into();
        c.console = Console::Terminal;
        c.host = "wsl:Arch".into();
        let mut d = RunConfig::new("plain");
        d.build = false;
        d.program = "target/debug/tool.exe".into();
        let mut found = RunConfig::new("example: demo");
        found.discovered = true;
        let set = RunConfigs {
            configs: vec![c.clone(), d.clone(), found],
            active: "server".into(),
            ..Default::default()
        };
        let text = to_toml(&set);
        let back = parse(&text);
        assert_eq!(back.active, "server");
        assert_eq!(back.configs, vec![c.clone(), d], "{text}");
        assert_eq!(back.active().unwrap().name, "server");
        assert_eq!(c.feature_list(), ["tls", "metrics"]);
        assert_eq!(back.configs[0].wsl_distro().as_deref(), Some("Arch"));
        assert!(c.summary().contains("in WSL Arch"));
        assert_eq!(back.configs[1].wsl_distro(), None);
        assert_eq!(
            c.cargo_build_args("dev"),
            [
                "build",
                "--message-format=json",
                "--color=never",
                "--release",
                "--features",
                "tls,metrics",
                "--no-default-features",
                "--target",
                "x86_64-pc-windows-gnu",
                "--bin",
                "server"
            ]
        );
        let l = c.launch(Path::new("/p"));
        assert_eq!(l.args, ["--port", "8080", "a b"]);
        assert_eq!(l.cwd, Path::new("/p"));
        assert!(l.program.is_none());
    }

    #[test]
    fn before_and_compound_round_trip_and_plan() {
        let mut server = RunConfig::new("server");
        server.before = vec!["task:fmt".into(), "config:codegen".into()];
        let codegen = RunConfig::new("codegen");
        let mut client = RunConfig::new("client");
        client.before = vec!["task:fmt".into()];
        let mut both = RunConfig::new("both");
        both.compound = vec!["server".into(), "client".into()];
        let set = RunConfigs {
            configs: vec![server.clone(), codegen, client, both.clone()],
            active: String::new(),
            ..Default::default()
        };
        let text = to_toml(&set);
        assert!(
            text.contains("before = [\"task:fmt\", \"config:codegen\"]"),
            "{text}"
        );
        assert!(
            text.contains("compound = [\"server\", \"client\"]"),
            "{text}"
        );
        let back = parse(&text);
        assert_eq!(back.configs, set.configs);
        assert_eq!(
            back.plan(&server).unwrap(),
            [
                PlanStep::Task("fmt".into()),
                PlanStep::Build("codegen".into()),
                PlanStep::Launch("server".into())
            ]
        );
        // The shared task runs once; both are launched in order.
        assert_eq!(
            back.plan(&both).unwrap(),
            [
                PlanStep::Task("fmt".into()),
                PlanStep::Build("codegen".into()),
                PlanStep::Launch("server".into()),
                PlanStep::Launch("client".into())
            ]
        );
        assert_eq!(BeforeStep::parse(" Task: fmt ").unwrap().text(), "task:fmt");
        assert!(BeforeStep::parse("fmt").is_none());
        assert_eq!(split_list("a, b,,c"), ["a", "b", "c"]);
    }

    #[test]
    fn plan_rejects_loops_unknowns_and_nested_compounds() {
        let mut a = RunConfig::new("a");
        a.before = vec!["config:b".into()];
        let mut b = RunConfig::new("b");
        b.before = vec!["config:a".into()];
        let mut bad = RunConfig::new("bad");
        bad.before = vec!["fmt".into()];
        let mut c = RunConfig::new("c");
        c.compound = vec!["a".into(), "nope".into()];
        let mut d = RunConfig::new("d");
        d.compound = vec!["c".into()];
        let set = RunConfigs {
            configs: vec![a.clone(), b, bad.clone(), c.clone(), d.clone()],
            active: String::new(),
            ..Default::default()
        };
        assert!(set.plan(&a).unwrap_err().contains("loop"));
        assert!(set.plan(&bad).unwrap_err().contains("task:<name>"));
        assert!(set.plan(&d).unwrap_err().contains("compound itself"));
        let mut c2 = c;
        c2.compound = vec!["nope".into()];
        assert!(set.plan(&c2).unwrap_err().contains("does not exist"));
    }

    #[test]
    fn names_are_checked_and_garbage_is_empty() {
        let set = RunConfigs {
            configs: vec![RunConfig::new("A")],
            active: String::new(),
            ..Default::default()
        };
        assert!(set.invalid_name("a", None).is_some());
        assert!(set.invalid_name("a", Some(0)).is_none());
        assert!(set.invalid_name(" ", None).is_some());
        assert!(set.active().is_none());
        assert_eq!(parse("not toml [[["), RunConfigs::default());
        assert_eq!(
            parse("[[configuration]]\nfeatures = [\"x\", \"y\"]\nname = \"n\"\n").configs[0]
                .features,
            "x y"
        );
    }

    #[test]
    fn binaries_and_examples_are_discovered() {
        let dir = std::env::temp_dir().join(format!("rs_runcfg_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/bin/tool")).unwrap();
        std::fs::create_dir_all(dir.join("examples")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\n\n[[example]]\nname = \"declared\"\npath = \"ex/d.rs\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("src/bin/extra.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("src/bin/tool/main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("examples/demo.rs"), "fn main() {}").unwrap();
        let names: Vec<String> = discover(&dir).into_iter().map(|c| c.name).collect();
        assert_eq!(
            names,
            [
                "bin: app",
                "bin: extra",
                "bin: tool",
                "example: declared",
                "example: demo"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
