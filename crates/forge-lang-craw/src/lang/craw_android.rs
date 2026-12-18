//! Craw on Android and in a Skia window: the run targets and the templates.
//!
//! A Craw program reaches CCL through CCL's C library (`ccl.dll`, `libccl.so`), loaded at run time.  On the desktop
//! that library is built with the Skia widgetset (`--features skia,material`) and the program asks for it
//! (`CCL_WIDGETSET=skia`).  On Android the library is the app's activity (`libccl.so`, its
//! `android_main` loads `libapp.so` and calls its `ccl_app_main`) and `libapp.so` is the compiled Craw
//! program: `craw build --target android` writes the Cargo project under `.craw/android/` and builds the APK
//! (cargo-ndk, aapt2, zipalign, apksigner; no Gradle).  The Craw interpreter (`craw repl`) cannot run on a
//! phone.
//!
//! The run targets of the tool bar's "Run target" box are named by ids: `windows` (the native window),
//! `skia` (a Skia window on this computer) and `android:<serial>` (a device or emulator of `adb devices`).
//! [`craw_run_command`] is the one pure function that says how each is started; the Run-target feature
//! calls it for a Craw project (see the hook in `docs/src/guides/craw.markdown`).
//!
//! The Android templates write, besides the program and its designed forms, an `android/AndroidManifest.xml`
//! and `build-android.ps1`/`.sh` at the project root: thin wrappers around `craw build --target android` with
//! the options of the Rust Android projects (`-Abis -Serial -Abi -Run`), so the Run-target feature, which
//! recognizes an Android project by those files, runs a Craw project like any other.

use std::path::{Path, PathBuf};

pub const ANDROID_PS1: &str = include_str!("../../templates/android_common/build-android.ps1");
pub const ANDROID_SH: &str = include_str!("../../templates/android_common/build-android.sh");

/// `rust/helpers.rs`: Rust code of the project, called from Craw (`from rust.helpers import ...`).
pub const HELPERS_RS: &str = include_str!("../../templates/android_common/helpers.rs");
pub const APP_FORM: &str = include_str!("../../templates/android_app/Main.crawform");
pub const APP_MAIN: &str = include_str!("../../templates/android_app/main.craw");

/// The gallery: the shell and one designed form per page (`name`, text); generated from the Rust gallery's
/// forms by `templates/android_gallery/rfm_to_crawform.py`.
pub const GALLERY_FORMS: &[(&str, &str)] = &[
    (
        "Shell.crawform",
        include_str!("../../templates/android_gallery/forms/Shell.crawform"),
    ),
    (
        "Material.crawform",
        include_str!("../../templates/android_gallery/forms/Material.crawform"),
    ),
    (
        "Modern.crawform",
        include_str!("../../templates/android_gallery/forms/Modern.crawform"),
    ),
    (
        "Classic.crawform",
        include_str!("../../templates/android_gallery/forms/Classic.crawform"),
    ),
    (
        "Data.crawform",
        include_str!("../../templates/android_gallery/forms/Data.crawform"),
    ),
    (
        "Dialogs.crawform",
        include_str!("../../templates/android_gallery/forms/Dialogs.crawform"),
    ),
    (
        "All.crawform",
        include_str!("../../templates/android_gallery/forms/All.crawform"),
    ),
];
pub const GALLERY_MAIN: &str = include_str!("../../templates/android_gallery/main.craw");

pub const KEY_APP: &str = "craw_android_app";
pub const KEY_GALLERY: &str = "craw_android_gallery";

/// The app's name as an Android package segment (the same rule as `craw build --target android`).
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() || s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        s.insert(0, 'a');
    }
    s
}

/// `android/AndroidManifest.xml` of a project called `name` (the application id is `dev.craw.<name>`).
pub fn manifest(name: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Written by Final Forge; `craw build --target android` writes the manifest it builds with into .craw/android/ (same application id). -->\n<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\"\n    package=\"dev.craw.{}\">\n</manifest>\n",
        sanitize(name)
    )
}

