# The terminal widgetset

The terminal widgetset runs a program written with CCL, unchanged, in a modern terminal: Windows Terminal, ConEmu
and conhost on Windows, any xterm-compatible terminal on Linux and macOS, over SSH. It paints **every control
itself**, onto a grid of terminal cells, so a form is the real control tree (buttons, edits, lists, menus, dialogs,
your own controls), with the mouse, in 24-bit color.

| | Text widgetset | Terminal widgetset |
|---|---|---|
| Output | plain text snapshots, one render per command | the live screen: colors, box drawing, the terminal's cursor |
| Input | a command list or stdin lines | mouse, keyboard, paste, focus, resize |
| Windows, menus, message boxes | listed as text | drawn: frames, shadows, drop-down menus |
| For | scripts, pipes, CI | people at a terminal |

## Starting Final Forge in the terminal

Final Forge has this front end too (the Windows installer and `scripts/build-release.ps1` include it). Start it with
`final-forge-tui`, a small launcher beside `final-forge` that runs `final-forge --widgetset=tui` with your arguments.
On Windows always use `final-forge-tui`: `final-forge` is a windowed program, so cmd and PowerShell do not wait for it
and the shell and the IDE would compete for the keyboard (`start /wait final-forge --widgetset=tui` works too). On
Linux and macOS `final-forge --widgetset=tui` (or `CCL_WIDGETSET=tui`) is fine. On Windows the program attaches to the
console it was started from (Windows Terminal, conhost, ConEmu) when it has none; it shows no splash window or crash
dialog in this mode.

## Using it

Enable the Cargo feature and make the widgetset yourself, or let `default_widgetset` pick it:

```toml
ccl = { path = "...", default-features = false, features = ["layout-core", "tui"] }
```

```rust
use ccl::widgetsets::tui::TuiWidgetset;
let mut app = App::new(Box::new(TuiWidgetset::new()?));   // Err when this is not a terminal
```

* `--widgetset=tui` (or `CCL_WIDGETSET=tui`) selects it in programs that use `default_widgetset`; the feature
  `prefer-tui` makes it the default when nothing is asked for.
* **Not a terminal** (a pipe, a service, a CI job): `TuiWidgetset::new()` returns an error, and `default_widgetset`
  says so on standard error and falls back to the [text widgetset](platforms.markdown), which needs no screen.
* `TuiWidgetset::headless(cols, rows)` has no terminal: the screen stays in memory and a `HeadlessHandle` feeds
  clicks, keys, pastes and resizes and reads the screen back as text, cell by cell, and as the escape sequences a
  terminal would have been sent. The widgetset's own tests use it, and so can yours.

Try it: `cargo run --example tui_demo --features tui` in a terminal, or
`cargo run --example tui_demo --features tui -- --dump 100x30 --colors` for one frame printed as text (no terminal
needed). The program is an ordinary CCL program; only the line that makes the widgetset knows where it runs.

`examples/tui_gallery.rs` is a **control gallery**: a navigation list and pages (Basic, Lists and trees, Containers,
Dialogs, Terminal features, Material, Code editor, Bars and switches) and **All controls**, one sample of every visible class the registry has, built by
class name. Its View menu switches the theme (dark / light styles), the look (Textual / classic), the frame style and the color depth while it runs;
the status bar shows the cell under the pointer and the last input. `-- --dump 120x34 [--page N] [--light] [--colors] [--hover COL,ROW [--press]] [--look material]` prints the pages as
text (`--colors`: the background of every cell as a letter; `--hover`: with the pointer on a cell, the left button down
with `--press`). It runs on the other widgetsets too (`--widgetset=...`). Build the Material page with `--features tui,material`.

## What a form looks like

One cell is **8 x 24 logical pixels**: a column is a character wide and a row is as high as a designed edit or button
(21 to 25 pixels), so the usual 24 pixel control is one row and a 640 x 480 form is 80 x 20 cells. The main form fills
the terminal and follows it when it is resized; its caption is the terminal's title. Edges are rounded to the nearest
cell line (neighbors that share an edge keep sharing it, nothing overlaps); a box less than a cell high or wide takes
the cell its middle is in. Lay a form out on an 8 x 24 grid for the cleanest result; a group box's children belong
below its caption row.

The canvas reports a **character cell**, so the controls paint as they do for the text widgetset (a frame is one
cell thick, a check box is `[x]`, scroll bars are arrows and a block), and adds what a terminal can show:

| Painted with | Shown as |
|---|---|
| a filled rectangle | cells with that background |
| a thin strip, a rule, a progress track | `─`, `▀`, `▄`, `▌`, `▐` |
| a frame of three rows or more | box drawing, joined where lines meet (rounded `╭╮╰╯` for the Material look, or `CCL_TUI_BORDER`) |
| a frame of one or two rows (a button, an edit) | a **filled face**: the button shaded against the form, the edit white; with no colors (16 colors, `NO_COLOR`) `[` `]` brackets |
| a check box, a radio button | `☐` / `☑` and `◉` (the mark in the accent color); `[ ]` / `[x]` without Unicode or colors |
| a bar inside a field (a progress bar) | cells, ending on an eighth of a cell (`▏`..`▉`) |
| text | cells in the control's color, **bold**, *italic*, underline and strike-out; wide characters take two cells |
| an ellipse, a polygon, a path | cells, or the upper or lower half of a cell, by how much the shape covers |
| an image | half blocks (`▀` with the top pixels as the color and the bottom ones as the background), two pixels to a cell row |
| a caret | the terminal's own cursor (a bar), placed at the caret of the focused text field |

