# Control Gallery

One window that shows the CCL controls, page by page, the Haskell counterpart of the Rust IDE's
`samples/gallery`. Open `src/unit1.rfm` in the designer to see (and change) every control; the handlers
that make the window do something are in `src/Unit1.hs`, one small function per event.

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

* `src/unit1.rfm`: the form, in the designer's text format. `OnClick = GreetButtonClick` names a method.
* `src/Unit1.hs`: a function named after the method (`greetButtonClick`). Its type says what it receives:
  `Form1 -> IO ()` (the form's controls only), `Form1 -> Button -> IO ()` (and the control that fired the event) or
  `Form1 -> PaintBox -> PaintArgs -> IO ()` (and the event's arguments). Controls are fields of the `Form1` record
  (`nameEdit form`); every control module is used qualified (`Edit.text`, `Label.setCaption`).
* `lib/Gallery.hs`: the pure parts (the circles of the paint box, the multiplication table, the text search),
  with `test/Spec.hs`. Handlers stay thin; logic goes where it can be tested.
* `Unit1Form.hs` and `Unit1Wire.hs` are written by Final Forge from the form; do not edit them.

## Run it

F9 builds it with cabal and runs it (the first build compiles CCL's library once). `cabal test` runs the pure tests
and needs no runtime.

## Try this

1. Press **Greet** on the Standard page, then change the name and press it again.
2. Drag the track bar on *Edits and Pickers* and on *Dashboard*; read how `trackBar1Change` and `loadTrackChange` differ.
3. Add a button to the Dialogs page in the designer, double-click it, and show another dialog from the new handler.
4. Change `ringPoints` in `lib/Gallery.hs` to draw a spiral and run `cabal test` before running the window.

## What the Haskell binding leaves out

The binding covers the classes listed in `bindings/capi/classes.txt`. Not here: the number box, toggle switch,
search box and other newer edits, the data-aware controls (they need a dataset), charts (a separate package),
the code editor and the Markdown view, media, and the dialogs that need the application object
(`showMessage`). A status bar's panels cannot be changed from code, so the window uses its single-text form.
