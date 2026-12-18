# Screencasts: script in, narrated MP4 out

Two series share one framework:

| Series | Folder | What it is | Plan |
|---|---|---|---|
| `ide` | `ide/` | Final Forge tutorials by what a developer wants to do. Each chapter says why before how. | 84 chapters (69 concept chapters, 13 fast reference tours, 2 pilots), about 6 hours, `ide/COVERAGE.md` |
| `craw` | `craw/` | Craw tutorials, philosophy first: the problem, the design idea, a demonstration, the honest limit. The language chapters are slide-only with real output. | 67 chapters (61 slide-only, 6 recorded), `craw/COVERAGE.md` |

You edit a text script, run one command, and get an updated narrated MP4 with captions. Everything heavy happens on the build
server **dn1** (headless display, Kokoro speech, ffmpeg). The host only holds the scripts and receives the results.

```text
docs/tools/screencast/
  run.sh                 the one command (host)         cast.py          the engine (runs on dn1)
  voice.py               narration synthesis            present.py       overlays, slides, cards (Pillow)
  lint-narration.py      narration linter               NARRATION.md     the style guide: READ IT FIRST
  settings.toml          voice, display, pacing         pronounce.toml   text for the ear (shared)
  audition.py  prosody_compare.py                       the voice audition tools
  <series>/series.toml   title, voice of the series     <series>/plan.toml     the authoring plan (source of truth)
  <series>/COVERAGE.md   work orders, generated         <series>/chapters/NN-name.cast
docs/screencast/out/<series>/       results on the host (git-ignored)
docs/screencast/voice-samples/      voice audition samples with a README table
```

## Commands

```bash
cd docs/tools/screencast
./run.sh ide chapter 07            # record one chapter (the others are not touched);  07,08 = several
./run.sh ide all                   # every chapter whose script, settings or IDE build changed, then the combined MP4
./run.sh ide dry 07                # run the steps fast, without recording: finds broken targets and waits in about a minute
./run.sh ide lint 07               # narration linter (runs by itself before synth and record; --no-lint skips)
./run.sh ide synth 07              # narration only: fills the audio cache and prints the speaking time
./run.sh ide status                # every planned chapter: script, lint, rendered or STALE, duration
./run.sh ide verify                # feature coverage: every feature in features.toml tagged by a `feature:` step? (--list, --chapters, --tagged, --headings)
./run.sh ide features              # regenerate ide/FEATURES.md (one row per feature) from ide/features.toml
./run.sh ide plan                  # regenerate ide/COVERAGE.md from ide/plan.toml
./run.sh ide captions 07 | remix 07    # captions from the last capture / new audio on the last capture (same timing)
./run.sh ide probe                 # start the IDE on a private display and print its controls (names and bounds)
./run.sh spelling                  # US-spelling check of docs/tools/screencast and docs/screencast
./run.sh craw chapter 02           # the same for the Craw series
```

Outputs per series, copied to `docs/screencast/out/<series>/` after every run: `NN-name.mp4`, `.vtt`, `.srt`, `.timeline.json`
(what happened when), `<series>-all.mp4` (title card, every chapter, chapter markers) with `-all.vtt` and `-all.srt`. On dn1 the
same files are in `$SC_HOME/out/<series>/`, raw captures and filter graphs in `$SC_HOME/work/<series>/NN/`, the narration cache in
`$SC_HOME/cache/tts/`.

**What makes it updateable.** Each `say` line is a WAV named by the hash of (voice, speed, pauses, filter chain, the text the model
sees); editing one line synthesizes only that line (the run prints `tts: ...` for each line it really synthesizes). Each chapter has a
`.hash` of (script, IDE build id, settings, pronunciation table, series title); an unchanged chapter is reused and `all` only
recombines. The build id is the hash of the `final-forge` binary in `~/screencast/bin`.

## Writing a chapter: the workflow

