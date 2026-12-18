//! The Run target selector: parsing `adb devices -l` and `emulator -list-avds`, the drop-down's rows
//! and their grouping, the choice kept per project, which targets a project may use, and the command
//! lines F9 runs for each target.  No emulator is needed: `adb` and `emulator` are fakes.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, Once};
use std::time::Duration;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::runtarget::{self, RunTargetFeature};
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand, IdeFeature};
use final_forge::workflow::android::{
    self as an, AndroidTools, Detected, Device, RowKind, RunTarget,
};

const ADB_DEVICES: &str = "List of devices attached\n\
emulator-5554          device product:sdk_gphone_x86_64 model:sdk_gphone_x86_64 device:emu64xa transport_id:1\n\
R58M123ABCD            device usb:1-1 product:beyond1 model:SM_G973F device:beyond1 transport_id:2\n\
0123456789ABCDEF       unauthorized usb:1-2 transport_id:3\n\
emulator-5556          offline transport_id:4\n\n";

const AVDS: &str = "INFO    | Storing crashdata in: C:\\Temp\\crashdata, detection is enabled\n\
Pixel_3a_API_34_extension_level_7_x86_64\n\
Pixel_Tablet_API_33\n";

/// Answers `adb` and `emulator` from a script and records the calls.
struct Fake {
    sdk: Option<PathBuf>,
    devices: String,
    calls: Mutex<Vec<String>>,
    /// `sys.boot_completed` answers "1" from this call of it on.
    boot_after: Mutex<i32>,
    started: Mutex<bool>,
}

impl Fake {
    fn new(devices: &str) -> Fake {
        Fake {
            sdk: Some(PathBuf::from("C:\\Sdk")),
            devices: devices.to_string(),
            calls: Mutex::new(Vec::new()),
            boot_after: Mutex::new(0),
            started: Mutex::new(false),
        }
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl AndroidTools for Fake {
    fn sdk(&self) -> Option<PathBuf> {
        self.sdk.clone()
    }
    fn has_adb(&self) -> bool {
        self.sdk.is_some()
    }
    fn has_emulator(&self) -> bool {
        self.sdk.is_some()
    }
    fn adb(&self, args: &[&str]) -> Result<String, String> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("adb {}", args.join(" ")));
        match args {
            ["devices", "-l"] => {
                // After the emulator was started a new one is listed.
                let extra = if *self.started.lock().unwrap() {
                    "emulator-5560 device product:sdk model:sdk\n"
                } else {
                    ""
                };
                Ok(format!("{}{extra}", self.devices))
            }
            ["-s", "emulator-5554", "emu", "avd", "name"] => {
                Ok("Pixel_3a_API_34_extension_level_7_x86_64\r\nOK\r\n".into())
            }
            ["-s", _, "emu", "avd", "name"] => Ok("Other_AVD\r\nOK\r\n".into()),
            ["-s", _, "shell", "getprop", "sys.boot_completed"] => {
                let mut left = self.boot_after.lock().unwrap();
                *left -= 1;
                Ok(if *left <= 0 {
                    "1\r\n".into()
                } else {
                    "\r\n".into()
                })
            }
            _ => Ok(String::new()),
        }
    }
    fn emulator(&self, args: &[&str]) -> Result<String, String> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("emulator {}", args.join(" ")));
        Ok(AVDS.to_string())
    }
    fn emulator_start(&self, args: &[&str]) -> Result<(), String> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("emulator {}", args.join(" ")));
        *self.started.lock().unwrap() = true;
        *self.boot_after.lock().unwrap() = 3;
        Ok(())
    }
}

#[test]
fn adb_devices_output_is_parsed() {
    let d = an::parse_adb_devices(ADB_DEVICES);
    assert_eq!(
        d.iter()
            .map(|x| (x.serial.as_str(), x.state.as_str()))
            .collect::<Vec<_>>(),
        [
            ("emulator-5554", "device"),
            ("R58M123ABCD", "device"),
            ("0123456789ABCDEF", "unauthorized"),
            ("emulator-5556", "offline")
        ]
    );
    assert_eq!(d[1].model, "SM_G973F");
    assert!(d[0].is_emulator() && !d[1].is_emulator());
    assert!(d[0].is_ready() && !d[2].is_ready());
    // The daemon's chatter before the list is not a device.
    let with_daemon = format!(
        "* daemon not running; starting now at tcp:5037\n* daemon started successfully\n{ADB_DEVICES}"
    );
    assert_eq!(an::parse_adb_devices(&with_daemon).len(), 4);
    assert!(an::parse_adb_devices("List of devices attached\n\n").is_empty());
    assert!(an::parse_adb_devices("").is_empty());
}