A button's `&` accelerator is not shown: its letter is underlined (`Canvas::underline_span`; menus do the same). **States** are real: a button under the pointer is lightened, a pressed one is reversed, the focus rectangle tints the face with the accent and makes the caption bold, disabled (gray) text is dim (SGR 2); the other controls follow, see *Hover, pressed and cell forms* below. The tooltip is a small framed box with a shadow, popups and windows throw shadows. The pointer shape follows the control under it (`OSC 22`: `text`, `pointer`, `ew-resize`...) only on terminals that have it (not Windows Terminal).

Colors come from the active style, so a dark style (`StyleManager::set_style(app, "System Dark")` after registering `builtin_dark()`) gives a dark terminal form, window frames, menus and message boxes included. The look is the Textual one described next (the classic one with
box drawing on request); a style that asks for the Material look (`[design] Look`) gets rounded frames and the Material forms.

### The Textual look (the default)

The default look follows Python's [Textual](https://textual.textualize.io/) framework and its `textual-dark` and `textual-light` themes (`tui/theme.rs`, `tui/skin_textual.rs`). Dark or light follows the application's style when it sets one; without one it follows the terminal's background (the probe's answer, else `COLORFGBG`), and when the terminal does not say it is `textual-dark`, Textual's own default. While a frame is painted the controls see Textual's palette in place of the style's system colors (`clBtnFace` is the background `#121212`, `clWindow` the surface `#1E1E1E`, `clHighlight` the primary `#0178D4`, `clGrayText` the foreground 45 % of the way to the background...), so a control that paints with system colors needs nothing; a window over the screen is a level up (its face the surface, its fields a step lighter).

| Controls | Textual form |
|---|---|
| `Button`, `BitBtn` | a solid block, the caption bold and centered; three rows or more get the "tall" edges (`▔` lighter above, `▁` darker below, swapped while pressed). The default button is the primary color, an OK / Yes button (`Kind`, `ModalResult`) the success color, Abort the error color, Retry / Ignore the warning color, the others the panel color. Hover lightens; the focus shows the caption bold and reversed |
| `Edit`, `ComboBox`, `SpinEdit` and the other one-row fields | the surface between two thin quarter-cell edges; the edges are quiet, lighter under the pointer, the primary color with the focus |
| `Memo`, `ListBox`, `TreeView`, `ListView`, grids (framed) | tall edges: `▔` / `▁` lines inside the top and bottom rows, quarter-cell lines down the sides, the scroll thumb a half cell wide in the right edge. The cursor row is bold on the primary color (quieter without the focus), a list view's header and a grid's fixed rows are the panel color, report views and grids are zebra striped, tree guides are quiet |
| `GroupBox`, `Panel`, `RadioGroup`, `ScrollBox`, windows | rounded lines in a quiet border color (the primary color while the focus is inside a group), the caption bold in the top edge as a border title (`╭─ Options ───╮`); a window is edged by thin lines on its outside cells, the primary color while it is the active one, and throws no shadow |
| `PageControl`, `TabControl`, `TabSet`, `TabBar` | the active tab bold, the others quiet; a bar under the strip, `━` in the primary color under the active tab and a thin `─` elsewhere; the page has no frame |
| `CheckBox`, `RadioButton` | `▐X▌` / `▐●▌`: the mark in the success (primary) color when on, faint when off; the caption on the primary color while focused |
| `ToggleSwitch` | a pill with a knob, the success color when on |
| `ProgressBar`, `TrackBar` | `━` lines, the done part in the primary color (brightening along its length in 24-bit color, the success color when complete), the rest dim; the percentage after the bar; a `●` knob |
| `ScrollBar`, scroll boxes | a slim lane on a shade of the surface, the thumb a quiet primary (the primary itself under the pointer), placed to the eighth of a cell; horizontal lanes are half a row high; no arrows |
| menu bar, menus, hints, message boxes | the menu bar is the header: the panel color with the form's caption centered; menus and hints are flat panels without frames or shadows, the chosen item bold on the primary color, shortcuts quiet; message box buttons are solid blocks |
| header and footer | a main form without a menu bar gets a header row (its caption); one with a menu gets a footer of key hints, ` ^S Save`, from the shortcuts of its menu items, then `F10 Menu` and `^Q Quit`; a click on a hint does it. `StatusBar` and `ToolBar` are panel bands |

With 256 colors the encoder picks the nearest palette colors; with 16 the screen and the fields are black (a field is underlined) and the panels (buttons, bars, menus) gray; with `CCL_TUI_ASCII=1` the classic ASCII cell forms are drawn (frames of `+-|`, `[x]`), in the Textual colors. `CCL_TUI_THEME=classic` (or `TuiConfig::theme`, `TuiWidgetset::set_theme`) gives the classic look below.

### Hover, pressed and cell forms

