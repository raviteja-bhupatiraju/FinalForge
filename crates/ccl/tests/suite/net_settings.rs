//! N11 typed settings: `AppSettings` over an `observable!` object, saved to
//! INI, JSON and TOML, defaults and reset, version upgrade, binding a
//! control to a setting, `.rfm` streaming.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ccl::binding::{Shared, shared};
use ccl::prelude::*;
use ccl::settings::{AppSettings, SettingsFormat, SettingsScope};

ccl::observable! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct Prefs {
        theme, set_theme: String => Theme: Str;
        font_size, set_font_size: i64 => FontSize: Int;
        zoom, set_zoom: f64 => Zoom: Float;
        dark, set_dark: bool => Dark: Bool;
        recent, set_recent: Vec<String> => Recent: Strings;
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            theme: "Light".into(),
            font_size: 10,
            zoom: 1.0,
            dark: false,
            recent: Vec::new(),
            notifier: Default::default(),
        }
    }
}

fn temp_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl-settings-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join(name);
    let _ = std::fs::remove_file(&p);
    p
}

fn settings(
    app: &mut App,
    form: ComponentId,
    file: &Path,
    format: SettingsFormat,
) -> ccl::component::Handle<AppSettings> {
    let s = app.create::<AppSettings>(Some(form));
    app[s].set_file_name(file.to_string_lossy().into_owned());
    app[s].set_format(format);
    s
}

fn attach(app: &mut App, s: ccl::component::Handle<AppSettings>, prefs: &Shared<Prefs>) {
    app.with_taken_as::<AppSettings, _>(s.id(), |app, st| st.attach(app, prefs.clone()));
}

