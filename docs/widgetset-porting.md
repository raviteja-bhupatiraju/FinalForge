# Writing a widgetset (porting CCL to a new toolkit)

A widgetset is the platform layer of CCL: it implements the `Widgetset` trait
(`src/widgetset.rs`) and owns native windows, native controls, input, menus,
dialogs, the clipboard, and the `Canvas` the custom controls paint on. Six ship
with the crate:

| Widgetset | Where | Notes |
|---|---|---|
| `NoGui` | `src/widgetset.rs` | headless, logs calls; unit tests |
| `TextWidgetset` | `src/widgetsets/text.rs` | character grid; scripts, CI |
| Win32 | `src/widgetsets/win32/` | reference for the contract (the trait mirrors LCL's `TWidgetSet`) |
| GTK 3 | `src/widgetsets/gtk/` | libraries loaded at run time (libloading) |
| Qt 6 | `src/widgetsets/qt/` | C++ shim loaded at run time; also the stand-in on macOS |
| Skia | `src/widgetsets/skia/` | no native controls: CCL paints everything through Skia; winit windows (desktop) or NativeActivity (Android) behind a small `Host` trait; see the Skia guide |
| Terminal (`tui`) | `src/widgetsets/tui/` | no native controls: CCL paints everything onto a grid of terminal cells (an 8 x 24 pixel cell, a `Canvas` that reports a character cell); crossterm behind a small `TermHost` trait, a headless host for tests; see the terminal guide |

Read the Qt backend first when you port: it is the shortest complete one, and
its split (a flat C contract, a Rust driver, a pure-Rust table module with unit
tests) is the pattern to copy.

## 1. The model

* **Push based.** The application tells the widgetset what changed
  (`sync_control(app, id, Dirty)`), and the widgetset reads the control's state
  through `&App`. Native state never becomes the model: a native edit reports
  `Message::NativeTextChanged`, the control decides.
* **Events are queued.** Native callbacks push `InputEvent`s into a queue;
  `poll_events` hands them to the application. Never call into the application
  from a native callback (it only has `&App` during `poll_events`, `wait_event`,
  `paint` and the modal calls; the Qt/GTK drivers keep a thread-local `*const App`
  set by an `AppGuard` for those calls, which is what paint callbacks use).
* **Quiet syncing.** While the widgetset changes a native widget itself, its
  signals are not the user's. Wrap those calls in `quietly(|| ...)` and drop
  events while `syncing()`.
* **Logical pixels.** All coordinates CCL uses are logical (96 PPI) pixels.
  A toolkit that scales for HiDPI itself (Qt, Cocoa, GTK) reports
  `pixels_per_inch: 96` and passes coordinates through; a toolkit that does not
  (Win32) reports the monitor's PPI and sends `InputEvent::DpiChanged`
  (`src/dpi.rs`). Never scale twice.
* **One thread.** The GUI toolkit runs on the thread that made the widgetset.
  `waker()` returns a closure any thread may call to end a `wait_event`.

## 2. Control mapping

Every control reports `native_kind()`. A widgetset gives these a native widget
and paints everything else itself:

| `NativeKind` | Win32 | GTK 3 | Qt 6 | Cocoa (plan) |
|---|---|---|---|---|
| Form (top level) | `HWND` frame + client | `GtkWindow` + `GtkFixed` client | `QMainWindow` + client surface | `NSWindow` + flipped `NSView` content view; `NSMenu` main menu |
| Button | `BUTTON` | `GtkButton` | `QPushButton` | `NSButton` (`NSButtonTypeMomentaryPushIn`) |
| CheckBox | `BUTTON` checkbox | `GtkCheckButton` | `QCheckBox` | `NSButton` (`NSButtonTypeSwitch`, allowsMixedState) |
| RadioButton | `BUTTON` radio | `GtkRadioButton` (+ hidden partner) | `QRadioButton` (auto-exclusive off) | `NSButton` (`NSButtonTypeRadio`) |
| Edit | `EDIT` | `GtkEntry` | `QLineEdit` | `NSTextField` / `NSSecureTextField` |
| Memo | multiline `EDIT` | `GtkTextView` | `QPlainTextEdit` | `NSScrollView` + `NSTextView` |
| ListBox | `LISTBOX` | `GtkListBox` | `QListWidget` | `NSScrollView` + `NSTableView` (one column) |
| ComboBox | `COMBOBOX` | `GtkComboBoxText` | `QComboBox` | `NSComboBox` / `NSPopUpButton` |
| ProgressBar | `msctls_progress32` | `GtkProgressBar` | `QProgressBar` | `NSProgressIndicator` |
| Overlay | none (zero size) | zero-sized fixed | 1x1 surface | zero-sized view |
| everything else (Panel, Label, grids, custom, ScrollBox, embedded forms) | window class painted by CCL | `GtkFixed` with a window, `draw` paints | `Surface` whose `paintEvent` calls back | `NSView` subclass, `drawRect:` paints |

Children sit in their parent's *client* (a form's client area is below its menu
bar; `child_rect` is the child's bounds plus the parent's `client_origin()`).
Z-order: after `Dirty::ZORDER` raise the children in order, last on top, then
the designer's overlay marks above all.

