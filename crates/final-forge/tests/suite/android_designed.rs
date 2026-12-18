//! The Material controls in the Form Designer, the device preview, and the designed forms of the Android templates
//! (Android App, Android List App, Android Gallery).
//!
//! `regenerate_gallery_sample` (ignored) writes the units of `samples/android/gallery/forms` from the forms there:
//! `cargo test -p final-forge --test suite regenerate_gallery_sample -- --ignored`.

use std::path::{Path, PathBuf};

use crate::support_designer::design_in;
use ccl::prelude::*;
use final_forge::designer::android_forms::{self, FormSpec};
use final_forge::designer::device;
use final_forge::designer::templates::{self, Template};
use final_forge::designer::{DesignSurface, inspector};

const MD_CLASSES: [&str; 15] = [
    "MdButton",
    "MdFab",
    "MdSwitch",
    "MdCheck",
    "MdRadio",
    "MdSlider",
    "MdProgress",
    "MdTextField",
    "MdCard",
    "MdListTile",
    "MdAppBar",
    "MdNavBar",
    "MdSegmented",
    "MdText",
    "MdDivider",
];

fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("CCL_TEMPLATES_DIR").map_or_else(
        || std::env::temp_dir().join(format!("ff-android-designed-{}", std::process::id())),
        PathBuf::from,
    );
    let dir = base.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A host form with an embedded design root and an attached surface.
fn setup() -> (App, ComponentId, ComponentId, Handle<DesignSurface>) {
    final_forge::register_languages();
    design_in(App::headless(), (600, 900), (20, 30, 400, 600))
}

fn set(app: &mut App, surface: Handle<DesignSurface>, id: ComponentId, prop: &str, v: Value) {
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_property_value(app, id, prop, v))
        .unwrap()
        .unwrap_or_else(|e| panic!("{prop}: {e}"));
}

fn text(s: &str) -> Value {
    Value::Str(s.into())
}
fn ident(s: &str) -> Value {
    Value::Ident(s.into())
}

/// What each class gets set, in the Object Inspector's terms.
fn properties(class: &str) -> Vec<(&'static str, Value)> {
    match class {
        "MdButton" => vec![
            ("Caption", text("Go")),
            ("Kind", ident("mbkTonal")),
            ("IconName", text("plus")),
        ],
        "MdFab" => vec![
            ("IconName", text("pencil")),
            ("Extended", Value::Bool(true)),
            ("Caption", text("Compose")),
        ],
        "MdSwitch" => vec![("Caption", text("Wi-Fi")), ("On", Value::Bool(true))],
        "MdCheck" | "MdRadio" => vec![("Caption", text("Option")), ("Checked", Value::Bool(true))],
        "MdSlider" => vec![
            ("Min", Value::Float(0.0)),
            ("Max", Value::Float(10.0)),
            ("Value", Value::Float(4.0)),
        ],
        "MdProgress" => vec![("Kind", ident("mpkCircular")), ("Value", Value::Float(0.5))],
        "MdTextField" => vec![
            ("Label", text("Name")),
            ("Supporting", text("As on your ID")),
            ("LeadingIcon", text("user")),
        ],
        "MdCard" => vec![("Kind", ident("mckFilled"))],
        "MdListTile" => vec![
            ("Caption", text("Ada")),
            ("Subtitle", text("Mathematician")),
            ("Leading", text("AL")),
            ("Trailing", text("1 h")),
            ("Selected", Value::Bool(true)),
        ],
        "MdAppBar" => vec![
            ("Caption", text("Title")),
            ("NavIcon", text("menu")),
            ("Actions", text("search|moon")),
        ],
        "MdNavBar" => vec![
            ("Items", text("house:Home|search:Search")),
            ("Rail", Value::Bool(false)),
        ],
        "MdSegmented" => vec![("Items", text("A|B|C")), ("Selected", Value::Int(1))],
        "MdText" => vec![
            ("Caption", text("Hello")),
            ("Role", ident("mtrTitle")),
            ("Secondary", Value::Bool(true)),
        ],
        _ => vec![],
    }
}

