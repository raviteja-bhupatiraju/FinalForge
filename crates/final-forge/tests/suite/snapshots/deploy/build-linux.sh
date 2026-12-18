#!/usr/bin/env bash
# Made by Final Forge (Project > Deployment): builds the Linux packages of Todo App.
# Usage: bash build-linux.sh build [alpine_env build_apk] deb rpm appimage
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT="$(dirname "$HERE")"
PROJECT=/mnt/PROJECT
EXE=todo-app
PKG=todo-app
APPID=com.example.todo_app
DEB=todo-app_1.2.0_amd64.deb
RPM=todo-app-1.2.0-1.x86_64.rpm
APPIMAGE=Todo_App-1.2.0-x86_64.AppImage
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-~/.cache/final-forge/target/todo-app}"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR/#\~/$HOME}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
need() { command -v "$1" >/dev/null 2>&1 || { echo "MISSING $1: $2" >&2; exit 3; }; }
sign() { :; }
build() {
  cd "$PROJECT"
  echo 'Building: ${FINAL_FORGE_CARGO:-cargo} build --release --color=never'
  ${FINAL_FORGE_CARGO:-cargo} build --release --color=never
  install -Dm755 "$CARGO_TARGET_DIR/release/todo-app" "$HERE/bin/$EXE"
}
ALPINE="${FINAL_FORGE_ALPINE:-~/.cache/final-forge/alpine}"
ALPINE="${ALPINE/#\~/$HOME}"
alpine_run() {
  need unshare "install util-linux"
  local rest="${PROJECT#/}"
  local top="/${rest%%/*}"
  case "$top" in /|/bin|/dev|/etc|/lib|/lib64|/proc|/root|/run|/sbin|/sys|/usr|/var) top="$PROJECT";; esac
  mkdir -p "$ALPINE/root$top"
  local env=(HOME=/root TERM=dumb PATH=/root/.cargo/bin:/usr/sbin:/usr/bin:/sbin:/bin PROJECT="$PROJECT")
  [ -z "${CARGO_BUILD_JOBS:-}" ] || env+=(CARGO_BUILD_JOBS="$CARGO_BUILD_JOBS")
  unshare -rmpf --propagation private sh -c 'R="$1"; T="$2"; shift 2; mount --rbind /dev "$R/dev" && mount -t proc proc "$R/proc" && mount --rbind "$T" "$R$T" && exec chroot "$R" /usr/bin/env -i "$@"' sh "$ALPINE/root" "$top" "${env[@]}" /bin/sh -c "$1"
}
alpine_env() {
  need unshare "install util-linux"
  need curl "install curl"
  if [ ! -f "$ALPINE/root/etc/alpine-release" ]; then
    local url=https://dl-cdn.alpinelinux.org/alpine/latest-stable/releases/x86_64 file sum
    read -r file sum < <(curl -fsSL --retry 2 "$url/latest-releases.yaml" | awk '/flavor: alpine-minirootfs/ {m=1} m && $1 == "file:" {f=$2} m && $1 == "sha256:" {print f, $2; exit}') || true
    [ -n "${sum:-}" ] || { echo "No Alpine minirootfs listed at $url" >&2; exit 1; }
    echo "Downloading $url/$file"
    curl -fsSL --retry 2 -o "$WORK/$file" "$url/$file"
    echo "$sum  $WORK/$file" | sha256sum -c --quiet -
    rm -rf "$ALPINE/root"
    mkdir -p "$ALPINE/root"
    tar --no-same-owner -xzf "$WORK/$file" -C "$ALPINE/root"
    echo "Alpine $(cat "$ALPINE/root/etc/alpine-release") in $ALPINE"
  fi
  cp -L /etc/resolv.conf "$ALPINE/root/etc/resolv.conf"
  # apk cannot give files other owners in a user namespace (a warning, not a failure).
  alpine_run 'apk add -q --no-progress build-base pkgconf gtk+3.0-dev rustup || true; apk info -e build-base pkgconf gtk+3.0-dev rustup >/dev/null || { echo "Alpine could not install: build-base pkgconf gtk+3.0-dev rustup" >&2; exit 1; }
    if [ -x /root/.cargo/bin/cargo ]; then rustup update stable --no-self-update >/dev/null 2>&1 || echo "Rust was not updated (offline?)"; else echo "Installing Rust (rustup)"; rustup-init -y -q --profile minimal --default-toolchain stable --no-modify-path >/tmp/rustup.log 2>&1 || { cat /tmp/rustup.log; exit 1; }; fi
    echo "Alpine $(cat /etc/alpine-release), $(rustc -V)"'
  echo "The Alpine build environment: $(du -sh "$ALPINE" | cut -f1) in $ALPINE"
}
build_apk() {
  cd "$PROJECT"
  echo 'Building in Alpine: cargo build --release --color=never'
  alpine_run 'cd "$PROJECT" && RUSTFLAGS="-C target-feature=-crt-static" CARGO_TARGET_DIR=/build/todo-app cargo build --release --color=never'
  install -Dm755 "$ALPINE/root/build/todo-app/release/todo-app" "$HERE/bin/${EXE}-apk"
}
stage() {
  rm -rf "$WORK/root"
  cp -r "$HERE/root" "$WORK/root"
  find "$WORK/root" -type d -exec chmod 755 {} +
  find "$WORK/root" -type f -exec chmod 644 {} +
  install -Dm755 "$HERE/bin/$EXE" "$WORK/root/usr/bin/$EXE"
}
pkg_deb() {
  need dpkg-deb "install dpkg (pacman -S dpkg, apt install dpkg-dev, dnf install dpkg)"
  stage
  rm -rf "$WORK/root/usr/share/licenses"
  mkdir -p "$WORK/root/DEBIAN"
  cp "$HERE/debian/control" "$HERE/debian/postinst" "$WORK/root/DEBIAN/"
  cp "$HERE/debian/postinst" "$WORK/root/DEBIAN/postrm"
  if [ -f "$HERE/debian/copyright" ]; then install -Dm644 "$HERE/debian/copyright" "$WORK/root/usr/share/doc/$PKG/copyright"; fi
  chmod 755 "$WORK/root/DEBIAN" "$WORK/root/DEBIAN/postinst" "$WORK/root/DEBIAN/postrm"
  chmod 644 "$WORK/root/DEBIAN/control"
  size=$(du -sk --exclude=DEBIAN "$WORK/root" | cut -f1)
  sed -i "s/^Installed-Size: .*/Installed-Size: $size/" "$WORK/root/DEBIAN/control"
  dpkg-deb --root-owner-group -Zxz --build "$WORK/root" "$OUT/$DEB"
  sign "$OUT/$DEB"
  echo "Made $OUT/$DEB"
}
pkg_rpm() {
  need rpmbuild "install rpm (pacman -S rpm-tools, apt install rpm, dnf install rpm-build)"
  stage
  rm -rf "$WORK/root/usr/share/doc"
  rpmbuild -bb --quiet --define "_topdir $WORK/rpmbuild" --define "_rpmdir $WORK/rpms" --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" --define "rootsrc $WORK/root" --target x86_64 "$HERE/$PKG.spec"
  cp "$WORK/rpms/$RPM" "$OUT/$RPM"
  sign "$OUT/$RPM"
  echo "Made $OUT/$RPM"
}
pkg_appimage() {
  need appimagetool "Project > Deployment offers it (it goes in ~/.local/bin), or get it from github.com/AppImage/appimagetool/releases"
  stage
  rm -rf "$WORK/root/usr/share/doc" "$WORK/root/usr/share/licenses"
  mv "$WORK/root" "$WORK/AppDir"
  install -m755 "$HERE/appimage/AppRun" "$WORK/AppDir/AppRun"
  install -m644 "$HERE/appimage/$APPID.desktop" "$WORK/AppDir/$APPID.desktop"
  install -m644 "$WORK/AppDir/usr/share/icons/hicolor/256x256/apps/$PKG.png" "$WORK/AppDir/$PKG.png"
  ln -sf "$PKG.png" "$WORK/AppDir/.DirIcon"
  rm -f "$OUT/$APPIMAGE"
  # No FUSE in WSL and containers: appimagetool (an AppImage itself) unpacks and runs.
  APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 appimagetool --no-appstream "$WORK/AppDir" "$OUT/$APPIMAGE"
  mv "$WORK/AppDir" "$WORK/root"
  sign "$OUT/$APPIMAGE"
  echo "Made $OUT/$APPIMAGE"
}
if [ "${1:-}" = sign ]; then sign "$2"; exit; fi
[ $# -gt 0 ] || set -- build deb rpm appimage
for step in "$@"; do case "$step" in deb|rpm|appimage) "pkg_$step";; *) "$step";; esac; done