1. Read `NARRATION.md` and your chapter's work order in `<series>/COVERAGE.md` (goal, `covers:`, sample, state, sources, visuals).
2. Read the sources named in the work order. Say only what they support; check it on screen.
3. Write the narration first. Then add the steps that show it. Copy the structure of the pilots
   (`ide/chapters/01-first-look.cast`, `02-your-first-form.cast`, `craw/chapters/01-why-craw.cast`) and the toolbox example
   `ide/chapters/00-primitives.cast`, which uses every primitive once.
4. `./run.sh <series> lint NN` until clean. `./run.sh <series> dry NN` until it passes. `./run.sh <series> chapter NN`.
5. Watch frames (see the checklist), fix, repeat. Set the chapter's `status` in `<series>/plan.toml` to `done` and run `plan`.

### The `.cast` format

Plain text, one `key: value` per line, `#` comments. An indented line continues the line above (a `slide:` keeps its indented
lines as its spec). Headers come first, then the steps in order.

```text
title: Your first form                     # title card and chapter marker
goal: A form is a button, a label and one line of your own code.      # one-line learning goal (title card)
covers: form, Button, Label, Caption, handler    # concrete nouns the narration must name (the linter checks); from plan.toml
project: none                              # or a folder of the repo (samples/todo) copied to /tmp/Projects
theme: light                               # IDE theme
settings: some_ide_setting=value           # extra lines for the IDE's settings.txt (repeatable)
env: NAME=value                            # extra environment for the IDE (repeatable)
setup: edit main.craw 1                    # hidden --stdin-commands lines before recording (repeatable)

say: After this chapter you will be able to ...       # narration; starts at once, the steps after it run while it plays
sync:                                      # wait here until the narration line has finished
```

**Pacing.** Time zero is the first captured frame. Narration is one track: a `say` starts when the previous line has ended; the steps
after it run while it plays; `sync:` waits for it to end. The audio is placed at the start times that were recorded, so it cannot
drift from the picture. `//` inside a `say` marks a paragraph break (0.8 s pause). Silence while something happens is fine.

### Actions

| Step | Meaning |
|---|---|
| `click:` `dblclick:` `rightclick:` `move:` | Glide the pointer to a target, then click, double-click, right-click or hover. |
| `drag: A -> B` | Press at A, glide to B, release. |
| `scroll: n` | n wheel notches down (negative: up). |
| `type: text [@slow\|@fast]` | Type word by word with an uneven human rhythm (seeded by the text, so reproducible); over 60 characters is typed faster by itself. |
| `key: Ctrl+s Return` | One or more key chords; shown as keycaps when `present.auto_keys` is on. |
| `menu: File > New Items... => "New Items"` | Click the menu path (the popup is read with OCR); `=> title` waits for that window and retries up to three times. |
| `cmd: line` | A hidden `--stdin-commands` line (`edit file line`, `exec <command>`, `select Name`): instant, not shown as input. |
| `shell: command` | Run a shell command on dn1 (environment: `PROJ` = the sample copy, `HERE` = this folder). |
| `wait-ui: "name" [s]` / `wait-window: "title" [s]` | Wait for a control of that name / a window whose title contains the text (`"=Title"` = exactly). |
| `wait-text: "words" [s]` | Wait until OCR sees the words anywhere on the screen. |
| `wait-idle: [still] [max]` | Wait until the screen stops changing (a blinking caret does not count). Default 0.7 s still. |
| `wait-file: path [s]` | Wait for a file. |
| `pause: s` | Wait s seconds (prefer a `wait-*` step). |
| `fast: 8` ... `fast: off` | Play the stretch between them 8 times faster (a build). No narration may overlap it. |
| `mark: text` | Name a point in the timeline. |
| `pending: text` | A step for a feature that does not exist yet: logged and skipped. Never demonstrate a pending feature. |
| `feature: id [id ...]` | Tag the moment a feature of `<series>/features.toml` is **shown running or in use** (a typed snippet with its result visible, a UI interaction). Place it right after the step that makes the result visible. A spoken mention is not a demonstration. Unknown or pending ids fail `lint`. |
| `snap: name` | Save the screen to `work/<series>/NN/name.png` (an authoring aid). |

