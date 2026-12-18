(* Parse a Harbor Foods order, print it, and ask it questions. *)

let order =
  {|{"id": 1042, "customer": "Harbor Cafe", "paid": false,
    "lines": [{"sku": "TEA-GRN", "qty": 3, "price": 6.5},
              {"sku": "COF-DRK", "qty": 2, "price": 11.25}],
    "note": "Deliver to the \"back\" door\nafter 9am", "coupon": null}|}

let () =
  match Json.parse order with
  | Error e -> prerr_endline ("parse error: " ^ e)
  | Ok doc -> (
      print_endline "Compact:";
      print_endline (Json.to_compact doc);
      print_endline "\nPretty (width 50):";
      print_endline (Json.pretty ~width:50 doc);
      let show path =
        match Json.get path doc with
        | Some v -> Json.to_compact v
        | None -> "(missing)"
      in
      Printf.printf "\ncustomer       = %s\n" (show [ "customer" ]);
      Printf.printf "second line    = %s\n" (show [ "lines"; "1"; "sku" ]);
      Printf.printf "third line     = %s\n" (show [ "lines"; "2" ]);
      Printf.printf "depth          = %d\n" (Json.depth doc);
      let doubled = Json.map_numbers (fun x -> x *. 2.) doc in
      Printf.printf "doubled prices = %s\n"
        (Json.to_compact (Option.get (Json.get [ "lines" ] doubled)));
      match Json.parse {|{"a": [1, 2,}|} with
      | Ok _ -> ()
      | Error e -> Printf.printf "bad input     -> %s\n" e)
