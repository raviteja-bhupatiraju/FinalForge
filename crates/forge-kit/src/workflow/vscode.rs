//! Visual Studio Code beside the IDE: finding its command line (`code`,
//! else VS Code Insiders' or VSCodium's), the arguments that open a
//! project folder or a file at a line and column, starting it without a
//! console window, and a starter `.vscode` folder for a project that has
//! none.
//!
//! Pure logic and a spawn; the IDE's side is `designer/ide/vscode_ui.rs`.
//! Where to look comes in an [`Env`], so tests use folders of their own.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// Where VS Code is downloaded from, offered when it is not found.
pub const DOWNLOAD_URL: &str = "https://code.visualstudio.com/download";

/// Which build of VS Code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    Stable,
    Insiders,
    Codium,
    /// Another editor of the family (Cursor, Windsurf) set in Tools >
    /// Options > Environment > External editor.
    Other,
}

impl Flavor {
    pub fn name(self) -> &'static str {
        match self {
            Flavor::Stable => "VS Code",
            Flavor::Insiders => "VS Code Insiders",
            Flavor::Codium => "VSCodium",
            Flavor::Other => "the external editor",
        }
    }
}

/// The commands of the VS Code family, in the order they are preferred.
const FAMILY: [(&str, Flavor); 3] = [
    ("code", Flavor::Stable),
    ("code-insiders", Flavor::Insiders),
    ("codium", Flavor::Codium),
];

/// Editors that take VS Code's command line (`-g file:line:col`, a folder
/// to open), so the External editor setting can name one of them.
const COMPATIBLE: [&str; 6] = [
    "code",
    "code-insiders",
    "codium",
    "code-oss",
    "cursor",
    "windsurf",
];

/// Where to look for VS Code: the environment's variables and the
/// platform, as [`Env::current`] reads them (tests make their own).
#[derive(Clone, Debug, Default)]
pub struct Env {
    /// `PATH`.
    pub path: Option<OsString>,
    /// `PATHEXT` (Windows).
    pub pathext: Option<String>,
    /// `%LOCALAPPDATA%`, where the user installer puts VS Code.
    pub local_app_data: Option<PathBuf>,
    /// `%ProgramFiles%` and `%ProgramFiles(x86)%`, where the system
    /// installer does.
    pub program_files: Vec<PathBuf>,
    /// The home folder (`~/Applications` on macOS).
    pub home: Option<PathBuf>,
    /// The root the Unix install folders (`/usr/share/code`, `/snap/bin`,
    /// `/Applications`) are under: `/`.
    pub root: PathBuf,
    pub windows: bool,
    pub mac: bool,
}

impl Env {
    /// This process's environment.
    pub fn current() -> Env {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
        Env {
            path: var("PATH"),
            pathext: var("PATHEXT").map(|v| v.to_string_lossy().into_owned()),
            local_app_data: var("LOCALAPPDATA").map(PathBuf::from),
            program_files: ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
                .iter()
                .filter_map(|k| var(k))
                .map(PathBuf::from)
                .collect(),
            home: var("USERPROFILE")
                .or_else(|| var("HOME"))
                .map(PathBuf::from),
            root: PathBuf::from("/"),
            windows: cfg!(windows),
            mac: cfg!(target_os = "macos"),
        }
    }

