# Control Gallery

One window that shows the CCL controls, page by page, the OCaml counterpart of the Rust IDE's
`samples/gallery`. Open `bin/unit1.rfm` in the designer to see (and change) every control; the handlers
that make the window do something are in `bin/unit1.ml`, one small function per event.

## The pages

| Page | Controls |
| --- | --- |
| Standard | Label, StaticText, Edit, Button, BitBtn, SpeedButton, ToggleBox, CheckBox, RadioButton, RadioGroup, CheckGroup, Panel, Bevel, Shape, Memo with a PopupMenu, ListBox, ComboBox, ScrollBar, CheckListBox, ColorBox, ColorListBox |
| Edits and Pickers | Edit, LabeledEdit, MaskEdit, SpinEdit, FloatSpinEdit, UpDown, EditButton, FileNameEdit, DirectoryEdit, DateTimePicker, MonthCalendar, TrackBar, ProgressBar, RichEdit |
| Lists and Trees | TreeView, HeaderControl, ListView, TabControl, PageControl and TabSheet |
| Grids | StringGrid, ValueListEditor |
| Layout | FlowPanel, GridPanel, Splitter, ScrollBox, `Align` |
| Menus, Actions, Timer | Action and ActionList, Timer, TrayIcon (the main menu, tool bar, status bar and pop-up menu are on the window itself) |
| Dialogs | OpenDialog, SaveDialog, SelectDirectoryDialog, ColorDialog, FontDialog, FindDialog, TaskDialog |
| Graphics | Shape, PaintBox drawing with a Canvas |
| Dashboard | KpiCard, RadialGauge, LinearGauge, Sparkline, HeatMap, Gantt |
| Bindings | Binding components that tie properties together with no code |
| Web View | WebView |

## How to read it

* `bin/unit1.rfm`: the form, in the designer's text format. `OnClick = GreetButtonClick` names a method.
* `bin/unit1.ml`: a handler is a function (`greet_button_click self`) and the line after it,
  `let () = Unit1_form.on "GreetButtonClick" (fun self _ -> greet_button_click self)`, connects it to the method.
  `self` holds the controls (`self.name_edit`); a handler that wants the control that fired the event converts the
  sender (`Ccl.Button.of_component (Ccl.Event.sender ev)`), and one that wants the event's arguments converts those
  (`Ccl.Args.SelectCellArgs.of_args (Ccl.Event.args ev)`). Every control has a module (`Ccl.Edit.text`,
  `Ccl.Label.set_caption`); labeled arguments name what a function takes (`~col`, `~row`).
* `lib/gallery_core.ml`: the pure parts (the circles of the paint box, the multiplication table, the text search),
  with `test/test_gallery.ml`. Handlers stay thin; logic goes where it can be tested.
* `bin/unit1_form.ml` is written by Final Forge from the form; do not edit it.

## Run it

F9 builds the CCL runtime once (cached), then `dune build`, and runs the program. It needs OCaml with dune and a C
compiler; the CCL bindings are C stubs linked statically, no extra opam package. `dune test` runs the pure tests and
needs no runtime.

## Try this

1. Press **Greet** on the Standard page, then change the name and press it again.
2. Drag the track bar on *Edits and Pickers* and on *Dashboard*; read how `track_bar1_change` and `load_track_change` differ.
3. Add a button to the Dialogs page in the designer, double-click it, and show another dialog from the new handler.
4. Change `ring_points` in `lib/gallery_core.ml` to draw a spiral and run `dune test` before running the window.

## What the OCaml binding leaves out

The binding covers the classes listed in `bindings/capi/classes.txt`. Not here: the number box, toggle switch,
search box and other newer edits, the data-aware controls (they need a dataset), charts (a separate package),
the code editor and the Markdown view, media, and the dialogs that need the application object
(`showMessage`). A status bar's panels cannot be changed from code, so the window uses its single-text form.
