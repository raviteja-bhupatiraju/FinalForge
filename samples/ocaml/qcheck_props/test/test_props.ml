open Props

(* ---- generators ---------------------------------------------------------
   [QCheck.list int] makes lists of random ints.  Here and there we want more
   structure, so we build our own: a small alphabet makes runs likely. *)

let abc_string =
  QCheck.make ~print:(Printf.sprintf "%S") ~shrink:QCheck.Shrink.string
    QCheck.Gen.(string_size_of (0 -- 30) (oneof_list [ 'a'; 'b'; 'c' ]))

type op = Push of int | Pop

let op_arb =
  let gen =
    QCheck.Gen.(
      oneof_weighted [ (3, map (fun x -> Push x) (0 -- 99)); (2, return Pop) ])
  in
  let print = function Push x -> Printf.sprintf "push %d" x | Pop -> "pop" in
  QCheck.make ~print gen

(* ---- properties ---------------------------------------------------------- *)

let rle_roundtrip =
  QCheck.Test.make ~name:"rle: decode (encode s) = s" ~count:500 abc_string
    (fun s -> rle_decode (rle_encode s) = s)

let rle_canonical =
  QCheck.Test.make ~name:"rle: runs are non-empty and neighbours differ"
    ~count:500 abc_string (fun s ->
      let runs = rle_encode s in
      List.for_all (fun (_, n) -> n > 0) runs
      &&
      let rec ok = function
        | (a, _) :: ((b, _) :: _ as rest) -> a <> b && ok rest
        | _ -> true
      in
      ok runs)

let sort_props =
  let l = QCheck.(list nat_small) in
  [
    QCheck.Test.make ~name:"sort: output is ordered" l (fun xs ->
        let rec ordered = function
          | a :: (b :: _ as r) -> a <= b && ordered r
          | _ -> true
        in
        ordered (merge_sort xs));
    QCheck.Test.make ~name:"sort: same length and elements" l (fun xs ->
        List.sort compare (merge_sort xs) = List.sort compare xs);
    QCheck.Test.make ~name:"sort: idempotent" l (fun xs ->
        merge_sort (merge_sort xs) = merge_sort xs);
    (* An ORACLE: the standard library's sort must agree. *)
    QCheck.Test.make ~name:"sort: agrees with List.sort (both algorithms)" l
      (fun xs ->
        merge_sort xs = List.sort compare xs
        && insertion_sort xs = List.sort compare xs);
  ]

let split_props =
  let arb = QCheck.(pair (int_range 0 100_000) (int_range 1 20)) in
  [
    QCheck.Test.make ~name:"split: parts add up to the total" arb (fun (t, n) ->
        List.fold_left ( + ) 0 (split_evenly t n) = t);
    QCheck.Test.make ~name:"split: n parts, none differing by more than 1" arb
      (fun (t, n) ->
        let parts = split_evenly t n in
        List.length parts = n
        && List.fold_left max 0 parts - List.fold_left min max_int parts <= 1);
  ]

let dedupe_props =
  [
    QCheck.Test.make ~name:"dedupe: no duplicates remain"
      QCheck.(list nat_small)
      (fun xs ->
        let d = dedupe xs in
        List.length d = List.length (List.sort_uniq compare d));
  ]

(* Model-based test: run the same operations on the queue and on a plain
   list, and compare every popped value. *)
let queue_model =
  QCheck.Test.make ~name:"queue: behaves like a list" ~count:500
    (QCheck.list op_arb) (fun ops ->
      let rec go q model = function
        | [] -> Fqueue.length q = List.length model
        | Push x :: rest -> go (Fqueue.push x q) (model @ [ x ]) rest
        | Pop :: rest -> (
            match (Fqueue.pop q, model) with
            | None, [] -> go q model rest
            | Some (x, q'), y :: model' -> x = y && go q' model' rest
            | _ -> false)
      in
      go Fqueue.empty [] ops)

(* ---- finding bugs: properties that SHOULD fail ---------------------------
   We run the failing property by hand and look at the shrunk counterexample.
   A fixed seed keeps the run repeatable. *)

let counterexample arb prop =
  let cell = QCheck.Test.make_cell ~count:1000 arb prop in
  let result =
    QCheck.Test.check_cell ~rand:(Random.State.make [| 2024 |]) cell
  in
  match QCheck.TestResult.get_state result with
  | QCheck.TestResult.Failed
      { instances = { instance; shrink_steps; _ } :: _; _ } ->
      Some (instance, shrink_steps)
  | _ -> None

let test_bug_split () =
  let arb = QCheck.(pair (int_range 0 100_000) (int_range 1 20)) in
  match
    counterexample arb (fun (t, n) ->
        List.fold_left ( + ) 0 (buggy_split t n) = t)
  with
  | None -> Alcotest.fail "the bug was not found"
  | Some ((t, n), steps) ->
      Printf.printf
        "  buggy_split: smallest failing input (total=%d, n=%d) after %d \
         shrink steps\n"
        t n steps;
      Alcotest.(check bool) "shrunk to something tiny" true (t <= 3 && n <= 3)

let test_bug_dedupe () =
  match
    counterexample
      QCheck.(list nat_small)
      (fun xs ->
        let d = buggy_dedupe xs in
        List.length d = List.length (List.sort_uniq compare d))
  with
  | None -> Alcotest.fail "the bug was not found"
  | Some (xs, steps) ->
      Printf.printf
        "  buggy_dedupe: smallest failing list [%s] after %d shrink steps\n"
        (String.concat "; " (List.map string_of_int xs))
        steps;
      Alcotest.(check bool) "three elements at most" true (List.length xs <= 3)

let () =
  let to_alcotest = List.map QCheck_alcotest.to_alcotest in
  Alcotest.run "props"
    [
      ("run-length encoding", to_alcotest [ rle_roundtrip; rle_canonical ]);
      ("sorting", to_alcotest sort_props);
      ("splitting money", to_alcotest split_props);
      ("dedupe", to_alcotest dedupe_props);
      ("queue", to_alcotest [ queue_model ]);
      ( "shrinking finds bugs",
        [
          Alcotest.test_case "buggy_split" `Quick test_bug_split;
          Alcotest.test_case "buggy_dedupe" `Quick test_bug_dedupe;
        ] );
    ]