fn round_trip(format: SettingsFormat, file: &str) -> String {
    let path = temp_file(file);
    {
        let mut app = App::headless();
        let form = app.create_form::<Form>();
        let s = settings(&mut app, form.id(), &path, format);
        let prefs = shared(Prefs::default());
        attach(&mut app, s, &prefs);
        assert!(!path.exists(), "nothing to read, nothing written yet");
        {
            let mut p = prefs.borrow_mut();
            p.set_theme("Dark \"blue\"".into());
            p.set_font_size(14);
            p.set_zoom(1.25);
            p.set_dark(true);
            p.set_recent(vec!["a.txt".into(), "b c.txt".into()]);
        }
        assert!(app[s].is_dirty());
        app.pump(1);
        assert!(!app[s].is_dirty(), "AutoSave wrote it at idle");
        assert!(path.exists());
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let s = settings(&mut app, form.id(), &path, format);
    let prefs = shared(Prefs::default());
    attach(&mut app, s, &prefs);
    let p = prefs.borrow();
    assert_eq!(
        (p.theme(), p.font_size(), p.zoom(), p.dark()),
        ("Dark \"blue\"".to_string(), 14, 1.25, true),
        "{text}"
    );
    assert_eq!(p.recent(), ["a.txt", "b c.txt"]);
    let _ = std::fs::remove_file(&path);
    text
}

#[test]
fn settings_round_trip_in_ini_json_and_toml() {
    let ini = round_trip(SettingsFormat::Ini, "prefs.ini");
    assert!(
        ini.contains("[Settings]") && ini.contains("FontSize=14"),
        "{ini}"
    );
    let json = round_trip(SettingsFormat::Json, "prefs.json");
    assert!(
        json.contains("\"Settings\"") && json.contains("\"FontSize\""),
        "{json}"
    );
    let toml = round_trip(SettingsFormat::Toml, "prefs.toml");
    assert!(
        toml.contains("[Settings]")
            && toml.contains("FontSize = 14")
            && toml.contains("Dark = true"),
        "{toml}"
    );
}

#[test]
fn reset_upgrade_and_change_events() {
    let path = temp_file("upgrade.ini");
    std::fs::write(
        &path,
        "[Settings]\nTheme=Old\nFontSize=9\nSettingsVersion=1\n[Other]\nKeep=yes\n",
    )
    .unwrap();
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let s = settings(&mut app, form.id(), &path, SettingsFormat::Ini);
    app[s].set_version("2");
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = log.clone();
    app[s].on_upgrade.set(
        move |_, sender, a: &mut ccl::settings::SettingsUpgradeArgs| {
            l.borrow_mut().push(format!("upgrade {}->{}", a.from, a.to));
            // A migration: the old default font was smaller.
            let st = sender.downcast_mut::<AppSettings>().unwrap();
            let prefs = st.object::<Prefs>().unwrap();
            let f = prefs.borrow().font_size();
            prefs.borrow_mut().set_font_size(f + 2);
        },
    );
    let l = log.clone();
    app[s]
        .on_setting_changed
        .set(move |_, _, a: &mut ccl::settings::SettingChangedArgs| {
            l.borrow_mut().push(format!("changed {}", a.name))
        });
    let prefs = shared(Prefs::default());
    attach(&mut app, s, &prefs);
    assert_eq!(prefs.borrow().theme(), "Old");
    assert_eq!(prefs.borrow().font_size(), 11);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("SettingsVersion=2")
            && text.contains("FontSize=11")
            && text.contains("Keep=yes"),
        "saved with the new version, other sections kept: {text}"
    );
    app.pump(1);
    assert_eq!(*log.borrow(), ["upgrade 1->2", "changed FontSize"]);

    // Reset: the values the object had when attached.
    app.with_taken_as::<AppSettings, _>(s.id(), |app, st| st.reset(app));
    assert_eq!(prefs.borrow().theme(), "Light");
    app.pump(1);
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("Theme=Light")
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn file_location_follows_scope() {
    let mut s = AppSettings::default();
    s.set_app_name("CclSettingsDemo");
    s.set_file_name("demo.ini");
    let user = s.file_path();
    assert!(
        user.ends_with(std::path::Path::new("CclSettingsDemo").join("demo.ini")),
        "{user:?}"
    );
    s.set_scope(SettingsScope::Portable);
    let exe_dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    assert_eq!(s.file_path(), exe_dir.join("demo.ini"));
    s.set_file_name(String::new());
    s.set_format(SettingsFormat::Json);
    assert_eq!(s.file_path().extension().unwrap(), "json");
}

#[test]
fn controls_bind_to_settings_and_the_component_streams() {
    let path = temp_file("bound.json");
    let text = format!(
        "object Form1: Form\n  object Edit1: Edit\n  end\n  object AppSettings1: AppSettings\n    FileName = '{}'\n    Format = sfJson\n    Section = 'Prefs'\n    Version = '3'\n    AutoLoad = False\n  end\n  object Binding1: Binding\n    Source = AppSettings1\n    SourcePath = 'Theme'\n    Target = Edit1\n    TargetProperty = 'Text'\n    UpdateSourceTrigger = ustPropertyChanged\n  end\nend\n",
        path.to_string_lossy().replace('\'', "''")
    );
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let report = ccl::rfm::load_into(&mut app, form, &text).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let s = app.find::<AppSettings>(form.id(), "AppSettings1").unwrap();
    let edit = app.find::<Edit>(form.id(), "Edit1").unwrap();
    assert_eq!(app[s].format(), SettingsFormat::Json);
    assert!(!app[s].auto_load());

    let prefs = shared(Prefs::default());
    attach(&mut app, s, &prefs);
    app.show_form(form);
    app.pump(2);
    assert_eq!(
        app[edit].text(),
        "Light",
        "the setting shows in the bound edit"
    );
    // The component exposes the object's properties (not streamed).
    assert_eq!(app[s].get_prop("FontSize"), Some(Value::Int(10)));

    // Typing in the edit changes the setting, which is saved.
    app[edit].set_text("Solarized");
    app.pump(3);
    assert_eq!(prefs.borrow().theme(), "Solarized");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(
        saved.contains("Solarized") && saved.contains("\"SettingsVersion\""),
        "{saved}"
    );
    // And code changes show in the edit.
    prefs.borrow_mut().set_theme("Nord".into());
    app.pump(2);
    assert_eq!(app[edit].text(), "Nord");

    let out = ccl::rfm::write(&app, form.id());
    assert!(
        out.contains("Format = sfJson")
            && out.contains("Version = '3'")
            && out.contains("AutoLoad = False"),
        "{out}"
    );
    assert!(
        !out.contains("FontSize") && !out.contains("Theme ="),
        "the object's values are not streamed: {out}"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn save_replaces_a_corrupt_json_file() {
    // CCLCORE-11: a file that does not parse is kept as `.corrupt`, the save goes on.
    let path = temp_file("corrupt.json");
    std::fs::write(&path, "{\"Settings\": {").unwrap();
    let prefs = Prefs::default();
    ccl::settings::write_file(&path, SettingsFormat::Json, "Settings", "1", &prefs).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("Light"));
    let mut bad = path.as_os_str().to_owned();
    bad.push(".corrupt");
    assert_eq!(std::fs::read_to_string(&bad).unwrap(), "{\"Settings\": {");
    let dir = path.parent().unwrap();
    let leftovers = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(leftovers, 0);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&bad);
}

// Ticket CCLCORE-04.
#[test]
fn terminate_saves_dirty_settings() {
    let path = temp_file("terminate.ini");
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let s = settings(&mut app, form.id(), &path, SettingsFormat::Ini);
    let prefs = shared(Prefs::default());
    attach(&mut app, s, &prefs);
    prefs.borrow_mut().set_font_size(21);
    assert!(app[s].is_dirty());
    app.terminate();
    app.run();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("FontSize=21"), "{text}");
    let _ = std::fs::remove_file(&path);
}