#[test]
fn device_labels_name_the_device_and_its_serial() {
    let mut e = an::parse_adb_devices(ADB_DEVICES);
    e[0].avd = "Pixel_3a_API_34_extension_level_7_x86_64".into();
    assert_eq!(e[0].label(), "Pixel 3a API 34 (emulator-5554)");
    assert_eq!(e[1].label(), "SM G973F (R58M123ABCD)");
    assert_eq!(
        e[2].label(),
        "Android device (0123456789ABCDEF) - unauthorized"
    );
    assert_eq!(an::pretty_avd("Pixel_Tablet_API_33"), "Pixel Tablet API 33");
    assert_eq!(an::pretty_avd("Nexus_5X_API_28_x86"), "Nexus 5X API 28");
    assert_eq!(
        an::parse_emu_avd_name("Pixel_3a\r\nOK\r\n"),
        Some("Pixel_3a".into())
    );
}

#[test]
fn avd_list_output_is_parsed() {
    assert_eq!(
        an::parse_avds(AVDS),
        [
            "Pixel_3a_API_34_extension_level_7_x86_64",
            "Pixel_Tablet_API_33"
        ]
    );
    assert!(an::parse_avds("").is_empty());
    assert!(an::parse_avds("INFO | nothing\n").is_empty());
}

#[test]
fn detection_names_emulators_and_hides_the_running_avd() {
    let d = an::detect(&Fake::new(ADB_DEVICES));
    assert_eq!(d.devices.len(), 4);
    assert_eq!(d.devices[0].label(), "Pixel 3a API 34 (emulator-5554)");
    // The AVD the running emulator uses is not offered again.
    assert_eq!(d.avds, ["Pixel_Tablet_API_33"]);
    assert!(d.problem.is_none());
    // No SDK: nothing is called.
    let none = Fake {
        sdk: None,
        ..Fake::new("")
    };
    let d = an::detect(&none);
    assert!(d.sdk.is_none() && d.devices.is_empty());
    assert!(none.calls().is_empty());
}

#[test]
fn sdk_is_found_from_the_environment_in_order() {
    let env = |k: &str| match k {
        "ANDROID_SDK_ROOT" => Some("D:\\sdk-root".to_string()),
        "ANDROID_HOME" => Some("D:\\sdk-home".to_string()),
        "LOCALAPPDATA" => Some("C:\\Users\\me\\AppData\\Local".to_string()),
        _ => None,
    };
    let c = an::sdk_candidates(&env);
    assert_eq!(c[0], Path::new("D:\\sdk-root"));
    assert_eq!(c[1], Path::new("D:\\sdk-home"));
    assert_eq!(
        c[2],
        Path::new("C:\\Users\\me\\AppData\\Local")
            .join("Android")
            .join("Sdk")
    );
    // The first that exists wins.
    // Compared whole: off Windows `D:\sdk-home` is one component, so `ends_with` would not see it.
    let found = an::find_sdk_with(&env, &|p| p == Path::new("D:\\sdk-home"));
    assert_eq!(found, Some(PathBuf::from("D:\\sdk-home")));
    assert_eq!(an::find_sdk_with(&|_| None, &|_| true), None);
}

fn names(rows: &[an::TargetRow]) -> Vec<String> {
    rows.iter().map(|r| r.text.clone()).collect()
}

