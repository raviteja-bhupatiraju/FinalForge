# Android apps

A CCL app on Android is a shared library with an `android_main`, loaded by a NativeActivity: **no Java, no
Gradle**. The widgetset is [Skia](skia.markdown); the same program also runs in a window on the desktop.

## The templates

File > New has three Android templates: **Android App (CCL, Skia)**, **Android List App (designed form)** and
**Android Gallery (CCL, Skia, all controls)**. The screens are designed forms: the project opens in the Form Designer
on `forms/MainForm.rfm` (the gallery on `forms/Shell.rfm`), already in the `Material Light` style, with the
[Material controls](material.markdown) on the Tool Palette's Material page. `samples/android/contacts` is a hand-written
list app and `samples/android/gallery` is the gallery template as a sample. Each project holds:

| File | What |
|---|---|
| `forms/MainForm.rfm`, `forms/MainForm.rs` | the designed form, and the unit with its event handlers (double-click an event in the Object Inspector to add one); F9 builds it like any form of a Rust application |
| `src/lib.rs` | creates the form (`build`), `android_main` (the Android entry point) and `desktop_main` |
| `src/bin/<name>.rs` | `cargo run --bin <name>`: the same app in a desktop window |
| `android/AndroidManifest.xml` | package, label, the activity and its `configChanges` |
| `build-android.ps1`, `build-android.sh` | build, sign, install and start, without Gradle |

### Designing for a phone

Right-click the form > **Preview as** sizes the design surface to a device in dp (Phone portrait 411x891, Phone
landscape 891x411, Tablet 1280x800, Small phone 360x640, or a Desktop window) and shows the system bars as dashed
guides; **Dark Material style** shows the dark style. Lay the form out with `Align` (the app bar `alTop`, the
navigation bar `alBottom`, the content `alClient`) and `Anchors` (`akLeft, akRight` to stretch), then preview the other
sizes: a form that holds in Phone portrait, Phone landscape and Tablet fits real devices. A navigation bar becomes a
rail with `Rail = True`, `Align = alLeft` and a `Width` (the gallery does it in code when the window is wide).

Prerequisites, once: `rustup target add aarch64-linux-android x86_64-linux-android`, `cargo install cargo-ndk`,
and the Android SDK with an NDK, build-tools and a platform (Android Studio's installer has them;
`ANDROID_SDK_ROOT` names the folder, and `%LOCALAPPDATA%\Android\Sdk` on Windows is found without it).

```text
powershell -ExecutionPolicy Bypass -File build-android.ps1 -Run              # all ABIs, install, start
powershell -ExecutionPolicy Bypass -File build-android.ps1 -Abis x86_64 -Run # the emulator only
```

`-Serial emulator-5554` (`--serial` in the shell script) targets one device from `adb devices` and builds only its ABI
(read with `adb shell getprop ro.product.cpu.abi`; `-Abi` overrides it).

In Final Forge you do not type these: the **Run target** drop-down left of the Run button lists the Android devices and
the emulators that are not running, remembers the choice per project, and F9 builds, installs, starts and streams the
app's log into Output (Ctrl+F2 stops it). See *Building and running > Run targets*.

The script builds `target/apk/<name>.apk`, signed with the debug key, and uses the emulator or device `adb`
sees. `adb logcat -s <name>` shows what the program prints (the template sends standard output, standard error and
panics to logcat). For a release, sign with your own key.

## Laying out for every screen

The templates never place a control at a fixed position. They use the layout containers CCL has:

* **`Align`**: `Top` and `Bottom` strips take their height and the full width; `Client` fills what is left; `Left`
  and `Right` take a width. The order the controls are created in decides who gets the edge first, so create the
  bars and strips, then the control that fills the rest.
* **`BorderSpacing`** on a strip gives it padding; **`StackPanel`**, **`FlowPanel`**, **`GridPanel`** and
  **`UniformGrid`** arrange children in a column, a wrapping row, a grid or equal cells; **`ScrollBox`** scrolls what
  does not fit.
* **`Anchors`** keep a control a fixed distance from the edges it names.

