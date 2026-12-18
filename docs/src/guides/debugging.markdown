# Debugging

Final Forge debugs Rust, Nim and Zig programs inside the IDE: breakpoints
in the gutter (conditional, hit count, logpoints, function and data
breakpoints, instruction breakpoints in the Disassembly), stepping by line
or by instruction, Set Next Statement (the caret's line, or drag the
yellow arrow), the call stack and threads, local variables you can change,
inline values in the editor, watches, values under the mouse, the
Disassembly, the Memory view (which can also write), the modules,
exception settings and a Debug Console with completion and history.
Everything is on the **Debug** menu (with its **Windows**,
**Breakpoints**, **Code and Data Views** and **Debug Adapters** submenus), on
the tool bar, in the editor's and the panes' right-click menus and in the
command palette. A **Data Visualizer** shows tables, plots, object graphs and
images of the paused program's values (see [Visualizing data](#visualizing-data)).

## A first session

1. Open a project and a source file.
2. **Set a breakpoint**: click in the margin left of the line numbers, or
   put the caret on the line and press <kbd>F5</kbd> (**Debug > Toggle
   Breakpoint**). A red dot appears and the line turns red.
3. **Start debugging**: <kbd>Shift</kbd>+<kbd>F9</kbd> (**Debug > Start
   Debugging**, or the green-and-red tool bar button). Final Forge builds
   the program with debug information (the Debug configuration, whatever
   the status bar says), starts it under the debugger and shows the
   **Debug Console**.
   With breakpoints set, plain <kbd>F9</kbd> starts under the debugger too,
   as in Delphi.
4. When the program reaches the breakpoint it stops: a yellow arrow and a
   yellow line mark where it is, **Locals** shows its variables, **Call
   Stack** shows how it got there, and the values of the variables show in
   gray at the end of the lines that use them.
5. Step with <kbd>F8</kbd> (Step Over), <kbd>F7</kbd> (Step Into),
   <kbd>Shift</kbd>+<kbd>F8</kbd> (Step Out), or continue with
   <kbd>F9</kbd>. **Stop Debugging** is <kbd>Shift</kbd>+<kbd>F5</kbd> (or
   <kbd>Ctrl</kbd>+<kbd>F2</kbd>, Program Reset, while debugging).

![Paused at a breakpoint: the yellow arrow, inline values at the ends of the lines, and Locals below (dark theme)](../images/debugger.png)

**Run > Run** (<kbd>F9</kbd> without breakpoints) and **Debug > Run Without
Debugging** still run the program the fast way, without the debugger.

## The Debug menu