#[test]
fn rows_are_grouped_this_computer_devices_emulators_actions() {
    let d = an::detect(&Fake::new(ADB_DEVICES));
    let rows = an::target_rows(Some(&d), true, true);
    let t = names(&rows);
    let pos = |s: &str| {
        t.iter()
            .position(|x| x == s)
            .unwrap_or_else(|| panic!("{s} in {t:?}"))
    };
    assert_eq!(t[0], "-- This computer --");
    assert_eq!(t[1], an::native_label());
    assert_eq!(t[2], an::skia_label());
    // The Win32 window only on Windows.
    let windows: &[&str] = if cfg!(windows) {
        &["Windows (Win32)"]
    } else {
        &[]
    };
    let desktop: Vec<&str> = windows
        .iter()
        .copied()
        .chain(["GTK 3 window", "Qt 6 window", "Terminal (TUI)"])
        .collect();
    assert_eq!(&t[3..3 + desktop.len()], desktop);
    assert!(pos("-- Android devices --") < pos("Pixel 3a API 34 (emulator-5554)"));
    assert!(pos("Pixel 3a API 34 (emulator-5554)") < pos("-- Emulators (not running) --"));
    assert!(pos("-- Emulators (not running) --") < pos("Pixel Tablet API 33 (start)"));
    assert!(pos("Pixel Tablet API 33 (start)") < pos("Refresh devices"));
    assert!(pos("Refresh devices") < pos("Manage devices..."));
    // Headings are never pickable.
    assert!(
        rows.iter()
            .filter(|r| r.kind == RowKind::Header)
            .all(|r| !r.enabled)
    );
    // A phone that is not authorized or an emulator that is offline cannot be run on yet.
    let unauthorized = rows
        .iter()
        .find(|r| r.text.starts_with("Android device (0123456789ABCDEF)"))
        .unwrap();
    assert!(!unauthorized.enabled && unauthorized.hint.contains("USB debugging"));
    let ready = rows
        .iter()
        .find(|r| r.kind == RowKind::Target(RunTarget::Device("R58M123ABCD".into())))
        .unwrap();
    assert!(ready.enabled);
}

#[test]
fn without_the_sdk_one_disabled_row_explains() {
    let none = Fake {
        sdk: None,
        ..Fake::new("")
    };
    let d = an::detect(&none);
    let rows = an::target_rows(Some(&d), true, true);
    let android: Vec<_> = rows.iter().filter(|r| r.kind == RowKind::Note).collect();
    assert_eq!(android.len(), 1);
    assert_eq!(
        android[0].text,
        "Android SDK not found (set ANDROID_SDK_ROOT)"
    );
    assert!(!android[0].enabled);
    assert!(!names(&rows).iter().any(|t| t.contains("Emulators")));
    // While the first detection runs.
    let rows = an::target_rows(None, true, true);
    assert!(names(&rows).iter().any(|t| t == "Looking for devices..."));
}

#[test]
fn android_targets_are_not_offered_for_other_projects() {
    let d = an::detect(&Fake::new(ADB_DEVICES));
    let rows = an::target_rows(Some(&d), false, true);
    // No device, emulator or device section: they run Android apps only.
    assert!(
        !rows.iter().any(|r| matches!(
            r.kind,
            RowKind::Target(RunTarget::Device(_) | RunTarget::Avd(_))
        )),
        "{:?}",
        rows.iter().map(|r| &r.text).collect::<Vec<_>>()
    );
    assert!(
        !rows
            .iter()
            .any(|r| r.text.contains("Android") || r.text.contains("(unavailable)"))
    );
    // The desktop targets stay.
    assert!(
        rows.iter()
            .find(|r| r.kind == RowKind::Target(RunTarget::Native))
            .unwrap()
            .enabled
    );
    // Skia only where the project can use it.
    assert!(
        rows.iter()
            .any(|r| r.kind == RowKind::Target(RunTarget::Skia))
    );
    assert!(
        !an::target_rows(Some(&d), false, false)
            .iter()
            .any(|r| r.kind == RowKind::Target(RunTarget::Skia))
    );
    assert_eq!(an::target_enabled(&RunTarget::Native, false, false), Ok(()));
    assert!(an::target_enabled(&RunTarget::Skia, false, false).is_err());
    assert_eq!(an::target_enabled(&RunTarget::Skia, false, true), Ok(()));
    assert_eq!(
        an::target_enabled(&RunTarget::Device("x".into()), true, false),
        Ok(())
    );
}

fn android_project(tag: &str, ps1: bool, sh: bool, skia: bool) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rs_runtarget_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("android")).unwrap();
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(d.join("android").join("AndroidManifest.xml"), "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\" package=\"com.example.demo\"></manifest>").unwrap();
    let features = if skia { ", features = [\"skia\"]" } else { "" };
    std::fs::write(d.join("Cargo.toml"), format!("[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nccl = {{ path = \"../ccl\"{features} }}\n")).unwrap();
    std::fs::write(d.join("src").join("main.rs"), "fn main() {}\n").unwrap();
    if ps1 {
        std::fs::write(d.join("build-android.ps1"), "").unwrap();
    }
    if sh {
        std::fs::write(d.join("build-android.sh"), "").unwrap();
    }
    d
}

