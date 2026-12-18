#!/bin/bash
# vsheet.sh <mp4> <out name> t1 t2 t3 t4   (times in the video, seconds): a 2x2 sheet of frames, to look at with the Read tool
S=/tmp/claude-1000/-mnt-c-Code-FinalForge/b3fb71ed-9fb6-413b-8fcf-ef609bcf0561/scratchpad/ide7; mp4=$1; out=$2; shift 2
i=0; files=()
for t in "$@"; do i=$((i+1)); ffmpeg -loglevel error -y -ss "$t" -i "$mp4" -frames:v 1 -vf scale=1600:-1 "$S/$out-$i.png"; files+=("$S/$out-$i.png"); done
magick montage "${files[@]}" -tile 2x2 -geometry 800x450+2+2 "$S/$out.png"
