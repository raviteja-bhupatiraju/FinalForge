open Persistent

let test_line () =
  let open Zipper.Line in
  let z = of_string "abc" |> move_right |> insert 'X' in
  Alcotest.(check string) "show" "aX|bc" (show z);
  Alcotest.(check string) "to_string" "aXbc" (to_string z);
  Alcotest.(check string) "backspace" "a|bc" (show (backspace z));
  Alcotest.(check string) "delete" "aX|c" (show (delete z));
  Alcotest.(check string) "edges" "|aXbc" (show (home z));
  Alcotest.(check string) "end" "aXbc|" (show (end_ z));
  Alcotest.(check string)
    "move_left at start is a no-op" "|abc"
    (show (move_left (of_string "abc")));
  let _edited = backspace z in
  Alcotest.(check string) "old snapshot unchanged" "aX|bc" (show z)

let test_tree_zipper () =
  let open Zipper.Tree in
  let t = Node (Node (Leaf, 1, Leaf), 2, Node (Leaf, 3, Leaf)) in
  let z = Option.get (follow [ `L ] (of_tree t)) in
  Alcotest.(check (list int)) "focus" [ 1 ] (to_list z.focus);
  let t' = to_tree (modify (fun _ -> Node (Leaf, 10, Leaf)) z) in
  Alcotest.(check (list int)) "edited" [ 10; 2; 3 ] (to_list t');
  Alcotest.(check (list int)) "original" [ 1; 2; 3 ] (to_list t);
  Alcotest.(check bool)
    "off the tree" true
    (follow [ `L; `L; `L ] (of_tree t) = None)

let test_rbtree () =
  let t = Rbtree.of_list [ 5; 3; 8; 1; 4; 7; 9; 2; 6 ] in
  Alcotest.(check (list int))
    "sorted"
    [ 1; 2; 3; 4; 5; 6; 7; 8; 9 ]
    (Rbtree.to_list t);
  Alcotest.(check bool) "mem" true (Rbtree.mem 7 t && not (Rbtree.mem 10 t));
  Alcotest.(check (option int)) "min" (Some 1) (Rbtree.min_elt t);
  let big = Rbtree.of_list (List.init 10_000 Fun.id) in
  Alcotest.(check bool) "balanced" true (Rbtree.height big <= 2 * 14);
  let big' = Rbtree.insert (-1) big in
  Alcotest.(check bool) "mostly shared" true (Rbtree.shared big big' > 9_900);
  Alcotest.(check bool)
    "old version intact" true
    ((not (Rbtree.mem (-1) big)) && Rbtree.mem (-1) big')

let prop_valid =
  QCheck.Test.make ~count:300 ~name:"insert keeps the red-black rules"
    QCheck.(list nat_small)
    (fun xs -> Rbtree.check (Rbtree.of_list xs) = Ok ())

let prop_sorted_set =
  QCheck.Test.make ~count:300 ~name:"to_list is the sorted set of inputs"
    QCheck.(list nat_small)
    (fun xs -> Rbtree.to_list (Rbtree.of_list xs) = List.sort_uniq compare xs)

let () =
  Alcotest.run "persistent"
    [
      ( "structures",
        [
          Alcotest.test_case "line zipper" `Quick test_line;
          Alcotest.test_case "tree zipper" `Quick test_tree_zipper;
          Alcotest.test_case "red-black" `Quick test_rbtree;
        ] );
      ( "properties",
        List.map QCheck_alcotest.to_alcotest [ prop_valid; prop_sorted_set ] );
    ]
