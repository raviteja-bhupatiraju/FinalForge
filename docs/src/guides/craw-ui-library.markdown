# The ui library

`import ui` gives a Craw program real windows and controls: a `Form`, `Button`,
`Edit`, `ListBox` and the rest, each a Craw `component` class with `published`
properties and events, drawn by CCL (the Common Component Library behind Final
Forge: GTK on Linux, Win32 on Windows). A `.crawform` file designed in the IDE
runs as a window, from the interpreter (`craw repl app.craw`) and from a compiled
program (`craw run app.craw`) alike.

```python
import ui

def say_hello(sender):
    ui.message("Hello, " + name.text + "!", "Greeting")

form = ui.Form()
form.caption = "Greeter"
form.width = 300
form.height = 110

name = ui.Edit()
name.set_bounds(16, 16, 268, 23)
form.add_child(name)

go = ui.Button()
go.caption = "Greet"
go.set_bounds(16, 56, 100, 28)
go.Click += say_hello
form.add_child(go)

ui.run(form)          # returns when the form is closed
```

## How a program reaches CCL

The library opens the CCL C library (`ccl.dll`, `libccl.so`) with `dlopen` / `LoadLibrary`
the first time a window is needed. Nothing is linked: `craw`/`craw repl` and the
programs `craw build` makes stay small, a program that never opens a window
never touches CCL, and the same code serves the interpreter and compiled
programs (the runtime is one source file spliced into both).

The library file is looked for, in order, at:

