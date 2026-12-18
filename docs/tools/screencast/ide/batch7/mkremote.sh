#!/bin/bash
# A bare remote for the push and pull chapters, and the project's commits pushed to it.  usage: mkremote.sh <project folder> <bare folder>
set -e
[ -e "$2" ] && mv "$2" "$2.old-$(date +%s)"
git init -q --bare -b main "$2"
cd "$1"
git remote add origin "$2"
git push -q -u origin main
