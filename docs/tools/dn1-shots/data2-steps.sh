#!/bin/bash
# The steps of the data shots (see data2.sh); each leaves the IDE as it found it, apart from open tabs.
. "$(dirname "${BASH_SOURCE[0]}")/data2-lib.sh"

# snapc <title> <name> <WxH+X+Y>: a capture cut to a region (of the 1:1 window image).
snapc() { snap "$1" "$2" 3000 && convert "$SHOTS_OUT/$2.png" -crop "$3" +repage "$SHOTS_OUT/$2.png"; }

open_proj() { wait_mcp; send "root $(winpath "$SHOT_WORK/shop")" 3000; send "exec Database Explorer" 1500; }

# choose_conn <number of Down presses>: the SQL page's "Connection of the script" list (Archive, Shop, Shop New).
choose_conn() {   # <name>: the connection of the script, from the quick-pick list
  send "exec SQL: Choose the Connection" 2500
  send "type $1" 900; send "key Return" 1800
}

step_sql_editor() {
  send "edit Orders by city.sql 2" 3000; choose_conn Shop
  send "exec SQL: Run Statement" 4000
  snap "Final Forge" sql-editor
}

step_sql_running() {
  send "edit Endless.sql 1" 3000; choose_conn Shop
  send "exec SQL: Run Statement" 3500
  snapc "Final Forge" sql-editor-running-full 1400x940+0+0 >/dev/null
  snapc "Final Forge" sql-editor-running 700x318+288+595
  send "exec SQL: Cancel" 2500
  snapc "Final Forge" sql-editor-canceled 700x318+288+595
}

step_sql_completion() {
  printf 'select c from customers c
' > "$SHOT_WORK/shop/Complete.sql"
  send "edit Complete.sql 1:9" 3000; choose_conn Shop; send "edit Complete.sql 1:9" 1500
  send "type ." 3000
  snap_popup sql-editor-completion; send "key Escape" 500
}

# pick_in_list <text>: type into the open quick-pick list and take the first match.
pick_in_list() { send "type $1" 900; send "key Return" 1800; }

# A query of customers, orders and order_items on Shop, in Zen mode (the editor takes the whole window).
qb_prepare() {
  click Shop OutlineItem
  send "exec Query Editor" 3500
  local t; for t in customers orders order_items; do send "exec Query Builder: Add a Table" 1500; pick_in_list $t; done
  send "exec Zen" 2500
  send "exec Query Builder: Fit the Diagram" 1500
  xdotool mousemove 1800 1150
}
# The area of the query tab (menu bar, tabs and bottom edge left out).
QB_CROP=1400x860+0+44

step_qb() { snap "Final Forge" query-builder-full 3000 >/dev/null; convert "$SHOTS_OUT/query-builder-full.png" -crop $QB_CROP +repage "$SHOTS_OUT/query-builder.png"; echo "  query-builder.png"; }
step_qb_run() {
  send "exec Query Builder: Run the Query" 4000
  snap "Final Forge" query-builder-run-full 3000 >/dev/null; convert "$SHOTS_OUT/query-builder-run-full.png" -crop $QB_CROP +repage "$SHOTS_OUT/query-builder-run.png"; echo "  query-builder-run.png"
}

# The popups below run a native menu loop that nothing but the real mouse closes: the IDE is restarted after each.
step_qb_join() {
  mcp_bg ui_click '{"x":868,"y":186,"button":"right"}'; sleep 1.5
  snap_popup qb-join-full
  convert "$SHOTS_OUT/qb-join-full.png" -crop 700x240+590+120 +repage "$SHOTS_OUT/query-builder-join.png"; echo "  query-builder-join.png"
}
step_qb_more() {
  mcp_bg ui_click '{"x":626,"y":41}'; sleep 1.5
  snap_popup qb-more-full
  convert "$SHOTS_OUT/qb-more-full.png" -crop 700x380+0+40 +repage "$SHOTS_OUT/query-builder-more.png"; echo "  query-builder-more.png"
}

# expand_shop: the Shop connection opened in the Database Explorer, its tables listed.
expand_shop() {
  dclick Shop OutlineItem; mcp ui_key '{"key":"Right"}' >/dev/null; sleep 2
}
# select_item <name>: an item of the Database Explorer's tree selected.
select_item() { click "$1" OutlineItem; }

