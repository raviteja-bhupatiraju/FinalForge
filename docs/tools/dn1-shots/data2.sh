#!/bin/bash
# The data-access help shots (SQL editor, query builder, database designer), taken headless on dn1.
#   data2.sh [display-number] [phase names...]
# Phases: sql qb qb-join qb-more dd-index dd-rebuild compare diagram create-script copy-table dd-table (the last one
# leaves the script preview open, so it runs last).  The IDE is started anew for every phase.
# Everything is driven through the IDE's own MCP server (ui_click, answer_dialog...: see data2-lib.sh), because the
# virtual display's mouse and keyboard do not reach the IDE under Wine.  Menus opened by a click run a native loop that
# only a real mouse ends, so each phase that opens one is the last thing its IDE does.
. "$(dirname "$0")/data2-steps.sh"
D=${1:-65}; shift
pidf=/tmp/shots-pid-$D; if [ -f "$pidf" ] && kill -0 "$(cat "$pidf")" 2>/dev/null; then echo "display $D is in use (pid $(cat "$pidf"))"; exit 1; fi; echo $$ > "$pidf"
ONLY=" $* "
want() { [ "$ONLY" = "  " ] || [[ "$ONLY" == *" $1 "* ]]; }
shot_init "$D" data2
proj=$(data2_project)
fresh() { rm -rf "$proj/.forge"; shot_ide "$proj"; open_proj; }   # the project remembers its open tabs in .forge
expanded() { fresh; expand_shop; }

want sql          && { fresh; step_sql_editor; step_sql_running; step_sql_completion; }
want qb           && { fresh; qb_prepare; step_qb; step_qb_run; }
want qb-join      && { fresh; qb_prepare; step_qb_join; }
want qb-more      && { fresh; qb_prepare; step_qb_more; }
want dd-index     && { expanded; step_dd_indexes; }
want dd-rebuild   && { expanded; step_dd_rebuild; }
want compare      && { expanded; step_compare; }
want diagram      && { expanded; step_diagram; }
want create-script && { expanded; step_create_script; }
want copy-table   && { expanded; step_copy_table; }
want dd-table     && { expanded; step_dd_table; step_dd_preview; }
shot_done
echo "shots in $SHOTS_OUT"
