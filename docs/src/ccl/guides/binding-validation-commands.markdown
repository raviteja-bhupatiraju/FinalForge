# Data binding, validation and commands

Three CCL features for forms that edit data, familiar from WinForms and
WPF: **binding** connects any property of any control to your own Rust
objects, to dataset fields or to other controls, **validation**
checks what the user typed and shows the errors next to the controls, and
**commands** put an action's logic (and whether it can run) in one place.
Each is a cargo feature of CCL (`binding`, `validation`, `commands`);
Final Forge adds the feature when a form uses one of the components.

## Data binding

### The view model

Declare the object with `ccl::observable!`. Its setters raise
`PropertyChanged`, so bound controls follow every change you make in code:

```rust
ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Person {
        name, set_name: String => Name: Str;
        age, set_age: i64 => Age: Int;
        member, set_member: bool => Member: Bool;
    }
}
```

Each row is `field, setter: Type => Property: Kind;`.

### Binding in the designer

1. From the **Data Access** page of the Tool Palette, drop a
   **BindingSource** (the list or object, with a current item) and one
   **Binding** per bound property (or let **Bind...** in the Object
   Inspector make the Binding: see Designer workflow below).
2. In the Object Inspector set the Binding's **Target** (the control),
   **TargetProperty** (`Text`, `Checked`...), **Source** (the
   BindingSource) and **SourcePath** (`Name`, or a nested `Address.City`).
   TargetProperty, SourcePath and **Converter** are drop-down lists of what
   fits.
3. **Mode**: `bmTwoWay` (default), `bmOneWay`, `bmOneTime` or
   `bmOneWayToSource`. **UpdateSourceTrigger**: when an edit is written
   back: `ustOnValidation` (when the focus leaves, the default),
   `ustPropertyChanged` (every keystroke), `ustLostFocus` or `ustExplicit`.
4. **FormatString**, **FallbackValue** and **NullValue** shape what is
   shown; **OnFormat** and **OnParse** convert by hand.

Then give the BindingSource its data in code, for example in `OnCreate`:

```rust
let people = ccl::binding::ObservableList::<Person>::new();
// fill it...
self.PeopleSource().set_list(&people);
```

### Binding in code

```rust
app.bind(name_edit, "Text", people_source, "Name");        // WinForms' DataBindings.Add
app.bind_object(age_spin, "Value", person.clone(), "Age"); // one object, no BindingSource
```

A `BindingSource` has a current item (`position`, `move_next`,
`move_prior`...), `set_sort("Name")`, a filter (`set_filter_fn`),
`add_new` and `remove_current`, and `OnCurrentChanged`. With the `db`
feature too, an **ObjectDataSet** shows the list as a dataset, so a
`DBGrid` and a `DBNavigator` work on your view models.

### Bind any property

The plain controls of the palette can all be bound: you don't need a
data-aware variant. A Binding's **Target** can be any component, and
**TargetProperty** any of its published value properties: `Text`,
`Caption`, `Checked`, `Position`, `Value`, `Enabled`, `Visible`,
`Color`, `Picture`, or a nested one such as `Font.Size`. The **Source**
can be a BindingSource, a DataSource or a dataset (see below), an
object you set in code, or *any other component*. In that last case the
binding ties one control's property to another's:

```text
object BindVolumeLabelCaption: Binding
  Source = VolumeTrack
  SourcePath = 'Position'
  Target = VolumeLabel
  TargetProperty = 'Caption'
  Mode = bmOneWay
  FormatString = 'Volume: {0} %'
end
object BindVolumeTrackEnabled: Binding
  Source = TrackEnabledCheck
  SourcePath = 'Checked'
  Target = VolumeTrack
  TargetProperty = 'Enabled'
  Mode = bmOneWay
end
```

The same bindings in code:

```rust
use ccl::binding::BindingMode;

let b = app.bind(volume_label, "Caption", volume_track, "Position");
app[b].mode = BindingMode::OneWay;
app[b].format_string = "Volume: {0} %".into();
let b = app.bind(volume_track, "Enabled", enabled_check, "Checked");
app[b].mode = BindingMode::OneWay;
```

