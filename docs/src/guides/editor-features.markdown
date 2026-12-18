# Editor features: what was considered

Each editor-quality lane records here what it looked at in Eclipse and in
IntelliJ IDEA, what Final Forge took and what it left out, with one line of
reason. One section per lane.

## Crates and manifests

Eclipse has no Cargo support. IntelliJ IDEA (RustRover, and the Go, Maven and
Gradle support of IDEA) shows the current version beside a dependency and offers
the update on Alt+Enter, with an "update all" for the file.

| Feature | Decision | Why |
| --- | --- | --- |
| Newer-version hint at the end of a dependency line (Cargo.toml, package.json, pyproject.toml, requirements.txt, go.mod, vcpkg.json, Conan) | have it (earlier work) | ghost text, green for compatible, amber for breaking |
| Same hint in `craw.toml` | done | Craw's manifest has Cargo's `[dependencies]` tables |
| Compatible versus major shown | have it | two actions, "Update X to V (compatible)" and "(major)" |
| One click to update one crate | have it, now in `craw.toml` too | click the hint, Ctrl+1, or Packages: Update Dependency at Caret |
| Quick fix "Update X to V" | have it | Ctrl+1 / Ctrl+. in a manifest |
| Upgrade all dependencies | done | Project > Upgrade All Dependencies in This File (was "Packages: Update All") |
| Latest version in the completion of a stale version | have it | first entry marked `latest` |
| Failed or offline lookup | have it | no hint, no message in the editor |
| Quick fix "Add `reqwest` to craw.toml [dependencies]" on the missing-crate diagnostic | done | Ctrl+1 in the editor and in Problems, Packages: Add Missing Crate to Manifest; saved and scratch projects |
| Same fix for rust-analyzer's "unresolved import" in a Rust file | done | adds to the nearest Cargo.toml |
| Lightbulb in the gutter for these fixes | open | needs the quick-fix provider registry of the quick-fix lane |
| Add Package dialog for `craw.toml` | skip | the dialog runs `cargo add`, which needs a Cargo.toml |
| Maven/Gradle dependency analyzer, JVM only | skip | no JVM project model |
| Dependency Updates tool window listing every project's outdated crates | skip | per-file hints and Upgrade All cover it |

## Quick fixes and refactoring (lane ed-quickfix)

