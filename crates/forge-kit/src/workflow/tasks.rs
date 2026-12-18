//! Project tasks: what a project can run besides Compile and Run, found in
//! its files (no tool has to run to list them), plus the user's own in
//! `.rust-studio/tasks.toml`:
//!
//! * Rust: the usual cargo commands, `[alias]` in `.cargo/config.toml`,
//!   an `xtask` crate, `[package.metadata.scripts]` (cargo-run-script),
//!   `Makefile.toml` (cargo-make) and a `justfile`.
//! * Nim: `task name, "description":` in the `.nimble` file.
//! * Zig: `b.step("name", "description")` in `build.zig`.
//!
//! A task's output is read for compiler messages ([`Matcher`]), which go
//! to the Messages pane and Problems.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use regex::Regex;
use toml_edit::{DocumentMut, Item};

use crate::build::LineKind;
use crate::lang::BuildMessage;

/// The user's tasks, in the project's `.rust-studio` folder.
pub const FILE: &str = "tasks.toml";

/// How a task's output is read for compiler messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Matcher {
    /// rustc's (`error[E0425]: ...` then ` --> src/main.rs:2:5`) and the
    /// `file:line:col: error:` / `file(line, col) Error:` shapes.
    #[default]
    Auto,
    /// Nothing is a message.
    None,
}

impl Matcher {
    pub fn parse(s: &str) -> Matcher {
        match s.trim() {
            "none" | "off" => Matcher::None,
            _ => Matcher::Auto,
        }
    }
}

/// A task.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub label: String,
    /// Where it came from (`cargo`, `cargo alias`, `nimble`, `zig build`,
    /// `tasks.toml`...).
    pub source: String,
    /// The command line.
    pub command: String,
    /// Run through the shell (`cmd /C`, `sh -c`): pipes, `&&`, globs.
    pub shell: bool,
    /// The working folder (relative to the project); empty: the project.
    pub cwd: String,
    pub env: Vec<(String, String)>,
    pub matcher: Matcher,
    pub description: String,
}

impl Task {
    fn new(label: impl Into<String>, source: &str, command: impl Into<String>) -> Task {
        Task {
            label: label.into(),
            source: source.into(),
            command: command.into(),
            ..Default::default()
        }
    }

    fn described(mut self, d: &str) -> Task {
        self.description = d.trim().to_string();
        self
    }

    /// The program and its arguments.
    pub fn program_and_args(&self) -> Option<(String, Vec<String>)> {
        if self.shell {
            return Some(if cfg!(windows) {
                ("cmd".into(), vec!["/C".into(), self.command.clone()])
            } else {
                ("sh".into(), vec!["-c".into(), self.command.clone()])
            });
        }
        let mut parts = crate::cmdline::split_args(&self.command);
        if parts.is_empty() {
            return None;
        }
        let p = parts.remove(0);
        Some((p, parts))
    }

    /// The quick pick's row.
    pub fn row(&self) -> String {
        let d = if self.description.is_empty() {
            String::new()
        } else {
            format!(" - {}", self.description)
        };
        format!("{}    [{}]  {}{d}", self.label, self.source, self.command)
    }
}

/// Every task of the project in `root` (`language`: its id).
pub fn discover(root: &Path, language: &str) -> Vec<Task> {
    let mut out = user_tasks(root);
    match language {
        "rust" => out.extend(rust_tasks(root)),
        "nim" => out.extend(nim_tasks(root)),
        "zig" => out.extend(zig_tasks(root)),
        _ => {}
    }
    out.extend(just_tasks(root));
    // One per label (the user's win).
    let mut seen: Vec<String> = Vec::new();
    out.retain(|t| {
        let k = t.label.to_lowercase();
        if seen.contains(&k) {
            false
        } else {
            seen.push(k);
            true
        }
    });
    out
}

fn read(p: PathBuf) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

/// The tasks of `.rust-studio/tasks.toml`.
pub fn user_tasks(root: &Path) -> Vec<Task> {
    read(file_of(root))
        .map(|t| parse_user_tasks(&t))
        .unwrap_or_default()
}

