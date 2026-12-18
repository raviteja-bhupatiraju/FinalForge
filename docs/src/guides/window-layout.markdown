# Tool windows and layouts

The panes of Final Forge (Messages, Output, Problems, the debugger's
Locals and Call Stack, Structure, Outline, Projects, Source Control...)
are *tool windows*: tabs in the bottom pane or in the docks on the left
and right. You choose which ones you see.

## Notifications

Every message the status bar shows is also kept in **View > Tool Windows >
Notifications: Show** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>N</kbd>),
and so are failures that used to go only to the Output pane or a log: a build
that did not compile, a program that exited with an error, a language server
that did not start, a cleanup that failed in the background.

- The **bell** in the status bar shows a bell and the number (`3`) while three are
  unread. Click it to open the list.
  A screen reader hears *Notifications, 3 unread*.
- The list shows the last 200, newest first: time, level (Error, Warning,
  Info), the feature it came from, the message and an action. Opening the
  window marks everything read.
- <kbd>Enter</kbd> (or a double click) runs the action (**Open Messages**,
  **Open Output**); <kbd>Delete</kbd> dismisses an entry. The tool bar has
  **Mark All Read**, **Run Action**, **Copy**, **Dismiss** and **Clear All**,
  and two choices filter by severity and by source.
- The same message within two seconds is one entry with a count (`x3`).
- An error that needs attention also appears for a few seconds as a toast in a
  corner of the screen: at most three in ten seconds. Turn toasts off with the
  setting `notifications.toasts` = `off`.

The history lives in memory only: it is gone when the IDE closes.

## Showing and hiding

- **Close a tab** with its close box or a middle click: the tool window
  is hidden, not lost.
- **View > Tool Windows** lists every tool window with its key. A check
  mark shows the ones on screen; pick one to bring it back.
- The **&#9662; button** at the end of every tab strip lists its tabs (to
  jump to one) and the hidden tool windows of that strip (to show one).
- **View > Bottom Pane** opens or closes the whole bottom pane.
- **View > Toolbar** shows or hides the tool bar under the menu bar. It is a check
  item (also *Toolbar* in the command palette); hiding the bar gives its row back to
  the editor, and the choice is saved in the setting `appearance.toolbar`. Buttons that
  do not fit a narrow bar are reached through its chevron menu. See [Icons](ide-tour.markdown#the-tool-bar).

Some tool windows appear by themselves the first time you need them:
Search Results after Find in Files, References after Find All
References, the Test Explorer when tests run, the Terminal when you open
one.

## Moving a tool window

Right-click a tool window's tab and choose **Dock To > Left**, **Bottom**
or **Right**: it becomes a tab of that strip (the left dock beside
Structure, the bottom pane, the right dock beside Projects) and stays
there in both layouts and the next time Final Forge starts. You can also
drag the tab onto a column or the bottom pane. The same menu has
**Close**. **View > Reset Window Layout** puts every tool window back in
its own place.

The **Object Inspector** and the **Tool Palette** are tool windows like
the others: each is a tab in a dock of its own under Structure (left) and
Projects (right), and you can move them the same way. **Dock To > Lower
Left** and **Lower Right** put a tool window in those lower docks; the
upper and lower docks of a column share its height, and the splitter
between them moves the line. When a column's lower dock is empty the
upper dock fills the column, and a column with nothing in it goes away
until a tool window is docked there again.

- Closing the Object Inspector or the Tool Palette hides it. F11 (Object
  Inspector) and Ctrl+Alt+P (Tool Palette) show it again and put the
  keyboard in it, wherever it is docked. So does their item in
  **View > Tool Windows > Designer Windows**.
- In the bottom pane both are wide and short: the Object Inspector is
  still one list of properties, and the Tool Palette still drags a
  component onto the form.
- A session saved before they could move starts with both where they
  were.

## Tabs that do not fit

When a strip has more tabs than room (a small window, many tool
windows open), it scrolls: the arrows beside the &#9662; button move it,
the active tab always stays in view, and the &#9662; list shows every tab.
Nothing is ever hidden without a way to reach it.

## The debug layout

The debugger's windows are under **View > Tool Windows > Debug Windows**
(Locals, Watches, Call Stack, Breakpoints, Memory, Disassembly and the
rest), so they are not mixed in with the other tool windows.

Like Visual Studio, Final Forge keeps two layouts:

| Layout | Bottom pane shows by default |
|---|---|
| **Editing** | Messages, Problems, Output (and what you open) |
| **Debugging** | Debug Console, Locals, Watches, Call Stack, Breakpoints, Messages, Output |

When a debug session starts the debugging layout comes, with a taller
bottom pane; when it ends the editing layout comes back. Each layout
remembers what you change in it: open the Breakpoints window while
editing and it stays in the editing layout; close Watches while
debugging and it stays closed the next time you debug.

![The debugging layout: Debug Console, Locals, Watches, Call Stack and Breakpoints in the bottom pane](../images/debugger.png)

The layouts also remember the active tab, whether the bottom pane is
open and the sizes of the panes, between sessions (in the settings file).
**View > Reset Window Layout** goes back to the defaults.

## For feature authors

A feature's pages say when they show by themselves
(`IdeFeature::page_mode`: always, on first use, or with the debug
layout); `Ide::show_page` shows a page (reopening it if it was closed),
`Ide::hide_page` hides one, and `Ide::set_layout_mode` switches layouts.