| Feature | Eclipse / IntelliJ | Decision |
|---|---|---|
| Quick Fix / intention actions | Ctrl+1 / Alt+Enter | have; now applies a lone suggestion at once, lists several |
| Light bulb at the caret | both | have; also shown for the IDE's own fixes |
| Code actions from the server (quickfix, refactor.*, source.*) | both | have |
| Provider API for the IDE's own fixes | none | keep: `features/quickfix.rs` (`ActionProvider`, `LocalAction`; header documents it) |
| Organize imports | Shift+Ctrl+O / Ctrl+Alt+O | have (Refactor menu); keys added: Eclipse key in the Eclipse profile (free there), Ctrl+Alt+O in IntelliJ |
| Optimize imports on save | IntelliJ action on save | keep: palette command Source: Organize Imports on Save, per language |
| Fix all / code cleanup on save | Eclipse save actions | keep: Refactor > Fix All Problems, Source: Fix All on Save (server `source.fixAll`) |
| Format file / selection | Shift+Ctrl+F / Ctrl+Alt+L | have |
| Rename with preview | Shift+Alt+R / Shift+F6 | have (preview of affected files) |
| Extract variable / method | Shift+Alt+L, Shift+Alt+M / Ctrl+Alt+V, Ctrl+Alt+M | have; keys added |
| Extract constant | none / Ctrl+Alt+C | keep: server `refactor.extract` entry that names a constant |
| Inline | Shift+Alt+I / Ctrl+Alt+N | have; key only in IntelliJ (Eclipse's Shift+Alt+I is Cursors at Line Ends here) |
| Surround with if/for/try/region | Shift+Alt+Z / Ctrl+Alt+T | keep per language (Rust, Go, Zig, C-likes, JS/TS, Python, Nim, region comments); key only in IntelliJ (Shift+Alt+Z is Zen Mode here, Ctrl+Alt+T is Debug threads in Delphi) |
| Complete current statement | none / Ctrl+Shift+Enter | keep; key only in IntelliJ (Ctrl+Shift+Enter is Insert Line Above in Eclipse) |
| Parameter info | Ctrl+Shift+Space / Ctrl+P | have |
| Smart (type-aware) completion | Ctrl+Shift+Space | skip: LSP has no type-filtered completion request; faking it would mislead |
| Auto-import on completion | both | have (additional text edits of the completion) |
| Change signature, move, safe delete | both | have as Refactor menu items where a server offers them |
| JVM-only (generate getters, convert to lambda...) | both | skip: not applicable |

Open: crate and manifest quick fixes come from the ed-crates lane through the
provider API; no UI to preview a "fix all" before it applies.

## Navigation and search

| Feature (Eclipse / IntelliJ key) | Decision | Notes |
|---|---|---|
| Open Type, Go to Class / Symbol (Shift+Ctrl+T / Ctrl+N, Ctrl+Alt+Shift+N) | already there | **Go to Symbol in Workspace** (`workspace/symbol`) |
| Open Resource, Go to File (Shift+Ctrl+R / Shift+Ctrl+N) | already there | **Go to File**, fuzzy and CamelCase: `FB` finds `FooBar.rs` |
| Search Everywhere (double Shift), Find Action (Shift+Ctrl+A) | already there, double Shift skipped | **Search Everywhere** (Ctrl+Q) and the command palette (Shift+Ctrl+A in the IntelliJ profile). Double Shift needs a key-release hook in the toolkit's key routing; it is the one open item |
| Quick Switch Editor, Recent Files (Ctrl+E) | **new** | **Search > Navigate > Recent Files...**: the files you used last, open or closed, latest first |
| Recent Locations (Ctrl+Shift+E) | already there | **Search > More Search Tools** |
| Last Edit Location (Ctrl+Q / Ctrl+Shift+Backspace) | **new** | Shift+Ctrl+Backspace in every profile: Ctrl+Q is Search Everywhere here, so IntelliJ's key is used |
| Quick Outline, File Structure (Ctrl+O / Ctrl+F12) | already there | **Go to Symbol in File**, filtered as you type; the Outline window |
| Call Hierarchy (Ctrl+Alt+H) | already there | as a call diagram |
| Open Implementation, Go to Implementation (Ctrl+T / Ctrl+Alt+B) | already there | **Go to Implementation** |
| Type Hierarchy (Ctrl+T / Ctrl+H) | **new** | **Navigate > Type Hierarchy...**: the supertypes and subtypes the server knows (`typeHierarchy`); a server without it (rust-analyzer today) gets a message, not a fake list |
| Go to Declaration, Ctrl+Click (F3 / Ctrl+B) | already there | also Ctrl+Click on a name |
| Quick Definition (Ctrl+Shift+I) | already there | **Peek Definition** |
| Quick Documentation, Show Tooltip Description (F2 / Ctrl+Q) | **new** | **Navigate > Quick Documentation** opens the hover popup at the caret from the keyboard. F2 in the Eclipse profile; the IntelliJ profile has no key (Ctrl+Q is Search Everywhere) |
| Back, Forward (Alt+Left/Right, Ctrl+[ / Ctrl+]) | already there | Alt+Left / Alt+Right or Ctrl+Alt+Left / Right |
| Go to Line (Ctrl+L / Ctrl+G) | already there | |
| Find in Workspace, Find Usages (Ctrl+H, Shift+Ctrl+G / Alt+F7) | already there | Find in Files, References window |
| Next / Previous Member (Shift+Ctrl+Down/Up / Alt+Down/Up) | **new** | steps through the file's Outline symbols; none without a language server |
| Next / Previous Occurrence, Highlight Usages in File (Ctrl+Shift+F7) | **new** (Next / Previous Usage in File) | the server's highlights are already shown as you move the caret; the commands step through them. No default key |
| Bookmarks (F11 / Ctrl+F11), Bookmarks view | already there | Toggle Bookmark, Next / Previous, the list |
| Numbered bookmarks (Ctrl+Shift+1..9) | skipped | Eclipse has none; Ctrl+1..9 are Quick Fix and the editor groups |
| TODO tool window | already there | **TODO: Show TODO Window** |
| Breadcrumbs with click, Sticky scroll | already there | |
| Scroll from Source, Select In (Alt+F1 / Alt+Shift+W) | **new** | **Select in Projects**; **Link with Editor** makes the tree follow the active file |
| Search history in Find, Find dialog (Ctrl+H) | already there | Up / Down in the Find box |
| Incremental Find (Ctrl+J) | skipped | the Find bar already finds as you type |

### Keys of the new commands

| Command | Eclipse profile | IntelliJ IDEA profile | Others |
|---|---|---|---|
| Recent Files | Ctrl+E | Ctrl+E | Ctrl+E |
| Last Edit Location | Shift+Ctrl+Backspace | Shift+Ctrl+Backspace | Ctrl+Shift+Backspace |
| Next / Previous Member | Shift+Ctrl+Down / Up | Alt+Down / Up | none |
| Quick Documentation | F2 | none | none |
| Type Hierarchy | Ctrl+T | Ctrl+H | none |
| Select in Projects | Shift+Alt+W | Alt+F1 | none |

Commands without a key are in the command palette and on the Keyboard page.

## Text editing

Sources: the IntelliJ IDEA [Windows default keymap
reference](https://www.jetbrains.com/help/idea/reference-keymap-win-default.html)
(Toggle Case, Join Lines, Extend/Shrink Selection checked there) and Eclipse's
default key bindings (from memory of the Eclipse reference card; Cyclic Expand
Word's Alt+/ in IntelliJ is also from memory).

| Feature | Eclipse / IntelliJ key | Decision |
|---|---|---|
| Move line up/down | Alt+Up/Down / Shift+Alt+Up/Down | exists (profile keys) |
| Duplicate line | Ctrl+Alt+Up/Down / Ctrl+D | exists; Eclipse keeps Ctrl+D = Delete Line, IntelliJ profile Ctrl+D = Duplicate |
| Delete line | Ctrl+D / Ctrl+Y | exists |
| New line below / above | Shift+Enter, Ctrl+Shift+Enter / Shift+Enter, Ctrl+Alt+Enter | exists |
| Extend / shrink selection by syntax | Alt+Shift+Up/Down / Ctrl+W, Ctrl+Shift+W | kept: the language server's selection ranges when there is one, else the tree-sitter nodes; new keys in both profiles |
| Line / block comment | Ctrl+/, Ctrl+Shift+/ | exists |
| CamelHump word stops | setting / setting | kept: View > Editor > CamelHump Word Stops (off by default); Ctrl+Left/Right and Ctrl+Backspace/Delete |
| Smart Home/End | Home | exists (first non-blank) |
| Delete word | Ctrl+Backspace/Delete | exists |
| Delete to line end | Ctrl+Shift+Delete / - | kept: Eclipse profile key for the existing Delete All Right |
| Join lines | Ctrl+Alt+J / Ctrl+Shift+J | kept: keys for the existing command |
| Toggle case | - / Ctrl+Shift+U | kept: Edit > Transform Case > Toggle Case (upper case, or lower when there is no lower-case letter) |
| Sort lines | - | exists |
| Multi-caret, add next occurrence, all occurrences | Alt+J, Ctrl+Alt+Shift+J | exists |
| Column selection | Alt+Shift+A / Alt+Shift+Insert | exists as Shift+Alt+drag; a keyboard column mode is open |
| Paste from clipboard history | Ctrl+Shift+V | exists (Clipboard History, Shift+Ctrl+Alt+Y; Ctrl+Shift+V pastes in a terminal) |
| Smart paste | automatic / "indent block" | kept: a multi-line block pasted where only blanks precede the caret takes the line's indentation (an empty line takes the indentation the brackets around give it); setting View > Editor > Smart Paste, on by default |
| Auto-close brackets and quotes, overtype, surround selection | automatic | exists |
| Bracket match highlight, jump to bracket | Ctrl+Shift+P / Ctrl+Shift+M | exists; Eclipse's Ctrl+Shift+P is the command bar in that profile, so Eclipse keeps Shift+Ctrl+\ |
| Code folding keys, fold all, regions, comments | Ctrl+Num-/+ | exists; fold imports is skipped (no import-group ranges outside the language server's folding ranges) |
| Live templates with Tab | Tab after the prefix | kept: Tab after a user snippet's prefix expands it |
| Postfix completion | IntelliJ `.if` `.var` `.for` `.not` `.return` | kept: Tab after `expr.key` for Rust, Python, JavaScript/TypeScript, Go, Java, C#, C++, C, Dart and Swift (a table per language family); not for languages where it does not fit |
| Cycle-expand word, hippie completion | Alt+/ | kept: Alt+/ (IntelliJ: Shift+Alt+/ backward); repeated Ctrl+Space is skipped, Alt+/ covers it |
| Indent guides, show whitespace, rainbow brackets, current line, word wrap, zoom with Ctrl+wheel | settings | exists |
| Trim trailing whitespace and final newline on save | settings | exists |
| Re-indent lines | Ctrl+I / Ctrl+Alt+I | kept: Edit > Text Selection > Auto-Indent Lines for bracket languages (Rust, C family, Go, Java, JavaScript, TypeScript, JSON, CSS, ...), read off the syntax tree; indentation-sensitive languages, strings, comments, statement continuations and files with syntax errors are left alone |
| Overwrite mode | Insert | kept: Insert, View > Editor > Overwrite Mode, block caret |
| Move statement up/down | - / Ctrl+Shift+Up/Down | skipped here: needs per-language statement ranges |
| Local history | Eclipse local history | exists |
| Undo granularity | - | exists (typing coalesces into one step) |
| Escape/unescape on paste into strings | IntelliJ | skipped: guessing the string kind is unreliable |

Notes:

- The new keys are in the key profiles (Tools > Options > Keyboard, rebindable)
  and in the command palette; the menu items are under **Edit**, **View > Editor**.
- Postfix and snippet expansion need no popup: type `items.for`, press Tab. If
  a completion list is open, Tab accepts that entry first (press Esc, then Tab).
