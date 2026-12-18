//! Hot exit and scratch files, with the real IDE: unsaved buffers are mirrored to recovery
//! files while you type, survive a crash (an IDE dropped without closing), come back through
//! the Restore Unsaved Changes dialog (never over a file that changed on disk without
//! saying so), and scratch files are throwaway files outside every project.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::checklst::CheckListBox;
use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::a11y::audit;
use final_forge::designer::ide::features::hotexit::{self, HotExitFeature, store};
use final_forge::designer::ide::features::scratch;
use final_forge::designer::ide::features::{self, ExtCommand};
use final_forge::designer::ide::{Ide, IdeCommand, IdeEvent};

fn fresh() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// A temporary folder with a project in `proj/` and the settings (and so the recovery store
/// and the scratch folder) in `state/`.
struct Env {
    root: PathBuf,
    proj: PathBuf,
    settings: PathBuf,
}

impl Env {
    fn new(name: &str) -> Env {
        let root = std::env::temp_dir().join(format!("ccl_recovery_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let proj = root.join("proj");
        std::fs::create_dir_all(proj.join("src")).unwrap();
        std::fs::create_dir_all(root.join("state")).unwrap();
        std::fs::write(
            proj.join("Cargo.toml"),
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        Env {
            settings: root.join("state/settings.txt"),
            root,
            proj,
        }
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.proj.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    /// A window on the project with this environment's settings; backups come quickly.
    fn ide(&self) -> (App, Handle<Ide>) {
        let (mut app, ide) = fresh();
        let (settings, proj) = (self.settings.clone(), self.proj.clone());
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.use_settings_file(app, settings);
            i.set_feature_setting(app, "files.restore_session", "false");
            i.set_feature_setting(app, hotexit::SET_DELAY, "30");
            i.open_project_dir(app, &proj);
        });
        (app, ide)
    }

    fn store(&self) -> store::Store {
        store::Store::new(&self.root.join("state"), Some(&self.proj))
    }

    fn backups(&self) -> Vec<store::Backup> {
        self.store()
            .list()
            .into_iter()
            .filter_map(|f| match f {
                store::Found::Backup(_, b) => Some(b),
                store::Found::Corrupt(..) => None,
            })
            .collect()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn status(app: &App, ide: Handle<Ide>) -> String {
    let s = app[ide].status.unwrap();
    app[s]
        .panels()
        .iter()
        .map(|p| p.text.clone())
        .collect::<Vec<_>>()
        .join(" | ")
}

fn open(app: &mut App, ide: Handle<Ide>, path: &Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None))
            .unwrap(),
        "{path:?}"
    );
    app.pump(2);
}

fn type_at_end(app: &mut App, ide: Handle<Ide>, path: &Path, text: &str) {
    let i = app[ide].doc_index(path).expect("open");
    let editor = app[ide].docs[i].editor;
    app[editor].set_caret(TextPos::new(10_000, 10_000), false);
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, text));
}

fn editor_of(app: &App, ide: Handle<Ide>, path: &Path) -> Handle<CodeEdit> {
    let i = app[ide].doc_index(path).expect("open");
    app[ide].docs[i].editor
}

fn pump_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(2);
}

/// Lets the worker finish what it was given.
fn flush(app: &mut App, ide: Handle<Ide>) {
    features::with_feature::<HotExitFeature, _>(app, ide.id(), |f, _, _| f.wait_idle());
}

/// Waits until a backup of `n` buffers is on disk.
fn wait_backups(app: &mut App, ide: Handle<Ide>, env: &Env, n: usize) {
    pump_until(app, "the backups", |app| {
        flush(app, ide);
        env.backups().len() == n
    });
}

fn button(app: &App, name: &str) -> ComponentId {
    let dlg = *app.modal_forms().last().expect("the dialog is up");
    app.find_component(dlg, name)
        .unwrap_or_else(|| panic!("no control {name}"))
}