#[test]
fn the_palette_has_a_material_page_with_every_class() {
    final_forge::register_languages();
    let page = final_forge::designer::palette::standard_categories()
        .into_iter()
        .find(|c| c.name == "Material")
        .expect("the Material page");
    assert_eq!(page.classes, MD_CLASSES);
    for c in MD_CLASSES {
        assert!(final_forge::designer::palette::class_tip(c, "Material").starts_with(c));
    }
    let app = App::headless();
    for c in MD_CLASSES {
        assert!(
            app.classes.contains(c),
            "{c} is registered in the design library"
        );
        assert!(
            final_forge::designer::codegen::features_for_form(&format!("object X: {c}\nend\n"))
                .contains(&"material"),
            "{c} needs the material feature"
        );
    }
    assert_eq!(
        final_forge::designer::palette::default_event("MdNavBar"),
        Some("OnSelect")
    );
}

#[test]
fn every_material_control_drops_saves_and_loads_again() {
    let (mut app, host, root, surface) = setup();
    let o = final_forge::designer::design_origin(app.metrics());
    let mut ids = Vec::new();
    for (i, class) in MD_CLASSES.iter().enumerate() {
        app.get_mut::<DesignSurface>(surface)
            .unwrap()
            .designer
            .pending_class = Some((*class).into());
        app.click_at(host, Point::new(o.x + 24, o.y + 8 + 36 * i as i32));
        let id = app
            .registry
            .owned_by(root)
            .into_iter()
            .find(|id| app.get_dyn(*id).is_some_and(|c| c.class_name() == *class))
            .unwrap_or_else(|| panic!("{class} was not created"));
        ids.push((*class, id));
        for (p, v) in properties(class) {
            set(&mut app, surface, id, p, v);
        }
    }
    let dir = scratch("md-drop");
    let file = dir.join("form1.rfm");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.save_to_file(app, &file.to_string_lossy())
    })
    .unwrap()
    .unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    for class in MD_CLASSES {
        assert!(
            saved.contains(&format!(": {class}\n")),
            "{class} is in the file:\n{saved}"
        );
    }
    assert!(
        saved.contains("Kind = mbkTonal")
            && saved.contains("IconName = 'plus'")
            && saved.contains("Items = 'house:Home|search:Search'"),
        "{saved}"
    );
    // A fresh application loads it: no warning, same values.
    let mut fresh = App::headless();
    let report = ccl::rfm::load(&mut fresh, &saved).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let froot = report.root.unwrap();
    assert_eq!(fresh.registry.owned_by(froot).len(), MD_CLASSES.len());
    // And the designer takes it back, with the properties.
    let r = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.load_from_file(app, &file.to_string_lossy())
        })
        .unwrap()
        .unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    for (class, _) in ids {
        let id = app
            .registry
            .owned_by(root)
            .into_iter()
            .find(|id| app.get_dyn(*id).is_some_and(|c| c.class_name() == class))
            .unwrap_or_else(|| panic!("{class} was lost"));
        for (p, v) in properties(class) {
            let got = app
                .get_dyn(id)
                .unwrap()
                .get_prop(p)
                .unwrap_or_else(|| panic!("{class}.{p}"));
            let same = match (&got, &v) {
                (Value::Float(a), Value::Float(b)) => (a - b).abs() < 1e-6,
                (Value::Ident(a), Value::Ident(b)) => a.eq_ignore_ascii_case(b),
                (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => {
                    (*a as f64 - b).abs() < 1e-6
                }
                _ => got == v,
            };
            assert!(same, "{class}.{p}: {got:?} != {v:?}");
        }
    }
}

