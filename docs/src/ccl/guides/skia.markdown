# The Skia widgetset

The Skia widgetset paints **every control itself**, with Skia, and takes only a window and input from the
platform. A form looks the same on Windows, Linux, macOS and Android, which is why it is the widgetset for
Android and for programs that must look alike everywhere (the way Flutter apps do).

| | Win32, GTK, Qt | Skia |
|---|---|---|
| Buttons, edits, list boxes | native widgets | painted by CCL's own `paint` methods |
| Look | the platform's | the same everywhere; follows [styles](styles.markdown) and dark mode |
| Windows | one per form | one per form on a desktop; one surface on a phone |
| Menus, message boxes | native | drawn by the widgetset (touch-sized on a phone) |
| Text | the platform's shaper | Skia, with font fallback for other scripts |

## Using it

Enable the Cargo feature and make the widgetset yourself, or let `default_widgetset` pick it:

```toml
ccl = { path = "...", default-features = false, features = ["layout-core", "skia"] }
```

```rust
use ccl::widgetsets::skia::SkiaWidgetset;
let mut app = App::new(Box::new(SkiaWidgetset::new()?));   // a window per form (desktop)
```

* `--widgetset=skia` (or `CCL_WIDGETSET=skia`) selects it in programs that use `default_widgetset`;
  the feature `prefer-skia` makes it the default.
* On Android there is no `main`: the activity calls your `android_main`, and you pass its `AndroidApp`
  to `SkiaWidgetset::new(app)` (see [Android apps](android.markdown)).
* `SkiaWidgetset::headless(width, height, scale, multi_window)` has no screen: frames stay in memory and a
  `HeadlessHandle` feeds taps, keys and resizes and reads pixels or a PNG. The widgetset's own tests use it, and so
  can yours. `SkiaWidgetset::scripted(...)` runs a command list (`tap X Y`, `click NAME`, `type TEXT`,
  `key KEY`, `resize W H`, `shot FILE.png`, `quit`), like the text widgetset.

Try it: `cargo run --example skia_demo --features skia` (a window), or
`cargo run --example skia_demo --features skia -- --shot out.png --size 891x411 --scale 2.625`
(one frame as a PNG, no window).

## Units, density and fonts

