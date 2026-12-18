//! Building the installers: a plan of steps from the settings and what
//! the machine has, run by a [`Runner`] (the system's, or a test's).
//!
//! 1. *Generate*: the Inno Setup script, the WiX source, the Linux tree
//!    and control files and `build-linux.sh`, under the output folder
//!    (`target/installer` of the project): inspectable, rerunnable.
//! 2. The Windows release build (cargo, nimble, zig, PyInstaller through
//!    uv, or the settings' own command), then the signing hook.
//! 3. Each Windows output: `ISCC.exe`, `wix build`, the built-in `.zip`.
//! 4. The Linux build: `build-linux.sh build` in WSL (on Windows) or in
//!    bash (on Linux); then each Linux output with the system tool when it
//!    is there (`dpkg-deb`, `rpmbuild`, `appimagetool`), else with Final
//!    Forge's own writer (`.deb`, `.rpm`, `.apk`).  A Rust program's
//!    `.apk` gets its own build, inside Alpine (musl): `build-linux.sh
//!    alpine_env build_apk` (see [`generate::ALPINE_SCRIPT`]).
//!
//! A failed step skips the outputs that depend on it, not the others.

use std::path::{Path, PathBuf};

use super::generate::{self, Family, LinuxBuild, WindowsInput};
use super::packages;
use super::payload::{self, PayloadFile};
use super::settings::{InstallerSettings, ProjectInfo, Resolved, Target};
use super::tools::{self, LinuxTools, ToolEnv};

/// The machine Final Forge runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Windows,
    Linux,
}

impl Host {
    pub fn current() -> Host {
        if cfg!(windows) {
            Host::Windows
        } else {
            Host::Linux
        }
    }
}

/// WSL as the Linux of a Windows host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wsl {
    pub exe: PathBuf,
    /// The distribution (empty: the default one).
    pub distro: String,
}

/// What the machine has for making installers.
#[derive(Clone, Debug)]
pub struct Environment {
    pub host: Host,
    pub iscc: Option<PathBuf>,
    pub wix: Option<PathBuf>,
    /// The GTK runtime a GTK program carries on Windows.
    pub gtk_runtime: Option<PathBuf>,
    /// Windows: the WSL that builds the Linux packages.
    pub wsl: Option<Wsl>,
    /// The Linux tools (in WSL on Windows); `None`: no Linux to use.
    pub linux: Option<LinuxTools>,
}

impl Environment {
    /// What this machine has; asks WSL (seconds when it starts: call it
    /// from a worker).  `distro`: the settings' (empty: the default).
    pub fn detect(distro: &str) -> Environment {
        let host = Host::current();
        let env = ToolEnv::system();
        let wsl = (host == Host::Windows)
            .then(crate::remote::wsl::wsl_exe)
            .flatten()
            .map(|exe| Wsl {
                exe,
                distro: distro.to_string(),
            });
        let linux = match (host, &wsl) {
            (Host::Linux, _) => {
                let out = std::process::Command::new("bash")
                    .args(["-lc", &tools::linux_detect_script()])
                    .output()
                    .ok();
                out.map(|o| tools::parse_linux_tools(&String::from_utf8_lossy(&o.stdout)))
            }
            (Host::Windows, Some(w)) => {
                let mut cmd = std::process::Command::new(&w.exe);
                cmd.args(wsl_args(&w.distro, &tools::linux_detect_script()))
                    .stdin(std::process::Stdio::null())
                    .env("MSYS_NO_PATHCONV", "1");
                crate::workflow::hide_console(&mut cmd);
                cmd.output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| tools::parse_linux_tools(&String::from_utf8_lossy(&o.stdout)))
                    .filter(|t| !t.os.is_empty() || !t.found.is_empty())
            }
            _ => None,
        };
        Environment {
            host,
            iscc: tools::find_iscc(&env),
            wix: tools::find_wix(&env),
            gtk_runtime: crate::gtk_runtime::installed(),
            wsl,
            linux,
        }
    }
}

/// `wsl.exe`'s arguments that run `script` with bash in `distro` (empty:
/// the default distribution); bash, not the login shell (fish, zsh),
/// parses it.
pub fn wsl_args(distro: &str, script: &str) -> Vec<String> {
    let mut a = Vec::new();
    if !distro.is_empty() {
        a.push("-d".to_string());
        a.push(distro.to_string());
    }
    a.extend([
        "--exec".to_string(),
        "bash".into(),
        "-lc".into(),
        format!("{}; {script}", crate::remote::wsl::PATH_PREFIX),
    ]);
    a
}

