#!/bin/bash
# A commit by you in the clone, made outside the IDE (a line appended to LOCAL.txt).  usage: localcommit.sh <clone> "<message>"
set -e
cd "$1"
printf '%s\n' "$2" >> LOCAL.txt
git add LOCAL.txt
git -c user.name="Dana Reyes" -c user.email="dana@example.com" commit -qm "$2"
