//! Forms that use classes this IDE does not have (a component package that is not installed): the
//! form opens with a box for each, keeps what it says about them, and the missing database file of
//! a connection is named instead of left to hang.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::ConnectionDef;
use final_forge::designer::ide::Ide;

fn open() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

#[test]
fn a_form_with_classes_of_a_package_that_is_not_installed_opens_with_boxes_and_saves_them_back() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let lab = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../samples/python_lab/src/main_form.rfm"
    );
    assert!(
        !app.classes.contains("PythonEngine"),
        "the Python package is not in a plain build"
    );
    let loaded = app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, lab)) == Some(true);
    assert!(loaded, "the form with unknown classes opens");
    let root = app[ide].design_root.expect("a form is being designed");
    let engine = app
        .find_component(root, "PythonEngine1")
        .expect("the engine's box");
    assert_eq!(app.get_dyn(engine).unwrap().class_name(), "PythonEngine");
    // What the form said about it is kept: the text of the form still has it all.
    let text = ccl::rfm::write_designed(&app, root);
    assert!(
        text.contains("object PythonEngine1: PythonEngine"),
        "{text}"
    );
    assert!(
        text.contains("OnAfterInit = python_engine1_after_init")
            && text.contains("InitScript.Strings"),
        "{text}"
    );
    assert!(
        text.contains("object SliderVar: PythonRustVar")
            && text.contains("OnGetData = slider_var_get_data")
    );
    // Another form: the stand-ins are gone again.
    let other = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/main.rfm");
    if std::path::Path::new(other).is_file() {
        assert_eq!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, other)),
            Some(true)
        );
        assert!(!app.classes.contains("PythonEngine"));
    }
}

#[test]
fn a_connection_to_a_missing_database_file_says_so() {
    final_forge::register_languages();
    let (mut app, _ide) = open();
    let def = ConnectionDef {
        name: "Harbor Foods".into(),
        engine: "sqlite".into(),
        database: "/nonexistent-rs-folder/harborfoods.db".into(),
        ..Default::default()
    };
    let spec = def.spec().expect("a SQLite definition makes a spec");
    assert!(spec.missing_file().is_some());
    let e = spec.schema(&mut app).unwrap_err();
    assert!(
        e.contains("does not exist") && e.contains("harborfoods.db"),
        "{e}"
    );
}
