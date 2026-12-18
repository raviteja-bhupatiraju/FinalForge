//! Run targets: where F9 runs a project (this computer's native window, a
//! Skia window, an Android device or emulator), the Android devices
//! `adb devices -l` lists, the virtual devices `emulator -list-avds` names,
//! and the command lines that build, install and follow an app on one.
//!
//! Everything here is pure or a worker-thread helper.  The programs (`adb`,
//! `emulator`) are called through [`AndroidTools`], so tests use a fake; the
//! IDE side (the tool bar's drop-down, the commands) is
//! `designer/ide/features/runtarget.rs`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::lang::BuildMessage;

// ---- the target ------------------------------------------------------------

/// Where a run goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunTarget {
    /// This computer, the platform's native widgetset.
    Native,
    /// This computer, a window painted by CCL's Skia widgetset.
    Skia,
    /// This computer, a widgetset the program is built with: `win32`, `gtk`, `qt` or `tui` (a terminal).
    Widgetset(String),
    /// A running Android device or emulator (its adb serial).
    Device(String),
    /// A running device or emulator that builds for one CPU (serial, ABI): an x86 emulator running the ARM build through Android's translation.
    DeviceAbi(String, String),
    /// A virtual device that is not running (its AVD name): started first.
    Avd(String),
}

impl RunTarget {
    /// The text kept in the settings.
    pub fn key(&self) -> String {
        match self {
            RunTarget::Native => "native".into(),
            RunTarget::Skia => "skia".into(),
            RunTarget::Widgetset(w) => format!("ws:{w}"),
            RunTarget::Device(s) => format!("android:{s}"),
            RunTarget::DeviceAbi(s, a) => format!("android:{s}@{a}"),
            RunTarget::Avd(n) => format!("avd:{n}"),
        }
    }

    pub fn parse(s: &str) -> Option<RunTarget> {
        let s = s.trim();
        match s {
            "native" | "windows" => Some(RunTarget::Native),
            "skia" => Some(RunTarget::Skia),
            _ => match (s.strip_prefix("android:"), s.strip_prefix("avd:")) {
                (Some(v), _) if !v.is_empty() => Some(match v.split_once('@') {
                    Some((s, a)) if !s.is_empty() && !a.is_empty() => {
                        RunTarget::DeviceAbi(s.to_string(), a.to_string())
                    }
                    _ => RunTarget::Device(v.to_string()),
                }),
                (_, Some(v)) if !v.is_empty() => Some(RunTarget::Avd(v.to_string())),
                _ => s
                    .strip_prefix("ws:")
                    .filter(|w| WIDGETSETS.iter().any(|(id, _)| id == w))
                    .map(|w| RunTarget::Widgetset(w.to_string())),
            },
        }
    }

    pub fn is_android(&self) -> bool {
        matches!(
            self,
            RunTarget::Device(_) | RunTarget::DeviceAbi(..) | RunTarget::Avd(_)
        )
    }
}

/// The widgetsets that can be chosen as a target, with the name the box shows.
pub const WIDGETSETS: &[(&str, &str)] = &[
    ("win32", "Windows (Win32)"),
    ("gtk", "GTK 3 window"),
    ("qt", "Qt 6 window"),
    ("tui", "Terminal (TUI)"),
];

/// The CCL cargo feature a widgetset needs (`None`: always built in).
pub fn widgetset_feature(id: &str) -> Option<&'static str> {
    match id {
        "gtk" => Some("gtk"),
        "qt" => Some("qt"),
        "tui" => Some("tui"),
        "skia" => Some("skia"),
        _ => None,
    }
}

/// The CCL feature the run target asks the build to add (`--features ccl/NAME`).
pub fn target_feature(target: &RunTarget) -> Option<&'static str> {
    match target {
        RunTarget::Skia => Some("skia"),
        RunTarget::Widgetset(w) => widgetset_feature(w),
        _ => None,
    }
}

/// Whether the project's `Cargo.toml` has a dependency named `ccl`, so `--features ccl/NAME` can be given.
pub fn has_ccl_dependency(root: &Path) -> bool {
    std::fs::read_to_string(root.join("Cargo.toml")).is_ok_and(|t| {
        t.lines().any(|l| {
            let l = l.trim();
            l.starts_with("ccl ") || l.starts_with("ccl=") || l == "[dependencies.ccl]"
        })
    })
}

/// The name of this computer's native target ("Windows (native)").
pub fn native_label() -> &'static str {
    if cfg!(windows) {
        "Windows (native)"
    } else if cfg!(target_os = "macos") {
        "macOS (native)"
    } else {
        "Linux (native)"
    }
}

/// The name of this computer's Skia window target.
pub fn skia_label() -> &'static str {
    if cfg!(windows) {
        "Windows (Skia window)"
    } else if cfg!(target_os = "macos") {
        "macOS (Skia window)"
    } else {
        "Linux (Skia window)"
    }
}

/// Why the Android targets are off for a project that is not an Android app.
pub const NOT_ANDROID: &str = "Not an Android project: make one with File > New > Android App";
/// The one row shown when there is no Android SDK.
pub const NO_SDK: &str = "Android SDK not found (set ANDROID_SDK_ROOT)";

// ---- the project -------------------------------------------------------------

/// Whether `root` is an Android app: an `android/AndroidManifest.xml` and a
/// `build-android.ps1` or `.sh` beside `Cargo.toml`.
pub fn is_android_project(root: &Path) -> bool {
    root.join("android").join("AndroidManifest.xml").is_file()
        && (root.join("build-android.ps1").is_file() || root.join("build-android.sh").is_file())
}

/// Whether the project can run in a Skia window: its `Cargo.toml` asks for
/// CCL's `skia` feature (or has a feature of that name).
pub fn supports_skia(root: &Path) -> bool {
    // A Craw Android project runs on the Skia widgetset by definition.
    (root.join("craw.toml").is_file() && is_android_project(root))
        || std::fs::read_to_string(root.join("Cargo.toml")).is_ok_and(|t| manifest_has_skia(&t))
}