### Targets

| Form | Meaning |
|---|---|
| `x y` | Logical desktop pixels (the desktop is 1600x900; the capture is twice that). |
| `ui "Name" [role] [#n]` | A control of that name in the IDE's UI tree (MCP `get_ui_tree`), found at the time of the step. Good for tool bar buttons, the status bar and dialog buttons. `./run.sh <series> probe` lists names and bounds. Unreliable for page tabs (bounds off by about 24 px); no rows exist for the Object Inspector or the Tool Palette. |
| `text "Words" [in x y w h] [#n]` | Text read from the screen by OCR in a region (the region must be at least 100 px high, or the OCR finds nothing; it fails on inverted text, so also on a highlighted default button: target such a button with `ui` or coordinates). The first match from the top. |
| `win "Title" [dx dy]` | `win "Title"` is the center of a window of the IDE process (such as the program it started); `win "Title" dx dy` is the point dx, dy logical pixels from the window's TOP-LEFT corner (not from the center). |

Robust targets: prefer `ui` and `text` over coordinates when the control moves; use coordinates for fixed layout (the palette, the
inspector rows, the menu bar words are measured). Always `wait-*` for a result before the next click. The layout is deterministic
for the same build and window size, so a coordinate that works once keeps working.

### Presentation primitives (each used in `ide/chapters/00-primitives.cast`)

Rendered after the run from the timeline. Overlays that point at the screen (`highlight`, `callout`) zoom with it; screen-fixed
ones (`caption`, `lower`, `keys`, slides) do not.

| Step | Meaning |
|---|---|
| `highlight: <target> [for s]` or `highlight: x y w h [s]` | An amber box around a control or region (default 2.5 s). |
| `callout: [N] "label" @ <target> [for s]` | A label with a line to the target; with `N` a numbered badge. For `x y` points the label sits above or below. |
| `lower: "Feature" ["Shortcut or note"] [for s]` | A lower-third label at the bottom left. |
| `keys: "Ctrl+S" [for s]` | A keycap overlay (also automatic for `key:` steps). |
| `caption: "text" [s]` | A caption pill at the bottom center (use sparingly: the narration is captioned already). |
| `zoom: <target> [for s]` / `zoom: x y w h [s]` | An eased zoom and pan into a region (the capture is 2x physical, so it stays sharp); `zoom: out` eases back. Without `for` it holds until `zoom: out`. |
| `split: A \| B ["left" "right"] [at -s] [for s]` | Two live regions side by side on a dark card; `at -8` takes the left one from 8 s earlier (before and after). Blocks the steps for its duration. |
| `freeze: s` | Hold the current picture for s seconds while the narration goes on; blocks the steps. |
| `slide: <kind> [for s]` + spec | A full-screen designed card (blocks the steps for its duration); kinds below. |

Slide specs (indented lines under `slide:`):

```text
slide: title for 5                         # a title card
  title: Why Craw
  subtitle: The problem, the idea, the limit
slide: bullets for 8                       # each bullet is revealed in turn, spread over the duration
  title: The parts of the window
  - Menu bar and tool bar: every command
  - Status bar: position, size and state
slide: compare for 9                       # two columns: "Heading | point | point ..."
  title: Choosing Craw
  left: Craw | Short code | Interpreter for quick runs
  right: Hand-written Rust | Types everywhere | Fastest code
slide: diagram for 8                       # boxes and arrows; one `flow:` per row, revealed box by box
  title: What Craw does
  flow: Craw source -> Rust -> native program
slide: code for 10                         # a syntax-highlighted listing (Pygments) with an output panel revealed after it
  title: A pipeline in Craw
  lang: craw                               # craw (Python lexer), rust, python, ini ...
  highlight: 2                             # line numbers to mark
  > scores = [72, 95, 58]                  # code lines start with "> " (indentation after it is kept)
  > passed = scores |> filter((_ >= 60))
  output: passed: [72, 95] | total: 167    # output lines separated by |
```

