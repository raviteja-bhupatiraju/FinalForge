//! Deployment: the installer settings kept in the project, the files
//! generated for Inno Setup, WiX, dpkg, rpmbuild, abuild and AppImage
//! (compared with snapshots in `snapshots/deploy`), tool detection in
//! made-up folders, and whole builds with a stand-in runner.  The real
//! builds (Inno Setup on Windows, the Linux packages in WSL) are the
//! `external` tests at the end.

use std::path::{Path, PathBuf};

use final_forge::deploy::build::{self, Environment, Host, Method, Request, Runner, Wsl};
use final_forge::deploy::generate::{self, Family, WindowsInput};
use final_forge::deploy::payload::{self, PayloadFile};
use final_forge::deploy::settings::{
    self, Arch, Association, ExtraFiles, InstallerSettings, Scope, Target,
};
use final_forge::deploy::tools::{self, ToolEnv};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_deploy_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Compares `actual` with `snapshots/deploy/<name>`; a missing snapshot
/// (or `UPDATE_SNAPSHOTS=1`) is written instead.
fn snapshot(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("suite")
        .join("snapshots")
        .join("deploy")
        .join(name);
    let actual = actual.replace("\r\n", "\n");
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() || !path.is_file() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        actual, expected,
        "{name} differs from its snapshot (UPDATE_SNAPSHOTS=1 rewrites it)"
    );
}

const CARGO: &str = r#"# The sample's manifest.
[package]
name = "todo-app"
version = "1.2.0"
edition = "2024"
description = "Tasks, done."
authors = ["Ada Lovelace <ada@example.com>"]
license = "MIT"
homepage = "https://example.com/todo"

[dependencies]
ccl = { path = "../.." } # the GUI library

[package.metadata.rust-studio]
widgetset = "native"
"#;

/// A Rust project like the samples, with a license, an icon and assets.
fn rust_project(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    std::fs::write(dir.join("Cargo.toml"), CARGO).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("LICENSE"), "MIT License\n").unwrap();
    std::fs::create_dir_all(dir.join("assets/img")).unwrap();
    std::fs::write(dir.join("assets/img/logo.png"), b"png").unwrap();
    std::fs::write(dir.join("assets/img/notes.txt"), b"txt").unwrap();
    std::fs::write(dir.join("assets/readme.md"), b"md").unwrap();
    dir
}

/// The settings the snapshots are made with.
fn full_settings() -> InstallerSettings {
    let mut s = InstallerSettings {
        publisher: "Example Ltd".into(),
        license_file: "LICENSE".into(),
        desktop_shortcut: true,
        files: vec![
            ExtraFiles {
                source: "assets/**/*.png".into(),
                dest: "assets".into(),
            },
            ExtraFiles {
                source: "assets/readme.md".into(),
                dest: String::new(),
            },
        ],
        associations: vec![Association {
            extension: ".todo".into(),
            description: "Todo list".into(),
            mime_type: String::new(),
        }],
        ..Default::default()
    };
    s.linux.maintainer = "Ada Lovelace <ada@example.com>".into();
    s.linux.categories = vec!["Office".into(), "ProjectManagement".into()];
    s.linux.depends.deb = vec!["libsqlite3-0".into()];
    s.linux.appstream = true;
    s
}

#[test]
fn settings_live_in_cargo_toml_and_keep_the_rest_of_it() {
    final_forge::register_languages();
    let dir = rust_project("cargo");
    let p = settings::project_info(&dir).unwrap();
    assert_eq!(
        (
            p.language.as_str(),
            p.name.as_str(),
            p.version.as_str(),
            p.uses_ccl
        ),
        ("rust", "todo-app", "1.2.0", true)
    );
    // No settings yet: the defaults.
    assert_eq!(
        settings::load(&dir, "rust").unwrap(),
        InstallerSettings::default()
    );

    let mut s = full_settings();
    s.scope = Scope::Ask;
    s.architecture = Arch::Arm64;
    s.signing.windows = "signtool sign /a /fd sha256 {file}".into();
    s.build.linux = "make release".into();
    s.build.linux_output = "build/todo-app".into();
    s.targets = vec![Target::Inno, Target::Deb, Target::AppImage, Target::Apk];
    let file = settings::save(&dir, "rust", &s).unwrap();
    assert!(file.ends_with("Cargo.toml"));
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        settings::load(&dir, "rust").unwrap(),
        s,
        "round trip:\n{text}"
    );
    // The rest of the manifest is as it was: comments, other tables.
    for kept in [
        "# The sample's manifest.",
        "ccl = { path = \"../..\" } # the GUI library",
        "widgetset = \"native\"",
        "[package.metadata.rust-studio.installer]",
        "[package.metadata.rust-studio.installer.linux]",
        "targets = [\"inno\", \"deb\", \"app-image\", \"apk\"]",
    ] {
        assert!(text.contains(kept), "{kept} in\n{text}");
    }
    assert!(
        text.parse::<toml_edit::DocumentMut>().unwrap()["package"]["name"].as_str()
            == Some("todo-app")
    );
    // Saving again changes nothing.
    settings::save(&dir, "rust", &s).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    // The widgetset setting beside it still reads.
    assert_eq!(
        final_forge::designer::codegen::project_widgetset(&text),
        "native"
    );
}

