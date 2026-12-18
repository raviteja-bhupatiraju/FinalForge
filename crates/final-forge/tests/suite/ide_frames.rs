//! The IDE with several forms in a project: new units from the wizards,
//! a frame designed and placed on a form as a user component, data
//! modules designed on their stand-in.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::wizards::{self, Wizard};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    (app, ide)
}

fn run(app: &mut App, ide: Handle<Ide>, cmds: &[&str]) {
    for c in cmds {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, c));
    }
}

#[test]
fn a_frame_is_designed_and_placed_on_a_form_as_a_user_component() {
    final_forge::register_languages();
    let dir = temp_dir("ide-frames");
    let main_rfm = wizards::mdi_application(&dir).unwrap();
    let frame = wizards::add_unit_to_project(&dir, Wizard::Frame).unwrap();
    let (mut app, ide) = ide();
    // The frame opens on a Frame root.
    run(&mut app, ide, &[&format!("open {}", frame.display())]);
    let root = app[ide].design_root.unwrap();
    assert_eq!(app.get_dyn(root).unwrap().class_name(), "Frame");
    run(
        &mut app,
        ide,
        &[
            "new Edit 8 8",
            "new Button 160 6",
            "select form",
            "set Exposed Text=edit1.Text|OnGo=button1.OnClick",
            "saveall",
        ],
    );
    let text = std::fs::read_to_string(&frame).unwrap();
    assert!(
        text.starts_with("object Frame1: Frame")
            && text.contains("'Text=edit1.Text'")
            && text.contains("object edit1: Edit"),
        "{text}"
    );
    let unit = std::fs::read_to_string(dir.join("src/frame1.rs")).unwrap();
    assert!(unit.contains("pub Frame1 in \"frame1.rfm\" as component {\n        edit1: Edit,\n        button1: Button,"), "{unit}");
    // A frame's handlers carry its name.
    run(&mut app, ide, &["select edit1", "handler OnChange"]);
    assert!(
        std::fs::read_to_string(&frame)
            .unwrap()
            .contains("OnChange = frame1_edit1_change")
            || app
                .get_dyn(
                    app.find_component(app[ide].design_root.unwrap(), "edit1")
                        .unwrap()
                )
                .unwrap()
                .get_prop("OnChange")
                == Some(Value::Method(Some("frame1_edit1_change".into()))),
        "{}",
        std::fs::read_to_string(&frame).unwrap()
    );
    run(&mut app, ide, &["saveall"]);
    // On the main form it is class Frame1, from the Project page.
    run(&mut app, ide, &[&format!("open {}", main_rfm.display())]);
    let root = app[ide].design_root.unwrap();
    assert_eq!(app.get_dyn(root).unwrap().class_name(), "Form");
    assert!(
        app.classes.construct("Frame1").is_some(),
        "registered from the project"
    );
    run(&mut app, ide, &["new Frame1 20 20", "set Text hello"]);
    let placed = app
        .registry
        .owned_by(root)
        .into_iter()
        .find(|c| app.get_dyn(*c).is_some_and(|x| x.class_name() == "Frame1"))
        .expect("placed");
    app.idle();
    let inner = app.find_component(placed, "edit1").unwrap();
    assert_eq!(
        app.get::<Edit>(inner).unwrap().text(),
        "hello",
        "the inside follows"
    );
    run(&mut app, ide, &["saveall"]);
    let form_text = std::fs::read_to_string(&main_rfm).unwrap();
    assert!(
        form_text.contains(": Frame1")
            && form_text.contains("Text = 'hello'")
            && !form_text.contains("object edit1"),
        "{form_text}"
    );
    let unit = std::fs::read_to_string(dir.join("src/main_form.rs")).unwrap();
    assert!(
        unit.contains(": UserComponent,"),
        "a field like any component's: {unit}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_data_module_is_designed_and_saved_as_one() {
    final_forge::register_languages();
    let dir = temp_dir("ide-dm");
    wizards::mdi_application(&dir).unwrap();
    let dm = wizards::add_unit_to_project(&dir, Wizard::DataModule).unwrap();
    let (mut app, ide) = ide();
    run(&mut app, ide, &[&format!("open {}", dm.display())]);
    let root = app[ide].design_root.unwrap();
    assert_eq!(app.get_dyn(root).unwrap().class_name(), "DataModule");
    run(&mut app, ide, &["new Timer 30 30", "saveall"]);
    let text = std::fs::read_to_string(&dm).unwrap();
    assert!(
        text.starts_with("object DataModule1: DataModule") && text.contains("object timer1: Timer"),
        "{text}"
    );
    assert!(
        !text.contains("Caption") && !text.contains("Color"),
        "only what a data module has: {text}"
    );
    // It loads in a program as a data module.
    let mut prog = App::headless();
    let r = ccl::rfm::load(&mut prog, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(prog.get::<DataModule>(r.root.unwrap()).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_data_module_takes_no_visual_controls() {
    final_forge::register_languages();
    use final_forge::designer::palette::ComponentPalette;
    let dir = temp_dir("ide-dm-novisual");
    wizards::mdi_application(&dir).unwrap();
    let dm = wizards::add_unit_to_project(&dir, Wizard::DataModule).unwrap();
    let (mut app, ide) = ide();
    run(&mut app, ide, &[&format!("open {}", dm.display())]);
    let root = app[ide].design_root.unwrap();
    let palette = app[ide].palette.unwrap();
    let offers =
        |app: &App, class: &str| app.get::<ComponentPalette>(palette).unwrap().offers(class);
    assert!(
        offers(&app, "Timer") && !offers(&app, "Button") && !offers(&app, "Edit"),
        "the palette offers non-visual components only"
    );
    run(&mut app, ide, &["new Button 30 30", "new Timer 60 30"]);
    assert!(
        app.find_component(root, "button1").is_none(),
        "no button on a data module"
    );
    assert!(app.find_component(root, "timer1").is_some());
    // Pasting a control is refused too.
    let pasted = app
        .with_taken_as::<final_forge::designer::DesignSurface, _>(
            app[ide].surface.unwrap(),
            |app, s| s.paste(app, "object Edit1: Edit\n  Left = 8\n  Top = 8\nend\n"),
        )
        .unwrap();
    assert!(pasted.is_err_and(|e| e.contains("visual control")));
    let _ = std::fs::remove_dir_all(&dir);
}