1. `CRAW_CCL_LIB` (a file path);
2. the folder of the running executable, its `lib\` and `craw\` subfolders, and
   the parent folder and its `lib\`;
3. `CRAW_HOME` and `CRAW_HOME\lib` (`craw run` sets `CRAW_HOME` to the folder
   of the craw tools), and the folder of the tools that compiled the program
   (`craw build` records it in the program), so a program started by the IDE's
   F9 or by `craw run` finds the library the installer ships next to the tools;
4. the working directory.

A program you ship to another machine needs `ccl.dll` (or the `.so`)
beside it, or `CRAW_CCL_LIB` pointing at it.

The name is `ccl.dll` (Windows), `libccl.so` (Linux),
`libccl.dylib` (macOS). When it is missing the program stops with a
`UIError` that lists every place it looked.

The Craw source of the library (`ui.craw`) is searched in `CRAW_LIB`,
`<exe dir>/lib`, `CRAW_HOME/lib`, and the `lib/` folder of a development
checkout; when none has it, the copy built into the tool
is written to a temporary folder and used. So `import ui` always works; a
`ui.craw` in the program's own folder or on `CRAWPATH` wins.

Linux needs GTK 3 installed (CCL loads it with dlopen) and a display. Without
`DISPLAY` the program stops with a clear message; set
`CRAW_UI_WIDGETSET=nogui` to run without any window (the tests do), or
`text` for CCL's terminal widgetset.

### Installing CCL with Final Forge

The installer puts `ccl.dll` next to the Craw tools (`<install>\craw\`)
and `ui.craw` in `<install>\craw\lib\`. A program built with `craw build` and
shipped elsewhere needs `ccl.dll` beside its exe.

### Static CCL: the C API linked into the program

When the CCL sources and `cargo` are there (the IDE installs the sources in `ccl\` beside the craw tools;
`CRAW_CCL_DIR` names another place), `craw build` links CCL into the program instead of opening
`ccl.dll` at run time, so the program is one file and holds only the classes it uses:

* `bindings/capi` is built once, with the same `cargo` and `rustc`, into an rlib in the cache
  (`CRAW_CACHE`; a few minutes the first time, cached per feature set and keyed by CCL's sources and
  the toolchain). Its `static-link` feature makes the `ccl_*` functions ordinary Rust items, so the linker
  drops every one the program does not name.
* The program names the 28 native functions the library calls and `ccl_register_<Class>` for the classes the
  `ui` library kept (see below) and the `.crawform` files name. A window with a button, an edit and a
  memo is 3.5 MB with nothing beside it (the dynamic program: 2.2 MB plus an 8 to 11 MB library).
* The classes of the `ext` and `db` features add their code to the rlib build only when a used class
  needs them. Classes that need native libraries (`material`/Skia, `lottie`, `media-player`, the
  database engines) are not linked statically yet: such a program uses the dynamic library, and `craw`
  says so.
* `CRAW_CCL=dynamic` keeps the dynamic library, `CRAW_CCL=static` fails instead of falling back,
  `CRAW_CCL_VERBOSE=1` prints the classes and features. Android is unchanged (the library is the activity).

## Components

All classes are in `ui.craw`. `Component` is the base of everything the
designer can place; `Control` is a component with a place on the screen.
Properties are all `published`; a property that CCL does not have for a class
is simply not declared.

**Control** (inherited by every control): `left top width height` (int, pixels,
relative to the parent), `visible enabled`, `align` (`"none" "top" "bottom"
"left" "right" "client"`), `anchors` (`"left,top"`, a comma list of `left top
right bottom`), `color` (`"#RRGGBB"` or a name such as `"red"`, `"btn_face"`;
`""` = default), `font_name font_size font_color font_bold font_italic
font_underline`, `hint show_hint tab_order tab_stop popup_menu cursor`.
Events: `Click(sender) DblClick(sender) MouseDown(sender, button, shift, x, y)
MouseUp(...) MouseMove(sender, shift, x, y) KeyDown(sender, key, shift)
KeyUp(...) KeyPress(sender, ch) Enter(sender) Exit(sender) Resize(sender)`.
Methods: `set_bounds(l, t, w, h)`, `focus()`, `click()`, `call("CclMethod", [args])`,
`add_child(c)` / `add(c)`, `find(name)`, `form()`.

| Class | Extra published properties | Extra events |
|---|---|---|
| `Form` | `caption position` (`"default" "screen_center"`) `window_state` (`"normal" "maximized"`) `key_preview menu`; `width`/`height` are the client area | `Show Hide Close(sender, action) CloseQuery Activate Deactivate` |
| `Label` | `caption transparent` | |
| `Button` | `caption default cancel modal_result` (`"none" "ok" "cancel" "yes" "no"`...) | |
| `Edit` | `text read_only max_length password_char text_hint` | `Change EditingDone` |
| `Memo` | `lines text read_only max_length scroll_bars`; `append(line)` | `Change` |
| `CheckBox` / `RadioButton` | `caption checked` | `Change` |
| `ComboBox` | `items item_index text style sorted read_only`; `add_item(t)` | `Change Select DropDown CloseUp` |
| `ListBox` | `items item_index multi_select sorted`; `add_item(t)`, `selected()` | `SelectionChange` |
| `RadioGroup` | `caption items item_index columns` | `SelectionChanged` |
| `Panel`, `GroupBox` | `caption` | |
| `Image` | `picture` (a file name) `stretch center proportional transparent` | |
| `ProgressBar` | `min max position step orientation` | |
| `TrackBar` | `min max position frequency orientation` | `Change` |
| `StringGrid`, `Grid` | `col_count row_count fixed_cols fixed_rows default_col_width default_row_height`; `cell(c, r)`, `set_cell(c, r, text)` | `SelectCell(sender, col, row)` |
| `StatusBar` | `text simple_panel` (aligned to the bottom) | |
| `ToolBar`, `ToolButton` | `show_captions flat` / `caption` | |
| `MainMenu`, `PopupMenu`, `MenuItem` | `MenuItem`: `caption shortcut checked enabled visible radio_item auto_check` (nest items for submenus) | `MenuItem.Click`, `PopupMenu.Popup` |
| `Timer` | `interval enabled` (Craw-side: no native part) | `Timer(sender)` |
| `OpenDialog`, `SaveDialog`, `SelectDirectoryDialog` | `title filter initial_dir file_name default_ext`; `execute()` | |

`Component` itself has `name`, `tag`, `parent`, `children` (plain fields).

### All components by palette page

`ui.craw` declares 236 classes (228 usable in `.crawform` files: the
abstract bases `Component`, `Control`, `ValidatorBase`, `DataSetBase`,
`TableBase`, `QueryBase`, `ConnectionBase` and `ServerConnectionBase` are not
in the `_CLASSES` table). The ones in the table above are the first nineteen
plus menus, `Timer` and the file dialogs; the rest by CCL palette page:

| Page | Classes |
|---|---|
| Standard / Additional | ToggleBox, ScrollBar, CheckGroup, ActionList, Action, BitBtn, SpeedButton, ColorButton, ToggleSwitch, StaticText, MarkupLabel, LinkLabel, Shape, Bevel, PaintBox, LabeledEdit, MaskEdit, NumberBox, SearchBox, Splitter, CheckListBox, ScrollBox, FlowPanel, GridPanel, DrawGrid, ValueListEditor, PropertyGrid, ColorBox, ColorListBox, ActivityIndicator, ImageList |
| Common Controls | TreeView, ListView, UpDown, TabSheet, PageControl, TabControl, HeaderControl, RichEdit, RichView, MarkdownView, CodeEdit, MonthCalendar, DateTimePicker, WebView, LogView |
| Extended Edits | SpinEdit, FloatSpinEdit, EditButton, FileNameEdit, DirectoryEdit, DateEdit, TimeEdit, CalcEdit, HotKey, ValidateEdit, DomainUpDown |
| Extended Lists | ComboBoxEx, CheckComboBox, ImageListBox, ListFilterEdit, ListViewFilterEdit, TreeFilterEdit |
| Layout | StackPanel, PairSplitter, PairSplitterSide, SplitView, CardPanel, Card, Notebook, Page, CategoryPanelGroup, CategoryPanel, CaptionPanel, DividerBevel, ControlList, Viewbox, UniformGrid |
| Dashboard | KpiCard, Sparkline, RadialGauge, LinearGauge, HeatMap, Gantt |
| Modern | Chip, ChipGroup, Badge, Avatar, AvatarGroup, Rating, Stepper, Breadcrumb, Skeleton, SkeletonPanel, EmptyState, CommandPalette |
| Media | LottieView, MediaPlayer |
| Navigation | TabBar, TabSet, ButtonGroup, CategoryButtons, NavigationPane, NavPanePage, PageList, PageListTreeView, Wizard, WizardPage, ButtonPanel, EmbeddedFormPanel |
| Dialogs and Printing | ColorDialog, FontDialog, FindDialog, ReplaceDialog, PrintDialog, PrinterSetupDialog, PageSetupDialog, PrintDocument, PrintPreview, TaskDialog, CalendarDialog, CalculatorDialog, ProgressDialog, DSADialog, LoginDialog, DualListDialog |
| System | IdleTimer, TrayIcon, BalloonHint, DesktopAlert, PopupNotifier, ApplicationEvents, ApplicationProperties, ClipboardMonitor, Thread, Process, ChangeNotify, Toast, AppLifecycle, Animator |
| Services / Storage | AppInstances, MRUManager, SearchFiles, StrHolder, MultiStringHolder, UndoStack, AppSettings, HelpProvider, AppStorage, IniFileStorage, XMLStorage, JSONStorage, FormStorage |
| Validation | Validators, RequiredFieldValidator, CompareValidator, RangeValidator, ControlsCompareValidator, RegularExpressionValidator, CustomValidator, ValidationSummary, ValidationSummaryList, ErrorIndicator |
| Data Access | BindingSource, Binding, ListBinding, DataSource, MemDataSet, ObjectDataSet, CSVDataSet, ParquetDataSet, SQLite/DuckDB/PostgreSQL/MySQL/ODBC `Table` and `Query`, StoredProc, MetaInfoQuery, SQLite/DuckDB/PostgreSQL/MySQL/ODBC `Connection`, SQLTransaction, SQLScript, UpdateSQL, SchemaAdapter, EventAlerter, TraceFile, BatchMove, DataSetExporter |
| Data Controls | DBGrid, DBNavigator, DBLookupListBox, DBLookupComboBox, DBRadioGroup |

Conventions of the added classes: properties are snake_case; sets are comma
lists (`options = "state,size,location"`); a property that is a Craw keyword
gets a trailing underscore (`from_`, `to_`, `operator_`), which the name
conversion drops; string lists are Craw lists; a reference to another component
is a component in code and a bare name in `.crawform`. Methods that were
renamed because their natural name is a Craw keyword: `ListView.sort(col,
backwards)`, `CardPanel.show_card(index)`; `Process.ReadData` hands the output
as `text`.


Values read back from a shown component are live: `edit.text` is what the user
typed, `list.item_index` the selection. Before the form is shown, properties
are stored and applied when the window is made.

Enumerations are spelled in snake_case without CCL's prefix: `align = "client"`
is CCL's `alClient`, `position = "screen_center"` is `poScreenCenter`. The
CCL spelling is accepted as well.

### The geometry convention (for the designer)

* `left`, `top`, `width`, `height` are integers; the designer writes them for
  every placed control. The default sizes of each class are the defaults in
  its declaration (Button 75x25, Edit 121x23, Form 640x480 client area...).
* Layout is absolute by default. `align` and `anchors` are plain string
  properties and are written only when they differ from the default.
* A reference to another component (`menu = MainMenu1`, `popup_menu = Pop`) is
  a bare name in `.crawform`, a component in code.
* Non-visual components (`Timer`, `MainMenu`, `PopupMenu`, the dialogs) are
  children of the form, with no geometry.

Never renamed or removed once published: the class names, the property and
event names above, and the order of an event's arguments. New ones are added.

## Events and handlers

An event is multicast. `button.Click += handler`, `-=` removes, `= handler`
replaces all handlers. Every handler gets the sender first, then the event's
arguments (see the table above); handlers run on the UI thread, one at a time.

A handler may change what the event returns by setting a field of the sender
before it returns:

* `KeyDown`/`KeyUp`: `sender.key = 0` swallows the key (`ui.KEY_ENTER` ...
  are the codes);
* `KeyPress`: `sender.ch = 0`;
* `CloseQuery`: `sender.can_close = False` keeps the form open;
* `Close`: `sender.close_action = ui.CLOSE_HIDE` (or `CLOSE_FREE`, `CLOSE_NONE`).

Every other event whose handler can answer (Chip `Close`, Wizard
`ActivePageChanging`, TaskDialog `ButtonClicked`, a dataset's `Before*`, ...)
uses `sender.answer`, a dictionary of the answers the event takes back:

```python
def on_closing(sender, index):
    sender.answer["allow"] = False      # keep the chip