| Command | Key | Does |
|---|---|---|
| **Start Debugging** / **Continue** | <kbd>Shift</kbd>+<kbd>F9</kbd>; <kbd>F9</kbd> while paused | builds and debugs; continues a paused program |
| **Run Without Debugging** | | Run > Run |
| **Attach to Process...** | | debugs a program that is already running (pick it from the list) |
| **Pause** | | stops the program where it is |
| **Stop Debugging** | <kbd>Shift</kbd>+<kbd>F5</kbd>, <kbd>Ctrl</kbd>+<kbd>F2</kbd> | ends the program (detaches from an attached one) |
| **Restart** | <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F5</kbd> | stops, builds and debugs again |
| **Step Over** | <kbd>F8</kbd>, <kbd>F10</kbd> | runs the current line |
| **Step Into** | <kbd>F7</kbd> | goes into the function the line calls |
| **Step Out** | <kbd>Shift</kbd>+<kbd>F8</kbd>, <kbd>Shift</kbd>+<kbd>F11</kbd> | runs until the function returns |
| **Run to Cursor** | <kbd>F4</kbd>, <kbd>Ctrl</kbd>+<kbd>F10</kbd> | runs to the caret's line (starts debugging when nothing runs) |
| **Code and Data Views > Set Next Statement** | <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F10</kbd> while paused | the paused function goes on at the caret's line (or drag the yellow arrow in the gutter) |
| **Code and Data Views > Step Over Instruction** / **Step Into Instruction** | | one machine instruction (Step Over does this while the Disassembly is in front) |
| **Toggle Breakpoint** | <kbd>F5</kbd> | a breakpoint on the caret's line, or none (in the Disassembly: an instruction breakpoint on the caret's instruction) |
| **Breakpoints > New Function Breakpoint...** | | stops when a function is called, by its name |
| **Breakpoints > New Data Breakpoint** | | stops when the variable selected in Locals changes |
| **Breakpoints > Breakpoint Properties...** | | condition, hit count, log message, enabled |
| **Breakpoints > Enable/Disable Breakpoint** | | keeps the breakpoint but skips it |
| **Breakpoints > Delete All Breakpoints** | | every kind: source, function, data and instruction breakpoints |
| **Breakpoints > Break on Panic** | | stops when the program panics (on by default) |
| **Breakpoints > Exception Settings...** | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> | which exceptions stop the program (the adapter's list), with conditions |
| **Add Watch...** | <kbd>Ctrl</kbd>+<kbd>F5</kbd> | an expression evaluated at every stop |
| **Code and Data Views > Evaluate...** | <kbd>Ctrl</kbd>+<kbd>F7</kbd> | evaluates an expression once (the result goes to the Debug Console) |
| **Code and Data Views > Go To Disassembly** | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | the paused code as machine instructions, in an editor tab |
| **Code and Data Views > Show Inline Values** | | the variables' values at the end of the lines (on by default) |
| **Code and Data Views > Visualize Data...** | | shows the variable selected in Locals or Watches (else the selected text or the word at the caret) in the Data Visualizer; while paused |
| **Windows** | | Debug Console, Call Stack, Locals, Watches, Breakpoints, Threads, Modules, Memory (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>M</kbd>), Disassembly, Data Visualizer |
| **Debug Adapters > Debugger Setup...** | | which debuggers are installed, and how to get one |
| **Debug Adapters > Download Debug Adapter (CodeLLDB)...** | | fetches CodeLLDB from GitHub into Final Forge's folder (it asks first) |

Run to Cursor, Set Next Statement, Toggle Breakpoint, Breakpoint
Properties, Add Watch, Evaluate and Go To Disassembly are also on the
editor's right-click menu; Add Watch and Evaluate start from the selected
text or the expression under the caret. Every command is in the command
palette too, with "Debug: View Memory of the Selected Variable" and
"Debug: Edit the Selected Variable's Value". Commands the debug adapter
cannot do are grayed while debugging.

## Breakpoints

- **Click** the margin left of the line numbers to set or remove one. A
  breakpoint is a red dot (`●` in the [terminal IDE](terminal-ide.markdown)); the
  other marks of the margin are in [Marks in the gutter](code-editor.markdown#marks-in-the-gutter).
- **Right-click** it for **Breakpoint Properties**:
  - **Condition**: stop only when it is true (`i == 10`,
    `name.len() > 3`), in the debugger's expression syntax.
  - **Hit count**: stop on that hit (`5`).
  - **Log message**: makes it a **logpoint**, drawn as an orange diamond:
    instead of stopping, the program prints the message to the Debug
    Console and goes on. `{x}` prints the value of `x`.
  - **Enabled**: a disabled breakpoint is a hollow circle and is skipped.
- A conditional breakpoint is a red diamond. A breakpoint the debugger
  could not place (no code on that line) turns gray while debugging; one it
  moved goes to the line that has code.
- Breakpoints follow your edits and are kept with the project (in
  `.forge/debug.json`, with the watches, the function and data breakpoints
  and the exception settings).

The **Breakpoints** pane lists them all (source, function, data and
instruction breakpoints): the check box enables one, double-click goes to
it (an instruction breakpoint opens the Disassembly), and its buttons
edit, delete, disable or enable them all; **Delete All** deletes every
kind. **F2** edits a row in
place: type `when <condition>` and `hit count <n>` after the location
(`src/main.rs:12  when i > 3  hit count 2`).

### Function breakpoints

**Debug > Breakpoints > New Function Breakpoint...** (or **New
Function...** in the Breakpoints pane) stops when a function is called:
type its name (`parse`, or with its path, `my_crate::parser::parse`).
Properties sets a condition and a hit count. Function breakpoints are kept
with the project; one the debugger cannot find says so in the pane.

### Data breakpoints

Select a variable in **Locals** and choose **Break When Changed** (the
button, the right-click menu, or **Debug > Breakpoints > New Data
Breakpoint**): the program stops when its value changes, whatever code
changes it. Data breakpoints use the processor's watchpoints (only a few
can be set at once).

The project keeps a data breakpoint (in `.forge/debug.json`, as
`dataBreakpoints`: the expression and the function it was set in). The
address it watched belongs to that run, so the next session sets it again
by itself: when the program stops in that function, or else at a hidden
breakpoint on the function's start, after which the program goes on by
itself and stops when the value changes. Until then the Breakpoints pane
shows it as `Data: count changes  (set when the program stops in
my_app::main)`. **Delete** removes it from the project.

### Instruction breakpoints

In the **Disassembly**, click left of an instruction (or put the caret on
its row and press <kbd>F5</kbd>) to stop when that instruction runs; click
the red dot again to remove it. The Breakpoints pane lists it as
`Instruction: 0x55555557139b  main.rs:6  my_app::main`, and the program
stops with the reason "instruction breakpoint". Instruction breakpoints
last for the debug session: the program's addresses change from run to
run. They need an adapter that has `setInstructionBreakpoints`; Final
Forge says so when the adapter has none.

![The Disassembly under GDB: the yellow arrow on the next instruction, a red instruction breakpoint four instructions on, and the Breakpoints pane listing it as Instruction: 0x55555556D9FB main.rs:11](../images/debugger-instruction-breakpoint.png)

### Exceptions and panics

**Debug > Exception Settings...** lists the exceptions the debug adapter can
stop on (CodeLLDB: C++ throw, C++ catch, Rust panic), each with a condition
where the adapter takes one (an exception type). The choices are kept with
the project. **Break on Panic** stays on its own (it is on the dialog too):
for Rust it stops in `rust_begin_unwind`, where every panic starts, and the
Call Stack selects the first frame of your own code, so you see the line
that panicked and its variables.

## While the program is paused

- **Inline values**: the values of the paused function's variables show at
  the end of the lines that use them, in gray, from the function's first
  line to the paused one (as in Visual Studio). A variable named inside a
  format string counts too (`println!("{total} {s:?}")`, Nim's
  `fmt"{count}"`). **Debug > Code and Data Views > Show Inline Values** (or Tools > Options >
  Debugger) turns them off.

  ![Paused at a breakpoint: inline values at the ends of the lines and Locals below (light theme)](../images/debugger-inline-values.png)

  ![Inline values on Linux: at the breakpoint on line 8, the println! names x, n and v in its format string, and x = 42, v = Vec(3) show at the end of the line](../images/debugger-inline-format.png)
- **Locals**: the variables of the selected frame. Click the expander of a
  struct, a vector or a pointer to see inside it. Right-click a variable
  (or use the buttons above the list) for:
  - **Edit Value** (<kbd>F2</kbd>, or double-click): type a new value and
    press <kbd>Enter</kbd>; the watches and the inline values follow. A
    value the debugger refuses puts the old one back and says why.
  - **Add Watch**, **Break When Value Changes** (a data breakpoint),
    **View Memory** (the Memory pane where a pointer points; for a `Vec`,
    a `String`, a `Box` and the like, their heap buffer, the elements; else
    the variable itself), **Copy Value**.

  A variable shown as "not available here" has no value yet at the paused
  line: its `let` is further down (or it went out of scope).
- **Watches**: your expressions, evaluated at every stop in the selected
  frame. **Add...**, **Edit...** (or double-click), **Remove**;
  <kbd>F2</kbd> changes a watch's value where the adapter can assign to
  expressions.
- **Call Stack**: the threads; the stopped one shows its frames.
  Double-click a frame to see its line (green) and its variables. Frames
  without source (the standard library's) are grayed.
- **Threads** (Debug > Windows > Threads): every thread, the current one
  marked; double-click one to switch to it (Call Stack, Locals, the editor
  and the steps follow it). **Run This Thread Only** keeps the others
  frozen while you step, where the adapter can.
- **Set Next Statement**: put the caret on a line of the paused function
  and press <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F10</kbd> (or right-click
  > Set Next Statement), or drag the yellow arrow in the gutter to that
  line: the arrow moves there without running the code between. Use it to
  repeat a line or to skip one; the variables keep their values. Only the
  top frame's arrow drags (its tooltip says so), and only with an adapter
  that can move the program (`gotoTargets`); a click on the arrow's line
  still sets or removes a breakpoint.
- **Hover**: rest the mouse on a variable or a field (`self.items.len`) to
  see its value.
- **Debug Console**: the program's output, and an **Evaluate** box: type
  an expression and press <kbd>Enter</kbd>; <kbd>Shift</kbd>+<kbd>Enter</kbd>
  adds a line, <kbd>Up</kbd>/<kbd>Down</kbd> recall earlier entries,
  <kbd>Ctrl</kbd>+<kbd>Space</kbd> or <kbd>Tab</kbd> completes (the frame's
  variables, your watches and the debugger's own commands) in a list above
  the box. A line starting with a back-quote (`` ` ``) goes to the debugger
  itself (`` `bt``, `` `info registers`` with GDB, `` `frame variable``
  with LLDB).

## Skipping library code when stepping

**Step Into** can wander into the standard library or a dependency. With
**Skip library and std frames when stepping into** on (Tools > Options >
Debugger; on by default, or **Debug: Toggle Skipping Library Frames** in the
command palette), a Step Into that stops in code outside your project folders
(std, crates of the registry, the Rust sysroot, a frame with no source) steps
out again, up to 20 times in a row, and the status line says "Skipped N
library frames". Frames of your own code, Step Over, Step Out, Continue and
breakpoints are not affected. If a frame is still library code after 20
steps the debugger stops there and says so.

A project can skip more by pattern: **Debug: Edit Skip Files** opens
`.forge/debug.json` (beside the breakpoints, which keep it):

```json
{ "skipFiles": ["**/generated/**", "bindings.rs"] }
```

Patterns are globs matched against the file's path with `/` separators; one
without a `/` matches a file name anywhere. The Call Stack shows skipped
frames dimmed.

## Disassembly, memory and modules

- **Disassembly** (Debug > Code and Data Views > Go To Disassembly,<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd>,
  or right-click in the editor): the paused code as machine instructions in
  an editor tab: address, instruction bytes and instruction, with the
  source lines between them (shaded) and the yellow arrow on the next
  instruction. While it is in front, **Step Over** and **Step Into** go one
  instruction at a time, and it stays in front as you step (the source
  line is marked behind it); its buttons do too, and **Go To Source** goes
  back. Double-click a source row to open that line. Click left of an
  instruction (or <kbd>F5</kbd>) for an [instruction
  breakpoint](#instruction-breakpoints).

  ![The Disassembly tab: source lines between the instructions, the yellow arrow on the next one](../images/debugger-disassembly.png)
- **Memory** (Debug > Windows > Memory, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>M</kbd>):
  256 bytes at a time, 16 to a row, in hex and as text (`??` where nothing
  can be read). Type an address (`0x7ff6...`) or an expression (`&x`) and
  press <kbd>Enter</kbd>; **Previous** and **Next** page through. From
  Locals, **View Memory** opens it at a variable (for a `Vec` or a
  `String`, at its elements; type `&v` for the `Vec` itself).

  **Write...** (or double-click a row) changes memory: the dialog holds
  the row's address and bytes (`0x7FFE1A20: 48 65 6C 6C 6F ...`); edit
  the bytes, in hex, or type a quoted text (`0x7FFE1A20: "Hi\n"`, with
  `\n`, `\t`, `\0`, `\\`, `\"` and `\xNN`), and press OK. The program's
  memory changes at once; the view, Locals and the watches are read again.
  Writing needs an adapter that has `writeMemory`.

  ![The Write Memory dialog over the Memory pane, holding the first row's address and bytes](../images/debugger-write-memory.png)

  ![The Memory pane: an address box, Previous and Next, and the bytes in hex and as text](../images/debugger-memory.png)
- **Modules** (Debug > Windows > Modules): the executables and libraries the
  program loaded, with whether their debug information was found (yours in
  bold) and their addresses.

## Visualizing data

The **Data Visualizer** (Debug > Windows > Data Visualizer, a tab of the
bottom pane) shows a value of the paused program as a table, a plot, an
object graph or an image. Select a variable in Locals or Watches and choose
**Debug > Code and Data Views > Visualize Data...**, or open the visualizer,
type a variable or an expression of the paused frame in its box and click
**Load** (<kbd>Enter</kbd> does the same). **Refresh** reads the value again;
a step or a resume clears what is shown.

The box beside the buttons picks the mode:

- **Table**: one row per element, with its **Name** and **Value**, and a
  column for each field of the elements that are records; the fields of
  different rows are joined (up to 32 columns of fields), and a field a row
  does not have is left empty.
- **Plot**: draws one numeric column as a line; the column box picks which
  (the first numeric one at first). Missing and nonnumeric values leave
  gaps.
- **Objects**: a graph of the value and the objects it refers to, one box
  per element or field, as far as the elements loaded. It fits the pane
  when the pane is resized; the mouse wheel zooms around the pointer,
  <kbd>+</kbd> / <kbd>-</kbd> zoom, <kbd>Home</kbd> fits it again, and
  dragging empty space pans.
- **Image**: shows a byte collection as pixels. Set **Pixels W x H** (16 x
  16 at first), the format (Gray8, RGB8, RGBA8 or BGRA8) and the zoom (Fit
  or 1x to 16x), then click **Render**. An image is limited to 65,536
  bytes.

**Large collections are read a page at a time.** Locals and Watches show
a large collection as ranges of 100 elements, each loaded when you expand
it, and the Data Visualizer loads 128 rows at a time: **Previous** and
**Next** page through them (the debug adapter must support variable
paging). Nothing reads the whole collection at once.

**Copy CSV** copies the table on display, with its column headings, to the
clipboard. A text cell that starts with `=`, `+`, `-` or `@` and is not a
number is written with a leading single quote, so a spreadsheet does not
run it as a formula.

### Snapshots

**Capture**, **Compare** and **Clear** (beside the mode box) keep one
snapshot of a table page and compare it with the current one, for example
before and after a step:

1. Load a table and press **Capture**: the page on display is kept as plain
   text (up to 128 rows of 32 fields and 1 MiB per value; a larger page is
   refused, never cut).
2. Step or resume, load the value again, and press **Compare**. The
   **Comparison** mode lists each row and field as *unchanged*, *changed*,
   *added* or *removed* with its **Before** and **Current** values; a field
   that is missing is not the same as an empty one. **Previous** and
   **Next** page through the comparison (128 entries a page) and **Copy
   CSV** exports all of it.
3. **Clear** drops the snapshot and the comparison.

Rows are matched by their names and fields by their names, and values are
compared as text (no numeric differences are computed). A comparison is
refused for rows with duplicate names, for a different variable, page,
thread or frame, and for values that have no expression to evaluate again.
A snapshot stays until you clear it, the session ends or another project is
opened.

## Debug adapters

Final Forge talks to a debugger through the Debug Adapter Protocol, the one
VS Code uses. The debuggers are separate programs, found where they are
usually installed:

| Adapter | Where | Notes |
|---|---|---|
| **CodeLLDB** | the VS Code extension `vadimcn.vscode-lldb` (used from the VS Code extensions folder), or fetched by **Debug > Debug Adapters > Download Debug Adapter** | best for Rust on Windows and Linux |
| **lldb-dap** | LLVM (`winget install LLVM.LLVM`; `pacman -S lldb`; `apt install lldb`) | tested on Linux with LLVM 22 |
| **GDB** 14 or later | `pacman -S gdb`, `apt install gdb`; MSYS2 on Windows | `gdb -i dap`; best for Nim; tested on Linux with GDB 18 |

**Debug > Debug Adapters > Debugger Setup** lists what was found. When none is, Start
Debugging says what to install and offers to download CodeLLDB.
**Tools > Options > Debugger** chooses the adapter (or Automatic), sets the
path of each, turns Break on Panic and the inline values on or off, and
picks the keyboard scheme.

### Downloading CodeLLDB

**Debug > Debug Adapters > Download Debug Adapter (CodeLLDB)...** (also offered when no
adapter is found) looks up CodeLLDB's latest release on GitHub and shows
what it would download (the address, the size and the SHA-256 GitHub
publishes for it) before anything is fetched. Say **Yes** and it is
downloaded with Final Forge's own HTTP client, checked against that checksum and size, and
unpacked into `%LOCALAPPDATA%\FinalForge\debug-adapters\codelldb` (on
Linux, `~/.local/share/final-forge/debug-adapters/codelldb`); nothing is
installed system-wide. Final Forge then finds it like any other adapter.

### Rust values

`Vec`, `String`, `&str`, `Option`, `HashMap`, `Rc`, enums and slices show
as Rust writes them (`size=3` with `[0] = 1`..., `"hello"`, `Some(5)`). The
formatters are rustc's own, from the active toolchain (`lib/rustlib/etc`):
lldb-dap imports them; CodeLLDB is pointed at a copy Final Forge makes
(MSVC toolchains lack the `lldb_commands` file CodeLLDB looks for, which is
why CodeLLDB alone says "Could not find LLDB data formatters" there); GDB
loads rustc's pretty printers as `rust-gdb` does: the program names them,
and Final Forge puts the toolchain's folder on GDB's source path and
marks it safe (without that, GDB shows the raw structs: `buf`, `ptr`,
`cap`).

### Per language

| Language | Build for debugging | Adapters, in order | Break on Panic |
|---|---|---|---|
| Rust | `cargo build` (dev profile) | CodeLLDB, lldb-dap, GDB | `rust_begin_unwind` (where every panic starts) |
| Nim | `nimble build --debugger:native` (a forms project builds its CCL runtime first) | GDB, lldb-dap, CodeLLDB (Windows: CodeLLDB, lldb-dap, GDB: MSVC builds have PDB) | `reportUnhandledError` (an exception nobody caught) |
| Zig | `zig build` (Debug) | lldb-dap, GDB, CodeLLDB | the standard library's panic handler |

### What each adapter can do

Final Forge asks the adapter what it can do at the start of each session
and grays the rest (running a grayed command from its key says why).
CodeLLDB 1.12 (the adapter Final Forge is tested with) can do everything
here except changing a watch expression's value (change the variable in
Locals instead) and Run This Thread Only; its console completes its own
commands, and Final Forge adds the frame's variables and your watches.
lldb-dap and GDB's DAP mode cover most of it too. On Linux, CodeLLDB,
lldb-dap (LLVM 19 and 22) and GDB (16 and 18) all stop at breakpoints and
on panics, pretty print Rust values, show inline values, Locals, the
Disassembly (with its arrow) and the Memory view. The rest depends on the
adapter, as each one says when a session starts:

| | CodeLLDB 1.12 | lldb-dap 22 | lldb-dap 19 | GDB 16 and 18 |
|---|---|---|---|---|
| Set Next Statement (and dragging the arrow) | yes | no | no | no |
| Data breakpoints | yes | yes | yes | no |
| Instruction breakpoints | yes | yes | no | yes |
| Writing memory | yes | yes | no | yes |

A command the adapter lacks says so instead of doing nothing.

GDB counts a negative instruction offset in `disassemble` from the end of
what it decoded forward, so Final Forge asks GDB from a little before the
program counter instead (and from the counter itself when that misses).
GDB names source files as the compiler saw them (`src/main.rs`); the
Disassembly resolves them against the paused frame's file.

## Keyboard schemes

Final Forge keeps Delphi's keys (F5 breakpoint, F7/F8 step, F4 run to
cursor, F9 run). **Tools > Options > Debugger > Keyboard scheme** switches
the run and debug keys as a group:

| Scheme | Start debugging | Run without | Breakpoint | Step over / into / out | Run to cursor |
|---|---|---|---|---|---|
| Final Forge | <kbd>Shift</kbd>+<kbd>F9</kbd> (<kbd>F9</kbd> with breakpoints) | <kbd>F9</kbd> | <kbd>F5</kbd> | <kbd>F8</kbd> / <kbd>F7</kbd> / <kbd>Shift</kbd>+<kbd>F8</kbd> | <kbd>F4</kbd> |
| Delphi / Lazarus | <kbd>F9</kbd> | <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F9</kbd> | <kbd>F5</kbd> | <kbd>F8</kbd> / <kbd>F7</kbd> / <kbd>Shift</kbd>+<kbd>F8</kbd> | <kbd>F4</kbd> |
| Visual Studio | <kbd>F5</kbd> | <kbd>Ctrl</kbd>+<kbd>F5</kbd> | <kbd>F9</kbd> | <kbd>F10</kbd> / <kbd>F11</kbd> / <kbd>Shift</kbd>+<kbd>F11</kbd> | <kbd>Ctrl</kbd>+<kbd>F10</kbd> |

In the Visual Studio scheme the Object Inspector moves to <kbd>F4</kbd>
(VS's Properties key) so that <kbd>F11</kbd> steps in. Any key can still be
changed in **Tools > Options > Key Mappings**.

## Attaching to a running program

**Debug > Attach to Process...** lists the running processes; type part of
a name or a process id and press <kbd>Enter</kbd>. Breakpoints and Pause
work as in a launched program; **Stop Debugging** detaches and leaves the
program running.

## When something goes wrong

- **Nothing stops**: the program must be built with debug information;
  Start Debugging does that (the Debug configuration). A breakpoint the
  debugger could not place turns gray; hover it for the reason.
- **No adapter found**: Debug > Debug Adapters > Debugger Setup says what is
  installed and what to install; Debug > Debug Adapters > Download Debug
  Adapter fetches CodeLLDB.
- **A variable is "not available here"**: at the paused line its `let` has
  not run yet (or it went out of scope). Step on, or put the breakpoint
  below the `let`. An optimized (release) build loses many variables: debug
  the Debug configuration.
- **Adapter problems**: start Final Forge with the environment variable
  `FINAL_FORGE_DAP_LOG` set to a file path; every message between the IDE
  and the debug adapter is written there.
