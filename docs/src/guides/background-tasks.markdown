# Background tasks

Long jobs (a test run, a search, a scan) can be listed in one place with a **Cancel**.
While at least one job runs, the status bar shows **Tasks (n)**; click it, or run the
command **Background Tasks: Show** from the command palette, to open the **Background Tasks**
tab of the bottom pane.

| Column | Shows |
|---|---|
| Task | what the job is |
| Elapsed | how long it has run (`1:05`, `1:02:03`) |
| Progress | a percentage when the job reports one, `...` when it cannot say |
| State | Running, or Running (no cancel) for a job that cannot be stopped |

## Canceling

- Select a row and press <kbd>Enter</kbd>: the IDE asks, then cancels the job.
- <kbd>Delete</kbd> cancels the selected row without asking.
- **Background Tasks: Cancel Selected** and **Background Tasks: Cancel All** do the same from the
  command palette.

A canceled job leaves the list at once. A job that ends by itself leaves it too, and the chip
disappears when nothing runs.

## Settings

| Key | Effect |
|---|---|
| `bgtasks.chip=false` | hides the **Tasks (n)** chip (the list and the commands stay) |

## What is listed today

The list is fed by a small registry that features call when a job starts
(`bgtasks::register`, with the cancel action) and drop when it ends. Existing features still use
their own cancel commands (Cancel in the SQL editor, Stop in the Test Explorer, the Profiler's
Stop); they move onto the registry one by one, so the list can be empty while one of them runs.
