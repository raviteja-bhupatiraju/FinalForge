# The terminal IDE

Final Forge also runs inside a terminal window: the same IDE, drawn with
characters on a grid of cells and driven with the keyboard and the mouse. Use
it over ssh, in a small window beside other work, or wherever a full window is
not wanted. Nothing about your projects changes; the files, settings and
language servers are the same as in the windowed IDE.

![The terminal IDE at 160 by 48 cells: the form designer with the Restricted Mode banner, the docks and the bottom pane](../images/terminal-ide.png)

## Starting it

There is one executable. Any of these starts the terminal IDE:

- `final-forge --widgetset=tui` (add a folder or a file to open it);
- the environment variable `CCL_WIDGETSET=tui`, which has the same effect for
  every start from that shell;
- `final-forge-tui`, a very small launcher next to `final-forge` that starts
  it with `--widgetset=tui` and the arguments it was given. On Windows,
  prefer it: the shell does not wait for the windowed `final-forge`, so the
  launcher is what keeps the terminal attached.

The installer adds a Start Menu entry, **Final Forge (terminal)**, that runs
`final-forge-tui`. The terminal front end adds under 1 MB to the program and
no memory to the windowed IDE.

In terminal mode the IDE shows no splash window and no crash dialog.

## What you need

- A terminal with a UTF-8 locale. **Windows Terminal** is the recommended one on
  Windows; on Linux and macOS any current terminal works, and kitty, WezTerm,
  Ghostty, foot, Konsole, iTerm2, the VS Code terminal and Alacritty are known
  to the IDE and get their extra features (see the
  [terminal widgetset](../ccl/guides/tui.markdown)).
- **True color** (24-bit). With 256 colors the IDE maps its colors to the
  nearest ones; with 16 or fewer it picks the colors that still read, but the
  look is plainer.
- A font with box-drawing characters and symbols: **Cascadia Mono** (Windows
  Terminal's default) or **Consolas** on Windows, a Nerd Font or any
  monospaced font with good Unicode coverage elsewhere.
- A window of at least **80 by 24** cells (degraded: the docks are gone and
  the editor has what is left). **120 by 36** is comfortable and **160 by 48**
  shows everything the windowed IDE does at its default layout.

## How the layout adapts

The panes size themselves from the width and height of the terminal and follow
it when you resize:

| Part | On a terminal |
|---|---|
| Left dock (Structure, Object Inspector) | 22% of the width, at least 18 and at most 42 columns; gone under 60 columns |
| Right dock (Projects, Tool Palette) | 17% of the width, at least 16 and at most 33 columns; gone under 96 columns |
| Bottom pane (Messages, Terminal, debugger) | a third of the height, at least 8 and at most 24 rows |

With both docks collapsed the editor or the designer has the whole width. A
pane that is not shown can still be opened from **View > Tool Windows**.

The **menu bar** is one row. Menus that do not fit move under a **»** at its
end; <kbd>Alt</kbd>+the menu's letter opens a menu either way, also one that
is under the **»**, and <kbd>F10</kbd> opens the first menu. The **tool bar**
is a row of one-cell symbols (the same symbols as the windowed IDE's icons,
drawn as characters); **View > Toolbar** hides or shows it, and the choice is
kept. Icons everywhere (tool buttons, tabs, trees, the palette, file kinds,
status bar panels, completion kinds) are one-cell symbols, so a column of them
lines up.

**Dialogs fit the screen.** A dialog larger than the terminal is cut to it and
its content scrolls, so its buttons are always reachable; Options and the
other dialogs are laid out on the cell grid. A window other than the main
one has a title bar and a shadow, and can be dragged by its title.

![The command palette on the terminal](../images/terminal-ide-palette.png)

## Keyboard

Everything in [Keyboard shortcuts](keyboard-shortcuts.markdown) works unless
the terminal cannot send the key. A terminal without the kitty keyboard
protocol sends Ctrl+Shift+letter as the plain Ctrl+letter, and Windows
Terminal keeps several Ctrl+Shift keys for itself, so the IDE has stand-ins:

| Instead of | Press |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+*key* | <kbd>Alt</kbd>+<kbd>K</kbd>, then *key* (<kbd>Alt</kbd>+<kbd>K</kbd> <kbd>P</kbd> is the command palette; <kbd>Esc</kbd> cancels) |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd> | <kbd>Alt</kbd>+<kbd>PageDown</kbd> / <kbd>Alt</kbd>+<kbd>PageUp</kbd> |
| Right-click | <kbd>Shift</kbd>+<kbd>F10</kbd> or the menu key |

Menus, the footer and the command palette show a shortcut the way you have to
press it on this terminal (<kbd>Alt</kbd>+<kbd>K</kbd> P in place of
<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>P</kbd>), and the footer says when
<kbd>Alt</kbd>+<kbd>K</kbd> waits for its key. In Windows Terminal only the keys
it keeps are shown as stand-ins; the console reports the others. A terminal
with the kitty keyboard protocol sends Ctrl+Shift combinations itself and needs
no stand-in. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+letter stays a shortcut (it is not
AltGr, which types symbols and accented letters).

The function keys work as usual, and <kbd>F10</kbd> opens the menu bar. The
terminal's own paste (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> or a right
click, depending on the terminal) pastes into the focused control as its
<kbd>Ctrl</kbd>+<kbd>V</kbd> does: one undo step. The Windows console sends a
paste as a burst of keys, which the IDE recognizes as a paste too. Copy and
cut go to the IDE's clipboard and to the terminal's clipboard through `OSC 52`;
paste in the IDE uses its own clipboard.

