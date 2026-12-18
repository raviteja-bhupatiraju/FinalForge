# The form designer

The **Design** tab is where you build a window by placing components on
it. Everything you do here is saved in the form's `.rfm` file; the form's
Rust unit keeps a list of its components so your code can reach them.

![The Component Gallery sample in the designer](../images/designer-gallery.png)

## Placing components

Pick a class on the **Tool Palette**, then:

- **click** on the form: the component appears there at its default size;
- **drag out** a rectangle: it gets that size;
- **double-click** the class on the palette: it is added at a default
  place;
- or **drag the class** from the palette and drop it into the container
  under the mouse. While you drag, the form outlines where the new control
  will land (red where it cannot go); <kbd>Escape</kbd> cancels.

A component goes into the container you place it in (a panel, a group
box, a page of a page control, a tool bar). Non-visual components
(dialogs, timers, datasets, image lists) show as icons you can move
around; they are invisible when the program runs.

Type in the palette's search box to find a class quickly. A line under the
list counts the components, for example `24 components`; while you search it
reads `3 of 24 components`, or `No components match`. Each category header
shows how many of its components are listed, and screen readers hear the same
count as part of the palette's name. Components from installed packages and
your own user components are counted too.

## Selecting

- Click a component; <kbd>Shift</kbd>+click adds or removes one.
- <kbd>Ctrl</kbd>+drag inside a container draws a rubber band.
- Click a name in the **Structure** tree.
- Arrow keys select the neighbor; <kbd>Tab</kbd> cycles;
  <kbd>Escape</kbd> selects the parent.

## Moving and sizing

- Drag a component to move it, drag a handle to resize it; drag the
  form's right or bottom edge to size the form.
- <kbd>Ctrl</kbd>+arrows move by one pixel, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+arrows
  by a grid step, <kbd>Shift</kbd>+arrows resize.
- **Alignment guides**: while you drag, lines show when an edge, a
  center or a text baseline lines up with a neighbor, and the component
  snaps to it; distances to neighbors and the position or size show too.
  Hold <kbd>Alt</kbd> to place freely (no guides, no grid).
- The **grid** (View > Form Designer > Show Grid and Snap to Grid) and the guides can
  be switched on the tool bar and set up in **Tools > Options... > Form
  Designer** (grid size, snap distance, control spacing, container
  padding, guide colors).
- **Edit > Lock Controls** stops accidental moves.

![Dragging a small control in the gallery form: guides to the neighbors' edges and centers, the distances to them (17, 22, 47, 179) and the size (87 x 8)](../images/designer-guides.png)

## Aligning several components

Select them, then use the **Edit** menu or the tool bar:
Align Lefts / Tops / Rights / Bottoms, Horizontal and Vertical Centers,
Center in Window, Space Equally, Same Width / Height, Shrink or Grow to
the smallest or largest, **Size...** and **Scale...**. **Bring to
Front** and **Send to Back** change the stacking order. **Tab Order...**
sets the order the <kbd>Tab</kbd> key follows.

## Making the layout follow the window: Align and Anchors

Two properties decide what happens when the user resizes the window:

- **Align** docks a control to a side of its parent: `alTop` (a tool bar
  or a header panel), `alBottom` (a status bar or a button row),
  `alLeft`/`alRight` (side panes), and `alClient` (fills what is left).
  Docked controls are laid out in order; use a **Splitter** between two
  of them to let the user drag the border.
- **Anchors** keep a control's distance to the sides of its parent. The
  default `[akTop, akLeft]` keeps it in place; add `akRight` to stretch it
  with the width, `akBottom` to stretch it with the height; anchor only
  `akRight, akBottom` to keep it in the bottom-right corner (an OK
  button).

**Visual anchors.** The selected control shows its anchors as dashed
lines and four pins. **Click a pin** to toggle that anchor. **Drag a pin
onto a sibling** to glue that side to the sibling's nearest edge (the
`AnchorSide...` properties, with the `BorderSpacing` that keeps the
control where it is); circular glue is refused. View > Form Designer > Show Anchors turns
the pins on and off.

![The selected TaskEdit with its anchor pins and dashed anchor lines; the Object Inspector shows its Anchors, akTop and akLeft](../images/anchors.png)

For automatic rows and columns, use a **FlowPanel**, **GridPanel** or
**StackPanel**, or a container's `ChildSizing` property.

## Cut, copy, paste and undo