chip.Close += on_closing
```

The answers of each event are the table `_ANSWERS` in `ui.craw` (`allow`,
`handled`, `abort`, `accept`, `valid`, `can_close`, `continue_`, ...); the
arguments each event hands to its handlers are `_EVENT_ARGS` (a key
`"CclClass.Event"` wins over `"Event"`, because several classes reuse a name
such as `Close` with different arguments). Keep both in step when declaring an
event with arguments.

**An error in a handler** is printed like any Craw runtime error (`file:line:col`,
the source line, the call stack) and the application goes on. The same goes
for a `Timer` and for `ui.after` callbacks. An error outside a handler stops the
program with status 1 as usual.

## Running

```python
ui.run(form)             # show the form, run until it is closed
form.show()              # show without a loop (see ui.process_messages)
form.show_modal()        # run a dialog; returns "ok", "cancel", "yes", ...
ui.quit()                # ends ui.run
ui.after(500, fn)        # call fn() on the UI thread in 500 ms
ui.process_messages()    # let the windows work: call it inside a long loop
ui.sleep(ms)             # wait without freezing the windows
```

A handler that runs for a long time freezes the window unless it calls
`ui.process_messages()` now and then (like Delphi's `Application.ProcessMessages`).
Handlers cannot be run on another thread: a Craw value belongs to one thread.

`Timer` fires `Timer(sender)` every `interval` milliseconds while `enabled`; it
starts when its form is shown (or with `timer.start()`), `timer.stop()` stops it.

Closing the main form ends `ui.run`; the program then continues after it and
exits with status 0 when it ends.

### Message boxes and file dialogs

`ui.message(text, title="")`, `ui.warning`, `ui.error`, `ui.confirm(text, title="")`
(True for Yes), `ui.ask(text, ["yes", "no", "cancel"])` (returns the name of the
button), `ui.open_file(flt="Text|*.txt|All files|*.*")`, `ui.save_file(flt)`,
`ui.select_directory(title)` (a path, or `None` when canceled). For more control
create an `OpenDialog` and call `execute()`.

## Forms from `.crawform` files

```python
import ui

