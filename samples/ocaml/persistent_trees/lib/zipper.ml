(* Zippers: a cursor into an immutable structure.

   Lists and trees are immutable, so "change the item under the cursor" seems
   expensive: do you copy everything?  A zipper answers with a trick: keep the
   structure in two parts, the part you are LOOKING AT and the PATH BACK to the
   root.  Moving the cursor and editing next to it are then O(1), and the old
   zipper is still a valid snapshot. *)

(* ---- A text editor line ------------------------------------------------ *)

module Line = struct
  (* [left] holds the characters before the cursor, nearest first (reversed);
     [right] holds the ones after it.  Typing at the cursor is just a cons. *)
  type t = { left : char list; right : char list }

  let empty = { left = []; right = [] }
  let of_string s = { left = []; right = List.of_seq (String.to_seq s) }
  let insert c z = { z with left = c :: z.left }
  let backspace z = match z.left with [] -> z | _ :: l -> { z with left = l }
  let delete z = match z.right with [] -> z | _ :: r -> { z with right = r }

  let move_left z =
    match z.left with [] -> z | c :: l -> { left = l; right = c :: z.right }

  let move_right z =
    match z.right with [] -> z | c :: r -> { left = c :: z.left; right = r }

  let rec home z = if z.left = [] then z else home (move_left z)
  let rec end_ z = if z.right = [] then z else end_ (move_right z)
  let chars l = String.of_seq (List.to_seq l)
  let to_string z = chars (List.rev z.left) ^ chars z.right

  (* The text with the cursor shown as '|'. *)
  let show z = chars (List.rev z.left) ^ "|" ^ chars z.right
end

(* ---- Huet's tree zipper ------------------------------------------------ *)

module Tree = struct
  type 'a tree = Leaf | Node of 'a tree * 'a * 'a tree

  (* The path back up: at each step, which side we went down and what was left behind. *)
  type 'a crumb = Went_left of 'a * 'a tree | Went_right of 'a tree * 'a
  type 'a t = { focus : 'a tree; trail : 'a crumb list }

  let of_tree focus = { focus; trail = [] }

  let down_left z =
    match z.focus with
    | Node (l, v, r) -> Some { focus = l; trail = Went_left (v, r) :: z.trail }
    | Leaf -> None

  let down_right z =
    match z.focus with
    | Node (l, v, r) -> Some { focus = r; trail = Went_right (l, v) :: z.trail }
    | Leaf -> None

  let up z =
    match z.trail with
    | [] -> None
    | Went_left (v, r) :: trail -> Some { focus = Node (z.focus, v, r); trail }
    | Went_right (l, v) :: trail -> Some { focus = Node (l, v, z.focus); trail }

  (* Replace what we are looking at. *)
  let replace focus z = { z with focus }
  let modify f z = { z with focus = f z.focus }
  let rec to_tree z = match up z with None -> z.focus | Some z' -> to_tree z'

  let rec to_list = function
    | Leaf -> []
    | Node (l, v, r) -> to_list l @ (v :: to_list r)

  (* Navigate with a path, e.g. [ `L; `R ].  [None] if the path leaves the tree. *)
  let follow path z =
    List.fold_left
      (fun acc step ->
        Option.bind acc (match step with `L -> down_left | `R -> down_right))
      (Some z) path
end
