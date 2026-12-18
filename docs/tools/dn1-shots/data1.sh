#!/bin/bash
# Data help shots (viewer, wizards, diagram, ...), taken headless on dn1.
#   data1.sh [display-number] [shot names...]
# Needs an IDE with the `dbselect` stdin command (selects a Database Explorer connection or table).
. "$(dirname "$0")/lib.sh"
D=${1:-64}; shift
ONLY=" $* "
want() { [ "$ONLY" = "  " ] || [[ "$ONLY" == *" $1 "* ]]; }

# A second connection (Scratch, an SQLite file that does not exist yet) for the transfer and compare wizards.
SCRATCH=/tmp/shots-work/data1/scratch.db
seed_profile() {
  mkdir -p "$(dirname "$SCRATCH")"; rm -f "$SCRATCH"
  printf '["Scratch"]\nengine = "sqlite"\nDatabaseName = "%s"\n\n' "$(winpath "$SCRATCH" | sed 's#\\#/#g')" > "$1/connections.toml"
}
# Scratch gets a copy of customers with one row missing, one extra and two cities changed (what Compare Data finds).
make_scratch() {
  local db; db=$(ls -d "$WINEPREFIX"/drive_c/users/*/AppData/Roaming/"Final Forge"/Samples/harborfoods.db | head -1)
  python3 - "$db" "$SCRATCH" <<'PY'
import sqlite3, sys
src = sqlite3.connect(sys.argv[1]); dst = sqlite3.connect(sys.argv[2])
sql = src.execute("select sql from sqlite_master where name='customers'").fetchone()[0]
dst.execute(sql)
rows = src.execute("select * from customers").fetchall()
cols = [c[1] for c in src.execute("pragma table_info(customers)")]
ci = cols.index("city")
out = []
for i, r in enumerate(rows):
    if i == 2: continue                      # missing on the right
    r = list(r)
    if i in (4, 5): r[ci] = "Nowhere"        # differs
    out.append(r)
extra = list(rows[0]); extra[0] = "ZZZZZ"; extra[1] = "Extra Co"; out.append(extra)
dst.executemany("insert into customers values (%s)" % ",".join("?" * len(cols)), out)
dst.commit()
PY
}
crop() { convert "$SHOTS_OUT/$1.png" -crop "$2" +repage "$SHOTS_OUT/$3.png"; }

# Screen position of a window (by title), as "x y".
wpos() { local w; w=$(wait_window "$1" 15) || return 1; xdotool getwindowgeometry "$w" | awk '/Position/{split($2,a,","); print a[1], a[2]}'; }
# Click at (dx,dy) inside the window titled $1.
wclick() { local p; p=$(wpos "$1") || return 1; set -- "$1" $p "$2" "$3"; mclick $(( $2 + $4 )) $(( $3 + $5 )); }
# The main window is moved back to 0,0 (a theme change centers it again).
home() { local w; w=$(find_window "Final Forge") && xdotool windowmove "$w" 0 0; sleep 1; }
tabs() { send "exec Previous Tab" 2500; }

shot_init "$D" data1
export PROFILE_HOOK=seed_profile
proj=$(copy_sample todo)
shot_ide "$proj"; sleep 6
send "exec Add Sample Database" 3000
send "exec Database Explorer" 2000
printf 'id,name,born,score,active\n1,Ada Lovelace,1815-12-10,9.5,true\n2,Alan Turing,1912-06-23,8,false\n3,"Grace ""Amazing"" Hopper",1906-12-09,,true\n' > "$SHOT_WORK/people.csv"

if want data-viewer; then
  send "dbselect Harbor Foods|customers" 1000
  send "exec View and Edit the Data" 4500
  snap "Final Forge" dv-full; crop dv-full 886x872+287+45 data-viewer; send "exec Close Tab" 2000
fi
if want data-export; then
  send "dbselect Harbor Foods|customers" 1000
  send "exec Export Data" 3000
  w=$(wait_window "Export customers" 15); xdotool windowfocus "$w"
  for i in $(seq 11); do xdotool key Tab; sleep 0.2; done      # to the File box
  xdotool key ctrl+a; sleep 0.3; xtype 'C:\Reports\customers.csv'
  snap "Export customers" data-export; xdotool key Escape; sleep 1.5
fi
if want data-stats; then
  send "dbselect Harbor Foods|customers" 1000
  send "exec Column Statistics of the Selected" 3500
  snap "Statistics of customers" data-stats; xdotool key Escape; sleep 1.5
fi
if want data-mock; then
  send "dbselect Harbor Foods|customers" 1000
  send "exec Generate Test Data" 3000
  snap "Generate Data" data-mock; xdotool key Escape; sleep 1.5
fi
if want data-transfer; then
  send "dbselect Harbor Foods" 1000
  send "exec Transfer Data" 3000
  w=$(wait_window "Transfer Data" 15); xdotool windowfocus "$w"; sleep 0.5; xdotool key Down; sleep 4   # the target: Scratch
  snap "Transfer Data" data-transfer; xdotool key Escape; sleep 1.5
fi
if want data-compare; then
  make_scratch
  send "dbselect Harbor Foods|customers" 1000
  send "exec Compare the Data of the Selected" 3000
  w=$(wait_window "Compare Data" 15); xdotool windowfocus "$w"; sleep 0.5; xdotool key Down; sleep 5   # right: Scratch
  xdotool key alt+c; sleep 4
  snap "Compare Data" data-compare; xdotool key Escape; sleep 1.5
fi
if want data-import; then
  send "dbselect Harbor Foods" 1000
  send "exec Import Data" 3000
  w=$(wait_window "Import Data" 15); xdotool windowfocus "$w"; sleep 0.5
  xtype "$(winpath "$SHOT_WORK/people.csv")"; sleep 0.5; xdotool key Tab; sleep 1; xdotool key alt+r; sleep 4
  snap "Import Data" data-import; xdotool key Escape; sleep 1.5
fi
if want data-diagram; then
  send "dbselect Harbor Foods" 1000
  send "exec Show the Data Diagram" 10000
  snap "Final Forge" dg-full; crop dg-full 888x872+287+45 data-diagram; send "exec Close Tab" 2000
fi
if want database-wizard; then
  send "exec Connect to Database" 3000          # opens on the connection step
  p=$(wpos "Connect to Database"); x=${p% *}; y=${p#* }
  mclick $(( x + 458 )) $(( y + 493 )); sleep 5   # Next >
  snap "Connect to Database" database-wizard
  mclick $(( x + 658 )) $(( y + 493 )); sleep 2   # Cancel
fi
if want use-data-module-dialog || want use-data-module-form; then
  send "saveall" 2000
  send "exec New Form" 4000
  send "exec Use Data Module" 3500
  p=$(wpos "Use Data Module"); x=${p% *}; y=${p#* }
  mclick $(( x + 12 )) $(( y + 23 ))              # tick DataModule1
  snap "Use Data Module" use-data-module-dialog
  mclick $(( x + 378 )) $(( y + 397 )); sleep 2   # OK
  send "new DBGrid 20 20" 2500
  send "set DataSource DataModule1.CustomersSource" 2000
  send "set Align alClient" 1500
  send "saveall" 2000
  # the module's table opens in the designer (and so in the form that uses it)
  src=$(winpath "$SHOT_WORK/projects/todo/src")
  send "open $src\datamodule1.rfm" 4000; send "select CustomersTable" 1000; send "set Active True" 2500; send "saveall" 2000
  send "open $src\unit1.rfm" 4500
  send "select form" 800; send "set Caption Customers" 1500; send "select form" 800; send "props" 400
  send "key Shift+Alt+F11" 1500
  snap "Final Forge" use-data-module-form
fi
if want live-data-light || want live-data-dark || want bindings-designer || want bindings-manager; then
  send "saveall" 1500
  cp "$(dirname "$0")/data1-live.rfm" "$SHOT_WORK/projects/todo/src/live.rfm"
  send "open $(winpath "$SHOT_WORK/projects/todo/src/live.rfm")" 6000
  send "select form" 1000; send "props" 400
  snap "Final Forge" ld-light-full; crop ld-light-full 540x358+312+127 live-data-light
  send "exec Dark" 3500; home; send "select form" 1000
  snap "Final Forge" ld-dark-full; crop ld-dark-full 540x358+312+127 live-data-dark
  send "exec Light" 3500; home
  send "exec Bindings Designer" 4500
  snap "Final Forge" bd-full; crop bd-full 888x872+287+45 bindings-designer
  send "select NameLabel" 800; send "bind Caption CustomersSource nickname" 1500
  send "exec Bindings Manager" 4500; sleep 2
  snap "Bindings Manager" bindings-manager
  p=$(wpos "Bindings Manager"); x=${p% *}; y=${p#* }
  mclick $(( x + 824 )) $(( y + 573 )); sleep 2    # Close
fi
if want dashboard-light; then
  send "saveall" 1500
  g=$(copy_sample gallery)
  send "open $(winpath "$g/src/gallery_form.rfm")" 12000
  send "select DashboardPage" 800; send "set Visible True" 1500       # the tab of the core library's dashboard
  send "select Pages" 800; send "set ActivePage CategoryTab6" 2500
  send "select SubPages6" 800; send "set ActivePage DashboardPage" 3500
  send "exec Preview Form" 7000
  snap "CCL Component Gallery" dashboard-full; crop dashboard-full 1008x717+154+138 dashboard-light
  w=$(wait_window "CCL Component Gallery" 5) && { xdotool windowfocus "$w"; xdotool key Escape; }
fi
shot_done
echo "shots in $SHOTS_OUT"
