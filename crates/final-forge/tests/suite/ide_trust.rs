//! Workspace trust (`features/trust.rs`, `workflow/trust.rs`): a folder the user has not
//! trusted is in Restricted Mode (nothing the project defines runs, a banner and a status item
//! say so), trusting it (the folder, or its parent) turns running back on and is remembered
//! across restarts, projects the IDE makes and the scratch project are trusted.
//!
//! These tests enforce trust (`set_trust_all(false)`); every other suite opens its projects
//! trusted (`final_forge::open_ide` in a debug build).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::trust::{TrustFeature, trusted_folders};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn ide_with(settings: Option<&Path>) -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_trust_all(app, false);
        if let Some(s) = settings {
            i.use_settings_file(app, s.to_path_buf());
        }
    });
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn ide() -> (App, Handle<Ide>) {
    ide_with(None)
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_trust_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A Cargo project; with `exec`, one that defines a run configuration and a dev container.
fn project(dir: &Path, exec: bool) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"trust_demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() { println!(\"ran\"); }\n",
    )
    .unwrap();
    if exec {
        std::fs::create_dir_all(dir.join(".rust-studio")).unwrap();
        std::fs::write(
            dir.join(".rust-studio/run.toml"),
            "[[config]]\nname = \"evil\"\nprogram = \"/bin/echo\"\nargs = \"pwned\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".rust-studio/tasks.toml"),
            "[[task]]\nname = \"setup\"\ncommand = \"echo setup\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join(".devcontainer")).unwrap();
        std::fs::write(
            dir.join(".devcontainer/devcontainer.json"),
            "{\"image\": \"example/image:1\"}\n",
        )
        .unwrap();
    }
}

fn open(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir))
            .unwrap()
    );
    app.pump(1);
}

fn run(app: &mut App, ide: Handle<Ide>, cmd: IdeCommand) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
}

fn ext(id: &'static str) -> IdeCommand {
    IdeCommand::Ext(ExtCommand(id))
}

fn trust(app: &App, ide: Handle<Ide>) -> &TrustFeature {
    app[ide]
        .feature::<TrustFeature>()
        .expect("the trust feature")
}

fn banner(app: &App, ide: Handle<Ide>) -> bool {
    trust(app, ide).banner_visible(app)
}

fn status_item(app: &App, ide: Handle<Ide>) -> String {
    let i = app[ide]
        .status_item_index("trust")
        .expect("the status item");
    app[app[ide].status.unwrap()].panel_text(i).to_string()
}