    /// `command` on `PATH` (with the `PATHEXT` extensions on Windows,
    /// where `code` is `code.cmd`).
    fn on_path(&self, command: &str) -> Option<PathBuf> {
        let path = self.path.as_ref()?;
        let exts: Vec<String> = if self.windows {
            self.pathext
                .clone()
                .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into())
                .split(';')
                .filter(|e| !e.is_empty())
                .map(str::to_string)
                .collect()
        } else {
            Vec::new()
        };
        std::env::split_paths(path).find_map(|dir| {
            if !self.windows {
                let plain = dir.join(command);
                return plain.is_file().then_some(plain);
            }
            // `code.cmd` rather than `code.CMD` (the same file).
            exts.iter()
                .flat_map(|e| [e.to_lowercase(), e.clone()])
                .map(|e| dir.join(format!("{command}{e}")))
                .find(|p| p.is_file())
        })
    }

    /// The command lines VS Code's installers leave for `flavor`.
    fn install_paths(&self, flavor: Flavor) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if self.windows {
            let (folder, cli) = match flavor {
                Flavor::Stable => ("Microsoft VS Code", "code.cmd"),
                Flavor::Insiders => ("Microsoft VS Code Insiders", "code-insiders.cmd"),
                Flavor::Codium => ("VSCodium", "codium.cmd"),
                Flavor::Other => return out,
            };
            if let Some(l) = &self.local_app_data {
                out.push(l.join("Programs").join(folder).join("bin").join(cli));
            }
            for p in &self.program_files {
                out.push(p.join(folder).join("bin").join(cli));
            }
        } else if self.mac {
            let (app, cli) = match flavor {
                Flavor::Stable => ("Visual Studio Code.app", "code"),
                Flavor::Insiders => ("Visual Studio Code - Insiders.app", "code"),
                Flavor::Codium => ("VSCodium.app", "codium"),
                Flavor::Other => return out,
            };
            let tail = Path::new("Contents")
                .join("Resources")
                .join("app")
                .join("bin")
                .join(cli);
            out.push(self.root.join("Applications").join(app).join(&tail));
            if let Some(h) = &self.home {
                out.push(h.join("Applications").join(app).join(&tail));
            }
        } else {
            let (name, share) = match flavor {
                Flavor::Stable => ("code", "code"),
                Flavor::Insiders => ("code-insiders", "code-insiders"),
                Flavor::Codium => ("codium", "codium"),
                Flavor::Other => return out,
            };
            for dir in [
                "usr/bin",
                "usr/local/bin",
                "snap/bin",
                "var/lib/flatpak/exports/bin",
            ] {
                out.push(self.root.join(dir).join(name));
            }
            out.push(
                self.root
                    .join("usr/share")
                    .join(share)
                    .join("bin")
                    .join(name),
            );
            out.push(self.root.join("opt").join(share).join("bin").join(name));
            if let Some(h) = &self.home {
                out.push(h.join(".local/bin").join(name));
            }
        }
        out
    }
}

/// VS Code as found: its command line program and which build it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VsCode {
    pub cli: PathBuf,
    pub flavor: Flavor,
}

/// Whether `command` (a name or a path) is VS Code or an editor that
/// takes its command line.
pub fn is_compatible(command: &str) -> bool {
    let stem = Path::new(command.trim())
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    COMPATIBLE.contains(&stem.as_str())
}

/// Finds VS Code: `configured` (the External editor setting) when it names
/// an editor of the family, else `code` on `PATH`, else where the
/// installers put it (the user and system installers on Windows,
/// `/Applications` on macOS, `/usr/share/code`, snap and flatpak on
/// Linux), else the same for VS Code Insiders, then VSCodium.
pub fn locate(env: &Env, configured: &str) -> Option<VsCode> {
    let configured = configured.trim();
    if !configured.is_empty() && is_compatible(configured) {
        let direct = Path::new(configured);
        let found = if direct.components().count() > 1 || direct.is_absolute() {
            direct.is_file().then(|| direct.to_path_buf())
        } else {
            env.on_path(configured)
        };
        if let Some(cli) = found {
            let stem = direct
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let flavor = FAMILY
                .iter()
                .find(|(c, _)| *c == stem)
                .map_or(Flavor::Other, |(_, f)| *f);
            return Some(VsCode { cli, flavor });
        }
    }
    FAMILY.iter().find_map(|&(command, flavor)| {
        let cli = env
            .on_path(command)
            .or_else(|| env.install_paths(flavor).into_iter().find(|p| p.is_file()))?;
        Some(VsCode { cli, flavor })
    })
}

