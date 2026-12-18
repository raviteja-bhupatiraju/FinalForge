#!/usr/bin/env bash
# Tests of the AppImage packaging, with a tiny stand-in program instead of the IDE (the real release build takes very long).
#
#   scripts/linux/test-appimage.sh            AppDir generation (scripts/linux/make-appdir.sh): needs only bash and coreutils
#                                           (Git-Bash on Windows is fine)
#   scripts/linux/test-appimage.sh --docker   the same, then scripts/package-linux.sh --no-build --only deb,appimage
#   scripts/linux/test-appimage.sh --wsl [distro]   (in a Debian container / in WSL) with a stand-in binary: downloads
#                                           appimagetool, builds the .deb and the .AppImage, checks the ELF + AI magic,
#                                           extracts the AppImage and runs its AppRun.  Needs internet.
# Exit status 0 = all passed.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$here/../.." && pwd)"
pass=0; fail=0
ok()   { pass=$((pass+1)); echo "  ok    $1"; }
bad()  { fail=$((fail+1)); echo "  FAIL  $1" >&2; }
check() { if eval "$2"; then ok "$1"; else bad "$1  [$2]"; fi; }

# a stand-in portable tree
standin_tree() {  # $1 = dir
  mkdir -p "$1/bin" "$1/lib/final-forge/ccl" "$1/share/applications" "$1/share/icons/hicolor/256x256/apps" "$1/share/metainfo"
  printf '#!/bin/sh\necho "stand-in final-forge $*"\n' > "$1/bin/final-forge"; chmod +x "$1/bin/final-forge"
  echo x > "$1/lib/final-forge/ccl/Cargo.toml"
  cp "$ROOT/crates/final-forge/assets/final-forge-256.png" "$1/share/icons/hicolor/256x256/apps/final-forge.png"
  printf '[Desktop Entry]\nType=Application\nName=Final Forge\nExec=final-forge %%F\nTryExec=final-forge\nIcon=final-forge\nCategories=Development;IDE;\n' > "$1/share/applications/final-forge.desktop"
  echo '<component/>' > "$1/share/metainfo/io.github.ruststudio.FinalForge.metainfo.xml"
}

appdir_tests() {
  echo "AppDir generation"
  local w; w=$(mktemp -d); standin_tree "$w/tree"
  bash "$here/make-appdir.sh" "$w/tree" "$w/AppDir" >/dev/null; check "make-appdir exits 0" "[ \$? = 0 ]"
  local A="$w/AppDir"
  check "usr/bin/final-forge is executable" "[ -x '$A/usr/bin/final-forge' ]"
  check "usr/lib/final-forge/ccl is copied" "[ -f '$A/usr/lib/final-forge/ccl/Cargo.toml' ]"
  check "AppRun is executable" "[ -x '$A/AppRun' ]"
  check "top-level icon and .DirIcon exist" "[ -s '$A/final-forge.png' ] && [ -s '$A/.DirIcon' ]"
  check "icon is a PNG" "head -c 8 '$A/final-forge.png' | od -An -tx1 | grep -q '89 50 4e 47'"
  check "desktop has X-AppImage-Version=0.1.0" "grep -q '^X-AppImage-Version=0.1.0\$' '$A/final-forge.desktop'"
  check "desktop keeps Exec and Icon" "grep -q '^Exec=final-forge %F' '$A/final-forge.desktop' && grep -q '^Icon=final-forge\$' '$A/final-forge.desktop'"
  check "desktop has no TryExec" "! grep -q '^TryExec' '$A/final-forge.desktop'"
  check "metainfo is in usr/share/metainfo" "[ -f '$A/usr/share/metainfo/io.github.ruststudio.FinalForge.metainfo.xml' ]"
  check "AppRun parses (sh -n)" "sh -n '$A/AppRun'"
  local out; out=$(FINAL_FORGE_APPIMAGE_SELFTEST=1 sh "$A/AppRun" 2>&1); check "AppRun --selftest exits 0" "[ \$? = 0 ]"
  check "selftest names the binary" "echo \"\$out\" | grep -q 'binary=.*usr/bin/final-forge (executable)'"
  check "selftest exports APPDIR" "echo \"\$out\" | grep -q 'APPDIR=$A'"
  out=$(sh "$A/AppRun" a "b c" 2>&1); check "AppRun passes arguments to the binary" "echo \"\$out\" | grep -q 'stand-in final-forge a b c'"
  # failure cases
  rm -rf "$w/bad"; mkdir -p "$w/bad/bin"
  bash "$here/make-appdir.sh" "$w/bad" "$w/AppDir2" >/dev/null 2>&1; check "missing binary is an error" "[ \$? != 0 ]"
  rm "$w/tree/share/icons/hicolor/256x256/apps/final-forge.png"
  bash "$here/make-appdir.sh" "$w/tree" "$w/AppDir3" >/dev/null 2>&1; check "missing icon is an error" "[ \$? != 0 ]"
  ICON_FALLBACK="$ROOT/crates/final-forge/assets/final-forge-256.png" bash "$here/make-appdir.sh" "$w/tree" "$w/AppDir4" >/dev/null 2>&1; check "ICON_FALLBACK repairs a missing icon" "[ \$? = 0 ] && [ -s '$w/AppDir4/final-forge.png' ]"
  rm -rf "$w"
}

docker_test() {
  local rt=docker; command -v docker >/dev/null 2>&1 || rt=podman
  echo "Full flow in a Debian container ($rt): package-linux.sh --no-build --only deb,appimage"
  local rpath="$ROOT"; command -v cygpath >/dev/null 2>&1 && rpath=$(cygpath -m "$ROOT")
  MSYS_NO_PATHCONV=1 $rt run --rm -v "$rpath:/repo:ro" debian:12-slim bash -c '
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq >/dev/null && apt-get install -y -qq python3 python3-pil curl ca-certificates file >/dev/null &&
    bash /repo/scripts/linux/test-appimage-flow.sh /repo /tmp/work' && ok "container flow" || bad "container flow"
}

wsl_test() {  # $1 = distro (default: the default one); needs python3+Pillow, curl, dpkg-deb, internet in it
  export MSYS_NO_PATHCONV=1  # Git-Bash must not rewrite the Linux paths below
  local d=(); [ -z "${1:-}" ] || d=(-d "$1")
  echo "Full flow in WSL ${1:-default}: package-linux.sh --no-build --only deb,appimage"
  local rp; rp=$(wsl.exe "${d[@]}" wslpath -a "$(cygpath -m "$ROOT")" | tr -d '')
  local w="/tmp/final-forge-appimage-test"
  wsl.exe "${d[@]}" bash -c "rm -rf $w; mkdir -p $w" && wsl.exe "${d[@]}" bash "$rp/scripts/linux/test-appimage-flow.sh" "$rp" "$w" && ok "WSL flow" || bad "WSL flow"
  wsl.exe "${d[@]}" bash -c "rm -rf $w" || true
}

appdir_tests
case "${1:-}" in --docker) docker_test ;; --wsl) wsl_test "${2:-}" ;; esac
echo "passed: $pass, failed: $fail"
[ "$fail" = 0 ]
