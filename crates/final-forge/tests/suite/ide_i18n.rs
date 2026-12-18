//! Localization and printing in the IDE: Tools > Localize Form, Preview
//! Form in Culture and Extract Strings; projects with culture deltas or
//! `BiDiMode` build with `i18n`, a `PrintDocument` with `print-document`.

use ccl::comctrls::StatusBar;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::codegen;
use final_forge::designer::ide::Ide;

fn status(app: &App, ide: ComponentId) -> String {
    let ide = Handle::<Ide>::from_id(ide);
    let s: Handle<StatusBar> = app[ide].status.unwrap();
    app[s]
        .panels()
        .iter()
        .map(|p| p.text.clone())
        .collect::<Vec<_>>()
        .join(" | ")
}

#[test]
fn localize_and_extract_strings_say_what_is_missing_when_nothing_is_open() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "exec Localize Form"));
    assert!(
        status(&app, ide.id()).contains("Save the form first"),
        "{}",
        status(&app, ide.id())
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "exec Extract Strings"));
    assert!(
        status(&app, ide.id()).contains("Extract Strings: open a project"),
        "{}",
        status(&app, ide.id())
    );
}

#[test]
fn project_features_for_deltas_bidi_and_printing() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("rs-i18n-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rfm = codegen::create_project(&dir, "Form1").unwrap();
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(!codegen::project_features(&dir, &rfm, &manifest).contains(&"i18n"));
    std::fs::write(
        ccl::i18n::delta::delta_path(&rfm, "de"),
        "object Form1: Form\n  Caption = 'Formular'\nend\n",
    )
    .unwrap();
    let features = codegen::project_features(&dir, &rfm, &manifest);
    assert!(features.contains(&"i18n"), "{features:?}");
    let main = std::fs::read_to_string(dir.join("src").join("main.rs")).unwrap();
    let with = codegen::with_feature_registrations(&main, &features).expect("a line is added");
    assert!(with.contains("ccl::i18n_setup!(app);"), "{with}");
    assert!(
        codegen::with_feature_registrations(&with, &[]).is_some_and(|m| !m.contains("i18n_setup")),
        "and removed again"
    );
    assert_eq!(
        codegen::features_for_form("object Form1: Form\n  BiDiMode = bdRightToLeft\nend\n"),
        vec!["i18n"]
    );
    assert_eq!(
        codegen::features_for_form(
            "object Form1: Form\n  object PrintDocument1: PrintDocument\n  end\nend\n"
        ),
        vec!["print-document"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_print_document_can_be_constructed_and_has_a_glyph_of_its_own() {
    final_forge::register_languages();
    let app = App::headless();
    assert!(app.classes.construct("PrintDocument").is_some());
    let glyph = ccl::glyphs::class_glyph("PrintDocument");
    assert_ne!(
        glyph,
        ccl::glyphs::class_glyph("NoSuchThing"),
        "a glyph of its own"
    );
}
