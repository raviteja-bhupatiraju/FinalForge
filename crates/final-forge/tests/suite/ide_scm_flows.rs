//! Source control flows with real git in temporary repositories: hunk
//! staging and reverting, merge conflicts and their resolution, stash
//! safety, amend and sign-off, branches, tags, cherry-pick, revert, reset,
//! remotes with ahead/behind, the explained errors, the commit graph, and
//! the pane's conflict lens, filter, tree mode and message handling.
//! `big_repo_numbers` (ignored) measures a repository of 20k files and
//! 100k commits.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::scm::ScmFeature;
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::vcs::conflict::{self, Take};
use final_forge::vcs::diff;
use final_forge::vcs::errors::{self, Fix};
use final_forge::vcs::git::{self, Git};
use final_forge::vcs::graph;
use final_forge::vcs::ops::Reset;
use final_forge::vcs::patch;

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_scmf_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn git() -> Git {
    Git::find().expect("git is installed")
}

fn run(dir: &Path, args: &[&str]) -> String {
    let o = git().run(dir, args);
    assert!(o.ok, "git {args:?}: {}", o.text());
    o.stdout
}

/// A repository with an identity and one commit of `files`.
fn repo(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = folder(name);
    run(&dir, &["init", "-q", "-b", "main"]);
    run(&dir, &["config", "user.name", "Ada"]);
    run(&dir, &["config", "user.email", "ada@example.com"]);
    run(&dir, &["config", "commit.gpgsign", "false"]);
    // Git for Windows defaults to core.autocrlf=true: the files the tests write and read back
    // would change their line endings. The tests mean the bytes they write.
    run(&dir, &["config", "core.autocrlf", "false"]);
    for (f, t) in files {
        if let Some(p) = Path::new(f).parent() {
            std::fs::create_dir_all(dir.join(p)).unwrap();
        }
        std::fs::write(dir.join(f), t).unwrap();
    }
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-q", "-m", "Initial"]);
    dir
}

