# $LABEL

The CCL gallery as designed forms. Every screen is a `.rfm` you open in Final Forge's Form Designer and change:

| Form | What |
|---|---|
| `forms/Shell.rfm` | the app bar and the navigation bar (a bottom bar in portrait, a rail in landscape); the pages go on its stage |
| `forms/Material.rfm` | the Material controls: buttons, FABs, segmented buttons, switches, sliders, text fields, cards, list tiles |
| `forms/Modern.rfm` | chips, badges, avatars, rating, stepper, skeletons, empty state |
| `forms/Classic.rfm` | the classic controls, themed by the style |
| `forms/Data.rfm` | KPI cards, sparklines, gauges |
| `forms/Dialogs.rfm` | message boxes and a snackbar |
| `forms/All.rfm` | every other visible control class CCL registers, made when the project was created |

Each form has a unit beside it (`forms/Material.rs`...) with its event handlers; double-click an event in the Object
Inspector to add one. `src/lib.rs` creates the forms and flows the sections of a page into one or two columns.

## The designer

- Tool Palette > Material has the Material controls (also `Chip`, `Badge`... on the Modern page).
- Right-click the form > Preview as: Phone portrait 411x891, Phone landscape 891x411, Tablet 1280x800, Small phone
  360x640 or a Desktop window. The form is sized in dp and the system bars are shown as dashed guides.
- Right-click the form > Dark Material style switches the design surface between Material Light and Material Dark.
- The forms are pinned to Material Light for the designer; the app clears that at run time so it follows the device.

## Build and run

    rustup target add aarch64-linux-android x86_64-linux-android
    cargo install cargo-ndk

    # Windows
    powershell -ExecutionPolicy Bypass -File build-android.ps1 -Run
    # Linux, macOS
    ./build-android.sh --run

On the desktop: `cargo run --bin $NAME`. Logs: `adb logcat -s $ID`.