#[test]
fn other_languages_keep_settings_in_pyproject_or_their_own_file() {
    final_forge::register_languages();
    let py = temp_dir("py");
    std::fs::write(py.join("pyproject.toml"), "[project]\nname = \"lab\"\nversion = \"0.3.1\"\ndescription = \"A lab.\"\nauthors = [{ name = \"Grace\" }]\n").unwrap();
    std::fs::write(py.join("main.py"), "print(1)\n").unwrap();
    let p = settings::project_info(&py).unwrap();
    assert_eq!(
        (
            p.language.as_str(),
            p.name.as_str(),
            p.version.as_str(),
            p.authors.clone()
        ),
        ("python", "lab", "0.3.1", vec!["Grace".to_string()])
    );
    let s = InstallerSettings {
        app_name: "Python Lab".into(),
        ..Default::default()
    };
    let f = settings::save(&py, "python", &s).unwrap();
    assert!(
        f.ends_with("pyproject.toml")
            && std::fs::read_to_string(&f)
                .unwrap()
                .contains("[tool.rust-studio.installer]")
    );
    assert_eq!(settings::load(&py, "python").unwrap(), s);

    let nim = temp_dir("nim");
    std::fs::write(nim.join("hello.nimble"), "version       = \"2.0.0\"\nauthor        = \"Nim Dev\"\ndescription   = \"Hello\"\nlicense       = \"MIT\"\nbin           = @[\"hello\"]\n").unwrap();
    let p = settings::project_info(&nim).unwrap();
    assert_eq!(
        (p.language.as_str(), p.name.as_str(), p.version.as_str()),
        ("nim", "hello", "2.0.0")
    );
    let mut s = InstallerSettings::default();
    s.linux.package_name = "hello-nim".into();
    let f = settings::save(&nim, "nim", &s).unwrap();
    assert!(f.ends_with(settings::SETTINGS_FILE));
    assert!(
        std::fs::read_to_string(&f)
            .unwrap()
            .starts_with("# Final Forge's installer settings")
    );
    assert_eq!(settings::load(&nim, "nim").unwrap(), s);

    let zig = temp_dir("zig");
    std::fs::write(
        zig.join("build.zig"),
        "const exe = b.addExecutable(.{ .name = \"zapp\" });\n",
    )
    .unwrap();
    std::fs::write(
        zig.join("build.zig.zon"),
        ".{ .name = .zapp, .version = \"0.4.0\" }\n",
    )
    .unwrap();
    let p = settings::project_info(&zig).unwrap();
    assert_eq!(
        (p.language.as_str(), p.name.as_str(), p.version.as_str()),
        ("zig", "zapp", "0.4.0")
    );
}

#[test]
fn empty_settings_take_the_project_s_facts() {
    final_forge::register_languages();
    let dir = rust_project("resolve");
    let p = settings::project_info(&dir).unwrap();
    let r = settings::resolve(&p, &InstallerSettings::default());
    assert_eq!(
        (
            r.app_name.as_str(),
            r.version.as_str(),
            r.publisher.as_str(),
            r.website.as_str()
        ),
        (
            "Todo App",
            "1.2.0",
            "Ada Lovelace <ada@example.com>",
            "https://example.com/todo"
        )
    );
    assert_eq!(
        (
            r.package.as_str(),
            r.app_id.as_str(),
            r.install_dir.as_str()
        ),
        ("todo-app", "com.example.todo_app", "{autopf}\\Todo App")
    );
    assert_eq!(r.maintainer, "Ada Lovelace <ada@example.com>");
    assert_eq!(
        (
            r.deb_depends.clone(),
            r.rpm_depends.clone(),
            r.apk_depends.clone()
        ),
        (
            vec!["libgtk-3-0".to_string()],
            vec!["gtk3".to_string()],
            vec!["gtk+3.0".to_string(), "libgcc".to_string()]
        )
    );
    // The installer's identity is stable, a GUID.
    assert_eq!(
        r.guid,
        settings::resolve(&p, &InstallerSettings::default()).guid
    );
    assert_eq!(
        r.guid.split('-').map(str::len).collect::<Vec<_>>(),
        [8, 4, 4, 4, 12]
    );
    let mut s = InstallerSettings::default();
    s.linux.no_default_depends = true;
    s.linux.depends.rpm = vec!["sqlite".into()];
    let r = settings::resolve(&p, &s);
    assert!(r.deb_depends.is_empty() && r.rpm_depends == ["sqlite"] && r.apk_depends.is_empty());
    // The Alpine build environment builds Rust programs without their own
    // Linux build or Alpine target; the rest warn that the .apk is glibc.
    let mut s = InstallerSettings::default();
    assert!(settings::builds_in_alpine("rust", &s) && !settings::builds_in_alpine("nim", &s));
    s.linux.apk_rust_target = "x86_64-unknown-linux-musl".into();
    assert!(!settings::builds_in_alpine("rust", &s));
    assert_eq!(settings::resolve(&p, &s).apk_depends, ["gtk+3.0"]);
    assert_eq!(settings::title_of("ccl-todo"), "Ccl Todo");
    assert_eq!(generate::numeric_version("1.2.0-beta.1", 4), "1.2.0");
    assert_eq!(
        (
            generate::deb_version("1.2.0-rc1"),
            generate::rpm_version("1.2.0-rc1"),
            generate::apk_version("1.2.0-rc1")
        ),
        (
            "1.2.0~rc1".to_string(),
            "1.2.0~rc1".to_string(),
            "1.2.0_rc1".to_string()
        )
    );
}