/// Why `.rust-studio/tasks.toml` cannot be read, when it cannot (KIT-11): its tasks are then
/// not listed, which must not look like "no tasks".
pub fn user_tasks_error(root: &Path) -> Option<String> {
    let f = file_of(root);
    match std::fs::read_to_string(&f) {
        Ok(t) => t
            .parse::<DocumentMut>()
            .err()
            .map(|e| format!("{}: {e}", f.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some(format!("{}: {e}", f.display())),
    }
}

pub fn file_of(root: &Path) -> PathBuf {
    super::project_dir(root).join(FILE)
}

/// `[[task]]` tables: `name`, `command`, `cwd`, `env`, `shell`,
/// `matcher` (`auto`/`none`), `description`.
pub fn parse_user_tasks(text: &str) -> Vec<Task> {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let Some(arr) = doc.get("task").and_then(Item::as_array_of_tables) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|t| {
            let s = |k: &str| {
                t.get(k)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string()
            };
            let (name, command) = (s("name"), s("command"));
            if name.trim().is_empty() || command.trim().is_empty() {
                return None;
            }
            let env = t
                .get("env")
                .and_then(|e| {
                    e.as_inline_table()
                        .map(|it| {
                            it.iter()
                                .map(|(k, v)| {
                                    (k.to_string(), v.as_str().unwrap_or_default().to_string())
                                })
                                .collect::<Vec<_>>()
                        })
                        .or_else(|| {
                            e.as_table().map(|tt| {
                                tt.iter()
                                    .map(|(k, v)| {
                                        (k.to_string(), v.as_str().unwrap_or_default().to_string())
                                    })
                                    .collect()
                            })
                        })
                })
                .unwrap_or_default();
            Some(Task {
                label: name,
                source: "tasks.toml".into(),
                command,
                shell: t.get("shell").and_then(|v| v.as_bool()).unwrap_or(false),
                cwd: s("cwd"),
                env,
                matcher: Matcher::parse(&s("matcher")),
                description: s("description"),
            })
        })
        .collect()
}

/// The text of a new `tasks.toml`: one example task, explained.
pub fn template(language: &str) -> String {
    let (name, cmd) = match language {
        "nim" => ("check", "nim check src/main.nim"),
        "zig" => ("fmt check", "zig fmt --check ."),
        _ => ("doc (no deps)", "cargo doc --no-deps"),
    };
    format!(
        "# Your tasks: Run > Run Task... (Shift+Ctrl+B) lists them with the project's own.\n\
         #   name        what the list shows\n\
         #   command     the command line (shell = true runs it through cmd /C or sh -c)\n\
         #   cwd         the folder, relative to the project (default: the project)\n\
         #   env         environment variables, e.g. {{ RUST_LOG = \"debug\" }}\n\
         #   matcher     \"auto\" reads compiler messages into Problems, \"none\" does not\n\n\
         [[task]]\nname = \"{name}\"\ncommand = \"{cmd}\"\ndescription = \"An example task\"\n"
    )
}

fn rust_tasks(root: &Path) -> Vec<Task> {
    let mut out = vec![
        Task::new("cargo check", "cargo", "cargo check").described("Type-check without building"),
        Task::new("cargo clippy", "cargo", "cargo clippy")
            .described("Lints (Project > Run Clippy shows them in Problems)"),
        Task::new("cargo test", "cargo", "cargo test").described("Run the tests"),
        Task::new("cargo fmt", "cargo", "cargo fmt")
            .described("Format every file")
            .no_matcher(),
        Task::new("cargo doc", "cargo", "cargo doc --no-deps").described("Build the documentation"),
        Task::new("cargo update", "cargo", "cargo update")
            .described("Update Cargo.lock to the newest compatible versions")
            .no_matcher(),
        Task::new("cargo clean", "cargo", "cargo clean")
            .described("Remove the build output")
            .no_matcher(),
        Task::new("cargo bench", "cargo", "cargo bench").described("Run the benchmarks"),
    ];
    // Aliases: .cargo/config.toml (or the old .cargo/config).
    let config = read(root.join(".cargo").join("config.toml"))
        .or_else(|| read(root.join(".cargo").join("config")));
    let aliases = config.as_deref().map(cargo_aliases).unwrap_or_default();
    for (name, expansion) in &aliases {
        out.push(
            Task::new(
                format!("cargo {name}"),
                "cargo alias",
                format!("cargo {name}"),
            )
            .described(&format!("= cargo {expansion}")),
        );
    }
    if root.join("xtask").join("Cargo.toml").is_file() && !aliases.iter().any(|(n, _)| n == "xtask")
    {
        out.push(
            Task::new("xtask", "xtask", "cargo run --package xtask --")
                .described("The project's xtask program"),
        );
    }
    if let Some(text) = read(root.join("Cargo.toml")) {
        out.extend(metadata_scripts(&text));
    }
    if let Some(text) = read(root.join("Makefile.toml")) {
        out.extend(cargo_make_tasks(&text));
    }
    out
}

impl Task {
    fn no_matcher(mut self) -> Task {
        self.matcher = Matcher::None;
        self
    }
}

/// `[alias]` of a cargo config: `(name, expansion)`.
pub fn cargo_aliases(text: &str) -> Vec<(String, String)> {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let Some(t) = doc.get("alias").and_then(|a| a.as_table_like()) else {
        return Vec::new();
    };
    t.iter()
        .filter_map(|(k, v)| {
            let exp = match v.as_str() {
                Some(s) => s.to_string(),
                None => v.as_array().map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })?,
            };
            Some((k.to_string(), exp))
        })
        .collect()
}