def login_click(sender):
    ...

form = ui.load_form("login.crawform")      # the component tree, names bound
form.find("UserEdit").text = "admin"
ui.run(form)
```

`ui.load_form(path)` reads the file when the program runs, creates each object
from the class named in it (the names in the table above, or your own after
`ui.register_class("Gauge", Gauge)`), sets its properties, subscribes the
handlers (`on Click = login_click` finds the function `login_click` of your
program: the compiler passes the program's functions to `load_form`, or pass
your own dictionary as the second argument; only the functions defined above
the statement that calls `load_form` are passed, so define the handlers first)
and returns the root. The path is
relative to the working directory. `ui.load_form_text(text)` takes the form
text itself. A name in the form that does not exist (class, property, handler)
stops the program with a `UIError` naming it.

The code generation path (`craw/formGenerate`, "generate code" in the IDE)
produces a function `create_<Root>()` that builds the same tree in code: with
`from ui import *` at the top of the program its calls (`Form()`, `Button()`,
`x.name = ...`, `x.caption = ...`, `x.Click += handler`, `parent.add_child(x)`)
work as they are.

### Compiled programs

A compiled Craw function can only use names defined **above** it (`craw run`
limit, see the README), so define the controls and handlers in dependency
order, or keep state in lists as the examples do. The library itself is
ordered that way.

## Testing without a display

`CRAW_UI_WIDGETSET=nogui` runs everything except the pixels: events fire,
properties read back, `button.click()` runs handlers, `ui.run` ends on
`ui.quit()`.

## Material controls (Android, Skia)

`MdButton MdFab MdSwitch MdCheck MdRadio MdSlider MdProgress MdText MdDivider MdCard MdTextField MdListTile MdAppBar MdNavBar MdSegmented` are CCL
Material controls (CCL's `material` feature) as `ui` classes: `kind` (`"filled" "tonal" "outlined" "text" "elevated"` for a button,
`"elevated" "filled" "outlined"` for a card; set a card's kind, CCL colors it then), `icon_name`, `caption`, `role` (`MdText`),
`items` (`MdNavBar`: `"icon:Label|..."`, `MdSegmented`: `"A|B"`), `actions` and `nav_icon` (`MdAppBar`), `on` (`MdSwitch`),
events `Change` and `Select(sender, index)`. They need a CCL C library built with `--features skia,material` and the Skia widgetset
(`--widgetset=skia`, or Android: see [Android apps](../ccl/guides/android.markdown)).

## Theme, snackbars, sheets, menus and pickers (Material look)

These are `ui` functions; with a CCL runtime that lacks the Material functions, `ui.menu`, `ui.sheet` and the pickers raise a clear error
naming the missing function, and `ui.snackbar` returns `False`.

```
ui.dark()                  # True when the dark Material theme is on
ui.set_dark(True)          # switch the theme; every window repaints
ui.toggle_dark()           # flip it
ui.snackbar("Saved", "Undo", on_undo)    # a message with an optional action; on_undo() runs when it is tapped
i = ui.sheet("Share", ["Mail", "Copy link", "Save"])   # a bottom sheet: the index chosen, None when dismissed
d = ui.pick_date((2026, 11, 2))     # (year, month, day), or None when canceled
t = ui.pick_time(9, 30, False)   # (hour, minute), or None when canceled
i = ui.menu(["Open", "Rename", "-", "Delete"])         # a popup menu at the touch point; "-" is a separator
```

Properties added for forms: `Stepper.steps` (a list of texts), `items` on `AvatarGroup`, `ButtonGroup`, `CheckGroup`
and `ChipGroup` (a list of texts), `Panel.bevel_outer`/`bevel_inner`/`bevel_width` and the `Nav` and `Action` events of
`MdAppBar`. `craw lsp` completes and documents all of them from the comments in `ui.craw`.

A call has no keyword arguments: `f(1, c=10)` is a syntax error ("keyword arguments are not supported"), it no longer
passes `10` by position.

## Limits

* Components cannot be added to a form after it is shown (CCL builds a form
  from its text).
* One thread: CCL, handlers and `ui.after` callbacks run on the program's main
  thread. Generators run on helper threads and cannot touch the UI.
* `Grid` content other than `set_cell`/`cell` (columns, sorting...) is not
  exposed; use `call("CclMethod", [...])` for anything CCL has and `ui` does not
  wrap.
* Collection properties of CCL (`ListView.Columns`, `HeaderControl.Sections`,
  `TaskDialog.Buttons`, `DBGrid.Columns`, dataset `Fields`/`FieldDefs`/`Params`,
  `HelpProvider.Items`, `FormStorage.StoredValues`, ...) are not exposed; use
  the helper methods or `call("CclMethod", [...])`.
* Events CCL raises while painting (`OnDrawTab`, `OnCustomDrawItem`,
  `PrintDocument.OnPrintPage`, ...) and events whose handler must return a
  value (`OnCompare`, `OnDataFind`) are not exposed. Handlers answer only the
  fields listed in `_ANSWERS`.
* Most helper methods of the added classes call the Delphi-style CCL method
  name through `call`. CCL's method tables cover today only the datasets
  (`First`, `Next`, `Post`, `FieldText`, ...), `Execute` of the common, font,
  find, replace, print, printer-setup, page-setup and task dialogs, and
  `TrayIcon`'s `Show`, `Hide`, `ShowBalloonHint`, `MinimizeToTray`, `Restore`;
  every other one fails with "no method" until CCL adds a table for its class.
  Properties and events work now.
* The data classes (Data Access, Data Controls) need a CCL C library built with
  CCL's `db` features (and the classes in `bindings/capi/classes.txt`); without
  them creating the form fails with "no class". Datasets and connections open
  on CCL's next idle cycle (`ui.process_messages()` before `record_count()`).
  Connections, queries (`ExecSQL`), `SQLScript`, `BatchMove` and
  `DataSetExporter` have no reflected methods: they are driven by properties.
* Event argument names (`from`, `to`, `continue_`, ...) are the field names
  CCL gives the event; if one differs in the C library, correct the entry in
  `_EVENT_ARGS` / `_ANSWERS`.
