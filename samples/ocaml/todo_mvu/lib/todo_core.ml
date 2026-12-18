(* The to-do list's model and update: pure OCaml, tested without a window (test/test_todo.ml).
   See the counter sample for the loop; this one has more to show: a record per item, a filter
   that is a variant of its own, and [visible], a function that derives what the list shows. *)

type item = { id : int; text : string; done_ : bool }

type filter =
  | All
  | Active
  | Completed

type model = {
  items : item list;
  draft : string;  (** what the entry field holds *)
  next_id : int;
  filter : filter;
}

type msg =
  | Draft_changed of string
  | Add
  | Toggle of int  (** by item id, not by row: the filter changes the rows *)
  | Remove of int
  | Clear_completed
  | Set_filter of filter

let init = { items = []; draft = ""; next_id = 1; filter = All }

let update msg m =
  match msg with
  | Draft_changed draft -> { m with draft }
  | Add -> (
      match String.trim m.draft with
      | "" -> m
      | text -> { m with items = m.items @ [ { id = m.next_id; text; done_ = false } ]; next_id = m.next_id + 1; draft = "" })
  | Toggle id -> { m with items = List.map (fun i -> if i.id = id then { i with done_ = not i.done_ } else i) m.items }
  | Remove id -> { m with items = List.filter (fun i -> i.id <> id) m.items }
  | Clear_completed -> { m with items = List.filter (fun i -> not i.done_) m.items }
  | Set_filter filter -> { m with filter }

(** The items the list shows. *)
let visible m =
  let keep = match m.filter with All -> Fun.const true | Active -> fun i -> not i.done_ | Completed -> fun i -> i.done_ in
  List.filter keep m.items

let remaining m = List.length (List.filter (fun i -> not i.done_) m.items)

(** One row of the list box. *)
let row i = (if i.done_ then "[x] " else "[ ] ") ^ i.text

let summary m =
  match (remaining m, List.length m.items) with
  | _, 0 -> "Nothing to do"
  | 0, n -> Printf.sprintf "All %d done" n
  | r, _ -> Printf.sprintf "%d left" r

let filter_of_index = function 1 -> Active | 2 -> Completed | _ -> All