/// How VS Code is started: a program, its arguments and the environment
/// it gets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub env_remove: Vec<String>,
}

impl Launch {
    /// The command line as a person would type it (for the status bar and
    /// tests).
    pub fn command_line(&self) -> String {
        super::command_line(&self.program.to_string_lossy(), &self.args)
    }
}

/// The arguments that open project folder `dir`: a window already showing
/// it comes forward (VS Code's default; `-r` would replace whatever the
/// last window shows).
pub fn project_args(dir: &Path) -> Vec<String> {
    vec![dir.display().to_string()]
}

/// The arguments that open `file` at `line` and `col` (1-based) in the
/// window of its `project` folder, so the language server sees the whole
/// workspace: `code <project> -g <file>:<line>:<col>`.
pub fn file_args(project: Option<&Path>, file: &Path, line: usize, col: usize) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(p) = project.filter(|p| *p != file) {
        args.push(p.display().to_string());
    }
    args.push("-g".into());
    args.push(format!("{}:{}:{}", file.display(), line.max(1), col.max(1)));
    args
}

/// How to run `code` with `args`.  On Windows `code.cmd` is a batch file:
/// it is run as what it runs (`Code.exe` with `ELECTRON_RUN_AS_NODE=1` and
/// its `cli.js`), so there is no console window and no `cmd.exe` quoting
/// of the paths; a batch file of another shape is run as it is.
pub fn launch_for(code: &VsCode, args: Vec<String>) -> Launch {
    let ext = code
        .cli
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if (ext == "cmd" || ext == "bat")
        && let Some((exe, js)) = batch_target(&code.cli)
    {
        let mut all = vec![js.display().to_string()];
        all.extend(args);
        return Launch {
            program: exe,
            args: all,
            env: vec![("ELECTRON_RUN_AS_NODE".into(), "1".into())],
            env_remove: vec!["VSCODE_DEV".into()],
        };
    }
    Launch {
        program: code.cli.clone(),
        args,
        ..Default::default()
    }
}

/// The `Code.exe` and `cli.js` a `code.cmd` runs: its line
/// `"%~dp0..\Code.exe" "%~dp0..\<version>\resources\app\out\cli.js" %*`.
/// Both must exist.
pub fn batch_target(cmd: &Path) -> Option<(PathBuf, PathBuf)> {
    let text = std::fs::read_to_string(cmd).ok()?;
    let dir = cmd.parent()?;
    let line = text.lines().find(|l| l.contains("cli.js"))?;
    let quoted: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
    // `%~dp0` is the batch file's folder; the parts are joined one by one
    // so the backslashes read the same everywhere.
    let resolve = |s: &str| -> PathBuf {
        let (mut p, rest) = match s.strip_prefix("%~dp0") {
            Some(rest) => (dir.to_path_buf(), rest),
            None => (PathBuf::new(), s),
        };
        for part in rest.split(['\\', '/']).filter(|x| !x.is_empty()) {
            p.push(part);
        }
        normalize(&p)
    };
    let exe = quoted
        .iter()
        .find(|q| q.to_lowercase().ends_with(".exe"))
        .map(|q| resolve(q))?;
    let js = quoted
        .iter()
        .find(|q| q.ends_with("cli.js"))
        .map(|q| resolve(q))?;
    (exe.is_file() && js.is_file()).then_some((exe, js))
}

/// `path` without its `..` and `.` parts.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// Starts `launch` detached and without a console window; errors starting
/// it are returned.
pub fn spawn(launch: &Launch) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(&launch.program);
    cmd.args(&launch.args);
    for k in &launch.env_remove {
        cmd.env_remove(k);
    }
    cmd.envs(launch.env.iter().map(|(k, v)| (k, v)));
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    super::hide_console(&mut cmd);
    let mut child = cmd.spawn()?;
    // The command line hands over to the editor and exits: reaped here.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// A starter `.vscode` folder for project `dir` in `language`