Values are converted to the target property's kind: a number becomes
text for a `Caption`, `"40"` becomes a number for a `Position`, and a
value that doesn't convert is reported in the binding's `error()` (and by
an ErrorIndicator) instead of being set. **FormatString** applies only
when the target property is text. It takes `{0:N2}` (.NET), `#,##0.00`
(Delphi's `FormatFloat`) or `Hello %s`.

### Dataset fields as sources

With the `db` feature as well, a Binding's **Source** can be a
**DataSource** or a dataset itself. **SourcePath** is then a field name,
read from the current record:

```text
object BindQtyEditValue: Binding
  Source = ProductsSource
  SourcePath = 'Qty'
  Target = QtyEdit
  TargetProperty = 'Value'
  AutoPost = True
end
```

```rust
app.bind(qty_edit, "Value", products_source, "Qty"); // a DataSource or a dataset
```

- **Navigation.** The control follows the current record: First, Next,
  a click in a grid, a list binding's selection. Insert shows the new
  record's empty values, and Cancel puts the record's value back. A
  closed dataset, or one with no record, shows the **FallbackValue**.
- **Editing.** An edit is written to the field as a data-aware control
  writes it. The value goes through the DataSource's `AutoEdit`, which
  puts the dataset in Edit. Text goes through the field's own parsing
  (`OnFieldSetText`), and other values are converted to the field's
  type. The record stays in Edit until it is posted, by a navigator's
  Post or by moving to another record. With **AutoPost** = True, the
  record is posted after each value written.
- **Read-only.** A read-only dataset, a read-only persistent field or a
  calculated field accepts nothing. The record's value is shown again
  (the edit is put back), the binding's error says why, and the focus
  may leave.
- **Validation.** If the field refuses a value (`abc` for a number,
  `OnFieldValidate`, a binding's **ValidationRules**), the control keeps
  the focus and the message shows as the binding's error, just as for an
  object source.
- **Display format.** A one-way text target with no FormatString of its
  own shows the field as the dataset shows it: its `DisplayFormat` and
  `OnFieldGetText`. A two-way binding shows the field's plain text, so
  that what the user edits converts back exactly.

You can mix plain controls bound this way with the data-aware ones
(`DBGrid`, `DBNavigator`, an `Edit` with `DataSource`/`DataField`) on
the same DataSource.

### List binding

A **ListBinding** fills a list control from a list source and keeps the
selected row in step with the source's current item. It is WinForms'
`DataSource` + `DisplayMember` + `ValueMember`, or FireMonkey's
`TLinkListControlToField`. Its **Source** can be a BindingSource (its
view, sorted and filtered), a DataSource or a dataset (its records), or,
in code, any list (`set_source_list`). Its **Target** can be a
`ListBox`, `ComboBox`, `CheckListBox`, `RadioGroup`, `ListView`,
`StringGrid` or `TreeView`.

| Property | What it does |
|---|---|
| **DisplayPath** | The property or field shown, or a template (`{First} {Last}`). |
| **ValuePath** | The property or field `SelectedValue` gives (empty: the shown text). |
| **Columns** | Multi-column controls (ListView, StringGrid): one line per column, `Path` or `Caption=Path`. When set, they replace DisplayPath. |
| **ParentPath** | Trees: the item's parent, matched against the other items' ValuePath. Empty means a flat list. |
| **SelectedValue** | The selected row's ValuePath value (not stored). A Binding can target it, for example a lookup combo bound two-way to an order's `CustomerId`. |
| **SyncCurrent** | Selecting a row moves the source's current item, and moving the source selects the row (True by default). |

```text
object ProductViewBinding: ListBinding
  Source = ProductsSource
  Target = ProductView
  Columns.Strings = (
    'Product=Name'
    'Price={Price:N2}'
    'Qty'
  )
end
```

```rust
let lb = app.bind_list(product_list, products_source, "Name");
app[lb].set_value_path("Id");
```

The rows are refilled whenever the source changes: records added,
deleted, edited or posted, or a new sort or filter. To make another
control bindable, implement `ccl::binding::ListTarget` for it
(`set_bound_items`, `bound_index`, `set_bound_index`, using the
control's own setters so that the native widget follows). Then return
`Some(self)` from `as_list_target` / `as_list_target_mut` in its
`impl Component`.

### Templates

A Binding's **SourcePath**, and a ListBinding's **DisplayPath** and
**Columns**, can be a *template*: text with several values in braces.

```text
SourcePath = '{FirstName} {LastName}'
SourcePath = '{Name}: {Price:N2} x {Qty}'
```

Each `{Path}` or `{Path:Format}` is a property path (or a dataset
field) of the current item. The format is a FormatString spec: `N2`
(grouped, two decimals), `F1`, `D4` (zero-padded), `P0` (percent), `X`,
`E`, or a pattern like `#,##0.00`. A dataset field without a format of
its own is shown with its `DisplayFormat`. Write `{{` and `}}` for
literal braces. A template is shown one-way only. Edits are never
parsed back, and a template with no current item shows the
FallbackValue. Templates cover what a format string does. They are not
LiveBindings' scripting expressions: for arithmetic, use a calculated
field or an `OnFormat` handler.

### Change notification

Bindings don't poll. A binding runs only when something it watches may
have changed:

- **Touched components.** When a binding watches a component (its target,
  or a plain-component source such as the track bar above), the registry
  marks that component *touched* whenever it hands the component out
  mutably. This happens on every message the control handles, and on
  every property set in code or through reflection. Only the bindings
  of touched components run.
- **Source stamps.** Sources that keep a change counter (a BindingSource
  and its list, a dataset's version and state, a view model's
  `Notifier`) are compared by a stamp, a few integers per binding.
- **When.** The pass runs at the start of every `App::sync`, which
  follows each input event. A dragged track bar therefore updates its
  label's `Caption` in the same sync, before the screen is painted, with
  no idle cycle needed. A binding that was just made, loaded with its
  form or given another source or target runs in the next sync too, so a
  form shows its bound values as soon as it is shown. The pass also runs
  on idle.
- **Safety net.** At most once per poll interval (one second by default),
  idle runs every binding. This catches sources changed behind the
  registry's back. Change the interval, or turn the safety net off:

```rust
ccl::binding::set_poll_interval(Some(std::time::Duration::from_millis(250)));
ccl::binding::set_poll_interval(None); // notification only
```

A component of your own whose state changes outside the registry (a
worker thread's result, a native callback holding its own handle) can
override `Component::binding_stamp` to return a counter that moves with
every change. Bindings that read the component then run when the
counter moves.

The cost is small. In a debug build, headless, with 500 TrackBar-to-Label
one-way bindings that see no change, an idle cycle takes about 0.25 ms,
against 0.48 ms when every binding runs on each idle (the old polling)
and 0.17 ms for the same 1000 controls without bindings. A program with
the `binding` feature but no bindings pays one `bool` test per mutable
access, and a program without the feature pays nothing. Bindings on a
form being designed in Final Forge don't run.

### Designer workflow

You can bind without dropping Binding components by hand:

- **Bind...** Right-click a property row in the Object Inspector and
  choose **Bind...**. In the dialog, pick the **Source** (data sources,
  binding sources and datasets come first, then the form's other
  components), the **Field / path** (the source's fields or properties
  are listed, and you can type a path or a template), the **Mode** and
  the **Format**. OK adds a Binding owned by the form, named
  `Bind<Target><Property>` (`BindVolumeLabelCaption`), in one undo step.
- **Bound rows** show their property name in link blue with a chain
  mark. The row's context menu then offers **Edit Binding...** (the same
  dialog) and **Remove Binding**.
- **Bindings are not drawn on the form.** The Structure view groups the
  Binding and ListBinding components under a **Bindings** node, where you
  can select one to edit all its properties in the inspector.
- **Add Fields to Form...** is on the context menu of a dataset or a
  DataSource. You pick fields, and each one gets a label, a plain
  control chosen by the field's type and a Binding to it through the
  dataset's DataSource (one is made if the form has none). The controls
  are: a CheckBox (`Checked`) for a boolean, a SpinEdit (`Value`) for an
  integer, an Image (`Picture`) for a blob, a Memo (`Lines`) for a memo,
  and an Edit (`Text`) for anything else. The **Add to Form** button of
  the Fields Editor does the same for the selected fields.
- **View > Form Designer > Bindings Designer** and **View > Form Designer > Bindings Manager** show
  every binding of the form as a diagram and as a list (see below).
- **Text commands** (the designer's command line, and scripted tests):
  `bind Text DataSource1 Name [bmOneWay]` binds a property of the
  selection, `unbind Text` removes that binding, and `bindings` prints
  the overview.

### Bindings Designer

**View > Form Designer > Bindings Designer** (Shift+Alt+B), or **Bind Visually...** on
the context menu of a component on the form, opens a tab with the
form's bindings drawn as a diagram, as FireMonkey's LiveBindings
Designer does:

![The Bindings Designer: CustomersSource (a DataSource) with its fields at the left, below it CustomersTable, and at the right the ListBox CustomerList (a list binding) and the Edit CompanyEdit, with a line from company_name to its Text property](../images/bindings-designer.png)

- **Boxes.** Datasets and DataSources list their fields, BindingSources
  their items' properties, and controls their bindable properties. A
  data source and a list control also have a `*` row: the whole list.
  A control shows only its bound properties, with a **... N more** row
  that shows the rest when you click it (click **... linked only** to
  fold them again). Each header has the component's palette icon and a
  color by kind: green for data, amber for binding sources, blue for
  controls.
- **Lines** go from the source's row to the target's row. A one-way
  binding has an arrow at the target, a two-way binding an arrow at both
  ends, and a one-way-to-source binding an arrow at the source. A list
  binding is labeled **list**, and a template is a dashed line labeled
  **{ }**. A binding that cannot work (a field or property that isn't
  there, no source, no target) is drawn in red.
- **Binding by dragging.** Drag from a row to a row of another box. While
  you drag, the rows that can take the line stay dark and the others are
  dimmed, and the line snaps to the row under the pointer. When you drop
  it you get:
  - a **Binding**, two-way when you can edit both ends (a field onto an
    Edit's `Text`, a CheckBox's `Checked`, a SpinEdit's `Value`...), and
    one-way otherwise (onto a Label's `Caption`). A data source is always
    the source, whichever end you start from. A property that is already
    bound gets its binding changed instead of a second one.
  - a **ListBinding**, when you drag a data source's `*` row (or one of
    its fields, shown in the list) onto a list control's `*` row.
- **Editing.** Click a line to select its binding in the Object
  Inspector. **Del** removes it, and a double-click or **Enter** opens
  the Bind dialog (a list binding is edited in the inspector). Right-
  click a line, a box or the background for the other commands: show all
  members, hide a box, show another component, lay out again, fit,
  export as SVG or PNG, and open the Bindings Manager.
- **Layout.** Sources are laid out on the left and the controls they set
  on the right, with boxes ordered to keep lines from crossing. Drag a box
  by its header to move it. The places you choose, the boxes you show
  or hide and the zoom are kept per form in
  `.forge/bindings/<form>.json`, next to the project's other diagrams
  and never in your code. **Layout** forgets the places, and **Fit**
  (Home) shows the whole diagram. Ctrl+wheel zooms.

Every change made in the designer is a designer edit: one undo step,
and the form is marked as modified. Changes made elsewhere (in the
inspector, the Structure view, a text command, Undo) redraw the
diagram.

### Bindings Manager

**View > Form Designer > Bindings Manager**, a double-click on the Structure view's
**Bindings** node, or **Manager...** in the Bindings Designer lists every
binding of the form, as Delphi's BindingsList editor does:

![The Bindings Manager: bindings grouped by source (CustomersSource, 3), with columns for the binding, mode, format and status; two bindings are OK and a red row says No field 'nickname' in CustomersSource](../images/bindings-manager.png)

- **Group by** Source, Target or Kind (property bindings, list
  bindings, templates). Click a group's heading, or press Left and
  Right, to fold it.
- **Columns**: what flows where (`Source.Path -> Target.Property`), the
  mode, the format string or converter, and the status. The status shows
  a green mark, or a red one with the reason (`No field 'nope' in
  PeopleSource.`).
- **Filter** (Ctrl+F): every word you type must appear somewhere in the
  line.
- **Commands**: **New...** (Ins) picks a control and a property, then
  opens the Bind dialog; **Edit...** (Enter or a double-click);
  **Delete** (Del) removes all the selected bindings in one undo step;
  **Duplicate** (Ctrl+D); **Go to Target** selects the bound control on
  the form; **Show in Designer** selects the binding's line in the
  Bindings Designer.
- The list is keyboard-driven: the arrows, Home, End, Page Up and Page
  Down move; Shift extends the selection; Ctrl+click and Space toggle a
  binding; Ctrl+A selects them all.

The CCL Component Gallery's **Bindings** page (under Application) shows
all of this working without a single event handler: a track bar bound to
a label, a progress bar and a check box; an edit, a spin edit and a
check box bound to the fields of a MemDataSet, with a navigator; a
template label; and a list box and a list view filled by ListBindings.

## Validation

### Rules on the model

Write the rules next to the property (`System.ComponentModel.DataAnnotations`
style):

```rust
ccl::observable! {
    #[derive(Debug, Default)]
    pub struct Signup {
        #[validate(required, length(2, 40))]
        name, set_name: String => Name: Str;
        #[validate(range(18, 120))]
        age, set_age: i64 => Age: Int;
        #[validate(required, email)]
        email, set_email: String => Email: Str;
    }
}
```

The rules: `required`, `range(min, max)`, `min(n)`, `max(n)`,
`length(max)`, `length(min, max)`, `regex("pattern")`, `email`, `url` and
`compare(OtherProperty)` (a password confirmation). Only `required` rejects
an empty value. The same rules can go on a single **Binding**: its
**ValidationRules** property, `required; length(1, 40)`.

A bound edit whose value breaks a rule (or does not convert, like `abc`
for a number) keeps the focus, and the message shows where the error is.

### Rules on the controls

- Every control has **CausesValidation** and **OnValidating** (set
  `args.cancel = true` and `args.message` to refuse the value); every form
  has **AutoValidate**. `app.validate_children(form)` checks a whole form,
  for an OK button.
- `MaskEdit`, `NumberBox` and `ValidateEdit` refuse incomplete or
  out-of-range input by themselves.
- The **Validation** page of the palette has declarative validators (from
  JVCL and ASP.NET): **Validators** with **RequiredFieldValidator**,
  **RangeValidator**, **CompareValidator**, **RegularExpressionValidator**
  and **CustomValidator**; each checks one control's property by name.

### Showing the errors

- Drop an **ErrorIndicator** (Validation page): a control that failed gets a
  blinking icon with the message as its hint, and loses it once fixed
  (**ShowValidationErrors**, on by default).
- Drop a **ValidationSummaryList** to list the form's errors; a click on
  one focuses its control (**OnErrorClick**). In code:
  `ccl::validation::errors(app, Some(form))`.

## Commands

An **Action** already is a command: buttons, menu items and tool buttons
link to it through their **Action** property, it has a shortcut, and its
**OnUpdate** decides whether it is enabled. The `commands` feature adds:

- **CommandAction**, a standard action (in the Action List editor, under
  **Commands**) with a **Parameter** (WPF's `CommandParameter`).
- Closures instead of event handlers:

```rust
use ccl::commands;

// Execute and CanExecute together (WPF's RelayCommand).
commands::bind(app, save_action, |app, _param| save(app), Some(Box::new(|app, _| is_dirty(app))));
// Only CanExecute: an OnUpdate that sets Enabled.
commands::can_execute(app, delete_action, |app, _| has_selection(app));
// A command that grays itself while its job runs on a ThreadComponent.
commands::bind_thread(app, export_action, export_thread, |param| move |ctx| export(ctx), None);
```

Key bindings without a menu item need nothing new: an action's
**ShortCut** and **SecondaryShortCuts** work anywhere in the form. Give
several `CommandAction`s the same handler and a different **Parameter**
for WPF's `KeyBinding.CommandParameter`.

## See also

- [Data access](data-access.markdown): datasets, `DBGrid` and the
  data-aware controls.
- [Menus, toolbars and actions](menus-toolbars-actions.markdown): the
  Action List editor.
- The CCL Component Gallery's **Validation & Storage** and **Data** pages
  show all of this at work, and the **Bindings** page shows bindings on
  plain controls (File > New > Sample: Component Gallery, or the
  Start page).
