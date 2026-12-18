#!/bin/bash
# Wine has no Segoe UI Symbol: the start page's arrows, ticks and circles would show as empty boxes.  A font link to
# Noto Sans Symbols2 fixes them but makes digits wide and spaced, so it is on only for the shots that need it.
#   shot_fontlink on|off   (after shot_init; the prefix keeps the setting)
shot_fontlink() {
  local k='HKLM\Software\Microsoft\Windows NT\CurrentVersion\FontLink\SystemLink' f
  for f in "Segoe UI" "Segoe UI Semibold"; do
    if [ "$1" = on ]; then wine reg add "$k" /v "$f" /t REG_MULTI_SZ /d "NotoSansSymbols2-Regular.ttf,Noto Sans Symbols2" /f >/dev/null 2>&1
    else wine reg delete "$k" /v "$f" /f >/dev/null 2>&1; fi
  done
}