#[test]
fn validation_names_the_tab_and_the_field() {
    final_forge::register_languages();
    let dir = rust_project("validate");
    let p = settings::project_info(&dir).unwrap();
    assert!(
        settings::validate(&p, &full_settings()).is_empty(),
        "{:?}",
        settings::validate(&p, &full_settings())
    );
    let mut s = InstallerSettings {
        app_name: "Bad/Name".into(),
        version: "v1".into(),
        website: "example.com".into(),
        icon: "missing.ico".into(),
        files: vec![
            ExtraFiles {
                source: "../secret".into(),
                dest: String::new(),
            },
            ExtraFiles {
                source: "nothing/*.x".into(),
                dest: String::new(),
            },
        ],
        associations: vec![
            Association {
                extension: "todo".into(),
                ..Default::default()
            },
            Association {
                extension: ".a".into(),
                mime_type: "plain".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    s.windows.app_guid = "not-a-guid".into();
    s.signing.windows = "signtool sign /p hunter2 {file}".into();
    s.signing.linux = "rpm --addsign".into();
    s.linux.package_name = "My App".into();
    s.linux.categories = vec!["Bad Category".into()];
    let problems = settings::validate(&p, &s);
    let fields: Vec<(&str, &str, bool)> =
        problems.iter().map(|p| (p.tab, p.field, p.error)).collect();
    for want in [
        ("General", "Application name", true),
        ("General", "Version", true),
        ("General", "Website", true),
        ("General", "Icon (.ico)", true),
        ("Files", "Source", true),
        ("Files", "Source", false),
        ("Associations", "Extension", true),
        ("Associations", "MIME type", true),
        ("Windows", "App GUID", true),
        ("Windows", "Signing (Windows)", true),
        ("Linux", "Signing (Linux)", true),
        ("Linux", "Package name", true),
        ("Linux", "Categories", true),
    ] {
        assert!(fields.contains(&want), "{want:?} in {problems:#?}");
    }
    // The password one says to use the environment.
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("environment variable"))
    );
}

#[test]
fn globs_pick_the_extra_files_and_their_places() {
    final_forge::register_languages();
    let dir = rust_project("glob");
    assert_eq!(
        payload::expand_glob(&dir, "assets/**/*.png").unwrap(),
        ["assets/img/logo.png"]
    );
    assert_eq!(
        payload::expand_glob(&dir, "assets").unwrap(),
        [
            "assets/img/logo.png",
            "assets/img/notes.txt",
            "assets/readme.md"
        ]
    );
    assert_eq!(
        payload::expand_glob(&dir, "*.md").unwrap(),
        Vec::<String>::new(),
        "a glob does not cross folders without **"
    );
    let files = payload::extra_files(
        &dir,
        &[
            ExtraFiles {
                source: "assets/**/*.png".into(),
                dest: "share".into(),
            },
            ExtraFiles {
                source: "assets".into(),
                dest: "data".into(),
            },
            ExtraFiles {
                source: "LICENSE".into(),
                dest: "doc".into(),
            },
        ],
    )
    .unwrap();
    let dests: Vec<&str> = files.iter().map(|f| f.dest.as_str()).collect();
    assert_eq!(
        dests,
        [
            "share/img/logo.png",
            "data/assets/img/logo.png",
            "data/assets/img/notes.txt",
            "data/assets/readme.md",
            "doc/LICENSE"
        ]
    );
    assert!(files[0].source.ends_with("assets/img/logo.png"));
}

/// The resolved settings and Windows input of the snapshots.
fn snapshot_input() -> (settings::Resolved, WindowsInput, PathBuf) {
    let dir = rust_project("snap");
    let p = settings::project_info(&dir).unwrap();
    let r = settings::resolve(&p, &full_settings());
    let w = WindowsInput {
        exe: PathBuf::from(r"C:\p\target\release\todo-app.exe"),
        files: vec![
            PayloadFile {
                source: PathBuf::from(r"C:\p\assets\img\logo.png"),
                dest: "assets/img/logo.png".into(),
            },
            PayloadFile {
                source: PathBuf::from(r"C:\p\assets\readme.md"),
                dest: "readme.md".into(),
            },
        ],
        gtk: None,
        icon: Some(PathBuf::from(r"C:\p\icon.ico")),
        license: Some(PathBuf::from(r"C:\p\LICENSE")),
        out_dir: PathBuf::from(r"C:\p\target\installer"),
    };
    (r, w, dir)
}

#[test]
fn the_inno_setup_script_and_the_wix_source() {
    final_forge::register_languages();
    let (r, w, _) = snapshot_input();
    let iss = generate::inno_script(&r, &w);
    snapshot("todo-app.iss", &iss);
    for line in [
        "PrivilegesRequired=lowest",
        "ChangesAssociations=yes",
        "LicenseFile=C:\\p\\LICENSE",
        "Source: \"C:\\p\\assets\\img\\logo.png\"; DestDir: \"{app}\\assets\\img\"; Flags: ignoreversion",
        "Name: \"{autoprograms}\\Todo App\"",
    ] {
        assert!(iss.contains(line), "{line} in\n{iss}");
    }
    // Per machine, x86, no start menu, no run: the script says so.
    let mut s = r.s.clone();
    s.scope = Scope::PerMachine;
    s.architecture = Arch::X86;
    s.start_menu = false;
    s.run_after_install = false;
    s.desktop_shortcut = false;
    let r2 = settings::Resolved { s, ..r.clone() };
    let iss2 = generate::inno_script(&r2, &w);
    assert!(
        iss2.contains("PrivilegesRequired=admin")
            && !iss2.contains("ArchitecturesAllowed")
            && !iss2.contains("{autoprograms}")
            && !iss2.contains("[Run]")
            && iss2.contains("Flags: unchecked"),
        "{iss2}"
    );
    snapshot("todo-app.wxs", &generate::wix_source(&r, &w));
}

#[test]
fn the_linux_control_files() {
    final_forge::register_languages();
    let (r, _, dir) = snapshot_input();
    snapshot("control", &generate::deb_control(&r, 1234));
    snapshot("todo-app.desktop", &generate::desktop_entry(&r, true));
    snapshot("metainfo.xml", &generate::appstream(&r));
    snapshot("mime.xml", &generate::mime_xml(&r));
    snapshot("APKBUILD", &generate::apkbuild(&r));
    snapshot(
        "PKGINFO",
        &generate::pkginfo(&r, 4096, "abc123", 1_700_000_000),
    );
    snapshot("AppRun", &generate::app_run(&r));
    let extra = payload::extra_files(&dir, &r.s.files).unwrap();
    let tree = generate::linux_tree(&r, &dir, &extra, Family::Other);
    let paths: Vec<&str> = tree.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "usr/bin/todo-app",
            "usr/share/applications/com.example.todo_app.desktop",
            "usr/share/icons/hicolor/256x256/apps/todo-app.png",
            "usr/share/metainfo/com.example.todo_app.metainfo.xml",
            "usr/share/mime/packages/todo-app.xml",
            "usr/share/licenses/todo-app/LICENSE",
            "usr/share/todo-app/assets/img/logo.png",
            "usr/share/todo-app/readme.md"
        ]
    );
    snapshot("todo-app.spec", &generate::rpm_spec(&r, &tree));
    let deb_tree = generate::linux_tree(&r, &dir, &extra, Family::Debian);
    assert!(
        deb_tree
            .iter()
            .any(|e| e.path == "usr/share/doc/todo-app/copyright")
    );
    let p = settings::project_info(&dir).unwrap();
    let script = generate::linux_script(&r, &build::linux_build(&p, &r, Host::Windows), &tree);
    snapshot(
        "build-linux.sh",
        &script.replace(
            &final_forge::remote::wsl::to_linux(&dir).unwrap(),
            "/mnt/PROJECT",
        ),
    );
    // The default icon is a PNG.
    assert!(generate::default_icon(&r).starts_with(b"\x89PNG"));
}