/// Answers the next dialog by clicking `name` once it shows (`prepare` may first change the
/// list).  Returns a flag set when the dialog was seen.
fn answer(app: &mut App, name: &'static str, prepare: fn(&mut App)) -> Arc<Mutex<bool>> {
    let seen: Arc<Mutex<bool>> = Default::default();
    let armed: Arc<Mutex<bool>> = Arc::new(Mutex::new(true));
    let s = seen.clone();
    // The click is queued as the dialog begins, so it runs inside the dialog's own loop.
    app.events.on_modal_begin.add(move |app, _| {
        if !std::mem::take(&mut *armed.lock().unwrap()) {
            return;
        }
        let s = s.clone();
        app.sender().queue(move |app| {
            if app.modal_forms().is_empty() {
                return;
            }
            *s.lock().unwrap() = true;
            prepare(app);
            let b = button(app, name);
            app.click(b);
        });
    });
    seen
}

fn nothing(_: &mut App) {}

#[test]
fn a_modified_buffer_is_mirrored_and_the_mirror_goes_when_the_tab_saves() {
    let env = Env::new("mirror");
    let a = env.file("src/a.rs", "fn a() {}\n");
    let (mut app, ide) = env.ide();
    open(&mut app, ide, &a);
    assert!(env.backups().is_empty(), "nothing modified, nothing kept");
    type_at_end(&mut app, ide, &a, "// unsaved\n");
    let editor = editor_of(&app, ide, &a);
    app[editor].set_caret(TextPos::new(1, 3), false);
    wait_backups(&mut app, ide, &env, 1);
    let b = &env.backups()[0];
    assert_eq!(b.text, app[editor].text(), "the backup is the buffer");
    assert_eq!(b.path.as_deref(), Some(a.as_path()));
    assert_eq!(b.eol, "LF");
    assert!(!store::changed_on_disk(b));
    // Saving removes it.
    let i = app[ide].doc_index(&a).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.save_doc(app, i));
    pump_until(&mut app, "the backup to go", |app| {
        flush(app, ide);
        env.backups().is_empty()
    });
    // Editing again brings one; undoing back to saved takes it away.
    type_at_end(&mut app, ide, &a, "x");
    wait_backups(&mut app, ide, &env, 1);
    assert!(app[ide].docs.len() == 1);
}

#[test]
fn a_crash_leaves_the_backup_and_the_next_start_restores_text_caret_and_modified_flag() {
    let env = Env::new("crash");
    let a = env.file("src/a.rs", "fn a() {}\n");
    let typed;
    {
        let (mut app, ide) = env.ide();
        open(&mut app, ide, &a);
        type_at_end(&mut app, ide, &a, "// not saved\nlet x = 1;\n");
        let editor = editor_of(&app, ide, &a);
        app[editor].set_caret(TextPos::new(1, 4), false);
        typed = app[editor].text();
        wait_backups(&mut app, ide, &env, 1);
        // Dropped without closing: kill -9.
    }
    assert_eq!(env.backups().len(), 1, "the crash left the backup");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "fn a() {}\n");

    let (mut app, ide) = fresh();
    let (settings, proj) = (env.settings.clone(), env.proj.clone());
    let seen = answer(&mut app, hotexit::BTN_ALL, nothing);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, settings);
        i.set_feature_setting(app, "files.restore_session", "false");
        i.open_project_dir(app, &proj);
    });
    // The offer comes by itself once the project is open.
    pump_until(&mut app, "the restore dialog", |_| *seen.lock().unwrap());
    pump_until(&mut app, "the tab", |app| app[ide].doc_index(&a).is_some());
    let editor = editor_of(&app, ide, &a);
    assert_eq!(app[editor].text(), typed);
    assert!(app[editor].modified(), "restored tabs are modified");
    assert_eq!(app[editor].caret(), TextPos::new(1, 4));
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "fn a() {}\n",
        "the file is not written until the user saves"
    );
    assert!(
        status(&app, ide).contains("Restored 1 unsaved file"),
        "{}",
        status(&app, ide)
    );
    // The new window guards the text at once: one backup, owned by it.
    let backups = env.backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].text, typed);
}

