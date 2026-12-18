//! Stage, unstage and revert selected lines from a diff tab.
//!
//! In an open diff tab (Source Control, double-click a changed file) select lines and run, from
//! the command palette, **Git: Stage Selected Lines** (unstaged diff), **Git: Unstage Selected
//! Lines** (staged diff) or **Git: Revert Selected Lines** (unstaged diff).  Without a
//! selection the caret's line counts.  In the side-by-side view a selection in either editor
//! counts; in the inline view the selected `+` and `-` rows do.  A modified line is taken whole
//! (the removed line and the line that replaces it); changes in several hunks inside the selection
//! are all taken; the lines not selected stay as they were.
//!
//! The work is a zero-context patch of just the selected changes (`vcs::patch::units_patch`)
//! applied with `git apply --cached` (stage), `--cached --reverse` (unstage) or `--reverse` on
//! the working tree (revert; a stash entry made first by `git stash create` keeps a copy, so one
//! stash apply takes the revert back).  Line endings of CRLF files are kept.  Staging and
//! reverting write to the repository, so Restricted Mode (an untrusted folder) refuses them.
//!
//! The commands live in the palette only; the per-hunk Stage, Unstage and Revert links in the
//! diff are unchanged.

use super::scm::{LineOp, ScmFeature};
use super::*;

pub const STAGE: &str = "Git.StageSelectedLines";
pub const UNSTAGE: &str = "Git.UnstageSelectedLines";
pub const REVERT: &str = "Git.RevertSelectedLines";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(STAGE, "Git: Stage Selected Lines"),
    CommandSpec::new(UNSTAGE, "Git: Unstage Selected Lines"),
    CommandSpec::new(REVERT, "Git: Revert Selected Lines"),
];

#[derive(Default)]
pub struct LineStageFeature;

impl IdeFeature for LineStageFeature {
    fn id(&self) -> &'static str {
        "linestage"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let op = match cmd {
            STAGE => LineOp::Stage,
            UNSTAGE => LineOp::Unstage,
            REVERT => LineOp::Revert,
            _ => return,
        };
        if ide
            .with_feature::<ScmFeature, _>(app, |s, ide, app| s.line_op(ide, app, op))
            .is_none()
        {
            ide.set_status(app, "Source control is not available.");
        }
    }
}
