## rustkit (../../rustkit, a Rust library) for Nim: its C functions, as
## include/rustkit.h declares them, and a Nim API over them that keeps the
## library's rules, so the rest of the program never sees a pointer:
##
## * strings go in as `cstring` (a Nim string is NUL-terminated);
## * the HTML string Rust returns is copied into a Nim string and given
##   back to `rk_string_free` (Rust's allocator frees it, not Nim's);
## * the index is an `RkIndex` pointer inside a Nim object whose
##   destructor calls `rk_index_free`: Nim's scope-based memory
##   management owns the Rust object;
## * callbacks are `cdecl` procs; the `user` pointer brings them the Nim
##   seq they fill;
## * an error (NULL or -1) becomes a `RustkitError` with `rk_last_error`'s
##   message.
##
## The library is linked as a shared library (config.nims): the program
## already links CCL, a Rust static library, and two Rust static libraries
## in one program clash.

type
  RkIndex {.incompleteStruct.} = object
    ## Opaque: only Rust knows what is inside.
  RkMatchFn = proc (user: pointer; start, stop: csize_t) {.cdecl.}
  RkWordFn = proc (user: pointer; word: cstring; count: csize_t) {.cdecl.}

{.push importc, cdecl.}
proc rk_version(): cstring
proc rk_last_error(): cstring
proc rk_markdown_to_html(markdown: cstring): cstring
proc rk_string_free(s: cstring)
proc rk_regex_find(pattern, text: cstring; onMatch: RkMatchFn; user: pointer): int32
proc rk_index_new(): ptr RkIndex
proc rk_index_add(index: ptr RkIndex; text: cstring): int32
proc rk_index_len(index: ptr RkIndex): csize_t
proc rk_index_top(index: ptr RkIndex; n: csize_t; onWord: RkWordFn; user: pointer): int32
proc rk_index_free(index: ptr RkIndex)
{.pop.}

type
  RustkitError* = object of CatchableError
    ## An error the Rust library reported.

  WordIndex* = object
    ## A word index (Rust's `RkIndex`), freed when it goes out of scope.
    raw: ptr RkIndex

proc check(failed: bool) =
  if failed:
    raise newException(RustkitError, $rk_last_error())

proc version*(): string =
  ## "rustkit 0.1.0" (a static string of the library's: copied, not freed).
  $rk_version()

proc markdownToHtml*(markdown: string): string =
  ## CommonMark (with tables and strikethrough) as HTML, by pulldown-cmark.
  let p = rk_markdown_to_html(markdown.cstring)
  check p == nil
  result = $p              # a copy in Nim's memory...
  rk_string_free(p)        # ...and Rust's string back to Rust

proc regexFind*(pattern, text: string): seq[Slice[int]] =
  ## The byte ranges of `pattern`'s matches in `text` (Rust's regex
  ## syntax); a bad pattern raises with the regex crate's explanation.
  proc onMatch(user: pointer; start, stop: csize_t) {.cdecl.} =
    cast[ptr seq[Slice[int]]](user)[].add(start.int ..< stop.int)
  check rk_regex_find(pattern.cstring, text.cstring, onMatch, result.addr) < 0

proc `=destroy`*(ix: WordIndex) =
  if ix.raw != nil:
    rk_index_free(ix.raw)

proc `=copy`*(dest: var WordIndex; src: WordIndex) {.error: "a WordIndex owns a Rust object: move it, do not copy it".}

proc newWordIndex*(): WordIndex =
  WordIndex(raw: rk_index_new())

proc add*(ix: WordIndex; text: string): int {.discardable.} =
  ## Adds the words of `text`: how many.
  result = rk_index_add(ix.raw, text.cstring)
  check result < 0

proc len*(ix: WordIndex): int =
  ## How many different words.
  rk_index_len(ix.raw).int

proc top*(ix: WordIndex; n: int): seq[(string, int)] =
  ## The `n` most frequent words and their counts.
  proc onWord(user: pointer; word: cstring; count: csize_t) {.cdecl.} =
    # `word` is Rust's, valid during the call: `$` copies it.
    cast[ptr seq[(string, int)]](user)[].add(($word, count.int))
  check rk_index_top(ix.raw, csize_t(n), onWord, result.addr) < 0