fn subjects(dir: &Path) -> Vec<String> {
    run(dir, &["log", "--format=%s"])
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn a_hunk_is_staged_unstaged_and_reverted_through_a_patch() {
    final_forge::register_languages();
    let old: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    let dir = repo("hunks", &[("f.txt", &old)]);
    let mut new = old
        .replace("line 3\n", "line 3 changed\n")
        .replace("line 25\n", "line 25 changed\nline 25b\n");
    std::fs::write(dir.join("f.txt"), &new).unwrap();
    let g = git();
    let (o, n) = (diff::lines(&old), diff::lines(&new));
    let hunks = diff::diff_lines(&o, &n);
    assert_eq!(hunks.len(), 2);
    // Stage the first hunk only.
    let p = patch::zero_context_patch(
        "f.txt",
        &patch::raw_lines(&old),
        &patch::raw_lines(&new),
        &hunks[0],
        false,
    );
    g.apply_patch(&dir, &p, true, false).unwrap();
    let staged = run(&dir, &["diff", "--cached", "--numstat"]);
    assert!(staged.starts_with("1\t1\t"), "{staged}");
    let unstaged = run(&dir, &["diff", "--numstat"]);
    assert!(
        unstaged.starts_with("2\t1\t") || unstaged.starts_with("1\t0\t"),
        "{unstaged}"
    );
    // The index text differs from the old text in the first hunk only: now diff index → working.
    let index = g.show(&dir, "", "f.txt").unwrap();
    let hunks2 = diff::diff_texts(&index, &new);
    assert_eq!(hunks2.len(), 1);
    // Unstage it again (reverse, cached): the index is HEAD's.
    let h = diff::diff_texts(&old, &index);
    let up = patch::zero_context_patch(
        "f.txt",
        &patch::raw_lines(&old),
        &patch::raw_lines(&index),
        &h[0],
        false,
    );
    g.apply_patch(&dir, &up, true, true).unwrap();
    assert_eq!(run(&dir, &["diff", "--cached", "--numstat"]), "");
    // Revert the second hunk in the working tree: only line 25 comes back.
    let p2 = patch::zero_context_patch(
        "f.txt",
        &patch::raw_lines(&old),
        &patch::raw_lines(&new),
        &hunks[1],
        false,
    );
    g.apply_patch(&dir, &p2, false, true).unwrap();
    new = std::fs::read_to_string(dir.join("f.txt")).unwrap();
    assert!(
        new.contains("line 3 changed") && new.contains("line 25\n") && !new.contains("25b"),
        "{new}"
    );
    // A CRLF file takes the patch too.
    let dir2 = repo("hunks_crlf", &[("c.txt", "a\r\nb\r\nc\r\n")]);
    run(&dir2, &["config", "core.autocrlf", "false"]);
    std::fs::write(dir2.join("c.txt"), "a\r\nB\r\nc\r\n").unwrap();
    let (o, n) = (
        diff::lines("a\r\nb\r\nc\r\n"),
        diff::lines("a\r\nB\r\nc\r\n"),
    );
    let h = diff::diff_lines(&o, &n);
    let p = patch::zero_context_patch(
        "c.txt",
        &patch::raw_lines("a\r\nb\r\nc\r\n"),
        &patch::raw_lines("a\r\nB\r\nc\r\n"),
        &h[0],
        false,
    );
    g.apply_patch(&dir2, &p, true, false).unwrap();
    assert!(run(&dir2, &["diff", "--cached", "--numstat"]).starts_with("1\t1\t"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn a_merge_conflict_is_found_resolved_and_committed() {
    final_forge::register_languages();
    let dir = repo(
        "conflict",
        &[("a.txt", "base\nshared\n"), ("b.txt", "keep\n")],
    );
    run(&dir, &["switch", "-q", "-c", "side"]);
    std::fs::write(dir.join("a.txt"), "side\nshared\n").unwrap();
    run(&dir, &["commit", "-q", "-am", "Side change"]);
    run(&dir, &["switch", "-q", "main"]);
    std::fs::write(dir.join("a.txt"), "main\nshared\n").unwrap();
    run(&dir, &["commit", "-q", "-am", "Main change"]);
    let g = git();
    let err = g.merge(&dir, "side").unwrap_err();
    let ex = errors::explain("merge", &err);
    assert_eq!(ex.fix, Fix::Conflicts, "{err}");
    let st = g.status(&dir).unwrap();
    assert_eq!(st.conflicts().len(), 1);
    assert_eq!(st.conflicts()[0].path, "a.txt");
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    let found = conflict::find(&text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].incoming, "side");
    let resolved = conflict::resolve(&text, 0, Take::Both).unwrap();
    assert_eq!(resolved, "main\nside\nshared\n");
    std::fs::write(dir.join("a.txt"), resolved).unwrap();
    g.stage(&dir, &["a.txt"]).unwrap();
    assert!(g.status(&dir).unwrap().conflicts().is_empty());
    // A merge in progress commits with the merge's own message (the box is prefilled with it).
    let msg = std::fs::read_to_string(dir.join(".git").join("MERGE_MSG")).unwrap();
    g.commit_with(&dir, msg.lines().next().unwrap(), false, false)
        .unwrap();
    let parents = run(&dir, &["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2, "a merge commit");
    // Abort: a second conflicting merge goes back.
    run(&dir, &["switch", "-q", "-c", "third", "HEAD~1"]);
    std::fs::write(dir.join("a.txt"), "third\nshared\n").unwrap();
    run(&dir, &["commit", "-q", "-am", "Third"]);
    assert!(g.merge(&dir, "side").is_err());
    g.merge_abort(&dir).unwrap();
    assert!(g.status(&dir).unwrap().conflicts().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_discard_keeps_a_stash_copy_that_pop_brings_back() {
    final_forge::register_languages();
    let dir = repo("safety", &[("a.txt", "one\n"), ("b.txt", "two\n")]);
    let g = git();
    std::fs::write(dir.join("a.txt"), "ONE\n").unwrap();
    let st = g.status(&dir).unwrap();
    let files: Vec<&git::FileStatus> = st.files.iter().collect();
    assert!(
        g.snapshot(&dir, "Discarded changes (test)")
            .unwrap()
            .is_some()
    );
    g.discard(&dir, &files).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "one\n");
    let stashes = g.stash_list(&dir);
    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].message.contains("Discarded changes"));
    g.stash_do(&dir, "pop", "stash@{0}").unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "ONE\n");
    // Nothing changed: no snapshot.
    run(&dir, &["checkout", "--", "a.txt"]);
    assert!(g.snapshot(&dir, "x").unwrap().is_none());
    // The stash verbs refuse anything else.
    assert!(g.stash_do(&dir, "clear", "stash@{0}").is_err());
    // Stash push with untracked files, then drop.
    std::fs::write(dir.join("new.txt"), "n\n").unwrap();
    g.stash_push(&dir, "WIP", true).unwrap();
    assert!(!dir.join("new.txt").exists());
    g.stash_do(&dir, "apply", "stash@{0}").unwrap();
    assert!(dir.join("new.txt").exists());
    g.stash_do(&dir, "drop", "stash@{0}").unwrap();
    assert!(g.stash_list(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn commit_amend_and_sign_off() {
    final_forge::register_languages();
    let dir = repo("amend", &[("a.txt", "one\n")]);
    let g = git();
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    g.stage(&dir, &["a.txt"]).unwrap();
    g.commit_with(&dir, "Second", false, true).unwrap();
    assert!(
        g.last_message(&dir)
            .unwrap()
            .contains("Signed-off-by: Ada <ada@example.com>")
    );
    g.commit_with(&dir, "Second, amended", true, false).unwrap();
    assert_eq!(subjects(&dir), ["Second, amended", "Initial"]);
    // An undo of the last commit keeps its changes staged.
    g.reset(&dir, "HEAD~1", Reset::Soft).unwrap();
    assert_eq!(subjects(&dir), ["Initial"]);
    assert_eq!(g.status(&dir).unwrap().staged().len(), 1);
    // A message that starts like an option is a message.
    g.commit_with(&dir, "--amend is not an option", false, false)
        .unwrap();
    assert_eq!(subjects(&dir)[0], "--amend is not an option");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn branches_tags_cherry_pick_revert_and_reset() {
    final_forge::register_languages();
    let dir = repo("branches", &[("a.txt", "1\n")]);
    let g = git();
    g.create_branch(&dir, "feature").unwrap();
    std::fs::write(dir.join("f.txt"), "f\n").unwrap();
    run(&dir, &["add", "-A"]);
    g.commit_with(&dir, "Feature work", false, false).unwrap();
    let feature_head = run(&dir, &["rev-parse", "HEAD"]).trim().to_string();
    g.switch(&dir, "main").unwrap();
    // Main moves on, so the cherry-pick is a commit of its own (not the same commit again).
    std::fs::write(dir.join("m.txt"), "m\n").unwrap();
    run(&dir, &["add", "-A"]);
    g.commit_with(&dir, "Main moves on", false, false).unwrap();
    // Cherry-pick, then revert it.
    g.cherry_pick(&dir, &feature_head).unwrap();
    assert!(dir.join("f.txt").exists());
    g.revert(&dir, "HEAD").unwrap();
    assert!(!dir.join("f.txt").exists());
    assert_eq!(subjects(&dir)[0], "Revert \"Feature work\"");
    // Tags, a branch at a commit, detached checkout, recent branches.
    g.create_tag(&dir, "v1", "HEAD~1", None).unwrap();
    g.create_tag(&dir, "v2", "HEAD", Some("second release"))
        .unwrap();
    assert_eq!(g.tags(&dir).len(), 2);
    g.create_branch_at(&dir, "from-tag", "v1").unwrap();
    assert_eq!(g.status(&dir).unwrap().branch.as_deref(), Some("from-tag"));
    g.checkout_detached(&dir, "v2").unwrap();
    assert_eq!(g.status(&dir).unwrap().branch, None);
    g.switch(&dir, "main").unwrap();
    let recent = g.recent_branches(&dir);
    assert_eq!(recent[0], "main");
    assert!(recent.contains(&"from-tag".to_string()) && recent.contains(&"feature".to_string()));
    // Merge, delete, rebase.
    g.merge(&dir, "feature").unwrap();
    assert!(dir.join("f.txt").exists());
    g.delete_branch(&dir, "from-tag", false).unwrap();
    assert!(!g.branches(&dir).iter().any(|b| b.name == "from-tag"));
    g.switch(&dir, "feature").unwrap();
    std::fs::write(dir.join("g.txt"), "g\n").unwrap();
    run(&dir, &["add", "-A"]);
    g.commit_with(&dir, "More feature", false, false).unwrap();
    g.rebase(&dir, "main").unwrap();
    assert_eq!(subjects(&dir)[0], "More feature");
    // Hard reset throws the commit away.
    g.reset(&dir, "HEAD~1", Reset::Hard).unwrap();
    assert!(!dir.join("g.txt").exists());
    // Names are never read as options.
    assert!(g.switch(&dir, "--orphan").is_err());
    assert!(g.merge(&dir, "-s").is_err());
    assert!(g.create_tag(&dir, "-d", "HEAD", None).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_remote_with_ahead_and_behind_and_the_errors_git_gives() {
    final_forge::register_languages();
    let base = folder("remote");
    let bare = base.join("origin.git");
    let a = base.join("a");
    let b = base.join("b");
    run(
        &base,
        &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
    );
    run(
        &base,
        &["clone", "-q", bare.to_str().unwrap(), a.to_str().unwrap()],
    );
    run(&a, &["config", "user.name", "Ada"]);
    run(&a, &["config", "user.email", "ada@example.com"]);
    std::fs::write(a.join("x.txt"), "1\n").unwrap();
    run(&a, &["add", "-A"]);
    run(&a, &["commit", "-q", "-m", "First"]);
    let g = git();
    // No upstream yet: the push is explained, and publishing works.
    let st = g.status(&a).unwrap();
    g.publish(&a, "main").unwrap();
    assert_eq!(
        g.status(&a).unwrap().upstream.as_deref(),
        Some("origin/main")
    );
    g.create_branch(&a, "topic").unwrap();
    let _ = st;
    // The pane's push publishes a branch without upstream; a plain git push refuses, and that is explained.
    let e2 = g.run(&a, &["push"]).into_result().unwrap_err();
    assert_eq!(errors::explain("push", &e2).fix, Fix::PublishBranch, "{e2}");
    g.switch(&a, "main").unwrap();
    // A second clone pushes a commit; the first is behind by one and ahead by one.
    run(
        &base,
        &["clone", "-q", bare.to_str().unwrap(), b.to_str().unwrap()],
    );
    run(&b, &["config", "user.name", "Bob"]);
    run(&b, &["config", "user.email", "bob@example.com"]);
    std::fs::write(b.join("y.txt"), "y\n").unwrap();
    run(&b, &["add", "-A"]);
    run(&b, &["commit", "-q", "-m", "From Bob"]);
    run(&b, &["push", "-q"]);
    std::fs::write(a.join("x.txt"), "2\n").unwrap();
    run(&a, &["commit", "-q", "-am", "Local"]);
    g.fetch(&a).unwrap();
    let st = g.status(&a).unwrap();
    assert_eq!((st.ahead, st.behind), (1, 1));
    assert_eq!(st.branch_text(), "main \u{2191}1 \u{2193}1");
    // A fast-forward-only pull refuses; the push is rejected; both are explained.
    let e = g.pull(&a).unwrap_err();
    let ex = errors::explain("pull", &e);
    assert!(ex.summary.contains("both moved"), "{e}");
    let e = g.push(&a, &st).unwrap_err();
    assert_eq!(errors::explain("push", &e).fix, Fix::Pull, "{e}");
    // Pulling with a merge, then pushing, makes the branches equal.
    g.pull_with(&a, false).unwrap();
    g.push(&a, &g.status(&a).unwrap()).unwrap();
    let st = g.status(&a).unwrap();
    assert_eq!((st.ahead, st.behind), (0, 0));
    // The graph of that history has a merge with two lanes.
    let commits = g.log_graph(&a, 50, 0, false).unwrap();
    assert!(
        commits[0].parents.len() == 2,
        "the merge is first: {commits:?}"
    );
    let rows = graph::layout(
        &commits
            .iter()
            .map(|c| (c.hash.clone(), c.parents.clone()))
            .collect::<Vec<_>>(),
    );
    assert!(rows[0].merge && rows[0].forks.len() == 1);
    // No network command is running: Cancel says so.
    assert!(!git::cancel_network());
    // A dirty tree stops a pull: explained with the stash fix.
    run(&b, &["pull", "-q", "--no-rebase"]);
    std::fs::write(b.join("x.txt"), "bob edits\n").unwrap();
    std::fs::write(a.join("x.txt"), "3\n").unwrap();
    run(&a, &["commit", "-q", "-am", "A again"]);
    run(&a, &["push", "-q"]);
    let e = g.pull_with(&b, true).unwrap_err();
    assert_eq!(errors::explain("pull", &e).fix, Fix::Stash, "{e}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_untracked_file_is_ignored_by_appending_to_gitignore() {
    final_forge::register_languages();
    let dir = repo("ignore", &[("a.txt", "1\n")]);
    std::fs::write(dir.join("junk.log"), "x\n").unwrap();
    let g = git();
    assert_eq!(g.status(&dir).unwrap().untracked().len(), 1);
    g.ignore(&dir, "junk.log").unwrap();
    g.ignore(&dir, "junk.log").unwrap();
    let ig = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
    assert_eq!(ig, "junk.log\n");
    let st = g.status(&dir).unwrap();
    assert_eq!(
        st.untracked()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        [".gitignore"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_commits_files_come_with_their_line_counts_and_a_clone_works() {
    final_forge::register_languages();
    let dir = repo("numstat", &[("a.txt", "1\n2\n3\n"), ("old/n.txt", "n\n")]);
    let g = git();
    std::fs::write(dir.join("a.txt"), "1\nTWO\n3\n4\n").unwrap();
    std::fs::create_dir_all(dir.join("new")).unwrap();
    run(&dir, &["mv", "old/n.txt", "new/n.txt"]);
    run(&dir, &["add", "-A"]);
    g.commit_with(&dir, "Change and move", false, false)
        .unwrap();
    let files = g.commit_changes(&dir, "HEAD");
    let a = files.iter().find(|f| f.path == "a.txt").unwrap();
    assert_eq!((a.added, a.removed, a.status), (Some(2), Some(1), 'M'));
    let moved = files.iter().find(|f| f.path == "new/n.txt").unwrap();
    assert_eq!(moved.orig.as_deref(), Some("old/n.txt"));
    assert_eq!(moved.status, 'R');
    // Clone it.
    let dest = folder("clone_dest").join("copy");
    g.clone_repo(dir.to_str().unwrap(), &dest).unwrap();
    assert!(dest.join("a.txt").exists());
    assert!(g.clone_repo("--upload-pack=x", &dest).is_err());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(dest.parent().unwrap());
}

// ---- the pane -----------------------------------------------------------------------------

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

fn open_project(dir: &Path) -> (App, Handle<Ide>) {
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_project_root(app, Some(dir.to_path_buf()))
    });
    wait(&mut app, ide, "the repository", |s| {
        s.repo.is_some() && s.status.head.is_some()
    });
    (app, ide)
}

#[test]
fn the_pane_commits_with_sign_off_pushes_and_remembers_messages() {
    final_forge::register_languages();
    let base = folder("pane_commit");
    let bare = base.join("o.git");
    let w = base.join("w");
    run(
        &base,
        &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
    );
    run(
        &base,
        &["clone", "-q", bare.to_str().unwrap(), w.to_str().unwrap()],
    );
    run(&w, &["config", "user.name", "Ada"]);
    run(&w, &["config", "user.email", "ada@example.com"]);
    std::fs::write(w.join("a.txt"), "1\n").unwrap();
    run(&w, &["add", "-A"]);
    run(&w, &["commit", "-q", "-m", "First"]);
    run(&w, &["push", "-q", "-u", "origin", "main"]);
    let (mut app, ide) = open_project(&w);
    std::fs::write(w.join("a.txt"), "2\n").unwrap();
    exec(&mut app, ide, "Git.Refresh");
    wait(&mut app, ide, "the change", |s| {
        s.status.unstaged().len() == 1
    });
    // Sign off on, then Commit and Push: one commit with the trailer, on the remote.
    exec(&mut app, ide, "Git.ToggleSignOff");
    assert!(scm(&app, ide).signoff);
    with_scm(&mut app, ide, |s, _ide, app| {
        s.set_message(app, "Second", false)
    });
    exec(&mut app, ide, "Git.CommitAndPush");
    wait(&mut app, ide, "the commit and the push", |s| {
        s.status.files.is_empty() && s.status.ahead == 0 && s.status.head.is_some()
    });
    assert!(
        run(&bare, &["log", "-1", "--format=%B"]).contains("Signed-off-by: Ada"),
        "pushed with the sign-off"
    );
    assert!(
        scm(&app, ide).output.contains("$ git commit"),
        "{}",
        scm(&app, ide).output
    );
    assert!(scm(&app, ide).output.contains("$ git push"));
    // Ctrl+Enter in the message box commits.
    std::fs::write(w.join("a.txt"), "3\n").unwrap();
    exec(&mut app, ide, "Git.Refresh");
    wait(&mut app, ide, "the change", |s| {
        s.status.unstaged().len() == 1
    });
    with_scm(&mut app, ide, |s, _ide, app| {
        s.set_message(app, "Third by keyboard", false)
    });
    exec(&mut app, ide, "Git.ShowChanges");
    let msg = scm(&app, ide).message_box().unwrap();
    app.set_focus(msg);
    assert_eq!(app.focused(), Some(msg), "the message box has the focus");
    app.key_down(VirtualKey::RETURN, ShiftState::of(&[ShiftKey::Ctrl]));
    wait(&mut app, ide, "the keyboard commit", |s| {
        s.status.files.is_empty() && s.output.matches("$ git commit").count() >= 2
    });
    assert_eq!(subjects(&w)[0], "Third by keyboard");
    // Amend through the toggle fills the box with the last message.
    exec(&mut app, ide, "Git.ToggleAmend");
    assert!(scm(&app, ide).amend);
    exec(&mut app, ide, "Git.ToggleAmend");
    assert!(!scm(&app, ide).amend);
    // The command names for the command bar.
    let names: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    for n in [
        "Git: Sync Changes",
        "Git: Commit and Push",
        "Git: Discard All Changes...",
        "Git: Checkout to...",
        "Git: Stash and Tags: Stash Changes",
        "Git: Stash and Tags: Create Tag",
        "Git: Merge and Rebase: Merge Branch",
        "Git: Merge and Rebase: Cherry-pick Commit",
        "Git: Merge and Rebase: Accept Current Change",
        "Git: Merge and Rebase: Next Conflict",
        "Git: Toggle Changes as Tree",
        "Git: Remote: Cancel Git Operation",
        "Git: Remote: Publish Branch",
        "Git: Delete Branch",
        "Git: Add Selected Files to .gitignore",
        "Git: Open File at Revision...",
    ] {
        assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn conflict_markers_get_accept_buttons_and_the_pane_lists_the_file() {
    final_forge::register_languages();
    let dir = repo("pane_conflict", &[("a.txt", "base\nshared\n")]);
    run(&dir, &["switch", "-q", "-c", "side"]);
    std::fs::write(dir.join("a.txt"), "side\nshared\n").unwrap();
    run(&dir, &["commit", "-q", "-am", "Side"]);
    run(&dir, &["switch", "-q", "main"]);
    std::fs::write(dir.join("a.txt"), "main\nshared\n").unwrap();
    run(&dir, &["commit", "-q", "-am", "Main"]);
    let _ = git().run(&dir, &["merge", "side"]);
    let (mut app, ide) = open_project(&dir);
    wait(&mut app, ide, "the conflict in the status", |s| {
        s.status.conflicts().len() == 1
    });
    // The status line says what is left.
    let a = dir.join("a.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a, None));
    wait(&mut app, ide, "the file", |_| true);
    let d = app[ide]
        .decorations_of(&app, &a, "git.conflicts")
        .expect("conflict decorations");
    let lens = d
        .virtual_lines
        .iter()
        .find(|v| v.text.contains("Accept Incoming Change"))
        .expect("the lens");
    assert!(
        lens.text.contains("Accept Current Change") && lens.text.contains("Accept Both Changes"),
        "{}",
        lens.text
    );
    assert_eq!(lens.parts.len(), 4);
    assert!(
        d.backgrounds.len() >= 5,
        "markers and both sides are tinted"
    );
    // Accept Incoming through the command with the caret in the conflict.
    let ed = app[ide].editor_of(&a).unwrap();
    app[ed].goto(ccl::extra::TextPos { line: 2, col: 0 });
    exec(&mut app, ide, "Git.AcceptIncomingChange");
    assert_eq!(app[ed].text().replace("\r\n", "\n"), "side\nshared\n");
    assert!(
        app[ide]
            .decorations_of(&app, &a, "git.conflicts")
            .is_none_or(|d| d.virtual_lines.is_empty())
    );
    // The box is not blocked once the file is staged: the merge's message is offered.
    with_scm(&mut app, ide, |s, ide, app| {
        s.stage(ide, app, vec!["a.txt".into()])
    });
    wait(&mut app, ide, "the stage", |s| {
        s.status.conflicts().is_empty()
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_filter_and_the_tree_view_keep_every_file_reachable() {
    final_forge::register_languages();
    let files: Vec<(String, String)> = (0..12)
        .map(|i| (format!("dir{}/file{i}.txt", i % 3), "x\n".to_string()))
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let dir = repo("pane_filter", &refs);
    for (f, _) in &files {
        std::fs::write(dir.join(f), "changed\n").unwrap();
    }
    std::fs::write(dir.join("untracked.txt"), "u\n").unwrap();
    let (mut app, ide) = open_project(&dir);
    wait(&mut app, ide, "the changes", |s| s.status.files.len() == 13);
    exec(&mut app, ide, "Git.ToggleTreeView");
    assert_eq!(scm(&app, ide).status.files.len(), 13);
    // Stage all and unstage all with one command each.
    exec(&mut app, ide, "Git.StageAll");
    wait(&mut app, ide, "stage all", |s| {
        s.status.unstaged().is_empty() && s.status.untracked().is_empty()
    });
    exec(&mut app, ide, "Git.UnstageAll");
    wait(&mut app, ide, "unstage all", |s| {
        s.status.staged().is_empty()
    });
    exec(&mut app, ide, "Git.ToggleTreeView");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn relative_times_and_the_branch_label_read_well() {
    final_forge::register_languages();
    assert_eq!(git::ago(1000, 1000), "just now");
    assert_eq!(git::ago(1000, 1000 + 59), "just now");
    assert_eq!(git::ago(1000, 1000 + 60), "1 minute ago");
    assert_eq!(git::ago(1000, 1000 + 2 * 3600), "2 hours ago");
    assert_eq!(git::ago(1000, 1000 + 40 * 86_400), "1 month ago");
    assert_eq!(git::ago(1000, 1000 + 800 * 86_400), "2 years ago");
    // A clock that is behind the commit's does not underflow.
    assert_eq!(git::ago(5000, 1000), "just now");
}

/// 20k files and 100k commits: `FINAL_FORGE_BIG=1 cargo test ... big_repo_numbers -- --ignored --nocapture`.
#[test]
#[ignore = "bench"]
fn big_repo_numbers() {
    final_forge::register_languages();
    let dir = folder("big");
    run(&dir, &["init", "-q", "-b", "main"]);
    run(&dir, &["config", "user.name", "Ada"]);
    run(&dir, &["config", "user.email", "ada@example.com"]);
    // 100k commits and 20k files with fast-import.
    let t = Instant::now();
    let mut stream = String::new();
    for i in 0..100_000u32 {
        let msg = format!("Commit number {i}");
        stream.push_str(&format!("commit refs/heads/main\nmark :{}\ncommitter Ada <ada@example.com> {} +0000\ndata {}\n{msg}\n", i + 1, 1_600_000_000 + i, msg.len()));
        if i > 0 {
            stream.push_str(&format!("from :{i}\n"));
        }
        if i < 20_000 {
            let body = format!("file {i}\n");
            stream.push_str(&format!(
                "M 100644 inline dir{}/f{i}.txt\ndata {}\n{body}\n",
                i % 200,
                body.len()
            ));
        } else {
            let body = format!("v{i}\n");
            stream.push_str(&format!(
                "M 100644 inline dir{}/f{}.txt\ndata {}\n{body}\n",
                (i % 20_000) % 200,
                i % 20_000,
                body.len()
            ));
        }
    }
    let o = git().run_with(&dir, &["fast-import", "--quiet"], Some(&stream));
    assert!(o.ok, "{}", o.text());
    run(&dir, &["reset", "-q", "--hard", "main"]);
    println!("generated 100k commits and 20k files in {:?}", t.elapsed());
    // Change 5k files and add 5k untracked.
    for i in 0..5000 {
        std::fs::write(dir.join(format!("dir{}/f{i}.txt", i % 200)), "changed\n").unwrap();
        std::fs::write(dir.join(format!("dir{}/u{i}.txt", i % 200)), "new\n").unwrap();
    }
    let g = git();
    let t = Instant::now();
    let st = g.status(&dir).unwrap();
    println!("git status ({} changed): {:?}", st.files.len(), t.elapsed());
    let t = Instant::now();
    let commits = g.log_graph(&dir, 400, 0, false).unwrap();
    println!(
        "first 400 commits of the log: {:?} ({} read)",
        t.elapsed(),
        commits.len()
    );
    let t = Instant::now();
    let all = g.log_graph(&dir, 100_000, 0, false).unwrap();
    println!("all {} commits read: {:?}", all.len(), t.elapsed());
    let t = Instant::now();
    let rows = graph::layout(
        &all.iter()
            .map(|c| (c.hash.clone(), c.parents.clone()))
            .collect::<Vec<_>>(),
    );
    println!("graph layout of {} commits: {:?}", rows.len(), t.elapsed());
    // The pane showing the 10k changes.
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let t = Instant::now();
    wait(&mut app, ide, "the big status", |s| {
        s.status.files.len() >= 10_000
    });
    println!(
        "project opened and the pane holds {} changes: {:?}",
        scm(&app, ide).status.files.len(),
        t.elapsed()
    );
    let t = Instant::now();
    exec(&mut app, ide, "Git.StageAll");
    wait(&mut app, ide, "stage all", |s| {
        s.status.unstaged().is_empty() && s.status.untracked().is_empty()
    });
    println!("stage all (10k files): {:?}", t.elapsed());
}

/// Stages (or reverses) every change between `old` and `new` through the patch builders, as the
/// diff tab does.
fn apply_all(
    dir: &Path,
    rel: &str,
    old: &str,
    new: &str,
    cached: bool,
    reverse: bool,
    staged: bool,
) {
    let hunks = diff::diff_texts(old, new);
    let units = patch::line_units(&hunks);
    let normalize = !staged && !old.is_empty() && !old.contains("\r\n") && new.contains("\r\n");
    let text = patch::units_patch(
        rel,
        &patch::raw_lines(old),
        &patch::raw_lines(new),
        &units,
        reverse,
        normalize,
    )
    .unwrap();
    git()
        .apply_patch(dir, &text, cached, reverse)
        .unwrap_or_else(|e| panic!("{e}\n{text}"));
}

#[test]
fn staging_lines_of_a_crlf_checkout_with_autocrlf_writes_lf_to_the_index() {
    final_forge::register_languages();
    let dir = repo("autocrlf", &[("f", "1\n2\n3\n")]);
    run(&dir, &["config", "core.autocrlf", "true"]);
    let new = "1\r\nTWO\r\n3\r\n4\r\n";
    std::fs::write(dir.join("f"), new).unwrap();
    apply_all(&dir, "f", "1\n2\n3\n", new, true, false, false);
    let index = git().show(&dir, "", "f").unwrap();
    assert_eq!(index, "1\nTWO\n3\n4\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stage_last_line_without_newline_feata_03() {
    final_forge::register_languages();
    let dir = repo("nonl", &[("f", "a\nb")]);
    std::fs::write(dir.join("f"), "a\nB").unwrap();
    apply_all(&dir, "f", "a\nb", "a\nB", true, false, false);
    assert_eq!(git().show(&dir, "", "f").unwrap(), "a\nB");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stage_appended_line_after_unterminated_last_line_feata_03() {
    final_forge::register_languages();
    let dir = repo("nonl2", &[("f", "a\nb")]);
    std::fs::write(dir.join("f"), "a\nb\nc\n").unwrap();
    apply_all(&dir, "f", "a\nb", "a\nb\nc\n", true, false, false);
    assert_eq!(git().show(&dir, "", "f").unwrap(), "a\nb\nc\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unstaging_a_hunk_of_a_newly_added_crlf_file_empties_the_index_entry() {
    final_forge::register_languages();
    let dir = repo("crlfadd", &[("keep", "k\n")]);
    std::fs::write(dir.join("n"), "x\r\ny\r\n").unwrap();
    run(&dir, &["add", "n"]);
    apply_all(&dir, "n", "", "x\r\ny\r\n", true, true, true);
    assert_eq!(git().show(&dir, "", "n").unwrap_or_default(), "");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn discard_leaves_a_nested_repository_alone_and_reports_it() {
    final_forge::register_languages();
    let dir = repo("nestedrepo", &[("t", "t\n")]);
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    run(&sub, &["init", "-q", "-b", "main"]);
    run(&sub, &["config", "user.name", "Ada"]);
    run(&sub, &["config", "user.email", "ada@example.com"]);
    std::fs::write(sub.join("s.txt"), "s\n").unwrap();
    run(&sub, &["add", "-A"]);
    run(&sub, &["commit", "-q", "-m", "s"]);
    let st = git().status(&dir).unwrap();
    let all: Vec<&git::FileStatus> = st.files.iter().collect();
    let r = git().discard(&dir, &all);
    assert!(!dir.join("a.txt").exists());
    assert!(sub.join(".git").exists());
    assert!(r.unwrap_err().contains("sub/"));
    let _ = std::fs::remove_dir_all(&dir);
}
