# Word Lab: Frequencies and Markov Text

Text processing is where functional programming earns its keep: a few small functions, composed, do a lot.
This sample counts words, finds common pairs and anagram groups, and builds a Markov chain that writes new
text from the old.

## Run it

F9 builds and runs `bin/main.ml` on a short invented story about the Harbor Foods market
(`lib/corpus.ml`). To analyze your own text:

```
dune exec bin/main.exe -- /path/to/some-book.txt
```

`dune test` runs the alcotest suite.

## How to read `lib/text.ml`

1. `words` - turn text into lower-case words, one pass over the characters.
2. **Counting two ways.** `freq_map` folds into an immutable `Map` (`SMap.update` handles "key present or
   not"). `freq_table` uses a mutable `Hashtbl` hidden inside the function. Same answer; the tests check it.
   Rule of thumb: use the Map when you want to keep old versions or merge results, the Hashtbl for raw speed.
3. `top` - sort by count, break ties alphabetically so output is stable.
4. `bigrams`, `anagram_groups` - the same tools used differently (a key that all anagrams share).
5. `successors` and `generate` - a Markov chain in a dozen lines. A fixed seed makes the "random" text repeatable.

## Try this

* Add `trigrams` and make `generate` look at the last *two* words (the text becomes more convincing).
* Print the longest word and the average word length.
* Make `words` keep hyphenated words together ("well-known").
* Feed it a long text file and compare how long `freq_map` and `freq_table` take.