pub fn manifest_has_skia(cargo_toml: &str) -> bool {
    cargo_toml.lines().any(|l| {
        let l = l.trim();
        !l.starts_with('#')
            && (l.contains("\"skia\"") || l.starts_with("skia ") || l.starts_with("skia="))
    })
}

/// The application id of an `AndroidManifest.xml` (`package="..."` of the `<manifest` tag).
/// `None` unless it is a Java package name: it reaches `adb shell` (REMOTE-27).
pub fn package_of_manifest(xml: &str) -> Option<String> {
    let start = xml.find("<manifest")?;
    let tag = &xml[start..];
    let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
    let at = tag.find("package=\"")? + "package=\"".len();
    let end = tag[at..].find('"')?;
    let p = &tag[at..at + end];
    let segment = |s: &str| {
        s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    (p.len() <= 255 && p.contains('.') && p.split('.').all(segment)).then(|| p.to_string())
}

/// The application id of the project at `root`.
pub fn package_of(root: &Path) -> Option<String> {
    package_of_manifest(
        &std::fs::read_to_string(root.join("android").join("AndroidManifest.xml")).ok()?,
    )
}

/// Whether the target may be chosen for the project; `Err`: the hint saying why not.
pub fn target_enabled(
    target: &RunTarget,
    android_project: bool,
    skia_ok: bool,
) -> Result<(), &'static str> {
    match target {
        RunTarget::Native => Ok(()),
        RunTarget::Skia if skia_ok => Ok(()),
        RunTarget::Skia => Err(
            "This project does not use CCL's skia feature: add it to the ccl dependency in Cargo.toml",
        ),
        RunTarget::Widgetset(w) if w == "win32" && !cfg!(windows) => {
            Err("The Win32 widgetset is for Windows")
        }
        RunTarget::Widgetset(_) => Ok(()),
        // Starting a virtual device needs no Android project; running the app on one does.
        RunTarget::Avd(_) => Ok(()),
        RunTarget::Device(_) | RunTarget::DeviceAbi(..) if android_project => Ok(()),
        RunTarget::Device(_) | RunTarget::DeviceAbi(..) => Err(NOT_ANDROID),
    }
}

// ---- the SDK and the tools -----------------------------------------------------

/// The places the Android SDK may be, best first (`env`: reads an
/// environment variable).
pub fn sdk_candidates(env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(v) = env(var).filter(|v| !v.trim().is_empty()) {
            // A variable that names `platform-tools` (a common slip) means the folder above it.
            let p = PathBuf::from(v.trim().trim_end_matches(['\\', '/']));
            let leaf = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase());
            out.push(
                if matches!(leaf.as_deref(), Some("platform-tools" | "emulator")) {
                    p.parent().map(Path::to_path_buf).unwrap_or(p)
                } else {
                    p
                },
            );
        }
    }
    if let Some(v) = env("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(v).join("Android").join("Sdk"));
    }
    if let Some(h) = env("HOME")
        .or_else(|| env("USERPROFILE"))
        .filter(|v| !v.is_empty())
    {
        out.push(PathBuf::from(&h).join("Android").join("Sdk"));
        out.push(
            PathBuf::from(&h)
                .join("Library")
                .join("Android")
                .join("sdk"),
        );
    }
    out
}

/// The first candidate that exists (`exists`: tells a folder from a missing one).
pub fn find_sdk_with(
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    sdk_candidates(env).into_iter().find(|p| exists(p))
}

/// The Android SDK on this machine.
pub fn find_sdk() -> Option<PathBuf> {
    find_sdk_with(&|k| std::env::var(k).ok(), &|p| {
        p.join("platform-tools").is_dir() || p.join("emulator").is_dir()
    })
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// `adb` in the SDK.
pub fn adb_path(sdk: &Path) -> PathBuf {
    sdk.join("platform-tools").join(exe("adb"))
}

/// `emulator` in the SDK.
pub fn emulator_path(sdk: &Path) -> PathBuf {
    sdk.join("emulator").join(exe("emulator"))
}

/// Runs the SDK's command line programs.
pub trait AndroidTools: Send + Sync {
    /// The SDK folder (`None`: not found).
    fn sdk(&self) -> Option<PathBuf>;
    /// Whether `adb` exists.
    fn has_adb(&self) -> bool;
    /// Whether `emulator` exists.
    fn has_emulator(&self) -> bool;
    /// `adb args`: its output, or why it failed.
    fn adb(&self, args: &[&str]) -> Result<String, String>;
    /// `emulator args` (waits for it to end: `-list-avds`).
    fn emulator(&self, args: &[&str]) -> Result<String, String>;
    /// Starts `emulator args` and leaves it running.
    fn emulator_start(&self, args: &[&str]) -> Result<(), String>;
}

/// The real programs of the SDK at `sdk`.
pub struct SdkTools {
    pub sdk: Option<PathBuf>,
}

impl SdkTools {
    pub fn find() -> SdkTools {
        SdkTools { sdk: find_sdk() }
    }
}

fn hide_window(cmd: &mut Command) {
    super::hide_console(cmd);
}

/// Reads `r` to its end on a thread into a buffer that can be looked at at any
/// time; the receiver gets a message when the end was reached.
fn drain_into<R: std::io::Read + Send + 'static>(
    r: Option<R>,
) -> (
    Arc<std::sync::Mutex<Vec<u8>>>,
    std::sync::mpsc::Receiver<()>,
) {
    let buf = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(mut r) = r {
        let b = buf.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = r.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                b.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend_from_slice(&chunk[..n]);
            }
            let _ = tx.send(());
        });
    } else {
        let _ = tx.send(());
    }
    (buf, rx)
}

