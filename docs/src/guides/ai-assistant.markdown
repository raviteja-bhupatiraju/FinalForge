# The AI assistant and MCP

Final Forge is built to be used by an AI agent as well as by you. You chat
with the agent in plain language and it carries the request out in the IDE
itself: it edits files through the editor, changes forms in the designer,
builds, runs the tests, uses the debugger, git and the language server, and
works the menus and dialogs that you would. For example:

- "Add a button to this form and write its click handler."
- "The tests are failing: find out why and fix it."
- "Rename this function everywhere, then build and run."
- "Show me the orders table and bind the grid on this form to it."

Because the agent works in the window you see, you watch each step, you can
undo what it did in the editor like any other edit, and you can stop it or
take over at any moment. Anything that could cost you something (a commit, a
terminal command, a change outside the project) asks you first: see
[Destructive tools ask first](#destructive-tools-ask-first).

Final Forge has a built-in **AI assistant** that uses the AI provider of
your choice. It also suggests code as you type (**inline completions**). The
same tools are offered to outside agents (such as Claude Code) through an
**MCP server**: you can chat with Claude Code in its own window and have it
drive Final Forge exactly as the built-in assistant does.

![The AI Assistant pane: chats, provider and model, the chat](../images/ai-assistant.png)

Everything is in the **AI** menu: Open Chat, New Chat, Explain / Fix the
selection or function, Generate Tests for This Function, Fix Problems in
This File, Fix Failing Tests, Generate Commit Message, Inline Completions,
Suggest Completion Now, Next Suggestion, and AI Assistant Settings. Every
item is also in the command palette (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>P</kbd>,
type "AI").

## Chatting

**View > AI Assistant** or **AI > Open Chat**
(<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>I</kbd>) opens the **AI Assistant**
tab in the bottom pane. Type a request and press <kbd>Enter</kbd> (or
**Send**), for example:

- "make a console app that counts words"
- "add a Clear button to the form that empties the list"
- "why does the build fail?"
- "run the tests and fix what fails"

The answer **streams in** as the model writes it. The top bar has the
chat list, **New**, **Rename**, **Delete**, **Stop** and **Settings...**,
then the provider and model and the chat's **token usage** (input,
output, input read from the prompt cache, and the cost for models whose
prices Final Forge knows, such as Anthropic's). Each tool the assistant
uses shows in the transcript (`› read_file path=src/main.rs`). With every
message it receives the IDE's state: the open project, the active file and
selection, the form being designed, whether a build is running.

An empty chat shows a short help page: the mentions, the shortcuts, the
model, and the project's instructions file.

### Several chats

Every chat is kept (in `%APPDATA%\Final Forge\assistant-chats`, never in
your project) and listed at the top of the pane, newest first, named after
its first question. **New** starts another, **Rename** names it, **Delete**
removes it. The newest chat comes back when Final Forge starts.

### Mentions: attaching what the assistant should look at

Type these in the chat box; typing **@** or **#** opens a list to pick
from.

| Mention | Attaches |
|---|---|
| `@src/main.rs` | a file of the project (only a file that resolves inside the project folder: a path that leaves it with `..`, an absolute path outside it, or a link that points outside it is not attached) |
| `@parse_args` | a function's or type's definition (found in the sources: Rust, Nim, Zig, Python, C) |
| `#selection` | the text selected in the editor |
| `#file` | the active file |
| `#problems` | the Problems window's errors and warnings |
| `#tests` | the failing tests with their messages and output |
| `#diff` | the uncommitted changes (`git diff`) |
| `#output` | what the program printed last |

### Project instructions

If the project folder has **`.forge/assistant.md`** (else **`AGENTS.md`**,
else **`CLAUDE.md`**), its text goes with every request: coding rules,
how to build and test, what to leave alone. Final Forge only reads it.

## Asking from where you work

- **The editor's context menu**: **Explain with AI**, **Fix with AI** and
  **Generate Tests with AI** work on the selection or, without one, on the
  function around the caret. Tests come in the language's style: a
  `#[cfg(test)] mod tests` for Rust, a `unittest` suite in `tests/` for
  Nim, `test` blocks for Zig.
- **Problems window**: right-click a problem > **Fix with AI**.
- **Test Explorer**: right-click a failed test > **Fix with AI**; **AI >
  Fix Failing Tests** sends all of them.
- **Source Control**: **Generate** beside Commit writes the commit message
  from the staged changes (or all changes when none are staged) into the
  message box; check it, then commit.

## Reviewing the assistant's edits

When the assistant changes an existing file, nothing is written yet: an
**AI review** tab opens with the change as a diff. Above each change are
**Accept change | Reject change**; the tab's bar has **Accept All**,
**Reject All**, **Accept All for Session** (accepts this and every later
edit without review until Final Forge closes; the mode box of the AI Assistant
pane changes it for good), **Next Change** and **Open File**. When every change is
decided, the accepted ones are applied as **one undo step** in the file's
editor and saved, and the assistant is told what you kept. Closing the tab
rejects what is undecided. New files are made at once (undoable in the
Projects tree). Edits by outside agents over MCP (`write_file`,
`edit_file`) open the same review tab; the agent gets its answer once you
have decided.

![An AI review tab: the proposed change with Accept change and Reject change above it, and the bar with Accept All, Reject All, Accept All for Session, Next Change and Open File](../images/ai-review.png)

Turn reviewing off in Tools > Options > AI Assistant (**Review file
edits first**) to let edits apply directly (each still
one undo step).

## Inline completions

With **AI > Inline Completions** on (off by default; the status bar shows
"AI inline: on/off"), pausing while typing asks the model for the code
that follows; it shows as dimmed **ghost text** at the caret, also in the
middle of a line (the rest of the line moves right to make room; more
lines show below it). Inside a word nothing is asked.

![Inline completion: the suggestion as ghost text after the caret](../images/ai-inline.png)

| Key | |
|---|---|
| <kbd>Tab</kbd> | accept the suggestion |
| <kbd>Esc</kbd> | dismiss it (typing on or moving the caret dismisses it too) |
| <kbd>Alt</kbd>+<kbd>]</kbd> | another suggestion |
| <kbd>Alt</kbd>+<kbd>\\</kbd> | ask now (also when inline completions are off) |