#[test]
fn project_kind_is_read_from_its_files() {
    let a = android_project("kind_a", true, false, true);
    assert!(an::is_android_project(&a));
    assert!(an::supports_skia(&a));
    assert_eq!(an::package_of(&a).as_deref(), Some("com.example.demo"));
    let only_sh = android_project("kind_b", false, true, false);
    assert!(an::is_android_project(&only_sh));
    assert!(!an::supports_skia(&only_sh));
    // A Craw Android project is Skia without a Cargo.toml asking for it.
    let craw = android_project("kind_craw", true, false, false);
    assert!(!an::supports_skia(&craw));
    std::fs::write(craw.join("craw.toml"), "").unwrap();
    assert!(an::supports_skia(&craw));
    let no_script = android_project("kind_c", false, false, false);
    assert!(!an::is_android_project(&no_script));
    assert!(!an::manifest_has_skia(
        "[dependencies]\nccl = { path = \"..\" }\n# skia\n"
    ));
    assert!(an::manifest_has_skia("[features]\nskia = [\"ccl/skia\"]\n"));
}

#[test]
fn run_command_lines_for_each_target() {
    let ps = android_project("cmd_ps", true, true, true);
    let c = an::android_run_command(&ps, "emulator-5554", true).unwrap();
    assert_eq!(c.program, Path::new("powershell.exe"));
    assert_eq!(
        c.args,
        [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            "build-android.ps1",
            "-Run",
            "-Serial",
            "emulator-5554"
        ]
    );
    // Where there is no PowerShell script, bash runs the shell script.
    let sh = android_project("cmd_sh", false, true, false);
    let c = an::android_run_command(&sh, "R58M123ABCD", true).unwrap();
    assert_eq!(c.program, Path::new("bash"));
    assert_eq!(
        c.args,
        ["build-android.sh", "--run", "--serial", "R58M123ABCD"]
    );
    // Elsewhere both exist: the shell script.
    let c = an::android_run_command(&ps, "x", false).unwrap();
    assert_eq!(c.program, Path::new("bash"));
    assert!(
        an::android_run_command(&android_project("cmd_none", false, false, false), "x", true)
            .is_none()
    );

    // Desktop: native adds nothing; the Skia window asks for the Skia widgetset.
    assert_eq!(
        an::desktop_launch(&RunTarget::Native, &["a".into()], false),
        (vec!["a".to_string()], vec![])
    );
    let (args, env) = an::desktop_launch(&RunTarget::Skia, &["a".into()], true);
    assert_eq!(args, ["--widgetset=skia", "a"]);
    assert_eq!(env, [("CCL_WIDGETSET".to_string(), "skia".to_string())]);
    // The user's own --widgetset is kept.
    assert_eq!(
        an::desktop_launch(&RunTarget::Skia, &["--widgetset=text".into()], true).0,
        ["--widgetset=text"]
    );

    // The log and stop commands.
    assert_eq!(
        an::logcat_args("emulator-5554"),
        [
            "-s",
            "emulator-5554",
            "logcat",
            "-v",
            "threadtime",
            "-T",
            "1"
        ]
    );
    assert_eq!(
        an::force_stop_args("emulator-5554", "com.example.demo"),
        [
            "-s",
            "emulator-5554",
            "shell",
            "am",
            "force-stop",
            "com.example.demo"
        ]
    );
    assert_eq!(
        an::pidof_args("e", "p"),
        ["-s", "e", "shell", "pidof", "-s", "p"]
    );
}

#[test]
fn logcat_lines_are_chosen_by_process_or_package() {
    let mine = "10-30 12:00:00.123  4242  4242 I RustStdoutStderr: hello";
    let other = "10-30 12:00:00.124  1111  1111 D Other: noise";
    let named =
        "10-30 12:00:00.125  1111  1111 I ActivityManager: Start proc 4242:com.example.demo/u0a99";
    assert!(an::logcat_line_is_app(mine, Some(4242), "com.example.demo"));
    assert!(!an::logcat_line_is_app(
        other,
        Some(4242),
        "com.example.demo"
    ));
    // Before the process id is known only lines naming the package pass.
    assert!(!an::logcat_line_is_app(mine, None, "com.example.demo"));
    assert!(an::logcat_line_is_app(named, None, "com.example.demo"));
    assert!(!an::logcat_line_is_app(
        "--------- beginning of main",
        Some(4242),
        "com.example.demo"
    ));
    assert_eq!(an::parse_pid("4242\r\n"), Some(4242));
    assert_eq!(an::parse_pid("\r\n"), None);
}

