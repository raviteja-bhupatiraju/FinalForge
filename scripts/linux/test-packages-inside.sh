#!/bin/bash
name=$1
exec > /tmp/pk.log 2>&1
set -x
case $name in
  debian) apt-get update -qq; apt-get install -y /dist/final-forge_0.1.0_amd64.deb fonts-dejavu-core; dpkg -s final-forge | grep -E "^(Status|Depends)";;
  fedora) dnf install -y /dist/final-forge-0.1.0-1.x86_64.rpm dejavu-sans-fonts; rpm -qi final-forge | head -3; rpm -qR final-forge | head;;
  arch) pacman-key --init; pacman-key --populate archlinux; pacman -Sy --noconfirm archlinux-keyring; pacman-key --populate archlinux; pacman -Su --noconfirm; pacman -U --noconfirm --needed /dist/final-forge-0.1.0-1-x86_64.pkg.tar.zst; pacman -S --noconfirm --needed ttf-dejavu; pacman -Qi final-forge | grep -E "Depends|Optional" -A3;;
esac
echo "INSTALLED $?"
which final-forge; ls /usr/share/applications/final-forge.desktop /usr/share/icons/hicolor/48x48/apps/final-forge.png /usr/share/mime/packages/final-forge.xml /usr/lib/final-forge | head -12
update-desktop-database -q 2>/dev/null; desktop-file-validate /usr/share/applications/final-forge.desktop 2>&1 | head -3
final-forge --sysdeps gtk3 compiler | head -3
CCL_PATH= final-forge --sync-ccl /tmp 2>&1 | head -3
touch /ready
mkdir -p /root/empty
(sleep 25; echo "exec Check Dependencies"; sleep 40; echo quit) | XDG_CURRENT_DESKTOP=${FAKE_DESKTOP:-GNOME} timeout 100 final-forge --widgetset=gtk --stdin-commands > /tmp/ide.out 2>&1
echo "IDE EXIT $?"; tail -5 /tmp/ide.out
touch /done; sleep 300
