#!/bin/bash
# Shots of the tool windows, the first run, the editor and the debugger, taken headless on dn1.
#   tools.sh [display-number] [shot names...]     (no names: every shot)
# Shots: first-run-start-page first-run-tour first-run-tour-run first-run-search-help (first run),
#        code-editor code-editor-polish search-view (editor).
# Needs: the staged IDE in ~/code/stage-tools (a copy of installer/stage with the help's assets/ from docs/out/html and a
# final-forge.exe built with `--features fake-debugger`, so a release honors FINAL_FORGE_FAKE_DEBUGGER), and the demo project ~/code/shot-proj/todo
# (a copy of C:/code/demos/todo with its git repository).  The debugger shots set FINAL_FORGE_FAKE_DEBUGGER (the
# scripted debug adapter of the tests): no real debugger runs under Wine.
. "$(dirname "$0")/lib.sh"
IDE_EXE=$HOME/code/stage-tools/final-forge.exe   # the staged build; not lib.sh's default (no DLLs or help beside it)
D=${1:-67}; shift
ONLY=" $* "
want() { [ "$ONLY" = "  " ] || [[ "$ONLY" == *" $1 "* ]]; }
shot_init "$D" tools
DEMO=$HOME/code/shot-proj/todo
# Cargo, git and curl for the Wine IDE (build-shims.sh): the host's real git and curl, cargo test; builds are not compiled.
export WINEPATH='Z:\home\raviteja\code\shot-bin'

# The IDE for a shot, once its start-up questions (rust-analyzer is not installed...) are answered.
ide_open() { [ -n "${FONTLINKS_DONE:-}" ] || { font_links; FONTLINKS_DONE=1; }; shot_ide "$@"; sleep 8; dismiss_prompts; sleep 1; }

# The symbols of the buttons and labels (check marks, arrows) come from a second font, as Windows does with its font
# links: Wine's own fonts lack them, the host's DejaVu Sans has them.
font_links() {
  local k='HKLM\Software\Microsoft\Windows NT\CurrentVersion\FontLink\SystemLink' f
  for f in "Segoe UI" "Tahoma" "MS Shell Dlg" "MS Shell Dlg 2" "Microsoft Sans Serif" "Arial" "Consolas" "Courier New" "Lucida Console" "Noto Sans" "DejaVu Sans" "DejaVu Sans Mono"; do
    wine reg add "$k" /v "$f" /t REG_MULTI_SZ /d 'DEJAVUSANS.TTF,DejaVu Sans' /f >/dev/null 2>&1
  done
  wineserver -k 2>/dev/null; sleep 1
}

# SHOT_SETTINGS for the next run: no language-server offer bar and no rust-analyzer question, plus the lines given.
settings() { SHOT_SETTINGS=$'feature.setup.no_offer.rust=true\nfeature.toolchain.prompted=rust-analyzer'; [ -n "$1" ] && SHOT_SETTINGS+=$'\n'"$1"; export SHOT_SETTINGS; }

# The demo project, fresh, its Cargo.toml pointing at the repository on this server.  Without .forge (the saved
# breakpoints) unless keep-forge is given.
demo_copy() {
  local dst=$SHOT_WORK/projects/todo
  rm -rf "$dst"; mkdir -p "$SHOT_WORK/projects"; cp -r "$DEMO" "$dst"
  sed -i "s#C:/code/RustStudio#$HOME/code/RustStudio-winbuild#" "$dst/Cargo.toml"
  [ "$1" = keep-forge ] || rm -rf "$dst/.forge"
  git -C "$dst" update-index --skip-worktree Cargo.toml 2>/dev/null   # the path edit above is not a change
  echo "$dst"
}

