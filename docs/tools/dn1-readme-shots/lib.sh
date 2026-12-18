#!/bin/bash
# The README's screenshots, taken ON the build server (dn1) with the native Linux build (GTK widgetset), on a private
# virtual X display.  Nothing appears on anyone's screen; nothing is deleted (scratch is listed at the end).
#
#   source lib.sh
#   shot_init                       # own Xvnc (first free :N from 100) + openbox, scratch dir $WORK
#   ide_start <project> [W H]       # the IDE with a fresh private HOME (settings in $HOME/.config/final-forge)
#   send "select AddButton" [ms]    # one --stdin-commands line (`exec <menu command>`, `edit <file> <line>`...)
#   snap "<title>" name [x y w h]   # capture that IDE window (client area, no frame) to $OUT/name.png, optionally
#                                   # cropped (never scaled) to w x h at x,y
#   ide_stop; shot_done
#
# Env: FF_BIN (folder with final-forge, libccl_data.so and the design libraries), REPO (the source tree the IDE was built
# from), OUT (where the PNGs go), PROJ_ROOT (neutral folder for project copies, default /tmp/Projects).

FF_BIN=${FF_BIN:-$HOME/shots-readme/bin}
REPO=${REPO:-$HOME/code/FinalForge-shots}
OUT=${OUT:-$HOME/shots-readme/out}
PROJ_ROOT=${PROJ_ROOT:-/tmp/Projects}
TOOLS=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# cargo and rustup stay the real ones while HOME is private.
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
# Tools the IDE runs (craw, for the Craw form designer's language server) come first on PATH.
export PATH=$FF_BIN/tools:$PATH
# SCALE=2: a 2x (HiDPI) render: the virtual screen is twice as big, GTK scales by GDK_SCALE, crops are given in 1x
# (logical) pixels and multiplied.
SCALE=${SCALE:-1}

log() { printf '%s\n' "$*" >&2; }
ms() { sleep "$(awk "BEGIN{print ${1:-1500}/1000}")"; }

shot_init() {
  WORK=${WORK:-/tmp/ff-readme-shots/run-$(date +%Y%m%d-%H%M%S)}
  mkdir -p "$WORK" "$OUT" "$PROJ_ROOT"
  local n=100
  while [ -e /tmp/.X11-unix/X$n ] || [ -e /tmp/.X$n-lock ]; do n=$((n + 1)); done
  SHOT_DISPLAY=:$n
  Xvnc "$SHOT_DISPLAY" -geometry $((1920 * SCALE))x$((1080 * SCALE)) -depth 24 -SecurityTypes None -localhost -nolisten tcp >"$WORK/xvnc.log" 2>&1 &
  XVNC_PID=$!
  for _ in $(seq 50); do [ -e /tmp/.X11-unix/X$n ] && break; sleep 0.2; done
  export DISPLAY=$SHOT_DISPLAY
  openbox >"$WORK/openbox.log" 2>&1 &
  OPENBOX_PID=$!
  sleep 1
  echo "display $SHOT_DISPLAY xvnc=$XVNC_PID openbox=$OPENBOX_PID" | tee -a "$WORK/pids.txt" >&2
  PROFILE_N=0
}

# Default settings of a shot profile: no package builds, no language-server offers, the project folder trusted.
BASE_SETTINGS="python_package=off
analyzer_start=manual
feature.setup.no_offer.rust=true
feature.toolchain.prompted=rust-analyzer
feature.trust.folder.shots=$PROJ_ROOT"

# ide_start <project-dir|""> [W H]; SHOT_SETTINGS: more settings lines; PROFILE_HOOK: function called with the
# settings folder (to seed files).
ide_start() {
  local proj=$1 w=${2:-880} h=${3:-640}
  ide_stop
  PROFILE_N=$((PROFILE_N + 1))
  IDE_HOME=$WORK/home-$PROFILE_N
  local cfg=$IDE_HOME/.config/final-forge
  mkdir -p "$cfg"
  printf '%s\n%s\n' "$BASE_SETTINGS" "${SHOT_SETTINGS:-}" > "$cfg/settings.txt"
  [ -n "${PROFILE_HOOK:-}" ] && "$PROFILE_HOOK" "$cfg"
  CMDS=$WORK/cmds-$PROFILE_N
  mkfifo "$CMDS"
  ( cd "${proj:-$WORK}" && exec env HOME="$IDE_HOME" XDG_CONFIG_HOME= XDG_DATA_HOME= XDG_CACHE_HOME= \
      FINAL_FORGE_THEME=light FINAL_FORGE_NO_BROWSER=1 GDK_SCALE=$SCALE GDK_DPI_SCALE=1 NO_AT_BRIDGE=1 \
      "$FF_BIN/final-forge" --stdin-commands ${proj:+"$proj"} <"$CMDS" >"$WORK/ide-$PROFILE_N.log" 2>&1 ) &
  IDE_PID=$!
  exec 9>"$CMDS"
  echo "ide $PROFILE_N pid=$IDE_PID ($proj)" >> "$WORK/pids.txt"
  wait_window "Final Forge" 90 >/dev/null || log "WARN: no Final Forge window"
  sleep 4
  dismiss_prompts
  # Resized through the window manager, not the IDE's `window` command (that one leaves "Window WxH." in the status
  # bar).  h is the height the `window` command takes (the client area below the menu bar is 23 px taller).
  local id; id=$(find_window "Final Forge") && {
    xdotool windowmove "$id" 0 0; sleep 0.5
    xdotool windowsize "$id" $((w * SCALE)) $(((h + 23) * SCALE)); }
  sleep 3
}

