//! Source control (`features/scm.rs`) in temporary git repositories:
//! the empty state and Initialize Repository, status groups, stage,
//! unstage, commit and amend, the branch in the status bar, switching and
//! creating branches, the diff tab, the editor's change bars, blame,
//! discard, the log and file history.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::comctrls::StatusBar;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::scm::ScmFeature;
use final_forge::designer::ide::features::{self, GutterGlyph};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::vcs::git::{FileStatus, Git};

fn ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn folder(name: &str) -> PathBuf {
    // Not under the system's temporary folder: it may sit inside a
    // repository (a home folder kept in git), and this one must not.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_scm_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn scm(app: &App, ide: Handle<Ide>) -> &ScmFeature {
    app[ide]
        .feature::<ScmFeature>()
        .expect("source control is installed")
}

fn with_scm<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut ScmFeature, &mut Ide, &mut App) -> R,
) -> R {
    features::with_feature::<ScmFeature, _>(app, ide.id(), f).unwrap()
}

/// Pumps until git is idle and `done` holds.
fn wait(app: &mut App, ide: Handle<Ide>, what: &str, done: impl Fn(&ScmFeature) -> bool) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        let s = scm(app, ide);
        if s.busy == 0 && done(s) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "timed out waiting for {what}; output:\n{}",
            scm(app, ide).output
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn exec(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
}

fn refresh(app: &mut App, ide: Handle<Ide>) {
    exec(app, ide, "Git.Refresh");
    wait(app, ide, "a refresh", |_| true);
}

fn paths(files: Vec<&FileStatus>) -> Vec<String> {
    files.into_iter().map(|f| f.path.clone()).collect()
}

fn git_here(dir: &Path, args: &[&str]) -> String {
    let g = Git::find().expect("git is installed");
    let o = g.run(dir, args);
    assert!(o.ok, "git {args:?}: {}", o.text());
    o.stdout
}