/// `[package.metadata.scripts]` (cargo-run-script): shell command lines.
pub fn metadata_scripts(manifest: &str) -> Vec<Task> {
    let Ok(doc) = manifest.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let Some(t) = doc
        .get("package")
        .and_then(|p| p.get("metadata"))
        .and_then(|m| m.get("scripts"))
        .and_then(|s| s.as_table_like())
    else {
        return Vec::new();
    };
    t.iter()
        .filter_map(|(k, v)| {
            let cmd = v.as_str()?.to_string();
            Some(Task {
                label: k.to_string(),
                source: "package.metadata.scripts".into(),
                command: cmd,
                shell: true,
                ..Default::default()
            })
        })
        .collect()
}

/// cargo-make's `[tasks.name]` (its built-in ones left out).
pub fn cargo_make_tasks(text: &str) -> Vec<Task> {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let Some(t) = doc.get("tasks").and_then(|s| s.as_table_like()) else {
        return Vec::new();
    };
    t.iter()
        .map(|(k, v)| {
            let d = v
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or_default();
            Task::new(format!("make {k}"), "cargo-make", format!("cargo make {k}")).described(d)
        })
        .collect()
}

/// The recipes of a `justfile`.
fn just_tasks(root: &Path) -> Vec<Task> {
    let Some(text) = ["justfile", "Justfile", ".justfile"]
        .iter()
        .find_map(|n| read(root.join(n)))
    else {
        return Vec::new();
    };
    just_recipes(&text)
        .into_iter()
        .map(|(name, doc)| {
            Task::new(format!("just {name}"), "justfile", format!("just {name}")).described(&doc)
        })
        .collect()
}

/// `(recipe, its doc comment)` of a justfile.
pub fn just_recipes(text: &str) -> Vec<(String, String)> {
    static RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^@?([A-Za-z_][A-Za-z0-9_-]*)[^:=]*:([^=]|$)").unwrap()
    });
    let mut out = Vec::new();
    let mut comment = String::new();
    for line in text.lines() {
        if line.starts_with('#') {
            comment = line.trim_start_matches('#').trim().to_string();
            continue;
        }
        if line.starts_with([' ', '\t']) || line.trim().is_empty() {
            comment.clear();
            continue;
        }
        if let Some(c) = RE.captures(line) {
            let name = c[1].to_string();
            if !matches!(name.as_str(), "set" | "export" | "alias" | "import" | "mod") {
                out.push((name, std::mem::take(&mut comment)));
            }
        }
        comment.clear();
    }
    out
}

