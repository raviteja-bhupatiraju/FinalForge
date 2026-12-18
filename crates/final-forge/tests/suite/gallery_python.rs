//! The Python Skia / Material Gallery (`python_skia_gallery`): the template's files, then the IDE's own create-project, Skia
//! run target and Compile path for Debug and Release, and the built program run on a private X display of its own
//! (screenshot, click on the filled button, screenshot again).  Python builds nothing itself: the program is a CCL crate
//! (Python4Rust) built with CCL's `skia` and `material` features.
//! `cargo test -p final-forge --test suite gallery_python -- --ignored --nocapture`

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::support_ide::pump_until;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::runtarget::RunTargetFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::workflow::android::RunTarget;

/// The IDE puts a copy of its own executable named `curl` first on the PATH of a Skia build (skia-bindings runs `curl`); in
/// this test the executable is the test binary, so it answers as curl too, before the harness starts (like `main.rs`).
#[cfg(target_os = "linux")]
#[used]
#[unsafe(link_section = ".init_array")]
static ACT_AS_CURL: extern "C" fn() = {
    extern "C" fn init() {
        if final_forge::httpcompat::invoked_as_curl() {
            let args: Vec<String> = std::env::args().skip(1).collect();
            std::process::exit(final_forge::httpcompat::run(&args));
        }
    }
    init
};

const KEY: &str = "python_skia_gallery";

