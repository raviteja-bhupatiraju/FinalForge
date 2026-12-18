(* Hello Functional: a tour of OCaml's functional core in one file.
   Read it from the top; each section prints what it shows. F9 runs it. *)

(* 1. Functions are values: you can pass them around and build new ones. *)
let square x = x * x
let compose f g x = f (g x)
let add_then_square = compose square (( + ) 1)

(* 2. A variant describes the shapes data can take. Pattern matching takes
   it apart, and the compiler warns when a case is missing: delete the
   Triangle case from [area] to see the warning. *)
type shape =
  | Circle of float
  | Rect of float * float
  | Triangle of { base : float; height : float }

let area = function
  | Circle r -> Float.pi *. r *. r
  | Rect (w, h) -> w *. h
  | Triangle { base; height } -> 0.5 *. base *. height

let describe = function
  | Circle _ -> "circle"
  | Rect (w, h) when w = h -> "square"
  | Rect _ -> "rectangle"
  | Triangle _ -> "triangle"

(* 3. Lists are immutable. Recursion walks them; a tail-recursive loop
   (the accumulator) runs in constant stack space. *)
let rec sum = function [] -> 0 | x :: rest -> x + sum rest

let sum_tail xs =
  let rec go acc = function [] -> acc | x :: rest -> go (acc + x) rest in
  go 0 xs

(* 4. Option and Result say "maybe" and "or an error" in the type, so there
   is no null to forget about. *)
let safe_div a b = if b = 0 then Error "division by zero" else Ok (a / b)
let first_even xs = List.find_opt (fun x -> x mod 2 = 0) xs

(* 5. A module groups types and functions. Its signature hides how the
   counter is stored: callers can only use [empty], [add], [count] and
   [to_list]. *)
module Counter : sig
  type t

  val empty : t
  val add : string -> t -> t
  val count : string -> t -> int
  val to_list : t -> (string * int) list
end = struct
  module M = Map.Make (String)

  type t = int M.t

  let empty = M.empty
  let add word t = M.update word (function None -> Some 1 | Some n -> Some (n + 1)) t
  let count word t = Option.value (M.find_opt word t) ~default:0
  let to_list = M.bindings
end

(* 6. The pipe |> chains functions left to right. *)
let word_counts text =
  text |> String.split_on_char ' '
  |> List.filter (fun w -> w <> "")
  |> List.map String.lowercase_ascii
  |> List.fold_left (fun acc w -> Counter.add w acc) Counter.empty

let () =
  print_endline "== functions are values ==";
  Printf.printf "add_then_square 3 = %d\n" (add_then_square 3);
  print_endline "== variants and pattern matching ==";
  [ Circle 1.0; Rect (2.0, 3.0); Rect (2.0, 2.0); Triangle { base = 4.0; height = 2.5 } ]
  |> List.iter (fun s -> Printf.printf "%-9s area %.2f\n" (describe s) (area s));
  print_endline "== lists and recursion ==";
  Printf.printf "sum = %d, tail-recursive sum of a million = %d\n"
    (sum [ 1; 2; 3; 4 ])
    (sum_tail (List.init 1_000_000 Fun.id));
  print_endline "== option and result ==";
  (match safe_div 10 2 with
  | Ok n -> Printf.printf "10 / 2 = %d\n" n
  | Error e -> print_endline e);
  (match safe_div 1 0 with
  | Ok n -> Printf.printf "%d\n" n
  | Error e -> Printf.printf "1 / 0: %s\n" e);
  (match first_even [ 1; 3; 6; 7 ] with
  | Some n -> Printf.printf "first even number: %d\n" n
  | None -> print_endline "no even number");
  print_endline "== modules and pipes ==";
  let counts = word_counts "the cat and the hat and the bat" in
  List.iter (fun (w, n) -> Printf.printf "%s: %d\n" w n) (Counter.to_list counts);
  Printf.printf "'the' appears %d times\n" (Counter.count "the" counts)