/// How an output gets made here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Method {
    /// By the system's tool (ISCC, wix, dpkg-deb, rpmbuild, appimagetool).
    Tool,
    /// By Final Forge itself.
    Builtin,
    /// A tool is missing: which, and how to get it.
    Missing { tool: String, hint: String },
    /// Not on this machine (why).
    Unsupported(String),
}

/// The language's build tool in Linux.
fn linux_build_tool(language: &str) -> &'static str {
    match language {
        "nim" => "nimble",
        "zig" => "zig",
        "go" => "go",
        "python" => "uv",
        _ => "cargo",
    }
}

/// How `target` gets made with `env` for a `language` project with the
/// settings `s` (its own Linux build, the Alpine build environment).
pub fn method(target: Target, env: &Environment, language: &str, s: &InstallerSettings) -> Method {
    let custom_linux_build = !s.build.linux.trim().is_empty();
    let alpine = super::settings::builds_in_alpine(language, s);
    match target {
        Target::Inno | Target::Msi | Target::Zip if env.host != Host::Windows => Method::Unsupported("Windows installers are made on Windows".into()),
        Target::Inno => match env.iscc {
            Some(_) => Method::Tool,
            None => Method::Missing { tool: "Inno Setup".into(), hint: "Inno Setup 6 (winget install --id JRSoftware.InnoSetup --scope user), or from jrsoftware.org".into() },
        },
        Target::Msi => match env.wix {
            Some(_) => Method::Tool,
            None => Method::Missing { tool: "WiX".into(), hint: "WiX 5 (dotnet tool install --global wix --version 5.0.2; needs the .NET SDK. WiX 6 and later also work once you accept their maintenance-fee EULA)".into() },
        },
        Target::Zip => Method::Builtin,
        _ => {
            let Some(linux) = &env.linux else {
                return Method::Unsupported(if env.host == Host::Windows { "Linux packages are built in WSL: install it with wsl --install (a distribution with Rust)".into() } else { "Linux could not be asked for its tools".into() });
            };
            if target == Target::Apk && alpine {
                // Built in the Alpine build environment: its own Rust.
                return match ["unshare", "curl"].into_iter().find(|t| !linux.has(t)) {
                    Some(t) => Method::Missing { tool: t.into(), hint: format!("{t} in Linux, for the Alpine build environment ({})", tools::linux_install_command(t, linux.family()).unwrap_or_else(|| format!("install {}", if t == "unshare" { "util-linux" } else { t }))) },
                    None => Method::Builtin,
                };
            }
            let build = linux_build_tool(language);
            if !custom_linux_build && !linux.has(build) {
                return Method::Missing { tool: build.into(), hint: format!("{build} in Linux{}", if build == "cargo" { " (curl https://sh.rustup.rs -sSf | sh)" } else { "" }) };
            }
            match target {
                Target::Deb => if linux.has("dpkg-deb") { Method::Tool } else { Method::Builtin },
                Target::Rpm => if linux.has("rpmbuild") { Method::Tool } else { Method::Builtin },
                Target::AppImage if linux.has("appimagetool") => Method::Tool,
                Target::AppImage => Method::Missing { tool: "appimagetool".into(), hint: tools::linux_install_command("appimagetool", linux.family()).unwrap_or_default() },
                _ => Method::Builtin,
            }
        }
    }
}

/// What to build.
#[derive(Clone, Debug)]
pub struct Request {
    pub project: ProjectInfo,
    pub settings: InstallerSettings,
    pub targets: Vec<Target>,
    /// Where the outputs go (`target/installer` by default).
    pub out_dir: PathBuf,
    /// Extra environment of the Windows build (`CARGO_TARGET_DIR`...).
    pub windows_env: Vec<(String, String)>,
    /// Extra environment of the Linux build (`CARGO_TARGET_DIR`,
    /// `FINAL_FORGE_CARGO`).
    pub linux_env: Vec<(String, String)>,
    /// Leave the program as built (no build step).
    pub skip_build: bool,
}

impl Request {
    pub fn new(project: ProjectInfo, settings: InstallerSettings, targets: Vec<Target>) -> Request {
        let out_dir = default_out_dir(&project.dir);
        Request {
            project,
            settings,
            targets,
            out_dir,
            windows_env: Vec::new(),
            linux_env: Vec::new(),
            skip_build: false,
        }
    }
}

/// The project's installer folder.
pub fn default_out_dir(project: &Path) -> PathBuf {
    project.join("target").join("installer")
}

/// What a step does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Writes the generated files.
    Generate,
    /// Runs a program.
    Command {
        program: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: Vec<(String, String)>,
    },
    /// Makes an output with Final Forge's own writer.
    Builtin(Target),
}

