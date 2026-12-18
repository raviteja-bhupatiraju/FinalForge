#!/bin/bash
# The shared repository for the remotes chapter: the To Do sample with two commits, in a bare `origin`, plus a second small repository.
# usage: mkseed.sh <sample folder> <origin.git> <scratch folder>
set -e
for d in "$2" "$3" /tmp/Projects/mei /tmp/Projects/shared; do [ -e "$d" ] && mv "$d" "$d.old-$(date +%s)"; done
mkdir -p "$3"
cp -r "$1/." "$3/"
cd "$3"
git init -q -b main
git config user.name "Mei Tanaka"
git config user.email "mei.tanaka@example.com"
echo "Notes for the To Do sample" > NOTES.txt
git add -A && git commit -qm "Start the To Do sample"
sed -i 's/Nothing to do. Type a task/Nothing to do. Add a task/' src/main_form.rs
git commit -qam "Say Add a task when the list is empty"
git init -q --bare -b main "$2"
git remote add origin "$2"
git push -q -u origin main
