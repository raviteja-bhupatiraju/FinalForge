open Shipping

let () =
  print_endline "A parcel's journey:";
  List.iter (fun s -> Printf.printf "  - %s\n" (describe s)) (journey `Ordered);
  print_endline "\nAn extended status reuses the old code:";
  print_endline ("  " ^ describe_ext (`On_hold "waiting for the customs form"));
  print_endline ("  " ^ describe_ext (widen (`Returned "wrong address")));
  print_endline "\nShipping orders, errors inferred:";
  List.iter
    (fun id -> Printf.printf "  #%d: %s\n" id (ship_message id))
    [ 1; 2; 3; 4; 5 ]