After a control has painted its character-cell form, the terminal canvas draws over it (`tui/skin.rs`; the tree painter calls `Canvas::control_painted`, which only this canvas answers), so the other widgetsets are unchanged. With 16 colors, `NO_COLOR` or no Unicode these are skipped and the plain cell forms stay.

| Control | Under the pointer | Pressed | Form |
|---|---|---|---|
| `ListBox`, `CheckListBox`, `TreeView`, `ListView` (all framed with box drawing, a cell thick) | the row is lifted | the row is reversed | a selection in a list that has not the focus is quieter; a `ListView` header is a band, the column under the pointer is lifted |
| `StringGrid`, `DrawGrid`, `HeaderControl` | the cell (the section) is lifted | reversed (fixed cells, sections) | |
| `PageControl`, `TabControl`, `TabSet`, `TabBar` | the tab is lifted | the tab is darker | active tab in the accent and bold, the others dim, `×` for the close mark |
| menu bar, `StatusBar` | the item (the panel) is lifted | the open menu is the accent | rules `│` between panels |
| `ScrollBar` | the thumb takes the accent mixed in, an end arrow is bright | the thumb is the accent | `│` / `─` track, `┃` / `━` thumb, `▲▼` / `◀▶` ends |
| `TrackBar` | the knob is lighter | the knob is darker | `━━━●━━`, the filled part in the accent |
| `ProgressBar` | | | cells with an eighth-block edge; marquee: a moving segment; `BarShowText`: the percentage |
| `ActivityIndicator` | | | a braille spinner `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏` |
| `Splitter` | heavy rule with a grip `┇` / `┅` | the accent | thin rule |
| `ToggleSwitch`, `Chip`, `Badge` | lighter | darker | `◖●◗` pills |
| `ComboBox` | the arrow takes the accent | | `▾`; a click on the arrow (or the field of a list-only box), `Alt+Down` or `F4` drops the list down as a framed popup list (click or Enter picks, Esc closes) |

Hover lightens a dark theme and slightly darkens a light one (a white row cannot get lighter). Only the cells that change are written: moving the pointer from one list row to the next sends a few hundred bytes (a test measures it).

#### The Material look

With a style that has `[design] Look = "material"` (or after `ccl::material::install`), frames are rounded (`╭╮╰╯`) and lists, tab strips and tool bars are one text row high instead of 40 dp. The `Md*` controls paint pixels only, so their cell forms are drawn from their properties (`tui/material.rs`): `MdButton` / `MdFab` are pills with half-block edges `▐` `▌` in the fill (filled, tonal, elevated; outlined and text buttons have thin edges), `MdSwitch` a `◖●◗` pill, `MdCheck` / `MdRadio` the same glyphs as the classic ones, `MdSlider` and `MdProgress` rules with a knob (indeterminate: a running segment), `MdTextField` an outlined rounded frame with its label in the top edge (three rows or more; a rule under the label below that), `MdCard` a rounded frame on a tinted fill, `MdAppBar` (`≡`, the title, `⋮` per action), `MdNavBar` (`●` / `○` over the labels), `MdSegmented`, `MdDivider`. The colors are the style's: the primary color is `clHighlight`. They react to the pointer a few cells at a time: the segment of an `MdSegmented`, the item of an `MdNavBar`, the box or dot of an `MdCheck` / `MdRadio`, the action of an `MdAppBar`, the outline of an `MdTextField` (also while the pointer is on its edit), an `MdListTile` and an `MdFab` are lightened, pressed ones tinted with the accent; a move writes tens of bytes, not a screen.

The items of a **popup menu** have two states: the one under the pointer is a lighter tint of the selection color, the one chosen with the keys (or pressed) the selection color itself; a key continues from the hovered item. Painting snaps to cells the way a fill does: a control whose size or position is not a whole number of cells (a 17 px scroll bar) owns exactly the cells its rectangle snaps to, so it leaves no glyph in a cell it only half covers.

### Windows and dialogs

Every form after the main one is a **window**: a title bar (with a close mark), a frame, a shadow, centered on the
screen (or where its `Position` says). The window on top is the active one; clicking another raises it. Drag a
window by its title to move it. A window behind a **modal** form is dimmed and does not take clicks (the terminal
bells). `ShowMessage` and `MessageDlg` are drawn the same way, with buttons answered by the mouse or the keys (Enter,
Escape, the arrows, Tab, the first letter of a caption); `InputBox` and the other dialogs made of forms are windows. The file, folder and color dialogs ask for one line of text (a path, `#RRGGBB`).

### Menus

A form's `MainMenu` is a bar on the first row. Click an item, press **F10** (the first menu) or **Alt** and the
item's accelerator letter; then the arrow keys, Enter, an accelerator letter, or the mouse. Left and Right move
between the menus of the bar, and into and out of sub-menus. A `PopupMenu` opens at the pointer on a right click.

## Input