#[test]
fn a_folder_becomes_a_repository_and_changes_are_committed() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("flow");
    std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    // A plain folder (File > Open Folder).
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    // Not a repository: the pane says so and offers to make one.
    wait(&mut app, ide, "the repository search", |_| true);
    let notice = scm(&app, ide).notice(&app).expect("the empty state shows");
    assert!(notice.contains("not in a Git repository"), "{notice}");
    exec(&mut app, ide, "Git.Init");
    wait(&mut app, ide, "the new repository", |s| s.repo.is_some());
    assert!(dir.join(".git").is_dir());
    git_here(&dir, &["config", "user.name", "Ada"]);
    git_here(&dir, &["config", "user.email", "ada@example.com"]);
    wait(&mut app, ide, "the first status", |s| {
        !s.status.files.is_empty()
    });
    assert_eq!(scm(&app, ide).notice(&app), None);
    assert_eq!(paths(scm(&app, ide).status.untracked()), ["a.txt"]);

    // Stage, then commit.
    with_scm(&mut app, ide, |s, ide, app| {
        s.stage(ide, app, vec!["a.txt".into()])
    });
    wait(&mut app, ide, "staging", |s| s.status.staged().len() == 1);
    with_scm(&mut app, ide, |s, ide, app| {
        s.set_message(app, "First commit", false);
        s.commit(ide, app, false);
    });
    wait(&mut app, ide, "the commit", |s| {
        s.status.head.is_some() && s.status.files.is_empty()
    });
    assert!(git_here(&dir, &["log", "--format=%s"]).contains("First commit"));
    // The branch is in the status bar.
    let branch = scm(&app, ide).status.branch.clone().unwrap();
    let sb: Handle<StatusBar> = app[ide].status.unwrap();
    let i = app[ide].status_item_index("git").unwrap();
    assert!(app[sb].panels().get(i).unwrap().text.contains(&branch));

    // Change a line, add a file: grouped as changes and untracked.
    std::fs::write(dir.join("a.txt"), "one\nTWO\nthree\nfour\n").unwrap();
    std::fs::write(dir.join("b.txt"), "new\n").unwrap();
    refresh(&mut app, ide);
    assert_eq!(paths(scm(&app, ide).status.unstaged()), ["a.txt"]);
    assert_eq!(paths(scm(&app, ide).status.untracked()), ["b.txt"]);
    assert_eq!(
        app[app[ide].page("scm").unwrap()].caption(),
        "Source Control (2)"
    );

    // The editor's change bars: line 1 modified, line 3 added.
    let a = dir.join("a.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a, None));
    wait(&mut app, ide, "the committed text", |_| true);
    let d = app[ide].decorations_of(&app, &a, "git").expect("bars");
    let marks: Vec<(usize, GutterGlyph)> = d.gutter.iter().map(|m| (m.line, m.glyph)).collect();
    assert_eq!(marks, [(1, GutterGlyph::Bar), (3, GutterGlyph::Bar)]);
    assert_ne!(
        d.gutter[0].color, d.gutter[1].color,
        "modified and added differ"
    );
    assert_eq!(d.overview.len(), 2);

    // The diff tab: side by side, the old text left, the new right.
    let st = scm(&app, ide).status.unstaged()[0].clone();
    with_scm(&mut app, ide, |s, ide, app| s.diff_of(ide, app, &st, false));
    let titles = scm(&app, ide).diff_titles();
    assert_eq!(titles, ["a.txt (working tree)"]);
    let (left, right) = scm(&app, ide).diff_editors(&titles[0]).unwrap();
    let left = left.expect("side by side");
    assert_eq!(app[left].text(), "one\ntwo\nthree\n");
    assert_eq!(app[right].text(), "one\nTWO\nthree\nfour\n");
    let dl = app[left].decorations("diff").unwrap().clone();
    let dr = app[right].decorations("diff").unwrap().clone();
    assert_eq!(
        dl.backgrounds.iter().map(|b| b.line).collect::<Vec<_>>(),
        [1]
    );
    assert_eq!(
        dr.backgrounds.iter().map(|b| b.line).collect::<Vec<_>>(),
        [1, 3]
    );
    // Next Change goes to the changes in turn.
    exec(&mut app, ide, "Git.NextChange");
    assert_eq!(app[right].caret().line, 1);
    exec(&mut app, ide, "Git.NextChange");
    assert_eq!(app[right].caret().line, 3);
    // Inline: one editor.
    exec(&mut app, ide, "Git.ToggleInlineDiff");
    let (l2, r2) = scm(&app, ide).diff_editors(&titles[0]).unwrap();
    assert!(l2.is_none());
    assert_eq!(app[r2].text(), "one\ntwo\nTWO\nthree\nfour\n");
    exec(&mut app, ide, "Git.ToggleInlineDiff");

    // Blame: who wrote each line, as ghost text (of the active file).
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a, None));
    exec(&mut app, ide, "Git.ToggleBlame");
    wait(&mut app, ide, "blame", |_| true);
    let b = app[ide]
        .decorations_of(&app, &a, "git.blame")
        .expect("blame");
    assert!(
        b.ghost
            .iter()
            .any(|g| g.text.contains("Ada") && g.text.contains("First commit")),
        "{:?}",
        b.ghost
    );
    assert!(
        b.ghost.iter().any(|g| g.text.contains("not committed")),
        "{:?}",
        b.ghost
    );
    exec(&mut app, ide, "Git.ToggleBlame");
    assert!(app[ide].decorations_of(&app, &a, "git.blame").is_none());

    // Discard the untracked file: it is deleted.
    let b_status = scm(&app, ide).status.untracked()[0].clone();
    with_scm(&mut app, ide, |s, ide, app| {
        s.discard(ide, app, vec![b_status])
    });
    wait(&mut app, ide, "the discard", |s| {
        s.status.untracked().is_empty()
    });
    assert!(!dir.join("b.txt").exists());

    // A branch: made, switched to, shown.
    with_scm(&mut app, ide, |s, ide, app| {
        s.switch_to(ide, app, "feature-x".into(), true)
    });
    wait(&mut app, ide, "the new branch", |s| {
        s.status.branch.as_deref() == Some("feature-x")
    });
    assert!(app[sb].panels().get(i).unwrap().text.contains("feature-x"));
    // Stage everything and commit there, then amend the message.
    exec(&mut app, ide, "Git.StageAll");
    wait(&mut app, ide, "stage all", |s| {
        s.status.unstaged().is_empty() && !s.status.staged().is_empty()
    });
    with_scm(&mut app, ide, |s, ide, app| {
        s.set_message(app, "Second", false);
        s.commit(ide, app, false);
    });
    wait(&mut app, ide, "the second commit", |s| {
        s.status.files.is_empty()
    });
    with_scm(&mut app, ide, |s, ide, app| {
        s.set_message(app, "Second, amended", true);
        s.commit(ide, app, false);
    });
    wait(&mut app, ide, "the amend", |_| true);
    let subjects = git_here(&dir, &["log", "--format=%s"]);
    assert_eq!(
        subjects.lines().collect::<Vec<_>>(),
        ["Second, amended", "First commit"]
    );
    // Back to the first branch: the file is as it was committed there.
    with_scm(&mut app, ide, |s, ide, app| {
        s.switch_to(ide, app, branch.clone(), false)
    });
    wait(&mut app, ide, "the switch back", |s| {
        s.status.branch.as_deref() == Some(branch.as_str())
    });
    assert_eq!(
        std::fs::read_to_string(&a).unwrap().replace("\r\n", "\n"),
        "one\ntwo\nthree\n"
    );

    // The log, and a file's history.
    exec(&mut app, ide, "Git.Log");
    wait(&mut app, ide, "the log", |s| !s.log_commits.is_empty());
    assert_eq!(scm(&app, ide).log_commits[0].subject, "First commit");
    with_scm(&mut app, ide, |s, ide, app| {
        s.switch_to(ide, app, "feature-x".into(), false)
    });
    wait(&mut app, ide, "feature-x", |s| {
        s.status.branch.as_deref() == Some("feature-x")
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a, None));
    exec(&mut app, ide, "Git.FileHistory");
    wait(&mut app, ide, "the history", |s| s.log_commits.len() == 2);

    // Unstage puts a staged change back.
    std::fs::write(&a, "changed again\n").unwrap();
    with_scm(&mut app, ide, |s, ide, app| {
        s.stage(ide, app, vec!["a.txt".into()])
    });
    wait(&mut app, ide, "stage", |s| s.status.staged().len() == 1);
    with_scm(&mut app, ide, |s, ide, app| {
        s.unstage(ide, app, vec!["a.txt".into()])
    });
    wait(&mut app, ide, "unstage", |s| {
        s.status.staged().is_empty() && s.status.unstaged().len() == 1
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn source_control_is_in_the_menus_and_explains_itself_without_a_project() {
    final_forge::register_languages();
    let (app, ide) = ide();
    assert!(
        scm(&app, ide)
            .notice(&app)
            .is_some_and(|t| t.contains("Open a project"))
    );
    let names: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    for n in [
        "Git: Source Control",
        "Git: Commit",
        "Git: Pull",
        "Git: Push",
        "Git: Switch Branch",
        "Git: Toggle Blame",
        "Git: File History",
        "Git: Initialize Repository",
        "Git: Toggle Inline Diff",
    ] {
        assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
    }
    assert_eq!(
        app[ide]
            .shortcut_of(IdeCommand::Ext(ExtCommand("Git.ShowChanges")))
            .to_string(),
        "Ctrl+Shift+G"
    );
}

/// A repository with an identity and one commit of `a.txt`, opened as the project.
fn open_repo(app: &mut App, ide: Handle<Ide>, name: &str, text: &str) -> PathBuf {
    let dir = folder(name);
    git_here(&dir, &["init", "-q", "-b", "main"]);
    git_here(&dir, &["config", "user.name", "Ada"]);
    git_here(&dir, &["config", "user.email", "ada@example.com"]);
    git_here(&dir, &["config", "commit.gpgsign", "false"]);
    git_here(&dir, &["config", "core.autocrlf", "false"]);
    std::fs::write(dir.join("a.txt"), text).unwrap();
    git_here(&dir, &["add", "-A"]);
    git_here(&dir, &["commit", "-q", "-m", "Initial"]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    wait(app, ide, "the repository", |s| s.repo.is_some());
    dir
}

#[test]
fn a_hunk_click_in_a_stale_diff_tab_stages_nothing_and_reloads() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let old: String = (1..=10).map(|i| format!("line {i}\n")).collect();
    let dir = open_repo(&mut app, ide, "stale", &old);
    let changed = old.replace("line 5\n", "line five\n");
    std::fs::write(dir.join("a.txt"), &changed).unwrap();
    refresh(&mut app, ide);
    let st = scm(&app, ide).status.unstaged()[0].clone();
    with_scm(&mut app, ide, |s, ide, app| s.diff_of(ide, app, &st, false));
    let title = "a.txt (working tree)";
    // The file changes under the open tab.
    let newer = format!("added 1\nadded 2\n{changed}");
    std::fs::write(dir.join("a.txt"), &newer).unwrap();
    with_scm(&mut app, ide, |s, ide, app| {
        s.click_hunk(ide, app, title, 1, false)
    });
    wait(&mut app, ide, "the reload", |s| s.busy == 0);
    assert_eq!(
        git_here(&dir, &["diff", "--cached", "--numstat"]),
        "",
        "nothing was staged from the stale diff"
    );
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), newer);
    let (_, right) = scm(&app, ide).diff_editors(title).unwrap();
    assert_eq!(
        app[right].text(),
        newer,
        "the tab shows the file as it is now"
    );
}

