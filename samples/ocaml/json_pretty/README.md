# JSON Tree and Pretty Printer

JSON is a nice first "real" data type: it is small, you know it already, and it is shaped like a tree.
In OCaml the tree is one `type t = Null | Bool of bool | ...` declaration, and everything else in
`lib/json.ml` is a function that does a `match` on it.

## Run it

* F9 builds and runs `bin/main.ml`: it parses a Harbor Foods order, prints it compact and pretty,
  and asks it questions.
* `dune test` (or the Test Explorer) runs `test/test_json.ml` (alcotest).

## How to read it

1. `type t` - the whole data model, six lines.
2. `to_compact` - one case per constructor; the recursive cases call themselves on the children.
3. `pretty` - same shape, but it decides per value whether it fits on a line.
4. `parse` - a recursive-descent parser. `let*` ("and then, if that worked") keeps the success path
   flat; failures are `Error` values, never exceptions.
5. `get` - walks a path; every step is an `option`.

## Try this

* Add `Json.keys : t -> string list` (keys of an object, `[]` for anything else).
* Make `pretty` sort object keys. What changes in the round-trip test?
* Delete a case from `depth` and read the compiler warning: that is the safety net.
* Allow `//` comments in `skip`.