#[test]
fn a_file_changed_on_disk_after_the_backup_is_restored_with_the_bar_and_never_overwritten() {
    let env = Env::new("changed");
    let a = env.file("src/a.rs", "one\n");
    {
        let (mut app, ide) = env.ide();
        open(&mut app, ide, &a);
        type_at_end(&mut app, ide, &a, "mine\n");
        wait_backups(&mut app, ide, &env, 1);
    }
    // Another program changes the file.
    std::fs::write(&a, "theirs\n").unwrap();
    let (mut app, ide) = env.ide();
    let seen = answer(&mut app, hotexit::BTN_ALL, |app| {
        let list = app
            .find_component(*app.modal_forms().last().unwrap(), hotexit::DIALOG_LIST)
            .unwrap();
        let row = app.get::<CheckListBox>(list).unwrap().items().as_slice()[0].clone();
        assert!(row.contains("CHANGED ON DISK"), "the list warns: {row}");
    });
    run(&mut app, ide, "HotExit.Restore");
    assert!(*seen.lock().unwrap());
    let editor = editor_of(&app, ide, &a);
    assert_eq!(app[editor].text(), "one\nmine\n");
    assert!(app[editor].modified());
    let bar = app[ide].disk_bar_text(&a).expect("the changed-on-disk bar");
    assert!(bar.contains("changed on disk"), "{bar}");
    assert!(
        status(&app, ide).contains("Compare"),
        "{}",
        status(&app, ide)
    );
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "theirs\n",
        "untouched"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(!i.save_modified_docs(app));
    });
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "theirs\n");
    assert!(app[editor].modified());
}

#[test]
fn discard_removes_the_backups_and_opens_nothing() {
    let env = Env::new("discard");
    let a = env.file("src/a.rs", "a\n");
    {
        let (mut app, ide) = env.ide();
        open(&mut app, ide, &a);
        type_at_end(&mut app, ide, &a, "x");
        wait_backups(&mut app, ide, &env, 1);
    }
    let (mut app, ide) = env.ide();
    let seen = answer(&mut app, hotexit::BTN_DISCARD, nothing);
    run(&mut app, ide, "HotExit.Restore");
    assert!(*seen.lock().unwrap());
    assert!(env.backups().is_empty());
    assert!(app[ide].docs.is_empty() || app[ide].doc_index(&a).is_none());
}

#[test]
fn restore_selected_restores_the_checked_rows_and_discards_the_others() {
    let env = Env::new("selected");
    let (a, b) = (env.file("src/a.rs", "a\n"), env.file("src/b.rs", "b\n"));
    {
        let (mut app, ide) = env.ide();
        open(&mut app, ide, &a);
        open(&mut app, ide, &b);
        type_at_end(&mut app, ide, &a, "AA");
        type_at_end(&mut app, ide, &b, "BB");
        wait_backups(&mut app, ide, &env, 2);
    }
    let (mut app, ide) = env.ide();
    let seen = answer(&mut app, hotexit::BTN_SELECTED, |app| {
        let list = app
            .find_component(*app.modal_forms().last().unwrap(), hotexit::DIALOG_LIST)
            .unwrap();
        let l = app.get_mut::<CheckListBox>(list).unwrap();
        assert_eq!(l.items().as_slice().len(), 2);
        // The oldest first: a.rs and b.rs were saved at the same second, so look at the names.
        let first_is_a = l.items().as_slice()[0].starts_with("a.rs");
        l.set_checked(if first_is_a { 1 } else { 0 }, false);
    });
    run(&mut app, ide, "HotExit.Restore");
    assert!(*seen.lock().unwrap());
    assert!(app[ide].doc_index(&a).is_some());
    assert!(
        app[ide].doc_index(&b).is_none(),
        "the unchecked file is discarded"
    );
    let after = env.backups();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].path.as_deref(), Some(a.as_path()));
}

#[test]
fn decide_later_and_escape_keep_the_backups_and_enter_restores() {
    let env = Env::new("later");
    let a = env.file("src/a.rs", "a\n");
    {
        let (mut app, ide) = env.ide();
        open(&mut app, ide, &a);
        type_at_end(&mut app, ide, &a, "Z");
        wait_backups(&mut app, ide, &env, 1);
    }
    let (mut app, ide) = env.ide();
    // Escape: ask again next time.
    app.sender().queue(|app| {
        if !app.modal_forms().is_empty() {
            app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
        }
    });
    run(&mut app, ide, "HotExit.Restore");
    assert_eq!(env.backups().len(), 1);
    assert!(app[ide].doc_index(&a).is_none());
    // Enter: the default button, Restore Selected (everything is checked).
    app.sender().queue(|app| {
        if !app.modal_forms().is_empty() {
            app.key_down(VirtualKey::RETURN, ShiftState::empty());
        }
    });
    run(&mut app, ide, "HotExit.Restore");
    let editor = editor_of(&app, ide, &a);
    assert_eq!(app[editor].text(), "a\nZ");
    assert!(app[editor].modified());
}

