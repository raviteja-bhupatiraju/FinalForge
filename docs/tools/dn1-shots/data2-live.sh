#!/bin/bash
# Interactive helper for building data2.sh (kept running between calls):
#   data2-live.sh start            # Xvnc + IDE with the sample database added, detached
#   data2-live.sh send "cmd" [ms]  # one stdin command
#   data2-live.sh snap "title" name
#   data2-live.sh click X Y | dclick X Y | rclick X Y | key K | type TEXT | stop
. "$(dirname "$0")/data2-lib.sh"
IDE_EXE=${IDE_EXE_LIVE:-$HOME/code/RustStudio-winbuild/installer/stage/final-forge.exe}
SHOT_DISPLAY=:65; SHOT_NAME=data2; SHOT_WORK=/tmp/shots-work/data2; SHOTS_OUT=$HOME/shots-out/data2
export DISPLAY=$SHOT_DISPLAY WINEPREFIX=$HOME/.wine-shots-data2 WINEDEBUG=-all; CMDS=$SHOT_WORK/cmds.txt
c=$1; shift
case $c in
  start)
    if [ -z "$LIVE_CHILD" ]; then LIVE_CHILD=1 setsid nohup bash "$0" start >/tmp/live.log 2>&1 </dev/null & exit 0; fi
    shot_init 65 data2; proj=$(data2_project); shot_ide "$proj"
    sleep 4
    echo ready; sleep 36000 ;;
  send) send "$@" ;;
  snap) snap "$@" ;;
  tree) python3 "$MCP_PY" "$MCP_PORT" tree "$@" ;;
  mcp) mcp "$@" ;;
  click) click "$@" ;;
  dclick) dclick "$@" ;;
  rclick) rclick "$@" ;;
  key) xdotool key "$@" ;;
  type) xdotool type --delay 30 "$1" ;;
  stop) ide_stop; pkill -f "Xvnc :65 "; pkill -f "data2-live.sh start" ;;
esac