/// REMOTE-22: names reach the Linux script through variables quoted once, never inside
/// double quotes where `$` and backticks run.
#[test]
fn the_linux_script_never_interpolates_names_into_double_quotes() {
    let dir = rust_project("remote22");
    let p = settings::project_info(&dir).unwrap();
    let mut r = settings::resolve(&p, &full_settings());
    r.app_name = "A$B `x`".into();
    let script = generate::linux_script(&r, &build::linux_build(&p, &r, Host::Windows), &[]);
    assert!(script.contains("APPIMAGE='A$B_`x`-"), "{script}");
    assert!(!script.contains("\"$OUT/A$B"), "{script}");
    assert!(script.contains("\"$OUT/$APPIMAGE\""));
}

/// A file that exists, for the tool searches.
fn touch(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"").unwrap();
}

#[test]
fn tools_are_found_on_the_path_and_where_they_install() {
    final_forge::register_languages();
    let root = temp_dir("tools");
    let (path_dir, pf, local, home) = (
        root.join("bin"),
        root.join("Program Files"),
        root.join("Local"),
        root.join("home"),
    );
    let mut env = ToolEnv {
        path: vec![path_dir.clone()],
        program_files: vec![pf.clone()],
        local_app_data: Some(local.clone()),
        user_profile: Some(home.clone()),
    };
    assert_eq!(
        (tools::find_iscc(&env), tools::find_wix(&env)),
        (None, None)
    );
    // Per user (winget --scope user puts it there).
    touch(&local.join("Programs/Inno Setup 6/ISCC.exe"));
    assert_eq!(
        tools::find_iscc(&env),
        Some(local.join("Programs/Inno Setup 6/ISCC.exe"))
    );
    // Program Files comes before the per-user folder; the PATH before both.
    touch(&pf.join("Inno Setup 6/ISCC.exe"));
    assert_eq!(
        tools::find_iscc(&env),
        Some(pf.join("Inno Setup 6/ISCC.exe"))
    );
    touch(&path_dir.join("ISCC.exe"));
    assert_eq!(tools::find_iscc(&env), Some(path_dir.join("ISCC.exe")));
    touch(&home.join(".dotnet/tools/wix.exe"));
    assert_eq!(
        tools::find_wix(&env),
        Some(home.join(".dotnet/tools/wix.exe"))
    );
    env.path.clear();
    assert_eq!(
        tools::find_iscc(&env),
        Some(pf.join("Inno Setup 6/ISCC.exe"))
    );

    let out = "os|arch \ntool|cargo|/usr/bin/cargo\ntool|rpmbuild|/usr/sbin/rpmbuild\ntool|bogus|/x\ntool|apk|relative\n";
    let t = tools::parse_linux_tools(out);
    assert_eq!(
        (
            t.family(),
            t.has("cargo"),
            t.has("rpmbuild"),
            t.has("dpkg-deb"),
            t.has("apk")
        ),
        ("arch", true, true, false, false)
    );
    assert_eq!(
        tools::parse_linux_tools("os|ubuntu debian").family(),
        "debian"
    );
    assert_eq!(tools::parse_linux_tools("os|alpine").family(), "alpine");
    assert_eq!(
        tools::linux_install_command("dpkg-deb", "arch").as_deref(),
        Some("sudo pacman -S --needed --noconfirm dpkg")
    );
    assert_eq!(
        tools::linux_install_command("rpmbuild", "debian").as_deref(),
        Some("sudo apt-get install -y rpm")
    );
    assert!(
        tools::linux_install_command("appimagetool", "")
            .unwrap()
            .contains("~/.local/bin/appimagetool")
    );
    assert!(
        tools::linux_detect_script().contains("dpkg-deb")
            && tools::linux_detect_script().contains("/etc/os-release")
    );
}

/// A stand-in for the system: records each command and makes what the
/// real program would (the program, the setup, the rpm).
struct FakeRunner {
    log: Vec<String>,
    out_dir: PathBuf,
    fail_windows_build: bool,
}

impl Runner for FakeRunner {
    fn run(
        &mut self,
        program: &Path,
        args: &[String],
        _cwd: Option<&Path>,
        _env: &[(String, String)],
        line: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        // The stand-in Windows host names Windows paths (`C:\...\wsl.exe`).
        let name = final_forge::deploy::file_name_any(program).unwrap();
        let joined = args.join(" ");
        self.log.push(format!("{name} {joined}"));
        line("working");
        if name.starts_with("cargo") {
            if self.fail_windows_build {
                return Err("error[E0425]: cannot find value".into());
            }
            touch(&self.out_dir.join("winbuild/release/todo-app.exe"));
        } else if name == "ISCC.exe" {
            touch(&self.out_dir.join("todo-app-1.2.0-setup.exe"));
        } else if name == "wsl.exe" {
            let script = args.last().unwrap();
            if script.ends_with(" build") {
                std::fs::create_dir_all(self.out_dir.join("linux/bin")).unwrap();
                std::fs::write(
                    self.out_dir.join("linux/bin/todo-app"),
                    b"\x7fELF fake program",
                )
                .unwrap();
            } else if script.ends_with(" build_apk") {
                std::fs::create_dir_all(self.out_dir.join("linux/bin")).unwrap();
                std::fs::write(
                    self.out_dir.join("linux/bin/todo-app-apk"),
                    b"\x7fELF fake musl program",
                )
                .unwrap();
            } else if script.ends_with(" rpm") {
                touch(&self.out_dir.join("todo-app-1.2.0-1.x86_64.rpm"));
            }
        }
        Ok(())
    }
}

