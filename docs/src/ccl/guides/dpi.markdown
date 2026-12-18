# High DPI and scaling

Programs built with CCL are sharp at every display scale (100 %, 150 %,
200 %...) and on mixed setups, such as a laptop at 150 % with a monitor at
100 %. You design at 100 %; CCL does the rest.

## How it works

- **Logical pixels.** Bounds, `BorderSpacing`, constraints and `.rfm`
  files use pixels at 96 PPI (100 %). Font sizes are in points.
- **Per monitor.** Each window is drawn at the DPI of the monitor it is on
  (Windows' *Per Monitor v2*, the default). A form designed at 96 PPI shows
  at 150 % on a 144 DPI monitor. When it is moved to a monitor with another
  scale, or a Remote Desktop session reconnects at another scale, it is laid
  out again at the new DPI: fonts, menus, icons and painted controls stay
  sharp, and anchors keep their proportions.
- **Linux (GTK).** GTK scales the window by the desktop's scale factor;
  the text scaling setting is in `app.text_scale_factor()`.

Nothing has to be turned on: every CCL program is DPI-aware.

## In the designer

The form designer works in logical pixels: what you see at 100 % is what
is saved. Final Forge always saves forms at 96 PPI, so a form looks the
same on every developer's machine whatever their display scale.

A Delphi form (`.dfm`) or an `.rfm` saved at another PPI carries
`PixelsPerInch`; it is scaled to 96 when it loads (unless it says
`Scaled = False`) and saved at 96. An `App::lean` program that loads such
designs at run time calls `ccl::dpi::scale_loaded_designs()` first.

## In code

| Call (Delphi name) | What it does |
|---|---|
| `app.form_ppi(form)` (`CurrentPPI`) | the DPI of the monitor the form is on |
| `app.on_before_monitor_dpi_changed(form, f)` (`OnBeforeMonitorDpiChanged`) | runs before a form is laid out at a new DPI |
| `app.on_after_monitor_dpi_changed(form, f)` (`OnAfterMonitorDpiChanged`) | runs after; `args.old_ppi`, `args.new_ppi` |
| `app.scale_for_ppi(form, ppi)` (`ScaleForPPI`) | scales a form's design to be bigger or smaller |
| `app.change_scale(control, m, d)` (`ChangeScale`) | scales a control and its children by `m / d` |
| `ccl::dpi::set_dpi_awareness(..)` | `PerMonitor` (default), `System` or `Unaware` (blurry, stretched by Windows); call it before the widgetset is made |

```rust
app.on_after_monitor_dpi_changed(form, |app, form, args| {
    // Reload a bitmap made for the old scale, for example.
    let big = args.new_ppi >= 144;
    // ...
});
```

## Custom painting

Paint in logical pixels as usual: the canvas maps them to the device. When
you need the real resolution (to choose an image size, or a 1-device-pixel
line), ask the canvas: `canvas.pixels_per_inch()`. Image lists and glyphs
are scaled for you; give them a larger source image to stay crisp at
200 %.

## Checking a form

Change the display scale (Windows: **Settings > System > Display >
Scale**) while your program runs: it relays itself out at once. Drag it
between monitors with different scales. Text that is clipped usually means
a control with a fixed width; use `AutoSize`, anchors or `Align` instead.

In the designer, **View > Tool Windows > Form Preview** shows the form at 100 %, 150 %
and 200 % side by side and points out captions that no longer fit (see
[The form designer](form-designer.markdown#previewing-other-dpis-themes-and-sizes)).
