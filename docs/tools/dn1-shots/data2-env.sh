#!/bin/bash
# The environment of a running data2-live.sh session, for snippets: . data2-env.sh; send ...; snap ...; click ...
. "$(dirname "${BASH_SOURCE[0]}")/data2-lib.sh"
IDE_EXE=${IDE_EXE_LIVE:-$HOME/code/RustStudio-winbuild/installer/stage/final-forge.exe}
SHOT_DISPLAY=:65; SHOT_NAME=data2; SHOT_WORK=/tmp/shots-work/data2; SHOTS_OUT=$HOME/shots-out/data2
export DISPLAY=$SHOT_DISPLAY WINEPREFIX=$HOME/.wine-shots-data2 WINEDEBUG=-all; CMDS=$SHOT_WORK/cmds.txt