/// The first adb command of a session starts adb's server as a background process; started by a
/// command whose output is piped, the server may hold those pipes for good.  So it is started once,
/// with no pipes, before the first command (REMOTE-26).
fn start_adb_server_once(adb: &Path, args: &[&str]) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static STARTED: AtomicBool = AtomicBool::new(false);
    if matches!(args.first(), Some(&("kill-server" | "start-server"))) {
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let mut cmd = Command::new(adb);
    cmd.arg("start-server")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_window(&mut cmd);
    let Ok(mut child) = cmd.spawn() else {
        return;
    };
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs `program args`, giving up after `limit`.
fn run_limited(program: &Path, args: &[&str], limit: Duration) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", program.display()))?;
    // Read in chunks into shared buffers: a background process the program started (adb's
    // server) may hold the pipes open after the program itself ended, and then the end of
    // the stream never comes.
    let (out, out_done) = drain_into(child.stdout.take());
    let (err, err_done) = drain_into(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} did not answer in {} seconds.",
                    program.display(),
                    limit.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    // The child is gone: the rest of its output is in the pipe already.
    let grace = Duration::from_millis(500);
    let _ = out_done.recv_timeout(grace);
    let _ = err_done.recv_timeout(grace);
    let text = |b: &Arc<std::sync::Mutex<Vec<u8>>>| {
        String::from_utf8_lossy(&b.lock().unwrap_or_else(|e| e.into_inner())).into_owned()
    };
    let (out, err) = (text(&out), text(&err));
    if status.success() {
        Ok(out)
    } else {
        Err(format!(
            "{}{}",
            err.trim(),
            if err.trim().is_empty() {
                out.trim()
            } else {
                ""
            }
        ))
    }
}

impl AndroidTools for SdkTools {
    fn sdk(&self) -> Option<PathBuf> {
        self.sdk.clone()
    }
    fn has_adb(&self) -> bool {
        self.sdk.as_deref().is_some_and(|s| adb_path(s).is_file())
    }
    fn has_emulator(&self) -> bool {
        self.sdk
            .as_deref()
            .is_some_and(|s| emulator_path(s).is_file())
    }
    fn adb(&self, args: &[&str]) -> Result<String, String> {
        let sdk = self.sdk.as_deref().ok_or(NO_SDK)?;
        start_adb_server_once(&adb_path(sdk), args);
        run_limited(&adb_path(sdk), args, Duration::from_secs(20))
    }
    fn emulator(&self, args: &[&str]) -> Result<String, String> {
        let sdk = self.sdk.as_deref().ok_or(NO_SDK)?;
        run_limited(&emulator_path(sdk), args, Duration::from_secs(20))
    }
    fn emulator_start(&self, args: &[&str]) -> Result<(), String> {
        let sdk = self.sdk.as_deref().ok_or(NO_SDK)?;
        let p = emulator_path(sdk);
        let mut cmd = Command::new(&p);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_window(&mut cmd);
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start {}: {e}", p.display()))
    }
}

// ---- parsing ---------------------------------------------------------------------

/// A device `adb devices -l` lists.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Device {
    pub serial: String,
    /// `device`, `offline`, `unauthorized`, ...
    pub state: String,
    pub model: String,
    pub product: String,
    /// The AVD an emulator runs (filled by [`detect`]).
    pub avd: String,
    /// The CPUs it runs, the native one first (`ro.product.cpu.abilist`; filled by [`detect`]).
    pub abis: Vec<String>,
}

impl Device {
    pub fn is_emulator(&self) -> bool {
        self.serial.starts_with("emulator-")
    }

    /// Ready to install on.
    pub fn is_ready(&self) -> bool {
        self.state == "device"
    }

    /// `Pixel 3a API 34 (emulator-5554)`; a device that cannot be used yet says why (`offline`).
    pub fn label(&self) -> String {
        let name = if !self.avd.is_empty() {
            pretty_avd(&self.avd)
        } else if !self.model.is_empty() {
            self.model.replace('_', " ")
        } else if !self.product.is_empty() {
            self.product.replace('_', " ")
        } else {
            "Android device".to_string()
        };
        let state = if self.is_ready() {
            String::new()
        } else {
            format!(" - {}", self.state)
        };
        format!("{name} ({}){state}", self.serial)
    }
}

/// `Pixel_3a_API_34_extension_level_7_x86_64` as `Pixel 3a API 34`.
pub fn pretty_avd(name: &str) -> String {
    let words: Vec<&str> = name.split('_').filter(|w| !w.is_empty()).collect();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        if w.eq_ignore_ascii_case("extension")
            && words
                .get(i + 1)
                .is_some_and(|x| x.eq_ignore_ascii_case("level"))
        {
            // `extension level 7`
            i += 3;
            continue;
        }
        out.push(w);
        i += 1;
    }
    // A trailing ABI (`x86 64`, `arm64 v8a`, `x86_64`).
    let abi_tail = |o: &[&str]| -> usize {
        match o {
            [.., a, b] if a.eq_ignore_ascii_case("x86") && *b == "64" => 2,
            [.., a, b] if a.eq_ignore_ascii_case("arm64") && b.eq_ignore_ascii_case("v8a") => 2,
            [.., a]
                if ["x86", "x86_64", "arm64", "arm64-v8a", "armeabi-v7a"]
                    .iter()
                    .any(|x| a.eq_ignore_ascii_case(x)) =>
            {
                1
            }
            _ => 0,
        }
    };
    let cut = abi_tail(&out);
    out.truncate(out.len() - cut);
    if out.is_empty() {
        name.replace('_', " ")
    } else {
        out.join(" ")
    }
}