#[test]
fn the_inspector_shows_material_properties_with_choices() {
    let (mut app, host, root, surface) = setup();
    let o = final_forge::designer::design_origin(app.metrics());
    for (i, class) in [
        "MdButton",
        "MdText",
        "MdCard",
        "MdProgress",
        "MdNavBar",
        "MdAppBar",
    ]
    .iter()
    .enumerate()
    {
        app.get_mut::<DesignSurface>(surface)
            .unwrap()
            .designer
            .pending_class = Some((*class).into());
        app.click_at(host, Point::new(o.x + 24, o.y + 8 + 60 * i as i32));
    }
    let find = |app: &App, class: &str| {
        app.registry
            .owned_by(root)
            .into_iter()
            .find(|id| app.get_dyn(*id).is_some_and(|c| c.class_name() == class))
            .unwrap()
    };
    // The enums list their choices.
    for (class, prop, choice) in [
        ("MdButton", "Kind", "mbkOutlined"),
        ("MdText", "Role", "mtrBody"),
        ("MdCard", "Kind", "mckElevated"),
        ("MdProgress", "Kind", "mpkCircular"),
    ] {
        let id = find(&app, class);
        let rows = inspector::rows(&app, id, false);
        assert!(rows.iter().any(|r| r.name == prop), "{class} shows {prop}");
        let values = app
            .get_dyn(id)
            .unwrap()
            .enum_values(prop)
            .unwrap_or_else(|| panic!("{class}.{prop} has no choices"));
        assert!(values.contains(&choice), "{class}.{prop}: {values:?}");
    }
    // The string properties that hold an icon, a list or an action list are there.
    for (class, props) in [
        ("MdButton", &["IconName"][..]),
        ("MdNavBar", &["Items", "Rail"]),
        ("MdAppBar", &["Actions", "NavIcon"]),
    ] {
        let rows = inspector::rows(&app, find(&app, class), false);
        for p in props {
            assert!(rows.iter().any(|r| r.name == *p), "{class} shows {p}");
        }
    }
    // Their events are published (the handler takes the number of the destination).
    for (class, event) in [
        ("MdNavBar", "OnSelect"),
        ("MdAppBar", "OnAction"),
        ("MdButton", "OnClick"),
    ] {
        let rows = inspector::rows(&app, find(&app, class), true);
        assert!(
            rows.iter().any(|r| r.name == event),
            "{class} publishes {event}"
        );
    }
    assert_eq!(
        final_forge::designer::codegen::event_args_type_for(&app, "MdNavBar", "OnSelect"),
        "usize"
    );
}

#[test]
fn preview_as_a_device_sizes_the_form_and_gives_it_back() {
    let (mut app, _host, root, surface) = setup();
    let client = |app: &App| {
        let c = app.control(root).unwrap();
        (c.client_width(), c.client_height())
    };
    let desktop = client(&app);
    let phone = device::find("phone-portrait").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_device(app, Some(phone)))
        .unwrap()
        .unwrap();
    assert_eq!(client(&app), (411, 891));
    assert_eq!(
        app.get::<DesignSurface>(surface).unwrap().designer.device,
        Some(phone)
    );
    for key in ["phone-landscape", "tablet", "small-phone"] {
        let d = device::find(key).unwrap();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_device(app, Some(d)))
            .unwrap()
            .unwrap();
        assert_eq!(client(&app), (d.width, d.height), "{key}");
    }
    // The safe-area guides are drawn over the form while a device is shown.
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .device
            .is_some()
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_device(app, None))
        .unwrap()
        .unwrap();
    assert_eq!(client(&app), desktop, "the desktop size comes back");
    // Light and Dark for the design surface: the form's Material style.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_dark_preview(app, true))
        .unwrap()
        .unwrap();
    assert_eq!(
        app.control(root).unwrap().ctl().style_name(),
        "Material Dark"
    );
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .is_dark_preview(&app)
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_dark_preview(app, false))
        .unwrap()
        .unwrap();
    assert_eq!(
        app.control(root).unwrap().ctl().style_name(),
        "Material Light"
    );
}