/// Windows with Inno Setup and WSL (Arch with cargo, rpmbuild, unshare
/// and curl, no dpkg-deb, no appimagetool).
fn fake_environment(root: &Path) -> Environment {
    touch(&root.join("tools/ISCC.exe"));
    Environment {
        host: Host::Windows,
        iscc: Some(root.join("tools/ISCC.exe")),
        wix: None,
        gtk_runtime: None,
        wsl: Some(Wsl {
            exe: PathBuf::from(r"C:\Windows\System32\wsl.exe"),
            distro: "Arch".into(),
        }),
        linux: Some(tools::parse_linux_tools(
            "os|arch\ntool|cargo|/usr/bin/cargo\ntool|rpmbuild|/usr/bin/rpmbuild\ntool|unshare|/usr/bin/unshare\ntool|curl|/usr/bin/curl\n",
        )),
    }
}

#[test]
fn a_build_runs_the_tools_and_falls_back_to_the_built_in_writers() {
    final_forge::register_languages();
    let dir = rust_project("orchestrate");
    let p = settings::project_info(&dir).unwrap();
    let mut s = full_settings();
    s.signing.windows = "signtool sign /a {file}".into();
    let out = dir.join("target").join("installer");
    let mut req = Request::new(p, s, Target::ALL.to_vec());
    req.windows_env = vec![(
        "CARGO_TARGET_DIR".into(),
        out.join("winbuild").to_string_lossy().into_owned(),
    )];
    req.linux_env = vec![("CARGO_TARGET_DIR".into(), "~/ccl-target".into())];
    let env = fake_environment(&dir);

    // How each output gets made here.
    assert_eq!(
        build::method(Target::Inno, &env, "rust", &req.settings),
        Method::Tool
    );
    assert!(
        matches!(build::method(Target::Msi, &env, "rust", &req.settings), Method::Missing { ref tool, .. } if tool == "WiX")
    );
    assert_eq!(
        build::method(Target::Deb, &env, "rust", &req.settings),
        Method::Builtin,
        "no dpkg-deb: Final Forge writes it"
    );
    assert_eq!(
        build::method(Target::Rpm, &env, "rust", &req.settings),
        Method::Tool
    );
    assert!(
        matches!(build::method(Target::AppImage, &env, "rust", &req.settings), Method::Missing { ref tool, .. } if tool == "appimagetool")
    );
    assert!(
        matches!(build::method(Target::Deb, &env, "nim", &req.settings), Method::Missing { ref tool, .. } if tool == "nimble")
    );
    assert!(matches!(
        build::method(
            Target::Deb,
            &Environment {
                linux: None,
                ..env.clone()
            },
            "rust",
            &req.settings
        ),
        Method::Unsupported(_)
    ));
    assert!(matches!(
        build::method(
            Target::Inno,
            &Environment {
                host: Host::Linux,
                ..env.clone()
            },
            "rust",
            &req.settings
        ),
        Method::Unsupported(_)
    ));
    // The .apk of a Rust program: the Alpine build environment, which needs
    // unshare and curl (not the Linux side's cargo); others: the glibc build.
    assert_eq!(
        build::method(Target::Apk, &env, "rust", &req.settings),
        Method::Builtin
    );
    let bare = Environment {
        linux: Some(tools::parse_linux_tools(
            "os|arch\ntool|curl|/usr/bin/curl\n",
        )),
        ..env.clone()
    };
    assert!(
        matches!(build::method(Target::Apk, &bare, "rust", &req.settings), Method::Missing { ref tool, .. } if tool == "unshare")
    );
    assert!(
        matches!(build::method(Target::Apk, &env, "nim", &req.settings), Method::Missing { ref tool, .. } if tool == "nimble")
    );

    let plan = build::plan(&req, &env).unwrap();
    assert_eq!(
        plan.unavailable.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
        [Target::Msi, Target::AppImage]
    );
    let steps = plan.describe();
    let script = final_forge::remote::wsl::to_linux(&out.join("linux/build-linux.sh")).unwrap();
    let expected = [
        "Writing the installer files: generate".to_string(),
        format!(
            "Building Todo App for release: {} build --release --color=never",
            final_forge::lang::cargo_program()
                .file_name()
                .unwrap()
                .to_string_lossy()
        ),
        format!(
            "Signing the program: sign.cmd {}",
            out.join("winbuild")
                .join("release")
                .join("todo-app.exe")
                .display()
        ),
        format!(
            "Windows setup (.exe, Inno Setup): ISCC.exe /Q {}",
            out.join("windows").join("todo-app.iss").display()
        ),
        format!(
            "Signing todo-app-1.2.0-setup.exe: sign.cmd {}",
            out.join("todo-app-1.2.0-setup.exe").display()
        ),
        "Portable Windows .zip: built-in zip".to_string(),
        format!(
            "Building Todo App in Linux: wsl.exe -d Arch --exec bash -lc {}; export CARGO_TARGET_DIR='~/ccl-target'; bash {script} build",
            final_forge::remote::wsl::PATH_PREFIX
        ),
        format!(
            "Preparing the Alpine build environment: wsl.exe -d Arch --exec bash -lc {}; export CARGO_TARGET_DIR='~/ccl-target'; bash {script} alpine_env",
            final_forge::remote::wsl::PATH_PREFIX
        ),
        format!(
            "Building Todo App in Alpine (musl): wsl.exe -d Arch --exec bash -lc {}; export CARGO_TARGET_DIR='~/ccl-target'; bash {script} build_apk",
            final_forge::remote::wsl::PATH_PREFIX
        ),
        "Debian/Ubuntu package (.deb): built-in deb".to_string(),
        format!(
            "Fedora/openSUSE package (.rpm): wsl.exe -d Arch --exec bash -lc {}; export CARGO_TARGET_DIR='~/ccl-target'; bash {script} rpm",
            final_forge::remote::wsl::PATH_PREFIX
        ),
        "Alpine package (.apk): built-in apk".to_string(),
    ];
    assert_eq!(steps, expected);

    let mut runner = FakeRunner {
        log: Vec::new(),
        out_dir: out.clone(),
        fail_windows_build: false,
    };
    let mut lines = Vec::new();
    let outcome = build::execute(&req, &env, &plan, &mut runner, &mut |l| {
        lines.push(l.to_string())
    });
    assert!(
        outcome.failed.is_empty(),
        "{:?}\n{}",
        outcome.failed,
        lines.join("\n")
    );
    assert_eq!(
        outcome.made.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
        [
            Target::Inno,
            Target::Zip,
            Target::Deb,
            Target::Rpm,
            Target::Apk
        ]
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("[Skipped] Windows Installer (.msi, WiX): WiX is missing")),
        "{lines:#?}"
    );
    assert!(lines.iter().any(|l| l == "  working"));

    // The generated files are there for the tools (and for people).
    for f in [
        "windows/todo-app.iss",
        "linux/build-linux.sh",
        "linux/todo-app.spec",
        "linux/APKBUILD",
        "linux/debian/control",
        "linux/debian/copyright",
        "linux/appimage/AppRun",
        "linux/root/usr/share/applications/com.example.todo_app.desktop",
        "linux/root/usr/share/todo-app/readme.md",
    ] {
        assert!(out.join(f).is_file(), "{f}");
    }
    assert!(
        !out.join("linux/root/usr/bin").exists(),
        "the program is added by the Linux build"
    );

    // The built-in .deb: an ar archive whose data has the program.
    let deb = std::fs::read(out.join("todo-app_1.2.0_amd64.deb")).unwrap();
    let mut members = Vec::new();
    let mut at = 8;
    while at + 60 <= deb.len() {
        let name = String::from_utf8_lossy(&deb[at..at + 16])
            .trim()
            .to_string();
        let size: usize = String::from_utf8_lossy(&deb[at + 48..at + 58])
            .trim()
            .parse()
            .unwrap();
        members.push((name, deb[at + 60..at + 60 + size].to_vec()));
        at += 60 + size + size % 2;
    }
    assert_eq!(
        members.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
        ["debian-binary", "control.tar.gz", "data.tar.gz"]
    );
    let names = |gz: &[u8]| -> Vec<String> {
        tar::Archive::new(flate2::read::GzDecoder::new(gz))
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().to_string())
            .collect()
    };
    let data = names(&members[2].1);
    // (The tar crate reads `./usr/bin/x` as `usr/bin/x`.)
    for want in [
        "usr/bin/todo-app",
        "usr/share/doc/todo-app/copyright",
        "usr/share/todo-app/assets/img/logo.png",
    ] {
        assert!(data.iter().any(|n| n == want), "{want} in {data:?}");
    }
    assert!(names(&members[1].1).contains(&"control".to_string()));

    // The .apk: a .PKGINFO segment, then the data, both gzip.
    let apk = std::fs::read(out.join("todo-app-1.2.0-r0.apk")).unwrap();
    let mut gz = flate2::read::MultiGzDecoder::new(apk.as_slice());
    let mut all = Vec::new();
    std::io::Read::read_to_end(&mut gz, &mut all).unwrap();
    let mut entries = Vec::new();
    let mut program = Vec::new();
    for e in tar::Archive::new(all.as_slice()).entries().unwrap() {
        let mut e = e.unwrap();
        let path = e.path().unwrap().to_string_lossy().to_string();
        if path == "usr/bin/todo-app" {
            std::io::Read::read_to_end(&mut e, &mut program).unwrap();
        }
        entries.push(path);
    }
    assert_eq!(entries[0], ".PKGINFO");
    assert_eq!(
        program, b"\x7fELF fake musl program",
        "the .apk carries the Alpine build: {entries:?}"
    );

    // The .zip has the program and its files under the app's folder.
    let zip = zip::ZipArchive::new(
        std::fs::File::open(out.join("todo-app-1.2.0-windows-x64.zip")).unwrap(),
    )
    .unwrap();
    let mut zipped: Vec<String> = zip.file_names().map(|n| n.unwrap().to_string()).collect();
    zipped.sort();
    assert_eq!(
        zipped,
        [
            "Todo App/LICENSE",
            "Todo App/assets/img/logo.png",
            "Todo App/readme.md",
            "Todo App/todo-app.exe"
        ]
    );

    // A failed Windows build skips the Windows outputs, not the Linux ones.
    let mut runner = FakeRunner {
        log: Vec::new(),
        out_dir: out.clone(),
        fail_windows_build: true,
    };
    let _ = std::fs::remove_file(out.join("winbuild/release/todo-app.exe"));
    let outcome = build::execute(&req, &env, &plan, &mut runner, &mut |_| {});
    assert_eq!(
        outcome.failed.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
        [Target::Inno, Target::Zip]
    );
    assert_eq!(
        outcome.made.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
        [Target::Deb, Target::Rpm, Target::Apk]
    );
    assert!(
        !runner
            .log
            .iter()
            .any(|l| l.starts_with("ISCC") || l.starts_with("cmd")),
        "{:?}",
        runner.log
    );
}

