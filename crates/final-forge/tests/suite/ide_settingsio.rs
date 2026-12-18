//! Whole-settings export, import and profiles (`features/settingsio.rs`): export then import
//! into a fresh settings folder gives the same effective settings, nothing machine-bound or secret
//! is in the file, the preview lists exactly the changed keys, a canceled or damaged import changes
//! nothing, profiles keep named bundles.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::settingsio::Preview;
use final_forge::designer::ide::features::settingsio::bundle::{self, Bundle};

/// An IDE whose settings live in a new folder.
fn ide_in(tag: &str) -> (App, Handle<Ide>, PathBuf) {
    let base = std::env::temp_dir().join(format!("ff_sio_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // Packages off: otherwise the IDE starts cargo builds of the data and default packages
    // into `<base>/packages`, which may still be writing there when the test removes `base`
    // (Directory not empty under load).
    let off = "data_package=off\npython_package=off\nnet_package=off\ncharts_package=off\n";
    std::fs::write(base.join("settings.txt"), off).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    let file = base.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, file));
    app.show_form(ide);
    app.sync();
    (app, ide, base)
}

fn set(app: &mut App, ide: Handle<Ide>, k: &str, v: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_feature_setting(app, k, v));
}

fn settings_text(base: &Path) -> String {
    std::fs::read_to_string(base.join("settings.txt")).unwrap_or_default()
}

fn export(app: &mut App, ide: Handle<Ide>, to: &Path) -> usize {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.sio_export(app, to))
        .unwrap()
        .expect("export")
}

fn preview(app: &mut App, ide: Handle<Ide>, from: &Path) -> Result<Preview, String> {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.sio_preview(app, from))
        .unwrap()
}

fn apply(app: &mut App, ide: Handle<Ide>, p: &Preview) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.sio_apply(app, p))
        .unwrap()
        .expect("apply");
}

#[test]
fn export_then_import_into_a_fresh_folder_gives_the_same_settings_without_secrets() {
    let (mut a, ia, base_a) = ide_in("a1");
    set(&mut a, ia, "editor.hot_exit", "false");
    set(&mut a, ia, "debug.skip_library_frames", "false");
    set(&mut a, ia, "assistant.api_key", "sk-very-secret");
    set(&mut a, ia, "db.password", "hunter2");
    set(&mut a, ia, "python.toolchain", "/usr/bin/python3");
    set(&mut a, ia, "trust.folder.abc", "/home/me/work");
    std::fs::create_dir_all(base_a.join("keymaps")).unwrap();
    std::fs::write(base_a.join("keymaps/mine.txt"), "name=Mine\n").unwrap();
    std::fs::create_dir_all(base_a.join("themes")).unwrap();
    std::fs::write(base_a.join("themes/night.json"), "{\"name\":\"night\"}").unwrap();
    let bundle_file = base_a.join("out").join("all.ffsettings");
    assert!(export(&mut a, ia, &bundle_file) >= 3);

    let text = std::fs::read_to_string(&bundle_file).unwrap();
    for banned in [
        "sk-very-secret",
        "hunter2",
        "/usr/bin/python3",
        "/home/me/work",
        "api_key",
        "recent=",
    ] {
        assert!(!text.contains(banned), "the file must not hold {banned}");
    }

    let (mut b, ib, base_b) = ide_in("b1");
    let p = preview(&mut b, ib, &bundle_file).unwrap();
    assert!(!p.is_empty());
    let summary = p.summary();
    assert!(
        summary.contains("Skip library and std frames when stepping into")
            && !summary.contains("debug.skip_library_frames"),
        "the preview names a setting by its label: {summary}"
    );
    apply(&mut b, ib, &p);
    assert_eq!(
        bundle::portable_map(&settings_text(&base_a)),
        bundle::portable_map(&settings_text(&base_b)),
        "identical effective settings"
    );
    assert_eq!(b[ib].feature_setting("editor.hot_exit"), Some("false"));
    assert_eq!(b[ib].feature_setting("assistant.api_key"), None);
    assert_eq!(
        std::fs::read_to_string(base_b.join("keymaps/mine.txt")).unwrap(),
        "name=Mine\n"
    );
    assert!(base_b.join("themes/night.json").is_file());
    // Importing the same file again changes nothing.
    assert!(preview(&mut b, ib, &bundle_file).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&base_a);
    let _ = std::fs::remove_dir_all(&base_b);
}