# Cuts a rectangle (relative to the IDE window) out of the virtual screen, with the windows over it, 1400 px wide at most.
snap_rect() {   # name X Y W H
  local w X Y; w=$(find_window "Final Forge"); eval "$(xdotool getwindowgeometry --shell "$w")"
  import -window root -crop "${4}x${5}+$((X+$2))+$((Y+$3))" +repage "$SHOTS_OUT/$1.png" && convert "$SHOTS_OUT/$1.png" -resize "1400x>" "$SHOTS_OUT/$1.png" && echo "  $1.png"
}
snap_ide() { snap_rect "$1" 0 0 "$IDE_W" "$IDE_H"; }
# A click at a point of the IDE window.
click_at() { local w X Y; w=$(find_window "Final Forge"); eval "$(xdotool getwindowgeometry --shell "$w")"; xdotool mousemove $((X+$1)) $((Y+$2)) click 1; sleep 0.7; }
# Drags the splitter at (700,$1) to (700,$2).
drag_y() { local w X Y; w=$(find_window "Final Forge"); eval "$(xdotool getwindowgeometry --shell "$w")"; xdotool mousemove $((X+700)) $((Y+$1)) mousedown 1 mousemove $((X+700)) $((Y+($1+$2)/2)) mousemove $((X+700)) $((Y+$2)) mouseup 1; sleep 1; }
tour_next() { local w X Y; w=$(find_window "Tour"); eval "$(xdotool getwindowgeometry --shell "$w")"; xdotool mousemove $((X+52)) $((Y+214)) click 1; sleep 1; }

# A throwaway project for the editor's polish shot: long lines (they wrap), nested brackets, a loop to scroll into.
mk_inventory() {
  local dst=$SHOT_WORK/projects/inventory; rm -rf "$dst"; mkdir -p "$dst/src"
  printf '[package]\nname = "inventory"\nversion = "0.1.0"\nedition = "2024"\n\n[dependencies]\n' > "$dst/Cargo.toml"
  {
    printf 'use std::collections::HashMap;\n\n/// What the shop has in stock: name to (count, price).\npub struct Inventory {\n    items: HashMap<String, (u32, f64)>,\n}\n\n'
    printf 'impl Inventory {\n    pub fn new() -> Self {\n        Inventory { items: HashMap::new() }\n    }\n\n    pub fn add(&mut self, name: &str, count: u32, price: f64) {\n        self.items.insert(name.to_string(), (count, price));\n    }\n\n'
    printf '    pub fn report(&self) -> Vec<String> {\n        let mut out = Vec::new();\n        for (name, (count, price)) in &self.items {\n'
    local i
    for i in $(seq 1 40); do
      printf '            out.push(format!("{name}: {count} x {price:.2} = {:.2}", (*count as f64) * price.max(%d.0)));  // step %d\n' $((i+9)) "$i"
    done
    printf '        }\n        out\n    }\n}\n\nfn main() {\n    let mut shop = Inventory::new();\n    shop.add("apple", 3, 0.5);\n    println!("{:?}", shop.report());\n}\n'
  } > "$dst/src/main.rs"
  echo "$dst"
}


# A small program for the debugger shots: the scripted debug adapter has two variables, x and v.
mk_dbgproj() {
  local dst=$SHOT_WORK/projects/orders; rm -rf "$dst"; mkdir -p "$dst/src"
  printf '[package]\nname = "orders"\nversion = "0.1.0"\nedition = "2024"\n\n[dependencies]\n' > "$dst/Cargo.toml"
  printf '//! Adds up some orders.\n\nfn main() {\n    let mut x = 42;\n    let v = vec![1, 2, 3];\n    for n in &v {\n        x += n;\n        println!("{x} after {n} of {v:?}");\n    }\n    let total = x + v.len() as i32;\n    println!("total {total}");\n}\n' > "$dst/src/main.rs"
  echo "$dst"
}

