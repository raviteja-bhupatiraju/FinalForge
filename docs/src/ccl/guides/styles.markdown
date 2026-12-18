# Themes, styles and dark mode

Final Forge has a light and a dark theme, and the programs you build with
it can have styles of their own: Windows 11 or GNOME (Adwaita) colors,
light or dark, or a style that follows the user's desktop. Programs that
use no style are as small as before; the bundled styles are an opt-in
cargo feature (`styles-bundled`).

## The IDE's theme

Choose **View > Theme**:

- **Light**: the platform's colors.
- **Dark**: Windows 11's dark colors on Windows, Adwaita Dark on Linux.
  Title bars, menus, scroll bars, the code editor (VS Code's Dark+
  colors), the terminal, the debugger's line colors, the start page and
  every tool window turn dark.
- **Follow System**: light or dark with the desktop, and it switches when
  you change the desktop's setting.

![Final Forge in the dark theme](../images/ide-dark.png)

The choice is kept in your settings. The command palette (**Ctrl+Shift+P**)
lists the three commands as *View: Theme: Light*, *Dark* and *Follow
System*. To try a theme for one run, start Final Forge with
`FINAL_FORGE_THEME=dark` (or `light`, `system`).

With Windows' **high contrast** mode on, Final Forge and every CCL program
use the high contrast colors, whatever the theme. They switch back when
high contrast is turned off.

**Tools > Options > Editor > Dark colors** still gives a dark editor in the
light theme.

## Your program's style

The form you design keeps your program's look, not the IDE's: in the dark
IDE, a form without a style still shows light, as it will run.

Choose **Project > Application Style...** and pick one of these:

- **None**: the platform's colors. This is the default, and the program
  carries no style code.
- **System**: light or dark with the desktop.
- **Windows11 Light**, **Windows11 Dark**, **Adwaita Light** or **Adwaita
  Dark**.

![The Component Gallery in the Windows11 Light style](../images/gallery-light.png)

![The same program in the Windows11 Dark style](../images/gallery-dark.png)

Final Forge writes the choice into `src/main.rs`, between its markers,
right after the application is made. It also adds the `styles-bundled`
feature to the `ccl` dependency in `Cargo.toml`:

```rust
let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));
// rust-studio: style
ccl::styles::bundled::register_all();
app.set_style("Windows11 Dark");
// rust-studio: end of style
```

The designer shows the form in that style at once. Choosing **None**
removes both the block and the feature.

For a style of your own, use **Tools > Style Designer...**. Its **Use in
Project** command saves the style in the project's `styles` folder and makes
the block compile it in (see [The Style Designer](style-designer.markdown)).

## Styles in code

A style is a palette for every `clXxx` system color (`clBtnFace`,
`clWindow`, `clHighlight`, `clMenuBar`...). It can also hold system
metrics, colors with names of its own (`Accent`, `Git.Added`), and
palettes for single classes (a darker `StatusBar`). Controls that paint
with system colors follow the active style. Colors you set as RGB stay
as they are.

```rust
use ccl::styles::{Style, StyleManager};

ccl::styles::bundled::register_all();           // with feature styles-bundled
app.set_style("Adwaita Dark");                  // every form repaints
app.set_style(ccl::styles::SYSTEM);             // follow the desktop
app.set_style(ccl::styles::NATIVE);             // the platform's colors

app.on_style_changed(|app, args| {
    // args.name, args.effective ("Windows11 Dark", "High Contrast"),
    // args.dark, args.high_contrast
});
let accent = StyleManager::named_color("Accent", Color::HIGHLIGHT);
```

### Style files (`.ccls`)

A style is a TOML file. A JSON file with the same tables works too.

```toml
name = "My Dark"
dark = true                    # dark title bars and native controls

[colors]
clBtnFace = "#202020"          # #RRGGBB, #RGB, rgb(r, g, b), clRed, $00BBGGRR
clWindow = "#1C1C1C"
clWindowText = "#F0F0F0"
clForm = "clBtnFace"           # another color of the style

[metrics]
smScrollBarWidth = 12

[named]
Accent = "#4CC2FF"

[class.StatusBar]              # controls of one class
clBtnFace = "#1A1A1A"
```

To use one, call `StyleManager::register_style_file("my-dark.ccls")`, or
use `Style::parse(include_str!("my-dark.ccls"))` and then
`app.register_style(..)`. Colors a style leaves out keep the platform's
colors. The bundled styles in CCL's `src/styles/bundled` folder are good
starting points.

### Styling single controls

Every control has two more properties in the Object Inspector:

- **StyleName**: the style this control, and every control inside it,
  paints with. `Native` gives the platform's colors. Leave it empty to
  use the application's style.
- **StyleElements**: the parts the style paints. `seClient` is the
  background, `seFont` the text and `seBorder` the edges and 3D shadows.
  Remove `seClient`, for example, to keep a control's background light
  inside a dark program.

A form that sets either property builds with CCL's `per-control-styles`
feature, which Final Forge adds for you.

### Custom painting

Paint with system colors (`Color::BTN_FACE`, `Color::WINDOW_TEXT`...)
and your control follows every style. For colors of your own:

- `ccl::styles::pick(light, dark)` chooses one of two colors.
- `ccl::styles::adapt(color)` mirrors a light-theme color's lightness in
  a dark palette.
- `ccl::styles::is_dark()` tells whether the palette is dark.
- `ccl::styles::adapt_image(&glyph)` lightens a glyph's black strokes.

## The desktop's settings

CCL reads these desktop settings, and **OnSettingChange** fires when one
changes. Its `section` is `Theme`, `HighContrast`, `Accent`,
`WheelScrollLines`...

| Call | What |
|---|---|
| `app.dark_mode()` | the desktop uses a dark theme |
| `app.high_contrast()` | high contrast mode is on |
| `app.accent_color()` | the accent color (Windows) |
| `ccl::utils::reduced_motion()` | animations are turned off (`Animator` obeys it) |
| `app.caret_blink_time()`, `app.double_click_time()`, `app.wheel_scroll_lines()` | input settings |
| `app.text_scale_factor()` | Windows' *Make text bigger* or GTK's text scaling (1.0 to 2.25) |

## How it looks on each platform

**Windows.** A dark style turns on:

- dark title bars;
- the dark Explorer and file dialog looks for buttons, check boxes, edits,
  combo boxes, list boxes and scroll bars;
- dark menus, on Windows 10 1903 and later.

The first `set_style` call turns on the themed (version 6) common
controls. Call it before the first form is shown, so that the native
controls are themed from the start.

**Linux.** A dark style asks GTK for the theme's dark variant
(`gtk-application-prefer-dark-theme`) and colors the native widgets from
the style.
