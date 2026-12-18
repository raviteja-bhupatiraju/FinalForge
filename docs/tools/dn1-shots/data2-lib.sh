#!/bin/bash
# Extras of data2.sh over lib.sh: an IDE whose MCP server may click (ui_click), and a tiny MCP client.
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
MCP_PORT=${MCP_PORT:-7465}
MCP_PY=$(dirname "${BASH_SOURCE[0]}")/mcp.py

# shot_ide with assistant.txt: MCP on $MCP_PORT, UI input without asking (the harness has no mouse that reaches Wine).
shot_ide() {
  local proj=$1; shift
  ide_stop
  local n=0; while [ -n "$(xdotool search --onlyvisible --name "Final Forge" 2>/dev/null)" ] && [ $n -lt 40 ]; do sleep 0.5; n=$((n+1)); done; sleep 1
  local roam; roam=$(echo "$WINEPREFIX"/drive_c/users/*/AppData/Roaming | cut -d' ' -f1)
  [ -d "$roam" ] || { wineboot -u >/dev/null 2>&1; roam=$(echo "$WINEPREFIX"/drive_c/users/*/AppData/Roaming | cut -d' ' -f1); }
  rm -rf "$roam/Final Forge"; mkdir -p "$roam/Final Forge"
  printf 'python_package=off\nanalyzer_start=manual\n' > "$roam/Final Forge/settings.txt"
  printf 'provider=gemini\nmcp_port=%s\nmcp_auto_ui=true\nmcp_auto_destructive=true\nmcp_audit_log=false\n' "$MCP_PORT" > "$roam/Final Forge/assistant.txt"
  [ -f "$SHOT_WORK/conns.toml" ] && cp "$SHOT_WORK/conns.toml" "$roam/Final Forge/connections.toml"
  CMDS=$SHOT_WORK/cmds.txt; : > "$CMDS"
  ( cd "$SHOT_WORK" && \
      setsid bash -c "tail -n +1 -f '$CMDS' | wine '$IDE_EXE' --stdin-commands '$(winpath "$proj")' $* >'$SHOT_WORK/ide.log' 2>&1" </dev/null >/dev/null 2>&1 ) &
  wait_window "Final Forge" 90 >/dev/null || echo "WARN: no Final Forge window" >&2
  dismiss_prompts
  printf 'window %s %s\n' "$IDE_W" "$IDE_H" >> "$CMDS"; sleep 3
  local w; w=$(find_window "Final Forge") && xdotool windowmove "$w" 0 0; sleep 1
}

# mcp <tool> [json-args]: calls an IDE tool; prints the text of the answer.
mcp() { python3 "$MCP_PY" "$MCP_PORT" call "$@"; }
# uiid <name-substring> [role]: the element id of the first visible control with that name (the open dialog first).
uiid() { python3 "$MCP_PY" "$MCP_PORT" find "$@"; }
# click <name-substring> [role] / dclick / rclick: ui_click on a control found by name.
click()  { local i; i=$(uiid "$@") || { echo "WARN: no control '$1'" >&2; return 1; }; mcp ui_click "{\"id\":\"$i\"}" >/dev/null; sleep 1; }
dclick() { local i; i=$(uiid "$@") || { echo "WARN: no control '$1'" >&2; return 1; }; mcp ui_click "{\"id\":\"$i\",\"double\":true}" >/dev/null; sleep 1; }
rclick() { local i; i=$(uiid "$@") || { echo "WARN: no control '$1'" >&2; return 1; }; mcp ui_click "{\"id\":\"$i\",\"button\":\"right\"}" >/dev/null; sleep 1; }

# data2_project: the project folder of the data shots ($SHOT_WORK/proj) with the databases and their connections.
data2_project() {
  local db=$SHOT_WORK/db proj=$SHOT_WORK/shop
  python3 "$(dirname "${BASH_SOURCE[0]}")/data2-db.py" "$db"
  rm -rf "$proj"; mkdir -p "$proj"
  { echo '# Connection definitions'
    for pair in "Shop:shop.db" "Shop New:shop-new.db" "Archive:archive.db"; do
      printf '\n["%s"]\nengine = "sqlite"\nDatabaseName = "%s"\n' "${pair%%:*}" "$(winpath "$db/${pair#*:}" | tr '\\' '/')"
    done; } > "$SHOT_WORK/conns.toml"
  data2_files
  echo "$proj"
}

# data2_files: the SQL script of the editor shots.
data2_files() {
  cat > "$SHOT_WORK/shop/Orders by city.sql" <<'SQL'
-- Orders per city
SELECT c.city, count(*) AS orders, round(sum(o.total), 2) AS revenue
FROM customers c
JOIN orders o ON o.customer_id = c.id
GROUP BY c.city
ORDER BY revenue DESC;

select * from customers where id < :limit;
SQL
  printf 'WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n)\nSELECT count(*) FROM n;\n' > "$SHOT_WORK/shop/Endless.sql"
  printf 'select c. from customers c\n' > "$SHOT_WORK/shop/Complete.sql"
}

# mcp_bg <tool> [json]: a call that opens a modal menu or dialog never answers: start it, do not wait.
mcp_bg() { ( timeout 60 python3 "$MCP_PY" "$MCP_PORT" call "$@" >/dev/null 2>&1 & ) ; sleep 1.5; }
# home: the IDE window back at 0,0 (zen mode and the like recenter it).
home() { local w; w=$(find_window "Final Forge") && xdotool windowmove "$w" 0 0; sleep 0.7; }

# snap_popup <name>: the whole screen cut to the IDE window and what hangs out of it (menus, hints): the root capture
# of the window's place plus a margin, or the window alone when it sits at 0,0.
snap_popup() {
  local w g x y wd ht; w=$(find_window "Final Forge") || return 1
  eval "$(xdotool getwindowgeometry --shell "$w")"
  import -window root "$SHOTS_OUT/$1.png" && convert "$SHOTS_OUT/$1.png" -crop "${WIDTH}x${HEIGHT}+${X}+${Y}" +repage "$SHOTS_OUT/$1.png" && echo "  $1.png (popup)"
}

# wait_mcp: the IDE's MCP server answers (the IDE is up and its feature setup is done).
wait_mcp() { local n=0; until timeout 6 python3 "$MCP_PY" "$MCP_PORT" call get_dialog >/dev/null 2>&1; do sleep 1; n=$((n+1)); [ $n -gt 60 ] && { echo "WARN: no MCP answer" >&2; return 1; }; done; }

# The harness's ide_stop leaves the Wine process alive here (the next IDE then shares its windows and MCP port).
ide_stop() {
  pkill -f "tail -n +1 -f ${SHOT_WORK:-/nonexistent}/cmds.txt" 2>/dev/null
  wineserver -k 2>/dev/null; sleep 1
  pkill -9 -f "stdin-commands Z:.tmp.shots-work.${SHOT_NAME:-nonexistent}" 2>/dev/null; sleep 1
}