fn template() -> &'static final_forge::lang::ProjectTemplate {
    final_forge::register_languages();
    final_forge::lang::by_id("python")
        .unwrap()
        .templates()
        .iter()
        .find(|t| t.key == KEY)
        .expect("the Python Skia / Material Gallery template")
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gal_python_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(dir: &Path, rel: &str) -> String {
    std::fs::read_to_string(dir.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn the_template_is_the_designed_gallery_with_python_handlers_on_skia() {
    let t = template();
    assert_eq!(t.title, "Python: Skia / Material Gallery");
    assert!(t.runs && t.form);
    let dir = scratch("files");
    let rfm = final_forge::lang::by_id("python")
        .unwrap()
        .create_from_template(KEY, &dir)
        .unwrap();
    assert_eq!(rfm, dir.join("src").join("unit1.rfm"));
    let form = read(&dir, "src/unit1.rfm");
    for class in [
        "MdAppBar",
        "MdNavBar",
        "MdButton",
        "MdSwitch",
        "PythonEngine",
        "PyRustWrapper",
    ] {
        assert!(form.contains(&format!(": {class}")), "{class}");
    }
    for h in ["FilledButtonClick", "DarkSwitchChange", "NavSelect"] {
        assert!(form.contains(h), "the form binds {h}");
    }
    let py = read(&dir, "src/handlers.py");
    for f in ["filled_button_click", "dark_switch_change", "nav_select"] {
        assert!(py.contains(&format!("def {f}(")), "{f}\n{py}");
    }
    assert!(py.contains("\"Material\", \"Modern\", \"Classic\", \"Data\", \"Dialogs\""));
    let unit = read(&dir, "src/unit1.rs");
    assert!(
        unit.contains("python4rust::eval_string_from") && unit.contains("ccl::material::install")
    );
    assert_eq!(read(&dir, "ccl-widgetset").trim(), "skia");
    let cargo = read(&dir, "Cargo.toml");
    assert!(
        cargo.contains("python4rust")
            && cargo.contains("\"skia\"")
            && cargo.contains("\"material\""),
        "{cargo}"
    );
    assert!(read(&dir, "src/main.rs").contains("python4rust::register_classes"));
    assert!(final_forge::workflow::android::supports_skia(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

fn messages(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .messages
        .and_then(|m| app.get::<ListBox>(m))
        .map(|l| l.items().as_slice().join("\n"))
        .unwrap_or_default()
}

/// Compile with the IDE's current configuration (`profile`): waits for the build, returns the Messages text.
fn compile(app: &mut App, ide: Handle<Ide>, profile: &str) -> String {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_build_config(app, profile));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    assert!(
        app[ide].building,
        "Compile started no build: {}",
        app[ide].last_message
    );
    pump_until(app, 3600, "the build", |app| !app[ide].building);
    messages(app, ide)
}

/// A private Xvfb on a free display from 100 up; killed on drop (only this one).
struct Display {
    child: Child,
    name: String,
}

impl Display {
    fn start() -> Display {
        for n in 100..200 {
            if Path::new(&format!("/tmp/.X11-unix/X{n}")).exists() {
                continue;
            }
            let name = format!(":{n}");
            let child = Command::new("Xvfb")
                .args([&name, "-screen", "0", "900x1000x24", "-nolisten", "tcp"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("Xvfb");
            let end = Instant::now() + Duration::from_secs(20);
            while !Path::new(&format!("/tmp/.X11-unix/X{n}")).exists() {
                assert!(Instant::now() < end, "Xvfb did not start");
                std::thread::sleep(Duration::from_millis(50));
            }
            return Display { child, name };
        }
        panic!("no free X display");
    }
    fn tool(&self, program: &str, args: &[&str]) -> bool {
        Command::new(program)
            .args(args)
            .env("DISPLAY", &self.name)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs the built gallery in a Skia window on `display`: a screenshot, a click on the filled button (the form's left part),
/// a screenshot; the two must differ (the Python handler wrote the click count in the app bar).
fn run_and_click(exe: &Path, dir: &Path, shots: &Path) {
    let display = Display::start();
    let mut child = Command::new(exe)
        .current_dir(dir)
        .env("DISPLAY", &display.name)
        .env("CCL_WIDGETSET", "skia")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the gallery");
    let (a, b) = (shots.join("before.png"), shots.join("after.png"));
    let end = Instant::now() + Duration::from_secs(60);
    let shot = |to: &Path| display.tool("import", &["-window", "root", &to.to_string_lossy()]);
    // Wait for the window: a screenshot that has more than one color.
    while !(shot(&a) && distinct_colors(&a) > 8) {
        assert!(
            child.try_wait().unwrap().is_none(),
            "the gallery exited early"
        );
        assert!(Instant::now() < end, "no gallery window");
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(Duration::from_secs(2));
    assert!(shot(&a));
    let (x, y) = BUTTON;
    display.tool(
        "xdotool",
        &["mousemove", &x.to_string(), &y.to_string(), "click", "1"],
    );
    std::thread::sleep(Duration::from_secs(2));
    assert!(shot(&b));
    let _ = child.kill();
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("Python:"), "a Python handler failed: {err}");
    assert_ne!(
        std::fs::read(&a).unwrap(),
        std::fs::read(&b).unwrap(),
        "the click changed nothing on screen"
    );
}

/// The number of distinct colors in the first rows of a PNG (via ImageMagick's `identify`).
fn distinct_colors(png: &Path) -> usize {
    Command::new("identify")
        .args(["-format", "%k", &png.to_string_lossy()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
        .unwrap_or(0)
}

/// Where the filled button is on the Material page, in screen coordinates.
const BUTTON: (u32, u32) = (300, 220);

fn open_gallery(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    let made = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.make_project(app, Wizard::Lang(template()), dir)
        })
        .unwrap();
    assert!(made.is_ok(), "{made:?}");
    app.sync();
    with_feature::<RunTargetFeature, _>(app, ide.id(), |f, i, app| {
        f.select(i, app, RunTarget::Skia)
    })
    .expect("the run target feature");
    assert_eq!(
        final_forge::designer::ide::features::runtarget::target_of(&app[ide], dir),
        RunTarget::Skia,
        "{}",
        app[ide].last_message
    );
}

/// The IDE's own path: New Items makes the project, the Run target is the Skia window, Compile builds Debug and then
/// Release (the same builds F9 starts), and the program runs.
#[test]
#[ignore = "external: builds CCL with Skia and Material with cargo (minutes, needs the network), runs Xvfb"]
fn the_gallery_builds_in_debug_and_release_and_runs_with_skia() {
    final_forge::register_languages();
    let dir = scratch("ide");
    let settings = dir.join("settings.txt");
    let proj = dir.join("my-py-gallery");
    std::fs::create_dir_all(&proj).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    open_gallery(&mut app, ide, &proj);
    let name = final_forge::designer::codegen::package_name(&proj);
    for (profile, folder) in [("dev", "debug"), ("release", "release")] {
        let log = compile(&mut app, ide, profile);
        assert!(log.contains("Success."), "{profile} build failed:\n{log}");
        let target =
            std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| proj.join("target"), PathBuf::from);
        let exe = target.join(folder).join(&name);
        assert!(exe.is_file(), "{} is missing", exe.display());
        run_and_click(&exe, &proj, &dir);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