# A project with the to-do list's logic and tests (one of them fails), for the Test Explorer.
mk_testproj() {
  local dst=$SHOT_WORK/projects/todo-tests; rm -rf "$dst"; mkdir -p "$dst/src"
  printf '[package]\nname = "todo"\nversion = "0.1.0"\nedition = "2024"\n\n[dependencies]\n' > "$dst/Cargo.toml"
  cat > "$dst/src/main.rs" <<'RS'
//! The to-do list's logic: its lines and its status text.

/// Reads the tasks file's lines: `[x] done`, `[ ] to do`, or plain text.
fn parse_tasks(text: &str) -> Vec<(bool, String)> {
    let mut tasks = Vec::new();
    for line in text.lines() {
        let done = line.starts_with("[x] ");
        let task = line.trim_start_matches("[x] ").trim_start_matches("[ ] ").trim();
        if !task.is_empty() {
            tasks.push((done, task.to_string()));
        }
    }
    tasks
}

/// The status bar's text for `total` tasks of which `left` are not done.
fn status_text(total: usize, left: usize) -> String {
    match (total, left) {
        (0, _) => "Nothing to do. Type a task and press Enter.".to_string(),
        (n, 0) => format!("All {n} done."),
        (n, l) => format!("{l} of {n} left."),
    }
}

fn main() {
    println!("{}", status_text(parse_tasks("[x] Buy milk\n[ ] Write docs\n").len(), 1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_done_and_open_tasks() {
        let tasks = parse_tasks("[x] Buy milk\n[ ] Write docs\n");
        assert_eq!(tasks, vec![(true, "Buy milk".to_string()), (false, "Write docs".to_string())]);
    }

    #[test]
    fn skips_blank_lines() {
        assert_eq!(parse_tasks("\n  \n[ ] One\n").len(), 1);
    }

    #[test]
    fn plain_lines_are_open_tasks() {
        assert_eq!(parse_tasks("Call Bob"), vec![(false, "Call Bob".to_string())]);
    }

    #[test]
    fn status_counts_what_is_left() {
        assert_eq!(status_text(3, 1), "1 of 3 left.");
        assert_eq!(status_text(2, 0), "All 2 done.");
    }

    #[test]
    fn status_of_an_empty_list() {
        assert_eq!(status_text(0, 0), "Nothing to do.");
    }
}
RS
  echo "$dst"
}


# A small program for the AI shots: a greeting function and a loop with an unfinished println!.
mk_aiproj() {
  local dst=$SHOT_WORK/projects/greeter; rm -rf "$dst"; mkdir -p "$dst/src"
  printf '[package]\nname = "greeter"\nversion = "0.1.0"\nedition = "2024"\n\n[dependencies]\n' > "$dst/Cargo.toml"
  printf 'fn greet(name: &str) -> String {\n    format!("Hello, {name}!")\n}\n\nfn main() {\n    let names = ["Ada", "Linus"];\n    for n in names {\n        println!("{}", \n    }\n}\n' > "$dst/src/main.rs"
  echo "$dst"
}

# The assistant's config: the stand-in server (mock-ai.py) on this port, no key.
MOCK_PORT=27467
seed_assistant() { printf '%s\n' "provider=custom" "api=openai" "base_url=http://127.0.0.1:$MOCK_PORT/v1" "model=mock-model" "key_env=" "auto_approve=true" "mode=ask" "max_tokens=4000" "mcp_port=0" > "$1/assistant.txt"; }

# A project with the word "run" in a few files, for the search view.
mk_searchproj() {
  local dst=$SHOT_WORK/projects/ft-gui-proj; rm -rf "$dst"; mkdir -p "$dst/src" "$dst/docs"
  printf '[package]\nname = "ft-gui-proj"\nversion = "0.1.0"\nedition = "2024"\n\n[dependencies]\n' > "$dst/Cargo.toml"
  printf 'fn main() {\n    run();\n    println!("run twice");\n}\n\nfn run() {\n    let running = true;\n}\n' > "$dst/src/main.rs"
  printf '//! The library.\n\n/// Does the work: run it from main or from a test.\npub fn run_all() {\n    // run everything, then run the checks\n    let runs = 3;\n}\n' > "$dst/src/lib.rs"
  printf '# Notes\n\nRun the program.\nThen run it again.\n' > "$dst/docs/notes.md"
  echo "$dst"
}

# ---- first run: no project open ---------------------------------------------------------------------------------
if want first-run-start-page || want first-run-tour || want first-run-tour-run || want first-run-search-help; then
  export FINAL_FORGE_THEME=light
  settings "feature.help.dir=$(winpath "$(dirname "$IDE_EXE")/help")"
  mkdir -p "$SHOT_WORK/empty"
  IDE_H=1150 ide_open "$SHOT_WORK/empty"
  IDE_H=1150
  want first-run-start-page && snap_ide first-run-start-page
  if want first-run-tour || want first-run-tour-run; then
    send "exec Product Tour" 2000
    for i in 1 2 3 4 5 6 7; do tour_next; done
    xdotool mousemove 700 1100
    want first-run-tour && snap_ide first-run-tour
    tour_next; tour_next
    xdotool mousemove 700 1100
    want first-run-tour-run && snap_ide first-run-tour-run
    xdotool windowfocus "$(find_window Tour)"; send "key Escape" 800
  fi
  if want first-run-search-help; then
    send "exec Search Help" 2500
    xdotool type --delay 80 "breakpoint"; sleep 1.5
    snap "Search Help" first-run-search-help
    send "key Escape" 800
  fi
  IDE_H=920
fi


# ---- Check Environment: the host's own tools (rustc, cargo, nim, zig, git...) found through the bridge -----------------
if want first-run-check-environment; then
  export FINAL_FORGE_THEME=light
  settings "feature.help.dir=$(winpath "$(dirname "$IDE_EXE")/help")"
  mkdir -p /tmp/shot-tools-bin "$SHOT_WORK/empty"; cp "$HOME"/code/shot-bin/*.exe "$HOME"/code/shot-bin-env/*.exe /tmp/shot-tools-bin/
  # The IDE from a neutral path (the Craw tools beside it show in the report), the tools from /tmp.
  ln -sfn "$HOME/code/stage-tools" /tmp/shot-ide
  WINEPATH='Z:\tmp\shot-tools-bin' IDE_EXE=/tmp/shot-ide/final-forge.exe ide_open "$SHOT_WORK/empty"
  send "exec Check Environment" 12000
  snap "Check Environment" first-run-check-environment || snap_root first-run-check-environment
  send "key Escape" 800
fi

# ---- the editor -------------------------------------------------------------------------------------------------
if want code-editor; then
  export FINAL_FORGE_THEME=light; settings ""
  proj=$(demo_copy); ide_open "$proj"
  send "edit src/main_form.rs 131" 4000
  snap_rect code-editor 286 45 888 680
fi

if want code-editor-polish; then
  export FINAL_FORGE_THEME=light; settings $'feature.editor.word_wrap=true\nfeature.editor.bracket_colors=true'
  proj=$(mk_inventory); ide_open "$proj"
  send "edit src/main.rs 38" 4000; send "key Home" 1000
  snap_rect code-editor-polish 286 45 888 680
fi

if want search-view; then
  export FINAL_FORGE_THEME=light; settings ""
  proj=$(mk_searchproj); ide_open "$proj"
  send "edit src/main.rs 1" 3000
  send "exec Find in Files" 2000
  drag_y 726 400                            # the pane taller: the splitter above its tabs
  click_at 600 446; xdotool type --delay 80 "run"; sleep 2
  click_at 600 470; xdotool type --delay 80 "go"; sleep 2
  snap_ide search-view
fi



# ---- tests: the Test Explorer (cargo test runs for real, through the shim) -------------------------------------------
if want test-explorer; then
  export FINAL_FORGE_THEME=light; settings ""
  proj=$(mk_testproj); ide_open "$proj"
  send "edit src/main.rs 57" 3000
  send "exec Test: Test Explorer" 2000
  send "exec Run All Tests" 30000
  send "key Ctrl+End" 1500
  snap_rect test-explorer 286 45 889 870
fi

# ---- source control: the pane and the diff against the last commit ----------------------------------------------------
if want source-control; then
  export FINAL_FORGE_THEME=light; settings ""
  proj=$(demo_copy); ide_open "$proj"
  send "edit src/main_form.rs 1" 3000
  send "exec Source Control" 2000
  send "exec Compare with Last Commit" 5000
  snap_ide source-control
fi


# ---- the AI assistant (against the stand-in server) ------------------------------------------------------------------
if want ai-assistant || want ai-review || want ai-inline; then
  export FINAL_FORGE_THEME=light
  python3 "$(dirname "$0")/mock-ai.py" $MOCK_PORT >/dev/null 2>&1 &
  MOCK_PID=$!; sleep 1
  settings "feature.ai.inline=true"
  export PROFILE_HOOK=seed_assistant
  proj=$(mk_aiproj); ide_open "$proj"
  send "edit src/main.rs 8" 3000
  send "exec AI Assistant" 2500
  drag_y 726 520
  click_at 600 898; xdotool type --delay 60 "Explain src/main.rs"; xdotool key Return; sleep 9
  want ai-assistant && snap_rect ai-assistant 286 45 889 870
  # A change: the assistant's edit waits for review as a diff (Ask mode).
  click_at 541 561; sleep 1.5            # New chat
  click_at 600 898; xdotool type --delay 60 "Make greet shout"; xdotool key Return; sleep 9
  want ai-review && snap_rect ai-review 286 45 889 340
  click_at 437 84; sleep 4               # Reject All: nothing changes
  # An inline completion: ghost text after the caret (Alt+\ asks at once).
  send "edit src/main.rs 8:25" 2500
  xdotool key alt+backslash; sleep 5
  want ai-inline && snap_rect ai-inline 286 45 889 260
  kill $MOCK_PID 2>/dev/null
  unset PROFILE_HOOK
fi

# ---- the debugger (the scripted debug adapter: FINAL_FORGE_FAKE_DEBUGGER) --------------------------------------------
if want debugger || want debugger-inline-values || want debugger-inline-format || want debugger-disassembly || want debugger-instruction-breakpoint || want debugger-memory || want debugger-write-memory; then
  # The IDE wants a debug adapter program to exist (any file will do: the scripted adapter answers instead of it).
  export FINAL_FORGE_THEME=dark FINAL_FORGE_FAKE_DEBUGGER=1
  settings "feature.debug.adapter=lldb-dap"$'\n'"feature.debug.path.lldb-dap=$(winpath "$HOME/code/shot-bin/cargo.exe")"
  proj=$(mk_dbgproj); ide_open "$proj"
  send "edit src/main.rs 8" 3000
  send "exec Toggle Breakpoint" 1000
  send "exec Start Debugging" 7000
  # Dark: the paused program with Locals (v opened), then the machine code and the memory.
  send "exec Locals" 1500
  click_at 297 747; sleep 1
  want debugger && snap_ide debugger
  send "exec Go To Disassembly" 3000
  want debugger-disassembly && snap_rect debugger-disassembly 286 45 889 870
  click_at 700 431; send "exec Toggle Breakpoint" 1500
  send "exec Windows: Breakpoints" 1500
  want debugger-instruction-breakpoint && snap_rect debugger-instruction-breakpoint 286 45 889 870
  send "exec Windows: Memory" 2000
  click_at 480 706; xdotool type --delay 80 "0x2000"; xdotool key Return; sleep 2
  want debugger-memory && snap_rect debugger-memory 286 665 889 250
  click_at 703 706; sleep 2             # Write...
  want debugger-write-memory && snap_rect debugger-write-memory 286 380 889 540
  send "key Escape" 800

  # Light: inline values, with the format-string variables.
  export FINAL_FORGE_THEME=light
  proj=$(mk_dbgproj); ide_open "$proj"
  send "edit src/main.rs 8" 3000
  send "exec Toggle Breakpoint" 1000
  send "exec Start Debugging" 7000
  send "exec Locals" 1500
  click_at 297 747; sleep 1
  want debugger-inline-values && snap_ide debugger-inline-values
  want debugger-inline-format && snap_rect debugger-inline-format 286 70 889 270
fi
shot_done
echo "shots in $SHOTS_OUT"