#[test]
fn a_missing_gtk_runtime_stops_the_windows_outputs() {
    final_forge::register_languages();
    let dir = rust_project("gtkrt");
    let mut p = settings::project_info(&dir).unwrap();
    p.gtk_on_windows = true;
    let env = fake_environment(&dir);
    let req = Request::new(p, full_settings(), vec![Target::Zip]);
    let errors = build::plan(&req, &env).unwrap_err();
    assert!(errors[0].contains("Fetch GTK Runtime"), "{errors:?}");
    let with = Environment {
        gtk_runtime: Some(dir.join("gtk")),
        ..env.clone()
    };
    assert!(build::plan(&req, &with).is_ok());
    // Only Linux outputs requested: nothing to refuse.
    let linux_only = Request::new(req.project.clone(), full_settings(), vec![Target::Deb]);
    assert!(build::plan(&linux_only, &env).is_ok());
}

#[test]
fn installer_values_cannot_carry_shell_or_path_characters() {
    final_forge::register_languages();
    let dir = rust_project("remote22");
    let p = settings::project_info(&dir).unwrap();
    let fields = |s: &InstallerSettings| -> Vec<String> {
        settings::validate(&p, s)
            .into_iter()
            .filter(|x| x.error)
            .map(|x| format!("{} > {}", x.tab, x.field))
            .collect()
    };
    let with = |f: &dyn Fn(&mut InstallerSettings)| {
        let mut s = full_settings();
        f(&mut s);
        fields(&s)
    };
    assert!(fields(&full_settings()).is_empty());
    for v in ["1.0/../x", "1.0$(id)", "1.0 beta", "1.0`id`", "1.0\\x"] {
        assert!(
            with(&|s| s.version = v.into()).contains(&"General > Version".to_string()),
            "{v}"
        );
    }
    assert!(with(&|s| s.version = "1.2.0-rc.1+build_5~x".into()).is_empty());
    for n in ["Ca$h Flow", "A`b`", "100% App", "Line\nBreak"] {
        assert!(
            with(&|s| s.app_name = n.into()).contains(&"General > Application name".to_string()),
            "{n}"
        );
    }
    assert!(with(&|s| s.executable = "-rf".into()).contains(&"General > Executable".to_string()));
    assert!(with(&|s| s.executable = "a$b".into()).contains(&"General > Executable".to_string()));
    assert!(with(&|s| s.app_id = "../evil".into()).contains(&"Linux > App ID".to_string()));
    assert!(with(&|s| s.app_id = "com.example.app".into()).is_empty());
    assert!(with(&|s| s.publisher = "A\nB".into()).contains(&"General > Publisher".to_string()));
    // A project name without ASCII letters or digits has no package name.
    let mut q = p.clone();
    q.name = "\u{4e2d}\u{6587}".into();
    let errors: Vec<String> = settings::validate(&q, &full_settings())
        .into_iter()
        .filter(|x| x.error)
        .map(|x| format!("{} > {}", x.tab, x.field))
        .collect();
    assert!(
        errors.contains(&"Linux > Package name".to_string()),
        "{errors:?}"
    );
}