#[test]
fn the_dialog_names_every_control_for_screen_readers() {
    let env = Env::new("a11y");
    let a = env.file("src/a.rs", "a\n");
    {
        let (mut app, ide) = env.ide();
        open(&mut app, ide, &a);
        type_at_end(&mut app, ide, &a, "Z");
        wait_backups(&mut app, ide, &env, 1);
    }
    let (mut app, ide) = env.ide();
    let problems: Arc<Mutex<Vec<String>>> = Default::default();
    let p = problems.clone();
    app.sender().queue(move |app| {
        if app.modal_forms().is_empty() {
            return;
        }
        // The dialog names its own controls: no help from the automatic pass.
        let dlg = *app.modal_forms().last().unwrap();
        let inside = app.descendants(dlg);
        let bad: Vec<String> = audit::unnamed(app)
            .into_iter()
            .filter(|f| inside.contains(&f.control))
            .map(|f| f.what)
            .collect();
        *p.lock().unwrap() = bad;
        // Every button has its own name.
        for n in [
            hotexit::BTN_SELECTED,
            hotexit::BTN_ALL,
            hotexit::BTN_DISCARD,
            hotexit::BTN_LATER,
        ] {
            assert!(app.find_component(dlg, n).is_some(), "{n}");
        }
        app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    });
    run(&mut app, ide, "HotExit.Restore");
    assert!(
        problems.lock().unwrap().is_empty(),
        "{:?}",
        problems.lock().unwrap()
    );
}

#[test]
fn a_running_window_keeps_its_backups_to_itself_until_it_is_gone() {
    let env = Env::new("two");
    let a = env.file("src/a.rs", "a\n");
    let (mut first, one) = env.ide();
    open(&mut first, one, &a);
    type_at_end(&mut first, one, &a, "live");
    wait_backups(&mut first, one, &env, 1);

    let (mut second, two) = env.ide();
    // The second window is not offered the first one's live buffers.
    let seen = answer(&mut second, hotexit::BTN_LATER, nothing);
    run(&mut second, two, "HotExit.Restore");
    assert!(
        !*seen.lock().unwrap(),
        "no dialog for a live window's buffers"
    );
    assert!(
        status(&second, two).contains("no unsaved changes"),
        "{}",
        status(&second, two)
    );
    // Closed cleanly, the first window takes its backups with it.
    first.with_taken_as::<Ide, _>(one, |app, ide| ide.feature_event(app, &IdeEvent::Shutdown));
    assert!(env.backups().is_empty());

    // Another crash: the first window's backup is the second one's to offer.
    let (mut third, three) = env.ide();
    open(&mut third, three, &a);
    type_at_end(&mut third, three, &a, "again");
    wait_backups(&mut third, three, &env, 1);
    drop(third);
    let seen = answer(&mut second, hotexit::BTN_ALL, nothing);
    run(&mut second, two, "HotExit.Restore");
    assert!(*seen.lock().unwrap());
    let editor = editor_of(&second, two, &a);
    assert_eq!(app_text(&second, editor), "a\nagain");
}

fn app_text(app: &App, e: Handle<CodeEdit>) -> String {
    app[e].text()
}

#[test]
fn a_clean_exit_removes_the_backups_and_the_lock() {
    let env = Env::new("exit");
    let a = env.file("src/a.rs", "a\n");
    let (mut app, ide) = env.ide();
    open(&mut app, ide, &a);
    type_at_end(&mut app, ide, &a, "x");
    wait_backups(&mut app, ide, &env, 1);
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.feature_event(app, &IdeEvent::Shutdown));
    assert!(env.backups().is_empty());
    let locks = std::fs::read_dir(env.root.join("state/recovery/instances"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(locks, 0, "the lock file is gone");
}

#[test]
fn damaged_recovery_files_are_ignored_with_a_message() {
    let env = Env::new("damaged");
    let (mut app, ide) = env.ide();
    // The first-run hint takes the message panel at the first idle: let it go first.
    app.pump(6);
    let dir = env.store().dir;
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("dead.bad.bak"), b"FFRECOVERY 1\nowner=x\n\nbroken").unwrap();
    let seen = answer(&mut app, hotexit::BTN_LATER, nothing);
    run(&mut app, ide, "HotExit.Restore");
    assert!(!*seen.lock().unwrap(), "nothing to offer");
    assert!(
        status(&app, ide).contains("damaged recovery file"),
        "{}",
        status(&app, ide)
    );
    assert!(!dir.join("dead.bad.bak").exists());
}

