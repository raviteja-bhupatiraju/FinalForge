//! The rest of what the Source Control pane asks of git: stashes, tags,
//! merge, rebase, cherry-pick, revert, reset, clone, the files of a
//! commit with their line counts, recent branches.  Every call runs git
//! and waits: the pane calls them on worker threads.

use std::path::Path;

use super::git::Git;
use super::patch::{self, FileDiff};

/// One stash entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stash {
    /// `stash@{0}`.
    pub name: String,
    pub message: String,
}

/// A file changed by a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFile {
    pub path: String,
    /// A rename's old path.
    pub orig: Option<String>,
    /// `A`, `M`, `D`, `R`...
    pub status: char,
    /// Lines added and removed (`None`: binary).
    pub added: Option<usize>,
    pub removed: Option<usize>,
}

/// How far `reset` goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reset {
    Soft,
    Mixed,
    Hard,
}

impl Reset {
    fn flag(self) -> &'static str {
        match self {
            Reset::Soft => "--soft",
            Reset::Mixed => "--mixed",
            Reset::Hard => "--hard",
        }
    }
}

/// Parses `git stash list --format=%gd%x09%gs`.
pub fn parse_stashes(out: &str) -> Vec<Stash> {
    out.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(n, m)| Stash {
            name: n.to_string(),
            message: m.to_string(),
        })
        .collect()
}

/// The branches `git reflog` shows checking out, newest first, without
/// repeats: parses `%gs` lines (`checkout: moving from a to b`).
pub fn parse_recent_branches(out: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for l in out.lines() {
        let Some(rest) = l.strip_prefix("checkout: moving from ") else {
            continue;
        };
        let Some((_, to)) = rest.rsplit_once(" to ") else {
            continue;
        };
        let to = to.trim();
        // A commit (detached) is not a branch.
        if to.len() >= 7 && to.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        if !seen.iter().any(|s| s == to) {
            seen.push(to.to_string());
        }
    }
    seen
}

/// Parses `git show --numstat --name-status` style output: the files of
/// a commit.  `status_out`: `--name-status -M` lines (`M\tpath`,
/// `R100\told\tnew`); `numstat_out`: `--numstat` lines (`3\t1\tpath`, `-\t-\tpath`; renames
/// as `old => new`/`{a => b}`).
pub fn parse_commit_files(status_out: &str, numstat_out: &str) -> Vec<CommitFile> {
    let mut files: Vec<CommitFile> = Vec::new();
    for l in status_out.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let Some(code) = f.first().and_then(|c| c.chars().next()) else {
            continue;
        };
        if (code == 'R' || code == 'C') && f.len() >= 3 {
            files.push(CommitFile {
                path: f[2].to_string(),
                orig: Some(f[1].to_string()),
                status: code,
                added: None,
                removed: None,
            });
        } else if f.len() >= 2 {
            files.push(CommitFile {
                path: f[1].to_string(),
                orig: None,
                status: code,
                added: None,
                removed: None,
            });
        }
    }
    for l in numstat_out.lines() {
        let f: Vec<&str> = l.splitn(3, '\t').collect();
        if f.len() < 3 {
            continue;
        }
        let path = numstat_new_path(f[2]);
        if let Some(file) = files.iter_mut().find(|x| x.path == path) {
            file.added = f[0].parse().ok();
            file.removed = f[1].parse().ok();
        }
    }
    files
}

/// The new path of a numstat name: `a/{b => c}/d` is `a/c/d`, `x => y` is `y`.
fn numstat_new_path(s: &str) -> String {
    // The `}` after the `{` (a file name may hold a `}` before it).
    if let Some(open) = s.find('{')
        && let Some(close) = s[open..].find('}').map(|c| open + c)
        && let Some((_, new)) = s[open + 1..close].split_once(" => ")
    {
        let joined = format!("{}{}{}", &s[..open], new, &s[close + 1..]);
        return joined.replace("//", "/");
    }
    match s.split_once(" => ") {
        Some((_, new)) => new.to_string(),
        None => s.to_string(),
    }
}