/// Writes the files of an Android template into `dir` (not `craw.toml`, `.gitignore`: the caller's).
/// Returns the file to open: the designed main form.
pub fn create_template(key: &str, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let write = |rel: &str, text: &str| -> std::io::Result<()> {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, text)
    };
    let first = if key == KEY_GALLERY {
        for (n, t) in GALLERY_FORMS {
            write(n, t)?;
        }
        write("main.craw", GALLERY_MAIN)?;
        "Shell.crawform"
    } else {
        write("Main.crawform", APP_FORM)?;
        write("main.craw", APP_MAIN)?;
        "Main.crawform"
    };
    write("rust/helpers.rs", HELPERS_RS)?;
    write("android/AndroidManifest.xml", &manifest(name))?;
    write("build-android.ps1", ANDROID_PS1)?;
    write("build-android.sh", ANDROID_SH)?;
    write(
        "README.md",
        &format!(
            "# {name}\n\nA Craw app for Android (and a Skia window on the desktop), made with Final Forge.\n\n- `{first}` is the screen, designed in the form designer (Material Light); `main.craw` holds its handlers.\n- Pick the target in the tool bar's Run target box: \"This Computer (Skia window)\" or an Android device or emulator, then F9.\n- Without the IDE: `craw build --target android --run --serial <adb serial> main.craw` (or `powershell -File build-android.ps1 -Run -Serial <serial>`).\n- `rust/helpers.rs` is Rust code of the project, called from Craw (`from rust.helpers import fib`); `main.craw` also has an inline `rust:` block.
- The interpreter (`craw repl`) cannot run on a phone: Android runs the compiled program.\n- It needs CCL's C library built for Android (`libccl.so` per ABI, cargo features `skia,material`): see ANDROID.md of the Craw repository, `-Runtime` / `CRAW_ANDROID_RUNTIME`.\n"
        ),
    )?;
    Ok(dir.join(first))
}

// ---- run targets ---------------------------------------------------------------------------------------

/// Where F9 runs a Craw project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrawTarget {
    /// The native window (CCL's platform widgetset).
    Windows,
    /// A Skia window on this computer.
    Skia,
    /// An Android device or emulator, by its `adb devices` serial.
    Android(String),
}

impl CrawTarget {
    /// `windows`, `skia` or `android:<serial>`.
    pub fn parse(id: &str) -> Option<CrawTarget> {
        let id = id.trim();
        match id.to_ascii_lowercase().as_str() {
            "windows" | "native" => Some(CrawTarget::Windows),
            "skia" => Some(CrawTarget::Skia),
            _ => id
                .strip_prefix("android:")
                .filter(|s| !s.trim().is_empty())
                .map(|s| CrawTarget::Android(s.trim().to_string())),
        }
    }

    pub fn id(&self) -> String {
        match self {
            CrawTarget::Windows => "windows".into(),
            CrawTarget::Skia => "skia".into(),
            CrawTarget::Android(s) => format!("android:{s}"),
        }
    }

    pub fn is_android(&self) -> bool {
        matches!(self, CrawTarget::Android(_))
    }
}

/// A program to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// The folder it runs in (the project's: `ui.load_form("main.crawform")` is relative to it).
    pub dir: PathBuf,
    /// Whether `craw build` of the entry has to run first (a desktop target: yes, the program is what
    /// starts; Android: no, the command builds).
    pub build_first: bool,
}

