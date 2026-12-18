open Persistent

let () =
  print_endline "== An editor line with free undo ==";
  (* Every edit returns a NEW zipper; the old ones are untouched snapshots. *)
  let steps =
    let open Zipper.Line in
    let s0 = of_string "Harbr Foods" in
    let s1 = move_right (move_right (move_right (move_right s0))) in
    let s2 = insert 'o' s1 in
    let s3 = end_ s2 |> insert '!' in
    let s4 = home s3 |> delete |> insert 'h' in
    [
      ("start", s0);
      ("cursor after 'Harb'", s1);
      ("type 'o'", s2);
      ("add '!' at the end", s3);
      ("replace 'H' by 'h'", s4);
    ]
  in
  List.iter
    (fun (what, z) -> Printf.printf "  %-22s %s\n" what (Zipper.Line.show z))
    steps;
  print_endline "  Undo = just use an earlier snapshot:";
  Printf.printf "  %-22s %s\n" "back to 'type o'"
    (Zipper.Line.show (List.assoc "type 'o'" steps));

  print_endline "\n== Editing deep inside a tree ==";
  let open Zipper.Tree in
  let t = Node (Node (Leaf, "tea", Leaf), "coffee", Node (Leaf, "oil", Leaf)) in
  Printf.printf "  before: %s\n" (String.concat ", " (to_list t));
  (match follow [ `R ] (of_tree t) with
  | Some z ->
      let z = replace (Node (Leaf, "olive oil", Leaf)) z in
      Printf.printf "  after:  %s\n" (String.concat ", " (to_list (to_tree z)))
  | None -> ());
  Printf.printf "  original still: %s\n" (String.concat ", " (to_list t));

  print_endline "\n== A red-black tree ==";
  let rb = Rbtree.of_list [ 5; 2; 8; 1; 9; 3; 7; 4; 6 ] in
  print_string (Rbtree.to_picture string_of_int rb);
  Printf.printf "valid: %s\n"
    (match Rbtree.check rb with Ok () -> "yes" | Error e -> e);
  let big = Rbtree.of_list (List.init 100_000 Fun.id) in
  Printf.printf
    "\n100000 sequential inserts: height %d (a plain BST would be 100000)\n"
    (Rbtree.height big);
  let big' = Rbtree.insert (-1) big in
  Printf.printf
    "after one more insert, %d of %d nodes are shared with the old tree\n"
    (Rbtree.shared big big') (Rbtree.size big)
