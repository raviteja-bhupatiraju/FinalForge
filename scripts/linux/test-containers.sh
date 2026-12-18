#!/bin/bash
# Starts a container (debian|fedora|arch) that installs missing tools with the IDE's own command, then runs the IDE on
# the shared X display :14 (start Xvnc :14 and a window manager first; screenshots with scrot on the host).
# Usage: scripts/linux/test-containers.sh debian   (BIN=path/to/final-forge to test another build)
here=$(cd "$(dirname "$0")" && pwd)
# ct.sh <name: debian|fedora|arch|suse> : installs deps with the IDE's own command in a container, then starts the IDE on :14
name=$1; shift
BIN=${BIN:-$here/../../target-linux/debug/final-forge}
case $name in
  debian) img=docker.io/library/debian:stable; fonts=fonts-dejavu-core ;;
  fedora) img=registry.fedoraproject.org/fedora:latest; fonts=dejavu-sans-fonts ;;
  arch) img=quay.io/toolbx/arch-toolbox:latest; fonts=ttf-dejavu ;;
esac
mkdir -p /tmp/lane-sd/out
podman rm -f ct-$name >/dev/null 2>&1
podman run -d --name ct-$name --memory 8g -v /tmp/.X11-unix:/tmp/.X11-unix -e DISPLAY=:14 -e NO_AT_BRIDGE=1 -e HOME=/root -v $(dirname $BIN):/ide:ro -v $here/ct-inside.sh:/ct-inside.sh:ro $img bash /ct-inside.sh $name $fonts "$@" >/dev/null
