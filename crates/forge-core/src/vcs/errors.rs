//! What git says when it fails, in words and with a way out: the raw
//! text stays available as the details.

/// What the pane can offer to put it right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// Nothing to offer.
    None,
    /// Push with `-u origin <branch>`.
    PublishBranch,
    /// Fetch, then pull.
    Pull,
    /// Stash the changes, then retry.
    Stash,
    /// Show the conflicted files.
    Conflicts,
    /// Explain credential helpers.
    Credentials,
    /// Open the git output.
    Output,
}

impl Fix {
    /// The button's label (`None`: no button).
    pub fn label(self) -> Option<&'static str> {
        match self {
            Fix::None => None,
            Fix::PublishBranch => Some("Publish Branch"),
            Fix::Pull => Some("Pull"),
            Fix::Stash => Some("Stash Changes"),
            Fix::Conflicts => Some("Show Conflicts"),
            Fix::Credentials => Some("How to Sign In"),
            Fix::Output => Some("Show Output"),
        }
    }
}

/// A failure explained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Explained {
    /// One line: what went wrong.
    pub summary: String,
    /// What to do about it.
    pub hint: String,
    pub fix: Fix,
    /// git's own words.
    pub details: String,
}

impl Explained {
    fn new(summary: &str, hint: &str, fix: Fix, raw: &str) -> Self {
        Explained {
            summary: summary.into(),
            hint: hint.into(),
            fix,
            details: raw.trim().to_string(),
        }
    }
}