# Makes the IDE lay its window out again (a resize by one pixel and back): fixes a dock left overdrawn.
relayout() {
  local id g; id=$(find_window "Final Forge") || return; g=$(geom "$id")
  xdotool windowsize "$id" $(( ${g%x*} - SCALE )) "${g#*x}"; sleep 1.5
  xdotool windowsize "$id" "${g%x*}" "${g#*x}"; sleep 2
}

send() { printf '%s\n' "$1" >&9; ms "${2:-1500}"; }

ide_stop() {
  [ -n "${IDE_PID:-}" ] || return 0
  exec 9>&-
  local real; real=$(pgrep -P "$IDE_PID" 2>/dev/null)
  kill $real "$IDE_PID" 2>/dev/null
  for _ in $(seq 20); do kill -0 "$IDE_PID" 2>/dev/null || break; sleep 0.3; done
  kill -9 $real "$IDE_PID" 2>/dev/null
  IDE_PID=
  sleep 1
}

# The windows of the IDE process (the subshell's child is final-forge itself).
ide_windows() {
  local p; for p in $IDE_PID $(pgrep -P "$IDE_PID" 2>/dev/null); do xdotool search --onlyvisible --pid "$p" 2>/dev/null; done
}

geom() { xdotool getwindowgeometry "$1" 2>/dev/null | awk '/Geometry/{print $2}'; }

# The largest visible IDE window whose title contains $1 (FIND_SMALLEST=1: the smallest).
find_window() {
  local id best= bestA=-1 g a name
  for id in $(ide_windows); do
    name=$(xdotool getwindowname "$id" 2>/dev/null)
    case "$name" in *"$1"*) ;; *) continue ;; esac
    g=$(geom "$id"); case "$g" in ""|1x1|0x0) continue ;; esac
    a=$(( ${g%x*} * ${g#*x} ))
    if [ -n "${FIND_SMALLEST:-}" ]; then { [ "$bestA" -lt 0 ] || [ "$a" -lt "$bestA" ]; } && { best=$id; bestA=$a; }
    else [ "$a" -gt "$bestA" ] && { best=$id; bestA=$a; }; fi
  done
  [ -n "$best" ] && echo "$best"
}

wait_window() {
  local t=$((SECONDS + ${2:-20})) w
  while [ $SECONDS -lt $t ]; do w=$(find_window "$1") && { echo "$w"; return 0; }; sleep 0.5; done; return 1
}

# Start-up prompts (small windows titled "Final Forge") get Escape.
dismiss_prompts() {
  local id g
  for id in $(ide_windows); do
    case "$(xdotool getwindowname "$id" 2>/dev/null)" in *"Final Forge"*) ;; *) continue ;; esac
    g=$(geom "$id"); case "$g" in ""|1x1) continue ;; esac
    if [ "${g%x*}" -lt $((700 * SCALE)) ]; then xdotool key --window "$id" Escape 2>/dev/null; sleep 1; fi
  done
}

# Waits (at most $1 s) until no small IDE window (a progress window) is left.
wait_no_small() {
  local t=$((SECONDS + ${1:-300})) id g small
  while [ $SECONDS -lt $t ]; do
    small=0
    for id in $(ide_windows); do g=$(geom "$id"); case "$g" in ""|1x1) continue ;; esac; [ "${g%x*}" -lt $((700 * SCALE)) ] && small=1; done
    [ $small = 0 ] && return 0; sleep 2
  done
  return 1
}

# snap <title> <name> [x y w h]: the window's own pixels (import -window), cut to the crop; never scaled.
snap() {
  local w; w=$(wait_window "$1" 15) || { log "WARN: $2: no window titled '$1' (have: $(for i in $(ide_windows); do xdotool getwindowname "$i"; done | sort -u | tr '\n' ';'))"; return 1; }
  local f=$OUT/$2.png raw=$WORK/$2-raw.png
  import -window "$w" "$raw" || return 1
  if [ $# -ge 6 ]; then convert "$raw" -crop "$(($5 * SCALE))x$(($6 * SCALE))+$(($3 * SCALE))+$(($4 * SCALE))" +repage "$f"; else cp "$raw" "$f"; fi
  log "  $2.png $(identify -format '%wx%h' "$f") (window $(geom "$w"))"
}

shot_done() {
  ide_stop
  kill "$OPENBOX_PID" "$XVNC_PID" 2>/dev/null
  echo "stopped xvnc=$XVNC_PID openbox=$OPENBOX_PID" >> "$WORK/pids.txt"
}

# A copy of a sample (src + Cargo files) at $PROJ_ROOT/<dest>, CCL named by the repository's path.  An earlier copy is
# moved into $WORK, never deleted.
copy_sample() {   # <sample-name> [dest] [from-dir]
  local from=${3:-$REPO/samples/$1} dst=$PROJ_ROOT/${2:-$1}
  move_aside "$dst"; mkdir -p "$dst"; cp -r "$from/src" "$dst/"
  local f; for f in Cargo.toml Cargo.lock build.rs; do [ -f "$from/$f" ] && cp "$from/$f" "$dst/"; done
  sed -i "s#path = \"../..#path = \"$REPO#" "$dst/Cargo.toml"
  echo "$dst"
}

move_aside() { [ -e "$1" ] || return 0; mkdir -p "$WORK/old-projects"; mv "$1" "$WORK/old-projects/$(basename "$1")-$RANDOM"; }

# Lossless recompression (the same pixels, smaller file).
optimize_png() { python3 -c 'import sys
from PIL import Image
for p in sys.argv[1:]:
    im = Image.open(p); im.load(); im.save(p, optimize=True)' "$@"; }