#[test]
fn percent_signs_in_the_description_are_literal_in_the_rpm_spec() {
    final_forge::register_languages();
    let dir = rust_project("remote22spec");
    let p = settings::project_info(&dir).unwrap();
    let mut s = full_settings();
    s.description = "Fast.\n%files\n%post-processing runs".into();
    let r = settings::resolve(&p, &s);
    let spec = generate::rpm_spec(&r, &[]);
    assert!(
        spec.contains("%%files") && spec.contains("%%post-processing"),
        "{spec}"
    );
    assert!(!spec.contains("\n%files\n%post-processing"), "{spec}");
    let mut s = full_settings();
    s.publisher = "A\nRequires: evil".into();
    let r = settings::resolve(&p, &s);
    assert!(!generate::rpm_spec(&r, &[]).contains("\nRequires: evil"));
    assert!(!generate::desktop_entry(&r, true).contains("\nRequires"));
}

#[test]
fn a_plan_refuses_settings_with_errors() {
    final_forge::register_languages();
    let dir = rust_project("refuse");
    let p = settings::project_info(&dir).unwrap();
    let s = InstallerSettings {
        version: "next".into(),
        ..Default::default()
    };
    let errors = build::plan(
        &Request::new(p, s, vec![Target::Zip]),
        &fake_environment(&dir),
    )
    .unwrap_err();
    assert!(errors[0].starts_with("General > Version:"), "{errors:?}");
}

#[test]
fn every_target_has_a_key_and_an_output_name() {
    final_forge::register_languages();
    let (r, _, _) = snapshot_input();
    let names: Vec<String> = Target::ALL
        .iter()
        .map(|t| generate::output_name(&r, *t))
        .collect();
    assert_eq!(
        names,
        [
            "todo-app-1.2.0-setup.exe",
            "todo-app-1.2.0-x64.msi",
            "todo-app-1.2.0-windows-x64.zip",
            "todo-app_1.2.0_amd64.deb",
            "todo-app-1.2.0-1.x86_64.rpm",
            "Todo_App-1.2.0-x86_64.AppImage",
            "todo-app-1.2.0-r0.apk"
        ]
    );
    for t in Target::ALL {
        assert_eq!(Target::from_key(t.key()), Some(t));
    }
    assert_eq!(Target::from_key("AppImage"), Some(Target::AppImage));
    assert_eq!(Target::from_key("setup"), Some(Target::Inno));
}

// ---------------------------------------------------------------------------
// The real builds (run by hand: cargo test -p final-forge --test suite deploy -- --ignored)
// ---------------------------------------------------------------------------