impl Git {
    /// Commits; `signoff` adds a `Signed-off-by` line.
    pub fn commit_with(
        &self,
        root: &Path,
        message: &str,
        amend: bool,
        signoff: bool,
    ) -> Result<String, String> {
        let mut args = vec!["commit", "-F", "-"];
        if amend {
            args.push("--amend");
        }
        if signoff {
            args.push("--signoff");
        }
        self.run_with(root, &args, Some(message)).into_result()
    }

    /// Saves what is changed (index and working tree) as a stash entry
    /// without touching anything, so a discard can be taken back.  `None`:
    /// nothing to save.
    pub fn snapshot(&self, root: &Path, message: &str) -> Result<Option<String>, String> {
        let o = self.run(root, &["stash", "create"]);
        if !o.ok {
            return Err(o.text());
        }
        let sha = o.stdout.trim().to_string();
        if sha.is_empty() {
            return Ok(None);
        }
        self.run(root, &["stash", "store", "-m", message, &sha])
            .into_result()?;
        Ok(Some(sha))
    }

    pub fn stash_push(
        &self,
        root: &Path,
        message: &str,
        untracked: bool,
    ) -> Result<String, String> {
        let mut args = vec!["stash", "push", "-m", message];
        if untracked {
            args.push("--include-untracked");
        }
        self.run(root, &args).into_result()
    }

    pub fn stash_list(&self, root: &Path) -> Vec<Stash> {
        parse_stashes(
            &self
                .run_ro(root, &["stash", "list", "--format=%gd%x09%gs"])
                .stdout,
        )
    }

    /// `pop`, `apply` or `drop` of a stash (`stash@{n}`).
    pub fn stash_do(&self, root: &Path, verb: &str, name: &str) -> Result<String, String> {
        if !matches!(verb, "pop" | "apply" | "drop") || !name.starts_with("stash@{") {
            return Err(format!("'{verb} {name}' is not a stash action."));
        }
        self.run(root, &["stash", verb, name]).into_result()
    }