Native-looking containers (tab controls, trees, list views) are **not** native:
CCL paints them, so they look the same everywhere and the designer works.

## 3. What to implement

### Essential (a form with controls works)

`name`, `init` (screen size), `poll_events`, `wait_event`, `waker`,
`create_handle`, `destroy_handle`, `sync_control` (BOUNDS, TEXT, ENABLED,
VISIBLE, CONTENT, FONT, PAINT/COLOR, ZORDER, CURSOR), `metrics` (text
measurement; must agree with what the canvas draws), `set_focus`,
`begin_modal`/`end_modal`, `prompt_user`, `as_any`/`as_any_mut`, and a `Canvas`
(section 5).

Optional: `cell_size` (the size of a character cell in logical pixels, for
grid-of-cells screens such as the terminal; default `None`, which makes
`App::cell_size` fall back to 8 x 24).

Also optional, for grid-of-cells screens: `max_modal_size` (the largest a modal
form may be; a larger one is cut to it and fitted by `cellfit::fit_form`),
`Canvas::tint_cells` (a selection tint that keeps the text), and
`ccl::widgetset::set_shortcut_display` (how shortcuts the input cannot send are
shown; `display_shortcut` applies it). A canvas whose `character_cell()` answers
gets one-cell symbols for icons (`comctrls::cell_icons::glyph`,
`ImageList::cell_glyph`). See the terminal widgetset guide.

### Needed for the IDE and ordinary applications