/// The scratch folder of the real builds (`RS_DEPLOY_SCRATCH`, else the
/// test target's temporary folder).
fn scratch() -> PathBuf {
    let d = std::env::var_os("RS_DEPLOY_SCRATCH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("deploy-real"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Builds samples/todo's setup with the Inno Setup found, installs it
/// silently into the scratch folder (per user), checks the files and the
/// Start menu shortcut, uninstalls it and checks it is gone.
#[test]
#[ignore = "external"]
fn real_windows_setup_installs_and_uninstalls() {
    final_forge::register_languages();
    if !cfg!(windows) {
        return;
    }
    let dir = Path::new(ccl::SOURCE_DIR).join("samples").join("todo");
    let p = settings::project_info(&dir).unwrap();
    let mut s = settings::load(&dir, "rust").unwrap();
    s.app_name = "CCL Todo Test".into();
    s.publisher = "Final Forge tests".into();
    s.files = vec![ExtraFiles {
        source: "Cargo.toml".into(),
        dest: "doc".into(),
    }];
    s.associations = vec![Association {
        extension: ".ccltodotest".into(),
        description: "CCL Todo test list".into(),
        mime_type: String::new(),
    }];
    let out = scratch().join("out");
    let mut req = Request::new(p, s, vec![Target::Inno, Target::Zip, Target::Msi]);
    req.out_dir = out.clone();
    req.windows_env = std::env::var("CARGO_TARGET_DIR")
        .map(|t| vec![("CARGO_TARGET_DIR".to_string(), t)])
        .unwrap_or_default();
    let env = Environment::detect("");
    let plan = build::plan(&req, &env).unwrap();
    let mut lines = Vec::new();
    let outcome = build::execute(&req, &env, &plan, &mut build::SystemRunner, &mut |l| {
        eprintln!("{l}");
        lines.push(l.to_string());
    });
    assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
    let setup = out.join("ccl-todo-0.1.0-setup.exe");
    eprintln!("setup: {} bytes", std::fs::metadata(&setup).unwrap().len());
    let install = scratch().join("installed");
    let _ = std::fs::remove_dir_all(&install);
    let st = std::process::Command::new(&setup)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CURRENTUSER",
            "/TASKS=desktopicon",
        ])
        .arg(format!("/DIR={}", install.display()))
        .status()
        .unwrap();
    assert!(st.success());
    assert!(
        install.join("ccl-todo.exe").is_file() && install.join("doc").join("Cargo.toml").is_file()
    );
    let start_menu = PathBuf::from(std::env::var("APPDATA").unwrap())
        .join(r"Microsoft\Windows\Start Menu\Programs\CCL Todo Test.lnk");
    assert!(start_menu.is_file(), "{}", start_menu.display());
    let uninstaller = install.join("unins000.exe");
    assert!(uninstaller.is_file());
    let st = std::process::Command::new(&uninstaller)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .status()
        .unwrap();
    assert!(st.success());
    // The uninstaller removes itself a moment later.
    for _ in 0..50 {
        if !install.join("ccl-todo.exe").exists() && !install.join("unins000.exe").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(
        !install.join("ccl-todo.exe").exists() && !start_menu.exists(),
        "uninstalled"
    );
    let key = |k: &str| {
        std::process::Command::new("reg")
            .args(["query", &format!(r"HKCU\Software\Classes\{k}")])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(
        !key(".ccltodotest") && !key("CclTodo.ccltodotest"),
        "the association is gone"
    );

    // The .msi (when WiX is there): per user, quietly, into the scratch folder.
    let msi = out.join("ccl-todo-0.1.0-x64.msi");
    if msi.is_file() {
        eprintln!("msi: {} bytes", std::fs::metadata(&msi).unwrap().len());
        let target = scratch().join("msi-installed");
        let _ = std::fs::remove_dir_all(&target);
        let log = scratch().join("msi.log");
        let st = std::process::Command::new("msiexec")
            .arg("/i")
            .arg(&msi)
            .args(["/qn", "/norestart"])
            .arg(format!("INSTALLFOLDER={}", target.display()))
            .arg("/l*v")
            .arg(&log)
            .status()
            .unwrap();
        assert!(st.success(), "msiexec /i: {st} (log {})", log.display());
        assert!(
            target.join("ccl-todo.exe").is_file()
                && target.join("doc").join("Cargo.toml").is_file(),
            "{}",
            target.display()
        );
        assert!(start_menu.is_file(), "the .msi's Start menu shortcut");
        let st = std::process::Command::new("msiexec")
            .arg("/x")
            .arg(&msi)
            .args(["/qn", "/norestart"])
            .status()
            .unwrap();
        assert!(st.success(), "msiexec /x: {st}");
        assert!(
            !target.join("ccl-todo.exe").exists() && !start_menu.exists(),
            "the .msi uninstalled"
        );
    }
}

/// Builds samples/todo's Linux packages in WSL (`RS_DEPLOY_DISTRO`, else
/// the default distribution).
#[test]
#[ignore = "external"]
fn real_linux_packages_in_wsl() {
    final_forge::register_languages();
    if !cfg!(windows) {
        return;
    }
    let dir = Path::new(ccl::SOURCE_DIR).join("samples").join("todo");
    let p = settings::project_info(&dir).unwrap();
    let mut s = settings::load(&dir, "rust").unwrap();
    s.files = vec![ExtraFiles {
        source: "Cargo.toml".into(),
        dest: "doc".into(),
    }];
    s.associations = vec![Association {
        extension: ".ccltodo".into(),
        description: "CCL Todo list".into(),
        mime_type: String::new(),
    }];
    s.linux.appstream = true;
    let out = scratch().join("out");
    let mut req = Request::new(
        p,
        s,
        vec![Target::Deb, Target::Rpm, Target::AppImage, Target::Apk],
    );
    req.out_dir = out.clone();
    req.linux_env = std::env::var("RS_DEPLOY_LINUX_ENV")
        .unwrap_or_default()
        .split(';')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let env = Environment::detect(&std::env::var("RS_DEPLOY_DISTRO").unwrap_or_default());
    eprintln!("Linux tools: {:?}", env.linux);
    let plan = build::plan(&req, &env).unwrap();
    for d in plan.describe() {
        eprintln!("step: {d}");
    }
    let outcome = build::execute(&req, &env, &plan, &mut build::SystemRunner, &mut |l| {
        eprintln!("{l}")
    });
    for (t, f) in &outcome.made {
        eprintln!(
            "{}: {} ({} bytes)",
            t.key(),
            f.display(),
            std::fs::metadata(f).unwrap().len()
        );
    }
    assert!(
        outcome.failed.is_empty() && plan.unavailable.is_empty(),
        "{:?} {:?}",
        outcome.failed,
        plan.unavailable
    );
}