**Tools > Options > AI Completions** sets the pause (600 ms), the most
tokens per suggestion (256), the languages (empty: all; for example
`rust, nim, zig`), and a separate, faster model if you like (for example
`gemini-flash-lite-latest`). The prompt holds only the text around the
caret (about 3 000 characters before and 1 000 after). Each suggestion is a
small paid request.

## Choosing a provider

**Tools > Options... > AI Assistant** (or **Settings...** in the pane, or
**AI > AI Assistant Settings...**):

| Setting | |
|---|---|
| **Provider** | Google Gemini, OpenAI, Anthropic Claude, OpenRouter, Groq, Mistral, DeepSeek, xAI Grok, Ollama (local), LM Studio (local), or Custom (any OpenAI-compatible server). Picking one fills in the rest and the Model list. |
| **Server (base URL)** | the provider's API address |
| **Model** | pick from the list, type one, or **Fetch Models** to list what the server offers |
| **Key variable** | the environment variable holding your API key (the page says whether it is set) |
| **Or the key** | the key itself, used only when no variable is named, and for this session only (it is never saved) |
| **Let the assistant build and design without asking** | on by default; off, builds and form changes ask first |
| **Review file edits first** | on by default, for the assistant and MCP agents (see above) |
| **MCP port** | the MCP server's port (0: off) |