/// One step of a [`Plan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// For the Messages pane (`Compiling the Inno Setup script`).
    pub title: String,
    pub action: Action,
    /// The outputs that need it: when it fails they are skipped.
    pub needed_by: Vec<Target>,
    /// The output it makes, checked when it ends.
    pub makes: Option<(Target, PathBuf)>,
}

/// The steps, and the outputs that cannot be made here (why).
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub unavailable: Vec<(Target, Method)>,
}

impl Plan {
    /// The command lines, for people (and the tests).
    pub fn describe(&self) -> Vec<String> {
        self.steps
            .iter()
            .map(|s| match &s.action {
                Action::Generate => format!("{}: generate", s.title),
                Action::Builtin(t) => format!("{}: built-in {}", s.title, t.key()),
                Action::Command { program, args, .. } => format!(
                    "{}: {} {}",
                    s.title,
                    super::file_name_any(program).unwrap_or_default(),
                    args.join(" ")
                ),
            })
            .collect()
    }
}

/// The Rust target folder of the project: `CARGO_TARGET_DIR` (the
/// request's, else the process's), else the `target` of the outermost
/// workspace that has the project.
pub fn rust_target_dir(project: &Path, env: &[(String, String)]) -> PathBuf {
    if let Some((_, v)) = env.iter().find(|(k, _)| k == "CARGO_TARGET_DIR") {
        return PathBuf::from(v);
    }
    if let Some(v) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(v);
    }
    // A project inside a workspace builds into the workspace's target.
    if !std::fs::read_to_string(project.join("Cargo.toml")).is_ok_and(|t| t.contains("[workspace]"))
    {
        let mut dir = project.parent();
        while let Some(d) = dir {
            if std::fs::read_to_string(d.join("Cargo.toml"))
                .is_ok_and(|t| t.contains("[workspace]"))
            {
                return d.join("target");
            }
            dir = d.parent();
        }
    }
    project.join("target")
}

/// The Python program's main script (`main.py`, `app.py`,
/// `src/<pkg>/__main__.py`, `<pkg>.py`).
fn python_main(p: &ProjectInfo) -> String {
    let ident = p.name.replace('-', "_");
    [
        String::from("main.py"),
        "app.py".into(),
        format!("src/{ident}/__main__.py"),
        format!("{ident}.py"),
    ]
    .into_iter()
    .find(|c| p.dir.join(c).is_file())
    .unwrap_or_else(|| "main.py".into())
}