#[test]
fn damaged_backups_of_running_windows_are_left_alone() {
    // TRUST-16: a file that cannot be decoded is deleted only when nobody can still own it.
    let env = Env::new("running_damaged");
    let (mut first, one) = env.ide();
    let lock_dir = env.root.join("state/recovery/instances");
    pump_until(&mut first, "the lock of the running window", |app| {
        flush(app, one);
        std::fs::read_dir(&lock_dir).is_ok_and(|d| d.count() > 0)
    });
    let locks: Vec<String> = std::fs::read_dir(&lock_dir)
        .unwrap()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_string_lossy()
                .strip_suffix(".lock")
                .map(str::to_string)
        })
        .collect();
    assert!(!locks.is_empty(), "the running window has a lock");
    let dir = env.store().dir;
    std::fs::create_dir_all(&dir).unwrap();
    let live = locks
        .iter()
        .find(|l| store::live_here().lock().unwrap().contains(*l))
        .unwrap();
    std::fs::write(dir.join(format!("{live}.x.bak")), b"garbage").unwrap();
    // A file of a newer version, written by a window that is gone.
    std::fs::write(dir.join("gone.y.bak"), b"FFRECOVERY 2\nowner=gone\n\nbody").unwrap();
    let (mut second, two) = env.ide();
    second.pump(6);
    run(&mut second, two, "HotExit.Restore");
    assert!(
        dir.join(format!("{live}.x.bak")).exists(),
        "the running window's file stays"
    );
    assert!(
        dir.join("gone.y.bak").exists(),
        "a newer format is not called damaged"
    );
}

#[test]
fn switching_projects_leaves_no_backup_behind() {
    // TRUST-13: the backup of project A is removed from A's store even when the project
    // changes in the same step as the save.
    let env = Env::new("switch");
    let a = env.file("src/a.rs", "a\n");
    let (mut app, ide) = env.ide();
    open(&mut app, ide, &a);
    type_at_end(&mut app, ide, &a, "x");
    wait_backups(&mut app, ide, &env, 1);
    let other = env.root.join("other");
    std::fs::create_dir_all(other.join("src")).unwrap();
    std::fs::write(
        other.join("Cargo.toml"),
        "[package]\nname = \"o\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let i = app[ide].doc_index(&a).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.save_doc(app, i);
        ide.open_project_dir(app, &other);
    });
    pump_until(&mut app, "the old project's backup to go", |app| {
        flush(app, ide);
        env.backups().is_empty()
    });
}

#[test]
fn an_untitled_buffer_and_a_vanished_file_come_back_as_scratch_files() {
    let env = Env::new("untitled");
    let store = env.store();
    let mk = |path: Option<PathBuf>, untitled: Option<&str>, text: &str| store::Backup {
        owner: "dead-owner".into(),
        path,
        untitled: untitled.map(str::to_string),
        caret: (0, 0),
        anchor: (0, 0),
        encoding: "UTF-8".into(),
        bom: false,
        eol: "LF".into(),
        disk_mtime: None,
        disk_hash: None,
        saved_at: store::now_secs(),
        text: text.into(),
    };
    store
        .write(&mk(None, Some("Untitled-1"), "draft\n"))
        .unwrap();
    let gone = env.proj.join("src/gone.rs");
    store
        .write(&mk(Some(gone.clone()), None, "fn gone() {}\n"))
        .unwrap();
    let (mut app, ide) = env.ide();
    let seen = answer(&mut app, hotexit::BTN_ALL, nothing);
    run(&mut app, ide, "HotExit.Restore");
    assert!(*seen.lock().unwrap());
    assert!(!gone.exists(), "a vanished file is not made again");
    let dir = env.root.join("state/scratches");
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        names.iter().any(|n| n == "recovered-Untitled-1"),
        "{names:?}"
    );
    assert!(names.iter().any(|n| n == "recovered-gone.rs"), "{names:?}");
    assert_eq!(app[ide].docs.len(), 2);
    assert!(env.backups().is_empty());
}

