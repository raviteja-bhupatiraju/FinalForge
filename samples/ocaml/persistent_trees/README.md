# Persistent Data: Zippers and Red-Black Trees

In functional programming you do not change data; you build a new version that *shares* the unchanged
parts with the old one. That sounds wasteful and turns out to be cheap, and it gives you undo, snapshots
and thread safety for free. Three classic structures show how.

## Run it

F9 builds and runs `bin/main.ml`. `dune test` runs unit tests plus two qcheck properties.

## How to read it

* `lib/zipper.ml`, **`Line`**: a text editor line as two lists around a cursor. Typing is a `::`. Every
  edit returns a new value, so undo is "keep the old one". Start here; it is 20 lines.
* `lib/zipper.ml`, **`Tree`**: Huet's zipper. A cursor into a tree plus the path back to the root, so you
  can edit deep inside without rebuilding anything but that path.
* `lib/rbtree.ml`: a red-black tree. The scary balancing logic is the single `balance` pattern match.
  `shared` counts how many nodes two versions have in common, so you can *see* persistence:
  inserting into 100,000 items copies about 20 nodes.

## Try this

* Add `Line.word_right` that moves the cursor to the end of the next word.
* Add `Rbtree.remove`. (Hard; Matt Might's "Red-black tree deletion" write-up is the standard guide.
  Check your result with `check`.)
* Make `Rbtree` a functor over `Ord` (see the "Modules and Functors" sample) instead of using `compare`.
* Print `to_picture` for `of_list [1;2;3;4;5;6;7]` and explain each color.
