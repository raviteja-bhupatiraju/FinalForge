open Parallel.Mapreduce

let test_primes () =
  Alcotest.(check int) "known value" 1229 (count_primes_seq 10_000);
  List.iter
    (fun domains ->
      Alcotest.(check int)
        (Printf.sprintf "%d domains" domains)
        1229
        (with_pool ~domains (fun pool -> count_primes_par pool 10_000)))
    [ 1; 2; 4 ]

let test_words () =
  let corpus = make_corpus ~seed:3 2_000 in
  Alcotest.(check bool)
    "corpus is deterministic" true
    (corpus = make_corpus ~seed:3 2_000);
  let seq = word_count_seq corpus in
  Alcotest.(check bool)
    "parallel = sequential" true
    (SMap.equal ( = ) seq
       (with_pool ~domains:3 (fun pool -> word_count_par pool corpus)));
  Alcotest.(check bool)
    "odd chunk count" true
    (SMap.equal ( = ) seq
       (with_pool ~domains:2 (fun pool -> word_count_par pool ~chunks:7 corpus)));
  Alcotest.(check int)
    "total words"
    (Array.fold_left
       (fun n l -> n + List.length (String.split_on_char ' ' l))
       0 corpus)
    (SMap.fold (fun _ n acc -> n + acc) seq 0)

let test_pi () =
  let a = with_pool ~domains:1 (fun pool -> estimate_pi pool 400_000) in
  let b = with_pool ~domains:3 (fun pool -> estimate_pi pool 400_000) in
  Alcotest.(check (float 0.)) "independent of domain count" a b;
  Alcotest.(check bool) "close to pi" true (Float.abs (a -. Float.pi) < 0.02)

let test_sharing () =
  Alcotest.(check int)
    "atomic" 40_000
    (count_with_atomic ~domains:4 ~per_domain:10_000);
  Alcotest.(check int)
    "mutex" 40_000
    (count_with_mutex ~domains:4 ~per_domain:10_000)

let () =
  Alcotest.run "parallel"
    [
      ( "parallel",
        [
          Alcotest.test_case "primes" `Quick test_primes;
          Alcotest.test_case "words" `Quick test_words;
          Alcotest.test_case "pi" `Quick test_pi;
          Alcotest.test_case "atomic and mutex" `Quick test_sharing;
        ] );
    ]
