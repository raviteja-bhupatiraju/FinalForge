# Final Forge Help

*The IDE is dead. Long live the IDE.* The IDE for native code, built for people and their agents.

Final Forge is an **AI-native IDE**. You can chat with an AI agent, in
the built-in assistant or in an outside agent such as Claude Code, and the
agent works in the same IDE you are looking at. It edits files through the
editor (so you can undo its changes), draws and changes forms in the
designer, builds and runs your program, runs the tests, steps through the
debugger, works with git and databases, and clicks through dialogs when it
has to. You describe the result you want, in plain language, and you watch
it happen. An agent reaches the IDE through the same commands, controls and
dialogs that you use yourself: see
[The AI assistant and MCP](guides/ai-assistant.markdown).

When you would rather do something yourself, the **command bar**
(<kbd>Ctrl</kbd>+<kbd>P</kbd> for files, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>
for commands) finds a file, a symbol, a line, a setting or any command in a
few keystrokes. It reaches the same list of commands that your agent works
with: see [The command bar](guides/command-bar.markdown).

Final Forge is also a **rapid application development (RAD) environment for
native code**. Several of the most popular modern languages that compile to
native programs (Rust, Go, Zig, Nim, C and C++, OCaml and Haskell, with Python
and Craw alongside them) do not have a proper RAD environment of their own.
Here they share one: you **draw a form**, set its properties in the **Object Inspector**,
**double-click an event** to write its code in your language, and press **F9**
to build and run. This is the workflow Delphi and Lazarus made familiar. The
forms and components come from **CCL**, the Common Component Library, which your programs
link statically: no runtime to install, and a small program as the result.

![Final Forge with the To Do sample open: the Structure tree and Object Inspector on the left, the designed form in the center, the Projects tree and Tool Palette on the right](images/ide-overview.png)

## Start here

- **New to Final Forge?** [Getting started](guides/getting-started.markdown)
  takes you from nothing to a running program in five minutes.
- [The command bar](guides/command-bar.markdown): the quickest way to find
  and run anything yourself.
- [The AI assistant and MCP](guides/ai-assistant.markdown): chat with an
  agent that can drive the whole IDE, and
  [driving the IDE from an outside agent](guides/mcp.markdown).
- [The languages](guides/languages.markdown): which languages have forms,
  templates and samples, and what each needs.
- [A tour of the IDE](guides/ide-tour.markdown) names every pane and where
  to find things.
- [The terminal IDE](guides/terminal-ide.markdown): the IDE in a terminal window,
  over ssh or beside other work.
- [Finding your way](guides/finding-your-way.markdown): the Start page,
  **F1** on anything, **Search Everywhere** (<kbd>Ctrl</kbd>+<kbd>Q</kbd>),
  the Outline, References and Problems windows.
- [What's new](guides/whats-new.markdown) in this version.
- [Templates and samples](guides/templates-samples.markdown): ready-made
  programs to open, run and take apart.

## Tasks

| I want to... | Read |
|---|---|
| tell an AI agent what I want and have it do it in the IDE | [The AI assistant and MCP](guides/ai-assistant.markdown) |
| find a file, symbol, line or command, or run a command, from the keyboard | [The command bar](guides/command-bar.markdown) |
| place controls, align them, make them follow the window's size | [The form designer](guides/form-designer.markdown) |
| change a control's look or behavior, respond to a click | [The Object Inspector](guides/object-inspector.markdown) |
| add a menu bar, a tool bar, shortcuts | [Menus, toolbars and actions](guides/menus-toolbars-actions.markdown) |
| show and edit data from SQLite, CSV or Parquet | [Data access](guides/data-access.markdown) |
| reuse a form's layout in other forms | [Visual form inheritance](guides/form-inheritance.markdown) |
| write code with completion, go to definition, rename | [The code editor](guides/code-editor.markdown) |
| build, run, switch to a release build | [Building and running](guides/building-running.markdown) |
| see my types as a UML class diagram | [Model views (UML)](guides/model-views.markdown) |
| use CCL forms from Nim or Zig, or Python inside a program | [Polyglot programming](guides/polyglot.markdown) |
| ship my program with an installer | [Distributing your app](guides/distributing.markdown) |

## Reference

- [CCL documentation](ccl/index.html), a separate help set: the guides for
  using CCL as a library (styles, DPI, data access, binding, charts, platforms)
  and the [component reference](components/index.html), every component
  (<!-- gen:class-count --> classes) with when to use it, its key members,
  properties, events, defaults and an example.
- [Keyboard shortcuts](guides/keyboard-shortcuts.markdown) and the
  [menu reference](guides/menu-reference.markdown).

### The Tool Palette pages {#contents}

<!-- gen:palette -->

> **Tip.** Search finds any page, component, property or event: press
> <kbd>/</kbd> and type, for example `anchors`, `OnClick` or `installer`.
