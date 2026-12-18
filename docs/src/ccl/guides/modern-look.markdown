# Modern look

Programs built with CCL use native controls, and they can look like
current Windows 11 programs too: a Mica or Acrylic backdrop behind the
window, a light or dark title bar, rounded corners, a frame in the user's
accent color, pages that fade or slide when they change, and a clear
focus ring for keyboard users. All of it is a property you set in the
Object Inspector. Nothing changes until you set one, and a program that
sets none carries none of the code.

The **Modern Look** page of the Component Gallery (**File > New >
Sample: Component Gallery**) lets you try every setting on a running
window.

## Window chrome

Select the form (click its caption bar, or pick it in the Structure view)
and set these in the Object Inspector:

| Property | Values | What it does |
|---|---|---|
| `Backdrop` | `bdNone`, `bdAuto`, `bdMica`, `bdMicaAlt`, `bdAcrylic` | The material behind the window. Mica is the desktop wallpaper, blurred and tinted, for main windows; Mica Alt is a stronger tint, for tabbed windows; Acrylic blurs what is behind the window, for tool windows and popups. |
| `TitleBarTheme` | `tbDefault`, `tbSystem`, `tbLight`, `tbDark` | A light or dark title bar and frame. `tbDefault` lets the program's style decide (dark with a dark style). `tbSystem` follows the desktop's light/dark setting, and switches while the program runs. |
| `Corners` | `wcDefault`, `wcRound`, `wcRoundSmall`, `wcSquare` | The window's corners. |
| `CaptionColor` | any color, `clDefault`, `clAccent` | The title bar's color. The caption text turns black or white, whichever reads better. |
| `BorderColor` | any color, `clDefault`, `clNone`, `clAccent` | The window's one-pixel border. `clNone` removes it. |

The designer shows the caption and border colors and the title bar
theme on the caption bar it draws above your form. A backdrop shows only
in the running program, so the caption bar names it ("Mica when run").

![The designer previews the caption color and names the backdrop](../images/modern-look-designer.png)

In code:

```rust
use ccl::forms::{Backdrop, TitleBarTheme, WindowCorners};

let f = form.form_mut();
f.set_backdrop(Backdrop::Mica);
f.set_title_bar_theme(TitleBarTheme::System);
f.set_corners(WindowCorners::Round);
f.set_border_color(Color::ACCENT);
```

and in the `.rfm` file:

```text
object MainForm: Form
  Backdrop = bdMica
  TitleBarTheme = tbSystem
  Corners = wcRound
  BorderColor = clAccent
end
```

### What shows the backdrop

With a backdrop, the form's background becomes the material. Controls
whose color comes from the form show it too: labels, panels, group
boxes, check boxes, radio buttons, buttons, and every control left at
`ParentColor = True` (the default for most of them). Text and drawn edges
are blended with the material, so they stay crisp.

Everything that holds something to read keeps a solid background: edits,
memos, lists, combo boxes, grids and trees, and any control or panel with
a `Color` of its own. Give a panel a color (`clWindow`, say) to make a
solid card on the material.

Set the form's own `Color` to keep a solid window with a Mica title bar:
the backdrop then shows only in the title bar.

The title bar theme also picks the material's tint: a dark title bar
gives dark Mica. Use a dark style with a dark title bar (or `tbDefault`,
which follows the style) so the text on the material stays readable.

Page transitions are skipped on a form with a backdrop (pages change at
once).

### Windows versions

- **Windows 11 22H2 and later**: everything.
- **Windows 11 21H2**: Mica and Mica Alt (Acrylic needs 22H2), corners and
  frame colors.
- **Windows 10**: `TitleBarTheme` works; the backdrop, corners and frame
  colors are ignored, and the form keeps its solid background.
- **High contrast** mode: no backdrop and no custom frame colors; the
  system's colors are used while it is on, and the settings come back
  when it is turned off.
- **Linux (GTK)**: `TitleBarTheme` asks for the theme's dark or light
  variant (for the whole program, as GTK has no per-window setting) unless
  the program has a style; `clAccent` is the theme's selection color.
  The other properties are kept and ignored.

## The accent color

`clAccent` is a color like `clWindow` or `clHighlight`: the user's
accent color (Settings > Personalization > Colors on Windows; the GTK
theme's selection color on Linux). Use it anywhere a color goes: a
shape's brush, a label's font, a caption or border color. It follows the
desktop while the program runs: change the accent in Windows and every
`clAccent` repaints. A style can set it (`clAccent = "#0067C0"` in a
`.ccls` file); in high contrast mode it is the system's selection color.

In code it is `Color::ACCENT`; `app.accent_color()` gives the desktop's
value.

## Transitions

Containers that show one page at a time can animate the change. Set
`Transition` and `TransitionDuration` (milliseconds, 200 when 0) on:

- `PageControl`, `CardPanel`, `Notebook`, `PageList` and the
  `NavigationPane`'s content: switching pages;
- `SplitView`: opening and closing the pane;
- `CategoryPanel`: expanding and collapsing;
- `DesktopAlert` and `PopupNotifier`: appearing and going away.

| `Transition` | Effect |
|---|---|
| `ttNone` | At once (the default; a page change costs nothing extra). |
| `ttFade` | The new page fades in over the old one. |
| `ttSlideLeft`, `ttSlideRight` | The new page comes in from the right (left), pushing the old one out. |
| `ttSlideUp`, `ttSlideDown` | The new page comes in from below (above). |
| `ttZoom` | The new page grows into place as it fades in. |

The pages are real windows, so CCL takes a picture of the old page, shows
the new one underneath, and animates the two pictures in a window above
them for the duration. The new page can be clicked at once. Transitions
need the `animation` feature (Final Forge adds it when a form uses one).
They are skipped when the user has turned animations off (Windows'
Settings > Accessibility > Visual effects > Animation effects), for a
container that is not on the screen, and in the designer.

```rust
use ccl::transition::Transition;

let pages = app.get_mut::<PageControl>(pc).unwrap();
pages.set_transition(Transition::Fade);
pages.set_transition_duration(150);
```

## Focus, hover and high contrast

The controls CCL draws itself (the toggle switch, tab bar, navigation
pane, button group and panel, color button, activity indicator, chart
tools, markup label links and others) share one look for their states:

- **Keyboard focus**: a two-pixel ring in the accent color, just outside
  the control. It shows only when the keyboard is in use (after Tab, the
  arrow keys or Alt), as in Windows itself; clicking a control with the
  mouse does not draw it.
- **Hover and pressed**: a short color fade (about a tenth of a second);
  none when animations are off.
- **Disabled**: gray text and glyphs, no hover.
- **High contrast**: only the system's high contrast colors, solid
  borders, no gradients or transparency.

## See also

- [Themes, styles and dark mode](styles.markdown)
- [Accessibility](accessibility.markdown)
- [High DPI and scaling](dpi.markdown)