| | |
|---|---|
| Mouse | press, release, drag, move (any-motion mode), the wheel, double click, with Shift, Ctrl and Alt; a click on a character puts the caret before it; dragging selects |
| Keyboard | every key CCL has a virtual key for, with Shift, Ctrl, Alt; Shift+Tab; F1 to F24; the **kitty keyboard protocol** where the terminal has it (key releases, unambiguous Escape and modified keys), else the legacy keys; AltGr typing is plain typing |
| Keys a terminal cannot send (see *Keys that stand in*) | Ctrl+Shift+letter is Ctrl+letter on a terminal without the kitty keyboard protocol, and Windows Terminal keeps Ctrl+Shift+P, F, C, V, T, N, W, D, the digits, Home, End, PageUp, PageDown and Ctrl+Tab for itself. **Alt+K, then the key** stands for Ctrl+Shift+that key (Alt+K P is the command palette; Alt+K Esc cancels), and **Alt+PageDown / Alt+PageUp** are Ctrl+Tab / Ctrl+Shift+Tab. Where the terminal has no kitty protocol (on Windows: for the keys Windows Terminal keeps; the console reports the others), menus, the footer and the command palette show these stand-ins in place of the original (`widgetset::display_shortcut`). Ctrl+Alt+letter is a shortcut, not AltGr (AltGr types symbols and accented letters). **Shift+F10** and the menu key open the context menu at the pointer |
| Paste | bracketed paste: the text is pasted into the focused control as its own Ctrl+V does (one undo step, no auto-indent per line); a paste is also the Windows console's burst of key events (eight or more typed keys at once with a line break or tab in them, or 24 or more), which the console cannot mark as a paste |
| Focus | the terminal window losing and getting the keyboard is `OnActivate` / `OnDeactivate` of the application |
| Resize | the main form is resized to the terminal; windows come back inside it |
| Clipboard | copy and cut go to an internal clipboard **and** to the terminal's through `OSC 52`; paste (Ctrl+V in the program) uses the internal one, and the terminal's own paste (Ctrl+Shift+V, a right click) arrives as a bracketed paste. The terminal's clipboard is not read: a terminal that answers an `OSC 52` query would answer on the keyboard's input, where it cannot be told from typing |
| Quit | **Ctrl+Q** closes the top window (as the window's close button does); closing the main form ends the program, as everywhere |

## Terminal features

Beyond colors, the widgetset uses what the terminal has, and only that: a table of known terminals
(`Features::from_env`: Windows Terminal, kitty, WezTerm, Ghostty, foot, Konsole, iTerm2, VS Code, Alacritty) is the
starting point, a terminal nobody knows gets none of the optional sequences, and `CCL_TUI_FEATURES=+sixel,-hyperlinks`
forces a feature on or off (names as in the gallery's *Terminal features* page).

**Probing.** At start, in raw mode and before the event reader takes the input, the crossterm host writes one string of
questions (`probe::probes()`: DECRQM for 2026, 2027, 2031, 1004, 9001 and 2004, the kitty keyboard flags, `OSC 11 ; ?`
for the background, `CSI 16 t` for the cell size in pixels, XTVERSION, a kitty graphics query) ending with DA1, which
every terminal that answers anything answers last. The answers are read from the console (Windows: `ReadConsoleInputW`
with VT input on; Unix: `poll` and `read` on stdin) for at most 150 ms and `Features::apply_replies` corrects the table
with them: sixel from the DA1 attributes, the terminal from XTVERSION, 2026 / 2027 / 2031 / 9001 from the DECRPM
answers, the real cell size (used for sixel and kitty placement instead of 10 x 20), the background (the theme:
`dark_mode`). A terminal that does not answer costs the 150 ms and the table decides. `CCL_TUI_PROBE=0` skips it. The
Windows reader is the one that has been run (in a ConPTY, which does not answer these questions); the Unix reader is
untested.

| Feature | Used for | Windows Terminal | kitty | WezTerm | Ghostty | foot | Konsole | iTerm2 | unknown |
|---|---|---|---|---|---|---|---|---|---|
| Synchronized output `?2026` | flicker-free frames | yes | yes | yes | yes | yes | no | yes | if `TERM` is set |
| Hyperlinks `OSC 8` | any `http://` or `https://` address in painted text (labels, memos, status bar) | yes | yes | yes | yes | yes | yes | yes | no |
| Curly underline `4:3` + `58` | red underlined text and the code editor's squiggles | yes | yes | yes | yes | yes | yes | yes | no (plain underline and a tint, see below) |
| Taskbar progress `OSC 9;4` | the first visible `ProgressBar` | yes | no | no | no | no | no | no | no |
| Notifications | `tray_balloon`, `TuiWidgetset::notify` | `OSC 9` | `OSC 99` | `OSC 9` | `OSC 99` | `OSC 777` | no | `OSC 9` | no |
| Pointer shapes `OSC 22` | the control's `Cursor` | no | yes | no | yes | yes | no | no | no |
| Images | see below | sixel | kitty graphics | kitty, iTerm2, sixel | kitty graphics | sixel | sixel | iTerm2, sixel | blocks |
| Clipboard write `OSC 52` | copy and cut | yes | yes | yes | yes | yes | yes | yes | unless `TERM=dumb` |
| Grapheme width `?2027` | emoji and combining marks | no | yes | yes | yes | yes | no | no | no |

**Images** go through a ladder, best first: kitty graphics (chunked base64 RGBA, placed by cell, deleted and resent
only when changed) - iTerm2 inline images (sequence builder only) - sixel (a 6x6x6 palette, run-length coded, scaled to
the cells at an assumed 10 x 20 pixels per cell, resent when a frame changes cells) - Unicode half-block art, two
pixels to a cell row - a text placeholder. The block art is always painted under the pixel image, so a terminal that
drops the pixels still shows something. `CCL_TUI_IMAGES=kitty|iterm2|sixel|blocks|none` forces a rung. `Image`,
`PaintBox` and everything else that calls `Canvas::draw_image` goes through it.

**Squiggles.** `CodeEdit` paints its diagnostics as short zigzag segments. On a character grid each segment lands on the
row of its letters and becomes a curly underline (`CSI 4:3 m`) with its own color (`CSI 58 ; 2 ; r ; g ; b m`, the
severity color) under the text cells. A terminal that does not have curly underlines (the table above, or `CCL_TUI_FEATURES=-underline`) gets the fallback: a plain underline, and the letters under it mixed 60 percent toward the severity color, so
an error still reads as red without a zigzag. Text drawn with an underline in a red font is a curly underline on a terminal that has them. Also wired: iTerm2 inline images (an uncompressed PNG, placed over the cells), an empty radio button is `○` and a
checked one `◉` (a check box is `☐` / `☑`), bars get a left-to-right gradient in 24-bit color, pasted paths of
existing files (one per line, quoted, or `file://` addresses) are `OnDropFiles` on the top form instead of typed text,
the horizontal wheel is `OnMouseWheelHorz`, check boxes, radio buttons, toggles and chips have hover and pressed states
like buttons, key releases on Windows come from the console (not made up), and a control that draws a caret while read
only gets an underline cursor (the standard `Edit` draws none then).

Not done: win32-input-mode is parsed (`probe::parse_win32_input`: key down / up, modifiers, AltGr) but not turned on,
because crossterm owns the input stream and on Windows the console already delivers real key events; the kitty
keyboard protocol is only what crossterm negotiates on Unix; kitty text sizing (`OSC 66`), the kitty clipboard
(`OSC 5522`), live theme changes (mode 2031 and `CSI ? 996 n` are probed and shown, not acted on; no polling of
`OSC 11`), unicode placeholders; spell marks for `Edit` and `Memo` (they have no mark list); hover for `Panel` and `GroupBox`.
Unverified on a real terminal: everything in the matrix except what the ConPTY runs showed (hyperlinks, progress and
pointer sequences are written; whether a terminal acts on them was not seen).

## What is written to the terminal

* A double-buffered grid; only the **cells that changed** are written, with the fewest cursor moves and color
  changes, in one **synchronized update** (`CSI ? 2026 h` / `l`) where the terminal has it, so a frame never tears.
* The **alternate screen**, the cursor hidden except at the caret of a text field, line wrap off, the mouse in SGR
  any-motion mode, bracketed paste and focus reporting on. Everything is given back (also on a panic: the panic
  message appears on the normal screen) when the program ends.
* The terminal's **title** (`OSC 2`) is the main form's caption.
* **Color depth** is found from `COLORTERM` (`truecolor`, `24bit`), `WT_SESSION`, `TERM_PROGRAM`, `TERM`: 24-bit
  where there is, else the 256-color cube and gray ramp, else the 16 ANSI colors. `NO_COLOR` (or `TERM=dumb`) shows no
  colors at all: dark cells (a selection, a title bar) are drawn in reverse video.

| Variable | Effect |
|---|---|
| `CCL_WIDGETSET=tui` | select this widgetset |
| `NO_COLOR` | no colors |
| `CCL_TUI_COLORS` | `24`, `256`, `16` or `none`: the color depth, whatever is detected |
| `CCL_TUI_BORDER` | `light`, `rounded`, `heavy`, `double` or `ascii`: the frames |
| `CCL_TUI_ASCII` | `1`: `+-|` for frames, no box drawing, no check marks |
| `CCL_TUI_THEME` | `textual` (the default) or `classic`: the look |
| `CCL_TUI_SYNC` | `0`: no synchronized updates |
| `CCL_TUI_OSC52` | `0`: do not send the clipboard to the terminal |

`TuiConfig` (`set_config`) has the same settings and also turns off the shadows and the dimming behind modal
windows. `set_theme(Theme)`, `set_border(FrameStyle)` and `set_color_depth(ColorDepth)` change the look, the frames and
the colors of a running program (the gallery's View menu).

## Embedded terminal

The `Terminal` control (feature `terminal`: a VT emulator on a pty or ConPTY) runs on the terminal widgetset. It measures the cell grid, so a docked control gets one pty cell per terminal cell and follows a resize of the terminal. A program's output shows with its colors, bold, italic, underline, strike-through and double-width characters. Keys, pasted text and the mouse reach the program: the control reports presses, releases, motion and the wheel to programs that ask for them (X10 and SGR), and the wheel scrolls the scrollback otherwise. The cursor is painted as a block of the cursor color on its cell (the character under it in the background color). Pasted text is typed key by key, so a program that asked for bracketed paste does not get the brackets. There is no hardware cursor, and no hyperlink or image output from the program.

## Cell units

One cell is 8 x 24 logical pixels; the number is owned by `ccl::types::CELL_SIZE`. A widgetset reports its own cell
through `Widgetset::cell_size()` (`None` by default; the terminal returns `Some(8 x 24)`), and the application
converts cells to pixels:

* `App::cell_size() -> Size`: the widgetset's cell, else 8 x 24, so a view designed in cells also lays out on a GUI.
* `App::cells(cols, rows) -> Size`: the pixel size of `cols` x `rows` cells.
* `App::cell_rect(col, row, cols, rows) -> Rect`: the pixel rectangle of that block of cells.
* `ccl::controls::set_cell_bounds(app, id, col, row, cols, rows)`: places a control on the cell grid (a control's
  position is relative to its parent, so the cells count from the parent's client origin).
* `App::widgetset_name()`: `"tui"`, `"text"`, `"qt"`..., for the rare code that has to know where it runs.

On the terminal such a control covers exactly those cells, with no rounding. Code that paints its own cell forms can
ask which cells a pixel rectangle owns: `ccl::widgetsets::tui::snap_cells(rect)` returns `(column, row, end column,
end row)`, the cells a fill of `rect` paints. A control owns exactly those cells and nothing else, so it leaves no
glyph in a cell it only half covers.

### How pixel sizes map to cells

A form designed in pixels (every form made before the terminal widgetset) lands on the grid by these rules, so that
the 24 pixel controls of an ordinary design come out one row high and lined up:

* **Edges round to the nearest cell line**, measured from the form, so two controls a few pixels apart land on the
  same row, or on rows that do not touch, as the pixels say.
* **A control under one and a half rows (36 px) high is one row**, the row its middle is in. A box under one cell wide
  takes the column its middle is in. So a 15 px label beside a 24 px edit sits on the edit's row.
* **An auto-sized control grows or shrinks about its middle** on the grid (`AutoSize` with a preferred size), so a label
  designed 15 px high keeps the row of the edit it was lined up with instead of sliding down.
* **Single-line text is centered vertically on the grid**: a `Label` or `StaticText` that is one row of text sits on
  the middle row of its box, whatever its height (one to four rows tested in both looks).
* **Tab heights round to whole rows** (at least one), so a column of tabs has no blank rows between them.
* **Text is wider than designed.** The fit pass below grows a control whose caption does not fit and moves its
  right-hand neighbors along. Lay a form out on the 8 x 24 grid for a result without any of this.

### Buttons

The caption of a button is centered on the middle row of its face wherever the text paint put it. A two-row button is
one bar on its caption's row (no edge row); a button of three rows or more has its caption on the middle row, and a
default button on a panel of its own color is a bar a step off it. A button with a glyph (`IconName`, an image list
image, a `Glyph`) shows the glyph's one-cell symbol, a space and the caption: `sym Caption`
(`cell_icons::captioned`); with no caption it is the symbol alone, so an icon-only button can be a single cell wide.

## Icons on the terminal

A pixel canvas draws an icon as a vector. A character canvas cannot, so every icon has a **one-cell symbol**: a plain
Unicode character of width 1. The rules:

* **IconName** (`play`, `heart|clRed`, the 1,900 [Lucide](icons.markdown) names, with or without the color after the
  bar) maps through `ccl::comctrls::cell_icons::glyph(spec) -> Option<char>`. `None` means the icon has no symbol; the
  control then shows its caption, or for a tool button the first two letters of its hint.
* **Kinds that are not Lucide icons** (file types, outline and completion kinds such as `fn`, `struct`, `enum`,
  severities such as `error` and `warning`, tab marks such as `modified` and `close`, the IDE's command names) go
  through the same `glyph` function. Each kind either borrows the symbol of a Lucide icon or has one of its own; the
  table is private to CCL (`comctrls/cell_kinds.rs`) and reached only through `glyph`.
* **File kinds**: `ccl::filekind` is the one table behind every file icon. `FileKind` (about 60 kinds: `Rust`,
  `Folder`, `FolderOpen`, `Markdown`, `Cargo`, `Symlink`...) has a Lucide icon and tint for a GUI
  (`FileKind::icon()`, `tint()`, `icon_spec()`) and one symbol for the terminal (`FileKind::glyph()`).
  `file_kind(name)`, `folder_kind(name, open)`, `path_kind(path, open)` and `kind_of(name, is_dir, open)` find the
  kind of a name. `FileKind::reference()` is the kind as an icon name (`kind:Rust`) that any icon user takes: a symbol
  on the terminal, the icon with its tint elsewhere. `filekind::add_images(&mut image_list)` adds one image per kind
  (by discriminant) with its symbol set; with the `icons` feature it registers the bundled icons first.
* **Image lists**: every image has a cell glyph. `ImageList::add_icon_name` and `add_command_glyph` set it from the
  icon name; `set_cell_glyph(index, ch)` sets it for any image (`'\0'` is none) and `cell_glyph(index)` reads it, else
  falls back to the symbol of the bundled icon the image was made from. Replacing an image clears its glyph. On a
  character canvas `ImageList::draw` draws that symbol (in the text color, gray when disabled) instead of the bitmap.
* **Room**: an image takes **two cells** before a caption (the symbol and a space) on a grid, the image width plus a
  gap elsewhere. `ImageList::slot(metrics)` gives the width; tabs, page controls, list boxes, list views and trees use
  it so the caption starts where the grid says.
* **One symbol per icon group.** Names that mean the same thing share a symbol (`save`, `printer` and
  `picture-in-picture-2` are `◘`; `trash` and `trash-2` are `▒`), and no symbol is shared by two groups or kinds
  (a test checks every table against every other). A tool bar of symbols can therefore tell its buttons apart.
* **Width exactly 1.** A symbol is never an emoji, never a wide or ambiguous-width character, and never a private-use
  (nerd font) character. The set is plain Latin-1, Greek, arrows, box and block drawing, geometric shapes and math
  symbols, which the Windows console fonts (Consolas, Cascadia Mono, so Windows Terminal's default) draw with no font
  to install. Take a symbol from those blocks and check it in Windows Terminal before adding it.

**Adding an icon** to the terminal's set:

1. Find the group: if the new name means what an existing group means (`trash-2` for `trash`), add the name to that
   group's space-separated list in `GLYPHS` of `comctrls/cell_icons.rs`.
2. Otherwise add a new `("names", 'x')` line. Pick a symbol of width 1 from the blocks above that no other line uses
   (`every_symbol_names_one_kind_of_icon` fails with both names when it is taken).
3. A kind that is not a Lucide icon goes into `comctrls/cell_kinds.rs`: as an alias of a Lucide icon that already has
   a symbol in `ALIASES`, or with a symbol of its own in `OWN`.
4. A new file kind is a new `FileKind` variant and a new row of `filekind::KINDS` (the rows are indexed by the
   variant, in declaration order) with its icon, tint and symbol.
5. Run the tests of the crate: they check that every alias names an icon with a symbol and that no symbol repeats.

**Fallbacks**, in order, for a control with an icon: the symbol of its `IconName`; else the symbol of the image the
image list holds for its state; else a symbol the control supplies itself; else the caption alone; for a tool button
without a caption, the first two letters of its hint. An icon with no symbol never draws a gap.

### Where icons show

* **Buttons** (`Button`, `BitBtn`, `SpeedButton`): `sym Caption`, as above.
* **Tool bars**: a button with an icon symbol is **3 cells wide** (a cell of room on each side of the symbol);
  when the buttons do not fit the bar, it takes **2 cells** (`tight`), and the buttons that still do not fit go behind
  an **overflow chevron** at the right end that opens a menu of them (each named by its caption, else the start of its
  hint up to the first `:`, `(` or `.`). A button without a symbol is as wide as its label plus a cell each side. The
  hint of the control under the pointer shows in the footer of the form.
* **The component palette**: a symbol before each component (the component's Lucide name; a page fallback if it has none).
* **Trees and list views**: the row's image as a symbol and a space; the Projects tree and the file lists show the kind
  of each file (`filekind`). List boxes draw row images too.
* **Tabs and page controls**: the image slot of a tab shows the symbol (the editor tabs show their file's kind).
* **Menus**: an item's icon (`IconName` or image) is its symbol in front of the caption.
* **Status bar**: a panel's icon is its symbol before its text.
* **Headers and grids**: a sort mark and a column image are symbols; the property grid's categories too.
* **Chevrons**: drop-down arrows, header and dock arrows (`▾` and `▴`) and breadcrumb separators (`›`) are symbols
  rather than ASCII `v`, `^` and `>`.

## Dialogs and modal fit

A dialog designed for a pixel screen may be bigger than the terminal, or have captions that are wider on a grid.
When `App::show_modal` runs on a widgetset with a cell grid, it first limits and then fits the form:

1. **`Widgetset::max_modal_size(&App) -> Option<Size>`**: the largest a modal form may be; `None` (the default) is no
   limit. The terminal returns its screen less the frame, a cell on each side. A larger form is cut to that size, and its minimum size is lowered to fit.
2. **`ccl::cellfit::fit_form(app, form, cell)`**: a form that is too narrow for its widest row grows as far as the
   limit allows; a caption that does not fit grows its control, what sat to its right moves along, and a row that is then
   wider than its parent gives the excess back from its text boxes (`Edit`, `ComboBox`, `SearchBox`, `MaskEdit`). Captions
   past the parent's edge are clamped. A form that is still too short for what it holds puts everything above its lowest
   row of buttons into a **scroll box** (no border), so the buttons stay in reach. Controls that neither moved nor
   grew are left alone, and parents that place their own children (`ScrollBox`, `ToolBar`, `ButtonGroup`, `StatusBar`,
   `ControlList`) are skipped.
3. The form is shown, and **`cellfit::snap_form`** puts the edges of the controls placed by their own bounds on the
   grid lines, so controls a few pixels apart land on rows that touch or do not as the pixels say. A group box's
   children belong below its caption row.

Both functions are public, so a widgetset or a test can call them directly. On a grid **Enter and Escape need no
flagged button**: if no button is the default (or cancel) button, the first visible, enabled button whose
`ModalResult` is `Ok` (or `Cancel`) answers. A dialog that keeps Enter for another control (a category tree, a
search box) keeps it.

### The file dialogs

`file_dialog`, `select_directory` and the file chooser are drawn by the widgetset (`tui/filebrowser.rs`): the folder's
entries (folders first, filtered by the dialog's `Filter`, `Name (*.ext)|*.ext|...`), a name field and the filter below.
Each entry shows its file's kind symbol. A folder opens with Enter or a double click; Backspace in an empty field goes
up. In a folder chooser Enter picks the highlighted folder, and a name that was filled from the list is replaced when the
selection moves on.

## Keys that stand in

A terminal cannot send every shortcut, so the widgetset maps some keys and says so where a shortcut is shown:

* **Alt+K, then a key** is Ctrl+Shift+that key (`Alt+K P` is the command palette; `Alt+K Esc` cancels). The footer says
  when the leader is waiting. (Alt+Shift+letter belongs to the program; Ctrl+Alt+letter stays a shortcut.)
* **Alt+PageDown / Alt+PageUp** are Ctrl+Tab / Ctrl+Shift+Tab.
* On a terminal with the kitty keyboard protocol none of this is needed and the shortcuts show as written. On Windows
  only the keys Windows Terminal keeps for itself are shown as stand-ins.
* **`ccl::widgetset::display_shortcut(shortcut) -> String`** returns a shortcut (`"Ctrl+Shift+P"`) as the user has to
  press it on the running widgetset: the text unchanged where the widgetset has no stand-ins, `Alt+K P` on the terminal.
  Menus, the footer hints and the command palette use it; call it wherever your program prints a shortcut. A
  widgetset with the same problem registers its mapping once with `set_shortcut_display(fn(&str) -> String)`.

## Tests

`TuiWidgetset::headless(cols, rows)` returns the widgetset and a `HeadlessHandle`. The events are handed to the
application one at a time, so a menu or a dialog that runs its own loop sees the events after the one that opened
it. A test reads the screen as text:

```rust
let (ws, screen) = TuiWidgetset::headless(80, 25);
let mut app = App::new(Box::new(ws));
// ... build the form, app.set_main_form(Some(form)); app.show_form(form); app.pump(4);
screen.click_text("OK");                 // a click on the first "OK" on the screen
app.pump(4);
assert!(screen.screen().contains("Saved"));
assert_eq!(screen.cursor().map(|c| (c.col, c.row)), Some((8, 1)));   // where the terminal's cursor is
```

`examples/tui_snapshot.rs` renders a few forms (the gallery's pages, a dialog, a data view, tabs and buttons) and writes
every cell as JSON; `scripts/tui-shot.py` turns that into a PNG with block and box characters drawn as rectangles, so a
look can be judged without a terminal: `cargo run --example tui_snapshot --features tui -- shots --size 110x34` (add
`--light`, `--depth 16`, `--ascii`, `--hover COL,ROW`; `CCL_TUI_THEME=classic` for the classic look), then
`scripts/tui-shot.py shots` (it needs Python with Pillow). `examples/tui_gallery.rs` takes the same `--dump` options,
and `examples/tui_demo.rs` prints one frame; both run without a terminal.

A terminal is not needed to see what a program shows, or to audit it: the IDE's own tests boot it headless at 80 x 24,
120 x 36 and 160 x 48, drive the common actions and report what looks wrong (a control outside the screen, a pane one or
two cells wide, an empty center, a menu caption missing from the top row, an action with no visible effect). The same
approach works for any CCL program: build it on `TuiWidgetset::headless`, compare the bounds of each visible control, in cells of
`App::cell_size`, with the screen size.

`CCL_TUI_TRACE=file` on a real terminal writes the events the terminal delivered (keys, mouse, paste, resize), one per
line, to `file`; it is the quickest way to see what a terminal sends for a key that does not arrive.

`screen()` is the text, `grid()` the cells (character, colors, attributes), `find(text)` a position,
`color_map()` the backgrounds as letters, `take_ansi()` the bytes a terminal would have received, `set_unicode(false)`
a terminal that shows ASCII only. Input:
`click`, `right_click`, `mouse_down` / `mouse_drag` / `mouse_up`, `wheel`, `key`, `ctrl`, `type_text`, `paste`,
`focus`, `resize`.

## Limits

* A cell is a coarse pixel. Controls that draw fine detail (gradients, a rating's stars, charts) are
  approximated by half blocks and cells; text-heavy controls (lists, trees, grids, memos, the code editor) are
  the good ones. The Material controls (`Md*`) have cell forms of their own, see above.
* A button or an edit is a flat filled face, not a bevel. A radio button that is not checked shows the check box glyph
  (the control draws both the same way); a check box caption's `&` is shown as typed.
* The cell forms of scroll bars, track bars, progress bars, tab strips, pills and the `Md*` controls are drawn over what the controls paint; a control whose size is not a whole number of cells can leave a stray glyph of its own plain form on the next row or column.
* Hover, pressed and unfocused-selection states are drawn for the controls in the table above; the other controls have the buttons' states only.
* The terminal's pointer shape, tray icons, drag images and the task bar do nothing. Fonts are the terminal's:
  font names and sizes are ignored, bold, italic, underline and strike-out are used.
* The window of a program cannot be resized by the user except by resizing the terminal; secondary windows are
  not resizable.
* Terminals differ: box drawing and half blocks need a font that has them (all the usual ones do); wide characters
  and emoji follow the terminal's own width tables. On Windows, conhost needs Windows 10 or later for colors.
