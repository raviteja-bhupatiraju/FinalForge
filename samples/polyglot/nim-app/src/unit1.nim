## Event handlers of Form1 (unit1.rfm).
##
## A Nim program with a CCL form whose work is done by Rust crates:
## rustkit (../../rustkit) puts pulldown-cmark (Markdown), regex and a
## word index behind a C interface, and rustkit.nim wraps it so that this
## file only sees Nim strings, seqs and exceptions.

import std/strutils
import unit1_form
import rustkit
export unit1_form

const sampleText = """# Polyglot

Nim builds the user interface, *Rust* does the heavy lifting:

| Part | Language |
|------|----------|
| Form | Nim (CCL) |
| Markdown, Regex | Rust |

Regular expressions come from Rust's regex crate. ~~Slow~~ Fast.
"""

proc show(self: Form1; lines: openArray[string]; status: string) =
  self.OutputMemo.setLines(lines)
  self.StatusLabel.caption = status

proc formCreate(self: Form1; sender: Form) =
  ## Handles `OnCreate`.
  self.InputMemo.setLines(sampleText.strip.splitLines)
  self.StatusLabel.caption = "Using " & rustkit.version() & " (a Rust shared library)."

proc findButtonClick(self: Form1; sender: Button) =
  ## Handles `OnClick`: Rust's regex finds the
  ## matches; it calls back into Nim for each one.
  let text = self.InputMemo.lines.join("\n")
  try:
    var lines: seq[string]
    for m in regexFind(self.PatternEdit.text, text):
      lines.add align($m.a, 5) & ".." & alignLeft($(m.b + 1), 5) & text[m]
    self.show(lines, $lines.len & " matches of " & self.PatternEdit.text)
  except RustkitError as e:
    # A bad pattern: the regex crate's message, through rk_last_error.
    self.show(e.msg.splitLines, "Not a regular expression.")

proc patternEditKeyDown(self: Form1; sender: Edit; args: KeyArgs) =
  ## Handles `OnKeyDown`: Enter finds.
  if args.key == 13:
    self.FindButton.click()

proc renderButtonClick(self: Form1; sender: Button) =
  ## Handles `OnClick`: pulldown-cmark renders
  ## the Markdown; Nim gets a copy of Rust's string.
  let html = markdownToHtml(self.InputMemo.lines.join("\n"))
  self.show(html.strip.splitLines, "HTML by pulldown-cmark: " & $html.len & " bytes.")

proc wordsButtonClick(self: Form1; sender: Button) =
  ## Handles `OnClick`: a Rust object (the
  ## index) owned by a Nim variable, freed when it goes out of scope.
  let index = newWordIndex()
  for line in self.InputMemo.lines:
    index.add line
  var lines: seq[string]
  for (word, count) in index.top(10):
    lines.add align($count, 4) & "  " & word
  self.show(lines, $index.len & " different words.")

# Final Forge: binds the handlers above to the form's events; keep it last.
bindHandlers(Form1)
