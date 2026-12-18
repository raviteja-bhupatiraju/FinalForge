//! File > Use Data Module: a form records the data modules it uses
//! (`Uses`), the Object Inspector offers their data sources as
//! `Module.Component` (and "Use <Module>..." for the others), a typed
//! qualified name adds the use, a data control dropped on a form with one
//! data source starts bound, renames and deletes follow the project's
//! forms, a missing module is told; the generated project builds.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::DesignSurface;
use final_forge::designer::ide::{Ide, IdeCommand, UsesAnswer, set_uses_dialog_hook};
use final_forge::designer::propgrid::ref_candidates;
use final_forge::designer::uses;

fn ide_app() -> (App, Handle<Ide>) {
    final_forge::designer::ide::features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.idle();
    }
}

fn messages(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let lb = app[ide].messages.unwrap();
    let items = app[lb].items();
    (0..items.count())
        .map(|i| items.get(i).unwrap_or_default().to_string())
        .collect()
}

const MODULE: &str = "object ShopData: DataModule
  object Conn: SQLiteConnection
    DatabaseName = ':memory:'
  end
  object CustomersTable: SQLiteTable
    Connection = Conn
    TableName = 'customers'
  end
  object CustomersSource: DataSource
    DataSet = CustomersTable
  end
end
";

const FORM: &str = "object Form1: Form
  Width = 400
  Height = 300
  object Grid: DBGrid
    Left = 8
    Top = 8
    Width = 300
    Height = 100
  end
end
";

/// A project with a data module `ShopData` and a form `Form1` using nothing yet.
fn project(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("rs_usemodule_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let module = src.join("shopdata.rfm");
    std::fs::write(&module, MODULE).unwrap();
    let form = src.join("unit1.rfm");
    std::fs::write(&form, FORM).unwrap();
    (dir, form, module)
}

fn load(app: &mut App, ide: Handle<Ide>, path: &std::path::Path) -> ComponentId {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, path.to_str().unwrap()))
            .unwrap()
    );
    settle(app);
    app[ide].design_root.unwrap()
}

fn select(app: &mut App, ide: Handle<Ide>, name: &str) -> ComponentId {
    let root = app[ide].design_root.unwrap();
    let id = app.find_component(root, name).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, &format!("select {name}")));
    id
}

fn answer(ticks: impl Fn(&[final_forge::designer::ide::UsesEntry]) -> Vec<bool> + 'static) {
    set_uses_dialog_hook(Some(Box::new(move |entries| {
        Some(UsesAnswer::Apply(ticks(entries)))
    })));
}

