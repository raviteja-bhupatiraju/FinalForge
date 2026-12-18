#!/bin/bash
# A branch `topic` with one commit by a colleague (a new file, so it applies cleanly anywhere).  usage: mkside.sh <project folder> <scratch clone folder>
set -e
[ -e "$2" ] && mv "$2" "$2.old-$(date +%s)"
git clone -q "$1" "$2"
cd "$2"
git config user.name "Sam Okafor"
git config user.email "sam.okafor@example.com"
git checkout -q -b topic
printf 'Release checklist\n- update the About text\n- tag the release\n' > RELEASE.txt
git add RELEASE.txt && git commit -qm "Add a release checklist"
cd "$1" && git fetch -q "$2" topic:topic
