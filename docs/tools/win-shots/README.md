# win-shots: the help's screenshots, taken natively on Windows

Re-takes the IDE screenshots in `docs/src/images` with the release build (`target\release\final-forge.exe`), in place of
the Wine captures made on dn1 by `../dn1-shots`. Each scene ports a dn1-shots scene.

```text
powershell -NoProfile -ExecutionPolicy Bypass -File docs\tools\win-shots\shots.ps1                      # every shot
powershell -NoProfile -ExecutionPolicy Bypass -File docs\tools\win-shots\shots.ps1 -Only start-page,ide-overview
powershell -NoProfile -ExecutionPolicy Bypass -File docs\tools\win-shots\shots.ps1 -Out C:\Temp\shots   # review first
```

- **Your settings and projects are untouched.** Every IDE start gets a fresh profile (`APPDATA` and `LOCALAPPDATA`
  point into `%TEMP%\ff-shots\run-<time>`). Projects are copies made under `C:\Projects` (`-ProjRoot`) so the paths
  in the shots are neutral. The To Do shots use `C:\code\demos\todo` (its git history) when it exists.
- **Nothing is deleted.** A project folder left by an earlier scene or run is moved into the run's scratch folder.
  At the end the script lists what it left behind (the scratch folder and `C:\Projects\...`) for you to remove.
- **Nothing touches the real mouse or keyboard.** The IDE is driven by `--stdin-commands` and by its MCP server
  (ui_click, ui_type, answer_dialog; port 27465, no token, private profile only). The tour window's buttons get
  posted clicks. Windows are captured with PrintWindow, so other windows on the desktop never show up.
- **Framing:** the client area plus the menu bar, no title bar or frame (in a disconnected session DWM draws dialog
  captions garbled). Popups and the tour window are drawn over the IDE where they are. Crops are in logical pixels.
- **Scale:** the IDE follows the monitor's DPI and has no scale override, so shots come out at the display's scale:
  1x (1400 px wide for the full IDE) in a disconnected session at 100 %, 1.25x over an RDP session at 125 %. For
  sharper shots, run it on a display set to 150 or 200 %.
- The Check Environment shot reaches the user folder through a temporary `subst` drive letter, so no user name
  appears in it. The letter is removed again afterwards.
- Needs Python on PATH (the Craw sample, the AI stand-in server, the SQLite databases). The release build must not
  be rebuilt for this. Set `FF_SHOTS_TRACE=1` to see the IDE's replies and get UI-tree dumps in the scratch folder.
- **Not covered:** the debugger shots (they need a build with `--features fake-debugger`), the Test Explorer (it runs
  `cargo test`), the running sample apps (`app-todo`, `gallery-*`: they need the samples built), and drags
  (`designer-guides`). The style designer, template, icon picker and form-preview images are offscreen renders made
  by tests, and the terminal-IDE images come from the TUI. None of these are made here.