#[test]
fn build_script_output_becomes_compiler_messages() {
    // An absolute path of this platform: the script prints the host's paths.
    let root = Path::new(if cfg!(windows) { "C:\\proj" } else { "/proj" });
    let m = an::parse_build_line(
        root,
        "src/lib.rs:12:5: error[E0425]: cannot find value `x` in this scope",
    )
    .unwrap();
    assert_eq!(
        (m.level.as_str(), m.line, m.column),
        ("error[E0425]", 12, 5)
    );
    assert_eq!(m.file, Some(root.join("src/lib.rs")));
    assert!(m.is_error());
    let abs = root.join("src").join("lib.rs");
    let w = an::parse_build_line(
        root,
        &format!("{}:3:9: warning: unused variable: `y`", abs.display()),
    )
    .unwrap();
    assert_eq!((w.line, w.column), (3, 9));
    assert_eq!(w.file, Some(abs));
    assert!(!w.is_error());
    let plain = an::parse_build_line(
        root,
        "error: could not compile `demo` (lib) due to 1 previous error",
    )
    .unwrap();
    assert!(plain.is_error() && plain.file.is_none());
    assert!(an::parse_build_line(root, "   Compiling demo v0.1.0 (C:\\proj)").is_none());
    // cargo-ndk prints rustc's own format: the header, then the place.
    let r = an::BuildReader::default();
    use final_forge::designer::build::LineKind;
    assert!(matches!(
        r.read(root, "error[E0425]: cannot find value `x` in this scope"),
        LineKind::Status(_)
    ));
    match r.read(root, "  --> src/lib.rs:12:5") {
        LineKind::Message(m) => {
            assert!(
                m.is_error()
                    && m.text.contains("cannot find value")
                    && (m.line, m.column) == (12, 5)
            );
            assert_eq!(m.file, Some(root.join("src/lib.rs")));
        }
        _ => panic!("the place makes it a message"),
    }
    assert!(
        matches!(r.read(root, "  --> src/lib.rs:1:1"), LineKind::Status(_)),
        "no header pending: just a line"
    );
    assert!(an::parse_build_line(root, "APK: C:\\proj\\target\\apk\\demo.apk").is_none());
}

#[test]
fn starting_an_avd_waits_for_boot_and_returns_its_serial() {
    let tools = Fake::new(ADB_DEVICES);
    let cancel = AtomicBool::new(false);
    let said = Mutex::new(Vec::<String>::new());
    let serial = an::boot_avd(
        &tools,
        "Pixel_Tablet_API_33",
        Duration::from_secs(60),
        &cancel,
        &|_| {},
        &|m| said.lock().unwrap().push(m.to_string()),
    )
    .unwrap();
    assert_eq!(serial, "emulator-5560");
    let calls = tools.calls();
    assert!(
        calls.contains(&"emulator -avd Pixel_Tablet_API_33".to_string()),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .filter(|c| c.contains("sys.boot_completed"))
            .count()
            >= 3
    );
    assert!(
        said.lock()
            .unwrap()
            .iter()
            .any(|m| m.contains("Starting the emulator"))
    );
    // Stopped by the user.
    let tools = Fake::new(ADB_DEVICES);
    let stop = AtomicBool::new(true);
    assert!(
        an::boot_avd(
            &tools,
            "x",
            Duration::from_secs(60),
            &stop,
            &|_| {},
            &|_| {}
        )
        .is_err()
    );
}

// ---- in the IDE ---------------------------------------------------------------------------

static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn ide() -> (App, Handle<Ide>, PathBuf) {
    static ONCE: Once = Once::new();
    // No real adb in the tests (set before the first IDE is made).
    ONCE.call_once(|| unsafe { std::env::set_var("FINAL_FORGE_ANDROID_DETECT", "0") });
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let settings = std::env::temp_dir()
        .join(format!(
            "rs_runtarget_settings_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ))
        .join("settings.txt");
    let _ = std::fs::remove_dir_all(settings.parent().unwrap());
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    (app, ide, settings)
}

fn feature<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut RunTargetFeature, &mut Ide, &mut App) -> R,
) -> R {
    with_feature::<RunTargetFeature, R>(app, ide.id(), f).expect("the run target feature")
}

fn fake_detected() -> Detected {
    an::detect(&Fake::new(ADB_DEVICES))
}

fn open(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir))
            .unwrap(),
        "{}",
        app[ide].last_message
    );
    app.sync();
}