fn nim_tasks(root: &Path) -> Vec<Task> {
    let mut out = vec![
        Task::new("nimble build", "nimble", "nimble build"),
        Task::new("nimble test", "nimble", "nimble test"),
    ];
    if let Some(text) = nimble_file(root).and_then(read) {
        for (name, d) in nimble_tasks(&text) {
            out.push(
                Task::new(
                    format!("nimble {name}"),
                    "nimble task",
                    format!("nimble {name}"),
                )
                .described(&d),
            );
        }
    }
    out
}

/// The project's `.nimble` file.
pub fn nimble_file(root: &Path) -> Option<PathBuf> {
    std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "nimble"))
}

/// `task name, "description":` of a `.nimble` file.
pub fn nimble_tasks(text: &str) -> Vec<(String, String)> {
    static RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"^\s*task\s+([A-Za-z_][A-Za-z0-9_]*)\s*,\s*"([^"]*)"\s*:"#).unwrap()
    });
    text.lines()
        .filter_map(|l| RE.captures(l).map(|c| (c[1].to_string(), c[2].to_string())))
        .collect()
}

fn zig_tasks(root: &Path) -> Vec<Task> {
    let mut out = vec![
        Task::new("zig build", "zig build", "zig build").described("Build and install"),
        Task::new("zig build test", "zig build", "zig build test").described("Run the tests"),
    ];
    if let Some(text) = read(root.join("build.zig")) {
        for (name, d) in zig_steps(&text) {
            out.push(
                Task::new(
                    format!("zig build {name}"),
                    "zig build",
                    format!("zig build {name}"),
                )
                .described(&d),
            );
        }
    }
    out
}

/// `b.step("name", "description")` of a `build.zig` (what `zig build -l`
/// lists, without running zig).
pub fn zig_steps(text: &str) -> Vec<(String, String)> {
    static RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"\.step\(\s*"([^"]+)"\s*,\s*"([^"]*)"\s*\)"#).unwrap()
    });
    RE.captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

/// A line reader for [`crate::build::BuildStep::Run`]: compiler
/// messages per `matcher`, other lines as status lines.
pub fn line_reader(matcher: Matcher) -> crate::build::LineReader {
    if matcher == Matcher::None {
        return Box::new(|_, line| LineKind::Status(line.trim_end().to_string()));
    }
    let pending: Mutex<Option<(String, String)>> = Mutex::new(None);
    Box::new(move |root, line| {
        match read_line(
            root,
            line,
            &mut pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        ) {
            Some(m) => LineKind::Message(m),
            None => LineKind::Status(line.trim_end().to_string()),
        }
    })
}

