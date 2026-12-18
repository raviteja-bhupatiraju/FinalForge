//! Run targets: where F9 runs the project.
//!
//! A drop-down on the tool bar, just left of the Run button, names the
//! target: "This computer" (the native window, or a Skia window), the
//! Android devices `adb devices -l` lists, and the virtual devices
//! (`emulator -list-avds`) that are not running.  The choice is remembered
//! per project (`feature.runtarget.<project folder>` in the settings) and
//! shown in the status bar.  The Run > Run Target Matrix submenu (Select
//! Run Target..., the targets, Run on Android Emulator) mirrors the box; the
//! emulator item picks a running emulator (or starts the first virtual
//! device) and runs.  (One submenu, not three Run items: the Run menu has
//! no spare access keys left.)
//!
//! * A desktop target runs the built program as before; the Skia window
//!   adds `--widgetset=skia` (and `CCL_WIDGETSET=skia`).
//! * An Android target (only in an Android project: `android/AndroidManifest.xml`
//!   and `build-android.ps1`/`.sh`) runs the project's script with the
//!   device's serial.  Its build output goes to Messages (compiler errors
//!   to Problems), then the app's log (`adb logcat`, by process id) streams
//!   into Output until Stop, which also ends the app (`am force-stop`).
//!
//! The devices are found on a worker thread (`workflow::android::detect`),
//! at start-up, when a project opens, when Refresh devices is picked and
//! every twenty seconds in an Android project; nothing waits for `adb`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::designer::build::{self, BuildEvent, BuildStep, RunEvent};
use crate::workflow::android::{
    self as an, AndroidTools, CommandLine, Detected, RowKind, RunTarget, SdkTools, TargetRow,
};
use crate::workflow::android_setup as setup;

pub const SELECT: &str = "RunTarget.Select";
pub const NATIVE: &str = "RunTarget.Native";
pub const SKIA: &str = "RunTarget.Skia";
pub const WIN32: &str = "RunTarget.Win32";
pub const GTK: &str = "RunTarget.Gtk";
pub const QT: &str = "RunTarget.Qt";
pub const TUI: &str = "RunTarget.Tui";
pub const REFRESH: &str = "RunTarget.Refresh";
pub const MANAGE: &str = "RunTarget.Manage";
pub const RUN_EMULATOR: &str = "RunTarget.RunOnEmulator";
pub const SETUP: &str = "RunTarget.SetupAndroid";
pub const START_EMU: &str = "RunTarget.StartEmulator";
pub const CREATE_EMU: &str = "RunTarget.CreateEmulator";
/// The status bar panel.
pub const ST_TARGET: &str = "target";

const SUB: &str = "&Run/Run Target Matri&x";

/// The settings key of a project's target.
pub fn setting_key(root: &Path) -> String {
    format!(
        "runtarget.{}",
        root.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    )
}

/// The target remembered for the project at `root` (native when none).
pub fn target_of(ide: &Ide, root: &Path) -> RunTarget {
    ide.feature_setting(&setting_key(root))
        .and_then(RunTarget::parse)
        .unwrap_or(RunTarget::Native)
}

/// The app running on a device: what Stop ends.
struct Session {
    serial: String,
    package: String,
    device: String,
    /// The app's process id (0: not known yet); the log lines are chosen by it.
    pid: Arc<AtomicU32>,
}

pub struct RunTargetFeature {
    tools: Arc<dyn AndroidTools>,
    /// Look for devices (tests turn it off: `FINAL_FORGE_ANDROID_DETECT=0`).
    detect_enabled: bool,
    detected: Option<Detected>,
    detecting: bool,
    last_detect: Option<Instant>,
    combo: Option<Handle<ccl::stdctrls::ComboBox>>,
    rows: Vec<TargetRow>,
    shown: Option<usize>,
    android_project: bool,
    skia_ok: bool,
    /// The build of the app that will start on a device when it is done.
    pending: Option<Session>,
    /// The app is running (its log streams).
    session: Option<Session>,
    /// An emulator is starting (set to stop waiting for it).
    booting: Option<Arc<AtomicBool>>,
    /// What was asked when the Rust parts of Android support were being installed: it runs when they are in.
    after_setup: Option<(PathBuf, RunTarget)>,
    /// What the install in progress is called, for its messages.
    setup_title: String,
    /// The emulator that is starting was asked for on its own: nothing is built or installed on it.
    boot_only: bool,
    /// Tests: command lines are recorded, nothing is started.
    pub dry_run: bool,
    /// Tests: what would have been started.
    pub launches: Vec<CommandLine>,
}

impl Default for RunTargetFeature {
    fn default() -> Self {
        RunTargetFeature {
            tools: Arc::new(SdkTools::find()),
            detect_enabled: std::env::var("FINAL_FORGE_ANDROID_DETECT")
                .map(|v| v.trim() != "0")
                .unwrap_or(true),
            detected: None,
            detecting: false,
            last_detect: None,
            combo: None,
            rows: Vec::new(),
            shown: None,
            android_project: false,
            skia_ok: true,
            pending: None,
            session: None,
            booting: None,
            after_setup: None,
            setup_title: String::new(),
            boot_only: false,
            dry_run: false,
            launches: Vec::new(),
        }
    }
}

impl RunTargetFeature {
    /// Tests: the tools `adb` and `emulator` are called through.
    pub fn set_tools(&mut self, tools: Arc<dyn AndroidTools>) {
        self.tools = tools;
    }

    /// The rows the box shows now.
    pub fn rows(&self) -> &[TargetRow] {
        &self.rows
    }

    /// The text of the rows and the row of the current target.
    pub fn row_texts(&self) -> (Vec<String>, Option<usize>) {
        (
            self.rows.iter().map(|r| r.text.clone()).collect(),
            self.shown,
        )
    }

    /// The tool bar's box.
    pub fn box_id(&self) -> Option<ComponentId> {
        self.combo.map(|c| c.id())
    }