Slides are PNGs cached by the render (they are cheap), drawn in the same palette as the title card; the only motion is a fade or a
reveal. `present.slide_background` in `settings.toml` is `gradient` (a faint dot grid, as in the form designer) or `flat`.

**Cards.** Every chapter gets a title card (series, chapter n of N, title, goal, a progress strip) and an end card that names the
next chapter. N and the next title come from `plan.toml`.

### Slide-only chapters (Craw language features)

A chapter with the header `mode: slides` (or whose steps are only `say`, `slide`, `next`, `feature`, `pause`, `sync`, `mark`, with no `project:`) renders **without
Xvnc, without the IDE and without recording**: straight from slide pictures and narration audio, in about 30 seconds (`./run.sh craw chapter NN`; many
authors can render at once, each with their own `SC_HOME`). It keeps the title card with progress strip, the end card, cross-fades between slides and the
caption files. The model is `craw/chapters/16-broadcasting-operators-part1.cast`.

**Time is the narration.** A `say` lasts as long as its audio plus a short gap; a `slide:` stays until the next `slide:`; `next:` reveals the slide's next stage at
that moment (put it *before* the `say` that talks about the new stage). A slide with several reveal states needs exactly states-1 `next:` steps (lint checks); with none,
the reveals are spread over the first two thirds of the slide. `slide: ... for N` is a minimum hold. `feature:` works as in recorded chapters (its time comes from the
narration timeline). The style is the series style: problem first, the design idea, the demonstration (a code slide with its real output), the honest limit, one summary sentence.

```text
mode: slides
say: After this chapter you will be able to ...
slide: code                                  # the problem, with a real run
  title: The problem: a loop for one idea
  lang: craw
  run: yes                                   # executes the snippet with the real craw at render time; the output panel is filled from it
  stages: 1-2, 3-5, output                   # stage 1 highlights lines 1-2 (earlier lines stay), stage 2 reveals 3-5, then the output panel
  > xs = [1, 2, 3]
  > result = []
  > for x in xs:
  >     result.append(x + 10)
  > print(result)
say: Adding ten to every item needs a loop, an empty list and an append.
next:
say: Three lines of bookkeeping hide one idea.
next:
slide: table                                 # operator table: results marked @ are evaluated by the real craw
  reveal: rows
  cols: Operator | Meaning | Example | Result
  row: .+ | add element by element | [1, 2, 3] .+ [10, 20, 30] | @
  row: .- | subtract element by element | [10, 20, 30] .- [1, 2, 3] | @
say: The dot works in front of other operators. Plus adds.
feature: bc.add
next:
slide: code
  title: The limit
  lang: craw
  run: yes
  expect: error "IndexError"                 # demonstrate a diagnostic deliberately; any other failure fails the render
  > print([1, 2, 3] .+ [1, 2])
```

| Slide kind | Spec | Notes |
|---|---|---|
| `code` | `> ` lines or `file: path` + `lines: 3-9`; `lang`, `highlight: 2-4`, `stages: 1, 2-3, output`, `run: yes`, `via: interp\|compiled\|shell`, `expect: error "text"` | Font autoscaled to the longest line and the line count (a snippet that cannot fit at 11 px fails the render: split it). The output panel (`ERROR` when `expect:` is set) appears at the `output` stage. `via: compiled` is `craw run`; `via: shell` runs a shell snippet with the configured `craw` on its PATH (CLI features). |
| `rust` | `> ` Craw lines | Two panels: your Craw and the Rust of the real `craw transpile` (long lines wrapped, bookkeeping removed). Two states: Craw first, Rust at the `next:`. |
| `table` | `cols:` and `row:` lines; `reveal: rows` | Columns named Symbol, Operator, Example, Result and similar are monospaced; a cell `@` in a table is replaced by the real result of the row's Example. `> ` lines are a prelude. |
| `steps` | `step: expression \| note \| result` | Numbered transformation steps, revealed one per `next:`; a result `@` is the real value of the expression (with the `> ` prelude). Use it for how `a \|> f \|> g` unfolds, how a macro expands, how `.+` walks a list. |
| `diagram` | `flow: A -[label]-> B -> C` (one per row) | Boxes and labeled arrows, revealed box by box. |
| `bullets`, `compare`, `title` | as before | |
| `image` | `file: craw/images/craw-form-window.png` | A real capture (frames of recorded chapters are in `craw/images/`). |

