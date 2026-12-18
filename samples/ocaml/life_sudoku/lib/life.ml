(* Conway's Game of Life with immutable sets.

   The world is the SET of live cells; there is no grid, so it is infinite for
   free.  One generation is a pure function [step : t -> t]: count the live
   neighbours of every cell that has any, then apply the rules:
     - a live cell with 2 or 3 live neighbours survives
     - a dead cell with exactly 3 live neighbours is born
   Nothing is updated in place, so you can keep every generation (rewind,
   compare, detect loops) at no extra effort. *)

module Cell = struct
  type t = int * int

  let compare = compare
end

module Cells = Set.Make (Cell)
module Counts = Map.Make (Cell)

type t = Cells.t

let neighbours (x, y) =
  [
    (x - 1, y - 1);
    (x, y - 1);
    (x + 1, y - 1);
    (x - 1, y);
    (x + 1, y);
    (x - 1, y + 1);
    (x, y + 1);
    (x + 1, y + 1);
  ]

let step (live : t) : t =
  (* For every neighbour of every live cell, add one to its count. *)
  let counts =
    Cells.fold
      (fun c acc ->
        List.fold_left
          (fun acc n ->
            Counts.update n
              (function None -> Some 1 | Some k -> Some (k + 1))
              acc)
          acc (neighbours c))
      live Counts.empty
  in
  Counts.fold
    (fun c n acc ->
      if n = 3 || (n = 2 && Cells.mem c live) then Cells.add c acc else acc)
    counts Cells.empty

let rec generation n live =
  if n <= 0 then live else generation (n - 1) (step live)

(* A lazy stream of all generations, starting with the given one. *)
let history (start : t) : t Seq.t = Seq.iterate step start
let population = Cells.cardinal

(* Parse a picture: 'O' or '#' is alive, anything else is dead. *)
let of_rows ?(at = (0, 0)) rows : t =
  let ox, oy = at in
  List.mapi
    (fun y row -> List.init (String.length row) (fun x -> (x, row.[x], y)))
    rows
  |> List.concat
  |> List.filter_map (fun (x, ch, y) ->
      if ch = 'O' || ch = '#' then Some (ox + x, oy + y) else None)
  |> Cells.of_list

let bounds (live : t) =
  Cells.fold
    (fun (x, y) (x0, y0, x1, y1) -> (min x x0, min y y0, max x x1, max y y1))
    live
    (max_int, max_int, min_int, min_int)

(* Draw a window of the world. *)
let render ?window (live : t) =
  let x0, y0, x1, y1 =
    match window with
    | Some w -> w
    | None -> if Cells.is_empty live then (0, 0, 0, 0) else bounds live
  in
  String.concat "\n"
    (List.init
       (y1 - y0 + 1)
       (fun dy ->
         String.init
           (x1 - x0 + 1)
           (fun dx -> if Cells.mem (x0 + dx, y0 + dy) live then 'O' else '.')))

(* ---- patterns ------------------------------------------------------------ *)

let block = of_rows [ "OO"; "OO" ]
let blinker = of_rows [ "OOO" ]
let glider = of_rows [ ".O."; "..O"; "OOO" ]
let r_pentomino = of_rows [ ".OO"; "OO."; ".O." ]

(* Bill Gosper's glider gun (1970): fires a new glider every 30 generations. *)
let glider_gun =
  of_rows
    [
      "........................O...........";
      "......................O.O...........";
      "............OO......OO............OO";
      "...........O...O....OO............OO";
      "OO........O.....O...OO..............";
      "OO........O...O.OO....O.O...........";
      "..........O.....O.......O...........";
      "...........O...O....................";
      "............OO....................";
    ]
