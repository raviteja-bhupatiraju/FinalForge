let show line =
  match Calc.calc line with
  | Ok v -> Printf.printf "%-18s = %g\n" line v
  | Error m -> Printf.printf "%-18s : error: %s\n" line m

let () =
  match List.tl (Array.to_list Sys.argv) with
  | [] ->
      List.iter show [ "1 + 2 * 3"; "(1 + 2) * 3"; "-4 * (2 - 5)"; "10 / (5 - 5)"; "2 * (3 +" ];
      print_endline (Calc.to_string (Calc.parse "1 + 2 * 3"))
  | args -> show (String.concat " " args)
