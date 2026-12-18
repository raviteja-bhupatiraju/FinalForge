open Pricing

let cart =
  [
    { sku = "TEA-GRN"; qty = 6; cents = 650 };
    { sku = "COF-DRK"; qty = 3; cents = 1125 };
    { sku = "OIL-OLV"; qty = 1; cents = 1490 };
  ]

let () =
  (* Rules chosen by NAME, as if they came from a config file. *)
  let wanted =
    [
      "bulk-tea"; "coffee-sale"; "free-delivery"; "delivery-fee"; "no-such-rule";
    ]
  in
  let rules =
    List.filter_map
      (fun n ->
        match find_rule n with
        | Some r -> Some r
        | None ->
            Printf.printf "(ignoring unknown rule %S)\n" n;
            None)
      wanted
  in
  List.iter
    (fun fmt ->
      match format_of_name fmt with
      | Some f -> Printf.printf "\n-- %s --\n%s\n" fmt (report f rules cart)
      | None -> ())
    [ "text"; "csv" ]
