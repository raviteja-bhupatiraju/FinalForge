//! A missing rust-analyzer or an old Rust, headless: the IDE says in plain
//! words what happened and what to do (the menu item and the command to
//! run by hand), asks once, and the fix runs `rustup` and starts the
//! language server again.  (rustup itself is never run here: the tests see
//! the commands it would get.)

use std::cell::RefCell;
use std::rc::Rc;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::ExtCommand;
use final_forge::designer::ide::features::toolchain::{self, ToolchainFeature};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::toolchain::Problem;

/// The steps of each run the hook saw: (program, arguments).
type Runs = Rc<RefCell<Vec<Vec<(&'static str, Vec<String>)>>>>;

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn fresh() -> (App, Handle<Ide>) {
    ide()
}

fn lines(app: &App, list: Option<Handle<ListBox>>) -> String {
    list.map(|l| {
        app[l]
            .items()
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })
    .unwrap_or_default()
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(2);
}

fn missing_analyzer() -> Problem {
    Problem::ComponentMissing {
        component: "rust-analyzer".into(),
        toolchain: Some("stable-x86_64-pc-windows-msvc".into()),
    }
}

#[test]
fn the_tools_menu_has_the_two_fixes() {
    final_forge::register_languages();
    use final_forge::designer::ide::features::IdeFeature;
    let specs = ToolchainFeature::default().commands();
    let find = |id: &str| {
        specs
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{id} is a command"))
    };
    let (install, update) = (find(toolchain::INSTALL), find(toolchain::UPDATE));
    assert_eq!(
        (install.caption.replace('&', ""), install.menu),
        ("Install rust-analyzer".to_string(), "&Tools")
    );
    assert_eq!(
        (update.caption.replace('&', ""), update.menu),
        ("Update Rust Toolchain...".to_string(), "&Tools")
    );
}

#[test]
fn install_rust_analyzer_adds_the_components_and_update_runs_rustup_update() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let seen: Runs = Rc::default();
    let s = seen.clone();
    toolchain::set_run_hook(Some(Box::new(move |steps| {
        s.borrow_mut().push(steps.to_vec())
    })));
    // (The scripted dialogs answer with their first button: Yes.)
    run(&mut app, ide, toolchain::INSTALL);
    run(&mut app, ide, toolchain::UPDATE);
    toolchain::set_run_hook(None);
    let seen = seen.borrow();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        seen[0],
        vec![(
            "rustup",
            ["component", "add", "rust-analyzer", "rustfmt", "clippy"]
                .map(String::from)
                .to_vec()
        )]
    );
    assert_eq!(
        seen[1][0],
        ("rustup", vec!["update".to_string(), "stable".to_string()])
    );
    assert_eq!(
        seen[1][1].1[..2],
        ["component".to_string(), "add".to_string()]
    );
}

#[test]
fn a_missing_rust_analyzer_is_explained_once_with_the_fix_and_the_manual_command() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let ran: Runs = Rc::default();
    let r = ran.clone();
    toolchain::set_run_hook(Some(Box::new(move |steps| {
        r.borrow_mut().push(steps.to_vec())
    })));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.toolchain_problem(app, missing_analyzer()));
    app.pump(3);
    // The server's panel and the status bar say it, and the click installs.
    let status = app[ide].status.unwrap();
    let panels: Vec<String> = (0..app[status].panels().len())
        .map(|k| app[status].panel_text(k).to_string())
        .collect();
    assert!(
        panels.iter().any(|p| p == toolchain::MISSING_PANEL),
        "{panels:?}"
    );
    let out = lines(&app, app[ide].output);
    assert!(
        out.contains(
            "rust-analyzer is not installed for the Rust toolchain 'stable-x86_64-pc-windows-msvc'"
        ),
        "{out}"
    );
    assert!(
        out.contains("Tools > Install rust-analyzer")
            && out.contains("rustup component add rust-analyzer"),
        "{out}"
    );
    // The question was asked (and answered Yes by the script): the fix ran.
    assert_eq!(ran.borrow().len(), 1);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.lsp_panel_clicked(app))
            .unwrap()
    );
    assert_eq!(ran.borrow().len(), 2, "a click on the status bar installs");
    // Said once: the same problem again adds nothing to Output and asks nothing.
    let before = lines(&app, app[ide].output);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.toolchain_problem(app, missing_analyzer()));
    app.pump(3);
    assert_eq!(lines(&app, app[ide].output), before);
    assert_eq!(ran.borrow().len(), 2);
    toolchain::set_run_hook(None);
    assert!(
        app[ide]
            .feature::<ToolchainFeature>()
            .unwrap()
            .missing
            .contains(&"rust-analyzer")
    );
}

#[test]
fn a_build_that_fails_for_an_old_rust_says_what_is_needed_and_how_to_upgrade() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    toolchain::set_run_hook(Some(Box::new(|_| {})));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.toolchain_note_line(app, "error: package `ccl v0.1.0` cannot be built because it requires rustc 1.98 or newer, while the currently active rustc version is 1.80.0");
        i.toolchain_build_failed(app);
    });
    app.pump(3);
    toolchain::set_run_hook(None);
    let messages = lines(&app, app[ide].messages);
    assert!(
        messages.contains("This project needs Rust 1.98 or newer, but Rust 1.80.0 is installed"),
        "{messages}"
    );
    assert!(
        messages.contains("Tools > Update Rust Toolchain")
            && messages.contains("rustup update stable"),
        "{messages}"
    );
    // An ordinary failure adds no such explanation.
    let (mut app, ide) = fresh();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.toolchain_note_line(app, "error[E0425]: cannot find value `x` in this scope");
        i.toolchain_build_failed(app);
    });
    assert!(!lines(&app, app[ide].messages).contains("Update Rust Toolchain"));
}

#[test]
fn rustfmt_and_clippy_missing_at_the_first_run_are_asked_about_once_not_at_every_start() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("rs_toolchain_once_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.txt");
    let ran: Rc<RefCell<usize>> = Rc::default();
    let r = ran.clone();
    toolchain::set_run_hook(Some(Box::new(move |_| *r.borrow_mut() += 1)));
    for start in 1..=2 {
        let (mut app, ide) = fresh();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.with_feature::<ToolchainFeature, _>(app, |f, ide, app| {
                f.checked(ide, app, vec!["rustfmt", "clippy"])
            })
        });
        assert_eq!(
            *ran.borrow(),
            1,
            "asked at the first start only (start {start})"
        );
    }
    toolchain::set_run_hook(None);
    let _ = std::fs::remove_dir_all(&dir);
}
