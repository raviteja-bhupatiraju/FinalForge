# Tasks

The **Tasks** window (**View > Tool Windows > Tasks**, or **Tasks: Show Task List**,
<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>J</kbd>) is a small to-do list for the project that
remembers which files you had open for each task, like Eclipse Mylyn's task-focused
interface. There are no issue-tracker connectors: the tasks live on your machine.

## The list

Columns: Status (Active, Open, Done), Title, Due (`!` marks an overdue date), Time and Files
(how many files the task's context holds). The tab says `Tasks (3 open)`. The box above the
table filters by text (title and notes) and the drop-down chooses Open, Done or All.
Double-click or <kbd>Enter</kbd> activates a task; the context menu has Activate, Deactivate,
Mark Done, Reopen, Edit Notes, Set Due Date, Rename and Delete.

Commands (also in the command palette, <kbd>Ctrl</kbd>+<kbd>Q</kbd>): **Tasks: New Task...**,
**Tasks: Activate Task...** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>J</kbd>), **Tasks: Deactivate
Task**, **Tasks: Mark Active Task Done**, and **Tasks: Create Task from TODO Comment** (also in
the TODO window's context menu).

## The context

Only one task is active. Activating a task saves the context of the old one (the open files of
the project, the caret of each and the tab in front), closes the tabs that are not in the new
task's context, and opens the new task's files. A file with unsaved changes is never closed: it
stays open and the status bar says how many were left. Files you open or edit while a task is
active join its context. Activating a task when none was active keeps your tabs and records them
if the task had no context yet. Deactivating leaves the tabs as they are.

## Time

While a task is active, the minutes in which you did something in the IDE (typed, moved the
caret, switched files) count for it. The status bar shows `Task: <title>  1h 05m` (no time
until the first full minute); click it to open the list. The active task comes back when you
reopen the project.

The tasks are stored as JSON beside the IDE's settings file, one file per project, never in the
project folder. The MCP tools `list_tasks` and `create_task` give agents the same list.