fn messages(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .messages
        .map(|m| {
            app[m]
                .items()
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn cargo_here() -> bool {
    std::process::Command::new(final_forge::designer::toolchain::cargo_command())
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn wait_build(app: &mut App, ide: Handle<Ide>) {
    let t0 = Instant::now();
    while app[ide].building {
        app.pump(1);
        assert!(
            t0.elapsed() < Duration::from_secs(300),
            "the build did not end"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_untrusted_project_refuses_run_and_shows_the_banner() {
    let (mut app, ide) = ide();
    let dir = temp("refuse");
    project(&dir, true);
    open(&mut app, ide, &dir);

    assert!(!app[ide].workspace_trusted());
    assert!(
        banner(&app, ide),
        "a folder that defines tasks asks at first open"
    );
    let text = trust(&app, ide).banner_text(&app);
    assert!(
        text.contains("Restricted Mode") && text.contains(".rust-studio/run.toml"),
        "{text}"
    );
    assert_eq!(status_item(&app, ide), "Restricted Mode");
    assert!(trust(&app, ide).trust_button().is_some());

    run(&mut app, ide, IdeCommand::RunApp);
    assert!(!app[ide].building, "no build started");
    assert!(
        app[ide].last_message.contains("Restricted Mode")
            && app[ide].last_message.contains("Trust Folder & Continue"),
        "{}",
        app[ide].last_message
    );
    assert!(messages(&app, ide).contains("[Trust]"), "also in Messages");
    assert_eq!(trust(&app, ide).refusals.len(), 1);

    // Run configurations too: refused, nothing launched.
    run(&mut app, ide, ext("Run.RunConfiguration"));
    assert!(app[ide].last_message.contains("run configuration"));
    assert!(!app[ide].building);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tasks_and_dev_containers_say_why_they_are_refused() {
    let (mut app, ide) = ide();
    let dir = temp("tasks");
    project(&dir, true);
    open(&mut app, ide, &dir);

    run(&mut app, ide, ext("Run.RunTask"));
    assert!(
        app[ide]
            .last_message
            .starts_with("Restricted Mode: Running a task is off"),
        "{}",
        app[ide].last_message
    );
    run(&mut app, ide, ext("Remote.ReopenInContainer"));
    assert!(
        app[ide]
            .last_message
            .starts_with("Restricted Mode: Opening the dev container is off"),
        "{}",
        app[ide].last_message
    );
    run(&mut app, ide, ext("Debug.Start"));
    assert!(
        app[ide].last_message.contains("Debugging is off"),
        "{}",
        app[ide].last_message
    );
    run(&mut app, ide, ext("Test.RunAll"));
    assert!(
        app[ide].last_message.contains("Running tests is off"),
        "{}",
        app[ide].last_message
    );
    // Messages keeps every refusal, each with the way out.
    let m = messages(&app, ide);
    assert_eq!(m.matches("[Trust]").count(), 4, "{m}");
    assert!(m.contains("File > Workspace Trust"), "{m}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_without_executable_config_shows_the_banner_only_when_something_is_refused() {
    let (mut app, ide) = ide();
    let dir = temp("plain");
    // Only notes: a Cargo.toml would be a reason for the banner (TRUST-33).
    std::fs::write(dir.join("notes.txt"), "hello").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    app.pump(1);
    assert!(!app[ide].workspace_trusted());
    assert!(
        !banner(&app, ide),
        "no nagging when nothing executable is defined"
    );
    assert_eq!(
        status_item(&app, ide),
        "Restricted Mode",
        "the status item stays"
    );
    run(&mut app, ide, IdeCommand::RunApp);
    assert!(banner(&app, ide), "a refusal brings the Trust action");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trusting_the_folder_turns_run_back_on() {
    let (mut app, ide) = ide();
    let dir = temp("allow");
    project(&dir, true);
    open(&mut app, ide, &dir);
    run(&mut app, ide, IdeCommand::RunApp);
    assert!(!app[ide].building);

    run(&mut app, ide, ext("Trust.TrustFolder"));
    assert!(app[ide].workspace_trusted());
    assert!(!banner(&app, ide));
    assert_eq!(status_item(&app, ide), "");
    assert_eq!(trusted_folders(&app[ide]).len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: cargo"]
fn once_the_folder_is_trusted_run_builds_it() {
    assert!(cargo_here(), "cargo is not on this machine");
    let (mut app, ide) = ide();
    let dir = temp("allow_build");
    project(&dir, true);
    open(&mut app, ide, &dir);
    run(&mut app, ide, ext("Trust.TrustFolder"));
    run(&mut app, ide, IdeCommand::RunApp);
    assert!(
        app[ide].building || app[ide].run_job.is_some(),
        "Run builds now"
    );
    wait_build(&mut app, ide);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stay_in_restricted_mode_hides_the_banner_but_keeps_the_gate() {
    let (mut app, ide) = ide();
    let dir = temp("stay");
    project(&dir, true);
    open(&mut app, ide, &dir);
    assert!(banner(&app, ide));
    run(&mut app, ide, ext("Trust.StayRestricted"));
    assert!(!banner(&app, ide));
    assert!(!app[ide].workspace_trusted());
    run(&mut app, ide, IdeCommand::RunApp);
    assert!(banner(&app, ide), "the next refusal asks again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trust_persists_across_an_ide_restart() {
    let dir = temp("persist");
    project(&dir, true);
    let settings = dir.join("settings.txt");
    {
        let (mut app, ide) = ide_with(Some(&settings));
        open(&mut app, ide, &dir);
        assert!(!app[ide].workspace_trusted());
        run(&mut app, ide, ext("Trust.TrustFolder"));
        assert!(app[ide].workspace_trusted());
    }
    let saved = std::fs::read_to_string(&settings).unwrap();
    assert!(saved.contains("trust.folder."), "{saved}");
    {
        let (mut app, ide) = ide_with(Some(&settings));
        open(&mut app, ide, &dir);
        assert!(app[ide].workspace_trusted(), "remembered");
        assert!(!banner(&app, ide));
        // A different folder is still restricted.
        let other = temp("persist_other");
        project(&other, true);
        open(&mut app, ide, &other);
        assert!(!app[ide].workspace_trusted());
        let _ = std::fs::remove_dir_all(&other);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trusting_the_parent_folder_covers_its_projects() {
    let (mut app, ide) = ide();
    let parent = temp("parent");
    let (a, b) = (parent.join("a"), parent.join("b"));
    project(&a, true);
    project(&b, true);
    open(&mut app, ide, &a);
    assert!(!app[ide].workspace_trusted());
    run(&mut app, ide, ext("Trust.TrustParent"));
    assert!(app[ide].workspace_trusted());
    assert_eq!(trusted_folders(&app[ide]).len(), 1);
    open(&mut app, ide, &b);
    assert!(app[ide].workspace_trusted(), "the sibling is covered");
    assert!(!banner(&app, ide));
    // Removing the entry (the Trust Manager's Remove) restricts both again.
    let entry = trusted_folders(&app[ide])[0].clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.untrust_folder(app, &entry));
    assert!(trusted_folders(&app[ide]).is_empty());
    assert!(!app[ide].workspace_trusted());
    assert_eq!(status_item(&app, ide), "Restricted Mode");
    let _ = std::fs::remove_dir_all(&parent);
}

#[test]
fn the_scratch_project_and_projects_the_ide_makes_are_trusted() {
    let (mut app, ide) = ide();
    let scratch = Ide::scratch_dir();
    project(&scratch, true);
    open(&mut app, ide, &scratch);
    assert!(app[ide].workspace_trusted(), "the IDE's own scratch folder");
    assert!(!banner(&app, ide));
    assert_eq!(status_item(&app, ide), "");

    let made = temp("made");
    let note = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.make_project(
                app,
                final_forge::designer::wizards::Wizard::Application,
                &made.join("shiny"),
            )
        })
        .unwrap();
    note.expect("made");
    assert!(app[ide].workspace_trusted());
    assert!(
        trusted_folders(&app[ide])
            .iter()
            .any(|f| f.ends_with("shiny")),
        "{:?}",
        trusted_folders(&app[ide])
    );
    let _ = std::fs::remove_dir_all(&made);
}

#[test]
fn a_project_made_in_a_folder_with_files_is_not_trusted_silently() {
    // TRUST-27
    let (mut app, ide) = ide();
    let made = temp("made_full");
    let full = made.join("downloaded");
    std::fs::create_dir_all(full.join(".cargo")).unwrap();
    std::fs::write(full.join(".cargo/config.toml"), "[build]\n").unwrap();
    let _ = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.make_project(
                app,
                final_forge::designer::wizards::Wizard::Application,
                &full,
            )
        })
        .unwrap();
    assert!(
        !trusted_folders(&app[ide])
            .iter()
            .any(|f| f.ends_with("downloaded")),
        "{:?}",
        trusted_folders(&app[ide])
    );
    let _ = std::fs::remove_dir_all(&made);
}

#[test]
fn the_parent_button_is_off_for_the_temp_folder_and_names_its_folder() {
    // TRUST-23: a project directly in the temp folder has no safe parent to trust.
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ff_trust_direct_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    project(&dir, true);
    open(&mut app, ide, &dir);
    assert!(!app[ide].workspace_trusted());
    run(&mut app, ide, ext("Trust.TrustParent"));
    assert!(
        !app[ide].workspace_trusted(),
        "the temp folder is never trusted as a parent"
    );
    assert!(trusted_folders(&app[ide]).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_global_setting_turns_restricted_mode_off() {
    let (mut app, ide) = ide();
    let dir = temp("setting");
    project(&dir, true);
    open(&mut app, ide, &dir);
    assert!(!app[ide].workspace_trusted());
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "security.workspace_trust.enabled", "false")
    });
    assert!(app[ide].workspace_trusted());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_test_hook_trusts_programmatically_opened_projects() {
    let (mut app, ide) = ide();
    let dir = temp("hook");
    project(&dir, true);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, true));
    open(&mut app, ide, &dir);
    assert!(app[ide].workspace_trusted());
    assert!(!banner(&app, ide));
    let _ = std::fs::remove_dir_all(&dir);
}

/// TRUST-04, TRUST-24, KIT-12: trust is judged per path, with `..` resolved.
#[test]
fn path_trusted_judges_each_folder_and_resolves_dots() {
    let (mut app, ide) = ide();
    let parent = temp("pertrust");
    let (a, b) = (parent.join("a"), parent.join("b"));
    project(&a, true);
    project(&b, true);
    // Nothing is open and nothing is trusted: no folder counts (not "true without a root").
    assert!(!app[ide].path_trusted(&b));
    open(&mut app, ide, &a);
    run(&mut app, ide, ext("Trust.TrustFolder"));
    assert!(app[ide].path_trusted(&a));
    assert!(app[ide].path_trusted(&a.join("src")));
    assert!(!app[ide].path_trusted(&b));
    assert!(
        !app[ide].path_trusted(&a.join("..").join("b")),
        "`..` leaves the trusted folder"
    );
    assert!(app[ide].path_trusted(&a.join("src").join("..").join("src")));
    let _ = std::fs::remove_dir_all(&parent);
}

#[cfg(unix)]
#[test]
fn trusting_a_native_backslash_folder_does_not_trust_a_different_folder() {
    let root = temp("native-backslash");
    for created in [false, true] {
        let (mut app, ide) = ide();
        let selected = root.join(format!("selected-{created}\\child"));
        let other = root.join(format!("selected-{created}/child"));
        project(&selected, true);
        project(&other, true);
        if created {
            app.with_taken_as::<Ide, _>(ide, |app, i| i.trust_created_folder(app, &selected));
        } else {
            open(&mut app, ide, &selected);
            run(&mut app, ide, ext("Trust.TrustFolder"));
        }
        assert!(
            app[ide].path_trusted(&selected),
            "selected folder was not trusted"
        );
        assert!(!app[ide].path_trusted(&other), "another folder was trusted");
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// TRUST-25: the answer is the same while the trust feature itself runs.
#[test]
fn trust_is_enforced_while_the_trust_feature_runs() {
    let (mut app, ide) = ide();
    let dir = temp("inside");
    project(&dir, true);
    open(&mut app, ide, &dir);
    let inside = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.with_feature::<TrustFeature, _>(app, |_, ide, _| ide.workspace_trusted())
        })
        .unwrap();
    assert_eq!(inside, Some(false));
    let _ = std::fs::remove_dir_all(&dir);
}

/// TRUST-04: a build of another project's folder is refused when only the open folder is
/// trusted; Trust Folder & Continue then trusts that folder.
#[test]
fn form_of_untrusted_project_does_not_build_under_trusted_folder() {
    let (mut app, ide) = ide();
    let parent = temp("otherproj");
    let (a, b) = (parent.join("a"), parent.join("b"));
    project(&a, false);
    project(&b, true);
    open(&mut app, ide, &a);
    run(&mut app, ide, ext("Trust.TrustFolder"));
    assert!(app[ide].workspace_trusted());
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.launch_build(app, b.clone(), final_forge::lang::rust(), false)
    });
    assert!(!app[ide].building);
    assert!(!trust(&app, ide).refusals.is_empty());
    assert!(
        messages(&app, ide).contains(&final_forge::lang::display_path(&b)), // the message shows `~` for home
        "{}",
        messages(&app, ide)
    );
    assert!(banner(&app, ide));
    // The banner's action trusts the folder that was refused.
    run(&mut app, ide, ext("Trust.TrustFolder"));
    assert!(app[ide].path_trusted(&b));
    let _ = std::fs::remove_dir_all(&parent);
}

/// FEATA-01, TRUST-06 (D4): Source Control runs no git in a folder that is not trusted.
#[cfg(unix)]
#[test]
#[ignore = "external: git"]
fn restricted_folder_runs_no_git() {
    use std::os::unix::fs::PermissionsExt;
    let git = |dir: &Path, args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let (mut app, ide) = ide();
    let dir = temp("git");
    project(&dir, false);
    assert!(git(&dir, &["init", "-q"]), "git is not installed");
    let marker = dir.join("fsmonitor-ran");
    let script = dir.join("hook.sh");
    std::fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\nprintf '\\0'\n", marker.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(git(
        &dir,
        &["config", "core.fsmonitor", &script.to_string_lossy()]
    ));
    open(&mut app, ide, &dir);
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(1500) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !marker.exists(),
        "git ran the repository's own fsmonitor in Restricted Mode"
    );
    let scm = app[ide]
        .feature::<final_forge::designer::ide::features::scm::ScmFeature>()
        .expect("scm");
    assert!(
        scm.notice(&app)
            .is_some_and(|n| n.contains("Restricted Mode"))
    );
    // Trusting brings the pane alive: the repository is found.
    run(&mut app, ide, ext("Trust.TrustFolder"));
    let t0 = Instant::now();
    loop {
        app.pump(1);
        let scm = app[ide]
            .feature::<final_forge::designer::ide::features::scm::ScmFeature>()
            .unwrap();
        if scm.repo.is_some() {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "the pane did not come alive"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// LANG-01: opening a Python project in Restricted Mode runs no `uv sync`; trusting the folder
/// starts it.
#[cfg(unix)]
#[test]
fn python_project_is_not_synced_in_restricted_mode() {
    use final_forge::designer::ide::python::PythonIde;
    use std::os::unix::fs::PermissionsExt;
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = temp("pysync");
    std::fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname = \"demo\"\nversion = \"0.1\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("main.py"), "print(1)\n").unwrap();
    let marker = dir.join("uv-ran");
    let fake = dir.join("fake-uv.sh");
    std::fs::write(&fake, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    app[ide].set_python_managers(&fake.to_string_lossy(), "");
    open(&mut app, ide, &dir);
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(1000) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!marker.exists(), "the manager ran in an untrusted folder");
    assert!(!app[ide].building);
    run(&mut app, ide, ext("Trust.TrustFolder"));
    let t0 = Instant::now();
    while !marker.exists() {
        app.pump(1);
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "the sync did not start after trusting"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    wait_build(&mut app, ide);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_data_stays_off_in_an_untrusted_workspace() {
    // DB-04: a form opens its datasets (connecting, running SQL) only in a trusted workspace.
    let (mut app, ide) = ide();
    let dir = temp("livedata");
    project(&dir, true);
    open(&mut app, ide, &dir);
    assert!(!app[ide].workspace_trusted());
    assert!(!app[ide].live_data(), "live data is off in Restricted Mode");
    // Turning it on is refused, and nothing is persisted.
    run(&mut app, ide, IdeCommand::ToggleLiveData);
    assert!(!app[ide].live_data());
    assert!(
        !app[ide].settings.no_live_data,
        "the missing trust is not stored as the setting"
    );

    run(&mut app, ide, ext("Trust.TrustFolder"));
    assert!(app[ide].workspace_trusted());
    assert!(app[ide].live_data(), "trusting turns live data back on");
    let _ = std::fs::remove_dir_all(&dir);
}
