# Menus, toolbars and actions

A desktop program usually offers the same command in several places: a
menu item, a tool bar button, a keyboard shortcut. In Final Forge you
build menus with the **Menu Designer**, tool bars with the **Toolbar
Editor**, and keep the commands in one place with **actions**.

## Menus

1. Drop a **MainMenu** (Standard page) on the form. The form's `Menu`
   property names the menu bar the form shows: pick the MainMenu there if
   it is empty. The designer draws the menu bar on the form, with a
   **Type here** entry.
2. Double-click the MainMenu (or right-click > **Menu Designer...**).

The **Menu Designer** shows the items as the menu draws them (picture,
caption, shortcut, sub-menu arrow), with a "Type here" row on every
level, and the selected item's properties in a grid beside it.

| Button | Key | Does |
|---|---|---|
| New Item | <kbd>Ins</kbd> | adds an item |
| Submenu | | gives the item a sub-menu |
| Separator | | adds a separator line |
| Delete | <kbd>Del</kbd> | deletes the item |
| Up / Down | <kbd>Ctrl</kbd>+<kbd>Up</kbd> / <kbd>Ctrl</kbd>+<kbd>Down</kbd> | moves it |
| Indent / Outdent | <kbd>Ctrl</kbd>+<kbd>Right</kbd> / <kbd>Ctrl</kbd>+<kbd>Left</kbd> | moves it into or out of a sub-menu |

You can also drag items (drop onto an item to make a sub-menu), rename
with <kbd>F2</kbd> and undo with <kbd>Ctrl</kbd>+<kbd>Z</kbd>. An `&` in a
caption underlines the next letter (`&File`: <kbd>Alt</kbd>+<kbd>F</kbd>);
a caption of `-` is a separator. Give items pictures by setting the
menu's `Images` to an ImageList first.

Double-click a menu item on the form (or its `OnClick` in the inspector)
to write its handler.

**Context menus** are **PopupMenu**s: build one the same way, then set a
control's (or the form's, or a TrayIcon's) `PopupMenu` property to it.

## Tool bars

1. Drop a **ToolBar** (Common Controls page). It aligns to the top.
2. Right-click it: **New Button**, **New Separator**, or double-click it
   for the **Toolbar Editor**.

The Toolbar Editor adds buttons (<kbd>Ins</kbd>), separators and check
buttons, deletes (<kbd>Del</kbd>) and reorders them
(<kbd>Ctrl</kbd>+<kbd>Left</kbd> / <kbd>Ctrl</kbd>+<kbd>Right</kbd>, or
drag). **Standard Buttons...** adds New, Open, Save, Cut, Copy, Paste and
Undo with their pictures. Set the tool bar's `Images` to an ImageList for
the buttons' pictures (`ImageIndex`).

A button with only a picture needs a `Hint`: it is the button's tooltip, the
only place its name shows. A tool bar that does not wrap (`Wrapable` off) shows a
chevron (&#9662;) at its end when the window is too narrow for every button; the
chevron's menu lists the buttons that did not fit, each by its caption or, with no
caption, the start of its hint, so a hint that begins with the button's name reads
well there. The IDE's own tool bar works the same way and can be hidden with
**View > Toolbar** (see [Icons](ide-tour.markdown#the-tool-bar)).

## Pictures: the ImageList

An **ImageList** (Additional page) holds the pictures menus, tool bars,
buttons, trees and list views draw. Double-click it for the **ImageList
Editor**: **Add...** loads pictures (a wide strip is split into images),
**Replace...**, **Delete**, **Clear**, **Move Up/Down**, **Export...**
(PNG, BMP, ICO). Pictures are stored in the form, so the program needs no
image files.

## Actions

An **Action** is a command with a caption, hint, shortcut, picture,
enabled and checked state, and an `OnExecute` handler. A menu item, button
or tool button whose `Action` property points at it shows the action's
caption, picture and shortcut, is enabled or checked when the action is,
and runs its `OnExecute` when clicked. Change the action, and everything
linked to it follows.

1. Drop an **ActionList** (Standard page) and double-click it for the
   **Action List Editor**: categories on the left, the actions in the
   middle, the selected action's properties on the right.
2. **New Action** (<kbd>Ins</kbd>) adds one; double-click it to write its
   `OnExecute`.
3. Set the `Action` property of a menu item, button or tool button to it
   (the drop-down lists the form's actions).
4. Optionally write `OnUpdate`: it runs when the program is idle, the
   place to enable or disable the action (`Save` only when there is
   something to save).

**Standard actions.** **New Standard Action...** offers ready-made
actions that need no code: EditCut, EditCopy, EditPaste, EditSelectAll,
EditUndo, EditRedo, EditDelete (on the focused edit), FileOpen,
FileSaveAs, FileExit, SearchFind, SearchFindNext, SearchReplace, the
Window actions for MDI programs (Close, Cascade, Tile, Arrange, Minimize
All), ColorSelect, BrowseURL, the list-control actions and Previous/Next
Tab. Each comes with its usual caption and shortcut (EditCopy: `&Copy`,
<kbd>Ctrl</kbd>+<kbd>C</kbd>) and, when the list has Images, its picture.

## Shortcuts

Set `ShortCut` on a menu item or action: pick a common one from the
drop-down or type it (`Ctrl+S`, `Shift+Ctrl+N`, `F5`). The menu shows it
next to the caption and the key works anywhere in the form.

## See also

- [MainMenu](../components/MainMenu.html), [PopupMenu](../components/PopupMenu.html),
  [ToolBar](../components/ToolBar.html), [ActionList](../components/ActionList.html),
  [Action](../components/Action.html), [ImageList](../components/ImageList.html)
  in the component reference.
- The **MDI Application** template (File > New Items...) has File and
  Window menus (Cascade, Tile, Arrange Icons) ready to study.
