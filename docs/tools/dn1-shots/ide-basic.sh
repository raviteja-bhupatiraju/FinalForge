#!/bin/bash
# The help's first shots (what docs/tools/capture-screenshots.ps1 takes on Windows), taken headless on dn1.
#   ide-basic.sh [display-number] [shot names...]
. "$(dirname "$0")/lib.sh"
D=${1:-61}; shift
ONLY=" $* "
want() { [ "$ONLY" = "  " ] || [[ "$ONLY" == *" $1 "* ]]; }
shot_init "$D" basic

proj=$(copy_sample todo)
shot_ide "$proj"; sleep 6
want ide-overview            && { send "select AddButton"; snap "Final Forge" ide-overview; }
want object-inspector-events && { send "select AddButton"; send "events"; snap "Final Forge" object-inspector-events; send "properties"; }
want anchors                 && { send "select TaskEdit"; snap "Final Forge" anchors; }
want form-as-text            && { send "exec View Form as Text"; snap "Final Forge" form-as-text; send "exec View Form as Text"; }
want code-editor             && { send "edit src/main_form.rs 20" 4000; snap "Final Forge" code-editor; }
want ai-assistant            && { send "exec AI Assistant" 2000; snap "Final Forge" ai-assistant; }
want preview-form            && { send "code"; send "exec Preview Form" 3000; snap "To Do" preview-form; send "key Escape"; }
want new-items               && { send "exec New Items" 2500; snap "New Items" new-items; send "key Escape"; }

if want designer-gallery; then
  proj=$(copy_sample gallery); shot_ide "$proj"; sleep 8
  send "select Pages"; snap "Final Forge" designer-gallery
fi
if want class-diagram; then
  proj=$(copy_sample docs-gen "$HOME/code/RustStudio-winbuild/docs/gen"); shot_ide "$proj"; sleep 6
  send "edit src/components.rs 1" 3000; send "exec Class Diagram" 8000; snap "Final Forge" class-diagram
fi
shot_done
echo "shots in $SHOTS_OUT"
