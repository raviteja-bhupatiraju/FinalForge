# Icons

CCL comes with an icon set: the 1,900 [Lucide](https://lucide.dev) icons
(ISC license). Any button, menu item, tool button, tab, navigation pane
page or image list item can show one by name. Icons are vectors, so they
are sharp at every size and on every monitor (100 %, 150 %, 200 % and
beyond, when a window moves between monitors too), and they are drawn in
the colors of the current style: dark text on a light style, light text
on a dark one, the system colors in high contrast, gray when the control
is disabled.

![The Icon Picker searching for arrow: 1,902 icons in all, the Recently used row, the grid of matches, the selected icon at 16 to 48 pixels on light and dark backgrounds with its keywords, the Color box and the Property value](../images/icon-picker.png)

## Picking an icon

Select a control and click the **...** button of its `IconName`
property. The Icon Picker opens:

- **Search** by name or keyword. Every word must match: `arrow left`
  finds `arrow-left`, `arrow-big-left`, `circle-arrow-left`...; keywords
  find icons whose names do not say it (`delete` finds `trash`, `money`
  finds `banknote`). Old Lucide names still work (`alert-circle` is
  `circle-alert` now).
- Move through the grid with the arrow keys, **Home**, **End**, **Page
  Up** and **Page Down**; **Enter** or a double click takes the icon.
- The preview shows the icon at 16, 20, 24, 32 and 48 pixels, on a light
  and on a dark background.
- **Color** picks the icon's color: *Text color* (the default: it
  follows the control and the style), *Accent* (the desktop's accent
  color) or a fixed color.
- **Recently used** keeps the last icons you picked, in every project.
- **No Icon** clears the property.

The value is the icon's name, with the color after a bar when it is not
the text color:

| `IconName` | Means |
|---|---|
| `save` | The `save` icon in the control's text color. |
| `lucide:save` | The same, with the icon set named. |
| `heart\|clRed` | Red. |
| `bell\|clAccent` | In the desktop's accent color (it follows the user's choice). |
| `star\|#F5A623` | An RGB color. |

You can also type the value straight into the Object Inspector.

## Where icons go

| Control | Property | Notes |
|---|---|---|
| `Button`, `BitBtn`, `SpeedButton` | `IconName` | Beside the caption, laid out by `Layout`/`ImageAlignment`. `Images`/`ImageIndex` win when both are set. |
| `MenuItem` | `IconName` | When `ImageIndex` is -1. Native menus get the icon rendered for the menu's DPI. |
| `ToolButton` | `IconName` | When `ImageIndex` is -1 (or the tool bar has no `Images`). |
| `TabSheet` | `IconName` | On the page control's tab. |
| `NavPanePage`, `Page`, `Card` | `IconName` | On the navigation pane's buttons, in the button's text color (white on the selected button in high contrast). |
| `KpiCard` | `IconName` | The card's badge. |
| `ImageList` | `Icons` | Double-click the image list, then **Add Icon...**. Anything that draws from the list (tree and list views, combo boxes, button groups, tabs) gets the icon. |

An image list keeps its icons by name (`Icons`) as well as their
pictures, so a program built without the icon set still shows them (at
their designed size).

## In code

```rust
use ccl::icons;

speed_button.set_icon_name("save");
menu_item.set_icon_name("scissors");
image_list.add_icon_name("folder-open");
image_list.add_icon_name("heart|clRed");

// Custom drawing (an OnPaint handler, a control of your own): `r` is in
// logical pixels; the icon is rendered for the canvas' DPI.
icons::draw(canvas, r, &icons::lucide::BELL, Color::ACCENT, true);
icons::draw_named(canvas, r, "bell", Color::DEFAULT, enabled);

// An `Image` that stays a vector: any control that draws images draws
// it sharp at the monitor's DPI and in the style's colors.
let img = icons::icon_image(&icons::lucide::ROCKET, 16, Color::DEFAULT);

// The SVG, for a file or a web page.
std::fs::write("rocket.svg", icons::lucide::ROCKET.to_svg(24, Color::BLACK))?;
```

## What it costs

The icons are behind the `icons` feature, which Final Forge turns on
when a form uses one. Each icon is its own piece of data (about 150 bytes
on average), and a program carries only the icons it names: Final Forge
writes one line into `main.rs` listing them,

```rust
ccl::icons::use_icons(&[&ccl::icons::lucide::SAVE, &ccl::icons::lucide::SCISSORS]);
```

and keeps it up to date as you add and remove icons. The renderer itself
(the SVG path parser, strokes, antialiasing, a cache of the sizes drawn
and the code that re-renders icon pictures for the monitor's DPI) needs
no library: it does not use the SVG library that SVG pictures need.

Measured on release builds (fat LTO, stripped) of a one-form program
with a speed button, Windows x64:

| Program | Size | Difference |
|---|---|---|
| Without the `icons` feature | 4,122,624 bytes | |
| With `icons`, no icon named | 4,180,992 bytes | +57 KB (the renderer) |
| One icon (`save`) | 4,182,016 bytes | +1.0 KB |
| Two icons | 4,182,528 bytes | +0.5 KB more |
| Every icon (`register_all`) | 4,595,712 bytes | +405 KB more |

The icon picker's keyword catalog (another 120 KB) is only linked by
programs that search the set (`ccl::icons::search`), as Final Forge does.

Call `ccl::icons::register_all()` when a program must find any icon by
a name only known at run time (a plug-in, a user's choice); Final Forge
does, for its Icon Picker.

## License

The Lucide icons are licensed under the ISC license; some are derived
from Feather (MIT license). The license text is in
`assets/icons/lucide/LICENSE` of CCL's sources: ship it with programs
that use the icons, as you would any third-party license (an About box
or a licenses file).
