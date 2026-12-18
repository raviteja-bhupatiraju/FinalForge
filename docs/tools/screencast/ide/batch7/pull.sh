#!/bin/bash
# fetch snaps of chapter $1 into the scratchpad, scaled to 1600 wide: pull.sh 54 a b c
S=/tmp/claude-1000/-mnt-c-Code-FinalForge/b3fb71ed-9fb6-413b-8fcf-ef609bcf0561/scratchpad/ide7; ch=$1; shift
for n in "$@"; do scp -q dn1:${H:-screencast-ide7}/work/ide/$ch/$n.png $S/$ch-$n.png && magick $S/$ch-$n.png -resize 1600x $S/$ch-$n.s.png; done
