open Wordlab

let test_words () =
  Alcotest.(check (list string))
    "split"
    [ "the"; "boat's"; "green"; "tea" ]
    (Text.words "The boat's GREEN tea!");
  Alcotest.(check (list string))
    "punctuation and digits" [ "a"; "b" ] (Text.words "a, 42 -- b.");
  Alcotest.(check (list string)) "empty" [] (Text.words "")

let test_counts () =
  let ws = Text.words "tea coffee tea honey tea coffee" in
  Alcotest.(check (list (pair string int)))
    "map"
    [ ("coffee", 2); ("honey", 1); ("tea", 3) ]
    (Text.SMap.bindings (Text.freq_map ws));
  Alcotest.(check (list (pair string int)))
    "both agree"
    (Text.SMap.bindings (Text.freq_map ws))
    (Text.freq_table ws);
  Alcotest.(check (list (pair string int)))
    "top, ties alphabetical"
    [ ("tea", 3); ("coffee", 2) ]
    (Text.top 2 (Text.freq_table ws));
  let story = Text.words Corpus.harbor_story in
  Alcotest.(check bool)
    "the story agrees both ways" true
    (Text.SMap.bindings (Text.freq_map story) = Text.freq_table story);
  Alcotest.(check string)
    "most common" "the"
    (fst (List.hd (Text.top 1 (Text.freq_table story))))

let test_pairs () =
  Alcotest.(check (list (pair string string)))
    "bigrams"
    [ ("a", "b"); ("b", "c") ]
    (Text.bigrams [ "a"; "b"; "c" ]);
  Alcotest.(check int) "none" 0 (List.length (Text.bigrams [ "solo" ]))

let test_anagrams () =
  Alcotest.(check (list (list string)))
    "groups"
    [ [ "enlist"; "listen"; "silent" ] ]
    (Text.anagram_groups [ "listen"; "tea"; "silent"; "enlist"; "silent" ])

let test_markov () =
  let ws = Text.words Corpus.harbor_story in
  let a = Text.generate ~seed:5 ~length:30 ws in
  Alcotest.(check string)
    "same seed, same text" a
    (Text.generate ~seed:5 ~length:30 ws);
  Alcotest.(check bool)
    "different seed differs" true
    (a <> Text.generate ~seed:6 ~length:30 ws);
  Alcotest.(check int) "length" 30 (List.length (String.split_on_char ' ' a));
  (* every adjacent pair in the output was seen in the input *)
  let seen = Text.bigrams ws in
  let out = String.split_on_char ' ' a in
  Alcotest.(check bool)
    "only real neighbours" true
    (List.for_all
       (fun p -> List.mem p seen || fst p = List.hd ws || snd p = List.hd ws)
       (Text.bigrams out))

let () =
  Alcotest.run "wordlab"
    [
      ( "wordlab",
        [
          Alcotest.test_case "words" `Quick test_words;
          Alcotest.test_case "counts" `Quick test_counts;
          Alcotest.test_case "pairs" `Quick test_pairs;
          Alcotest.test_case "anagrams" `Quick test_anagrams;
          Alcotest.test_case "markov" `Quick test_markov;
        ] );
    ]
