//! Component packages: the sample package `packages/gauges` built as a
//! design-time library, loaded, and its classes used through stand-ins.

use std::path::Path;

use ccl::package::{Op, Recorder};
use ccl::prelude::*;
use final_forge::designer::packages::{self, Library};

#[test]
fn a_package_s_classes_are_designed_streamed_and_painted() {
    final_forge::register_languages();
    let pkg = packages::read_package(&Path::new(ccl::SOURCE_DIR).join("packages").join("gauges"))
        .unwrap();
    assert_eq!(
        (pkg.name.as_str(), pkg.palette.as_str()),
        ("ccl-gauges", "Gauges")
    );
    let dir = packages::design_dir(
        Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("packages")
            .as_path(),
        &pkg,
    );
    packages::write_design_crate(&dir, &pkg).unwrap();
    let dll = packages::build_design_crate(&dir).unwrap();
    let lib = Library::load(&dll, pkg.clone()).unwrap();
    let expected: Vec<(String, String, bool)> = [
        ("Gauge", "Gauge", true),
        ("Counter", "Counter", false),
        ("LED", "Led", true),
        ("SegmentedLEDDisplay", "SegmentedLedDisplay", true),
        ("DialButton", "DialButton", true),
        ("Clock", "Clock", true),
    ]
    .iter()
    .map(|(class, ty, control)| (class.to_string(), format!("ccl_gauges::{ty}"), *control))
    .collect();
    assert_eq!(lib.classes(), expected);

    let mut app = App::headless();
    assert_eq!(
        packages::install(&mut app, &lib),
        [
            "Gauge",
            "Counter",
            "LED",
            "SegmentedLEDDisplay",
            "DialButton",
            "Clock"
        ]
    );
    assert_eq!(
        app.classes.type_path("Gauge"),
        Some("ccl_gauges::Gauge"),
        "programs use the real type"
    );
    assert_eq!(
        packages::package_of("gauge").map(|p| p.name),
        Some("ccl-gauges".into())
    );

    // A form with them, as the designer makes it.
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form\n  object Gauge1: Gauge\n    Left = 8\n    Top = 8\n    Value = 75\n    BarColor = clRed\n    OnFull = Gauge1Full\n  end\n  object Counter1: Counter\n    Step = 2\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    // (No program here registers the handler.)
    assert!(
        r.warnings.iter().all(|w| w.contains("is not registered")),
        "{:?}",
        r.warnings
    );
    let gauge = app.find_component(f.id(), "Gauge1").unwrap();
    let counter = app.find_component(f.id(), "Counter1").unwrap();
    assert!(
        app.control(gauge).is_some() && app.control(counter).is_none(),
        "a control and a non-visual component"
    );
    let c = app.get_dyn(gauge).unwrap();
    assert_eq!(
        (c.ctl_size(), c.get_prop("Value"), c.get_prop("Max")),
        ((160, 22), Some(Value::Int(75)), Some(Value::Int(100))),
        "the library's defaults and values"
    );
    assert!(
        c.prop_list().iter().any(|p| p.name == "BarColor")
            && c.prop_list().iter().any(|p| p.name == "Left")
    );

    // It paints through the library.
    let mut rec = Recorder::new(None, std::ptr::null_mut());
    let info = ccl::controls::PaintInfo {
        color: Color::BTN_FACE,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, 160, 22),
    };
    app.control(gauge).unwrap().paint(&mut rec, &info);
    assert!(rec.commands.contains("75%"), "{}", rec.commands);
    assert!(rec.commands.contains("clRed"), "{}", rec.commands);

    // Streams back out as written (the handler name included).
    let text = ccl::rfm::write(&app, f);
    for line in [
        "object Gauge1: Gauge",
        "Value = 75",
        "BarColor = clRed",
        "OnFull = Gauge1Full",
        "object Counter1: Counter",
        "Step = 2",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    assert!(!text.contains("Max = "), "defaults are not written: {text}");
    // A value the library refuses is an error.
    assert!(
        app.get_dyn_mut(gauge)
            .unwrap()
            .set_prop("Max", Value::Str("lots".into()))
            .is_err()
    );

    // A program using the form depends on the package.
    let used = packages::packages_used(rfm);
    assert_eq!(used, vec![pkg.clone()]);
    let manifest = "[package]\nname = \"app\"\n\n[dependencies]\nccl = { path = \"x\" }\n";
    let with = packages::with_package_dependencies(manifest, &used).unwrap();
    assert!(with.contains("ccl-gauges = { path = "), "{with}");
    assert_eq!(
        packages::with_package_dependencies(&with, &used),
        None,
        "once"
    );
    let _ = lib.call(Op::Classes, 0, "", "");
}