#[test]
fn the_diff_of_a_utf16_file_shows_a_placeholder() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = open_repo(&mut app, ide, "utf16", "hello\n");
    // UTF-16LE without a byte order mark: not valid UTF-8.
    let bytes: Vec<u8> = "hello world\n"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    std::fs::write(dir.join("a.txt"), bytes).unwrap();
    refresh(&mut app, ide);
    let st = scm(&app, ide).status.unstaged()[0].clone();
    with_scm(&mut app, ide, |s, ide, app| s.diff_of(ide, app, &st, false));
    let (left, right) = scm(&app, ide).diff_editors("a.txt (working tree)").unwrap();
    assert!(left.is_none());
    assert!(
        app[right]
            .text()
            .starts_with("This file cannot be compared"),
        "{}",
        app[right].text()
    );
}

#[test]
fn the_commit_button_commits_without_touching_itself_while_it_is_taken_out() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = open_repo(&mut app, ide, "button", "one\n");
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    refresh(&mut app, ide);
    with_scm(&mut app, ide, |s, _, app| {
        s.set_message(app, "Via button", false)
    });
    let button = scm(&app, ide).commit_button().unwrap();
    app.click(button);
    wait(&mut app, ide, "the commit", |s| s.status.files.is_empty());
    assert!(git_here(&dir, &["log", "--format=%s"]).contains("Via button"));
}