See [Keyboard shortcuts](keyboard-shortcuts.markdown#on-the-terminal) for the stand-ins next to the other
shortcuts. In a window of the terminal widgetset <kbd>Ctrl</kbd>+<kbd>Q</kbd> closes the top window.

## Mouse

Click, double-click and the wheel work on every control. A click on text puts
the caret there, dragging selects, a double click selects a word and a triple
click a line in the code editor. A right click opens the context menu. A click
on a menu or a **»** opens it; panes are divided by splitters, which you drag
by their grip. A terminal that reports no mouse (check its settings for mouse
reporting, and note that Shift usually hands the mouse back to the terminal for
its own selection) leaves the keyboard.

## Files and folders

The **Open** and **Save** dialogs are the terminal's own: a list of the
folder's entries (folders first, each with its kind symbol) above a name
field. <kbd>Enter</kbd> or a double click opens a folder or picks the file;
<kbd>Backspace</kbd> in an empty name field goes up one folder; <kbd>Tab</kbd>
completes the name from the entries (in a folder chooser it opens the
highlighted folder); <kbd>F2</kbd> cycles through the dialog's file filters,
and the dialog's title row shows the filter in use. <kbd>Esc</kbd> cancels.
Pasting the path of an existing file into the IDE opens it.

## Help

**F1**, **Help > Contents** and **Help > Search Help...** open the help pages in
the system's browser, as in the windowed IDE. The browser is the one on the
machine that runs the IDE, so over ssh the page opens there. When no browser
starts, the IDE shows the page's file in a dialog and copies its address to
the clipboard, so you can open it yourself. **Search Help...** searches the
text of the help; the result you pick opens its page.

## The form designer

The designer works on the cell grid: a form is drawn with its controls snapped
to whole cells, the rubber band and the arrow keys move in whole cells, and the
Object Inspector, Structure view and Tool Palette work as in the windowed IDE.
A form designed in pixels keeps its pixel values in the file; the terminal only
shows them rounded to cells. See [The form designer](form-designer.markdown)
for the designer itself.

## Differences from the windowed IDE

- **No pixel-precise design.** The grid is 8 by 24 logical pixels per cell, so
  a control cannot sit between two cells. Use the windowed IDE to place
  controls to the pixel, then open the form on the terminal to edit it.
- **No GUI-only controls.** The web view, media and video players and other
  controls that need a window of their own do not show on the terminal. Images
  appear as half-block art, or as real images where the terminal can show them
  (kitty graphics, sixel, iTerm2).
- **Squiggles.** The editor draws errors and warnings as a curly colored
  underline where the terminal has curly underlines (Windows Terminal, kitty,
  WezTerm, Ghostty, foot, Konsole, iTerm2). Without them the text gets a plain
  underline and a tint in the severity's color.
- **Restricted Mode** works as in the windowed IDE: the banner above the tabs
  has the same **Trust Folder & Continue**, **Trust Parent Folder** and **Stay in
  Restricted Mode** buttons. See [Workspace
  trust](settings.markdown#workspace-trust-and-restricted-mode).

## Limits

- Ctrl+Shift combinations need the kitty keyboard protocol; without it use
  the stand-ins above.
- A key the terminal itself keeps (Windows Terminal's Ctrl+Shift+P, Ctrl+Tab
  and others) never reaches the IDE; use the stand-in.
- Terminal features differ: hyperlinks, notifications, taskbar progress and
  images depend on the terminal. `CCL_TUI_FEATURES` forces one on or off, see
  the [terminal widgetset](../ccl/guides/tui.markdown#terminal-features).

## Troubleshooting

- **Boxes and symbols show as question marks or gaps.** The font lacks them.
  Choose Cascadia Mono, Consolas or a Nerd Font in the terminal's settings. In
  a locale that is not UTF-8 the IDE draws ASCII only (`CCL_TUI_UNICODE=1`
  forces Unicode when the locale is wrong; `CCL_TUI_ASCII=1` forces ASCII).
  The Linux console (`TERM=linux`) draws the box and block characters of its
  font and nothing else.
- **Colors look flat or wrong.** The IDE reads `COLORTERM` (`truecolor` or
  `24bit`) and `TERM` (`xterm-256color` and similar). Over ssh or in tmux set
  `COLORTERM=truecolor` and a `TERM` the remote side knows. `CCL_TUI_COLORS`
  (`24`, `256`, `16`, `8`, `mono`) overrides what it found; `NO_COLOR` turns
  colors off.
- **The mouse does nothing.** The terminal must report the mouse, and a
  multiplexer (tmux: `set -g mouse on`) must pass it on.
- **Windows: the shell returns at once, or nothing shows.** Start it with
  `final-forge-tui` (or the Start Menu entry), not `final-forge`. The
  console that older Windows opens (conhost) takes 24-bit color but has no
  kitty keyboard protocol and fewer features; Windows Terminal is the one to
  use.
- **Start-up waits a moment.** The IDE asks the terminal what it is, for up to
  150 ms (a second over ssh). `CCL_TUI_PROBE=0` skips the question.
- **Keys do not arrive.** See the stand-ins above; a Ctrl+Shift key that does
  nothing is one the terminal keeps or cannot send.

See also [Troubleshooting](troubleshooting.markdown) and [A tour of the
IDE](ide-tour.markdown).
