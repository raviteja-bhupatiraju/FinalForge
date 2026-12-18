//! Opening a project made with Final Forge 0.1.0, which named the library RCL: the IDE asks once, lists the files,
//! keeps a copy of each and updates them on Yes; No changes nothing (`designer/ide/ccl_upgrade_ui.rs`).

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use std::path::{Path, PathBuf};

fn v010_project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ff_ccl_upgrade_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(
        d.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nrcl = { path = \"C:/FinalForge/rcl/crates/rcl\" }\n",
    )
    .unwrap();
    std::fs::write(
        d.join("src/main.rs"),
        "use rcl::prelude::*;\n\nfn main() {}\n",
    )
    .unwrap();
    std::fs::write(d.join("src/look.rcls"), "Button { color: red }\n").unwrap();
    d
}

fn ide(answer: ModalResult) -> (App, Handle<Ide>) {
    final_forge::designer::ide::features::set_extra_features(None);
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.prompt_answer = Some(answer);
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn open(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
}

fn upgrade_prompts(app: &mut App) -> Vec<String> {
    let ws = app.widgetset_as::<TextWidgetset>().unwrap();
    ws.prompts
        .iter()
        .filter(|p| p.starts_with("Update the project to CCL"))
        .cloned()
        .collect()
}

#[test]
fn yes_updates_the_project_after_a_backup() {
    let d = v010_project("yes");
    let (mut app, ide) = ide(ModalResult::Yes);
    open(&mut app, ide, &d);
    let asked = upgrade_prompts(&mut app);
    assert_eq!(asked.len(), 1, "{asked:?}");
    for f in [
        "Cargo.toml",
        "src/look.rcls -> src/look.ccls",
        "src/main.rs",
    ] {
        assert!(asked[0].contains(f), "{f} is not listed: {}", asked[0]);
    }
    let cargo = std::fs::read_to_string(d.join("Cargo.toml")).unwrap();
    assert!(
        cargo.contains("ccl = {") && !cargo.contains("rcl"),
        "{cargo}"
    );
    assert!(
        std::fs::read_to_string(d.join("src/main.rs"))
            .unwrap()
            .starts_with("use ccl::prelude::*;")
    );
    assert!(d.join("src/look.ccls").is_file() && !d.join("src/look.rcls").exists());
    let backup = d.join(".forge").join(forge_core::ccl_upgrade::BACKUP_DIR);
    assert!(
        std::fs::read_to_string(backup.join("src/main.rs"))
            .unwrap()
            .starts_with("use rcl::")
    );
    // Opened again: nothing is left to update, so nothing is asked.
    open(&mut app, ide, &d);
    assert_eq!(upgrade_prompts(&mut app).len(), 1);
}

#[test]
fn no_changes_nothing_and_is_not_asked_again_in_the_session() {
    let d = v010_project("no");
    let (mut app, ide) = ide(ModalResult::No);
    open(&mut app, ide, &d);
    assert_eq!(upgrade_prompts(&mut app).len(), 1);
    assert!(
        std::fs::read_to_string(d.join("Cargo.toml"))
            .unwrap()
            .contains("rcl = {")
    );
    assert!(
        d.join("src/look.rcls").is_file()
            && !d
                .join(".forge")
                .join(forge_core::ccl_upgrade::BACKUP_DIR)
                .exists()
    );
    open(&mut app, ide, &d);
    assert_eq!(upgrade_prompts(&mut app).len(), 1, "asked once");
}

#[test]
fn a_project_on_ccl_is_not_asked_about() {
    let d = v010_project("current");
    let up = forge_core::ccl_upgrade::Upgrade::plan(&d, &[]).unwrap();
    up.apply(&up.backup_dir()).unwrap();
    let (mut app, ide) = ide(ModalResult::Yes);
    open(&mut app, ide, &d);
    assert!(upgrade_prompts(&mut app).is_empty());
}
