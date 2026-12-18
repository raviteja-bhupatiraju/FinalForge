#!/bin/bash
# The README's seven screenshots with the native Linux build (see README.md beside this file).
#   bash shots.sh                       # every scene
#   bash shots.sh ide-overview data-diagram
set -u
source "$(dirname "$0")/lib.sh"

ONLY=" $* "
want() { [ "$ONLY" = "  " ] && return 0; local n; for n in "$@"; do case "$ONLY" in *" $n "*) return 0 ;; esac; done; return 1; }

# Narrow docks for an 880-pixel-wide IDE: bottom, left, right, left dock, right dock.
NARROW="feature.layout.edit.sizes=0,226,166,216,236"
# The document area (tabs and editor) of a 1400 x 920 IDE window: x y w h (as in win-shots).
DOC="344 48 838 868"

shot_init
trap shot_done EXIT

if want ide-overview; then
  p=$(copy_sample todo)
  SHOT_SETTINGS=$NARROW ide_start "$p" 880 640
  send "select AddButton" 2000
  snap "Final Forge" ide-overview
fi

if want designer-gallery; then
  p=$(copy_sample gallery)
  ide_start "$p" 1400 920
  sleep 4
  send "select Pages" 2000
  snap "Final Forge" designer-gallery-full
  snap "Final Forge" designer-gallery 344 48 838 700
fi

if want class-diagram; then
  p=$(copy_sample docs-gen docs-gen "$REPO/docs/gen")
  ide_start "$p" 1400 920
  send "edit src/components.rs 1" 3000
  send "exec Class Diagram" 8000
  snap "Final Forge" class-diagram-full
  snap "Final Forge" class-diagram $DOC
fi

if want craw-form-designer; then
  p=$PROJ_ROOT/login; move_aside "$p"
  python3 "$TOOLS/../dn1-shots/craw-login.py" "$p" "$REPO/crates/forge-lang-craw/src/lang/craw_forms.rs"
  SHOT_SETTINGS=$NARROW ide_start "$p" 880 640
  send "edit main.crawform 1" 5000
  sleep 20   # the craw language server (debug build) starts
  snap "Final Forge" craw-form-designer
fi

# The Harbor Foods sample database (built by the data package, libccl_data.so beside the IDE).
if want data-diagram bindings-manager; then
  p=$(copy_sample todo)
  ide_start "$p" 1400 920
  send "exec Add Sample Database" 3000
  wait_no_small 300 || log "WARN: the sample database is still being made"
  sleep 3
  send "exec Database Explorer" 2000
  if want data-diagram; then
    send "dbselect Harbor Foods" 1000
    send "exec Show the Data Diagram" 10000
    snap "Final Forge" data-diagram-full
    snap "Final Forge" data-diagram $DOC
    send "exec Close Tab" 2000
  fi
  if want bindings-manager; then
    send "saveall" 1500
    cp "$TOOLS/../dn1-shots/data1-live.rfm" "$p/src/live.rfm"
    send "open $p/src/live.rfm" 6000
    send "select NameLabel" 800
    send "bind Caption CustomersSource nickname" 1500
    send "exec Bindings Manager" 6000
    FIND_SMALLEST=1 snap "Bindings Manager" bindings-manager-full
    FIND_SMALLEST=1 snap "Bindings Manager" bindings-manager 10 0 880 600
  fi
fi

if want terminal-ide; then
  WORK=$WORK bash "$TOOLS/tui.sh"
fi

ide_stop
for n in ide-overview designer-gallery class-diagram bindings-manager data-diagram craw-form-designer terminal-ide; do
  [ -f "$OUT/$n.png" ] && optimize_png "$OUT/$n.png"
done
log "Shots are in $OUT; scratch (not removed): $WORK $PROJ_ROOT"
