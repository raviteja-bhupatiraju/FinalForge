open Monads

let () =
  print_endline "== State: label a tree, no counter threaded by hand ==";
  let t =
    Node
      ( Node (Leaf, "tea", Leaf),
        "coffee",
        Node (Node (Leaf, "oil", Leaf), "honey", Leaf) )
  in
  let labelled, next = Counter.run (label t) 100 in
  List.iter (fun (n, x) -> Printf.printf "  #%d %s\n" n x) (to_list labelled);
  Printf.printf "  next free number: %d\n" next;

  print_endline "\n== State: a stack calculator ==";
  List.iter
    (fun p ->
      Printf.printf "  %-18s => %s\n" p
        (match rpn p with
        | Some n -> string_of_int n
        | None -> "(not a single result)"))
    [ "3 4 +"; "5 1 2 + 4 * + 3 -"; "2 3"; "" ];

  print_endline "\n== Reader: one config, many steps ==";
  let prices = [ 1299; 650; 1490 ] in
  let show cfg = String.concat ", " (Pricing.run (invoice prices) cfg) in
  Printf.printf "  guest:  %s\n"
    (show { tax_percent = 8; currency = "USD"; member = false });
  Printf.printf "  member: %s\n"
    (show { tax_percent = 8; currency = "USD"; member = true });
  Printf.printf "  local override (tax 0): %s\n"
    (Pricing.run
       (Pricing.local (fun c -> { c with tax_percent = 0 }) (invoice prices))
       { tax_percent = 8; currency = "USD"; member = false }
    |> String.concat ", ");

  print_endline "\n== Writer: a result and its explanation ==";
  let g, steps = Log.run (gcd 1071 462) in
  List.iter (fun s -> Printf.printf "  %s\n" s) steps;
  Printf.printf "  => %d\n" g;
  let n, trail = Log.run (collatz 6) in
  Printf.printf "  collatz 6 takes %d steps: %s\n" n (String.concat ", " trail)
