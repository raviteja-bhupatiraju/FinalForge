(* Code to test with PROPERTIES.

   An example test says "for THIS input, expect THAT output".  A property says
   "for ALL inputs, this law holds".  A library (QCheck) invents the inputs.
   When a property fails, it SHRINKS the input: it keeps trying smaller
   versions that still fail, and hands you the simplest counterexample, such as
   [1, 2] instead of a 400-element list.

   This file holds the functions; test/test_props.ml states the laws. *)

(* ---- run-length encoding ------------------------------------------------ *)

(* "aaabcc" -> [('a',3); ('b',1); ('c',2)] *)
let rle_encode (s : string) : (char * int) list =
  let rec go acc i =
    if i >= String.length s then List.rev acc
    else
      match acc with
      | (c, n) :: rest when c = s.[i] -> go ((c, n + 1) :: rest) (i + 1)
      | _ -> go ((s.[i], 1) :: acc) (i + 1)
  in
  go [] 0

let rle_decode (runs : (char * int) list) : string =
  String.concat "" (List.map (fun (c, n) -> String.make n c) runs)

(* ---- sorting ------------------------------------------------------------ *)

let rec insert x = function
  | [] -> [ x ]
  | y :: ys as l -> if x <= y then x :: l else y :: insert x ys

let insertion_sort xs = List.fold_left (fun acc x -> insert x acc) [] xs

let rec merge a b =
  match (a, b) with
  | [], l | l, [] -> l
  | x :: xs, y :: ys -> if x <= y then x :: merge xs b else y :: merge a ys

let rec merge_sort = function
  | ([] | [ _ ]) as l -> l
  | l ->
      let half = List.length l / 2 in
      let left = List.filteri (fun i _ -> i < half) l
      and right = List.filteri (fun i _ -> i >= half) l in
      merge (merge_sort left) (merge_sort right)

(* ---- splitting money ---------------------------------------------------- *)

(* Share [total] cents among [n] people so that nobody gets more than one cent
   extra and not a cent is lost. *)
let split_evenly total n =
  let base = total / n and extra = total mod n in
  List.init n (fun i -> if i < extra then base + 1 else base)

(* A tempting bug: forget the remainder.  The property tests find it at once. *)
let buggy_split total n = List.init n (fun _ -> total / n)

(* ---- duplicates --------------------------------------------------------- *)

(* Keep the first occurrence of each element. *)
let dedupe xs =
  List.fold_left
    (fun acc x -> if List.mem x acc then acc else acc @ [ x ])
    [] xs

(* Another plausible bug: only removes duplicates that are NEXT to each other. *)
let buggy_dedupe xs =
  let rec go = function
    | a :: (b :: _ as rest) -> if a = b then go rest else a :: go rest
    | l -> l
  in
  go xs

(* ---- a functional queue ------------------------------------------------- *)

(* Two lists: pop from [front]; push onto [back]; when [front] runs out, reverse
   [back].  Fast on average, but the reversal is tricky enough to deserve a test
   against a simple model (a plain list). *)
module Fqueue = struct
  type 'a t = { front : 'a list; back : 'a list }

  let empty = { front = []; back = [] }
  let push x q = { q with back = x :: q.back }

  let pop q =
    match q.front with
    | x :: front -> Some (x, { q with front })
    | [] -> (
        match List.rev q.back with
        | [] -> None
        | x :: front -> Some (x, { front; back = [] }))

  let length q = List.length q.front + List.length q.back
end
