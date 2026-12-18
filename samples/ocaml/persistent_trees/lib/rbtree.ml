(* A red-black tree, the functional way (Chris Okasaki's version).

   A binary search tree is fast only if it stays balanced.  Red-black trees keep
   it balanced by coloring nodes and obeying two rules:
     1. no red node has a red child
     2. every path from the root to an empty leaf has the same number of black nodes
   Together these keep the longest path at most twice the shortest.

   In an imperative language, insertion means careful rotations and pointer
   surgery.  Here the whole "repair" step is ONE pattern match with four
   shapes, [balance].  And because values are immutable, [insert] returns a NEW
   tree that shares almost all of its nodes with the old one: old versions stay
   valid, for free.  That is what "persistent" means. *)

type color = Red | Black
type 'a t = Empty | Node of color * 'a t * 'a * 'a t

let empty = Empty

let rec mem x = function
  | Empty -> false
  | Node (_, l, v, r) ->
      let c = compare x v in
      if c = 0 then true else if c < 0 then mem x l else mem x r

(* Repair a black node that has a red child with a red grandchild.  The four
   patterns are the four ways a red-red violation can lean; all four are
   rebuilt into the same balanced shape, a red parent with two black children.
   Draw one on paper: the letters a, b, c, d stay in order left to right. *)
let balance = function
  | Black, Node (Red, Node (Red, a, x, b), y, c), z, d
  | Black, Node (Red, a, x, Node (Red, b, y, c)), z, d
  | Black, a, x, Node (Red, Node (Red, b, y, c), z, d)
  | Black, a, x, Node (Red, b, y, Node (Red, c, z, d)) ->
      Node (Red, Node (Black, a, x, b), y, Node (Black, c, z, d))
  | color, l, v, r -> Node (color, l, v, r)

let insert x t =
  (* New nodes start red (that cannot break rule 2).  [ins] may leave a
     red-red violation, which [balance] repairs on the way back up. *)
  let rec ins = function
    | Empty -> Node (Red, Empty, x, Empty)
    | Node (color, l, v, r) as node ->
        let c = compare x v in
        if c < 0 then balance (color, ins l, v, r)
        else if c > 0 then balance (color, l, v, ins r)
        else node (* already present: share the old node *)
  in
  match ins t with
  | Node (_, l, v, r) -> Node (Black, l, v, r) (* the root is always black *)
  | Empty -> Empty

let of_list xs = List.fold_left (fun t x -> insert x t) empty xs

let rec fold f t acc =
  match t with
  | Empty -> acc
  | Node (_, l, v, r) -> fold f l (f v (fold f r acc))

let to_list t = fold (fun x acc -> x :: acc) t []
let size t = fold (fun _ n -> n + 1) t 0

let rec height = function
  | Empty -> 0
  | Node (_, l, _, r) -> 1 + max (height l) (height r)

let rec min_elt = function
  | Empty -> None
  | Node (_, Empty, v, _) -> Some v
  | Node (_, l, _, _) -> min_elt l

(* How many nodes do two trees physically share?  [==] is "the very same
   block of memory", not just equal contents.  After one [insert] into a tree
   of 1000 items, nearly everything is shared. *)
let rec shared a b =
  if a == b then size a
  else
    match (a, b) with
    | Node (_, l1, _, r1), Node (_, l2, _, r2) -> shared l1 l2 + shared r1 r2
    | _ -> 0

(* Check the rules.  [Ok n] gives the black-height. *)
let check t =
  let ( let* ) = Result.bind in
  let rec go lo hi = function
    | Empty -> Ok 1
    | Node (c, l, v, r) ->
        let in_range =
          (match lo with Some a -> v > a | None -> true)
          && match hi with Some b -> v < b | None -> true
        in
        if not in_range then Error "order violated"
        else
          let red_child = function Node (Red, _, _, _) -> true | _ -> false in
          if c = Red && (red_child l || red_child r) then
            Error "a red node has a red child"
          else
            let* hl = go lo (Some v) l in
            let* hr = go (Some v) hi r in
            if hl <> hr then Error "black heights differ"
            else Ok (hl + if c = Black then 1 else 0)
  in
  match t with
  | Node (Red, _, _, _) -> Error "the root is red"
  | _ -> Result.map ignore (go None None t)

(* Draw it sideways: right subtree on top. *)
let to_picture show t =
  let b = Buffer.create 128 in
  let rec go indent = function
    | Empty -> ()
    | Node (c, l, v, r) ->
        go (indent + 4) r;
        Buffer.add_string b
          (Printf.sprintf "%s%s%s\n" (String.make indent ' ') (show v)
             (if c = Red then " (red)" else ""));
        go (indent + 4) l
  in
  go 0 t;
  Buffer.contents b
