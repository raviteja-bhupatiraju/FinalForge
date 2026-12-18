#!/usr/bin/env bash
# Builds an AppDir (the input of appimagetool) from the portable tree that scripts/package-linux.sh stages.
#
#   scripts/linux/make-appdir.sh TREE APPDIR
#
#   TREE    the portable layout (bin/, lib/, share/): what the .deb installs under /usr
#   APPDIR  the AppDir to create (removed first)
#
# Names come from scripts/linux/app.env (or the environment: the shell tests set them).  Needs only coreutils.
# The result:
#   AppRun                          shell launcher: checks GTK 3, then execs usr/bin/<bin> (APPDIR is exported)
#   <id>.desktop, <id>.png, .DirIcon   what appimagetool wants at the top (with X-AppImage-Version)
#   usr/{bin,lib,share}/...         the same files as the deb (the IDE finds lib/<id> relative to its executable)
# AppRun honors FINAL_FORGE_APPIMAGE_SELFTEST=1: it prints what it found and exits 0 without starting the IDE.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ -z "${APP_ID:-}" ]; then
  # shellcheck disable=SC1091
  source "$here/app.env"
fi
TREE="${1:?usage: make-appdir.sh TREE APPDIR}"; APPDIR="${2:?usage: make-appdir.sh TREE APPDIR}"
[ -x "$TREE/bin/$APP_BIN" ] || { echo "make-appdir: no executable $TREE/bin/$APP_BIN" >&2; exit 1; }

rm -rf "$APPDIR"; mkdir -p "$APPDIR/usr"
cp -a "$TREE/bin" "$TREE/lib" "$TREE/share" "$APPDIR/usr/"

# Icon: the 256 px one made by package-linux.sh, else the repository's pre-rendered one.
ICON256="$APPDIR/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
if [ ! -f "$ICON256" ] && [ -n "${ICON_FALLBACK:-}" ] && [ -f "$ICON_FALLBACK" ]; then
  mkdir -p "$(dirname "$ICON256")"; cp "$ICON_FALLBACK" "$ICON256"
fi
[ -f "$ICON256" ] || { echo "make-appdir: no 256x256 icon ($ICON256)" >&2; exit 1; }
cp "$ICON256" "$APPDIR/$APP_ID.png"
cp "$ICON256" "$APPDIR/.DirIcon"

# The desktop entry: the deb's, plus the AppImage version (and no TryExec: the binary is not on the PATH).
DESKTOP_SRC="$APPDIR/usr/share/applications/$APP_ID.desktop"
[ -f "$DESKTOP_SRC" ] || { echo "make-appdir: no desktop file $DESKTOP_SRC" >&2; exit 1; }
grep -v '^TryExec=' "$DESKTOP_SRC" > "$APPDIR/$APP_ID.desktop"
printf 'X-AppImage-Name=%s\nX-AppImage-Version=%s\n' "$APP_NAME" "$APP_VERSION" >> "$APPDIR/$APP_ID.desktop"
cp "$APPDIR/$APP_ID.desktop" "$DESKTOP_SRC"

# AppRun.  GTK 3 is loaded at run time with dlopen and is NOT bundled (see docs/src/guides/linux.markdown).
cat > "$APPDIR/AppRun" <<APPRUN
#!/bin/sh
# Final Forge AppImage launcher (made by scripts/linux/make-appdir.sh).
HERE="\$(dirname "\$(readlink -f "\$0")")"
export APPDIR="\${APPDIR:-\$HERE}"
BIN="\$HERE/usr/bin/$APP_BIN"

have_gtk() {
  if command -v ldconfig >/dev/null 2>&1 && ldconfig -p 2>/dev/null | grep -q 'libgtk-3\.so\.0'; then return 0; fi
  for d in /usr/lib /usr/lib64 /usr/lib/x86_64-linux-gnu /usr/lib/aarch64-linux-gnu /lib64 /lib/x86_64-linux-gnu; do
    [ -e "\$d/libgtk-3.so.0" ] && return 0
  done
  return 1
}

gtk=yes; have_gtk || gtk=no
if [ "\${FINAL_FORGE_APPIMAGE_SELFTEST:-}" = 1 ]; then
  echo "AppRun: $APP_NAME $APP_VERSION"
  echo "AppRun: APPDIR=\$APPDIR"
  echo "AppRun: binary=\$BIN (\$( [ -x "\$BIN" ] && echo executable || echo MISSING ))"
  echo "AppRun: gtk3=\$gtk"
  exit 0
fi
if [ "\$gtk" = no ]; then
  msg="$APP_NAME needs GTK 3 on this system (Debian/Ubuntu: libgtk-3-0t64, Fedora: gtk3, Arch: gtk3, openSUSE: libgtk-3-0)."
  echo "\$msg" >&2
fi
exec "\$BIN" "\$@"
APPRUN
chmod 0755 "$APPDIR/AppRun"
echo "AppDir: $APPDIR"
