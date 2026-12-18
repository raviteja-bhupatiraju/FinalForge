(* The functor Pqueue.Make (lib/pqueue.ml) builds a priority queue for any ordered type. *)

module Int_heap = Pqueue.Make (struct
  type t = int

  let compare = Int.compare
  let to_string = string_of_int
end)

module String_heap = Pqueue.Make (struct
  type t = string

  let compare = String.compare
  let to_string s = s
end)

(* The same functor again, ordering integers from the largest down. *)
module Max_heap = Pqueue.Make (struct
  type t = int

  let compare a b = Int.compare b a
  let to_string = string_of_int
end)

let () =
  print_endline ("ints, smallest first:   " ^ Int_heap.to_string (Int_heap.of_list [ 5; 3; 8; 1; 9; 2 ]));
  print_endline ("ints, largest first:    " ^ Max_heap.to_string (Max_heap.of_list [ 5; 3; 8; 1; 9; 2 ]));
  print_endline
    ("words, alphabetical:    " ^ String_heap.to_string (String_heap.of_list [ "pear"; "apple"; "fig"; "cherry" ]));
  match Int_heap.pop (Int_heap.of_list [ 4; 2; 7 ]) with
  | Some (smallest, _) -> Printf.printf "pop gives the smallest: %d\n" smallest
  | None -> print_endline "empty"