#[test]
fn a_huge_buffer_is_skipped_with_a_note_and_the_setting_turns_hot_exit_off() {
    let env = Env::new("big");
    let a = env.file("src/a.rs", "a\n");
    let (mut app, ide) = env.ide();
    open(&mut app, ide, &a);
    type_at_end(&mut app, ide, &a, &"x".repeat(5 * 1024 * 1024 + 10));
    pump_until(&mut app, "the note", |app| {
        status(app, ide).contains("over 5 MB")
    });
    flush(&mut app, ide);
    assert!(env.backups().is_empty());

    // Off: a small edit is not backed up either, and what was there goes.
    let b = env.file("src/b.rs", "b\n");
    open(&mut app, ide, &b);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, hotexit::SET_HOT_EXIT, "false")
    });
    type_at_end(&mut app, ide, &b, "y");
    for _ in 0..30 {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(15));
    }
    flush(&mut app, ide);
    assert!(env.backups().is_empty(), "off means off");
    // On again.
    run(&mut app, ide, "HotExit.Toggle");
    wait_backups(&mut app, ide, &env, 1);
}

#[test]
fn an_unwritable_recovery_folder_warns_once_and_typing_goes_on() {
    let env = Env::new("unwritable");
    // `recovery` is a file: nothing can be written under it.
    std::fs::write(env.root.join("state/recovery"), b"in the way").unwrap();
    let a = env.file("src/a.rs", "a\n");
    let (mut app, ide) = env.ide();
    open(&mut app, ide, &a);
    type_at_end(&mut app, ide, &a, "typed");
    pump_until(&mut app, "the warning", |app| {
        flush(app, ide);
        status(app, ide).contains("Typing is not affected")
    });
    type_at_end(&mut app, ide, &a, " more");
    let editor = editor_of(&app, ide, &a);
    assert_eq!(app[editor].text(), "a\ntyped more");
    assert!(
        !status(&app, ide).contains("typed"),
        "no buffer text in messages"
    );
}

// ---- scratch files ----------------------------------------------------------------------

#[test]
fn new_scratch_files_are_numbered_open_with_their_highlighting_and_stay_out_of_projects() {
    let env = Env::new("scratch");
    let (mut app, ide) = env.ide();
    let first = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.new_scratch_file(app, "rs"))
        .unwrap()
        .unwrap();
    app.pump(2);
    let dir = env.root.join("state/scratches");
    assert_eq!(first, dir.join("scratch-1.rs"));
    let i = app[ide].doc_index(&first).expect("open in a tab");
    let editor = app[ide].docs[i].editor;
    assert!(!app[editor].modified(), "opens clean");
    assert_eq!(
        app[editor].language(),
        final_forge::designer::ide::language_for(&first)
    );
    let second = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.new_scratch_file(app, "py"))
        .unwrap()
        .unwrap();
    assert_eq!(second, dir.join("scratch-2.py"));
    assert!(scratch::is_scratch(&first));
    assert!(!first.starts_with(&env.proj), "in no project");
    assert!(!scratch::is_scratch(&env.proj.join("src/a.rs")));
    // The text persists across a restart.
    type_at_end(&mut app, ide, &first, "let kept = 1;");
    let i = app[ide].doc_index(&first).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.save_doc(app, i));
    drop(app);
    let (mut app, ide) = env.ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        app.sender().queue(|app| {
            if !app.modal_forms().is_empty() {
                app.key_down(VirtualKey::RETURN, ShiftState::empty());
            }
        });
        i.execute(app, IdeCommand::Ext(ExtCommand("Scratch.Open")));
    });
    app.pump(2);
    // The newest first: scratch-1 was saved last.
    let opened = app[ide].docs.last().map(|d| d.path.clone()).unwrap();
    assert_eq!(opened, first);
    assert_eq!(app[editor_of(&app, ide, &first)].text(), "let kept = 1;");
}

