open Wordlab

let () =
  let text =
    if Array.length Sys.argv > 1 then
      In_channel.with_open_bin Sys.argv.(1) In_channel.input_all
    else Corpus.harbor_story
  in
  let ws = Text.words text in
  Printf.printf "%d words, %d different\n" (List.length ws)
    (Text.SMap.cardinal (Text.freq_map ws));

  print_endline "\n== Most common words ==";
  print_endline
    (Text.histogram (Text.top 8 (Text.SMap.bindings (Text.freq_map ws))));

  print_endline "\n== Without little words like 'the' ==";
  print_endline
    (Text.histogram (Text.top 8 (Text.freq_table (Text.without_stopwords ws))));

  print_endline "\n== Most common word pairs ==";
  let pairs =
    Text.bigrams ws
    |> List.map (fun (a, b) -> a ^ " " ^ b)
    |> Text.freq_table |> Text.top 5
  in
  List.iter (fun (p, n) -> Printf.printf "  %-14s %d\n" p n) pairs;

  print_endline "\n== Anagram groups ==";
  (match
     Text.anagram_groups (ws @ [ "listen"; "silent"; "enlist"; "tinsel" ])
   with
  | [] -> print_endline "  none"
  | gs -> List.iter (fun g -> Printf.printf "  %s\n" (String.concat ", " g)) gs);

  print_endline "\n== A Markov chain writes new text (same words, new order) ==";
  List.iter
    (fun seed ->
      Printf.printf "  seed %d: %s\n" seed (Text.generate ~seed ~length:22 ws))
    [ 1; 2; 3 ]