/// The Windows build: program, arguments, and the program it makes.
pub fn windows_build(
    p: &ProjectInfo,
    r: &Resolved,
    env: &[(String, String)],
) -> (PathBuf, Vec<String>, PathBuf) {
    let b = &r.s.build;
    if !b.windows.trim().is_empty() {
        let out = if b.windows_output.is_empty() {
            p.dir.join(format!("{}.exe", r.exe))
        } else {
            p.dir.join(&b.windows_output)
        };
        return (
            PathBuf::from("cmd"),
            vec!["/C".into(), b.windows.clone()],
            out,
        );
    }
    let exe = format!("{}.exe", r.exe);
    match p.language.as_str() {
        "zig" => (
            PathBuf::from("zig"),
            vec!["build".into(), "-Doptimize=ReleaseSafe".into()],
            p.dir.join("zig-out").join("bin").join(&exe),
        ),
        "python" => (
            PathBuf::from("uv"),
            [
                "run",
                "--with",
                "pyinstaller",
                "pyinstaller",
                "--noconfirm",
                "--onefile",
                "--windowed",
                "--name",
                &r.exe,
                &python_main(p),
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            p.dir.join("dist").join(&exe),
        ),
        other => crate::lang::by_id(other)
            .and_then(|l| l.deploy_command(p, &exe))
            .unwrap_or_else(|| {
                (
                    crate::lang::cargo_program(),
                    vec!["build".into(), "--release".into(), "--color=never".into()],
                    rust_target_dir(&p.dir, env).join("release").join(&exe),
                )
            }),
    }
}

/// The project folder as the Linux side sees it.
fn linux_path(host: Host, p: &Path) -> String {
    match host {
        Host::Windows => crate::remote::wsl::to_linux(p)
            .unwrap_or_else(|| p.to_string_lossy().replace('\\', "/")),
        Host::Linux => p.to_string_lossy().into_owned(),
    }
}

/// A project's cargo target folder name in Final Forge's caches.
fn target_name(name: &str) -> String {
    name.replace(
        |c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "_",
    )
}

/// The Linux build of the program (see [`LinuxBuild`]).
pub fn linux_build(p: &ProjectInfo, r: &Resolved, host: Host) -> LinuxBuild {
    let project = linux_path(host, &p.dir);
    let b = &r.s.build;
    let cargo = "${FINAL_FORGE_CARGO:-cargo}";
    let target_dir = (p.language == "rust" && b.linux.trim().is_empty()).then(|| match host {
        Host::Windows => format!("~/.cache/final-forge/target/{}", target_name(&r.name)),
        Host::Linux => format!("{project}/target"),
    });
    let (command, output) = if !b.linux.trim().is_empty() {
        (
            b.linux.clone(),
            format!(
                "\"$PROJECT\"/{}",
                generate::sh(if b.linux_output.is_empty() {
                    &r.exe
                } else {
                    &b.linux_output
                })
            ),
        )
    } else {
        match p.language.as_str() {
            "zig" => (
                "zig build -Doptimize=ReleaseSafe".into(),
                format!("\"$PROJECT/zig-out/bin/{}\"", r.exe),
            ),
            "python" => (
                format!(
                    "uv run --with pyinstaller pyinstaller --noconfirm --onefile --name {} {}",
                    generate::sh(&r.exe),
                    generate::sh(&python_main(p))
                ),
                format!("\"$PROJECT/dist/{}\"", r.exe),
            ),
            other => crate::lang::by_id(other)
                .and_then(|l| l.deploy_script(p, &r.exe))
                .unwrap_or_else(|| {
                    (
                        format!("{cargo} build --release --color=never"),
                        format!("\"$CARGO_TARGET_DIR/release/{}\"", r.exe),
                    )
                }),
        }
    };
    let alpine = super::settings::builds_in_alpine(&p.language, &r.s).then(|| target_name(&r.name));
    let apk = if let Some(name) = &alpine {
        // Inside Alpine: musl, linked dynamically (so it can load Alpine's GTK).
        Some((
            format!(
                "alpine_run 'cd \"$PROJECT\" && RUSTFLAGS=\"-C target-feature=-crt-static\" CARGO_TARGET_DIR=/build/{name} cargo build --release --color=never'"
            ),
            format!("\"$ALPINE/root/build/{name}/release/{}\"", r.exe),
        ))
    } else {
        (p.language == "rust" && !r.s.linux.apk_rust_target.is_empty()).then(|| {
            let t = generate::sh(&r.s.linux.apk_rust_target);
            (
                format!("{cargo} build --release --color=never --target {t}"),
                format!(
                    "\"$CARGO_TARGET_DIR/{}/release/{}\"",
                    r.s.linux.apk_rust_target, r.exe
                ),
            )
        })
    };
    LinuxBuild {
        project,
        command,
        output,
        apk,
        alpine,
        target_dir,
    }
}

/// The files the Windows outputs carry.
pub fn windows_input(
    req: &Request,
    r: &Resolved,
    env: &Environment,
    exe: PathBuf,
) -> Result<WindowsInput, String> {
    let s = &r.s;
    let p = &req.project;
    let file = |rel: &str| {
        (!rel.is_empty())
            .then(|| p.dir.join(rel))
            .filter(|f| f.is_file())
    };
    let gtk = if p.gtk_on_windows || s.windows.gtk_runtime {
        env.gtk_runtime.clone()
    } else {
        None
    };
    Ok(WindowsInput {
        exe,
        files: payload::extra_files(&p.dir, &s.files)?,
        gtk,
        icon: file(&s.icon),
        license: file(&s.license_file),
        out_dir: req.out_dir.clone(),
    })
}

/// The folder of the Linux files (`<out>/linux`).
pub fn linux_dir(req: &Request) -> PathBuf {
    req.out_dir.join("linux")
}

/// The Linux build of the program, once built (`<out>/linux/bin/<exe>`).
pub fn linux_program(req: &Request, r: &Resolved, apk: bool) -> PathBuf {
    linux_dir(req).join("bin").join(if apk {
        format!("{}-apk", r.exe)
    } else {
        r.exe.clone()
    })
}

/// The command that runs `build-linux.sh <steps>` on the Linux side.
fn linux_command(req: &Request, env: &Environment, steps: &[&str]) -> Action {
    let script = linux_dir(req).join("build-linux.sh");
    let mut line = String::new();
    crate::remote::wsl::export_env(&mut line, &req.linux_env);
    line.push_str(&format!(
        "bash {} {}",
        generate::sh(&linux_path(env.host, &script)),
        steps
            .iter()
            .map(|s| generate::sh(s))
            .collect::<Vec<_>>()
            .join(" ")
    ));
    match (env.host, &env.wsl) {
        (Host::Windows, Some(w)) => Action::Command {
            program: w.exe.clone(),
            args: wsl_args(&w.distro, &line),
            cwd: None,
            env: vec![("MSYS_NO_PATHCONV".into(), "1".into())],
        },
        _ => Action::Command {
            program: PathBuf::from("bash"),
            args: vec!["-lc".into(), line],
            cwd: None,
            env: Vec::new(),
        },
    }
}

/// The file `generate_files` writes for the signing command: the command with `{file}` replaced by the
/// script's first argument, so no quoting travels through a command line (REMOTE-21).
fn sign_script(out_dir: &Path) -> PathBuf {
    out_dir.join("windows").join("sign.cmd")
}

/// The text of `sign.cmd` for the user's signing `command` (`{file}` stands for the file to sign).
fn sign_script_text(command: &str) -> String {
    format!("@echo off\r\n{}\r\n", command.replace("{file}", "\"%~1\""))
}

/// The signing command for `file` on Windows: runs the generated `sign.cmd` with the path as its argument.
fn sign_windows(out_dir: &Path, file: &Path) -> Action {
    Action::Command {
        program: sign_script(out_dir),
        args: vec![file.to_string_lossy().into_owned()],
        cwd: None,
        env: Vec::new(),
    }
}

/// The steps that build `req` with `env` (validation errors: none).
pub fn plan(req: &Request, env: &Environment) -> Result<Plan, Vec<String>> {
    let errors: Vec<String> = super::settings::validate(&req.project, &req.settings)
        .into_iter()
        .filter(|p| p.error)
        .map(|p| format!("{} > {}: {}", p.tab, p.field, p.message))
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let r = super::settings::resolve(&req.project, &req.settings);
    let mut plan = Plan::default();
    let mut targets: Vec<Target> = Vec::new();
    for t in Target::ALL {
        if !req.targets.contains(&t) {
            continue;
        }
        match method(t, env, &req.project.language, &req.settings) {
            m @ (Method::Missing { .. } | Method::Unsupported(_)) => plan.unavailable.push((t, m)),
            _ => targets.push(t),
        }
    }
    if targets.is_empty() {
        return Ok(plan);
    }
    let windows: Vec<Target> = targets.iter().copied().filter(|t| !t.is_linux()).collect();
    // A program that needs the GTK runtime fails to start everywhere without it.
    if !windows.is_empty()
        && (req.project.gtk_on_windows || req.settings.windows.gtk_runtime)
        && env.gtk_runtime.is_none()
    {
        return Err(vec!["Windows > GTK runtime: this program needs the GTK runtime, which is not on this computer. Run Project > Fetch GTK Runtime, then build again.".into()]);
    }
    let linux: Vec<Target> = targets.iter().copied().filter(|t| t.is_linux()).collect();
    plan.steps.push(Step {
        title: "Writing the installer files".into(),
        action: Action::Generate,
        needed_by: targets.clone(),
        makes: None,
    });
    let out = |t: Target| req.out_dir.join(generate::output_name(&r, t));
    if !windows.is_empty() {
        let (program, args, exe) = windows_build(&req.project, &r, &req.windows_env);
        if !req.skip_build {
            plan.steps.push(Step {
                title: format!("Building {} for release", r.app_name),
                action: Action::Command {
                    program,
                    args,
                    cwd: Some(req.project.dir.clone()),
                    env: req.windows_env.clone(),
                },
                needed_by: windows.clone(),
                makes: None,
            });
        }
        if !r.s.signing.windows.is_empty() {
            plan.steps.push(Step {
                title: "Signing the program".into(),
                action: sign_windows(&req.out_dir, &exe),
                needed_by: windows.clone(),
                makes: None,
            });
        }
        for t in &windows {
            let file = out(*t);
            let action = match t {
                Target::Inno => {
                    let iss = req.out_dir.join("windows").join(format!("{}.iss", r.name));
                    Action::Command {
                        program: env.iscc.clone().unwrap_or_default(),
                        args: vec!["/Q".into(), iss.to_string_lossy().into_owned()],
                        cwd: None,
                        env: Vec::new(),
                    }
                }
                Target::Msi => {
                    let wxs = req.out_dir.join("windows").join(format!("{}.wxs", r.name));
                    Action::Command {
                        program: env.wix.clone().unwrap_or_default(),
                        args: vec![
                            "build".into(),
                            "-arch".into(),
                            r.s.architecture.label().into(),
                            "-o".into(),
                            file.to_string_lossy().into_owned(),
                            wxs.to_string_lossy().into_owned(),
                        ],
                        cwd: None,
                        env: Vec::new(),
                    }
                }
                _ => Action::Builtin(*t),
            };
            plan.steps.push(Step {
                title: t.label().to_string(),
                action,
                needed_by: vec![*t],
                makes: Some((*t, file.clone())),
            });
            if !r.s.signing.windows.is_empty() && *t != Target::Zip {
                plan.steps.push(Step {
                    title: format!(
                        "Signing {}",
                        super::file_name_any(&file).unwrap_or_default()
                    ),
                    action: sign_windows(&req.out_dir, &file),
                    needed_by: vec![*t],
                    makes: None,
                });
            }
        }
    }
    if !linux.is_empty() {
        if !req.skip_build {
            let alpine = super::settings::builds_in_alpine(&req.project.language, &r.s);
            // The .apk built in Alpine needs nothing of the glibc build.
            let glibc: Vec<Target> = linux
                .iter()
                .copied()
                .filter(|t| !(alpine && *t == Target::Apk))
                .collect();
            if !glibc.is_empty() {
                plan.steps.push(Step {
                    title: format!("Building {} in Linux", r.app_name),
                    action: linux_command(req, env, &["build"]),
                    needed_by: glibc,
                    makes: None,
                });
            }
            if linux.contains(&Target::Apk) && alpine {
                plan.steps.push(Step {
                    title: "Preparing the Alpine build environment".into(),
                    action: linux_command(req, env, &["alpine_env"]),
                    needed_by: vec![Target::Apk],
                    makes: None,
                });
                plan.steps.push(Step {
                    title: format!("Building {} in Alpine (musl)", r.app_name),
                    action: linux_command(req, env, &["build_apk"]),
                    needed_by: vec![Target::Apk],
                    makes: None,
                });
            } else if linux.contains(&Target::Apk)
                && !r.s.linux.apk_rust_target.is_empty()
                && req.project.language == "rust"
            {
                plan.steps.push(Step {
                    title: format!(
                        "Building {} for Alpine ({})",
                        r.app_name, r.s.linux.apk_rust_target
                    ),
                    action: linux_command(req, env, &["build_apk"]),
                    needed_by: vec![Target::Apk],
                    makes: None,
                });
            }
        }
        for t in &linux {
            let tool = method(*t, env, &req.project.language, &req.settings) == Method::Tool;
            let action = if tool {
                linux_command(
                    req,
                    env,
                    &[match t {
                        Target::Deb => "deb",
                        Target::Rpm => "rpm",
                        _ => "appimage",
                    }],
                )
            } else {
                Action::Builtin(*t)
            };
            let file = out(*t);
            plan.steps.push(Step {
                title: t.label().to_string(),
                action,
                needed_by: vec![*t],
                makes: Some((*t, file.clone())),
            });
            if !tool && !r.s.signing.linux.is_empty() {
                plan.steps.push(Step {
                    title: format!(
                        "Signing {}",
                        file.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    ),
                    action: linux_command(req, env, &["sign", &linux_path(env.host, &file)]),
                    needed_by: vec![*t],
                    makes: None,
                });
            }
        }
    }
    Ok(plan)
}

// ---------------------------------------------------------------------------
// Generating the files
// ---------------------------------------------------------------------------

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes every generated file of `req` (see the module docs); the files
/// written.
pub fn generate_files(req: &Request, env: &Environment) -> Result<Vec<PathBuf>, String> {
    let r = super::settings::resolve(&req.project, &req.settings);
    let mut written = Vec::new();
    let mut put = |path: PathBuf, data: &[u8]| -> Result<(), String> {
        write(&path, data)?;
        written.push(path);
        Ok(())
    };
    let wants = |t: Target| req.targets.contains(&t);
    if wants(Target::Inno) || wants(Target::Msi) {
        let (_, _, exe) = windows_build(&req.project, &r, &req.windows_env);
        let w = windows_input(req, &r, env, exe)?;
        let dir = req.out_dir.join("windows");
        if wants(Target::Inno) {
            put(
                dir.join(format!("{}.iss", r.name)),
                generate::inno_script(&r, &w).as_bytes(),
            )?;
        }
        if wants(Target::Msi) {
            put(
                dir.join(format!("{}.wxs", r.name)),
                generate::wix_source(&r, &w).as_bytes(),
            )?;
        }
    }
    if !r.s.signing.windows.is_empty() && req.targets.iter().any(|t| !t.is_linux()) {
        put(
            sign_script(&req.out_dir),
            sign_script_text(&r.s.signing.windows).as_bytes(),
        )?;
    }
    if req.targets.iter().any(|t| t.is_linux()) {
        let dir = linux_dir(req);
        let extra = payload::extra_files(&req.project.dir, &r.s.files)?;
        let tree = generate::linux_tree(&r, &req.project.dir, &extra, Family::Other);
        // The tree afresh (no files of an earlier build left over).
        let _ = std::fs::remove_dir_all(dir.join("root"));
        for e in &tree {
            match &e.content {
                generate::Content::Program => {}
                generate::Content::Bytes(b) => put(dir.join("root").join(&e.path), b)?,
                generate::Content::File(f) => put(
                    dir.join("root").join(&e.path),
                    &std::fs::read(f).map_err(|err| format!("{}: {err}", f.display()))?,
                )?,
            }
        }
        put(
            dir.join("debian").join("control"),
            generate::deb_control(&r, 0).as_bytes(),
        )?;
        put(
            dir.join("debian").join("postinst"),
            generate::deb_postinst().as_bytes(),
        )?;
        if let Some(lic) = (!r.s.license_file.is_empty())
            .then(|| req.project.dir.join(&r.s.license_file))
            .filter(|f| f.is_file())
        {
            put(
                dir.join("debian").join("copyright"),
                &std::fs::read(&lic).map_err(|e| e.to_string())?,
            )?;
        }
        put(
            dir.join(format!("{}.spec", r.package)),
            generate::rpm_spec(&r, &tree).as_bytes(),
        )?;
        put(dir.join("APKBUILD"), generate::apkbuild(&r).as_bytes())?;
        put(
            dir.join("appimage").join("AppRun"),
            generate::app_run(&r).as_bytes(),
        )?;
        put(
            dir.join("appimage").join(format!("{}.desktop", r.app_id)),
            generate::desktop_entry(&r, true).as_bytes(),
        )?;
        put(
            dir.join("build-linux.sh"),
            generate::linux_script(&r, &linux_build(&req.project, &r, env.host), &tree).as_bytes(),
        )?;
    }
    Ok(written)
}

/// Makes `target` with Final Forge's own writer.
pub fn build_builtin(req: &Request, env: &Environment, target: Target) -> Result<PathBuf, String> {
    let r = super::settings::resolve(&req.project, &req.settings);
    std::fs::create_dir_all(&req.out_dir).map_err(|e| format!("{}: {e}", req.out_dir.display()))?;
    let path = req.out_dir.join(generate::output_name(&r, target));
    let linux_entries = |family: Family, apk: bool| -> Result<Vec<packages::Entry>, String> {
        let extra: Vec<PayloadFile> = payload::extra_files(&req.project.dir, &r.s.files)?;
        let tree = generate::linux_tree(&r, &req.project.dir, &extra, family);
        let mut program = linux_program(req, &r, apk);
        // (Never the glibc build in place of the one made in Alpine.)
        if apk
            && !program.is_file()
            && !super::settings::builds_in_alpine(&req.project.language, &r.s)
        {
            program = linux_program(req, &r, false);
        }
        packages::materialize(&tree, &program)
    };
    match target {
        Target::Zip => {
            let (_, _, exe) = windows_build(&req.project, &r, &req.windows_env);
            let w = windows_input(req, &r, env, exe)?;
            packages::write_zip(
                &r,
                &w.exe,
                &w.files,
                w.license.as_deref(),
                w.gtk.as_deref(),
                &path,
            )
        }
        Target::Deb => packages::write_deb(&r, &linux_entries(Family::Debian, false)?, &path),
        Target::Rpm => packages::write_rpm(&r, &linux_entries(Family::Other, false)?, &path),
        Target::Apk => packages::write_apk(&r, &linux_entries(Family::Other, true)?, &path),
        t => Err(format!("{} has no built-in writer", t.label())),
    }
}

// ---------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------

/// Runs the programs of a plan.
pub trait Runner {
    /// Runs `program args` (in `cwd`, with `env` added); each line it
    /// prints goes to `line`.  `Err`: it could not start or failed.
    fn run(
        &mut self,
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        env: &[(String, String)],
        line: &mut dyn FnMut(&str),
    ) -> Result<(), String>;
}

/// The system's: a hidden console, stdout and stderr as they come.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(
        &mut self,
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        env: &[(String, String)],
        line: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        let resolved = if program.components().count() == 1 {
            crate::lang::find_on_path(&program.to_string_lossy())
                .unwrap_or_else(|| program.to_path_buf())
        } else {
            program.to_path_buf()
        };
        let mut cmd = std::process::Command::new(&resolved);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some(c) = cwd {
            cmd.current_dir(c);
        }
        for (k, v) in env {
            cmd.env(k, v);
        }
        crate::workflow::hide_console(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("{}: {e}", resolved.display()))?;
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            let tx = tx.clone();
            readers.push(std::thread::spawn(move || {
                for l in crate::workflow::lossy_lines(out) {
                    let _ = tx.send(l.trim_end().to_string());
                }
            }));
        }
        if let Some(err) = child.stderr.take() {
            let tx = tx.clone();
            readers.push(std::thread::spawn(move || {
                for l in crate::workflow::lossy_lines(err) {
                    let _ = tx.send(l.trim_end().to_string());
                }
            }));
        }
        drop(tx);
        let mut last = Vec::new();
        for l in rx {
            // wsl.exe prints UTF-16 for its own messages: drop the NULs.
            let l = l.replace('\0', "");
            if !l.trim().is_empty() {
                line(&l);
                last.push(l);
                if last.len() > 8 {
                    last.remove(0);
                }
            }
        }
        for r in readers {
            let _ = r.join();
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            let missing = last
                .iter()
                .rev()
                .find(|l| l.starts_with("MISSING "))
                .cloned();
            Err(missing.unwrap_or_else(|| {
                format!(
                    "{} ended with {}",
                    resolved
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    status
                        .code()
                        .map_or("a signal".into(), |c| format!("code {c}"))
                )
            }))
        }
    }
}