**Anthropic Claude** uses Anthropic's own Messages API (not an
OpenAI-compatible layer): streaming, tool use, and **prompt caching** of
the instructions, the tool list and the conversation so far, which makes
long chats much cheaper (the usage shows "cached"). Its models:
`claude-opus-5-5` (the most capable Opus, the default), `claude-sonnet-5-5`,
`claude-haiku-5-5` (fastest, cheapest: a good inline completion model) and
`claude-fable-5-1` (Anthropic's most capable, and most expensive). For
Opus, Sonnet and Fable the request asks for Anthropic's server-side
fallback when a model declines a request. **Google Gemini** uses Google's
OpenAI-compatible endpoint, with streaming, tools and usage.

Keys are best kept in environment variables:

| Provider | Variable |
|---|---|
| Google Gemini | `GEMINI_API_KEY` |
| OpenAI | `OPENAI_API_KEY` |
| Anthropic Claude | `ANTHROPIC_API_KEY` |
| OpenRouter | `OPENROUTER_API_KEY` |
| Groq | `GROQ_API_KEY` |
| Mistral | `MISTRAL_API_KEY` |
| DeepSeek | `DEEPSEEK_API_KEY` |
| xAI Grok | `XAI_API_KEY` |
| Ollama, LM Studio | none (local servers) |

On first start Final Forge picks the first provider whose key variable is
set (Gemini otherwise). The settings are in
`%APPDATA%\Final Forge\assistant.txt`, outside your projects; no key is ever written there
(a typed key lasts until Final Forge closes). Requests go through Final Forge's own HTTP client (no `curl` is needed or used); the key is handed to it on
its standard input, never on its command line, and is never logged.

A server address that starts with `http://` and names another computer
would send the key unencrypted. When you press OK in Tools > Options > AI
Assistant with such an address and a key, Final Forge asks first: *Send the
key to <host> anyway?* (No is the default). Until you answer Yes for that
host, requests to it are not sent and say why. Addresses on this computer
(`localhost`, `127.0.0.1`), such as Ollama's and LM Studio's, are not
asked about, and neither is any `https://` address.

## What the assistant can do

Its tools: look at the IDE's state, list, read, write, edit, rename and
delete files, open a file at a line, search the project, create a project
from a template, open a project, **build** (and run), stop, read the
diagnostics and the program's output, read and replace the designed form
(`.rfm`), run designer commands, read the UML code model, list the
component classes, and run any IDE menu command. And with the IDE's
features:

| Tool | |
|---|---|
| `run_tests`, `test_results` | run the tests (all, or by name) in the Test Explorer; the counts and each failure's message and output |
| `debug_set_breakpoint`, `debug_evaluate`, `debug_stack` | breakpoints, evaluate an expression in the paused program, the call stack |
| `git_status`, `git_diff`, `git_commit` | the repository's state, the changes, a commit |
| `lsp_definition`, `lsp_references`, `lsp_hover`, `lsp_rename` | the language server (rust-analyzer, nimlangserver, zls): where a symbol is defined and used, its type and docs, a rename (previewed first) |
| `terminal_run` | a shell command in the project folder, with its output |
| `run_clippy` | the linter (Clippy, `nim check`, `zig build check`) |
| `deps_list` | the project's dependencies |

### Destructive tools ask first

Deleting or renaming files, committing, running a terminal command,
applying a rename and making a new project always ask: **Allow**, **Always
Allow in This Project** (kept in
`%APPDATA%\Final Forge\assistant-permissions.txt`) or **Deny**. Tools > Options > AI
Completions can forget a project's "always allow" choices. MCP agents get
the same questions.

## Using Final Forge from Claude Code and other agents (MCP)

While Final Forge runs, it serves its tools over the **Model Context
Protocol** at `http://127.0.0.1:7457/mcp` (Streamable HTTP, localhost
only), the features' tools included: an MCP server backed by a real
language server, debugger and test runner. Connect Claude Code with:

```text
claude mcp add --transport http final-forge http://127.0.0.1:7457/mcp
```

Agents that speak MCP over stdio can run `final-forge --mcp-stdio
[port]`: it connects to the running IDE (starting one if none answers).
Change the port, or turn the server off with 0, in Tools > Options... >
AI Assistant. If the port is taken (another Final Forge), the Messages
pane says so.
