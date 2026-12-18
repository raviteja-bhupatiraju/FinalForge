//! Project > Deployment's dialog, headless: the settings shown and read
//! back, the defaults as gray hints, live validation that disables Build,
//! the targets' notes, saving into Cargo.toml, and the assistant's merge.

use std::path::PathBuf;

use ccl::prelude::*;
use final_forge::deploy::build::{Environment, Host, Wsl};
use final_forge::deploy::settings::{self, Arch, ExtraFiles, InstallerSettings, Scope, Target};
use final_forge::deploy::tools;
use final_forge::designer::ide::installer_ui::{self, create_dialog, merge_settings, target_row};

fn project(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_deploy_ui_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"todo-app\"\nversion = \"1.2.0\"\nauthors = [\"Ada\"]\n\n[dependencies]\nccl = { path = \"../..\" }\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    dir
}

/// Windows with Inno Setup, WSL not asked yet.
fn env() -> Environment {
    Environment {
        host: Host::Windows,
        iscc: Some(PathBuf::from(r"C:\Inno\ISCC.exe")),
        wix: None,
        gtk_runtime: None,
        wsl: Some(Wsl {
            exe: PathBuf::from("wsl.exe"),
            distro: String::new(),
        }),
        linux: None,
    }
}

fn text(app: &App, d: &installer_ui::DeploymentDialog, key: &str) -> String {
    app[d.edits.iter().find(|(k, _)| *k == key).unwrap().1]
        .text()
        .to_string()
}

fn set(app: &mut App, d: &installer_ui::DeploymentDialog, key: &str, v: &str) {
    let e = d.edits.iter().find(|(k, _)| *k == key).unwrap().1;
    app[e].set_text(v);
}

#[test]
fn the_deployment_dialog_shows_checks_and_saves_the_settings() {
    let dir = project("dialog");
    let p = settings::project_info(&dir).unwrap();
    let mut s = InstallerSettings {
        publisher: "Example Ltd".into(),
        scope: Scope::Ask,
        architecture: Arch::Arm64,
        files: vec![ExtraFiles {
            source: "src".into(),
            dest: "source".into(),
        }],
        targets: vec![Target::Inno, Target::Deb],
        ..Default::default()
    };
    s.linux.categories = vec!["Office".into(), "Utility".into()];
    let mut app = App::headless();
    let d = create_dialog(&mut app, &p, &s, env());

    // Shown, and read back unchanged.
    assert_eq!(text(&app, &d, "publisher"), "Example Ltd");
    assert_eq!(text(&app, &d, "categories"), "Office;Utility");
    assert_eq!(app[d.files].count(), 1);
    assert_eq!(d.read(&app), s);
    assert!(!d.changed(&app));
    // Empty boxes show their defaults.
    let hint = |app: &App, key: &str| {
        app[d.edits.iter().find(|(k, _)| *k == key).unwrap().1]
            .text_hint
            .clone()
    };
    assert_eq!(
        (
            hint(&app, "app_name"),
            hint(&app, "version"),
            hint(&app, "package_name")
        ),
        (
            "Todo App".to_string(),
            "1.2.0".to_string(),
            "todo-app".to_string()
        )
    );
    // The targets say how they are made here.
    let row = |app: &App, i: usize| app[d.targets].items().get(i).unwrap().to_string();
    assert!(row(&app, 0).ends_with("\u{2014} ready"), "{}", row(&app, 0));
    assert!(row(&app, 1).contains("needs WiX") && row(&app, 2).contains("Final Forge writes it"));
    assert!(app[d.targets].checked(0) && app[d.targets].checked(3) && !app[d.targets].checked(1));

    // A bad version: an error naming the tab and field, Build disabled.
    set(&mut app, &d, "version", "next");
    d.refresh(&mut app);
    assert!(
        app[d.problems].caption().contains("General > Version"),
        "{}",
        app[d.problems].caption()
    );
    assert!(!app[d.build].ctl.enabled() && !app[d.build_all].ctl.enabled());
    set(&mut app, &d, "version", "2.0.0");
    d.refresh(&mut app);
    assert!(
        app[d.build].ctl.enabled() && app[d.build_all].ctl.enabled(),
        "{}",
        app[d.problems].caption()
    );
    assert!(d.changed(&app));

    // Saved into Cargo.toml, the rest of it kept.
    let file = d.save_settings(&mut app).unwrap();
    assert!(file.ends_with("Cargo.toml"));
    let loaded = settings::load(&dir, "rust").unwrap();
    assert_eq!(loaded.version, "2.0.0");
    assert_eq!(loaded, d.read(&app));
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("ccl = { path = \"../..\" }")
    );
    assert!(!d.changed(&app));
    app.destroy(d.form);
}

#[test]
fn target_notes_follow_what_wsl_has() {
    let dir = project("notes");
    let p = settings::project_info(&dir).unwrap();
    let s = InstallerSettings::default();
    let mut e = env();
    assert!(target_row(Target::Deb, &e, &p, &s, true).contains("asking WSL"));
    e.linux = Some(tools::parse_linux_tools(
        "os|arch\ntool|cargo|/usr/bin/cargo\ntool|dpkg-deb|/usr/bin/dpkg-deb\n",
    ));
    assert!(target_row(Target::Deb, &e, &p, &s, false).ends_with("\u{2014} ready"));
    assert!(target_row(Target::Rpm, &e, &p, &s, false).contains("Final Forge writes it"));
    assert!(target_row(Target::AppImage, &e, &p, &s, false).contains("needs appimagetool"));
}

#[test]
fn the_assistant_merges_settings_by_their_toml_keys() {
    let s = InstallerSettings::default();
    let patch = serde_json::json!({ "app-name": "Todo", "targets": ["deb", "app-image"], "linux": { "categories": ["Office"], "depends": { "rpm": ["sqlite"] } }, "desktop_shortcut": true });
    let m = merge_settings(&s, &patch).unwrap();
    assert_eq!(
        (
            m.app_name.as_str(),
            m.targets.clone(),
            m.linux.categories.clone(),
            m.linux.depends.rpm.clone(),
            m.desktop_shortcut
        ),
        (
            "Todo",
            vec![Target::Deb, Target::AppImage],
            vec!["Office".to_string()],
            vec!["sqlite".to_string()],
            true
        )
    );
    // Untouched keys keep their values.
    assert_eq!((m.start_menu, m.linux.section.as_str()), (true, "utils"));
    assert!(merge_settings(&s, &serde_json::json!({ "scope": "everyone" })).is_err());
    assert!(merge_settings(&s, &serde_json::json!(["not", "an", "object"])).is_err());
    assert_eq!(
        merge_settings(&s, &serde_json::json!("{\"version\": \"3.0\"}"))
            .unwrap()
            .version,
        "3.0"
    );
}