/// One line of output: a message when it completes one.  `pending` holds
/// a rustc header (`error[E0425]: text`) until its ` --> file:line:col`.
pub fn read_line(
    root: &Path,
    line: &str,
    pending: &mut Option<(String, String)>,
) -> Option<BuildMessage> {
    static HEAD: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^(error|warning)(\[[A-Za-z0-9_:]+\])?: (.+)$").unwrap()
    });
    static ARROW: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^\s*--> (.+?):(\d+):(\d+)\s*$").unwrap());
    let t = line.trim_end();
    if let Some(c) = HEAD.captures(t) {
        *pending = Some((
            format!("{}{}", &c[1], c.get(2).map_or("", |m| m.as_str())),
            c[3].to_string(),
        ));
        return None;
    }
    if let Some(c) = ARROW.captures(t) {
        let (level, text) = pending.take()?;
        let p = Path::new(&c[1]);
        let file = if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        };
        return Some(BuildMessage {
            level,
            text,
            file: Some(file),
            line: c[2].parse().unwrap_or(0),
            column: c[3].parse().unwrap_or(0),
            detail: String::new(),
        });
    }
    crate::lang::parse_build_line(root, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_read() {
        assert_eq!(
            cargo_aliases("[alias]\nb = \"build\"\nxtask = [\"run\", \"-p\", \"xtask\", \"--\"]\n"),
            [
                ("b".to_string(), "build".to_string()),
                ("xtask".into(), "run -p xtask --".into())
            ]
        );
        let s = metadata_scripts(
            "[package]\nname = \"a\"\n[package.metadata.scripts]\nhello = \"echo hi && echo there\"\n",
        );
        assert_eq!(s.len(), 1);
        assert!(s[0].shell && s[0].command.contains("&&"));
        assert_eq!(
            cargo_make_tasks("[tasks.ci]\ndescription = \"All checks\"\n")[0].command,
            "cargo make ci"
        );
        assert_eq!(
            nimble_tasks("task docs, \"Build the docs\":\n  exec \"nim doc\"\n"),
            [("docs".to_string(), "Build the docs".to_string())]
        );
        assert_eq!(
            zig_steps(
                "const run_step = b.step(\"run\", \"Run the app\");\nb.step( \"check\" , \"Check\" )"
            ),
            [
                ("run".to_string(), "Run the app".to_string()),
                ("check".into(), "Check".into())
            ]
        );
        let r = just_recipes(
            "# Build it\nbuild:\n    cargo build\n\nset shell := [\"bash\"]\ntest *args: build\n    cargo test\nx := \"1\"\n",
        );
        assert_eq!(
            r,
            [
                ("build".to_string(), "Build it".to_string()),
                ("test".into(), String::new())
            ]
        );
        let u = parse_user_tasks(&template("rust"));
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].command, "cargo doc --no-deps");
        let u = parse_user_tasks(
            "[[task]]\nname = \"t\"\ncommand = \"x y\"\nshell = true\nmatcher = \"none\"\nenv = { A = \"1\" }\n",
        );
        assert!(
            u[0].shell
                && u[0].matcher == Matcher::None
                && u[0].env == [("A".to_string(), "1".to_string())]
        );
        assert_eq!(
            Task::new("a", "s", "cargo run \"a b\"").program_and_args(),
            Some((
                "cargo".to_string(),
                vec!["run".to_string(), "a b".to_string()]
            ))
        );
    }

    #[test]
    fn project_tasks_are_discovered() {
        let dir = std::env::temp_dir().join(format!("rs_tasks_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".cargo")).unwrap();
        std::fs::create_dir_all(dir.join("xtask")).unwrap();
        std::fs::create_dir_all(dir.join(".rust-studio")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
        std::fs::write(
            dir.join("xtask/Cargo.toml"),
            "[package]\nname = \"xtask\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".cargo/config.toml"),
            "[alias]\nci = \"clippy -- -D warnings\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".rust-studio/tasks.toml"),
            "[[task]]\nname = \"cargo check\"\ncommand = \"cargo check --all\"\n",
        )
        .unwrap();
        let tasks = discover(&dir, "rust");
        let labels: Vec<&str> = tasks.iter().map(|t| t.label.as_str()).collect();
        assert!(
            labels.contains(&"cargo ci") && labels.contains(&"xtask"),
            "{labels:?}"
        );
        // The user's task replaces the built-in of the same name.
        let check: Vec<&Task> = tasks.iter().filter(|t| t.label == "cargo check").collect();
        assert_eq!(check.len(), 1);
        assert_eq!(check[0].command, "cargo check --all");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rustc_output_becomes_messages() {
        let root = Path::new("/p");
        let mut pending = None;
        assert!(
            read_line(
                root,
                "error[E0425]: cannot find value `x` in this scope",
                &mut pending
            )
            .is_none()
        );
        let m = read_line(root, "  --> src/main.rs:2:5", &mut pending).expect("a message");
        assert_eq!(
            (m.level.as_str(), m.text.as_str(), m.line, m.column),
            ("error[E0425]", "cannot find value `x` in this scope", 2, 5)
        );
        assert_eq!(m.file.unwrap(), root.join("src/main.rs"));
        assert!(
            read_line(
                root,
                "warning[clippy::needless_return]: unneeded `return` statement",
                &mut pending
            )
            .is_none()
        );
        assert_eq!(
            read_line(root, " --> src/lib.rs:3:5", &mut pending)
                .unwrap()
                .level,
            "warning[clippy::needless_return]"
        );
        // An arrow without a header is nothing.
        assert!(read_line(root, " --> src/lib.rs:3:5", &mut pending).is_none());
        // Zig's shape.
        assert!(read_line(root, "src/main.zig:12:5: error: expected ';'", &mut pending).is_some());
    }
}