    /// The tool bar's Run button.
    pub fn run_button(ide: &Ide) -> Option<ComponentId> {
        ide.tool_buttons
            .iter()
            .find(|(c, _, _)| *c == IdeCommand::RunApp)
            .map(|(_, id, _)| *id)
    }

    pub fn detected(&self) -> Option<&Detected> {
        self.detected.as_ref()
    }

    fn root(ide: &Ide, app: &mut App) -> Option<PathBuf> {
        ide.project_root
            .clone()
            .or_else(|| ide.current_project(app))
    }

    /// The target of the open project.
    pub fn current(&self, ide: &Ide, root: Option<&Path>) -> RunTarget {
        root.map_or(RunTarget::Native, |r| target_of(ide, r))
    }

    /// Reads the project's facts (Android app, Skia feature) and fills the box.
    fn project_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let root = Self::root(ide, app);
        self.android_project = root.as_deref().is_some_and(an::is_android_project);
        self.skia_ok = root.as_deref().is_none_or(Self::skia_allowed);
        self.fill(ide, app);
        // Any project can start an emulator, so the devices are looked up for every project.
        self.refresh(ide, app);
    }

    /// Whether the project can run on Skia.  A Cargo project gets the CCL feature from the build
    /// (`--features ccl/skia`), so it needs CCL; any other project (Craw, C++, Go...) gets a Skia runtime.
    fn skia_allowed(root: &Path) -> bool {
        !root.join("Cargo.toml").is_file()
            || an::supports_skia(root)
            || an::has_ccl_dependency(root)
    }

    /// Looks for devices again, off the UI thread.
    pub fn refresh(&mut self, ide: &mut Ide, app: &mut App) {
        if !self.detect_enabled || self.detecting {
            return;
        }
        self.detecting = true;
        self.last_detect = Some(Instant::now());
        let tools = self.tools.clone();
        let sender = app.sender();
        let me = ide.component_id();
        std::thread::spawn(move || {
            let d = an::detect(&*tools);
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.with_feature::<RunTargetFeature, _>(app, |f, ide, app| {
                        f.apply_detected(ide, app, d)
                    });
                });
            });
        });
    }

    /// The tools answered.
    pub fn apply_detected(&mut self, ide: &mut Ide, app: &mut App, d: Detected) {
        self.detecting = false;
        self.detected = Some(d);
        self.fill(ide, app);
    }

    /// The rows from what is known, in the box.
    pub fn fill(&mut self, ide: &mut Ide, app: &mut App) {
        // The project's files may have changed since it opened (a new project's Cargo.toml is written after).
        let root = Self::root(ide, app);
        self.skia_ok = root.as_deref().is_none_or(Self::skia_allowed);
        let mut rows = an::target_rows(self.detected.as_ref(), self.android_project, self.skia_ok);
        // The remembered device is gone (unplugged, not refreshed yet): it stays in the list, off.
        if let Some(RunTarget::Device(s)) = root.as_deref().map(|r| target_of(ide, r))
            && !rows
                .iter()
                .any(|r| r.kind == RowKind::Target(RunTarget::Device(s.clone())))
            && let Some(at) = rows.iter().position(|r| r.text == "-- Android devices --")
        {
            rows.insert(
                at + 1,
                TargetRow {
                    text: format!("{s} (not connected)"),
                    kind: RowKind::Target(RunTarget::Device(s)),
                    enabled: false,
                    hint: "The device is not connected: connect it and choose Refresh devices"
                        .into(),
                },
            );
        }
        self.rows = rows;
        if let Some(c) = self
            .combo
            .filter(|c| app.get::<ccl::stdctrls::ComboBox>(c.id()).is_some())
        {
            app[c]
                .items_mut()
                .set_from_vec(self.rows.iter().map(|r| r.text.clone()).collect());
        }
        // Builds read these: the C API runtimes of other languages link the Skia widgetset, and a Rust
        // project's cargo build adds the CCL feature of the widgetset (`--features ccl/tui`).
        let target = root.as_deref().map(|r| target_of(ide, r));
        let feature = target.as_ref().and_then(an::target_feature);
        // XCUT-08: kept for the child processes, not set in the process environment (a `setenv`
        // races with `getenv` on other threads).
        crate::workflow::set_child_env(
            "FINAL_FORGE_WIDGETSET",
            match &target {
                Some(RunTarget::Skia) => Some("skia".to_string()),
                Some(RunTarget::Widgetset(w)) => Some(w.to_string()),
                _ => None,
            },
        );
        crate::workflow::set_child_env("FINAL_FORGE_CCL_FEATURES", feature.map(|f| f.to_string()));
        self.sync(ide, app);
    }

    /// The box, the menu checks and the status bar name the remembered target.
    fn sync(&mut self, ide: &mut Ide, app: &mut App) {
        let root = Self::root(ide, app);
        let target = self.current(ide, root.as_deref());
        self.shown = self
            .rows
            .iter()
            .position(|r| r.kind == RowKind::Target(target.clone()));
        if let Some(c) = self
            .combo
            .filter(|c| app.get::<ccl::stdctrls::ComboBox>(c.id()).is_some())
        {
            let index = self.shown.map_or(-1, |i| i as i32);
            if app[c].item_index() != index {
                app[c].set_item_index(index);
            }
            let name = an::target_name(&target, self.detected.as_ref());
            app[c].ctl.set_hint(format!("Run target: {name}. F9 runs here. Android targets need an Android project (Run > Select Run Target)."));
        }
        // A target the project cannot use is disabled in the menu, as it is left out of the box.
        for (cmd, t) in [
            (NATIVE, RunTarget::Native),
            (SKIA, RunTarget::Skia),
            (WIN32, RunTarget::Widgetset("win32".into())),
            (GTK, RunTarget::Widgetset("gtk".into())),
            (QT, RunTarget::Widgetset("qt".into())),
            (TUI, RunTarget::Widgetset("tui".into())),
        ] {
            ide.set_command_enabled(
                app,
                IdeCommand::Ext(ExtCommand(cmd)),
                an::target_enabled(&t, self.android_project, self.skia_ok).is_ok(),
            );
        }
        ide.set_command_enabled(
            app,
            IdeCommand::Ext(ExtCommand(RUN_EMULATOR)),
            self.android_project,
        );
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(NATIVE)),
            target == RunTarget::Native,
        );
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(SKIA)),
            target == RunTarget::Skia,
        );
        for (cmd, id) in [(WIN32, "win32"), (GTK, "gtk"), (QT, "qt"), (TUI, "tui")] {
            ide.set_command_checked(
                app,
                IdeCommand::Ext(ExtCommand(cmd)),
                target == RunTarget::Widgetset(id.into()),
            );
        }
        let text = if root.is_some() {
            format!("Run: {}", an::target_name(&target, self.detected.as_ref()))
        } else {
            String::new()
        };
        ide.set_status_item(app, ST_TARGET, text);
    }

    /// The box's row `i` was picked.
    pub fn picked(&mut self, ide: &mut Ide, app: &mut App, i: i32) {
        let Some(row) = usize::try_from(i)
            .ok()
            .and_then(|i| self.rows.get(i))
            .cloned()
        else {
            return self.sync(ide, app);
        };
        match row.kind {
            RowKind::Header | RowKind::Note => self.sync(ide, app),
            RowKind::Refresh => {
                self.detected = None;
                self.fill(ide, app);
                self.last_detect = None;
                self.refresh(ide, app);
                ide.set_status(app, "Looking for Android devices...");
            }
            RowKind::Manage => {
                self.sync(ide, app);
                self.manage(ide, app);
            }
            RowKind::Target(t) if !row.enabled => {
                let _ = t;
                ide.set_status(
                    app,
                    if row.hint.is_empty() {
                        "That target is not available.".to_string()
                    } else {
                        row.hint.clone()
                    },
                );
                self.sync(ide, app);
            }
            RowKind::Target(t) => self.select(ide, app, t),
        }
    }

    /// Makes `target` the project's: remembered, shown everywhere.
    pub fn select(&mut self, ide: &mut Ide, app: &mut App, target: RunTarget) {
        let Some(root) = Self::root(ide, app) else {
            ide.set_status(
                app,
                "Open a project first: the run target is remembered per project.",
            );
            self.sync(ide, app);
            return;
        };
        if let Err(why) = an::target_enabled(&target, self.android_project, self.skia_ok) {
            ide.set_status(app, why);
            self.sync(ide, app);
            return;
        }
        // Native is the default: nothing to keep.
        let value = if target == RunTarget::Native {
            String::new()
        } else {
            target.key()
        };
        ide.set_feature_setting(app, &setting_key(&root), value);
        self.fill(ide, app);
        ide.set_status(
            app,
            format!(
                "Run target: {}. F9 runs there.",
                an::target_name(&target, self.detected.as_ref())
            ),
        );
    }

    /// Run > Select Run Target...: a pick list of the targets.
    fn select_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        let root = Self::root(ide, app);
        let current = self.current(ide, root.as_deref());
        let pickable: Vec<(usize, String)> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| !matches!(r.kind, RowKind::Header | RowKind::Note))
            .map(|(i, r)| {
                let mark = if r.kind == RowKind::Target(current.clone()) {
                    "  (current)"
                } else {
                    ""
                };
                (i, format!("{}{mark}", r.text))
            })
            .collect();
        let list: Vec<String> = pickable.iter().map(|(_, t)| t.clone()).collect();
        let Some(n) = quick_pick_dialog(
            app,
            "Run Target",
            "Where F9 runs the project (remembered for this project)",
            list,
            false,
        ) else {
            return;
        };
        self.picked(ide, app, pickable[n].0 as i32);
    }

    /// Manage devices...: how to make a virtual device, honestly.
    fn manage(&mut self, ide: &mut Ide, app: &mut App) {
        let sdk = self
            .detected
            .as_ref()
            .and_then(|d| d.sdk.clone())
            .or_else(|| self.tools.sdk());
        let mut text = an::manage_devices_text(sdk.as_deref());
        if sdk.is_some() {
            text.push_str("\n\nOpen the SDK folder now?");
        }
        let buttons = if sdk.is_some() {
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])
        } else {
            MsgDlgButtons::of(&[MsgDlgBtn::Ok])
        };
        let answer = app.message_dlg("Manage Devices", &text, MsgDlgType::Information, buttons);
        if answer == ModalResult::Yes
            && let Some(sdk) = sdk
        {
            let mut cmd = if cfg!(windows) {
                std::process::Command::new("explorer")
            } else if cfg!(target_os = "macos") {
                std::process::Command::new("open")
            } else {
                std::process::Command::new("xdg-open")
            };
            if let Err(e) = cmd.arg(&sdk).spawn() {
                ide.set_status(app, format!("Could not open {}: {e}", sdk.display()));
            }
        }
    }

    /// The tool bar's box, left of the Run button.
    fn build_toolbar(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(tb), None) = (ide.toolbar, self.combo) else {
            return;
        };
        let me = ide.component_id();
        let combo = app.create_control::<ccl::stdctrls::ComboBox>(Some(me), tb.id());
        {
            let c = &mut app[combo];
            c.set_style(ccl::stdctrls::ComboBoxStyle::DropDownList);
            c.ctl.set_size(230, 22);
            c.ctl.set_hint("Run target: where F9 runs the project (this computer, an Android device or emulator)");
            c.ctl.set_show_hint(true);
            c.ctl.set_accessible_name("Run target");
            c.on_select.set(move |app, sender, _| {
                let i = sender
                    .downcast_ref::<ccl::stdctrls::ComboBox>()
                    .map_or(-1, |c| c.item_index());
                app.defer_until_back(sender.base().id(), move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.with_feature::<RunTargetFeature, _>(app, |f, ide, app| {
                            f.picked(ide, app, i)
                        });
                    });
                });
            });
        }
        // The box goes right before the Run button.
        let run = Self::run_button(ide);
        if let Some(run) = run
            && let Some(t) = app.control_mut(tb.id())
        {
            let kids = &mut t.ctl_mut().children;
            kids.retain(|k| *k != combo.id());
            let at = kids.iter().position(|k| *k == run).unwrap_or(kids.len());
            kids.insert(at, combo.id());
        }
        app.invalidate(tb.id());
        self.combo = Some(combo);
        if !self.rows.is_empty() {
            app[combo]
                .items_mut()
                .set_from_vec(self.rows.iter().map(|r| r.text.clone()).collect());
        }
    }

    // ---- running ---------------------------------------------------------------------

    /// F9 with an Android target: build, install and start on the device, then follow its log.
    pub fn run_android(&mut self, ide: &mut Ide, app: &mut App, root: PathBuf, target: RunTarget) {
        // An emulator can be started for any project; running on a device needs an Android app.
        let android = an::is_android_project(&root);
        if let Err(why) = an::target_enabled(&target, android, true) {
            ide.set_status(app, why);
            return;
        }
        if ide.building || self.booting.is_some() {
            ide.set_status(app, "A build is already running (Ctrl+F2 stops it).");
            return;
        }
        // A device known to be gone or unusable is reported before anything else (no adb call
        // on this thread: an unplugged device would freeze the window for the adb limit).
        if !self.dry_run
            && let Some(d) = self.detected.as_ref()
            && let RunTarget::Device(serial) | RunTarget::DeviceAbi(serial, _) = &target
            && !d
                .devices
                .iter()
                .any(|x| x.serial == *serial && x.is_ready())
        {
            let name = an::target_name(&target, self.detected.as_ref());
            ide.set_status(
                app,
                if matches!(target, RunTarget::DeviceAbi(..)) {
                    "The emulator is not connected or not ready: connect it, then choose Refresh devices.".to_string()
                } else {
                    format!("{name} is not connected or not ready: connect it, then choose Refresh devices.")
                },
            );
            return;
        }
        // What the build needs for this CPU is checked first: a missing Rust target is installed, not discovered
        // from a failing script.
        if android && !self.dry_run && !self.ready_for(ide, app, &root, &target) {
            return;
        }
        match target {
            RunTarget::Device(serial) => self.build_and_run(ide, app, root, serial, None),
            RunTarget::DeviceAbi(serial, abi) => {
                self.build_and_run(ide, app, root, serial, Some(abi))
            }
            RunTarget::Avd(name) => self.boot_then_run(ide, app, root, name),
            _ => {}
        }
    }

    /// The CPUs a build for `target` is made for: the virtual device's or the device's own, else the usual two.
    fn abis_for(&self, target: &RunTarget) -> Vec<String> {
        let own = match target {
            RunTarget::Avd(name) => setup::avd_abi(name, &|k| std::env::var(k).ok()),
            RunTarget::DeviceAbi(_, abi) => Some(abi.clone()),
            // From the detection (made on a worker): never an adb call from here.
            RunTarget::Device(serial) => self
                .detected
                .as_ref()
                .and_then(|d| d.devices.iter().find(|x| x.serial == *serial))
                .and_then(|x| x.abis.first().cloned()),
            _ => None,
        };
        own.map(|a| vec![a])
            .unwrap_or_else(|| setup::DEFAULT_ABIS.iter().map(|a| a.to_string()).collect())
    }

    /// Whether the machine can build for `target`; when not, says what is missing and offers to install it.
    fn ready_for(&mut self, ide: &mut Ide, app: &mut App, root: &Path, target: &RunTarget) -> bool {
        let abis = self.abis_for(target);
        let needs = setup::needs(&setup::probe(self.tools.sdk().as_deref()), &abis);
        if needs.iter().all(|n| n.ok) {
            return true;
        }
        let cpu = abis
            .iter()
            .map(|a| setup::abi_label(a))
            .collect::<Vec<_>>()
            .join(", ");
        let intro = format!(
            "{} runs on {cpu}, so building the app for it needs:",
            an::target_name(target, self.detected.as_ref())
        );
        self.offer_setup(
            ide,
            app,
            &intro,
            &needs,
            Some((root.to_path_buf(), target.clone())),
        );
        false
    }

    /// Run > Run Target Matrix > Start Android Emulator...: the emulators with their CPUs; the one picked starts.
    fn start_emulator(&mut self, ide: &mut Ide, app: &mut App) {
        if self.tools.sdk().is_none() || !self.tools.has_emulator() {
            app.message_dlg(
                "Android Emulator",
                &an::manage_devices_text(self.tools.sdk().as_deref()),
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        // Looked up now (not from the last refresh): an emulator made a moment ago is in the list.
        let avds = an::detect(&*self.tools).avds;
        if avds.is_empty() {
            let text = "There is no Android emulator yet.\n\nCreate one now? (Final Forge downloads Android and sets it up; about 1.5 GB, a few minutes.)";
            if app.message_dlg(
                "Android Emulator",
                text,
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) == ModalResult::Yes
            {
                self.create_emulator(ide, app);
            }
            return;
        }
        let list: Vec<String> = avds
            .iter()
            .map(|a| match setup::avd_abi(a, &|k| std::env::var(k).ok()) {
                Some(abi) => format!("{}  ({})", an::pretty_avd(a), setup::abi_label(&abi)),
                None => an::pretty_avd(a),
            })
            .collect();
        let Some(n) = quick_pick_dialog(
            app,
            "Start Android Emulator",
            "Pick the emulator to start (it takes a minute or two to boot)",
            list,
            false,
        ) else {
            return;
        };
        let Some(avd) = avds.get(n).cloned() else {
            return;
        };
        if self.booting.is_some() {
            ide.set_status(
                app,
                "An emulator is already starting (Ctrl+F2 stops waiting).",
            );
            return;
        }
        // Only the emulator: the project, whatever it is, is not built for it.
        self.boot_only = true;
        let root = Self::root(ide, app).unwrap_or_else(std::env::temp_dir);
        if self.dry_run {
            self.launches.push(CommandLine {
                program: "emulator".into(),
                args: vec!["-avd".into(), avd],
                env: Vec::new(),
            });
            return;
        }
        self.boot_then_run(ide, app, root, avd);
    }

    /// Run > Run Target Matrix > Create Android Emulator...: two questions, then Final Forge downloads Android for
    /// this computer's CPU and makes the emulator.
    fn create_emulator(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(sdk) = self.tools.sdk() else {
            app.message_dlg(
                "Android Emulator",
                &an::manage_devices_text(None),
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        };
        if !setup::cmdline_tool(&sdk, "sdkmanager").is_file()
            || !setup::cmdline_tool(&sdk, "avdmanager").is_file()
        {
            let text = "Final Forge needs the Android command line tools to make an emulator.\n\nIn Android Studio: Settings > Languages & Frameworks > Android SDK > SDK Tools, tick \"Android SDK Command-line Tools (latest)\", Apply; then choose this again.\n\nOr make the emulator in Android Studio: Tools > Device Manager > Create Device.";
            app.message_dlg(
                "Android Emulator",
                text,
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        }
        let kinds: Vec<String> = setup::PROFILES.iter().map(|(t, _)| t.to_string()).collect();
        let Some(k) = quick_pick_dialog(
            app,
            "Create Android Emulator (1 of 3)",
            "What kind of device?",
            kinds,
            false,
        ) else {
            return;
        };
        let versions: Vec<String> = setup::API_LEVELS
            .iter()
            .map(|(_, t)| t.to_string())
            .collect();
        let Some(v) = quick_pick_dialog(
            app,
            "Create Android Emulator (2 of 3)",
            "Which Android version?",
            versions,
            false,
        ) else {
            return;
        };
        let (Some((kind, profile)), Some((api, _))) =
            (setup::PROFILES.get(k), setup::API_LEVELS.get(v))
        else {
            return;
        };
        // ARM first (the phones' CPU); x86 is the secondary choice.  On a PC the Android emulator may only run x86 images.
        let cpus = ["arm64-v8a", "x86_64"];
        let labels: Vec<String> = cpus.iter().map(|a| setup::abi_label(a)).collect();
        let Some(c) = quick_pick_dialog(
            app,
            "Create Android Emulator (3 of 3)",
            "Which CPU? (ARM matches phones; x86 is faster on a PC, if ARM images do not start there)",
            labels,
            false,
        ) else {
            return;
        };
        let abi = cpus.get(c).copied().unwrap_or(setup::host_abi());
        let (name, cmds) = setup::create_avd_commands(&sdk, profile, *api, abi);
        let text = format!(
            "Final Forge will make the emulator {}:\n\n  Device: {kind}\n  Android: API {api}\n  CPU: {}\n\nThis downloads about 1.5 GB and takes a few minutes. By continuing you accept Google's Android SDK license.\n\nContinue?",
            an::pretty_avd(&name),
            setup::abi_label(abi)
        );
        if app.message_dlg(
            "Create Android Emulator",
            &text,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) != ModalResult::Yes
        {
            return;
        }
        self.install(
            ide,
            app,
            &format!("Creating the emulator {}", an::pretty_avd(&name)),
            cmds,
            None,
        );
    }

    /// Run > Run Target Matrix > Set Up Android Support...: the checklist for the usual CPUs and every emulator found.
    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let mut abis: Vec<String> = setup::DEFAULT_ABIS.iter().map(|a| a.to_string()).collect();
        let mut emulators = String::new();
        if let Some(d) = &self.detected {
            for a in &d.avds {
                if let Some(abi) = setup::avd_abi(a, &|k| std::env::var(k).ok()) {
                    emulators.push_str(&format!(
                        "  {}: {}\n",
                        an::pretty_avd(a),
                        setup::abi_label(&abi)
                    ));
                    if !abis.contains(&abi) {
                        abis.push(abi);
                    }
                }
            }
        }
        let needs = setup::needs(&setup::probe(self.tools.sdk().as_deref()), &abis);
        let mut intro = "Building an Android app needs these (the usual CPUs: an emulator on a PC, and a phone):".to_string();
        if !emulators.is_empty() {
            intro.push_str(&format!("\n\nYour emulators' CPUs:\n{emulators}"));
        }
        self.offer_setup(ide, app, &intro, &needs, None);
    }

    /// Shows the checklist; when Rust parts can be installed, asks to do it now.
    fn offer_setup(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        intro: &str,
        needs: &[setup::Need],
        then: Option<(PathBuf, RunTarget)>,
    ) {
        let fixes = setup::fixes(needs);
        let mut text = format!("{intro}\n\n{}", setup::report(needs));
        if needs.iter().all(|n| n.ok) {
            text.push_str("\nEverything is installed.");
        } else if setup::manual_missing(needs) {
            text.push_str("\nThe Android SDK parts are added in Android Studio (or with sdkmanager); then choose this again.");
        }
        let install = !fixes.is_empty();
        if install {
            text.push_str("\n\nInstall what is missing now?");
        }
        let buttons = if install {
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])
        } else {
            MsgDlgButtons::of(&[MsgDlgBtn::Ok])
        };
        let answer = app.message_dlg("Android Support", &text, MsgDlgType::Information, buttons);
        if install && answer == ModalResult::Yes {
            // The run goes on only when nothing else is missing.
            let then = then.filter(|_| !setup::manual_missing(needs));
            self.install(ide, app, "Installing Android support", fixes, then);
        }
    }

    /// Installs the missing parts (`rustup target add`, `cargo install cargo-ndk`, `sdkmanager --install`) with their output in Messages.
    fn install(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        title: &str,
        fixes: Vec<CommandLine>,
        then: Option<(PathBuf, RunTarget)>,
    ) {
        if self.dry_run {
            self.launches.extend(fixes);
            return;
        }
        if ide.building {
            ide.set_status(app, "A build is already running (Ctrl+F2 stops it).");
            return;
        }
        ide.clear_messages(app);
        ide.add_message(app, format!("{title}..."), None);
        ide.show_bottom_page(app, ide.messages_page);
        ide.building = true;
        ide.run_after_build = false;
        ide.build_tool = "rustup";
        ide.set_status(app, format!("{title} (Ctrl+F2 stops it)..."));
        self.after_setup = then;
        self.setup_title = title.to_string();
        let path = crate::designer::toolchain::path_with_cargo_bin()
            .map(|p| p.to_string_lossy().to_string());
        let steps: Vec<BuildStep> = fixes
            .into_iter()
            .map(|cl| BuildStep::Run {
                program: cl.program,
                args: cl.args,
                dir: forge_core::tempdirs::system_temp_dir(),
                env: path
                    .iter()
                    .map(|p| ("PATH".to_string(), p.clone()))
                    .collect(),
                read: Box::new(|_, line| {
                    crate::designer::build::LineKind::Status(line.to_string())
                }),
                on_line: None,
            })
            .collect();
        let (sender, me) = (app.sender(), ide.component_id());
        app.sync();
        let job = build::start_steps(steps, None, move |ev| {
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| match ev {
                    BuildEvent::Finished { success, .. } => {
                        ide.building = false;
                        ide.build_job = None;
                        ide.sync_stop_command(app);
                        ide.with_feature::<RunTargetFeature, _>(app, |f, ide, app| {
                            f.setup_done(ide, app, success)
                        });
                    }
                    BuildEvent::Status(line) => ide.add_message(app, line, None),
                    BuildEvent::Message(m) => {
                        let text = m.text.clone();
                        ide.add_message(app, text, Some(m));
                    }
                });
            });
        });
        ide.build_job = Some(job);
        ide.sync_stop_command(app);
    }

    /// The installs ended: the run that asked for them goes on.
    fn setup_done(&mut self, ide: &mut Ide, app: &mut App, ok: bool) {
        let then = self.after_setup.take();
        let title = std::mem::take(&mut self.setup_title);
        if !ok {
            ide.add_message(
                app,
                format!("{title} did not finish: see the lines above."),
                None,
            );
            ide.set_status(app, format!("{title} did not finish: see Messages."));
            return;
        }
        ide.add_message(app, format!("{title}: done."), None);
        // A new emulator shows up in the lists.
        self.last_detect = None;
        self.refresh(ide, app);
        match then {
            Some((root, target)) => self.run_android(ide, app, root, target),
            None => ide.set_status(app, format!("{title}: done.")),
        }
    }

    /// Runs the project's build script for `serial`.
    fn build_and_run(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        root: PathBuf,
        serial: String,
        abi: Option<String>,
    ) {
        let Some(cl) = an::android_run_command_abi(&root, &serial, abi.as_deref(), cfg!(windows))
        else {
            ide.set_status(
                app,
                "There is no build-android.ps1 or build-android.sh in the project.",
            );
            return;
        };
        let package = an::package_of(&root).unwrap_or_default();
        let device = an::target_name(&RunTarget::Device(serial.clone()), self.detected.as_ref());
        if self.dry_run {
            self.launches.push(cl);
            return;
        }
        if package.is_empty() {
            ide.set_status(
                app,
                "android/AndroidManifest.xml has no valid package name (package=\"com.example.app\").",
            );
            return;
        }
        if !ide.save_modified_docs(app) {
            return;
        }
        // Like any run, a new one replaces the program still running.
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        self.session = None;
        let name = crate::designer::codegen::package_name(&root);
        ide.clear_messages(app);
        ide.add_message(
            app,
            format!(
                "Building {name} for {device}: {} {}",
                cl.program.display(),
                cl.args.join(" ")
            ),
            None,
        );
        ide.show_bottom_page(app, ide.messages_page);
        ide.building = true;
        ide.toolchain_missing = false;
        ide.run_after_build = false;
        ide.build_dir = Some(root.clone());
        ide.build_tool = "build-android";
        ide.set_status(app, format!("Building {name} for {device}..."));
        self.pending = Some(Session {
            serial,
            package,
            device,
            pid: Arc::new(AtomicU32::new(0)),
        });
        let (sender, me) = (app.sender(), ide.component_id());
        app.sync();
        let step = BuildStep::Run {
            program: cl.program,
            args: cl.args,
            dir: root.clone(),
            env: cl.env,
            read: Box::new({
                let reader = an::BuildReader::default();
                move |root, line| reader.read(root, line)
            }),
            on_line: None,
        };
        let job = build::start_steps(vec![step], None, move |ev| {
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    let done = if let BuildEvent::Finished { success, .. } = &ev {
                        Some(*success)
                    } else {
                        None
                    };
                    ide.build_event(app, ev);
                    if let Some(ok) = done {
                        ide.with_feature::<RunTargetFeature, _>(app, |f, ide, app| {
                            f.build_done(ide, app, ok)
                        });
                    }
                });
            });
        });
        ide.build_job = Some(job);
        ide.feature_event(app, &IdeEvent::BuildStarted(&root));
        ide.sync_stop_command(app);
    }

    /// The script ended: when it worked the app runs; follow its log.
    fn build_done(&mut self, ide: &mut Ide, app: &mut App, ok: bool) {
        let Some(sess) = self.pending.take() else {
            return;
        };
        if !ok {
            ide.set_status(
                app,
                format!(
                    "Could not build or install on {}: see Messages.",
                    sess.device
                ),
            );
            return;
        }
        let Some(sdk) = self.tools.sdk() else { return };
        let adb = an::adb_path(&sdk);
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        ide.add_output(app, format!("Running {} on {}", sess.package, sess.device));
        ide.show_bottom_page(app, ide.output_page);
        // The app's process id is not known before it started: ask for it for a while.
        let (tools, serial, package, pid) = (
            self.tools.clone(),
            sess.serial.clone(),
            sess.package.clone(),
            sess.pid.clone(),
        );
        std::thread::spawn(move || {
            for _ in 0..40 {
                let args = an::pidof_args(&serial, &package);
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                if let Ok(t) = tools.adb(&refs)
                    && let Some(p) = an::parse_pid(&t)
                {
                    pid.store(p, Ordering::SeqCst);
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        let (sender, me) = (app.sender(), ide.component_id());
        let (pid, package) = (sess.pid.clone(), sess.package.clone());
        let root = ide.build_dir.clone().unwrap_or_default();
        let job = build::start_run(&adb, &root, &an::logcat_args(&sess.serial), move |ev| {
            let keep = match &ev {
                RunEvent::Stdout(l) | RunEvent::Stderr(l) => {
                    let p = pid.load(Ordering::SeqCst);
                    an::logcat_line_is_app(l, (p != 0).then_some(p), &package)
                }
                RunEvent::Exited(_) => true,
            };
            if keep {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_event(app, ev));
                });
            }
        });
        ide.run_job = Some(job);
        ide.set_status(
            app,
            format!(
                "Running {} on {}. Ctrl+F2 stops it.",
                sess.package, sess.device
            ),
        );
        self.session = Some(sess);
        ide.sync_stop_command(app);
    }

    /// Starts the virtual device, waits for it, and runs there.
    fn boot_then_run(&mut self, ide: &mut Ide, app: &mut App, root: PathBuf, avd: String) {
        if self.dry_run {
            self.launches.push(CommandLine {
                program: "emulator".into(),
                args: vec!["-avd".into(), avd],
                env: Vec::new(),
            });
            return;
        }
        let cancel = an::cancel_flag();
        self.booting = Some(cancel.clone());
        let (tools, sender, me) = (self.tools.clone(), app.sender(), ide.component_id());
        ide.show_bottom_page(app, ide.output_page);
        ide.set_status(
            app,
            format!(
                "Starting the emulator {}... (Ctrl+F2 stops waiting)",
                an::pretty_avd(&avd)
            ),
        );
        std::thread::spawn(move || {
            let say = |m: &str| {
                let m = m.to_string();
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.add_output(app, m.clone());
                        ide.set_status(app, m);
                    });
                });
            };
            let r = an::boot_avd(
                &*tools,
                &avd,
                Duration::from_secs(300),
                &cancel,
                &|d| std::thread::sleep(d),
                &say,
            );
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.with_feature::<RunTargetFeature, _>(app, |f, ide, app| {
                        f.booted(ide, app, root, r)
                    });
                });
            });
        });
    }

    fn booted(&mut self, ide: &mut Ide, app: &mut App, root: PathBuf, r: Result<String, String>) {
        self.booting = None;
        match r {
            Ok(serial) => {
                self.last_detect = None;
                self.refresh(ide, app);
                if std::mem::take(&mut self.boot_only) {
                    let text = format!(
                        "The emulator {serial} is running. Choose it in the Run target box (Android projects) to run an app on it."
                    );
                    ide.add_output(app, text.clone());
                    ide.set_status(app, text);
                    return;
                }
                if !an::is_android_project(&root) {
                    let text = format!(
                        "The emulator {serial} is running. This project is a desktop program, so nothing was installed. To build an app for it: File > New > Android App."
                    );
                    ide.add_output(app, text.clone());
                    ide.set_status(app, text);
                    return;
                }
                self.select(ide, app, RunTarget::Device(serial.clone()));
                self.build_and_run(ide, app, root, serial, None);
            }
            Err(e) => {
                self.boot_only = false;
                ide.add_output(app, e.clone());
                ide.set_status(app, e);
            }
        }
    }

    /// Ctrl+F2 while the app runs on a device (or an emulator starts): stops the log and the app.
    fn stop(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        if let Some(flag) = self.booting.take() {
            flag.store(true, Ordering::SeqCst);
            ide.set_status(app, "Stopped waiting for the emulator (it keeps starting).");
            return true;
        }
        let Some(sess) = self.session.take() else {
            return false;
        };
        if let Some(job) = ide.run_job.as_ref() {
            job.kill();
        }
        let (tools, serial, package) = (
            self.tools.clone(),
            sess.serial.clone(),
            sess.package.clone(),
        );
        if !self.dry_run {
            std::thread::spawn(move || {
                let args = an::force_stop_args(&serial, &package);
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let _ = tools.adb(&refs);
            });
        } else {
            self.launches.push(CommandLine {
                program: "adb".into(),
                args: an::force_stop_args(&sess.serial, &sess.package),
                env: Vec::new(),
            });
        }
        ide.set_status(app, format!("Stopped {} on {}.", sess.package, sess.device));
        true
    }

    /// Run > Run on Android Emulator: a running emulator, else the first virtual device; then F9.
    fn run_on_emulator(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::root(ide, app) else {
            ide.set_status(app, "Open a project first.");
            return;
        };
        if !an::is_android_project(&root) {
            ide.set_status(app, an::NOT_ANDROID);
            return;
        }
        let pick = self.emulator_target(self.detected.as_ref(), &target_of(ide, &root));
        let Some(t) = pick else {
            ide.set_status(app, "No emulator found: Run > Run Target Matrix > Manage Devices explains how to create one.");
            return;
        };
        self.select(ide, app, t.clone());
        self.run_android(ide, app, root, t);
    }

    /// The emulator "Run on Android Emulator" uses: the chosen one, a running one, the first not running.
    pub fn emulator_target(
        &self,
        detected: Option<&Detected>,
        current: &RunTarget,
    ) -> Option<RunTarget> {
        let d = detected?;
        if let RunTarget::Device(s) = current
            && d.devices
                .iter()
                .any(|x| &x.serial == s && x.is_emulator() && x.is_ready())
        {
            return Some(current.clone());
        }
        if let Some(x) = d.devices.iter().find(|x| x.is_emulator() && x.is_ready()) {
            return Some(RunTarget::Device(x.serial.clone()));
        }
        if let RunTarget::Avd(_) = current {
            return Some(current.clone());
        }
        d.avds.first().map(|a| RunTarget::Avd(a.clone()))
    }
}

