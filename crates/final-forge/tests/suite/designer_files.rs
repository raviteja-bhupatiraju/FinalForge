//! Designer files: a broken file leaves the design alone, Save All writes the form, its code and the palette, an unresolved reference survives a save.

use crate::support_designer::{add, names, setup, temp_dir};
use ccl::prelude::*;
use final_forge::designer::DesignSurface;

#[test]
fn a_broken_file_leaves_the_design_and_its_file_name_alone() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    add(&mut app, surface, "Button", 16, 16);
    let dir = temp_dir("broken");
    let good = dir.join("good.rfm").to_string_lossy().to_string();
    let bad = dir.join("bad.rfm");
    std::fs::write(
        &bad,
        "object Form1: Form\n  object Button1: Button\n    Left = \n",
    )
    .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.save_to_file(app, &good))
        .unwrap()
        .unwrap();
    let r = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.load_from_file(app, &bad.to_string_lossy())
        })
        .unwrap();
    assert!(r.is_err());
    assert_eq!(names(&app, root), vec!["Button1"]);
    let s = app.get::<DesignSurface>(surface).unwrap();
    assert_eq!(s.designer.file_name.as_deref(), Some(good.as_str()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn save_all_writes_the_form_and_its_code_and_the_palette_folds() {
    final_forge::register_languages();
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;
    use final_forge::designer::palette::ComponentPalette;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let dir = temp_dir("saveall");
    let rfm = dir.join("unit1.rfm");
    for cmd in [
        "new Button 40 40".to_string(),
        format!("save {}", rfm.display()),
        "set OnClick OkClick".into(),
        "saveall".into(),
    ] {
        app.run_command(cmd);
    }
    assert!(
        std::fs::read_to_string(&rfm)
            .unwrap()
            .contains("OnClick = OkClick")
    );
    let code = std::fs::read_to_string(dir.join("unit1.rs")).unwrap();
    assert!(
        code.contains("#[ccl::handlers]")
            && code.contains("    fn ok_click(&mut self, sender: &mut Button) {"),
        "{code}"
    );
    assert!(!app.form(ide).unwrap().caption().ends_with('*'));
    let _ = std::fs::remove_dir_all(dir);
    // Expand All / Collapse All.
    let palette = app.get::<Ide>(ide).unwrap().palette.unwrap();
    let open = |app: &App| {
        app.get::<ComponentPalette>(palette)
            .unwrap()
            .categories()
            .iter()
            .filter(|c| c.expanded)
            .count()
    };
    app.with_taken_as::<ComponentPalette, _>(palette, |app, p| {
        p.set_all_expanded(app.metrics(), false)
    });
    assert_eq!(open(&app), 0);
    app.with_taken_as::<ComponentPalette, _>(palette, |app, p| {
        p.set_all_expanded(app.metrics(), true)
    });
    assert_eq!(
        open(&app),
        app.get::<ComponentPalette>(palette)
            .unwrap()
            .categories()
            .len()
    );
}

/// DESIGN-02: a reference that does not resolve is still in the file after a save, so there is nothing to warn about.
#[test]
fn a_form_with_an_unresolved_reference_keeps_it_on_save() {
    final_forge::register_languages();
    let (mut app, _host, _root, surface) = setup();
    let dir = std::env::temp_dir().join(format!("ff_design02_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("f.rfm");
    std::fs::write(
        &f,
        "object Form1: Form\n  object Label1: Label\n    FocusControl = Nowhere\n    Align = alNowhere\n  end\nend\n",
    )
    .unwrap();
    let load = |app: &mut App, f: &std::path::Path| {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.load_from_file(app, &f.to_string_lossy()).unwrap()
        })
        .unwrap()
    };
    let report = load(&mut app, &f);
    assert_eq!(report.warnings.len(), 2, "{:?}", report.warnings);
    assert!(!app.get::<DesignSurface>(surface).unwrap().lossy_load());
    // Twice: what was saved loads and saves the same.
    for _ in 0..2 {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.save_to_file(app, &f.to_string_lossy())
        })
        .unwrap()
        .unwrap();
        let saved = std::fs::read_to_string(&f).unwrap();
        assert_eq!(
            saved.matches("FocusControl = Nowhere").count(),
            1,
            "{saved}"
        );
        assert_eq!(saved.matches("Align = alNowhere").count(), 1, "{saved}");
        load(&mut app, &f);
    }
    let _ = std::fs::remove_dir_all(dir);
}
