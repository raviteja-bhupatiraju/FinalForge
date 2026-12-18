#!/bin/bash
# A blank form in the designer (for looking at the form surface's edges): repro-blank.sh [display]
. "$(dirname "$0")/lib.sh"
shot_init "${1:-62}" repro
mkdir -p "$SHOT_WORK/blank"
shot_ide "$SHOT_WORK/blank"
send "open Form1.rfm" 2500
snap "Final Forge" blank-form
shot_done