**Real output, never typed by hand.** The Craw build is one line in `settings.toml` (`[craw] bin`, or the `CRAW` environment variable). A snippet's result is cached by
(snippet, via, craw build id), so a new Craw build re-runs exactly what changed and the next render updates the video. A snippet that fails without `expect:` fails the
render with the snippet and the error. `run.sh` copies the Craw samples, tour lessons, examples and templates (text files) to dn1 so that `file: /mnt/c/Code/Craw/samples/x.craw` works.
`./run.sh craw dry NN` runs every snippet and checks the stage counts without rendering.

### Setting up state

`project:` copies a repository folder to `/tmp/Projects/<name>` (a fresh copy each run; the old one is moved aside). `setup:` lines
run before recording and `settings:`/`env:` configure the IDE. Needs by area:

| Need | How |
|---|---|
| A fresh IDE (Start page, New Items) | `project: none` |
| A sample with a form | `project: samples/todo` (also `gallery`, `polyglot`, `python_lab`, `haskell`, `ocaml`, `tui`, `android`) |
| A Craw project | `project: craw/samples/scores` (and your own under `craw/samples/`) |
| The Harbor Foods database | `setup: exec Add Sample Database`, then `wait-idle`; needs `libccl_data.so` in `~/screencast/bin` (present) |
| A git repository | `shell: cd $PROJ && git init -q && git add -A && git commit -qm start` |
| Another theme | `theme: dark` |
| Rust-analyzer running | `settings: analyzer_start=auto` and `wait-ui` for its ready state |
| A feature that needs a second machine, a phone or a provider key | Show the real dialog where one exists, and say plainly in the narration what the video does not show; use `slide: diagram` for the rest (see the work order) |

### Features: what must be shown

Each series has a machine-readable inventory, `<series>/features.toml` (generated once, then edited by hand), and a generated `FEATURES.md`: **one row per
feature** with its id, source (`file#heading`), the chapter planned to demonstrate it, the sample snippet or action, the visual plan, and a status
(`working` = the snippet ran on the current Craw build, `pending` = does not work yet: never demonstrate it, `live` = shown in the IDE or on a slide).
Craw rows are each README `###` section, each row of the operators table, each builtin family, each CLI command and flag, each ui-library component family and
event, each diagnostic code and each tour lesson; IDE rows are every command, tool window, tool bar button, editor key and menu entry of
`gui-inventory.txt`, every `##` section of the IDE guides and the README "In the IDE" bullets.

A feature counts as demonstrated only when a chapter has a `feature: <id>` step at the moment it is **shown running or in use**. `verify` fails until every
feature that can be shown is tagged in some written or rendered chapter, and `verify --tagged` prints the chapter and the video time of each
demonstration (taken from the timeline). The work order of a chapter (`COVERAGE.md`) lists its features and, for Craw, the exact snippet.

### Checklist for a finished chapter

- [ ] `lint` clean (warnings reviewed), speaking rate 140 to 155 words per minute (lint prints it, measured).
- [ ] `dry` passes, then a recording; duration between 1 and 5 minutes (as planned).
- [ ] Frames watched: extract one frame at each narrated action and look at them (`ffmpeg -ss T -i NN.mp4 -frames:v 1 f.png`; the final
      video has a 3 s title card before the timeline, so a timeline time T is T plus 3 in the video).
- [ ] Narration and picture agree: each sentence lands when its thing is on screen (compare `steps` and `clips` in the timeline).
- [ ] No personal data in frame: no user or host name, no real paths (the engine uses `/tmp/Projects`, `/tmp/ffcast`, a neutral HOME and
      shell prompt); check every dialog and the terminal. `./run.sh spelling` is clean (US spelling).
