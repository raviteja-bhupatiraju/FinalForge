# $LABEL

An Android app written with CCL on the Skia widgetset. The same code runs in a window on Windows, Linux and macOS.

## The form

The screen is a designed form: open `forms/MainForm.rfm` in Final Forge's Form Designer. The controls are on the
Tool Palette's Material page and laid out with `Align` and `Anchors` (a bar on top, a bar at the bottom, content that
fills the rest), so the form fits every screen size and both orientations. Sizes are in dp (1/160 inch): keep touch
targets at least 48 high. Right-click the form > Preview as... shows it as a phone, a tablet or a desktop window;
the dashed lines are the status and navigation bars. The form opens styled (Material Light); right-click > Dark
Material style to see the dark one. Double-click an event in the Object Inspector to write its handler in
`forms/MainForm.rs`.

## Build and run

    rustup target add aarch64-linux-android x86_64-linux-android
    cargo install cargo-ndk

    # Windows
    powershell -ExecutionPolicy Bypass -File build-android.ps1 -Run
    # Linux, macOS
    ./build-android.sh --run

This makes `target/apk/$ID.apk` (debug-signed), installs it on the running emulator or the connected device
(`adb devices`) and starts it. `-Abis x86_64` (`--abis x86_64`) builds only the emulator's ABI. Logs: `adb logcat -s $ID`.

On the desktop: `cargo run --bin $NAME`.

## Where things are

| File | What |
|---|---|
| `forms/MainForm.rfm`, `forms/MainForm.rs` | the designed form and its event handlers |
| `src/lib.rs` | creates the form (`build`), the Android entry point (`android_main`) and the desktop one |
| `android/AndroidManifest.xml` | the activity (a NativeActivity: no Java), the package name, the label |
| `build-android.*` | builds, signs and installs the APK without Gradle |
