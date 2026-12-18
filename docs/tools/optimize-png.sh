#!/usr/bin/env bash
# Makes screenshots small: strips metadata, limits the width and reduces the
# colors (UI screenshots have few) with ImageMagick, keeping the result only
# when it is smaller.   Usage: docs/tools/optimize-png.sh file.png... [--width N]
set -euo pipefail
width=1400
files=()
while [ $# -gt 0 ]; do
  case "$1" in
    --width) width="$2"; shift 2 ;;
    *) files+=("$1"); shift ;;
  esac
done
for f in "${files[@]}"; do
  tmp="$(mktemp --suffix=.png)"
  convert "$f" -resize "${width}x>" -strip +dither -colors 128 -define png:compression-level=9 "PNG8:$tmp"
  if [ "$(stat -c %s "$tmp")" -lt "$(stat -c %s "$f")" ]; then mv "$tmp" "$f"; else rm -f "$tmp"; fi
  printf '%s: %s bytes\n' "$f" "$(stat -c %s "$f")"
done