/// The devices of `adb devices -l`.
pub fn parse_adb_devices(text: &str) -> Vec<Device> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // The header and the daemon's chatter (`* daemon started successfully`).
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
            continue;
        }
        let mut it = line.split_whitespace();
        let (Some(serial), Some(state)) = (it.next(), it.next()) else {
            continue;
        };
        let mut d = Device {
            serial: serial.to_string(),
            state: state.to_string(),
            ..Device::default()
        };
        for kv in it {
            if let Some(v) = kv.strip_prefix("model:") {
                d.model = v.to_string();
            } else if let Some(v) = kv.strip_prefix("product:") {
                d.product = v.to_string();
            }
        }
        out.push(d);
    }
    out
}

/// The AVD names of `emulator -list-avds` (one per line; its `INFO` lines are not names).
pub fn parse_avds(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && !l.starts_with("INFO")
                && !l.starts_with("WARNING")
                && !l.starts_with("ERROR")
                && !l.contains(' ')
        })
        .map(str::to_string)
        .collect()
}

/// The AVD name in the answer of `adb emu avd name` (`Pixel_3a\r\nOK`).
pub fn parse_emu_avd_name(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.eq_ignore_ascii_case("ok") && !l.starts_with("KO"))
        .map(str::to_string)
}

// ---- detection ---------------------------------------------------------------------

/// What the SDK's tools found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detected {
    pub sdk: Option<PathBuf>,
    pub adb: bool,
    pub emulator: bool,
    pub devices: Vec<Device>,
    /// Virtual devices that are not running.
    pub avds: Vec<String>,
    /// Why a tool failed.
    pub problem: Option<String>,
}

/// Asks the tools (off the UI thread: `adb` may start its server).
pub fn detect(tools: &dyn AndroidTools) -> Detected {
    let mut d = Detected {
        sdk: tools.sdk(),
        adb: tools.has_adb(),
        emulator: tools.has_emulator(),
        ..Detected::default()
    };
    if d.adb {
        match tools.adb(&["devices", "-l"]) {
            Ok(t) => d.devices = parse_adb_devices(&t),
            Err(e) => d.problem = Some(e),
        }
        for dev in d
            .devices
            .iter_mut()
            .filter(|x| x.is_emulator() && x.is_ready())
        {
            if let Ok(t) = tools.adb(&["-s", &dev.serial, "emu", "avd", "name"])
                && let Some(n) = parse_emu_avd_name(&t)
            {
                dev.avd = n;
            }
        }
        for dev in d.devices.iter_mut().filter(|x| x.is_ready()) {
            if let Ok(t) = tools.adb(&[
                "-s",
                &dev.serial,
                "shell",
                "getprop",
                "ro.product.cpu.abilist",
            ]) {
                dev.abis = t
                    .trim()
                    .split(',')
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect();
            }
        }
    }
    if d.emulator {
        match tools.emulator(&["-list-avds"]) {
            Ok(t) => {
                let running: Vec<&str> = d
                    .devices
                    .iter()
                    .map(|x| x.avd.as_str())
                    .filter(|a| !a.is_empty())
                    .collect();
                d.avds = parse_avds(&t)
                    .into_iter()
                    .filter(|a| !running.contains(&a.as_str()))
                    .collect();
                // ARM emulators first (the phones' CPU: the launch target to prefer); x86 ones stay valid, after them.
                d.avds.sort_by_key(|a| {
                    !super::android_setup::avd_abi(a, &|k| std::env::var(k).ok())
                        .is_some_and(|x| x.starts_with("arm"))
                });
            }
            Err(e) => d.problem = d.problem.take().or(Some(e)),
        }
    }
    d
}

// ---- the rows of the drop-down --------------------------------------------------------

/// What a row of the target list is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A heading (not pickable).
    Header,
    /// A target.
    Target(RunTarget),
    /// A line of information (not pickable).
    Note,
    /// Detect the devices again.
    Refresh,
    /// Explains how to make virtual devices.
    Manage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetRow {
    /// As the drop-down shows it (a heading reads `-- This computer --`).
    pub text: String,
    pub kind: RowKind,
    pub enabled: bool,
    /// Why it is off.
    pub hint: String,
}

impl TargetRow {
    fn header(t: &str) -> TargetRow {
        TargetRow {
            text: format!("-- {t} --"),
            kind: RowKind::Header,
            enabled: false,
            hint: String::new(),
        }
    }
    fn note(t: &str) -> TargetRow {
        TargetRow {
            text: t.to_string(),
            kind: RowKind::Note,
            enabled: false,
            hint: String::new(),
        }
    }
    fn target(t: RunTarget, text: String, ok: Result<(), &'static str>) -> TargetRow {
        // The box cannot disable a row: a row that is off says so in its text.
        let (enabled, hint, text) = match ok {
            Ok(()) => (true, String::new(), text),
            Err(why) => (false, why.to_string(), format!("{text}  (unavailable)")),
        };
        TargetRow {
            text,
            kind: RowKind::Target(t),
            enabled,
            hint,
        }
    }
}