#[test]
fn the_new_scratch_command_asks_for_a_language() {
    let env = Env::new("picker");
    let (mut app, ide) = env.ide();
    let choices = scratch::language_choices();
    let k = 2;
    app.sender().queue(move |app| {
        if app.modal_forms().is_empty() {
            return;
        }
        for _ in 0..k {
            app.key_down(VirtualKey::DOWN, ShiftState::empty());
        }
        app.key_down(VirtualKey::RETURN, ShiftState::empty());
    });
    run(&mut app, ide, "Scratch.New");
    let want = format!("scratch-1.{}", choices[k].1);
    let d = app[ide].docs.last().expect("a tab");
    assert_eq!(d.name(), want);
    // Escape makes nothing.
    let before = app[ide].docs.len();
    app.sender().queue(|app| {
        if !app.modal_forms().is_empty() {
            app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
        }
    });
    run(&mut app, ide, "Scratch.New");
    assert_eq!(app[ide].docs.len(), before);
}

#[test]
fn scratch_files_rename_and_delete_and_a_modified_one_survives_a_crash() {
    let env = Env::new("scratch2");
    let (mut app, ide) = env.ide();
    let p = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.new_scratch_file(app, "md"))
        .unwrap()
        .unwrap();
    app.pump(2);
    let renamed = p.with_file_name("notes.md");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.rename_scratch_to(app, &p, "notes.md"))
            .unwrap()
    );
    assert!(renamed.exists() && !p.exists());
    assert_eq!(app[ide].docs[0].name(), "notes.md", "the tab follows");
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.rename_scratch_to(app, &renamed, "a/b"))
            .unwrap()
    );
    // Hot exit covers it with no extra work.
    type_at_end(&mut app, ide, &renamed, "# draft");
    wait_backups(&mut app, ide, &env, 1);
    drop(app);
    let (mut app, ide) = env.ide();
    let seen = answer(&mut app, hotexit::BTN_ALL, nothing);
    run(&mut app, ide, "HotExit.Restore");
    assert!(*seen.lock().unwrap());
    let editor = editor_of(&app, ide, &renamed);
    assert_eq!(app[editor].text(), "# draft");
    assert!(app[editor].modified());
    // Delete: the tab closes (its unsaved text goes) and the file with it.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.delete_scratch_file(app, &renamed))
            .unwrap()
    );
    assert!(!renamed.exists());
    assert!(app[ide].doc_index(&renamed).is_none());
    // A file that is not a scratch file is never deleted this way.
    let a = env.file("src/a.rs", "keep\n");
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.delete_scratch_file(app, &a))
            .unwrap()
    );
    assert!(a.exists());
}

/// The designed form is guarded like a code tab: mirrored while it has unsaved changes, offered
/// after a crash, the file untouched until the user saves.
#[test]
fn an_unsaved_form_is_mirrored_and_restored_after_a_crash() {
    final_forge::register_languages();
    let env = Env::new("form");
    let text = "object Form1: Form\n  Width = 400\n  Height = 300\nend\n";
    let rfm = env.file("src/unit1.rfm", text);
    let caption = |app: &App, ide: Handle<Ide>| {
        let root = app[ide].design_root.unwrap();
        app.control(root).unwrap().ctl().caption().to_string()
    };
    let edit = |app: &mut App, ide: Handle<Ide>, to: &str| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.inspector_edit(app, "Caption", to));
    };
    let load = |app: &mut App, ide: Handle<Ide>| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, &rfm.to_string_lossy()));
        app.pump(2);
    };
    {
        let (mut app, ide) = env.ide();
        load(&mut app, ide);
        edit(&mut app, ide, "First");
        wait_backups(&mut app, ide, &env, 1);
        assert_eq!(env.backups()[0].path.as_deref(), Some(rfm.as_path()));
        // Saved, and undone: nothing to guard.
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
        wait_backups(&mut app, ide, &env, 0);
        edit(&mut app, ide, "Second");
        wait_backups(&mut app, ide, &env, 1);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Undo));
        wait_backups(&mut app, ide, &env, 0);
        edit(&mut app, ide, "Not saved");
        wait_backups(&mut app, ide, &env, 1);
    }
    let saved = std::fs::read_to_string(&rfm).unwrap();
    assert!(saved.contains("'First'"), "{saved}");
    let (mut app, ide) = fresh();
    let (settings, proj) = (env.settings.clone(), env.proj.clone());
    let seen = answer(&mut app, hotexit::BTN_ALL, nothing);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, settings);
        i.set_feature_setting(app, "files.restore_session", "false");
        i.open_project_dir(app, &proj);
    });
    pump_until(&mut app, "the restore dialog", |_| *seen.lock().unwrap());
    pump_until(&mut app, "the form", |app| caption(app, ide) == "Not saved");
    let modified = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.with_surface(app, |_, s| s.designer.modified)
        })
        .flatten();
    assert_eq!(modified, Some(true));
    assert_eq!(
        std::fs::read_to_string(&rfm).unwrap(),
        saved,
        "written by the user only"
    );
    let backups = env.backups();
    assert_eq!(backups.len(), 1, "guarded by the new window");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Undo));
    assert_eq!(
        caption(&app, ide),
        "First",
        "the restored form can be undone to the file"
    );
}