Cut, copy and paste go through the clipboard as `.rfm` text, so you can
paste components into another form, or into a text editor. Pasted
components get fresh names, and references between them follow.
**Undo** (<kbd>Ctrl</kbd>+<kbd>Z</kbd>) and **Redo**
(<kbd>Ctrl</kbd>+<kbd>Y</kbd>) are unlimited. Undoing a handler's rename or
removal puts its code back too (see [Events](object-inspector.markdown)).

## Saving and recovering a form

A form is saved like a code file, and it is protected the same way:

* **Unsaved changes survive a crash.** The designer's unsaved changes are
  backed up like an editor's (see [hot exit](code-editor.markdown#unsaved-changes-survive-a-crash-hot-exit)).
  After a crash, **Restore Unsaved Changes** brings the form back as it was.
* **Local history.** Every save keeps a copy of the `.rfm` file (see
  [Local history](code-editor.markdown#local-history-and-comparing)). With
  the form's **Design** tab (or its text tab) active, *File: Local History:
  Compare with a Version...* shows a version next to the form as it is now,
  and *File: Local History: Restore a Version...* reloads the designer from
  that version. The restored form is unsaved: **Undo** takes it back, and the
  `.rfm` file changes only when you save.
* **Changed on disk.** Final Forge watches the `.rfm` file. When another
  program changes it (VS Code, a `git checkout`), Final Forge notices within
  about a second:
  * If the designer has no unsaved changes, the form reloads from disk.
  * If it has unsaved changes, Final Forge asks *Reload it from disk and lose
    the changes made here?* **Yes** reloads the form from disk. **No** keeps
    your changes, and your next save overwrites the other program's version
    without asking again.

  Saving asks too (*Overwrite it with the form in the designer?*), but only
  when the file changed so shortly before the save that Final Forge had not
  noticed the change yet. Answer **No** to keep the file on disk as it is.

## Component editors

Right-click a component for its **verbs**; double-click it for the main
one:

| Component | Double-click opens |
|---|---|
| MainMenu, PopupMenu | the Menu Designer |
| ToolBar | the Toolbar Editor (New Button, New Separator) |
| ActionList | the Action List Editor |
| ImageList | the ImageList Editor |
| a dataset | the Fields Editor |
| DBGrid | the Columns Editor |
| PageControl | (right-click) Add Page, Delete Page, Next Page, Previous Page |
| a dialog | (right-click) Test Dialog |
| anything else | a handler for its main event (usually `OnClick`) |

See [Menus, toolbars and actions](menus-toolbars-actions.markdown) and
[Data access](data-access.markdown) for these editors.

## Trying the form

**Run > Preview Form** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F9</kbd>)
shows the form as a real window, without building any code: resize it to
check the anchors.

![The To Do form previewed](../images/preview-form.png)

## Previewing other DPIs, themes and sizes

**View > Tool Windows > Form Preview** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>P</kbd>, or
the monitor-and-phone button on the tool bar) opens the **Preview** pane
beside the designer. It shows the form as it is now in several
configurations at once: at 100 %, 150 % and 200 % (96, 144 and 192 DPI),
in light and dark colors, and at several window sizes (the designed
size, a narrow window and a large one to start with). Each tile is a
read-only picture made off-screen from the form's text, with the fonts
of its DPI and the colors of its theme: your project's application
style when it is a light (or dark) one, otherwise the system colors
(or Windows 11 Dark). The tiles follow the designer: change something
and the tiles in view are drawn again a moment after you stop; tiles
scrolled out of view keep their older picture, dimmed, until you scroll
to them.

![The Preview pane: a customer form at 100 % light and dark, 200 % light, 150 % dark and in a narrow window, each tile with a badge (a check mark, or the number of problems)](../images/form-preview-light.png)

The badge of each tile counts the problems that configuration shows,
outlined on its picture:

| Problem | What it means |
|---|---|
| Text clipped (orange) | a caption is wider than its button, label, check box or group box: text does not grow exactly with the DPI, so a caption that just fits at 100 % can be cut at 200 % |
| Overlap (red) | two controls overlap at this window size that did not at the designed size |
| Outside its parent (red) | a control leaves the form (or its panel) at this size: an anchor or `Align` does not do what was meant |
| Squeezed (red) | a control anchored on both sides shrank to nothing |
| Low contrast (purple) | text color too close to its background (under 4.5:1, 3:1 for large text), usually a fixed color such as `clBlack` that does not follow a dark theme |

Click a tile to enlarge it with its list of problems; click a problem
(on the picture or in the list) to select its control in the designer
and the Object Inspector. <kbd>Esc</kbd> or **All previews** goes back
to all the tiles.