/// The rows of the Run target drop-down: This computer, Android devices,
/// Emulators (not running), then Refresh and Manage.  `detected`: `None`
/// while the first detection runs.
pub fn target_rows(
    detected: Option<&Detected>,
    android_project: bool,
    skia_ok: bool,
) -> Vec<TargetRow> {
    let mut rows = vec![TargetRow::header("This computer")];
    rows.push(TargetRow::target(
        RunTarget::Native,
        native_label().to_string(),
        Ok(()),
    ));
    // A target that cannot work for the project is not offered.
    if target_enabled(&RunTarget::Skia, android_project, skia_ok).is_ok() {
        rows.push(TargetRow::target(
            RunTarget::Skia,
            skia_label().to_string(),
            Ok(()),
        ));
    }
    for (id, label) in WIDGETSETS {
        let t = RunTarget::Widgetset(id.to_string());
        if target_enabled(&t, android_project, skia_ok).is_ok() {
            rows.push(TargetRow::target(t, label.to_string(), Ok(())));
        }
    }
    // Devices and emulators run Android apps only.
    if !android_project {
        return rows;
    }
    rows.push(TargetRow::header("Android devices"));
    match detected {
        None => rows.push(TargetRow::note("Looking for devices...")),
        Some(d) if d.sdk.is_none() || !d.adb => rows.push(TargetRow::note(NO_SDK)),
        Some(d) => {
            if d.devices.is_empty() {
                rows.push(TargetRow::note(match &d.problem {
                    Some(_) => "adb did not answer (Refresh devices)",
                    None => "No device connected",
                }));
            }
            for dev in &d.devices {
                let t = RunTarget::Device(dev.serial.clone());
                let mut row = TargetRow::target(
                    t.clone(),
                    dev.label(),
                    target_enabled(&t, android_project, skia_ok),
                );
                if !dev.is_ready() && row.enabled {
                    row.enabled = false;
                    row.hint = if dev.state == "unauthorized" {
                        "Allow USB debugging on the device, then Refresh devices".into()
                    } else {
                        format!("The device is {}", dev.state)
                    };
                }
                // An x86 emulator that translates ARM apps: the ARM build runs on it too (ARM is the CPU to test, so it is offered).
                let arm_translated = dev.is_ready()
                    && dev.abis.first().is_some_and(|a| !a.starts_with("arm"))
                    && dev.abis.iter().any(|a| a == "arm64-v8a");
                rows.push(row);
                if arm_translated {
                    let t = RunTarget::DeviceAbi(dev.serial.clone(), "arm64-v8a".into());
                    rows.push(TargetRow::target(
                        t.clone(),
                        format!("{} - ARM 64-bit build (translated)", dev.label()),
                        target_enabled(&t, android_project, skia_ok),
                    ));
                }
            }
            if !d.avds.is_empty() {
                rows.push(TargetRow::header("Emulators (not running)"));
                for a in &d.avds {
                    let t = RunTarget::Avd(a.clone());
                    rows.push(TargetRow::target(
                        t.clone(),
                        format!(
                            "{} ({}start)",
                            pretty_avd(a),
                            super::android_setup::avd_abi(a, &|k| std::env::var(k).ok())
                                .map(|x| format!("{x}, "))
                                .unwrap_or_default()
                        ),
                        target_enabled(&t, android_project, skia_ok),
                    ));
                }
            }
        }
    }
    rows.push(TargetRow::header("Devices"));
    rows.push(TargetRow {
        text: "Refresh devices".into(),
        kind: RowKind::Refresh,
        enabled: true,
        hint: String::new(),
    });
    rows.push(TargetRow {
        text: "Manage devices...".into(),
        kind: RowKind::Manage,
        enabled: true,
        hint: String::new(),
    });
    rows
}

/// How the target reads in the status bar and the hints.
pub fn target_name(target: &RunTarget, detected: Option<&Detected>) -> String {
    match target {
        RunTarget::Native => native_label().to_string(),
        RunTarget::Skia => skia_label().to_string(),
        RunTarget::Widgetset(w) => WIDGETSETS
            .iter()
            .find(|(id, _)| id == w)
            .map_or(w.clone(), |(_, l)| l.to_string()),
        RunTarget::Device(s) => {
            match detected.and_then(|d| d.devices.iter().find(|x| &x.serial == s)) {
                Some(d) => d.label(),
                None => format!("{s} (not connected)"),
            }
        }
        RunTarget::DeviceAbi(s, a) => format!(
            "{}, {} build",
            target_name(&RunTarget::Device(s.clone()), detected),
            super::android_setup::abi_label(a)
        ),
        RunTarget::Avd(n) => format!("{} (emulator, not running)", pretty_avd(n)),
    }
}

/// The help for "Manage devices...": how to make a virtual device.
pub fn manage_devices_text(sdk: Option<&Path>) -> String {
    match sdk {
        None => format!(
            "{NO_SDK}.\n\nInstall Android Studio (or the command line tools from developer.android.com/studio), then set ANDROID_SDK_ROOT to the SDK folder and choose Refresh devices."
        ),
        Some(sdk) => format!(
            "Virtual devices (AVDs) are made in Android Studio (Tools > Device Manager > Create Device) or on the command line:\n\n  {avd} create avd -n Pixel_API_34 -k \"system-images;android-34;google_apis;x86_64\" -d pixel_3a\n\nThe SDK is {sdk}.  Install the system image first with:\n\n  {sdkm} \"system-images;android-34;google_apis;x86_64\"\n\nAfterwards choose Refresh devices: the new emulator appears under Emulators (not running).  A phone works too: turn on USB debugging in its developer options and connect it.",
            avd = sdk
                .join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join(if cfg!(windows) {
                    "avdmanager.bat"
                } else {
                    "avdmanager"
                })
                .display(),
            sdkm = sdk
                .join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join(if cfg!(windows) {
                    "sdkmanager.bat"
                } else {
                    "sdkmanager"
                })
                .display(),
            sdk = sdk.display(),
        ),
    }
}

// ---- command lines ------------------------------------------------------------------------

