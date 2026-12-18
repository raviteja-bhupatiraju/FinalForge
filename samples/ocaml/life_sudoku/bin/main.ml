open Puzzles

let () =
  print_endline "== Game of Life: a glider gun, generation 0, 15, 30, 45 ==";
  let window = (0, 0, 49, 16) in
  let gens = Life.history Life.glider_gun in
  List.iter
    (fun n ->
      let g =
        match Seq.uncons (Seq.drop n gens) with
        | Some (g, _) -> g
        | None -> Life.Cells.empty
      in
      Printf.printf "\ngeneration %d, %d live cells\n%s\n" n (Life.population g)
        (Life.render ~window g))
    [ 0; 15; 30; 45 ];
  Printf.printf "\nA blinker has period 2: %b\n"
    (Life.generation 2 Life.blinker = Life.blinker);

  print_endline "\n== Sudoku ==";
  let puzzles =
    [
      ( "an everyday puzzle",
        "53..7....6..195....98....6.8...6...34..8.3..17...2...6.6....28....419..5....8..79"
      );
      ( "a very hard puzzle",
        "8..........36......7..9.2...5...7.......457.....1...3...1....68..85...1..9....4.."
      );
      ("not enough clues", "1" ^ String.make 80 '.');
      ("a contradiction", "55" ^ String.make 79 '.');
    ]
  in
  List.iter
    (fun (name, text) ->
      Printf.printf "\n%s:\n" name;
      match Sudoku.parse text with
      | Error e -> print_endline e
      | Ok g -> (
          match Sudoku.classify g with
          | Sudoku.No_solution -> print_endline "  no solution"
          | Sudoku.Unique s ->
              print_endline ("  the unique solution:\n" ^ Sudoku.to_string s)
          | Sudoku.Several s ->
              print_endline
                ("  many solutions, here is one:\n" ^ Sudoku.to_string s)))
    puzzles