#[test]
fn the_preview_choice_is_kept_per_form_in_the_project() {
    let dir = scratch("preview-prefs");
    let prefs = device::Prefs {
        device: "tablet".into(),
        desktop: Some((640, 480)),
    };
    device::save_prefs(&dir, "forms/Shell.rfm", &prefs).unwrap();
    assert_eq!(device::load_prefs(&dir, "forms/Shell.rfm"), prefs);
    assert_eq!(
        device::load_prefs(&dir, "forms/Material.rfm"),
        device::Prefs::default()
    );
}

// ---- the templates ------------------------------------------------------------------------------------------------

fn make(t: Template, name: &str) -> PathBuf {
    final_forge::register_languages();
    let dir = scratch(&format!("{}-{name}", t.key())).join(name);
    templates::create(t, &dir).unwrap();
    dir
}

/// Loads every form of `dir/forms` into a headless application; warnings other than a handler not being registered
/// (this application has none) fail.
fn load_forms(dir: &Path) -> Vec<String> {
    let mut stems = Vec::new();
    for e in std::fs::read_dir(dir.join("forms")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rfm") {
            let text = std::fs::read_to_string(&p).unwrap();
            let mut app = App::headless();
            let r =
                ccl::rfm::load(&mut app, &text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let bad: Vec<_> = r
                .warnings
                .iter()
                .filter(|w| !w.contains("is not registered"))
                .collect();
            assert!(bad.is_empty(), "{}: {bad:?}", p.display());
            stems.push(p.file_stem().unwrap().to_string_lossy().to_string());
        }
    }
    stems.sort();
    stems
}

#[test]
fn android_templates_make_designed_forms_with_units() {
    for (t, handlers) in [
        (
            Template::AndroidBlank,
            vec![
                "tap_button_click",
                "nav_bar_select",
                "app_bar_action",
                "size_slider_change",
            ],
        ),
        (
            Template::AndroidList,
            vec!["add_fab_click", "contact_click", "app_bar_action"],
        ),
    ] {
        let dir = make(t, "my-phone-app");
        assert_eq!(load_forms(&dir), ["MainForm"], "{t:?}");
        let rfm = std::fs::read_to_string(dir.join("forms/MainForm.rfm")).unwrap();
        assert!(
            rfm.contains("StyleName = 'Material Light'")
                && rfm.contains(": MdAppBar")
                && rfm.contains(": MdNavBar"),
            "{t:?}:\n{rfm}"
        );
        let unit = std::fs::read_to_string(dir.join("forms/MainForm.rs")).unwrap();
        assert!(
            unit.contains("ccl::form!")
                && unit.contains("in \"MainForm.rfm\"")
                && unit.contains("#[ccl::handlers]"),
            "{t:?}:\n{unit}"
        );
        for h in handlers {
            assert!(unit.contains(&format!("fn {h}(")), "{t:?}: {h}\n{unit}");
        }
        // The form's fields are typed with the Material classes.
        assert!(unit.contains("ccl::material::MdAppBar"), "{unit}");
        let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(
            cargo.contains("\"material\"")
                && cargo.contains("\"skia\"")
                && cargo.contains("\"per-control-styles\""),
            "{cargo}"
        );
        let lib = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
        assert!(
            lib.contains("#[path = \"../forms/MainForm.rs\"]")
                && lib.contains("MainForm::create")
                && !lib.contains('$'),
            "{lib}"
        );
        assert!(
            dir.join("src/bin/my-phone-app.rs").is_file()
                && dir.join("android/AndroidManifest.xml").is_file()
        );
    }
}