/// A program to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandLine {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// The command that opens a terminal window running `exe args` in `dir`, for a program that draws in the
/// terminal (the TUI widgetset needs a real one; the Output panel is a pipe). `has` tells whether a program
/// is on the PATH; the window stays open after the program ends so its last words can be read.
pub fn terminal_launch(
    exe: &Path,
    args: &[String],
    dir: &Path,
    has: &dyn Fn(&str) -> bool,
) -> CommandLine {
    let exe_text = exe.to_string_lossy().to_string();
    let env = Vec::new();
    if cfg!(windows) {
        if has("wt.exe") {
            let mut a = vec![
                "-d".to_string(),
                dir.to_string_lossy().to_string(),
                exe_text,
            ];
            a.extend(args.iter().cloned());
            return CommandLine {
                program: PathBuf::from("wt.exe"),
                args: a,
                env,
            };
        }
        // Every piece is its own argument, so std quotes each one and no element carries a `"` of
        // its own (cmd.exe does not read `\"`: REMOTE-21).  The empty argument is `start`'s title;
        // `/k` keeps the window open after the program ends (it replaces the old `& pause`).
        let mut a: Vec<String> = vec![
            "/d".into(),
            "/c".into(),
            "start".into(),
            String::new(),
            "/D".into(),
            dir.to_string_lossy().to_string(),
            "cmd.exe".into(),
            "/k".into(),
            exe_text,
        ];
        a.extend(args.iter().cloned());
        return CommandLine {
            program: PathBuf::from("cmd.exe"),
            args: a,
            env,
        };
    }
    let quote = |x: &str| format!("'{}'", x.replace('\'', r"'\''"));
    let words: Vec<String> = std::iter::once(exe_text)
        .chain(args.iter().cloned())
        .map(|x| quote(&x))
        .collect();
    let script = format!(
        "cd {} && {}; echo; read -n 1 -s -r -p 'Press a key to close'",
        quote(&dir.to_string_lossy()),
        words.join(" ")
    );
    if cfg!(target_os = "macos") {
        let osa = format!(
            "tell application \"Terminal\" to do script \"{}\"",
            script.replace('\\', "\\\\").replace('"', "\\\"")
        );
        return CommandLine {
            program: PathBuf::from("osascript"),
            args: vec![
                "-e".into(),
                osa,
                "-e".into(),
                "tell application \"Terminal\" to activate".into(),
            ],
            env,
        };
    }
    let shell = vec!["bash".to_string(), "-c".to_string(), script];
    for t in [
        "x-terminal-emulator",
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "kitty",
        "alacritty",
        "xterm",
    ] {
        if has(t) {
            let mut a = vec![if t == "gnome-terminal" || t == "xfce4-terminal" {
                "--".to_string()
            } else {
                "-e".to_string()
            }];
            a.extend(shell.clone());
            return CommandLine {
                program: PathBuf::from(t),
                args: a,
                env,
            };
        }
    }
    CommandLine {
        program: PathBuf::from("xterm"),
        args: [vec!["-e".to_string()], shell].concat(),
        env,
    }
}

/// A copy of the Windows program `exe` that is a console program (`<name>.console.exe` beside it): a windowed
/// program (`#![windows_subsystem = "windows"]`, a GUI link) has no console to draw the TUI widgetset in, so the
/// terminal run starts this copy.  The program itself is not touched; only the subsystem field of the copy's PE
/// header changes, so it works for every language.  `Ok(None)`: not a Windows PE file, or already a console program.
pub fn console_copy(exe: &Path) -> std::io::Result<Option<PathBuf>> {
    const GUI: u16 = 2;
    const CONSOLE: u16 = 3;
    let mut bytes = std::fs::read(exe)?;
    let u32_at = |b: &[u8], at: usize| {
        b.get(at..at + 4)
            .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
    };
    let Some(pe) = u32_at(&bytes, 0x3c).map(|x| x as usize) else {
        return Ok(None);
    };
    if bytes.get(..2) != Some(b"MZ") || bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Ok(None);
    }
    // PE signature (4) + COFF header (20) + the optional header's fields up to the subsystem (68), the same for PE32 and PE32+.
    let at = pe + 4 + 20 + 68;
    let Some(field) = bytes.get(at..at + 2) else {
        return Ok(None);
    };
    if u16::from_le_bytes([field[0], field[1]]) != GUI {
        return Ok(None);
    }
    bytes[at..at + 2].copy_from_slice(&CONSOLE.to_le_bytes());
    let copy = exe.with_extension("console.exe");
    std::fs::write(&copy, bytes)?;
    Ok(Some(copy))
}

/// The build script that builds, installs and starts the app on `serial`:
/// `powershell -File build-android.ps1 -Run -Serial S` (`bash
/// build-android.sh --run --serial S` where only the shell script is).
/// `None`: the project has neither.
pub fn android_run_command(root: &Path, serial: &str, windows: bool) -> Option<CommandLine> {
    android_run_command_abi(root, serial, None, windows)
}

