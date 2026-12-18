# Modern controls

The **Modern** page of the Tool Palette has the controls people know from
web and mobile apps: chips, badges, avatars, a star rating, a stepper, a
breadcrumb, skeleton placeholders, an empty state and a command palette.
CCL draws them itself (antialiased, in the style's colors, light, dark
and high contrast), they take the keyboard focus with the same focus ring
as the other drawn controls, screen readers hear their names, roles and
values, and they are saved in the `.rfm` like any other component.

Each one is a cargo feature, so a program carries only the ones its forms
use: Final Forge adds the feature when you drop the control on a form
(`ext-modern` turns on all of them).

| Control | Feature | What it is |
|---|---|---|
| `Chip`, `ChipGroup` | `chip` | Tags, filter chips, removable chips |
| `Badge` | `badge` | A count or dot on another control's corner |
| `Avatar`, `AvatarGroup` | `avatar` | A person as a picture or initials |
| `Rating` | `rating` | Stars, with half steps |
| `Stepper` | `stepper` | The steps of a process |
| `Breadcrumb` | `breadcrumb` | The path to the current place |
| `Skeleton`, `SkeletonPanel` | `skeleton` | Placeholders while content loads |
| `EmptyState` | `empty-state` | What an empty list or page shows |
| `CommandPalette` | `command-palette` | Ctrl+Shift+P over the form's commands |

The **Modern Controls** page of the Component Gallery (**File > New >
Sample: Component Gallery**) has all of them at work.

## Chips

A `Chip` is a compact tag: a `Caption`, an optional `IconName`, and
optionally a close button (`Closable`) and a check mark (`Selectable`,
`Checked`: a filter chip). `Variant` is `cvFilled` or `cvOutlined`; the
accent color tints a checked chip, or set `Color`. Space or Enter clicks
or toggles it, Delete or Backspace closes a closable one. `OnClose` may
set `allow` to `False` to keep the chip.

A `ChipGroup` holds its chips in `Items` (Caption, Checked, Closable,
Enabled, Hint, IconName, Tag) and wraps them into rows at its width
(`AutoSize` fits its height). `SelectionMode` is `csmNone`, `csmSingle`
or `csmMulti`. The arrow keys, Home and End move the focus from chip to
chip, Space checks, Delete removes. Events: `OnItemClick`, `OnItemClose`,
`OnSelectionChange`. A `ListBinding` can fill a chip group from a list,
as it fills a list box.

## Badges

A `Badge` shows `Count` (capped at `MaxCount`: `99+`), a `Dot`, or its
own `Text`. Set `Attached` to another control and it sits on that
control's `Corner` (`bcTopRight` by default, moved by `OffsetX` and
`OffsetY`) and follows it when it moves or resizes. With nothing to show
(a count of 0 and no `ShowZero`) it disappears. A screen reader hears
"3 notifications", or your noun: set `Caption` to `unread messages`.

## Avatars

An `Avatar` shows a person: the `Picture` cropped to a circle or rounded
square (`Shape`), or the initials of `Caption` ("Ada Lovelace" gives AL)
on a color picked from the name, the same every time and readable with
white text. `Status` adds a presence dot (online, away, busy, offline).
An `AvatarGroup` stacks the people in `Items` with an `Overlap`, and past
`MaxVisible` a "+N" bubble counts the rest.

## Rating

`Rating` is a row of stars: `Value` from 0 to `MaxValue`, in half steps
with `AllowHalf`. The stars under the mouse light up before you click;
clicking the current value clears it (`AllowClear`). The arrow keys step,
Home and End go to the ends, the digit keys set a number of stars.
`ReadOnly` shows a rating without taking input. A screen reader hears a
slider: "3.5 of 5 stars".

## Stepper

A `Stepper` shows the `Steps` of a process (Caption, Description, State)
in a row or a column (`Orientation`). Steps before `CurrentStep` are done
(a check mark), a step whose `State` is `ssError` shows "!", the current
one has an accent ring. `Clickable` lets the user go back to done steps
(`scDone`) or to any step (`scAny`); `OnStepClick` can refuse. The arrow
keys move between the steps, Enter or Space chooses one.

Set `Wizard` to a `Wizard` and the stepper follows it: with no `Steps`
of its own it shows the wizard's pages, the current step is the active
page, and clicking a step moves the wizard there.

## Breadcrumb

A `Breadcrumb` shows `Items` as links separated by chevrons, the last one
(the current place) in bold. `Path` is the same trail as one string,
split at `PathDelimiter` (`/`), so a `Binding` can tie it to a view
model's path property. When the trail is too wide the middle folds into
"…", which opens a menu of the hidden places. `OnItemClick` tells which
item was chosen; with `AutoNavigate` the trail is cut back to it and
`OnChange` fires.

## Skeletons

A `Skeleton` is a placeholder shape (`Shape`: text lines, a box, a
rounded box or a circle) with a soft shimmer sweeping across it. A
`SkeletonPanel` does it for a whole panel: while `Loading` is `True` its
controls are hidden and it draws a skeleton of each one in its place
(bars for labels and edits, lines for memos, circles for avatars, boxes
for the rest). Set `Loading` back to `False` when the data has arrived;
controls you had hidden yourself stay hidden.

The shimmer stops when Windows' animations are off (reduced motion) and
in high contrast, and a skeleton that is not on screen costs nothing: it
asks for frames only while it is visible.

## Empty state

An `EmptyState` fills a list or a page that has nothing to show yet: an
icon (`IconName`, or a `Picture`), a `Title`, a line of `Text` (wrapped)
and, when `ActionCaption` is set, an accent button that fires
`OnAction` (or runs the control's `Action`). It lays itself out centered
and drops the icon when it is short.

## Command palette

Drop a `CommandPalette` on a form and Ctrl+Shift+P (`ShortCut`) opens a
search box over the form, like the one in VS Code. It lists every action
of the form's action lists (`IncludeActions`), every item of its main
menu as "File > Open" (`IncludeMenu`), and your own `Items` (Caption,
Category, ShortCutText, Hint, IconName, Tag). Typing filters as you go:
the matching is fuzzy, by the same matcher as the code editor's
completion, and the matched letters are highlighted.

The arrow keys, Page Up and Page Down move the selection, Enter runs it,
Esc closes the palette. Running an entry closes the palette, then
executes the action (disabled actions show grayed), clicks the menu item,
or fires `OnExecute` with the item's index, tag and caption. With an
empty search the last `RecentCount` commands come first; `recent()` and
`set_recent()` let a program keep them between runs.

```rust
let pal = app.find_component(form, "CommandPalette1").unwrap();
app.with_taken_as::<ccl::cmdpalette::CommandPalette, _>(pal, |app, p| p.show(app));
```

A component of your own can react to a key before the focused control
does with `ccl::appevents::add_short_cut_hook`, which is how the palette
listens for its shortcut.

## Icons

The empty state, the chips and the command palette draw icons by name
through `ccl::iconhook`. With the `icons` feature the bundled Lucide
icons the program registered draw them; otherwise CCL has a few simple
shapes built in (`inbox`,
`search`, `folder`, `document`, `command`, `star`, `check`, `close`,
`info`, `warning`, `user`, `image`, `play`); an icon set installs a
provider with `ccl::iconhook::set_icon_provider` and every control that
names an icon shows that set's icon instead.