#[test]
fn the_box_is_left_of_the_run_button_and_lists_the_groups() {
    let (mut app, ide, _) = ide();
    let tb = app[ide].toolbar.unwrap();
    let combo = feature(&mut app, ide, |f, _, _| f.box_id()).expect("the box");
    let run = RunTargetFeature::run_button(&app[ide]).expect("the Run button");
    let kids = app.control(tb.id()).unwrap().ctl().children().to_vec();
    let (a, b) = (
        kids.iter().position(|k| *k == combo).unwrap(),
        kids.iter().position(|k| *k == run).unwrap(),
    );
    assert_eq!(a + 1, b, "the box is right before Run");
    // No project: This computer only (Android devices and their actions belong to Android projects).
    let (texts, shown) = feature(&mut app, ide, |f, _, _| f.row_texts());
    assert_eq!(texts[0], "-- This computer --");
    assert_eq!(shown, Some(1), "Windows (native) is the default");
    assert!(
        !texts.iter().any(|t| t == "Refresh devices"
            || t.contains("Android")
            || t.contains("(unavailable)")),
        "{texts:?}"
    );
}

#[test]
fn the_choice_is_kept_per_project_and_survives_a_new_ide() {
    let (mut app, ide, settings) = ide();
    let a = android_project("persist_a", true, false, true);
    let b = android_project("persist_b", true, false, true);
    open(&mut app, ide, &a);
    feature(&mut app, ide, |f, i, app| {
        f.apply_detected(i, app, fake_detected());
        f.select(i, app, RunTarget::Device("emulator-5554".into()));
    });
    assert_eq!(
        app[ide].feature_setting(&runtarget::setting_key(&a)),
        Some("android:emulator-5554")
    );
    let (texts, shown) = feature(&mut app, ide, |f, _, _| f.row_texts());
    assert_eq!(texts[shown.unwrap()], "Pixel 3a API 34 (emulator-5554)");
    // The status bar names it.
    let (bar, at) = (
        app[ide].status.unwrap(),
        app[ide].status_item_index(runtarget::ST_TARGET).unwrap(),
    );
    assert!(
        app[bar].panel_text(at).contains("Pixel 3a API 34"),
        "{}",
        app[bar].panel_text(at)
    );
    // Another project keeps its own (the default).
    open(&mut app, ide, &b);
    let (texts, shown) = feature(&mut app, ide, |f, _, _| f.row_texts());
    assert_eq!(texts[shown.unwrap()], an::native_label());
    feature(&mut app, ide, |f, i, app| f.select(i, app, RunTarget::Skia));
    open(&mut app, ide, &a);
    let (texts, shown) = feature(&mut app, ide, |f, _, _| f.row_texts());
    assert_eq!(texts[shown.unwrap()], "Pixel 3a API 34 (emulator-5554)");
    // On disk.
    let file = std::fs::read_to_string(&settings).unwrap();
    assert!(
        file.contains("android:emulator-5554") && file.contains("=skia"),
        "{file}"
    );
    // The default is not written.
    feature(&mut app, ide, |f, i, app| {
        f.select(i, app, RunTarget::Native)
    });
    assert_eq!(app[ide].feature_setting(&runtarget::setting_key(&a)), None);
}

