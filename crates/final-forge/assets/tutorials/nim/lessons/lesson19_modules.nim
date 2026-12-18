## Lesson 19: Modules, export and visibility
## =========================================
##
## Every Nim source file is a *module*; its name is the file name. A module
## sees only what it imports, and only the symbols that the other module
## exports. This lesson uses three helper files next to it in `lessons/`:
##
## * `shapes.nim`: types and procs with public (`*`) and private members;
## * `textutil.nim`: a few string procs;
## * `included_snippet.nim`: a file pasted in with `include`.
##
## Key rules:
##
## * A trailing `*` exports a symbol: `proc area*(...)`, `type Circle* =`,
##   and per field: `radius*: float`. There is no `pub`/`public` keyword
##   and no header file.
## * `import a` makes a's exported symbols usable unqualified. Name clashes
##   are resolved by overloading (different parameter types) or reported as
##   ambiguous, which you fix by qualifying: `a.name`.
## * Variants: `import a as b` (alias), `from a import x, y` (only x and y
##   unqualified; everything else still reachable as `a.z`),
##   `import a except x`, `from a import nil` (qualified access only).
## * `export sym` (or `export module`) re-exports something you imported,
##   so your users get it without importing it themselves.
## * `include file` pastes the file's text in place. Rarely needed: use it
##   to split one large module into several files.
## * Standard library modules are imported as `std/name`; packages
##   installed with nimble as `pkg/name` or just by name; local files by
##   relative path (`import ../common/util`).
## * Import cycles are not allowed: if two modules need each other, move
##   the shared part into a third module.

const tryExercises {.booldefine.} = false

import std/unittest
import shapes                      # everything public from shapes.nim
from textutil import shout         # only `shout` unqualified
import std/strutils as su          # an alias for the module name
import std/sequtils except toSeq   # everything but toSeq
include included_snippet           # textual inclusion

# ---------------------------------------------------------------------------
# Using exported symbols
# ---------------------------------------------------------------------------

proc importExamples(): seq[string] =
  let c = newCircle(2.0)
  result.add $c.radius                      # public field
  result.add $su.formatFloat(c.area, ffDecimal, 2)   # proc from shapes,
                                            # formatFloat via the alias
  result.add $shapes.area(Rect(width: 2, height: 3)) # qualified call
  result.add $(PI > 3.14)                   # PI re-exported by shapes
  result.add $c.idOf & " " & $circlesCreated()
  result.add $initialized                   # shapes' top-level code ran

# ---------------------------------------------------------------------------
# Visibility
# ---------------------------------------------------------------------------
# Private symbols are simply invisible outside their module. `compiles`
# shows which accesses the compiler accepts.

proc visibilityExamples(): seq[string] =
  let c = newCircle(1.0)
  result.add $compiles(c.radius)            # public field: yes
  result.add $compiles(c.id)                # private field: no
  result.add $compiles(nextId())            # private proc: no
  result.add $compiles(shapes.secretFactor) # private const: no
  # Constructing an object with a private field from outside is rejected
  # too, which is how a module protects its invariants:
  result.add $compiles(Circle(radius: 1, id: 5))
  result.add $compiles(Circle(radius: 1))   # only public fields: allowed

# ---------------------------------------------------------------------------
# from ... import, qualified access, except, include
# ---------------------------------------------------------------------------

proc fromImportExamples(): seq[string] =
  result.add shout("hi")                    # imported by name
  result.add textutil.whisper("QUIET")      # not imported by name, but the
                                            # module itself is reachable
  result.add $compiles(whisper("x"))        # unqualified: not visible
  result.add $compiles(toSeq(1..3))         # excluded from sequtils
  result.add $(@[1, 2, 3].mapIt(it * 2))    # the rest of sequtils works
  result.add fromInclude()                  # from the included file

proc runExamples() =
  echo "== Importing =="
  for s in importExamples(): echo "  ", s
  echo "\n== Visibility =="
  for s in visibilityExamples(): echo "  ", s
  echo "\n== from/import variants and include =="
  for s in fromImportExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc totalArea(circles: seq[Circle]): float =
  ## TODO: return the sum of the areas of all circles, using shapes' public
  ## `area` proc.
  result = 0.0

proc framedShout(s: string): string =
  ## TODO: return textutil's frame of the shouted text:
  ## framedShout("hey") == "[HEY!]".
  ## Hint: `shout` is imported by name; `frame` must be qualified with the
  ## module name, textutil.frame(...).
  result = ""

proc newestCircleId(): int =
  ## TODO: create one new circle with radius 1.0 and return its id. Ids
  ## count up from 1, so the result equals circlesCreated() afterwards.
  ## Hint: the id field is private; use the public `idOf` accessor.
  result = 0

when isMainModule:
  runExamples()
  echo ""

  suite "lesson19 examples":
    test "imports":
      let s = importExamples()
      check s[0] == "2.0"
      check s[1] == "12.57"
      check s[2] == "6.0"
      check s[3] == "true"
      check s[5] == "true"
    test "visibility":
      check visibilityExamples() == @["true", "false", "false", "false",
                                      "false", "true"]
    test "from import":
      check fromImportExamples() == @["HI!", "quiet...", "false", "false",
        "@[2, 4, 6]", "defined in included_snippet.nim"]

  suite "lesson19 exercises":
    test "exercise: totalArea":
      when tryExercises:
        let cs = @[newCircle(1.0), newCircle(2.0)]
        check abs(totalArea(cs) - 5 * PI) < 1e-9
        check totalArea(@[]) == 0.0
      else:
        skip()
    test "exercise: framedShout":
      when tryExercises:
        check framedShout("hey") == "[HEY!]"
      else:
        skip()
    test "exercise: newestCircleId":
      when tryExercises:
        let id = newestCircleId()
        check id == circlesCreated()
        check newestCircleId() == id + 1
      else:
        skip()