/// ([`crate::lang::Language::id`]): the extensions to recommend and, for
/// Cargo, build and debug tasks.  Nothing is written when the project
/// already has a `.vscode` folder: the user's files are never touched.
/// Returns the files written.
pub fn write_starter_files(
    dir: &Path,
    language: &str,
    package: &str,
) -> std::io::Result<Vec<PathBuf>> {
    let folder = dir.join(".vscode");
    if folder.exists() {
        return Ok(Vec::new());
    }
    let files = starter_files(language, package);
    if files.is_empty() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(&folder)?;
    let mut written = Vec::new();
    for (name, text) in files {
        let path = folder.join(name);
        std::fs::write(&path, text)?;
        written.push(path);
    }
    Ok(written)
}

/// The files of [`write_starter_files`]: `(name, text)`.
pub fn starter_files(language: &str, package: &str) -> Vec<(&'static str, String)> {
    let recommend = |ids: &[&str]| {
        let list = ids
            .iter()
            .map(|i| format!("    \"{i}\""))
            .collect::<Vec<_>>()
            .join(",\n");
        format!(
            "{{\n  // Recommended by Final Forge for this project.\n  \"recommendations\": [\n{list}\n  ]\n}}\n"
        )
    };
    match language {
        "rust" => {
            let package = package.replace(['"', '\\'], "");
            let tasks = r#"{
  // Made by Final Forge. The designer, Run (F9) and the debugger stay in
  // Final Forge; these are the same builds from VS Code.
  "version": "2.0.0",
  "tasks": [
    {
      "label": "cargo build",
      "type": "shell",
      "command": "cargo",
      "args": ["build"],
      "problemMatcher": ["$rustc"],
      "group": { "kind": "build", "isDefault": true }
    },
    {
      "label": "cargo run",
      "type": "shell",
      "command": "cargo",
      "args": ["run"],
      "problemMatcher": ["$rustc"]
    },
    {
      "label": "cargo test",
      "type": "shell",
      "command": "cargo",
      "args": ["test"],
      "problemMatcher": ["$rustc"],
      "group": "test"
    }
  ]
}
"#;
            let launch = format!(
                r#"{{
  // Made by Final Forge: debug the program with CodeLLDB.
  "version": "0.2.0",
  "configurations": [
    {{
      "name": "Debug {package}",
      "type": "lldb",
      "request": "launch",
      "cargo": {{ "args": ["build", "--bin={package}"] }},
      "args": [],
      "cwd": "${{workspaceFolder}}"
    }}
  ]
}}
"#
            );
            vec![
                (
                    "extensions.json",
                    recommend(&[
                        "rust-lang.rust-analyzer",
                        "vadimcn.vscode-lldb",
                        "tamasfe.even-better-toml",
                    ]),
                ),
                ("tasks.json", tasks.to_string()),
                ("launch.json", launch),
            ]
        }
        "nim" => vec![("extensions.json", recommend(&["nimlang.nimlang"]))],
        "zig" => vec![("extensions.json", recommend(&["ziglang.vscode-zig"]))],
        "python" => vec![("extensions.json", recommend(&["ms-python.python"]))],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatible_editors_are_recognised() {
        assert!(is_compatible("code"));
        assert!(is_compatible("C:/Tools/VSCodium/bin/codium.cmd"));
        assert!(is_compatible("cursor"));
        assert!(!is_compatible("notepad"));
        assert!(!is_compatible(""));
    }

    #[test]
    fn file_arguments_carry_line_and_column() {
        let args = file_args(Some(Path::new("/p")), Path::new("/p/src/main.rs"), 3, 7);
        assert_eq!(args, ["/p", "-g", "/p/src/main.rs:3:7"]);
        assert_eq!(file_args(None, Path::new("a.rs"), 0, 0), ["-g", "a.rs:1:1"]);
    }
}
