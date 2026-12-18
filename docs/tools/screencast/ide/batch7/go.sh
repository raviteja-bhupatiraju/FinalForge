#!/bin/bash
# run a chapter command in the background, retry while dn1 has no free display or refuses the connection.
# usage: go.sh <SC_HOME> <log> <run.sh args...>   e.g. go.sh screencast-ide7c /tmp/x.log ide dry 60 --no-lint
home=$1; log=$2; shift 2
cd "$(dirname "$0")/../.."
for i in 1 2 3 4 5 6 7 8; do
  SC_HOME=$home ./run.sh "$@" > "$log" 2>&1 && exit 0
  grep -q "no free X display\|Connection reset\|timed out\|rsync error" "$log" || exit 1
  sleep 20
done
