# Platforms and widgetsets

A **widgetset** is the platform layer of CCL: it owns native windows and controls, input,
menus, dialogs, the clipboard and the canvas that custom controls paint on. A program picks
one when it starts; the forms and components do not change.

| Widgetset | Source | What it is for |
|---|---|---|
| Win32 | `src/widgetsets/win32/` | Native Windows controls. The reference for the widgetset contract. |
| GTK | `src/widgetsets/gtk/` | Linux desktops through GTK. |
| Qt | `src/widgetsets/qt/` | Qt, where a Qt installation is the better fit. |
| Skia | `src/widgetsets/skia/` | Every control painted by CCL through Skia: the same look on Windows, Linux, macOS and Android. See [The Skia widgetset](skia.markdown). |
| Terminal | `src/widgetsets/tui/` | The real controls in a modern terminal: 24-bit color, box drawing, the mouse, windows and menus, on Windows, Linux and macOS. See [The terminal widgetset](tui.markdown). |
| Text | `src/widgetsets/text.rs` | A character grid in a terminal as plain text: scripts, pipes and CI. |

`NoGui` (in `src/widgetset.rs`) is a headless widgetset that logs calls; the unit tests use it.

To add a platform, read [Writing a widgetset](widgetset-porting.html).

## What a widgetset can add for character grids

Four optional hooks let a widgetset that draws on a grid of characters (the terminal) make forms designed in pixels
work, and none changes the others:

| Hook | Meaning | Default |
|---|---|---|
| `Widgetset::cell_size()` | the cell in logical pixels; `App::cell_size`, `App::cells` and `App::cell_rect` convert | `None` (8 x 24 for the app) |
| `Widgetset::max_modal_size(&App)` | the largest a modal form may be; a larger one is cut to it and fitted with `cellfit::fit_form` | `None`: no limit |
| `Canvas::tint_cells(rect, color)` | a color behind what is drawn, text kept readable (a selection) | nothing (pixel canvases draw a frame) |
| `ccl::widgetset::set_shortcut_display(fn)` | how shortcuts the input cannot send are shown; `display_shortcut(text)` applies it | the shortcut as written |

A canvas that answers `character_cell()` also gets one-cell symbols for icons (`ImageList::cell_glyph`,
`comctrls::cell_icons::glyph`) in place of bitmaps. `App::widgetset_name()` returns the widgetset's `name()`. The
terminal widgetset guide, [Cell units](tui.markdown), [Icons on the terminal](tui.markdown) and
[Dialogs and modal fit](tui.markdown) describe each in use. The forge-core designer's `design_origin` now takes the
application's text metrics (`design_origin(app.metrics())`) rather than nothing, because the origin of the design
surface depends on the cell grid; code that calls it passes `app.metrics()`.

## Skia and Android

The Skia widgetset is what makes CCL apps run on a phone: it paints the controls itself, so there is nothing
native to port. A form built from layout containers (`Align`, stack and grid panels) fits any screen size and both
orientations. Start with [The Skia widgetset](skia.markdown), then [Android apps](android.markdown) for the templates, the
build script and the emulator.
