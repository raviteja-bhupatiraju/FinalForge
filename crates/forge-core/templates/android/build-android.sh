#!/usr/bin/env bash
# Builds the app into a debug-signed APK, and installs and starts it with --run.
#   ./build-android.sh [--run] [--abis "x86_64 arm64-v8a"] [--serial emulator-5554] [--abi auto|x86_64|arm64-v8a]
# --serial picks the device (adb devices); its ABI is then detected (adb shell getprop ro.product.cpu.abi)
# unless --abis or --abi says otherwise.
# Needs Rust with the android targets (rustup target add aarch64-linux-android x86_64-linux-android),
# cargo-ndk (cargo install cargo-ndk) and the Android SDK (ANDROID_SDK_ROOT) with an NDK and build-tools.
set -euo pipefail
cd "$(dirname "$0")"
RUN=0; ABIS="x86_64 arm64-v8a"; ABIS_SET=0; PLATFORM=android-34; SERIAL=""; ABI=""
while [ $# -gt 0 ]; do case "$1" in --run) RUN=1;; --abis) ABIS="$2"; ABIS_SET=1; shift;; --serial) SERIAL="$2"; shift;; --abi) ABI="$2"; shift;; esac; shift; done
SDK=""
for c in "${ANDROID_SDK_ROOT:-}" "${ANDROID_HOME:-}" "$HOME/Android/Sdk" "$HOME/Library/Android/sdk"; do
  [ -n "$c" ] || continue
  c="${c%/}"; case "$(basename "$c")" in platform-tools|emulator) c="$(dirname "$c")";; esac
  [ -d "$c/platform-tools" ] && { SDK="$c"; break; }
done
[ -n "$SDK" ] || { echo "Android SDK not found (set ANDROID_SDK_ROOT)" >&2; exit 1; }
ADB="$SDK/platform-tools/adb"
DEV=(); [ -n "$SERIAL" ] && DEV=(-s "$SERIAL")
if [ "$ABIS_SET" = 0 ]; then
  if [ -n "$ABI" ] && [ "$ABI" != auto ]; then ABIS="$ABI"
  elif [ -n "$SERIAL" ] || [ "$ABI" = auto ]; then
    ABIS="$("$ADB" "${DEV[@]}" shell getprop ro.product.cpu.abi | tr -d '
')"
    [ -n "$ABIS" ] || { echo "adb could not read the ABI of ${SERIAL:-the device}" >&2; exit 1; }
    echo "Device ABI: $ABIS"
  fi
fi
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
BT="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
JAR="$SDK/platforms/$PLATFORM/android.jar"
PKG=$(sed -n 's/.*package="\([^"]*\)".*/\1/p' android/AndroidManifest.xml | head -1)
LIB=$(sed -n 's/.*android:value="\([^"]*\)".*/\1/p' android/AndroidManifest.xml | head -1)
OUT=target/apk; rm -rf "$OUT"; mkdir -p "$OUT"
T=(); for a in $ABIS; do T+=(-t "$a"); done
cargo ndk "${T[@]}" -o "$OUT/stage/lib" build --release --lib
DEX=android/ccl-host.dex; [ -f "$DEX" ] || DEX=""
# The default resources (the theme: no flash at start, transparent bars; the launcher icon): the project's android/res.
RES=android/res; RES_ARGS=()
if [ -d "$RES" ]; then "$BT/aapt2" compile --dir "$RES" -o "$OUT/res.zip"; RES_ARGS=("$OUT/res.zip"); fi
"$BT/aapt2" link --manifest android/AndroidManifest.xml -I "$JAR" "${RES_ARGS[@]}" -o "$OUT/base.apk" --min-sdk-version 26 --target-sdk-version 34
if [ -n "$DEX" ]; then cp "$DEX" "$OUT/stage/classes.dex"; fi
(cd "$OUT/stage" && if [ -f classes.dex ]; then "$BT/aapt" add ../base.apk classes.dex >/dev/null; fi; find lib -name "lib$LIB.so" -exec "$BT/aapt" add ../base.apk {} \; >/dev/null)
"$BT/zipalign" -f -p 4 "$OUT/base.apk" "$OUT/$LIB.apk"
KS="$HOME/.android/debug.keystore"
[ -f "$KS" ] || keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey "$OUT/$LIB.apk"
echo "APK: $PWD/$OUT/$LIB.apk"
if [ "$RUN" = 1 ]; then
  "$ADB" "${DEV[@]}" install -r "$OUT/$LIB.apk"
  "$ADB" "${DEV[@]}" shell am start -n "$PKG/dev.finalforge.ccl.CclActivity"
fi
