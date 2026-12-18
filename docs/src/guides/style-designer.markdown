# The Style Designer

**Tools > Style Designer...** makes and edits CCL styles, much as Delphi's
VCL Style Designer does for VCL styles. A CCL style is a palette rather
than a set of bitmaps. It has a color for every system color (`clWindow`,
`clBtnFace`, `clHighlight`...), named colors (`Accent`, `Link`,
`HoverBackground`, `Error`...), a few system metrics, design values
(`CornerRadius`, `FontName`...) and, if you want them, palettes for single
control classes. The designer saves it as a `.ccls` file (see
[Style files](styles.markdown#style-files-ccls)).

![The Style Designer: colors by group on the left, the selected color's editor below them, the live preview on the right](../images/style-designer.png)

## Starting a style

The designer opens on the open project's application style. If the project
has its own style file, it opens that file. If the project uses a bundled
style, it opens a copy of it. With no project open, it opens a copy of the
IDE's style. To start from something else, pick it in **Start from...**:

- the bundled styles (`Windows11 Light`/`Dark`, `Adwaita Light`/`Dark`) and
  the style the IDE uses now (you get a copy)
- **New light style** or **New dark style**: a whole palette made from an
  accent color (see below)

**Open...** reads a `.ccls` file (TOML or JSON). **Import...** takes only
the colors of another style file and keeps this style's name and design
values. Starting over, opening and importing are each one undo step, so
**Undo** gets your work back.

## Editing colors

The **Colors** page lists every color of the style by group: *Window*,
*Text*, *Accent*, *Controls*, *Selection*, *Borders*, *Hover and pressed*,
*Disabled*, *Title bar* and *Status*. Each row shows a swatch, the hex value
and, if the color belongs to a text/background pair with too little
contrast, a warning sign. A swatch with a slash means the style does not set
that color, so the platform's color (or a derived one) is used. The row
says `default`.

Select a row and edit it below the list:

- type a value in **Hex** (`#RRGGBB`, `#RGB` or `rgb(r, g, b)`); the preview
  updates as you type, and the whole value is one undo step
- **Pick...** opens the color dialog
- **Reset** (or **Delete** in the list) leaves the color to the platform

Under the editor, every contrast pair that uses the color is listed with
its ratio, for example *Selected text: 5.12:1 (AA)*.

Keyboard: the arrow keys, **Page Up**/**Page Down**, **Home** and **End**
move through the colors. **Enter** jumps to the hex box, and **Enter**
there goes back to the list. **Ctrl+Z**, **Ctrl+Y** (or **Ctrl+Shift+Z**)
and **Ctrl+S** undo, redo and save. Every label has an access key
(**Alt+H** for Hex, **Alt+N** for Name...).

## Contrast

The **Style and Contrast** page measures the pairs a style must keep
readable, using the WCAG 2 contrast ratio. Text needs 4.5:1 and large text
or interface parts 3:1. The pairs are window, button, form, menu, hint and
title bar text; selected text; the highlighted menu item; links and
hot-tracked items; text on the accent; the accent on the window (focus
rings, toggles); and disabled text. A badge says *AAA*, *AA*, *OK* or
*Low*, and the status line counts the low ones.

![The Style and Contrast page: name, kind, the accent helper and the contrast report](../images/style-designer-contrast.png)

## Deriving a palette from an accent color

Type an accent color, choose **Light** or **Dark** and press **Derive**.
This makes every color from that accent:

- neutral surfaces with a trace of its hue
- text, borders, hover and pressed backgrounds
- the selection, links and the system accent in shades of it, darkened or
  lightened until every contrast pair passes
- `Error`, `Warning` and `Success` colors that suit the kind

The style keeps its name, metrics and design values. **Make Dark Variant**
(or **Make Light Variant**) turns the style into its counterpart, made from
the same accent.

The same helpers are in CCL for programs with their own theme editors:
`ccl::styles::design::{derive_from_accent, counterpart, check_contrast,
contrast_ratio, ensure_contrast}`.

## Metrics and design values

The **Metrics** page sets:

- **Design values**: corner radius, focus ring width, padding, control
  height, font face and font size (`[design]` in the file). Owner-drawn
  controls and programs read them with
  `StyleManager::design_value("CornerRadius")` / `design_int`.
- **System metrics**: border width, scroll bar width and height, title bar
  and menu height (`[metrics]`). Leave a box empty to keep the platform's
  value.

## The preview

The preview paints real CCL controls with the style as you edit:

- buttons (default, hover, pressed, disabled)
- an edit with the focus ring and a combo box
- check boxes, radio buttons and toggle switches
- a list, a tree, tabs and a grid
- a group box with a progress bar and a track bar
- a title bar, a menu bar with an open menu, a hint and a link

**Light** and **Dark** switch the preview. If the style is light, *Dark*
shows the dark counterpart derived from it, and the other way round. A note
says when that happens. **100%**, **150%** and **200%** show it at those
scales.

![The preview at 200%, dark](../images/style-preview-200.png)

The controls live in a headless application of their own, so the preview
never touches the IDE's windows.

## Saving, exporting and using a style

- **Save** / **Save As...** write the `.ccls` file (or JSON for a `.json`
  name).
- **Export...** writes a copy as `.ccls`, JSON or Rust code. The Rust code
  is a function that returns the style (`Style::parse` of its text), for
  programs that keep their styles in code.
- **Use in Project** writes the style to the project's
  `styles/<name>.ccls`, makes it the application style and closes the
  designer. `src/main.rs`'s style block then compiles the file in and sets
  it:

  ```rust
  // rust-studio: style
  ccl::styles::StyleManager::register_style(ccl::styles::Style::from_bytes(include_bytes!("../styles/ocean.ccls")).expect("styles/ocean.ccls"));
  app.set_style("Ocean");
  // rust-studio: end of style
  ```

  The form designer paints the project's forms in the style straight away.
  **Project > Application Style...** switches back to a bundled style.

![The Style Designer in the dark theme](../images/style-designer-dark.png)