The Skia widgetset makes the first form as large as the screen inside the system bars. When the user rotates the
device, splits the screen or the keyboard opens, the form gets a new size and the containers lay it out again: the
activity is not recreated, because the manifest lists the configuration changes it handles
(`orientation|screenSize|screenLayout|density|fontScale|uiMode...`). Test both orientations: in the emulator, rotate
it (`adb shell settings put system user_rotation 1`), or run the desktop build and resize the window.

Sizes are dp. Keep touch targets at least 48 dp high and 8 dp apart, put 8 to 16 dp of padding on strips, and use
font sizes of 12 to 16 points for body text. A list that must hold more rows than fit goes in a control that scrolls
itself (`ListBox`, `ScrollBox`, a grid); do not size it to its content.

## System bars, insets and the keyboard

The app draws **edge to edge**: the window runs under the status bar and the navigation bar (gesture or 3-button), both
transparent, and under a display cutout. The first form fills the whole window (less the cutout at the sides, which
only landscape has, and less the soft keyboard when it is open), and the form is where you put the bars:

* `ccl::widgetsets::skia::safe_area()` answers a `SafeArea { left, top, right, bottom }` in dp: the status bar's height
  at the top, the navigation bar's (or the gesture area's) at the bottom. While the keyboard is open `bottom` is 0
  (the form ends above the keyboard). A change arrives as `OnSettingChange` with the section `Insets`.
* **`MdAppBar`** and **`MdNavBar`** pad themselves: the app bar paints its background under the status bar and puts its
  title below it, the bottom bar grows by the navigation bar's height, a rail's items start below the status bar.
  `material::apply_safe_area(app)` does it (the widgetset calls it on every change); call it after you set the bars'
  heights yourself, as the gallery's `relayout` does. Keep `Height` meaning the bar's own 64 or 80 dp.
* A form without Material bars pads its content with `safe_area()` itself (an `Align` panel of that height at the top
  and the bottom is enough).
* The status and navigation bar **icons** are dark over a light bar and light over a dark one: the widgetset looks at
  what it painted at the top and bottom of the window after each frame, so a theme switch flips them at once.
* The window **background** (what shows before the first frame and while the window is resized) and the recents card
  follow the same color; the manifest's `CclTheme` (see below) gives the very first frame the Material surface color.

The edge-to-edge setup needs the Java half of the host, `ccl-host.dex` (class `dev.finalforge.ccl.CclActivity`, the
manifest of the templates names it). With a plain `android.app.NativeActivity` the app still runs, inside the bars.

## App identity

The templates and samples carry `android/res` (the build scripts use CCL's copy in `src/widgetsets/skia/android_host/res`
when a project has none): the theme **`CclTheme`** (transparent bars, the Material surface color `#FEF7FF` or
`#141218` as the window background so there is no white or black flash at start and the Android 12 splash screen has the
same color, light or dark bar icons from `values-night`), and an **adaptive launcher icon** (`mipmap-anydpi-v26/ic_launcher.xml`:
a purple background and a vector foreground, with a monochrome layer for themed icons). The label is the manifest's
`android:label`. To use your own icon, replace `ic_launcher_foreground.xml` (a vector) or add `mipmap-*/ic_launcher.png`
files and delete the `anydpi` one; change `ccl_window` and `ccl_icon_background` in `values/ccl_theme.xml` for your colors.

## Life cycle

* **Rotation, split screen, font size, dark mode and locale** are handled without recreating the activity. The form is
  laid out again; a change of the system's *Font size* (Settings > Display) scales every font (`text_scale_factor`
  and `SkiaConfig::text_scale`; seen on the emulator with Font size 1.3: the text, chips and buttons grow and nothing is
  cut, though the labels of the bottom navigation bar get close to each other), a switch of the system theme sends `OnSettingChange` (`Theme`) and the Material style
  follows it (`material::follow_system_theme(false)` for an app with its own switch only).
* **The surface** of the window may be lost and made again (the app goes to the background, a rotation): the widgetset
  paints the whole window again as soon as the new one is there. **Pause**: while the app is not visible nothing is
  painted and the loop sleeps (animations stop with it).
