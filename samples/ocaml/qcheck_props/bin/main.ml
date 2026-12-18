(* A guided tour of shrinking.  Run it to see QCheck find two bugs and boil each
   down to a tiny example.  The sample's real tests are in test/test_props.ml. *)

open Props

let find arb prop =
  let cell = QCheck.Test.make_cell ~count:1000 arb prop in
  let result =
    QCheck.Test.check_cell ~rand:(Random.State.make [| 2024 |]) cell
  in
  match QCheck.TestResult.get_state result with
  | QCheck.TestResult.Failed
      { instances = { instance; shrink_steps; _ } :: _; _ } ->
      Some (instance, shrink_steps)
  | _ -> None

let show_list xs = "[" ^ String.concat "; " (List.map string_of_int xs) ^ "]"

let () =
  print_endline "Law: splitting money loses no cents.";
  let arb = QCheck.(pair (int_range 0 100_000) (int_range 1 20)) in
  (match
     find arb (fun (t, n) -> List.fold_left ( + ) 0 (split_evenly t n) = t)
   with
  | None -> print_endline "  split_evenly: holds for 1000 random inputs"
  | Some _ -> print_endline "  split_evenly: FAILED");
  (match
     find arb (fun (t, n) -> List.fold_left ( + ) 0 (buggy_split t n) = t)
   with
  | None -> print_endline "  buggy_split: no counterexample found"
  | Some ((t, n), steps) ->
      Printf.printf
        "  buggy_split: broken! Simplest input QCheck found: total=%d cents \
         shared by %d people\n\
        \    (it needed %d shrinking steps; the first failure was far bigger)\n"
        t n steps;
      Printf.printf "    result %s adds up to %d, not %d\n"
        (show_list (buggy_split t n))
        (List.fold_left ( + ) 0 (buggy_split t n))
        t);

  print_endline "\nLaw: dedupe leaves no duplicates.";
  let no_dups f xs =
    let d = f xs in
    List.length d = List.length (List.sort_uniq compare d)
  in
  (match find QCheck.(list nat_small) (no_dups dedupe) with
  | None -> print_endline "  dedupe: holds for 1000 random lists"
  | Some _ -> print_endline "  dedupe: FAILED");
  match find QCheck.(list nat_small) (no_dups buggy_dedupe) with
  | None -> print_endline "  buggy_dedupe: no counterexample found"
  | Some (xs, steps) ->
      Printf.printf
        "  buggy_dedupe: broken! Simplest list: %s -> %s  (%d shrinking steps)\n"
        (show_list xs)
        (show_list (buggy_dedupe xs))
        steps