#[test]
fn the_gallery_template_has_a_form_per_page_and_an_all_controls_page() {
    let dir = make(Template::AndroidGallery, "gallery-app");
    assert_eq!(
        load_forms(&dir),
        [
            "All", "Classic", "Data", "Dialogs", "Material", "Modern", "Shell"
        ]
    );
    for stem in [
        "Shell", "Material", "Modern", "Classic", "Data", "Dialogs", "All",
    ] {
        let unit = std::fs::read_to_string(dir.join(format!("forms/{stem}.rs"))).unwrap();
        assert!(
            unit.contains("ccl::form!") && unit.contains(&format!("in \"{stem}.rfm\"")),
            "{stem}:\n{}",
            &unit[..unit.len().min(400)]
        );
    }
    let dialogs = std::fs::read_to_string(dir.join("forms/Dialogs.rs")).unwrap();
    assert!(
        dialogs.contains("fn dlg_info_click(") && dialogs.contains("message_dlg"),
        "{dialogs}"
    );
    let lib = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    assert!(
        lib.contains("toggle_dark_theme")
            && lib.contains("redirect_stdio_to_logcat(\"gallery_app\")"),
        "{lib}"
    );
    // "All controls" lists every visible control class the IDE has registered that the other pages do not show.
    let app = App::headless();
    let all = std::fs::read_to_string(dir.join("forms/All.rfm")).unwrap();
    let mut listed = std::collections::HashSet::new();
    android_forms::classes_used(&all, &mut listed);
    let mut others = std::collections::HashSet::new();
    for stem in ["Material", "Modern", "Classic", "Data", "Dialogs"] {
        android_forms::classes_used(
            &std::fs::read_to_string(dir.join(format!("forms/{stem}.rfm"))).unwrap(),
            &mut others,
        );
    }
    let mut missing = Vec::new();
    let mut n = 0;
    for name in app.classes.names() {
        if android_forms::shown_on_all_page(&app, name) {
            n += 1;
            if !listed.contains(name) && !others.contains(name) {
                missing.push(name.clone());
            }
        }
    }
    assert!(missing.is_empty(), "not on the All page: {missing:?}");
    assert!(n > 100, "{n} classes");
    assert!(listed.contains("StringGrid") || others.contains("StringGrid"));
    // Its features are in the manifest.
    let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(
        cargo.contains("\"ext-all\"") && cargo.contains("\"material\""),
        "{cargo}"
    );
}

#[test]
fn every_gallery_class_of_the_sample_forms_is_registered() {
    final_forge::register_languages();
    let app = App::headless();
    for stem in android_forms::GALLERY_STEMS {
        let mut used = std::collections::HashSet::new();
        android_forms::classes_used(android_forms::gallery_text(stem), &mut used);
        for c in used {
            assert!(app.classes.contains(&c), "{stem}: {c}");
        }
    }
}

/// Writes the sample gallery's units (and its `.rfm` as the designer writes them).
#[test]
#[ignore = "tool: writes samples/android/gallery"]
fn regenerate_gallery_sample() {
    final_forge::register_languages();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/android/gallery");
    let specs: Vec<FormSpec> = android_forms::GALLERY_STEMS
        .iter()
        .map(|stem| FormSpec {
            stem,
            rfm: android_forms::gallery_rfm(
                stem,
                &std::fs::read_to_string(dir.join("forms").join(format!("{stem}.rfm"))).unwrap(),
            ),
            bodies: android_forms::gallery_bodies(stem),
            helpers: android_forms::gallery_helpers(stem),
        })
        .collect();
    android_forms::write_forms(&dir, &specs).unwrap();
}

/// `cargo check` of what the three templates make (slow; needs the skia build): `CARGO_TARGET_DIR` is used when set.
#[test]
#[ignore = "external"]
fn android_templates_compile() {
    for t in [
        Template::AndroidBlank,
        Template::AndroidList,
        Template::AndroidGallery,
    ] {
        let dir = make(t, "compile-app");
        let mut cmd = std::process::Command::new("cargo");
        cmd.arg("check")
            .arg("--lib")
            .arg("--bins")
            .current_dir(&dir);
        if let Ok(target) = std::env::var("CARGO_TARGET_DIR") {
            cmd.env("CARGO_TARGET_DIR", format!("{target}-templates"));
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{t:?}:\n{}",
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .filter(|l| !l.starts_with("warning"))
                .take(60)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}