/// Explains the failure of `op` (`push`, `pull`, `commit`, ...) from git's
/// output `raw`.
pub fn explain(op: &str, raw: &str) -> Explained {
    let t = raw.to_lowercase();
    let has = |s: &str| t.contains(s);
    if has("dubious ownership") {
        return Explained::new(
            "Git does not trust this folder's owner.",
            "Run in a terminal: git config --global --add safe.directory \"<path>\" (the path is in the details), then Git > Refresh.",
            Fix::Output,
            raw,
        );
    }
    if has("has no upstream branch")
        || has("no upstream configured")
        || has("no tracking information")
    {
        return Explained::new(
            "This branch is not published yet.",
            "Publish it to create the branch on the remote and track it.",
            Fix::PublishBranch,
            raw,
        );
    }
    if has("authentication failed")
        || has("could not read username")
        || has("could not read password")
        || has("terminal prompts disabled")
        || has("permission denied (publickey")
        || has("invalid username or password")
        || has("access denied") && has("fatal")
    {
        return Explained::new(
            "Git needs credentials: configure a credential helper.",
            "Sign in once in a terminal (git push) with a credential helper set (git config --global credential.helper), or use an SSH key.",
            Fix::Credentials,
            raw,
        );
    }
    if has("could not resolve host")
        || has("unable to access")
        || has("connection timed out")
        || has("network is unreachable")
        || has("could not read from remote repository")
    {
        return Explained::new(
            "The remote could not be reached.",
            "Check the network and the remote's address (git remote -v), then try again.",
            Fix::Output,
            raw,
        );
    }
    if has("non-fast-forward")
        || has("fetch first")
        || has("[rejected]")
        || has("updates were rejected")
    {
        return Explained::new(
            "The remote has commits you do not have.",
            "Pull first, then push again.",
            Fix::Pull,
            raw,
        );
    }
    if has("not possible to fast-forward")
        || has("divergent branches")
        || has("need to specify how to reconcile")
    {
        return Explained::new(
            "Your branch and its upstream have both moved.",
            "Pull with merge or with rebase (Git > Branches), then push.",
            Fix::Output,
            raw,
        );
    }
    if has("automatic merge failed")
        || has("conflict (")
        || has("fix conflicts")
        || has("could not apply") && has("conflict")
    {
        return Explained::new(
            "The merge stopped on conflicts.",
            "Resolve the files under Merge Conflicts, stage them, then commit.",
            Fix::Conflicts,
            raw,
        );
    }
    if has("would be overwritten by")
        || has("please commit your changes or stash them")
        || has("local changes to the following files would be overwritten")
        || has("your local changes")
        || has("you have unstaged changes")
        || has("you have uncommitted changes")
        || has("commit or stash")
    {
        return Explained::new(
            "Uncommitted changes are in the way.",
            "Commit or stash them first, then try again.",
            Fix::Stash,
            raw,
        );
    }
    if has("hook") && (has("failed") || has("declined") || has("exited with") || has("rejected")) {
        return Explained::new(
            "A git hook stopped the operation.",
            "The hook's output has the reason; fix it and try again.",
            Fix::Output,
            raw,
        );
    }
    if has("index.lock") {
        return Explained::new(
            "Another git command is running (index.lock exists).",
            "Wait for it to finish; if none is running, delete .git/index.lock.",
            Fix::None,
            raw,
        );
    }
    if has("not a git repository") {
        return Explained::new(
            "This folder is not a Git repository.",
            "Initialize one from Source Control.",
            Fix::None,
            raw,
        );
    }
    if has("nothing to commit") || has("no changes added to commit") {
        return Explained::new(
            "There is nothing to commit.",
            "Stage some changes first.",
            Fix::None,
            raw,
        );
    }
    if has("detached head") && op != "switch" {
        return Explained::new(
            "HEAD is detached.",
            "Create a branch here (Git > Branches) so new commits are not lost.",
            Fix::None,
            raw,
        );
    }
    if has("please tell me who you are")
        || has("unable to auto-detect email")
        || has("empty ident name")
    {
        return Explained::new(
            "Git does not know who you are.",
            "Set user.name and user.email (git config --global user.name \"...\").",
            Fix::None,
            raw,
        );
    }
    if has("did not finish within") {
        return Explained::new(
            "Git took too long and was stopped.",
            "The repository may be very large or locked; try again.",
            Fix::Output,
            raw,
        );
    }
    if has("canceled by user") {
        return Explained::new("Canceled.", "", Fix::None, raw);
    }
    let first = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("git failed");
    let first = first
        .trim_start_matches("fatal: ")
        .trim_start_matches("error: ");
    Explained::new(&format!("git {op} failed: {first}"), "", Fix::Output, raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_failures_are_mapped() {
        let e = explain(
            "push",
            "fatal: The current branch dev has no upstream branch.\nTo push the current branch and set the remote as upstream, use\n",
        );
        assert_eq!(e.fix, Fix::PublishBranch);
        let e = explain(
            "push",
            " ! [rejected]        main -> main (non-fast-forward)\nerror: failed to push some refs",
        );
        assert_eq!(e.fix, Fix::Pull);
        let e = explain(
            "pull",
            "Auto-merging a.rs\nCONFLICT (content): Merge conflict in a.rs\nAutomatic merge failed; fix conflicts and then commit the result.",
        );
        assert_eq!(e.fix, Fix::Conflicts);
        let e = explain(
            "push",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
        );
        assert_eq!(e.fix, Fix::Credentials);
        assert!(e.summary.contains("credential helper"));
        let e = explain(
            "switch",
            "error: Your local changes to the following files would be overwritten by checkout:\n\ta.rs\nPlease commit your changes or stash them before you switch branches.",
        );
        assert_eq!(e.fix, Fix::Stash);
        let e = explain(
            "pull",
            "error: cannot pull with rebase: You have unstaged changes.\nerror: Please commit or stash them.",
        );
        assert_eq!(e.fix, Fix::Stash);
        let e = explain(
            "commit",
            "husky - pre-commit hook exited with code 1 (error)",
        );
        assert!(e.summary.contains("hook"));
        let e = explain("pull", "fatal: Not possible to fast-forward, aborting.");
        assert!(e.summary.contains("both moved"));
        let e = explain(
            "fetch",
            "fatal: unable to access 'https://x/': Could not resolve host: x",
        );
        assert!(e.summary.contains("could not be reached"));
        let e = explain(
            "commit",
            "Author identity unknown\n*** Please tell me who you are.",
        );
        assert!(e.summary.contains("who you are"));
    }

    #[test]
    fn unknown_failures_keep_the_first_line_and_details() {
        let e = explain("tag", "fatal: tag 'x' already exists\nmore");
        assert_eq!(e.summary, "git tag failed: tag 'x' already exists");
        assert!(e.details.contains("more"));
    }

    #[test]
    fn dubious_ownership_is_explained() {
        let e = explain(
            "rev-parse",
            "fatal: detected dubious ownership in repository at 'D:/x'\n",
        );
        assert_eq!(e.summary, "Git does not trust this folder's owner.");
        assert!(e.hint.contains("safe.directory"));
    }
}