    pub fn tags(&self, root: &Path) -> Vec<String> {
        self.run(root, &["tag", "--sort=-creatordate"])
            .stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// A tag at `rev` (annotated when `message` is given).
    pub fn create_tag(
        &self,
        root: &Path,
        name: &str,
        rev: &str,
        message: Option<&str>,
    ) -> Result<String, String> {
        check_name(name)?;
        check_name(rev)?;
        match message {
            Some(m) if !m.trim().is_empty() => self
                .run(root, &["tag", "-a", "-m", m, name, rev])
                .into_result(),
            _ => self.run(root, &["tag", name, rev]).into_result(),
        }
    }

    pub fn delete_tag(&self, root: &Path, name: &str) -> Result<String, String> {
        check_name(name)?;
        self.run(root, &["tag", "-d", name]).into_result()
    }

    /// A branch at `rev`, switched to.
    pub fn create_branch_at(&self, root: &Path, name: &str, rev: &str) -> Result<String, String> {
        check_name(name)?;
        check_name(rev)?;
        self.run(root, &["switch", "-c", name, rev]).into_result()
    }

    pub fn delete_branch(&self, root: &Path, name: &str, force: bool) -> Result<String, String> {
        check_name(name)?;
        self.run(root, &["branch", if force { "-D" } else { "-d" }, name])
            .into_result()
    }

    pub fn merge(&self, root: &Path, branch: &str) -> Result<String, String> {
        check_name(branch)?;
        self.run(root, &["merge", "--no-edit", branch])
            .into_result()
    }

    pub fn merge_abort(&self, root: &Path) -> Result<String, String> {
        self.run(root, &["merge", "--abort"]).into_result()
    }

    pub fn cherry_pick_abort(&self, root: &Path) -> Result<String, String> {
        self.run(root, &["cherry-pick", "--abort"]).into_result()
    }

    pub fn revert_abort(&self, root: &Path) -> Result<String, String> {
        self.run(root, &["revert", "--abort"]).into_result()
    }

    /// The repository's own git folder (`.git`, or the folder a linked worktree's or a submodule's
    /// `.git` file points to): where `MERGE_HEAD` and friends live (FEATA-12).
    pub fn git_dir(&self, root: &Path) -> Option<std::path::PathBuf> {
        let o = self.run_ro(root, &["rev-parse", "--absolute-git-dir"]);
        let t = o.stdout.trim();
        (o.ok && !t.is_empty()).then(|| {
            let p = std::path::PathBuf::from(t);
            if cfg!(windows) {
                std::path::PathBuf::from(p.to_string_lossy().replace('/', "\\"))
            } else {
                p
            }
        })
    }

    pub fn rebase(&self, root: &Path, onto: &str) -> Result<String, String> {
        check_name(onto)?;
        self.run(root, &["rebase", onto]).into_result()
    }

    pub fn rebase_abort(&self, root: &Path) -> Result<String, String> {
        self.run(root, &["rebase", "--abort"]).into_result()
    }

    pub fn cherry_pick(&self, root: &Path, hash: &str) -> Result<String, String> {
        check_name(hash)?;
        self.run(root, &["cherry-pick", hash]).into_result()
    }

    pub fn revert(&self, root: &Path, hash: &str) -> Result<String, String> {
        check_name(hash)?;
        self.run(root, &["revert", "--no-edit", hash]).into_result()
    }

    pub fn reset(&self, root: &Path, hash: &str, mode: Reset) -> Result<String, String> {
        check_name(hash)?;
        self.run(root, &["reset", mode.flag(), hash]).into_result()
    }

    /// A commit checked out (a detached HEAD).
    pub fn checkout_detached(&self, root: &Path, rev: &str) -> Result<String, String> {
        check_name(rev)?;
        self.run(root, &["switch", "--detach", rev]).into_result()
    }

    /// Pull with a merge commit or a rebase (the plain pull is fast-forward only).
    pub fn pull_with(&self, root: &Path, rebase: bool) -> Result<String, String> {
        self.run(
            root,
            &[
                "pull",
                if rebase { "--rebase" } else { "--no-rebase" },
                "--no-edit",
            ],
        )
        .into_result()
    }

    /// Pushes `branch` to `origin` and sets it as the upstream.
    pub fn publish(&self, root: &Path, branch: &str) -> Result<String, String> {
        check_name(branch)?;
        self.run(root, &["push", "-u", "origin", branch])
            .into_result()
    }

    /// Clones `url` into `dest` (which must not exist or be empty).
    pub fn clone_repo(&self, url: &str, dest: &Path) -> Result<String, String> {
        check_name(url)?;
        // Absolute: git runs in the parent, where a relative `dest` would mean another folder
        // (and a bare name's parent, `""`, is no folder at all).
        let dest = std::path::absolute(dest).unwrap_or_else(|_| dest.to_path_buf());
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let _ = std::fs::create_dir_all(parent);
        let d = dest.to_string_lossy().to_string();
        self.run(parent, &["clone", "--", url, &d]).into_result()
    }

    /// The log for the graph: `skip` commits skipped, topological order,
    /// all branches when `all`.
    pub fn log_graph(
        &self,
        root: &Path,
        max: usize,
        skip: usize,
        all: bool,
    ) -> Result<Vec<super::git::Commit>, String> {
        let n = format!("-n{max}");
        let sk = format!("--skip={skip}");
        let mut args = vec![
            "log",
            &n,
            &sk,
            "--topo-order",
            "--date=short",
            super::git::LOG_FORMAT,
        ];
        if all {
            args.push("--all");
        }
        let o = self.run_ro(root, &args);
        if o.ok {
            Ok(super::git::parse_log(&o.stdout))
        } else if o.stderr.contains("does not have any commits")
            || o.stderr.contains("bad default revision")
        {
            Ok(Vec::new())
        } else {
            Err(o.text())
        }
    }

    /// The branches checked out lately, newest first.
    pub fn recent_branches(&self, root: &Path) -> Vec<String> {
        parse_recent_branches(
            &self
                .run(root, &["reflog", "-n", "300", "--format=%gs"])
                .stdout,
        )
    }

    /// The files a commit changed, with their line counts.
    pub fn commit_changes(&self, root: &Path, hash: &str) -> Vec<CommitFile> {
        let status = self.run_ro(root, &["show", "--format=", "--name-status", "-M", hash]);
        let numstat = self.run_ro(root, &["show", "--format=", "--numstat", "-M", hash]);
        parse_commit_files(&status.stdout, &numstat.stdout)
    }

    /// One file's diff against the index (or, `staged`, the index against HEAD).
    pub fn file_diff(&self, root: &Path, path: &str, staged: bool) -> Result<FileDiff, String> {
        let mut args = vec!["--literal-pathspecs", "diff", "--no-color", "-U3"];
        if staged {
            args.push("--cached");
        }
        args.extend(["--", path]);
        let o = self.run_ro(root, &args);
        if o.ok {
            Ok(patch::parse(&o.stdout))
        } else {
            Err(o.text())
        }
    }

    /// Applies `patch` to the index (`cached`) or the working tree, in
    /// reverse to unstage or revert.
    pub fn apply_patch(
        &self,
        root: &Path,
        patch: &str,
        cached: bool,
        reverse: bool,
    ) -> Result<String, String> {
        let mut args = vec![
            "apply",
            "--recount",
            "--unidiff-zero",
            "--whitespace=nowarn",
        ];
        if cached {
            args.push("--cached");
        }
        if reverse {
            args.push("--reverse");
        }
        args.push("-");
        self.run_with(root, &args, Some(patch)).into_result()
    }

    /// Appends `pattern` to the repository's `.gitignore`.
    pub fn ignore(&self, root: &Path, pattern: &str) -> Result<(), String> {
        use std::io::Write;
        let path = root.join(".gitignore");
        let existing = std::fs::read_to_string(&path).unwrap_or_default();
        if existing.lines().any(|l| l.trim() == pattern) {
            return Ok(());
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("Could not write .gitignore: {e}"))?;
        let lead = if existing.is_empty() || existing.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        f.write_all(format!("{lead}{pattern}\n").as_bytes())
            .map_err(|e| format!("Could not write .gitignore: {e}"))
    }
}

/// A name or revision typed by the user is never read as an option.
fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('-') {
        return Err(format!("'{name}' is not valid here."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stashes_are_parsed() {
        let s =
            parse_stashes("stash@{0}\tOn main: WIP on mod3\nstash@{1}\tWIP on dev: abc123 msg\n");
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "stash@{0}");
        assert_eq!(s[1].message, "WIP on dev: abc123 msg");
    }

    #[test]
    fn recent_branches_come_from_the_reflog() {
        let out = "commit: x\ncheckout: moving from main to feature/a\ncheckout: moving from feature/a to main\ncheckout: moving from main to 1234567890abcdef\ncheckout: moving from 1234567890abcdef to bugfix\n";
        assert_eq!(
            parse_recent_branches(out),
            ["feature/a", "main", "bugfix"].map(String::from)
        );
    }

    #[test]
    fn commit_files_get_their_counts() {
        let status = "M\tsrc/a.rs\nA\tnew.txt\nR100\told/x.rs\tnew/x.rs\nM\timg.png\n";
        let numstat = "3\t1\tsrc/a.rs\n10\t0\tnew.txt\n0\t0\told/x.rs => new/x.rs\n-\t-\timg.png\n";
        let f = parse_commit_files(status, numstat);
        assert_eq!(f.len(), 4);
        assert_eq!((f[0].added, f[0].removed), (Some(3), Some(1)));
        assert_eq!(f[1].status, 'A');
        assert_eq!(f[2].orig.as_deref(), Some("old/x.rs"));
        assert_eq!(f[2].added, Some(0));
        assert_eq!(f[3].added, None);
        assert_eq!(numstat_new_path("src/{a => b}/c.rs"), "src/b/c.rs");
        assert_eq!(numstat_new_path("{ => sub}/c.rs"), "sub/c.rs");
        assert_eq!(numstat_new_path("a}b{c.txt"), "a}b{c.txt");
    }
}