#[test]
fn android_targets_are_not_offered_or_accepted_in_other_projects() {
    let (mut app, ide, _) = ide();
    let plain = std::env::temp_dir().join(format!("rs_runtarget_plain_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&plain);
    final_forge::designer::wizards::todo_sample(&plain).unwrap();
    open(&mut app, ide, &plain);
    feature(&mut app, ide, |f, i, app| {
        f.apply_detected(i, app, fake_detected());
        f.select(i, app, RunTarget::Device("emulator-5554".into()));
    });
    assert_eq!(
        app[ide].feature_setting(&runtarget::setting_key(&plain)),
        None
    );
    assert!(
        app[ide].last_message.contains("Not an Android project"),
        "{}",
        app[ide].last_message
    );
    // The row is not offered at all.
    assert!(!feature(&mut app, ide, |f, _, _| f.rows().iter().any(
        |r| matches!(
            r.kind,
            RowKind::Target(RunTarget::Device(_) | RunTarget::Avd(_))
        )
    )));
}

#[test]
fn f9_on_an_android_target_runs_the_script_with_the_serial_and_stop_ends_the_app() {
    let (mut app, ide, _) = ide();
    let a = android_project("run_a", true, false, true);
    open(&mut app, ide, &a);
    feature(&mut app, ide, |f, i, app| {
        f.dry_run = true;
        f.apply_detected(i, app, fake_detected());
        f.select(i, app, RunTarget::Device("R58M123ABCD".into()));
    });
    let ran = app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    assert!(ran.is_some());
    let launches = feature(&mut app, ide, |f, _, _| f.launches.clone());
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(
        launches[0].args.last().map(String::as_str),
        Some("R58M123ABCD")
    );
    assert!(launches[0].args.iter().any(|a| a == "-Run" || a == "--run"));
    // An AVD that is not running is started (the emulator program, not the script, comes first).
    feature(&mut app, ide, |f, i, app| {
        f.select(i, app, RunTarget::Avd("Pixel_Tablet_API_33".into()))
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    let launches = feature(&mut app, ide, |f, _, _| f.launches.clone());
    assert_eq!(launches[1].program, Path::new("emulator"));
    assert_eq!(launches[1].args, ["-avd", "Pixel_Tablet_API_33"]);
    // The emulator "Run on Android Emulator" picks: the running one.
    let pick = feature(&mut app, ide, |f, _, _| {
        f.emulator_target(Some(&fake_detected()), &RunTarget::Native)
    });
    assert_eq!(pick, Some(RunTarget::Device("emulator-5554".into())));
    let only_avd = Detected {
        devices: Vec::new(),
        avds: vec!["Pixel_Tablet_API_33".into()],
        ..fake_detected()
    };
    let pick = feature(&mut app, ide, |f, _, _| {
        f.emulator_target(Some(&only_avd), &RunTarget::Native)
    });
    assert_eq!(pick, Some(RunTarget::Avd("Pixel_Tablet_API_33".into())));
    assert_eq!(
        feature(&mut app, ide, |f, _, _| f
            .emulator_target(None, &RunTarget::Native)),
        None
    );
}

#[test]
fn f9_on_the_skia_window_adds_the_widgetset_and_native_runs_as_before() {
    let (mut app, ide, _) = ide();
    let a = android_project("skia_a", true, false, true);
    open(&mut app, ide, &a);
    let exe = a.join("target").join("debug").join("demo.exe");
    feature(&mut app, ide, |f, _, _| f.dry_run = true);
    // Native: the IDE's own run.
    let claimed = feature(&mut app, ide, |f, i, app| f.start_program(i, app, &a, &exe));
    assert!(
        !claimed || cfg!(windows),
        "native only sets the widgetset of a Skia project on Windows"
    );
    feature(&mut app, ide, |f, i, app| {
        f.launches.clear();
        f.select(i, app, RunTarget::Skia);
    });
    let claimed = feature(&mut app, ide, |f, i, app| f.start_program(i, app, &a, &exe));
    assert!(claimed);
    let l = feature(&mut app, ide, |f, _, _| f.launches.clone());
    assert_eq!(l[0].program, exe);
    assert!(l[0].args.contains(&"--widgetset=skia".to_string()));
    assert!(
        l[0].env
            .contains(&("CCL_WIDGETSET".to_string(), "skia".to_string()))
    );
}

#[test]
fn widgetset_targets_keep_their_key_and_add_the_ccl_feature_and_widgetset() {
    for w in ["win32", "gtk", "qt", "tui"] {
        let t = RunTarget::Widgetset(w.into());
        assert_eq!(RunTarget::parse(&t.key()), Some(t.clone()));
        let (args, env) = an::desktop_launch(&t, &["--x".to_string()], false);
        assert_eq!(args, [format!("--widgetset={w}"), "--x".to_string()]);
        assert!(env.contains(&("CCL_WIDGETSET".to_string(), w.to_string())));
    }
    assert_eq!(RunTarget::parse("ws:nope"), None);
    assert_eq!(
        an::target_feature(&RunTarget::Widgetset("tui".into())),
        Some("tui")
    );
    assert_eq!(
        an::target_feature(&RunTarget::Widgetset("win32".into())),
        None
    );
    assert_eq!(an::target_feature(&RunTarget::Skia), Some("skia"));
    assert_eq!(an::target_feature(&RunTarget::Native), None);
    assert_eq!(
        an::target_enabled(&RunTarget::Widgetset("win32".into()), false, false).is_ok(),
        cfg!(windows)
    );
    assert!(an::target_enabled(&RunTarget::Widgetset("tui".into()), false, false).is_ok());
    let a = android_project("ws_dep", true, false, false);
    assert!(an::has_ccl_dependency(&a));
}

#[test]
fn f9_on_the_terminal_target_opens_a_terminal_window() {
    let (mut app, ide, _) = ide();
    let a = android_project("tui_a", true, false, false);
    open(&mut app, ide, &a);
    let exe = a.join("target").join("debug").join("demo.exe");
    feature(&mut app, ide, |f, _, _| f.dry_run = true);
    feature(&mut app, ide, |f, i, app| {
        f.select(i, app, RunTarget::Widgetset("tui".into()))
    });
    let claimed = feature(&mut app, ide, |f, i, app| f.start_program(i, app, &a, &exe));
    assert!(claimed);
    let l = feature(&mut app, ide, |f, _, _| f.launches.clone());
    let line = format!("{:?} {:?}", l[0].program, l[0].args);
    assert!(
        line.contains("--widgetset=tui") && line.contains("demo.exe"),
        "{line}"
    );
    assert_ne!(
        l[0].program, exe,
        "the program runs inside a terminal, not piped"
    );
    feature(&mut app, ide, |f, i, app| {
        f.select(i, app, RunTarget::Native)
    });
}

#[test]
fn the_menu_and_palette_commands_exist() {
    let (mut app, ide, _) = ide();
    let a = android_project("cmds_a", true, false, true);
    open(&mut app, ide, &a);
    feature(&mut app, ide, |f, i, app| {
        f.dry_run = true;
        f.apply_detected(i, app, fake_detected());
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(runtarget::SKIA)))
    });
    assert_eq!(
        app[ide].feature_setting(&runtarget::setting_key(&a)),
        Some("skia")
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(runtarget::NATIVE)))
    });
    assert_eq!(app[ide].feature_setting(&runtarget::setting_key(&a)), None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(runtarget::RUN_EMULATOR)))
    });
    assert_eq!(
        app[ide].feature_setting(&runtarget::setting_key(&a)),
        Some("android:emulator-5554")
    );
    assert_eq!(feature(&mut app, ide, |f, _, _| f.launches.len()), 1);
    let guide = an::manage_devices_text(Some(Path::new("C:\\Sdk")));
    assert!(guide.contains("avdmanager") && guide.contains("Refresh devices"));
    assert!(an::manage_devices_text(None).contains("ANDROID_SDK_ROOT"));
}

