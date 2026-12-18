//! VS Code beside the IDE, headless: the File > VS Code commands and
//! their keys, finding VS Code (in folders the test makes), the command
//! lines it is started with (recorded, nothing is started), the starter
//! `.vscode` folder; and the project folder watch: a clean tab reloads
//! when the file changes on disk, a modified one gets the bar, the IDE's
//! own saves are not taken for outside changes, bursts arrive as one.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{DiskAction, Ide, IdeCommand, command_key};
use final_forge::keys;
use final_forge::workflow::vscode::{self, Env, Flavor, Launch};
use final_forge::workflow::watch::{Batch, Change, Debouncer, DirWatcher, Event};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_vscode_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A Cargo project with `src/main.rs`.
fn project(name: &str) -> PathBuf {
    let dir = temp(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"hello-app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let answer = 42;\n    println!(\"{answer}\");\n}\n",
    )
    .unwrap();
    dir
}

/// A VS Code install as the Windows user installer leaves it, under
/// `local`: `bin/code.cmd` running `Code.exe` with a versioned `cli.js`.
fn fake_user_install(local: &Path) -> PathBuf {
    let home = local.join("Programs").join("Microsoft VS Code");
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::create_dir_all(home.join("6d62b1d5da/resources/app/out")).unwrap();
    std::fs::write(home.join("Code.exe"), "").unwrap();
    std::fs::write(home.join("6d62b1d5da/resources/app/out/cli.js"), "").unwrap();
    let cmd = home.join("bin").join("code.cmd");
    std::fs::write(
        &cmd,
        "@echo off\r\nsetlocal\r\nset VSCODE_DEV=\r\nset ELECTRON_RUN_AS_NODE=1\r\n\"%~dp0..\\Code.exe\" \"%~dp0..\\6d62b1d5da\\resources\\app\\out\\cli.js\" %*\r\nIF %ERRORLEVEL% NEQ 0 EXIT /b %ERRORLEVEL%\r\nendlocal\r\n",
    )
    .unwrap();
    cmd
}

fn windows_env(local: &Path) -> Env {
    Env {
        local_app_data: Some(local.to_path_buf()),
        pathext: Some(".EXE;.CMD".into()),
        windows: true,
        root: PathBuf::from("/"),
        ..Default::default()
    }
}

/// Records the launches instead of starting VS Code.
fn record_launches(app: &mut App, ide: Handle<Ide>, env: Env) -> Rc<RefCell<Vec<Launch>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app[ide].set_vscode_env(env);
    app[ide].set_vscode_launcher(move |launch| {
        l.borrow_mut().push(launch.clone());
        Ok(())
    });
    log
}

/// Runs the message loop until `done` holds; how long that took.
fn pump_until(app: &mut App, ms: u64, mut done: impl FnMut(&mut App) -> bool) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        app.process_messages();
        // The real message loop goes idle between messages: the Projects tree is re-read by a
        // worker thread whose answer is taken in on the idle tick.
        app.idle();
        if done(app) {
            return Some(start.elapsed());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    None
}

/// Writes `text` to `path` as another program would, with a modification
/// time of its own (some file systems keep only coarse times).
fn write_outside(path: &Path, text: &str, bump_secs: u64) {
    std::fs::write(path, text).unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(std::time::SystemTime::now() + Duration::from_secs(bump_secs))
        .unwrap();
}

/// The watcher's thread got going (an event racing its start is lost).
fn settle() {
    std::thread::sleep(Duration::from_millis(150));
}

// ---- commands and keys ------------------------------------------------------------