# ---- the table designer ------------------------------------------------------------------------------------------
design_table() {   # <table>: the Design Table dialog of a table of Shop
  select_item "$1"; send "exec Design the Selected Table" 4000
}
dlg() { uiid "$@" ; }           # an element of the open dialog (the dialog is searched first)
dlg_click() { local i; i=$(python3 "$MCP_PY" "$MCP_PORT" find "$1" "${2:-}" dialog) || { echo "WARN: no '$1' in the dialog" >&2; return 1; }; mcp ui_click "{\"id\":\"$i\"}" >/dev/null; sleep 1.2; }
dlg_set() {   # <cell-or-field name> <role> <text>: sets the value of a control of the dialog
  local i; i=$(python3 "$MCP_PY" "$MCP_PORT" find "$1" "$2" dialog) || { echo "WARN: no '$1' in the dialog" >&2; return 1; }
  mcp ui_type "{\"id\":\"$i\",\"text\":\"$3\",\"replace\":true}" >/dev/null; sleep 1.2
}

# close_dialogs: Cancel / Close / No on whatever dialogs are open, until none is.
close_dialogs() {
  local n=0
  while [ $n -lt 6 ] && python3 "$MCP_PY" "$MCP_PORT" closedlg; do sleep 1.2; n=$((n+1)); done
}
# rename_city: the city column of customers renamed to town (the grid cell is clicked at its place in the dialog).
CELL_CITY='{"x":78,"y":195}'
CELL_BORN='{"x":78,"y":235}'

step_dd_table() {
  design_table customers
  mcp ui_click "$CELL_CITY" >/dev/null; sleep 1
  send "type town" 800; send "key Return" 1000
  dlg_click DDL PageTab
  snap "Design Table" dbdesigner-table
}
# The preview's Cancel button also runs "Save As..." (script.rs: its on_click falls through to save_as), so the preview
# is left open: it is the last step of a session.
step_dd_preview() {
  dlg_click "Review and Apply" PushButton; sleep 2
  snap "Apply to Shop" dbdesigner-preview
}
step_dd_indexes() {
  design_table customers
  dlg_click Indexes PageTab
  snap "Design Table" dbdesigner-index-options
  dlg_click Close PushButton
}
step_dd_rebuild() {
  design_table customers
  mcp ui_click "$CELL_BORN" >/dev/null; sleep 1
  dlg_click "Move Column Up" PushButton; dlg_click "Move Column Up" PushButton
  dlg_click DDL PageTab
  snap "Design Table" dbdesigner-rebuild-script
}

# ---- Compare Schemas ----------------------------------------------------------------------------------------------
open_compare() {   # <source connection>: the dialog with Shop as the target, compared with the source
  select_item Shop; send "exec Compare Schemas" 4000
  local i; i=$(python3 "$MCP_PY" "$MCP_PORT" find "combobox" ComboBox dialog 1) && mcp ui_type "{\"id\":\"$i\",\"text\":\"$1\",\"replace\":true}" >/dev/null
  sleep 1; dlg_click Compare PushButton; sleep 3
}

step_compare() {
  open_compare "Shop New"
  snap "Compare Schemas" dbdesigner-views-compare
  local y; for y in 164 181 198; do mcp ui_click "{\"x\":12,\"y\":$y}" >/dev/null; sleep 1; done
  sleep 1; snap "Compare Schemas" dbdesigner-compare
}

# ---- the schema diagram ------------------------------------------------------------------------------------------
# A table with a column is added to the diagram.  The foreign key of the guide's shot is a drag from one column to
# another: nothing here can drag, so the new table stands without one.
step_diagram() {
  select_item Shop; send "exec Edit the Schema Diagram" 5000
  mcp_bg ui_click '{"x":18,"y":17}'; mcp answer_dialog '{"text":"shipments","button":"OK"}' >/dev/null; sleep 2
  mcp ui_click '{"x":70,"y":351}' >/dev/null; sleep 1
  mcp_bg ui_click '{"x":45,"y":17}'; mcp answer_dialog '{"text":"order_id integer","button":"OK"}' >/dev/null; sleep 2
  mcp ui_click '{"x":165,"y":17}' >/dev/null; sleep 1.5
  mcp ui_click '{"x":600,"y":640}' >/dev/null; sleep 1
  snap "Schema Diagram" dbdesigner-diagram
}

step_create_script() {
  select_item Shop; send "exec Create Script of the Selected" 3500
  local i; i=$(python3 "$MCP_PY" "$MCP_PORT" find combobox ComboBox dialog) && mcp ui_type "{\"id\":\"$i\",\"text\":\"PostgreSQL\",\"replace\":true}" >/dev/null
  mcp answer_dialog '{"button":"OK"}' >/dev/null; sleep 3
  send "exec Zen" 2500; send "window 1400 920" 2500   # repaints the window (it showed the old layout through)
  snap "Final Forge" dbdesigner-create-script-full 3000 >/dev/null
  convert "$SHOTS_OUT/dbdesigner-create-script-full.png" -crop 1400x700+0+44 +repage "$SHOTS_OUT/dbdesigner-create-script.png"; echo "  dbdesigner-create-script.png"
}

step_copy_table() {
  select_item customers; send "exec Copy the Selected Table to Another" 3500
  snap "Copy Table" dbdesigner-copy-table
}