Coordinates are logical pixels. On a desktop one is 1/96 inch (scaled by the monitor's scale factor); on Android
one is a **dp** (1/160 inch). The canvas multiplies by the device scale once, so a form laid out for 360 x 640
logical pixels is 360 x 640 on a 2.625-density phone and on a desktop window alike. A font of size 0 is 12 pixels
on a desktop and 16 dp on a phone; sized fonts are points (at 96 PPI), as everywhere else in CCL.
`SkiaConfig` (`set_config`) changes the default size, the device scale (also `CCL_SKIA_SCALE`) and the text scale.

Text is measured and drawn with the same Skia fonts, so layout agrees with painting. The usual names (`Tahoma`,
`Segoe UI`, `Courier New`...) fall back to the platform's sans, monospace and serif families; a character a font
lacks (CJK, symbols, emoji) is drawn from a fallback font. Complex scripts that need shaping (Arabic joining,
Indic) are not shaped yet.

## Look

Everything is painted by CCL, so the controls can look like the platform's app: with a style that says `[design]`
`Look = "material"` (the bundled *Material Light* / *Material Dark*, installed by `ccl::material::install`) the classic
controls (`Button`, `Edit`, `CheckBox`, `ListBox`, `TreeView`, `StringGrid`, `PageControl`, `ProgressBar`, ...) draw in
the Material 3 look, with 48 dp targets and rows on a touch host (`tokens::set_touch`, set by this widgetset when the
host has no multiple windows). See "Look" in the [Material guide](material.markdown). Without that style, or with
`set_chrome(false)`, they keep the Windows-like look.

## Windows and forms

* **Desktop** (`multi_window`): every top-level form is a window; the form's `Left`, `Top`, `Width`, `Height`,
  `BorderStyle`, `FormStyle` and `WindowState` are applied to it, and the user's move, resize, maximize and close
  come back as events. A form with a main menu gets a menu bar above its client area.
* **Phone** (single surface): the first form fills the screen inside the system bars (status bar, navigation bar,
  cutouts, the soft keyboard); its size follows rotation and split-screen, so containers, `Align` and `Anchors` lay
  it out again. Any later form (a dialog, a modal form) floats centered over a dimmed screen at its own size.
  The Back button closes a floating form or message box before it leaves the app.

## Input

| Platform event | Reaches the form as |
|---|---|
| mouse, pen | `MouseMove`, `MouseDown`, `MouseUp`, double click, wheel |
| tap | a left click (the finger first moves the hover, then presses) |
| drag on a scrolling control (list, memo, grid, tree, scroll box, code editor...) | wheel scrolling that follows the finger, then a fling; the press is held back, so a scroll selects nothing |
| drag on anything else (scroll bar, slider, splitter) | ordinary mouse moves |
| long press | a right click (context menu); on an edit, the word is selected and the Cut / Copy / Paste bar comes up |
| double tap | a double click (an edit selects the word and shows the bar) |
| keys, hardware keyboard | `KeyDown`, `KeyUp` and `KeyPress` like any widgetset |
| soft keyboard | shown when a text control gets the focus after the user's first touch |

A control that scrolls itself must scroll on `MouseWheel` when `Widgetset::native_controls()` is false (the Skia
widgetset says so): `ListBox` does. Others that leave the wheel to a native widget need the same check.

## Touch and text input

The touch rules are Android's `ViewConfiguration`, in dp: a touch slop of 8 dp (inside it a finger is still a tap), a
press shows after 100 ms (a press on something that scrolls is held back until then), a long press is 400 ms, a
double tap is two taps within 300 ms and 48 dp, a fling needs 50 dp/s and is limited to 8000 dp/s. They live in
`widgetsets::skia::touch` as plain functions (with the velocity tracker, the fling curve and the ripple geometry), so
they are unit tested without a device.

* **Scrolling follows the finger** one wheel step at a time (a line is a third of a notch, so lists, scroll boxes, trees
  and grids move by lines and `ScrollBox` by its increment; code editors and memos by three lines). A release at
  50 dp/s or more **flings** with the curve of Android's `OverScroller` (friction 0.015, the velocity of the last
  100 ms); touching the screen stops it and is not a tap.
* **The ends stretch** (not seen on the emulator, only unit tested) when the finger pulls past them (or a fling arrives) and spring back, drawn by the widgetset over
  the control. It notices the end by comparing the control's pixels before and after a scroll step, so it works for
  every control that scrolls on `MouseWheel`.
* **Scroll indicators** (a thin thumb on the right, shown while the control moves and then faded) are drawn for
  `ScrollBox`, `ListBox` and `TreeView`, the controls that can tell their position.
* **Ripples**: a press on a button, check box, radio button, switch, chip, list tile or FAB spreads a circle from the
  finger, clipped to the control (rounded for the Material classes), black on light and white on dark surfaces, and
  fades when the finger lifts (a ripple that is still going when a modal dialog opens is ended first, so none stays on the
  screen under it; seen on the emulator). A long press adds a stronger pulse and a haptic tick.
* **A finger that slides off a button cancels the click**, and a second finger is ignored (two-finger scroll and pinch
  do nothing).
* **Frames**: while anything above moves the widgetset asks for a frame every 16 ms; idle, it sleeps (the host waits
  for the next event or timer).
* **Text selection**: tap places the caret, a drag selects, a double tap or a long press selects the word and shows a
  Cut / Copy / Paste / Select all bar over the field with a teardrop handle at each end of the selection; dragging a
  handle moves that end (seen on the emulator: the bar sits above the field, the 22 dp teardrops hang under the ends
  of the selection, a drag extends or shrinks it; in a field inside a scroll box the long press first lets the press
  go down). `Edit` has this; `Memo` places the caret by touch, selects by dragging, scrolls and shows the
  selection, but has no handles or bar.