- [ ] Every claim in the narration is supported by the source named in the work order; limits are stated.
- [ ] every feature of the chapter's work order is tagged with a `feature:` step at the moment it is shown (`./run.sh <series> verify --chapters`).
- [ ] `plan.toml` status updated, `./run.sh <series> plan`, `./run.sh <series> verify` still reports nothing uncovered.

## Isolation: many authors at once

Each author sets their own `SC_HOME` (`SC_HOME=screencast-anna ./run.sh ide chapter 07`; relative to the home folder on dn1). It
holds that author's work, out and cache folders. The engine starts the run in a private mount namespace in which `/tmp/Projects` and
`/tmp/ffcast` are the author's own folders (the paths on screen stay the same), picks its own free X display number (from :100 up),
its own MCP port and its own private IDE HOME, and kills only its own processes. Models, the IDE build and the venv are shared and
read-only. Several runs on dn1 at once are expected; keep to one heavy cargo command per run.

## Voice

Kokoro-82M through `kokoro-onnx` (CPU, full-precision `kokoro-v1.0.onnx`, 24 kHz). The voice of each series is one line in its
`series.toml`: `[settings.voice] name = "af_heart"  speed = 0.8` for both series (the Craw series changed from `am_michael`, rejected for its accent, on 2026-12-03; see the Craw candidates table in `voice-samples/README.md`). A blend is
`"af_heart:0.6,af_sarah:0.4"`. `voice-samples/README.md` has the audition. Prosody (`voice.py`): sentences are synthesized one by
one (long ones split at a comma), trimmed of the model's own silence, faded 8 ms at the edges and joined with pauses set by the
punctuation (period 0.5 s, comma clause 0.2 s, colon 0.3 s, paragraph 0.8 s); the line then goes through a mild de-esser, a treble cut
and a gentle compressor; each chapter is normalized to -16 LUFS. `pronounce.toml` converts text for the ear (key chords, menu paths,
file extensions, abbreviations, identifiers); `[phonemes]` holds IPA hints for words the model says wrongly. No music.

## Build the IDE (once per IDE change)

```bash
dn1-build check                                   # syncs the source to dn1:~/code/FinalForge
ssh dn1 'bash -s' <<'EOF'
rsync -a --delete --exclude target --exclude target-win --exclude dist ~/code/FinalForge/ ~/code/FinalForge-sc/
export PATH=$HOME/.cargo/bin:$HOME/tools/sccache:$PATH RUSTC_WRAPPER=sccache
cd ~/code/FinalForge-sc && CARGO_TARGET_DIR=~/code/targets/FinalForge-sc cargo build --release -p final-forge --features tui
cp ~/code/targets/FinalForge-sc/release/final-forge ~/screencast/bin/
EOF
```

`~/rs-env.sh` was missing on dn1, so the PATH is set inline. `./run.sh setup` installs Kokoro and the fonts (see `setup-dn1.sh`).
Beside the binary in `~/screencast/bin`: `libccl_data.so` and the design libraries (`docs/tools/dn1-readme-shots/design-libs.sh`), so
the IDE builds no package at start. `~/screencast/bin/tools/` is first on the IDE's PATH: it holds `craw` and `libccl.so` (set through
`CRAW_CCL_LIB`). The pilots used copies of `~/code/targets/Craw-fix3/debug/craw` (2026-12-03 10:37, a debug build that already has
numeric coefficients) and `~/code/targets/Craw-container-ccl/release-fast/libccl.so`; refresh them with `cp -p` (a new `craw` is part of
no hash: use `--force`).

## How it works