#[test]
fn the_vscode_commands_are_in_the_file_menu_with_keys_in_every_profile() {
    let (mut app, ide) = ide();
    let list: Vec<(IdeCommand, String)> = app[ide]
        .command_list()
        .iter()
        .map(|c| (c.cmd, c.name.clone()))
        .collect();
    for cmd in [
        IdeCommand::OpenProjectInVsCode,
        IdeCommand::OpenInVsCode,
        IdeCommand::OpenFormText,
    ] {
        let (_, name) = list
            .iter()
            .find(|c| c.0 == cmd)
            .unwrap_or_else(|| panic!("{cmd:?} is not a command"));
        assert!(name.contains("VS Code"), "{name}");
    }
    for p in keys::builtin_profiles() {
        app.with_taken_as::<Ide, _>(ide, |app, x| x.use_key_profiles(app, &p.name, &p.name));
        for cmd in [IdeCommand::OpenProjectInVsCode, IdeCommand::OpenInVsCode] {
            assert!(
                app[ide].shortcut_of(cmd).key.is_some(),
                "{}: {} has no key",
                p.name,
                command_key(cmd)
            );
        }
    }
    app.with_taken_as::<Ide, _>(ide, |app, x| {
        x.use_key_profiles(app, keys::DEFAULT_IDE, keys::DEFAULT_EDITOR)
    });
    assert_eq!(
        app[ide].shortcut_of(IdeCommand::OpenProjectInVsCode),
        ShortCut::parse("Shift+Ctrl+Alt+V").unwrap()
    );
    assert_eq!(
        app[ide].shortcut_of(IdeCommand::OpenInVsCode),
        ShortCut::parse("Shift+Alt+V").unwrap()
    );
}

// ---- finding VS Code ----------------------------------------------------------------

