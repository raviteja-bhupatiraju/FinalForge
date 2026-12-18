#!/bin/bash
# Headless screenshot harness for the help, run ON the build server (dn1): the Windows final-forge.exe
# runs under Wine on a private virtual X display (Xvnc), is driven through --stdin-commands, and its
# windows are captured with ImageMagick `import`.  Nothing appears on anyone's screen.
#
#   source lib.sh
#   shot_init <display-number> <name>      # own Xvnc display, Wine prefix and scratch dir; pick numbers
#                                          # no other run uses (the Wine prefix is created on first use)
#   shot_ide <project-dir> [extra args]    # start the IDE (fresh APPDATA) and wait for its main window
#   send "select AddButton" [wait-ms]      # one stdin command (see `help` in the IDE; `exec <menu command>`,
#                                          # `key Ctrl+S`, `edit <file> <line>`...)
#   snap "<window title substring>" name [max-width]   # capture that window to $SHOTS_OUT/name.png
#   snap_root name                         # the whole virtual screen (for popups the title search misses)
#   ide_stop; shot_done
#
# Env: IDE_EXE (default: the fast winbuild exe), SHOTS_OUT (default ~/shots-out/<name>), SHOT_W/SHOT_H
# (virtual screen, default 1920x1080).  The IDE window is resized to IDE_W x IDE_H (default 1400x920, the size
# of the existing screenshots) before the first capture.

IDE_EXE=${IDE_EXE:-$HOME/code/targets/winbuild-fast-x86_64-msvc/x86_64-pc-windows-msvc/release-fast/final-forge.exe}
IDE_W=${IDE_W:-1400}; IDE_H=${IDE_H:-920}

shot_init() {
  SHOT_DISPLAY=:$1; SHOT_NAME=$2
  # A short neutral path: it shows in the status line of shots.
  SHOT_WORK=/tmp/shots-work/$SHOT_NAME; SHOTS_OUT=${SHOTS_OUT:-$HOME/shots-out/$SHOT_NAME}
  mkdir -p "$SHOT_WORK" "$SHOTS_OUT"
  export DISPLAY=$SHOT_DISPLAY WINEPREFIX=$HOME/.wine-shots-$SHOT_NAME WINEDEBUG=-all
  pkill -f "Xvnc $SHOT_DISPLAY " 2>/dev/null; sleep 0.5
  Xvnc "$SHOT_DISPLAY" -geometry "${SHOT_W:-1920}x${SHOT_H:-1200}" -depth 24 -SecurityTypes None >"$SHOT_WORK/xvnc.log" 2>&1 &
  SHOT_XVNC=$!; sleep 2
}

# Windows path of a Linux path (Wine's Z: drive).
winpath() { printf 'Z:%s' "$(echo "$1" | sed 's#/#\\#g')"; }

shot_ide() {
  local proj=$1; shift
  ide_stop
  # A fresh profile each time: Wine takes the roaming folder from its registry (the prefix), not from APPDATA.
  # Wine has no cargo, so the Python package (built on demand) would print a [Package Error] into Messages.
  local roam; roam=$(echo "$WINEPREFIX"/drive_c/users/*/AppData/Roaming | cut -d' ' -f1)
  [ -d "$roam" ] || { wineboot -u >/dev/null 2>&1; roam=$(echo "$WINEPREFIX"/drive_c/users/*/AppData/Roaming | cut -d' ' -f1); }
  rm -rf "$roam/Final Forge"; mkdir -p "$roam/Final Forge"
  # analyzer_start=manual: no "rust-analyzer is not installed, install now?" prompt (it blocks the commands).
  printf 'python_package=off
analyzer_start=manual
' > "$roam/Final Forge/settings.txt"
  # SHOT_SETTINGS: more settings lines (newline separated, e.g. "feature.terminal.shell=cmd") for this run.
  [ -n "${SHOT_SETTINGS:-}" ] && printf '%s\n' "$SHOT_SETTINGS" >> "$roam/Final Forge/settings.txt"
  # PROFILE_HOOK (a function name): called with the settings folder, to seed more of the profile.
  [ -n "${PROFILE_HOOK:-}" ] && "$PROFILE_HOOK" "$roam/Final Forge"
  CMDS=$SHOT_WORK/cmds.txt; : > "$CMDS"
  ( cd "$SHOT_WORK" && \
      setsid bash -c "tail -n +1 -f '$CMDS' | wine '$IDE_EXE' --stdin-commands '$(winpath "$proj")' $* >'$SHOT_WORK/ide.log' 2>&1" </dev/null >/dev/null 2>&1 ) &
  wait_window "Final Forge" 90 >/dev/null || echo "WARN: no Final Forge window" >&2
  dismiss_prompts
  # The IDE sizes itself (an X resize without a window manager is not seen by the toolkit).
  printf 'window %s %s
