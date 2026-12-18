# Word Frequency

Text processing is where functional pipelines feel natural: split, clean, count, sort, print, each
step a small function with no state.  `Data.Map` (from `containers`, shipped with GHC) does the counting.

* `src/Words.hs`: `tokenize`, `frequencies` (`foldl'` with `Map.insertWith`), `topN`, `bigrams`,
  `anagramFamilies` (group words by their sorted letters), `histogram` and `longestWords`.
* `src/Corpus.hs`: a little text of invented Harbor Foods notes.
* `app/Main.hs`: prints statistics of the bundled text, or of any files you pass as arguments
  (in the IDE: Run > Run Configurations... > Arguments, for example a text file from your project).
* `test/Spec.hs`: tokenizing edge cases, counts, ordering, anagrams.

## Run it

Press F9 to build and run: it analyzes the bundled text. To analyze your own file, add its path under *Run > Run Configurations > Arguments*. Run the tests from the Test Explorer (or `cabal test`).

## How to read it

Follow `Main`: `tokenize` gives words, `frequencies` turns the list into a `Map`, `topN` ranks it.
Look at the `sortBy (comparing (Down . snd) <> comparing fst)` line: comparisons are
`Monoid`s, so "by count descending, then by name" is two comparisons joined by `<>`.

## Try this

1. Run it on a book from Project Gutenberg (pass the file path as an argument).
2. Add a function `rarest :: Int -> Map String Int -> [String]` (words that appear once).
3. Write `wordLengthHistogram` (how many words have 1, 2, 3, ... letters) with `Map.fromListWith`.
4. Make the program case-sensitive by an option, or replace `String` with `Data.Text` and compare
   the speed on a large file (add the `text` package).
