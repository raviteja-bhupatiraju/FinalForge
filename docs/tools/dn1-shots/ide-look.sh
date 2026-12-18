#!/bin/bash
# Help shots of the IDE's look (dark theme, Start page, Craw designer, designer guides, Modern Look), headless on dn1.
#   ide-look.sh [display-number] [shot names...]
. "$(dirname "$0")/lib.sh"
D=${1:-66}; shift
ONLY=" $* "
want() { [ "$ONLY" = "  " ] || [[ "$ONLY" == *" $1 "* ]]; }
shot_init "$D" look
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/fontlink.sh"; ide_stop; shot_fontlink off

if want ide-dark; then
  proj=$(copy_sample todo)
  SHOT_SETTINGS="feature.setup.no_offer.rust=true" FINAL_FORGE_THEME=dark shot_ide "$proj"; sleep 6
  send "exec Dark" 3000
  send "edit src/main_form.rs 131" 4000
  snap "Final Forge" ide-dark
fi

if want start-page; then
  proj=$(copy_sample todo)
  shot_fontlink on
  SHOT_SETTINGS="feature.setup.no_offer.rust=true" shot_ide "$proj"; sleep 6
  send "exec Start Page" 5000; sleep 3
  snap "Final Forge" start-page-full
  ide_stop; shot_fontlink off
  convert "$SHOTS_OUT/start-page-full.png" -crop 886x870+286+44 +repage "$SHOTS_OUT/start-page.png"
fi

if want craw-form-designer || want craw-form-handler; then
  proj=$SHOT_WORK/projects/craw-login; rm -rf "$proj"
  python3 "$HERE/craw-login.py" "$proj" "$HERE/../../../ide/langs/craw/src/lang/craw_forms.rs"
  shot_ide "$proj"; sleep 6
  send "edit main.crawform 1" 5000
  want craw-form-designer && snap "Final Forge" craw-form-designer
  if want craw-form-handler; then
    send "select CancelButton"; send "events"; send "handler OnDblClick" 4000
    snap "Final Forge" craw-form-handler
  fi
fi
if want designer-guides; then
  proj=$(copy_sample gallery)
  IDE_H=1140 SHOT_SETTINGS="feature.setup.no_offer.rust=true" shot_ide "$proj"; sleep 10
  send "select RadioButton2" 2000
  w=$(find_window "Final Forge"); eval "$(xdotool getwindowgeometry --shell "$w")"   # X, Y: where the window is
  for dx in 600 640 670 674 676; do xdotool mousemove $((X+dx)) $((Y+805)); sleep 0.5; done
  xdotool mousedown 1; sleep 0.6
  for i in 1 2 3 4 5 6 7 8; do xdotool mousemove_relative -- 5 -1; sleep 0.15; done; sleep 1
  snap "Final Forge" designer-guides-full
  xdotool mouseup 1; sleep 1
  convert "$SHOTS_OUT/designer-guides-full.png" -crop 474x216+462+736 +repage "$SHOTS_OUT/designer-guides.png"
fi
if want modern-look-designer; then
  proj=$(copy_sample todo)
  SHOT_SETTINGS="feature.setup.no_offer.rust=true" shot_ide "$proj"; sleep 8
  send "select Form"; send "set Caption Settings"; send "set Backdrop bdMica"; send "set CaptionColor clAccent" 2000
  snap "Final Forge" modern-look-full
  convert "$SHOTS_OUT/modern-look-full.png" -crop 480x110+288+68 +repage "$SHOTS_OUT/modern-look-designer.png"
fi
shot_done
echo "shots in $SHOTS_OUT"