/// What a build made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub made: Vec<(Target, PathBuf)>,
    pub failed: Vec<(Target, String)>,
}

/// Runs `plan` for `req`; `report` hears every line (the Messages pane).
pub fn execute(
    req: &Request,
    env: &Environment,
    plan: &Plan,
    runner: &mut dyn Runner,
    report: &mut dyn FnMut(&str),
) -> Outcome {
    let mut outcome = Outcome::default();
    for (t, m) in &plan.unavailable {
        let why = match m {
            Method::Missing { tool, hint } => format!("{tool} is missing: {hint}"),
            Method::Unsupported(why) => why.clone(),
            _ => String::new(),
        };
        report(&format!("[Skipped] {}: {why}", t.label()));
    }
    for step in &plan.steps {
        let alive: Vec<Target> = step
            .needed_by
            .iter()
            .copied()
            .filter(|t| !outcome.failed.iter().any(|(f, _)| f == t))
            .collect();
        if alive.is_empty() {
            continue;
        }
        report(&format!("{}...", step.title));
        let result = match &step.action {
            Action::Generate => generate_files(req, env).map(|w| {
                report(&format!(
                    "Wrote {} files to {}",
                    w.len(),
                    req.out_dir.display()
                ))
            }),
            Action::Builtin(t) => build_builtin(req, env, *t).map(|_| ()),
            Action::Command {
                program,
                args,
                cwd,
                env: vars,
            } => runner.run(program, args, cwd.as_deref(), vars, &mut |l| {
                report(&format!("  {l}"))
            }),
        };
        let result = result.and_then(|()| match &step.makes {
            Some((_, f)) if !f.is_file() => Err(format!("{} was not made", f.display())),
            _ => Ok(()),
        });
        match result {
            Ok(()) => {
                if let Some((t, f)) = &step.makes {
                    let size = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
                    report(&format!("Made {} ({})", f.display(), human_size(size)));
                    outcome.made.push((*t, f.clone()));
                }
            }
            Err(e) => {
                report(&format!("[Installer Error] {}: {e}", step.title));
                for t in alive {
                    outcome.failed.push((t, e.clone()));
                    outcome.made.retain(|(m, _)| *m != t);
                }
            }
        }
    }
    outcome
}

/// `1.4 MB`.
pub fn human_size(n: u64) -> String {
    match n {
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1 << 20) as f64),
        n if n >= 1 << 10 => format!("{:.0} KB", n as f64 / (1 << 10) as f64),
        n => format!("{n} bytes"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signing_script_receives_the_file_path() {
        assert_eq!(
            sign_script_text("signtool sign /f x.pfx {file}"),
            "@echo off\r\nsigntool sign /f x.pfx \"%~1\"\r\n"
        );
        let Action::Command { program, args, .. } =
            sign_windows(Path::new("/o"), Path::new("C:\\a b\\x.exe"))
        else {
            panic!("a command")
        };
        assert!(program.ends_with("sign.cmd"));
        assert_eq!(args, vec!["C:\\a b\\x.exe".to_string()]);
    }
}
