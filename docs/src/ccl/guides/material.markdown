# Material controls

The `material` feature adds controls with the shapes, colors and motion of Android apps, drawn by CCL: rounded
buttons, switches that slide, outlined text fields, cards, list items, an app bar, a navigation bar. They are for
phone-style programs on the [Skia widgetset](skia.markdown) and look the same on the desktop.

| Control | What it is |
|---|---|
| `MdButton` | A button: `Kind` is filled, tonal, outlined, text or elevated; `IconName` puts a line icon before the caption |
| `MdFab` | A floating action button, round or extended (with a caption) |
| `MdSegmented` | Segmented buttons: one of a few choices (`Items` separated by `\|`) |
| `MdSwitch`, `MdCheck`, `MdRadio` | Selection controls with their caption; radio buttons of one parent are a group |
| `MdSlider` | A slider; tap or drag, with a value bubble while dragging |
| `MdProgress` | Linear or circular progress, with a value or running on its own |
| `MdTextField` | An outlined text field with a label inside, supporting text and an error state; it holds an `Edit` |
| `MdCard` | A rounded container: elevated, filled or outlined |
| `MdListTile` | A list row: a leading icon or initials, title, second line, trailing text or icon |
| `MdAppBar` | A top bar: navigation icon, title, action icons (`OnNav`, `OnAction`) |
| `MdNavBar` | The bottom navigation bar, or with `Rail` a navigation rail for wide windows (`Items` as `icon:Label\|...`) |
| `MdText`, `MdDivider` | Text in a type scale role (headline, title, body, label, caption), and a hairline |

## Styles

`ccl::material::install(app, dark)` registers the two styles (`Material Light`, `Material Dark`), makes one active and
turns on the design tokens' chrome, so the other drawn controls (chips, badges, gauges, the stepper) take the
primary color too. Call it again with the other value to switch. The controls take every color from the style: the
primary color is `clHighlight`, surfaces are `clForm` and `clBtnFace`, outlines `clWindowFrame`. Edit
`src/material_styles/*.ccls` or register your own style under another name to recolor them.

Line icons are CCL's Lucide set: `IconName = 'plus'`, `'mail'`, `'settings'`... (the `icons` feature, on with `material`).

## Look

A style can ask the *classic* controls to draw themselves in the Material 3 look: `[design]` `Look = "material"`
(both bundled styles do; `Style::design_value("Look")`, `tokens::material_look()`). It takes effect only when the
program opted into the design tokens' chrome (`tokens::set_chrome(true)`, which `material::install` does), so a
program on the Windows, GTK or Qt widgetset, or without that style, keeps the platform's look unchanged.

With the look on, in dp (logical pixels):

* **Sizes.** The design tokens' `Metrics` become 48 for rows, controls, tool bar buttons and tabs when the host is
  touch first (`tokens::set_touch(true)`, which the Skia widgetset does when its host has no multiple windows), 40
  with a pointer; scroll bars 4, splitters 8 or 12, padding 16.
* **Buttons** (`Button`, `BitBtn`, `SpeedButton`, `ToolButton`): a pill; the default button is filled with the primary
  color, the others tonal, flat ones text buttons with a state layer (8 % hovered, 12 % pressed).
* **Dates.** On a touch host `DateEdit` and `DateTimePicker` open the Skia widgetset's Material date picker (a modal
  sheet) instead of the drop-down calendar; with a pointer the classic calendar drops down.
* **Fields** (`Edit`, `ComboBox`, `SpinEdit`, `DateEdit`, `DateTimePicker`, search and number boxes, anything on the shared
  edit box): outlined, 8 dp corner, a 1 dp outline that is 2 dp primary when focused; drop-down and up-down glyphs
  are chevrons.
* **Marks.** `CheckBox` and `RadioButton` have 18 / 20 dp marks in a 40 dp state layer (also in list views, trees,
  check lists and grids); `ProgressBar` is a slim rounded track; `TrackBar` a Material slider; `ScrollBar` a thin
  rounded thumb without arrows; the tree view's scroll bar is the fading overlay one.
* **Lists.** `ListBox`, `ListView`, `TreeView` and the grids have rows at least 48 dp high on touch, the selected
  row tonal (`row_look()`), chevron expanders and tonal headers.