#[cfg(unix)]
#[test]
fn a_failed_commit_keeps_the_message() {
    use std::os::unix::fs::PermissionsExt;
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = open_repo(&mut app, ide, "keepmsg", "one\n");
    let hook = dir.join(".git").join("hooks").join("pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    refresh(&mut app, ide);
    with_scm(&mut app, ide, |s, ide, app| {
        s.set_message(app, "X", false);
        s.commit(ide, app, false);
    });
    wait(&mut app, ide, "the failed commit", |s| s.busy == 0);
    let msg = scm(&app, ide).message_box().unwrap();
    let text = app
        .with_taken_as::<Memo, _>(msg, |_, m| m.text().to_string())
        .unwrap();
    assert_eq!(text.trim(), "X");
}

#[test]
fn fetch_does_not_save_the_open_editors() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = open_repo(&mut app, ide, "nosave", "one\n");
    let a = dir.join("a.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a, None));
    let ed = app[ide].editor_of(&a).expect("open");
    app.with_taken_as::<ccl::extra::CodeEdit, _>(ed, |app, e| e.insert_text(app, "unsaved "));
    assert!(app[ed].modified());
    exec(&mut app, ide, "Git.Fetch");
    wait(&mut app, ide, "the fetch", |s| s.busy == 0);
    assert!(app[ed].modified(), "Fetch left the editor alone");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\n");
}