/// [`android_run_command`] for one CPU (`-Abi A` / `--abi A`), else the device's own.
pub fn android_run_command_abi(
    root: &Path,
    serial: &str,
    abi: Option<&str>,
    windows: bool,
) -> Option<CommandLine> {
    let ps1 = root.join("build-android.ps1").is_file();
    let sh = root.join("build-android.sh").is_file();
    if ps1 && windows || ps1 && !sh {
        let program = if windows { "powershell.exe" } else { "pwsh" };
        let mut args: Vec<String> = [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            "build-android.ps1",
            "-Run",
            "-Serial",
            serial,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        if let Some(a) = abi {
            args.extend(["-Abi".to_string(), a.to_string()]);
        }
        Some(CommandLine {
            program: program.into(),
            args,
            env: Vec::new(),
        })
    } else if sh {
        let mut args: Vec<String> = ["build-android.sh", "--run", "--serial", serial]
            .iter()
            .map(|s| s.to_string())
            .collect();
        if let Some(a) = abi {
            args.extend(["--abi".to_string(), a.to_string()]);
        }
        Some(CommandLine {
            program: "bash".into(),
            args,
            env: Vec::new(),
        })
    } else {
        None
    }
}

/// How the built desktop program starts for a desktop `target`: the Skia
/// window asks for the Skia widgetset (`--widgetset=skia` and `CCL_WIDGETSET`);
/// the native target asks for the platform's own where a project could
/// default to Skia.  `args`: the user's own arguments, kept.
pub fn desktop_launch(
    target: &RunTarget,
    args: &[String],
    skia_project: bool,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut a = args.to_vec();
    let mut env = Vec::new();
    match target {
        RunTarget::Skia => {
            if !a.iter().any(|x| x.starts_with("--widgetset")) {
                a.insert(0, "--widgetset=skia".to_string());
            }
            env.push(("CCL_WIDGETSET".to_string(), "skia".to_string()));
        }
        RunTarget::Widgetset(w) => {
            if !a.iter().any(|x| x.starts_with("--widgetset")) {
                a.insert(0, format!("--widgetset={w}"));
            }
            env.push(("CCL_WIDGETSET".to_string(), w.clone()));
        }
        _ if skia_project && cfg!(windows) => {
            env.push(("CCL_WIDGETSET".to_string(), "win32".to_string()))
        }
        _ => {}
    }
    (a, env)
}

/// `adb -s S logcat ...`: the app's log from now on.
pub fn logcat_args(serial: &str) -> Vec<String> {
    ["-s", serial, "logcat", "-v", "threadtime", "-T", "1"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// `adb -s S shell am force-stop PKG`.
pub fn force_stop_args(serial: &str, package: &str) -> Vec<String> {
    ["-s", serial, "shell", "am", "force-stop", package]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// `adb -s S shell pidof -s PKG`.
pub fn pidof_args(serial: &str, package: &str) -> Vec<String> {
    ["-s", serial, "shell", "pidof", "-s", package]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// The process id in `pidof`'s answer.
pub fn parse_pid(text: &str) -> Option<u32> {
    text.split_whitespace()
        .next()?
        .parse()
        .ok()
        .filter(|p| *p > 0)
}

/// Whether a `logcat -v threadtime` line belongs to the app: its process
/// (`pid`, once known), else a mention of its package.
pub fn logcat_line_is_app(line: &str, pid: Option<u32>, package: &str) -> bool {
    if line.starts_with("--------- beginning of") {
        return false;
    }
    if let Some(pid) = pid {
        // `10-30 12:00:00.123  1234  1234 I Tag: text`
        let mut it = line.split_whitespace();
        if it.nth(2).and_then(|p| p.parse::<u32>().ok()) == Some(pid) {
            return true;
        }
    }
    line.contains(package)
}

// ---- build output ---------------------------------------------------------------------------

/// A line of the build script's output as a compiler message: cargo's short
/// format (`src/lib.rs:12:5: error[E0425]: text`) or `error: text`.
pub fn parse_build_line(root: &Path, line: &str) -> Option<BuildMessage> {
    let t = line.trim();
    let level_of = |s: &str| -> Option<(String, String)> {
        for lv in ["error", "warning"] {
            if let Some(rest) = s.strip_prefix(lv) {
                // `error[E0425]: text`, `error: text`
                let (code, rest) = match rest.strip_prefix('[') {
                    Some(r) => {
                        let end = r.find(']')?;
                        (format!("[{}]", &r[..end]), &r[end + 1..])
                    }
                    None => (String::new(), rest),
                };
                if let Some(text) = rest.strip_prefix(':') {
                    return Some((format!("{lv}{code}"), text.trim().to_string()));
                }
            }
        }
        None
    };
    if let Some((level, text)) = level_of(t) {
        return Some(BuildMessage {
            level,
            text,
            file: None,
            line: 0,
            column: 0,
            detail: String::new(),
        });
    }
    // `path:line:col: level: text` (a Windows drive letter has a colon too).
    let at = [": error", ": warning"]
        .iter()
        .filter_map(|m| t.find(m))
        .min()?;
    let (loc, rest) = (&t[..at], &t[at + 2..]);
    let (level, text) = level_of(rest)?;
    let mut f = loc.rsplitn(3, ':');
    let col: usize = f.next()?.parse().ok()?;
    let ln: usize = f.next()?.parse().ok()?;
    let path = f.next()?;
    let p = PathBuf::from(path);
    let file = if p.is_absolute() { p } else { root.join(p) };
    Some(BuildMessage {
        level,
        text,
        file: Some(file),
        line: ln,
        column: col,
        detail: String::new(),
    })
}

/// The location line under a rustc header (` --> src/lib.rs:12:5`).
pub fn parse_arrow(root: &Path, line: &str) -> Option<(PathBuf, usize, usize)> {
    let rest = line.trim_start().strip_prefix("-->")?.trim();
    let mut f = rest.rsplitn(3, ':');
    let col: usize = f.next()?.trim().parse().ok()?;
    let ln: usize = f.next()?.trim().parse().ok()?;
    let p = PathBuf::from(f.next()?.trim());
    Some((if p.is_absolute() { p } else { root.join(p) }, ln, col))
}

/// Reads the build script's output line by line: a rustc header
/// (`error[E0425]: text`) is a status line until its ` --> file:line:col`
/// follows, which makes it a compiler message with a place (Messages, then
/// Problems); other lines are status lines.
#[derive(Default)]
pub struct BuildReader {
    pending: std::sync::Mutex<Option<(String, String)>>,
}

impl BuildReader {
    pub fn read(&self, root: &Path, line: &str) -> crate::build::LineKind {
        use crate::build::LineKind;
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((file, ln, col)) = parse_arrow(root, line)
            && let Some((level, text)) = pending.take()
        {
            return LineKind::Message(BuildMessage {
                level,
                text,
                file: Some(file),
                line: ln,
                column: col,
                detail: String::new(),
            });
        }
        match parse_build_line(root, line) {
            // With a place on the same line (cargo's short format).
            Some(m) if m.file.is_some() => LineKind::Message(m),
            Some(m) => {
                *pending = Some((m.level, m.text));
                LineKind::Status(line.trim_start().to_string())
            }
            None => LineKind::Status(line.trim_start().to_string()),
        }
    }
}

// ---- starting an emulator -------------------------------------------------------------------------

/// What [`boot_avd`] does between two looks at the devices.
pub type Pause = dyn Fn(Duration) + Send + Sync;

/// Starts the virtual device `name` (`emulator -avd NAME`), waits until it
/// is listed and has finished booting (`sys.boot_completed`), and returns
/// its serial.  `cancel`: set to give up.  `say`: progress texts.
pub fn boot_avd(
    tools: &dyn AndroidTools,
    name: &str,
    limit: Duration,
    cancel: &AtomicBool,
    pause: &Pause,
    say: &dyn Fn(&str),
) -> Result<String, String> {
    if !tools.has_emulator() {
        return Err("The emulator program was not found in the Android SDK (install the Android Emulator package).".into());
    }
    let before: Vec<String> = tools
        .adb(&["devices", "-l"])
        .map(|t| parse_adb_devices(&t))
        .unwrap_or_default()
        .into_iter()
        .map(|d| d.serial)
        .collect();
    say(&format!("Starting the emulator {name}..."));
    tools.emulator_start(&["-avd", name])?;
    let started = Instant::now();
    let step = Duration::from_secs(2);
    let mut serial: Option<String> = None;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Stopped before the emulator was ready.".into());
        }
        if started.elapsed() > limit {
            return Err(format!(
                "The emulator {name} did not finish booting in {} seconds.",
                limit.as_secs()
            ));
        }
        if serial.is_none()
            && let Ok(t) = tools.adb(&["devices", "-l"])
        {
            serial = parse_adb_devices(&t)
                .into_iter()
                .find(|d| d.is_emulator() && !before.contains(&d.serial))
                .map(|d| d.serial);
            if serial.is_some() {
                say("The emulator is up; waiting for Android to boot...");
            }
        }
        if let Some(s) = &serial
            && tools
                .adb(&["-s", s, "shell", "getprop", "sys.boot_completed"])
                .is_ok_and(|v| v.trim() == "1")
        {
            return Ok(s.clone());
        }
        pause(step);
    }
}

/// A flag for a worker to stop.
pub fn cancel_flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn output_is_returned_even_when_a_grandchild_keeps_the_pipe() {
        // REMOTE-26
        let started = Instant::now();
        let r = run_limited(
            Path::new("sh"),
            &["-c", "echo hi; sleep 30 &"],
            Duration::from_secs(5),
        );
        assert_eq!(r, Ok("hi\n".to_string()));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    fn launch_line(c: &CommandLine) -> String {
        format!("{:?} {:?}", c.program, c.args)
    }

    #[cfg(windows)]
    #[test]
    fn a_terminal_window_runs_the_program_in_windows_terminal() {
        let exe = Path::new("/p/demo");
        let c = terminal_launch(exe, &["--widgetset=tui".into()], Path::new("/p"), &|n| {
            n == "wt.exe" || n == "konsole"
        });
        let line = launch_line(&c);
        assert!(
            line.contains("wt.exe") && line.contains("--widgetset=tui"),
            "{line}"
        );
        // Without Windows Terminal: no element carries a quote of its own (REMOTE-21).
        let c = terminal_launch(exe, &["a b".into()], Path::new("/p"), &|_| false);
        assert!(c.args.iter().all(|a| !a.contains('"')), "{:?}", c.args);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_terminal_window_runs_the_program_in_konsole() {
        let exe = Path::new("/p/demo");
        let c = terminal_launch(exe, &["--widgetset=tui".into()], Path::new("/p"), &|n| {
            n == "wt.exe" || n == "konsole"
        });
        let line = launch_line(&c);
        assert!(
            line.contains("konsole") && line.contains("--widgetset=tui"),
            "{line}"
        );
    }

    #[test]
    fn a_windowed_program_gets_a_console_copy() {
        let dir = std::env::temp_dir().join(format!("ff-console-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut pe = vec![0u8; 0x200];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3c] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        let at = 0x80 + 4 + 20 + 68;
        pe[at] = 2;
        let exe = dir.join("app.exe");
        std::fs::write(&exe, &pe).unwrap();
        let copy = console_copy(&exe).unwrap().unwrap();
        assert_eq!(std::fs::read(&copy).unwrap()[at], 3);
        assert_eq!(std::fs::read(&exe).unwrap()[at], 2);
        assert_eq!(console_copy(&copy).unwrap(), None);
        std::fs::write(&exe, b"not a pe").unwrap();
        assert_eq!(console_copy(&exe).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keys_round_trip() {
        for t in [
            RunTarget::Native,
            RunTarget::Skia,
            RunTarget::Widgetset("tui".into()),
            RunTarget::Device("emulator-5554".into()),
            RunTarget::DeviceAbi("emulator-5554".into(), "arm64-v8a".into()),
            RunTarget::Avd("Pixel_3a".into()),
        ] {
            assert_eq!(RunTarget::parse(&t.key()), Some(t));
        }
        assert_eq!(RunTarget::parse("junk"), None);
    }

    #[test]
    fn a_package_name_with_shell_characters_is_refused() {
        let m = |p: &str| format!("<manifest xmlns:android=\"x\" package=\"{p}\"></manifest>");
        assert_eq!(
            package_of_manifest(&m("com.example.app")).as_deref(),
            Some("com.example.app")
        );
        assert_eq!(package_of_manifest(&m("x; rm -rf /sdcard/DCIM")), None);
        assert_eq!(package_of_manifest(&m("single")), None);
    }

    #[test]
    fn the_package_is_read_from_the_manifest_tag_only() {
        let xml = "<!-- package=\"evil.one\" -->\n<manifest package=\"com.a.b\">\n<application package=\"x.y\"/></manifest>";
        assert_eq!(package_of_manifest(xml).as_deref(), Some("com.a.b"));
    }
}