impl IdeFeature for RunTargetFeature {
    fn id(&self) -> &'static str {
        "runtarget"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SELECT, "Select Run &Target...")
                .menu(SUB)
                .group(25),
            CommandSpec::new(RUN_EMULATOR, "Run on Android &Emulator")
                .menu(SUB)
                .group(30),
            CommandSpec::new(NATIVE, "&This Computer (native window)")
                .menu(SUB)
                .group(10)
                .check(),
            CommandSpec::new(SKIA, "This Computer (&Skia window)")
                .menu(SUB)
                .group(10)
                .check(),
            CommandSpec::new(WIN32, "This Computer (&Win32 window)")
                .menu(SUB)
                .group(10)
                .check(),
            CommandSpec::new(GTK, "This Computer (&GTK window)")
                .menu(SUB)
                .group(10)
                .check(),
            CommandSpec::new(QT, "This Computer (&Qt window)")
                .menu(SUB)
                .group(10)
                .check(),
            CommandSpec::new(TUI, "This Computer (T&erminal, TUI)")
                .menu(SUB)
                .group(10)
                .check(),
            CommandSpec::new(REFRESH, "&Refresh Devices")
                .menu(SUB)
                .group(20),
            CommandSpec::new(START_EMU, "&Start Android Emulator...")
                .menu(SUB)
                .group(19),
            CommandSpec::new(CREATE_EMU, "&Create Android Emulator...")
                .menu(SUB)
                .group(19),
            CommandSpec::new(SETUP, "Set Up &Android Support...")
                .menu(SUB)
                .group(20),
            CommandSpec::new(MANAGE, "&Manage Devices...")
                .menu(SUB)
                .group(20),
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: ST_TARGET,
            width: 150,
        }]
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.select_dialog(ide, app);
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.build_toolbar(ide, app);
        self.project_changed(ide, app);
        // Devices are looked for even without an Android project: the box lists them.
        self.refresh(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SELECT => self.select_dialog(ide, app),
            NATIVE => self.select(ide, app, RunTarget::Native),
            SKIA => self.select(ide, app, RunTarget::Skia),
            WIN32 => self.select(ide, app, RunTarget::Widgetset("win32".into())),
            GTK => self.select(ide, app, RunTarget::Widgetset("gtk".into())),
            QT => self.select(ide, app, RunTarget::Widgetset("qt".into())),
            TUI => self.select(ide, app, RunTarget::Widgetset("tui".into())),
            REFRESH => {
                self.last_detect = None;
                self.refresh(ide, app);
                ide.set_status(app, "Looking for Android devices...");
            }
            SETUP => self.setup(ide, app),
            START_EMU => self.start_emulator(ide, app),
            CREATE_EMU => self.create_emulator(ide, app),
            MANAGE => self.manage(ide, app),
            RUN_EMULATOR => self.run_on_emulator(ide, app),
            _ => {}
        }
    }

    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        match cmd {
            IdeCommand::RunApp => {
                let Some(root) = Self::root(ide, app) else {
                    return false;
                };
                let target = target_of(ide, &root);
                if !target.is_android() {
                    return false;
                }
                self.run_android(ide, app, root, target);
                true
            }
            IdeCommand::ProgramReset => self.stop(ide, app),
            _ => false,
        }
    }

    /// A desktop run honors the target: the Skia window starts with the Skia widgetset.
    fn start_program(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        dir: &Path,
        exe_original: &Path,
    ) -> bool {
        let exe = exe_original;
        let root = Self::root(ide, app).unwrap_or_else(|| dir.to_path_buf());
        let target = target_of(ide, &root);
        if target.is_android()
            || an::target_enabled(&target, false, Self::skia_allowed(&root)).is_err()
        {
            return false;
        }
        let user = split_args(&ide.settings.run_parameters);
        let (args, env) = an::desktop_launch(&target, &user, an::supports_skia(&root));
        if target == RunTarget::Native && env.is_empty() {
            return false;
        }
        // A terminal program draws in a terminal: it gets a window of its own.
        if target == RunTarget::Widgetset("tui".into()) {
            // A windowed program has no console to draw in: the terminal runs a console copy of it.
            let exe = if cfg!(windows) {
                an::console_copy(exe).ok().flatten()
            } else {
                None
            };
            let exe = exe.as_deref().unwrap_or(exe_original);
            let line = an::terminal_launch(exe, &args, dir, &|p| ccl_on_path(p));
            if self.dry_run {
                self.launches.push(line);
                return true;
            }
            let started = std::process::Command::new(&line.program)
                .args(&line.args)
                .envs(line.env.iter().cloned().chain(env.iter().cloned()))
                .current_dir(dir)
                .spawn();
            match started {
                Ok(_) => ide.set_status(
                    app,
                    format!(
                        "Running {} in a terminal window.",
                        exe.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ),
                ),
                Err(e) => ide.set_status(
                    app,
                    format!(
                        "Could not open a terminal window ({}): {e}",
                        line.program.display()
                    ),
                ),
            }
            return true;
        }
        if self.dry_run {
            self.launches.push(CommandLine {
                program: exe.to_path_buf(),
                args,
                env,
            });
            return true;
        }
        let name = exe
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        ide.add_output(
            app,
            format!(
                "Running {} ({})",
                exe.display(),
                an::target_name(&target, None)
            ),
        );
        ide.show_bottom_page(app, ide.output_page);
        let (sender, me) = (app.sender(), ide.component_id());
        ide.run_job = Some(build::start_run_with_env(
            exe,
            dir,
            &args,
            &env,
            move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_event(app, ev));
                });
            },
        ));
        ide.set_status(app, format!("Running {name}. Ctrl+F2 stops it."));
        true
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        // The app ended (or was replaced): its session is over.
        if self.session.is_some() && ide.run_job.is_none() {
            self.session = None;
        }
        // Devices come and go while an Android project is open.
        if self.android_project
            && !self.detecting
            && self
                .last_detect
                .is_none_or(|t| t.elapsed() > Duration::from_secs(20))
        {
            self.refresh(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::ProjectClosed(_) => self.project_changed(ide, app),
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached => self.fill(ide, app),
            _ => {}
        }
    }
}

/// Whether `program` is found on the PATH.
fn ccl_on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}