#[test]
fn the_menu_disables_what_the_project_cannot_use() {
    let (mut app, ide, _) = ide();
    let on = |app: &App, ide: Handle<Ide>, c: &'static str| {
        app[ide].command_enabled(app, IdeCommand::Ext(ExtCommand(c)))
    };
    // A desktop program: no emulator run; the desktop targets and the emulator helpers stay.
    let plain =
        std::env::temp_dir().join(format!("rs_runtarget_menu_plain_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&plain);
    final_forge::designer::wizards::todo_sample(&plain).unwrap();
    open(&mut app, ide, &plain);
    assert_eq!(on(&app, ide, runtarget::RUN_EMULATOR), Some(false));
    assert_eq!(on(&app, ide, runtarget::NATIVE), Some(true));
    assert_eq!(on(&app, ide, runtarget::START_EMU), Some(true));
    assert_eq!(on(&app, ide, runtarget::CREATE_EMU), Some(true));
    // An Android app can run on the emulator.
    let a = android_project("menu_a", true, false, true);
    open(&mut app, ide, &a);
    assert_eq!(on(&app, ide, runtarget::RUN_EMULATOR), Some(true));
}

/// The real `adb` and `emulator` (when the machine has an Android SDK): only the shape is checked.
#[test]
#[ignore = "external: Android SDK"]
fn the_real_sdk_is_detected_when_present() {
    let tools = an::SdkTools::find();
    let d = an::detect(&tools);
    eprintln!(
        "SDK {:?}: {} device(s) {:?}, avds {:?}, problem {:?}",
        d.sdk,
        d.devices.len(),
        d.devices.iter().map(Device::label).collect::<Vec<_>>(),
        d.avds,
        d.problem
    );
    assert!(d.sdk.is_some(), "no Android SDK (set ANDROID_SDK_ROOT)");
    assert!(d.adb || d.problem.is_none() || !d.problem.as_deref().unwrap_or("").is_empty());
    assert!(d.devices.iter().all(|x| !x.serial.is_empty()));
}