#[test]
fn vscode_is_found_on_the_path_then_where_its_installers_put_it() {
    let dir = temp("locate");
    let local = dir.join("local");
    let cmd = fake_user_install(&local);
    // The user installer's folder.
    let env = windows_env(&local);
    let found = vscode::locate(&env, "").expect("the user install");
    assert_eq!(
        (found.cli.as_path(), found.flavor),
        (cmd.as_path(), Flavor::Stable)
    );
    // `code` on PATH comes first.
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("code.cmd"), "@echo off\r\n").unwrap();
    let on_path = Env {
        path: Some(std::env::join_paths([&bin]).unwrap()),
        ..env.clone()
    };
    assert_eq!(
        vscode::locate(&on_path, "").unwrap().cli,
        bin.join("code.cmd")
    );
    // Program Files, Insiders, then VSCodium.
    let pf = dir.join("pf");
    let codium = pf.join("VSCodium").join("bin").join("codium.cmd");
    std::fs::create_dir_all(codium.parent().unwrap()).unwrap();
    std::fs::write(&codium, "").unwrap();
    let only_codium = Env {
        program_files: vec![pf.clone()],
        ..windows_env(&dir.join("none"))
    };
    assert_eq!(
        vscode::locate(&only_codium, "").map(|c| c.flavor),
        Some(Flavor::Codium)
    );
    let insiders = pf
        .join("Microsoft VS Code Insiders")
        .join("bin")
        .join("code-insiders.cmd");
    std::fs::create_dir_all(insiders.parent().unwrap()).unwrap();
    std::fs::write(&insiders, "").unwrap();
    assert_eq!(
        vscode::locate(&only_codium, "").map(|c| c.flavor),
        Some(Flavor::Insiders)
    );
    // The External editor setting: an editor of the family is used, another is not.
    assert_eq!(
        vscode::locate(&only_codium, &codium.to_string_lossy()).map(|c| c.flavor),
        Some(Flavor::Codium)
    );
    assert_eq!(
        vscode::locate(&only_codium, "notepad").map(|c| c.flavor),
        Some(Flavor::Insiders)
    );
    // Nothing anywhere.
    assert_eq!(vscode::locate(&windows_env(&dir.join("none")), ""), None);
    // Linux and macOS folders (under a root of the test's).
    let unix = Env {
        root: dir.join("root"),
        windows: false,
        ..Default::default()
    };
    let share = dir.join("root/usr/share/code/bin/code");
    std::fs::create_dir_all(share.parent().unwrap()).unwrap();
    std::fs::write(&share, "").unwrap();
    assert_eq!(vscode::locate(&unix, "").unwrap().cli, share);
    let mac = Env {
        root: dir.join("mac"),
        mac: true,
        ..Default::default()
    };
    let app_cli =
        dir.join("mac/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code");
    std::fs::create_dir_all(app_cli.parent().unwrap()).unwrap();
    std::fs::write(&app_cli, "").unwrap();
    assert_eq!(vscode::locate(&mac, "").unwrap().cli, app_cli);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_cmd_is_started_as_code_exe_with_its_cli_js_and_no_console() {
    let dir = temp("launch");
    let cmd = fake_user_install(&dir.join("local"));
    let code = vscode::locate(&windows_env(&dir.join("local")), "").unwrap();
    let launch = vscode::launch_for(&code, vscode::project_args(&dir));
    let home = cmd.parent().unwrap().parent().unwrap();
    assert_eq!(launch.program, home.join("Code.exe"));
    assert_eq!(
        Path::new(&launch.args[0]),
        home.join("6d62b1d5da/resources/app/out/cli.js")
    );
    assert_eq!(launch.args[1], dir.display().to_string());
    assert!(
        launch
            .env
            .contains(&("ELECTRON_RUN_AS_NODE".to_string(), "1".to_string()))
    );
    // A batch file of another shape runs as it is.
    let other = dir.join("other.cmd");
    std::fs::write(&other, "@echo off\r\nstart code %*\r\n").unwrap();
    let plain = vscode::launch_for(
        &vscode::VsCode {
            cli: other.clone(),
            flavor: Flavor::Stable,
        },
        vec!["x".into()],
    );
    assert_eq!((plain.program, plain.args), (other, vec!["x".to_string()]));
    // This machine's own VS Code, when it has one (nothing is started).
    if let Some(real) = vscode::locate(&Env::current(), "") {
        let l = vscode::launch_for(&real, vec!["--version".into()]);
        assert!(l.program.is_file(), "{l:?}");
        eprintln!(
            "this machine's VS Code ({}): {}",
            real.flavor.name(),
            l.command_line()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the commands ---------------------------------------------------------------------

#[test]
fn open_project_and_file_in_vscode_save_first_and_pass_the_caret() {
    let (mut app, ide) = ide();
    let dir = project("open");
    let tools = temp("open_tools");
    fake_user_install(&tools);
    let log = record_launches(&mut app, ide, windows_env(&tools));
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.open_file(app, &main, Some(TextPos::new(2, 4)));
    });
    // An unsaved edit goes to disk before VS Code opens the file.
    let editor = app[ide].docs[0].editor;
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "// x\n"));
    app.pump(2);
    let caret = app[editor].caret();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenInVsCode));
    assert!(
        std::fs::read_to_string(&main).unwrap().contains("// x"),
        "saved before the hand-off"
    );
    assert!(!app[editor].modified());
    let file = log.borrow().last().cloned().expect("VS Code was started");
    let args = &file.args[1..];
    assert_eq!(
        args[0],
        dir.display().to_string(),
        "the project's window: {args:?}"
    );
    assert_eq!(args[1], "-g");
    assert_eq!(
        args[2],
        format!("{}:{}:{}", main.display(), caret.line + 1, caret.col + 1)
    );
    // The starter .vscode folder was offered (and taken: the dialog's first answer).
    let tasks = std::fs::read_to_string(dir.join(".vscode/tasks.json")).unwrap();
    assert!(
        tasks.contains("cargo") && tasks.contains("$rustc"),
        "{tasks}"
    );
    assert!(
        std::fs::read_to_string(dir.join(".vscode/launch.json"))
            .unwrap()
            .contains("--bin=hello-app")
    );
    assert!(
        std::fs::read_to_string(dir.join(".vscode/extensions.json"))
            .unwrap()
            .contains("rust-lang.rust-analyzer")
    );
    // The user's own files are never overwritten.
    std::fs::write(dir.join(".vscode/tasks.json"), "mine").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::OpenProjectInVsCode)
    });
    assert_eq!(
        std::fs::read_to_string(dir.join(".vscode/tasks.json")).unwrap(),
        "mine"
    );
    let project = log.borrow().last().cloned().unwrap();
    assert_eq!(
        project.args[1..],
        [dir.display().to_string()],
        "code <folder>: an open window of it comes forward"
    );
    assert_eq!(app[ide].last_vscode_launch(), Some(&project));
    assert!(
        app[ide].last_message.starts_with("Opened "),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&tools);
}

