//! Stage, unstage and revert selected lines from a diff tab (`features/linestage.rs`,
//! `features/scm/line_ops.rs`, `vcs/patch.rs`), with real git in temporary repositories.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::TextPos;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::linestage;
use final_forge::designer::ide::features::scm::ScmFeature;
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::vcs::git::Git;

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_linestage_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> String {
    let o = Git::find().expect("git is installed").run(dir, args);
    assert!(o.ok, "git {args:?}: {}", o.text());
    o.stdout
}

/// A repository with one commit of `text` in `f.txt`, opened in an IDE, `f.txt` changed to `changed`.
fn project(name: &str, text: &str, changed: &str) -> (App, Handle<Ide>, PathBuf) {
    final_forge::register_languages();
    features::set_extra_features(None);
    let dir = folder(name);
    run(&dir, &["init", "-q", "-b", "main"]);
    run(&dir, &["config", "user.name", "Ada"]);
    run(&dir, &["config", "user.email", "ada@example.com"]);
    run(&dir, &["config", "commit.gpgsign", "false"]);
    run(&dir, &["config", "core.autocrlf", "false"]);
    std::fs::write(dir.join("f.txt"), text).unwrap();
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-q", "-m", "Initial"]);
    std::fs::write(dir.join("f.txt"), changed).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    wait(&mut app, ide, "the status", |s| !s.status.files.is_empty());
    (app, ide, dir)
}

fn scm(app: &App, ide: Handle<Ide>) -> &ScmFeature {
    app[ide].feature::<ScmFeature>().unwrap()
}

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
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn exec(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
}

/// The diff tab of `f.txt` (staged or not); its title.
fn open_diff(app: &mut App, ide: Handle<Ide>, staged: bool) -> String {
    wait(app, ide, "the status", |_| true);
    let st = if staged {
        scm(app, ide).status.staged()[0].clone()
    } else {
        scm(app, ide).status.unstaged()[0].clone()
    };
    features::with_feature::<ScmFeature, _>(app, ide.id(), |s, ide, app| {
        s.diff_of(ide, app, &st, staged)
    });
    scm(app, ide).diff_titles().last().unwrap().clone()
}

/// Selects lines `from..to` (0-based, `to` excluded) of the right (or left) editor.
fn select(app: &mut App, ide: Handle<Ide>, title: &str, right: bool, from: usize, to: usize) {
    let (l, r) = scm(app, ide).diff_editors(title).unwrap();
    let e = if right { r } else { l.unwrap() };
    app[e].select(TextPos::new(from, 0), TextPos::new(to, 0));
}

fn command(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    exec(app, ide, cmd);
    wait(app, ide, "git", |_| true);
}

fn index(dir: &Path) -> String {
    run(dir, &["show", ":f.txt"])
}

fn status_line(app: &App, ide: Handle<Ide>) -> String {
    app[ide].last_message.clone()
}

const OLD: &str = "a\nb\nc\nd\ne\n";
const NEW: &str = "a\nB\nC\nD\ne\n";