![A narrow window in dark colors enlarged: the anchored button runs into the edit and the black label disappears](../images/form-preview-expanded-dark.png)

The check boxes at the top choose the DPIs and themes; **Sizes...**
edits the list of window sizes (a name and a client size, `0 x 0` for
the designed size; unchecked sizes are kept but not shown). These
choices are saved in the IDE's settings. The preview never changes the
form: it is drawn from a copy, in an application of its own, with its
datasets closed and its bindings showing what the designer shows.

### Preview as a phone or a tablet

For a form that is a phone screen (the Android templates, the Material controls), right-click the form > **Preview as**
> *Desktop window*, *Phone portrait 411x891*, *Phone landscape 891x411*, *Tablet 1280x800* or *Small phone 360x640*.
Unlike the window preview above, this one edits the design surface: the form is sized to the screen in dp (Undo gives
the old size back) and the status bar and navigation bar are drawn as dashed guides, so a bar or a content area can
be kept clear of them. *Desktop window* restores the size the form had. The choice is kept per form in
`.forge/preview.txt` of the project. **Dark Material style** shows the form in `Material Dark` (it sets the form's
`StyleName`; the Android templates clear it at run time, so the app follows the device). The Material controls are on
the Tool Palette's Material page; see [Material controls](../ccl/guides/material.markdown).

## Forms, data modules and frames

A project can have several forms. **File > New Form**
(<kbd>Ctrl</kbd>+<kbd>N</kbd>) adds one; **Project > View Forms...**
switches between them; **Project > Remove from Project...** takes one out
(its files stay). A **data module** (File > New Data Module) holds
non-visual components several forms share; a form picks the ones it uses with
**File > Use Data Module...** (<kbd>Alt</kbd>+<kbd>F11</kbd>), see
[Sharing data between forms](data-access.markdown). A **frame** (File > New Frame)
is a reusable piece of a form that appears on the palette's Project page;
its `Exposed` property says which inner properties and events the forms
using it see. To build forms on top of other forms, see
[Visual form inheritance](form-inheritance.markdown).

## On the terminal

In the [terminal IDE](terminal-ide.markdown) the designer draws the form on
the character grid instead of in pixels, and works in whole cells (one cell
is 8 x 24 logical pixels). Everything above works the same unless this
section says otherwise.

- **The form** is drawn in a frame one cell out, with its caption in the top
  edge and its menu bar, if it has one, in a row under it. Drag the frame's
  corner to size the form, in whole cells.
- **Grid**: the grid is the cell grid, shown as a dot in each cell when Show
  Grid is on. Moves, resizes and new controls snap to whole cells (a control
  dropped from the palette gets a size that is a whole number of cells),
  unless you chose another grid size.
- **Selection** is a tint on the control (a large control is tinted along its
  edge only) and a `▪` mark at each of its four corners instead of eight
  handles. Drag a corner mark to resize. The selected component's anchors
  are not drawn.
- **Keys**: <kbd>Ctrl</kbd>+arrows move the selection by one cell,
  <kbd>Shift</kbd>+arrows resize it by one cell, and
  <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+arrows move it by a grid step. Arrows
  alone select the neighbor, as on the GUI. The alignment guides and the
  position and size readout show as on the GUI.
- **Non-visual components** (timers, dialogs, datasets, tray icons) are not
  placed on the form: they are named boxes side by side in a strip under the
  form's frame. Click one to select it.
- **Palette**: click a class on the Tool Palette, then drag out a rectangle on
  the form with the mouse (the drop lands on the container under the
  mouse); the Object Inspector shows the new control.
- **Rubber band**: <kbd>Ctrl</kbd>+drag selects what the band crosses. A band
  along a single row selects the controls on that row.
- **Anchors**: there are no pins on the terminal. Set `Anchors` (and `Align`) in the
  Object Inspector.
- **Object Inspector**: an enumerated property (`BorderStyle`, for example) is
  picked from a drop-down list; `Font` opens the Font dialog, with its sample.
  The Inspector follows what you drop or select.
- The form has two tabs, **Design** (the surface) and the form's `.rfm`
  text, with their icons.

A click on a control only selects it: it does not change the form or mark
it modified.

## Forms are text

A form is an `.rfm` text file, close to Delphi's `.dfm` and Lazarus'
`.lfm` (Lazarus `.lfm` files open and save as they are):

```pascal
object Form1: Form
  Caption = 'Hello'
  object Button1: Button
    Left = 16
    Top = 16
    Caption = 'Say hello'
    OnClick = Button1Click
  end
end
```

It diffs well in version control, and the form's text tab completes
class names, properties and values as you type.
