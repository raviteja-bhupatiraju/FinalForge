//! The designer's wizards for a Rust project, and how Rust is named and chosen among the languages (they need this language registered; the core has none in its own unit tests).

use std::path::PathBuf;

use crate::designer::wizards::{Wizard, add_unit_to_project, mdi_application};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::var_os("CCL_WIZARD_DIR")
        .map_or_else(
            || std::env::temp_dir().join(format!("ccl-wizard-{}", std::process::id())),
            PathBuf::from,
        )
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_mdi_application_has_a_frame_window_and_a_document_form() {
    crate::register();
    let dir = scratch("mdi-app");
    let rfm = mdi_application(&dir).unwrap();
    assert_eq!(rfm, dir.join("src").join("main_form.rfm"));
    let main_rfm = std::fs::read_to_string(&rfm).unwrap();
    for line in [
        "FormStyle = fsMDIForm",
        "Menu = MainMenu1",
        "WindowMenu = WindowMenu",
        "OnClick = file_new_click",
        "ShortCut = 'Ctrl+N'",
    ] {
        assert!(main_rfm.contains(line), "{line} in {main_rfm}");
    }
    let code = std::fs::read_to_string(dir.join("src/main_form.rs")).unwrap();
    assert!(
        code.contains("pub MainForm in \"main_form.rfm\" {")
            && code.contains("use crate::child_form::ChildForm;"),
        "{code}"
    );
    assert!(code.contains("    fn file_new_click(&mut self, sender: &mut MenuItem) {\n        // A new document window"), "{code}");
    assert!(
        code.contains("self.tile(form, TileMode::Horizontal);"),
        "{code}"
    );
    let child = std::fs::read_to_string(dir.join("src/child_form.rfm")).unwrap();
    assert!(
        child.contains("FormStyle = fsMDIChild") && child.contains("object Memo1: Memo"),
        "{child}"
    );
    let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert!(
        main.contains("mod child_form;")
            && main.contains("child_form::register(&mut app.methods);")
            && !main.contains("ChildForm::create"),
        "{main}"
    );
    assert!(
        main.contains("if main_form::MainForm::create(&mut app).is_none()"),
        "{main}"
    );
    // Units added to the project afterwards.
    let form2 = add_unit_to_project(&dir, Wizard::Form).unwrap();
    assert_eq!(form2, dir.join("src/unit1.rfm"));
    let dm = add_unit_to_project(&dir, Wizard::DataModule).unwrap();
    assert!(
        std::fs::read_to_string(&dm)
            .unwrap()
            .starts_with("object DataModule1: DataModule")
    );
    let frame = add_unit_to_project(&dir, Wizard::Frame).unwrap();
    assert!(
        std::fs::read_to_string(&frame)
            .unwrap()
            .starts_with("object Frame1: Frame")
    );
    let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert!(
        main.contains("unit1::Form1::create(&mut app);")
            && main.contains("datamodule1::DataModule1::create(&mut app);\n    if main_form"),
        "{main}"
    );
    assert!(
        main.contains("frame1::register_classes") && !main.contains("Frame1::create"),
        "{main}"
    );
}

#[test]
fn the_rust_names_glyph_and_default_selection() {
    crate::register();
    assert_eq!(crate::lang::project_langs::display_name("rust"), "Rust");
    assert_eq!(crate::lang::project_langs::glyph("rust"), "cog");
    assert_eq!(
        crate::designer::wizard_cats::items(crate::designer::wizard_cats::Category::All)
            .first()
            .copied(),
        Some(Wizard::Application)
    );
    assert_eq!(
        crate::designer::wizard_cats::items(crate::designer::wizard_cats::Category::Language(
            "rust"
        ))
        .first()
        .copied(),
        Some(Wizard::Application)
    );
}
