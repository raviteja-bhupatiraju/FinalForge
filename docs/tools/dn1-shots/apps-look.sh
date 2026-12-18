#!/bin/bash
# Shots of CCL sample programs running under Wine (gallery light/dark, Charts page, the To Do app), headless on dn1.
# The exes are cross-built first (cargo xwin; see build_apps below) into $APPS_TARGET.
#   apps-look.sh [display-number] [shot names...]
. "$(dirname "$0")/lib.sh"
D=${1:-66}; shift
ONLY=" $* "
want() { [ "$ONLY" = "  " ] || [[ "$ONLY" == *" $1 "* ]]; }
shot_init "$D" apps
SRC=${SRC:-$HOME/code/RustStudio-winbuild}
APPS_TARGET=${APPS_TARGET:-$HOME/code/targets/shot-samples}
EXE_DIR=$APPS_TARGET/x86_64-pc-windows-msvc/release

# Cross-builds a sample (fast profile) when its exe is missing.
build_app() {   # <sample>
  [ -f "$EXE_DIR/ccl-$1.exe" ] && return 0
  ( . ~/.cargo/env 2>/dev/null; export PATH=$(ls -d /usr/lib/llvm-*/bin | sort -V | tail -1):$PATH
    export CARGO_TARGET_DIR=$APPS_TARGET CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=1
    cd "$SRC/samples/$1" && cargo xwin build --release --target x86_64-pc-windows-msvc )
}

# Starts an exe under Wine in the shot display (fresh profile); $2... are its arguments.
start_app() {
  pkill -f "wine.*ccl-" 2>/dev/null; wineserver -k 2>/dev/null; sleep 1
  local roam; roam=$(echo "$WINEPREFIX"/drive_c/users/*/AppData/Roaming | cut -d' ' -f1)
  [ -d "$roam" ] || { wineboot -u >/dev/null 2>&1; roam=$(echo "$WINEPREFIX"/drive_c/users/*/AppData/Roaming | cut -d' ' -f1); }
  rm -rf "$roam/ccl-todo"
  [ -n "${APP_PREPARE:-}" ] && "$APP_PREPARE" "$roam"
  local exe=$1; shift
  ( cd "${APP_CWD:-$SHOT_WORK}" && setsid wine "$exe" "$@" >"$SHOT_WORK/app.log" 2>&1 </dev/null & ) ; sleep 1
}

# Clicks at window coordinates (x, y) of the window titled $1 (wine learns the window's place from X).
click_in() {   # <title> <x> <y>
  local w X Y; w=$(find_window "$1") || return 1
  eval "$(xdotool getwindowgeometry --shell "$w")"
  xdotool mousemove $((X+$2-3)) $((Y+$3)); sleep 0.4; xdotool mousemove $((X+$2)) $((Y+$3)); sleep 0.4; xdotool click 1; sleep 1.5
}

for s in gallery todo; do build_app $s || echo "WARN: build of $s failed" >&2; done

if want gallery-light || want gallery-dark || want gallery-charts-dark; then
  for style in "Windows11 Light:light" "Windows11 Dark:dark"; do
    st=${style%%:*}; th=${style##*:}
    want "gallery-$th" || { [ $th = dark ] && want gallery-charts-dark; } || continue
    APP_CWD=$SRC/samples/gallery start_app "$EXE_DIR/ccl-gallery.exe" --style "$st"
    wait_window "CCL Component Gallery" 40 >/dev/null || { echo "WARN: no gallery window" >&2; continue; }
    sleep 4
    want "gallery-$th" && snap "CCL Component Gallery" "gallery-$th" 1600
    if [ $th = dark ] && want gallery-charts-dark; then
      click_in "CCL Component Gallery" 471 121   # the Charts category tab
      snap "CCL Component Gallery" gallery-charts-dark 1600
    fi
  done
fi

if want app-todo; then
  prep() { printf '[x] Install Final Forge\n[x] Open the To Do sample\n[ ] Add a Clear button\n[ ] Build an installer\n' > "$1/ccl-todo/todo.txt"; }
  APP_PREPARE=todo_prep
  todo_prep() { mkdir -p "$1/ccl-todo"; prep "$1"; }
  start_app "$EXE_DIR/ccl-todo.exe"
  sleep 4; snap "To Do" app-todo 1600
fi
pkill -f "wine.*ccl-" 2>/dev/null
shot_done
echo "shots in $SHOTS_OUT"