/// A form that has no file, an inherited form, and form text that does not load.
#[test]
fn every_kind_of_unsaved_form_comes_back() {
    final_forge::register_languages();
    let env = Env::new("forms");
    let base = "object Form1: Form\n  Caption = 'Base'\n  Width = 400\n  Height = 300\nend\n";
    env.file("src/unit1.rfm", base);
    let child = env.file("src/unit2.rfm", "inherited Form2: Form1\nend\n");
    let plain = env.file("src/unit3.rfm", &base.replace("Form1", "Form3"));
    let caption = |app: &App, ide: Handle<Ide>| {
        let root = app[ide].design_root.unwrap();
        app.control(root).unwrap().ctl().caption().to_string()
    };
    let load = |app: &mut App, ide: Handle<Ide>, file: &Path| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, &file.to_string_lossy()));
    };
    let restored = || {
        let (mut app, ide) = fresh();
        let (settings, proj) = (env.settings.clone(), env.proj.clone());
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.use_settings_file(app, settings);
            i.set_feature_setting(app, "files.restore_session", "false");
            i.open_project_dir(app, &proj);
        });
        // (Opening it asked which of its forms to show.)
        let seen = answer(&mut app, hotexit::BTN_ALL, nothing);
        pump_until(&mut app, "the restore dialog", |_| *seen.lock().unwrap());
        app.pump(3);
        (app, ide)
    };
    {
        let (mut app, ide) = env.ide();
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.new_form(app);
            i.inspector_edit(app, "Caption", "No file yet");
        });
        wait_backups(&mut app, ide, &env, 1);
        assert_eq!(env.backups()[0].path, None);
    }
    {
        let (mut app, ide) = restored();
        assert_eq!(caption(&app, ide), "No file yet");
        assert!(env.backups().is_empty(), "it has a file now");
        load(&mut app, ide, &child);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.inspector_edit(app, "Caption", "Child"));
        wait_backups(&mut app, ide, &env, 1);
        let text = env.backups()[0].text.clone();
        assert!(
            text.starts_with("inherited Form2: Form1") && !text.contains("Width"),
            "{text}"
        );
    }
    {
        let (mut app, ide) = restored();
        assert_eq!(caption(&app, ide), "Child");
        app.with_taken_as::<Ide, _>(ide, |app, i| i.save(app, &child.to_string_lossy()));
        let saved = std::fs::read_to_string(&child).unwrap();
        assert!(
            saved.starts_with("inherited Form2: Form1") && saved.contains("'Child'"),
            "{saved}"
        );
        wait_backups(&mut app, ide, &env, 0);
        load(&mut app, ide, &plain);
        let memo = app[ide].rfm_memo.unwrap();
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.put_form_text(app, "object Form3: Form\n  Caption = \n");
        });
        assert!(app[memo].text().contains("Caption = \n"));
        wait_backups(&mut app, ide, &env, 1);
    }
    let (app, ide) = restored();
    assert_eq!(caption(&app, ide), "Base", "the form is the file's");
    let memo = app[ide].rfm_memo.unwrap();
    assert_eq!(
        app[memo].text(),
        "object Form3: Form\n  Caption = \n",
        "the text is there to be fixed"
    );
}
