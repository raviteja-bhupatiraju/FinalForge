(* A Sudoku solver: search with backtracking, written as a lazy stream.

   Cells are numbered 0..80 row by row; 0 means empty.  The solver:
     1. find the empty cell with the FEWEST legal digits (most constrained first;
        this single idea makes it fast enough for "world's hardest" puzzles)
     2. try each digit in turn, recursively solving the rest
     3. give back ALL solutions as a [Seq], lazily

   Because the result is a lazy sequence, "find a solution" is [Seq.uncons]
   and "is the solution unique?" is "take at most two": the search stops as
   soon as the answer is known. *)

type grid = int array

let row i = i / 9
let col i = i mod 9
let box i = (row i / 3 * 3) + (col i / 3)

(* The nine digits that share a row, column or box with cell [i], minus itself. *)
let peers =
  Array.init 81 (fun i ->
      List.init 81 Fun.id
      |> List.filter (fun j ->
          j <> i && (row i = row j || col i = col j || box i = box j)))

let candidates (g : grid) i =
  let used = List.map (fun j -> g.(j)) peers.(i) in
  List.filter (fun d -> not (List.mem d used)) [ 1; 2; 3; 4; 5; 6; 7; 8; 9 ]

(* Does a (possibly partial) grid contradict itself already? *)
let consistent (g : grid) =
  let ok = ref true in
  Array.iteri
    (fun i d ->
      if d <> 0 && List.exists (fun j -> g.(j) = d) peers.(i) then ok := false)
    g;
  !ok

(* The empty cell with the shortest candidate list, if any cell is empty. *)
let most_constrained (g : grid) =
  let best = ref None in
  Array.iteri
    (fun i d ->
      if d = 0 then
        let c = candidates g i in
        match !best with
        | Some (_, bc) when List.length bc <= List.length c -> ()
        | _ -> best := Some (i, c))
    g;
  !best

let rec solutions (g : grid) : grid Seq.t =
 fun () ->
  match most_constrained g with
  | None -> Seq.Cons (g, Seq.empty) (* no empty cell: solved *)
  | Some (_, []) -> Seq.Nil (* a dead end: backtrack *)
  | Some (i, ds) ->
      (Seq.flat_map
         (fun d ->
           let g' = Array.copy g in
           g'.(i) <- d;
           solutions g')
         (List.to_seq ds))
        ()

let solve g =
  if consistent g then Seq.uncons (solutions g) |> Option.map fst else None

type uniqueness = No_solution | Unique of grid | Several of grid

let classify g =
  if not (consistent g) then No_solution
  else
    match List.of_seq (Seq.take 2 (solutions g)) with
    | [] -> No_solution
    | [ s ] -> Unique s
    | s :: _ -> Several s

(* ---- reading and showing --------------------------------------------------- *)

(* 81 characters: digits, or '.' / '0' for empty.  Spaces, newlines and '|-+' are ignored. *)
let parse (text : string) : (grid, string) result =
  let cells =
    String.to_seq text
    |> Seq.filter_map (function
      | '1' .. '9' as c -> Some (Char.code c - 48)
      | '.' | '0' | '_' -> Some 0
      | _ -> None)
    |> Array.of_seq
  in
  if Array.length cells = 81 then Ok cells
  else
    Error (Printf.sprintf "expected 81 cells but found %d" (Array.length cells))

let to_string (g : grid) =
  let b = Buffer.create 200 in
  Array.iteri
    (fun i d ->
      if i > 0 && i mod 27 = 0 then
        Buffer.add_string b "------+-------+------\n";
      Buffer.add_string b (if d = 0 then "." else string_of_int d);
      if col i = 8 then Buffer.add_char b '\n'
      else if col i mod 3 = 2 then Buffer.add_string b " | "
      else Buffer.add_char b ' ')
    g;
  Buffer.contents b |> String.split_on_char '\n' |> List.map String.trim
  |> String.concat "\n" |> String.trim

let is_solved g = Array.for_all (( <> ) 0) g && consistent g