#[test]
fn use_data_module_records_the_use_and_the_inspector_offers_its_sources() {
    final_forge::register_languages();
    let (dir, form, _) = project("use");
    let (mut app, ide) = ide_app();
    let root = load(&mut app, ide, &form);
    let grid = select(&mut app, ide, "Grid");
    // Not used yet: the module is offered as the last entry only.
    let c = ref_candidates(&app, root, grid, "DataSource");
    assert_eq!(
        c.last().map(String::as_str),
        Some("Use ShopData..."),
        "{c:?}"
    );
    assert!(!c.iter().any(|x| x.starts_with("ShopData.")), "{c:?}");
    // The dialog lists the project's module, unticked; tick it.
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let s2 = seen.clone();
    answer(move |entries| {
        *s2.borrow_mut() = entries.to_vec();
        entries.iter().map(|_| true).collect()
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::UseDataModule));
    set_uses_dialog_hook(None);
    let entries = seen.borrow().clone();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (
            entries[0].name.as_str(),
            entries[0].checked,
            entries[0].missing
        ),
        ("ShopData", false, false)
    );
    assert!(
        entries[0].detail.contains("CustomersSource")
            && entries[0].detail.contains("CustomersTable"),
        "{}",
        entries[0].detail
    );
    assert_eq!(uses::design_uses(&app, root), ["ShopData"]);
    // The Structure view has a Uses node with the module.
    let tree = final_forge::designer::inspector::tree(&app, root);
    let labels: Vec<String> = tree
        .iter()
        .filter_map(final_forge::designer::inspector::uses_label)
        .collect();
    assert_eq!(labels, ["Uses", "ShopData"]);
    // The DataSource list now has the module's data source, and no Use entry.
    let c = ref_candidates(&app, root, grid, "DataSource");
    assert!(
        c.contains(&"ShopData.CustomersSource".to_string())
            && !c.iter().any(|x| x.starts_with("Use ")),
        "{c:?}"
    );
    // Pick it, save: the file has the list and the reference; reopening keeps both.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.inspector_edit(app, "DataSource", "ShopData.CustomersSource")
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    let saved = std::fs::read_to_string(&form).unwrap();
    assert!(
        saved.contains("Uses.Strings = (")
            && saved.contains("'ShopData'")
            && saved.contains("DataSource = ShopData.CustomersSource"),
        "{saved}"
    );
    assert_eq!(uses::uses_in_text(&saved), ["ShopData"]);
    let root = load(&mut app, ide, &form);
    assert_eq!(uses::design_uses(&app, root), ["ShopData"]);
    let grid = app.find_component(root, "Grid").unwrap();
    assert!(
        app.get_dyn(grid)
            .unwrap()
            .get_prop("DataSource")
            .unwrap()
            .as_ref()
            .flatten()
            .is_some(),
        "resolved after reopening"
    );
    assert!(
        !app[ide].last_message.contains("unresolved"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_use_entry_a_typed_name_and_unticking() {
    final_forge::register_languages();
    let (dir, form, _) = project("entry");
    let (mut app, ide) = ide_app();
    let root = load(&mut app, ide, &form);
    let grid = select(&mut app, ide, "Grid");
    // "Use ShopData..." in the list uses the module and sets the one source it has.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.inspector_edit(app, "DataSource", "Use ShopData...")
    });
    assert_eq!(uses::design_uses(&app, root), ["ShopData"]);
    assert!(
        app.get_dyn(grid)
            .unwrap()
            .get_prop("DataSource")
            .unwrap()
            .as_ref()
            .flatten()
            .is_some(),
        "{}",
        app[ide].last_message
    );
    // Unticking a module a control still refers to keeps it and says so.
    answer(|e| e.iter().map(|_| false).collect());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::UseDataModule));
    set_uses_dialog_hook(None);
    assert_eq!(uses::design_uses(&app, root), ["ShopData"]);
    assert!(
        app[ide].last_message.contains("Grid.DataSource"),
        "{}",
        app[ide].last_message
    );
    assert!(
        messages(&app, ide)
            .iter()
            .any(|m| m.starts_with("[uses] ShopData is still used by Grid.DataSource"))
    );
    // Clear the reference: now it can go.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.inspector_edit(app, "DataSource", ""));
    answer(|e| e.iter().map(|_| false).collect());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::UseDataModule));
    set_uses_dialog_hook(None);
    assert!(uses::design_uses(&app, root).is_empty());
    // A typed qualified name adds the use by itself.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.inspector_edit(app, "DataSource", "ShopData.CustomersSource")
    });
    assert_eq!(uses::design_uses(&app, root), ["ShopData"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_old_form_with_references_gets_its_list_and_a_data_control_is_bound() {
    final_forge::register_languages();
    let (dir, form, _) = project("old");
    std::fs::write(
        &form,
        FORM.replace(
            "    Height = 100\n",
            "    Height = 100\n    DataSource = ShopData.CustomersSource\n",
        ),
    )
    .unwrap();
    let (mut app, ide) = ide_app();
    let root = load(&mut app, ide, &form);
    assert_eq!(
        uses::design_uses(&app, root),
        ["ShopData"],
        "implied by the reference"
    );
    assert!(
        !app.with_taken_as::<DesignSurface, _>(app[ide].surface.unwrap(), |_, s| s
            .designer
            .modified)
            .unwrap(),
        "loading does not modify the form"
    );
    // A DBNavigator dropped on a form that uses one data source starts bound to it.
    let edit = app
        .with_taken_as::<DesignSurface, _>(app[ide].surface.unwrap(), |app, s| {
            s.add_component(app, "DBNavigator", Point::new(10, 150))
        })
        .unwrap()
        .unwrap();
    settle(&mut app);
    assert!(
        app.get_dyn(edit)
            .unwrap()
            .get_prop("DataSource")
            .unwrap()
            .as_ref()
            .flatten()
            .is_some(),
        "{}",
        app[ide].last_message
    );
    // And a control left unbound is offered the quick action.
    let bound = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.bind_candidates(app, edit))
        .unwrap();
    assert_eq!(bound, ["ShopData.CustomersSource"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn renaming_the_module_or_a_component_updates_the_forms_and_deleting_warns() {
    final_forge::register_languages();
    let (dir, form, module) = project("rename");
    std::fs::write(&form, "object Form1: Form\n  Uses.Strings = (\n    'ShopData'\n  )\n  object Grid: DBGrid\n    DataSource = ShopData.CustomersSource\n  end\nend\n").unwrap();
    let (mut app, ide) = ide_app();
    let root = load(&mut app, ide, &module);
    // A component of the module.
    let source = select(&mut app, ide, "CustomersSource");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.inspector_edit(app, "Name", "ClientsSource"));
    assert_eq!(app.get_dyn(source).unwrap().name(), "ClientsSource");
    // Not yet: the module is unsaved.
    assert!(
        std::fs::read_to_string(&form)
            .unwrap()
            .contains("ShopData.CustomersSource")
    );
    // The module itself.
    let surface = app[ide].surface.unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, root));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.inspector_edit(app, "Name", "Shop"));
    assert_eq!(app.get_dyn(root).unwrap().name(), "Shop");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    let t = std::fs::read_to_string(&form).unwrap();
    assert!(
        t.contains("DataSource = Shop.ClientsSource")
            && t.contains("'Shop'")
            && !t.contains("ShopData"),
        "{t}"
    );
    assert!(
        messages(&app, ide)
            .iter()
            .any(|m| m.starts_with("[uses] Updated the references")),
        "{:?}",
        messages(&app, ide)
    );
    // Deleting the module warns about the form that uses it.
    let w = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.uses_delete_warning(app, &module))
        .unwrap()
        .expect("a warning");
    assert!(w.contains("Form1") && w.contains("Grid.DataSource"), "{w}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Undo, redo and loading another form: the other forms get the names the module is saved with.
#[test]
fn an_undone_rename_does_not_reach_the_other_forms() {
    final_forge::register_languages();
    let (dir, form, module) = project("undone");
    let using = "object Form1: Form\n  Uses.Strings = (\n    'ShopData'\n  )\n  object Grid: DBGrid\n    DataSource = ShopData.CustomersSource\n  end\nend\n";
    std::fs::write(&form, using).unwrap();
    let (mut app, ide) = ide_app();
    load(&mut app, ide, &module);
    let exec = |app: &mut App, cmd| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
    };
    let rename = |app: &mut App, from: &str, to: &str| {
        select(app, ide, from);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.inspector_edit(app, "Name", to));
    };
    let source = |file: &std::path::Path| {
        let t = std::fs::read_to_string(file).unwrap();
        let at = t.find("DataSource = ").unwrap() + "DataSource = ".len();
        t[at..].lines().next().unwrap().to_string()
    };
    rename(&mut app, "CustomersSource", "ClientsSource");
    exec(&mut app, IdeCommand::Undo);
    exec(&mut app, IdeCommand::Save);
    assert_eq!(
        source(&form),
        "ShopData.CustomersSource",
        "undone before saving"
    );
    exec(&mut app, IdeCommand::Redo);
    exec(&mut app, IdeCommand::Save);
    assert_eq!(source(&form), "ShopData.ClientsSource", "redone");
    exec(&mut app, IdeCommand::Undo);
    exec(&mut app, IdeCommand::Save);
    assert_eq!(
        source(&form),
        "ShopData.CustomersSource",
        "undone after saving"
    );
    // A rename given up by loading the module again.
    rename(&mut app, "CustomersSource", "Dropped");
    load(&mut app, ide, &module);
    exec(&mut app, IdeCommand::Save);
    assert_eq!(
        source(&form),
        "ShopData.CustomersSource",
        "discarded by the load"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_missing_module_is_told_and_can_be_removed() {
    final_forge::register_languages();
    let (dir, form, module) = project("missing");
    std::fs::write(&form, "object Form1: Form\n  Uses.Strings = (\n    'Gone'\n  )\n  object Grid: DBGrid\n    Left = 1\n  end\nend\n").unwrap();
    let (mut app, ide) = ide_app();
    let root = load(&mut app, ide, &form);
    let m = messages(&app, ide);
    assert!(
        m.iter().any(|l| l
            .starts_with("[uses] Form1 uses the data module Gone, which is not in the project")),
        "{m:?}"
    );
    let tree = final_forge::designer::inspector::tree(&app, root);
    let labels: Vec<String> = tree
        .iter()
        .filter_map(final_forge::designer::inspector::uses_label)
        .collect();
    assert_eq!(labels, ["Uses", "Gone (missing from the project)"]);
    // The dialog shows it ticked and missing; unticking removes it (Remove).
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let s2 = seen.clone();
    answer(move |entries| {
        *s2.borrow_mut() = entries.to_vec();
        entries.iter().map(|e| e.checked && !e.missing).collect()
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::UseDataModule));
    set_uses_dialog_hook(None);
    assert!(
        seen.borrow()
            .iter()
            .any(|e| e.name == "Gone" && e.missing && e.checked)
    );
    assert!(uses::design_uses(&app, root).is_empty());
    let _ = module;
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_dialog_builds_and_reads_back_without_a_modal_loop() {
    final_forge::register_languages();
    let (mut app, _ide) = ide_app();
    let entries = vec![
        final_forge::designer::ide::UsesEntry {
            name: "A".into(),
            caption: "A".into(),
            detail: "a".into(),
            checked: false,
            missing: false,
        },
        final_forge::designer::ide::UsesEntry {
            name: "B".into(),
            caption: "B (missing from the project)".into(),
            detail: "b".into(),
            checked: true,
            missing: true,
        },
    ];
    let (f, list) = final_forge::designer::ide::build_uses_dialog(
        &mut app,
        "Use Data Module - Form1",
        &entries,
    );
    assert_eq!(
        final_forge::designer::ide::read_uses_dialog(&app, list),
        [false, true]
    );
    app.get_mut::<ccl::checklst::CheckListBox>(list)
        .unwrap()
        .set_checked(0, true);
    assert_eq!(
        final_forge::designer::ide::read_uses_dialog(&app, list),
        [true, true]
    );
    app.destroy(f);
}

/// A project with a data module, a form that uses it with a DBGrid bound
/// across them, and a main.rs that creates the module before the form;
/// compiles it (slow, a real build): run with `--ignored`.
#[test]
#[ignore = "slow build"]
fn a_form_using_a_data_module_builds() {
    final_forge::register_languages();
    use final_forge::designer::{codegen, wizards};
    let dir = std::env::temp_dir().join(format!("rs_usemodule_build_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let form1 = codegen::create_project(&dir, "Form1").unwrap();
    let module = wizards::add_unit_to_project(&dir, wizards::Wizard::DataModule).unwrap();
    let db = dir.join("shop.db").display().to_string().replace('\\', "/");
    let module_text = MODULE
        .replace("ShopData", "DataModule1")
        .replace(":memory:", &db)
        .replace(
            "TableName = 'customers'",
            "TableName = 'customers'\n    Active = True",
        );
    std::fs::write(&module, module_text).unwrap();
    std::fs::write(&form1, "object Form1: Form\n  Width = 400\n  Height = 300\n  Uses.Strings = (\n    'DataModule1'\n  )\n  object Grid: DBGrid\n    Left = 8\n    Top = 8\n    Width = 300\n    Height = 100\n    DataSource = DataModule1.CustomersSource\n  end\nend\n").unwrap();
    // What the IDE does when the form is saved: its fields, then the project's files (engine features).
    let unit1 = codegen::companion_path(&form1);
    let mut app = App::headless();
    let loaded = ccl::rfm::load(&mut app, &std::fs::read_to_string(&form1).unwrap()).unwrap();
    codegen::sync_form_struct(
        &unit1,
        "Form1",
        &final_forge::designer::form_fields(&app, loaded.root.unwrap()),
    )
    .unwrap();
    codegen::ensure_project_files(&dir, &form1, "Form1").unwrap();
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains("db-sqlite"),
        "the engine of the module's connection reaches the program: {manifest}"
    );
    let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    let (m, f) = (
        main.find("datamodule1::DataModule1::create").unwrap(),
        main.find("unit1::Form1::create").unwrap(),
    );
    assert!(
        m < f,
        "the module is created before the form that uses it: {main}"
    );
    let target = std::env::temp_dir().join("rs-usemodule-target");
    let out = std::process::Command::new("cargo")
        .args(["build", "--quiet"])
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Save All (and so F9) of a form that uses a module lists the module's
/// components in the module's unit, so the program registers their
/// classes; the inspector shows a module's component as `Module.Name`.
#[test]
fn save_all_brings_the_used_modules_unit_up_to_date() {
    final_forge::register_languages();
    use final_forge::designer::{codegen, wizards};
    let dir = std::env::temp_dir().join(format!("rs_usemodule_{}_saveall", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let form1 = codegen::create_project(&dir, "Form1").unwrap();
    let module = wizards::add_unit_to_project(&dir, wizards::Wizard::DataModule).unwrap();
    std::fs::write(&module, MODULE.replace("ShopData", "DataModule1")).unwrap();
    std::fs::write(&form1, "object Form1: Form\n  Uses.Strings = (\n    'DataModule1'\n  )\n  object Grid: DBGrid\n    DataSource = DataModule1.CustomersSource\n  end\nend\n").unwrap();
    let unit = dir.join("src").join("datamodule1.rs");
    assert!(
        !std::fs::read_to_string(&unit)
            .unwrap()
            .contains("CustomersSource:")
    );
    let (mut app, ide) = ide_app();
    let root = load(&mut app, ide, &form1);
    let grid = select(&mut app, ide, "Grid");
    let row = final_forge::designer::inspector::rows(&app, grid, false)
        .into_iter()
        .find(|r| r.name == "DataSource")
        .unwrap();
    assert_eq!(row.value, "DataModule1.CustomersSource");
    let own = final_forge::designer::inspector::rows(&app, root, false);
    assert!(
        own.iter()
            .all(|r| !r.value.contains("DataModule1.") || r.name == "Uses"),
        "{own:?}"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::SaveAll));
    let code = std::fs::read_to_string(&unit).unwrap();
    assert!(
        code.contains("CustomersSource:")
            && code.contains("CustomersTable:")
            && code.contains("Conn:"),
        "{code}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A project with one empty form, made where `RS_USEMODULE_KEEP` says, for
/// a run of the real window (the sample of the guide); run with `--ignored`.
#[test]
#[ignore = "slow build"]
fn make_the_gui_project() {
    final_forge::register_languages();
    let Some(dir) = std::env::var_os("RS_USEMODULE_KEEP").map(std::path::PathBuf::from) else {
        return;
    };
    let _ = std::fs::remove_dir_all(&dir);
    let form1 = final_forge::designer::codegen::create_project(&dir, "Form1").unwrap();
    std::fs::write(&form1, "object Form1: Form\n  Left = 200\n  Top = 120\n  Width = 640\n  Height = 420\n  Caption = 'Customers'\nend\n").unwrap();
}

/// What a program does at start-up: the module is loaded first, so the
/// form (with its `Uses` list, which the program ignores) finds the
/// module's data source; the other way round it would not.
#[test]
fn a_program_loads_the_module_before_the_form_that_uses_it() {
    final_forge::register_languages();
    let form = "object Form1: Form\n  Uses.Strings = (\n    'ShopData'\n  )\n  object Grid: DBGrid\n    DataSource = ShopData.CustomersSource\n  end\nend\n";
    let mut app = App::headless();
    let m = ccl::rfm::load(&mut app, MODULE).unwrap();
    let f = ccl::rfm::load(&mut app, form).unwrap();
    assert!(f.warnings.is_empty(), "{:?}", f.warnings);
    let grid = app.find_component(f.root.unwrap(), "Grid").unwrap();
    let source = app
        .find_component(m.root.unwrap(), "CustomersSource")
        .unwrap();
    assert_eq!(
        app.get_dyn(grid)
            .unwrap()
            .get_prop("DataSource")
            .unwrap()
            .as_ref()
            .flatten(),
        Some(source)
    );
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, form).unwrap();
    assert!(
        f.warnings
            .iter()
            .any(|w| w.contains("unresolved reference 'ShopData.CustomersSource'")),
        "{:?}",
        f.warnings
    );
}
