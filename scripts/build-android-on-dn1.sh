#!/usr/bin/env bash
# Runs ON dn1 for dn1's tree (never rsyncs). Builds examples/android-hello into a debug-signed APK.
# Usage (from the host):  ssh dn1 'bash <repo>/scripts/build-android-on-dn1.sh'
set -euo pipefail
export PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH
source ~/rs-env.sh
source ~/android-env.sh
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT/examples/android-hello"
export CARGO_TARGET_DIR=$ROOT/target-android
# 1. ccl core check for Android (trimmed feature set).
(cd ../.. && cargo check --target aarch64-linux-android -p ccl --no-default-features \
  --features images,binding,validation,settings-toml,commands,undo)
# 2. cdylib + APK (cargo-apk signs with the debug keystore ~/.android/debug.keystore).
cargo apk build --target aarch64-linux-android
ls -l "$CARGO_TARGET_DIR"/debug/apk/*.apk
"$ANDROID_HOME"/build-tools/34.0.0/aapt2 dump badging "$CARGO_TARGET_DIR"/debug/apk/ccl-hello.apk | head -8