**Folder dialog.** `select_folder(app, &FolderDialogParams)` (title, initial folder, `multi`, `purpose`, `places`)
replaces `select_directory`, which stays as the default's fallback. Callers never call it directly: every folder
dialog (`SelectDirectoryDialog`, `SelectDirectory`, `DirectoryEdit`) goes through `ccl::folder_picker::run`, which
records each folder chosen in the recents (per purpose and global, kept by the `FolderStore`: a text file in the
application's configuration folder). A widgetset must show a dialog that has a path entry, favorites and recent
folders, never only a tree:
- Win32 uses the Common Item Dialog (`IFileOpenDialog`, `FOS_PICKFOLDERS`) with one client GUID per purpose
  (`folder_picker::purpose_guid`), `places` added with `AddPlace`, and falls back to `SHBrowseForFolder` only when
  the dialog cannot be made.
- GTK uses `GtkFileChooserNative` (places, bookmarks, recent, Ctrl+L) with `folder_picker::side_places` as
  shortcut folders; Qt uses `QFileDialog` with a sidebar of home, desktop, documents and those places.
- Skia (desktop), the terminal and the text widgetset have no system dialog: they show their own picker built on
  `folder_picker::FolderPickerModel` (path entry with Tab completion and `~`/environment variable expansion,
  Favorites with Ctrl+D pin and unpin, Recent, the folder list; Ctrl+L, Ctrl+F, Ctrl+R move between them,
  Alt+Up goes to the parent). Map keys and clicks to its `Action`s and paint its rows; do not duplicate the logic.
  Widgetsets that only run scripts or tests call `folder_picker::use_memory_store()` so they never write the
  user's configuration folder.

`file_dialog`, `select_folder` (below), `color_dialog`, `clipboard_text` /
`set_clipboard_text` (and the multi-format `clipboard_*`), `show_popup_menu`,
`show_popup_menu_at`, `close_popup_menu`, form menus (`Dirty::CONTENT` on a
form rebuilds its menu bar; compare a signature first, a rebuild closes an open
menu), `show_hint`, `set_overlay` (the designer's selection marks),
`client_origin`, `work_areas`/`monitors`, `bring_to_front`, `dark_mode`,
`accent_color`, `edit_command`/`edit_selection` for native edits,
`set_screen_cursor`, `cursor_pos`, `font_names`, `system_metric`.

### Optional (defaults are fine to start)

`tray_icon`/`tray_balloon`, `show_drag_image`, `set_cursor_image`,
`key_pressed`, `notify_accessibility` (feature `accessibility`),
`set_taskbar_progress` (feature `taskbar`; Windows), `set_bidi_mode`
(feature `i18n`), transitions (`begin_transition`...), `high_contrast`,
`text_scale_factor`, `keyboard_cues`/`show_keyboard_cues`.

Touch and gestures, and IME composition, have no trait methods: IME text arrives
as `InputEvent::KeyPress(char)` for each committed character (the Qt backend
commits `QInputMethodEvent` strings that way).

## 4. Events, painting, hit testing (the contract)

* **Mouse.** For a top-level form the widgetset reports
  `MouseDown/MouseUp/MouseMove { form, button, shift, pos }` with `pos` in the
  **form's client coordinates**, whatever child widget the pointer is over.
  CCL hit-tests (`app.control_at_pos`), so the form designer, drag and drop and
  mouse capture (`app.screen.capture`) work the same on every toolkit. In
  practice: only the form's client has mouse handlers and every painted child
  lets the event bubble up to it (GTK/Qt do this naturally; on Cocoa a child
  `NSView` returns its parent from `hitTest:` or forwards `mouseDown:` to
  `nextResponder`). Native widgets (buttons, edits...) take their own mouse
  unless the control is being designed (`is_designing`): then the mouse is
  forwarded to the client as above.
  * A double click is `MouseDown` then `DblClick { form, pos }`.
  * Wheel: `Message::MouseWheel` to the control under the pointer, `delta` in
    units of 120 per notch, positive away from the user.
  * Pointer leaving the client: `MouseMove` at (-100000, -100000).
  * Set the cursor from the control under the pointer on each move
    (`control.ctl().cursor()`).
* **Keys.** The widgetset sees keys **first**, before the focused native widget:
  translate the key to a `VirtualKey` (Windows virtual-key numbers are CCL's key
  codes; `qt/keys.rs` is a ready table to adapt), push `KeyDown`/`KeyUp`, and
  for printable keys `KeyPress(char)`. A focused *native* widget keeps the keys
  its control `wants_key`; Tab, Return and Escape always go to CCL (CCL does tab
  order and default buttons itself). Alt-combinations are left to the toolkit's
  menu mnemonics.
* **Focus.** `set_focus(id)` focuses the widget; a user focus change pushes
  `FocusChanged(Some(id))`; window activation pushes `Activated(form)`.
* **Windows.** `CloseRequest(form)` (never close by yourself: the application
  decides and calls `destroy_handle`), `WindowMoved { form, bounds }` (bounds
  exclude the menu bar; push only the latest per form), `WindowStateChanged`
  (with the restored bounds), `DropFiles`, `AppActivate`, `SettingChange("Theme")`.
* **Paint.** A custom control's surface paints with:
  ```text
  canvas.fill_rect(whole_widget, info.color);       // app.paint_info(id)
  control.paint_with_app(app, &mut canvas, &info);
  crate::styles::end_paint();
  ```
  Canvases draw with the origin and clip the control sets, and need no
  double buffering of their own if the toolkit has a backing store.
* **Menus** are native. Item shortcuts are only *shown* (CCL handles the key
  itself); a caption's `&` is the mnemonic (`&&` a literal ampersand; GTK needs
  `_`, Qt and Win32 use `&`). `MenuClick(id)` is the only event. A popup menu
  runs a nested loop inside `show_popup_menu_at` and returns the item.
* **Modal loops** belong to the application; `begin_modal` only tells the
  toolkit (block input to other windows). Native dialogs (`prompt_user`,
  `file_dialog`, `color_dialog`) run the toolkit's loop inside the call, so
  paint callbacks arrive re-entrantly: keep `STATE` borrows short and hold the
  `AppGuard` for the call.

## 5. The canvas

Implement `Canvas` (`src/graphics.rs`) over the toolkit's 2D API:
`fill_rect`, `frame_rect`, `line` (GDI semantics: the last pixel is left out;
solid/dash/dot), `text_out`, `set_clip` (rectangle, returns the previous),
`set_clip_region`, `set_origin`/`origin`, `fill_path` (even-odd/non-zero, optional
antialiasing), `draw_image_ex` (`Image` is row-major `0xAARRGGBB` **not
premultiplied**; filters nearest/bilinear/box; opacity), `text_out_rotated`,
`dot_grid` (hot: the designer's grid has thousands of dots, batch it), and
`pixels_per_inch` (the real density, to choose among image sizes). Everything
else has a working default. Also implement `TextMetrics` (`text_extent`,
`font_metrics`) and make sure the same font object is used for measuring and
drawing: layout depends on it.

Fonts: a point size is turned into pixels at 96 DPI (`px = pt * 96 / 72`); name
`"default"`/empty means the platform UI font. `Color::to_rgb_default` resolves
system colors through the active style (`ccl::styles`).

Optional hooks that other modules call: `text_mask` / `text_extent_96` (text on
bitmaps, `src/bitmap.rs`), an image decoder for `picture::register_decoder`
(`src/picture.rs`), and `styles::native::apply` (dark/light and palette for the
native widgets).

## 6. Process and threading

Create the widgetset on the main thread; the application runs
`App::run`/`pump` there. Work from other threads reaches the UI through
`AppSender`, whose wake-up is your `waker()`. In `wait_event`, wait for events
or the timeout (none = forever); return immediately if events are already
queued. Qt's clipboard and X11's selection need the event loop to be alive for
paste in other applications: pump on exit (`terminate`).

## 7. Selecting a widgetset

`widgetsets::default_widgetset` picks, in order: `--widgetset=NAME` (or
`--widgetset NAME`), `CCL_WIDGETSET=NAME`, then features (`prefer-qt`,
`prefer-gtk`, `prefer-skia`, `prefer-tui`), then the platform default (Win32 on
Windows; GTK, then Qt, then text elsewhere). Names: `win32`, `gtk`, `qt`, `skia`,
`tui`, `text`. Add a branch there and a
`default_widgetset` fallback chain for yours. The IDE strips the flag from its
file arguments.

## 8. Testing

1. **Pure tables without the toolkit**: key codes, modifiers, cursor shapes,
   filter strings, color packing, shortcut text. See `qt/keys.rs` tests. Do
   these first; they catch most porting mistakes.
2. **The contract with a native layer**: if you load a library at run time
   (Qt shim, GTK), test that your declarations match its header
   (`qt/tests.rs::the_rust_declarations_match_the_shim_header`).
3. **Headless conformance**: the generic suite in `tests/suite` runs against
   `NoGui` and `TextWidgetset`; it exercises CCL logic, not the native layer.
   Behavior that depends on events (focus, modal, sync) is covered by the real
   display test of each backend (`gtk/tests.rs`, `qt/tests.rs`: create a form
   with controls, pump for a second, assert the window does not grow, resize,
   clipboard). Skip them when the toolkit cannot start.
4. **By eye**: run the Final Forge IDE with your widgetset and a virtual display
   where the platform has one (`Xvnc :10`, `xdotool`, `scrot`); check menus,
   docking, the designer (selection marks, drags), the code editor (keys,
   caret, wheel), dialogs and the property grid.
   `CCL_QT_TRACE=1` / `CCL_GTK_TRACE=1` print every input event.

## 9. Qt as the stand-in on macOS

Until a Cocoa widgetset exists, the Qt widgetset is the macOS backend: Qt 6
Widgets uses Cocoa underneath (native menu bar, dialogs, dark mode, Retina
scaling). Nothing in `src/widgetsets/qt` or in the shim is Linux specific. On
macOS Qt reports Cmd as `ControlModifier`, so CCL shortcuts (Ctrl+C...) are
Cmd+C there without any code.

Build the shim (Qt 6 from the Qt online installer or `brew install qt`):

```sh
cmake -S src/widgetsets/qt/shim -B build-shim -DCMAKE_PREFIX_PATH=$(brew --prefix qt)
cmake --build build-shim
# -> build-shim/libccl_qtshim.dylib; bundle it in Contents/Frameworks (or
#    Contents/MacOS) and run macdeployqt; or point CCL_QT_SHIM at it.
```

Windows (optional; the release IDE uses Win32): the shim builds with MSVC or
MinGW against Qt 6 (`-DCMAKE_PREFIX_PATH=C:\Qt\6.8.3\msvc2022_64`), producing
`ccl_qtshim.dll`; put it and the Qt DLLs (`windeployqt`) beside the program or
set `CCL_QT_SHIM`. Linux: `src/widgetsets/qt/shim/build.sh` (needs Qt 6
development files, e.g. `qt6-base-dev`, or a user-space install with
`aqt install-qt linux desktop 6.8.3 linux_gcc_64 -O ~/Qt`).

The shim is looked for in this order: `CCL_QT_SHIM` (file or folder), beside the
program (`.`, `qt/`, `lib/`, `../lib`, `../Frameworks`), the source tree's
`shim/build`, the system search path.

## 10. Outline of a Cocoa backend (`src/widgetsets/cocoa/`)

Crates: `objc2`, `objc2-foundation`, `objc2-app-kit` (and `objc2-core-graphics`,
`objc2-core-text` for drawing), behind a `cocoa` feature that is only compiled
`cfg(target_os = "macos")`. Cocoa is Objective-C: define classes with
`objc2::declare_class!` (or `define_class!` in current objc2) and talk to AppKit
through the generated bindings; no shim needed. Everything must run on the main
thread (`MainThreadMarker` is the proof; keep one in the widgetset).

Files, mirroring the others: `mod.rs` (widgetset, state, event queue),
`canvas.rs` (`CGContext` canvas + Core Text metrics), `keys.rs` (key tables and
tests; mac virtual key codes are layout-independent: `kVK_ANSI_A`...),
`theme.rs` (appearance), `menus.rs`, `dialogs.rs`, `tests.rs`.

| Concern | Cocoa |
|---|---|
| Application | `NSApplication::sharedApplication`, activation policy Regular, `finishLaunching` once; no `run`: drive it from `poll_events` (`nextEventMatchingMask:untilDate:inMode:dequeue:` then `sendEvent:`; for `wait_event` pass `untilDate = now + timeout`, `distantFuture` for none) |
| Waker | post an `NSEvent` of type `ApplicationDefined` (`postEvent:atStart:` is thread safe) |
| Form | `NSWindow` (styleMask from border style: titled/closable/miniaturizable/resizable; `NSWindowStyleMaskUtilityWindow` for tool windows; borderless for `bsNone`; level floating for `StayOnTop`). Delegate (`NSWindowDelegate` subclass): `windowShouldClose:` → push `CloseRequest` and return NO; `windowDidMove/Resize/Miniaturize/Zoom/EnterFullScreen`; `windowDidBecomeKey` → `Activated` |
| Client view | an `NSView` subclass with `isFlipped = YES` (CCL's y grows downward) as the content view. Frames in points = logical pixels; bounds exclude the title bar, so `WindowMoved` bounds are `frame` converted; menu bar is not part of the window (global), so `menubar_height` is 0 |
| Painted controls | `NSView` subclass, `isFlipped`, `drawRect:` → build the canvas from `NSGraphicsContext.currentContext.CGContext`; `isOpaque = YES`; `acceptsFirstResponder` per control |
| Mouse | only the client view implements `mouseDown:/mouseUp:/mouseDragged:/mouseMoved:/scrollWheel:/rightMouseDown:/otherMouseDown:`; child painted views return `nil` from `hitTest:` (or the client from a `hitTest:` override) so events land on the client in its coordinates. `NSTrackingArea` with `MouseMoved | ActiveInKeyWindow | InVisibleRect` for moves/leave. `clickCount == 2` → `DblClick`. Wheel: `scrollingDeltaY` (`hasPreciseScrollingDeltas` → accumulate to 120/notch). Cursor: `resetCursorRects`/`cursorUpdate:` or `NSCursor::set` from the control under the pointer |
| Keys | `NSApplication` subclass or local event monitor (`addLocalMonitorForEventsMatchingMask:`) sees `KeyDown` before the responder chain: translate `keyCode` (layout-independent) to `VirtualKey`, `charactersIgnoringModifiers`/`characters` to `KeyPress`; return `nil` to consume. Cmd maps to `Ctrl` (`ShiftKey::Ctrl`), Option to `Alt`, Control to `Meta`. For text input in painted controls implement `NSTextInputClient` on the client view (`insertText:replacementRange:`, `setMarkedText:`...) → `KeyPress` per committed char; this is the IME path |
| Menus | main menu: `NSApp.mainMenu` = app menu (About/Hide/Quit, standard items) + one `NSMenuItem` with a submenu per top-level CCL item, rebuilt only when the signature changes (rebuilding closes an open menu). Item action target = a single `NSObject` subclass; `representedObject`/`tag` carries the `ComponentId` bits; `setKeyEquivalent:` for display only: set `NSMenuItem.keyEquivalent` empty and put the text into the title if CCL must see the key itself (it does: otherwise AppKit consumes the key). Popups: `popUpMenuPositioningItem:atLocation:inView:` (modal, returns after choice). `&` mnemonics do not exist on macOS: strip them |
| Dialogs | `NSAlert` (`runModal`; styles from `MsgDlgType`; map buttons in order, first = default), `NSOpenPanel`/`NSSavePanel` (`allowedContentTypes` from the filter, `allowsMultipleSelection`, `canChooseDirectories` for folders, `runModal`), `NSColorPanel` (non-modal: run a nested loop until closed, or use `NSColorWell` popover) |
| Clipboard | `NSPasteboard.generalPasteboard`; `clearContents`, `setString:forType:` / `setData:forType:` (CCL MIME names ↔ UTIs: `text/plain` = `public.utf8-plain-text`, `text/html` = `public.html`, `text/uri-list` = file URLs, custom names → `NSPasteboardType(name)`); `changeCount` is `clipboard_sequence` |
| Tray | `NSStatusBar.systemStatusBar.statusItemWithLength:`; `button.image`, `toolTip`; notifications via `UNUserNotificationCenter` |
| Drag and drop | `registerForDraggedTypes:` (`NSPasteboardTypeFileURL`) on the client; `performDragOperation:` → `DropFiles` |
| Canvas | `CGContext`: `fillRect`, 1 px lines at `x + 0.5` (shorten the last pixel like GDI), dashes via `setLineDash`, clipping with `clip(to:)`, images from `CGImage` made of the (premultiplied!) bitmap, text with Core Text (`CTLineCreateWithAttributedString`, `CTLineGetTypographicBounds`; font via `CTFontCreateWithName` at `pt * 96/72` pixels... on macOS the point is 1/72 in; keep **pixels = pt * 96 / 72** so layouts match the other platforms), rotated text by `rotateBy`. Antialiasing off for rectangles/lines, on for `fill_path` when asked, `setShouldSmoothFonts` for text |
| Appearance | `NSApp.effectiveAppearance` (`bestMatchFromAppearancesWithNames:`) → `dark_mode`; `NSColor.controlAccentColor` → `accent_color`; observe `AppleInterfaceThemeChangedNotification` (distributed) → `SettingChange("Theme")`; `NSApp.appearance = NSAppearanceNameDarkAqua` for `styles::native::apply` |
| Screens | `NSScreen.screens` (frame/visibleFrame; flip y against the primary screen's height: CCL's y grows downward from the primary's top), `backingScaleFactor` for the canvas ppi |
| Fonts | `NSFontManager.sharedFontManager.availableFontFamilies`; default UI font `NSFont.systemFontOfSize(0)` |

Bring-up order that worked for Qt: (1) window + client + `Panel`/`Label`
painting, (2) mouse/keys → the designer and the code editor, (3) native controls
one by one, (4) menus and dialogs, (5) clipboard, tray, drag, theme, (6) tests.
Keep the toolkit-neutral logic in `src/widgetsets/*` shared modules when it is
useful for both: today `qt/keys.rs`' shortcut text and `qt_filter` are the
candidates; the GTK-only `mnemonic` converter is the other direction.

### Toolkit-neutral pieces worth sharing

While writing the Qt backend these turned out to be the same in every backend
and are written once in the library (reuse them, do not copy):
`crate::graphics::{vector_image, has_vector_source, prepare_image, path_spans}`
(icon rendering, image resampling, scan-conversion fallbacks), `OverlayMark`
(`paint`, `dashes`), `ShortCut::parse`, `Color::to_rgb_default`,
`crate::styles::*`, `crate::access::accessible_info`,
`MsgDlgBtn::modal_result`, `FileDialogParams` (CCL filters:
`Name|*.a;*.b|Name2|*.*`).