#[test]
fn without_vscode_the_download_page_is_offered() {
    let (mut app, ide) = ide();
    let dir = project("missing");
    let log = record_launches(&mut app, ide, windows_env(&dir.join("nothing")));
    let urls = Rc::new(RefCell::new(Vec::<String>::new()));
    let u = urls.clone();
    app[ide].set_url_opener(move |url| {
        u.borrow_mut().push(url.to_string());
        true
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.execute(app, IdeCommand::OpenProjectInVsCode);
    });
    assert!(log.borrow().is_empty());
    assert_eq!(urls.borrow().as_slice(), [vscode::DOWNLOAD_URL]);
    assert!(
        app[ide].last_message.contains("not found"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the folder watch -----------------------------------------------------------------

/// A plain folder (no language server) with `a.txt` open in a tab.
fn watched(name: &str) -> (App, Handle<Ide>, PathBuf, PathBuf) {
    let (mut app, ide) = ide();
    let dir = temp(name);
    let file = dir.join("a.txt");
    std::fs::write(&file, "one\ntwo\nthree\nfour\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        i.open_file(app, &file, Some(TextPos::new(3, 2)));
    });
    assert!(
        app[ide].disk_watch_mechanism().is_some(),
        "the folder is watched"
    );
    settle();
    (app, ide, dir, file)
}

#[test]
fn a_clean_tab_reloads_soon_after_the_file_changes_on_disk() {
    let (mut app, ide, dir, file) = watched("reload");
    let editor = app[ide].docs[0].editor;
    write_outside(&file, "one\nTWO\nthree\nfour\n", 5);
    let took = pump_until(&mut app, 3000, |app| {
        app[editor].text() == "one\nTWO\nthree\nfour\n"
    })
    .expect("reloaded");
    eprintln!(
        "outside change taken in after {took:?} ({})",
        app[ide].disk_watch_mechanism().unwrap()
    );
    assert!(took < Duration::from_millis(500), "{took:?}");
    assert!(!app[editor].modified());
    assert_eq!(
        app[editor].caret(),
        TextPos::new(3, 2),
        "the caret stays where the lines did not change"
    );
    assert!(app[ide].disk_bar_text(&file).is_none());
    assert!(
        app[ide].last_message.starts_with("Reloaded"),
        "{}",
        app[ide].last_message
    );
    // One undo brings the old text back.
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.undo(app));
    assert_eq!(app[editor].text(), "one\ntwo\nthree\nfour\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_modified_tab_gets_the_bar_instead_and_its_buttons_work() {
    let (mut app, ide, dir, file) = watched("conflict");
    let editor = app[ide].docs[0].editor;
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "mine "));
    app.pump(2);
    let mine = app[editor].text();
    write_outside(&file, "theirs\n", 5);
    pump_until(&mut app, 3000, |app| {
        app[ide].disk_bar_text(&file).is_some()
    })
    .expect("the bar");
    assert!(
        app[ide]
            .disk_bar_text(&file)
            .unwrap()
            .contains("changed on disk")
    );
    assert_eq!(app[editor].text(), mine, "nothing is lost");
    // Keep Mine: the bar goes, the edits stay.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.disk_bar_action(app, &file, DiskAction::KeepMine)
    });
    assert!(app[ide].disk_bar_text(&file).is_none());
    assert_eq!(app[editor].text(), mine);
    // Another change, and Reload this time.
    write_outside(&file, "theirs again\n", 10);
    pump_until(&mut app, 3000, |app| {
        app[ide].disk_bar_text(&file).is_some()
    })
    .expect("the bar again");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.disk_bar_action(app, &file, DiskAction::Reload)
    });
    assert_eq!(app[editor].text(), "theirs again\n");
    assert!(!app[editor].modified());
    assert!(app[ide].disk_bar_text(&file).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ides_own_saves_are_not_taken_for_outside_changes() {
    let (mut app, ide, dir, file) = watched("selfwrite");
    let editor = app[ide].docs[0].editor;
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "saved "));
    app.pump(2);
    let before = app[ide].disk_batches();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    // Typed on right after the save, before the watch reports it.
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "more "));
    let text = app[editor].text();
    pump_until(&mut app, 2000, |app| app[ide].disk_batches() > before).expect("the save was seen");
    pump_until(&mut app, 300, |_| false);
    assert_eq!(app[editor].text(), text, "not reloaded");
    assert!(app[editor].modified());
    assert!(
        app[ide].disk_bar_text(&file).is_none(),
        "no bar for the IDE's own write"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deleted_renamed_and_new_files_are_followed() {
    let (mut app, ide, dir, file) = watched("files");
    // A new file shows in the Projects tree.
    std::fs::write(dir.join("new.txt"), "x").unwrap();
    let tv = app[ide].explorer.unwrap();
    pump_until(&mut app, 3000, |app| {
        app[tv].items().find("new.txt").is_some()
    })
    .expect("the tree shows new.txt");
    // A rename: the tab follows the file.
    let moved = dir.join("b.txt");
    std::fs::rename(&file, &moved).unwrap();
    pump_until(&mut app, 3000, |app| app[ide].docs[0].path == moved)
        .expect("the tab follows the rename");
    let page = app[ide].docs[0].page;
    assert_eq!(app[page].caption(), "b.txt");
    // A delete: the text stays, as unsaved, and the bar says so.
    std::fs::remove_file(&moved).unwrap();
    pump_until(&mut app, 3000, |app| {
        app[ide].disk_bar_text(&moved).is_some()
    })
    .expect("the deleted bar");
    assert!(app[ide].disk_bar_text(&moved).unwrap().contains("deleted"));
    let editor = app[ide].docs[0].editor;
    assert!(
        app[editor].modified(),
        "closing asks, so the text is not lost"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    assert!(moved.exists(), "Save writes it again");
    assert!(app[ide].disk_bar_text(&moved).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_form_reloads_in_the_designer_when_its_file_changes() {
    let (mut app, ide) = ide();
    let dir = temp("form");
    let rfm = dir.join("unit1.rfm");
    std::fs::write(
        &rfm,
        "object Form1: Form\n  object Button1: Button\n  end\nend\n",
    )
    .unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.load(app, &rfm.to_string_lossy()));
        i.set_project_root(app, Some(dir.clone()));
    });
    settle();
    write_outside(
        &rfm,
        "object Form1: Form\n  object Button1: Button\n  end\n  object Edit1: Edit\n  end\nend\n",
        5,
    );
    let root = app[ide].design_root.unwrap();
    pump_until(&mut app, 3000, |app| {
        app.find_component(app[ide].design_root.unwrap_or(root), "Edit1")
            .is_some()
    })
    .expect("the designer reloaded the form");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- bursts ---------------------------------------------------------------------------

#[test]
fn bursts_of_changes_merge_into_one_batch() {
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let mut d = Debouncer::new(Duration::from_millis(50), Duration::from_millis(300));
    let (a, tmp) = (PathBuf::from("/p/a.rs"), PathBuf::from("/p/a.rs.tmp"));
    // A save through a temporary file: the temporary comes and goes, the
    // file is removed and created again.
    d.push(Event::Path(tmp.clone(), Change::Created), ms(0));
    d.push(Event::Path(tmp.clone(), Change::Modified), ms(1));
    d.push(Event::Path(a.clone(), Change::Removed), ms(2));
    d.push(Event::Path(tmp.clone(), Change::Removed), ms(3));
    d.push(Event::Path(a.clone(), Change::Created), ms(4));
    assert_eq!(d.take(ms(20)), None, "not quiet yet");
    assert_eq!(
        d.take(ms(60)),
        Some(Batch {
            changes: vec![(a.clone(), Change::Modified)],
            rescan: false
        })
    );
    assert_eq!(d.take(ms(500)), None, "nothing pending");
    // A file written without pause is still reported, at the latest after the longest wait.
    for i in 0..20 {
        d.push(Event::Path(a.clone(), Change::Modified), ms(1000 + i * 20));
    }
    assert!(d.take(ms(1290)).is_none());
    assert!(d.take(ms(1300)).is_some(), "the longest wait");

    // A real folder: ten quick writes arrive as one or two batches.
    let dir = temp("burst");
    let batches = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Batch>::new()));
    let b = batches.clone();
    let _w = DirWatcher::start(&dir, move |batch| b.lock().unwrap().push(batch)).unwrap();
    settle();
    for i in 0..10 {
        std::fs::write(dir.join("f.txt"), format!("{i}")).unwrap();
    }
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::write(dir.join("target/ignored.o"), "x").unwrap();
    let start = Instant::now();
    while batches.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(300));
    let got = batches.lock().unwrap().clone();
    assert!(!got.is_empty() && got.len() <= 2, "{got:?}");
    let paths: Vec<&PathBuf> = got
        .iter()
        .flat_map(|b| b.changes.iter().map(|(p, _)| p))
        .collect();
    assert!(paths.iter().any(|p| p.ends_with("f.txt")), "{paths:?}");
    assert!(
        !paths.iter().any(|p| p.starts_with(dir.join("target"))),
        "target/ is ignored: {paths:?}"
    );
    drop(_w);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn revert_of_a_deleted_file_reports_could_not_read() {
    let (mut app, ide, dir, file) = watched("revert_unreadable");
    std::fs::remove_file(&file).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.revert(app));
    assert!(
        app[ide].last_message.starts_with("Could not read"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_outside_change_keeps_a_user_chosen_encoding() {
    let (mut app, ide, dir, file) = watched("keep_charset");
    let editor = app[ide].docs[0].editor;
    // The tab was reopened as Shift JIS.
    app[ide].docs[0].ec.user_charset = true;
    app[ide].docs[0].format.encoding = encoding_rs::SHIFT_JIS;
    let (bytes, _, _) = encoding_rs::SHIFT_JIS.encode("\u{65e5}\u{672c}\u{8a9e}\n");
    std::fs::write(&file, &bytes).unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
    f.set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.doc_changed_on_disk(app, 0));
    assert_eq!(app[editor].text(), "\u{65e5}\u{672c}\u{8a9e}\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_files_the_folder_watch_leaves_out_are_still_checked() {
    let (mut app, ide) = ide();
    let dir = temp("left_out");
    std::fs::write(dir.join(".gitignore"), "/out/\n").unwrap();
    let files = ["out/log.txt", "target/note.txt"].map(|f| dir.join(f));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.clone()));
        for f in &files {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "one\n").unwrap();
            i.open_file(app, f, None);
        }
    });
    settle();
    for (i, f) in files.iter().enumerate() {
        let editor = app[ide].docs[i].editor;
        write_outside(f, "two\n", 5);
        pump_until(&mut app, 10_000, |app| app[editor].text() == "two\n")
            .unwrap_or_else(|| panic!("{} was not reloaded", f.display()));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_root_stays_watched_once_when_the_active_root_changes() {
    let (mut app, ide) = ide();
    let base = temp("root_switch");
    let [a, b] = ["alpha", "beta"].map(|n| {
        let dir = base.join(n);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        dir
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(a.clone()));
        assert!(i.add_root_folder(app, &b));
    });
    // There and back: both switches keep one watch per root.
    for active in [&b, &a] {
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.set_active_root(app, active))
                .unwrap()
        );
        settle();
        for root in [&a, &b] {
            let before = app[ide].disk_batches();
            write_outside(&root.join("a.txt"), "changed\n", 5);
            pump_until(&mut app, 3000, |app| app[ide].disk_batches() > before)
                .unwrap_or_else(|| panic!("{} is not watched", root.display()));
            // A second watch of the same folder would report the burst again.
            pump_until(&mut app, 700, |_| false);
            assert_eq!(app[ide].disk_batches(), before + 1, "{}", root.display());
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}