trait Size2 {
    fn ctl_size(&self) -> (i32, i32);
}
impl Size2 for dyn Component {
    fn ctl_size(&self) -> (i32, i32) {
        self.as_control()
            .map_or((0, 0), |c| (c.ctl().width(), c.ctl().height()))
    }
}

#[test]
#[ignore = "external: cargo build of packages/gauges"]
fn the_ide_installs_a_package_onto_the_palette_and_designs_with_it() {
    final_forge::register_languages();
    use final_forge::designer::ide::{Ide, IdeCommand};
    let mut app = App::new(Box::new(
        ccl::widgetsets::text::TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let dir = Path::new(ccl::SOURCE_DIR).join("packages").join("gauges");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.install_package(app, &dir));
    // The library builds in the background.
    for _ in 0..600 {
        app.pump(1);
        if app.classes.contains("Gauge") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(
        app.classes.contains("Gauge"),
        "installed: {}",
        app[ide].last_message
    );
    let palette = app[ide].palette.unwrap();
    assert!(app[palette].categories().iter().any(|c| c.name == "Gauges"
        && c.classes
            == [
                "Gauge",
                "Counter",
                "LED",
                "SegmentedLEDDisplay",
                "DialButton",
                "Clock"
            ]));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "new Gauge 40 40"));
    let text = ccl::rfm::write(&app, app[ide].design_root.unwrap());
    assert!(text.contains("object Gauge1: Gauge"), "{text}");
    let _ = IdeCommand::UninstallPackage;
}

/// A scratch folder of its own for `tag`.
fn scratch(tag: &str) -> std::path::PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("data-package-{tag}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The data package's library file as this platform names it.
fn data_library_file() -> &'static str {
    if cfg!(windows) {
        "ccl_data.dll"
    } else if cfg!(target_os = "macos") {
        "libccl_data.dylib"
    } else {
        "libccl_data.so"
    }
}

/// A Final Forge built on one machine and run on another (a cross-build, a copied folder) has no
/// CCL source where it was built: the data package's library beside it is still loaded.
#[test]
fn the_data_package_beside_the_ide_loads_without_ccls_source() {
    let exe_dir = scratch("beside");
    std::fs::write(exe_dir.join(data_library_file()), b"not loaded here").unwrap();
    let gone = exe_dir.join("no-such-ccl").join("packages").join("data");
    let pkg = packages::data_package_in(&gone, Some(&exe_dir)).expect("the library beside the IDE");
    assert_eq!(
        (pkg.name.as_str(), pkg.engines, pkg.palette.as_str()),
        ("ccl-data", true, "Data Access")
    );
    assert_eq!(pkg.dir, gone, "it stands for the default data package");
    assert_eq!(
        packages::engines_beside(&exe_dir, &pkg),
        Some(exe_dir.join(data_library_file()))
    );
}

/// Neither the library nor its source: the error says what is missing and what to do.
#[test]
fn a_missing_data_package_says_what_to_do() {
    let exe_dir = scratch("missing");
    let gone = exe_dir.join("no-such-ccl").join("packages").join("data");
    let e = packages::data_package_in(&gone, Some(&exe_dir)).unwrap_err();
    assert!(e.contains(data_library_file()), "{e}");
    assert!(
        e.contains("Reinstall Final Forge") && e.contains("CCL_PATH"),
        "{e}"
    );
}

/// The source folder wins when it is there (a development build): it can be rebuilt.
#[test]
fn the_data_package_s_source_wins_when_it_is_there() {
    let source = Path::new(ccl::SOURCE_DIR).join("packages").join("data");
    let pkg = packages::data_package_in(&source, None).unwrap();
    assert_eq!(pkg, packages::read_package(&source).unwrap());
}
