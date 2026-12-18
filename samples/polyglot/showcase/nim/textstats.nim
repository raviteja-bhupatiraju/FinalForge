## Text statistics and a small Markdown-to-HTML renderer, written in Nim
## and linked into the Rust program as a static library (build.rs runs
## `nim c --app:staticlib`).
##
## The interface is the C ABI: `exportc, cdecl` procs with C types only,
## declared again on the Rust side (src/native.rs).
##
## * Strings come in as a pointer and a length (Rust's `&str` is not
##   NUL-terminated) and are only borrowed for the call.
## * A string going out (`ts_render_html`) is allocated here and owned by
##   the caller, who gives it back to `ts_free`: memory is freed by the
##   allocator that made it, never by the other language's.
## * Callbacks (`ts_top_words`) get a word that is only valid during the
##   call; the caller copies what it keeps.
## * A Nim exception never unwinds into Rust: every exported proc catches
##   it, keeps its message for `ts_last_error` and returns an error value.
## * The runtime (globals, the memory manager) starts when the program
##   calls `textstatsNimMain` once (`--noMain --nimMainPrefix:textstats`).
##
##     nim c -r nim/textstats.nim     # the tests at the end of this file

import std/[algorithm, sequtils, strutils, tables, unicode]

type
  TextStats* {.bycopy.} = object
    ## Filled by `ts_analyze`; Rust's `#[repr(C)] struct TextStats` has the
    ## same fields in the same order.
    chars*, words*, lines*, sentences*, uniqueWords*: int64
    avgWordLen*: float64

  WordCallback* = proc (user: pointer; word: ptr char; len: csize_t; count: int64) {.cdecl.}
    ## Called for each word `ts_top_words` finds; `user` is passed back as is.

var lastError {.threadvar.}: string

proc fromC(text: ptr char; len: csize_t): string =
  ## A Nim string with a copy of the caller's bytes.
  result = newString(len.int)
  if len > 0:
    copyMem(result[0].addr, text, len.int)

proc wordsOf(text: string): seq[string] =
  ## The words, lower case: runs of letters, digits and apostrophes.
  var word = ""
  for r in text.runes:
    if r.isAlpha or r.size == 1 and (char(r.int) in Digits or char(r.int) == '\''):
      word.add r.toLower.toUTF8
    elif word.len > 0:
      result.add word.strip(chars = {'\''})
      word = ""
  if word.len > 0:
    result.add word.strip(chars = {'\''})
  result.keepItIf(it.len > 0)

proc analyze*(text: string): TextStats =
  ## The statistics of `text` (the Nim API; `ts_analyze` is its C face).
  let words = text.wordsOf
  var unique = initCountTable[string]()
  var letters = 0
  for w in words:
    unique.inc w
    letters += w.runeLen
  result.chars = text.runeLen
  result.words = words.len
  result.lines = (if text.len == 0: 0 else: text.countLines)
  for i, c in text:
    # A sentence ends at . ! or ? followed by a space or the end.
    if c in {'.', '!', '?'} and (i + 1 == text.len or text[i + 1] in Whitespace):
      inc result.sentences
  result.uniqueWords = unique.len
  result.avgWordLen = (if words.len == 0: 0.0 else: letters / words.len)

proc topWords*(text: string; n: int): seq[(string, int)] =
  ## The `n` most frequent words, most frequent first (ties alphabetical).
  var counts = initCountTable[string]()
  for w in text.wordsOf:
    counts.inc w
  for w, c in counts:
    result.add (w, c)
  result.sort(proc (a, b: (string, int)): int =
    result = cmp(b[1], a[1])
    if result == 0: result = cmp(a[0], b[0]))
  if result.len > n:
    result.setLen n

proc inlineHtml(s: string): string =
  ## `**bold**`, `*italic*` and `code`, the rest HTML-escaped.
  var i = 0
  var bold, italic = false
  while i < s.len:
    if s[i] == '`':
      let close = s.find('`', i + 1)
      if close > 0:
        result.add "<code>" & s[i + 1 ..< close].multiReplace(("&", "&amp;"), ("<", "&lt;"), (">", "&gt;")) & "</code>"
        i = close + 1
        continue
    if s.continuesWith("**", i):
      result.add(if bold: "</strong>" else: "<strong>")
      bold = not bold
      i += 2
      continue
    if s[i] == '*':
      result.add(if italic: "</em>" else: "<em>")
      italic = not italic
      inc i
      continue
    case s[i]
    of '&': result.add "&amp;"
    of '<': result.add "&lt;"
    of '>': result.add "&gt;"
    else: result.add s[i]
    inc i
  if italic: result.add "</em>"
  if bold: result.add "</strong>"

