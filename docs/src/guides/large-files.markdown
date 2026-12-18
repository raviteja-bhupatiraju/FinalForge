# Large files

A file over **5 MB** opens in **Large File Mode** instead of asking "open it anyway?". The tab
works as a plain text editor: syntax highlighting, the minimap, folding, word wrap, sticky
scroll, bracket colors and inlay hints are off, and the file is never sent to the language server
(no completion, diagnostics or semantic colors for it). The status bar shows **Large file** while
such a tab is in front.

To turn the features on for one tab, click **Large file** in the status bar or run **Large File
Mode: Enable Features for This File** from the command palette. Close and reopen the file to get
the degraded tab back.

A file past **512 MB** is still refused ("too large for an editor tab").

The file is read and laid out in one piece on the interface thread, so the IDE does not respond
while a very large file loads; the mode removes the work that made such a tab slow afterwards, not
the load itself.

## Settings

**Tools > Options > Large Files**, or the keys of the settings file:

| Key | Default | Meaning |
|---|---|---|
| `largefile.enabled` | on | `false` turns the mode off: files open normally, and over 32 MB the IDE asks first (the earlier behavior) |
| `largefile.threshold_mb` | 5 | files larger than this open in Large File Mode (1 to 4096) |
| `largefile.ceiling_mb` | 512 | files larger than this are refused (never below the threshold, at most 4096) |
