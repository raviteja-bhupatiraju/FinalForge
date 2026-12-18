#!/bin/bash
# sheet.sh <chapter> <out> name...   2x2 contact sheet of snaps already pulled (1600x900)
S=/tmp/claude-1000/-mnt-c-Code-FinalForge/b3fb71ed-9fb6-413b-8fcf-ef609bcf0561/scratchpad/ide7; ch=$1; out=$2; shift 2
files=(); for n in "$@"; do files+=("$S/$ch-$n.s.png"); done
magick montage "${files[@]}" -tile 2x2 -geometry 800x450+2+2 "$S/$out.png"