' "$IDE_W" "$IDE_H" >> "$CMDS"; sleep 3
  # The window opens off-center; a capture of a window that hangs off the screen is cut at the edge.
  local w; w=$(find_window "Final Forge") && xdotool windowmove "$w" 0 0; sleep 1
}

ide_stop() {
  pkill -f "tail -n +1 -f ${SHOT_WORK:-/nonexistent}/cmds.txt" 2>/dev/null
  wineserver -k 2>/dev/null; sleep 1
}

send() { printf '%s\n' "$1" >> "$CMDS"; sleep "$(awk "BEGIN{print ${2:-1500}/1000}")"; }

# The largest visible window whose title contains $1 (wine's helper windows have empty or "Default IME" titles;
# a small prompt titled "Final Forge" must not win over the main window).  FIND_SMALLEST=1: the smallest instead.
find_window() {
  local id best= bestA=-1 g a
  for id in $(xdotool search --onlyvisible --name "$1" 2>/dev/null); do
    g=$(xdotool getwindowgeometry "$id" 2>/dev/null | awk '/Geometry/{print $2}')
    case "$g" in ""|1x1|0x0) continue ;; esac
    a=$(( ${g%x*} * ${g#*x} ))
    if [ -n "${FIND_SMALLEST:-}" ]; then [ "$bestA" -lt 0 ] || [ "$a" -lt "$bestA" ] && { best=$id; bestA=$a; }
    else [ "$a" -gt "$bestA" ] && { best=$id; bestA=$a; }; fi
  done
  [ -n "$best" ] && echo "$best"
}

# Closes the prompts a fresh profile shows at start (rust-analyzer missing...): any window under 700 px wide
# titled "Final Forge" gets Escape (the prompts' No / Cancel).
dismiss_prompts() {
  local id g
  for id in $(xdotool search --onlyvisible --name "Final Forge" 2>/dev/null); do
    g=$(xdotool getwindowgeometry "$id" 2>/dev/null | awk '/Geometry/{print $2}')
    case "$g" in ""|1x1) continue ;; esac
    if [ "${g%x*}" -lt 700 ]; then xdotool windowfocus "$id" key --window "$id" Escape 2>/dev/null; sleep 1; fi
  done
}

wait_window() {
  local t=$((SECONDS + ${2:-20})) w
  while [ $SECONDS -lt $t ]; do w=$(find_window "$1") && { echo "$w"; return 0; }; sleep 0.5; done; return 1
}

snap() {
  local w; w=$(wait_window "$1" 15) || { echo "WARN: $2: no window titled '$1' (have: $(xdotool search --onlyvisible --name . getwindowname %@ 2>/dev/null | sort -u | tr '\n' ';'))" >&2; return 1; }
  import -window "$w" "$SHOTS_OUT/$2.png" && convert "$SHOTS_OUT/$2.png" -resize "${3:-1600}x>" "$SHOTS_OUT/$2.png" && echo "  $2.png"
}

snap_root() { import -window root "$SHOTS_OUT/$1.png" && echo "  $1.png (root)"; }

shot_done() { ide_stop; kill "$SHOT_XVNC" 2>/dev/null; }

# Copy a sample the way the Windows script does: src + Cargo files; CCL named by its repository path.
copy_sample() {   # <sample-name> [from-dir] [repo-dir]
  local from=${2:-$HOME/code/RustStudio-winbuild/samples/$1} repo=${3:-$HOME/code/RustStudio-winbuild} dst=$SHOT_WORK/projects/$1
  rm -rf "$dst"; mkdir -p "$dst"; cp -r "$from/src" "$dst/"
  for f in Cargo.toml Cargo.lock; do [ -f "$from/$f" ] && cp "$from/$f" "$dst/"; done
  sed -i "s#path = \"../..#path = \"$repo#" "$dst/Cargo.toml"
  echo "$dst"
}

# xdotool on THIS display only: click / double click at screen coordinates, type keys into the focused window.
click() { xdotool mousemove "$1" "$2"; sleep 0.2; xdotool click "${3:-1}"; sleep "${4:-0.8}"; }
dclick() { xdotool mousemove "$1" "$2"; sleep 0.2; xdotool click --repeat 2 --delay 120 1; sleep "${3:-1}"; }
xkey() { xdotool key "$@"; sleep 0.8; }
xtype() { xdotool type --delay 40 "$1"; sleep 0.5; }

# The mouse: Wine takes no notice of a pointer that was only warped, it needs real (relative) motion first.
# mclick X Y [button]: move there, jiggle, press.  mdclick: a double click.
mmove() { xdotool mousemove $(( $1 - 3 )) "$2"; sleep 0.25; xdotool mousemove_relative -- 2 0; sleep 0.15; xdotool mousemove_relative -- 1 0; sleep 0.25; }
mclick() { mmove "$1" "$2"; xdotool click "${3:-1}"; sleep "${4:-0.9}"; }
mdclick() { mmove "$1" "$2"; xdotool click --repeat 2 --delay 120 1; sleep "${3:-1}"; }
