# Source control

Final Forge works with **Git** through the `git` program you already
have, with your own configuration, credentials and hooks. Install Git
from [git-scm.com](https://git-scm.com) if you don't have it.

## The Source Control pane

**Git > Source Control** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>G</kbd>)
opens the **Source Control** tab beside Projects. The tab shows how many
files changed: **Source Control (3)**.

![The Source Control pane (top right): the branch with icon buttons for Sync, Pull, Push, Fetch and Refresh, the commit box with its Commit button and drop-down, and the Changes and Untracked Files groups; at the center a side by side diff of the open file](../images/source-control.png)

- If the project is not in a repository, the pane says so and offers
  **Initialize Repository** (also **Git > Initialize Repository**).
- If Git is not installed, the pane says where to get it.

### Changes

Changed files are grouped:

| Group | What it holds |
|---|---|
| Merge Conflicts | files with conflicts to resolve |
| Staged Changes | what the next commit will contain |
| Changes | edits not staged yet |
| Untracked Files | new files Git does not track yet |

Each file shows its folder and a letter: **M** modified, **A** added,
**D** deleted, **R** renamed, **U** untracked.

- **Double-click** (or <kbd>Enter</kbd>) opens the file's diff.
- <kbd>Space</kbd> stages the selection, or unstages it if it is all
  staged.
- <kbd>Del</kbd> discards changes, after asking. Discarding cannot be
  undone, and it deletes untracked files.
- Right-click for Open Diff, Open File, Stage, Unstage, Discard Changes,
  File History, Stage All and Unstage All.
- Selecting a group stages, unstages or discards every file in it.

### Committing

Type a message in the box (it says *Enter commit message*) and click **Commit** (or press
<kbd>Ctrl</kbd>+<kbd>Enter</kbd>, or choose **Git > Commit**). If nothing
is staged, Final Forge asks whether to stage everything and commit it.

The arrow beside **Commit** opens more ways to commit: *Commit and Push*,
*Amend Last Commit* (replaces the last commit; the box fills with its message so
you can edit it, and the button reads **Amend**), *Sign Off* and *Undo Last Commit*.

### Pull, push and fetch

The icon buttons at the top of the pane (hover one for its name), and the Git
menu. **Log** is **Git > Show Log**, not a button:

- **Pull** pulls with `--ff-only`, so it never makes a merge commit
  without you knowing.
- **Push** pushes. A branch's first push sets its upstream on `origin`.
- **Fetch** fetches from every remote and prunes deleted branches.

The output goes to the **Git** page in the bottom pane. Its **Output**
button shows it again later.

## Branches

The current branch shows in the status bar and at the top of the pane,
with commits ahead (↑) and behind (↓) its upstream: **⎇ main ↑1**.

- **Git > Switch Branch...**, or click the branch at the top of the pane.
  Pick a branch; picking a remote branch makes a local branch that tracks
  it.
- **Git > New Branch...** (or **+ Create New Branch...** in the switch
  list) makes a branch from the current commit and switches to it.

## Diffs

A diff opens in an editor tab named **file ↔ diff**. It is read-only.

- **Side by side:** the old text on the left and the new on the right.
  Deleted lines are red, added lines green, changed lines blue. Blank
  filler rows keep the two sides level, and they scroll together.
- **Inline:** one view with deleted and added lines interleaved. Switch
  with the **Inline / Side by Side** button. Final Forge remembers your
  choice.
- **Next** and **Previous** (<kbd>Alt</kbd>+<kbd>F5</kbd>,
  <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F5</kbd>) go from change to change.
- **Open File** opens the file for editing.
- Close the tab with its **×**.

### Stage, unstage or revert selected lines

Each hunk has its own **Stage Hunk**, **Revert Hunk** and **Unstage Hunk**
links. To take less than a hunk, select the changed lines and run one of
these from the command palette (<kbd>F1</kbd>):

- **Git: Stage Selected Lines** in a diff of unstaged changes adds only
  those changes to the index.
- **Git: Unstage Selected Lines** in a diff of staged changes takes only
  those changes out of the index again.
- **Git: Revert Selected Lines** in a diff of unstaged changes throws the
  selected changes away in your working copy. A copy of the file's
  changes is kept in the stash list first, so one **stash apply** brings it
  back. Nothing is asked.

What counts as selected:

- Side by side, a selection in either editor counts. Inline, the selected
  `+` and `-` rows count. With no selection the line the caret is on counts.
- A changed line is taken whole: the old line and the line that replaces it.
  A line that was only added or only removed is taken on its own.
- A selection over several hunks takes the selected changes of each. Lines
  you did not select stay as they were, in the index and in the file.
- Files with Windows (CRLF) line endings keep them.

Staging and reverting write to the repository, so they do not run in
Restricted Mode (an untrusted folder). Run **Git: Refresh** or open the diff
again after you change the file by hand; the tab shows the file as it was
when it opened.

Where a diff compares:

- A file under Changes: the staged version with your working copy.
- A file under Staged Changes: the last commit with the staged version.
- **Git > Compare with Last Commit** (also in the editor's context menu):
  the last commit with the editor's current text, including unsaved
  edits.

## Change bars in the editor

While you edit, the gutter marks lines that differ from the last commit:

- a **green bar** for added lines;
- a **blue bar** for changed lines;
- a **red wedge** where lines were deleted.

The overview ruler beside the scroll bar shows the same marks for the
whole file. **Git > Next Change** and **Previous Change** jump between
them in the editor too.

## Blame

**Git > Toggle Blame** (also in the editor's context menu) shows who
last changed each block of lines, how long ago, and the commit's subject,
in gray at the end of the block's first line. Lines you have not
committed yet show "You, not committed yet". Choose the command again to
hide it.

## History and log

- **Git > File History** lists the commits that changed the current file,
  following renames, on the **Git** page. Click a commit to see its
  message and changed files. Double-click it to see the file's diff in
  that commit.
- **Git > Show Log** lists the latest commits on the current branch, with
  their branches and tags.

Final Forge refreshes the status by itself every few seconds, so changes
you make in a terminal show up too. **Git > Refresh** refreshes it now.
