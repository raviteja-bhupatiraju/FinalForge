# The Object Inspector

The Object Inspector (bottom left; **View > Object Inspector**,
<kbd>F11</kbd>, jumps there and back) shows the selected component's
**properties** and **events**. Every page of the
[component reference](../components/index.html) lists the same
properties, with their defaults.

![The Events tab of the Add button, whose OnClick has a handler](../images/object-inspector-events.png)

## Parts of the inspector

- The **component selector** at the top lists every component of the
  form: pick one to select it.
- The **search box** filters the rows: type `anch` to see only the anchor
  properties.
- The **Properties** and **Events** tabs.
- The **description pane** at the bottom says what the selected row holds
  and how to edit it.

The **Structure** tree beside it shows each component with the icon of its class
(see [Icons](ide-tour.markdown#icons)); in the [terminal IDE](terminal-ide.markdown) the
category rows and the drop-down buttons of the inspector are drawn with one-cell
symbols too.

With several components selected, the inspector shows the properties
they share, and a change applies to all of them.

## Editing properties

| Kind | How to edit |
|---|---|
| text and numbers | type, then Enter (or leave the row) |
| True / False, set members | click the check box |
| enumerations (`Align`, `BorderStyle`) | pick from the drop-down; double-click the value to cycle |
| sets (`Anchors`, `Font.Style`) | click **+** to expand, tick the members |
| references (`PopupMenu`, `Images`, `DataSource`) | pick from the drop-down: it lists only components that fit |
| colors | pick a name (`clRed`, `clBtnFace`) or click **...** for the color dialog |
| `Font` | expand it, or **...** for the Font dialog |
| string lists (`Items`, `Lines`, `SQL`) | **...** opens the String List Editor |
| collections (`Panels`, `Columns`) | **...** opens the Collection Editor |
| pictures (`Picture`, `Glyph`, `Icon`) | **...** opens the Picture Editor (PNG, BMP, ICO) |
| `FileName`, `InitialDir`, `DatabaseName` | **...** opens a file or folder dialog (paths are kept relative to the project) |
| `Filter` | **...** opens the Filter Editor |
| `ShortCut` | pick a common one or type it (`Ctrl+S`) |
| `DataField` | pick from the dataset's fields |

Values that differ from the default are **bold**. Right-click a row for
**Reset to Default**. Nested objects (`Font`, `BorderSpacing`,
`Constraints`) open into sub-rows with **+**.

On the terminal the inspector works the same way: an enumerated property
opens a drop-down list, `Font` opens the Font dialog, and the inspector
follows the selection, also after you drop a new control from the palette.
See [The form designer](form-designer.markdown).

## Events: from the inspector to your code

On the **Events** tab, **double-click an event** (or double-click a
component on the form for its main event). Final Forge:

1. names the handler Delphi-style: `Button1Click`, `Edit1Change`,
   `FormCreate` for the form's own events;
2. adds a method to the form's unit (`unit1.rs`) with the right argument
   types, inside the `#[ccl::handlers]` block;
3. opens the unit in a code tab with the cursor in the new method.

```rust
#[ccl::handlers]
impl Form1 {
    /// Handles `OnClick` (`Button1Click` in the form).
    fn button1_click(&mut self, sender: &mut Button) {
        // self: the form (self.Edit1(), self.Label1()...), sender: the button
    }

    /// An event with arguments takes them last.
    fn edit1_key_press(&mut self, sender: &mut Edit, args: &mut KeyPressArgs) {
        args.ch = args.ch.map(|c| c.to_ascii_uppercase());
    }
}
```

- **Share a handler**: an event's drop-down lists the form's handlers
  that take the same arguments; pick one to use it for this event too.
- **Rename** a handler by typing a new name in the event's row: the
  function, its registration and the form's calls of it follow. Nothing
  else changes: another word that reads the same (`doc.save()` next to a
  handler `save`) stays.
- **Clear** an event's value to unhook it. The method is removed only if
  it is still empty: code you wrote is never deleted.
- **Undo** (<kbd>Ctrl</kbd>+<kbd>Z</kbd>) of a rename or a removal puts the
  code back too, with what you typed in the handler since. If the unit
  changed so much that the handler cannot be found, Undo restores the
  form, leaves the code as it is, and says so in the status bar.
- Paint-time events (`OnPaint`, `OnDrawItem`, `OnDrawCell`) get a canvas
  to draw on: `fn paint_box1_paint(&self, sender: &PaintBox, canvas: &mut
  dyn Canvas, args: &mut PaintArgs)`.
- **Run > Run** adds a stub for every event the form names that has no
  handler yet, so the project always builds.

The component reference shows each event's argument type (look under
**Events** on a component's page).

## In code

Everything in the inspector can also be set in code through typed
accessors:

```rust
self.Button1().set_caption("OK");
self.Edit1().set_text("");
self.Panel1().set_visible(false);
```

`self.` completes the component names, and rust-analyzer completes each
component's methods.