/// How `target` starts the Craw project in `dir` whose entry is `entry` (built by `craw`):
///
/// * `windows`: the compiled program;
/// * `skia`: the compiled program with `CCL_WIDGETSET=skia` (and `CRAW_UI_WIDGETSET`), on a CCL library
///   built with the Skia widgetset (the IDE prepares that runtime for a project that asks for Skia);
/// * `android:<serial>`: `craw build --target android --run --serial <serial> <entry>`, which builds the APK
///   for the device's ABI, installs it and starts it.
pub fn craw_run_command(dir: &Path, craw: &Path, entry: &Path, target: &CrawTarget) -> RunCommand {
    match target {
        CrawTarget::Windows => RunCommand {
            program: super::craw::program_of(entry),
            args: Vec::new(),
            env: Vec::new(),
            dir: dir.to_path_buf(),
            build_first: true,
        },
        CrawTarget::Skia => RunCommand {
            program: super::craw::program_of(entry),
            args: Vec::new(),
            env: vec![
                ("CCL_WIDGETSET".into(), "skia".into()),
                ("CRAW_UI_WIDGETSET".into(), "skia".into()),
            ],
            dir: dir.to_path_buf(),
            build_first: true,
        },
        CrawTarget::Android(serial) => {
            let rel = entry
                .strip_prefix(dir)
                .unwrap_or(entry)
                .to_string_lossy()
                .replace('\\', "/");
            RunCommand {
                program: craw.to_path_buf(),
                args: [
                    "build",
                    "--target",
                    "android",
                    "--run",
                    "--serial",
                    serial.as_str(),
                    rel.as_str(),
                ]
                .iter()
                .map(|s| s.to_string())
                .collect(),
                env: Vec::new(),
                dir: dir.to_path_buf(),
                build_first: false,
            }
        }
    }
}

/// Whether the project in `dir` can run on a Skia window or Android: its forms use Material controls, or
/// it is an Android project (the files [`create_template`] writes).
pub fn is_android_project(dir: &Path) -> bool {
    dir.join("android").join("AndroidManifest.xml").is_file()
        && (dir.join("build-android.ps1").is_file() || dir.join("build-android.sh").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_ids_round_trip() {
        for id in [
            "windows",
            "skia",
            "android:emulator-5554",
            "android:R58M123ABC",
        ] {
            assert_eq!(CrawTarget::parse(id).unwrap().id(), id);
        }
        assert_eq!(CrawTarget::parse("native"), Some(CrawTarget::Windows));
        assert_eq!(CrawTarget::parse("android:"), None);
        assert_eq!(CrawTarget::parse("linux"), None);
    }

    #[test]
    fn run_commands() {
        let dir = Path::new("C:/p/app");
        let craw = Path::new("C:/tools/craw.exe");
        let entry = dir.join("main.craw");
        let win = craw_run_command(dir, craw, &entry, &CrawTarget::Windows);
        assert!(
            win.build_first
                && win.env.is_empty()
                && win
                    .program
                    .ends_with(format!("main{}", std::env::consts::EXE_SUFFIX))
        );
        let skia = craw_run_command(dir, craw, &entry, &CrawTarget::Skia);
        assert!(
            skia.env
                .contains(&("CCL_WIDGETSET".to_string(), "skia".to_string()))
        );
        let droid = craw_run_command(
            dir,
            craw,
            &entry,
            &CrawTarget::Android("emulator-5554".into()),
        );
        assert_eq!(droid.program, craw);
        assert!(!droid.build_first);
        assert_eq!(
            droid.args,
            [
                "build",
                "--target",
                "android",
                "--run",
                "--serial",
                "emulator-5554",
                "main.craw"
            ]
        );
    }

    #[test]
    fn templates_write_a_runnable_android_project() {
        for key in [KEY_APP, KEY_GALLERY] {
            let dir =
                std::env::temp_dir().join(format!("craw-android-{key}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let open = create_template(key, &dir, "My App").unwrap();
            assert!(open.is_file());
            assert!(is_android_project(&dir));
            assert!(
                std::fs::read_to_string(dir.join("android/AndroidManifest.xml"))
                    .unwrap()
                    .contains("dev.craw.my_app")
            );
            assert!(
                std::fs::read_to_string(dir.join("main.craw"))
                    .unwrap()
                    .contains("ui.run(")
            );
            assert!(dir.join("rust/helpers.rs").is_file());
            let main = std::fs::read_to_string(dir.join("main.craw")).unwrap();
            assert!(
                main.contains("from rust.helpers import") && main.contains("rust:"),
                "the Rust interop is part of the template"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_wrappers_keep_the_option_names_of_the_rust_projects() {
        for opt in ["-Abis", "-Serial", "-Abi", "-Run", "-Runtime"] {
            assert!(ANDROID_PS1.contains(opt), "{opt}");
        }
        for opt in ["--abis", "--serial", "--abi", "--run", "--runtime"] {
            assert!(ANDROID_SH.contains(opt), "{opt}");
        }
    }
}
