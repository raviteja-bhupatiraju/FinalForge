(* A module type says what a module offers; a functor is a function from
   modules to modules. [Make] is written once for anything that can be
   ordered. *)

module type ORDERED = sig
  type t

  val compare : t -> t -> int
  val to_string : t -> string
end

module Make (O : ORDERED) : sig
  type t

  val empty : t
  val push : O.t -> t -> t
  val pop : t -> (O.t * t) option
  val of_list : O.t list -> t
  val to_sorted_list : t -> O.t list
  val to_string : t -> string
end = struct
  (* A leftist heap: the smallest element is at the root, and the shorter
     branch is always on the right, so merging stays logarithmic. *)
  type t = E | T of int * O.t * t * t

  let rank = function E -> 0 | T (r, _, _, _) -> r

  let make x a b =
    if rank a >= rank b then T (rank b + 1, x, a, b) else T (rank a + 1, x, b, a)

  let empty = E

  let rec merge a b =
    match (a, b) with
    | E, h | h, E -> h
    | T (_, x, a1, b1), T (_, y, a2, b2) ->
        if O.compare x y <= 0 then make x a1 (merge b1 b) else make y a2 (merge a b2)

  let push x h = merge (T (1, x, E, E)) h
  let pop = function E -> None | T (_, x, a, b) -> Some (x, merge a b)
  let of_list xs = List.fold_left (fun h x -> push x h) empty xs

  let rec to_sorted_list h =
    match pop h with None -> [] | Some (x, rest) -> x :: to_sorted_list rest

  let to_string h = "[" ^ String.concat "; " (List.map O.to_string (to_sorted_list h)) ^ "]"
end