#[test]
fn the_preview_lists_exactly_the_changed_keys_and_cancel_changes_nothing() {
    let (mut a, ia, base_a) = ide_in("a2");
    set(&mut a, ia, "editor.hot_exit", "false");
    set(&mut a, ia, "only_in_file", "1");
    let f = base_a.join("x.ffsettings");
    export(&mut a, ia, &f);

    let (mut b, ib, base_b) = ide_in("b2");
    set(&mut b, ib, "editor.hot_exit", "true");
    set(&mut b, ib, "only_here", "2");
    let before = settings_text(&base_b);
    let p = preview(&mut b, ib, &f).unwrap();
    let keys: Vec<&str> = p.changes.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "feature.editor.hot_exit",
            "feature.only_here",
            "feature.only_in_file"
        ],
        "{keys:?}"
    );
    let hot = &p.changes[0];
    assert_eq!(
        (hot.old.as_deref(), hot.new.as_deref()),
        (Some("true"), Some("false"))
    );
    assert_eq!(p.changes[1].new, None, "a key the file lacks is removed");
    // Canceling is not applying: the file and the live settings are as they were.
    drop(p);
    assert_eq!(settings_text(&base_b), before);
    assert_eq!(b[ib].feature_setting("editor.hot_exit"), Some("true"));
    let _ = std::fs::remove_dir_all(&base_a);
    let _ = std::fs::remove_dir_all(&base_b);
}

#[test]
fn a_damaged_file_is_refused_and_the_settings_stay() {
    let (mut a, ia, base_a) = ide_in("a3");
    set(&mut a, ia, "editor.hot_exit", "false");
    let f = base_a.join("x.ffsettings");
    export(&mut a, ia, &f);
    let good = std::fs::read_to_string(&f).unwrap();

    let (mut b, ib, base_b) = ide_in("b3");
    set(&mut b, ib, "editor.hot_exit", "true");
    let before = settings_text(&base_b);
    for (name, bad) in [
        ("truncated", good[..good.len() / 2].to_string()),
        ("edited", good.replace("false", "true ")),
        ("garbage", "hello\n".to_string()),
    ] {
        let bad_file = base_b.join(format!("{name}.ffsettings"));
        std::fs::write(&bad_file, bad).unwrap();
        let e = preview(&mut b, ib, &bad_file).expect_err(name);
        assert!(e.contains("not a usable settings file"), "{name}: {e}");
    }
    assert!(preview(&mut b, ib, &base_b.join("missing.ffsettings")).is_err());
    assert_eq!(settings_text(&base_b), before);
    assert_eq!(b[ib].feature_setting("editor.hot_exit"), Some("true"));
    let _ = std::fs::remove_dir_all(&base_a);
    let _ = std::fs::remove_dir_all(&base_b);
}

#[test]
fn an_import_never_turns_trust_off_or_brings_paths_and_secrets() {
    let (mut b, ib, base_b) = ide_in("b4");
    let mut evil = Bundle::default();
    evil.files.insert(
        bundle::SETTINGS.into(),
        "feature.security.workspace_trust.enabled=false\nfeature.trust.folder.x=/\nfeature.assistant.api_key=stolen\nfeature.python.toolchain=/tmp/evil\nfeature.editor.hot_exit=false\n".into(),
    );
    let f = base_b.join("evil.ffsettings");
    std::fs::write(&f, evil.encode()).unwrap();
    let p = preview(&mut b, ib, &f).unwrap();
    // What the file sets: only the portable key (the others the file lacks go back to defaults).
    let set: Vec<&str> = p
        .changes
        .iter()
        .filter(|c| c.new.is_some())
        .map(|c| c.key.as_str())
        .collect();
    assert_eq!(set, ["feature.editor.hot_exit"], "{set:?}");
    apply(&mut b, ib, &p);
    assert_eq!(
        b[ib].feature_setting("security.workspace_trust.enabled"),
        None
    );
    assert_eq!(b[ib].feature_setting("trust.folder.x"), None);
    assert_eq!(b[ib].feature_setting("python.toolchain"), None);
    let _ = std::fs::remove_dir_all(&base_b);
}