* **Back** closes, in order, an open dialog, menu or sheet; a form shown over the base form; then the app's own handler
  if it assigned `app.on_command` (the command is `"back"`: step back in your navigation and call `app.terminate()`
  when there is nothing to step back to); otherwise the base form is closed and the app ends.

## Dialogs, sheets, snackbars and pickers

Drawn by the widgetset in the Material 3 look (scrim 32 percent black, 28 dp cards, text buttons at the right,
a fade-and-grow on entry and a fade on exit; menus have 48 dp rows):

* `MessageDlg` and `PopupMenu` (as above, nothing to change in the program).
* **`skia::snackbar(app, "Deleted", Some("Undo"), Some(Box::new(|| ...)))`**: a message at the bottom for 4 s (10 s with
  an action). `skia::set_snackbar_clearance(80)` tells it how tall your own bottom bar is.
* **`skia::bottom_sheet(app, "Share", &["Copy", "Mail"])`**: a modal sheet; the index tapped, or `None` (back, a tap
  outside, a swipe down).
* **`skia::date_picker(app, (y, m, d), min, max)`** and **`skia::time_picker(app, h, m, is24)`**: the Material dialogs.
* **`ColorDialog`** shows a swatch grid (`color_dialog`).

The snackbar, the bottom sheet, the date and time pickers and the color dialog were opened from buttons of the
gallery's *Dialogs* page on an Android 14 emulator (Pixel 3a, light and dark) and looked at: the snackbar floats above
the navigation bar, the sheet and the pickers are Material 3 cards over a scrim, Back closes them and a pick reaches the
program (the result line of the page). The document picker is **not verified on a device** (it compiles and its URI
handling is unit tested). `DateTimePicker` and `DateEdit` do not use the new date picker yet.
* **`OpenDialog`, `SaveDialog` and `SelectDirectory`** use the system **document picker** (Storage Access Framework):
  an opened document is copied to the app's cache folder and its path returned (`/data/user/0/<pkg>/cache/picked/N/name`);
  for a save dialog the path is also in the cache, and the file the program writes there is copied into the document
  the user chose a moment after it is written (and again when it changes, for 15 minutes); a folder choice returns the
  tree's `content://` URI.
* `skia::SkiaWidgetset::open_url` and `share_text` open a link and the share sheet.

## What the app can rely on

* **Focus rings**: on a touch host a control that gets the focus from the program or from a finger shows no focus ring
  (Material: none on touch); Tab or an arrow key brings the rings, the next touch hides them again.
* **Touch**: a tap clicks (with a ripple on buttons and the like); dragging a list, memo, grid or scroll box scrolls it
  and a quick flick flings it, with stretch at the ends and a thin scroll indicator; a long press is a right click, so a
  `PopupMenu` on a control opens as a touch-sized menu (on an edit it selects the word and shows Cut / Copy / Paste).
  See [Touch and text input](skia.markdown#touch-and-text-input).
* **The soft keyboard** opens when a text control has the focus (after the user's first touch, never at start-up) and
  the form shrinks above it (`windowSoftInputMode="adjustResize"`); the field is scrolled into view. With the Java
  helper (`android/ccl-host.dex`, in the templates) the keyboard composes: autocorrect, suggestions, swipe typing,
  accents, emoji and CJK work, and the action key (Go, Search, Done) is the control's.
* **Back**: see *Life cycle*.
* **Dark mode** and **light mode** are reported by `dark_mode`, with CCL's [styles](styles.markdown).
* **Message boxes** (`MessageDlg`) and **popup menus** are drawn by the widgetset.

Not yet: notifications, sensors, camera and the other platform APIs. They
are reached through JNI (`android-activity` exposes the `JavaVM` and the activity); CCL does not wrap them.

## Testing

`cargo test -p ccl --features skia --lib widgetsets::skia` runs the widgetset's tests (rendering, taps, typing,
rotation, DPI, scrolling, dialogs) with no device. For the real thing, start an emulator
(`emulator -avd <name>`), run `build-android.ps1 -Run`, and drive it with `adb shell input tap X Y`,
`input text`, `input swipe` and `adb exec-out screencap -p > shot.png`. The sample was checked this way on a Pixel 3a
(API 34, x86_64) in portrait and landscape; the arm64 build compiles but was not run on a device.