* **Containers.** `GroupBox` and bordered `Panel`s are outlined cards (12 dp corners); tab strips are flat with a
  3 dp primary indicator (`TabBar`, `TabSet`, `PageControl`; a `Notebook`, and a `PageList` no tree drives, get a 48 dp
  tab strip of their pages' captions on touch); `HeaderControl` is a tonal strip with a hairline under it; a `Shape`
  with the default black pen is outlined in the outline tone; `StatusBar` and `ToolBar` are flat container-colored bars; a `Splitter` is a thin handle;
  `MonthCalendar` has the picker's round selection and a primary ring on today; `CategoryPanel` and `CategoryButtons` headers are
  48 dp tonal strips with a state layer and a chevron expander; a control's own clip stays inside what its parents show
  (`Canvas::set_clip_limit`, kept by the Skia, Win32, GTK, Qt and bitmap canvases).

The colors are the active style's system colors (`clHighlight` primary, `clForm` surface, `clBtnFace` container,
`clGrayText` / `clWindowFrame` outlines), so Material Dark works the same. The painters are in
`ccl::visuals::ml` (`ml::on()`, `fill_rr`, `ring_rr`, `field`, `check_mark`, `chevron`...) for controls of your own.

## In the Form Designer

The Material controls are first-class in Final Forge's Form Designer; you do not have to write them as code.

* **Tool Palette > Material** holds all fifteen (`MdButton` ... `MdDivider`). Drop one on the form like any other
  component; double-clicking a navigation bar, a segmented button, a switch or a slider writes the handler of its
  default event (`OnSelect`, `OnChange`). `MdCard` takes other controls inside it.
* **The Object Inspector** lists their properties with the right editors: `Kind`, `Role` and the other choices are
  drop-down lists; `IconName`, `NavIcon` and `LeadingIcon` open the Icon Picker (**...**); `Items` (`MdNavBar`,
  `MdSegmented`) and `Actions` (`MdAppBar`) are one line of text, the entries separated by `|` (`house:Home|search:Search`).
  The events `OnSelect` and `OnAction` pass the number of the destination or action (`args: &mut usize` in the handler).
* **Preview as.** Right-click the form > **Preview as** > *Desktop window*, *Phone portrait 411x891*, *Phone landscape
  891x411*, *Tablet 1280x800* or *Small phone 360x640*. The form is sized to the screen in dp (a change you can undo)
  and the status bar and navigation bar are drawn as dashed guides, so a bar or a content area can be kept clear of
  them. The choice is kept per form in `.forge/preview.txt` of the project; *Desktop window* gives the form its old
  size back.
* **Style.** The form opens in the style its `StyleName` names: the Android templates set `Material Light`, so
  the form looks as the app will. Right-click > **Dark Material style** switches the design surface to `Material Dark`
  (it sets the form's `StyleName`, and Undo takes it back). A form with no `StyleName` takes the project's application
  style (Project > Application Style).
* **Saving.** The form is saved as ordinary `.rfm` and loads again; nothing needs to be written by hand. Final Forge adds
  the `material` feature to the project's `Cargo.toml` (and `icons` for `IconName`).

At run time the program decides the style: the templates call `ccl::material::install(app, dark)` and clear the
form's `StyleName` (`ctl_mut().set_style_name("")`), so the form follows the style installed, light or dark by the
device's setting.

## The gallery

`samples/android/gallery` is an app that shows every control: a Material page, the modern controls, the classic ones
(themed by the style), dashboard controls, dialogs, and an "All" page that lists every visible control class CCL
registers. It adapts: a bottom bar and one column in portrait, a navigation rail and two columns in landscape or on a
desktop window.

Every screen is a **designed form** you open in the Form Designer: `forms/Shell.rfm` (the app bar, the navigation bar
and the stage), `Material.rfm`, `Modern.rfm`, `Classic.rfm`, `Data.rfm`, `Dialogs.rfm` and `All.rfm`, each with its
unit (`forms/Material.rs`...) holding the handlers. A page is a form of sections (panels); `src/lib.rs` creates the
forms and flows the sections of the shown page into one or two columns, so the sections' controls stretch by their
`Anchors`. File > New > **Android Gallery (CCL, Skia, all controls)** makes the same project with `All.rfm` produced
again from the classes your Final Forge has registered. `cargo run --bin gallery` runs the sample on the desktop,
`build-android.ps1 -Run` on a device, and `gallery --shots DIR` writes a PNG of every page in portrait and landscape.