proc renderHtml*(text: string): string =
  ## Markdown-ish to HTML: `#` headings, paragraphs, `-` lists, fenced
  ## code blocks and inline styles.  Raises ValueError on a code block
  ## that is not closed.
  var para: seq[string]
  var inList = false
  var fence = -1                     # the line its code block opened at
  var lineNo = 0
  proc flush(para: var seq[string]; html: var string) =
    if para.len > 0:
      html.add "<p>" & para.join(" ").inlineHtml & "</p>\n"
      para.setLen 0
  for line in text.splitLines:
    inc lineNo
    if fence >= 0:
      if line.strip == "```":
        result.add "</code></pre>\n"
        fence = -1
      else:
        result.add line.multiReplace(("&", "&amp;"), ("<", "&lt;"), (">", "&gt;")) & "\n"
      continue
    let t = line.strip
    if t.startsWith("- ") or t.startsWith("* "):
      flush(para, result)
      if not inList:
        result.add "<ul>\n"
        inList = true
      result.add "  <li>" & t[2 .. ^1].inlineHtml & "</li>\n"
      continue
    if inList:
      result.add "</ul>\n"
      inList = false
    if t.startsWith("```"):
      flush(para, result)
      result.add "<pre><code>"
      fence = lineNo
    elif t.startsWith("#"):
      flush(para, result)
      let level = min(t.len - t.strip(trailing = false, chars = {'#'}).len, 6)
      result.add "<h" & $level & ">" & t[level .. ^1].strip.inlineHtml & "</h" & $level & ">\n"
    elif t.len == 0:
      flush(para, result)
    else:
      para.add t
  if fence >= 0:
    raise newException(ValueError, "the code block opened at line " & $fence & " is not closed (```)")
  if inList:
    result.add "</ul>\n"
  flush(para, result)

# ---- the C ABI ----------------------------------------------------------------

proc ts_analyze(text: ptr char; len: csize_t; stats: ptr TextStats): cint {.exportc, cdecl.} =
  ## Fills `stats` (the caller's memory); 0, or -1 with `ts_last_error`.
  try:
    stats[] = analyze(fromC(text, len))
    result = 0
  except CatchableError as e:
    lastError = e.msg
    result = -1

proc ts_top_words(text: ptr char; len: csize_t; n: cint; callback: WordCallback; user: pointer): cint {.exportc, cdecl.} =
  ## Calls `callback` for each of the `n` most frequent words; how many.
  try:
    let top = topWords(fromC(text, len), n.int)
    for (w, c) in top:
      # The word lives in Nim's memory until the callback returns.
      callback(user, cast[ptr char](w.cstring), csize_t(w.len), int64(c))
    result = cint(top.len)
  except CatchableError as e:
    lastError = e.msg
    result = -1

proc ts_render_html(text: ptr char; len: csize_t): cstring {.exportc, cdecl.} =
  ## The HTML, NUL-terminated, in memory the caller frees with `ts_free`;
  ## nil (and `ts_last_error`) when the text cannot be rendered.
  try:
    let html = renderHtml(fromC(text, len))
    let p = cast[cstring](allocShared(html.len + 1))
    copyMem(p, html.cstring, html.len + 1)
    result = p
  except CatchableError as e:
    lastError = e.msg
    result = nil

proc ts_free(p: cstring) {.exportc, cdecl.} =
  ## Gives back a string `ts_render_html` returned.
  if p != nil:
    deallocShared(p)

proc ts_last_error(): cstring {.exportc, cdecl.} =
  ## The message of the last error, valid until the next call.
  lastError.cstring

when isMainModule and appType == "console":
  # (Not in the static library, whose NimMain would run it in the program.)
  let s = analyze("The cat sat. The cat ran!\nA dog?")
  doAssert s.words == 8 and s.unique_words == 6 and s.sentences == 3 and s.lines == 2, $s
  doAssert topWords("b a b c a b", 2) == @[("b", 3), ("a", 2)]
  doAssert renderHtml("# Hi\n\nSome **bold** and `x<y`.\n\n- one\n- two") ==
    "<h1>Hi</h1>\n<p>Some <strong>bold</strong> and <code>x&lt;y</code>.</p>\n<ul>\n  <li>one</li>\n  <li>two</li>\n</ul>\n"
  doAssertRaises(ValueError): discard renderHtml("```\ncode")
  echo "textstats: all tests passed"