#[test]
fn profiles_keep_named_bundles_and_switching_restores_them() {
    let (mut a, ia, base) = ide_in("p1");
    let call = |a: &mut App, f: &dyn Fn(&mut Ide, &mut App) -> Result<(), String>| {
        a.with_taken_as::<Ide, _>(ia, |app, i| f(i, app)).unwrap()
    };
    set(&mut a, ia, "editor.hot_exit", "false");
    call(&mut a, &|i, app| i.sio_save_profile(app, "Work")).unwrap();
    assert_eq!(a[ia].sio_profiles(), ["Work"]);
    assert_eq!(a[ia].sio_active_profile().as_deref(), Some("Work"));

    set(&mut a, ia, "editor.hot_exit", "true");
    call(&mut a, &|i, app| i.sio_save_profile(app, "Home")).unwrap();
    assert_eq!(a[ia].sio_profiles(), ["Home", "Work"]);

    // Work was saved with hot_exit=false; switching restores it.
    call(&mut a, &|i, app| i.sio_switch_profile(app, "Work")).unwrap();
    assert_eq!(a[ia].feature_setting("editor.hot_exit"), Some("false"));
    assert_eq!(a[ia].sio_active_profile().as_deref(), Some("Work"));
    call(&mut a, &|i, app| i.sio_switch_profile(app, "Home")).unwrap();
    assert_eq!(a[ia].feature_setting("editor.hot_exit"), Some("true"));

    // The active profile's name is this machine's: it is not in an export.
    let f = base.join("e.ffsettings");
    export(&mut a, ia, &f);
    assert!(
        !std::fs::read_to_string(&f)
            .unwrap()
            .contains("settings.profile")
    );

    assert!(call(&mut a, &|i, app| i.sio_switch_profile(app, "Nope")).is_err());
    assert!(call(&mut a, &|i, app| i.sio_save_profile(app, "   ")).is_err());
    call(&mut a, &|i, app| i.sio_delete_profile(app, "Home")).unwrap();
    assert_eq!(a[ia].sio_profiles(), ["Work"]);
    assert_eq!(a[ia].sio_active_profile(), None);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn later_import_target_failure_restores_replaced_and_new_files() {
    let (mut app, ide, base) = ide_in("rollback");
    set(&mut app, ide, "editor.hot_exit", "true");
    std::fs::create_dir_all(base.join("keymaps/z-blocked.txt")).unwrap();
    std::fs::write(base.join("keymaps/z-blocked.txt/keep"), "keep").unwrap();
    std::fs::write(base.join("keymaps/a-existing.txt"), "original").unwrap();
    let mut bundle = Bundle::default();
    bundle.files.insert(
        bundle::SETTINGS.into(),
        "feature.editor.hot_exit=false\n".into(),
    );
    for name in ["a-existing.txt", "b-new.txt", "z-blocked.txt"] {
        bundle
            .files
            .insert(format!("keymaps/{name}"), "replacement".into());
    }
    let source = base.join("import.ffsettings");
    std::fs::write(&source, bundle.encode()).unwrap();
    let p = preview(&mut app, ide, &source).unwrap();
    let before = settings_text(&base);

    let result = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.sio_apply(app, &p))
        .unwrap();

    assert!(result.is_err(), "directory target must fail");
    assert_eq!(
        std::fs::read_to_string(base.join("keymaps/a-existing.txt")).unwrap(),
        "original"
    );
    assert!(!base.join("keymaps/b-new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(base.join("keymaps/z-blocked.txt/keep")).unwrap(),
        "keep"
    );
    assert_eq!(settings_text(&base), before);
    assert_eq!(app[ide].feature_setting("editor.hot_exit"), Some("true"));
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn import_preserves_unrelated_staging_name_files() {
    let (mut app, ide, base) = ide_in("staging_collision");
    std::fs::create_dir_all(base.join("keymaps")).unwrap();
    std::fs::write(base.join("keymaps/mine.txt.import-tmp"), "user data").unwrap();
    let mut bundle = Bundle::default();
    bundle.files.insert(bundle::SETTINGS.into(), String::new());
    bundle
        .files
        .insert("keymaps/mine.txt".into(), "imported".into());
    let source = base.join("import.ffsettings");
    std::fs::write(&source, bundle.encode()).unwrap();
    let p = preview(&mut app, ide, &source).unwrap();

    apply(&mut app, ide, &p);

    assert_eq!(
        std::fs::read_to_string(base.join("keymaps/mine.txt.import-tmp")).unwrap(),
        "user data"
    );
    assert_eq!(
        std::fs::read_to_string(base.join("keymaps/mine.txt")).unwrap(),
        "imported"
    );
    std::fs::remove_dir_all(base).unwrap();
}

/// A profile with another theme: switching applies its theme (the window, not only the setting)
/// and the profile list marks the profile switched to as the active one.
#[test]
fn switching_to_a_profile_with_another_theme_applies_it_and_marks_it_active() {
    use ccl::styles::StyleManager;
    use final_forge::designer::ide::features::theme;
    final_forge::register_languages();
    let (mut a, ia, base) = ide_in("p_theme");
    let call = |a: &mut App, f: &dyn Fn(&mut Ide, &mut App) -> Result<(), String>| {
        a.with_taken_as::<Ide, _>(ia, |app, i| f(i, app)).unwrap()
    };
    let exec = |a: &mut App, what: &str| {
        let cmd = format!("exec {what}");
        a.with_taken_as::<Ide, _>(ia, |app, i| i.command(app, &cmd));
        a.sync();
    };
    exec(&mut a, "Theme: Light");
    call(&mut a, &|i, app| i.sio_save_profile(app, "Day")).unwrap();
    exec(&mut a, "Theme: Dark");
    call(&mut a, &|i, app| i.sio_save_profile(app, "Night")).unwrap();
    assert!(StyleManager::is_dark());

    call(&mut a, &|i, app| i.sio_switch_profile(app, "Day")).unwrap();
    a.sync();
    assert_eq!(a[ia].feature_setting(theme::SETTING), Some("light"));
    assert!(
        !StyleManager::is_dark(),
        "Day is light: the window must be too"
    );
    assert_eq!(a.active_style_name(), ccl::styles::NATIVE);
    assert_eq!(a[ia].sio_active_profile().as_deref(), Some("Day"));
    assert_eq!(
        a[ia].sio_profile_rows(),
        ["Day    (active)", "Night"],
        "the Switch Profile list marks Day"
    );

    call(&mut a, &|i, app| i.sio_switch_profile(app, "Night")).unwrap();
    a.sync();
    assert!(StyleManager::is_dark(), "Night is dark");
    assert_eq!(a.active_style_name(), theme::dark_style());
    assert_eq!(a[ia].sio_profile_rows(), ["Day", "Night    (active)"]);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_end_of_the_session_runs_the_exit_sequence_as_closing_the_window_does() {
    // SIGTERM and SIGHUP (Unix) and WM_ENDSESSION (Windows) arrive as the end of the session:
    // the IDE must save its layout and tell its features (a dev container stops) before it ends.
    final_forge::register_languages();
    let (mut a, _ia, base) = ide_in("p_endsession");
    let before = settings_text(&base);
    assert!(!before.contains("layout."), "nothing saved yet: {before}");
    a.handle_input(ccl::widgetset::InputEvent::EndSession);
    assert!(a.terminated());
    let after = settings_text(&base);
    let _ = std::fs::remove_dir_all(&base);
    assert!(
        after.contains("layout."),
        "the exit sequence saved the layout: {after}"
    );
}
