# Modules and Functors

`lib/pqueue.ml` defines the module type `ORDERED` and the functor `Make`, a leftist-heap priority
queue written once. `bin/main.ml` applies it: the three `module ... = Pqueue.Make (struct ... end)` lines make a heap of
integers, a heap of strings and a heap that orders integers from the largest down, by passing
different `compare` functions.

Things to notice:

* the signature after `Make (O : ORDERED) :` hides the tree type, so callers cannot break the invariant;
* `merge` is the whole algorithm; `push`, `pop` and `of_list` are one line each;
* nothing is mutated: `push` and `pop` return new heaps that share structure with the old one.

Press F9 to build and run. Hover over `Int_heap.of_list` to see its type; "Go to Definition" on
`O.compare` jumps to the module type.