* **The keyboard** appears for `Edit`, `Memo`, `ComboBox` (edit styles) and the search, number and code controls, with
  the input type the control asks for (password, number, decimal, e-mail, URL, phone) and Go / Search / Done as the
  action key; the action key sends Enter and hides the keyboard, a tap on a control that takes no text hides it too.
  The focused field is scrolled into view above the keyboard when it is inside a `ScrollBox`.

### The input method (Android)

A `NativeActivity` has no `InputConnection`, so the keyboard can only send key events. CCL ships a small Java half
(`src/widgetsets/skia/android_host/CclInput.java`, built into `ccl-host.dex` next to it) that owns an invisible view with
a real `InputConnection`: the keyboard edits a mirror of the focused field and CCL turns every change into key presses on
the control (composition, autocorrect, suggestions, swipe typing, accents, emoji and CJK arrive as the difference
between two texts). The control's own text goes back to the keyboard when the program changes it.

What an Android project needs: `android/ccl-host.dex` and a manifest with `android:hasCode="true"` and
`android:name="dev.finalforge.ccl.CclActivity"` (the templates and the samples have both), and the build script copies the
dex into the APK as `classes.dex`. No Java compiler is needed to build an app; only to rebuild the dex after changing the
Java files: `src/widgetsets/skia/android_host/build-dex.ps1` (JDK 17+, `javac`, and `d8` from the build tools). An APK
without the dex still runs; the log says `input method bridge off` and the keyboard sends plain key events.

## Clipboard

Text copy and paste use the **system clipboard**: `arboard` on the desktop, `ClipboardManager` through JNI on Android
(so text copied in another app pastes into a CCL edit and the other way round). Other formats stay inside the program.

## What is not there

* File and folder dialogs exist on Android only (the system document picker, see the Android guide); the desktop
  answers `None`: use the platform's own. `color_dialog` is a Material swatch grid on both.
* Input-method composition needs the Java helper on Android (see *Touch and text input*); without it the soft keyboard
  sends plain key events (letters, backspace and enter work; autocorrect, swipe typing, accents and CJK do not).
* No GPU path: Skia rasterizes on the CPU and only the damaged rectangle of the frame is copied to the window. It is plenty for forms and lists (the gallery scrolls at the display's refresh rate on the emulator: about 4 ms painting and 16 ms for the buffer swap a frame); a GPU path (`gl` feature, an EGL surface) was judged not worth its cost here;
  it is not meant for 3D or full-screen video.
* No tray icons, taskbar progress, drag images, and no accessibility bridge (the AccessKit tree of `access::tree` is not handed to TalkBack: `accesskit_android` is not wired yet).
* Linux and macOS use the same winit and Skia code as Windows but have not been run: the Linux build needs a
  Skia binary for your target and the usual X11 or Wayland libraries.

## Building notes

Skia comes from `skia-safe` with prebuilt binaries, which Cargo downloads on the first build (a few minutes and
tens of megabytes per target). On Windows the binaries were built with a newer MSVC standard library than some
Visual Studio installations carry; CCL supplies the two missing C++ runtime helpers (`__std_search_1` and
`__std_find_first_of_trivial_pos_1`), so nothing needs installing. Its build script checks the toolset's `msvcprt.lib`
and supplies a helper only when the library lacks it: a toolset that has it would otherwise fail the link with
LNK1169 (multiply defined symbols).

## Rendering quality and damage

Hairlines (1 dp frames and lines) are whole device pixels, always the same number of them (3 at 2.625 density), and
text baselines sit on whole pixels, so nothing shimmers while it scrolls. Glyphs are grayscale on Android. A control
that only needs painting damages its own rectangle (plus 24 dp); anything that moves, shows or hides controls, or a
`request_paint`, damages the window. Set `CCL_SKIA_FULL_REPAINT=1` to repaint everything every time. On Android
`adb shell setprop debug.ccl.frames 1` (before starting the app) prints the paint and present times.
