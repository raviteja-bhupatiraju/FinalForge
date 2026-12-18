open Puzzles

let cells =
  Alcotest.testable (fun f s -> Fmt.string f (Life.render s)) Life.Cells.equal

let test_life () =
  Alcotest.check cells "block is still" Life.block (Life.step Life.block);
  Alcotest.check cells "blinker has period 2" Life.blinker
    (Life.generation 2 Life.blinker);
  Alcotest.(check bool)
    "blinker flips" false
    (Life.Cells.equal Life.blinker (Life.step Life.blinker));
  (* A glider moves one cell diagonally every 4 generations. *)
  let moved = Life.Cells.map (fun (x, y) -> (x + 1, y + 1)) Life.glider in
  Alcotest.check cells "glider travels" moved (Life.generation 4 Life.glider);
  Alcotest.(check int) "gun has 36 cells" 36 (Life.population Life.glider_gun);
  Alcotest.(check int)
    "gun after 30 = gun + 1 glider" 41
    (Life.population (Life.generation 30 Life.glider_gun));
  Alcotest.(check string) "render" "OOO" (Life.render Life.blinker)

let easy =
  "53..7....6..195....98....6.8...6...34..8.3..17...2...6.6....28....419..5....8..79"

let hard =
  "8..........36......7..9.2...5...7.......457.....1...3...1....68..85...1..9....4.."

let parse s = match Sudoku.parse s with Ok g -> g | Error e -> Alcotest.fail e

let test_sudoku () =
  let g = parse easy in
  (match Sudoku.solve g with
  | None -> Alcotest.fail "no solution"
  | Some s ->
      Alcotest.(check bool) "solved" true (Sudoku.is_solved s);
      Alcotest.(check bool)
        "keeps the clues" true
        (Array.for_all2 (fun a b -> a = 0 || a = b) g s);
      Alcotest.(check int) "known cell" 4 s.(2));
  (match Sudoku.classify (parse hard) with
  | Sudoku.Unique s ->
      Alcotest.(check bool) "hard solved" true (Sudoku.is_solved s)
  | _ -> Alcotest.fail "hard puzzle");
  (match Sudoku.classify (Array.make 81 0) with
  | Sudoku.Several _ -> ()
  | _ -> Alcotest.fail "empty grid has many solutions");
  let clash = parse ("55" ^ String.make 79 '.') in
  Alcotest.(check bool)
    "contradiction" true
    (Sudoku.classify clash = Sudoku.No_solution)

let test_parse () =
  Alcotest.(check bool) "too short" true (Result.is_error (Sudoku.parse "123"));
  Alcotest.(check bool)
    "whitespace ignored" true
    (Result.is_ok
       (Sudoku.parse (String.concat "\n" (List.init 9 (fun _ -> "1........")))));
  let g = parse easy in
  Alcotest.(check bool) "round trip" true (parse (Sudoku.to_string g) = g)

let () =
  Alcotest.run "puzzles"
    [
      ( "puzzles",
        [
          Alcotest.test_case "life" `Quick test_life;
          Alcotest.test_case "sudoku" `Quick test_sudoku;
          Alcotest.test_case "parse" `Quick test_parse;
        ] );
    ]
