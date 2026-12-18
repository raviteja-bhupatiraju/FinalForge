#!/bin/bash
# A colleague pushes a commit to origin: a line appended to NOTES.txt.  usage: colleague.sh <origin> <their clone> "<note>"
set -e
[ -d "$2/.git" ] || { git clone -q "$1" "$2"; git -C "$2" config user.name "Mei Tanaka"; git -C "$2" config user.email "mei.tanaka@example.com"; }
cd "$2"
git pull -q --ff-only
printf '%s\n' "$3" >> NOTES.txt
git add NOTES.txt && git commit -qm "Notes: $3"
git push -q