#[test]
fn the_middle_line_is_staged_then_unstaged_alone() {
    let (mut app, ide, dir) = project("middle", OLD, NEW);
    let title = open_diff(&mut app, ide, false);
    select(&mut app, ide, &title, true, 2, 3);
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), "a\nb\nC\nd\ne\n");
    let numstat = run(&dir, &["diff", "--cached", "--numstat"]);
    assert!(numstat.starts_with("1\t1\t"), "{numstat}");
    // The working tree is untouched, the diff tab shows what is left.
    assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), NEW);
    // Unstage it from the staged diff.
    wait(&mut app, ide, "the status", |s| {
        !s.status.staged().is_empty()
    });
    let staged = open_diff(&mut app, ide, true);
    select(&mut app, ide, &staged, true, 2, 3);
    command(&mut app, ide, linestage::UNSTAGE);
    assert_eq!(index(&dir), OLD);
    assert_eq!(run(&dir, &["diff", "--cached", "--numstat"]), "");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unstaging_some_of_the_staged_lines_keeps_the_rest_staged() {
    let (mut app, ide, dir) = project("partial", OLD, NEW);
    run(&dir, &["add", "f.txt"]);
    wait(&mut app, ide, "the status", |_| true);
    exec(&mut app, ide, "Git.Refresh");
    wait(&mut app, ide, "the status", |s| {
        !s.status.staged().is_empty()
    });
    let title = open_diff(&mut app, ide, true);
    select(&mut app, ide, &title, true, 2, 3);
    command(&mut app, ide, linestage::UNSTAGE);
    assert_eq!(index(&dir), "a\nB\nc\nD\ne\n");
    // Selecting in the old side (left) takes the same change.
    wait(&mut app, ide, "the status", |_| true);
    let title = scm(&app, ide).diff_titles().last().unwrap().clone();
    select(&mut app, ide, &title, false, 1, 2);
    command(&mut app, ide, linestage::UNSTAGE);
    assert_eq!(index(&dir), "a\nb\nc\nD\ne\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reverting_selected_lines_restores_only_them_and_keeps_a_stash_copy() {
    let (mut app, ide, dir) = project("revert", OLD, NEW);
    let title = open_diff(&mut app, ide, false);
    select(&mut app, ide, &title, true, 2, 3);
    command(&mut app, ide, linestage::REVERT);
    assert_eq!(
        std::fs::read_to_string(dir.join("f.txt")).unwrap(),
        "a\nB\nc\nD\ne\n"
    );
    assert_eq!(index(&dir), OLD, "the index is not touched");
    // One undo: the snapshot holds the file as it was.
    let stashes = run(&dir, &["stash", "list"]);
    assert_eq!(stashes.lines().count(), 1, "{stashes}");
    let saved = run(&dir, &["show", "stash@{0}:f.txt"]);
    assert_eq!(saved, NEW);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crlf_file_keeps_its_line_endings() {
    let (mut app, ide, dir) = project(
        "crlf",
        "a\r\nb\r\nc\r\nd\r\ne\r\n",
        "a\r\nB\r\nC\r\nD\r\ne\r\n",
    );
    let title = open_diff(&mut app, ide, false);
    select(&mut app, ide, &title, true, 2, 3);
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), "a\r\nb\r\nC\r\nd\r\ne\r\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_selection_across_hunks_takes_each_hunks_selected_changes() {
    let old: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    let new = old
        .replace("line 3\n", "line 3 x\nline 3 y\n")
        .replace("line 4\n", "line 4 x\n")
        .replace("line 25\n", "line 25 x\n")
        .replace("line 26\n", "");
    let (mut app, ide, dir) = project("hunks", &old, &new);
    let title = open_diff(&mut app, ide, false);
    // New lines 2..5 are "line 3 x", "line 3 y", "line 4 x" (the first hunk).  Select the last
    // two: the first hunk is split, "line 3 x" stays unstaged.
    let app_ref = &mut app;
    select(app_ref, ide, &title, true, 3, 5);
    command(app_ref, ide, linestage::STAGE);
    let got = index(&dir);
    assert!(got.contains("line 3\nline 3 y\nline 4 x\n"), "{got}");
    assert!(!got.contains("line 3 x"), "{got}");
    assert!(got.contains("line 25\nline 26\n"), "{got}");
    // Now the second hunk: the replaced line and the removed one next to it.
    wait(app_ref, ide, "the status", |_| true);
    let title = scm(app_ref, ide).diff_titles().last().unwrap().clone();
    let (_, right) = scm(app_ref, ide).diff_editors(&title).unwrap();
    let new_text = app_ref[right].text();
    let l25b = new_text.lines().position(|l| l == "line 25 x").unwrap();
    select(app_ref, ide, &title, true, l25b, l25b + 1);
    command(app_ref, ide, linestage::STAGE);
    let got = index(&dir);
    assert!(got.contains("line 25 x\n"), "{got}");
    assert!(
        got.contains("line 26\n"),
        "the removed neighbor stays: {got}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_selection_over_two_hunks_takes_both() {
    let old: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    let new = old
        .replace("line 3\n", "line 3 x\n")
        .replace("line 25\n", "line 25 x\n");
    let (mut app, ide, dir) = project("twohunks", &old, &new);
    let title = open_diff(&mut app, ide, false);
    select(&mut app, ide, &title, true, 0, 30);
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), new);
    assert_eq!(run(&dir, &["diff", "--numstat"]), "");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn added_and_removed_lines_are_taken_one_by_one() {
    let (mut app, ide, dir) = project("addrem", "a\nb\nc\nd\ne\nf\n", "a\nX\nY\nc\nZ\nd\nf\n");
    // b -> X, + Y, + Z after c, e removed.
    let title = open_diff(&mut app, ide, false);
    let (_, right) = scm(&app, ide).diff_editors(&title).unwrap();
    assert_eq!(app[right].text(), "a\nX\nY\nc\nZ\nd\nf\n");
    // Stage only the inserted "Z" (line 4).
    select(&mut app, ide, &title, true, 4, 5);
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), "a\nb\nc\nZ\nd\ne\nf\n");
    // Then only the removal of "e": it is in the old side (left), index 5 of the old text.
    wait(&mut app, ide, "the status", |_| true);
    let title = scm(&app, ide).diff_titles().last().unwrap().clone();
    let (left, _) = scm(&app, ide).diff_editors(&title).unwrap();
    let old_text = app[left.unwrap()].text();
    let e = old_text.lines().position(|l| l == "e").unwrap();
    select(&mut app, ide, &title, false, e, e + 1);
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), "a\nb\nc\nZ\nd\nf\n");
    // And the inserted "Y" alone.
    wait(&mut app, ide, "the status", |_| true);
    let title = scm(&app, ide).diff_titles().last().unwrap().clone();
    let (_, right) = scm(&app, ide).diff_editors(&title).unwrap();
    let y = app[right].text().lines().position(|l| l == "Y").unwrap();
    select(&mut app, ide, &title, true, y, y + 1);
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), "a\nb\nY\nc\nZ\nd\nf\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_inline_view_takes_the_selected_rows() {
    let (mut app, ide, dir) = project("inline", OLD, NEW);
    let title = open_diff(&mut app, ide, false);
    exec(&mut app, ide, "Git.ToggleInlineDiff");
    let (left, right) = scm(&app, ide).diff_editors(&title).unwrap();
    assert!(left.is_none());
    let text = app[right].text();
    let rows: Vec<&str> = text.lines().collect();
    // Rows: a, b(-), B(+), c(-), C(+), ...  Select the "C" row alone.
    let c_row = rows.iter().position(|r| *r == "C").unwrap();
    select(&mut app, ide, &title, true, c_row, c_row + 1);
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), "a\nb\nC\nd\ne\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_selection_the_caret_line_counts() {
    let (mut app, ide, dir) = project("caret", OLD, NEW);
    let title = open_diff(&mut app, ide, false);
    let (_, right) = scm(&app, ide).diff_editors(&title).unwrap();
    app[right].select(TextPos::new(3, 0), TextPos::new(3, 0));
    command(&mut app, ide, linestage::STAGE);
    assert_eq!(index(&dir), "a\nb\nc\nD\ne\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_side_unchanged_lines_and_no_diff_are_refused_with_a_message() {
    let (mut app, ide, dir) = project("refuse", OLD, NEW);
    // No diff tab yet.
    command(&mut app, ide, linestage::STAGE);
    assert!(
        status_line(&app, ide).contains("Open a diff tab"),
        "{}",
        status_line(&app, ide)
    );
    let title = open_diff(&mut app, ide, false);
    // An unchanged line: nothing to take.
    select(&mut app, ide, &title, true, 0, 1);
    command(&mut app, ide, linestage::STAGE);
    assert!(
        status_line(&app, ide).contains("Select changed lines"),
        "{}",
        status_line(&app, ide)
    );
    assert_eq!(index(&dir), OLD);
    // Unstage in an unstaged diff.
    select(&mut app, ide, &title, true, 1, 2);
    command(&mut app, ide, linestage::UNSTAGE);
    assert!(
        status_line(&app, ide).contains("not staged"),
        "{}",
        status_line(&app, ide)
    );
    assert_eq!(index(&dir), OLD);
    // Stage everything, then Revert in the staged diff.
    run(&dir, &["add", "f.txt"]);
    exec(&mut app, ide, "Git.Refresh");
    wait(&mut app, ide, "the status", |s| {
        !s.status.staged().is_empty()
    });
    let staged = open_diff(&mut app, ide, true);
    select(&mut app, ide, &staged, true, 1, 2);
    command(&mut app, ide, linestage::REVERT);
    assert!(
        status_line(&app, ide).contains("are staged"),
        "{}",
        status_line(&app, ide)
    );
    assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), NEW);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restricted_mode_refuses_writing_to_the_repository() {
    let (mut app, ide, dir) = project("trust", OLD, NEW);
    let title = open_diff(&mut app, ide, false);
    select(&mut app, ide, &title, true, 2, 3);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    let trusted = app[ide].workspace_trusted();
    command(&mut app, ide, linestage::STAGE);
    if !trusted {
        assert_eq!(index(&dir), OLD);
        assert!(
            status_line(&app, ide).contains("Restricted Mode"),
            "{}",
            status_line(&app, ide)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
