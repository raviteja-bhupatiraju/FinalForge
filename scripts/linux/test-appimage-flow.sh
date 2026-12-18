#!/usr/bin/env bash
# The packaging flow with a stand-in binary; run by scripts/linux/test-appimage.sh (--docker / --wsl) inside a Linux
# environment with python3 + Pillow, curl, dpkg-deb, mksquashfs-free (appimagetool brings its own), internet.
#   test-appimage-flow.sh REPO WORK
set -euo pipefail
REPO="$1"; WORK="$2"
mkdir -p "$WORK/target/release" "$WORK/src/ide"
printf '#!/bin/sh\nif [ "$1" = --version ]; then echo "final-forge 0.1.0 (stand-in)"; else echo "stand-in running $*"; fi\n' > "$WORK/target/release/final-forge"
chmod +x "$WORK/target/release/final-forge"
# a writable copy of the files package-linux.sh reads (the real one needs no copy: it is run on its own checkout)
cp -a "$REPO/tools" "$REPO/Cargo.toml" "$REPO/README.md" "$WORK/src/"
mkdir -p "$WORK/src/crates"
cp -a "$REPO/crates/final-forge" "$WORK/src/crates/"
for d in crates/ccl crates/ccl-macros crates/tree-sitter-nim bindings packages samples; do mkdir -p "$WORK/src/$d"; done
sed -i 's/\r$//' "$WORK/src/scripts/package-linux.sh" "$WORK/src/scripts/linux/"*.sh "$WORK/src/scripts/linux/app.env"
export CARGO_TARGET_DIR="$WORK/target" HOME="${HOME:-$WORK}"
bash "$WORK/src/scripts/package-linux.sh" --no-build --only deb,appimage --out "$WORK/out"
cd "$WORK/out"; ls -l
img=$(ls ./*.AppImage); file "$img"
test "$(head -c 4 "$img" | od -An -c | tr -d ' ')" = '177ELF'
test "$(dd if="$img" bs=1 skip=8 count=2 2>/dev/null)" = AI
echo "AI marker + ELF magic ok"
rm -rf squashfs-root; "$img" --appimage-extract >/dev/null
test -x squashfs-root/AppRun
echo "--- extracted:"; ls -a squashfs-root; grep X-AppImage squashfs-root/final-forge.desktop
FINAL_FORGE_APPIMAGE_SELFTEST=1 squashfs-root/AppRun
squashfs-root/AppRun --version | grep -q stand-in
"$img" --appimage-extract-and-run hello | grep -q 'stand-in running hello'
echo "AppImage runs (extract-and-run)"
dpkg-deb -c final-forge_*_amd64.deb > "$WORK/deb-contents.txt"; sed -n 1,6p "$WORK/deb-contents.txt"
grep -q 'usr/bin/final-forge' "$WORK/deb-contents.txt"
dpkg-deb -I final-forge_*_amd64.deb > "$WORK/deb-info.txt"; grep -E 'Package|Version|Architecture' "$WORK/deb-info.txt"
echo "FLOW OK"