```text
script (.cast) --parse--> steps;  say lines --Kokoro (voice.py)--> cached WAVs, durations measured
private mount namespace: /tmp/Projects, /tmp/ffcast
Xvnc :N (2x) + openbox + the IDE (private HOME) --> ffmpeg x11grab, 30 fps, near-lossless
steps run in real time: xdotool input; targets from the IDE's UI tree (MCP, read only), OCR, coordinates
timeline.json: narration start times, overlays, zooms, freezes, fast stretches, steps
ffmpeg, once: screen overlays -> cut speed / eased zoom / freeze -> fixed overlays, slides, splits -> lanczos scale to 1920x1080 ->
narration at the recorded times, loudnorm -> H.264 + AAC;  captions from the same timeline;  title card + body + end card
```

**Display route: X11 (Xvnc), not Wayland.** The brief asked for a 2x Wayland compositor first. On dn1 only `kwin_wayland` exists; it
starts with `--virtual --scale 2` but cannot be driven or recorded: no synthetic-input route (`wtype` and `ydotool` are absent;
`/dev/uinput` is root-only and would reach the host's real devices), its PipeWire screencast failed to connect, and spectacle only
makes stills. The proven route is used: Xvnc at twice the size with `GDK_SCALE=2 GDK_DPI_SCALE=1`, xdotool, `ffmpeg x11grab`. The
capture is 3200x1800 (1600x900 logical at 2x), scaled once at the end.

## Troubleshooting

| Symptom | Cause and fix |
|---|---|
| `narration lint failed` | Read the report (`file:line: error code: message`); fix the line, or `--no-lint` for a one-off. |
| `no IDE build in ~/screencast/bin` | Build and copy the IDE (above). |
| `no control 'X' in the UI tree` | `probe` lists the names; use `text` or coordinates for tabs, palette items and inspector rows. |
| A click on a menu item did nothing | `menu:` moves straight down first (a diagonal opens a neighboring menu) and retries with `=> "Window"`. |
| `capture did not start` | See `work/<series>/NN/capture.log`. |
| A dialog stays open | Add `wait-window` and `key: Escape`; small start-up prompts are dismissed automatically. |
| Dead air in the video | A `wait-*` took long: wrap it in `fast: 8` ... `fast: off`, or fix the wait (`wait-idle` ignores a blinking caret). |
| Leftover `Xvnc`, `openbox` or `final-forge` | Only the PIDs of a run are killed at its end; if a run was interrupted, kill exactly the PIDs printed at its start. Never `pkill` by name. |

## Known limits

- X11, not Wayland (above). The pointer is the X cursor drawn by the capture (`display.cursor_size` makes it larger).
- OCR targets (`text`, `menu`) take 1 to 2 seconds per lookup; the pointer waits meanwhile.
- No image anchors. `wait-text` and `text` need tesseract on dn1 (installed).
- The IDE build must come from the source tree the samples are copied from (`paths.repo`).
- Remote, WSL, device and provider-key features cannot run headlessly on dn1: the work orders plan an honest treatment for each.

### Slide details added from author feedback
- A literal bar inside a `row:`, `step:`, `cols:`, `left:` or `right:` cell is written `\|` (for example `a \|> f`); an unescaped `|` separates cells.
- Multi-file `run:` snippets (modules): inside a `code` slide with `run: yes`, a line `> #!file name.craw` starts another file; the lines after it go into that file in the temporary directory, and the lines before the first marker are `main.craw`, which is what runs. The whole listing, markers included, is shown on the slide. Compiled and interpreted runs both see the extra files.
- Long lines in the output panel are wrapped (continuation lines indented) instead of failing the render; only an output with too many wrapped lines for the panel fails, then show fewer lines.
- A `via: shell` snippet fails the render only on a non-zero exit status; stderr text such as `error:` with exit 0 (for example `cmd || true`) is shown, not rejected. `interp` and `compiled` snippets keep the strict rule: a non-zero status or `error:` on stderr fails unless `expect:` names the error.
- Emoji (U+1F000 and up) are drawn with the color emoji font in every slide text (code, tables, steps, titles, captions), scaled to the line height.
- A failing chapter in `chapter A,B,C` (or `all`) does not stop the others: failures are summarized at the end and the exit status is 1; good chapters are still copied back.
- `lint` errors when a `code` slide's `stages:` never reveals its last line (end with the last line number or `all`).
- In a `say`, words written in backticks are code terms and are exempt from the banned-word list (`super`); the linter lists them as `exempt` warnings. `//` is the paragraph break and is never reported as unpronounceable.

### Running and authoring notes (framework fixes from author feedback)
- **Remote runs.** Every `run.sh` call that runs on dn1 is a background job with a log (`SC_HOME/log/<series>-<mode>-<time>-<pid>.log`, `latest-<series>.log`). The foreground command only follows that log; if the connection drops, only the following reconnects, and the run is never started a second time. `run.sh <series> <mode> ... --bg` returns at once (use it when your tool cuts commands off after about 3 minutes); `run.sh <series> log` prints the last 80 lines, says whether the run has finished and, if it was a record run, copies its outputs. Two `record` runs of one series in one SC_HOME are refused with a message (`dry`, `probe`, `synth`, `lint` may run beside one).
- **Output copy-back** copies only files newer than the local ones (`rsync --update`) and only the chapters named on the command line (`all`: everything), and lists the files it copied.
- **Chapter numbers** match exactly (`5` and `05` are chapter 5; `50` is another chapter). Files with `scratch` in the name are ignored by `all`, by chapter selection, by `verify` and by `status` unless `--scratch` is passed; `status` lists the ignored ones.
- **Private folders.** Every run (`record`, `dry`, `probe`) gets its own `/tmp/Projects` and `/tmp/ffcast` (backed by `SC_HOME/runs/<time>-<pid>/`): empty at the start, so a `cp -r` in a `shell:` step cannot nest copies and concurrent runs never share them. Old run folders are not deleted automatically.
- **Displays.** A display `:N` (N from 100 to 199, searched from a random start) is skipped when its X socket, its lock file or the TCP ports 5900+N and 6000+N are in use (ports 6010 and up collide with ssh X11 forwarding); Xvnc starts with `-localhost -nolisten tcp` and, if it still fails to start, another number is tried (10 tries). Dummy lock files such as `/tmp/.X110-lock` are no longer needed.
- **`slide:` timing in a live chapter.** `slide: kind for N` shows the slide N seconds and the actions wait. Without `for` (or with `until: sync`) the slide stays until the next `sync:` or `slide:` (or the end) and the following steps run meanwhile. In a slide-only chapter a slide without `for` stays until the next `slide:`.
- **`before:` header.** Shell commands (one per line, like `setup:`) run on dn1 after the sample project is copied and before the IDE starts and the capture begins, so they are never in the video. `$PROJ` is the project copy, `$HERE` the tool folder.
- **`shell:` and `pgrep -f`:** a pattern matches the step's own shell; write one letter in brackets, `pgrep -f "[x]vnc"`, so the pattern does not match itself.
- **`drag: A -> B with ctrl`** (also `shift`, `alt`, or `ctrl+shift`): the keys are held (xdotool keydown/keyup) around the mouse press and release.
- **`type:`** keeps a leading space when there are two spaces after the colon (`type:  // saved` types ` // saved`); `{space}` is also a typed space.
- **`dry`** never synthesizes: a line already in the shared cache gives its exact length, a new line is estimated (about 2.6 words a second). `record` and `synth` fill the cache.
- **Stale detection** depends only on pronunciation entries that occur in that chapter's narration; the audio cache stays keyed by the final spoken text.
- **`verify --chapters`** lists every chapter with its tagged/total count (complete ones marked); `--list` shows only the incomplete ones with their missing ids.
- **OCR steps are slow under load:** `menu:` (OCR of the menu bar) and `text` targets can take many seconds on a busy server; prefer `ui` targets or coordinates. 
- **Closing a window:** xdotool on dn1 has no `windowquit`; use `shell: wmctrl -c "Title"` (the window title substring) instead.
- **Lint without dn1:** `run.sh ide lint` runs on dn1; the same check runs locally with `python3 cast.py ide lint [NN|all]` in this folder.
