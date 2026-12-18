open Order

let show title result =
  Printf.printf "== %s ==\n" title;
  (match result with
  | Ok r -> print_endline (receipt_to_string r)
  | Error msg -> print_endline ("  rejected: " ^ msg));
  print_newline ()

let () =
  let good = [ "TEA-GRN x 3"; "COF-DRK x 2" ] in
  show "A good order with a coupon"
    (process ~coupon:"HARBOR10" good |> Result.map_error error_to_string);
  show "First problem only"
    (process [ "TEA-GRN x 3"; "OIL-OLV x 9"; "XXX x 1" ]
    |> Result.map_error error_to_string);
  let bad =
    [ "TEA-GRN x 3"; "OIL-OLV x 9"; "XXX x 1"; "coffee please"; "HON-WLD x 1" ]
  in
  show "Every problem at once"
    (process_all ~coupon:"BOGUS" bad
    |> Result.map_error (fun es ->
        "\n    - " ^ String.concat "\n    - " (List.map error_to_string es)));
  (match unit_price_pair "TEA-GRN" "OIL-OLV" with
  | Some (a, b) -> Printf.printf "Tea %s, oil %s\n" (money a) (money b)
  | None -> print_endline "one of them is unknown");
  match unit_price_pair "TEA-GRN" "NOPE" with
  | Some _ -> ()
  | None -> print_endline "NOPE is not in the catalog: the whole pair is None"
