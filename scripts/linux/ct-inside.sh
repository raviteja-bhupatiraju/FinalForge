#!/bin/bash
# Runs inside a container of scripts/linux/test-containers.sh: the IDE's install command for the missing tools,
# then the IDE on the shared X display.
name=$1; fonts=$2
exec > /tmp/ct.log 2>&1
set -x
# Test scaffolding: the Arch image is old, so its databases are stale (the IDE says so); a user would have updated.
[ "$name" = arch ] && { pacman-key --init >/dev/null 2>&1; pacman-key --populate archlinux >/dev/null 2>&1; pacman -Sy --noconfirm archlinux-keyring >/dev/null 2>&1; pacman-key --populate archlinux >/dev/null 2>&1; pacman -Su --noconfirm >/dev/null 2>&1; }
/ide/final-forge --sysdeps | head -5
/ide/final-forge --sysdeps --size --run gtk3 xdg-utils cmake ninja compiler git
echo "EXIT $?"
# Fonts are test scaffolding only (a desktop has them).
case $name in
  debian) apt-get install -y $fonts >/dev/null 2>&1 ;;
  fedora) dnf install -y $fonts >/dev/null 2>&1 ;;
  arch) pacman -S --needed --noconfirm $fonts >/dev/null 2>&1 ;;
esac
/ide/final-forge --sysdeps gtk3 cmake ninja compiler git
cmake --version | head -1; ls /usr/lib*/libgtk-3.so.0 /usr/lib/*/libgtk-3.so.0 2>/dev/null
mkdir -p /root/proj/src /root/empty
cat > /root/proj/Cargo.toml <<TOML
[package]
name = "demo"
version = "0.1.0"
edition = "2021"
TOML
echo 'fn main() { println!("hi"); }' > /root/proj/src/main.rs
touch /ready
(sleep 30; echo "exec ${GUI_CMD:-Check Dependencies}"; sleep 40; echo quit) | XDG_CURRENT_DESKTOP=${FAKE_DESKTOP:-GNOME} timeout 120 /ide/final-forge --widgetset=gtk --stdin-commands > /tmp/ide.out 2>&1
echo "IDE EXIT $?"
tail -20 /tmp/ide.out
touch /done
sleep 600
