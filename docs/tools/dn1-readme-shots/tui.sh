#!/bin/bash
# The terminal IDE (final-forge --widgetset=tui) in a private tmux server, rendered to terminal-ide.png.
#   TUI_COLS x TUI_ROWS cells (default 110 x 40), CELL_W x CELL_H pixels each (default 8 x 17 times SCALE: 880 x 680
#   at SCALE=1, 1760 x 1360 at SCALE=2, DejaVu Sans Mono at 13 x SCALE px).
set -u
source "$(dirname "$0")/lib.sh"
WORK=${WORK:-/tmp/ff-readme-shots/run-$(date +%Y%m%d-%H%M%S)}
mkdir -p "$WORK" "$OUT" "$PROJ_ROOT"
COLS=${TUI_COLS:-110} ROWS=${TUI_ROWS:-40} FPX=${FONT_PX:-$((13 * SCALE))} CW=${CELL_W:-$((8 * SCALE))} CH=${CELL_H:-$((17 * SCALE))}
SOCK=ffshots-tui-$$
H=$WORK/home-tui; mkdir -p "$H/.config/final-forge"
printf '%s\n' "$BASE_SETTINGS" > "$H/.config/final-forge/settings.txt"
p=$(copy_sample todo)
tmux -L "$SOCK" -f /dev/null new-session -d -s tui -x "$COLS" -y "$ROWS" \
  "cd '$p' && env HOME='$H' XDG_CONFIG_HOME= XDG_DATA_HOME= XDG_CACHE_HOME= CARGO_HOME='$CARGO_HOME' RUSTUP_HOME='$RUSTUP_HOME' \
   FINAL_FORGE_THEME=dark FINAL_FORGE_NO_BROWSER=1 TERM=xterm-256color COLORTERM=truecolor \
   '$FF_BIN/final-forge' --widgetset=tui '$p' 2>'$WORK/tui.log'"
tmux -L "$SOCK" set -g default-terminal xterm-256color 2>/dev/null
echo "tmux -L $SOCK (tui)" >> "$WORK/pids.txt"
sleep "${TUI_WAIT:-12}"
# TUI_KEYS: tmux send-keys arguments to run before the shot (e.g. "Escape").
[ -n "${TUI_KEYS:-}" ] && { tmux -L "$SOCK" send-keys -t tui $TUI_KEYS; sleep 3; }
python3 "$(dirname "$0")/render-tui.py" "$SOCK" tui "$OUT/terminal-ide.png" "$COLS" "$ROWS" "$FPX" "$CW" "$CH"
echo "  terminal-ide.png $(identify -format '%wx%h' "$OUT/terminal-ide.png")" >&2
[ -n "${TUI_KEEP:-}" ] || tmux -L "$SOCK" kill-server
