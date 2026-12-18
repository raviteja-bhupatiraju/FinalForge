## A helper module for lesson 19 (modules). It is not a lesson on its own:
## lesson19_modules.nim imports it.
##
## Everything marked with `*` is exported (public); everything else is
## private to this module.

import std/math
export math.PI          # re-export: importers of `shapes` also see PI

type
  Circle* = object      # the type is public...
    radius*: float      # ...and so is this field
    id: int             # private: other modules cannot read or set it

  Rect* = object
    width*, height*: float

var createdCount = 0    # private module state

proc nextId(): int =    # private helper
  inc createdCount
  createdCount

proc newCircle*(radius: float): Circle =
  ## Public constructor: the only way for other modules to set `id`.
  Circle(radius: radius, id: nextId())

proc idOf*(c: Circle): int = c.id     # read-only access to a private field

proc area*(c: Circle): float = PI * c.radius * c.radius
proc area*(r: Rect): float = r.width * r.height

proc circlesCreated*(): int = createdCount

const secretFactor = 42  # private constant
discard secretFactor     # (keeps the "declared but not used" hint quiet)

# Top-level code runs once, when the program starts, before the importing
# module's own top-level code.
var initialized* = true
